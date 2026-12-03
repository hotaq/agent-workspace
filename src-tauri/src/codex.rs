//! Talks to `codex app-server` (JSON-RPC, one JSON object per line on stdin/stdout).
//!
//! Message shapes follow the schema that `codex app-server generate-json-schema` prints for
//! Codex [`CODEX_VERSION`]; the files we use are in `codex-schema/0.169.0/` and the tests check
//! every request against them.
//!
//! Safety: Codex runs in a private empty folder with a read-only sandbox and approval policy `never`.
//! Its hooks and its shell, exec, code-mode, shell-snapshot, browser, computer-use, image, plugin,
//! app and web-search tools are off, and every MCP server from the user's Codex config is turned
//! off; the effective config is read back and checked before a thread starts. Any approval request
//! that still arrives is declined. The sign-in stays with Codex: this module never reads or writes
//! its auth files, never reads its stderr, and never puts text from Codex into an error.

use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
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
}

impl std::fmt::Display for CodexError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::NotInstalled => write!(f, "Codex is not installed (could not start `codex app-server`)"),
            Self::NotSignedIn => write!(f, "Codex is not signed in: run `codex login` once"),
            Self::WrongVersion { found } => write!(
                f,
                "Codex {found} is installed, but agent-workspace was written for Codex {CODEX_VERSION}; install {CODEX_VERSION} or update the app"
            ),
            Self::TextTooLong => write!(f, "the message is longer than {MAX_TEXT_BYTES} bytes"),
            Self::ProcessDied => write!(f, "Codex stopped before it answered"),
            Self::Timeout => write!(f, "Codex did not answer in time"),
            Self::Stopped => write!(f, "the answer was stopped"),
            Self::Busy => write!(f, "Codex is still answering the last message"),
            Self::Closed => write!(f, "the conversation is closed"),
            Self::NotRunning => write!(f, "Codex is not answering a message now"),
            Self::Stopping => write!(f, "the answer is being stopped"),
            Self::TurnFailed { reason } => write!(f, "Codex could not answer ({reason})"),
            Self::Rpc { method, code } => write!(f, "Codex refused `{method}` (error {code})"),
            Self::Unsafe(what) => write!(f, "stopped before asking Codex: {what}"),
            Self::Protocol(what) => write!(f, "unexpected reply from Codex: {what}"),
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
            Self::Busy => "busy",
            Self::Closed => "closed",
            Self::NotRunning => "not_running",
            Self::Stopping => "stopping",
            Self::TurnFailed { .. } => "turn_failed",
            Self::Rpc { .. } => "rpc",
            Self::Unsafe(_) => "unsafe",
            Self::Protocol(_) => "protocol",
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

