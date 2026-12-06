//! Talks to `codex app-server` (JSON-RPC, one JSON object per line on stdin/stdout).
//!
//! Message shapes follow the schema that `codex app-server generate-json-schema` prints for
//! Codex [`CODEX_VERSION`]; the files we use are in `codex-schema/0.169.0/` and the tests check
//! every request against them.
//!
//! Safety: Codex runs in a private empty folder with a read-only sandbox and approval policy `never`: a new temp
//! folder for [`Conversation::start`], and the app's one chats folder for a [`Hub`] (S8, checked by [`app_folder`]).
//! Its hooks and its shell, exec, code-mode, shell-snapshot, browser, computer-use, image, plugin,
//! app and web-search tools are off, and every MCP server from the user's Codex config is turned
//! off; the effective config is read back and checked before a thread starts. Any approval request
//! that still arrives is declined. The sign-in stays with Codex: this module never reads or writes
//! its auth files, never reads its stderr, and never puts text from Codex into an error.

#[cfg(any(target_os = "macos", test))]
mod launch;
pub mod models;

use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// The Codex version whose app-server schema this module was written against.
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
const TICK: Duration = Duration::from_millis(50);
/// A steer sent right after Send waits this long at most for Codex to give the turn its id
const STEER_ID_WAIT: Duration = Duration::from_secs(2);
/// A reasonable limit for one steer: Codex's reply and the steer showing up in the turn (about 60 ms in the S7 probe)
pub const STEER_TIMEOUT: Duration = Duration::from_secs(10);

/// Codex features we turn off; `config/read` must report each one as `false` before a thread starts.
const FEATURES_OFF: [&str; 15] = [
    "hooks", // hooks run commands, and Codex also loads them from hooks.json
    "shell_tool", "unified_exec", "code_mode_host",
    "shell_snapshot", // starts the user's login shell to copy its environment
    "browser_use", "browser_use_external", "computer_use", "in_app_browser", "image_generation",
    "plugins", "remote_plugin", "apps", "tool_suggest",
    "memories",
];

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
            Self::Timeout => write!(f, "Codex did not answer in time"),
            Self::Stopped => write!(f, "the answer was stopped"),
            Self::NotSent => write!(f, "stopped before the message was sent"),
            Self::Busy => write!(f, "Codex is still answering the last message"),
            Self::Closed => write!(f, "the conversation is closed"),
            Self::NotRunning => write!(f, "Codex is not answering a message now"),
            Self::Stopping => write!(f, "the answer is being stopped"),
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
            Self::Timeout => "timeout",
            Self::Stopped => "stopped",
            Self::NotSent => "not_sent",
            Self::Busy => "busy",
            Self::Closed => "closed",
            Self::NotRunning => "not_running",
            Self::Stopping => "stopping",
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

/// One piece of an answer as it streams in. `item` changes when Codex starts a new message in the same turn.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub item: String,
    pub text: String,
}

/// One chat's turn: the only place it moves, under one lock (S8, Engineering Lead and Security, #53):
///
/// ```text
/// idle ──begin──▶ starting ──turn/start sent──▶ running ──Stop──▶ stopping ──Codex confirms──▶ idle
///   │                │  └─Stop: never sent (stopped)              └─the deadline passes: the process is stopped
///   └─release (idle only)──▶ released (no conversation; the next begin opens one again)
/// ```
///
/// A hub's chat keeps one `Turns` for all the conversations it has (it is opened again after Codex restarts or a
/// release), so a Stop that comes while the chat is still being opened, or a release while a turn begins, is decided
/// under the same lock as the turn itself. Each turn has one deadline; Stop moves it, and the wait for the answer
/// reads it every time, so a turn has one answer and one end. A private conversation has its own.
#[derive(Default)]
pub struct Turns {
    state: std::sync::Mutex<TurnState>,
    /// Signalled whenever the state changes in a way a waiting steer or send cares about
    changed: Condvar,
    /// S10: clean-ups still ending a stopped turn's commands; no turn begins until they are done, so a clean-up
    /// never meets the next turn's commands (each one only ends the groups it listed when it began)
    cleaning: Arc<std::sync::atomic::AtomicUsize>,
}

/// The phases of [`Turns`], for tests and docs
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Idle,
    /// Begun: the conversation may still be opening, and `turn/start` has not gone out
    Starting,
    Running,
    /// Stop was asked; Codex has not confirmed the end yet
    Stopping,
}

/// The state of [`Turns`]
#[derive(Default)]
struct TurnState {
    /// Turns begun so far
    count: u64,
    /// Number of the turn that has begun, 0 when idle (one turn at a time)
    running: u64,
    /// The caller's number for that turn ([`Conversation::send_turn`])
    label: u64,
    /// `turn/start` went out for it
    sent: bool,
    /// The turn's id, once Codex has given it
    id: Option<String>,
    stop_asked: bool,
    /// The turn's one deadline (a Stop moves it)
    deadline: Option<Instant>,
    /// The deadline passed: the turn is ending (a Stop after this changes nothing)
    ending: bool,
    /// Serial of the conversation that may run turns now; 0 when none (released, closed)
    open: u64,
    /// Codex has saved the chat: one of its turns got a turn id (a hub's new chat is saved from its first turn)
    saved: bool,
    /// A chat-management RPC owns the idle chat until its result is known.
    changing: bool,
    retired: bool,
    /// Steers Codex has shown, by client id (ids are unique in the app's life, see [`steer_client_id`], so this is
    /// never cleared): how many agent messages of the turn had text before it
    shown: HashMap<String, usize>,
    /// The highest label begun so far
    last_label: u64,
    /// A Stop for a label that had not begun yet (it came in before its send): that turn begins stopped
    stop_upto: u64,
    /// Where the running turn was sent (its process and thread), set with `sent`: a Stop interrupts through it
    /// under this lock, whoever calls it, so a turn id that comes in just before the Stop is never missed
    route: Option<(Arc<Proc>, String)>,
    /// S14: where the running turn's `turn/start` reads its model and effort, at the moment it goes out
    /// ([`TurnGuard::set_pick`]); none: Codex keeps what the thread has
    pick: Option<PickSource>,
}

impl TurnState {
    fn phase(&self) -> Phase {
        match (self.running, self.sent, self.stop_asked) {
            (0, _, _) => Phase::Idle,
            (_, _, true) => Phase::Stopping,
            (_, false, false) => Phase::Starting,
            (_, true, false) => Phase::Running,
        }
    }
}

impl Turns {
    /// idle → starting: the turn `label` begins now (its deadline is `timeout` from now), or `Busy`
    pub fn begin(self: &Arc<Self>, label: u64, timeout: Duration) -> Result<TurnGuard, CodexError> {
        let mut t = self.state.lock().unwrap();
        if t.retired {
            return Err(CodexError::Missing);
        }
        if t.running != 0 || t.changing || self.cleaning.load(SeqCst) != 0 {
            // also while stopping (Codex would steer a turn/start into the old turn) and while the stopped turn's
            // commands are still being ended
            return Err(CodexError::Busy);
        }
        t.count += 1;
        t.running = t.count;
        t.label = label;
        t.last_label = t.last_label.max(label);
        t.sent = false;
        t.id = None;
        t.route = None;
        t.pick = None;
        // a Stop for this turn came in before it began: it begins stopped and nothing is sent
        t.stop_asked = label != 0 && label <= t.stop_upto;
        t.ending = false;
        t.deadline = Some(Instant::now() + timeout);
        Ok(TurnGuard { turns: self.clone(), number: t.count })
    }

    pub(crate) fn change(&self) -> Result<ChatChange<'_>, CodexError> {
        let mut t = self.state.lock().unwrap();
        if t.running != 0 || t.changing || self.cleaning.load(SeqCst) != 0 {
            return Err(CodexError::Busy);
        }
        if t.retired || !t.saved {
            return Err(CodexError::Missing);
        }
        t.changing = true;
        Ok(ChatChange(self))
    }

    pub fn phase(&self) -> Phase {
        self.state.lock().unwrap().phase()
    }

    /// Codex has saved this chat (see [`TurnState::saved`])
    pub fn saved(&self) -> bool {
        self.state.lock().unwrap().saved
    }

    /// S10: a card waits for the owner until `until`: the running turn's deadline moves there if it is sooner (a
    /// turn's own timeout never ends it while a card is open). Nothing once it is stopping or ending.
    pub fn hold(&self, until: Instant) {
        let mut t = self.state.lock().unwrap();
        if t.running != 0 && !t.stop_asked && !t.ending {
            t.deadline = t.deadline.map(|d| d.max(until));
        }
    }

    /// For a chat known to be saved (it was in the list)
    pub fn mark_saved(&self) {
        self.state.lock().unwrap().saved = true;
    }

    /// Stop the turn `label` (`None`: whichever runs): starting → stopping (the turn is never sent) or running →
    /// stopping (Codex is told at once if it gave the turn id, through the turn's own route; else the send interrupts
    /// as soon as the id comes). A label that has not begun yet is kept: that turn begins stopped (a Stop that came
    /// in before its send). The deadline moves to `wait` from now: later only (a hub's chat waits for Codex), or to
    /// exactly that (a private conversation closes sooner). Nothing for a turn that ended, already stopping, or ending.
    /// Returns the label of the turn this Stop stopped now, if any (not one that has not begun yet: nothing of it
    /// waits for the owner).
    fn stop(&self, label: Option<u64>, wait: Duration, later_only: bool) -> Option<u64> {
        let mut t = self.state.lock().unwrap();
        if let Some(l) = label
            && l > t.last_label
        {
            t.stop_upto = t.stop_upto.max(l); // not begun yet
            return None;
        }
        if t.running == 0 || label.is_some_and(|l| l != t.label) || t.stop_asked || t.ending {
            return None;
        }
        let stopped = t.label;
        t.stop_asked = true;
        let at = Instant::now() + wait;
        t.deadline = Some(match t.deadline {
            Some(d) if later_only => d.max(at),
            _ => at,
        });
        if let (Some(id), Some((proc, thread))) = (&t.id, &t.route) {
            interrupt_on(proc, thread, id); // the id of this very turn: read under the same lock
        }
        if let Some((proc, _)) = &t.route {
            // S10: Codex goes on running a command after turn/interrupt: this turn's commands, listed now
            self.end_commands(proc);
        }
        drop(t);
        self.changed.notify_all();
        Some(stopped)
    }

    /// S10: ends the commands a folder process runs now, on a thread of their own. Called under the state lock
    /// while this turn runs (or as it ends), so the groups listed are this turn's; [`Turns::begin`] waits for it.
    fn end_commands(&self, proc: &Proc) {
        let groups = proc.pause_and_term(); // Codex is paused only while they are listed and sent SIGTERM
        if groups.is_empty() {
            return;
        }
        let cleaning = self.cleaning.clone();
        cleaning.fetch_add(1, SeqCst);
        std::thread::spawn(move || {
            crate::workspace::finish_groups(&groups);
            cleaning.fetch_sub(1, SeqCst);
        });
    }

    /// The running turn's deadline, or `None` once it has passed (then the turn is ending: a Stop after this
    /// changes nothing). Decided under the lock, so a Stop and the deadline never both win.
    fn until(&self) -> Option<Instant> {
        let mut t = self.state.lock().unwrap();
        if t.ending {
            return None;
        }
        match t.deadline {
            Some(d) if Instant::now() < d => Some(d),
            _ => {
                t.ending = true;
                None
            }
        }
    }
}

pub(crate) struct ChatChange<'a>(&'a Turns);

impl ChatChange<'_> {
    pub(crate) fn retire(&self) {
        self.0.state.lock().unwrap().retired = true;
    }
}

impl Drop for ChatChange<'_> {
    fn drop(&mut self) {
        self.0.state.lock().unwrap().changing = false;
    }
}

/// What gives a turn its model and effort: asked once, right before `turn/start` goes out, so a list that changed while
/// the chat was being opened again (resumed) is the list that decides (S14, Tester #105)
pub type PickSource = Arc<dyn Fn() -> Option<crate::codex::models::Pick> + Send + Sync>;

/// The turn that has begun ([`Turns::begin`]); dropping it ends the turn (idle again), however it ended.
pub struct TurnGuard {
    turns: Arc<Turns>,
    number: u64,
}

impl TurnGuard {
    /// S14: where this turn's `turn/start` reads its model and effort. Set before the turn runs ([`Conversation::run`]);
    /// a turn that already sent keeps what it started with.
    pub fn set_pick(&self, source: PickSource) {
        let mut t = self.turns.state.lock().unwrap();
        if t.running == self.number && !t.sent {
            t.pick = Some(source);
        }
    }
}

impl Drop for TurnGuard {
    fn drop(&mut self) {
        if let Ok(mut t) = self.turns.state.lock()
            && t.running == self.number
        {
            if t.stop_asked
                && let Some((proc, _)) = t.route.take()
            {
                // a command Codex started after the Stop was sent, before it took the interrupt
                self.turns.end_commands(&proc);
            }
            t.running = 0;
            t.sent = false;
            t.id = None;
            t.route = None;
            t.pick = None;
            t.stop_asked = false;
            t.ending = false;
            t.deadline = None;
        }
        self.turns.changed.notify_all();
    }
}

/// One thread (a chat) in an app-server. One turn at a time per thread; [`Conversation::stop`] and
/// [`Conversation::close`] may be called from other threads while a turn runs.
///
/// [`Conversation::start`] makes a private app-server for this one thread (a temp folder, nothing saved), which
/// dropping the conversation stops. [`Hub`] makes conversations that share one app-server (S8): their turns run at
/// the same time, each reading only its own thread's events.
pub struct Conversation {
    /// This thread's events, routed here by the process's reader thread
    lane: std::sync::Mutex<Lane>,
    // field order = drop order: the process stops (if this was its last user) before its folder is removed
    proc: Arc<Proc>,
    thread_id: String,
    /// The chat's turn (shared by every conversation of a hub's chat)
    turns: Arc<Turns>,
    /// This conversation may run turns while `turns.open` is this
    serial: u64,
    /// A [`Hub`]'s chat: its process is shared, so ending this chat never stops the process (see [`cut_off`])
    shared: bool,
    /// The generation of this chat's lane, to take its route away (see [`cut_off`])
    lane_gen: u64,
    _dir: Option<WorkDir>,
}

/// How much of the model's context a thread uses (S13), from Codex's `thread/tokenUsage/updated`
/// (probed on Codex 0.169.0, see PR #97). `used` is `tokenUsage.last.totalTokens`: the tokens of
/// the latest model call, which is the context the next call starts from. `tokenUsage.total` is a running sum over
/// every call of the thread and says nothing about the window. `window` is `modelContextWindow` of the same
/// notification (`config/read` has none in 0.169.0); `None` when Codex sends no positive number: the screen then
/// shows nothing, and this never guesses a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ContextUse {
    pub used: u64,
    pub window: Option<u64>,
}

impl ContextUse {
    /// The numbers of one `thread/tokenUsage/updated` notification; `None` for any other message, or when
    /// `last.totalTokens` is not a count. [`Conversation::run_full`] passes on only this turn's messages (the lane
    /// drops another turn's by its `turnId`), so a report is always the running turn's own.
    pub(crate) fn read(msg: &Value) -> Option<Self> {
        if msg["method"] != "thread/tokenUsage/updated" {
            return None;
        }
        let usage = &msg["params"]["tokenUsage"];
        let used = usage["last"]["totalTokens"].as_u64()?;
        let window = usage["modelContextWindow"].as_u64().filter(|w| *w > 0);
        Some(Self { used, window })
    }
}

impl Conversation {
    /// Starts Codex with the safe settings (see the module docs) and opens one thread.
    pub fn start(program: &str, timeout: Duration) -> Result<Self, CodexError> {
        Self::start_cancellable(program, timeout, &StartHandle::default())
    }

    /// [`Conversation::start`] that another thread can cancel with [`StartHandle::cancel`]: the process it
    /// started is killed and reaped at once, and this returns [`CodexError::Closed`].
    pub fn start_cancellable(program: &str, timeout: Duration, handle: &StartHandle) -> Result<Self, CodexError> {
        Self::start_watched(program, timeout, handle).map_err(|e| if handle.cancelled() { CodexError::Closed } else { e })
    }

    fn start_watched(program: &str, timeout: Duration, handle: &StartHandle) -> Result<Self, CodexError> {
        let deadline = Instant::now() + timeout;
        let dir = WorkDir::new()?;
        let proc = Arc::new(Proc::open(program, &dir.0, deadline, handle)?);
        let mut chat = Self::new_thread(&proc, &dir.0, true, deadline, Arc::default(), "")?;
        chat._dir = Some(dir);
        Ok(chat)
    }

    /// `thread/start` in `cwd` with the safe settings; the effective settings Codex reports are checked.
    /// `notes`: the owner's saved notes for this chat (S11, [`crate::memory::section`]; empty for none)
    fn new_thread(proc: &Arc<Proc>, cwd: &Path, ephemeral: bool, deadline: Instant, turns: Arc<Turns>, notes: &str) -> Result<Self, CodexError> {
        let started = proc.request("thread/start", thread_start_params(cwd, ephemeral, notes), deadline)?;
        check_effective(&started, cwd)?;
        let thread_id = started["thread"]["id"].as_str().ok_or(CodexError::Protocol("thread/start without thread.id"))?.to_owned();
        let lane = proc.lane(&thread_id)?;
        Ok(Self::on(proc, thread_id, lane, !ephemeral, turns))
    }

