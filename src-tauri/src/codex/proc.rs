//! The `codex app-server` process: its lanes, its reader, the replies it waits for, and killing it.

use super::*;

/// Answers server requests of one app-server ([`Conversation::replier`]); nothing once it has gone
#[derive(Clone)]
pub struct Replier(pub(super) Answerer);

/// Tests: the `(id, result)` pairs a [`Replier::kept`] was given
#[cfg(test)]
pub type Kept = Arc<Mutex<Vec<(Value, Value)>>>;

#[derive(Clone)]
pub(super) enum Answerer {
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

pub(super) fn interrupt_on(proc: &Proc, thread: &str, turn_id: &str) {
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
pub(super) fn cut_off(proc: &Proc, shared: bool, thread: &str, generation: u64) {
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
pub(super) fn kill_and_reap(child: &std::sync::Mutex<Child>) {
    if let Ok(mut child) = child.lock() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// What ends a search that runs inside [`StartHandle::spawn`] (looking for a working node): the start was
/// cancelled, or its deadline came. [`StartHandle::spawn`] holds the handle's lock while it runs, so the search
/// cannot ask the lock; it reads the flag [`StartHandle::cancel`] sets first.
#[derive(Clone, Copy, Default)]
pub(crate) struct Abort<'a> {
    cancelled: Option<&'a std::sync::atomic::AtomicBool>,
    deadline: Option<Instant>,
    /// Nodes that did not start, shared by the starts of one chat
    rejected: Option<&'a Mutex<std::collections::HashSet<PathBuf>>>,
}

impl Abort<'_> {
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn rejected(&self) -> Option<&Mutex<std::collections::HashSet<PathBuf>>> {
        self.rejected
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancelled.is_some_and(|flag| flag.load(SeqCst))
    }

    pub(crate) fn hit(&self) -> bool {
        self.cancelled() || self.deadline.is_some_and(|deadline| Instant::now() >= deadline)
    }

    /// Why a search that came back empty because it was stopped did not find Codex
    pub(crate) fn error(&self) -> Option<CodexError> {
        if self.cancelled() {
            Some(CodexError::Closed)
        } else if self.hit() {
            Some(CodexError::Timeout)
        } else {
            None
        }
    }
}

/// Cancels a [`Conversation::start_cancellable`] from another thread.
#[derive(Default)]
pub struct StartHandle {
    /// (cancelled, the process being started)
    pub(super) state: std::sync::Mutex<(bool, Option<Arc<std::sync::Mutex<Child>>>)>,
    /// Set by `cancel` before it takes the lock, so a start that holds the lock sees it
    flag: std::sync::atomic::AtomicBool,
    /// Nodes that did not start during this chat start (see `Abort`)
    rejected: std::sync::Mutex<std::collections::HashSet<PathBuf>>,
}

impl StartHandle {
    /// Kills and reaps the process the start is using now, and any it would start later.
    pub fn cancel(&self) {
        self.flag.store(true, SeqCst);
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        if let Some(child) = state.1.take() {
            kill_and_reap(&child);
        }
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.flag.load(SeqCst)
    }

    /// For a search inside [`StartHandle::spawn`]: stops when this start is cancelled or `deadline` comes.
    pub(crate) fn abort(&self, deadline: Instant) -> Abort<'_> {
        Abort { cancelled: Some(&self.flag), deadline: Some(deadline), rejected: Some(&self.rejected) }
    }

    /// Starts a process unless the start was cancelled, and registers it. The lock is held from the check to
    /// the registration, so once `cancel` has returned no process of this start runs, now or later.
    pub(crate) fn spawn(&self, start: impl FnOnce() -> Result<Proc, CodexError>) -> Result<Proc, CodexError> {
        let mut state = self.state.lock().unwrap();
        if state.0 || self.flag.load(SeqCst) {
            return Err(CodexError::Closed);
        }
        let proc = start()?;
        state.1 = Some(proc.child.clone());
        Ok(proc)
    }
}

/// Request id → the caller waiting for that reply
pub(super) type Replies = Arc<Mutex<HashMap<u64, Sender<Value>>>>;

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

/// Thread id → (registration number, the sender of that thread's lane, S28: the chat's memory tools when it has them: the reader
/// taints it by what the thread's stream shows)
pub(super) type Lanes = Arc<Mutex<HashMap<String, (u64, Sender<Value>, Option<Arc<MemoryHost>>)>>>;

/// S28 (Security I59): the longest line the reader keeps, in bytes. A longer one is skipped to its end, so no message can make the app hold
/// more than this. The model cannot make one this long (its output is far shorter); one that is is taken as outside content.
pub(super) const MAX_LINE: usize = 16 * 1024 * 1024;

/// The next line of `r` (without its newline), at most `cap` bytes: `None` at the end, `Some(None)` for a line that was longer
/// (skipped to its end, nothing of it kept)
pub(super) fn read_capped(r: &mut impl BufRead, cap: usize) -> std::io::Result<Option<Option<Vec<u8>>>> {
    let (mut line, mut over, mut any) = (Vec::new(), false, false);
    loop {
        let buf = r.fill_buf()?;
        if buf.is_empty() {
            return Ok(any.then(|| (!over).then_some(line))); // an end with no newline: the last line
        }
        any = true;
        let (take, done) = buf.iter().position(|b| *b == b'\n').map_or((buf.len(), false), |i| (i + 1, true));
        if !over {
            if line.len() + take > cap {
                (over, line) = (true, Vec::new());
            } else {
                line.extend_from_slice(&buf[..take]);
            }
        }
        r.consume(take);
        if done {
            return Ok(Some((!over).then_some(line)));
        }
    }
}

/// One app-server process. Its reader thread routes every line:
/// - a reply → the caller waiting for that request id
/// - a notification with a `threadId` → that thread's [`Lane`]
/// - an approval or other server request → declined at once
/// - anything else is dropped (account notices, threads nobody here has open)
///
/// When the process ends, every waiting caller and every lane sees its channel close.
pub(crate) struct Proc {
    pub(super) child: Arc<std::sync::Mutex<Child>>,
    /// An S10 folder process: the chat's folder. Its commands' process groups are killed on Stop, release and quit,
    /// and its approval requests go to the turn that is running (see the reader in [`Proc::spawn_with`])
    pub(super) folder: Option<PathBuf>,
    /// An S10 folder process: every process it started (`crate::workspace::track_children`); a command's group id
    /// is one of them, so these say which groups are this chat's (see [`Proc::command_groups`])
    pub(super) groups: Arc<Mutex<std::collections::HashSet<libc::pid_t>>>,
    /// An S10 folder process: held while Codex is paused; true once it is closing (paused for good)
    pub(super) pause: Mutex<bool>,
    /// Signals sent to Codex itself (tests)
    #[cfg(test)]
    pub(super) signals: AtomicU64,
    /// Lines for the writer thread; taking it out closes Codex's stdin (no other copy exists)
    pub(super) writer: Arc<Mutex<Option<Sender<String>>>>,
    /// Successful sign-in is valid for the lifetime of this text-only process. Failed reads can be retried.
    account: Mutex<AccountState>,
    account_changed: Condvar,
    pub(super) ids: AtomicU64,
    pub(super) replies: Replies,
    pub(super) lanes: Lanes,
    /// Set by the reader thread when the process's output ends, before it clears `replies` and `lanes`
    pub(super) dead: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Default, PartialEq)]
