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
//! - `chat_stop { chat, turn? }`: ends that chat's turn `turn` (the number the screen means; none: whichever runs). Its
//!   `chat_send` fails with kind `stopped`, or `not_sent` when nothing had gone to Codex yet (also when the Stop came in
//!   before the send: the turn is reserved by number, so the order the two commands run in does not matter). The chat
//!   goes on.
//! - `chat_release { chat }`: the screen no longer keeps that idle chat; Codex is told so (`thread/unsubscribe`)
//! - `chat_close`: stops Codex, also one still starting (used when the window closes)
//!
//! S10 folder chats (each on its own folder process, `crate::workspace`):
//! - `chat_new { folder }`: a new chat in that folder (checked by rule 3 first: kind `folder_refused`) →
//!   `{ chat, folder }`
//! - `chat_folders`: the app's saved folder chats, newest first → `[{ chat, title, createdAt, updatedAt, folder }]`.
//!   Each one is in the app's record, Codex lists it in its folder, and the folder still passes rule 3.
//! - `chat_open`, `chat_send`, `chat_steer`, `chat_stop`, `chat_release` work on them too. A folder chat's turn also
//!   emits `chat://activity` ([`ActivityPayload`]: commands, output, file changes, diffs, web searches, MCP calls)
//!   and `chat://approval` ([`Card`]); a card that closes without an answer emits `chat://approval-closed`
//!   ([`ClosedPayload`]: timeout, stopped, ended, released, quit).
//! - `chat_approve { chat, turn, nonce, decision }`: the owner's answer to one card (`decline`, `once`, `chat`), taken
//!   once; kind `not_waiting` when that card no longer waits.
//!
//! S11 PR 3, notes Codex proposes ([`crate::memory::suggest`]; Security #87 block 2):
//! - A turn's answer comes without its suggestion block (live, in its result and `chat://done`, and in saved history).
//!   Each proposed note, at most 3 a turn, emits `chat://suggestion` ([`SuggestionPayload`]) after `chat://done`, with
//!   a one-use `suggestionId` (128 random bits). It expires when the note is saved or dismissed, on Stop, when the
//!   chat is released, archived or deleted, and when the app closes. Without a store, none is offered.
//! - `memory_suggestion_save { chat, suggestionId, text? }`: Accept (no `text`) or Edit → Save note. The scope is the
//!   chat's own, from its record, never from the screen or the text: a folder chat's folder (rule 3 again), a text-only
//!   chat's all chats. The store checks M2 + M3 again; on an error (`secret_detected`, `memory_full`, a failed write)
//!   the suggestion stays open, so Edit, Try again and Dismiss still work. → the saved note.
//! - `memory_suggestion_dismiss { chat, suggestionId }`: Dismiss, also Esc. Kind `suggestion_gone` for an id that is
//!   not open in that chat (used, expired, another chat's, or made up), for both commands.
//!
//! Every command error is an [`ErrorPayload`]. A `busy` error is only returned, not emitted, because the
//! turn that is running keeps sending its own events. The chats folder is checked before Codex starts: if it is not
//! a private empty folder, every command fails with kind `unsafe_folder` and its `path`.

use crate::workspace::approvals::{Approvals, CARD_TIMEOUT, Card, Closed, Context, Decision, Outcome};
use crate::codex::{self, ChatInfo, CodexError, ContextUse, Conversation, DEFAULT_TIMEOUT, HistoryTurn, Hub, Piece, STEER_TIMEOUT, StartHandle, TurnGuard, Turns};
use crate::memory::{Memory, Note, Scope};
use crate::codex::models::{self, InUse, ModelInfo, Pick};
use crate::workspace::{Activity, Workspace};
use serde::Serialize;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Runtime, State};

pub const PIECE: &str = "chat://piece";
pub const DONE: &str = "chat://done";
pub const ERROR: &str = "chat://error";
pub const ACTIVITY: &str = "chat://activity";
pub const APPROVAL: &str = "chat://approval";
pub const APPROVAL_CLOSED: &str = "chat://approval-closed";
pub const FOLDER_RESTARTED: &str = "chat://folder-restarted";
pub const SUGGESTION: &str = "chat://suggestion";
pub const CONTEXT: &str = "chat://context";

/// More open suggestions than this in one chat: the oldest expire
const MAX_OPEN_SUGGESTIONS: usize = 9;

enum ChatCommand {
    Rename(String),
    Archive,
    Unarchive,
    Delete { archived: bool },
}

impl ChatCommand {
    fn archived(&self) -> bool {
        matches!(self, Self::Unarchive | Self::Delete { archived: true })
    }

    fn rpc(&self, thread: &str) -> (&'static str, Value) {
        let key = json!({ "threadId": thread });
        match self {
            Self::Rename(name) => ("thread/name/set", json!({ "threadId": thread, "name": name })),
            Self::Archive => ("thread/archive", key),
            Self::Unarchive => ("thread/unarchive", key),
            Self::Delete { .. } => ("thread/delete", key),
        }
    }
}

/// One step of a folder chat's turn (`chat://activity`)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ActivityPayload {
    pub chat: String,
    pub turn: u64,
    #[serde(flatten)]
    pub activity: Activity,
}

/// A card that closed without the owner's answer (`chat://approval-closed`)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ClosedPayload {
    pub chat: String,
    pub turn: u64,
    pub nonce: String,
    pub reason: &'static str,
}

/// One saved folder chat (`chat_folders`)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FolderChatInfo {
    #[serde(flatten)]
    pub info: ChatInfo,
    pub folder: String,
}

/// `chat_folders`: the app's saved folder chats, newest first. `partial` when listing stopped at its time limit
/// before every recorded chat was looked for (the screen says some may be missing).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FolderList {
    pub chats: Vec<FolderChatInfo>,
    pub partial: bool,
}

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

/// `chat://context`: how much of the model's context the chat uses (S13), sent when Codex reports it during turn
/// `turn`, so it can come before the turn ends. The screen shows nothing while `window` is absent. Numbers only: no
/// text from Codex.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ContextPayload {
    pub chat: String,
    pub turn: u64,
    pub used: u64,
    pub window: Option<u64>,
}

/// `chat://suggestion`: one note Codex proposes for the chat's own scope (S11). `folder` is a folder chat's folder
/// name for the card's title; absent in a text-only chat (all chats).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SuggestionPayload {
    pub chat: String,
    pub turn: u64,
    #[serde(rename = "suggestionId")]
    pub suggestion_id: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// An open suggestion of one chat
struct Suggested {
    id: String,
    text: String,
}

/// A chat's open suggestions, and how many times they all expired: a turn offers its notes only if none expired
/// since it began, decided under this one lock (Tester #93: a Stop or a release while the turn ends)
#[derive(Default)]
struct Open {
    list: Vec<Suggested>,
    expiries: u64,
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
    /// A folder chat's folder (its real path)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// `chat_approve`: what the answer granted (`null` for a decline)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Approved {
    pub granted: Option<crate::workspace::approvals::Granted>,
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
    /// A folder chat's folder (its real path)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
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
    /// `folder_refused`: which rule refused it ([`FolderRefusal::code`]; the screen has the words)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<&'static str>,
}

impl From<&CodexError> for ErrorPayload {
    fn from(e: &CodexError) -> Self {
        let path = match e {
            CodexError::UnsafeFolder(path) => Some(path.clone()),
            _ => None,
        };
        let why = match e {
            CodexError::FolderRefused(why) => Some(why.code()),
            _ => None,
        };
        Self { kind: e.kind(), message: e.to_string(), turn: None, chat: None, path, why }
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

fn suggestion_gone() -> ErrorPayload {
    ErrorPayload { kind: "suggestion_gone", message: "this suggestion is no longer open".into(), turn: None, chat: None, path: None, why: None }
}

fn not_open() -> ErrorPayload {
    ErrorPayload { kind: "not_open", message: "open or start that chat first".into(), turn: None, chat: None, path: None, why: None }
}

fn worker_failed() -> ErrorPayload {
    ErrorPayload { kind: "internal", message: "the chat worker stopped unexpectedly".into(), turn: None, chat: None, path: None, why: None }
}

fn not_waiting() -> ErrorPayload {
    ErrorPayload { kind: "not_waiting", message: "that request no longer waits for an answer".into(), turn: None, chat: None, path: None, why: None }
}

fn no_folder_chats() -> CodexError {
    CodexError::Unsafe("folder chats are not available on this computer")
}

/// How much longer than a card a turn waits, so a card's own timeout always comes first
const CARD_GRACE: Duration = Duration::from_secs(15);

/// How long listing folder chats may page through Codex's lists in all (Tester #75: no page cap; a folder with
/// many CLI threads is paged until each recorded chat is found, or this runs out and the list is `partial`)
const FOLDER_LIST_BUDGET: Duration = Duration::from_secs(10);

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
    /// S10: starts and opens folder chats; `None` where folder chats are not available
    workspace: Option<Arc<Workspace>>,
    /// S10: folder processes being started, so a close can stop them mid-start
    folder_starts: Mutex<Vec<std::sync::Weak<StartHandle>>>,
    /// Runs once right before a new folder chat is kept (tests: a close in that gap)
    #[cfg(test)]
    before_keep: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// How long a card waits for the owner ([`CARD_TIMEOUT`]; shorter in tests)
    card_timeout: Duration,
    /// S11: the owner's saved notes, told to every new chat; `None` tells nothing (tests)
    memory: Option<Arc<Memory>>,
    /// S14: the models of the latest `model/list` that answered; `None` before it answered and after one failed, and
    /// then nothing that was not in a list is sent. Kept in memory only.
    models: Mutex<Option<Arc<Vec<ModelInfo>>>>,
    /// S14: the last pick made in any chat, which a new chat starts with (in memory only)
    last_pick: Mutex<Option<Pick>>,
    /// S14: the number of the latest `model/list` ask, and the number whose answer was kept last: an older ask that
    /// answers (or fails) late never replaces a newer one's list
    models_ticket: AtomicU64,
    models_applied: Mutex<u64>,
    /// S14: the pick of an archived chat, kept (in memory) until it is opened again; a delete drops it
    parked_picks: Mutex<HashMap<String, Pick>>,
}

/// The hub is set to `Starting` before Codex is started, so `chat_close` and app exit can always find the process and
/// stop it, even mid-start.
enum Slot {
    Empty,
    Starting(Arc<StartHandle>),
    Ready(Arc<Hub>),
}

/// One chat the app has used in this run. `key` is the id the screen knows; `thread` is Codex's thread for it (the
/// same, except for a new chat Codex never saved before it stopped: a new thread stands in for it).
struct Entry {
    thread: Mutex<String>,
    /// Its conversation and the epoch ([`Chats::epoch`]) of the hub it lives in
    conv: Mutex<Option<(Arc<Conversation>, u64)>>,
    /// Its turn, for every conversation it has: send, Stop, release and resume all move it under its one lock
    /// ([`Turns`]); it also knows whether Codex has saved the chat
    turn: Arc<Turns>,
    /// The last turn number this chat gave a `chat_send`
    turns: AtomicU64,
    /// S10: a folder chat's folder (real path) and its cards
    folder: Option<(PathBuf, Arc<Approvals>)>,
    /// S11: notes Codex proposed that wait for the owner, oldest first
    suggestions: Mutex<Open>,
    /// S14: the model and effort picked for this chat's next messages (in memory only; see [`models`])
    pick: Mutex<Option<Pick>>,
}

impl Entry {
    fn new(thread: &str, conv: Option<(Arc<Conversation>, u64)>, turn: Arc<Turns>) -> Arc<Self> {
        Arc::new(Self { thread: Mutex::new(thread.into()), conv: Mutex::new(conv), turn, turns: AtomicU64::new(0), folder: None, suggestions: Mutex::default(), pick: Mutex::default() })
    }

    /// Every open suggestion expires (Stop, release, archive, delete, close)
    fn expire_suggestions(&self) {
        let mut open = self.suggestions.lock().unwrap();
        open.list.clear();
        open.expiries += 1;
    }

    /// For [`Chats::offer`]: taken when a turn begins
    fn expiries(&self) -> u64 {
        self.suggestions.lock().unwrap().expiries
    }

    fn approvals(&self) -> Option<&Arc<Approvals>> {
        self.folder.as_ref().map(|(_, a)| a)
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
        Self::with_workspace(program, folder, None)
    }

    /// [`Chats::new`] with folder chats (S10)
    pub fn with_workspace(program: &str, folder: PathBuf, workspace: Option<Workspace>) -> Self {
        Self {
            program: program.into(),
            folder,
            hub: Mutex::new(Slot::Empty),
            closes: AtomicU64::new(0),
            opening: Mutex::new(()),
            chats: Mutex::default(),
            opens: Mutex::default(),
            workspace: workspace.map(Arc::new),
            folder_starts: Mutex::default(),
            #[cfg(test)]
            before_keep: Mutex::default(),
            card_timeout: CARD_TIMEOUT,
            memory: None,
            models: Mutex::new(None),
            last_pick: Mutex::new(None),
            models_ticket: AtomicU64::new(0),
            models_applied: Mutex::new(0),
            parked_picks: Mutex::default(),
        }
    }

    /// [`Chats`] that tell every new chat the owner's saved notes in `memory` (S11)
    pub fn with_memory(mut self, memory: Memory) -> Self {
        self.memory = Some(Arc::new(memory));
        self
    }

    /// The saved notes a new chat is told: all chats, plus `folder`'s in a folder chat (empty without a store)
    fn notes(&self, folder: Option<&Path>) -> String {
        self.memory.as_ref().map(|m| m.section_for(folder)).unwrap_or_default()
    }

    /// The store, for the `memory_*` commands
    pub(crate) fn memory(&self) -> Option<Arc<Memory>> {
        self.memory.clone()
    }

    /// The scope a `memory_*` command names: all chats, or a work folder that passes rule 3 now (its real path)
    pub(crate) fn memory_scope(&self, folder: Option<&str>) -> Result<Scope, CodexError> {
        match folder {
            None => Ok(Scope::All),
            Some(path) => Ok(Scope::Folder(self.workspace()?.guard().folder(Path::new(path)).map_err(CodexError::FolderRefused)?)),
        }
    }

    /// Cards wait `timeout` instead of [`CARD_TIMEOUT`] (tests)
    #[cfg(test)]
    fn with_card_timeout(mut self, timeout: Duration) -> Self {
        self.card_timeout = timeout;
        self
    }