    /// The conversation of `thread_id` on `proc`; it becomes the one of `turns` that may run turns
    pub(crate) fn on(proc: &Arc<Proc>, thread_id: String, lane: Lane, shared: bool, turns: Arc<Turns>) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let serial = SERIAL.fetch_add(1, SeqCst) + 1;
        turns.state.lock().unwrap().open = serial;
        Self { lane_gen: lane.generation, shared, lane: std::sync::Mutex::new(lane), proc: proc.clone(), thread_id, turns, serial, _dir: None }
    }

    /// Keeps `dir` (the process's private folder) until this conversation is dropped (S10 folder chats)
    pub(crate) fn with_dir(mut self, dir: WorkDir) -> Self {
        self._dir = Some(dir);
        self
    }

    /// Codex's id of this thread
    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    /// The process id of this conversation's app-server (S10 tests look for its commands)
    #[cfg(test)]
    pub(crate) fn process_id(&self) -> u32 {
        self.proc.pid()
    }

    /// The command groups Stop would end now (S10 tests)
    #[cfg(test)]
    pub(crate) fn command_groups(&self) -> Vec<libc::pid_t> {
        self.proc.command_groups()
    }

    /// One metadata request on this conversation's app-server.
    pub(crate) fn request(&self, method: &'static str, params: Value) -> Result<Value, CodexError> {
        self.proc.request(method, params, Instant::now() + Duration::from_secs(10))
    }

    /// S14: the model and effort this thread really runs on (`thread/read`, metadata only). `None` when Codex has none
    /// to tell (a chat before its first turn, or one that is not saved yet) or the request fails: the screen shows
    /// nothing then, never a guess.
    pub fn in_use(&self, timeout: Duration) -> Option<crate::codex::models::InUse> {
        let deadline = Instant::now() + timeout;
        let result = self.proc.request("thread/read", json!({ "threadId": self.thread_id, "includeTurns": false }), deadline).ok()?;
        crate::codex::models::InUse::read(&result)
    }

    /// The MCP servers this chat's Codex can use: names and status only (S10 rule 5: no URLs, tools or errors reach
    /// the screen). A server the owner turned off isn't in the chat, so it isn't listed.
    pub fn mcp_servers(&self, timeout: Duration) -> Result<Vec<McpServer>, CodexError> {
        let deadline = Instant::now() + timeout;
        let mut servers = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MCP_PAGES {
            let page = self.proc.request("mcpServerStatus/list", mcp_list_params(&self.thread_id, cursor.as_deref()), deadline)?;
            servers.extend(page["data"].as_array().into_iter().flatten().filter_map(McpServer::read));
            cursor = page["nextCursor"].as_str().filter(|c| !c.is_empty()).map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(servers)
    }

    /// The chat's turn
    pub fn turns(&self) -> &Arc<Turns> {
        &self.turns
    }

    /// True while a turn has begun and not ended
    pub fn running(&self) -> bool {
        self.turns.state.lock().unwrap().running != 0
    }

    /// False once this conversation was closed or its process has gone
    pub fn alive(&self) -> bool {
        self.turns.state.lock().unwrap().open == self.serial && self.proc.alive()
    }

    /// Sends one message in this thread; `on_piece` gets the answer as it streams in, and the full answer
    /// (the turn's last agent message) is returned at the end.
    pub fn send(&self, text: &str, timeout: Duration, on_piece: impl FnMut(&Piece)) -> Result<String, CodexError> {
        self.send_turn(0, text, timeout, on_piece).map(|mut parts| parts.pop().unwrap_or_default())
    }

    /// [`Conversation::send`] that returns every agent message of the turn, in order (a steer starts a new one).
    /// `label` is the caller's number for this turn; [`Conversation::steer`] returns it.
    pub fn send_turn(&self, label: u64, text: &str, timeout: Duration, on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        if !self.alive() {
            return Err(CodexError::Closed);
        }
        let turn = self.turns.begin(label, timeout)?;
        self.run(&turn, text, on_piece)
    }

    /// Runs the turn that has begun (`turn`, from this chat's [`Turns::begin`]): starting → running → idle.
    pub fn run(&self, turn: &TurnGuard, text: &str, on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        self.run_with(turn, text, on_piece, |_| {})
    }

    /// [`Conversation::run`] that also passes the turn's activity on (S10 folder chats): `item/started` and
    /// `item/completed` of commands, file changes, web searches and MCP tool calls, command output deltas and
    /// `turn/diff/updated`, each as Codex sent it (`crate::workspace::Activity` reads them). Every request is declined.
    pub fn run_with(&self, turn: &TurnGuard, text: &str, on_piece: impl FnMut(&Piece), on_activity: impl FnMut(&Value)) -> Result<Vec<String>, CodexError> {
        self.run_full(turn, text, on_piece, on_activity, |req, _| self.decline_request(req))
    }

    /// [`Conversation::run_with`] where `on_request` gets each forwarded server request (S10 approvals, see
    /// `forwarded`) and whether it is this turn's; it must answer every one, now or later ([`Conversation::replier`]).
    pub fn run_full(
        &self,
        turn: &TurnGuard,
        text: &str,
        mut on_piece: impl FnMut(&Piece),
        mut on_activity: impl FnMut(&Value),
        mut on_request: impl FnMut(&Value, bool),
    ) -> Result<Vec<String>, CodexError> {
        debug_assert!(Arc::ptr_eq(&turn.turns, &self.turns));
        if text.len() > MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        let mut lane = self.lane.lock().map_err(|_| CodexError::Closed)?;
        // starting → running, or never sent: the one check, under the lock a Stop and a release take
        {
            let mut t = self.turns.state.lock().unwrap();
            if t.running != turn.number || t.ending || t.deadline.is_none_or(|d| Instant::now() >= d) {
                t.ending = true;
                return Err(CodexError::Timeout); // the deadline passed while the chat was being opened: nothing sent
            }
            if t.stop_asked {
                return Err(CodexError::NotSent); // stopped before anything went to Codex
            }
            if t.open != self.serial || !self.proc.alive() {
                return Err(CodexError::Closed);
            }
            t.sent = true;
            t.route = Some((self.proc.clone(), self.thread_id.clone()));
        }
        // whatever an earlier turn left in the lane is not this turn's: its requests are declined (Security #75)
        while let Ok(old) = lane.lines.try_recv() {
            if old.get("id").is_some() && old.get("method").is_some() {
                self.decline_request(&old);
            }
        }
        let until = || self.turns.until();
        let result = (|| {
            // read now, after any resume and outside the lock (the source takes the chat's own locks)
            let source = self.turns.state.lock().unwrap().pick.clone();
            let pick = source.and_then(|read| read());
            let started = self.proc.request_until("turn/start", turn_start_params(&self.thread_id, text, pick.as_ref()), &until)?;
            let turn_id = started["turn"]["id"].as_str().ok_or(CodexError::Protocol("turn/start without turn.id"))?.to_owned();
            let mut t = self.turns.state.lock().unwrap();
            t.id = Some(turn_id.clone());
            t.saved = true; // Codex saves a thread from its first turn on
            if t.stop_asked {
                self.interrupt(&turn_id); // stop came while turn/start was on its way
            }
            drop(t);
            self.turns.changed.notify_all(); // a steer may be waiting for the id
            let mut shown = |client_id: &str, after: usize| {
                self.turns.state.lock().unwrap().shown.insert(client_id.to_owned(), after);
                self.turns.changed.notify_all();
            };
            lane.answer(&turn_id, &until, &mut on_piece, &mut shown, &mut on_activity, &mut on_request)
        })();
        let (turn_id, stop_asked, owner_closed) = {
            let t = self.turns.state.lock().unwrap();
            (t.id.clone(), t.stop_asked, t.open != self.serial)
        };
        // Is the turn known to be over? If not, Codex may still be working on it.
        let over = match (&result, &turn_id) {
            (Ok(_) | Err(CodexError::Stopped | CodexError::TurnFailed { .. } | CodexError::Rpc { .. }), _) => true,
            (Err(CodexError::Protocol(_)), Some(_)) => true, // the turn finished, without an answer
            // the turn's own timeout (no Stop): interrupt it and give Codex a moment to confirm
            (Err(CodexError::Timeout), Some(turn_id)) if !stop_asked => {
                self.interrupt(turn_id);
                lane.ended(turn_id, Instant::now() + STOP_GRACE, &mut |req, _| self.decline_request(req))
            }
            _ => false, // no turn id yet, a Stop that was not confirmed in time, or the process failed
        };
        if over {
            return match result {
                Err(_) if owner_closed => Err(CodexError::Closed),
                other => other,
            };
        }
        if !self.shared {
            self.close();
            return match result {
                Err(_) if owner_closed || stop_asked => Err(CodexError::Closed), // S4: a Stop not confirmed in 1 s closes
                other => other,
            };
        }
        // A hub's turn that never confirmed its end: the process is shared, so one turn cannot be ended on its own.
        // It is taken as hung and stopped: every chat, this one too, sees "Codex dies", and the hub starts again on
        // the next use.
        self.turns.state.lock().unwrap().open = 0;
        self.proc.kill();
        self.turns.changed.notify_all();
        Err(if owner_closed { CodexError::Closed } else { CodexError::ProcessDied })
    }

    /// Ends the running turn soon (its `send` returns [`CodexError::Stopped`] once Codex confirms it, or
    /// [`CodexError::NotSent`] at once when `turn/start` has not gone out yet); the conversation stays usable. If Codex does not confirm:
    /// - a private conversation closes its process after 1 s (that `send` returns [`CodexError::Closed`]);
    /// - a [`Hub`]'s chat keeps waiting (it is stopping: no new turn starts in it) until [`STOP_WAIT`] after the
    ///   Stop, also past the turn's own timeout; then the shared process is stopped and its `send` returns
    ///   [`CodexError::ProcessDied`], as every running chat's does. It is never reported stopped before Codex says so.
    ///
    /// Does nothing when no turn has begun.
    pub fn stop(&self) {
        let (wait, later_only) = if self.shared { (STOP_WAIT, true) } else { (STOP_GRACE, false) };
        let _ = self.turns.stop(None, wait, later_only);
    }

    /// Stop for a hub's chat, for its turn `label` (`None`: whichever runs): also while it has no conversation yet
    /// (it is being opened for this turn), and before the turn has begun (see [`Turns`])
    /// Returns the label of the turn it stopped now, if any (see `Turns::stop`).
    pub fn stop_chat(turns: &Turns, label: Option<u64>) -> Option<u64> {
        turns.stop(label, STOP_WAIT, true)
    }

    /// Ends this conversation now, even in the middle of a turn (that `send` returns [`CodexError::Closed`]):
    /// a private one stops its process; a [`Hub`]'s chat is cut off on its own ([`cut_off`]).
    pub fn close(&self) {
        {
            let mut t = self.turns.state.lock().unwrap();
            if t.open == self.serial {
                t.open = 0;
            }
        }
        cut_off(&self.proc, self.shared, &self.thread_id, self.lane_gen);
        self.turns.changed.notify_all();
    }

    /// Release (a hub's chat): idle → released, decided under the turn's lock: nothing when a turn has begun (also
    /// one still opening the chat). The route goes and Codex is told, both before the lock is let go, so a later
    /// begin and its resume come after the `thread/unsubscribe`. Returns whether it was released.
    pub fn release(&self) -> bool {
        let mut t = self.turns.state.lock().unwrap();
        if t.running != 0 || t.changing {
            return false;
        }
        if t.open == self.serial {
            t.open = 0;
        }
        cut_off(&self.proc, self.shared, &self.thread_id, self.lane_gen);
        drop(t);
        self.turns.changed.notify_all();
        true
    }

    /// Adds `text` to the running turn (Codex `turn/steer`) and returns that turn's label once Codex shows it in
    /// the turn. The turn goes on and its `send` still decides how it ends; a steer never ends it.
    /// Errors: [`CodexError::NotRunning`] when no turn runs, or the turn ended before the steer reached it (also
    /// when Codex accepted it but never showed it); [`CodexError::Stopping`] after [`Conversation::stop`];
    /// [`CodexError::Timeout`] when Codex did not answer in time (it may still add the steer later).
    pub fn steer(&self, turn_label: u64, text: &str, timeout: Duration) -> Result<Steered, CodexError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        let deadline = Instant::now() + timeout;
        let id_deadline = (Instant::now() + STEER_ID_WAIT).min(deadline);
        let mut turn = self.turns.state.lock().unwrap();
        let number = turn.running;
        let turn_id = loop {
            if turn.open != self.serial {
                return Err(CodexError::Closed);
            }
            // the caller names the turn it means: a steer never joins a later turn (a worker that started late)
            if number == 0 || turn.running != number || turn.label != turn_label {
                return Err(CodexError::NotRunning);
            }
            if turn.stop_asked {
                return Err(CodexError::Stopping);
            }
            if let Some(id) = &turn.id {
                break id.clone();
            }
            // turn/start is still on its way: Codex needs the turn id to take a steer
            let left = id_deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
            turn = self.turns.changed.wait_timeout(turn, left).unwrap().0;
        };
        let label = turn.label;
        let id = self.proc.next_id();
        let client_id = steer_client_id(); // comes back as the clientId of the turn's new userMessage item
        let msg = json!({ "id": id, "method": "turn/steer", "params": turn_steer_params(&self.thread_id, &turn_id, text, &client_id) });
        let Some(reply) = self.proc.register(id) else { return Err(CodexError::ProcessDied) };
        if self.proc.send(&msg).is_err() {
            self.proc.unregister(id);
            return Err(CodexError::ProcessDied);
        }
        drop(turn);
        let reply = match reply.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(reply) => reply,
            Err(RecvTimeoutError::Timeout) => {
                self.proc.unregister(id);
                return Err(CodexError::Timeout);
            }
            // the reader thread ended: the process is gone
            Err(RecvTimeoutError::Disconnected) => {
                return Err(if self.turns.state.lock().unwrap().open != self.serial { CodexError::Closed } else { CodexError::ProcessDied });
            }
        };
        if let Some(err) = reply.get("error") {
            // -32600 is how 0.169.0 says "no active turn" or "another turn is active": the steer missed this turn.
            // The message text is never read (it can change, and it is Codex text).
            return Err(match err["code"].as_i64() {
                Some(-32600) => CodexError::NotRunning,
                code => CodexError::Rpc { method: "turn/steer", code: code.unwrap_or(0) },
            });
        }
        if reply["result"]["turnId"] != turn_id.as_str() {
            return Err(CodexError::Protocol("turn/steer answered for another turn"));
        }
        let mut turn = self.turns.state.lock().unwrap();
        loop {
            if let Some(&after) = turn.shown.get(&client_id) {
                return Ok(Steered { turn: label, after });
            }
            if turn.open != self.serial {
                return Err(CodexError::Closed);
            }
            if turn.running != number {
                return Err(CodexError::NotRunning); // ended before Codex showed the steer: it was not used
            }
            let left = deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
            turn = self.turns.changed.wait_timeout(turn, left).unwrap().0;
        }
    }

    fn interrupt(&self, turn_id: &str) {
        interrupt_on(&self.proc, &self.thread_id, turn_id);
    }

    /// Answers a server request with no (see [`decline`])
    pub fn decline_request(&self, req: &Value) {
        let reply = match decline(req["method"].as_str().unwrap_or("")) {
            Ok(result) => json!({ "id": req["id"], "result": result }),
            Err(why) => json!({ "id": req["id"], "error": { "code": -32000, "message": why } }),
        };
        let _ = self.proc.send(&reply);
    }

    /// Answers server requests of this conversation's process later, from any thread (S10 approvals)
    pub fn replier(&self) -> Replier {
        Replier(Answerer::Proc(self.proc.clone()))
    }
}

/// Answers server requests of one app-server ([`Conversation::replier`]); nothing once it has gone
#[derive(Clone)]
pub struct Replier(Answerer);

/// Tests: the `(id, result)` pairs a [`Replier::kept`] was given
#[cfg(test)]
pub type Kept = Arc<Mutex<Vec<(Value, Value)>>>;

#[derive(Clone)]
enum Answerer {
    Proc(Arc<Proc>),
    /// Tests: every `(id, result)` is kept
    #[cfg(test)]
    Kept(Kept),
}

impl Replier {
    pub fn reply(&self, id: &Value, result: Value) {
        match &self.0 {
            Answerer::Proc(proc) => proc.reply(id, result),
            #[cfg(test)]
            Answerer::Kept(kept) => kept.lock().unwrap().push((id.clone(), result)),
        }
    }

    /// Tests: a replier that keeps what it is given
    #[cfg(test)]
    pub fn kept() -> (Self, Kept) {
        let kept: Kept = Arc::default();
        (Self(Answerer::Kept(kept.clone())), kept)
    }
}

fn interrupt_on(proc: &Proc, thread: &str, turn_id: &str) {
    let id = proc.next_id();
    let _ = proc.send(&json!({ "id": id, "method": "turn/interrupt", "params": turn_interrupt_params(thread, turn_id) }));
}

/// A steer's client id, never used twice in the app's life: request ids start again in every Codex process, and a
/// chat's [`TurnState::shown`] lasts across them, so an id from a request number could match an old process's steer
pub(crate) fn steer_client_id() -> String {
    static STEERS: AtomicU64 = AtomicU64::new(0);
    format!("aw-steer-{}", STEERS.fetch_add(1, SeqCst) + 1)
}

