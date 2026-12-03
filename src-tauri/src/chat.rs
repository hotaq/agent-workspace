//! Tauri commands for the app's saved chats with Codex (S8: many chats, one Codex app-server), and the events they send.
//!
//! - `chat_new`: starts Codex if needed and a new chat → `{ chat }`. Codex saves it from its first message.
//! - `chat_list { cursor? }`: the app's saved chats, newest first, a page at a time → `{ chats, next }`
//! - `chat_open { chat }`: opens a saved chat again → `{ chat, loaded, turns }`. `loaded: true` means it is already
//!   open here (it may be answering): no turns come back, the screen has them. Otherwise `turns` is its saved history.
//! - `chat_send { chat, text }`: one turn in that chat; resolves with the full answer ([`Answer`]), and on the way emits
//!   `chat://piece` ([`PiecePayload`]), then `chat://done` ([`DonePayload`]) or `chat://error` ([`ErrorPayload`]).
//!   Each chat numbers its sends (1, 2, …); its result, its error and all its events carry the chat and the number,
//!   so the screen can drop an event of an ended turn that arrives late (events and command results travel apart).
//!   If Codex had stopped, it is started again and the chat resumed first (Codex still remembers it).
//! - `chat_steer { chat, text, turn }`: adds text to that turn while it runs (Codex `turn/steer`); resolves `{ turn, after }`
//!   once Codex shows it ([`Steered`]); kinds `not_running` (no turn, or it ended first) and `stopping`; emits nothing
//! - `chat_stop { chat }`: ends that chat's running turn (its `chat_send` fails with kind `stopped`); the chat goes on
//! - `chat_release { chat }`: the screen no longer keeps that idle chat; Codex is told so (`thread/unsubscribe`)
//! - `chat_close`: stops Codex, also one still starting (used when the window closes)
//!
//! Every command error is an [`ErrorPayload`]. A `busy` error is only returned, not emitted, because the
//! turn that is running keeps sending its own events. The chats folder is checked before Codex starts: if it is not
//! a private empty folder, every command fails with kind `unsafe_folder` and its `path`.

use crate::codex::{self, ChatInfo, CodexError, Conversation, DEFAULT_TIMEOUT, HistoryTurn, Hub, STEER_TIMEOUT, StartHandle};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Runtime, State};

pub const PIECE: &str = "chat://piece";
pub const DONE: &str = "chat://done";
pub const ERROR: &str = "chat://error";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PiecePayload {
    pub chat: String,
    pub turn: u64,
    /// Changes when Codex starts another message in the same turn
    pub item: String,
    pub text: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DonePayload {
    pub chat: String,
    pub turn: u64,
    pub text: String,
    pub parts: Vec<String>,
}

/// The result of `chat_send`: `parts` are the turn's agent messages in order (more than one after
/// a steer); `text` is the last one, as before S7.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Answer {
    pub turn: u64,
    pub text: String,
    pub parts: Vec<String>,
}

impl Answer {
    fn new(turn: u64, parts: Vec<String>) -> Self {
        Self { turn, text: parts.last().cloned().unwrap_or_default(), parts }
    }
}