/// One app-server and one thread for many turns. One turn at a time; [`Conversation::stop`] and
/// [`Conversation::close`] may be called from other threads while a turn runs. Dropping it stops the process.
pub struct Conversation {
    // field order = drop order: our copy of the writer goes first so the server's drop closes stdin at once,
    // and the server stops before its folder is removed
    writer: Sender<String>,
    server: std::sync::Mutex<Server>,
    child: Arc<std::sync::Mutex<Child>>,
    ids: Arc<AtomicU64>,
    /// Replies to requests sent in the middle of a turn (`turn/steer`), handed over by the reader thread
    replies: Replies,
    thread_id: String,
    /// Starting, ending, stopping and closing a turn all change this under its one lock
    turn: Arc<std::sync::Mutex<TurnState>>,
    /// Signalled whenever `turn` changes in a way a waiting steer cares about
    changed: Arc<Condvar>,
    _dir: WorkDir,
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
        // Learn which MCP servers the user's Codex config would start; if any, start again with each one turned off
        // (an empty `mcp_servers` override does not remove them). MCP servers only start with a turn, so none run here.
        let mut server = handle.spawn(|| Server::start(program, &dir.0, &[]))?;
        server.handshake(deadline)?;
        let user_mcp = server.read_config(&dir.0, deadline)?;
        if !user_mcp.is_empty() {
            // a name we cannot write as a plain `-c` key would make Codex reject the flag: stop with a clear error instead
            if !user_mcp.iter().all(|n| n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')) {
                return Err(CodexError::Unsafe("an MCP server name in the Codex config cannot be turned off from the command line"));
            }
            drop(server); // stopped before the next one starts
            server = handle.spawn(|| Server::start(program, &dir.0, &user_mcp))?;
            server.handshake(deadline)?;
            if !server.read_config(&dir.0, deadline)?.is_empty() {
                return Err(CodexError::Unsafe("an MCP server from the Codex config could not be turned off"));
            }
        }
        let thread = server.request("thread/start", thread_start_params(&dir.0), deadline)?;
        let thread_id = thread["thread"]["id"].as_str().ok_or(CodexError::Protocol("thread/start without thread.id"))?.to_owned();
        Ok(Self {
            child: server.child.clone(),
            writer: server.writer.clone().ok_or(CodexError::ProcessDied)?,
            ids: server.ids.clone(),
            replies: server.replies.clone(),
            server: std::sync::Mutex::new(server),
            thread_id,
            turn: Arc::default(),
            changed: Arc::default(),
            _dir: dir,
        })
    }

    /// Sends one message in this thread; `on_piece` gets the answer as it streams in, and the full answer
    /// (the turn's last agent message) is returned at the end.
    pub fn send(&self, text: &str, timeout: Duration, on_piece: impl FnMut(&Piece)) -> Result<String, CodexError> {
        self.send_turn(0, text, timeout, on_piece).map(|mut parts| parts.pop().unwrap_or_default())
    }

    /// [`Conversation::send`] that returns every agent message of the turn, in order (a steer starts a new one).
    /// `label` is the caller's number for this turn; [`Conversation::steer`] returns it.
    pub fn send_turn(&self, label: u64, text: &str, timeout: Duration, mut on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        {
            let mut turn = self.turn.lock().unwrap();
            if turn.closed {
                return Err(CodexError::Closed);
            }
            if turn.running != 0 {
                return Err(CodexError::Busy);
            }
            turn.count += 1;
            turn.running = turn.count;
            turn.label = label;
            turn.id = None;
            turn.stop_asked = false;
        }
        let _idle = EndTurnOnDrop(&self.turn, &self.changed);
        let deadline = Instant::now() + timeout;
        let mut server = self.server.lock().map_err(|_| CodexError::Closed)?;
        let result = (|| {
            let started = server.request("turn/start", turn_start_params(&self.thread_id, text), deadline)?;
            let turn_id = started["turn"]["id"].as_str().ok_or(CodexError::Protocol("turn/start without turn.id"))?.to_owned();
            let mut turn = self.turn.lock().unwrap();
            turn.id = Some(turn_id.clone());
            if turn.stop_asked {
                self.interrupt(&turn_id); // stop came while turn/start was on its way
            }
            drop(turn);
            self.changed.notify_all(); // a steer may be waiting for the id
            let mut shown = |client_id: &str, after: usize| {
                self.turn.lock().unwrap().shown.insert(client_id.to_owned(), after);
                self.changed.notify_all();
            };
            server.answer(&turn_id, deadline, &mut on_piece, &mut shown)
        })();
        let turn_id = self.turn.lock().unwrap().id.take();
        // Is the turn known to be over? If not, Codex may still be working on it: close the process.
        let over = match (&result, &turn_id) {
            (Ok(_) | Err(CodexError::Stopped | CodexError::TurnFailed { .. } | CodexError::Rpc { .. }), _) => true,
            (Err(CodexError::Protocol(_)), Some(_)) => true, // the turn finished, without an answer
            (Err(CodexError::Timeout), Some(turn_id)) => {
                self.interrupt(turn_id);
                server.ended(turn_id, Instant::now() + STOP_GRACE)
            }
            _ => false, // no turn id yet (turn/start may have arrived), or the process failed
        };
        let result = match result {
            Err(_) if self.turn.lock().unwrap().closed => Err(CodexError::Closed),
            other => other,
        };
        if !over {
            self.close();
        }
        result
    }

    /// Ends the running turn soon (its `send` returns [`CodexError::Stopped`]); the conversation stays usable.
    /// If Codex does not end the turn within 1 s, the process is closed (that `send` returns [`CodexError::Closed`]).
    /// Does nothing when no turn is running.
    pub fn stop(&self) {
        let mut turn = self.turn.lock().unwrap();
        if turn.running == 0 || turn.stop_asked {
            return; // nothing running, or this turn already has its timer
        }
        turn.stop_asked = true;
        if let Some(turn_id) = &turn.id {
            self.interrupt(turn_id); // the id of this very turn: read under the same lock
        }
        let number = turn.running;
        drop(turn);
        // If Codex does not end the turn soon (it hangs, or turn/start never answered), close the process,
        // so the chat is not left busy until the turn's own timeout. One timer per turn.
        let (state, changed, child) = (self.turn.clone(), self.changed.clone(), self.child.clone());
        std::thread::spawn(move || {
            std::thread::sleep(STOP_GRACE);
            let mut turn = state.lock().unwrap();
            // check and close under one lock: a next turn cannot start in between
            if turn.running == number {
                turn.closed = true;
                kill_and_reap(&child);
                changed.notify_all();
            }
        });
    }

    /// Stops the process now, even in the middle of a turn (that `send` returns [`CodexError::Closed`]).
    pub fn close(&self) {
        self.turn.lock().unwrap().closed = true;
        kill_and_reap(&self.child);
        self.changed.notify_all();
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
        let mut turn = self.turn.lock().unwrap();
        let number = turn.running;
        let turn_id = loop {
            if turn.closed {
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
            turn = self.changed.wait_timeout(turn, left).unwrap().0;
        };
        let label = turn.label;
        let id = self.ids.fetch_add(1, SeqCst) + 1;
        let client_id = format!("aw-steer-{id}"); // comes back as the clientId of the turn's new userMessage item
        let (tx, reply) = mpsc::channel();
        self.replies.lock().unwrap().insert(id, tx);
        let msg = json!({ "id": id, "method": "turn/steer", "params": turn_steer_params(&self.thread_id, &turn_id, text, &client_id) });
        if self.writer.send(format!("{msg}\n")).is_err() {
            self.replies.lock().unwrap().remove(&id);
            return Err(CodexError::ProcessDied);
        }
        drop(turn);
        let reply = match reply.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(reply) => reply,
            Err(RecvTimeoutError::Timeout) => {
                self.replies.lock().unwrap().remove(&id);
                return Err(CodexError::Timeout);
            }
            // the reader thread ended: the process is gone
            Err(RecvTimeoutError::Disconnected) => {
                return Err(if self.turn.lock().unwrap().closed { CodexError::Closed } else { CodexError::ProcessDied });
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
        let mut turn = self.turn.lock().unwrap();
        loop {
            if let Some(&after) = turn.shown.get(&client_id) {
                return Ok(Steered { turn: label, after });
            }
            if turn.closed {
                return Err(CodexError::Closed);
            }
            if turn.running != number {
                return Err(CodexError::NotRunning); // ended before Codex showed the steer: it was not used
            }
            let left = deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
            turn = self.changed.wait_timeout(turn, left).unwrap().0;
        }
    }

    fn interrupt(&self, turn_id: &str) {
        let id = self.ids.fetch_add(1, SeqCst) + 1;
        let msg = json!({ "id": id, "method": "turn/interrupt", "params": turn_interrupt_params(&self.thread_id, turn_id) });
        let _ = self.writer.send(format!("{msg}\n"));
    }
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

    fn cancelled(&self) -> bool {
        self.state.lock().unwrap().0
    }

    /// Starts a process unless the start was cancelled, and registers it. The lock is held from the check to
    /// the registration, so once `cancel` has returned no process of this start runs, now or later.
    fn spawn(&self, start: impl FnOnce() -> Result<Server, CodexError>) -> Result<Server, CodexError> {
        let mut state = self.state.lock().unwrap();
        if state.0 {
            return Err(CodexError::Closed);
        }
        let server = start()?;
        state.1 = Some(server.child.clone());
        Ok(server)
    }
}

/// The turn state of a [`Conversation`]
#[derive(Default)]
struct TurnState {
    /// Turns started so far
    count: u64,
    /// Number of the running turn, 0 when idle (one turn at a time)
    running: u64,
    /// The caller's number for the running turn ([`Conversation::send_turn`])
    label: u64,
    /// The running turn's id, once Codex has given it
    id: Option<String>,
    stop_asked: bool,
    closed: bool,
    /// Steers Codex has shown, by client id (each id is used once, so it is never cleared): how many agent
    /// messages of the turn had text before it
    shown: HashMap<String, usize>,
}

/// Marks the turn as ended when `send` returns, however it returns, and wakes any waiting steer.
struct EndTurnOnDrop<'a>(&'a std::sync::Mutex<TurnState>, &'a Condvar);

impl Drop for EndTurnOnDrop<'_> {
    fn drop(&mut self) {
        if let Ok(mut turn) = self.0.lock() {
            turn.running = 0;
            turn.id = None;
        }
        self.1.notify_all();
    }
}