/// Ends one conversation: a private one stops its process; a hub's chat (`shared`) loses its route (its waiting
/// `send` wakes at once) and, if that route is still this opening's (`generation`), Codex is told the app no longer
/// has it open (`thread/unsubscribe`). The process and the other chats go on; the chat is opened (resumed) again when
/// it is used next. Used for a hub's chat only when it is idle (release, close): Codex goes on with a running turn
/// after `thread/unsubscribe`.
fn cut_off(proc: &Proc, shared: bool, thread: &str, generation: u64) {
    if !shared {
        return proc.kill();
    }
    let mut lanes = proc.lanes.lock().unwrap();
    if lanes.get(thread).is_none_or(|l| l.0 != generation) {
        return; // a newer opening of this thread has the route now: it stays subscribed
    }
    lanes.remove(thread); // drops the sender: the lane's receiver sees Disconnected
    // sent while the routes are locked: a new opening of the thread (it takes this lock first) resumes after it
    let id = proc.next_id();
    let _ = proc.send(&json!({ "id": id, "method": "thread/unsubscribe", "params": { "threadId": thread } }));
}

/// Kills the process and reaps it now, so it is not left as a zombie until it is dropped.
fn kill_and_reap(child: &std::sync::Mutex<Child>) {
    if let Ok(mut child) = child.lock() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Cancels a [`Conversation::start_cancellable`] from another thread.
#[derive(Default)]
pub struct StartHandle {
    /// (cancelled, the process being started)
    state: std::sync::Mutex<(bool, Option<Arc<std::sync::Mutex<Child>>>)>,
}

impl StartHandle {
    /// Kills and reaps the process the start is using now, and any it would start later.
    pub fn cancel(&self) {
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        if let Some(child) = state.1.take() {
            kill_and_reap(&child);
        }
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.state.lock().unwrap().0
    }

    /// Starts a process unless the start was cancelled, and registers it. The lock is held from the check to
    /// the registration, so once `cancel` has returned no process of this start runs, now or later.
    pub(crate) fn spawn(&self, start: impl FnOnce() -> Result<Proc, CodexError>) -> Result<Proc, CodexError> {
        let mut state = self.state.lock().unwrap();
        if state.0 {
            return Err(CodexError::Closed);
        }
        let proc = start()?;
        state.1 = Some(proc.child.clone());
        Ok(proc)
    }
}

/// Request id → the caller waiting for that reply
type Replies = Arc<Mutex<HashMap<u64, Sender<Value>>>>;

// ---- requests (shapes from codex-schema/0.169.0) ----

pub(crate) fn initialize_params() -> Value {
    json!({ "clientInfo": { "name": "agent-workspace", "version": env!("CARGO_PKG_VERSION") } })
}

fn config_read_params(cwd: &Path) -> Value {
    json!({ "cwd": cwd })
}

fn thread_start_params(cwd: &Path, ephemeral: bool, notes: &str) -> Value {
    json!({
        "approvalPolicy": "never",
        "sandbox": "read-only",
        "ephemeral": ephemeral, // true: nothing saved in Codex's session history; false: a saved chat (S8)
        "cwd": cwd, // the same private folder the server runs in and the config was checked for
        "developerInstructions": crate::memory::instructions(&text_preamble(), notes),
    })
}

/// What a text-only chat is always told first: Codex has no tools here, so it can only know the time if we tell it
pub fn text_preamble() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("The current time is {} UTC.\n{}", utc(now), crate::memory::suggest::INSTRUCTION)
}

/// Unix seconds → "2026-12-02 10:05" (UTC), days-to-date from Howard Hinnant's `civil_from_days`
fn utc(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}", rem / 3_600, rem % 3_600 / 60)
}

fn turn_start_params(thread_id: &str, text: &str, pick: Option<&crate::codex::models::Pick>) -> Value {
    let mut p = json!({ "threadId": thread_id, "input": [{ "type": "text", "text": text }] });
    // S14: the pick, checked against the latest model list before it got here; no pick: Codex keeps what the thread has
    if let Some(pick) = pick {
        p["model"] = json!(pick.model);
        if let Some(effort) = &pick.effort {
            p["effort"] = json!(effort);
        }
    }
    p
}

fn turn_interrupt_params(thread_id: &str, turn_id: &str) -> Value {
    json!({ "threadId": thread_id, "turnId": turn_id })
}

/// A steer Codex showed: the turn's label, and how many of the turn's agent messages (its `parts`) come before it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Steered {
    pub turn: u64,
    pub after: usize,
}

fn turn_steer_params(thread_id: &str, turn_id: &str, text: &str, client_id: &str) -> Value {
    json!({
        "threadId": thread_id,
        "expectedTurnId": turn_id, // Codex refuses the steer if another turn (or none) is running
        "input": [{ "type": "text", "text": text }],
        "clientUserMessageId": client_id,
    })
}

/// Command-line settings for every app-server we start.
fn safe_args(user_mcp: &[String]) -> Vec<String> {
    let mut args: Vec<String> = ["app-server", "--listen", "stdio://"].map(String::from).to_vec();
    for feature in FEATURES_OFF {
        args.extend(["--disable".into(), feature.into()]);
    }
    for setting in [
        "sandbox_mode=\"read-only\"", "approval_policy=\"never\"", "web_search=\"disabled\"", "notify=[]", "hooks={}",
        "allow_login_shell=false", "history.persistence=\"none\"", "check_for_update_on_startup=false",
    ] {
        args.extend(["-c".into(), setting.into()]);
    }
    for name in user_mcp {
        args.extend(["-c".into(), format!("mcp_servers.{name}.enabled=false")]);
    }
    args
}

/// Checks a `config/read` result: every feature in [`FEATURES_OFF`] is off, and returns the MCP servers
/// that are still on. Anything not shaped as expected stops the call.
/// (`features` and `mcp_servers` are extra keys of `Config` in the 0.169.0 schema; the version check keeps this honest.)
fn check_config(read: &Value) -> Result<Vec<String>, CodexError> {
    let config = read["config"].as_object().ok_or(CodexError::Protocol("config/read without a config object"))?;
    let features = config.get("features").and_then(Value::as_object).ok_or(CodexError::Protocol("config without features"))?;
    if FEATURES_OFF.iter().any(|f| features.get(*f) != Some(&json!(false))) {
        return Err(CodexError::Unsafe("a Codex feature (hooks or a tool) could not be turned off"));
    }
    let servers = match config.get("mcp_servers") {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(Value::Object(servers)) => servers,
        Some(_) => return Err(CodexError::Protocol("mcp_servers is not a table")),
    };
    let mut on = vec![];
    for (name, server) in servers {
        let server = server.as_object().ok_or(CodexError::Protocol("an MCP server entry is not a table"))?;
        if server.get("enabled") != Some(&json!(false)) {
            on.push(name.clone());
        }
    }
    on.sort();
    Ok(on)
}

/// S10: the server requests of a folder process the owner may answer (Security rules 4, 5, 7): a scoped permission
/// request, an apply_patch approval, and an MCP tool-call prompt (form mode only). Every other request, the command
/// approval included, is declined in the reader, also when a turn runs.
fn forwarded(method: &str, params: &Value) -> bool {
    match method {
        "item/permissions/requestApproval" | "item/fileChange/requestApproval" => true,
        "mcpServer/elicitation/request" => params["mode"] == "form" && params["_meta"]["codex_approval_kind"] == "mcp_tool_call",
        _ => false,
    }
}

/// The reply to an approval request: always no. Requests we do not know get a JSON-RPC error.
fn decline(method: &str) -> Result<Value, &'static str> {
    match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => Ok(json!({ "decision": "decline" })),
        "applyPatchApproval" | "execCommandApproval" => {
            Ok(json!({ "decision": { "denied": { "rejection": "agent-workspace does not allow commands or file changes" } } }))
        }
        "mcpServer/elicitation/request" => Ok(json!({ "action": "decline" })),
        // S10: a scoped permission request (folder chats) is answered with nothing granted, for this turn only
        "item/permissions/requestApproval" => Ok(json!({ "permissions": {}, "scope": "turn" })),
        _ => Err("agent-workspace does not allow this request"),
    }
}

/// A short code from Codex, kept only if it is plain letters (an enum value such as `usageLimitExceeded`).
fn code_word(value: &Value) -> Option<String> {
    let word = match value {
        Value::String(s) => s.as_str(),
        Value::Object(map) if map.len() == 1 => map.keys().next()?.as_str(),
        _ => return None,
    };
    (!word.is_empty() && word.len() <= 40 && word.bytes().all(|b| b.is_ascii_alphabetic())).then(|| word.to_owned())
}

/// "agent-workspace/0.169.0 (Mac OS ...)" → "0.169.0"; anything that is not a plain version becomes "unknown"
fn version_in(user_agent: &str) -> String {
    let v = user_agent.split_once('/').map_or("", |(_, rest)| rest.split(' ').next().unwrap_or(""));
    let plain = !v.is_empty() && v.len() <= 20 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    if plain { v.into() } else { "unknown".into() }
}

// ---- a private empty folder for each call ----

/// `$TMPDIR/agent-workspace-codex-<pid>-<n>`, mode 0700, removed when dropped. Codex runs and reads its
/// project config here, so no project's `.codex` folder or hooks apply.
pub(crate) struct WorkDir(pub(crate) PathBuf);

impl WorkDir {
    pub(crate) fn new() -> Result<Self, CodexError> {
        use std::os::unix::fs::DirBuilderExt;
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("agent-workspace-codex-{}-{n}", std::process::id()));
        // create, not create_all: fails if the folder already exists, so nobody else's folder is used
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .map_err(|_| CodexError::Unsafe("could not create a private folder for Codex"))?;
        Ok(Self(path))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---- one app-server process, shared by its threads ----

/// Thread id → (registration number, the sender of that thread's lane)
type Lanes = Arc<Mutex<HashMap<String, (u64, Sender<Value>)>>>;

/// One app-server process. Its reader thread routes every line:
/// - a reply → the caller waiting for that request id
/// - a notification with a `threadId` → that thread's [`Lane`]
/// - an approval or other server request → declined at once
/// - anything else is dropped (account notices, threads nobody here has open)
///
/// When the process ends, every waiting caller and every lane sees its channel close.
pub(crate) struct Proc {
    child: Arc<std::sync::Mutex<Child>>,
    /// An S10 folder process: the chat's folder. Its commands' process groups are killed on Stop, release and quit,
    /// and its approval requests go to the turn that is running (see the reader in [`Proc::spawn_with`])
    folder: Option<PathBuf>,
    /// An S10 folder process: every process it started (`crate::workspace::track_children`); a command's group id
    /// is one of them, so these say which groups are this chat's (see [`Proc::command_groups`])
    groups: Arc<Mutex<std::collections::HashSet<libc::pid_t>>>,
    /// An S10 folder process: held while Codex is paused; true once it is closing (paused for good)
    pause: Mutex<bool>,
    /// Signals sent to Codex itself (tests)
    #[cfg(test)]
    signals: AtomicU64,
    /// Lines for the writer thread; taking it out closes Codex's stdin (no other copy exists)
    writer: Arc<Mutex<Option<Sender<String>>>>,
    ids: AtomicU64,
    replies: Replies,
    lanes: Lanes,
    /// Set by the reader thread when the process's output ends, before it clears `replies` and `lanes`
    dead: Arc<std::sync::atomic::AtomicBool>,
}

impl Proc {
    fn spawn(program: &str, cwd: &Path, user_mcp: &[String]) -> Result<Self, CodexError> {
        Self::spawn_with(program, cwd, safe_args(user_mcp), None)
    }

