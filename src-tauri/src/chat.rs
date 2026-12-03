//! Tauri commands for one chat with Codex (the S4 screen calls these), and the events they send.
//!
//! - `chat_start`: starts Codex and opens a thread (closes an earlier chat, or cancels an earlier start, first)
//! - `chat_send { text }`: one turn; resolves with the full answer ([`Answer`]), and on the way emits
//!   `chat://piece` ([`PiecePayload`]), then `chat://done` ([`DonePayload`]) or `chat://error` ([`ErrorPayload`]).
//!   Each send gets the next turn number (1, 2, …); its result, its error and all its events carry it, so the
//!   screen can drop an event of an ended turn that arrives late (events and command results travel apart).
//! - `chat_steer { text, turn }`: adds text to that turn while it runs (Codex `turn/steer`); resolves `{ turn }` once Codex
//!   shows it ([`Steered`]); kinds `not_running` (no turn, or it ended first) and `stopping`; emits nothing
//! - `chat_stop`: ends the running turn (its `chat_send` fails with kind `stopped`); the chat goes on
//! - `chat_close`: stops the Codex process, also one still starting (that `chat_start` fails with kind `closed`)
//!
//! Every command error is an [`ErrorPayload`]. A `busy` error is only returned, not emitted, because the
//! turn that is running keeps sending its own events.

use crate::codex::{CodexError, Conversation, DEFAULT_TIMEOUT, STEER_TIMEOUT, StartHandle};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Runtime, State};

