//! S15: what the app asks of a chat engine, and what it may count on. Codex is the first engine ([`crate::codex`]
//! implements these traits in `codex/adapter.rs`); a Claude engine would be a second implementation.
//!
//! [`Engine`] is the one process that holds the saved chats (open, list, rename, archive, delete, models); a
//! [`Session`] is one chat in it (send, steer, stop, release, close, what the thread uses). [`Capabilities`] says what
//! an engine really does, so the screen shows a feature only where it is there and never simulates one that is not.
//!
//! A turn reports itself to the app as typed [`Event`]s (S15 PR 1c, 1d): text, usage, activity, a file change's
//! [`approval::Change`]s and a server request ([`approval::Request`], answered once through its
//! [`approval::Responder`]). The engine reads its own wire format into them and writes the answer back; the app never
//! looks into a JSON-RPC message of Codex. What is still Codex's own: `CodexError` and `Piece`.

use crate::codex::models::{InUse, ModelInfo};
pub mod approval;
pub(crate) mod claude;
pub mod once;

use crate::codex::{ChatInfo, CodexError, ContextUse, HistoryTurn, McpServer, Piece, Steered, TurnGuard, Turns};
use approval::{Answer, Change, Request, Responder};
use crate::workspace::Activity;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Which engine a chat lives in
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineId {
    Codex,
    Claude,
}

impl EngineId {
    /// What a message sent in a running turn does in this engine, the one place that says it (S24). Claude's pinned CLI
    /// runs it as its own turn after the answer (a text-only turn has no point to fold it in), so it can only queue.
    pub const fn steer(self) -> Steer {
        match self {
            Self::Codex => Steer::Midturn,
            Self::Claude => Steer::Queue,
        }
    }

    /// The name the chat index writes
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "codex" => Some(Self::Codex),
            "claude" => Some(Self::Claude),
            _ => None,
        }
    }
}

/// What a message that arrives in a running turn does
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Steer {
    /// It joins the running turn
    Midturn,
    /// It waits and goes as the next turn
    Queue,
    /// It is refused
    Unavailable,
}

/// What an engine really does. A field that is false or `Unavailable` is shown as not there, never as supported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// Answers arrive in pieces while the turn runs
    pub streaming: bool,
    pub steer: Steer,
    /// Stop ends the running turn and the chat goes on
    pub interrupt: bool,
    /// A turn reports the context it used
    pub usage: bool,
    /// A chat can be opened again after the engine started again
    pub resume: bool,
    /// Saved chats can be listed and their turns read back
    pub history: bool,
    /// The engine lists its models and efforts
    pub models: bool,
    /// Chats can work in a folder, with approvals
    pub folders: bool,
}

/// One thing a running turn reports, in the order it happened
pub enum Event<'a> {
    /// A piece of the answer
    Text(&'a Piece),
    /// The context the turn used so far (S13)
    Usage(ContextUse),
    /// The engine finished compacting this chat's context (S19), automatically or on request. `pre` is the context it had
    /// before, when the engine says (Claude: `pre_tokens`); there is no size after, Claude's `post_tokens` is not the new use (S25 F5)
    Compacted { pre: Option<u64> },
    /// What a folder chat's turn did (S10), as plain text
    Activity(Activity),
    /// The file changes of an item of the turn, by its id: an approval of a patch shows the real diff of its item
    FileChange { id: String, changes: Vec<Change> },
    /// A request of a folder chat, and whether it is this turn's; `responder` must answer it, now or later
    Request { request: Request, responder: Responder, this_turn: bool },
}