    fn workspace(&self) -> Result<Arc<Workspace>, CodexError> {
        self.workspace.clone().ok_or_else(no_folder_chats)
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
                // chats of the hub that stopped are not open any more: each is resumed when used. A folder chat runs in
                // its own process, which this hub never had: it stays open (Tester #76)
                for entry in self.chats.lock().unwrap().values().filter(|e| e.folder.is_none()) {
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
        if entry.folder.is_some() {
            // its folder process stopped (or the chat was released): it is opened again from the record
            let (chat, _) = self.start_folder(since, |ws, handle| ws.open_chat(&thread, entry.turn.clone(), DEFAULT_TIMEOUT, handle))?;
            let map = self.chats.lock().unwrap(); // the lock a close takes to close every chat
            if self.epoch() != since {
                drop(map);
                chat.close();
                return Err(CodexError::Closed);
            }
            *entry.conv.lock().unwrap() = Some((chat.clone(), since));
            return Ok(chat);
        }
        let hub = self.hub(since)?;
        let conv = match hub.open_chat_in(&thread, entry.turn.clone(), DEFAULT_TIMEOUT) {
            Ok((conv, _)) => conv,
            // a new chat Codex never saved (no turn of it got a turn id, also when one was sent and Codex died before
            // answering): a new thread stands in for it. A saved one is never replaced.
            Err(CodexError::Missing | CodexError::NotOurs) if !entry.turn.saved() => {
                let conv = hub.new_chat_in(entry.turn.clone(), DEFAULT_TIMEOUT, &self.notes(None))?;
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
    /// Every chat's conversation is closed first, so a turn that runs ends `closed`, not as if Codex died.
    pub fn close(&self) {
        let slot = {
            let mut slot = self.hub.lock().unwrap();
            self.closes.fetch_add(1, Ordering::SeqCst);
            std::mem::replace(&mut *slot, Slot::Empty)
        };
        for start in self.folder_starts.lock().unwrap().drain(..) {
            if let Some(start) = start.upgrade() {
                start.cancel(); // a folder process still starting
            }
        }
        for entry in self.chats.lock().unwrap().values() {
            entry.expire_suggestions();
            if let Some(approvals) = entry.approvals() {
                approvals.close_all(Closed::Quit);
                approvals.forget();
            }
            // a folder chat's process: its commands end first (`Proc::kill`)
            if let Some((conv, _)) = entry.conv.lock().unwrap().take() {
                conv.close();
            }
        }
        match slot {
            Slot::Ready(hub) => hub.close(),
            Slot::Starting(start) => start.cancel(),
            Slot::Empty => {}
        }
    }

    /// Reserves the turn `label` in `entry` (idle → starting, or `busy`): `chat_send` does this when the command comes
    /// in, before any worker, so a Stop or a release that comes while the chat is still being opened for it is decided
    /// with the turn. A too long text reserves nothing.
    fn reserve(entry: &Entry, label: u64, text: &str) -> Result<TurnGuard, CodexError> {
        if text.len() > codex::MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        entry.turn.begin(label, DEFAULT_TIMEOUT)
    }

    /// Runs the reserved `turn` in `entry`, for a command that came in at `since` (blocking)
    #[cfg(test)]
    fn run(&self, entry: &Entry, since: u64, turn: &TurnGuard, text: &str, on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        self.run_folder(entry, since, turn, 0, text, on_piece, |_| {}, |_| {}, |_| {}, || {})
    }

    /// [`Chats::run`] that also passes a folder chat's activity and cards on (`label`: the `chat_send` turn). Every
    /// card of the turn that still waits when it ends is declined.
    #[allow(clippy::too_many_arguments)]
    fn run_folder(
        &self,
        entry: &Entry,
        since: u64,
        turn: &TurnGuard,
        label: u64,
        text: &str,
        on_piece: impl FnMut(&Piece),
        on_activity: impl FnMut(Activity),
        mut on_context: impl FnMut(ContextUse),
        mut on_card: impl FnMut(Card),
        on_restart: impl FnOnce(),
    ) -> Result<Vec<String>, CodexError> {
        if self.epoch() != since {
            return Err(CodexError::Closed); // came in before a close (checked again when its conversation is found)
        }
        let previous = entry.folder.as_ref().and_then(|_| entry.live());
        let conv = self.conversation(entry, since)?;
        let (Some(approvals), Some(ws)) = (entry.approvals(), self.workspace.as_ref()) else {
            // S13: a text chat reports its turn's context use the moment Codex says it, while the turn is still ours
            return conv.run_with(turn, text, on_piece, |msg| {
                if let Some(c) = ContextUse::read(msg) {
                    on_context(c);
                }
            });
        };
        if !previous.is_some_and(|old| Arc::ptr_eq(&old, &conv)) {
            on_restart(); // the replacement can report its MCP state before this turn ends
        }
        // the turn's file changes by item id: an apply_patch approval shows the real diff of its item (rule 4)
        let items: RefCell<HashMap<String, Value>> = RefCell::default();
        let on_activity = RefCell::new(on_activity);
        let on_context = RefCell::new(on_context);
        let blocked = std::cell::Cell::new(0u32); // numbers the Blocked lines of this turn
        let result = conv.run_full(
            turn,
            text,
            on_piece,
            |msg| {
                let item = &msg["params"]["item"];
                if item["type"] == "fileChange"
                    && let Some(id) = item["id"].as_str()
                {
                    items.borrow_mut().insert(id.to_owned(), item.clone());
                }
                if let Some(activity) = Activity::read(msg) {
                    (on_activity.borrow_mut())(activity);
                }
                if let Some(c) = ContextUse::read(msg) {
                    (on_context.borrow_mut())(c); // S13: now, with this turn's number, not when the turn is over
                }
            },
            |req, this_turn| {
                if !this_turn || conv.turns().phase() == codex::Phase::Stopping {
                    return conv.decline_request(req); // a request of another turn (one that ended), or after a Stop
                }
                let items = items.borrow();
                let cx = Context { guard: ws.guard(), label, items: &items, reply: conv.replier() };
                // a Stop of this turn is decided under the cards' lock: after it, no card is made or shown
                let outcome = approvals.request(req, cx, |card| {
                    conv.turns().hold(Instant::now() + self.card_timeout + CARD_GRACE);
                    on_card(card.clone());
                });
                // rule 3 refused every path with no card: a Blocked line says which and why (S10 PR 4)
                if let Outcome::Blocked(refused) = outcome {
                    for r in refused {
                        blocked.set(blocked.get() + 1);
                        (on_activity.borrow_mut())(r.activity(format!("blocked-{}", blocked.get())));
                    }
                }
            },
        );
        approvals.end_turn(label);
        result
    }

    /// [`Chats::reserve`] and [`Chats::run`] at once
    #[cfg(test)]
    fn send(&self, entry: &Entry, since: u64, label: u64, text: &str, on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        let turn = Self::reserve(entry, label, text)?;
        self.run(entry, since, &turn, text, on_piece)
    }

    /// Stop in `entry` for the turn `label` (`None`: whichever runs): also before its conversation is open for the
    /// turn, and before the turn is reserved (see [`Turns`])
    fn stop(&self, entry: &Entry, label: Option<u64>) {
        entry.expire_suggestions(); // S11: Stop dismisses the notes Codex proposed
        // then the cards of the turn it really stopped, and only those (Lead/Security/Tester #75): a late Stop of an
        // older turn, or one for a turn that has not begun yet, closes no card
        if let (Some(stopped), Some(approvals)) = (Conversation::stop_chat(&entry.turn, label), entry.approvals()) {
            approvals.stop(stopped);
        }
    }
}

impl Chats {
    /// The turn's answer as shown and the notes it proposes. A complete block that ends any part is hidden, as live
    /// and in history (Engineering Lead's ruling, #93); only the last part's notes are offered (Tester #93).
    fn split_answer(parts: Vec<String>) -> (Vec<String>, Vec<String>) {
        let last = parts.len().saturating_sub(1);
        let mut notes = vec![];
        let parts = parts
            .into_iter()
            .enumerate()
            .map(|(i, part)| {
                let (shown, proposed) = crate::memory::suggest::split(&part);
                if i == last {
                    notes = proposed;
                }
                shown
            })
            .collect();
        (parts, notes)
    }

    /// Opens `notes` in `entry`, each under a new one-use id, and emits each through `emit`, all under the chat's
    /// suggestions lock: none if an expiry came since the turn began (`since`, from [`Entry::expiries`]), and an
    /// expiry never falls between a note being opened and its event. Without a store none is offered.
    fn offer(&self, entry: &Entry, since: u64, chat: &str, turn: u64, notes: Vec<String>, mut emit: impl FnMut(SuggestionPayload)) {
        if self.memory.is_none() || notes.is_empty() {
            return;
        }
        let folder = entry.folder.as_ref().map(|(path, _)| crate::memory::folder_name(path));
        let mut open = entry.suggestions.lock().unwrap();
        if open.expiries != since {
            return; // stopped, released, archived, deleted or closed while it ran
        }
        for text in notes.into_iter().take(crate::memory::suggest::MAX_PER_TURN) {
            let Some(id) = crate::workspace::approvals::nonce() else { continue }; // no random bits from the system: no card
            open.list.push(Suggested { id: id.clone(), text: text.clone() });
            emit(SuggestionPayload { chat: chat.to_owned(), turn, suggestion_id: id, text, folder: folder.clone() });
        }
        let extra = open.list.len().saturating_sub(MAX_OPEN_SUGGESTIONS);
        open.list.drain(..extra);
    }

    /// Accept (`text`: none) or Edit → Save note of open suggestion `id` in `chat`, into the chat's own scope
    fn save_suggestion(&self, chat: &str, id: &str, text: Option<&str>) -> Result<Note, ErrorPayload> {
        let memory = self.memory().ok_or_else(crate::memory::unavailable)?;
        let entry = self.entry(chat).ok_or_else(suggestion_gone)?;
        // held while it saves: the same id saved twice at once saves once
        let mut open = entry.suggestions.lock().unwrap();
        let at = open.list.iter().position(|s| s.id == id).ok_or_else(suggestion_gone)?;
        // (b) the scope lock: from the chat's own record; a folder chat's folder must still pass rule 3
        let scope = match &entry.folder {
            None => Scope::All,
            Some((path, _)) => {
                let refused = |why| ErrorPayload::from(&CodexError::FolderRefused(why));
                let real = self.workspace().map_err(|e| ErrorPayload::from(&e))?.guard().folder(path).map_err(refused)?;
                if real != *path {
                    return Err(refused(crate::workspace::folder::FolderRefusal::CannotCheck)); // moved or replaced since the chat began
                }
                Scope::Folder(real)
            }
        };
        // (c) M2 + M3 again, on the text as it will be saved
        let note = memory.add(&scope, text.unwrap_or(&open.list[at].text)).map_err(|e| crate::memory::payload(&e))?;
        open.list.remove(at);
        Ok(note)
    }

    fn dismiss_suggestion(&self, chat: &str, id: &str) -> Result<(), ErrorPayload> {
        let entry = self.entry(chat).ok_or_else(suggestion_gone)?;
        let mut open = entry.suggestions.lock().unwrap();
        let at = open.list.iter().position(|s| s.id == id).ok_or_else(suggestion_gone)?;
        open.list.remove(at);
        Ok(())
    }
}

#[tauri::command]
pub async fn memory_suggestion_save(state: State<'_, Arc<Chats>>, chat: String, suggestion_id: String, text: Option<String>) -> Result<Note, ErrorPayload> {
    let chats = chats(&state);
    work(move || chats.save_suggestion(&chat, &suggestion_id, text.as_deref())).await
}

#[tauri::command]
pub fn memory_suggestion_dismiss(state: State<'_, Arc<Chats>>, chat: String, suggestion_id: String) -> Result<(), ErrorPayload> {
    chats(&state).dismiss_suggestion(&chat, &suggestion_id)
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
        let conv = hub.new_chat_in(Arc::default(), DEFAULT_TIMEOUT, &self.notes(None)).map_err(|e| ErrorPayload::from(&e))?;
        let chat = conv.thread_id().to_owned();
        let turn = conv.turns().clone();
        let entry = Entry::new(&chat, Some((Arc::new(conv), since)), turn);
        self.inherit_pick(&entry);
        self.chats.lock().unwrap().insert(chat.clone(), entry);
        Ok(NewChat { chat, folder: None })
    }

    /// Starts a folder process with `start`, so a close that comes meanwhile stops it: after a close since `since`
    /// it fails with `Closed`, and the chat it opened is closed.
    fn start_folder<T>(
        &self,
        since: u64,
        start: impl FnOnce(&Workspace, &StartHandle) -> Result<(crate::workspace::FolderChat, T), CodexError>,
    ) -> Result<(Arc<Conversation>, T), CodexError> {
        let ws = self.workspace()?;
        let handle = Arc::new(StartHandle::default());
        {
            let mut starts = self.folder_starts.lock().unwrap();
            if self.epoch() != since {
                return Err(CodexError::Closed);
            }
            starts.retain(|s| s.strong_count() > 0);
            starts.push(Arc::downgrade(&handle));
        }
        let (chat, more) = start(&ws, &handle).map_err(|e| if handle.cancelled() { CodexError::Closed } else { e })?;
        if self.epoch() != since {
            chat.conversation.close(); // closed while it started
            return Err(CodexError::Closed);
        }
        Ok((chat.conversation, more))
    }

    /// The cards of folder chat `chat`, emitting `chat://approval-closed` through `emit`
    fn approvals_for(&self, chat: &str, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Arc<Approvals> {
        let key = chat.to_owned();
        Approvals::new(chat, self.card_timeout, move |nonce, turn, why| emit(ClosedPayload { chat: key.clone(), turn, nonce: nonce.to_owned(), reason: why.as_str() }))
    }

    /// A new folder chat in `folder` (rule 3 first)
    fn new_folder_chat(&self, folder: &Path, since: u64, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Result<NewChat, ErrorPayload> {
        let (conv, real) = self
            .start_folder(since, |ws, handle| ws.new_chat(folder, DEFAULT_TIMEOUT, handle, |real| self.notes(Some(real))).map(|c| {
                let real = c.folder.clone();
                (c, real)
            }))
            .map_err(|e| ErrorPayload::from(&e))?;
        let chat = conv.thread_id().to_owned();
        let turn = conv.turns().clone();
        let approvals = self.approvals_for(&chat, emit);
        let entry = Arc::new(Entry {
            thread: Mutex::new(chat.clone()),
            conv: Mutex::new(Some((conv.clone(), since))),
            turn,
            turns: AtomicU64::new(0),
            folder: Some((real.clone(), approvals)),
            suggestions: Mutex::default(),
            pick: Mutex::default(),
        });
        self.inherit_pick(&entry);
        #[cfg(test)]
        if let Some(gap) = self.before_keep.lock().unwrap().take() {
            gap();
        }
        let mut map = self.chats.lock().unwrap();
        if self.epoch() != since {
            drop(map);
            conv.close(); // a close came after it started: it never saw this chat (Tester/Security #75)
            return Err(ErrorPayload::from(&CodexError::Closed));
        }
        map.insert(chat.clone(), entry);
        Ok(NewChat { chat, folder: Some(real.to_string_lossy().into_owned()) })
    }

    /// The app's saved folder chats, newest first: in the record, listed by Codex in their folder (so saved, with
    /// that folder as `cwd`), and the folder passes rule 3 again
    fn folder_list(self: &Arc<Self>, since: u64) -> Result<FolderList, ErrorPayload> {
        self.folder_list_within(since, FOLDER_LIST_BUDGET)
    }

    /// [`Chats::folder_list`] with paging allowed for `budget` in all
    fn folder_list_within(self: &Arc<Self>, since: u64, budget: Duration) -> Result<FolderList, ErrorPayload> {
        self.folder_list_filtered(since, budget, false)
    }

    fn folder_list_filtered(self: &Arc<Self>, since: u64, budget: Duration, archived: bool) -> Result<FolderList, ErrorPayload> {
        let until = Instant::now() + budget;
        let err = |e: CodexError| ErrorPayload::from(&e);
        let ws = self.workspace().map_err(err)?;
        let recorded = ws.record().owned().map_err(err)?;
        if recorded.is_empty() {
            return Ok(FolderList { chats: vec![], partial: false });
        }
        let mut partial = false;
        // the hub's start counts in the budget too (S10 PR 4): one still starting past it makes the list partial, and
        // goes on starting for the others (Try again finds it ready)
        let (tx, started) = std::sync::mpsc::channel();
        let me = self.clone();
        std::thread::spawn(move || drop(tx.send(me.hub(since))));
        let Ok(hub) = started.recv_timeout(until.saturating_duration_since(Instant::now())) else {
            return Ok(FolderList { chats: vec![], partial: true });
        };
        let hub = hub.map_err(err)?;
        let mut by_folder: Vec<(PathBuf, Vec<String>)> = vec![];
        for (thread, folder) in recorded {
            match by_folder.iter_mut().find(|(f, _)| *f == folder) {
                Some((_, ids)) => ids.push(thread),
                None => by_folder.push((folder, vec![thread])),
            }
        }
        let mut out = vec![];
        for (folder, mut ids) in by_folder {
            if ws.guard().folder(&folder).ok().as_ref() != Some(&folder) {
                continue; // moved, replaced by a link, or refused now
            }
            let mut cursor: Option<String> = None;
            loop {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    partial = true; // out of time with chats of this folder still to look for
                    break;
                }
                let (page, next) = match hub.list_filtered(&folder, cursor.as_deref(), archived, left.min(DEFAULT_TIMEOUT)) {
                    Ok(page) => page,
                    // the time ran out while a page was on its way: what was found stays (Tester #76)
                    Err(CodexError::Timeout) => {
                        partial = true;
                        break;
                    }
                    Err(e) => return Err(err(e)),
                };
                for info in page {
                    if let Some(at) = ids.iter().position(|id| *id == info.chat) {
                        ids.swap_remove(at);
                        out.push(FolderChatInfo { info, folder: folder.to_string_lossy().into_owned() });
                    }
                }
                match next {
                    Some(next) if !ids.is_empty() && Some(&next) != cursor.as_ref() => cursor = Some(next),
                    _ => break, // every recorded chat found, or the list ended (the rest were never saved)
                }
            }
        }
        out.sort_by_key(|c| std::cmp::Reverse(c.info.updated_at));
        Ok(FolderList { chats: out, partial })
    }

    /// Opens a recorded folder chat (rule 3 again, a new folder process, its settings checked)
    fn open_folder(&self, chat: &str, since: u64, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Result<Opened, ErrorPayload> {
        let in_chat = |e: CodexError| {
            let mut p = ErrorPayload::from(&e).in_chat(chat);
            if matches!(e, CodexError::FolderRefused(_)) {
                // its folder was moved, replaced by a link or refused now: the screen names it with the reason (Tester #76)
                p.path = self.workspace.as_ref().and_then(|ws| ws.record().folder_of(chat).ok().flatten()).map(|f| f.to_string_lossy().into_owned());
            }
            p
        };
        let loaded = |entry: &Entry| Opened {
            chat: chat.to_owned(),
            loaded: true,
            turns: vec![],
            last_turn: entry.turns.load(Ordering::SeqCst),
            folder: entry.folder.as_ref().map(|(f, _)| f.to_string_lossy().into_owned()),
        };
        let lock = self.open_lock(chat);
        let _one = lock.lock().unwrap();
        let known = self.entry(chat);
        if let Some(entry) = &known
            && entry.live_since(since).map_err(in_chat)?.is_some()
        {
            return Ok(loaded(entry));
        }
        let turn = known.as_ref().map_or_else(Arc::default, |e| e.turn.clone());
        let (conv, (folder, turns)) = self
            .start_folder(since, |ws, handle| {
                ws.open_chat(chat, turn.clone(), DEFAULT_TIMEOUT, handle).map(|(c, history)| {
                    let folder = c.folder.clone();
                    (c, (folder, history))
                })
            })
            .map_err(in_chat)?;
        let mut map = self.chats.lock().unwrap();
        if self.epoch() != since {
            drop(map);
            conv.close(); // a close came after it started: it never saw this chat (Tester/Security #75)
            return Err(in_chat(CodexError::Closed));
        }
        let shown = folder.to_string_lossy().into_owned();
        let last_turn = match map.get(chat) {
            Some(entry) => {
                *entry.conv.lock().unwrap() = Some((conv, since));
                entry.turns.load(Ordering::SeqCst)
            }
            None => {
                let approvals = self.approvals_for(chat, emit);
                let entry = Entry { thread: Mutex::new(chat.to_owned()), conv: Mutex::new(Some((conv, since))), turn, turns: AtomicU64::new(0), folder: Some((folder, approvals)), suggestions: Mutex::default(), pick: Mutex::default() };
                self.restore_pick(chat, &entry);
                map.insert(chat.to_owned(), Arc::new(entry));
                0
            }
        };
        Ok(Opened { chat: chat.to_owned(), loaded: false, turns, last_turn, folder: Some(shown) })
    }

    /// The folder picked in the dialog, if it passes rule 3: its real path (`None`: nothing picked)
    fn chosen_folder(&self, picked: Option<PathBuf>) -> Result<Option<String>, ErrorPayload> {
        let Some(path) = picked else { return Ok(None) };
        let ws = self.workspace().map_err(|e| ErrorPayload::from(&e))?;
        match ws.guard().folder(&path) {
            Ok(real) => Ok(Some(real.to_string_lossy().into_owned())),
            Err(why) => {
                let mut e = ErrorPayload::from(&CodexError::FolderRefused(why));
                e.path = Some(path.to_string_lossy().into_owned());
                Err(e)
            }
        }
    }

    /// The folder of the newest recorded folder chat whose folder still passes rule 3 as it is (not moved, not a link)
    fn last_folder(&self) -> Option<PathBuf> {
        let ws = self.workspace.as_ref()?;
        let mut tried: Vec<PathBuf> = vec![];
        for (_, folder) in ws.record().chats().ok()? {
            if tried.contains(&folder) {
                continue;
            }
            if ws.guard().folder(&folder).ok().as_ref() == Some(&folder) {
                return Some(folder);
            }
            tried.push(folder);
        }
        None
    }

    /// True when `chat` is one of the app's recorded folder chats
    fn is_folder_chat(&self, chat: &str) -> bool {
        self.entry(chat).is_some_and(|e| e.folder.is_some())
            || self.workspace.as_ref().is_some_and(|ws| codex::valid_id(chat) && ws.record().location(chat).ok().flatten().is_some())
    }

    fn manage(&self, chat: &str, since: u64, action: ChatCommand) -> Result<(), CodexError> {
        if !codex::valid_id(chat) {
            return Err(CodexError::BadId);
        }
        let key = self.key_of(chat);
        let thread = self.entry(&key).map_or_else(|| key.clone(), |e| e.thread.lock().unwrap().clone());
        let lock = self.open_lock(&thread);
        let _one = lock.lock().unwrap();
        if self.epoch() != since {
            return Err(CodexError::Closed);
        }
        let entry = self.entry(&key);
        let change = entry.as_ref().map(|e| e.turn.change()).transpose()?;
        if entry.as_ref().is_some_and(|e| *e.thread.lock().unwrap() != thread) {
            return Err(CodexError::Busy); // a stand-in changed while this was waiting
        }
        let live = entry.as_ref().map(|e| e.live_since(since)).transpose()?.flatten();
        let record = self.workspace.as_ref().map(|ws| ws.record());
        let known_folder = entry.as_ref().is_some_and(|e| e.folder.is_some());
        let location = if entry.is_some() && !known_folder {
            Ok(None) // a broken folder record cannot block an app-owned text chat
        } else {
            record.map(|r| r.location(&thread)).transpose().map(Option::flatten)
        };
        let hub = (!matches!(&location, Ok(Some(_))) || live.is_none()).then(|| self.hub(since)).transpose()?;
        let location = match location {
            Ok(Some(location)) => Some(location),
            other => {
                let folder_error = || other.err().unwrap_or(CodexError::NotOurs);
                let Some(hub) = hub.as_ref().filter(|_| !known_folder) else { return Err(folder_error()) };
                let deadline = Instant::now() + DEFAULT_TIMEOUT;
                let ours = if action.archived() {
                    hub.lists(&codex::app_folder(&self.folder)?, &thread, true, deadline)?
                } else {
                    hub.owns(&thread, deadline)?
                };
                if !ours { return Err(folder_error()); }
                None
            }
        };
        let request = |method, params| match (&live, &hub) {
            (Some(conv), _) => conv.request(method, params),
            (None, Some(hub)) => hub.request(method, params),
            (None, None) => Err(CodexError::Closed),
        };
        if let Some((folder, _)) = &location {
            let read = request("thread/read", json!({ "threadId": thread }))?;
            if read["thread"]["id"].as_str() != Some(thread.as_str())
                || read["thread"]["cwd"].as_str().map(Path::new) != Some(folder.as_path())
            {
                return Err(CodexError::NotOurs);
            }
        }
        let attempted = std::cell::Cell::new(false);
        let mutate = || {
            let (method, params) = action.rpc(&thread);
            attempted.set(true);
            request(method, params).map(drop)
        };
        let result = match (record, location, &action) {
            (Some(record), Some(_), ChatCommand::Archive) => record.change_after(&thread, Some(true), mutate),
            (Some(record), Some(_), ChatCommand::Unarchive) => record.change_after(&thread, Some(false), mutate),
            (Some(record), Some(_), ChatCommand::Delete { .. }) => record.change_after(&thread, None, mutate),
            _ => mutate(),
        };
        if attempted.get() && matches!(action, ChatCommand::Archive | ChatCommand::Delete { .. }) {
            let removed = result.is_ok() || result == Err(CodexError::RecordUpdate);
            if removed {
                if let Some(change) = &change { change.retire(); }
                if let Some(hub) = &hub { hub.forget(&thread); }
                let gone = self.chats.lock().unwrap().remove(&key);
                match (&action, &gone) {
                    // under Codex's own thread id: the screen's id may be one of a chat that a new thread stands in for
                    (ChatCommand::Archive, Some(gone)) => self.park_pick(&thread, gone),
                    (ChatCommand::Delete { .. }, _) => drop(self.parked_picks.lock().unwrap().remove(&thread)),
                    _ => {}
                }
            }
            // Codex can unload the thread before reporting an archive/delete error. Keep an unsuccessful chat's
            // entry, but drop its stale conversation so the next open/send resumes it.
            if let Some(entry) = &entry {
                entry.expire_suggestions();
                if let Some(approvals) = entry.approvals() {
                    approvals.close_all(Closed::Released);
                    approvals.forget();
                }
                if let Some((conv, _)) = entry.conv.lock().unwrap().take() {
                    conv.close();
                }
            }
        }
        result
    }

    fn list(&self, cursor: Option<&str>, since: u64) -> Result<ChatPage, ErrorPayload> {
        self.list_filtered(cursor, since, false)
    }

    fn list_filtered(&self, cursor: Option<&str>, since: u64, archived: bool) -> Result<ChatPage, ErrorPayload> {
        let hub = self.hub(since).map_err(|e| ErrorPayload::from(&e))?;
        let (mut list, next) = if archived {
            hub.archived(cursor, DEFAULT_TIMEOUT)
        } else {
            hub.list(cursor, DEFAULT_TIMEOUT)
        }.map_err(|e| ErrorPayload::from(&e))?;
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
        let loaded = |entry: &Entry| Opened { chat: key.clone(), loaded: true, turns: vec![], last_turn: entry.turns.load(Ordering::SeqCst), folder: None };
        let open_in = |entry: &Entry| entry.live_since(since).map_err(|e| ErrorPayload::from(&e).in_chat(&key)).map(|c| c.is_some());
        let thread = self.entry(&key).map_or_else(|| key.clone(), |e| e.thread.lock().unwrap().clone());
        let lock = self.open_lock(&thread);
        let _one = lock.lock().unwrap();
        if let Some(entry) = self.entry(&key)
            && open_in(&entry)?
        {
            return Ok(loaded(&entry)); // opened while this waited
        }
        let hub = self.hub(since).map_err(|e| ErrorPayload::from(&e))?;
        let known = self.entry(&key).map(|e| e.turn.clone());
        let opened = match known {
            Some(turn) => hub.open_chat_in(&thread, turn, DEFAULT_TIMEOUT),
            None => hub.open_chat(&thread, DEFAULT_TIMEOUT), // in the list: saved
        };
        let (conv, turns) = opened.map_err(|e| ErrorPayload::from(&e).in_chat(&key))?;
        let conv = Arc::new(conv);
        let mut map = self.chats.lock().unwrap();
        let last_turn = match map.get(&key) {
            Some(entry) => {
                *entry.conv.lock().unwrap() = Some((conv, since));
                entry.turns.load(Ordering::SeqCst)
            }
            None => {
                let turn = conv.turns().clone();
                let entry = Entry::new(&thread, Some((conv, since)), turn);
                self.restore_pick(&thread, &entry);
                map.insert(key.clone(), entry);
                0
            }
        };
        Ok(Opened { chat: key, loaded: false, turns, last_turn, folder: None })
    }
}

/// Emits a card that closed without an answer (`chat://approval-closed`)
fn closed_emitter<R: Runtime>(app: &AppHandle<R>) -> impl Fn(ClosedPayload) + Send + Sync + 'static {
    let app = app.clone();
    move |payload| drop(app.emit(APPROVAL_CLOSED, payload))
}

#[tauri::command]
pub async fn chat_new<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, folder: Option<String>, last: Option<bool>) -> Result<NewChat, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || {
        // `last`: the folder of the newest folder chat, if it still passes rule 3; else a text-only chat (S10 default)
        let folder = folder.map(PathBuf::from).or_else(|| last.unwrap_or(false).then(|| chats.last_folder()).flatten());
        match folder {
            Some(folder) => chats.new_folder_chat(&folder, since, closed_emitter(&app)),
            None => chats.new_chat(since),
        }
    })
    .await
}

#[tauri::command]
pub async fn chat_folders(state: State<'_, Arc<Chats>>, archived: Option<bool>) -> Result<FolderList, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || {
        if archived == Some(true) { chats.folder_list_filtered(since, FOLDER_LIST_BUDGET, true) }
        else { chats.folder_list(since) }
    }).await
}

