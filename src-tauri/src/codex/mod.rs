//! Talks to `codex app-server` (JSON-RPC, one JSON object per line on stdin/stdout).
//!
//! Message shapes follow the schema that `codex app-server generate-json-schema` prints for
//! Codex [`CODEX_VERSION`]; the files we use are in `codex-schema/0.169.0/` and the tests check
//! every request against them.
//!
//! Safety: Codex runs in a private empty folder with a read-only sandbox and approval policy `never`: a new temp
//! folder for [`Conversation::start`], and the app's one chats folder for a [`Hub`] (S8, checked by [`app_folder`]).
//! Its hooks and its shell, exec, code-mode, shell-snapshot, browser, computer-use, image, plugin,
//! app, web-search and view-image tools are off, a chat cannot start a sub-agent, and every MCP server from
//! the user's Codex config is turned off; the effective config is read back and checked before a thread starts.
//! Any approval request that still arrives is declined. The sign-in stays with Codex: this module never reads or writes
//! its auth files, never reads its stderr, and never puts text from Codex into an error.

#[cfg(any(target_os = "macos", test))]
mod launch;
pub mod models;

use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

mod adapter;
mod memory;
mod once;
mod turns;
mod conversation;
mod proc;
mod protocol;
mod threads;
pub(crate) use memory::{MemoryHost, MemoryLink};
pub use turns::*;
pub use conversation::*;
pub use once::ask_once;
pub use proc::*;
pub use protocol::*;
pub use threads::*;

/// The Codex version whose app-server schema this module was written against. When it moves, check that Codex still
/// makes version 7 thread ids: `made_for_claude` (chat/botdelete.rs) relies on it (I63). Before changing it, also run
/// `cargo test real_codex_sandbox -- --ignored`: the folder profile relies on how this Codex turns globs into rules.
pub const CODEX_VERSION: &str = "0.169.0";
/// A reasonable limit for one question.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
/// Longest message we send (UTF-8 bytes).
pub const MAX_TEXT_BYTES: usize = 64 * 1024;
/// After a turn is stopped or times out, how long Codex has to confirm the turn ended before the process is closed
const STOP_GRACE: Duration = Duration::from_secs(1);
/// A [`Hub`]'s chat after Stop: how long it waits for Codex to confirm the turn ended (longer than a turn's own
/// timeout). Until then the chat is stopping and starts no turn; after it, the shared process is taken as hung and
/// stopped (every chat sees "Codex dies"). Short in unit tests.
const STOP_WAIT: Duration = if cfg!(test) { Duration::from_secs(3) } else { Duration::from_secs(150) };
/// How often a wait whose deadline can move looks at it again
/// S19: how long Codex has to start the turn of a compaction it accepted (it does at once on the schema's order)
const COMPACT_START_WAIT: Duration = if cfg!(test) { Duration::from_millis(600) } else { Duration::from_secs(10) };
const TICK: Duration = Duration::from_millis(50);
/// A steer sent right after Send waits this long at most for Codex to give the turn its id
const STEER_ID_WAIT: Duration = Duration::from_secs(2);
/// A reasonable limit for one steer: Codex's reply and the steer showing up in the turn (about 60 ms in the S7 probe)
pub const STEER_TIMEOUT: Duration = Duration::from_secs(10);

/// Codex features we turn off; `config/read` must report each one as `false` before a thread starts.
const FEATURES_OFF: [&str; 18] = [
    "hooks", // hooks run commands, and Codex also loads them from hooks.json
    "shell_tool", "unified_exec", "code_mode_host",
    "shell_snapshot", // starts the user's login shell to copy its environment
    "browser_use", "browser_use_external", "computer_use", "in_app_browser", "image_generation",
    "plugins", "remote_plugin", "apps", "tool_suggest",
    "memories",
    "view_image", // a text chat has no files to look at
    "multi_agent", "multi_agent_v2",
];