/// An engine: the process that keeps the chats
pub trait Engine: Send + Sync {
    fn id(&self) -> EngineId;
    fn capabilities(&self) -> Capabilities;
    /// False once it was closed or its process has gone
    fn alive(&self) -> bool;
    fn close(&self);
    /// A new chat that uses `turns` for its turn state; `notes` are what the owner's memory tells it
    fn new_chat_in(&self, turns: Arc<Turns>, timeout: Duration, notes: &str) -> Result<Arc<dyn Session>, CodexError>;
    /// A saved chat opened again, with the turns it had
    fn open_chat(&self, id: &str, timeout: Duration) -> Result<(Arc<dyn Session>, Vec<HistoryTurn>), CodexError>;
    fn open_chat_in(&self, id: &str, turns: Arc<Turns>, timeout: Duration) -> Result<(Arc<dyn Session>, Vec<HistoryTurn>), CodexError>;
    fn models(&self, timeout: Duration) -> Result<Vec<ModelInfo>, CodexError>;
    fn list(&self, cursor: Option<&str>, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError>;
    fn archived(&self, cursor: Option<&str>, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError>;
    fn list_filtered(&self, folder: &Path, cursor: Option<&str>, archived: bool, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError>;
    /// The latest turns of the saved chat `id`, read without opening it
    fn history(&self, id: &str, deadline: Instant) -> Result<Vec<HistoryTurn>, CodexError>;
    /// One metadata request (rename, archive, delete) on the engine's process
    fn request(&self, method: &'static str, params: Value) -> Result<Value, CodexError>;
    /// A chat that is deleted is forgotten
    fn forget(&self, id: &str);
    /// Whether the chat `id` is one of this engine's saved chats of the app
    fn owns(&self, id: &str, deadline: Instant) -> Result<bool, CodexError>;
    /// Whether the chat `id` is in `folder`'s list (archived or not)
    fn lists(&self, folder: &Path, id: &str, archived: bool, deadline: Instant) -> Result<bool, CodexError>;
    /// Verifies account sign-in on the engine's process in advance so later checks/sends do not wait for it.
    fn check_account(&self, _deadline: Instant) -> Result<(), CodexError> { Ok(()) }
}

/// One chat of an engine
pub trait Session: Send + Sync {
    /// Verifies any account check deferred from session startup. Other providers finish their own login flow at open.
    fn check_account(&self, _deadline: Instant) -> Result<(), CodexError> { Ok(()) }
    /// True once an account check confirmed the session's process is signed out.
    fn signed_out(&self) -> bool { false }
    fn thread_id(&self) -> &str;
    fn turns(&self) -> &Arc<Turns>;
    /// True while a turn has begun and not ended
    fn running(&self) -> bool;
    /// False once the session was closed or its process has gone
    fn alive(&self) -> bool;
    /// Runs the turn that has begun (`turn`, from this chat's [`Turns::begin`]); `on_event` gets everything the turn
    /// reports while it runs. Returns the turn's agent messages in order.
    fn run_dyn(&self, turn: &TurnGuard, text: &str, on_event: &mut dyn FnMut(Event)) -> Result<Vec<String>, CodexError>;
    /// Begins a turn numbered `label` and runs it
    fn send_turn_dyn(&self, label: u64, text: &str, timeout: Duration, on_piece: &mut dyn FnMut(&Piece)) -> Result<Vec<String>, CodexError>;
    /// S19: compacts this chat's context as the turn that has begun (`turn`); `on_event` gets the compaction and the new
    /// context use. Engines that cannot say so
    fn compact_dyn(&self, _turn: &TurnGuard, _on_event: &mut dyn FnMut(Event)) -> Result<(), CodexError> {
        Err(CodexError::Unsupported)
    }
    /// Adds `text` to the running turn
    fn steer(&self, turn_label: u64, text: &str, timeout: Duration) -> Result<Steered, CodexError>;
    /// Ends the running turn soon
    fn stop(&self);
    fn stop_at(&self, label: Option<u64>) {
        let _ = label;
        self.stop();
    }
    /// Ends this session now, also in the middle of a turn
    fn close(&self);
    /// Idle → released; false when a turn has begun
    fn release(&self) -> bool;
    /// The model and effort the thread really runs on, if the engine can tell
    fn in_use(&self, timeout: Duration) -> Option<InUse>;
    fn mcp_servers(&self, timeout: Duration) -> Result<Vec<McpServer>, CodexError>;
    /// One metadata request on this session's process
    fn request(&self, method: &'static str, params: Value) -> Result<Value, CodexError>;
    #[cfg(test)]
    fn process_id(&self) -> u32;
    #[cfg(test)]
    fn command_groups(&self) -> Vec<libc::pid_t>;
}

/// The generic forms of the closure methods (a trait object cannot take `impl FnMut`)
impl dyn Session {
    /// A turn of a text chat: the answer in pieces; any server request is declined
    pub fn run(&self, turn: &TurnGuard, text: &str, mut on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        self.run_dyn(turn, text, &mut |event| match event {
            Event::Text(piece) => on_piece(piece),
            Event::Request { responder, .. } => responder.answer(Answer::No),
            _ => {}
        })
    }

    pub fn send_turn(&self, label: u64, text: &str, timeout: Duration, mut on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        self.send_turn_dyn(label, text, timeout, &mut on_piece)
    }
}