/// The result of `chat_steer`: the `chat_send` turn the steer joined, and how many of that turn's `parts`
/// come before it (where the screen shows the steer, whatever order the pieces arrived in)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Steered {
    pub turn: u64,
    pub after: usize,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct NewChat {
    pub chat: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ChatPage {
    pub chats: Vec<ChatInfo>,
    pub next: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Opened {
    pub chat: String,
    /// Already open here: `turns` is empty, the screen has them
    pub loaded: bool,
    pub turns: Vec<HistoryTurn>,
    /// The last turn number this chat gave a `chat_send` in this run (the screen numbers on from it)
    #[serde(rename = "lastTurn")]
    pub last_turn: u64,
}

/// `kind` is stable (see [`CodexError::kind`], plus `not_started`, `not_open`); `message` is for people and never
/// holds Codex text.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ErrorPayload {
    pub kind: &'static str,
    pub message: String,
    /// The `chat_send` turn this error ended; absent for other commands
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<u64>,
    /// The chat of an emitted error
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// `unsafe_folder`: the folder to clear
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl From<&CodexError> for ErrorPayload {
    fn from(e: &CodexError) -> Self {
        let path = match e {
            CodexError::UnsafeFolder(path) => Some(path.clone()),
            _ => None,
        };
        Self { kind: e.kind(), message: e.to_string(), turn: None, chat: None, path }
    }
}

impl ErrorPayload {
    fn in_turn(mut self, turn: u64) -> Self {
        self.turn = Some(turn);
        self
    }

    fn in_chat(mut self, chat: &str) -> Self {
        self.chat = Some(chat.to_owned());
        self
    }
}

fn not_open() -> ErrorPayload {
    ErrorPayload { kind: "not_open", message: "open or start that chat first".into(), turn: None, chat: None, path: None }
}

fn worker_failed() -> ErrorPayload {
    ErrorPayload { kind: "internal", message: "the chat worker stopped unexpectedly".into(), turn: None, chat: None, path: None }
}

/// The app's chats: one Codex app-server for all of them, and what the app keeps of each chat it has used.
pub struct Chats {
    program: String,
    /// The chats folder (checked by [`codex::app_folder`] before every Codex start)
    folder: PathBuf,
    hub: Mutex<Slot>,
    /// How many times the hub was closed. Changed only with `hub` locked. A command notes it when it comes in
    /// ([`Chats::epoch`]); if a close came since, the command never starts Codex (it would outlive the close).
    closes: AtomicU64,
    /// Held while a hub starts, so two commands never start two
    opening: Mutex<()>,
    chats: Mutex<HashMap<String, Arc<Entry>>>,
    /// One lock per Codex thread id, held while that thread is opened (resumed), so it is never opened twice at once
    /// (a second lane would replace the first and leave a conversation with no route)
    opens: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

/// The hub is set to `Starting` before Codex is started, so `chat_close` and app exit can always find the process and
/// stop it, even mid-start.
enum Slot {
    Empty,
    Starting(Arc<StartHandle>),
    Ready(Arc<Hub>),
}

/// One chat the app has used in this run. `key` is the id the screen knows; `thread` is Codex's thread for it (the
/// same, except for a new chat that never got a message before Codex stopped: Codex never saved it, so a new thread
/// stands in for it).
struct Entry {
    thread: Mutex<String>,
    /// Its conversation and the epoch ([`Chats::epoch`]) of the hub it lives in
    conv: Mutex<Option<(Arc<Conversation>, u64)>>,
    /// The last turn number this chat gave a `chat_send`
    turns: AtomicU64,
    /// A message was sent in it (so Codex has saved it)
    sent: AtomicBool,
}

impl Entry {
    fn new(thread: &str, conv: Option<(Arc<Conversation>, u64)>) -> Arc<Self> {
        Arc::new(Self { thread: Mutex::new(thread.into()), conv: Mutex::new(conv), turns: AtomicU64::new(0), sent: AtomicBool::new(false) })
    }

    /// Its conversation, if it is open in a running Codex
    fn live(&self) -> Option<Arc<Conversation>> {
        self.conv.lock().unwrap().clone().map(|(c, _)| c).filter(|c| c.alive())
    }

    /// [`Entry::live`] for a command that came in at `since`: a conversation of a hub opened after a close since
    /// then is not this command's (a send from before the close never goes out in the new hub): `Closed`.
    fn live_since(&self, since: u64) -> Result<Option<Arc<Conversation>>, CodexError> {
        match self.conv.lock().unwrap().clone() {
            Some((c, epoch)) if c.alive() => if epoch == since { Ok(Some(c)) } else { Err(CodexError::Closed) },
            _ => Ok(None),
        }
    }
}

impl Chats {
    /// `program` is the Codex executable ("codex" in the app; a fake in tests); `folder` the app's chats folder
    pub fn new(program: &str, folder: PathBuf) -> Self {
        Self {
            program: program.into(),
            folder,
            hub: Mutex::new(Slot::Empty),
            closes: AtomicU64::new(0),
            opening: Mutex::new(()),
            chats: Mutex::default(),
            opens: Mutex::default(),
        }
    }

    /// What a command notes when it comes in, for [`Chats::hub`]
    pub fn epoch(&self) -> u64 {
        self.closes.load(Ordering::SeqCst)
    }

    /// The lock that orders openings of the Codex thread `thread`
    fn open_lock(&self, thread: &str) -> Arc<Mutex<()>> {
        self.opens.lock().unwrap().entry(thread.to_owned()).or_default().clone()
    }

    /// The key the screen knows for `chat`: itself, or the chat a new thread stands in for (see [`Entry`])
    fn key_of(&self, chat: &str) -> String {
        let map = self.chats.lock().unwrap();
        if map.contains_key(chat) {
            return chat.to_owned();
        }
        map.iter().find(|(_, e)| *e.thread.lock().unwrap() == chat).map_or_else(|| chat.to_owned(), |(k, _)| k.clone())
    }

    /// The running hub, or a new one (the folder is checked first; nothing starts if it is not safe). `since` is
    /// [`Chats::epoch`] when the command came in: after a close since then, it fails with `Closed` and starts nothing,
    /// also when it waited for another start. Blocking: call it from a worker.
    fn hub(&self, since: u64) -> Result<Arc<Hub>, CodexError> {
        let _one = self.opening.lock().unwrap();
        {
            let slot = self.hub.lock().unwrap();
            if self.epoch() != since {
                return Err(CodexError::Closed);
            }
            if let Slot::Ready(hub) = &*slot
                && hub.alive()
            {
                return Ok(hub.clone());
            }
        }
        let folder = codex::app_folder(&self.folder)?;
        let handle = Arc::new(StartHandle::default());
        {
            let mut slot = self.hub.lock().unwrap();
            if self.epoch() != since {
                return Err(CodexError::Closed); // closed while the folder was checked
            }
            *slot = Slot::Starting(handle.clone());
        }
        let started = Hub::open(&self.program, &folder, DEFAULT_TIMEOUT, &handle);
        let mut slot = self.hub.lock().unwrap();
        let ours = matches!(&*slot, Slot::Starting(h) if Arc::ptr_eq(h, &handle));
        match started {
            Ok(hub) if ours => {
                let hub = Arc::new(hub);
                *slot = Slot::Ready(hub.clone());
                drop(slot);
                // chats of the hub that stopped are not open any more: each is resumed when used
                for entry in self.chats.lock().unwrap().values() {
                    entry.conv.lock().unwrap().take();
                }
                Ok(hub)
            }
            Ok(hub) => {
                hub.close(); // closed while it started
                Err(CodexError::Closed)
            }
            Err(e) => {
                if ours {
                    *slot = Slot::Empty;
                }
                Err(e)
            }
        }
    }

    fn entry(&self, chat: &str) -> Option<Arc<Entry>> {
        self.chats.lock().unwrap().get(chat).cloned()
    }

    /// The chat's conversation, opened again (Codex resumed) if Codex stopped since. Only one of the hub of the
    /// command's epoch (`since`): after a close since then it is `Closed`, even when a new hub has the chat open.
    /// Blocking.
    fn conversation(&self, entry: &Entry, since: u64) -> Result<Arc<Conversation>, CodexError> {
        if let Some(conv) = entry.live_since(since)? {
            return Ok(conv);
        }
        let thread = entry.thread.lock().unwrap().clone();
        let lock = self.open_lock(&thread);
        let _one = lock.lock().unwrap();
        if let Some(conv) = entry.live_since(since)? {
            return Ok(conv); // opened while this waited
        }
        let hub = self.hub(since)?;
        let conv = match hub.open_chat(&thread, DEFAULT_TIMEOUT) {
            Ok((conv, _)) => conv,
            // a new chat Codex never saved (no message yet): a new thread stands in for it
            Err(CodexError::Missing | CodexError::NotOurs) if !entry.sent.load(Ordering::SeqCst) => {
                let conv = hub.new_chat(DEFAULT_TIMEOUT)?;
                *entry.thread.lock().unwrap() = conv.thread_id().to_owned();
                conv
            }
            Err(e) => return Err(e),
        };
        let conv = Arc::new(conv);
        *entry.conv.lock().unwrap() = Some((conv.clone(), since));
        Ok(conv)
    }

    /// Stops Codex, if it runs, also one still starting (called when the window closes and when the app exits).
    pub fn close(&self) {
        let slot = {
            let mut slot = self.hub.lock().unwrap();
            self.closes.fetch_add(1, Ordering::SeqCst);
            std::mem::replace(&mut *slot, Slot::Empty)
        };
        match slot {
            Slot::Ready(hub) => hub.close(),
            Slot::Starting(start) => start.cancel(),
            Slot::Empty => {}
        }
        for entry in self.chats.lock().unwrap().values() {
            entry.conv.lock().unwrap().take();
        }
    }
}

/// Runs blocking work on a worker thread
async fn work<T: Send + 'static>(f: impl FnOnce() -> Result<T, ErrorPayload> + Send + 'static) -> Result<T, ErrorPayload> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| worker_failed())?
}

