//! Persistent transport of a Claude process: a text chat (no tools) or a read-only folder chat (S17).
use super::mcp;
use super::protocol::{Decoder, Message};
use super::servers;
use crate::codex::{CodexError, ContextUse};
use crate::workspace::Activity;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::process::{Child, ChildStdin};
use std::sync::mpsc::{self, Receiver};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

pub(super) type Group = Arc<Mutex<Option<libc::pid_t>>>;

/// What a card asks the owner
pub(super) enum Asking<'a> {
    /// `tool` writing `path`, with what it will put in the file
    Path { tool: &'a str, path: &'a std::path::Path, shown: crate::engine::approval::Shown },
    /// S27: one call of an MCP server of the owner's: the server and tool as Rust's own start list names them, and the raw arguments
    Mcp { server: &'a str, tool: &'a str, arguments: &'a str },
}

/// Shows the owner a card for what is asked; the receiver gets the answer (`true`: allowed). `None`: no card can be shown, so
/// the request is refused. The receiver closing without an answer is a refusal.
pub(super) type Asker<'a> = &'a mut dyn FnMut(Asking<'_>) -> Option<Receiver<bool>>;

/// What a Write or Edit will put in its file, from the very input the judge checked; `None` when the input does not say
/// it in text (then there is nothing to show, so nothing is asked)
fn shown_of(tool: &str, input: &serde_json::Value) -> Option<crate::engine::approval::Shown> {
    let text = |key: &str| input.get(key).and_then(|v| v.as_str()).map(str::to_owned);
    match tool {
        "Write" => Some(crate::engine::approval::Shown { old: None, new: text("content")?, all: false }),
        "Edit" => Some(crate::engine::approval::Shown {
            old: Some(text("old_string")?),
            new: text("new_string")?,
            all: input.get("replace_all").and_then(|v| v.as_bool()).unwrap_or(false),
        }),
        _ => None,
    }
}

/// The longest a card may hold a turn (the card's own timer is 300 s): a safety net, never the normal end of a wait
const ASK_LIMIT: Duration = Duration::from_secs(900);
/// The longest arguments of a memory tool call that are taken (the text is 500 characters at most)
const MAX_MEMORY_ARGUMENTS: usize = 8 * 1024;
/// The `tool_use_id`s of one process that are remembered, to refuse a second request for the same one
const USED_LIMIT: usize = 10_000;
/// The most time that the commands of one turn may run in all (each one is also capped at 600 s): once it is used the
/// next command is refused, Claude sees the error and the turn ends as any other
pub(super) const COMMAND_BUDGET: Duration = Duration::from_secs(30 * 60);

/// What a chat with commands on needs to run one command (S21): where the app keeps its data, which account, and the
/// process groups of the commands running now, which the session shares so that it can end them with the chat
pub(super) struct Commands {
    pub data: std::path::PathBuf,
    pub account: String,
    pub running: Arc<Mutex<Vec<libc::pid_t>>>,
    /// The most time that the commands of one turn may run in all
    pub budget: Duration,
}

impl Commands {
    /// Runs the call (already allowed, and its folder judged) and gives the text for Claude and whether it is an error.
    /// `item` is the row's id on the screen; `emit` gets the row's activity: started, pieces of output, the end.
    /// `left` is what is left of the turn's time for commands: the command's own time limit never goes past it, so the
    /// commands of a turn take at most the budget (and a second more, for the last one).
    #[cfg(any(target_os = "macos", test))]
    fn run(&self, item: &str, folder: &std::path::Path, cwd: &std::path::Path, call: &mcp::Call, left: Duration, stop: &AtomicBool, emit: &mut dyn FnMut(Activity)) -> (String, bool) {
        use crate::runtime::command::{self, not_run, Limits, Request};
        let shown_cwd = cwd.to_string_lossy().into_owned();
        let emit = std::cell::RefCell::new(emit);
        let (mut pieces, mut streamed) = (mcp::Utf8Pieces::default(), 0_usize);
        let outcome = (|| {
            let home = crate::workspace::folder::account_home(crate::codex::user_id())
                .ok_or_else(|| not_run("the home folder is not known"))?;
            let account = crate::runtime::account_dir(&self.data, &self.account).map_err(|_| not_run("the account folder is not there"))?;
            let request = Request {
                home: &home,
                data: &self.data,
                account: &account,
                folder,
                cwd,
                command: &call.command,
                limits: Limits::new(call.timeout_s.min(left.as_secs().max(1))),
            };
            let started = std::cell::Cell::new(None);
            let outcome = command::run(
                &request,
                stop,
                |group| {
                    started.set(Some(group));
                    self.running.lock().unwrap().push(group);
                    (emit.borrow_mut())(mcp::started(item, &call.command, &shown_cwd));
                },
                |bytes| {
                    if streamed >= mcp::MAX_STREAMED {
                        return;
                    }
                    let text = pieces.push(bytes);
                    streamed += text.len();
                    if !text.is_empty() {
                        (emit.borrow_mut())(mcp::delta(item, &text));
                    }
                },
            );
            if let Some(group) = started.get() {
                self.running.lock().unwrap().retain(|g| *g != group);
            }
            // a character that was cut at the very end of the output shows as U+FFFD, as the end of the row's output does
            if streamed < mcp::MAX_STREAMED {
                let rest = pieces.finish();
                if !rest.is_empty() {
                    (emit.borrow_mut())(mcp::delta(item, &rest));
                }
            }
            outcome
        })();
        match &outcome {
            Ok(done) => (emit.borrow_mut())(mcp::finished(item, &call.command, &shown_cwd, done)),
            // not run: nothing began, so the row is one that Thoth refused
            // (a Stop that came first has no row: the turn is ending)
            Err(not) => {
                if let Some(why) = not.why_code() {
                    (emit.borrow_mut())(mcp::declined(item, &call.command, &shown_cwd, why));
                }
            }
        }
        command::claude_result(&outcome)
    }

    #[cfg(not(any(target_os = "macos", test)))]
    fn run(&self, _: &str, _: &std::path::Path, _: &std::path::Path, _: &mcp::Call, _: Duration, _: &AtomicBool, _: &mut dyn FnMut(Activity)) -> (String, bool) {
        ("not run: commands are not available on this system".into(), true)
    }
}

/// The group id is consumed while locked before any waiter may reap the child.
pub(super) fn signal(group: &Group) -> bool {
    let mut slot = group.lock().unwrap();
    if let Some(pid) = slot.take() {
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
        true
    } else {
        false
    }
}

fn send(
    stdin: &mut ChildStdin,
    line: &str,
    deadline: Instant,
    cancel: Option<&AtomicBool>,
) -> Result<(), CodexError> {
    let bytes = format!("{line}\n");
    let mut pending = bytes.as_bytes();
    while !pending.is_empty() {
        if cancel.is_some_and(|s| s.load(Ordering::SeqCst)) {
            return Err(if pending.len() == bytes.len() {
                CodexError::NotSent
            } else {
                CodexError::ContextLost
            });
        }
        if Instant::now() >= deadline {
            return Err(CodexError::Timeout);
        }
        match stdin.write(pending) {
            Ok(0) => return Err(CodexError::ContextLost),
            Ok(n) => pending = &pending[n..],
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => (),
            Err(_) => return Err(CodexError::ContextLost),
        }
    }
    Ok(())
}

/// How long a turn that has ended waits for the CLI's answer to `get_context_usage` (it makes no model call: it is quick)
const CONTEXT_WAIT: Duration = Duration::from_secs(3);
/// How many lines of the CLI it reads while it waits for that answer
const CONTEXT_LINES: usize = 64;

pub(super) struct Transport {
    child: Child,
    group: Group,
    stdin: ChildStdin,
    rx: Receiver<Result<String, ()>>,
    reader_done: Arc<AtomicBool>,
    decoder: Decoder,
    session: String,
    initialized: bool,
    control_ready: bool,
    draining: bool,
    stop: Arc<AtomicBool>,
    /// A folder chat's judge of the tool permission requests; none in a text chat
    judge: Option<Arc<crate::runtime::Judge>>,
    /// Set when the chat has commands on: it serves the SDK MCP server `thoth`
    commands: Option<Commands>,
    /// S27: the owner's servers to start before the CLI is asked to (taken at the first `initialize`), the ones that started,
    /// and the cards' "yes" that no `tools/call` has used yet
    servers: Option<servers::Plan>,
    bridge: Option<servers::Bridge>,
    bridge_allows: servers::Allowed,
    /// What the judge allowed that no `tools/call` has used yet
    allows: mcp::Allows,
    /// S28: the chat's memory tools (Rust runs them), and what was allowed of them that no `tools/call` has used yet
    memory: Option<Arc<crate::memory::tools::Chat>>,
    memory_allows: mcp::MemoryAllows,
    /// Every `tool_use_id` that asked in this process: it asks once (a second request for it is refused)
    used: std::collections::HashSet<String>,
    /// How long the commands of this turn have run
    command_time: Duration,
    closed: bool,
    /// The last turn's message was written to the CLI whole (S18 L2c: what went in with it is in the CLI's own record, whatever the turn became)
    taken: bool,
    /// S23: the Thinking level this process runs at (the `--effort` it started with, or the last one it answered `success` to)
    effort_sent: Option<String>,
    /// S23: the level the chat's next message must run at; written as one `apply_flag_settings` just before it if it is not `effort_sent`
    effort_want: Option<String>,
}
impl Transport {
    /// Child is owned by this transport and must lead a private process group.
    pub(super) fn new_with_stop(
        child: Child,
        model: &str,
        cwd: std::path::PathBuf,
        session: &str,
        stop: Arc<AtomicBool>,
    ) -> Result<Self, CodexError> {
        Self::start(child, Decoder::new(model, cwd, session), session, stop, None, None)
    }
    /// A read-only folder chat: `cwd` is the folder's real path, and `judge` answers what its tools ask.
    pub(super) fn new_folder(
        child: Child,
        model: &str,
        cwd: std::path::PathBuf,
        session: &str,
        stop: Arc<AtomicBool>,
        judge: Arc<crate::runtime::Judge>,
        commands: Option<Commands>,
        servers: Option<servers::Plan>,
    ) -> Result<Self, CodexError> {
        let decoder = if commands.is_some() { Decoder::for_commands(model, cwd, session) } else { Decoder::for_folder(model, cwd, session) };
        let mut transport = Self::start(child, decoder, session, stop, Some(judge), commands)?;
        transport.servers = servers;
        Ok(transport)
    }
    fn start(
        mut child: Child,
        decoder: Decoder,
        session: &str,
        stop: Arc<AtomicBool>,
        judge: Option<Arc<crate::runtime::Judge>>,
        commands: Option<Commands>,
    ) -> Result<Self, CodexError> {
        let pid = child.id() as libc::pid_t;
        if unsafe { libc::getpgid(pid) } != pid {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CodexError::Unsafe("Claude process group missing"));
        }
        let setup = (|| {
            let stdin = child
                .stdin
                .take()
                .ok_or(CodexError::Protocol("Claude stdin missing"))?;
            let flags = unsafe { libc::fcntl(stdin.as_raw_fd(), libc::F_GETFL) };
            if flags < 0
                || unsafe {
                    libc::fcntl(stdin.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK)
                } < 0
            {
                return Err(CodexError::Protocol("Claude stdin unavailable"));
            }
            let stdout = child
                .stdout
                .take()
                .ok_or(CodexError::Protocol("Claude stdout missing"))?;
            let (tx, rx) = mpsc::sync_channel(16);
            let reader_done = Arc::new(AtomicBool::new(false));
            let done = Arc::clone(&reader_done);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    let mut bytes = Vec::new();
                    match reader
                        .by_ref()
                        .take(1_048_577)
                        .read_until(b'\n', &mut bytes)
                    {
                        Ok(0) => break,
                        Ok(n) if n <= 1_048_576 && bytes.last() == Some(&b'\n') => {
                            if tx.send(String::from_utf8(bytes).map_err(|_| ())).is_err() {
                                break;
                            }
                        }
                        _ => {
                            let _ = tx.send(Err(()));
                            break;
                        }
                    }
                }
                done.store(true, Ordering::SeqCst);
            });
            Ok((stdin, rx, reader_done))
        })();
        match setup {
            Ok((stdin, rx, reader_done)) => Ok(Self {
                child,
                group: Arc::new(Mutex::new(Some(pid))),
                stdin,
                rx,
                reader_done,
                decoder,
                session: session.to_owned(),
                initialized: false,
                control_ready: false,
                draining: false,
                stop,
                judge,
                commands,
                servers: None,
                bridge: None,
                bridge_allows: Default::default(),
                allows: Default::default(),
                memory: None,
                memory_allows: Default::default(),
                used: Default::default(),
                command_time: Duration::ZERO,
                closed: false,
                taken: false,
                effort_sent: None,
                effort_want: None,
            }),
            Err(e) => {
                unsafe {
                    libc::kill(-pid, libc::SIGKILL);
                }
                let _ = child.wait();
                Err(e)
            }
        }
    }
    /// S28: this chat has the three memory tools; Rust runs them in the `tools/call` handler, and the decoder holds the CLI to them
    pub(super) fn with_memory(mut self, chat: Arc<crate::memory::tools::Chat>) -> Self {
        self.decoder.set_memory();
        if chat.has_rules() {
            self.decoder.set_rules(); // S36
        }
        self.memory = Some(chat);
        self
    }
    /// The level this process was started with (the spawn's `--effort`); none if nothing was picked then
    pub(super) fn started_with(mut self, effort: Option<String>) -> Self {
        self.effort_want.clone_from(&effort);
        self.effort_sent = effort;
        self
    }
    /// The level the next message must run at (the chat's pick now); a change is written before that message
    pub(super) fn want_effort(&mut self, effort: Option<String>) {
        if effort.is_some() {
            self.effort_want = effort;
        }
    }
    /// Writes the one `apply_flag_settings` for the wanted level, if the process is not at it, and reads its answer before
    /// anything else goes. The CLI answers `success` to any text, so the level was checked by the chat already
    /// ([`super::protocol::is_allowed_effort`]); an `error` answer fails the turn (and so closes the process, which starts
    /// again with `--effort`), never a turn at a level the owner did not pick.
    fn apply_wanted_effort(&mut self, deadline: Instant) -> Result<(), CodexError> {
        let Some(want) = self.effort_want.clone() else { return Ok(()) };
        if self.effort_sent.as_deref() == Some(want.as_str()) {
            return Ok(());
        }
        send(&mut self.stdin, &super::protocol::apply_effort(&want), deadline, None)?;
        let mut stop_deadline = None;
        loop {
            if self.stop.load(Ordering::SeqCst) && stop_deadline.is_none() {
                stop_deadline = Some((Instant::now() + Duration::from_secs(5)).min(deadline));
            }
            let received = match self.receive(stop_deadline.unwrap_or(deadline)) {
                // its answer is not read, so it would be read as the next turn's: the process ends with the stopped message
                Err(_) if stop_deadline.is_some() => {
                    self.stop.store(false, Ordering::SeqCst);
                    self.close();
                    return Err(CodexError::NotSent);
                }
                result => result?,
            };
            match received {
                Some(Message::ControlResponse { request_id, ok: true }) if request_id == super::protocol::EFFORT_REQUEST => {
                    self.effort_sent = Some(want);
                    return Ok(());
                }
                // the late answer of the last turn's `get_context_usage` is not this request's
                None | Some(Message::Ignore | Message::Context(_)) => (),
                _ if stop_deadline.is_some() => {
                    self.stop.store(false, Ordering::SeqCst);
                    self.close();
                    return Err(CodexError::NotSent);
                }
                Some(Message::ControlResponse { .. }) => return Err(CodexError::Protocol("Claude refused the thinking level")),
                _ => return Err(CodexError::Protocol("unexpected Claude message")),
            }
        }
    }
    pub(super) fn new(
        child: Child,
        model: &str,
        cwd: std::path::PathBuf,
        session: &str,
    ) -> Result<Self, CodexError> {
        Self::new_with_stop(child, model, cwd, session, Arc::new(AtomicBool::new(false)))
    }
    /// S25 PR 1b: asks the CLI for the context use and the window (`get_context_usage`: no model call), once a turn has
    /// ended. Best effort: a CLI that does not answer in [`CONTEXT_WAIT`], answers with an error or with numbers that are no
    /// counts, has closed, or a Stop that is pending gives `None` (no ring: a window is never guessed), never a failed turn. What
    /// breaks the protocol (the decoder's own refusals) is still an error. An answer that comes late is read as
    /// [`Message::Context`] wherever it lands, so it can never be taken for another request's.
    fn context_after(&mut self, deadline: Instant) -> Result<Option<ContextUse>, CodexError> {
        if self.stop.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let wait = (Instant::now() + CONTEXT_WAIT).min(deadline);
        if send(&mut self.stdin, &super::protocol::context_usage(), wait, None).is_err() {
            return Ok(None);
        }
        // the lines between the request and its answer are ones of the finished turn that read as nothing
        let mut lines = 0usize;
        while lines < CONTEXT_LINES {
            match self.receive(wait) {
                Ok(Some(Message::Context(usage))) => return Ok(usage),
                Ok(Some(Message::Ignore | Message::Usage(_))) => lines += 1,
                Ok(None) => (),
                Ok(Some(_)) | Err(CodexError::Timeout | CodexError::ContextLost) => return Ok(None),
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
    fn receive(&mut self, deadline: Instant) -> Result<Option<Message>, CodexError> {
        let remain = deadline
            .checked_duration_since(Instant::now())
            .ok_or(CodexError::Timeout)?;
        match self.rx.recv_timeout(remain.min(Duration::from_millis(25))) {
            Ok(Ok(line)) => {
                let read = self.decoder.read(&line);
                // a tool of the chat's that is not a memory tool: the chat holds outside content from here on, before any call of the same
                // message is handled (S28 I55)
                if self.decoder.take_outside() && let Some(chat) = &self.memory {
                    chat.outside_content();
                }
                read.map(Some)
            }
            Ok(Err(())) => Err(CodexError::Protocol("invalid Claude output")),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(CodexError::ContextLost),
        }
    }
    #[cfg(test)]
    pub(super) fn turn(
        &mut self,
        prompt: &str,
        timeout: Duration,
        on_event: impl FnMut(Message),
    ) -> Result<String, CodexError> {
        self.turn_with_hook(prompt, timeout, || Ok(()), on_event)
    }
    pub(super) fn turn_with_hook(
        &mut self,
        prompt: &str,
        timeout: Duration,
        before_send: impl FnOnce() -> Result<(), CodexError>,
        on_event: impl FnMut(Message),
    ) -> Result<String, CodexError> {
        self.turn_asking(prompt, false, timeout, before_send, on_event, &mut |_| None)
    }
    /// S37: the process passed its init gate (it started as it was told to, its model among the rest)
    pub(super) fn initialized(&self) -> bool {
        self.initialized
    }
    pub(super) fn taken(&self) -> bool {
        self.taken
    }
    /// [`Transport::turn_with_hook`] for a folder chat whose writes ask the owner through `ask`. While a card waits, the
    /// turn's own clock stands still (the card has its own timer), and a Stop ends the wait.
    ///
    /// S25: `compaction` makes this turn the compaction Rust asks for: it writes [`protocol::COMPACT`] (whatever `prompt` is) and only
    /// then does the decoder take the compaction's records (R9). The allowance belongs to this one call, so no other turn can use it.
    pub(super) fn turn_asking(
        &mut self,
        prompt: &str,
        compaction: bool,
        timeout: Duration,
        before_send: impl FnOnce() -> Result<(), CodexError>,
        mut on_event: impl FnMut(Message),
        ask: Asker<'_>,
    ) -> Result<String, CodexError> {
        self.taken = false;
        let prompt = if compaction { super::protocol::COMPACT } else { prompt };
        if self.closed {
            return Err(CodexError::ContextLost);
        }
        if prompt.len() > crate::codex::MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        let mut deadline = Instant::now() + timeout;
        let outcome = (|| {
            if !self.control_ready {
                // S27: the owner's servers start first, so that the decoder holds the CLI to exactly their names and tools
                let started = self.start_bridge(&mut deadline)?;
                send(
                    &mut self.stdin,
                    &super::protocol::initialize(self.commands.is_some() || self.memory.is_some(), &started),
                    deadline,
                    None,
                )?;
                let mut stop_deadline = None;
                loop {
                    if self.stop.load(Ordering::SeqCst) && stop_deadline.is_none() {
                        stop_deadline =
                            Some((Instant::now() + Duration::from_secs(5)).min(deadline));
                    }
                    let received = match self.receive(stop_deadline.unwrap_or(deadline)) {
                        Err(_) if stop_deadline.is_some() => {
                            self.stop.store(false, Ordering::SeqCst);
                            self.close();
                            return Err(CodexError::NotSent);
                        }
                        result => result?,
                    };
                    match received {
                        Some(Message::ControlResponse {
                            request_id,
                            ok: true,
                        }) if request_id == "init" => {
                            self.control_ready = true;
                            break;
                        }
                        None => (),
                        _ if stop_deadline.is_some() => {
                            self.stop.store(false, Ordering::SeqCst);
                            self.close();
                            return Err(CodexError::NotSent);
                        }
                        // the server `thoth` says hello before the first turn: it is answered, and nothing runs yet
                        Some(Message::Mcp { request_id, server, message, use_id, flaw }) => {
                            let line = self.mcp_answer(&request_id, &server, &message, use_id.as_ref(), flaw, &mut deadline, false, &mut |_| ());
                            send(&mut self.stdin, &line, deadline, None)?;
                        }
                        _ => return Err(CodexError::Protocol("Claude initialize failed")),
                    }
                }
            }
            if self.stop.swap(false, Ordering::SeqCst) {
                return Err(CodexError::NotSent);
            }
            // An acknowledged interruption may finish asynchronously. Drain its terminal
            // record before sending another prompt so results cannot cross turns.
            let mut drained_events = 0usize;
            while self.draining {
                if drained_events >= 4096 {
                    return Err(CodexError::Protocol(
                        "too many Claude events while draining",
                    ));
                }
                if self.stop.swap(false, Ordering::SeqCst) {
                    return Err(CodexError::NotSent);
                }
                match self.receive(deadline)? {
                    Some(message) => {
                        drained_events += 1;
                        match message {
                            Message::Result(_) | Message::Failure(_) => self.draining = false,
                            Message::Init => self.initialized = true,
                            Message::Mcp { request_id, server, message, use_id, flaw } => {
                                let line = self.mcp_answer(&request_id, &server, &message, use_id.as_ref(), flaw, &mut deadline, false, &mut |_| ());
                                send(&mut self.stdin, &line, deadline, None)?;
                            }
                            Message::Text(_) | Message::Usage(_) | Message::Context(_) | Message::AuthRetry | Message::Ignore => (),
                            // the end of a compaction that a Stop interrupted
                            Message::Compacting | Message::CompactFailed | Message::Compacted { .. } => (),
                            _ => {
                                return Err(CodexError::Protocol(
                                    "unexpected message while stopping",
                                ));
                            }
                        }
                    }
                    None => (),
                }
            }
            self.apply_wanted_effort(deadline)?;
            before_send()?;
            self.decoder.start_turn();
            if compaction {
                self.decoder.compaction_asked();
            }
            self.allows.clear();
            self.bridge_allows.clear();
            self.memory_allows.clear();
            if let Some(chat) = &self.memory {
                chat.new_turn();
            }
            self.command_time = Duration::ZERO;
            let sent = send(
                &mut self.stdin,
                &super::protocol::user(prompt, &self.session),
                deadline,
                Some(&self.stop),
            );
            if matches!(sent, Err(CodexError::NotSent)) {
                self.stop.store(false, Ordering::SeqCst);
            }
            sent?;
            self.taken = true;
            let mut gate = self.initialized;
            let mut events = 0usize;
            let mut total = 0usize;
            let mut interrupt_deadline = None;
            let mut interrupt_ack = false;
            let mut interrupted_result = false;
            loop {
                if self.stop.load(Ordering::SeqCst) && interrupt_deadline.is_none() {
                    let stop_deadline = (Instant::now() + Duration::from_secs(5)).min(deadline);
                    send(
                        &mut self.stdin,
                        &super::protocol::interrupt(),
                        stop_deadline,
                        None,
                    )
                    .map_err(|_| CodexError::ContextLost)?;
                    self.decoder.interrupt_sent();
                    self.allows.clear(); // what was allowed for the old turn runs no more
                    self.bridge_allows.clear();
                    self.memory_allows.clear();
                    interrupt_deadline = Some(stop_deadline);
                }
                let active_deadline = interrupt_deadline.unwrap_or(deadline);
                if events >= 4096 {
                    return Err(CodexError::Protocol("too many Claude events"));
                }
                let message = match self.receive(active_deadline) {
                    Err(_) if interrupt_deadline.is_some() => return Err(CodexError::ContextLost),
                    other => other?,
                };
                let Some(message) = message else { continue };
                events += 1;
                match message {
                    Message::ControlResponse {
                        request_id,
                        ok: true,
                    } if interrupt_deadline.is_some() && request_id == "interrupt" => {
                        interrupt_ack = true
                    }
                    Message::ControlResponse { .. } => return Err(CodexError::ContextLost),
                    // the answer of a `get_context_usage` that came after its wait ended: nothing waits for it
                    Message::Context(_) => (),
                    Message::Init => {
                        gate = true;
                        self.initialized = true;
                    }
                    // a folder chat's tool asks to use a path: the app judges it; a write inside the folder asks the owner
                    Message::ToolRequest { id, use_id, tool, input } if gate => {
                        let line = self.tool_answer(&id, use_id, &tool, &input, &mut deadline, &mut *ask, &mut |a| on_event(Message::Activity(a)))?;
                        // a Stop that ended the wait is interrupted by the loop's own Stop handling next
                        send(&mut self.stdin, &line, interrupt_deadline.unwrap_or(deadline), None)
                            .map_err(|_| CodexError::ContextLost)?;
                    }
                    // the server `thoth`: its handshake, its tool list, and a call that the judge allowed
                    Message::Mcp { request_id, server, message, use_id, flaw } => {
                        let line = self.mcp_answer(&request_id, &server, &message, use_id.as_ref(), flaw, &mut deadline, gate && interrupt_deadline.is_none(), &mut |a| on_event(Message::Activity(a)));
                        send(&mut self.stdin, &line, interrupt_deadline.unwrap_or(deadline), None)
                            .map_err(|_| CodexError::ContextLost)?;
                    }
                    Message::Text(text) if gate => {
                        total = total
                            .checked_add(text.len())
                            .ok_or(CodexError::Protocol("Claude output too large"))?;
                        if total > 1_048_576 {
                            return Err(CodexError::Protocol("Claude output too large"));
                        }
                        if interrupt_deadline.is_none() && !self.stop.load(Ordering::SeqCst) {
                            on_event(Message::Text(text));
                        }
                    }
                    Message::Usage(usage) if gate => {
                        if interrupt_deadline.is_none() && !self.stop.load(Ordering::SeqCst) {
                            on_event(Message::Usage(usage));
                        }
                    }
                    Message::Compacting if gate => (), // alive: the turn's clock is the host's
                    Message::Compacted { pre } if gate => {
                        if interrupt_deadline.is_none() && !self.stop.load(Ordering::SeqCst) {
                            on_event(Message::Compacted { pre });
                        }
                    }
                    // a failed compaction does not end the turn's lines (a `result` may follow): after a Stop it is read like the rest
                    Message::CompactFailed if gate && interrupt_deadline.is_some() => (),
                    Message::CompactFailed if gate => {
                        return Err(CodexError::TurnFailed { reason: "compaction_failed".into() });
                    }
                    Message::Result(_) | Message::Failure(_)
                        if gate && interrupt_deadline.is_some() =>
                    {
                        interrupted_result = true
                    }
                    Message::AuthRetry if gate && interrupt_deadline.is_some() => (), // the result of the old turn is still to come
                    Message::AuthRetry if gate => {
                        return Err(CodexError::TurnFailed {
                            reason: super::protocol::SIGNED_OUT.into(),
                        });
                    }
                    Message::Result(text) if gate => {
                        // S25 PR 1b: the ring's numbers come from the CLI itself, asked once the turn is over; they go out before the
                        // turn's answer does, so the ring is current when the chat reads Ready
                        if let Some(usage) = self.context_after(deadline)? {
                            on_event(Message::Usage(usage));
                        }
                        return Ok(text);
                    }
                    Message::Failure(reason) if gate => {
                        return Err(CodexError::TurnFailed {
                            reason: reason.into(),
                        });
                    }
                    Message::Ignore if gate => (),
                    _ => return Err(CodexError::Protocol("unexpected Claude message")),
                }
                if interrupt_ack {
                    self.draining = !interrupted_result;
                    self.stop.store(false, Ordering::SeqCst);
                    return Err(CodexError::Stopped);
                }
            }
        })();
        if outcome.is_err()
            && !matches!(
                outcome,
                Err(CodexError::Stopped | CodexError::NotSent | CodexError::TextTooLong)
            )
        {
            self.close();
        }
        outcome
    }
    /// The answer line for one `can_use_tool` request of a folder chat. Anything the
    /// judge does not settle at once waits for the owner's card; only an explicit allow, with the judge still saying the
    /// same file when it comes, is allowed.
    fn tool_answer(
        &mut self,
        id: &str,
        use_id: Option<String>,
        tool: &str,
        input: &serde_json::Value,
        deadline: &mut Instant,
        ask: Asker<'_>,
        emit: &mut dyn FnMut(Activity),
    ) -> Result<String, CodexError> {
        use crate::runtime::Verdict;
        let denied = |reason: &str| Ok(super::protocol::tool_denied(id, reason, false));
        // S28: one of the three memory tools of `thoth`: allowed here with no card (the exact names, never a prefix); the call itself
        // runs in Rust only against this allow. Any other tool of `thoth` goes on to the commands gate below
        if let Some(bare) = mcp::memory_bare(tool, self.memory.as_ref().is_some_and(|c| c.has_rules())).filter(|_| self.memory.is_some()) {
            let Some(use_id) = use_id.filter(|u| mcp::valid_use_id(u)) else {
                return denied(mcp::DENY_REQUEST);
            };
            if self.used.len() >= USED_LIMIT || !self.used.insert(use_id.clone()) {
                return denied("This request was already answered.");
            }
            if self.stop.load(Ordering::SeqCst) {
                return Ok(super::protocol::tool_denied(id, "The turn was stopped.", true));
            }
            if input.to_string().len() > MAX_MEMORY_ARGUMENTS || !self.memory_allows.add(&use_id, bare, input.clone()) {
                return denied(mcp::DENY_QUEUE);
            }
            return Ok(super::protocol::tool_allowed(id));
        }
        let (Some(judge), Some(use_id)) = (self.judge.clone(), use_id) else {
            return denied("This request cannot be used.");
        };
        if self.used.len() >= USED_LIMIT || !self.used.insert(use_id.clone()) {
            return denied("This request was already answered.");
        }
        // the one tool of the server `thoth` (commands on only): allowed here, with no card; the call itself is checked
        // against this allow when it comes
        if tool == mcp::FULL_TOOL && self.commands.is_some() {
            // a command that Thoth refuses shows as a row that was not run, with the text the model gave
            let mut refuse = |reason: &str| {
                let text = |key: &str| input.get(key).and_then(|v| v.as_str());
                if let Some(command) = text("command").filter(|c| !c.is_empty()) {
                    emit(mcp::declined(&use_id, command, text("cwd").unwrap_or(""), mcp::WHY));
                }
                denied(reason)
            };
            let Ok(call) = mcp::parse_call(input) else {
                return refuse(mcp::DENY_REQUEST);
            };
            if judge.command_cwd(call.cwd.as_deref()).is_none() {
                return refuse(mcp::DENY_FOLDER);
            }
            if !self.allows.add(&use_id, call) {
                return refuse(mcp::DENY_QUEUE);
            }
            return Ok(super::protocol::tool_allowed(id));
        }
        // S27: a tool of one of the owner's servers. It is on the start list or it is refused; every call asks the owner, whatever the
        // tool says about itself; the "yes" is for exactly this server, tool and these raw arguments, and for this one call
        // (a name that is not on the list goes on to the judge, which refuses every tool but the five)
        let found = if tool.starts_with("mcp__") {
            self.bridge.as_ref().and_then(|b| b.lookup(tool)).map(|(server, name)| (server.to_owned(), name.to_owned()))
        } else {
            None
        };
        if let Some((server, name)) = found {
            let arguments = input.to_string();
            if arguments.len() > servers::MAX_ARGUMENTS_BYTES {
                return denied("These arguments are too long.");
            }
            let mut refuse = |reason: &str, stopped: bool| -> Result<String, CodexError> {
                emit(servers::declined(&use_id, &server, &name, &arguments));
                Ok(super::protocol::tool_denied(id, reason, stopped))
            };
            if self.stop.load(Ordering::SeqCst) {
                return refuse("The turn was stopped.", true);
            }
            // S33 (Security L1): before the card, so that an answer remembered for this chat is not used either
            if !self.bridge.as_ref().is_some_and(|b| b.may_use(&server)) {
                return refuse(servers::NOT_ANY_MORE, false);
            }
            let Some(answer) = ask(Asking::Mcp { server: &server, tool: &name, arguments: &arguments }) else {
                return refuse("No approval can be shown now.", false);
            };
            return match self.wait_card(&answer, deadline)? {
                None => refuse("The turn was stopped.", true),
                Some(false) => refuse("The owner did not allow this.", false),
                // a bare allow: no `updatedPermissions`, and the allow serves this one call
                Some(true) if self.bridge_allows.add(&use_id, &server, &name, &arguments) => Ok(super::protocol::tool_allowed(id)),
                Some(true) => refuse("Too many calls are waiting.", false),
            };
        }
        let path = match judge.verdict(tool, input) {
            Verdict::Deny(reason) => return denied(reason),
            // an ordinary file of the folder: no card (S21 PR 6). The CLI's own profile still holds it to the folder.
            // Never after a Stop: a write that arrives while the turn drains is not made
            Verdict::Allow(_) if self.stop.load(Ordering::SeqCst) => return Ok(super::protocol::tool_denied(id, "The turn was stopped.", true)),
            Verdict::Allow(_) => return Ok(super::protocol::tool_allowed(id)),
            Verdict::Ask(path) => path,
        };
        let Some(shown) = shown_of(tool, input) else {
            return denied("This request does not say what it writes.");
        };
        let Some(answer) = ask(Asking::Path { tool, path: &path, shown }) else {
            return denied("No approval can be shown now.");
        };
        match self.wait_card(&answer, deadline)? {
            None => Ok(super::protocol::tool_denied(id, "The turn was stopped.", true)),
            Some(false) => denied("The owner did not allow this."),
            // the folder may have changed while the card waited: the same file, or nothing
            Some(true) if judge.verdict(tool, input) == Verdict::Ask(path) => Ok(super::protocol::tool_allowed(id)),
            Some(true) => denied("This path changed while it was asked."),
        }
    }
    /// Waits for the owner's answer to a card: `Some(allowed)`, or `None` when a Stop ended the wait. A card nobody answers is a
    /// refusal at [`ASK_LIMIT`] (the card's own timer, 300 s, comes first). The turn's clock stands still meanwhile.
    fn wait_card(&self, answer: &Receiver<bool>, deadline: &mut Instant) -> Result<Option<bool>, CodexError> {
        let began = Instant::now();
        let outcome = loop {
            if self.stop.load(Ordering::SeqCst) {
                break None;
            }
            match answer.recv_timeout(Duration::from_millis(25)) {
                Ok(allowed) => break Some(allowed),
                Err(mpsc::RecvTimeoutError::Disconnected) => break Some(false),
                Err(mpsc::RecvTimeoutError::Timeout) if began.elapsed() >= ASK_LIMIT => break Some(false),
                Err(mpsc::RecvTimeoutError::Timeout) if self.reader_done.load(Ordering::SeqCst) => return Err(CodexError::ContextLost),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        };
        *deadline += began.elapsed();
        Ok(outcome)
    }
    /// S27: starts the owner's servers (once, before the CLI's `initialize`) and tells the decoder which servers and tools are
    /// this chat's; gives the servers' names. A Stop that comes while they start ends the process with the stopped message, so no
    /// chat goes on with a half list.
    fn start_bridge(&mut self, deadline: &mut Instant) -> Result<Vec<String>, CodexError> {
        let Some(plan) = self.servers.take() else { return Ok(Vec::new()) };
        let began = Instant::now();
        let bridge = servers::Bridge::start(&plan, &self.stop);
        *deadline += began.elapsed();
        if self.stop.load(Ordering::SeqCst) {
            drop(bridge);
            self.stop.store(false, Ordering::SeqCst);
            self.close();
            return Err(CodexError::NotSent);
        }
        let names = bridge.names();
        self.decoder.expect_servers(names.clone(), bridge.full_names());
        self.bridge = Some(bridge);
        Ok(names)
    }
    /// The answer line to one `mcp_message` of the server `thoth`. `run` is false before the first turn, once a Stop was
    /// sent and while it drains: a call is then answered as not run. A call runs only on an allow of the judge that its arguments match
    /// (one allow, one call), with its folder judged again right before it starts; the turn's clock stands still while
    /// it runs.
    #[allow(clippy::too_many_arguments)]
    fn mcp_answer(
        &mut self,
        request_id: &str,
        server: &str,
        message: &serde_json::Value,
        outer_use_id: Option<&serde_json::Value>,
        flaw: Option<&'static str>,
        deadline: &mut Instant,
        run: bool,
        emit: &mut dyn FnMut(Activity),
    ) -> String {
        use super::protocol::{mcp_refused, mcp_response};
        if let Some(why) = flaw {
            return mcp_refused(request_id, why);
        }
        if server != mcp::SERVER || (self.commands.is_none() && self.memory.is_none()) {
            if self.bridge.as_ref().is_some_and(|b| b.has(server)) {
                return self.bridge_answer(request_id, server, message, outer_use_id, deadline, run, emit);
            }
            return mcp_refused(request_id, "no such server");
        }
        let (id, call, use_id) = match mcp::step_with(message, outer_use_id, self.commands.is_some(), self.memory.is_some(), self.memory.as_ref().is_some_and(|c| c.has_rules())) {
            mcp::Step::Reply(reply) => return mcp_response(request_id, &reply),
            mcp::Step::Call { id, call, use_id } => (id, call, use_id),
            // S28: a memory tool runs here, in Rust, only on the allow the request left, and its row goes out before the result does
            mcp::Step::Memory { id, tool, arguments, use_id } => {
                let refused = |why: &str| mcp_response(request_id, &mcp::call_refused(&id, why));
                if !run {
                    return refused(mcp::NR_NOT_NOW);
                }
                if let Err(why) = self.memory_allows.take(use_id.as_deref(), tool, &arguments) {
                    return refused(why);
                }
                let Some(chat) = self.memory.clone() else { return refused(mcp::NR_NOT_NOW) };
                let done = chat.call(tool, &arguments);
                if let Some(row) = mcp::memory_row(&use_id.unwrap_or_else(|| format!("mcp-{request_id}")), tool, &done) {
                    emit(row);
                }
                return mcp_response(request_id, &mcp::call_result(&id, &done.result.to_string(), done.is_error));
            }
        };
        let refused = |why: &str| mcp_response(request_id, &mcp::call_refused(&id, why));
        if !run {
            return refused(mcp::NR_NOT_NOW);
        }
        let item = use_id.clone().unwrap_or_else(|| format!("mcp-{request_id}"));
        // a call that the judge never allowed is no row: it is Claude's own mistake, not a command of the chat
        if let Err(why) = self.allows.take(use_id.as_deref(), &call) {
            return refused(why);
        }
        let shown_cwd = call.cwd.clone().unwrap_or_default();
        let (Some(judge), Some(commands)) = (self.judge.clone(), self.commands.as_ref()) else {
            return refused(mcp::NR_NOT_NOW);
        };
        // the folder is judged again on disk, right before the spawn
        let Some(cwd) = judge.command_cwd(call.cwd.as_deref()) else {
            emit(mcp::declined(&item, &call.command, &shown_cwd, mcp::WHY));
            return refused(mcp::NR_OUTSIDE);
        };
        if self.command_time >= commands.budget {
            emit(mcp::declined(&item, &call.command, &cwd.to_string_lossy(), mcp::WHY_TIME));
            return refused(mcp::NR_TIME);
        }
        let began = Instant::now();
        let (text, is_error) = commands.run(&item, judge.folder(), &cwd, &call, commands.budget.saturating_sub(self.command_time), &self.stop, emit);
        let took = began.elapsed();
        self.command_time += took;
        *deadline += took;
        mcp_response(request_id, &mcp::call_result(&id, &text, is_error))
    }
    /// The answer to one `mcp_message` of a server of the owner's (S27): its handshake and tool list come from what was checked at
    /// start; a `tools/call` runs only on the allow of the card that named exactly this server, tool and these raw arguments
    /// (one allow, one call), never before the first turn, after a Stop or while it drains.
    #[allow(clippy::too_many_arguments)]
    fn bridge_answer(
        &mut self,
        request_id: &str,
        server: &str,
        message: &serde_json::Value,
        outer_use_id: Option<&serde_json::Value>,
        deadline: &mut Instant,
        run: bool,
        emit: &mut dyn FnMut(Activity),
    ) -> String {
        use super::protocol::mcp_response;
        let Some(bridge) = self.bridge.as_mut() else { return super::protocol::mcp_refused(request_id, "no such server") };
        let (id, tool, arguments, use_id) = match servers::step(bridge, server, message, outer_use_id) {
            servers::Step::Reply(reply) => return mcp_response(request_id, &reply),
            servers::Step::Call { id, tool, arguments, use_id } => (id, tool, arguments, use_id),
        };
        let refused = |why: &str| mcp_response(request_id, &mcp::call_refused(&id, why));
        let Some(use_id) = use_id else { return refused(mcp::NR_ALLOW_NONE) };
        let text = arguments.to_string();
        if !run {
            return refused(mcp::NR_NOT_NOW);
        }
        if let Err(why) = self.bridge_allows.take(&use_id, server, &tool, &text) {
            return refused(why);
        }
        // S33 (Security L1): the card may have waited while the owner changed the server or the bot
        if !bridge.may_use(server) {
            emit(servers::declined(&use_id, server, &tool, &text));
            return refused(servers::NOT_ANY_MORE);
        }
        emit(servers::started(&use_id, server, &tool, &text));
        let began = Instant::now();
        let (answer, is_error) = bridge.call(server, &tool, &arguments, &self.stop);
        *deadline += began.elapsed();
        emit(servers::finished(&use_id, server, &tool, &text, &answer, is_error));
        mcp_response(request_id, &mcp::call_result(&id, &answer, is_error))
    }
    /// S34: model requests seen and the input tokens of the last one
    pub(super) fn requests(&self) -> (u32, Option<u64>) {
        self.decoder.requests()
    }
    pub(super) fn group(&self) -> Group {
        Arc::clone(&self.group)
    }
    pub(super) fn alive(&mut self) -> bool {
        if self.closed {
            return false;
        }
        if self.reader_done.load(Ordering::SeqCst) {
            self.close();
            false
        } else {
            true
        }
    }
    pub(super) fn close(&mut self) {
        if !self.closed {
            self.closed = true;
            signal(&self.group);
            // the owner's servers end with the chat's process (their groups are ended when the bridge is dropped)
            self.bridge = None;
            // backup layer: each command ends its own group when the turn stops; this catches one that was still running when the process went away
            if let Some(commands) = &self.commands {
                let groups: Vec<_> = commands.running.lock().unwrap().drain(..).collect();
                crate::workspace::end_groups(&groups);
            }
            let _ = self.child.wait();
        }
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    fn fixture(mode: &str) -> Transport {
        fixture_env(mode, &[])
    }
    fn fixture_env(mode: &str, env: &[(&str, &str)]) -> Transport {
        let cwd = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-gate.py");
        let child = Command::new("/usr/bin/python3")
            .arg(fixture)
            .arg(mode)
            .env("FAKE_CWD", &cwd)
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        Transport::new(
            child,
            "model-a",
            cwd,
            "01234567-89ab-cdef-0123-456789abcdef",
        )
        .unwrap()
    }
    /// Tester's survivor Q10 on #232: a command that the runner does not start is a declined row (never a silent one),
    /// with the why code of its kind, and Claude gets the "not run" line as an error
    #[test]
    fn a_command_that_the_runner_does_not_start_is_a_declined_row_and_an_error_for_claude() {
        let commands = Commands { data: std::env::temp_dir().join("thoth-not-run-no-such-data"), account: "BAD ID".into(), running: Arc::default(), budget: COMMAND_BUDGET };
        let call = mcp::Call { command: "echo hi".into(), cwd: None, timeout_s: 5 };
        let mut rows = Vec::new();
        let (text, is_error) = commands.run("tu-1", std::path::Path::new("/tmp"), std::path::Path::new("/tmp"), &call, COMMAND_BUDGET, &AtomicBool::new(false), &mut |row| rows.push(row));
        assert!(is_error && text.starts_with("not run: "), "{text}");
        assert_eq!(rows.len(), 1, "{rows:?}");
        let row = &rows[0];
        assert_eq!((row.item.as_str(), row.kind, row.phase, row.status.as_deref()), ("tu-1", "command", "completed", Some("declined")));
        assert_eq!((&row.detail["command"], &row.detail["why"]), (&serde_json::json!("echo hi"), &serde_json::json!("command_failed")));
    }

    #[test]
    fn accepts_two_turns_on_same_process_with_or_without_repeated_init() {
        for mode in ["ok", "repeat-ok"] {
            let mut process = fixture(mode);
            let mut pieces = Vec::new();
            assert_eq!(
                process
                    .turn("first", Duration::from_secs(2), |s| {
                        if let Message::Text(text) = s {
                            pieces.push(text);
                        }
                    })
                    .unwrap(),
                "hello-1"
            );
            assert_eq!(
                process
                    .turn("second", Duration::from_secs(2), |s| {
                        if let Message::Text(text) = s {
                            pieces.push(text);
                        }
                    })
                    .unwrap(),
                "hello-2"
            );
            assert_eq!(pieces, ["hello-1", "hello-2"]);
        }
    }
    /// S25 PR 1b: the use and the window come once the turn has ended, before the turn returns its answer
    #[test]
    fn a_turn_asks_for_the_context_use_after_its_result_and_reports_it_before_it_returns() {
        let mut process = fixture("ok");
        let mut events = Vec::new();
        let text = process
            .turn("first", Duration::from_secs(4), |m| match m {
                Message::Text(t) => events.push(format!("text:{t}")),
                Message::Usage(u) => events.push(format!("usage:{}:{:?}", u.used, u.window)),
                _ => (),
            })
            .unwrap();
        assert_eq!(text, "hello-1");
        // Probe P's numbers (the fixture's default answer): the app's `get_context_usage` answered, not guessed
        assert_eq!(events, ["text:hello-1", "usage:2796:Some(1000000)"]);
        // the next turn is not mistaken: the request of the first turn took no turn's place in the fixture
        assert_eq!(process.turn("second", Duration::from_secs(4), |_| ()).unwrap(), "hello-2");
    }

    #[test]
    fn a_context_answer_that_is_an_error_or_has_no_counts_is_no_usage_and_the_turn_still_ends_well() {
        for ctx in ["error", "{}", r#"{"totalTokens":9,"maxTokens":0}"#, r#"{"totalTokens":"9","maxTokens":10}"#] {
            let mut process = fixture_env("ok", &[("FAKE_CTX", ctx)]);
            let mut usage = Vec::new();
            let text = process.turn("first", Duration::from_secs(4), |m| if let Message::Usage(u) = m { usage.push(u) }).unwrap();
            assert_eq!((text.as_str(), usage.len()), ("hello-1", 0), "{ctx}");
            assert_eq!(process.turn("second", Duration::from_secs(4), |_| ()).unwrap(), "hello-2", "{ctx}");
        }
    }

    /// A CLI that answers after the wait is over: the turn ended without a ring, and the late answer lands in the next turn, where
    /// it is no unknown control response (which would end that turn as `ContextLost`)
    #[test]
    fn a_late_context_answer_is_read_as_nothing_by_the_next_turn() {
        let mut process = fixture_env("ok", &[("FAKE_CTX_DELAY_SECS", "3.6")]);
        let mut usage = Vec::new();
        let text = process.turn("first", Duration::from_secs(10), |m| if let Message::Usage(u) = m { usage.push(u) }).unwrap();
        assert_eq!((text.as_str(), usage.len()), ("hello-1", 0), "gave up after the wait");
        assert_eq!(process.turn("second", Duration::from_secs(10), |_| ()).unwrap(), "hello-2");
    }

    /// The late answer can also land while the next message's thinking level is being applied: that wait reads it as nothing and
    /// goes on to the level's own answer (tester G1)
    #[test]
    fn a_late_context_answer_is_read_as_nothing_while_the_next_thinking_level_is_applied() {
        let mut process = fixture_env("ok", &[("FAKE_CTX_DELAY_SECS", "3.6")]);
        let mut usage = Vec::new();
        let text = process.turn("first", Duration::from_secs(10), |m| if let Message::Usage(u) = m { usage.push(u) }).unwrap();
        assert_eq!((text.as_str(), usage.len()), ("hello-1", 0), "gave up after the wait");
        process.want_effort(Some("low".to_owned()));
        assert_eq!(process.turn("second", Duration::from_secs(10), |_| ()).unwrap(), "hello-2");
        assert_eq!(process.effort_sent.as_deref(), Some("low"), "the level was answered, not the late context answer");
    }

    /// A CLI that ends right after its result, with the request of the app unread: the turn is answered (no ring), and it is the
    /// next turn that finds the process gone, the way it always has
    #[test]
    fn a_cli_that_has_closed_after_the_result_leaves_the_turn_answered() {
        let mut process = fixture("close-at-context");
        let mut usage = Vec::new();
        let text = process.turn("first", Duration::from_secs(4), |m| if let Message::Usage(u) = m { usage.push(u) }).unwrap();
        assert_eq!((text.as_str(), usage.len()), ("hello-1", 0));
        assert!(process.turn("again", Duration::from_secs(2), |_| ()).is_err());
    }

    #[test]
    fn errors_close_process_and_emit_no_text() {
        for mode in [
            "tools",
            "control-error",
            "missing",
            "early",
            "dead",
            "repeat-bad",
            "dead-second",
        ] {
            let mut process = fixture(mode);
            if mode == "repeat-bad" || mode == "dead-second" {
                process
                    .turn("first", Duration::from_secs(2), |_| {})
                    .unwrap();
            }
            let mut pieces = Vec::new();
            assert!(
                process
                    .turn("prompt", Duration::from_millis(500), |s| {
                        if let Message::Text(text) = s {
                            pieces.push(text);
                        }
                    })
                    .is_err(),
                "{mode}"
            );
            assert!(pieces.is_empty(), "{mode}");
            assert_eq!(
                process
                    .turn("again", Duration::from_secs(1), |_| {})
                    .unwrap_err(),
                CodexError::ContextLost
            );
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn fake_native_binary_runs_through_verified_runtime_and_sandbox() {
        use sha2::{Digest, Sha256};
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "claude-sandbox-fixture-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let source = root.join("fake.c");
        let binary = root.join("fake");
        std::fs::write(&source, r#"
#include <stdio.h>
#include <string.h>
#include <unistd.h>
int main(int argc, char **argv) {
  int safe=0, tools=0, mcp=0, settings=0, quiet=0; char cwd[4096], line[131072];
  for(int i=1;i<argc;i++) {
    if(!strcmp(argv[i],"--safe-mode")) safe=1;
    if(!strcmp(argv[i],"--strict-mcp-config")) mcp=1;
    if(!strcmp(argv[i],"--tools") && i+1<argc && !strcmp(argv[i+1],"")) tools=1;
    if(!strcmp(argv[i],"--setting-sources") && i+1<argc && !strcmp(argv[i+1],"")) settings=1;
    if(!strcmp(argv[i],"--permission-prompts") && i+1<argc && !strcmp(argv[i+1],"none")) quiet=1;
  }
  if(!safe || !tools || !mcp || !settings || !quiet || !getcwd(cwd,sizeof(cwd)) || !fgets(line,sizeof(line),stdin)) return 1;
  puts("{\"type\":\"control_response\",\"response\":{\"request_id\":\"init\",\"subtype\":\"success\"}}"); fflush(stdout);
  int turn=0;
  while(fgets(line,sizeof(line),stdin)) {
    if(strstr(line,"get_context_usage")) { puts("{\"type\":\"control_response\",\"response\":{\"request_id\":\"ctx\",\"subtype\":\"error\"}}"); fflush(stdout); continue; }
    turn++;
    if(turn==1) printf("{\"type\":\"system\",\"subtype\":\"init\",\"model\":\"model-a\",\"session_id\":\"01234567-89ab-cdef-0123-456789abcdef\",\"cwd\":\"%s\",\"tools\":[],\"mcp_servers\":[],\"plugins\":[],\"agents\":[]}\n",cwd);
    printf("{\"type\":\"result\",\"is_error\":false,\"result\":\"ok-%d\"}\n",turn); fflush(stdout);
  } return 0;
}
"#).unwrap();
        assert!(
            Command::new("/usr/bin/cc")
                .arg(&source)
                .arg("-o")
                .arg(&binary)
                .status()
                .unwrap()
                .success()
        );
        let bytes = std::fs::read(binary).unwrap();
        let hash: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        crate::runtime::install_bytes(&root, &bytes, &hash).unwrap();
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        let mut runtime =
            crate::runtime::spawn_test_text(&root, "first", "model-a", id, false, &hash).unwrap();
        let cwd = runtime.cwd().unwrap();
        let mut process =
            Transport::new(runtime.take_child().unwrap(), "model-a", cwd, id).unwrap();
        assert_eq!(
            process
                .turn("first", Duration::from_secs(5), |_| {})
                .unwrap(),
            "ok-1"
        );
        assert_eq!(
            process
                .turn("second", Duration::from_secs(5), |_| {})
                .unwrap(),
            "ok-2"
        );
    }

    #[test]
    fn rejected_init_kills_descendants_in_the_process_group() {
        let cwd = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let dir = cwd.join(format!("claude-descendant-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let marker = dir.join("alive");
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-gate.py");
        let child = Command::new("/usr/bin/python3")
            .arg(fixture)
            .arg("descendant")
            .env("FAKE_CWD", &cwd)
            .env("FAKE_MARKER", &marker)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        let mut process = Transport::new(
            child,
            "model-a",
            cwd,
            "01234567-89ab-cdef-0123-456789abcdef",
        )
        .unwrap();
        assert!(
            process
                .turn("prompt", Duration::from_secs(3), |_| {})
                .is_err()
        );
        std::thread::sleep(Duration::from_millis(1300));
        assert!(!marker.exists());
    }

    #[test]
    fn late_init_or_tool_closes_session_after_streamed_text() {
        for mode in ["late-init", "tool-middle"] {
            let mut process = fixture(mode);
            let mut pieces = Vec::new();
            let error = process
                .turn("prompt", Duration::from_secs(2), |event| {
                    if let Message::Text(text) = event {
                        pieces.push(text);
                    }
                })
                .unwrap_err();
            assert_eq!(pieces, ["hello-1"]);
            match mode {
                "late-init" => assert!(matches!(error, CodexError::Protocol(_))),
                _ => assert!(matches!(error, CodexError::Unsafe(_))),
            }
            assert_eq!(
                process
                    .turn("again", Duration::from_secs(1), |_| {})
                    .unwrap_err(),
                CodexError::ContextLost
            );
        }
    }
    #[test]
    fn text_is_delivered_before_result() {
        let mut process = fixture("stream-delay");
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            process.turn("prompt", Duration::from_secs(4), |event| {
                if let Message::Text(text) = event {
                    tx.send(text).unwrap();
                }
            })
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), "hello-1");
        assert!(!worker.is_finished());
        assert_eq!(worker.join().unwrap().unwrap(), "hello-1");
    }

    #[test]
    fn blocked_prompt_write_times_out() {
        let mut process = fixture("stuck");
        let prompt = "\"".repeat(crate::codex::MAX_TEXT_BYTES);
        assert_eq!(
            process
                .turn(&prompt, Duration::from_millis(500), |_| {})
                .unwrap_err(),
            CodexError::Timeout
        );
    }

    /// What `turn` told, one text each: the order of a turn's events
    fn events_of(process: &mut Transport, ask: bool, text: &str) -> (Result<String, CodexError>, Vec<String>) {
        let mut seen = Vec::new();
        let result = process.turn_asking(text, ask, Duration::from_secs(3), || Ok(()), |event| seen.push(format!("{event:?}")), &mut |_| None);
        (result, seen)
    }

    /// S25: a fake CLI that answers a `/compact` line the way the pinned CLI did in the probe (F5)
    #[test]
    fn a_compaction_that_rust_asked_for_ends_in_its_result_and_the_chat_goes_on() {
        for (mode, pre) in [("compact", "Some(2800)"), ("compact-nopost", "Some(2800)")] {
            let mut process = fixture(mode);
            assert_eq!(events_of(&mut process, false, "first").0.unwrap(), "hello-1");
            let (result, seen) = events_of(&mut process, true, "/compact");
            assert_eq!(result.unwrap(), "", "{mode}");
            // S25 PR 1b: the compaction's result is asked for the use and the window like any turn's: the ring after a compaction
            assert_eq!(seen, [format!("Compacted {{ pre: {pre} }}"), "Usage(ContextUse { used: 2796, window: Some(1000000) })".to_owned()], "{mode}");
            assert_eq!(events_of(&mut process, false, "again").0.unwrap(), "hello-3", "{mode}: the process is still the chat's");
        }
    }

    #[test]
    fn the_same_records_in_a_turn_rust_did_not_ask_for_end_the_turn_and_close_the_process() {
        let mut process = fixture("compact");
        events_of(&mut process, false, "first").0.unwrap();
        let (result, seen) = events_of(&mut process, false, "/compact");
        assert_eq!(result.unwrap_err(), CodexError::Unsafe("Claude emitted a tool or hook event"));
        assert_eq!(seen, ["Compacted { pre: Some(2800) }"], "the boundary is true; the user record is what stops it");
        assert_eq!(events_of(&mut process, false, "again").0.unwrap_err(), CodexError::ContextLost);
    }

    #[test]
    fn the_compaction_writes_its_own_constant_line_whatever_text_it_is_given() {
        let mut process = fixture("compact");
        events_of(&mut process, false, "first").0.unwrap();
        // the text is not the line: the constant is (the fake answers a compaction only to `/compact`; a prompt of "hello" would be an answer)
        let (result, seen) = events_of(&mut process, true, "not the line");
        assert_eq!(result.unwrap(), "");
        assert_eq!(seen, ["Compacted { pre: Some(2800) }", "Usage(ContextUse { used: 2796, window: Some(1000000) })"]);
    }

    #[test]
    fn a_failed_compaction_fails_the_turn_with_its_own_reason_and_says_nothing_of_the_cli_s_text() {
        let mut process = fixture("compact-failed");
        events_of(&mut process, false, "first").0.unwrap();
        let (result, seen) = events_of(&mut process, true, "/compact");
        assert_eq!(result.unwrap_err(), CodexError::TurnFailed { reason: "compaction_failed".into() });
        assert!(seen.is_empty(), "{seen:?}");
    }

    #[test]
    fn a_compaction_inside_a_turn_is_told_where_it_happened_and_its_records_stay_refused() {
        let mut process = fixture("compact-auto");
        events_of(&mut process, false, "first").0.unwrap();
        let (result, seen) = events_of(&mut process, false, "long turn");
        assert_eq!(result.unwrap(), "");
        assert_eq!(seen, [r#"Text("before")"#, "Compacted { pre: Some(2800) }", "Usage(ContextUse { used: 2796, window: Some(1000000) })"]);
        // the CLI's own compaction has not been seen with its user records (unverified): they are refused as they are today
        let mut process = fixture("compact-auto-users");
        events_of(&mut process, false, "first").0.unwrap();
        let (result, seen) = events_of(&mut process, false, "long turn");
        assert_eq!(result.unwrap_err(), CodexError::Unsafe("Claude emitted a tool or hook event"));
        assert_eq!(seen, [r#"Text("before")"#, "Compacted { pre: Some(2800) }"]);
    }
}