/// Codex offers its sub-agent tools to some models whatever the `multi_agent` features say. `agents.enabled=false`
/// takes the tools away, and room for one thread (the chat itself) refuses a spawn if they are offered anyway.
/// Text and folder chats both pass these.
pub(crate) const NO_SUB_AGENTS: [&str; 2] = ["agents.enabled=false", "features.multi_agent_v2.max_concurrent_threads_per_session=1"];

/// `config/read` shows that [`NO_SUB_AGENTS`] was taken
pub(crate) fn no_sub_agents(config: &Value) -> bool {
    config["agents"]["enabled"] == false && config["features"]["multi_agent_v2"]["max_concurrent_threads_per_session"] == 1
}

/// `config/read` shows the feature off. `multi_agent_v2` reads back as a table, because it also carries the limit.
pub(crate) fn feature_off(features: &serde_json::Map<String, Value>, name: &str) -> bool {
    let value = features.get(name);
    let value = if name == "multi_agent_v2" { value.and_then(|v| v.get("enabled")) } else { value };
    value == Some(&json!(false))
}

/// Errors never carry text from Codex (it could hold account details): only our own words,
/// a JSON-RPC error code, or a short error code checked to be plain letters.
#[derive(Debug, PartialEq)]
pub enum CodexError {
    /// `codex` could not be started (not installed or not on PATH).
    NotInstalled,
    /// Codex is installed but nobody has signed in (`codex login`).
    NotSignedIn,
    /// The installed Codex is a different version from the one this code was written for.
    WrongVersion { found: String },
    /// The message is longer than [`MAX_TEXT_BYTES`].
    TextTooLong,
    /// The app-server exited before the answer arrived.
    ProcessDied,
    /// Claude ended and its in-memory context is gone; start a new chat.
    ContextLost,
    /// No answer before the time limit.
    Timeout,
    /// The turn was stopped with [`Conversation::stop`].
    Stopped,
    /// Stop came before `turn/start` went out: nothing reached Codex (the screen puts the text back in the box).
    NotSent,
    /// A turn is already running in this conversation (one at a time, no queue).
    Busy,
    /// The conversation was closed.
    Closed,
    /// No turn is running to steer, or the turn ended before the steer reached it (S7: the screen queues it).
    NotRunning,
    /// The running turn is being stopped, so it takes no steer.
    Stopping,
    /// S19: the engine of this chat has no compaction request (Claude)
    Unsupported,
    /// S19: Codex took `thread/compact/start` but started no turn for it (nothing runs; the chat and Codex stay as they are)
    CompactionNotStarted,
    /// The turn ended without an answer; `reason` is Codex's error code (for example `usageLimitExceeded`).
    TurnFailed { reason: String },
    /// Codex answered one of our requests with a JSON-RPC error.
    Rpc { method: &'static str, code: i64 },
    /// A safety setting did not take effect, so nothing was sent to the model.
    Unsafe(&'static str),
    /// A reply we cannot work with.
    Protocol(&'static str),
    /// The app's chats folder is not a private empty folder of this user's (its path; S8)
    UnsafeFolder(String),
    /// A chat id that is not a Codex thread id
    BadId,
    /// A thread that is not one of the app's chats (its `cwd` is not the app folder)
    NotOurs,
    /// A saved chat whose file is gone
    Missing,
    BadTitle,
    RecordUpdate,
    /// S18 L4: a delete took the chat out of the app, but a Codex thread of it was in neither of Codex's lists (moved to
    /// another folder or account, or deleted outside the app): it cannot be said to be gone
    NotListed,
    /// The app's chat index has no room for one more chat that cannot be dropped (a folder chat), so it was not made
    IndexFull,
    /// S10: the work folder may not be used (security rule 3)
    FolderRefused(crate::workspace::folder::FolderRefusal),
}

impl std::fmt::Display for CodexError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::NotInstalled => write!(f, "Codex is not installed (could not start `codex app-server`)"),
            Self::NotSignedIn => write!(f, "Codex is not signed in: run `codex login` once"),
            Self::WrongVersion { found } => write!(
                f,
                "Codex {found} is installed, but Thoth was written for Codex {CODEX_VERSION}; install {CODEX_VERSION} or update the app"
            ),
            Self::TextTooLong => write!(f, "the message is longer than {MAX_TEXT_BYTES} bytes"),
            Self::ProcessDied => write!(f, "Codex stopped before it answered"),
            Self::ContextLost => write!(f, "Claude session ended; start a new chat"),
            Self::Timeout => write!(f, "Codex did not answer in time"),
            Self::Stopped => write!(f, "the answer was stopped"),
            Self::NotSent => write!(f, "stopped before the message was sent"),
            Self::Busy => write!(f, "Codex is still answering the last message"),
            Self::Closed => write!(f, "the conversation is closed"),
            Self::NotRunning => write!(f, "Codex is not answering a message now"),
            Self::Stopping => write!(f, "the answer is being stopped"),
            Self::Unsupported => write!(f, "this chat's engine does not take that command"),
            Self::CompactionNotStarted => write!(f, "Codex did not start compacting"),
            Self::TurnFailed { reason } => write!(f, "Codex could not answer ({reason})"),
            Self::Rpc { method, code } => write!(f, "Codex refused `{method}` (error {code})"),
            Self::Unsafe(what) => write!(f, "stopped before asking Codex: {what}"),
            Self::Protocol(what) => write!(f, "unexpected reply from Codex: {what}"),
            Self::UnsafeFolder(path) => write!(f, "the chats folder {path} must be a private empty folder: move the files in it somewhere else, then open the app again"),
            Self::BadId => write!(f, "that is not a chat id"),
            Self::NotOurs => write!(f, "that chat is not one of this app's chats"),
            Self::Missing => write!(f, "the saved chat could not be found"),
            Self::BadTitle => write!(f, "enter a single-line title of at most 512 bytes"),
            Self::RecordUpdate => write!(f, "Codex changed the chat, but the app could not update the folder record"),
            Self::NotListed => write!(f, "the chat is removed from the app, but Codex did not list a part of it, so that part may still be in Codex"),
            Self::IndexFull => write!(f, "the app's chat list is full of work-folder chats: delete some before starting a new one"),
            Self::FolderRefused(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for CodexError {}

impl CodexError {
    /// A stable name for the screen to switch on (the message is for people)
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NotInstalled => "not_installed",
            Self::NotSignedIn => "not_signed_in",
            Self::WrongVersion { .. } => "wrong_version",
            Self::TextTooLong => "text_too_long",
            Self::ProcessDied => "process_died",
            Self::ContextLost => "context_lost",
            Self::Timeout => "timeout",
            Self::Stopped => "stopped",
            Self::NotSent => "not_sent",
            Self::Busy => "busy",
            Self::Closed => "closed",
            Self::NotRunning => "not_running",
            Self::Stopping => "stopping",
            Self::Unsupported => "unsupported",
            Self::CompactionNotStarted => "compaction_not_started",
            Self::TurnFailed { .. } => "turn_failed",
            Self::Rpc { .. } => "rpc",
            Self::Unsafe(_) => "unsafe",
            Self::Protocol(_) => "protocol",
            Self::UnsafeFolder(_) => "unsafe_folder",
            Self::BadId => "bad_id",
            Self::NotOurs => "not_ours",
            Self::Missing => "missing",
            Self::BadTitle => "bad_title",
            Self::RecordUpdate => "record_update",
            Self::NotListed => "not_listed",
            Self::IndexFull => "index_full",
            Self::FolderRefused(_) => "folder_refused",
        }
    }
}

/// Sends `text` to a fresh Codex app-server and returns the final answer.
/// Every app-server started here is stopped before this returns.
pub fn ask(program: &str, text: &str, timeout: Duration) -> Result<String, CodexError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(CodexError::TextTooLong);
    }
    let deadline = Instant::now() + timeout;
    let chat = Conversation::start(program, timeout)?;
    chat.send(text, deadline.saturating_duration_since(Instant::now()), |_| {})
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod hub_tests;