fn chats(state: &State<'_, Arc<Chats>>) -> Arc<Chats> {
    state.inner().clone()
}

impl Chats {
    fn new_chat(&self, since: u64) -> Result<NewChat, ErrorPayload> {
        let hub = self.hub(since).map_err(|e| ErrorPayload::from(&e))?;
        let conv = hub.new_chat(DEFAULT_TIMEOUT).map_err(|e| ErrorPayload::from(&e))?;
        let chat = conv.thread_id().to_owned();
        self.chats.lock().unwrap().insert(chat.clone(), Entry::new(&chat, Some((Arc::new(conv), since))));
        Ok(NewChat { chat })
    }

    fn list(&self, cursor: Option<&str>, since: u64) -> Result<ChatPage, ErrorPayload> {
        let hub = self.hub(since).map_err(|e| ErrorPayload::from(&e))?;
        let (mut list, next) = hub.list(cursor, DEFAULT_TIMEOUT).map_err(|e| ErrorPayload::from(&e))?;
        // a chat that stands in for another (see `Entry`) shows under the id the screen knows
        let stand_ins: HashMap<String, String> = self
            .chats
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(key, e)| {
                let thread = e.thread.lock().unwrap().clone();
                (thread != *key).then(|| (thread, key.clone()))
            })
            .collect();
        for c in &mut list {
            if let Some(key) = stand_ins.get(&c.chat) {
                c.chat = key.clone();
            }
        }
        Ok(ChatPage { chats: list, next })
    }

    /// Opens a saved chat. One thread is opened by one command at a time (also through the id of a chat it stands
    /// in for); a second one waits and then finds it open.
    fn open(&self, chat: &str, since: u64) -> Result<Opened, ErrorPayload> {
        let key = self.key_of(chat);
        let loaded = |entry: &Entry| Opened { chat: key.clone(), loaded: true, turns: vec![], last_turn: entry.turns.load(Ordering::SeqCst) };
        let open_in = |entry: &Entry| entry.live_since(since).map_err(|e| ErrorPayload::from(&e).in_chat(&key)).map(|c| c.is_some());
        if let Some(entry) = self.entry(&key)
            && open_in(&entry)?
        {
            return Ok(loaded(&entry));
        }
        let thread = self.entry(&key).map_or_else(|| key.clone(), |e| e.thread.lock().unwrap().clone());
        let lock = self.open_lock(&thread);
        let _one = lock.lock().unwrap();
        if let Some(entry) = self.entry(&key)
            && open_in(&entry)?
        {
            return Ok(loaded(&entry)); // opened while this waited
        }
        let hub = self.hub(since).map_err(|e| ErrorPayload::from(&e))?;
        let (conv, turns) = hub.open_chat(&thread, DEFAULT_TIMEOUT).map_err(|e| ErrorPayload::from(&e).in_chat(&key))?;
        let conv = Arc::new(conv);
        let mut map = self.chats.lock().unwrap();
        let last_turn = match map.get(&key) {
            Some(entry) => {
                *entry.conv.lock().unwrap() = Some((conv, since));
                entry.turns.load(Ordering::SeqCst)
            }
            None => {
                let entry = Entry::new(&thread, Some((conv, since)));
                entry.sent.store(true, Ordering::SeqCst); // saved: it was in the list
                map.insert(key.clone(), entry);
                0
            }
        };
        Ok(Opened { chat: key, loaded: false, turns, last_turn })
    }
}

#[tauri::command]
pub async fn chat_new(state: State<'_, Arc<Chats>>) -> Result<NewChat, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || chats.new_chat(since)).await
}

#[tauri::command]
pub async fn chat_list(state: State<'_, Arc<Chats>>, cursor: Option<String>) -> Result<ChatPage, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || chats.list(cursor.as_deref(), since)).await
}

#[tauri::command]
pub async fn chat_open(state: State<'_, Arc<Chats>>, chat: String) -> Result<Opened, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || chats.open(&chat, since)).await
}

#[tauri::command]
pub async fn chat_send<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, chat: String, text: String) -> Result<Answer, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    let entry = chats.entry(&chat).ok_or_else(|| not_open().in_chat(&chat))?;
    let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
    work(move || {
        let result = chats.conversation(&entry, since).and_then(|conv| {
            entry.sent.store(true, Ordering::SeqCst);
            conv.send_turn(turn, &text, DEFAULT_TIMEOUT, |p| {
                let _ = app.emit(PIECE, PiecePayload { chat: chat.clone(), turn, item: p.item.clone(), text: p.text.clone() });
            })
        });
        let result = result.map(|parts| Answer::new(turn, parts));
        match &result {
            Ok(a) => drop(app.emit(DONE, DonePayload { chat: chat.clone(), turn, text: a.text.clone(), parts: a.parts.clone() })),
            Err(CodexError::Busy) => {}
            Err(e) => drop(app.emit(ERROR, ErrorPayload::from(e).in_turn(turn).in_chat(&chat))),
        }
        result.map_err(|e| ErrorPayload::from(&e).in_turn(turn).in_chat(&chat))
    })
    .await
    .map_err(|e| if e.kind == "internal" { e.in_turn(turn) } else { e })
}

/// Adds `text` to `turn`, the `chat_send` turn the screen means, if it is the one running now in that chat (Codex
/// `turn/steer`); any other turn is `not_running`, so a steer that started late never joins the next turn. Resolves
/// once Codex shows it in the turn. Emits no event: the turn's own `chat_send` still decides how the turn ends.
#[tauri::command]
pub async fn chat_steer(state: State<'_, Arc<Chats>>, chat: String, text: String, turn: u64) -> Result<Steered, ErrorPayload> {
    let entry = chats(&state).entry(&chat).ok_or_else(not_open)?;
    let Some(conv) = entry.live() else { return Err(ErrorPayload::from(&CodexError::NotRunning)) };
    work(move || conv.steer(turn, &text, STEER_TIMEOUT).map(|s| Steered { turn: s.turn, after: s.after }).map_err(|e| ErrorPayload::from(&e))).await
}