/// Request id → the caller waiting for that reply
type Replies = Arc<Mutex<HashMap<u64, Sender<Value>>>>;

// ---- requests (shapes from codex-schema/0.169.0) ----

fn initialize_params() -> Value {
    json!({ "clientInfo": { "name": "agent-workspace", "version": env!("CARGO_PKG_VERSION") } })
}

fn config_read_params(cwd: &Path) -> Value {
    json!({ "cwd": cwd })
}

fn thread_start_params(cwd: &Path) -> Value {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    json!({
        "approvalPolicy": "never",
        "sandbox": "read-only",
        "ephemeral": true, // nothing saved in Codex's session history
        "cwd": cwd, // the same private folder the server runs in and the config was checked for
        // Codex has no tools here, so it can only know the time if we tell it
        "developerInstructions": format!("The current time is {} UTC.", utc(now)),
    })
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

fn turn_start_params(thread_id: &str, text: &str) -> Value {
    json!({ "threadId": thread_id, "input": [{ "type": "text", "text": text }] })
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

/// The reply to an approval request: always no. Requests we do not know get a JSON-RPC error.
fn decline(method: &str) -> Result<Value, &'static str> {
    match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => Ok(json!({ "decision": "decline" })),
        "applyPatchApproval" | "execCommandApproval" => {
            Ok(json!({ "decision": { "denied": { "rejection": "agent-workspace does not allow commands or file changes" } } }))
        }
        "mcpServer/elicitation/request" => Ok(json!({ "action": "decline" })),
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
struct WorkDir(PathBuf);

impl WorkDir {
    fn new() -> Result<Self, CodexError> {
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

// ---- one app-server process ----

struct Server {
    child: Arc<std::sync::Mutex<Child>>,
    /// Lines for the writer thread; dropping it closes Codex's stdin
    writer: Option<Sender<String>>,
    lines: Receiver<Value>,
    ids: Arc<AtomicU64>,
    /// Notifications that arrived while waiting for a response
    pending: VecDeque<Value>,
    /// Replies the reader thread hands straight to a waiting caller instead of `lines`
    replies: Replies,
}

impl Server {
    fn start(program: &str, cwd: &Path, user_mcp: &[String]) -> Result<Self, CodexError> {
        let mut child = Command::new(program)
            .args(safe_args(user_mcp))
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
        // can never block the caller past the deadline; Drop then kills it, which ends both threads.
        let stdout = child.stdout.take().expect("stdout is piped");
        let (tx, lines) = mpsc::channel();
        let replies: Replies = Arc::default();
        let routes = replies.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
                // a reply someone registered for (a steer): straight to it, even when no turn loop reads `lines`
                if value.get("method").is_none() {
                    let waiting = value.get("id").and_then(Value::as_u64).and_then(|id| routes.lock().unwrap().remove(&id));
                    if let Some(waiting) = waiting {
                        let _ = waiting.send(value);
                        continue;
                    }
                }
                if tx.send(value).is_err() {
                    break;
                }
            }
            routes.lock().unwrap().clear(); // the process is gone: waiting callers see the channel close
        });
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let (writer, to_write) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in to_write {
                if stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        let child = Arc::new(std::sync::Mutex::new(child));
        Ok(Self { child, writer: Some(writer), lines, ids: Arc::new(AtomicU64::new(0)), pending: VecDeque::new(), replies })
    }

    fn send(&mut self, msg: Value) -> Result<(), CodexError> {
        let writer = self.writer.as_ref().ok_or(CodexError::ProcessDied)?;
        writer.send(format!("{msg}\n")).map_err(|_| CodexError::ProcessDied)
    }

    /// The next message from the server; approval requests are answered (declined) on the way.
    fn next(&mut self, deadline: Instant) -> Result<Value, CodexError> {
        loop {
            let msg = recv(&self.lines, deadline)?;
            match (msg.get("id"), msg.get("method").and_then(Value::as_str)) {
                (Some(id), Some(method)) => {
                    let reply = match decline(method) {
                        Ok(result) => json!({ "id": id, "result": result }),
                        Err(why) => json!({ "id": id, "error": { "code": -32000, "message": why } }),
                    };
                    self.send(reply)?;
                }
                _ => return Ok(msg),
            }
        }
    }

    fn request(&mut self, method: &'static str, params: Value, deadline: Instant) -> Result<Value, CodexError> {
        let id = self.ids.fetch_add(1, SeqCst) + 1;
        self.send(json!({ "id": id, "method": method, "params": params }))?;
        loop {
            let msg = self.next(deadline)?;
            if msg.get("id").and_then(Value::as_u64) != Some(id) {
                self.pending.push_back(msg);
                continue;
            }
            if let Some(err) = msg.get("error") {
                return Err(CodexError::Rpc { method, code: err["code"].as_i64().unwrap_or(0) });
            }
            return msg.get("result").cloned().ok_or(CodexError::Protocol("response without a result"));
        }
    }

    /// initialize + version check + initialized + sign-in check
    fn handshake(&mut self, deadline: Instant) -> Result<(), CodexError> {
        let init = self.request("initialize", initialize_params(), deadline)?;
        let agent = init["userAgent"].as_str().ok_or(CodexError::Protocol("initialize without userAgent"))?;
        let found = version_in(agent);
        if found != CODEX_VERSION {
            return Err(CodexError::WrongVersion { found });
        }
        self.send(json!({ "method": "initialized" }))?;
        let account = self.request("account/read", json!({}), deadline)?;
        if account["account"].is_null() && account["requiresOpenaiAuth"] != json!(false) {
            return Err(CodexError::NotSignedIn);
        }
        Ok(())
    }

    /// The effective config as seen from `cwd`, checked; returns the MCP servers that are still on.
    fn read_config(&mut self, cwd: &Path, deadline: Instant) -> Result<Vec<String>, CodexError> {
        let read = self.request("config/read", config_read_params(cwd), deadline)?;
        check_config(&read)
    }

    /// Waits for turn `turn_id` to finish, passing its answer pieces on; the answer is the turn's agent messages
    /// in order (one, or more after a steer). `on_shown` gets the client id of each steer Codex shows in the turn.
    /// Events of other turns (a stopped or timed-out one finishing late) are skipped.
    fn answer(
        &mut self,
        turn_id: &str,
        deadline: Instant,
        on_piece: &mut impl FnMut(&Piece),
        on_shown: &mut impl FnMut(&str, usize),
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
            if Instant::now() >= deadline {
                return Err(CodexError::Timeout); // also when the queue below is never empty
            }
            let msg = match self.pending.pop_front() {
                Some(msg) => msg,
                None => self.next(deadline)?,
            };
            let params = &msg["params"];
            let this_turn = params["turnId"] == turn_id || params["turn"]["id"] == turn_id;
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

    /// After an interrupt: true when Codex confirms turn `turn_id` ended before `deadline`.
    fn ended(&mut self, turn_id: &str, deadline: Instant) -> bool {
        matches!(
            self.answer(turn_id, deadline, &mut |_| {}, &mut |_, _| {}),
            Ok(_) | Err(CodexError::Stopped | CodexError::TurnFailed { .. } | CodexError::Protocol(_))
        )
    }
}

/// One message from the reader thread, or `Timeout` once the deadline has passed, even when more messages
/// are waiting (`recv_timeout(0)` would still hand them out, so a Codex that never stops talking could run forever).
fn recv(lines: &Receiver<Value>, deadline: Instant) -> Result<Value, CodexError> {
    let wait = deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
    lines.recv_timeout(wait).map_err(|e| match e {
        RecvTimeoutError::Timeout => CodexError::Timeout,
        RecvTimeoutError::Disconnected => CodexError::ProcessDied,
    })
}

impl Drop for Server {
    /// Always stop the process: close stdin (the app-server exits on EOF), give it a moment, then kill it.
    fn drop(&mut self) {
        drop(self.writer.take());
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Fake;

    const SHORT: Duration = crate::testkit::SHORT;

    #[test]
    fn answers_and_declines_every_approval() {
        let fake = Fake::new("ok");
        // the command approval was declined and the unknown request got an error, not an answer
        assert_eq!(fake.ask(SHORT).unwrap(), "It is 12:00. command=decline other=error");
        fake.assert_none_running();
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
        chat.turn.lock().unwrap().stop_asked = true; // as if Stop was pressed and Codex has not ended the turn yet
        assert_eq!(chat.steer(1, "also this", SHORT), Err(CodexError::Stopping)); // never sent: the fake would accept it
        chat.turn.lock().unwrap().stop_asked = false;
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
        assert_eq!(chat.turn.lock().unwrap().running, 1); // still running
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
        assert!(chat.replies.lock().unwrap().is_empty()); // a reply that comes later goes nowhere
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
        fake.wait_until(|| chat.turn.lock().unwrap().running != 0);
        assert!(chat.turn.lock().unwrap().id.is_none());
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
        fake.wait_until(|| chat.turn.lock().unwrap().running != 0);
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
        assert_fits(&thread_start_params(Path::new("/tmp/x")), &schema("v2/ThreadStartParams.json"));
        assert_fits(&config_read_params(Path::new("/tmp/x")), &schema("v2/ConfigReadParams.json"));
        let turn = turn_start_params("t1", "hi");
        assert_fits(&turn, &schema("v2/TurnStartParams.json"));
        let text_input = &schema("v2/TurnStartParams.json")["definitions"]["UserInput"]["oneOf"][0];
        assert_fits(&turn["input"][0], text_input);
        let start = schema("v2/ThreadStartParams.json");
        assert!(enums(&start["definitions"]["SandboxMode"]).contains(&"read-only".into()));
        assert!(enums(&start["definitions"]["AskForApproval"]).contains(&"never".into()));
        assert_fits(&turn_interrupt_params("t1", "u1"), &schema("v2/TurnInterruptParams.json"));
        let steer = turn_steer_params("t1", "u1", "go left", "aw-steer-9");
        assert_fits(&steer, &schema("v2/TurnSteerParams.json"));
        assert_fits(&steer["input"][0], &schema("v2/TurnSteerParams.json")["definitions"]["UserInput"]["oneOf"][0]);
        for m in ["initialize", "account/read", "config/read", "thread/start", "turn/start", "turn/interrupt", "turn/steer"] {
            assert!(methods("ClientRequest.json").contains(&m.into()), "{m}");
        }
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
        // every other server request (permissions, tool calls, user input, auth refresh...) gets a JSON-RPC error
        assert!(decline("item/permissions/requestApproval").is_err() && decline("item/tool/call").is_err());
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