enum AccountState {
    #[default]
    Unknown,
    Reading,
    SignedOut,
    Confirmed,
}

impl Proc {
    pub(super) fn spawn(program: &str, cwd: &Path, user_mcp: &[String], abort: Abort) -> Result<Self, CodexError> {
        Self::spawn_with(program, cwd, safe_args(user_mcp), None, abort)
    }

    /// Starts `program` with `args` in `cwd`. macOS resolves the app's Codex and uses a restricted environment.
    /// A folder process keeps the S10 environment, plus package metadata for a native npm launch.
    /// `abort` ends the search for Codex's node (macOS) when the start is cancelled or its deadline comes.
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    pub(crate) fn spawn_with(program: &str, cwd: &Path, args: Vec<String>, folder: Option<(&Path, &[(String, String)])>, abort: Abort) -> Result<Self, CodexError> {
        let mut command = Command::new(program);
        if let Some((_, vars)) = folder {
            command.env_clear().envs(vars.iter().map(|(k, v)| (k, v)));
        }
        #[cfg(target_os = "macos")]
        if program == "codex" {
            command = crate::codex::launch::local(abort)
                .ok_or_else(|| abort.error().unwrap_or(CodexError::NotInstalled))?
                .command(folder.map(|(_, vars)| vars));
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
            let mut stdout = BufReader::new(stdout);
            while let Ok(Some(line)) = read_capped(&mut stdout, MAX_LINE) {
                let Some(line) = line else {
                    // S28 (I59): too long to keep: it may have been any item, so every chat with the memory tools is tainted
                    for host in to_lanes.lock().unwrap().values().filter_map(|l| l.2.clone()) {
                        host.unread();
                    }
                    continue;
                };
                let Ok(value) = serde_json::from_slice::<Value>(&line) else { continue };
                match (value.get("id"), value.get("method").and_then(Value::as_str)) {
                    // S10: a request the owner may answer goes to its thread's running turn (which answers it)
                    (Some(_), Some(method)) if forwards && forwarded(method, &value["params"]) && {
                        let lane = value["params"]["threadId"].as_str().and_then(|t| to_lanes.lock().unwrap().get(t).map(|l| l.1.clone()));
                        lane.is_some_and(|lane| lane.send(value.clone()).is_ok())
                    } => {}
                    // S28: a memory tool call goes to its thread's running turn (which answers it, G1-G7), in a hub and in a folder process alike
                    // (a chat of either with no memory tools declines it there); a call with no lane is declined below
                    (Some(_), Some("item/tool/call")) if {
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
                    (None, Some(method)) => {
                        let thread = value["params"]["threadId"].as_str().or_else(|| value["params"]["thread"]["id"].as_str());
                        let route = thread.and_then(|t| {
                            let lanes = to_lanes.lock().unwrap();
                            lanes.get(t).or_else(|| lanes.get(super::once::STRAYS)).map(|l| (l.1.clone(), l.2.clone())) // S34
                        });
                        if let Some((lane, host)) = route {
                            // S28 (G5): what the thread's stream shows is seen here, for every turn and whether or not anyone reads the lane
                            if let (Some(host), "item/started" | "item/completed") = (host, method) {
                                host.watch(&value["params"]["item"]);
                            }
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
        Ok(Self { child, folder: folder.map(|(f, _)| f.to_owned()), groups, pause: Mutex::new(false), #[cfg(test)] signals: AtomicU64::new(0), writer, account: Mutex::default(), account_changed: Condvar::new(), ids: AtomicU64::new(0), replies, lanes, dead })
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
    pub(super) fn pause_and_term(&self) -> Vec<libc::pid_t> {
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
    pub(super) fn signal(&self, signal: libc::c_int) {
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

    /// Starts an app-server in `cwd` and checks its version and effective config. If the user's Codex
    /// config would start MCP servers, it starts again with each one turned off (an empty `mcp_servers` override does
    /// not remove them; MCP servers only start with a turn, so none ran).
    pub(super) fn open(program: &str, cwd: &Path, deadline: Instant, handle: &StartHandle) -> Result<Self, CodexError> {
        Self::open_with(program, cwd, deadline, handle, &initialize_params())
    }

    /// [`Proc::open`] with other `initialize` params (S28: a hub with the memory tools opts into the experimental API, which `dynamicTools` needs)
    pub(super) fn open_with(program: &str, cwd: &Path, deadline: Instant, handle: &StartHandle, init: &Value) -> Result<Self, CodexError> {
        Self::open_args(program, cwd, deadline, handle, init, safe_args)
    }

    /// [`Proc::open_with`] with other command-line settings: `args` gets the MCP servers to turn off
    pub(super) fn open_args(program: &str, cwd: &Path, deadline: Instant, handle: &StartHandle, init: &Value, args: fn(&[String]) -> Vec<String>) -> Result<Self, CodexError> {
        let start = |off: &[String]| handle.spawn(|| Self::spawn_with(program, cwd, args(off), None, handle.abort(deadline)));
        let proc = start(&[])?;
        proc.handshake_with(init.clone(), deadline, false)?;
        let user_mcp = proc.read_config(cwd, deadline)?;
        if user_mcp.is_empty() {
            return Ok(proc);
        }
        // a name we cannot write as a plain `-c` key would make Codex reject the flag: stop with a clear error instead
        if !user_mcp.iter().all(|n| n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')) {
            return Err(CodexError::Unsafe("an MCP server name in the Codex config cannot be turned off from the command line"));
        }
        drop(proc); // stopped before the next one starts
        let proc = start(&user_mcp)?;
        proc.handshake_with(init.clone(), deadline, false)?;
        if !proc.read_config(cwd, deadline)?.is_empty() {
            return Err(CodexError::Unsafe("an MCP server from the Codex config could not be turned off"));
        }
        Ok(proc)
    }

    pub(crate) fn alive(&self) -> bool {
        !self.dead.load(SeqCst) && matches!(self.child.lock().map(|mut c| c.try_wait()), Ok(Ok(None)))
    }

    pub(super) fn next_id(&self) -> u64 {
        self.ids.fetch_add(1, SeqCst) + 1
    }

    pub(super) fn send(&self, msg: &Value) -> Result<(), CodexError> {
        let writer = self.writer.lock().unwrap();
        let writer = writer.as_ref().ok_or(CodexError::ProcessDied)?;
        writer.send(format!("{msg}\n")).map_err(|_| CodexError::ProcessDied)
    }

    /// The channel the reply to request `id` will come on; `None` when the process has already gone
    pub(super) fn register(&self, id: u64) -> Option<Receiver<Value>> {
        let (tx, rx) = mpsc::channel();
        self.replies.lock().unwrap().insert(id, tx);
        // after the insert: if the reader ended before it, `dead` is already set; if after, it cleared our entry
        if self.dead.load(SeqCst) {
            self.unregister(id);
            return None;
        }
        Some(rx)
    }

    pub(super) fn unregister(&self, id: u64) {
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
    pub(super) fn request_until(&self, method: &'static str, params: Value, until: &dyn Fn() -> Option<Instant>) -> Result<Value, CodexError> {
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

    /// initialize (with `params`) + version check + initialized. The config probe never needs an account. An S10 folder process opts into
    /// the experimental API (its thread replies report the active permission profile only then), and so does an S28 hub with the memory tools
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
        Self::account_result(self.request("account/read", json!({}), deadline)?)
    }

    fn account_result(account: Value) -> Result<(), CodexError> {
        if account["account"].is_null() && account["requiresOpenaiAuth"] != json!(false) {
            return Err(CodexError::NotSignedIn);
        }
        Ok(())
    }

    pub(super) fn signed_out(&self) -> bool {
        *self.account.lock().unwrap() == AccountState::SignedOut
    }

    pub(super) fn check_account(&self, deadline: Instant) -> Result<(), CodexError> {
        self.check_account_until(|| Ok(deadline))
    }

    /// The pane checks in the background. An immediate Send shares the successful check but can still stop
    /// or time out independently. Codex caches a missing login until it restarts.
    pub(super) fn check_account_until(&self, until: impl Fn() -> Result<Instant, CodexError>) -> Result<(), CodexError> {
        let mut state = self.account.lock().unwrap();
        while *state == AccountState::Reading {
            let left = until()?.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
            state = self.account_changed.wait_timeout(state, left.min(TICK)).unwrap().0;
        }
        until()?;
        match *state {
            AccountState::Confirmed => return Ok(()),
            AccountState::SignedOut => return Err(CodexError::NotSignedIn),
            _ => {}
        }
        *state = AccountState::Reading;
        drop(state);
        let result = self.request_until("account/read", json!({}), &|| until().ok().filter(|d| *d > Instant::now()))
            .and_then(Self::account_result);
        *self.account.lock().unwrap() = match result {
            Ok(()) => AccountState::Confirmed,
            Err(CodexError::NotSignedIn) => AccountState::SignedOut,
            Err(_) => AccountState::Unknown,
        };
        self.account_changed.notify_all();
        // request_until uses Timeout for a cancelled wait; return the turn's own Stop/close outcome.
        until()?;
        result
    }

    /// When a server rejects opening a thread before the pane can check its account, preserve the login error.
    pub(super) fn open_error(&self, error: CodexError, deadline: Instant) -> CodexError {
        if matches!(error, CodexError::Rpc { .. } | CodexError::NotOurs) && self.check_account(deadline) == Err(CodexError::NotSignedIn) {
            return CodexError::NotSignedIn;
        }
        error
    }

    /// The effective config as seen from `cwd`, checked; returns the MCP servers that are still on.
    pub(super) fn read_config(&self, cwd: &Path, deadline: Instant) -> Result<Vec<String>, CodexError> {
        let read = self.request("config/read", config_read_params(cwd), deadline)?;
        check_config(&read)
    }

    /// Routes `thread_id`'s notifications to a new lane (replacing an older lane of the same thread)
    pub(crate) fn lane(&self, thread_id: &str) -> Result<Lane, CodexError> {
        self.lane_with(thread_id, None)
    }

    /// [`Proc::lane`] for a chat with the memory tools (`host`): the reader taints it by what the thread's stream shows
    pub(crate) fn lane_with(&self, thread_id: &str, host: Option<Arc<MemoryHost>>) -> Result<Lane, CodexError> {
        static GEN: AtomicU64 = AtomicU64::new(0);
        let generation = GEN.fetch_add(1, SeqCst);
        let (tx, lines) = mpsc::channel();
        self.lanes.lock().unwrap().insert(thread_id.to_owned(), (generation, tx, host));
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
    pub(super) lines: Receiver<Value>,
    pub(super) thread: String,
    pub(super) generation: u64,
    pub(super) lanes: Lanes,
}

impl Lane {
    pub(super) fn next(&mut self, deadline: Instant) -> Result<Value, CodexError> {
        recv(&self.lines, deadline)
    }

    /// Waits for turn `turn_id` to finish, passing its answer pieces on; the answer is the turn's agent messages
    /// in order (one, or more after a steer). `on_shown` gets the client id of each steer Codex shows in the turn.
    /// Events of other turns (a stopped or timed-out one finishing late) are skipped.
    /// `until` gives the deadline each time (it may move), or `None` once it has passed. One call per turn: its
    /// answer is gathered in one place.
    pub(super) fn answer(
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
                    if ["commandExecution", "fileChange", "webSearch", "mcpToolCall", "contextCompaction"].contains(&params["item"]["type"].as_str().unwrap_or("")) =>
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

    /// S19: after `thread/compact/start` was accepted: reads the turn Codex starts for the compaction (its answer has no
    /// turn id, so the id is the first `turn/started`, passed to `known`) until it ends. `on_msg` gets each other
    /// message of that turn (the compaction item, the new token count). Every server request is passed to `on_request` (none is expected).
    pub(super) fn compaction(
        &mut self,
        until: &dyn Fn() -> Option<Instant>,
        known: &mut impl FnMut(&str),
        on_msg: &mut impl FnMut(&Value),
        on_request: &mut impl FnMut(&Value, bool),
    ) -> Result<(), CodexError> {
        let mut turn_id: Option<String> = None;
        let start_by = Instant::now() + COMPACT_START_WAIT;
        loop {
            if turn_id.is_none() && Instant::now() >= start_by {
                return Err(CodexError::CompactionNotStarted); // not a hung turn: nothing to end, and the shared process is left alone
            }
            let deadline = until().ok_or(CodexError::Timeout)?;
            let msg = match self.next(deadline.min(Instant::now() + TICK)) {
                Err(CodexError::Timeout) => continue,
                other => other?,
            };
            if msg.get("id").is_some() {
                on_request(&msg, false);
                continue;
            }
            let params = &msg["params"];
            if turn_id.is_none() && msg["method"] == "turn/started" {
                if let Some(id) = params["turn"]["id"].as_str() {
                    known(id);
                    turn_id = Some(id.to_owned());
                }
                continue;
            }
            let ours = turn_id.as_deref().is_some_and(|id| params["turnId"] == id || params["turn"]["id"] == id);
            if ours {
                on_msg(&msg);
            }
            match msg["method"].as_str() {
                Some("turn/completed") if ours => {
                    return match params["turn"]["status"].as_str() {
                        Some("completed") => Ok(()),
                        Some("interrupted") => Err(CodexError::Stopped),
                        _ => Err(CodexError::TurnFailed { reason: code_word(&params["turn"]["error"]["codexErrorInfo"]).unwrap_or_else(|| "unknown".into()) }),
                    };
                }
                _ => {}
            }
        }
    }

    /// After an interrupt: true when Codex confirms turn `turn_id` ended before `deadline`. `decline` answers any
    /// request that still comes.
    pub(super) fn ended(&mut self, turn_id: &str, deadline: Instant, decline: &mut impl FnMut(&Value, bool)) -> bool {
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
pub(super) fn recv(lines: &Receiver<Value>, deadline: Instant) -> Result<Value, CodexError> {
    let wait = deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
    lines.recv_timeout(wait).map_err(|e| match e {
        RecvTimeoutError::Timeout => CodexError::Timeout,
        RecvTimeoutError::Disconnected => CodexError::ProcessDied,
    })
}