    /// Starts `program` with `args` in `cwd`. macOS resolves the app's Codex and uses a restricted environment.
    /// A folder process keeps the S10 environment, plus package metadata for a native npm launch.
    pub(crate) fn spawn_with(program: &str, cwd: &Path, args: Vec<String>, folder: Option<(&Path, &[(String, String)])>) -> Result<Self, CodexError> {
        let mut command = Command::new(program);
        if let Some((_, vars)) = folder {
            command.env_clear().envs(vars.iter().map(|(k, v)| (k, v)));
        }
        #[cfg(target_os = "macos")]
        if program == "codex" {
            command = crate::codex::launch::local().ok_or(CodexError::NotInstalled)?.command(folder.map(|(_, vars)| vars));
        }
        let mut child = command
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()) // its log can hold account details; never read
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => CodexError::NotInstalled,
                _ => CodexError::Protocol("could not start the app-server"),
            })?;
        // Reading and writing happen on their own threads, so a Codex that stops reading or writing
        // can never block a caller past its deadline; killing the process ends both threads.
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let (tx, to_write) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in to_write {
                if stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        let writer = Arc::new(Mutex::new(Some(tx)));
        let (replies, lanes): (Replies, Lanes) = (Arc::default(), Arc::default());
        let dead = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stdout = child.stdout.take().expect("stdout is piped");
        let (routes, to_lanes, out, gone) = (replies.clone(), lanes.clone(), writer.clone(), dead.clone());
        let forwards = folder.is_some();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
                match (value.get("id"), value.get("method").and_then(Value::as_str)) {
                    // S10: a request the owner may answer goes to its thread's running turn (which answers it)
                    (Some(_), Some(method)) if forwards && forwarded(method, &value["params"]) && {
                        let lane = value["params"]["threadId"].as_str().and_then(|t| to_lanes.lock().unwrap().get(t).map(|l| l.1.clone()));
                        lane.is_some_and(|lane| lane.send(value.clone()).is_ok())
                    } => {}
                    (Some(id), Some(method)) => {
                        let reply = match decline(method) {
                            Ok(result) => json!({ "id": id, "result": result }),
                            Err(why) => json!({ "id": id, "error": { "code": -32000, "message": why } }),
                        };
                        if let Some(w) = out.lock().unwrap().as_ref() {
                            let _ = w.send(format!("{reply}\n"));
                        }
                    }
                    (_, None) => {
                        let waiting = value.get("id").and_then(Value::as_u64).and_then(|id| routes.lock().unwrap().remove(&id));
                        if let Some(waiting) = waiting {
                            let _ = waiting.send(value);
                        }
                    }
                    (None, Some(_)) => {
                        let thread = value["params"]["threadId"].as_str().or_else(|| value["params"]["thread"]["id"].as_str());
                        if let Some(lane) = thread.and_then(|t| to_lanes.lock().unwrap().get(t).map(|l| l.1.clone())) {
                            let _ = lane.send(value);
                        }
                    }
                }
            }
            gone.store(true, SeqCst);
            routes.lock().unwrap().clear(); // the process is gone: waiting callers see the channel close
            to_lanes.lock().unwrap().clear();
        });
        let groups: Arc<Mutex<std::collections::HashSet<libc::pid_t>>> = Arc::default();
        if folder.is_some() {
            // every process it starts, from the moment it starts: a group whose leader exits first is still known
            let (seen, gone, pid) = (groups.clone(), dead.clone(), child.id());
            std::thread::spawn(move || crate::workspace::track_children(pid, &seen, &gone));
        }
        let child = Arc::new(std::sync::Mutex::new(child));
        Ok(Self { child, folder: folder.map(|(f, _)| f.to_owned()), groups, pause: Mutex::new(false), #[cfg(test)] signals: AtomicU64::new(0), writer, ids: AtomicU64::new(0), replies, lanes, dead })
    }

    /// The process id (for an S10 folder process: the parent of its commands)
    pub(crate) fn pid(&self) -> u32 {
        self.child.lock().map(|c| c.id()).unwrap_or(0)
    }

    /// A folder process: the process groups of its commands that are still there, and only its own (none for any
    /// other process):
    /// - its children now that lead their own group in the sandbox (`crate::workspace::command_groups`)
    /// - the group of every process it started (the tracker saw each one) that still has members, all of them
    ///   sandboxed: the leader may have exited first, leaving a background job in the group. Another chat's
    ///   commands, also in the same folder, are never in it.
    pub(crate) fn command_groups(&self) -> Vec<libc::pid_t> {
        if self.folder.is_none() {
            return vec![];
        }
        let mut groups: std::collections::HashSet<libc::pid_t> = std::collections::HashSet::new();
        if self.alive() {
            groups.extend(crate::workspace::command_groups(self.pid()));
        }
        let mut seen = self.groups.lock().unwrap();
        seen.extend(groups.iter().copied());
        groups.extend(seen.iter().copied().filter(|&g| crate::workspace::sandboxed_group(g)));
        groups.into_iter().collect()
    }

    /// Stops the process now and reaps it. A folder process is paused first (it cannot start another command), then
    /// its commands are ended, then it is killed.
    pub(crate) fn kill(&self) {
        if self.folder.is_some() {
            let mut closing = self.pause.lock().unwrap(); // waits for a Stop's short pause; none resumes it after this
            *closing = true;
            self.signal(libc::SIGSTOP);
            crate::workspace::end_groups(&self.command_groups());
        }
        kill_and_reap(&self.child);
    }

    /// A per-turn Stop of a folder process: Codex is paused while its command groups are listed and sent SIGTERM (so
    /// it cannot start a command in between), then resumed unless it is closing. Returns the groups signalled; the
    /// caller gives them 1 s and then SIGKILL ([`crate::workspace::finish_groups`]).
    fn pause_and_term(&self) -> Vec<libc::pid_t> {
        if self.folder.is_none() {
            return vec![]; // a text-only process (a hub other chats share) runs no commands: never paused
        }
        let closing = self.pause.lock().unwrap();
        if *closing {
            return vec![]; // `kill` ends everything
        }
        self.signal(libc::SIGSTOP);
        let groups = self.command_groups();
        crate::workspace::term_groups(&groups);
        self.signal(libc::SIGCONT);
        groups
    }

    /// A signal to Codex itself while it runs
    fn signal(&self, signal: libc::c_int) {
        #[cfg(test)]
        self.signals.fetch_add(1, SeqCst);
        let Ok(mut child) = self.child.lock() else { return }; // held: the child is not reaped (its pid not reused) meanwhile
        let pid = libc::pid_t::try_from(child.id()).unwrap_or(0);
        // never pid 0 or below: that would signal the app's own process group (Security #75)
        if pid > 0 && !self.dead.load(SeqCst) && matches!(child.try_wait(), Ok(None)) {
            // SAFETY: a signal to our own child, not yet reaped; no memory is touched.
            unsafe { libc::kill(pid, signal) };
        }
    }

    /// Answers the server request `id` (S10 approvals)
    pub(crate) fn reply(&self, id: &Value, result: Value) {
        let _ = self.send(&json!({ "id": id, "result": result }));
    }

    /// Starts an app-server in `cwd` and checks it: version, sign-in, and the effective config. If the user's Codex
    /// config would start MCP servers, it starts again with each one turned off (an empty `mcp_servers` override does
    /// not remove them; MCP servers only start with a turn, so none ran).
    fn open(program: &str, cwd: &Path, deadline: Instant, handle: &StartHandle) -> Result<Self, CodexError> {
        let proc = handle.spawn(|| Self::spawn(program, cwd, &[]))?;
        proc.handshake(deadline)?;
        let user_mcp = proc.read_config(cwd, deadline)?;
        if user_mcp.is_empty() {
            return Ok(proc);
        }
        // a name we cannot write as a plain `-c` key would make Codex reject the flag: stop with a clear error instead
        if !user_mcp.iter().all(|n| n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')) {
            return Err(CodexError::Unsafe("an MCP server name in the Codex config cannot be turned off from the command line"));
        }
        drop(proc); // stopped before the next one starts
        let proc = handle.spawn(|| Self::spawn(program, cwd, &user_mcp))?;
        proc.handshake(deadline)?;
        if !proc.read_config(cwd, deadline)?.is_empty() {
            return Err(CodexError::Unsafe("an MCP server from the Codex config could not be turned off"));
        }
        Ok(proc)
    }

    pub(crate) fn alive(&self) -> bool {
        !self.dead.load(SeqCst) && matches!(self.child.lock().map(|mut c| c.try_wait()), Ok(Ok(None)))
    }

    fn next_id(&self) -> u64 {
        self.ids.fetch_add(1, SeqCst) + 1
    }

    fn send(&self, msg: &Value) -> Result<(), CodexError> {
        let writer = self.writer.lock().unwrap();
        let writer = writer.as_ref().ok_or(CodexError::ProcessDied)?;
        writer.send(format!("{msg}\n")).map_err(|_| CodexError::ProcessDied)
    }

    /// The channel the reply to request `id` will come on; `None` when the process has already gone
    fn register(&self, id: u64) -> Option<Receiver<Value>> {
        let (tx, rx) = mpsc::channel();
        self.replies.lock().unwrap().insert(id, tx);
        // after the insert: if the reader ended before it, `dead` is already set; if after, it cleared our entry
        if self.dead.load(SeqCst) {
            self.unregister(id);
            return None;
        }
        Some(rx)
    }

    fn unregister(&self, id: u64) {
        self.replies.lock().unwrap().remove(&id);
    }

    pub(crate) fn request(&self, method: &'static str, params: Value, deadline: Instant) -> Result<Value, CodexError> {
        let id = self.next_id();
        let reply = self.register(id).ok_or(CodexError::ProcessDied)?;
        if let Err(e) = self.send(&json!({ "id": id, "method": method, "params": params })) {
            self.unregister(id);
            return Err(e);
        }
        let wait = deadline.checked_duration_since(Instant::now()).unwrap_or_default();
        let msg = match reply.recv_timeout(wait) {
            Ok(msg) => msg,
            Err(RecvTimeoutError::Timeout) => {
                self.unregister(id);
                return Err(CodexError::Timeout);
            }
            Err(RecvTimeoutError::Disconnected) => return Err(CodexError::ProcessDied),
        };
        if let Some(err) = msg.get("error") {
            return Err(CodexError::Rpc { method, code: err["code"].as_i64().unwrap_or(0) });
        }
        msg.get("result").cloned().ok_or(CodexError::Protocol("response without a result"))
    }

    /// [`Proc::request`] whose deadline can move while it waits (a turn's: [`Turns::until`] gives it, or `None`
    /// once it has passed)
    fn request_until(&self, method: &'static str, params: Value, until: &dyn Fn() -> Option<Instant>) -> Result<Value, CodexError> {
        let id = self.next_id();
        let reply = self.register(id).ok_or(CodexError::ProcessDied)?;
        if let Err(e) = self.send(&json!({ "id": id, "method": method, "params": params })) {
            self.unregister(id);
            return Err(e);
        }
        let msg = loop {
            let Some(deadline) = until() else {
                self.unregister(id);
                return Err(CodexError::Timeout);
            };
            match reply.recv_timeout(deadline.saturating_duration_since(Instant::now()).min(TICK)) {
                Ok(msg) => break msg,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(CodexError::ProcessDied),
            }
        };
        if let Some(err) = msg.get("error") {
            return Err(CodexError::Rpc { method, code: err["code"].as_i64().unwrap_or(0) });
        }
        msg.get("result").cloned().ok_or(CodexError::Protocol("response without a result"))
    }

    /// initialize + version check + initialized + sign-in check
    pub(crate) fn handshake(&self, deadline: Instant) -> Result<(), CodexError> {
        self.handshake_with(initialize_params(), deadline, true)
    }

    /// [`Proc::handshake`] with other `initialize` params (an S10 folder process opts into the experimental API: its
    /// thread replies report the active permission profile only then)
    /// `account`: also check that Codex is signed in (`account/read`: about 1.4 s on the real Codex 0.169.0)
    pub(crate) fn handshake_with(&self, params: Value, deadline: Instant, account: bool) -> Result<(), CodexError> {
        let init = self.request("initialize", params, deadline)?;
        let agent = init["userAgent"].as_str().ok_or(CodexError::Protocol("initialize without userAgent"))?;
        let found = version_in(agent);
        if found != CODEX_VERSION {
            return Err(CodexError::WrongVersion { found });
        }
        self.send(&json!({ "method": "initialized" }))?;
        if !account {
            return Ok(());
        }
        let account = self.request("account/read", json!({}), deadline)?;
        if account["account"].is_null() && account["requiresOpenaiAuth"] != json!(false) {
            return Err(CodexError::NotSignedIn);
        }
        Ok(())
    }

    /// The effective config as seen from `cwd`, checked; returns the MCP servers that are still on.
    fn read_config(&self, cwd: &Path, deadline: Instant) -> Result<Vec<String>, CodexError> {
        let read = self.request("config/read", config_read_params(cwd), deadline)?;
        check_config(&read)
    }

    /// Routes `thread_id`'s notifications to a new lane (replacing an older lane of the same thread)
    pub(crate) fn lane(&self, thread_id: &str) -> Result<Lane, CodexError> {
        static GEN: AtomicU64 = AtomicU64::new(0);
        let generation = GEN.fetch_add(1, SeqCst);
        let (tx, lines) = mpsc::channel();
        self.lanes.lock().unwrap().insert(thread_id.to_owned(), (generation, tx));
        if self.dead.load(SeqCst) {
            self.lanes.lock().unwrap().remove(thread_id);
            return Err(CodexError::ProcessDied);
        }
        Ok(Lane { lines, thread: thread_id.to_owned(), generation, lanes: self.lanes.clone() })
    }
}

impl Drop for Proc {
    /// Always stop the process: close stdin (the app-server exits on EOF), give it a moment, then kill it. A folder
    /// process is killed at once, after its commands (they would be left running: S10 probe 6).
    fn drop(&mut self) {
        if self.folder.is_some() {
            return self.kill();
        }
        drop(self.writer.lock().unwrap().take());
        let until = Instant::now() + Duration::from_millis(500);
        while Instant::now() < until {
            if let Ok(Ok(Some(_))) = self.child.lock().map(|mut c| c.try_wait()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        kill_and_reap(&self.child);
    }
}

/// One thread's notifications, in the order Codex sent them
pub(crate) struct Lane {
    lines: Receiver<Value>,
    thread: String,
    generation: u64,
    lanes: Lanes,
}

impl Lane {
    fn next(&mut self, deadline: Instant) -> Result<Value, CodexError> {
        recv(&self.lines, deadline)
    }

    /// Waits for turn `turn_id` to finish, passing its answer pieces on; the answer is the turn's agent messages
    /// in order (one, or more after a steer). `on_shown` gets the client id of each steer Codex shows in the turn.
    /// Events of other turns (a stopped or timed-out one finishing late) are skipped.
    /// `until` gives the deadline each time (it may move), or `None` once it has passed. One call per turn: its
    /// answer is gathered in one place.
    fn answer(
        &mut self,
        turn_id: &str,
        until: &dyn Fn() -> Option<Instant>,
        on_piece: &mut impl FnMut(&Piece),
        on_shown: &mut impl FnMut(&str, usize),
        on_activity: &mut impl FnMut(&Value),
        on_request: &mut impl FnMut(&Value, bool),
    ) -> Result<Vec<String>, CodexError> {
        // Every agent message of the turn, in the order it began: its completed text, or the streamed text when
        // Codex never completes it (0.169.0 does not complete the message a steer cut off, docs/probes/s7-steer-probe.log run A)
        let mut parts: Vec<(String, String)> = vec![];
        fn part<'a>(parts: &'a mut Vec<(String, String)>, item: &str) -> &'a mut String {
            let at = parts.iter().position(|p| p.0 == item).unwrap_or_else(|| {
                parts.push((item.to_owned(), String::new()));
                parts.len() - 1
            });
            &mut parts[at].1
        }
        loop {
            // checked before every message: also when the lane is never empty
            let deadline = until().ok_or(CodexError::Timeout)?;
            let msg = match self.next(deadline.min(Instant::now() + TICK)) {
                Err(CodexError::Timeout) => continue, // look at the deadline again: it may have moved
                other => other?,
            };
            let params = &msg["params"];
            let this_turn = params["turnId"] == turn_id || params["turn"]["id"] == turn_id;
            if msg.get("id").is_some() {
                // S10: a forwarded server request, this turn's only with this turn's id. `turnId` is optional in the
                // MCP prompt's schema, but Codex 0.169.0 sent it with every tool-call prompt (PR 3 probe, 4 of 4,
                // `s10-folder-probe.py mcp_turn`), so one without it is declined (Lead's ruling on #75).
                on_request(&msg, this_turn);
                continue;
            }
            match msg["method"].as_str() {
                _ if !this_turn => {}
                Some("item/agentMessage/delta") => {
                    if let (Some(item), Some(text)) = (params["itemId"].as_str(), params["delta"].as_str()) {
                        part(&mut parts, item).push_str(text);
                        on_piece(&Piece { item: item.into(), text: text.into() });
                    }
                }
                Some("item/completed") if params["item"]["type"] == "agentMessage" => {
                    if let Some(text) = params["item"]["text"].as_str() {
                        *part(&mut parts, params["item"]["id"].as_str().unwrap_or("")) = text.to_owned(); // the full text wins
                    }
                }
                Some("item/started" | "item/completed")
                    if ["commandExecution", "fileChange", "webSearch", "mcpToolCall"].contains(&params["item"]["type"].as_str().unwrap_or("")) =>
                {
                    on_activity(&msg);
                }
                Some("item/commandExecution/outputDelta" | "turn/diff/updated" | "thread/tokenUsage/updated") => on_activity(&msg),
                Some("item/started") if params["item"]["type"] == "userMessage" => {
                    if let Some(client_id) = params["item"]["clientId"].as_str() {
                        on_shown(client_id, parts.iter().filter(|p| !p.1.is_empty()).count());
                    }
                }
                Some("turn/completed") => {
                    let turn = &params["turn"];
                    if turn["status"] == "interrupted" {
                        return Err(CodexError::Stopped);
                    }
                    if turn["status"] == "completed" {
                        let parts: Vec<String> = parts.into_iter().filter(|p| !p.1.is_empty()).map(|p| p.1).collect();
                        return if parts.is_empty() { Err(CodexError::Protocol("the turn finished without an answer")) } else { Ok(parts) };
                    }
                    let reason = code_word(&turn["error"]["codexErrorInfo"]).or_else(|| code_word(&turn["status"]));
                    return Err(CodexError::TurnFailed { reason: reason.unwrap_or_else(|| "unknown".into()) });
                }
                _ => {}
            }
        }
    }

    /// After an interrupt: true when Codex confirms turn `turn_id` ended before `deadline`. `decline` answers any
    /// request that still comes.
    fn ended(&mut self, turn_id: &str, deadline: Instant, decline: &mut impl FnMut(&Value, bool)) -> bool {
        matches!(
            self.answer(turn_id, &|| (Instant::now() < deadline).then_some(deadline), &mut |_| {}, &mut |_, _| {}, &mut |_| {}, decline),
            Ok(_) | Err(CodexError::Stopped | CodexError::TurnFailed { .. } | CodexError::Protocol(_))
        )
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        let mut lanes = self.lanes.lock().unwrap();
        if lanes.get(&self.thread).is_some_and(|l| l.0 == self.generation) {
            lanes.remove(&self.thread); // only our own registration, not a newer lane of the same thread
        }
    }
}

/// One message from a lane, or `Timeout` once the deadline has passed, even when more messages
/// are waiting (`recv_timeout(0)` would still hand them out, so a Codex that never stops talking could run forever).
fn recv(lines: &Receiver<Value>, deadline: Instant) -> Result<Value, CodexError> {
    let wait = deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
    lines.recv_timeout(wait).map_err(|e| match e {
        RecvTimeoutError::Timeout => CodexError::Timeout,
        RecvTimeoutError::Disconnected => CodexError::ProcessDied,
    })
}

// ---- S8: one app-server for all of the app's saved chats ----

/// One saved chat in the list
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ChatInfo {
    pub chat: String,
    /// The saved name, or the first nonblank line of Codex's `preview`.
    pub title: String,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
}

/// One saved turn of a chat that was opened again
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct HistoryTurn {
    /// Codex's turn status: `completed`, `interrupted`, `failed`, `inProgress`
    pub status: String,
    pub items: Vec<HistoryItem>,
}

/// Pages of MCP servers read at most (100 a page by default: far more than anyone sets up)
const MCP_PAGES: usize = 10;
/// The most `model/list` pages one list reads
const MODEL_PAGES: usize = 5;

/// One MCP server of a chat, as the screen shows it (S10 PR 4)
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct McpServer {
    pub name: String,
    /// connected | signIn | starting | failed
    pub status: &'static str,
}

impl McpServer {
    /// Codex's status in 4 words. Turned off servers aren't in the chat (None); a status this app doesn't know is failed.
    fn read(s: &Value) -> Option<Self> {
        let name = crate::workspace::plain(s["name"].as_str()?).chars().take(200).collect::<String>(); // as all Codex text (Security #80)
        if name.is_empty() {
            return None;
        }
        let status = match (s["runtimeStatus"].as_str(), s["authStatus"].as_str()) {
            (Some("disabled"), _) => return None,
            (Some("connected"), _) => "connected", // working, even if it could also sign in
            (Some("authenticationRequired"), _) | (_, Some("notLoggedIn")) => "signIn",
            (Some("starting" | "notStarted") | None, _) => "starting",
            _ => "failed",
        };
        Some(Self { name, status })
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct HistoryItem {
    /// `user` (the turn's question), `steer` (a later message in the same turn), `answer`, or `step` (S10: a
    /// folder chat's command, file change, web search or MCP call, in `step`)
    pub kind: &'static str,
    pub text: String,
    /// S10: the step as the screen gets it live (`chat://activity`, phase `completed`; Tester #76 item 7)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<crate::workspace::Activity>,
}

/// S10: the most bytes of step detail a chat's history sends; older steps beyond it keep their line, not their
/// output or diffs (`outputCut`, empty diffs). Each text is cut to its last 64 KiB already.
pub const HISTORY_STEP_BYTES: usize = 2 * 1024 * 1024;

/// The most turns `open` loads for one chat (the latest ones)
pub const HISTORY_TURNS: usize = 200;
const LIST_PAGE: u32 = 100;

/// The app's chats folder: created (0700) if it is missing. It must be a real folder (not a link) right inside the
/// app data folder (Tauri's own folder for this app, the part that is trusted), this user's, private and **empty**.
/// Returns its real path, which every thread uses as its `cwd`. Codex runs there, so no project's `.codex` folder,
/// hooks or files apply. Checked before any Codex process starts.
pub fn app_folder(path: &Path) -> Result<PathBuf, CodexError> {
    app_folder_of(path, user_id())
}

unsafe extern "C" {
    /// POSIX `getuid`: cannot fail and touches no memory
    safe fn getuid() -> u32;
}

/// This process's user
pub fn user_id() -> u32 {
    getuid()
}

/// [`app_folder`] for the user `uid` (tests pass another user)
fn app_folder_of(path: &Path, uid: u32) -> Result<PathBuf, CodexError> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let unsafe_at = |p: &Path| CodexError::UnsafeFolder(p.to_string_lossy().into_owned());
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return Err(unsafe_at(path)) };
    // the app data folder: made if missing; its real path is where the chats folder must be
    std::fs::create_dir_all(parent).map_err(|_| unsafe_at(path))?;
    let parent = std::fs::canonicalize(parent).map_err(|_| unsafe_at(path))?;
    let folder = parent.join(name);
    match std::fs::DirBuilder::new().mode(0o700).create(&folder) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(unsafe_at(&folder)),
        _ => {}
    }
    // the folder itself, never what a link points at
    let meta = std::fs::symlink_metadata(&folder).map_err(|_| unsafe_at(&folder))?;
    let kind = meta.file_type();
    let private = kind.is_dir() && !kind.is_symlink() && meta.permissions().mode() & 0o777 == 0o700 && meta.uid() == uid;
    let empty = private && std::fs::read_dir(&folder).map(|mut d| d.next().is_none()).unwrap_or(false);
    if !empty {
        return Err(unsafe_at(&folder));
    }
    Ok(folder)
}