/// "Choose folder…" (S10, owner: tauri-plugin-dialog from Rust only): the native folder dialog, then rule 3 on the
/// pick before the screen gets it. `None`: cancelled. A refused folder fails `folder_refused` with its `why` and path.
#[tauri::command]
pub async fn chat_choose_folder<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>) -> Result<Option<String>, ErrorPayload> {
    use tauri_plugin_dialog::DialogExt;
    let chats = chats(&state);
    work(move || {
        let picked = app.dialog().file().blocking_pick_folder();
        // a pick that is not a local path (not on macOS) can't be checked
        let path = picked.map(|p| p.into_path().map_err(|_| ErrorPayload::from(&CodexError::FolderRefused(crate::workspace::folder::FolderRefusal::CannotCheck)))).transpose()?;
        chats.chosen_folder(path)
    })
    .await
}

/// The owner's answer to one card of folder chat `chat`'s turn `turn`, taken once
#[tauri::command]
pub fn chat_approve(state: State<'_, Arc<Chats>>, chat: String, turn: u64, nonce: String, decision: Decision) -> Result<Approved, ErrorPayload> {
    let chats = chats(&state);
    let entry = chats.entry(&chat).ok_or_else(not_open)?;
    let (Some(approvals), Some(ws)) = (entry.approvals(), chats.workspace.as_ref()) else { return Err(not_waiting()) };
    // what was really granted after the filter ran again (`granted` is null for a decline)
    approvals.answer_granted(&nonce, turn, decision, ws.guard()).map(|granted| Approved { granted }).ok_or_else(not_waiting)
}

#[tauri::command]
pub async fn chat_list(state: State<'_, Arc<Chats>>, cursor: Option<String>, archived: Option<bool>) -> Result<ChatPage, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || if archived == Some(true) { chats.list_filtered(cursor.as_deref(), since, true) } else { chats.list(cursor.as_deref(), since) }).await
}

async fn manage(state: State<'_, Arc<Chats>>, chat: String, action: ChatCommand) -> Result<(), ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || chats.manage(&chat, since, action).map_err(|e| ErrorPayload::from(&e).in_chat(&chat))).await
}

#[tauri::command]
pub async fn chat_rename(state: State<'_, Arc<Chats>>, chat: String, name: String) -> Result<String, ErrorPayload> {
    let name = name.trim();
    if name.is_empty() || name.len() > 512 || name.chars().any(|c| {
        c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) {
        return Err(ErrorPayload::from(&CodexError::BadTitle).in_chat(&chat));
    }
    manage(state, chat, ChatCommand::Rename(name.to_owned())).await?;
    Ok(name.to_owned())
}

#[tauri::command]
pub async fn chat_archive(state: State<'_, Arc<Chats>>, chat: String) -> Result<(), ErrorPayload> {
    manage(state, chat, ChatCommand::Archive).await
}

#[tauri::command]
pub async fn chat_unarchive(state: State<'_, Arc<Chats>>, chat: String) -> Result<(), ErrorPayload> {
    manage(state, chat, ChatCommand::Unarchive).await
}

#[tauri::command]
pub async fn chat_delete(state: State<'_, Arc<Chats>>, chat: String, archived: Option<bool>) -> Result<(), ErrorPayload> {
    manage(state, chat, ChatCommand::Delete { archived: archived == Some(true) }).await
}

#[tauri::command]
pub async fn chat_open<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, chat: String) -> Result<Opened, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || if chats.is_folder_chat(&chat) { chats.open_folder(&chat, since, closed_emitter(&app)) } else { chats.open(&chat, since) }).await
}