#[tauri::command]
pub fn chat_stop(state: State<'_, Arc<Chats>>, chat: String) -> Result<(), ErrorPayload> {
    let entry = chats(&state).entry(&chat).ok_or_else(not_open)?;
    if let Some(conv) = entry.live() {
        conv.stop();
    }
    Ok(())
}

/// The screen dropped this chat's turns (it keeps a few chats only): Codex need not keep it loaded. A chat that is
/// answering stays open.
#[tauri::command]
pub fn chat_release(state: State<'_, Arc<Chats>>, chat: String) {
    chats(&state).release(&chat);
}

impl Chats {
    fn release(&self, chat: &str) {
        let Some(entry) = self.entry(chat) else { return };
        let mut conv = entry.conv.lock().unwrap();
        if conv.as_ref().is_some_and(|(c, _)| c.running()) {
            return;
        }
        // its own opening only: the route goes and Codex is told only if that route is still this one's
        if let Some((c, _)) = conv.take() {
            c.close();
        }
    }
}

#[tauri::command]
pub fn chat_close(state: State<'_, Arc<Chats>>) {
    state.close();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{Fake, HubFake, SHORT, hub_seed_id};
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};
    use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
    use tauri::{Listener, Manager};

    type Events = Arc<Mutex<Vec<(&'static str, Value)>>>;

    fn invoke(webview: &tauri::WebviewWindow<MockRuntime>, cmd: &str, body: Value) -> Result<Value, Value> {
        let request = tauri::webview::InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: tauri::ipc::InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.into(),
        };
        tauri::test::get_ipc_response(webview, request).map(|b| b.deserialize::<Value>().unwrap())
    }

    fn wait_for(events: &Events, what: impl Fn(&[(&'static str, Value)]) -> bool) {
        let until = Instant::now() + SHORT;
        while !what(&events.lock().unwrap()) {
            assert!(Instant::now() < until, "timed out waiting for events: {:?}", events.lock().unwrap());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// An app with the chats folder in its own temp folder (removed on drop)
    struct TestApp {
        app: tauri::App<MockRuntime>,
        webview: tauri::WebviewWindow<MockRuntime>,
        events: Events,
        data: PathBuf,
    }

    impl TestApp {
        fn new(program: &str) -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let data = std::env::temp_dir().join(format!("aw-chats-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            std::fs::create_dir_all(&data).unwrap();
            let app = crate::app_in(mock_builder(), program, data.join("chats")).build(mock_context(noop_assets())).unwrap();
            let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
            let events: Events = Default::default();
            for name in [PIECE, DONE, ERROR] {
                let events = events.clone();
                app.listen_any(name, move |e| events.lock().unwrap().push((name, serde_json::from_str(e.payload()).unwrap())));
            }
            Self { app, webview, events, data }
        }

        fn call(&self, cmd: &str, body: Value) -> Result<Value, Value> {
            invoke(&self.webview, cmd, body)
        }

        fn new_chat(&self) -> String {
            self.call("chat_new", json!({})).unwrap()["chat"].as_str().unwrap().to_owned()
        }

        fn send_in_background(&self, chat: &str, text: &str) -> std::thread::JoinHandle<Result<Value, Value>> {
            let (webview, body) = (self.webview.clone(), json!({ "chat": chat, "text": text }));
            std::thread::spawn(move || invoke(&webview, "chat_send", body))
        }
    }

    impl Drop for TestApp {
        fn drop(&mut self) {
            self.app.state::<Arc<Chats>>().close();
            let _ = std::fs::remove_dir_all(&self.data);
        }
    }

    #[test]
    fn two_chats_answer_at_once_and_every_event_names_its_chat() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&fake.program());
        assert_eq!(t.call("chat_send", json!({ "chat": hub_seed_id(0), "text": "hi" })).unwrap_err()["kind"], "not_open");
        let (a, b) = (t.new_chat(), t.new_chat());
        let (sa, sb) = (t.send_in_background(&a, "question A"), t.send_in_background(&b, "question B"));
        let (ra, rb) = (sa.join().unwrap().unwrap(), sb.join().unwrap().unwrap());
        assert_eq!((ra["turn"].as_u64(), rb["turn"].as_u64()), (Some(1), Some(1)), "each chat numbers its own turns");
        wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == DONE).count() == 2);
        let seen = t.events.lock().unwrap().clone();
        for (chat, answer) in [(&a, &ra), (&b, &rb)] {
            // as a set: Tauri hands an event to a Rust listener later when another thread is emitting at that moment
            // (listener.rs emit_filter try_lock), so this test listener may see two chats' pieces swapped
            let mut mine: Vec<&str> = seen.iter().filter(|(n, p)| *n == PIECE && p["chat"] == **chat).map(|(_, p)| p["text"].as_str().unwrap().trim()).collect();
            let mut want: Vec<&str> = answer["text"].as_str().unwrap().split(' ').collect();
            mine.sort_unstable();
            want.sort_unstable();
            assert_eq!(mine, want);
            assert!(seen.iter().any(|(n, p)| *n == DONE && p["chat"] == **chat && p["turn"] == 1));
        }
        // both are saved now, newest first, titled by their first question
        let page = t.call("chat_list", json!({})).unwrap();
        let titles: Vec<&str> = page["chats"].as_array().unwrap().iter().map(|c| c["title"].as_str().unwrap()).collect();
        assert_eq!(titles, ["question B", "question A"]);
        assert_eq!(page["next"], Value::Null);
        assert_eq!(t.call("chat_close", json!({})), Ok(Value::Null));
        fake.assert_no_process();
    }

    #[test]
    fn busy_stop_and_the_turn_after_stay_in_their_own_chat() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&fake.program());
        let (a, b) = (t.new_chat(), t.new_chat());
        let slow = t.send_in_background(&a, "slow please");
        wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == PIECE && p["chat"] == a.as_str()));
        let busy = t.call("chat_send", json!({ "chat": a, "text": "me too" })).unwrap_err();
        assert_eq!((&busy["kind"], &busy["turn"]), (&json!("busy"), &json!(2)));
        // the other chat answers meanwhile
        assert_eq!(t.call("chat_send", json!({ "chat": b, "text": "in B" })).unwrap()["turn"], 1);
        assert_eq!(t.call("chat_stop", json!({ "chat": a })), Ok(Value::Null));
        let stopped = slow.join().unwrap().unwrap_err();
        assert_eq!((&stopped["kind"], &stopped["turn"], &stopped["chat"]), (&json!("stopped"), &json!(1), &json!(a)));
        assert_eq!(t.call("chat_send", json!({ "chat": a, "text": "again" })).unwrap()["turn"], 3);
        let seen = t.events.lock().unwrap().clone();
        let errors: Vec<_> = seen.iter().filter(|(n, _)| *n == ERROR).map(|(_, p)| (p["kind"].clone(), p["chat"].clone())).collect();
        assert_eq!(errors, [(json!("stopped"), json!(a))], "busy is only returned; stop is emitted in its chat");
    }

    #[test]
    fn a_chats_folder_that_is_not_empty_stops_before_codex_starts() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&fake.program());
        let folder = t.data.join("chats");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("left-over.txt"), "x").unwrap();
        for (cmd, body) in [("chat_new", json!({})), ("chat_list", json!({})), ("chat_open", json!({ "chat": hub_seed_id(0) }))] {
            let err = t.call(cmd, body).unwrap_err();
            assert_eq!(err["kind"], "unsafe_folder", "{cmd}");
            let real = std::fs::canonicalize(&folder).unwrap();
            assert_eq!(err["path"], real.to_string_lossy().as_ref());
            assert!(err["message"].as_str().unwrap().contains("move the files"));
        }
        assert!(fake.methods().is_empty(), "no thread/* (nor anything else) was sent: {:?}", fake.methods());
    }

    #[test]
    fn opening_saved_chats_checks_the_id_and_who_owns_it() {
        let fake = HubFake::new("ok", (120, 2), &[]);
        let t = TestApp::new(&fake.program());
        let oldest = hub_seed_id(0);
        let opened = t.call("chat_open", json!({ "chat": oldest })).unwrap();
        assert_eq!(opened["loaded"], false);
        assert_eq!(opened["turns"][0]["items"], json!([{ "kind": "user", "text": "seeded question 0" }, { "kind": "answer", "text": "seeded answer 0" }]));
        assert_eq!(t.call("chat_open", json!({ "chat": oldest })).unwrap()["loaded"], true, "open already: the screen has its turns");
        assert_eq!(t.call("chat_send", json!({ "chat": oldest, "text": "and now?" })).unwrap()["turn"], 1);
        assert_eq!(t.call("chat_open", json!({ "chat": hub_seed_id(121) })).unwrap_err()["kind"], "not_ours");
        assert_eq!(t.call("chat_open", json!({ "chat": "../../etc/passwd" })).unwrap_err()["kind"], "bad_id");
        assert_eq!(fake.methods().iter().filter(|m| *m == "thread/resume").count(), 1);
        // a chat the screen never opened cannot be sent to, steered or stopped
        let cli = hub_seed_id(120);
        assert_eq!(t.call("chat_send", json!({ "chat": cli, "text": "x" })).unwrap_err()["kind"], "not_open");
        assert_eq!(t.call("chat_steer", json!({ "chat": cli, "text": "x", "turn": 1 })).unwrap_err()["kind"], "not_open");
        assert_eq!(t.call("chat_stop", json!({ "chat": cli })).unwrap_err()["kind"], "not_open");
    }

    #[test]
    fn after_codex_dies_the_next_send_starts_it_again_and_the_chat_goes_on() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&fake.program());
        let (a, fresh) = (t.new_chat(), t.new_chat());
        assert!(t.call("chat_send", json!({ "chat": a, "text": "first" })).is_ok());
        let died = t.call("chat_send", json!({ "chat": a, "text": "crash now" })).unwrap_err();
        assert_eq!((&died["kind"], &died["turn"]), (&json!("process_died"), &json!(2)));
        wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == ERROR && p["kind"] == "process_died" && p["chat"] == a.as_str()));
        // the next send restarts Codex and resumes the chat first
        assert_eq!(t.call("chat_send", json!({ "chat": a, "text": "after the restart" })).unwrap()["turn"], 3);
        assert_eq!(fake.methods().iter().filter(|m| *m == "initialize").count(), 2);
        // a new chat that had no message (Codex never saved it) still works, under the id the screen knows
        assert!(t.call("chat_send", json!({ "chat": fresh, "text": "hello from the fresh one" })).is_ok());
        let page = t.call("chat_list", json!({})).unwrap();
        let ids: Vec<&str> = page["chats"].as_array().unwrap().iter().map(|c| c["chat"].as_str().unwrap()).collect();
        assert_eq!(ids, [fresh.as_str(), a.as_str()]);
        fake.assert_no_process_but_one();
    }

    #[test]
    fn chat_steer_joins_the_running_send_of_its_chat_only() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&fake.program());
        let (a, b) = (t.new_chat(), t.new_chat());
        assert_eq!(t.call("chat_steer", json!({ "chat": a, "text": "hi", "turn": 1 })).unwrap_err()["kind"], "not_running");
        let slow = t.send_in_background(&a, "slow please");
        wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == PIECE && p["chat"] == a.as_str()));
        assert_eq!(t.call("chat_steer", json!({ "chat": b, "text": "wrong chat", "turn": 1 })).unwrap_err()["kind"], "not_running");
        assert_eq!(t.call("chat_steer", json!({ "chat": a, "text": "go left", "turn": 2 })).unwrap_err()["kind"], "not_running");
        let steered = t.call("chat_steer", json!({ "chat": a, "text": "go left", "turn": 1 })).unwrap();
        assert_eq!(steered, json!({ "turn": 1, "after": 1 }));
        let answer = slow.join().unwrap().unwrap();
        assert_eq!(answer["parts"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn release_tells_codex_and_the_chat_opens_again_later() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&fake.program());
        let a = t.new_chat();
        assert!(t.call("chat_send", json!({ "chat": a, "text": "keep me" })).is_ok());
        assert_eq!(t.call("chat_release", json!({ "chat": a })), Ok(Value::Null));
        fake.wait_for_method("thread/unsubscribe");
        let opened = t.call("chat_open", json!({ "chat": a })).unwrap();
        assert_eq!((opened["loaded"].clone(), opened["turns"].as_array().unwrap().len()), (json!(false), 1));
        assert_eq!(opened["lastTurn"], 1, "the screen numbers on from the chat's last turn");
        assert_eq!(t.call("chat_send", json!({ "chat": a, "text": "still here" })).unwrap()["turn"], 2);
    }

    #[test]
    fn close_while_starting_stops_the_process() {
        // the S4 fake: its config has one MCP server, so a start runs Codex twice
        let fake = Fake::new("slow_start");
        let t = TestApp::new(&fake.program());
        let starting = {
            let webview = t.webview.clone();
            std::thread::spawn(move || invoke(&webview, "chat_new", json!({})))
        };
        fake.wait_started();
        assert_eq!(t.call("chat_close", json!({})), Ok(Value::Null));
        assert_eq!(fake.running(), 0, "close returned with the starting process alive");
        assert_eq!(starting.join().unwrap().unwrap_err()["kind"], "closed");
        // and during the restart after the MCP check
        let starting = {
            let webview = t.webview.clone();
            std::thread::spawn(move || invoke(&webview, "chat_new", json!({})))
        };
        fake.wait_until(|| fake.start_count() == 3);
        t.app.state::<Arc<Chats>>().close();
        assert_eq!(fake.running(), 0);
        assert_eq!(starting.join().unwrap().unwrap_err()["kind"], "closed");
        assert_eq!(fake.started().len(), 3, "a process was started after close");
    }

    /// `Chats` on its own (no window), with its folder in a temp folder removed on drop
    struct Bare {
        chats: Arc<Chats>,
        data: PathBuf,
    }
    impl Bare {
        fn new(fake: &HubFake) -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let data = std::env::temp_dir().join(format!("aw-bare-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            std::fs::create_dir_all(&data).unwrap();
            Self { chats: Arc::new(Chats::new(&fake.program(), data.join("chats"))), data }
        }
    }
    impl Drop for Bare {
        fn drop(&mut self) {
            self.chats.close();
            let _ = std::fs::remove_dir_all(&self.data);
        }
    }
    fn idle(chats: &Chats) -> bool {
        matches!(*chats.hub.lock().unwrap(), Slot::Empty)
    }

    #[test]
    fn a_link_for_the_chats_folder_stops_every_command_before_codex_starts() {
        use std::os::unix::fs::{DirBuilderExt, symlink};
        let fake = HubFake::new("ok", (1, 0), &[]);
        let t = TestApp::new(&fake.program());
        let target = t.data.join("elsewhere");
        std::fs::DirBuilder::new().mode(0o700).create(&target).unwrap();
        symlink(&target, t.data.join("chats")).unwrap();
        for (cmd, body) in [("chat_new", json!({})), ("chat_list", json!({})), ("chat_open", json!({ "chat": hub_seed_id(0) }))] {
            assert_eq!(t.call(cmd, body).unwrap_err()["kind"], "unsafe_folder", "{cmd}");
        }
        assert!(fake.methods().is_empty(), "Codex never started: {:?}", fake.methods());
        fake.assert_no_process();
    }

    #[test]
    fn a_close_before_a_command_starts_codex_wins_also_for_a_command_that_waited() {
        let fake = HubFake::new("ok", (1, 0), &[]);
        let b = Bare::new(&fake);
        // came in, then the window closed before its worker ran
        let since = b.chats.epoch();
        b.chats.close();
        assert_eq!(b.chats.new_chat(since).unwrap_err().kind, "closed");
        assert_eq!(b.chats.list(None, since).unwrap_err().kind, "closed");
        assert_eq!(b.chats.open(&hub_seed_id(0), since).unwrap_err().kind, "closed");
        // came in, waited behind another start, and the close came meanwhile
        let since = b.chats.epoch();
        let held = b.chats.opening.lock().unwrap();
        let waiting = {
            let chats = b.chats.clone();
            std::thread::spawn(move || chats.new_chat(since).map(|n| n.chat))
        };
        std::thread::sleep(Duration::from_millis(50));
        b.chats.close();
        drop(held);
        assert_eq!(waiting.join().unwrap().unwrap_err().kind, "closed");
        assert!(idle(&b.chats));
        assert!(fake.methods().is_empty(), "nothing started after the close: {:?}", fake.methods());
        fake.assert_no_process();
        // a command that comes in after the close starts Codex as usual
        assert!(b.chats.new_chat(b.chats.epoch()).is_ok());
    }

    #[test]
    fn one_saved_chat_opened_many_times_at_once_is_resumed_once_and_still_answers() {
        let fake = HubFake::new("ok", (2, 0), &[]);
        let b = Bare::new(&fake);
        let id = hub_seed_id(0);
        // a key whose thread is the second seeded one (a chat that stands in for another): its id opens the same thread
        b.chats.chats.lock().unwrap().insert("stand-in".into(), Entry::new(&hub_seed_id(1), None));
        let since = b.chats.epoch();
        let opens: Vec<_> = [&id, &id, &id, &hub_seed_id(1), "stand-in", &id]
            .into_iter()
            .map(|c| {
                let (chats, c) = (b.chats.clone(), c.to_owned());
                std::thread::spawn(move || chats.open(&c, since))
            })
            .collect();
        let opened: Vec<Opened> = opens.into_iter().map(|h| h.join().unwrap().unwrap()).collect();
        assert_eq!(opened.iter().filter(|o| o.chat == id && !o.loaded).count(), 1, "{opened:?}");
        assert_eq!(opened.iter().filter(|o| o.chat == "stand-in" && !o.loaded).count(), 1, "{opened:?}");
        assert!(opened.iter().all(|o| o.chat == id || o.chat == "stand-in"), "an alias opens under the key the screen knows");
        let resumes = fake.methods().iter().filter(|m| *m == "thread/resume").count();
        assert_eq!(resumes, 2, "each thread resumed once");
        for key in [id.as_str(), "stand-in"] {
            let entry = b.chats.entry(key).unwrap();
            let conv = b.chats.conversation(&entry, since).unwrap();
            assert!(!conv.send_turn(1, "still here?", SHORT, |_| {}).unwrap().is_empty(), "{key} has its route");
        }
        assert!(b.chats.hub(since).unwrap().alive());
    }

    /// Starts `text` in `chat` on a worker, for a command that came in at `since`
    fn send_on(chats: &Arc<Chats>, chat: &str, since: u64, label: u64, text: &'static str, timeout: Duration) -> std::thread::JoinHandle<Result<Vec<String>, CodexError>> {
        let (chats, chat) = (chats.clone(), chat.to_owned());
        std::thread::spawn(move || {
            let entry = chats.entry(&chat).unwrap();
            chats.conversation(&entry, since).and_then(|c| c.send_turn(label, text, timeout, |_| {}))
        })
    }

    fn wait_running(chats: &Chats, keys: &[&str]) {
        let until = Instant::now() + SHORT;
        while !keys.iter().all(|k| chats.entry(k).unwrap().live().is_some_and(|c| c.running())) {
            assert!(Instant::now() < until, "never started");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(100)); // turn/start answered: the turns have ids
    }

    #[test]
    fn a_stop_stays_stopping_until_codex_confirms_and_no_turn_starts_in_that_chat_meanwhile() {
        // Codex 0.169.0 goes on with a turn after thread/unsubscribe, and steers a turn/start into the active turn
        // (the fake does both), so the chat must wait for Codex's own end of the turn (Security, #53)
        let fake = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        let (a, other) = (b.chats.new_chat(since).unwrap().chat, b.chats.new_chat(since).unwrap().chat);
        let (deaf, slow) = (send_on(&b.chats, &a, since, 1, "deaf to stop", SHORT), send_on(&b.chats, &other, since, 1, "slow answer", SHORT));
        wait_running(&b.chats, &[&a, &other]);
        let conv = |chat: &str| b.chats.entry(chat).unwrap().live().unwrap();
        let starts = || fake.methods().iter().filter(|m| *m == "turn/start").count();
        let stopped_at = Instant::now();
        conv(&a).stop();
        std::thread::sleep(Duration::from_millis(1_200));
        assert!(!deaf.is_finished(), "reported before Codex confirmed");
        assert!(conv(&a).running(), "still stopping");
        let before = starts();
        assert!(matches!(conv(&a).send_turn(2, "too soon", SHORT, |_| {}), Err(CodexError::Busy)), "no turn while stopping");
        assert_eq!(starts(), before, "no turn/start went out (Codex would steer it into the old turn)");
        assert!(matches!(deaf.join().unwrap(), Err(CodexError::Stopped)), "Codex confirmed: stopped");
        assert!(stopped_at.elapsed() >= Duration::from_millis(1_400), "{:?}", stopped_at.elapsed());
        // the process and the other chat went on; nothing was cut off or unsubscribed
        assert!(b.chats.hub(since).unwrap().alive());
        assert!(conv(&other).running(), "the other chat still answers");
        assert!(!fake.methods().contains(&"thread/unsubscribe".to_owned()));
        conv(&other).stop();
        assert!(matches!(slow.join().unwrap(), Err(CodexError::Stopped)));
        assert!(!send_on(&b.chats, &a, since, 3, "are you back?", SHORT).join().unwrap().unwrap().is_empty());
        fake.assert_no_process_but_one();
    }

    #[test]
    fn a_stop_codex_never_confirms_stops_the_shared_process_after_the_wait_and_every_running_chat_sees_codex_die() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        let (a, other) = (b.chats.new_chat(since).unwrap().chat, b.chats.new_chat(since).unwrap().chat);
        // a's own timeout comes first: the wait after Stop still runs to its end
        let (numb, slow) = (send_on(&b.chats, &a, since, 1, "numb to stop", Duration::from_secs(1)), send_on(&b.chats, &other, since, 1, "slow answer", SHORT));
        wait_running(&b.chats, &[&a, &other]);
        let stopped_at = Instant::now();
        b.chats.entry(&a).unwrap().live().unwrap().stop();
        let numb = numb.join().unwrap();
        assert!(matches!(numb, Err(CodexError::ProcessDied)), "never stopped, never a timeout: {numb:?}");
        assert!(stopped_at.elapsed() >= Duration::from_millis(2_900), "waited for the full stop wait: {:?}", stopped_at.elapsed());
        let slow = slow.join().unwrap();
        assert!(matches!(slow, Err(CodexError::ProcessDied)), "the other chat sees Codex die too: {slow:?}");
        fake.assert_no_process();
        // the next use starts Codex again and resumes the chat
        assert!(send_on(&b.chats, &a, since, 2, "again", SHORT).join().unwrap().is_ok());
    }

    #[test]
    fn a_request_codex_never_answers_stops_the_shared_process_and_every_chat_sees_codex_die() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        let (a, other) = (b.chats.new_chat(since).unwrap().chat, b.chats.new_chat(since).unwrap().chat);
        let slow = send_on(&b.chats, &other, since, 1, "slow answer", SHORT);
        wait_running(&b.chats, &[&other]);
        let mute = send_on(&b.chats, &a, since, 1, "mute please", Duration::from_millis(600)).join().unwrap();
        assert!(matches!(mute, Err(CodexError::ProcessDied)), "the chat that waited sees Codex die as the others do: {mute:?}");
        let slow = slow.join().unwrap();
        assert!(matches!(slow, Err(CodexError::ProcessDied)), "the other chat sees Codex die: {slow:?}");
        fake.assert_no_process();
        assert!(send_on(&b.chats, &other, since, 2, "again", SHORT).join().unwrap().is_ok());
    }

    #[test]
    fn a_send_from_before_a_close_never_goes_out_in_the_hub_opened_after_it() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&fake);
        let old = b.chats.epoch();
        let a = b.chats.new_chat(old).unwrap().chat;
        assert!(send_on(&b.chats, &a, old, 1, "saved", SHORT).join().unwrap().is_ok());
        // a chat_send came in (epoch `old`); its worker has not run yet. The window closes, a new hub opens a.
        b.chats.close();
        let new = b.chats.epoch();
        assert!(b.chats.open(&a, new).is_ok());
        let entry = b.chats.entry(&a).unwrap();
        assert!(entry.live().is_some(), "a is open in the new hub");
        let starts = || fake.methods().iter().filter(|m| *m == "turn/start").count();
        let before = starts();
        // the old worker goes on now: both ways to its conversation refuse it
        assert!(matches!(b.chats.conversation(&entry, old), Err(CodexError::Closed)));
        assert_eq!(b.chats.open(&a, old).unwrap_err().kind, "closed");
        assert!(matches!(send_on(&b.chats, &a, old, 2, "old text", SHORT).join().unwrap(), Err(CodexError::Closed)));
        assert_eq!(starts(), before, "no turn/start from before the close");
        // a send that came in after the close goes out
        assert!(send_on(&b.chats, &a, new, 3, "new text", SHORT).join().unwrap().is_ok());
    }

    /// xorshift: a fixed seed gives the same choices (the seed is in every message)
    fn rng(seed: u64) -> impl FnMut(u64) -> u64 {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        move |n| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        }
    }

    /// One random command (by `pick`) on `chats`, noted `since` when it came in
    fn random_command(chats: &Chats, pick: u64, since: u64) {
        let key = |i: u64| if i == 3 { "stand-in".to_owned() } else { hub_seed_id(i.into()) };
        let chat = key(pick / 8 % 4);
        match pick % 8 {
            0 => drop(chats.new_chat(since)),
            1 => drop(chats.list(None, since)),
            2..=5 => drop(chats.open(&chat, since)), // opens most: two threads opening one chat is the risky order
            6 => chats.release(&chat),
            _ => {
                if let Some(entry) = chats.entry(&chat) {
                    let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
                    drop(chats.conversation(&entry, since).and_then(|c| c.send_turn(turn, "hi", SHORT, |_| {})));
                }
            }
        }
    }

    #[test]
    fn seeded_orders_of_start_open_release_send_and_close_across_threads() {
        let runs: u64 = std::env::var("S8_RUST_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
        for seed in 0..runs {
            let fake = HubFake::new("ok", (3, 0), &[]);
            let b = Bare::new(&fake);
            b.chats.chats.lock().unwrap().insert("stand-in".into(), Entry::new(&hub_seed_id(2), None));
            let mut r = rng(seed + 1);
            // 1: commands from 6 threads at once, in a random order with random gaps
            let plans: Vec<Vec<(u64, u64)>> = (0..6).map(|_| (0..6).map(|_| (r(1_000), r(3))).collect()).collect();
            let go = Arc::new(std::sync::Barrier::new(6));
            let threads: Vec<_> = plans
                .into_iter()
                .map(|plan| {
                    let (chats, go) = (b.chats.clone(), go.clone());
                    std::thread::spawn(move || {
                        go.wait(); // all at once
                        for (pick, gap) in plan {
                            std::thread::sleep(Duration::from_millis(gap));
                            random_command(&chats, pick, chats.epoch());
                        }
                    })
                })
                .collect();
            threads.into_iter().for_each(|t| t.join().unwrap());
            // every chat that is open has its route, and the shared hub is still alive
            let since = b.chats.epoch();
            let open: Vec<(String, Arc<Entry>)> = b.chats.chats.lock().unwrap().iter().map(|(k, e)| (k.clone(), e.clone())).collect();
            for (key, entry) in open {
                if let Some(conv) = entry.live() {
                    let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
                    assert!(conv.send_turn(turn, "check", SHORT, |_| {}).is_ok(), "seed {seed}: {key} lost its route");
                }
            }
            assert!(b.chats.hub(since).unwrap().alive(), "seed {seed}: the hub was closed by a broken chat");
            fake.assert_no_process_but_one();
            // 2: commands while the window closes. A command that came in before the close never leaves Codex running.
            let stop = Arc::new(AtomicBool::new(false));
            let plans: Vec<Vec<(u64, u64)>> = (0..3).map(|_| (0..6).map(|_| (r(1_000), r(20))).collect()).collect();
            let close_at = r(60);
            let mut threads: Vec<_> = plans
                .into_iter()
                .map(|plan| {
                    let (chats, stop) = (b.chats.clone(), stop.clone());
                    std::thread::spawn(move || {
                        for (pick, gap) in plan {
                            std::thread::sleep(Duration::from_millis(gap));
                            let since = chats.epoch(); // noted first, then the stop flag (the closer sets it first)
                            if stop.load(Ordering::SeqCst) {
                                return;
                            }
                            random_command(&chats, pick, since);
                        }
                    })
                })
                .collect();
            threads.push({
                let (chats, stop) = (b.chats.clone(), stop.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(close_at));
                    stop.store(true, Ordering::SeqCst);
                    chats.close();
                })
            });
            threads.into_iter().for_each(|t| t.join().unwrap());
            assert!(idle(&b.chats), "seed {seed}: a command started Codex after the close");
            fake.assert_no_process();
            // 3: commands that came in before a close run on while a new hub opens and is used: none of them is
            // served by the new hub (each fails `closed`), whatever the order
            let stale = b.chats.epoch();
            b.chats.close();
            let plans: Vec<Vec<(u64, u64, bool)>> = (0..4).map(|_| (0..6).map(|_| (r(1_000), r(15), r(2) == 0)).collect()).collect();
            let threads: Vec<_> = plans
                .into_iter()
                .map(|plan| {
                    let chats = b.chats.clone();
                    std::thread::spawn(move || {
                        for (pick, gap, old) in plan {
                            std::thread::sleep(Duration::from_millis(gap));
                            if !old {
                                random_command(&chats, pick, chats.epoch());
                                continue;
                            }
                            let chat = if pick % 4 == 3 { "stand-in".to_owned() } else { hub_seed_id((pick % 4).into()) };
                            let entry = chats.entry(&chat);
                            let sent = entry.map(|e| chats.conversation(&e, stale).and_then(|c| c.send_turn(99, "from before the close", SHORT, |_| {})));
                            assert!(matches!(sent, None | Some(Err(CodexError::Closed))), "seed {seed}: a send from before the close went out: {sent:?}");
                            assert_eq!(chats.open(&chat, stale).map(|o| o.chat).map_err(|e| e.kind), Err("closed"), "seed {seed}");
                        }
                    })
                })
                .collect();
            threads.into_iter().for_each(|t| t.join().unwrap());
            b.chats.close();
            fake.assert_no_process();
        }
    }

    #[test]
    fn error_payloads_are_stable_and_carry_no_codex_text() {
        let p = ErrorPayload::from(&CodexError::TurnFailed { reason: "usageLimitExceeded".into() });
        assert_eq!(serde_json::to_value(&p).unwrap(), json!({ "kind": "turn_failed", "message": "Codex could not answer (usageLimitExceeded)" }));
        assert_eq!(serde_json::to_value(p.in_turn(7).in_chat("c")).unwrap(), json!({ "kind": "turn_failed", "message": "Codex could not answer (usageLimitExceeded)", "turn": 7, "chat": "c" }));
        let folder = ErrorPayload::from(&CodexError::UnsafeFolder("/x/chats".into()));
        assert_eq!((folder.kind, folder.path.as_deref()), ("unsafe_folder", Some("/x/chats")));
        for (e, kind) in [(CodexError::Busy, "busy"), (CodexError::NotRunning, "not_running"), (CodexError::Stopping, "stopping"), (CodexError::BadId, "bad_id"), (CodexError::NotOurs, "not_ours"), (CodexError::Missing, "missing")] {
            assert_eq!(ErrorPayload::from(&e).kind, kind);
        }
        let piece = PiecePayload { chat: "c".into(), turn: 7, item: "m1".into(), text: "Hi".into() };
        assert_eq!(serde_json::to_value(piece).unwrap(), json!({ "chat": "c", "turn": 7, "item": "m1", "text": "Hi" }));
    }
}
