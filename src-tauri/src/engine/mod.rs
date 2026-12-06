//! S15: what the app asks of a chat engine, and what it may count on. Codex is the first engine ([`crate::codex`]
//! implements these traits in `codex/adapter.rs`); a Claude engine would be a second implementation.
//!
//! [`Engine`] is the one process that holds the saved chats (open, list, rename, archive, delete, models); a
//! [`Session`] is one chat in it (send, steer, stop, release, close, what the thread uses). [`Capabilities`] says what
//! an engine really does, so the screen shows a feature only where it is there and never simulates one that is not.
//!
//! This is the seam only: it changes no behavior. The types of the messages are still Codex's own (`CodexError`,
//! `Piece`, JSON-RPC `Value`s for activity and server requests); making them the app's own typed events is the next
//! step (S15 PR 1c) and needs its own Security review, because approvals travel on them.

use crate::codex::models::{InUse, ModelInfo};
use crate::codex::{ChatInfo, CodexError, HistoryTurn, McpServer, Piece, Replier, Steered, TurnGuard, Turns};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Which engine a chat lives in
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineId {
    Codex,
}

/// What a message that arrives in a running turn does
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// One metadata request (rename, archive, delete) on the engine's process
    fn request(&self, method: &'static str, params: Value) -> Result<Value, CodexError>;
    /// A chat that is deleted is forgotten
    fn forget(&self, id: &str);
    /// Whether the chat `id` is one of this engine's saved chats of the app
    fn owns(&self, id: &str, deadline: Instant) -> Result<bool, CodexError>;
    /// Whether the chat `id` is in `folder`'s list (archived or not)
    fn lists(&self, folder: &Path, id: &str, archived: bool, deadline: Instant) -> Result<bool, CodexError>;
}

/// One chat of an engine
pub trait Session: Send + Sync {
    fn thread_id(&self) -> &str;
    fn turns(&self) -> &Arc<Turns>;
    /// True while a turn has begun and not ended
    fn running(&self) -> bool;
    /// False once the session was closed or its process has gone
    fn alive(&self) -> bool;
    /// Runs the turn that has begun (`turn`, from this chat's [`Turns::begin`]). `on_piece` gets the answer as it streams;
    /// `on_activity` the turn's activity and `on_request` each server request of a folder chat (and whether it is this
    /// turn's), both as the engine sent them (S10). Returns the turn's agent messages in order.
    fn run_dyn(
        &self,
        turn: &TurnGuard,
        text: &str,
        on_piece: &mut dyn FnMut(&Piece),
        on_activity: &mut dyn FnMut(&Value),
        on_request: &mut dyn FnMut(&Value, bool),
    ) -> Result<Vec<String>, CodexError>;
    /// Begins a turn numbered `label` and runs it
    fn send_turn_dyn(&self, label: u64, text: &str, timeout: Duration, on_piece: &mut dyn FnMut(&Piece)) -> Result<Vec<String>, CodexError>;
    /// Adds `text` to the running turn
    fn steer(&self, turn_label: u64, text: &str, timeout: Duration) -> Result<Steered, CodexError>;
    /// Ends the running turn soon
    fn stop(&self);
    /// Ends this session now, also in the middle of a turn
    fn close(&self);
    /// Idle → released; false when a turn has begun
    fn release(&self) -> bool;
    /// The model and effort the thread really runs on, if the engine can tell
    fn in_use(&self, timeout: Duration) -> Option<InUse>;
    fn mcp_servers(&self, timeout: Duration) -> Result<Vec<McpServer>, CodexError>;
    /// One metadata request on this session's process
    fn request(&self, method: &'static str, params: Value) -> Result<Value, CodexError>;
    /// Answers a server request with no
    fn decline_request(&self, req: &Value);
    /// Answers server requests later, from any thread (S10 approvals)
    fn replier(&self) -> Replier;
    #[cfg(test)]
    fn process_id(&self) -> u32;
    #[cfg(test)]
    fn command_groups(&self) -> Vec<libc::pid_t>;
}

/// The generic forms of the closure methods (a trait object cannot take `impl FnMut`)
impl dyn Session {
    pub fn run(&self, turn: &TurnGuard, text: &str, mut on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        self.run_dyn(turn, text, &mut on_piece, &mut |_| {}, &mut |req, _| self.decline_request(req))
    }

    pub fn run_with(&self, turn: &TurnGuard, text: &str, mut on_piece: impl FnMut(&Piece), mut on_activity: impl FnMut(&Value)) -> Result<Vec<String>, CodexError> {
        self.run_dyn(turn, text, &mut on_piece, &mut on_activity, &mut |req, _| self.decline_request(req))
    }

    pub fn run_full(
        &self,
        turn: &TurnGuard,
        text: &str,
        mut on_piece: impl FnMut(&Piece),
        mut on_activity: impl FnMut(&Value),
        mut on_request: impl FnMut(&Value, bool),
    ) -> Result<Vec<String>, CodexError> {
        self.run_dyn(turn, text, &mut on_piece, &mut on_activity, &mut on_request)
    }

    pub fn send_turn(&self, label: u64, text: &str, timeout: Duration, mut on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        self.send_turn_dyn(label, text, timeout, &mut on_piece)
    }
}