#[tauri::command]
pub async fn chat_send<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, chat: String, text: String) -> Result<Answer, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    let entry = chats.entry(&chat).ok_or_else(|| not_open().in_chat(&chat))?;
    let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
    // reserved here, before the worker: a Stop that comes after this finds the turn (one before it is kept by number)
    let reserved = Chats::reserve(&entry, turn, &text);
    let expiries = entry.expiries(); // S11: a Stop or release from here on drops this turn's suggestions
    // S14: the pick this message goes with is the one saved now, when the command came in (a pick made while the chat
    // is opened again, or while the turn waits, is for the next message); it is checked against the latest list again
    // when `turn/start` goes out
    let chosen = entry.pick.lock().unwrap().clone();
    work(move || {
        let mut gate = crate::memory::suggest::Gate::default(); // S11: the suggestion block never shows while it streams
        let result = reserved.and_then(|guard| {
            // S14: this turn's model and effort: the chat's pick if the latest list still has it (else the list's default),
            // none without a pick or a list. Read when `turn/start` goes out, after the chat was opened again (resumed),
            // so a list that failed meanwhile sends nothing.
            let picker = chats.clone();
            guard.set_pick(Arc::new(move || picker.pick_for(chosen.as_ref())));
            chats.run_folder(
                &entry,
                since,
                &guard,
                turn,
                &text,
                |p| {
                    let text = gate.pass(&p.item, &p.text);
                    if !text.is_empty() {
                        drop(app.emit(PIECE, PiecePayload { chat: chat.clone(), turn, item: p.item.clone(), text }));
                    }
                },
                |activity| drop(app.emit(ACTIVITY, ActivityPayload { chat: chat.clone(), turn, activity })),
                // S13: tied to this turn when Codex reports it (the lane takes only the running turn's own reports);
                // nothing is kept for a later request to pick up, and a send that never ran a turn reports nothing
                |c| drop(app.emit(CONTEXT, ContextPayload { chat: chat.clone(), turn, used: c.used, window: c.window })),
                |card| drop(app.emit(APPROVAL, card)),
                || drop(app.emit(FOLDER_RESTARTED, serde_json::json!({ "chat": chat }))),
            )
        });
        let result = result.map(|parts| {
            let (parts, notes) = Chats::split_answer(parts);
            (Answer::new(turn, parts), notes)
        });
        match result {
            Ok((ref a, ref notes)) => {
                drop(app.emit(DONE, DonePayload { chat: chat.clone(), turn, text: a.text.clone(), parts: a.parts.clone() }));
                chats.offer(&entry, expiries, &chat, turn, notes.clone(), |s| drop(app.emit(SUGGESTION, s)));
            }
            Err(CodexError::Busy) => {}
            Err(ref e) => {
                // no answer replaces the live text: what the gate still held comes out first (Tester #93)
                for (item, text) in gate.rest() {
                    drop(app.emit(PIECE, PiecePayload { chat: chat.clone(), turn, item, text }));
                }
                drop(app.emit(ERROR, ErrorPayload::from(e).in_turn(turn).in_chat(&chat)));
            }
        }
        result.map(|(a, _)| a).map_err(|e| ErrorPayload::from(&e).in_turn(turn).in_chat(&chat))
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

/// How long listing a chat's MCP servers may take (31 ms on the real Codex; it never waits for a server to start)
const MCP_LIST_TIMEOUT: Duration = Duration::from_secs(5);

/// The MCP servers folder chat `chat`'s Codex can use, names and status only (S10 PR 4, rule 5). A text-only chat
/// has none the screen shows: `not_open`.
#[tauri::command]
pub async fn chat_mcp_servers(state: State<'_, Arc<Chats>>, chat: String) -> Result<Vec<codex::McpServer>, ErrorPayload> {
    let entry = chats(&state).entry(&chat).filter(|e| e.folder.is_some()).ok_or_else(not_open)?;
    let Some(conv) = entry.live() else { return Err(ErrorPayload::from(&CodexError::NotRunning)) };
    work(move || conv.mcp_servers(MCP_LIST_TIMEOUT).map_err(|e| ErrorPayload::from(&e))).await
}

/// S14: how long `model/list` and `thread/read` may take
/// The most archived chats whose pick is kept for when they are opened again
const PARKED_PICKS: usize = 256;
const MODELS_TIMEOUT: Duration = Duration::from_secs(10);

/// `models_list`: the models Codex lists (S14), each with its efforts, in Codex's order
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ModelList {
    pub models: Vec<ModelInfo>,
}

/// `chat_model`: a chat's pick and what its thread runs on (S14). `pick` is what its next message sends (the saved
/// pick while the latest list has it, else the list's default); none without a list or a saved pick. `in_use` is
/// `model` and `reasoningEffort` of `thread/read`; none when Codex has none or the chat is not open.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatModel {
    pub pick: Option<Pick>,
    pub in_use: Option<InUse>,
}

fn bad_model() -> ErrorPayload {
    ErrorPayload { kind: "bad_model", message: "that model or thinking effort is not in the list Codex gave".into(), turn: None, chat: None, path: None, why: None }
}

impl Chats {
    /// The latest list that answered; none before one did and after one failed
    fn latest_models(&self) -> Option<Arc<Vec<ModelInfo>>> {
        self.models.lock().unwrap().clone()
    }

    /// Asks Codex for the list. A failure empties the latest list: from then on nothing that was not in a list is sent.
    ///
    /// `ticket` is [`Chats::next_models_ticket`], taken when the command came in (not when its worker ran), and `since` is
    /// [`Chats::epoch`] then: an answer after a close since then is not kept, whatever its number (Tester, #105)
    fn refresh_models(&self, ticket: u64, since: u64) -> Result<Arc<Vec<ModelInfo>>, CodexError> {
        let list = self.hub(since).and_then(|hub| hub.models(MODELS_TIMEOUT));
        self.finish_models(ticket, since, list.map(Arc::new))
    }

    /// The end of an ask: the check that no close came since `since` and the keeping of the answer are one step under the
    /// lock [`Chats::close`] counts its close under, so a close is either before the check (the answer is not kept and
    /// the ask is `Closed`, not an old list as a success) or after the keeping (and any ask after the close has a higher ticket, so it replaces it). (Tester, #108)
    fn finish_models(&self, ticket: u64, since: u64, list: Result<Arc<Vec<ModelInfo>>, CodexError>) -> Result<Arc<Vec<ModelInfo>>, CodexError> {
        let _slot = self.hub.lock().unwrap(); // `close` counts under this lock
        if self.epoch() != since {
            return Err(CodexError::Closed);
        }
        self.keep_models(ticket, list.as_ref().ok().cloned());
        list
    }

    /// The number of the next `model/list` ask: the later it came in, the higher
    fn next_models_ticket(&self) -> u64 {
        self.models_ticket.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Keeps the answer of ask number `ticket` as the latest list (`None`: it failed), unless a newer ask's answer was
    /// kept already: an older ask that answers late, or fails late, never replaces it
    fn keep_models(&self, ticket: u64, list: Option<Arc<Vec<ModelInfo>>>) {
        let mut applied = self.models_applied.lock().unwrap();
        if ticket > *applied {
            *applied = ticket;
            *self.models.lock().unwrap() = list;
        }
    }

    /// A new chat starts with the last pick, checked as a saved pick is: the list's own pair if it still has it, else the
    /// list's default (never checked against a list that did not come: no list, no pick carried over)
    fn inherit_pick(&self, entry: &Entry) {
        let (list, last) = (self.latest_models(), self.last_pick.lock().unwrap().clone());
        *entry.pick.lock().unwrap() = models::sendable(list.as_deref().map(Vec::as_slice), last.as_ref());
    }

    /// An archived chat's pick waits here for the chat to be opened again
    fn park_pick(&self, key: &str, entry: &Entry) {
        if let Some(pick) = entry.pick.lock().unwrap().clone() {
            let mut parked = self.parked_picks.lock().unwrap();
            if parked.len() < PARKED_PICKS {
                parked.insert(key.to_owned(), pick);
            }
        }
    }

    /// A chat opened again takes back the pick it had when it was archived
    fn restore_pick(&self, key: &str, entry: &Entry) {
        if let Some(pick) = self.parked_picks.lock().unwrap().remove(key) {
            *entry.pick.lock().unwrap() = Some(pick);
        }
    }

    /// What `entry`'s next message sends ([`models::sendable`])
    fn sendable_pick(&self, entry: &Entry) -> Option<Pick> {
        let saved = entry.pick.lock().unwrap().clone();
        self.pick_for(saved.as_ref())
    }

    /// What a message sent with the saved pick `saved` carries, checked against the latest list now
    fn pick_for(&self, saved: Option<&Pick>) -> Option<Pick> {
        models::sendable(self.latest_models().as_deref().map(Vec::as_slice), saved)
    }

    /// Saves a pick for `entry` and as the last pick, made from the latest list's own words (`bad_model` when the list
    /// has no such pair or there is no list). A running turn keeps what it started with.
    fn set_pick(&self, entry: &Entry, model: &str, effort: Option<&str>) -> Result<Pick, ErrorPayload> {
        let list = self.latest_models().ok_or_else(bad_model)?;
        let pick = models::checked(&list, model, effort).ok_or_else(bad_model)?;
        *entry.pick.lock().unwrap() = Some(pick.clone());
        *self.last_pick.lock().unwrap() = Some(pick.clone());
        Ok(pick)
    }
}

/// The models Codex lists (S14): asks Codex now and keeps the answer as the latest list
#[tauri::command]
pub async fn models_list(state: State<'_, Arc<Chats>>) -> Result<ModelList, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    let ticket = chats.next_models_ticket();
    work(move || chats.refresh_models(ticket, since).map(|list| ModelList { models: list.as_ref().clone() }).map_err(|e| ErrorPayload::from(&e))).await
}

/// A chat's pick and what its thread runs on (S14)
#[tauri::command]
pub async fn chat_model(state: State<'_, Arc<Chats>>, chat: String) -> Result<ChatModel, ErrorPayload> {
    let chats = chats(&state);
    let entry = chats.entry(&chat).ok_or_else(|| not_open().in_chat(&chat))?;
    work(move || {
        let pick = chats.sendable_pick(&entry);
        let in_use = entry.live().and_then(|conv| conv.in_use(MODELS_TIMEOUT));
        Ok(ChatModel { pick, in_use })
    })
    .await
}

/// Picks `model` and `effort` for chat `chat`'s next messages, and as the pick a new chat starts with (S14). Allowed
/// while a turn runs: it applies from the next one. Only a pair in the latest list is taken (`bad_model`).
#[tauri::command]
pub fn chat_model_set(state: State<'_, Arc<Chats>>, chat: String, model: String, effort: Option<String>) -> Result<Pick, ErrorPayload> {
    let chats = chats(&state);
    let entry = chats.entry(&chat).ok_or_else(|| not_open().in_chat(&chat))?;
    chats.set_pick(&entry, &model, effort.as_deref())
}

#[tauri::command]
pub fn chat_stop(state: State<'_, Arc<Chats>>, chat: String, turn: Option<u64>) -> Result<(), ErrorPayload> {
    let chats = chats(&state);
    let entry = chats.entry(&chat).ok_or_else(not_open)?;
    chats.stop(&entry, turn);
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
        // idle → released, decided under the turn's lock (never while a turn has begun, also one still opening). A
        // folder chat's process stops (its commands first); "Allow for this chat" ends with it.
        if conv.as_ref().is_some_and(|(c, _)| c.release()) {
            conv.take();
            entry.expire_suggestions();
            if let Some(approvals) = entry.approvals() {
                approvals.close_all(Closed::Released);
                approvals.forget();
            }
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
    use std::sync::atomic::AtomicBool;

    /// The turn of a chat that is in the list (saved)
    fn saved_turns() -> Turns {
        let t = Turns::default();
        t.mark_saved();
        t
    }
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
            Self::build(|data| crate::app_in(mock_builder(), program, data.join("chats")))
        }

        /// With folder chats (S10): `hub` runs the text-only chats and the list, `folder` each folder chat; the work
        /// folder is `<data>/project`
        fn folder(hub: &str, folder: &str, card_timeout: Duration) -> Self {
            Self::build(|data| {
                std::fs::create_dir_all(data.join("project")).unwrap();
                let ws = Workspace::for_tests(folder, data);
                crate::app_with(mock_builder(), Chats::with_workspace(hub, data.join("chats"), Some(ws)).with_card_timeout(card_timeout))
            })
        }

        /// [`TestApp::folder`] with the owner's saved notes in `<data>/memory` (S11)
        fn folder_memory(hub: &str, folder: &str) -> Self {
            Self::build(|data| {
                std::fs::create_dir_all(data.join("project")).unwrap();
                let ws = Workspace::for_tests(folder, data);
                crate::app_with(mock_builder(), Chats::with_workspace(hub, data.join("chats"), Some(ws)).with_memory(Memory::at(data)))
            })
        }

        fn project(&self) -> PathBuf {
            std::fs::canonicalize(self.data.join("project")).unwrap()
        }

        fn build(make: impl FnOnce(&Path) -> tauri::Builder<MockRuntime>) -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let data = std::env::temp_dir().join(format!("aw-chats-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            std::fs::create_dir_all(&data).unwrap();
            let app = make(&data).build(mock_context(noop_assets())).unwrap();
            let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
            let events: Events = Default::default();
            for name in [PIECE, DONE, ERROR, ACTIVITY, APPROVAL, APPROVAL_CLOSED, FOLDER_RESTARTED, SUGGESTION, CONTEXT] {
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
    fn manage_saved_text_chats_renames_archives_and_deletes() {
        let fake = HubFake::new("ok", (1, 0), &[]);
        let t = TestApp::new(&fake.program());
        let archived = t.new_chat();
        t.call("chat_send", json!({ "chat": archived, "text": "Original title" })).unwrap();
        assert_eq!(t.call("chat_rename", json!({ "chat": archived, "name": "  Renamed  " })).unwrap(), "Renamed");
        assert_eq!(t.call("chat_list", json!({})).unwrap()["chats"][0]["title"], "Renamed");
        t.call("chat_archive", json!({ "chat": archived })).unwrap();
        fake.wait_for_method("thread/unsubscribe");
        assert_eq!(t.call("chat_send", json!({ "chat": archived, "text": "gone" })).unwrap_err()["kind"], "not_open");
        assert_eq!(t.call("chat_open", json!({ "chat": archived })).unwrap_err()["kind"], "not_ours");
        assert_eq!(fake.store()[&archived]["name"], "Renamed");
        assert_eq!(fake.store()[&archived]["archived"], true);
        assert_eq!(t.call("chat_list", json!({ "archived": true })).unwrap()["chats"][0]["title"], "Renamed");
        t.call("chat_unarchive", json!({ "chat": archived })).unwrap();
        assert_eq!(t.call("chat_list", json!({ "archived": true })).unwrap()["chats"], json!([]));
        t.call("chat_open", json!({ "chat": archived })).unwrap();
        t.call("chat_archive", json!({ "chat": archived })).unwrap();
        t.call("chat_delete", json!({ "chat": archived, "archived": true })).unwrap();
        assert!(fake.store()[&archived].is_null());
        let closed = hub_seed_id(0);
        t.call("chat_delete", json!({ "chat": closed })).unwrap();
        assert!(fake.store()[&closed].is_null());
        assert_eq!(t.call("chat_list", json!({})).unwrap()["chats"], json!([]));
    }

    #[test]
    fn manage_rejects_unowned_bad_unsaved_and_busy_chats_before_the_rpc() {
        let fake = HubFake::new("ok", (0, 1), &[]);
        let t = TestApp::new(&fake.program());
        let draft = t.new_chat();
        assert_eq!(t.call("chat_delete", json!({ "chat": "../chat" })).unwrap_err()["kind"], "bad_id");
        assert_eq!(t.call("chat_delete", json!({ "chat": hub_seed_id(0) })).unwrap_err()["kind"], "not_ours");
        assert_eq!(t.call("chat_rename", json!({ "chat": draft, "name": " \n " })).unwrap_err()["kind"], "bad_title");
        assert_eq!(t.call("chat_rename", json!({ "chat": draft, "name": "misleading\u{202e}name" })).unwrap_err()["kind"], "bad_title");
        assert_eq!(t.call("chat_archive", json!({ "chat": draft })).unwrap_err()["kind"], "missing");
        let running = t.send_in_background(&draft, "stay");
        wait_for(&t.events, |events| events.iter().any(|(name, _)| *name == PIECE));
        assert_eq!(t.call("chat_archive", json!({ "chat": draft })).unwrap_err()["kind"], "busy");
        t.call("chat_stop", json!({ "chat": draft })).unwrap();
        assert_eq!(running.join().unwrap().unwrap_err()["kind"], "stopped");
        assert!(!fake.methods().iter().any(|m| matches!(m.as_str(), "thread/archive" | "thread/delete" | "thread/name/set")));
    }

    #[test]
    fn manage_folder_uses_its_open_process_and_keeps_record_on_rpc_failure() {
        use std::os::unix::fs::PermissionsExt;

        let hub = HubFake::new("ok", (0, 0), &[]);
        let folder = crate::testkit::FolderFake::new("archive_error");
        let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
        let new = t.call("chat_new", json!({ "folder": t.project() })).unwrap();
        let chat = new["chat"].as_str().unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "hello" })).unwrap();
        let data = t.data.join("data/folder-chats");
        let record = data.join("record.json");
        let original = std::fs::read(&record).unwrap();
        assert_eq!(t.call("chat_archive", json!({ "chat": chat })).unwrap_err()["kind"], "rpc");
        assert_eq!(std::fs::read(&record).unwrap(), original);
        assert_eq!(t.call("chat_open", json!({ "chat": chat })).unwrap()["loaded"], false);
        assert_eq!(folder.requests("thread/resume")[0]["threadId"], chat);
        t.call("chat_delete", json!({ "chat": chat })).unwrap();
        assert_eq!(folder.requests("thread/delete")[0]["threadId"], chat);
        assert_eq!(folder.requests("thread/archive")[0]["threadId"], chat);
        let saved: Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
        assert_eq!(saved["chats"], json!([]));
        assert_eq!(std::fs::metadata(data).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(record).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(t.call("chat_send", json!({ "chat": chat, "text": "gone" })).unwrap_err()["kind"], "not_open");
        folder.assert_none_running();
    }

    #[test]
    fn manage_archived_folders_remain_owned_and_can_be_restored() {
        let hub = HubFake::new("ok", (1, 1), &[]);
        let folder = crate::testkit::FolderFake::new("ok");
        let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
        t.call("chat_list", json!({})).unwrap(); // seed the fake store
        t.call("chat_close", json!({})).unwrap(); // the next hub loads the updated store
        let (chat, foreign) = (hub_seed_id(0), hub_seed_id(1));
        let mut store = hub.store();
        for id in [&chat, &foreign] {
            store[id]["cwd"] = json!(t.project());
        }
        store[&foreign]["archived"] = json!(true);
        hub.set_store(&store);
        let record = t.app.state::<Arc<Chats>>();
        record.workspace().unwrap().record().add(&chat, &t.project()).unwrap();
        t.call("chat_rename", json!({ "chat": chat, "name": "Work title" })).unwrap();
        assert_eq!(t.call("chat_folders", json!({})).unwrap()["chats"][0]["title"], "Work title");
        t.call("chat_archive", json!({ "chat": chat })).unwrap();
        assert_eq!(t.call("chat_folders", json!({})).unwrap()["chats"], json!([]));
        let rows = t.call("chat_folders", json!({ "archived": true })).unwrap()["chats"].as_array().unwrap().clone();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["chat"], chat);
        assert_eq!(t.call("chat_unarchive", json!({ "chat": foreign })).unwrap_err()["kind"], "not_ours");
        t.call("chat_unarchive", json!({ "chat": chat })).unwrap();
        assert_eq!(t.call("chat_folders", json!({})).unwrap()["chats"][0]["chat"], chat);

        let ws = record.workspace().unwrap();
        // The archive applied in Codex, but its local record still says active.
        t.call("chat_close", json!({})).unwrap();
        let mut store = hub.store();
        store[&chat]["archived"] = json!(true);
        hub.set_store(&store);
        assert_eq!(ws.record().location(&chat).unwrap().map(|(_, archived)| archived), Some(false));
        assert_eq!(t.call("chat_folders", json!({})).unwrap()["chats"], json!([]));
        assert_eq!(t.call("chat_folders", json!({ "archived": true })).unwrap()["chats"][0]["chat"], chat);
        t.call("chat_unarchive", json!({ "chat": chat })).unwrap();

        // A lost Unarchive reply leaves the reverse mismatch. The active chat still opens.
        ws.record().change_after(&chat, Some(true), || Ok(())).unwrap();
        assert_eq!(t.call("chat_folders", json!({ "archived": true })).unwrap()["chats"], json!([]));
        assert_eq!(t.call("chat_folders", json!({})).unwrap()["chats"][0]["chat"], chat);
        assert_eq!(t.call("chat_open", json!({ "chat": chat })).unwrap()["folder"], json!(t.project()));
    }

    #[test]
    fn manage_text_chats_even_with_a_corrupt_folder_record() {
        use std::os::unix::fs::PermissionsExt;
        let hub = HubFake::new("ok", (2, 0), &[]);
        let folder = crate::testkit::FolderFake::new("ok");
        let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
        let state = t.app.state::<Arc<Chats>>();
        state.workspace().unwrap().record().chats().unwrap();
        let record = t.data.join("data/folder-chats/record.json");
        std::fs::write(&record, "broken").unwrap();
        std::fs::set_permissions(&record, std::fs::Permissions::from_mode(0o600)).unwrap();
        t.call("chat_rename", json!({ "chat": hub_seed_id(0), "name": "Still ours" })).unwrap();
        t.call("chat_open", json!({ "chat": hub_seed_id(0) })).unwrap();
        t.call("chat_archive", json!({ "chat": hub_seed_id(0) })).unwrap();
        t.call("chat_delete", json!({ "chat": hub_seed_id(1) })).unwrap();
        assert_eq!(std::fs::read_to_string(record).unwrap(), "broken");
    }

    #[test]
    fn manage_archive_releases_the_live_folder_process() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let folder = crate::testkit::FolderFake::new("ok");
        let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
        let new = t.call("chat_new", json!({ "folder": t.project() })).unwrap();
        let chat = new["chat"].as_str().unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "hello" })).unwrap();
        t.call("chat_archive", json!({ "chat": chat })).unwrap();
        assert_eq!(folder.request("thread/archive")["threadId"], chat);
        assert_eq!(t.call("chat_send", json!({ "chat": chat, "text": "gone" })).unwrap_err()["kind"], "not_open");
        let state = t.app.state::<Arc<Chats>>();
        assert_eq!(state.workspace().unwrap().record().location(chat).unwrap(), Some((t.project(), true)));
        folder.assert_none_running();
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
        b.chats.chats.lock().unwrap().insert("stand-in".into(), Entry::new(&hub_seed_id(1), None, Arc::new(saved_turns())));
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
            let turn = entry.turn.begin(label, timeout)?;
            chats.conversation(&entry, since).and_then(|c| c.run(&turn, text, |_| {}))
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

    #[test]
    fn a_stop_while_the_chat_is_still_opening_for_the_send_is_kept_and_nothing_goes_to_codex() {
        let fake = HubFake::new("ok", (1, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        let id = hub_seed_id(0);
        assert!(!b.chats.open(&id, since).unwrap().loaded);
        b.chats.release(&id); // not open in Codex: the next send resumes it first
        let entry = b.chats.entry(&id).unwrap();
        let starts = || fake.methods().iter().filter(|m| *m == "turn/start").count();
        // the send begins and waits to open the chat (another opening holds it)
        let lock = b.chats.open_lock(&id);
        let held = lock.lock().unwrap();
        let send = {
            let (chats, entry) = (b.chats.clone(), entry.clone());
            std::thread::spawn(move || chats.send(&entry, since, 1, "slow answer", |_| {}))
        };
        let until = Instant::now() + SHORT;
        while entry.turn.phase() != codex::Phase::Starting {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
        b.chats.stop(&entry, Some(1)); // no conversation yet: the Stop is kept in the turn
        assert_eq!(entry.turn.phase(), codex::Phase::Stopping);
        drop(held);
        assert!(matches!(send.join().unwrap(), Err(CodexError::NotSent)), "its own result: the screen puts the text back");
        assert_eq!(starts(), 0, "the stopped turn never went to Codex");
        assert_eq!(entry.turn.phase(), codex::Phase::Idle);
        assert!(b.chats.hub(since).unwrap().alive());
        assert!(b.chats.send(&entry, since, 2, "now", |_| {}).is_ok());
    }

    #[test]
    fn a_release_while_a_turn_begins_waits_its_turn_and_never_cuts_it() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        let a = b.chats.new_chat(since).unwrap().chat;
        let entry = b.chats.entry(&a).unwrap();
        let turn = entry.turn.begin(1, SHORT).unwrap(); // a worker began the turn and holds the conversation
        let conv = b.chats.conversation(&entry, since).unwrap();
        b.chats.release(&a); // the screen switched away at that moment
        assert!(entry.live().is_some(), "a turn has begun: the chat is not released");
        assert!(!fake.methods().contains(&"thread/unsubscribe".to_owned()));
        assert!(conv.run(&turn, "hello", |_| {}).is_ok());
        drop(turn);
        b.chats.release(&a); // idle now: released
        fake.wait_for_method("thread/unsubscribe");
        assert!(entry.live().is_none());
        assert!(b.chats.hub(since).unwrap().alive(), "the shared process was never stopped");
        fake.assert_no_process_but_one();
    }

    #[test]
    fn one_answer_per_turn_also_when_a_stop_moves_its_deadline() {
        // the turn's own timeout (1 s) passes while it waits for Stop; Codex then completes it (2 s) with a steer in it
        let fake = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        let a = b.chats.new_chat(since).unwrap().chat;
        let send = send_on(&b.chats, &a, since, 1, "late answer", Duration::from_secs(1));
        wait_running(&b.chats, &[&a]);
        let conv = b.chats.entry(&a).unwrap().live().unwrap();
        assert_eq!(conv.steer(1, "and this", SHORT).unwrap().turn, 1);
        conv.stop();
        let parts = send.join().unwrap().unwrap();
        assert_eq!(parts.len(), 2, "the part before the steer is kept: {parts:?}");
        assert!(parts[0].starts_with("tick"), "{parts:?}");
    }

    #[test]
    fn a_stop_that_comes_in_before_its_send_is_kept_by_number_and_nothing_goes_to_codex() {
        // the two commands run on different threads (chat_stop on the main one, chat_send's worker on the pool): the
        // Stop can run first. It names the turn, so that turn begins stopped (Security and Tester, #53 round 2).
        let fake = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&fake.program());
        let a = t.new_chat();
        let starts = || fake.methods().iter().filter(|m| *m == "turn/start").count();
        assert_eq!(t.call("chat_stop", json!({ "chat": a, "turn": 1 })), Ok(Value::Null));
        assert_eq!(t.call("chat_send", json!({ "chat": a, "text": "slow answer" })).unwrap_err()["kind"], "not_sent");
        assert_eq!(starts(), 0, "nothing went to Codex");
        // a Stop for a turn that already ended changes nothing; the next turn goes out
        assert_eq!(t.call("chat_stop", json!({ "chat": a, "turn": 1 })), Ok(Value::Null));
        assert_eq!(t.call("chat_send", json!({ "chat": a, "text": "hello" })).unwrap()["turn"], 2);
        assert_eq!(starts(), 1);
    }

    #[test]
    fn a_stop_interrupts_through_the_turn_itself_even_with_no_conversation_at_hand() {
        // the Stop no longer picks a conversation before it takes the turn's lock: a turn id that came in just
        // before it is interrupted through the turn's own route (Security and Tester, #53 round 2)
        let fake = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        let a = b.chats.new_chat(since).unwrap().chat;
        let send = send_on(&b.chats, &a, since, 1, "slow answer", SHORT);
        wait_running(&b.chats, &[&a]);
        let entry = b.chats.entry(&a).unwrap();
        entry.conv.lock().unwrap().take(); // as if the Stop had looked before the conversation was there
        let stopped_at = Instant::now();
        b.chats.stop(&entry, Some(1));
        assert!(matches!(send.join().unwrap(), Err(CodexError::Stopped)));
        assert!(stopped_at.elapsed() < Duration::from_secs(2), "interrupted at once, not after the slow answer: {:?}", stopped_at.elapsed());
        assert!(fake.methods().contains(&"turn/interrupt".to_owned()));
    }

    #[test]
    fn a_steer_after_codex_restarts_never_takes_a_confirmation_from_the_process_before() {
        // request ids start again in every Codex process; a chat's shown steers last across them (Tester, #53 round 2)
        let fake = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        let a = b.chats.new_chat(since).unwrap().chat;
        let first = send_on(&b.chats, &a, since, 1, "stay a while", SHORT);
        wait_running(&b.chats, &[&a]);
        let conv = b.chats.entry(&a).unwrap().live().unwrap();
        for _ in 0..12 {
            assert_eq!(conv.steer(1, "seen", SHORT).unwrap().turn, 1);
        }
        conv.stop();
        drop(first.join().unwrap());
        b.chats.close(); // Codex stops; the chat's turn state stays
        let since = b.chats.epoch();
        let send = send_on(&b.chats, &a, since, 2, "stay a while", SHORT);
        wait_running(&b.chats, &[&a]);
        let conv = b.chats.entry(&a).unwrap().live().unwrap();
        // Codex takes these steers and never shows them: none may count as shown
        for i in 0..20 {
            let r = conv.steer(2, "unseen", Duration::from_millis(60));
            assert!(r.is_err(), "steer {i} took an old process's confirmation: {r:?}");
        }
        conv.stop();
        drop(send.join().unwrap());
    }

    #[test]
    fn a_new_chat_whose_first_send_codex_never_answered_can_be_sent_again() {
        let fake = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        // never saved (no reply, nothing written): a new thread stands in for it, under the same key
        let a = b.chats.new_chat(since).unwrap().chat;
        let first = send_on(&b.chats, &a, since, 1, "mute please", Duration::from_millis(600)).join().unwrap();
        assert!(matches!(first, Err(CodexError::ProcessDied)), "{first:?}");
        assert!(send_on(&b.chats, &a, since, 2, "again", SHORT).join().unwrap().is_ok(), "sent again in the same chat");
        assert_ne!(*b.chats.entry(&a).unwrap().thread.lock().unwrap(), a, "a stand-in");
        // saved by Codex before it went silent: resumed, never replaced by a stand-in
        let c = b.chats.new_chat(b.chats.epoch()).unwrap().chat;
        let since = b.chats.epoch();
        let first = send_on(&b.chats, &c, since, 1, "hush please", Duration::from_millis(600)).join().unwrap();
        assert!(matches!(first, Err(CodexError::ProcessDied)), "{first:?}");
        assert!(send_on(&b.chats, &c, since, 2, "again", SHORT).join().unwrap().is_ok());
        assert_eq!(*b.chats.entry(&c).unwrap().thread.lock().unwrap(), c, "the saved thread itself");
        let page = b.chats.list(None, b.chats.epoch()).unwrap();
        assert_eq!(page.chats.iter().filter(|r| r.chat == c).count(), 1, "one row, no copy");
    }

    /// One random move of a chat's turn, from one of several threads at once (see the seeded test below)
    type Ends = Mutex<Vec<(String, Result<Vec<String>, CodexError>, Duration)>>;

    /// One random move of a chat's turn, from one of several threads at once (see the seeded test below).
    /// `sends` gets every plain send's end, `stopped` every end of a turn that was stopped.
    fn random_move(chats: &Arc<Chats>, pick: u64, since: u64, sends: &Ends, slow_stopped: &Ends) {
        let chat = hub_seed_id((pick / 8 % 2).into());
        let Some(entry) = chats.entry(&chat) else { return };
        match pick % 8 {
            0 | 1 => {
                let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
                let began = Instant::now();
                let result = if pick.is_multiple_of(2) {
                    chats.send(&entry, since, label, "hi", |_| {})
                } else {
                    // a worker that holds the chat's conversation and runs a moment later (a release can come then)
                    entry.turn.begin(label, SHORT).and_then(|turn| {
                        let conv = chats.conversation(&entry, since)?;
                        std::thread::sleep(Duration::from_millis(pick % 6));
                        conv.run(&turn, "hi", |_| {})
                    })
                };
                sends.lock().unwrap().push((chat, result, began.elapsed()));
            }
            2 if pick.is_multiple_of(5) => {
                // a turn whose own timeout passes while it waits for Stop, and which Codex then completes with a steer
                // in it: its one answer keeps the part before the steer
                let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
                let Ok(turn) = entry.turn.begin(label, Duration::from_millis(300)) else { return };
                let helper = {
                    let (chats, entry) = (chats.clone(), entry.clone());
                    std::thread::spawn(move || {
                        let until = Instant::now() + Duration::from_secs(2);
                        let conv = loop {
                            match entry.live().filter(|c| c.running()) {
                                Some(c) => break Some(c),
                                None if Instant::now() < until => std::thread::sleep(Duration::from_millis(2)),
                                None => break None,
                            }
                        };
                        let steered = conv.is_some_and(|c| c.steer(label, "and this", SHORT).is_ok());
                        chats.stop(&entry, Some(label));
                        steered
                    })
                };
                let began = Instant::now();
                let result = chats.conversation(&entry, since).and_then(|c| c.run(&turn, "brief answer", |_| {}));
                let steered = helper.join().unwrap();
                drop(turn);
                if steered && let Ok(parts) = &result {
                    // one part before the steer, one after (and one more for each steer another thread added)
                    assert!(parts.len() >= 2, "pick {pick}: the part before the steer was lost: {parts:?} after {:?}", began.elapsed());
                }
            }
            2 => {
                // a turn that runs until it is stopped: stopped at a random moment after it began (while the chat
                // is still opening, before or after its turn id)
                if pick.is_multiple_of(3) {
                    chats.release(&chat); // often: the chat is opened again for this turn, so the Stop can come first
                }
                let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
                let Ok(turn) = entry.turn.begin(label, SHORT) else { return };
                let stopper = {
                    let (chats, entry, wait) = (chats.clone(), entry.clone(), if pick.is_multiple_of(2) { pick % 3 } else { pick % 40 });
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(wait));
                        chats.stop(&entry, Some(label));
                    })
                };
                let began = Instant::now();
                let result = chats.conversation(&entry, since).and_then(|c| c.run(&turn, "stay until stopped", |_| {}));
                stopper.join().unwrap();
                drop(turn);
                slow_stopped.lock().unwrap().push((chat, result, began.elapsed()));
            }
            3 if pick.is_multiple_of(3) => {
                // a Stop that comes in before its send: that send begins stopped and sends nothing
                let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
                chats.stop(&entry, Some(label));
                let began = Instant::now();
                let result = chats.send(&entry, since, label, "hi", |_| {});
                assert!(matches!(result, Err(CodexError::NotSent | CodexError::Busy)), "pick {pick}: a send stopped before it came in ended {result:?}");
                sends.lock().unwrap().push((chat, result, began.elapsed()));
            }
            3 => chats.stop(&entry, if pick.is_multiple_of(2) { None } else { Some(entry.turns.load(Ordering::SeqCst)) }),
            4 | 5 => chats.release(&chat),
            6 => drop(chats.open(&chat, since)),
            _ => {
                if let Some(c) = entry.live() {
                    drop(c.steer(entry.turns.load(Ordering::SeqCst), "and this", Duration::from_millis(500)));
                }
            }
        }
    }

    #[test]
    fn seeded_turn_moves_send_stop_release_open_and_steer_across_threads() {
        // every move of a chat's turn from 5 threads at once, on a Codex that always confirms: the shared process
        // must never be stopped, a stopped turn always ends stopped (never lost before or after its turn id), and a
        // release never cuts a turn that has begun
        let runs: u64 = std::env::var("S8_RUST_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
        for seed in 0..runs {
            let fake = HubFake::new("ok", (2, 0), &[]);
            let b = Bare::new(&fake);
            let since = b.chats.epoch();
            for i in 0..2 {
                b.chats.open(&hub_seed_id(i), since).unwrap();
            }
            let mut r = rng(seed + 101);
            let plans: Vec<Vec<(u64, u64)>> = (0..5).map(|_| (0..8).map(|_| (r(1_000), r(15))).collect()).collect();
            let slow: Arc<Ends> = Arc::default();
            let sends: Arc<Ends> = Arc::default();
            let go = Arc::new(std::sync::Barrier::new(5));
            let threads: Vec<_> = plans
                .into_iter()
                .map(|plan| {
                    let (chats, go, slow, sends) = (b.chats.clone(), go.clone(), slow.clone(), sends.clone());
                    std::thread::spawn(move || {
                        go.wait();
                        for (pick, gap) in plan {
                            std::thread::sleep(Duration::from_millis(gap));
                            random_move(&chats, pick, since, &sends, &slow);
                        }
                    })
                })
                .collect();
            threads.into_iter().for_each(|t| t.join().unwrap());
            for (chat, result, took) in slow.lock().unwrap().iter() {
                assert!(matches!(result, Err(CodexError::Stopped | CodexError::NotSent)), "seed {seed}: a stopped turn in {chat} ended {result:?} after {took:?}");
                assert!(*took < Duration::from_secs(3), "seed {seed}: the Stop was lost until the turn ended by itself: {took:?}");
            }
            // no close and a Codex that always answers: a send ends answered, busy (another turn of the chat), or
            // stopped (a Stop move hit it); never cut off (closed), timed out or with Codex dead
            for (chat, result, took) in sends.lock().unwrap().iter() {
                assert!(matches!(result, Ok(_) | Err(CodexError::Busy | CodexError::Stopped | CodexError::NotSent)), "seed {seed}: a send in {chat} ended {result:?} after {took:?}");
            }
            assert_eq!(fake.methods().iter().filter(|m| *m == "initialize").count(), 1, "seed {seed}: the shared process was stopped");
            assert!(b.chats.hub(since).unwrap().alive(), "seed {seed}");
            for i in 0..2 {
                let entry = b.chats.entry(&hub_seed_id(i)).unwrap();
                assert_eq!(entry.turn.phase(), codex::Phase::Idle, "seed {seed}");
                let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
                assert!(b.chats.send(&entry, since, label, "check", |_| {}).is_ok(), "seed {seed}: chat {i} lost its route");
            }
            fake.assert_no_process_but_one();
        }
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
                    drop(chats.send(&entry, since, turn, "hi", |_| {}));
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
            b.chats.chats.lock().unwrap().insert("stand-in".into(), Entry::new(&hub_seed_id(2), None, Arc::new(saved_turns())));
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
                            let sent = entry.map(|e| chats.send(&e, stale, 99, "from before the close", |_| {}));
                            assert!(matches!(sent, None | Some(Err(CodexError::Closed | CodexError::Busy))), "seed {seed}: a send from before the close went out: {sent:?}");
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

    // ---- S10: folder chats ----

    fn events_named(t: &TestApp, name: &str) -> Vec<Value> {
        t.events.lock().unwrap().iter().filter(|(n, _)| *n == name).map(|(_, p)| p.clone()).collect()
    }

    /// The `n`th card (from 1), once it has come
    fn nth_card(t: &TestApp, n: usize) -> Value {
        wait_for(&t.events, |e| e.iter().filter(|(name, _)| *name == APPROVAL).count() >= n);
        events_named(t, APPROVAL)[n - 1].clone()
    }

    fn approve(t: &TestApp, chat: &str, card: &Value, decision: &str) -> Result<Value, Value> {
        t.call("chat_approve", json!({ "chat": chat, "turn": card["turn"], "nonce": card["nonce"], "decision": decision }))
    }

    fn grant(path: &Path) -> Value {
        json!({ "permissions": { "fileSystem": { "entries": [{ "path": { "type": "path", "path": path }, "access": "write" }], "write": [path] } }, "scope": "turn" })
    }

    fn folder_app(card_timeout: Duration) -> (TestApp, HubFake, crate::testkit::FolderFake) {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        (TestApp::folder(&hub.program(), &folder.program(), card_timeout), hub, folder)
    }

    #[test]
    fn a_folder_chat_shows_its_activity_and_asks_with_cards() {
        let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
        let made = t.call("chat_new", json!({ "folder": t.data.join("project") })).unwrap();
        let chat = made["chat"].as_str().unwrap().to_owned();
        assert_eq!(made["folder"], json!(t.project()), "its real path");
        let out = t.project().join("out.txt");
        let send = t.send_in_background(&chat, &format!("ask files {}", out.display()));
        let first = nth_card(&t, 1);
        assert_eq!((&first["kind"], &first["paths"], &first["chat"], &first["turn"]), (&json!("files"), &json!([{ "path": out, "access": "write" }]), &json!(chat), &json!(1)));
        let wrong = json!({ "turn": 1, "nonce": "0".repeat(32) });
        assert_eq!(approve(&t, &chat, &wrong, "once").unwrap_err()["kind"], "not_waiting");
        assert_eq!(approve(&t, &chat, &json!({ "turn": 2, "nonce": first["nonce"] }), "once").unwrap_err()["kind"], "not_waiting", "another turn");
        approve(&t, &chat, &first, "once").unwrap();
        assert_eq!(approve(&t, &chat, &first, "once").unwrap_err()["kind"], "not_waiting", "taken once");
        approve(&t, &chat, &nth_card(&t, 2), "chat").unwrap(); // the same ask again: allow once is not remembered
        let tool = nth_card(&t, 3);
        assert_eq!((&tool["kind"], &tool["server"], &tool["tool"], &tool["arguments"]), (&json!("mcp"), &json!("demo"), &json!("echo"), &json!("{\"text\":\"hi\"}")));
        approve(&t, &chat, &tool, "chat").unwrap();
        // the second tool call and the patch of the allowed file are answered with no card
        let answer = send.join().unwrap().unwrap();
        let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
        let accept = json!({ "action": "accept", "content": {} });
        assert_eq!(got, json!([grant(&out), grant(&out), accept, accept, no_card(), { "decision": "accept" }]));
        assert_eq!(events_named(&t, APPROVAL).len(), 3);
        let activity = events_named(&t, ACTIVITY);
        assert!(activity.iter().any(|a| a["chat"] == chat.as_str() && a["turn"] == 1 && a["kind"] == "fileChange" && a["item"] == "f7"), "{activity:?}");
        assert!(events_named(&t, APPROVAL_CLOSED).is_empty());
        let start = folder.request("thread/start");
        assert_eq!(start["cwd"], json!(t.project()));
    }

    /// What the four requests that never get a card received (Security 2b): no, or an error for the unknown one
    fn no_card() -> Value {
        json!({ "command": { "decision": "decline" }, "unknown": null, "url": { "action": "decline" }, "plain": { "action": "decline" } })
    }

    #[test]
    fn a_card_nobody_answers_is_declined_when_it_times_out() {
        let (t, _hub, _folder) = folder_app(Duration::from_millis(150));
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let out = t.project().join("out.txt");
        let answer = t.send_in_background(&chat, &format!("ask files {}", out.display())).join().unwrap().unwrap();
        let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
        let none = json!({ "permissions": {}, "scope": "turn" });
        let declined = json!({ "action": "decline" });
        assert_eq!(got, json!([none, none, declined, declined, no_card(), { "decision": "decline" }]));
        let closed = events_named(&t, APPROVAL_CLOSED);
        assert_eq!(closed.len(), 5);
        assert!(closed.iter().all(|c| c["reason"] == "timeout" && c["chat"] == chat.as_str()), "{closed:?}");
    }

    #[test]
    fn stop_declines_the_waiting_card_and_every_later_request() {
        let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let send = t.send_in_background(&chat, &format!("ask files {}", t.project().join("out.txt").display()));
        let card = nth_card(&t, 1);
        assert_eq!(t.call("chat_stop", json!({ "chat": chat })), Ok(Value::Null));
        wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == APPROVAL_CLOSED && p["nonce"] == card["nonce"] && p["reason"] == "stopped"));
        // the fake goes on asking (it reads the interrupt only after its turn): each later request is declined
        let answer = send.join().unwrap().unwrap();
        let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
        let none = json!({ "permissions": {}, "scope": "turn" });
        let declined = json!({ "action": "decline" });
        assert_eq!(got, json!([none, none, declined, declined, no_card(), { "decision": "decline" }]));
        assert_eq!(events_named(&t, APPROVAL).len(), 1, "no card after the Stop");
    }

    #[test]
    fn quitting_declines_a_waiting_card_and_stops_the_folder_process() {
        let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let send = t.send_in_background(&chat, &format!("ask files {}", t.project().join("out.txt").display()));
        let card = nth_card(&t, 1);
        assert_eq!(t.call("chat_close", json!({})), Ok(Value::Null));
        wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == APPROVAL_CLOSED && p["nonce"] == card["nonce"] && p["reason"] == "quit"));
        assert_eq!(send.join().unwrap().unwrap_err()["kind"], "closed");
        folder.assert_none_running();
    }

    /// Lead #75: a Stop for a turn that has not begun yet stops nothing that runs, so it closes no card; a Stop of
    /// the running turn closes its card
    #[test]
    fn a_stop_for_a_turn_not_begun_closes_no_card() {
        let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let send = t.send_in_background(&chat, &format!("ask files {}", t.project().join("out.txt").display()));
        let first = nth_card(&t, 1);
        assert_eq!(t.call("chat_stop", json!({ "chat": chat, "turn": 5 })), Ok(Value::Null));
        std::thread::sleep(Duration::from_millis(100));
        assert!(events_named(&t, APPROVAL_CLOSED).is_empty(), "no card closed");
        approve(&t, &chat, &first, "once").unwrap(); // it still waits for the owner
        let second = nth_card(&t, 2);
        assert_eq!(t.call("chat_stop", json!({ "chat": chat, "turn": 1 })), Ok(Value::Null));
        wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == APPROVAL_CLOSED && p["nonce"] == second["nonce"] && p["reason"] == "stopped"));
        send.join().unwrap().unwrap();
    }

    /// Security #75: requests an ended turn left behind are declined before the next turn begins, and a request with
    /// no turn id is never this turn's, also an MCP prompt while the turn runs (Lead's ruling, PR 3 probe): no card
    #[test]
    fn requests_left_from_an_earlier_turn_never_become_cards() {
        let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        t.send_in_background(&chat, "late request").join().unwrap().unwrap();
        std::thread::sleep(Duration::from_millis(200)); // the late requests reach the lane
        let answer = t.send_in_background(&chat, "report late").join().unwrap().unwrap();
        let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
        let none = json!({ "permissions": {}, "scope": "turn" });
        assert_eq!(got, json!([none, { "action": "decline" }, none, { "action": "decline" }]));
        assert!(events_named(&t, APPROVAL).is_empty(), "no card");
    }

    /// Tester #75: a close that comes after a folder process started but before its chat was kept stops it; the
    /// command fails `closed` and leaves nothing running
    #[test]
    fn a_close_while_a_folder_chat_is_handed_over_stops_its_process() {
        let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
        let chats = t.app.state::<Arc<Chats>>().inner().clone();
        let weak = Arc::downgrade(&chats);
        *chats.before_keep.lock().unwrap() = Some(Box::new(move || weak.upgrade().unwrap().close()));
        assert_eq!(t.call("chat_new", json!({ "folder": t.project() })).unwrap_err()["kind"], "closed");
        assert!(chats.chats.lock().unwrap().is_empty());
        folder.assert_none_running();
    }

    #[test]
    fn a_refused_folder_starts_nothing() {
        let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
        for refused in [t.data.join("data"), t.data.clone(), PathBuf::from("/")] {
            std::fs::create_dir_all(t.data.join("data")).unwrap();
            let err = t.call("chat_new", json!({ "folder": refused })).unwrap_err();
            assert_eq!(err["kind"], "folder_refused", "{refused:?}");
            assert!(err["why"].is_string(), "the screen names the rule: {err}");
        }
        assert_eq!(t.call("chat_new", json!({ "folder": "/" })).unwrap_err()["why"], "system");
        assert!(folder.never_started());
        // without folder chats (not macOS), a folder chat is refused and text-only chats are unchanged
        let plain = TestApp::new(&HubFake::new("ok", (0, 0), &[]).program());
        assert_eq!(plain.call("chat_new", json!({ "folder": t.project() })).unwrap_err()["kind"], "unsafe");
        assert_eq!(plain.call("chat_folders", json!({})).unwrap_err()["kind"], "unsafe");
    }

    /// Tester #76: a saved folder chat whose folder became a link fails `folder_refused` with the reason and its folder
    #[test]
    fn reopening_a_folder_chat_whose_folder_is_now_refused_says_why_and_where() {
        let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let real = std::fs::canonicalize(t.project()).unwrap();
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        std::fs::rename(&real, t.data.join("moved")).unwrap();
        std::os::unix::fs::symlink(t.data.join("moved"), &real).unwrap();
        let err = t.call("chat_open", json!({ "chat": chat })).unwrap_err();
        assert_eq!((&err["kind"], &err["why"], &err["path"], &err["chat"]), (&json!("folder_refused"), &json!("symlink"), &json!(real), &json!(chat)));
    }

    #[test]
    fn a_released_folder_chat_reopens_in_its_folder() {
        let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let starts = folder.start_count();
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        folder.assert_none_running();
        let opened = t.call("chat_open", json!({ "chat": chat })).unwrap();
        assert_eq!((&opened["loaded"], &opened["turns"]), (&json!(false), &json!([])));
        let real = std::fs::canonicalize(t.project()).unwrap();
        assert_eq!(opened["folder"], json!(real), "the screen shows its folder");
        assert!(folder.start_count() > starts, "a new folder process");
        assert_eq!(folder.request("thread/resume")["threadId"], json!(chat));
        let again = t.call("chat_open", json!({ "chat": chat })).unwrap();
        assert_eq!((&again["loaded"], &again["folder"]), (&json!(true), &json!(real)));
    }

    /// S10 "Choose folder…": the dialog's pick passes rule 3 before the screen gets it (its real path); a refused one
    /// fails with why and the path picked; cancelled is `None`; without folder chats it fails `unsafe`
    #[test]
    fn a_chosen_folder_is_checked_before_the_screen_gets_it() {
        let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
        let chats = t.app.state::<Arc<Chats>>();
        let real = std::fs::canonicalize(t.project()).unwrap();
        assert_eq!(chats.chosen_folder(Some(t.project())).unwrap(), Some(real.to_string_lossy().into_owned()));
        assert_eq!(chats.chosen_folder(None).unwrap(), None);
        let err = chats.chosen_folder(Some(PathBuf::from("/"))).unwrap_err();
        assert_eq!((err.kind, err.why, err.path.as_deref()), ("folder_refused", Some("system"), Some("/")));
        let link = t.data.join("link");
        std::os::unix::fs::symlink(t.project(), &link).unwrap();
        assert_eq!(chats.chosen_folder(Some(link)).unwrap_err().why, Some("symlink"));
        assert!(folder.never_started(), "checking starts nothing");
        let plain = TestApp::new(&HubFake::new("ok", (0, 0), &[]).program());
        assert_eq!(plain.app.state::<Arc<Chats>>().chosen_folder(Some(PathBuf::from("/tmp"))).unwrap_err().kind, "unsafe");
    }

    /// S10 default: a new chat offers the folder of the newest folder chat, while that folder still passes rule 3
    /// as it is; else (none, moved, a link now) the chat is text-only
    #[test]
    fn a_new_chat_takes_the_last_folder_that_still_passes() {
        let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
        let plain = t.call("chat_new", json!({ "last": true })).unwrap();
        assert!(plain.get("folder").is_none() && folder.never_started(), "no folder chat yet: text-only");
        let real = std::fs::canonicalize(t.project()).unwrap();
        let first = t.call("chat_new", json!({ "folder": t.project() })).unwrap();
        assert_eq!(first["folder"], json!(real));
        let other = t.data.join("other");
        std::fs::create_dir_all(&other).unwrap();
        let other = std::fs::canonicalize(other).unwrap();
        t.call("chat_new", json!({ "folder": other })).unwrap();
        assert_eq!(t.call("chat_new", json!({ "last": true })).unwrap()["folder"], json!(other), "the newest");
        std::fs::rename(&other, t.data.join("other-moved")).unwrap();
        assert_eq!(t.call("chat_new", json!({ "last": true })).unwrap()["folder"], json!(real), "a moved one is skipped");
        std::os::unix::fs::symlink(t.data.join("other-moved"), &other).unwrap();
        assert_eq!(t.call("chat_new", json!({ "last": true })).unwrap()["folder"], json!(real), "a link now: skipped");
        assert!(t.call("chat_new", json!({})).unwrap().get("folder").is_none(), "no `last`: text-only, as before");
    }

    #[test]
    fn the_folder_list_shows_only_recorded_chats_codex_confirms_in_a_folder_that_passes() {
        let (t, hub, _folder) = folder_app(CARD_TIMEOUT);
        let project = t.project();
        let id = |n: u32| format!("01a23c62-33c1-7d61-99f5-{n:012x}");
        let thread = |n: u32, cwd: &Path, title: &str| (id(n), json!({ "id": id(n), "cwd": cwd, "createdAt": 1_700_000_000 + n, "updatedAt": 1_700_000_000 + n,
            "preview": title, "missing": false, "turns": [] }));
        let gone = t.data.join("gone");
        std::fs::create_dir_all(&gone).unwrap();
        let gone = std::fs::canonicalize(gone).unwrap();
        // 1 and 2: the app's, saved; 3: recorded, never saved; 4: a CLI thread in the same folder; 5: a folder now refused
        let store: serde_json::Map<String, Value> = [thread(1, &project, "first"), thread(2, &project, "second"), thread(4, &project, "cli"), thread(5, &gone, "moved")].into_iter().collect();
        hub.set_store(&Value::Object(store));
        let chats = t.app.state::<Arc<Chats>>();
        let ws = chats.workspace.as_ref().unwrap();
        for (n, folder) in [(1, &project), (2, &project), (3, &project), (5, &gone)] {
            ws.record().add(&id(n), folder).unwrap();
        }
        std::fs::rename(&gone, t.data.join("data-moved")).unwrap();
        std::os::unix::fs::symlink(t.data.join("data-moved"), &gone).unwrap(); // the folder became a link
        let list = t.call("chat_folders", json!({})).unwrap();
        assert_eq!(list["partial"], false);
        let shown: Vec<(&str, &str, &str)> = list["chats"].as_array().unwrap().iter().map(|c| (c["chat"].as_str().unwrap(), c["title"].as_str().unwrap(), c["folder"].as_str().unwrap())).collect();
        let p = project.to_string_lossy();
        assert_eq!(shown, [(id(2).as_str(), "second", p.as_ref()), (id(1).as_str(), "first", p.as_ref())]);
    }

    /// Tester #75: no page cap. A recorded chat behind more than 20 pages of CLI threads in its folder is found;
    /// with no time left the list says it is partial
    #[test]
    fn the_folder_list_pages_on_past_many_cli_threads_or_says_it_is_partial() {
        let (t, hub, _folder) = folder_app(CARD_TIMEOUT);
        let project = t.project();
        let id = |n: u32| format!("01a23c62-33c1-7d61-99f5-{n:012x}");
        let thread = |n: u32| (id(n), json!({ "id": id(n), "cwd": project, "createdAt": 1_700_000_000 + n, "updatedAt": 1_700_000_000 + n,
            "preview": format!("t{n}"), "missing": false, "turns": [] }));
        // ours is the oldest; 2,200 newer CLI threads in the same folder fill 22 pages first
        let store: serde_json::Map<String, Value> = (1..=2_201).map(thread).collect();
        hub.set_store(&Value::Object(store));
        let chats = t.app.state::<Arc<Chats>>().inner().clone();
        chats.workspace.as_ref().unwrap().record().add(&id(1), &project).unwrap();
        let list = t.call("chat_folders", json!({})).unwrap();
        assert_eq!((list["partial"].clone(), list["chats"][0]["chat"].clone()), (json!(false), json!(id(1))));
        assert!(hub.methods().iter().filter(|m| *m == "thread/list").count() >= 23, "paged past 20 pages");
        let none = chats.folder_list_within(chats.epoch(), Duration::ZERO).unwrap();
        assert_eq!((none.partial, none.chats.len()), (true, 0));
    }

    /// Tester #76: the time runs out while a page is on its way: the chats found so far stay, and the list is partial
    #[test]
    fn a_folder_list_that_runs_out_of_time_on_a_page_keeps_what_it_found() {
        let (hub, folder) = (HubFake::new("list_slow", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder(&hub.program(), &folder.program(), CARD_TIMEOUT);
        let project = t.project();
        let id = |n: u32| format!("01a23c62-33c1-7d61-99f5-{n:012x}");
        let thread = |n: u32| (id(n), json!({ "id": id(n), "cwd": project, "createdAt": 1_700_000_000 + n, "updatedAt": 1_700_000_000 + n,
            "preview": format!("t{n}"), "missing": false, "turns": [] }));
        hub.set_store(&Value::Object((1..=150).map(thread).collect()));
        let chats = t.app.state::<Arc<Chats>>().inner().clone();
        let record = chats.workspace.as_ref().unwrap().record();
        record.add(&id(1), &project).unwrap(); // on page 2, which comes after 8 s
        record.add(&id(150), &project).unwrap(); // the newest: page 1
        let list = chats.folder_list_within(chats.epoch(), Duration::from_secs(3)).unwrap(); // page 1 in time, also on a busy CI
        assert!(list.partial);
        assert_eq!(list.chats.iter().map(|c| c.info.chat.clone()).collect::<Vec<_>>(), [id(150)]);
    }

    /// S10 PR 4: Codex's start counts in the list's budget: still starting past it, the list is partial at once; the
    /// start goes on, and the next ask finds it ready
    #[test]
    fn a_hub_still_starting_past_the_budget_makes_the_folder_list_partial() {
        let (hub, folder) = (HubFake::new("start_slow", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder(&hub.program(), &folder.program(), CARD_TIMEOUT);
        let id = "01a23c62-33c1-7d61-99f5-000000000001";
        hub.set_store(&json!({ id: { "id": id, "cwd": t.project(), "createdAt": 1_700_000_000, "updatedAt": 1_700_000_000, "preview": "t", "missing": false, "turns": [] } }));
        let chats = t.app.state::<Arc<Chats>>().inner().clone();
        chats.workspace.as_ref().unwrap().record().add(id, &t.project()).unwrap();
        let at = Instant::now();
        let list = chats.folder_list_within(chats.epoch(), Duration::from_millis(500)).unwrap();
        assert!(at.elapsed() < Duration::from_secs(2), "{:?}: the 3 s start is not waited for", at.elapsed());
        assert_eq!((list.partial, list.chats.len()), (true, 0));
        let again = chats.folder_list_within(chats.epoch(), Duration::from_secs(10)).unwrap();
        assert_eq!((again.partial, again.chats.len()), (false, 1));
        assert_eq!(hub.methods().iter().filter(|m| *m == "initialize").count(), 1, "one start, not two");
    }

    /// Tester #76: a text-only hub that starts (again) drops only its own chats; a folder chat runs in its own process
    /// and stays open
    #[test]
    fn a_new_text_hub_leaves_folder_chats_open() {
        let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let text = t.call("chat_new", json!({})).unwrap()["chat"].as_str().unwrap().to_owned(); // starts the hub now
        let chats = t.app.state::<Arc<Chats>>();
        assert!(chats.entry(&chat).unwrap().conv.lock().unwrap().is_some(), "the folder chat is still open");
        assert!(chats.entry(&text).unwrap().conv.lock().unwrap().is_some());
        let starts = folder.start_count();
        t.send_in_background(&chat, "late request").join().unwrap().unwrap(); // a turn that ends at once
        assert_eq!(folder.start_count(), starts, "no new folder process: it was never dropped");
    }

    /// Tester #76: `chat_approve` says what was really granted (null for a decline)
    #[test]
    fn chat_approve_says_what_it_granted() {
        let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let out = t.project().join("out.txt");
        let send = t.send_in_background(&chat, &format!("ask files {}", out.display()));
        assert_eq!(approve(&t, &chat, &nth_card(&t, 1), "once").unwrap(), json!({ "granted": "all" }));
        assert_eq!(approve(&t, &chat, &nth_card(&t, 2), "decline").unwrap(), json!({ "granted": null }));
        assert_eq!(approve(&t, &chat, &nth_card(&t, 3), "chat").unwrap(), json!({ "granted": "all" }));
        assert_eq!(approve(&t, &chat, &nth_card(&t, 4), "decline").unwrap(), json!({ "granted": null })); // the patch
        send.join().unwrap().unwrap();
    }

    #[test]
    fn a_write_rule_3_refuses_with_no_card_leaves_a_blocked_line_with_why() {
        let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let env = t.project().join(".env");
        let missing = t.project().join("missing/a.txt");
        let answer = t.call("chat_send", json!({ "chat": chat, "text": format!("write refused {},{}", env.display(), missing.display()) })).unwrap();
        assert_eq!(answer["text"], json!({ "permissions": {}, "scope": "turn" }).to_string(), "nothing granted");
        assert!(events_named(&t, APPROVAL).is_empty(), "no card");
        let blocked: Vec<Value> = events_named(&t, ACTIVITY).into_iter().filter(|a| a["kind"] == "blocked").collect();
        assert_eq!(
            blocked,
            vec![
                json!({ "chat": chat, "turn": 1, "item": "blocked-1", "kind": "blocked", "phase": "completed", "status": "declined", "detail": { "path": env, "access": "write", "why": "protected" } }),
                json!({ "chat": chat, "turn": 1, "item": "blocked-2", "kind": "blocked", "phase": "completed", "status": "declined", "detail": { "path": missing, "access": "write", "why": "no_folder" } }),
            ]
        );
    }

    #[test]
    fn folder_restart_event_is_sent_for_the_replacement_and_only_that_chat() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let folder = crate::testkit::FolderFake::new("ok");
        let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
        let made = t.call("chat_new", json!({ "folder": t.project() })).unwrap();
        let chat = made["chat"].as_str().unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "first" })).unwrap();
        assert!(events_named(&t, FOLDER_RESTARTED).is_empty());
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "after release" })).unwrap();
        assert_eq!(events_named(&t, FOLDER_RESTARTED), vec![json!({ "chat": chat })]);
        t.call("chat_send", json!({ "chat": chat, "text": "same process" })).unwrap();
        assert_eq!(events_named(&t, FOLDER_RESTARTED).len(), 1);
    }

    #[test]
    fn a_folder_chat_lists_its_mcp_servers_by_name_and_status_only() {
        let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let servers = t.call("chat_mcp_servers", json!({ "chat": chat })).unwrap();
        assert_eq!(
            servers,
            json!([
                { "name": "demo", "status": "connected" },
                { "name": "drive", "status": "signIn" },
                { "name": "notes", "status": "connected" }, // works, though it could also sign in
                { "name": "mail", "status": "signIn" },
                { "name": "slow", "status": "starting" },
                { "name": "gone", "status": "failed" },
                { "name": "odd", "status": "failed" }, // a status this app doesn't know
                { "name": "red", "status": "connected" }, // escapes stripped, as all Codex text (Security #80)
            ]),
            "both pages; a turned off server and a nameless one left out; no URL, tools or error (rule 5)"
        );
        let asked = folder.requests("mcpServerStatus/list");
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[1]["cursor"], "p2");
        // a text-only chat has none to show, and an unknown chat isn't open
        let plain = t.new_chat();
        assert_eq!(t.call("chat_mcp_servers", json!({ "chat": plain })).unwrap_err()["kind"], "not_open");
        assert_eq!(t.call("chat_mcp_servers", json!({ "chat": "nope" })).unwrap_err()["kind"], "not_open");
    }

    #[test]
    fn a_failed_mcp_list_is_an_error_the_screen_can_show() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let folder = crate::testkit::FolderFake::new("list_fails");
        let t = TestApp::folder(&hub.program(), &folder.program(), CARD_TIMEOUT);
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        let err = t.call("chat_mcp_servers", json!({ "chat": chat })).unwrap_err();
        assert!(err["kind"].is_string() && err["kind"] != "not_open", "{err}");
    }

    // ---- S11: the owner's saved notes ----

    /// `developerInstructions` after the time line, which changes from minute to minute
    fn after_time(text: &str) -> String {
        let (time, rest) = text.split_once(" UTC.").unwrap();
        assert!(time.starts_with("The current time is "), "{text}");
        rest.to_owned()
    }

    #[test]
    fn saved_notes_reach_new_chats_after_the_apps_rules_and_the_preview_is_what_codex_got() {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder_memory(&hub.program(), &folder.program());
        let project = t.data.join("project");
        t.call("memory_add", json!({ "text": "Answer in Thai." })).unwrap();
        t.call("memory_add", json!({ "folder": project, "text": "Run npm test first." })).unwrap();
        let header = crate::memory::HEADER;

        // a text-only chat: all chats only, after the time line
        t.new_chat();
        let told = hub.start_instructions().last().unwrap().as_str().unwrap().to_owned();
        let line = crate::memory::suggest::INSTRUCTION;
        assert_eq!(after_time(&told), format!("\n{line}\n\n{header}\n\n## All chats\n- Answer in Thai."));
        let preview = t.call("memory_preview", json!({})).unwrap();
        assert_eq!(preview["notes"], json!(format!("{header}\n\n## All chats\n- Answer in Thai.")));
        assert_eq!(after_time(preview["text"].as_str().unwrap()), after_time(&told), "the preview is the string Codex got");

        // a folder chat: the S10 rules, then all chats, then this folder
        t.call("chat_new", json!({ "folder": project })).unwrap();
        let told = folder.request("thread/start")["developerInstructions"].as_str().unwrap().to_owned();
        let rules = after_time(&crate::workspace::folder_preamble());
        assert_eq!(after_time(&told), format!("{rules}\n\n{header}\n\n## All chats\n- Answer in Thai.\n\n## This folder: project\n- Run npm test first."));
        let preview = t.call("memory_preview", json!({ "folder": project })).unwrap();
        assert_eq!(after_time(preview["text"].as_str().unwrap()), after_time(&told));
        assert_eq!(after_time(preview["preamble"].as_str().unwrap()), rules);

        // an edit reaches new chats only: the next one is told the new text
        let id = t.call("memory_list", json!({})).unwrap()["notes"][0]["id"].clone();
        t.call("memory_edit", json!({ "id": id, "text": "Answer in English." })).unwrap();
        t.new_chat();
        assert!(hub.start_instructions().last().unwrap().as_str().unwrap().ends_with("- Answer in English."));
    }

    #[test]
    fn memory_commands_check_in_rust_and_never_echo_a_secret() {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder_memory(&hub.program(), &folder.program());
        let project = t.data.join("project");
        let key = concat!("sk-", "proj", "AbCdEfGhIjKlMnOpQrStUv12"); // made up
        let err = t.call("memory_add", json!({ "text": format!("my key {key}") })).unwrap_err();
        assert_eq!(err["kind"], "secret_detected");
        assert!(!err.to_string().contains(key));
        assert_eq!(t.call("memory_add", json!({ "text": "x".repeat(501) })).unwrap_err()["kind"], "memory_too_long");
        assert_eq!(t.call("memory_add", json!({ "text": "  " })).unwrap_err()["kind"], "memory_empty");
        // a folder must pass rule 3 now
        let refused = t.call("memory_list", json!({ "folder": t.data.join("data") })).unwrap_err();
        assert_eq!(refused["kind"], "folder_refused");
        assert_eq!(t.call("memory_add", json!({ "folder": "/", "text": "x" })).unwrap_err()["kind"], "folder_refused");
        // ids never cross scopes
        let all = t.call("memory_add", json!({ "text": "Answer in Thai." })).unwrap();
        assert_eq!(t.call("memory_edit", json!({ "folder": project, "id": all["id"], "text": "moved" })).unwrap_err()["kind"], "memory_not_found");
        assert_eq!(t.call("memory_delete", json!({ "folder": project, "id": all["id"] })).unwrap_err()["kind"], "memory_not_found");
        assert_eq!(t.call("memory_list", json!({ "folder": project })).unwrap()["notes"], json!([]));
        // delete, then Undo puts it back where it was
        let two = t.call("memory_add", json!({ "text": "Be brief." })).unwrap();
        t.call("memory_delete", json!({ "id": all["id"] })).unwrap();
        t.call("memory_restore", json!({ "text": "Answer in Thai.", "at": 0 })).unwrap();
        let list = t.call("memory_list", json!({})).unwrap();
        let texts: Vec<_> = list["notes"].as_array().unwrap().iter().map(|n| n["text"].as_str().unwrap().to_owned()).collect();
        assert_eq!(texts, ["Answer in Thai.", "Be brief."]);
        assert_eq!((list["bytes"].as_u64(), list["limit"].as_u64()), (Some(24), Some(8192)));
        assert_eq!(t.call("memory_restore", json!({ "text": format!("again {key}"), "at": 0 })).unwrap_err()["kind"], "secret_detected");
        let _ = two;
        // nothing of the secret is on disk
        let global = std::fs::read_to_string(t.data.join("memory/global.json")).unwrap();
        assert!(!global.contains(key));
    }

    #[test]
    fn without_a_store_chats_are_told_no_notes_and_the_memory_commands_say_so() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        let told = hub.start_instructions().last().unwrap().as_str().unwrap().to_owned();
        assert_eq!(after_time(&told), format!("\n{}", crate::memory::suggest::INSTRUCTION), "the time and the suggestion line only");
        assert_eq!(t.call("memory_list", json!({})).unwrap_err()["kind"], "memory_unavailable");
        // a block is still cut from the answer, but no suggestion is offered: it could not be saved
        let answer = t.call("chat_send", json!({ "chat": chat, "text": format!("say:Ok.\n{}", block(&["- Answer in Thai."])) })).unwrap();
        assert_eq!(answer["parts"], json!(["Ok."]));
        assert!(events_named(&t, SUGGESTION).is_empty());
    }

    // ---- S13: the context ring ----

    fn contexts(t: &TestApp) -> Vec<Value> {
        events_named(t, CONTEXT)
    }

    #[test]
    fn each_turn_reports_the_context_it_used_and_the_window_before_done() {
        let hub = HubFake::new("usage", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let (a, b) = (t.new_chat(), t.new_chat());
        t.call("chat_send", json!({ "chat": a, "text": "one" })).unwrap();
        t.call("chat_send", json!({ "chat": a, "text": "two" })).unwrap();
        t.call("chat_send", json!({ "chat": b, "text": "in B" })).unwrap();
        // the last call's tokens (12,000 + 500 per turn), not the sum; the window as Codex said it; each chat's own turn
        assert_eq!(
            contexts(&t),
            [
                json!({ "chat": a, "turn": 1, "used": 12_500, "window": 475_000 }),
                json!({ "chat": a, "turn": 2, "used": 13_000, "window": 475_000 }),
                json!({ "chat": b, "turn": 1, "used": 12_500, "window": 475_000 }),
            ]
        );
        // before `chat://done`, so the ring is current when the turn reads Ready
        let order: Vec<_> = t.events.lock().unwrap().iter().filter(|(n, p)| [DONE, CONTEXT].contains(n) && p["chat"] == a.as_str()).map(|(n, _)| *n).collect();
        assert_eq!(order, [CONTEXT, DONE, CONTEXT, DONE]);
    }

    #[test]
    fn no_window_from_codex_is_sent_as_none_and_a_fake_without_usage_sends_no_event() {
        let hub = HubFake::new("usage_nowindow", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
        assert_eq!(contexts(&t), [json!({ "chat": chat, "turn": 1, "used": 12_500, "window": null })]);
        let plain = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&plain.program());
        let chat = t.new_chat();
        t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
        assert!(contexts(&t).is_empty(), "no usage reported: nothing is sent");
    }

    #[test]
    fn a_stopped_turn_still_reports_its_context_and_each_turn_reports_its_own_numbers() {
        let hub = HubFake::new("usage", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        let slow = t.send_in_background(&chat, "slow please");
        wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == PIECE));
        assert_eq!(t.call("chat_stop", json!({ "chat": chat })), Ok(Value::Null));
        assert_eq!(slow.join().unwrap().unwrap_err()["kind"], "stopped");
        assert_eq!(contexts(&t), [json!({ "chat": chat, "turn": 1, "used": 12_500, "window": 475_000 })]);
        t.call("chat_send", json!({ "chat": chat, "text": "again" })).unwrap();
        assert_eq!(contexts(&t).iter().map(|c| (c["turn"].clone(), c["used"].clone())).collect::<Vec<_>>(), [(json!(1), json!(12_500)), (json!(2), json!(13_000))]);
    }

    #[test]
    fn the_context_goes_out_when_codex_reports_it_with_the_running_turns_number_not_when_the_turn_ends() {
        let hub = HubFake::new("usage_early", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        let slow = t.send_in_background(&chat, "slow please");
        // the report came before the first piece, so it is out while the turn is still running (Tester, #97 round 1)
        wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == CONTEXT));
        assert!(events_named(&t, DONE).is_empty() && !slow.is_finished(), "the turn has not ended");
        assert_eq!(contexts(&t), [json!({ "chat": chat, "turn": 1, "used": 12_500, "window": 475_000 })]);
        assert_eq!(t.call("chat_stop", json!({ "chat": chat })), Ok(Value::Null));
        assert_eq!(slow.join().unwrap().unwrap_err()["kind"], "stopped");
        assert_eq!(contexts(&t).len(), 1, "no second report at the end: nothing was kept to send later");
    }

    #[test]
    fn a_report_of_another_turn_is_never_sent_and_a_request_that_ran_no_turn_sends_nothing() {
        let hub = HubFake::new("usage_stale", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
        // the stale report (99,999 of "an-older-turn") is not this turn's: only the real one goes out
        assert_eq!(contexts(&t), [json!({ "chat": chat, "turn": 1, "used": 12_500, "window": 475_000 })]);
        // a request that is too long never starts a turn, and never takes the last turn's numbers: no event
        let too_long = "x".repeat(crate::codex::MAX_TEXT_BYTES + 1);
        assert_eq!(t.call("chat_send", json!({ "chat": chat, "text": too_long })).unwrap_err()["kind"], "text_too_long");
        // the next real turn reports its own numbers (turn 3: the refused request used number 2)
        t.call("chat_send", json!({ "chat": chat, "text": "two" })).unwrap();
        assert_eq!(contexts(&t).iter().map(|c| (c["turn"].clone(), c["used"].clone())).collect::<Vec<_>>(), [(json!(1), json!(12_500)), (json!(3), json!(13_000))], "only turns that ran report");
    }

    // ---- S14: the model and effort a chat picks ----

    fn set_model(t: &TestApp, chat: &str, model: &str, effort: Option<&str>) -> Result<Value, Value> {
        t.call("chat_model_set", json!({ "chat": chat, "model": model, "effort": effort }))
    }

    fn ids(list: &Value) -> Vec<String> {
        list["models"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_owned()).collect()
    }

    #[test]
    fn the_model_list_is_every_page_without_hidden_models_and_with_each_models_efforts() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let list = t.call("models_list", json!({})).unwrap();
        assert_eq!(ids(&list), ["fake-alpha", "fake-beta", "fake-plain"], "two pages in Codex's order; the hidden one is left out");
        let alpha = &list["models"][0];
        assert_eq!((alpha["name"].clone(), alpha["isDefault"].clone(), alpha["defaultEffort"].clone()), (json!("Fake Alpha"), json!(true), json!("medium")));
        assert_eq!(alpha["efforts"], json!([{ "effort": "low", "description": "low thinking" }, { "effort": "medium", "description": "medium thinking" }, { "effort": "high", "description": "high thinking" }]));
        assert_eq!(list["models"][1]["efforts"].as_array().unwrap().len(), 2);
        // a model with nothing to choose: no efforts, and its "none" default is not one of them
        assert_eq!((list["models"][2]["efforts"].clone(), list["models"][2]["defaultEffort"].clone()), (json!([]), Value::Null));
        assert_eq!(hub.methods().iter().filter(|m| *m == "model/list").count(), 2);
    }

    #[test]
    fn a_failed_model_list_is_an_error_without_codex_text_and_leaves_no_list_to_pick_from() {
        let hub = HubFake::new("models_fail", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        let err = t.call("models_list", json!({})).unwrap_err();
        assert_eq!(err["kind"], "rpc");
        assert!(!err.to_string().contains("model list failed"), "{err}");
        assert_eq!(set_model(&t, &chat, "fake-alpha", Some("high")).unwrap_err()["kind"], "bad_model");
        // no list: nothing is sent, and the chat shows no pick
        t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
        assert_eq!(hub.turn_picks(), [json!({})]);
        assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], Value::Null);
    }

    #[test]
    fn only_a_model_and_effort_pair_of_the_latest_list_can_be_picked_and_the_pick_is_made_from_the_lists_words() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        assert_eq!(set_model(&t, &chat, "fake-beta", Some("low")).unwrap_err()["kind"], "bad_model", "no list asked for yet");
        t.call("models_list", json!({})).unwrap();
        assert_eq!(set_model(&t, &chat, "fake-beta", Some("low")).unwrap(), json!({ "model": "fake-beta", "effort": "low" }));
        for (m, e) in [("fake-beta", Some("high")), ("fake-beta", None), ("fake-plain", Some("low")), ("fake-hidden", Some("low")), ("nope", Some("low")), ("", None), ("FAKE-BETA", Some("low")), ("fake-beta", Some("LOW")), ("fake-beta\n", Some("low"))] {
            assert_eq!(set_model(&t, &chat, m, e).unwrap_err()["kind"], "bad_model", "{m} {e:?}");
        }
        assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], json!({ "model": "fake-beta", "effort": "low" }), "a refused pick changes nothing");
        assert_eq!(set_model(&t, &chat, "fake-plain", None).unwrap(), json!({ "model": "fake-plain", "effort": null }));
        assert_eq!(set_model(&t, "no-such-chat", "fake-beta", Some("low")).unwrap_err()["kind"], "not_open");
    }

    #[test]
    fn the_next_message_carries_the_pick_and_a_chat_without_one_sends_neither_and_the_thread_keeps_what_it_got() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("models_list", json!({})).unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "no pick yet" })).unwrap();
        set_model(&t, &chat, "fake-beta", Some("minimal")).unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "with a pick" })).unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "and again" })).unwrap();
        set_model(&t, &chat, "fake-plain", None).unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "no effort to send" })).unwrap();
        assert_eq!(
            hub.turn_picks(),
            [json!({}), json!({ "model": "fake-beta", "effort": "minimal" }), json!({ "model": "fake-beta", "effort": "minimal" }), json!({ "model": "fake-plain" })]
        );
    }

    #[test]
    fn in_use_is_what_the_thread_runs_on_and_the_pick_is_never_shown_as_in_use() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        let state = |t: &TestApp| t.call("chat_model", json!({ "chat": chat })).unwrap();
        // a chat before its first message is not saved: Codex has nothing to read, so there is no in-use value
        assert_eq!(state(&t), json!({ "pick": null, "inUse": null }));
        t.call("models_list", json!({})).unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "first" })).unwrap();
        assert_eq!(state(&t), json!({ "pick": null, "inUse": { "model": "fake-alpha", "effort": "medium" } }));
        // picked, not sent yet: the pick shows as the pick, in use is still what the thread has
        set_model(&t, &chat, "fake-beta", Some("low")).unwrap();
        assert_eq!(state(&t), json!({ "pick": { "model": "fake-beta", "effort": "low" }, "inUse": { "model": "fake-alpha", "effort": "medium" } }));
        t.call("chat_send", json!({ "chat": chat, "text": "second" })).unwrap();
        assert_eq!(state(&t), json!({ "pick": { "model": "fake-beta", "effort": "low" }, "inUse": { "model": "fake-beta", "effort": "low" } }));
        // a chat Codex let go of has no in-use value
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        assert_eq!(state(&t)["inUse"], Value::Null);
        assert_eq!(t.call("chat_model", json!({ "chat": "no-such-chat" })).unwrap_err()["kind"], "not_open");
    }

    #[test]
    fn a_pick_made_while_a_turn_runs_applies_from_the_next_turn_and_a_new_chat_starts_with_the_last_pick() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("models_list", json!({})).unwrap();
        let slow = t.send_in_background(&chat, "slow please");
        wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == PIECE));
        set_model(&t, &chat, "fake-alpha", Some("high")).unwrap(); // while the first turn runs
        assert_eq!(t.call("chat_stop", json!({ "chat": chat })), Ok(Value::Null));
        assert_eq!(slow.join().unwrap().unwrap_err()["kind"], "stopped");
        t.call("chat_send", json!({ "chat": chat, "text": "next" })).unwrap();
        assert_eq!(hub.turn_picks(), [json!({}), json!({ "model": "fake-alpha", "effort": "high" })], "the running turn kept what it started with");
        // a chat made now starts with the last pick; one made while the list failed does not
        let fresh = t.new_chat();
        assert_eq!(t.call("chat_model", json!({ "chat": fresh })).unwrap()["pick"], json!({ "model": "fake-alpha", "effort": "high" }));
        t.call("chat_send", json!({ "chat": fresh, "text": "hello" })).unwrap();
        assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-alpha", "effort": "high" }));
    }

    #[test]
    fn a_folder_chat_sends_its_pick_too_and_the_pick_is_checked_against_the_hubs_list() {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder_memory(&hub.program(), &folder.program());
        let project = t.project();
        let chat = t.call("chat_new", json!({ "folder": project })).unwrap()["chat"].as_str().unwrap().to_owned();
        t.call("chat_send", json!({ "chat": chat, "text": "say:one" })).unwrap();
        t.call("models_list", json!({})).unwrap();
        set_model(&t, &chat, "fake-beta", Some("minimal")).unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "say:two" })).unwrap();
        let sent: Vec<Value> = folder.requests("turn/start").iter().map(|p| json!({ "model": p["model"], "effort": p["effort"] })).collect();
        assert_eq!(sent, [json!({ "model": null, "effort": null }), json!({ "model": "fake-beta", "effort": "minimal" })]);
    }

    #[test]
    fn when_the_model_list_fails_after_a_pick_nothing_is_sent_and_the_pick_comes_back_with_the_list() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("models_list", json!({})).unwrap();
        set_model(&t, &chat, "fake-beta", Some("low")).unwrap();
        // the list is asked again and fails (the fake has no way to fail on demand, so the latest list is emptied as that does)
        *t.app.state::<Arc<Chats>>().models.lock().unwrap() = None;
        assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], Value::Null, "an unsent pick is not shown without a list");
        let carried = t.new_chat();
        assert_eq!(t.call("chat_model", json!({ "chat": carried })).unwrap()["pick"], Value::Null);
        t.call("chat_send", json!({ "chat": chat, "text": "no list" })).unwrap();
        assert_eq!(hub.turn_picks(), [json!({})], "nothing that was not in the latest list is sent");
        t.call("models_list", json!({})).unwrap();
        assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], json!({ "model": "fake-beta", "effort": "low" }));
        t.call("chat_send", json!({ "chat": chat, "text": "list is back" })).unwrap();
        assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-beta", "effort": "low" }));
    }

    // Tester, #105 round 1
    #[test]
    fn a_list_that_fails_while_the_chat_is_opened_again_decides_what_the_turn_sends() {
        let hub = HubFake::new("resume_wait", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("chat_send", json!({ "chat": chat, "text": "first" })).unwrap(); // saved, with no pick: Codex's own
        t.call("models_list", json!({})).unwrap();
        set_model(&t, &chat, "fake-beta", Some("low")).unwrap();
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        hub.wait_for_method("thread/unsubscribe");
        let send = t.send_in_background(&chat, "after the release");
        hub.wait_for_held_resume(); // the chat is being opened again; the turn has not been sent
        // the list failed meanwhile (a failed ask empties the latest list, as `refresh_models` does)
        let chats = t.app.state::<Arc<Chats>>();
        let ticket = chats.models_ticket.fetch_add(1, Ordering::SeqCst) + 1;
        chats.keep_models(ticket, None);
        hub.let_resume_go();
        send.join().unwrap().unwrap();
        assert_eq!(hub.turn_picks(), [json!({}), json!({})], "nothing that was not in the latest list is sent");
        // and with the list back before the send, the saved pick goes
        t.call("models_list", json!({})).unwrap();
        t.call("chat_send", json!({ "chat": chat, "text": "list is back" })).unwrap();
        assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-beta", "effort": "low" }));
    }

    #[test]
    fn an_older_model_list_ask_that_fails_late_never_replaces_a_newer_list() {
        let t = TestApp::new(&HubFake::new("ok", (0, 0), &[]).program());
        let chats = t.app.state::<Arc<Chats>>();
        let list = Arc::new(vec![ModelInfo { id: "m".into(), name: "M".into(), description: None, default_effort: None, is_default: true, efforts: vec![] }]);
        let (first, second) = (chats.models_ticket.fetch_add(1, Ordering::SeqCst) + 1, chats.models_ticket.fetch_add(1, Ordering::SeqCst) + 1);
        chats.keep_models(second, Some(list.clone()));
        chats.keep_models(first, None); // the older ask fails after the newer one answered
        assert_eq!(chats.latest_models(), Some(list.clone()));
        let third = chats.models_ticket.fetch_add(1, Ordering::SeqCst) + 1;
        chats.keep_models(third, None); // a newer ask that fails does empty it
        assert_eq!(chats.latest_models(), None);
        chats.keep_models(first, Some(list)); // and an older answer does not bring it back
        assert_eq!(chats.latest_models(), None);
    }

    #[test]
    fn an_archived_chat_keeps_its_pick_for_when_it_is_opened_again_and_a_deleted_one_does_not() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("chat_send", json!({ "chat": chat, "text": "saved" })).unwrap();
        t.call("models_list", json!({})).unwrap();
        set_model(&t, &chat, "fake-beta", Some("low")).unwrap(); // picked, not sent
        t.call("chat_archive", json!({ "chat": chat })).unwrap();
        t.call("chat_unarchive", json!({ "chat": chat })).unwrap();
        t.call("chat_open", json!({ "chat": chat })).unwrap();
        let shown = t.call("chat_model", json!({ "chat": chat })).unwrap();
        assert_eq!(shown["pick"], json!({ "model": "fake-beta", "effort": "low" }));
        t.call("chat_send", json!({ "chat": chat, "text": "again" })).unwrap();
        assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-beta", "effort": "low" }));
        // taken back once: archive and open again with no new pick keeps the same
        t.call("chat_archive", json!({ "chat": chat })).unwrap();
        t.call("chat_delete", json!({ "chat": chat, "archived": true })).unwrap();
        assert!(t.app.state::<Arc<Chats>>().parked_picks.lock().unwrap().is_empty(), "a deleted chat's pick is gone");
    }

    #[test]
    fn a_new_chat_starts_with_the_default_when_the_last_pick_is_no_longer_in_the_list() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("models_list", json!({})).unwrap();
        set_model(&t, &chat, "fake-beta", Some("low")).unwrap();
        let alpha = ModelInfo { id: "fake-alpha".into(), name: "Alpha".into(), description: None, default_effort: Some("medium".into()), is_default: true, efforts: vec![models::EffortInfo { effort: "medium".into(), description: None }] };
        let chats = t.app.state::<Arc<Chats>>();
        let ticket = chats.models_ticket.fetch_add(1, Ordering::SeqCst) + 1;
        chats.keep_models(ticket, Some(Arc::new(vec![alpha]))); // the list answers again without Beta
        let fresh = t.new_chat();
        assert_eq!(t.call("chat_model", json!({ "chat": fresh })).unwrap()["pick"], json!({ "model": "fake-alpha", "effort": "medium" }));
        assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], json!({ "model": "fake-alpha", "effort": "medium" }), "an old chat, too");
    }

    #[test]
    fn the_model_list_stops_at_the_most_models_the_app_keeps_and_asks_for_no_later_page() {
        let hub = HubFake::new("models_many", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let list = t.call("models_list", json!({})).unwrap();
        assert_eq!(list["models"].as_array().unwrap().len(), 100);
        assert_eq!(hub.methods().iter().filter(|m| *m == "model/list").count(), 1, "the page after the cap, which would fail, is never asked for");
    }

    // EL, #105 follow-up: the root fixes
    #[test]
    fn a_message_goes_with_the_pick_saved_when_its_send_came_in_not_one_made_while_the_chat_is_opened_again() {
        let hub = HubFake::new("resume_wait", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("chat_send", json!({ "chat": chat, "text": "first" })).unwrap();
        t.call("models_list", json!({})).unwrap();
        set_model(&t, &chat, "fake-alpha", Some("high")).unwrap();
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        hub.wait_for_method("thread/unsubscribe");
        let send = t.send_in_background(&chat, "sent with Alpha, High");
        hub.wait_for_held_resume(); // the send came in with Alpha/High and waits for the chat to open
        set_model(&t, &chat, "fake-beta", Some("low")).unwrap(); // picked while it waits: for the next message
        assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], json!({ "model": "fake-beta", "effort": "low" }), "and shown as the pick");
        hub.let_resume_go();
        send.join().unwrap().unwrap();
        assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-alpha", "effort": "high" }));
        t.call("chat_send", json!({ "chat": chat, "text": "next" })).unwrap();
        assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-beta", "effort": "low" }), "the next message takes the newer pick");
    }

    #[test]
    fn the_pick_a_send_came_in_with_is_checked_again_against_the_list_when_turn_start_goes_out() {
        let hub = HubFake::new("resume_wait", (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("chat_send", json!({ "chat": chat, "text": "first" })).unwrap();
        t.call("models_list", json!({})).unwrap();
        set_model(&t, &chat, "fake-beta", Some("low")).unwrap();
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        hub.wait_for_method("thread/unsubscribe");
        let send = t.send_in_background(&chat, "held");
        hub.wait_for_held_resume();
        // the list answers again meanwhile, without Beta: what was picked is not sent, the list's default is
        let chats = t.app.state::<Arc<Chats>>();
        let alpha = ModelInfo { id: "fake-alpha".into(), name: "Alpha".into(), description: None, default_effort: Some("medium".into()), is_default: true, efforts: vec![models::EffortInfo { effort: "medium".into(), description: None }] };
        let ticket = chats.next_models_ticket();
        chats.keep_models(ticket, Some(Arc::new(vec![alpha])));
        hub.let_resume_go();
        send.join().unwrap().unwrap();
        assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-alpha", "effort": "medium" }));
    }

    #[test]
    fn an_archived_chat_that_a_new_thread_stands_in_for_keeps_its_pick_under_codexs_own_thread_id() {
        let fake = HubFake::new("ok", (2, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        let (real, screen) = (hub_seed_id(1), hub_seed_id(7)); // the screen's id is a valid id of a thread Codex never had
        // the screen knows the chat as `screen`; Codex's thread for it is `real` (see `Entry`)
        let entry = Entry::new(&real, None, Arc::new(saved_turns()));
        *entry.pick.lock().unwrap() = Some(Pick { model: "fake-beta".into(), effort: Some("low".into()) });
        b.chats.chats.lock().unwrap().insert(screen.clone(), entry);
        b.chats.manage(&screen, since, ChatCommand::Archive).unwrap();
        assert!(b.chats.entry(&screen).is_none());
        assert_eq!(b.chats.parked_picks.lock().unwrap().keys().collect::<Vec<_>>(), [&real], "parked under Codex's id, not the screen's");
        b.chats.manage(&real, since, ChatCommand::Unarchive).unwrap();
        b.chats.open(&real, since).unwrap(); // the list and the open use the real id
        let back = b.chats.entry(&real).unwrap();
        assert_eq!(*back.pick.lock().unwrap(), Some(Pick { model: "fake-beta".into(), effort: Some("low".into()) }));
        assert!(b.chats.parked_picks.lock().unwrap().is_empty(), "taken back once");
        // a delete of the real thread drops the pick parked under the real one
        b.chats.manage(&real, since, ChatCommand::Archive).unwrap();
        assert_eq!(b.chats.parked_picks.lock().unwrap().len(), 1);
        b.chats.manage(&real, since, ChatCommand::Delete { archived: true }).unwrap();
        assert!(b.chats.parked_picks.lock().unwrap().is_empty());
    }

    #[test]
    fn the_parked_picks_stop_at_the_cap_and_a_taken_back_one_makes_room() {
        let b = Bare::new(&HubFake::new("ok", (0, 0), &[]));
        let entry = Entry::new("t", None, Arc::new(Turns::default()));
        *entry.pick.lock().unwrap() = Some(Pick { model: "m".into(), effort: None });
        for i in 0..=PARKED_PICKS {
            b.chats.park_pick(&format!("thread-{i}"), &entry);
        }
        let parked = b.chats.parked_picks.lock().unwrap().len();
        assert_eq!(parked, PARKED_PICKS, "the 257th is not kept");
        assert!(!b.chats.parked_picks.lock().unwrap().contains_key(&format!("thread-{PARKED_PICKS}")));
        let fresh = Entry::new("t", None, Arc::new(Turns::default()));
        b.chats.restore_pick("thread-0", &fresh);
        assert_eq!(*fresh.pick.lock().unwrap(), Some(Pick { model: "m".into(), effort: None }));
        b.chats.park_pick("one-more", &entry);
        assert_eq!(b.chats.parked_picks.lock().unwrap().len(), PARKED_PICKS, "room again");
        // a chat with no pick parks nothing
        let none = Entry::new("t", None, Arc::new(Turns::default()));
        b.chats.parked_picks.lock().unwrap().clear();
        b.chats.park_pick("none", &none);
        assert!(b.chats.parked_picks.lock().unwrap().is_empty());
    }

    #[test]
    fn a_model_list_answer_that_comes_in_while_a_close_counts_is_not_kept_and_is_closed() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&hub);
        let list = Arc::new(vec![]);
        let (ticket, since) = (b.chats.next_models_ticket(), b.chats.epoch());
        let chats = b.chats.clone();
        // the close is counting (it holds the lock it counts under) when the answer comes: the answer waits for it
        let slot = b.chats.hub.lock().unwrap();
        let late = std::thread::spawn(move || chats.finish_models(ticket, since, Ok(list)));
        std::thread::sleep(std::time::Duration::from_millis(100));
        b.chats.closes.fetch_add(1, Ordering::SeqCst);
        drop(slot);
        assert!(matches!(late.join().unwrap(), Err(CodexError::Closed)));
        assert!(b.chats.latest_models().is_none(), "nothing of a closed window's ask is kept");
    }

    #[test]
    fn a_model_list_answer_that_comes_after_a_close_is_closed_even_when_it_answered_well() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&hub);
        let (old, old_since) = (b.chats.next_models_ticket(), b.chats.epoch());
        let answer = b.chats.refresh_models(old, old_since).unwrap(); // the old ask has its answer, but is held before the check
        b.chats.close();
        let (fresh, since) = (b.chats.next_models_ticket(), b.chats.epoch());
        assert_eq!(b.chats.refresh_models(fresh, since).unwrap().len(), 3);
        let kept = b.chats.latest_models().unwrap();
        // released late: not a success with an old list, and the new one stays
        assert!(matches!(b.chats.finish_models(old, old_since, Ok(answer)), Err(CodexError::Closed)));
        assert!(Arc::ptr_eq(&kept, &b.chats.latest_models().unwrap()));
    }

    #[test]
    fn a_model_list_ask_from_before_a_close_never_changes_the_list_asked_after_it() {
        let hub = HubFake::new("ok", (0, 0), &[]);
        let b = Bare::new(&hub);
        // an ask came in, then the window closed before its worker ran
        let (old, old_since) = (b.chats.next_models_ticket(), b.chats.epoch());
        b.chats.close();
        // after the close the list is asked again and answers
        let (fresh, since) = (b.chats.next_models_ticket(), b.chats.epoch());
        assert_eq!(b.chats.refresh_models(fresh, since).unwrap().len(), 3);
        assert!(b.chats.latest_models().is_some());
        // the old ask runs late: its hub is gone, it fails, and it must not empty the new list
        assert!(matches!(b.chats.refresh_models(old, old_since), Err(CodexError::Closed)));
        assert!(b.chats.latest_models().is_some());
        // also when it took its number late (a worker that ran after the new ask): the close is what rules it out
        let late = b.chats.next_models_ticket();
        assert!(matches!(b.chats.refresh_models(late, old_since), Err(CodexError::Closed)));
        assert_eq!(b.chats.latest_models().unwrap().len(), 3);
    }

    // ---- S11 PR 3: notes Codex proposes ----

    fn block(lines: &[&str]) -> String {
        format!("{}\n{}\n```", crate::memory::suggest::OPEN, lines.join("\n"))
    }

    fn suggestions(t: &TestApp, chat: &str) -> Vec<Value> {
        events_named(t, SUGGESTION).into_iter().filter(|s| s["chat"] == chat).collect()
    }

    #[test]
    fn a_text_chat_proposes_into_all_chats_and_never_shows_the_block() {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder_memory(&hub.program(), &folder.program());
        let chat = t.new_chat();
        // the opening line comes split over two pieces
        let said = "say:Sure, noted.\n\n```thoth-|memory-suggest\n- Answer in Thai.\n- Use tabs.\n```\n";
        let answer = t.call("chat_send", json!({ "chat": chat, "text": said })).unwrap();
        assert_eq!((answer["text"].clone(), answer["parts"].clone()), (json!("Sure, noted."), json!(["Sure, noted."])));
        wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == SUGGESTION).count() == 2);
        let live: String = events_named(&t, PIECE).iter().map(|p| p["text"].as_str().unwrap().to_owned()).collect();
        assert_eq!(live, "Sure, noted.\n\n", "the block never streams");
        let done = events_named(&t, DONE);
        assert_eq!(done[0]["parts"], json!(["Sure, noted."]));
        let offered = suggestions(&t, &chat);
        assert_eq!(offered.iter().map(|s| s["text"].clone()).collect::<Vec<_>>(), [json!("Answer in Thai."), json!("Use tabs.")]);
        assert!(offered.iter().all(|s| s["turn"] == 1 && s.get("folder").is_none() && s["suggestionId"].as_str().unwrap().len() == 32), "{offered:?}");
        assert_ne!(offered[0]["suggestionId"], offered[1]["suggestionId"]);
        // the order of events: the answer first, then its suggestions
        let names: Vec<_> = t.events.lock().unwrap().iter().map(|(n, _)| *n).filter(|n| [DONE, SUGGESTION].contains(n)).collect();
        assert_eq!(names, [DONE, SUGGESTION, SUGGESTION]);

        // Accept saves into all chats, once
        let (a, b) = (offered[0]["suggestionId"].clone(), offered[1]["suggestionId"].clone());
        let saved = t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": a })).unwrap();
        assert_eq!(saved["text"], "Answer in Thai.");
        assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": a })).unwrap_err()["kind"], "suggestion_gone");
        assert_eq!(t.call("memory_suggestion_dismiss", json!({ "chat": chat, "suggestionId": a })).unwrap_err()["kind"], "suggestion_gone");
        // Dismiss, once
        t.call("memory_suggestion_dismiss", json!({ "chat": chat, "suggestionId": b })).unwrap();
        assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": b })).unwrap_err()["kind"], "suggestion_gone");
        let notes = t.call("memory_list", json!({})).unwrap()["notes"].clone();
        assert_eq!(notes.as_array().unwrap().iter().map(|n| n["text"].clone()).collect::<Vec<_>>(), [json!("Answer in Thai.")]);
        // a made-up id, or one in another chat, is gone too
        assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": "0".repeat(32) })).unwrap_err()["kind"], "suggestion_gone");
        assert_eq!(t.call("memory_suggestion_save", json!({ "chat": "nope", "suggestionId": a })).unwrap_err()["kind"], "suggestion_gone");

        // opened again from Codex's saved history: shown without the block, and nothing is offered again
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        let opened = t.call("chat_open", json!({ "chat": chat })).unwrap();
        let answers: Vec<_> = opened["turns"].as_array().unwrap().iter().flat_map(|t| t["items"].as_array().unwrap().clone()).filter(|i| i["kind"] == "answer").collect();
        assert_eq!(answers.iter().map(|i| i["text"].clone()).collect::<Vec<_>>(), [json!("Sure, noted.")]);
        assert_eq!(events_named(&t, SUGGESTION).len(), 2);
    }

    #[test]
    fn a_steered_turn_shows_the_same_parts_live_when_done_and_in_history() {
        // Tester #93 round 2: part 1 ends with a block, a steer, then part 2 (Engineering Lead's ruling: live == history)
        let b = block(&["- x"]);
        let parts = vec![format!("first\n{b}\n"), "second".to_owned()];
        let mut gate = crate::memory::suggest::Gate::default();
        let live: Vec<String> = parts.iter().enumerate().map(|(i, p)| gate.pass(&format!("m{i}"), p).trim_end().to_owned()).collect();
        let (done, notes) = Chats::split_answer(parts.clone());
        let turn = json!({ "status": "completed", "items": [
            { "type": "userMessage", "content": [{ "type": "text", "text": "go" }] },
            { "type": "agentMessage", "text": parts[0] },
            { "type": "userMessage", "content": [{ "type": "text", "text": "and then" }] },
            { "type": "agentMessage", "text": parts[1] },
        ] });
        let history: Vec<String> = crate::codex::history_turn(&turn).items.into_iter().filter(|i| i.kind == "answer").map(|i| i.text).collect();
        assert_eq!(live, ["first", "second"]);
        assert_eq!(done, live);
        assert_eq!(history, live);
        assert!(notes.is_empty(), "part 1 opens no card");
    }

    #[test]
    fn a_turn_that_fails_after_a_complete_block_never_shows_it() {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder_memory(&hub.program(), &folder.program());
        // Tester #93 round 2: the block is complete (with and without a last newline), then Codex dies
        for (n, end) in ["```", "```\n"].into_iter().enumerate() {
            let chat = t.new_chat();
            t.call("chat_send", json!({ "chat": chat, "text": format!("say:Hi.\n|```thoth-memory-suggest\n- x\n{end}|<die>") })).unwrap_err();
            let seen: Vec<_> = t.events.lock().unwrap().iter().filter(|(_, p)| p["chat"] == chat).map(|(n, p)| (*n, p["text"].clone())).collect();
            assert_eq!(seen, [(PIECE, json!("Hi.\n")), (ERROR, Value::Null)], "case {n}: no piece of the block");
            assert!(suggestions(&t, &chat).is_empty());
        }
    }

    #[test]
    fn a_turn_with_no_answer_still_shows_what_the_gate_held_before_its_error() {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder_memory(&hub.program(), &folder.program());
        let chat = t.new_chat();
        // Codex dies in the middle of a block: no final answer comes to replace the live text (Tester #93)
        let err = t.call("chat_send", json!({ "chat": chat, "text": "say:Hi.\n|```thoth-memory-suggest\n- ha|<die>" })).unwrap_err();
        assert_ne!(err["kind"], "busy");
        let names: Vec<_> = t.events.lock().unwrap().iter().filter(|(_, p)| p["chat"] == chat).map(|(n, p)| (*n, p["text"].clone())).collect();
        assert_eq!(names, [(PIECE, json!("Hi.\n")), (PIECE, json!("```thoth-memory-suggest\n- ha")), (ERROR, Value::Null)], "held text first, then the error");
        assert!(suggestions(&t, &chat).is_empty());
    }

    #[test]
    fn a_turn_offers_nothing_once_its_chat_expired_and_only_its_last_part_can_propose() {
        let data = std::env::temp_dir().join(format!("aw-offer-{}", std::process::id()));
        let chats = Chats::new("codex", data.join("chats")).with_memory(Memory::at(&data));
        let entry = Entry::new("t", None, Arc::new(Turns::default()));
        // Tester #93: a Stop or a release comes while the turn ends, before its notes are opened
        let since = entry.expiries();
        entry.expire_suggestions();
        let mut sent = vec![];
        chats.offer(&entry, since, "c", 1, vec!["Use tabs.".into()], |s| sent.push(s));
        assert!(sent.is_empty() && entry.suggestions.lock().unwrap().list.is_empty(), "no id opened after the expiry");
        // none since: opened and sent under the one lock, so no expiry falls between the two
        let since = entry.expiries();
        chats.offer(&entry, since, "c", 2, vec!["Use tabs.".into(), "Be brief.".into()], |s| {
            assert!(entry.suggestions.try_lock().is_err(), "sent under the lock");
            sent.push(s);
        });
        let open: Vec<String> = entry.suggestions.lock().unwrap().list.iter().map(|s| s.id.clone()).collect();
        assert_eq!(open, sent.iter().map(|s| s.suggestion_id.clone()).collect::<Vec<_>>());
        // Tester #93: only the last part of a turn offers notes; a block that ends an earlier part is hidden all the same
        let b = block(&["- x"]);
        assert_eq!(Chats::split_answer(vec![format!("first\n{b}"), "second".into()]), (vec!["first".to_owned(), "second".into()], vec![]));
        assert_eq!(Chats::split_answer(vec!["first".into(), format!("second\n{b}")]), (vec!["first".to_owned(), "second".into()], vec!["x".to_owned()]));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_folder_chat_proposes_into_its_own_folder_only_whatever_the_text_says() {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder_memory(&hub.program(), &folder.program());
        let project = t.project();
        let chat = t.call("chat_new", json!({ "folder": project })).unwrap()["chat"].as_str().unwrap().to_owned();
        // the text can't pick a scope: "for all chats" is only words of the note
        let said = format!("say:Done.\n{}", block(&["- Run npm test first.", "- For all chats: answer in Thai."]));
        let answer = t.call("chat_send", json!({ "chat": chat, "text": said })).unwrap();
        assert_eq!(answer["parts"], json!(["Done."]));
        wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == SUGGESTION).count() == 2);
        let offered = suggestions(&t, &chat);
        assert!(offered.iter().all(|s| s["folder"] == "project"), "{offered:?}");
        for s in &offered {
            t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": s["suggestionId"] })).unwrap();
        }
        let here = t.call("memory_list", json!({ "folder": project })).unwrap()["notes"].clone();
        assert_eq!(here.as_array().unwrap().len(), 2);
        assert_eq!(t.call("memory_list", json!({})).unwrap()["notes"], json!([]), "never into all chats");
    }

    #[test]
    fn accept_and_edit_check_m2_and_m3_again_and_an_error_leaves_the_suggestion_open() {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder_memory(&hub.program(), &folder.program());
        let chat = t.new_chat();
        let key = concat!("sk-", "proj", "AbCdEfGhIjKlMnOpQrStUv12"); // made up
        // a secret in the block is dropped when parsed: no card; at most 3 lines are taken
        let said = format!("say:Ok.\n{}", block(&[&format!("- my key {key}"), "- Be brief.", "- Answer in Thai.", "- a fourth"]));
        t.call("chat_send", json!({ "chat": chat, "text": said })).unwrap();
        wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == SUGGESTION));
        let offered = suggestions(&t, &chat);
        assert_eq!(offered.iter().map(|s| s["text"].clone()).collect::<Vec<_>>(), [json!("Be brief."), json!("Answer in Thai.")]);
        assert!(!t.events.lock().unwrap().iter().any(|(_, p)| p.to_string().contains(key)), "the secret is in no event");
        let id = offered[0]["suggestionId"].clone();
        // Edit → Save with a secret: refused, not echoed, still open
        let err = t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id, "text": format!("Be brief. {key}") })).unwrap_err();
        assert_eq!(err["kind"], "secret_detected");
        assert!(!err.to_string().contains(key));
        assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id, "text": "x".repeat(501) })).unwrap_err()["kind"], "memory_too_long");
        assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id, "text": " " })).unwrap_err()["kind"], "memory_empty");
        // the scope full: refused, still open
        for _ in 0..16 {
            t.call("memory_add", json!({ "text": "n".repeat(500) })).unwrap();
        }
        t.call("memory_add", json!({ "text": "x".repeat(192) })).unwrap();
        assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id })).unwrap_err()["kind"], "memory_full");
        // room again: the edited text is saved as the store keeps it
        let first = t.call("memory_list", json!({})).unwrap()["notes"][0]["id"].clone();
        t.call("memory_delete", json!({ "id": first })).unwrap();
        let saved = t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id, "text": "  Be brief,\nplease. " })).unwrap();
        assert_eq!(saved["text"], "Be brief, please.");
        let global = std::fs::read_to_string(t.data.join("memory/global.json")).unwrap();
        assert!(!global.contains(key));
    }

    #[test]
    fn suggestions_expire_on_stop_release_archive_delete_and_close() {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
        let t = TestApp::folder_memory(&hub.program(), &folder.program());
        let offer = |chat: &str| {
            let before = suggestions(&t, chat).len();
            t.call("chat_send", json!({ "chat": chat, "text": format!("say:Ok.\n{}", block(&["- Use tabs."])) })).unwrap();
            wait_for(&t.events, |e| e.iter().filter(|(n, p)| *n == SUGGESTION && p["chat"] == chat).count() > before);
            suggestions(&t, chat).last().unwrap()["suggestionId"].clone()
        };
        let gone = |chat: &str, id: &Value| t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id })).unwrap_err()["kind"] == "suggestion_gone";
        let chat = t.new_chat();
        let id = offer(&chat);
        t.call("chat_stop", json!({ "chat": chat })).unwrap();
        assert!(gone(&chat, &id), "Stop");
        let id = offer(&chat);
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        assert!(gone(&chat, &id), "release");
        let id = offer(&chat);
        t.call("chat_archive", json!({ "chat": chat })).unwrap();
        assert!(gone(&chat, &id), "archive");
        t.call("chat_unarchive", json!({ "chat": chat })).unwrap();
        t.call("chat_open", json!({ "chat": chat })).unwrap();
        let id = offer(&chat);
        t.call("chat_delete", json!({ "chat": chat })).unwrap();
        assert!(gone(&chat, &id), "delete");
        let other = t.new_chat();
        let id = offer(&other);
        t.call("chat_close", json!({})).unwrap();
        assert!(gone(&other, &id), "close");
        assert_eq!(t.call("memory_list", json!({})).unwrap()["notes"], json!([]), "nothing was saved");
    }

}