pub const PIECE: &str = "chat://piece";
pub const DONE: &str = "chat://done";
pub const ERROR: &str = "chat://error";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PiecePayload {
    pub turn: u64,
    /// Changes when Codex starts another message in the same turn
    pub item: String,
    pub text: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DonePayload {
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

/// `kind` is stable (see [`CodexError::kind`], plus `not_started`); `message` is for people and never holds Codex text.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ErrorPayload {
    pub kind: &'static str,
    pub message: String,
    /// The `chat_send` turn this error ended; absent for other commands
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<u64>,
}

impl From<&CodexError> for ErrorPayload {
    fn from(e: &CodexError) -> Self {
        Self { kind: e.kind(), message: e.to_string(), turn: None }
    }
}

impl ErrorPayload {
    fn in_turn(self, turn: u64) -> Self {
        Self { turn: Some(turn), ..self }
    }
}

fn not_started() -> ErrorPayload {
    ErrorPayload { kind: "not_started", message: "start a chat first".into(), turn: None }
}

fn worker_failed() -> ErrorPayload {
    ErrorPayload { kind: "internal", message: "the chat worker stopped unexpectedly".into(), turn: None }
}

/// The app's one chat (several at once is out of scope).
pub struct Chat {
    program: String,
    current: Mutex<Slot>,
    /// The last turn number given to a `chat_send`
    turns: AtomicU64,
}

/// The chat is set to `Starting` before Codex is started, so `chat_close`, app exit or a newer
/// `chat_start` can always find the process and stop it, even mid-start.
enum Slot {
    Empty,
    Starting(Arc<StartHandle>),
    Ready(Arc<Conversation>),
}

impl Slot {
    /// Stops whatever the slot held: closes a chat, or cancels a start (killing its process).
    fn end(self) {
        match self {
            Slot::Ready(chat) => chat.close(),
            Slot::Starting(start) => start.cancel(),
            Slot::Empty => {}
        }
    }
}

impl Chat {
    /// `program` is the Codex executable ("codex" in the app; a fake in tests)
    pub fn new(program: &str) -> Self {
        Self { program: program.into(), current: Mutex::new(Slot::Empty), turns: AtomicU64::new(0) }
    }

    fn current(&self) -> Result<Arc<Conversation>, ErrorPayload> {
        match &*self.current.lock().unwrap() {
            Slot::Ready(chat) => Ok(chat.clone()),
            _ => Err(not_started()),
        }
    }

    /// Stops the Codex process, if any, also one still starting (called when the app exits too).
    pub fn close(&self) {
        let mut slot = self.current.lock().unwrap();
        std::mem::replace(&mut *slot, Slot::Empty).end();
    }
}

#[tauri::command]
pub async fn chat_start(chat: State<'_, Chat>) -> Result<(), ErrorPayload> {
    let handle = Arc::new(StartHandle::default());
    {
        // one chat: an earlier one (or an earlier start) is fully stopped before the new start is published
        let mut slot = chat.current.lock().unwrap();
        std::mem::replace(&mut *slot, Slot::Empty).end();
        *slot = Slot::Starting(handle.clone());
    }
    let (program, start) = (chat.program.clone(), handle.clone());
    let started = tauri::async_runtime::spawn_blocking(move || Conversation::start_cancellable(&program, DEFAULT_TIMEOUT, &start)).await;
    let mut slot = chat.current.lock().unwrap();
    let ours = matches!(&*slot, Slot::Starting(h) if Arc::ptr_eq(h, &handle));
    match started {
        Ok(Ok(started)) if ours => {
            *slot = Slot::Ready(Arc::new(started));
            Ok(())
        }
        Ok(Ok(started)) => {
            drop(slot);
            started.close(); // closed or replaced while it started
            Err(ErrorPayload::from(&CodexError::Closed))
        }
        failed => {
            if ours {
                *slot = Slot::Empty;
            }
            Err(match failed {
                Ok(Err(e)) => ErrorPayload::from(&e),
                _ => worker_failed(),
            })
        }
    }
}

#[tauri::command]
pub async fn chat_send<R: Runtime>(app: AppHandle<R>, chat: State<'_, Chat>, text: String) -> Result<Answer, ErrorPayload> {
    let conversation = chat.current()?;
    let turn = chat.turns.fetch_add(1, Ordering::Relaxed) + 1;
    tauri::async_runtime::spawn_blocking(move || {
        let result = conversation.send_turn(turn, &text, DEFAULT_TIMEOUT, |p| {
            let _ = app.emit(PIECE, PiecePayload { turn, item: p.item.clone(), text: p.text.clone() });
        });
        let result = result.map(|parts| Answer::new(turn, parts));
        match &result {
            Ok(a) => drop(app.emit(DONE, DonePayload { turn, text: a.text.clone(), parts: a.parts.clone() })),
            Err(CodexError::Busy) => {}
            Err(e) => drop(app.emit(ERROR, ErrorPayload::from(e).in_turn(turn))),
        }
        result.map_err(|e| ErrorPayload::from(&e).in_turn(turn))
    })
    .await
    .map_err(|_| worker_failed().in_turn(turn))?
}

/// Adds `text` to `turn`, the `chat_send` turn the screen means, if it is the one running now (Codex `turn/steer`);
/// any other turn is `not_running`, so a steer that started late never joins the next turn. Resolves once Codex shows it in
/// the turn. Emits no event: the turn's own `chat_send` still decides how the turn ends.
#[tauri::command]
pub async fn chat_steer(chat: State<'_, Chat>, text: String, turn: u64) -> Result<Steered, ErrorPayload> {
    let conversation = chat.current()?;
    tauri::async_runtime::spawn_blocking(move || conversation.steer(turn, &text, STEER_TIMEOUT))
        .await
        .map_err(|_| worker_failed())?
        .map(|s| Steered { turn: s.turn, after: s.after })
        .map_err(|e| ErrorPayload::from(&e))
}

#[tauri::command]
pub fn chat_stop(chat: State<'_, Chat>) -> Result<(), ErrorPayload> {
    chat.current()?.stop();
    Ok(())
}

#[tauri::command]
pub fn chat_close(chat: State<'_, Chat>) {
    chat.close();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Fake;
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};
    use tauri::{Listener, Manager};
    use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};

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
        let until = Instant::now() + crate::testkit::SHORT;
        while !what(&events.lock().unwrap()) {
            assert!(Instant::now() < until, "timed out waiting for events: {:?}", events.lock().unwrap());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn commands_and_events_without_a_screen() {
        let fake = Fake::new("ok");
        let app = crate::app(mock_builder(), &fake.program()).build(mock_context(noop_assets())).unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        let events: Events = Default::default();
        for name in [PIECE, DONE, ERROR] {
            let events = events.clone();
            app.listen_any(name, move |e| events.lock().unwrap().push((name, serde_json::from_str(e.payload()).unwrap())));
        }

        let err = invoke(&webview, "chat_send", json!({ "text": "hi" })).unwrap_err();
        assert_eq!(err["kind"], "not_started");
        assert_eq!(invoke(&webview, "chat_start", json!({})), Ok(Value::Null));

        // one turn: pieces, then done with the full text, which is also the command's result.
        // Each send gets the next turn number; the result and every event of that send carry it.
        let answer = invoke(&webview, "chat_send", json!({ "text": "what time is it?" })).unwrap();
        let text = "It is 12:00. command=decline other=error";
        // `text` is the last agent message (as before S7); `parts` are all of them, in order
        let parts = json!(["Let me check.", text]);
        assert_eq!(answer, json!({ "turn": 1, "text": text, "parts": parts }));
        wait_for(&events, |e| e.iter().any(|(n, _)| *n == DONE));
        let seen = std::mem::take(&mut *events.lock().unwrap());
        assert!(seen.iter().all(|(_, p)| p["turn"] == 1), "{seen:?}");
        let streamed: String = seen.iter().filter(|(n, p)| *n == PIECE && p["item"] == "m1").map(|(_, p)| p["text"].as_str().unwrap()).collect();
        assert_eq!(streamed.trim_end(), text);
        assert_eq!(seen.last().unwrap(), &(DONE, json!({ "turn": 1, "text": text, "parts": parts })));

        // a slow turn: a second send is busy (returned, not emitted); stop ends it with a `stopped` error event
        let slow = {
            let webview = webview.clone();
            std::thread::spawn(move || invoke(&webview, "chat_send", json!({ "text": "slow please" })))
        };
        wait_for(&events, |e| e.iter().any(|(n, _)| *n == PIECE));
        let busy = invoke(&webview, "chat_send", json!({ "text": "me too" })).unwrap_err();
        assert_eq!((&busy["kind"], &busy["turn"]), (&json!("busy"), &json!(3))); // a send that never ran still gets its number
        let asked = Instant::now();
        assert_eq!(invoke(&webview, "chat_stop", json!({})), Ok(Value::Null));
        let stopped = slow.join().unwrap().unwrap_err();
        assert_eq!((&stopped["kind"], &stopped["turn"]), (&json!("stopped"), &json!(2)));
        assert!(asked.elapsed() < Duration::from_secs(1));
        wait_for(&events, |e| e.iter().any(|(n, _)| *n == ERROR));
        let seen = std::mem::take(&mut *events.lock().unwrap());
        assert!(seen.iter().all(|(_, p)| p["turn"] == 2), "every event of the slow send is turn 2: {seen:?}");
        let errors: Vec<_> = seen.iter().filter(|(n, _)| *n == ERROR).map(|(_, p)| p["kind"].clone()).collect();
        assert_eq!(errors, [json!("stopped")]);

        // the chat goes on after a stop, in the same thread
        let again = invoke(&webview, "chat_send", json!({ "text": "again" })).unwrap();
        let text = "Turn 3. Before this you said: slow please";
        assert_eq!(again, json!({ "turn": 4, "text": text, "parts": [text] }));
        wait_for(&events, |e| e.iter().any(|(n, _)| *n == DONE));
        assert!(events.lock().unwrap().iter().all(|(_, p)| p["turn"] == 4));

        assert_eq!(invoke(&webview, "chat_close", json!({})), Ok(Value::Null));
        fake.assert_no_process();
        assert_eq!(invoke(&webview, "chat_send", json!({ "text": "x" })).unwrap_err()["kind"], "not_started");
        drop(webview);
        drop(app);
        fake.assert_none_running();
    }

    fn mock_app(fake: &Fake) -> (tauri::App<MockRuntime>, tauri::WebviewWindow<MockRuntime>) {
        let app = crate::app(mock_builder(), &fake.program()).build(mock_context(noop_assets())).unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        (app, webview)
    }

    fn start_in_background(webview: &tauri::WebviewWindow<MockRuntime>) -> std::thread::JoinHandle<Result<Value, Value>> {
        let webview = webview.clone();
        std::thread::spawn(move || invoke(&webview, "chat_start", json!({})))
    }

    #[test]
    fn close_while_starting_stops_the_process_and_no_chat_comes_back() {
        let fake = Fake::new("slow_start");
        let (app, webview) = mock_app(&fake);
        let starting = start_in_background(&webview);
        fake.wait_started();
        assert_eq!(invoke(&webview, "chat_close", json!({})), Ok(Value::Null));
        assert_eq!(fake.running(), 0, "close returned with the starting process alive");
        assert_eq!(starting.join().unwrap().unwrap_err()["kind"], "closed");
        assert_eq!(fake.running(), 0);
        assert_eq!(invoke(&webview, "chat_send", json!({ "text": "hi" })).unwrap_err()["kind"], "not_started");
        // the app's exit path (`Chat::close`) does the same for a start that is still running
        let starting = start_in_background(&webview);
        fake.wait_until(|| fake.start_count() == 2);
        app.state::<Chat>().close();
        assert_eq!(fake.running(), 0);
        assert_eq!(starting.join().unwrap().unwrap_err()["kind"], "closed");
        drop(webview);
        drop(app);
        fake.assert_none_running();
    }

    #[test]
    fn close_during_the_restart_after_the_mcp_check_stops_it() {
        // the fake's config has one MCP server, so a start runs Codex twice: once to read the config, then with it off
        let fake = Fake::new("slow_start");
        let (app, webview) = mock_app(&fake);
        let starting = start_in_background(&webview);
        fake.wait_until(|| fake.start_count() == 2); // the second (restarted) process is up
        assert_eq!(invoke(&webview, "chat_close", json!({})), Ok(Value::Null));
        assert_eq!(fake.running(), 0, "close returned with the restarted process alive");
        assert_eq!(starting.join().unwrap().unwrap_err()["kind"], "closed");
        assert_eq!(fake.started().len(), 2, "a process was started after close");
        assert_eq!(fake.running(), 0);
        drop(webview);
        drop(app);
        fake.assert_none_running();
    }

    #[test]
    fn starts_at_the_same_time_leave_one_chat_and_one_process() {
        let fake = Fake::new("slow_start");
        let (app, webview) = mock_app(&fake);
        let first = start_in_background(&webview);
        fake.wait_started();
        let second = start_in_background(&webview);
        let mut kinds: Vec<_> = [first, second].map(|s| s.join().unwrap().map_or_else(|e| e["kind"].clone(), |_| json!("ok"))).into();
        kinds.sort_by_key(|k| k.to_string());
        assert_eq!(kinds, [json!("closed"), json!("ok")]);
        assert_eq!(fake.running(), 1);
        assert!(invoke(&webview, "chat_send", json!({ "text": "what time is it?" })).is_ok());
        assert_eq!(invoke(&webview, "chat_close", json!({})), Ok(Value::Null));
        assert_eq!(fake.running(), 0);
        drop(webview);
        drop(app);
        fake.assert_none_running();
    }

    #[test]
    fn chat_steer_joins_the_running_send_and_returns_its_turn_number() {
        let fake = Fake::new("ok");
        let (app, webview) = mock_app(&fake);
        let events: Events = Default::default();
        for name in [PIECE, DONE, ERROR] {
            let events = events.clone();
            app.listen_any(name, move |e| events.lock().unwrap().push((name, serde_json::from_str(e.payload()).unwrap())));
        }
        assert_eq!(invoke(&webview, "chat_steer", json!({ "text": "hi", "turn": 1 })).unwrap_err()["kind"], "not_started");
        assert_eq!(invoke(&webview, "chat_start", json!({})), Ok(Value::Null));
        assert_eq!(invoke(&webview, "chat_steer", json!({ "text": "hi", "turn": 1 })).unwrap_err()["kind"], "not_running"); // no turn
        assert!(invoke(&webview, "chat_send", json!({ "text": "what time is it?" })).is_ok()); // turn 1
        let slow = {
            let webview = webview.clone();
            std::thread::spawn(move || invoke(&webview, "chat_send", json!({ "text": "slow please" })))
        };
        wait_for(&events, |e| e.iter().any(|(n, p)| *n == PIECE && p["turn"] == 2));
        // meant for turn 1 (over) or turn 3 (not started): never joins turn 2
        assert_eq!(invoke(&webview, "chat_steer", json!({ "text": "go left", "turn": 1 })).unwrap_err()["kind"], "not_running");
        assert_eq!(invoke(&webview, "chat_steer", json!({ "text": "go left", "turn": 3 })).unwrap_err()["kind"], "not_running");
        assert_eq!(invoke(&webview, "chat_steer", json!({ "text": "go left", "turn": 2 })), Ok(json!({ "turn": 2, "after": 1 }))); // after the ticks message
        let answer = slow.join().unwrap().unwrap();
        assert_eq!(answer["turn"], 2);
        assert_eq!(answer["text"], "steered: go left");
        let parts = answer["parts"].as_array().unwrap();
        assert_eq!(parts.len(), 2);
        assert!(parts[0].as_str().unwrap().starts_with("tick"));
        // the steer's answer streams as turn 2 too, in a new item; a steer emits no event of its own
        wait_for(&events, |e| e.iter().any(|(n, p)| *n == DONE && p["turn"] == 2));
        let seen = events.lock().unwrap().clone();
        assert!(seen.iter().any(|(n, p)| *n == PIECE && p["turn"] == 2 && p["item"] == "m2s"), "{seen:?}");
        assert!(!seen.iter().any(|(n, _)| *n == ERROR));
        // a steer that misses its turn: not_running, nothing emitted, the turn ends as usual
        let slow = {
            let webview = webview.clone();
            std::thread::spawn(move || invoke(&webview, "chat_send", json!({ "text": "slow please" })))
        };
        wait_for(&events, |e| e.iter().any(|(n, p)| *n == PIECE && p["turn"] == 3));
        let missed = invoke(&webview, "chat_steer", json!({ "text": "ends first", "turn": 3 })).unwrap_err();
        assert_eq!(missed["kind"], "not_running");
        assert!(missed.get("turn").is_none());
        assert_eq!(slow.join().unwrap().unwrap()["turn"], 3);
        assert_eq!(invoke(&webview, "chat_close", json!({})), Ok(Value::Null));
        drop(webview);
        drop(app);
        fake.assert_none_running();
    }

    #[test]
    fn error_payloads_are_stable_and_carry_no_codex_text() {
        let p = ErrorPayload::from(&CodexError::TurnFailed { reason: "usageLimitExceeded".into() });
        assert_eq!(serde_json::to_value(&p).unwrap(), json!({ "kind": "turn_failed", "message": "Codex could not answer (usageLimitExceeded)" }));
        assert_eq!(serde_json::to_value(p.in_turn(7)).unwrap()["turn"], 7);
        assert_eq!(ErrorPayload::from(&CodexError::Busy).kind, "busy");
        assert_eq!(ErrorPayload::from(&CodexError::NotRunning).kind, "not_running");
        assert_eq!(ErrorPayload::from(&CodexError::Stopping).kind, "stopping");
        let piece = PiecePayload { turn: 7, item: "m1".into(), text: "Hi".into() };
        assert_eq!(serde_json::to_value(piece).unwrap(), json!({ "turn": 7, "item": "m1", "text": "Hi" }));
    }
}