/// A Codex thread id: a UUID in lower case (Codex 0.169.0 makes UUIDv7 ids)
pub fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_digit() || (b'a'..=b'f').contains(&b) })
}

/// One app-server for the app's saved chats, all in one private folder. Many chats can answer at once.
pub struct Hub {
    proc: Arc<Proc>,
    folder: PathBuf,
    /// Threads this hub started (they are the app's even before their first message is saved)
    made: Mutex<std::collections::HashSet<String>>,
}

impl Hub {
    /// Starts Codex in `folder` (already checked by [`app_folder`]) with the safe settings.
    pub fn open(program: &str, folder: &Path, timeout: Duration, handle: &StartHandle) -> Result<Self, CodexError> {
        let deadline = Instant::now() + timeout;
        let proc = Proc::open(program, folder, deadline, handle).map_err(|e| if handle.cancelled() { CodexError::Closed } else { e })?;
        Ok(Self { proc: Arc::new(proc), folder: folder.to_owned(), made: Mutex::default() })
    }

    /// False once the process has gone
    pub fn alive(&self) -> bool {
        self.proc.alive()
    }

    /// Stops the process now: every chat of this hub ends
    pub fn close(&self) {
        self.proc.kill();
    }

    /// A new saved chat (`ephemeral: false`). Codex writes nothing until its first message.
    pub fn new_chat(&self, timeout: Duration) -> Result<Conversation, CodexError> {
        self.new_chat_in(Arc::default(), timeout, "")
    }

    /// [`Hub::new_chat`] for a chat that has its [`Turns`] already (a new thread that stands in for it), told the
    /// owner's saved `notes` (S11)
    pub fn new_chat_in(&self, turns: Arc<Turns>, timeout: Duration, notes: &str) -> Result<Conversation, CodexError> {
        let chat = Conversation::new_thread(&self.proc, &self.folder, false, Instant::now() + timeout, turns, notes)?;
        self.made.lock().unwrap().insert(chat.thread_id.clone());
        Ok(chat)
    }

    /// S14: the models Codex lists, in its order (hidden ones left out; `crate::codex::models` checks every word)
    pub fn models(&self, timeout: Duration) -> Result<Vec<crate::codex::models::ModelInfo>, CodexError> {
        let deadline = Instant::now() + timeout;
        let mut models = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MODEL_PAGES {
            let mut params = json!({ "limit": 100 });
            if let Some(cursor) = &cursor {
                params["cursor"] = json!(cursor);
            }
            let page = self.proc.request("model/list", params, deadline)?;
            crate::codex::models::read_page(&page, &mut models);
            cursor = page["nextCursor"].as_str().filter(|c| !c.is_empty()).map(str::to_owned);
            // at the most models the app keeps, later pages are not asked: a page it would drop can't fail the list
            if cursor.is_none() || models.len() >= crate::codex::models::MAX_MODELS {
                break;
            }
        }
        Ok(models)
    }

    /// One page of the app's chats, newest first: only threads whose `cwd` is the app folder
    pub fn list(&self, cursor: Option<&str>, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        self.list_in(&self.folder, cursor, timeout)
    }

    pub(crate) fn archived(&self, cursor: Option<&str>, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        self.list_filtered(&self.folder, cursor, true, timeout)
    }

    /// One page of the saved threads whose `cwd` is `folder`, newest first (S10: confirms the app's folder chats;
    /// read only, nothing is resumed)
    pub fn list_in(&self, folder: &Path, cursor: Option<&str>, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        self.list_filtered(folder, cursor, false, timeout)
    }

    pub(crate) fn list_filtered(&self, folder: &Path, cursor: Option<&str>, archived: bool, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        let mut params = thread_list_params(folder, cursor, LIST_PAGE);
        if archived {
            params["archived"] = json!(true);
        }
        let page = self.proc.request("thread/list", params, Instant::now() + timeout)?;
        let data = page["data"].as_array().ok_or(CodexError::Protocol("thread/list without data"))?;
        let chats = data
            .iter()
            .filter(|t| t["cwd"].as_str().map(Path::new) == Some(folder)) // never trust the filter alone
            .filter_map(|t| {
                let id = t["id"].as_str().filter(|id| valid_id(id))?;
                let title = ["name", "preview"].into_iter().filter_map(|field| t[field].as_str())
                    .flat_map(str::lines).map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_owned();
                Some(ChatInfo { chat: id.into(), title, created_at: t["createdAt"].as_i64().unwrap_or(0), updated_at: t["updatedAt"].as_i64().unwrap_or(0) })
            })
            .collect();
        Ok((chats, page["nextCursor"].as_str().map(str::to_owned)))
    }

    pub(crate) fn request(&self, method: &'static str, params: Value) -> Result<Value, CodexError> {
        self.proc.request(method, params, Instant::now() + Duration::from_secs(10))
    }

    pub(crate) fn forget(&self, id: &str) {
        self.made.lock().unwrap().remove(id);
    }

    /// True when `id` is one of the app's chats: one this hub made, or one in `thread/list` with the app folder as
    /// its `cwd`. Pages through the whole list (never "not ours" from page 1); an error is an error, never `false`.
    pub fn owns(&self, id: &str, deadline: Instant) -> Result<bool, CodexError> {
        if self.made.lock().unwrap().contains(id) {
            return Ok(true);
        }
        self.lists(&self.folder, id, false, deadline)
    }

    pub(crate) fn lists(&self, folder: &Path, id: &str, archived: bool, deadline: Instant) -> Result<bool, CodexError> {
        let mut cursor: Option<String> = None;
        loop {
            let left = deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
            let (chats, next) = self.list_filtered(folder, cursor.as_deref(), archived, left)?;
            if chats.iter().any(|c| c.chat == id) {
                return Ok(true);
            }
            match next {
                Some(next) if Some(&next) != cursor.as_ref() => cursor = Some(next),
                _ => return Ok(false),
            }
        }
    }

    /// Opens one of the app's saved chats again: checks the id, checks it is the app's (before anything else is
    /// asked about it: resuming would move a foreign thread into the app folder), resumes it with the safe settings,
    /// checks the effective settings, and loads its latest turns.
    pub fn open_chat(&self, id: &str, timeout: Duration) -> Result<(Conversation, Vec<HistoryTurn>), CodexError> {
        let turns = Arc::new(Turns::default());
        turns.mark_saved();
        self.open_chat_in(id, turns, timeout)
    }

    /// [`Hub::open_chat`] for a chat that has its [`Turns`] already
    pub fn open_chat_in(&self, id: &str, turns: Arc<Turns>, timeout: Duration) -> Result<(Conversation, Vec<HistoryTurn>), CodexError> {
        let deadline = Instant::now() + timeout;
        if !valid_id(id) {
            return Err(CodexError::BadId);
        }
        if !self.owns(id, deadline)? {
            return Err(CodexError::NotOurs);
        }
        let lane = self.proc.lane(id)?; // before resume: its events come here
        let resumed = match self.proc.request("thread/resume", thread_resume_params(id, &self.folder), deadline) {
            Err(CodexError::Rpc { code: -32600, .. }) => return Err(CodexError::Missing),
            other => other?,
        };
        if let Err(e) = check_effective(&resumed, &self.folder) {
            cut_off(&self.proc, true, id, lane.generation); // this opening's route only
            return Err(e);
        }
        let history = match self.history(id, deadline) {
            Ok(history) => history,
            Err(e) => {
                cut_off(&self.proc, true, id, lane.generation); // resumed but not opened: Codex is told at once
                return Err(e);
            }
        };
        Ok((Conversation::on(&self.proc, id.to_owned(), lane, true, turns), history))
    }

    /// The chat's latest turns (at most [`HISTORY_TURNS`]), oldest first
    fn history(&self, id: &str, deadline: Instant) -> Result<Vec<HistoryTurn>, CodexError> {
        history_of(&self.proc, id, deadline)
    }
}

/// The latest turns (at most [`HISTORY_TURNS`]) of thread `id` on `proc`, oldest first
pub(crate) fn history_of(proc: &Proc, id: &str, deadline: Instant) -> Result<Vec<HistoryTurn>, CodexError> {
    let mut turns = vec![];
    let mut cursor: Option<String> = None;
    while turns.len() < HISTORY_TURNS {
        let page = proc.request("thread/turns/list", turns_list_params(id, cursor.as_deref()), deadline)?;
        let data = page["data"].as_array().ok_or(CodexError::Protocol("thread/turns/list without data"))?;
        turns.extend(data.iter().map(history_turn));
        match page["nextCursor"].as_str() {
            Some(next) if Some(next) != cursor.as_deref() && !data.is_empty() => cursor = Some(next.to_owned()),
            _ => break,
        }
    }
    turns.truncate(HISTORY_TURNS);
    trim_steps(&mut turns, HISTORY_STEP_BYTES); // newest first: the latest steps keep their output
    turns.reverse(); // pages come newest first
    Ok(turns)
}

/// Steps' output and diffs, newest first, until `budget` bytes; older ones lose them (their lines stay)
fn trim_steps(turns: &mut [HistoryTurn], budget: usize) {
    let mut used = 0usize;
    // once a step doesn't fit, every older one is cut too: the newest kept, never an older smaller one (Tester #80)
    let mut full = false;
    for item in turns.iter_mut().flat_map(|t| t.items.iter_mut().rev()) {
        let Some(step) = item.step.as_mut() else { continue };
        let d = &mut step.detail;
        let size = d["output"].as_str().map_or(0, str::len)
            + d["changes"].as_array().into_iter().flatten().map(|c| c["diff"].as_str().map_or(0, str::len)).sum::<usize>();
        if !full && used + size <= budget {
            used += size;
            continue;
        }
        full = true;
        if size == 0 {
            continue; // nothing to cut: an empty output stays "No output"
        }
        if d["output"].is_string() {
            d["output"] = json!("");
            d["outputCut"] = json!(true);
        }
        if let Some(changes) = d["changes"].as_array_mut().filter(|c| !c.is_empty()) {
            changes.iter_mut().for_each(|c| c["diff"] = json!(""));
            d["diffsCut"] = json!(true);
        }
    }
}

pub(crate) fn history_turn(turn: &Value) -> HistoryTurn {
    let mut items = vec![];
    for item in turn["items"].as_array().into_iter().flatten() {
        let (kind, text) = match item["type"].as_str() {
            Some("userMessage") => {
                let text: Vec<&str> = item["content"].as_array().into_iter().flatten().filter_map(|c| (c["type"] == "text").then(|| c["text"].as_str()).flatten()).collect();
                (if items.iter().any(|i: &HistoryItem| i.kind == "user") { "steer" } else { "user" }, text.join("\n"))
            }
            // S11: a saved answer is shown without its suggestion block, and its suggestions are not offered again
            Some("agentMessage") => ("answer", crate::memory::suggest::split(item["text"].as_str().unwrap_or("")).0),
            // S10: the same reader as the live events, as if the item had just completed (plain text, cut)
            Some("commandExecution" | "fileChange" | "webSearch" | "mcpToolCall") => {
                if let Some(step) = crate::workspace::Activity::read(&json!({ "method": "item/completed", "params": { "item": item } })) {
                    items.push(HistoryItem { kind: "step", text: String::new(), step: Some(step) });
                }
                continue;
            }
            _ => continue,
        };
        if !text.is_empty() {
            items.push(HistoryItem { kind, text, step: None });
        }
    }
    HistoryTurn { status: turn["status"].as_str().unwrap_or("unknown").to_owned(), items }
}

/// The settings Codex says a thread runs with (`thread/start` and `thread/resume` replies) must be ours.
fn check_effective(reply: &Value, cwd: &Path) -> Result<(), CodexError> {
    let sandbox = &reply["sandbox"];
    let read_only = sandbox["type"] == "readOnly" && sandbox["networkAccess"] != json!(true);
    let here = reply["cwd"].as_str().and_then(|c| std::fs::canonicalize(c).ok());
    let same = here.is_some() && here == std::fs::canonicalize(cwd).ok();
    if reply["approvalPolicy"] != "never" || !read_only || !same {
        return Err(CodexError::Unsafe("Codex did not take the safe settings for this chat"));
    }
    Ok(())
}

fn thread_list_params(folder: &Path, cursor: Option<&str>, limit: u32) -> Value {
    let mut p = json!({ "cwd": folder, "limit": limit, "sortKey": "created_at", "sortDirection": "desc" });
    if let Some(cursor) = cursor {
        p["cursor"] = json!(cursor);
    }
    p
}

fn thread_resume_params(id: &str, folder: &Path) -> Value {
    // no `config`: nothing may change the safe settings; `excludeTurns`: the history comes from thread/turns/list
    json!({ "threadId": id, "cwd": folder, "sandbox": "read-only", "approvalPolicy": "never", "excludeTurns": true })
}

/// `toolsAndAuthOnly`: 31 ms on the real Codex, where `full` (resources too) took 2.5 s
fn mcp_list_params(thread: &str, cursor: Option<&str>) -> Value {
    let mut p = json!({ "threadId": thread, "detail": "toolsAndAuthOnly" });
    if let Some(cursor) = cursor {
        p["cursor"] = json!(cursor);
    }
    p
}

fn turns_list_params(id: &str, cursor: Option<&str>) -> Value {
    let mut p = json!({ "threadId": id, "itemsView": "full", "sortDirection": "desc", "limit": 50 });
    if let Some(cursor) = cursor {
        p["cursor"] = json!(cursor);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Fake;

    const SHORT: Duration = crate::testkit::SHORT;

    fn usage(last: Value, window: Value) -> Value {
        json!({ "method": "thread/tokenUsage/updated", "params": { "threadId": "t", "turnId": "u", "tokenUsage": {
            "last": last, "total": { "totalTokens": 999_999 }, "modelContextWindow": window } } })
    }

    #[test]
    fn context_use_is_the_last_call_over_the_window_and_never_guesses() {
        // `last.totalTokens`, not the running `total` (probe: 12,968 then 12,987, while total went 12,968 → 25,955)
        let read = ContextUse::read(&usage(json!({ "totalTokens": 12_987 }), json!(475_000)));
        assert_eq!(read, Some(ContextUse { used: 12_987, window: Some(475_000) }));
        // no window, a zero, a negative or a fraction: the number of tokens stays, the window is absent (the screen hides it)
        for window in [json!(null), json!(0), json!(-5), json!(1.5), json!("475000")] {
            assert_eq!(ContextUse::read(&usage(json!({ "totalTokens": 7 }), window)), Some(ContextUse { used: 7, window: None }));
        }
        let mut no_window_key = usage(json!({ "totalTokens": 7 }), json!(1));
        no_window_key["params"]["tokenUsage"].as_object_mut().unwrap().remove("modelContextWindow");
        assert_eq!(ContextUse::read(&no_window_key), Some(ContextUse { used: 7, window: None }));
        // `last.totalTokens` is not a count: nothing
        for last in [json!({}), json!({ "totalTokens": -1 }), json!({ "totalTokens": "12" }), json!({ "totalTokens": null }), json!(null)] {
            assert_eq!(ContextUse::read(&usage(last, json!(475_000))), None);
        }
        assert_eq!(ContextUse::read(&json!({ "method": "thread/tokenUsage/updated" })), None);
    }

    #[test]
    fn answers_and_declines_every_approval() {
        let fake = Fake::new("ok");
        // the command approval was declined and the unknown request got an error, not an answer
        assert_eq!(fake.ask(SHORT).unwrap(), "It is 12:00. command=decline other=error");
        fake.assert_none_running();
    }

    /// Lead #75: a per-turn Stop pauses (and resumes) only a folder process, never a text-only hub other chats share
    #[test]
    fn only_a_folder_process_is_paused_on_stop() {
        let dir = std::env::temp_dir();
        let hub = Proc::spawn_with("/bin/cat", &dir, vec![], None).unwrap();
        assert!(hub.pause_and_term().is_empty());
        assert_eq!(hub.signals.load(SeqCst), 0, "a text-only process is never paused");
        let folder = Proc::spawn_with("/bin/cat", &dir, vec![], Some((&dir, &[]))).unwrap();
        folder.pause_and_term();
        assert_eq!(folder.signals.load(SeqCst), 2, "paused and resumed");
        assert!(folder.alive() && hub.alive());
    }

    /// Security 2b: experimental API fields are asked for only by the folder process (`workspace`), never here
    #[test]
    fn text_only_chats_do_not_ask_for_the_experimental_api() {
        assert_eq!(initialize_params().get("capabilities"), None);
    }

    #[test]
    fn not_installed() {
        assert_eq!(ask("/nonexistent/codex", "hi", SHORT), Err(CodexError::NotInstalled));
    }

    #[test]
    fn not_signed_in() {
        let fake = Fake::new("not_signed_in");
        assert_eq!(fake.ask(SHORT), Err(CodexError::NotSignedIn));
        fake.assert_none_running();
    }

    #[test]
    fn wrong_version_says_which() {
        let fake = Fake::new("old_version");
        let err = fake.ask(SHORT).unwrap_err();
        assert_eq!(err, CodexError::WrongVersion { found: "0.150.0".into() });
        assert!(err.to_string().contains("Codex 0.150.0 is installed") && err.to_string().contains("0.169.0"));
        fake.assert_none_running();
    }

    #[test]
    fn process_died() {
        let fake = Fake::new("die");
        assert_eq!(fake.ask(SHORT), Err(CodexError::ProcessDied));
        fake.assert_none_running();
    }

    #[test]
    fn timeout_stops_the_process() {
        let fake = Fake::new("hang");
        let started = Instant::now();
        assert_eq!(fake.ask(Duration::from_secs(2)), Err(CodexError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(5));
        fake.assert_none_running();
    }

    /// Text from Codex never reaches an error (it could hold tokens or paths): only codes
    fn assert_no_secret(err: &CodexError) {
        for shown in [err.to_string(), format!("{err:?}")] {
            assert!(!shown.contains("SECRET") && !shown.contains("token") && !shown.contains("auth.json"), "{shown}");
        }
    }

    #[test]
    fn failed_turn_gives_only_the_error_code() {
        let fake = Fake::new("fail");
        let err = fake.ask(SHORT).unwrap_err();
        assert_eq!(err, CodexError::TurnFailed { reason: "usageLimitExceeded".into() });
        assert_no_secret(&err);
        fake.assert_none_running();
    }

    #[test]
    fn rpc_error_gives_only_the_code() {
        let fake = Fake::new("secret_rpc");
        let err = fake.ask(SHORT).unwrap_err();
        assert_eq!(err, CodexError::Rpc { method: "thread/start", code: -32603 });
        assert_no_secret(&err);
        fake.assert_none_running();
    }

    #[test]
    fn hooks_left_on_stops_before_the_thread() {
        let fake = Fake::new("hooks_on");
        assert!(matches!(fake.ask(SHORT), Err(CodexError::Unsafe(_))));
        fake.assert_none_running();
    }

    #[test]
    fn badly_shaped_config_stops() {
        let fake = Fake::new("bad_config");
        assert_eq!(fake.ask(SHORT), Err(CodexError::Protocol("mcp_servers is not a table")));
        fake.assert_none_running();
    }

    #[test]
    fn a_codex_that_stops_reading_cannot_block_the_caller() {
        let fake = Fake::new("noread");
        let started = Instant::now();
        // a full-size message is bigger than the pipe buffer, so writing it blocks until Codex is killed
        assert_eq!(fake.ask_text(&"x".repeat(MAX_TEXT_BYTES), Duration::from_secs(2)), Err(CodexError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(5));
        fake.assert_none_running();
    }

    #[test]
    fn odd_mcp_name_stops_with_a_clear_error() {
        let fake = Fake::new("dotted_mcp");
        assert!(matches!(fake.ask(SHORT), Err(CodexError::Unsafe(_))));
        fake.assert_none_running();
    }

    #[test]
    fn no_mcp_servers_means_one_start() {
        let fake = Fake::new("no_mcp");
        assert!(fake.ask(SHORT).is_ok());
        let starts = fake.started().len();
        assert_eq!(starts, 1);
        fake.assert_none_running();
    }

    fn start(fake: &Fake) -> Arc<Conversation> {
        Arc::new(Conversation::start(&fake.program(), SHORT).unwrap())
    }

    /// Runs a slow turn on another thread; returns once its first piece arrived
    fn slow_turn(chat: &Arc<Conversation>) -> std::thread::JoinHandle<Result<String, CodexError>> {
        let (first, got_first) = mpsc::channel();
        let chat = chat.clone();
        let turn = std::thread::spawn(move || chat.send("slow please", SHORT, |_| { let _ = first.send(()); }));
        got_first.recv_timeout(SHORT).expect("a first piece");
        turn
    }

    // ---- steer (S7): the cases from docs/stories/S7-queue-steer.md "Logic notes", on the fake app-server ----

    /// A slow turn labelled `label`, on another thread; returns once its first piece arrived
    fn slow_turn_as(chat: &Arc<Conversation>, label: u64) -> std::thread::JoinHandle<Result<Vec<String>, CodexError>> {
        let (first, got_first) = mpsc::channel();
        let chat = chat.clone();
        let turn = std::thread::spawn(move || chat.send_turn(label, "slow please", SHORT, |_| { let _ = first.send(()); }));
        got_first.recv_timeout(SHORT).expect("a first piece");
        turn
    }

    #[test]
    fn a_steer_joins_the_running_turn_and_its_answer_is_a_new_part() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 7);
        let asked = Instant::now();
        // the caller's number of the running turn; one agent message (the ticks) came before it
        assert_eq!(chat.steer(7, "go left", SHORT), Ok(Steered { turn: 7, after: 1 }));
        assert!(asked.elapsed() < Duration::from_secs(2), "woken when shown, not at the deadline: {:?}", asked.elapsed());
        let parts = turn.join().unwrap().unwrap();
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert!(parts[0].starts_with("tick"), "{parts:?}"); // the answer before the steer is kept
        assert_eq!(parts[1], "steered: go left");
        assert_eq!(chat.send("and now?", SHORT, |_| {}).unwrap(), "Turn 2. Before this you said: slow please"); // a normal turn after
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn two_steers_in_a_row_both_reach_the_turn() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        let other = { let chat = chat.clone(); std::thread::spawn(move || chat.steer(1, "one", SHORT).map(|s| s.turn)) };
        assert_eq!(chat.steer(1, "two", SHORT).map(|s| s.turn), Ok(1));
        assert_eq!(other.join().unwrap(), Ok(1));
        let parts = turn.join().unwrap().unwrap();
        assert!(parts[1] == "steered: one + two" || parts[1] == "steered: two + one", "{parts:?}");
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn send_keeps_returning_the_last_agent_message() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let (first, got_first) = mpsc::channel();
        let turn = { let chat = chat.clone(); std::thread::spawn(move || chat.send("slow please", SHORT, |_| { let _ = first.send(()); })) };
        got_first.recv_timeout(SHORT).unwrap();
        chat.steer(0, "go left", SHORT).unwrap(); // send() runs turn label 0
        assert_eq!(turn.join().unwrap().unwrap(), "steered: go left");
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn no_steer_without_a_running_turn() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        assert_eq!(chat.steer(1, "hello?", SHORT), Err(CodexError::NotRunning));
        chat.send("what time is it?", SHORT, |_| {}).unwrap();
        assert_eq!(chat.steer(1, "too late", SHORT), Err(CodexError::NotRunning)); // the turn is over
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_steer_after_stop_is_refused_and_stop_wins() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        chat.turns.state.lock().unwrap().stop_asked = true; // as if Stop was pressed and Codex has not ended the turn yet
        assert_eq!(chat.steer(1, "also this", SHORT), Err(CodexError::Stopping)); // never sent: the fake would accept it
        chat.turns.state.lock().unwrap().stop_asked = false;
        chat.stop();
        // stop was asked: refused at once (or the turn already ended), never sent as a steer
        assert!(matches!(chat.steer(1, "also this", SHORT), Err(CodexError::Stopping | CodexError::NotRunning)));
        assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn the_turn_ending_before_the_steer_arrives_is_not_running() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        assert_eq!(chat.steer(1, "ends first", SHORT), Err(CodexError::NotRunning)); // Codex: -32600 "no active turn"
        assert_eq!(turn.join().unwrap().unwrap().len(), 1);
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_reply_after_the_turn_ended_still_reaches_the_steer() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        // accepted, but only after the turn ended and with no item: Codex did not use it
        assert_eq!(chat.steer(1, "late reply", SHORT), Err(CodexError::NotRunning));
        turn.join().unwrap().unwrap();
        // the late reply did not land in the next turn's way
        assert_eq!(chat.send("and now?", SHORT, |_| {}).unwrap(), "Turn 2. Before this you said: slow please");
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn an_accepted_steer_that_never_shows_is_not_running() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        let asked = Instant::now();
        assert_eq!(chat.steer(1, "no echo", SHORT), Err(CodexError::NotRunning));
        assert!(asked.elapsed() < Duration::from_secs(2), "woken when the turn ended: {:?}", asked.elapsed());
        turn.join().unwrap().unwrap();
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_steer_meant_for_another_turn_is_not_running_and_never_sent() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        // the screen meant turn 1, but turn 2 runs now (the worker for the steer started late)
        let turn = slow_turn_as(&chat, 2);
        assert_eq!(chat.steer(1, "go left", SHORT), Err(CodexError::NotRunning)); // the fake would accept it
        assert_eq!(chat.steer(3, "go left", SHORT), Err(CodexError::NotRunning));
        chat.stop();
        assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped)); // only the ticks: no steer reached the turn
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_steer_waits_for_its_own_item_not_an_earlier_steers() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        assert_eq!(chat.steer(1, "go left", SHORT).map(|s| s.turn), Ok(1)); // shown: its clientId is in the turn
        // accepted but never shown: an earlier steer's item must not count for it
        assert_eq!(chat.steer(1, "no echo", SHORT), Err(CodexError::NotRunning));
        turn.join().unwrap().unwrap();
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_steer_returns_when_shown_while_the_turn_goes_on() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        let asked = Instant::now();
        assert_eq!(chat.steer(1, "take your time", SHORT).map(|s| s.turn), Ok(1));
        assert!(asked.elapsed() < Duration::from_secs(1), "the turn runs 2 s more: {:?}", asked.elapsed());
        assert_eq!(chat.turns.state.lock().unwrap().running, 1); // still running
        turn.join().unwrap().unwrap();
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_steer_reply_for_another_turn_is_a_protocol_error() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        assert!(matches!(chat.steer(1, "other turn", SHORT), Err(CodexError::Protocol(_))));
        chat.stop();
        assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_steer_with_no_reply_times_out_and_the_turn_goes_on() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        let asked = Instant::now();
        assert_eq!(chat.steer(1, "no reply", Duration::from_millis(300)), Err(CodexError::Timeout));
        assert!(asked.elapsed() < Duration::from_secs(1));
        assert!(chat.proc.replies.lock().unwrap().is_empty()); // a reply that comes later goes nowhere
        chat.stop(); // the turn was not touched by the steer
        assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
        assert!(chat.send("again", SHORT, |_| {}).is_ok());
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn another_codex_error_is_rpc_without_codex_text() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        let err = chat.steer(1, "odd error", SHORT).unwrap_err();
        assert_eq!(err, CodexError::Rpc { method: "turn/steer", code: -32603 });
        assert!(!err.to_string().contains("SECRET"));
        chat.stop();
        assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_steer_waits_for_the_turn_id() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = { let chat = chat.clone(); std::thread::spawn(move || chat.send_turn(3, "late id please", SHORT, |_| {})) };
        // the turn is running but turn/start answers only after 0.5 s
        fake.wait_until(|| chat.turns.state.lock().unwrap().running != 0);
        assert!(chat.turns.state.lock().unwrap().id.is_none());
        let asked = Instant::now();
        assert_eq!(chat.steer(3, "go left", SHORT).map(|s| s.turn), Ok(3));
        assert!(asked.elapsed() < Duration::from_millis(1500), "woken by the id, not at the 2 s limit: {:?}", asked.elapsed());
        assert_eq!(turn.join().unwrap().unwrap()[1], "steered: go left");
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_turn_id_that_never_comes_times_out_the_steer() {
        let fake = Fake::new("start_hang");
        let chat = start(&fake);
        let turn = { let chat = chat.clone(); std::thread::spawn(move || chat.send("hi", Duration::from_secs(4), |_| {})) };
        fake.wait_until(|| chat.turns.state.lock().unwrap().running != 0);
        let asked = Instant::now();
        assert_eq!(chat.steer(0, "go left", SHORT), Err(CodexError::Timeout));
        assert!(asked.elapsed() < STEER_ID_WAIT + Duration::from_millis(500), "{:?}", asked.elapsed());
        chat.close();
        assert_eq!(turn.join().unwrap(), Err(CodexError::Closed));
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn codex_dying_on_a_steer_ends_the_steer_and_the_turn() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        assert!(matches!(chat.steer(1, "die", SHORT), Err(CodexError::ProcessDied | CodexError::Closed)));
        assert!(matches!(turn.join().unwrap(), Err(CodexError::ProcessDied | CodexError::Closed)));
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn close_ends_a_waiting_steer_at_once() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        let steer = { let chat = chat.clone(); std::thread::spawn(move || chat.steer(1, "no reply", SHORT)) };
        std::thread::sleep(Duration::from_millis(100)); // the steer is waiting for its reply
        let asked = Instant::now();
        chat.close();
        assert_eq!(steer.join().unwrap(), Err(CodexError::Closed));
        assert!(asked.elapsed() < Duration::from_secs(1));
        assert_eq!(turn.join().unwrap(), Err(CodexError::Closed));
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_steer_longer_than_the_limit_is_refused_before_codex() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn_as(&chat, 1);
        assert_eq!(chat.steer(1, &"a".repeat(MAX_TEXT_BYTES + 1), SHORT), Err(CodexError::TextTooLong));
        chat.stop();
        assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn one_thread_many_turns_streamed() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let mut pieces = vec![];
        let first = chat.send("what time is it?", SHORT, |p| pieces.push(p.clone())).unwrap();
        assert_eq!(first, "It is 12:00. command=decline other=error");
        // the pieces of the final message add up to the full answer
        let streamed: String = pieces.iter().filter(|p| p.item == "m1").map(|p| p.text.as_str()).collect();
        assert_eq!(streamed.trim_end(), first);
        assert_eq!(pieces[0], Piece { item: "m0".into(), text: "Let me".into() });
        // the second turn is in the same thread: it knows the first message
        let second = chat.send("and now?", SHORT, |_| {}).unwrap();
        assert_eq!(second, "Turn 2. Before this you said: what time is it?");
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn no_turn_begins_while_a_stopped_turns_commands_are_being_ended() {
        let turns = Arc::new(Turns::default());
        turns.cleaning.fetch_add(1, SeqCst);
        assert_eq!(turns.begin(1, Duration::from_secs(1)).err(), Some(CodexError::Busy));
        turns.cleaning.fetch_sub(1, SeqCst);
        assert!(turns.begin(1, Duration::from_secs(1)).is_ok());
    }

    #[test]
    fn stop_ends_the_turn_fast_and_the_chat_goes_on() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        chat.stop(); // nothing running: no effect
        let turn = slow_turn(&chat);
        let asked = Instant::now();
        chat.stop();
        assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
        assert!(asked.elapsed() < Duration::from_secs(1), "stop took {:?}", asked.elapsed());
        assert_eq!(chat.send("again", SHORT, |_| {}).unwrap(), "Turn 2. Before this you said: slow please");
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn one_turn_at_a_time() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn(&chat);
        assert_eq!(chat.send("me too", SHORT, |_| {}), Err(CodexError::Busy));
        chat.stop();
        assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn close_stops_the_process_even_mid_turn() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let turn = slow_turn(&chat);
        let asked = Instant::now();
        chat.close();
        assert_eq!(turn.join().unwrap(), Err(CodexError::Closed));
        assert!(asked.elapsed() < Duration::from_secs(1));
        assert_eq!(chat.send("hello?", SHORT, |_| {}), Err(CodexError::Closed));
        fake.assert_no_process(); // gone at close, before the Conversation itself is dropped
        drop(chat);
        fake.assert_none_running();
    }

    /// A timeout where Codex may still be working on the turn closes the process, and the chat says so
    fn timeout_closes(mode: &str) {
        let fake = Fake::new(mode);
        let chat = start(&fake);
        let asked = Instant::now();
        assert_eq!(chat.send("what time is it?", Duration::from_secs(1), |_| {}), Err(CodexError::Timeout));
        assert!(asked.elapsed() < Duration::from_secs(1) + STOP_GRACE + Duration::from_secs(1), "{:?}", asked.elapsed());
        fake.assert_no_process(); // closed by the timeout, not by the drop below
        assert_eq!(chat.send("again", SHORT, |_| {}), Err(CodexError::Closed)); // no second turn/start
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_timeout_before_the_turn_id_closes_the_chat() {
        timeout_closes("start_hang");
    }

    #[test]
    fn a_timed_out_turn_that_never_confirms_the_stop_closes_the_chat() {
        timeout_closes("hang");
    }

    #[test]
    fn a_timed_out_turn_that_confirms_the_stop_keeps_the_chat() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        assert_eq!(chat.send("slow please", Duration::from_millis(300), |_| {}), Err(CodexError::Timeout));
        assert_eq!(chat.send("again", SHORT, |_| {}).unwrap(), "Turn 2. Before this you said: slow please");
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_cancelled_start_kills_its_process_at_once() {
        let fake = Fake::new("slow_start");
        let handle = Arc::new(StartHandle::default());
        let starting = {
            let (program, handle) = (fake.program(), handle.clone());
            std::thread::spawn(move || Conversation::start_cancellable(&program, SHORT, &handle).map(|_| ()))
        };
        fake.wait_started();
        let asked = Instant::now();
        handle.cancel();
        fake.assert_no_process(); // killed and reaped by cancel itself
        assert_eq!(starting.join().unwrap(), Err(CodexError::Closed));
        assert!(asked.elapsed() < Duration::from_millis(500), "{:?}", asked.elapsed());
        fake.assert_none_running();
    }

    #[test]
    fn a_start_cancelled_before_it_spawns_never_starts_a_process() {
        let fake = Fake::new("ok");
        let handle = StartHandle::default();
        handle.cancel();
        assert_eq!(Conversation::start_cancellable(&fake.program(), SHORT, &handle).map(|_| ()), Err(CodexError::Closed));
        assert!(fake.never_started());
    }

    /// Stop is asked, but Codex never ends the turn: the process is closed within the grace time, not at the timeout
    fn stop_unanswered_closes(mode: &str) {
        let fake = Fake::new(mode);
        let chat = start(&fake);
        let turn = {
            let chat = chat.clone();
            std::thread::spawn(move || chat.send("what time is it?", SHORT, |_| {}))
        };
        std::thread::sleep(Duration::from_millis(300)); // the turn has started (and, in `hang`, has an id)
        let asked = Instant::now();
        chat.stop();
        assert_eq!(turn.join().unwrap(), Err(CodexError::Closed));
        assert!(asked.elapsed() < STOP_GRACE + Duration::from_millis(500), "{:?}", asked.elapsed());
        fake.assert_no_process();
        assert_eq!(chat.send("again", SHORT, |_| {}), Err(CodexError::Closed)); // not Busy
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn the_timer_of_a_stopped_turn_never_touches_the_next_turn() {
        let fake = Fake::new("ok");
        let chat = start(&fake);
        let a = slow_turn(&chat);
        chat.stop();
        chat.stop(); // a second stop of the same turn: no second timer
        assert_eq!(a.join().unwrap(), Err(CodexError::Stopped)); // turn A ended within its grace time
        let b = slow_turn(&chat); // turn B starts while A's timer still waits
        std::thread::sleep(STOP_GRACE + Duration::from_millis(300)); // A's timer has fired by now
        assert_eq!(fake.running(), 1, "A's timer killed the process running turn B");
        assert!(!b.is_finished(), "turn B was ended by A's timer");
        chat.stop(); // B gets its own stop and timer
        assert_eq!(b.join().unwrap(), Err(CodexError::Stopped));
        assert_eq!(chat.send("again", SHORT, |_| {}).unwrap(), "Turn 3. Before this you said: slow please");
        drop(chat);
        fake.assert_none_running();
    }

    #[test]
    fn a_stop_codex_never_confirms_closes_the_chat() {
        stop_unanswered_closes("hang");
    }

    #[test]
    fn a_stop_before_the_turn_id_that_never_comes_closes_the_chat() {
        stop_unanswered_closes("start_hang");
    }

    #[test]
    fn deadline_wins_over_a_full_queue() {
        let (tx, rx) = mpsc::channel();
        for _ in 0..10 {
            tx.send(json!({ "method": "item/agentMessage/delta" })).unwrap();
        }
        let past = Instant::now() - Duration::from_millis(1);
        assert_eq!(recv(&rx, past), Err(CodexError::Timeout));
        assert!(recv(&rx, Instant::now() + SHORT).is_ok());
    }

    #[test]
    fn a_codex_that_never_stops_talking_still_times_out() {
        let fake = Fake::new("chatty");
        let started = Instant::now();
        assert_eq!(fake.ask(Duration::from_secs(2)), Err(CodexError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(5));
        fake.assert_none_running();
    }

    #[test]
    fn too_long_text_is_refused_before_starting_codex() {
        assert_eq!(ask("/nonexistent/codex", &"x".repeat(MAX_TEXT_BYTES + 1), SHORT), Err(CodexError::TextTooLong));
    }

    #[test]
    fn config_check() {
        let off: serde_json::Map<String, Value> = FEATURES_OFF.iter().map(|f| (f.to_string(), json!(false))).collect();
        let read = |mcp: Value| json!({ "config": { "features": off, "mcp_servers": mcp } });
        assert_eq!(check_config(&read(json!({ "a": { "enabled": false } }))), Ok(vec![]));
        assert_eq!(check_config(&read(json!({ "b": {}, "a": { "enabled": true } }))), Ok(vec!["a".into(), "b".into()]));
        assert_eq!(check_config(&read(Value::Null)), Ok(vec![]));
        assert!(matches!(check_config(&read(json!({ "a": "x" }))), Err(CodexError::Protocol(_))));
        assert!(matches!(check_config(&json!({ "config": "x" })), Err(CodexError::Protocol(_))));
        assert!(matches!(check_config(&json!({ "config": { "mcp_servers": {} } })), Err(CodexError::Protocol(_))));
        let mut hooks_on = off.clone();
        hooks_on.insert("hooks".into(), json!(true));
        let read = json!({ "config": { "features": hooks_on } });
        assert!(matches!(check_config(&read), Err(CodexError::Unsafe(_))));
    }

    #[test]
    fn code_words() {
        assert_eq!(code_word(&json!("usageLimitExceeded")).as_deref(), Some("usageLimitExceeded"));
        assert_eq!(code_word(&json!({ "httpConnectionFailed": { "httpStatusCode": 500 } })).as_deref(), Some("httpConnectionFailed"));
        assert_eq!(code_word(&json!("token=abc")), None);
        assert_eq!(code_word(&json!("has space")), None);
        assert_eq!(code_word(&Value::Null), None);
    }

    #[test]
    fn utc_dates() {
        assert_eq!(utc(0), "1970-01-01 00:00");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00"); // leap day
        assert_eq!(utc(1_796_205_900), "2026-12-02 10:05");
        assert_eq!(utc(4_107_542_399), "2100-02-28 23:59"); // 2100 is not a leap year
    }

    #[test]
    fn version_parsing() {
        assert_eq!(version_in("agent-workspace/0.169.0 (Mac OS 27.2.1; arm64) unknown"), "0.169.0");
        assert_eq!(version_in("no version"), "unknown");
        assert_eq!(version_in("x/0.1;token=abc"), "unknown");
    }

    #[test]
    fn safe_args_turn_everything_off() {
        let args = safe_args(&["computer_use".into()]).join(" ");
        for part in [
            "--disable shell_tool", "--disable unified_exec", "--disable computer_use", "--disable plugins", "--disable apps",
            "--disable code_mode_host", "--disable shell_snapshot", "--disable hooks",
            "-c sandbox_mode=\"read-only\"", "-c approval_policy=\"never\"", "-c notify=[]",
            "-c mcp_servers.computer_use.enabled=false",
        ] {
            assert!(args.contains(part), "missing {part}");
        }
    }

    // ---- requests match the generated schema (codex-schema/0.169.0) ----

    fn schema(file: &str) -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("codex-schema").join(CODEX_VERSION).join(file);
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// Every key we send is in the schema, and every required key is sent.
    fn assert_fits(value: &Value, schema: &Value) {
        let props = schema["properties"].as_object().unwrap();
        for key in value.as_object().unwrap().keys() {
            assert!(props.contains_key(key), "{key} is not in the schema");
        }
        for key in schema["required"].as_array().into_iter().flatten() {
            assert!(value.get(key.as_str().unwrap()).is_some(), "required {key} missing");
        }
    }

    /// All enum strings anywhere in a schema file
    fn enums(schema: &Value) -> Vec<String> {
        let mut out = vec![];
        let mut stack = vec![schema];
        while let Some(v) = stack.pop() {
            match v {
                Value::Object(map) => {
                    if let Some(Value::Array(values)) = map.get("enum") {
                        out.extend(values.iter().filter_map(|e| e.as_str().map(String::from)));
                    }
                    stack.extend(map.values());
                }
                Value::Array(items) => stack.extend(items),
                _ => {}
            }
        }
        out
    }

    fn methods(file: &str) -> Vec<String> {
        schema(file)["oneOf"].as_array().unwrap().iter().map(|v| v["properties"]["method"]["enum"][0].as_str().unwrap().into()).collect()
    }

    #[test]
    fn requests_match_schema() {
        assert_fits(&initialize_params(), &schema("v1/InitializeParams.json"));
        assert_fits(&initialize_params()["clientInfo"], &schema("v1/InitializeParams.json")["definitions"]["ClientInfo"]);
        assert_fits(&thread_start_params(Path::new("/tmp/x"), false, ""), &schema("v2/ThreadStartParams.json"));
        assert_fits(&thread_start_params(Path::new("/tmp/x"), false, "# notes"), &schema("v2/ThreadStartParams.json"));
        assert_fits(&config_read_params(Path::new("/tmp/x")), &schema("v2/ConfigReadParams.json"));
        let turn = turn_start_params("t1", "hi", None);
        assert_fits(&turn, &schema("v2/TurnStartParams.json"));
        // S14: the pick adds exactly `model` and `effort`, both in the schema; none sends neither
        assert!(turn.get("model").is_none() && turn.get("effort").is_none());
        let picked = turn_start_params("t1", "hi", Some(&crate::codex::models::Pick { model: "m".into(), effort: Some("high".into()) }));
        assert_fits(&picked, &schema("v2/TurnStartParams.json"));
        assert_eq!((&picked["model"], &picked["effort"]), (&json!("m"), &json!("high")));
        let no_effort = turn_start_params("t1", "hi", Some(&crate::codex::models::Pick { model: "m".into(), effort: None }));
        assert_eq!((&no_effort["model"], no_effort.get("effort")), (&json!("m"), None));
        assert_fits(&json!({ "limit": 100, "cursor": "c" }), &schema("v2/ModelListParams.json"));
        assert_fits(&json!({ "threadId": "t1", "includeTurns": false }), &schema("v2/ThreadReadParams.json"));
        let text_input = &schema("v2/TurnStartParams.json")["definitions"]["UserInput"]["oneOf"][0];
        assert_fits(&turn["input"][0], text_input);
        let start = schema("v2/ThreadStartParams.json");
        assert!(enums(&start["definitions"]["SandboxMode"]).contains(&"read-only".into()));
        assert!(enums(&start["definitions"]["AskForApproval"]).contains(&"never".into()));
        assert_fits(&turn_interrupt_params("t1", "u1"), &schema("v2/TurnInterruptParams.json"));
        let steer = turn_steer_params("t1", "u1", "go left", "aw-steer-9");
        assert_fits(&steer, &schema("v2/TurnSteerParams.json"));
        assert_fits(&steer["input"][0], &schema("v2/TurnSteerParams.json")["definitions"]["UserInput"]["oneOf"][0]);
        // S8
        let list = thread_list_params(Path::new("/tmp/x"), Some("c1"), 100);
        assert_fits(&list, &schema("v2/ThreadListParams.json"));
        let list_schema = schema("v2/ThreadListParams.json");
        assert!(enums(&list_schema["definitions"]["ThreadSortKey"]).contains(&list["sortKey"].as_str().unwrap().into()));
        assert!(enums(&list_schema["definitions"]["SortDirection"]).contains(&list["sortDirection"].as_str().unwrap().into()));
        assert_fits(&thread_resume_params("01a23c62-33c1-7d61-99f5-20e3981d2012", Path::new("/tmp/x")), &schema("v2/ThreadResumeParams.json"));
        let turns = turns_list_params("t1", Some("c1"));
        assert_fits(&turns, &schema("v2/ThreadTurnsListParams.json"));
        assert!(enums(&schema("v2/ThreadTurnsListParams.json")["definitions"]["TurnItemsView"]).contains(&"full".into()));
        assert_fits(&json!({ "threadId": "t1" }), &schema("v2/ThreadUnsubscribeParams.json"));
        // S10 PR 4: the MCP list, and each status McpServer::read names is one Codex has
        let mcp = schema("v2/ListMcpServerStatusParams.json");
        assert_fits(&mcp_list_params("t1", Some("c1")), &mcp);
        assert!(enums(&mcp["definitions"]["McpServerStatusDetail"]).contains(&"toolsAndAuthOnly".into()));
        let listed = schema("v2/ListMcpServerStatusResponse.json");
        let runtime = enums(&listed["definitions"]["McpServerConnectionStatus"]);
        for s in ["disabled", "connected", "authenticationRequired", "starting", "notStarted"] {
            assert!(runtime.contains(&s.into()), "{s}");
        }
        assert!(enums(&listed["definitions"]["McpAuthStatus"]).contains(&"notLoggedIn".into()));
        let resumed = schema("v2/ThreadResumeResponse.json");
        for key in ["approvalPolicy", "sandbox", "cwd", "thread"] {
            assert!(resumed["required"].as_array().unwrap().contains(&json!(key)), "{key}");
        }
        for key in ["data", "nextCursor"] {
            assert!(schema("v2/ThreadListResponse.json")["properties"].get(key).is_some());
            assert!(schema("v2/ThreadTurnsListResponse.json")["properties"].get(key).is_some());
        }
        for m in ["initialize", "account/read", "config/read", "thread/start", "turn/start", "turn/interrupt", "turn/steer", "thread/list", "thread/resume", "thread/turns/list", "thread/unsubscribe", "model/list", "thread/read"] {
            assert!(methods("ClientRequest.json").contains(&m.into()), "{m}");
        }
        // S14: every key `crate::codex::models` reads is in Codex's own schema
        let model = &schema("v2/ModelListResponse.json")["definitions"]["Model"]["properties"];
        for key in ["model", "id", "displayName", "description", "hidden", "isDefault", "defaultReasoningEffort", "supportedReasoningEfforts"] {
            assert!(model.get(key).is_some(), "Model.{key}");
        }
        assert!(schema("v2/ModelListResponse.json")["definitions"]["ReasoningEffortOption"]["properties"].get("reasoningEffort").is_some());
        assert!(schema("v2/ModelListResponse.json")["properties"].get("nextCursor").is_some());
        let thread = &schema("v2/ThreadReadResponse.json")["definitions"]["Thread"]["properties"];
        assert!(thread.get("model").is_some() && thread.get("reasoningEffort").is_some());
        assert!(methods("ClientNotification.json").contains(&"initialized".into()));
    }

    #[test]
    fn declines_match_schema() {
        for (method, file, field) in [
            ("item/commandExecution/requestApproval", "CommandExecutionRequestApprovalResponse.json", "decision"),
            ("item/fileChange/requestApproval", "FileChangeRequestApprovalResponse.json", "decision"),
            ("applyPatchApproval", "ApplyPatchApprovalResponse.json", "decision"),
            ("execCommandApproval", "ExecCommandApprovalResponse.json", "decision"),
            ("mcpServer/elicitation/request", "McpServerElicitationRequestResponse.json", "action"),
        ] {
            let reply = decline(method).unwrap();
            let file = schema(file);
            // a plain enum string ("decline"), or a one-key object variant ({"denied": {...}}) with all its required fields
            let value = match &reply[field] {
                Value::String(v) => {
                    assert!(enums(&file).contains(v), "{method}: {v}");
                    v.clone()
                }
                Value::Object(obj) => {
                    let (key, inner) = obj.iter().next().unwrap();
                    let variant = file["definitions"].as_object().unwrap().values()
                        .flat_map(|d| d["oneOf"].as_array().into_iter().flatten())
                        .find(|v| v["required"] == json!([key])).unwrap_or_else(|| panic!("{method}: no {key} variant"));
                    assert_fits(inner, &variant["properties"][key]);
                    key.clone()
                }
                other => panic!("{method}: {other}"),
            };
            assert!(value.starts_with("de"), "{method} must be a refusal, got {value}");
            assert!(methods("ServerRequest.json").contains(&method.into()), "{method}");
        }
        // a scoped permission request (S10) gets nothing, for this turn only
        let nothing = decline("item/permissions/requestApproval").unwrap();
        assert_eq!(nothing, json!({ "permissions": {}, "scope": "turn" }));
        assert_fits(&nothing, &schema("PermissionsRequestApprovalResponse.json"));
        assert!(methods("ServerRequest.json").contains(&"item/permissions/requestApproval".into()));
        // every other server request (tool calls, user input, auth refresh...) gets a JSON-RPC error
        assert!(decline("item/tool/call").is_err() && decline("item/tool/requestUserInput").is_err());
    }

    #[test]
    fn responses_we_read_are_in_schema() {
        assert!(schema("v1/InitializeResponse.json")["required"].as_array().unwrap().contains(&json!("userAgent")));
        let account = schema("v2/GetAccountResponse.json");
        assert!(account["properties"]["account"].is_object() && account["properties"]["requiresOpenaiAuth"].is_object());
        assert!(schema("v2/ThreadStartResponse.json")["definitions"]["Thread"]["required"].as_array().unwrap().contains(&json!("id")));
        let item = schema("v2/ItemCompletedNotification.json");
        let agent = item["definitions"]["ThreadItem"]["oneOf"].as_array().unwrap().iter()
            .find(|v| v["properties"]["type"]["enum"][0] == "agentMessage").unwrap();
        assert!(agent["required"].as_array().unwrap().contains(&json!("text")));
        let done = schema("v2/TurnCompletedNotification.json");
        assert!(enums(&done["definitions"]["TurnStatus"]).contains(&"completed".into()));
        assert!(enums(&done["definitions"]["TurnStatus"]).contains(&"interrupted".into()));
        let delta = schema("v2/AgentMessageDeltaNotification.json")["required"].clone();
        for field in ["delta", "itemId", "turnId"] {
            assert!(delta.as_array().unwrap().contains(&json!(field)), "{field}");
        }
        assert!(schema("v2/ItemCompletedNotification.json")["required"].as_array().unwrap().contains(&json!("turnId")));
        // S7: a steer is matched by the clientId of the userMessage item that item/started reports
        let started = schema("v2/ItemStartedNotification.json");
        assert!(started["required"].as_array().unwrap().contains(&json!("turnId")));
        let user = started["definitions"]["ThreadItem"]["oneOf"].as_array().unwrap().iter()
            .find(|o| o["properties"]["type"]["enum"][0] == "userMessage").unwrap().clone();
        assert!(user["properties"].get("clientId").is_some());
        assert!(schema("v2/TurnSteerResponse.json")["required"].as_array().unwrap().contains(&json!("turnId")));
        assert!(done["definitions"]["TurnError"]["required"].as_array().unwrap().contains(&json!("message")));
        // `mcp_servers` is not a typed field: Config allows extra keys, and 0.169.0 puts the servers there
        assert_eq!(schema("v2/ConfigReadResponse.json")["definitions"]["Config"]["additionalProperties"], json!(true));
    }
}

#[cfg(test)]
mod hub_tests {
    //! S8: the hub against the fake in tests/fake-codex-hub.py (which copies the S8 probe logs).
    use super::*;
    use crate::testkit::{HubFake, SHORT, hub_seed_id};

    /// A parent folder for one test, holding the app folder (`chats`, made by `app_folder`)
    struct Data(PathBuf);
    impl Data {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!("aw-hub-data-{}-{}", std::process::id(), N.fetch_add(1, SeqCst)));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn chats(&self) -> PathBuf {
            self.0.join("chats")
        }
    }
    impl Drop for Data {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn hub(fake: &HubFake, data: &Data) -> Hub {
        let folder = app_folder(&data.chats()).unwrap();
        Hub::open(&fake.program(), &folder, SHORT, &StartHandle::default()).unwrap()
    }

    #[test]
    fn the_app_folder_is_made_private_and_must_stay_empty_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let data = Data::new();
        let real = app_folder(&data.chats()).unwrap();
        assert_eq!(real, std::fs::canonicalize(data.chats()).unwrap());
        assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(app_folder(&data.chats()).unwrap(), real); // again: still fine
        std::fs::write(real.join("note.txt"), "x").unwrap();
        let err = app_folder(&data.chats()).unwrap_err();
        assert_eq!(err.kind(), "unsafe_folder");
        assert!(err.to_string().contains(&real.to_string_lossy().into_owned()), "the message names the folder: {err}");
        std::fs::remove_file(real.join("note.txt")).unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(app_folder(&data.chats()).unwrap_err().kind(), "unsafe_folder");
        std::fs::remove_dir(&real).unwrap();
        std::fs::write(&real, "a file, not a folder").unwrap();
        assert_eq!(app_folder(&data.chats()).unwrap_err().kind(), "unsafe_folder");
    }

    #[test]
    fn a_link_in_place_of_the_app_folder_is_refused_even_to_a_private_empty_folder() {
        use std::os::unix::fs::{DirBuilderExt, symlink};
        let (data, elsewhere) = (Data::new(), Data::new());
        let target = elsewhere.0.join("private");
        std::fs::DirBuilder::new().mode(0o700).create(&target).unwrap(); // 0700, empty, ours: only the link is wrong
        symlink(&target, data.chats()).unwrap();
        let err = app_folder(&data.chats()).unwrap_err();
        assert_eq!(err.kind(), "unsafe_folder");
        let link = std::fs::canonicalize(&data.0).unwrap().join("chats");
        assert_eq!(err.to_string(), CodexError::UnsafeFolder(link.to_string_lossy().into_owned()).to_string(), "it names the link, not its target");
        // a link to a link, and a dangling link
        std::fs::remove_file(data.chats()).unwrap();
        symlink(data.0.join("nowhere"), data.chats()).unwrap();
        assert_eq!(app_folder(&data.chats()).unwrap_err().kind(), "unsafe_folder");
        assert!(!data.0.join("nowhere").exists(), "nothing is made through a dangling link");
    }

    #[test]
    fn the_app_folder_must_belong_to_this_user() {
        let data = Data::new();
        let real = app_folder(&data.chats()).unwrap();
        assert_eq!(app_folder_of(&data.chats(), user_id()).unwrap(), real);
        assert_eq!(app_folder_of(&data.chats(), user_id() + 1).unwrap_err().kind(), "unsafe_folder");
        assert_ne!(user_id(), u32::MAX);
    }

    #[test]
    fn ids() {
        assert!(valid_id("01a23c62-33c1-7d61-99f5-20e3981d2012"));
        for bad in ["", "../x", "01A23C62-33C1-7D61-99F5-20E3981D2012", "01a23c62-33c1-7d61-99f5-20e3981d201", "01a23c62_33c1-7d61-99f5-20e3981d2012", "01a23c62-33c1-7d61-99f5-20e3981d201g"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn two_chats_answer_at_once_and_each_sees_only_its_own_pieces() {
        let (fake, data) = (HubFake::new("ok", (0, 0), &[]), Data::new());
        let hub = hub(&fake, &data);
        let (a, b) = (Arc::new(hub.new_chat(SHORT).unwrap()), Arc::new(hub.new_chat(SHORT).unwrap()));
        let run = |chat: Arc<Conversation>, text: &'static str| {
            std::thread::spawn(move || {
                let mut pieces = String::new();
                let parts = chat.send_turn(1, text, SHORT, |p| pieces.push_str(&p.text)).unwrap();
                (pieces, parts)
            })
        };
        let (ta, tb) = (run(a.clone(), "question A"), run(b.clone(), "question B"));
        let ((pa, parts_a), (pb, parts_b)) = (ta.join().unwrap(), tb.join().unwrap());
        assert_eq!(pa.trim(), parts_a[0]);
        assert_eq!(pb.trim(), parts_b[0]);
        // both saved, both the app's, newest first
        let (list, next) = hub.list(None, SHORT).unwrap();
        assert_eq!(list.iter().map(|c| c.chat.as_str()).collect::<Vec<_>>(), [b.thread_id(), a.thread_id()]);
        assert_eq!((list[0].title.as_str(), next), ("question B", None));
    }

    #[test]
    fn a_new_chat_is_not_listed_before_its_first_message_but_is_the_apps() {
        let (fake, data) = (HubFake::new("ok", (0, 0), &[]), Data::new());
        let hub = hub(&fake, &data);
        let chat = hub.new_chat(SHORT).unwrap();
        assert!(hub.list(None, SHORT).unwrap().0.is_empty());
        assert!(hub.owns(chat.thread_id(), Instant::now() + SHORT).unwrap());
    }

    #[test]
    fn the_ownership_check_pages_to_the_oldest_of_120_chats() {
        let (fake, data) = (HubFake::new("ok", (120, 3), &[]), Data::new());
        let hub = hub(&fake, &data);
        let (first, next) = hub.list(None, SHORT).unwrap();
        assert_eq!(first.len(), 100);
        assert!(next.is_some());
        let oldest = hub_seed_id(0);
        assert!(!first.iter().any(|c| c.chat == oldest), "the oldest chat is not on page 1");
        let (chat, history) = hub.open_chat(&oldest, SHORT).unwrap();
        assert_eq!(chat.thread_id(), oldest);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].items.iter().map(|i| i.kind).collect::<Vec<_>>(), ["user", "answer"]);
    }

    #[test]
    fn a_cli_chat_is_never_resumed_even_by_its_exact_id() {
        let (fake, data) = (HubFake::new("ok", (120, 3), &[]), Data::new());
        let hub = hub(&fake, &data);
        let cli = hub_seed_id(121); // seeded after the 120 of the app folder
        assert_eq!(hub.open_chat(&cli, SHORT).err(), Some(CodexError::NotOurs));
        assert!(!fake.methods().contains(&"thread/resume".to_owned()), "nothing was resumed");
        assert_eq!(fake.store()[&cli]["cwd"], crate::testkit::hub_cli_dir(), "the CLI chat did not move into the app folder");
        assert_eq!(fake.methods().iter().filter(|m| *m == "thread/list").count(), 2, "both pages were read");
    }

    #[test]
    fn a_bad_id_is_refused_before_codex_is_asked() {
        let (fake, data) = (HubFake::new("ok", (2, 0), &[]), Data::new());
        let hub = hub(&fake, &data);
        let before = fake.methods().len();
        for bad in ["../../etc", "x", "01A23C00-0000-7000-8000-000000000000"] {
            assert_eq!(hub.open_chat(bad, SHORT).err(), Some(CodexError::BadId));
        }
        assert_eq!(fake.methods().len(), before);
    }

    #[test]
    fn a_list_page_that_fails_is_an_error_never_not_ours() {
        let (fake, data) = (HubFake::new("list_fail", (120, 0), &[]), Data::new());
        let hub = hub(&fake, &data);
        assert_eq!(hub.open_chat(&hub_seed_id(0), SHORT).err(), Some(CodexError::Rpc { method: "thread/list", code: -32603 }));
        assert!(!fake.methods().contains(&"thread/resume".to_owned()));
    }

    #[test]
    fn a_missing_file_is_missing() {
        let (fake, data) = (HubFake::new("ok", (3, 0), &[1]), Data::new());
        let hub = hub(&fake, &data);
        // the list already leaves it out, so it is not the app's any more; asked anyway it is never resumed
        assert_eq!(hub.open_chat(&hub_seed_id(1), SHORT).err(), Some(CodexError::NotOurs));
        assert!(hub.open_chat(&hub_seed_id(2), SHORT).is_ok());
    }

    #[test]
    fn a_file_that_goes_missing_after_the_list_is_missing() {
        let (fake, data) = (HubFake::new("ok", (2, 0), &[]), Data::new());
        let hub = hub(&fake, &data);
        let id = hub_seed_id(0);
        assert!(hub.owns(&id, Instant::now() + SHORT).unwrap());
        // the file goes away between the list and the resume (as if deleted outside the app)
        let mut store = fake.store();
        store[&id]["missing"] = json!(true);
        fake.set_store(&store);
        let hub = self::hub_reopen(&fake, &data, hub);
        hub.made.lock().unwrap().insert(id.clone()); // skip the list, so the resume itself meets the missing file
        assert_eq!(hub.open_chat(&id, SHORT).err(), Some(CodexError::Missing));
    }

    fn hub_reopen(fake: &HubFake, data: &Data, old: Hub) -> Hub {
        drop(old);
        Hub::open(&fake.program(), &std::fs::canonicalize(data.chats()).unwrap(), SHORT, &StartHandle::default()).unwrap()
    }

    #[test]
    fn a_resume_with_other_settings_is_refused_and_nothing_is_sent_in_it() {
        let (fake, data) = (HubFake::new("unsafe_resume", (1, 0), &[]), Data::new());
        let hub = hub(&fake, &data);
        assert!(matches!(hub.open_chat(&hub_seed_id(0), SHORT).err(), Some(CodexError::Unsafe(_))));
        assert!(!fake.methods().contains(&"turn/start".to_owned()));
        fake.wait_for_method("thread/unsubscribe"); // sent without waiting for its reply
    }

    /// S10 (Tester #76 item 7): a folder chat's saved commands, edits, searches and MCP calls come back as steps, in
    /// the live shape, between its messages; anything else (reasoning) does not
    #[test]
    fn a_saved_turn_gives_back_its_steps_as_the_live_events_did() {
        let turn = json!({ "status": "completed", "items": [
            { "type": "userMessage", "content": [{ "type": "text", "text": "run the tests" }] },
            { "type": "reasoning", "id": "r1", "summary": [] },
            { "type": "commandExecution", "id": "c1", "command": "/bin/zsh -c 'npm test'", "cwd": "/p", "status": "failed", "exitCode": 3,
              "durationMs": 9, "aggregatedOutput": "FAIL \u{1b}[31ma\u{1b}[0m\n", "processId": "1" },
            { "type": "fileChange", "id": "f1", "status": "completed", "changes": [{ "path": "/p/a.ts", "kind": { "type": "update" }, "diff": "@@ -1 +1 @@\n-a\n+b\n" }] },
            { "type": "agentMessage", "id": "a1", "text": "Fixed." } ] });
        let h = history_turn(&turn);
        assert_eq!(h.items.iter().map(|i| i.kind).collect::<Vec<_>>(), ["user", "step", "step", "answer"]);
        let cmd = h.items[1].step.as_ref().unwrap();
        assert_eq!((cmd.item.as_str(), cmd.kind, cmd.phase, cmd.status.as_deref()), ("c1", "command", "completed", Some("failed")));
        assert_eq!(cmd.detail["output"], "FAIL a\n"); // plain text, as live
        assert_eq!(cmd.detail["exitCode"], 3);
        assert_eq!(h.items[2].step.as_ref().unwrap().detail["changes"][0]["kind"], "update");
        let wire = serde_json::to_value(&h).unwrap();
        assert_eq!(wire["items"][0], json!({ "kind": "user", "text": "run the tests" }), "no step key on a message");
        assert_eq!(wire["items"][1]["step"]["kind"], "command");
    }

    /// S10: a long history sends the newest steps' output and diffs; older steps keep their line only
    #[test]
    fn a_long_history_keeps_the_newest_steps_output_within_its_budget() {
        let step = |id: &str, out: &str| HistoryItem { kind: "step", text: String::new(), step: crate::workspace::Activity::read(&json!({
            "method": "item/completed", "params": { "item": { "type": "commandExecution", "id": id, "command": "x", "status": "completed", "exitCode": 0, "aggregatedOutput": out } } })) };
        let diff = |id: &str| HistoryItem { kind: "step", text: String::new(), step: crate::workspace::Activity::read(&json!({
            "method": "item/completed", "params": { "item": { "type": "fileChange", "id": id, "status": "completed", "changes": [{ "path": "/p/a", "kind": { "type": "add" }, "diff": "y".repeat(40) }] } } })) };
        // newest first, as the pages come
        let mut turns = vec![
            HistoryTurn { status: "completed".into(), items: vec![step("new", &"n".repeat(60))] },
            HistoryTurn { status: "completed".into(), items: vec![diff("old-diff"), step("old", &"o".repeat(60))] },
            HistoryTurn { status: "completed".into(), items: vec![diff("oldest-diff"), step("empty", "")] },
        ];
        trim_steps(&mut turns, 100);
        let d = |t: usize, i: usize| turns[t].items[i].step.as_ref().unwrap().detail.clone();
        assert_eq!((d(0, 0)["output"].as_str().unwrap().len(), d(0, 0)["outputCut"].clone()), (60, json!(false)));
        assert_eq!((d(1, 1)["output"].clone(), d(1, 1)["outputCut"].clone()), (json!(""), json!(true)), "60 + 60 > 100: the older loses its output");
        // it would fit (60 + 40), but a newer step was cut: older ones are cut too, the newest kept (Tester #80)
        assert_eq!((d(1, 0)["changes"][0]["diff"].clone(), d(1, 0)["diffsCut"].clone()), (json!(""), json!(true)));
        assert_eq!((d(2, 0)["changes"][0]["diff"].clone(), d(2, 0)["diffsCut"].clone()), (json!(""), json!(true)));
        assert_eq!((d(2, 1)["output"].clone(), d(2, 1)["outputCut"].clone()), (json!(""), json!(false)), "nothing to cut: still No output");
        assert_eq!(d(2, 0)["changes"][0]["path"], "/p/a", "its file is still named");
        assert_eq!(turns[1].items.len(), 2, "every line stays");
    }

    #[test]
    fn steers_come_back_as_steers_in_the_history() {
        let (fake, data) = (HubFake::new("ok", (0, 0), &[]), Data::new());
        let hub = Arc::new(hub(&fake, &data));
        let chat = Arc::new(hub.new_chat(SHORT).unwrap());
        let id = chat.thread_id().to_owned();
        let turn = { let c = chat.clone(); std::thread::spawn(move || c.send_turn(1, "slow question", SHORT, |_| {})) };
        let until = Instant::now() + SHORT;
        while !chat.running() || chat.turns.state.lock().unwrap().id.is_none() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(chat.steer(1, "and this", SHORT).unwrap().turn, 1);
        turn.join().unwrap().unwrap();
        drop(chat);
        let hub = Arc::into_inner(hub).unwrap();
        let hub = hub_reopen(&fake, &data, hub);
        let (_, history) = hub.open_chat(&id, SHORT).unwrap();
        let kinds: Vec<(&str, &str)> = history[0].items.iter().map(|i| (i.kind, i.text.as_str())).collect();
        assert_eq!(kinds[..2], [("user", "slow question"), ("steer", "and this")]);
        assert_eq!(kinds[2].0, "answer");
    }

    #[test]
    fn codex_dying_ends_every_running_chat_and_a_new_hub_opens_them_again() {
        let (fake, data) = (HubFake::new("ok", (0, 0), &[]), Data::new());
        let hub = hub(&fake, &data);
        let (a, b) = (Arc::new(hub.new_chat(SHORT).unwrap()), Arc::new(hub.new_chat(SHORT).unwrap()));
        let ta = { let a = a.clone(); std::thread::spawn(move || a.send_turn(1, "slow one", SHORT, |_| {})) };
        let tb = { let b = b.clone(); std::thread::spawn(move || b.send_turn(1, "crash now", SHORT, |_| {})) };
        assert_eq!(ta.join().unwrap(), Err(CodexError::ProcessDied));
        assert_eq!(tb.join().unwrap(), Err(CodexError::ProcessDied));
        assert!(!hub.alive() && !a.alive() && !b.alive());
        // closed until it is opened in a new hub (the screen reads `closed` it did not cause as process_died)
        assert_eq!(a.send("again", SHORT, |_| {}), Err(CodexError::Closed));
        let ids = (a.thread_id().to_owned(), b.thread_id().to_owned());
        drop((a, b));
        let hub = hub_reopen(&fake, &data, hub);
        for id in [&ids.0, &ids.1] {
            let (chat, history) = hub.open_chat(id, SHORT).unwrap();
            let last = history.last().unwrap();
            assert_eq!((last.status.as_str(), last.items.len()), ("interrupted", 1), "only the question was saved");
            assert!(chat.send("after the restart", SHORT, |_| {}).is_ok());
        }
        fake.assert_no_process_but_one();
    }
}
