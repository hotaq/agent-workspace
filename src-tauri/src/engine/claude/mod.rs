//! Claude text-only adapter under development; not connected to the application.
mod process;
pub(crate) mod protocol;

use crate::codex::{
    ChatInfo, CodexError, HistoryTurn, McpServer, Piece, Steered, TurnGuard, Turns,
    models::{InUse, ModelInfo},
};
use crate::engine::{Capabilities, Engine, EngineId, Event, Session, Steer};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

static PROCESSES: AtomicUsize = AtomicUsize::new(0);
const IDLE: Duration = Duration::from_secs(60 * 60);

struct Permit;
impl Permit {
    fn take() -> Result<Self, CodexError> {
        PROCESSES
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                (n < 3).then_some(n + 1)
            })
            .map_err(|_| CodexError::Busy)?;
        Ok(Self)
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        PROCESSES.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Manages only live, in-memory sessions; it cannot reopen saved chats.
pub(crate) struct ClaudeEngine {
    data: PathBuf,
    account: String,
    model: String,
    closed: AtomicBool,
    sessions: Mutex<Vec<Weak<ClaudeSession>>>,
}
impl ClaudeEngine {
    pub(crate) fn new(data: PathBuf, account: String, model: String) -> Self {
        Self {
            data,
            account,
            model,
            closed: AtomicBool::new(false),
            sessions: Mutex::new(Vec::new()),
        }
    }
}
fn unsupported() -> CodexError {
    CodexError::Unsafe("Claude capability unavailable")
}
fn new_id() -> Result<String, CodexError> {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|_| CodexError::Protocol("session id unavailable"))?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}
struct Live {
    transport: process::Transport,
    #[cfg(target_os = "macos")]
    _runtime: Option<crate::runtime::TextProcess>,
    _permit: Permit,
}
struct ClaudeSession {
    id: String,
    turns: Arc<Turns>,
    live: Mutex<Option<Live>>,
    group: process::Group,
    closed: AtomicBool,
    active: AtomicBool,
    stopped: Arc<AtomicBool>,
    last: Mutex<Instant>,
}
impl ClaudeSession {
    #[cfg(target_os = "macos")]
    fn start(
        data: &Path,
        account: &str,
        model: &str,
        turns: Arc<Turns>,
    ) -> Result<Arc<Self>, CodexError> {
        let permit = Permit::take()?;
        let id = new_id()?;
        let mut runtime = crate::runtime::spawn_text(data, account, model, &id)
            .map_err(|_| CodexError::Unsafe("Claude sandbox could not start"))?;
        let cwd = runtime
            .cwd()
            .map_err(|_| CodexError::Unsafe("Claude working directory unavailable"))?;
        let child = runtime
            .take_child()
            .map_err(|_| CodexError::Unsafe("Claude process unavailable"))?;
        let transport = process::Transport::new(child, model, cwd, &id)?;
        let group = transport.group();
        let stopped = transport.stop_handle();
        let session = Arc::new(Self {
            id,
            turns,
            live: Mutex::new(Some(Live {
                transport,
                _runtime: Some(runtime),
                _permit: permit,
            })),
            group,
            closed: AtomicBool::new(false),
            active: AtomicBool::new(false),
            stopped,
            last: Mutex::new(Instant::now()),
        });
        Self::watch_idle(&session, IDLE);
        Ok(session)
    }
    fn watch_idle(session: &Arc<Self>, idle: Duration) {
        let weak = Arc::downgrade(session);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(idle.min(Duration::from_secs(1)));
                let Some(session) = weak.upgrade() else { break };
                if !session.alive() {
                    break;
                }
                let last = session.last.lock().unwrap();
                if !session.active.load(Ordering::SeqCst)
                    && last.elapsed() >= idle
                    && session.turns.claude_release_idle(|| session.close())
                {
                    break;
                }
            }
        });
    }
    fn kill(&self) {
        process::signal(&self.group);
    }
}
impl Engine for ClaudeEngine {
    fn id(&self) -> EngineId {
        EngineId::Claude
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            streaming: true,
            steer: Steer::Unavailable,
            interrupt: true,
            usage: false,
            resume: false,
            history: false,
            models: false,
            folders: false,
        }
    }
    fn alive(&self) -> bool {
        !self.closed.load(Ordering::SeqCst)
    }
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        for session in self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .filter_map(Weak::upgrade)
        {
            session.close();
        }
    }
    fn new_chat_in(
        &self,
        turns: Arc<Turns>,
        _timeout: Duration,
        notes: &str,
    ) -> Result<Arc<dyn Session>, CodexError> {
        if !self.alive() {
            return Err(CodexError::Closed);
        }
        if !notes.is_empty() {
            return Err(unsupported());
        }
        #[cfg(target_os = "macos")]
        {
            let mut sessions = self.sessions.lock().unwrap();
            if !self.alive() {
                return Err(CodexError::Closed);
            }
            let session = ClaudeSession::start(&self.data, &self.account, &self.model, turns)?;
            sessions.retain(|s| s.strong_count() > 0);
            sessions.push(Arc::downgrade(&session));
            Ok(session)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = turns;
            Err(unsupported())
        }
    }
    fn open_chat(
        &self,
        _: &str,
        _: Duration,
    ) -> Result<(Arc<dyn Session>, Vec<HistoryTurn>), CodexError> {
        Err(unsupported())
    }
    fn open_chat_in(
        &self,
        _: &str,
        _: Arc<Turns>,
        _: Duration,
    ) -> Result<(Arc<dyn Session>, Vec<HistoryTurn>), CodexError> {
        Err(unsupported())
    }
    fn models(&self, _: Duration) -> Result<Vec<ModelInfo>, CodexError> {
        Err(unsupported())
    }
    fn list(
        &self,
        _: Option<&str>,
        _: Duration,
    ) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        Err(unsupported())
    }
    fn archived(
        &self,
        _: Option<&str>,
        _: Duration,
    ) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        Err(unsupported())
    }
    fn list_filtered(
        &self,
        _: &Path,
        _: Option<&str>,
        _: bool,
        _: Duration,
    ) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        Err(unsupported())
    }
    fn request(&self, _: &'static str, _: Value) -> Result<Value, CodexError> {
        Err(unsupported())
    }
    fn forget(&self, _: &str) {}
    fn owns(&self, _: &str, _: Instant) -> Result<bool, CodexError> {
        Ok(false)
    }
    fn lists(&self, _: &Path, _: &str, _: bool, _: Instant) -> Result<bool, CodexError> {
        Ok(false)
    }
}
impl Drop for ClaudeEngine {
    fn drop(&mut self) {
        self.close();
    }
}
impl Session for ClaudeSession {
    fn thread_id(&self) -> &str {
        &self.id
    }
    fn turns(&self) -> &Arc<Turns> {
        &self.turns
    }
    fn running(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }
    fn alive(&self) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        let alive = match self.live.try_lock() {
            Ok(mut live) => live.as_mut().is_some_and(|l| l.transport.alive()),
            Err(std::sync::TryLockError::WouldBlock) => return true,
            Err(std::sync::TryLockError::Poisoned(_)) => false,
        };
        if !alive {
            self.close();
        }
        alive
    }
    fn run_dyn(
        &self,
        turn: &TurnGuard,
        text: &str,
        on_event: &mut dyn FnMut(Event),
    ) -> Result<Vec<String>, CodexError> {
        let deadline = turn.claude_deadline(&self.turns, || self.stopped.store(false, Ordering::SeqCst))?;
        {
            let _last = self.last.lock().unwrap();
            if self.closed.load(Ordering::SeqCst) {
                return Err(CodexError::ContextLost);
            }
            if self.active.swap(true, Ordering::SeqCst) {
                return Err(CodexError::Busy);
            }
        }
        let result = (|| {
            if self.stopped.swap(false, Ordering::SeqCst) {
                return Err(CodexError::NotSent);
            }
            let timeout = deadline
                .checked_duration_since(Instant::now())
                .ok_or(CodexError::Timeout)?;
            let mut live = self.live.lock().unwrap();
            let live = live.as_mut().ok_or(CodexError::ContextLost)?;
            let result = live.transport.turn(text, timeout, |event| {
                if self.closed.load(Ordering::SeqCst) || self.stopped.load(Ordering::SeqCst) {
                    return;
                }
                match event {
                    protocol::Message::Text(text) => {
                        let piece = Piece {
                            item: self.id.clone(),
                            text,
                        };
                        on_event(Event::Text(&piece));
                    }
                    protocol::Message::Usage(usage) => on_event(Event::Usage(usage)),
                    _ => (),
                }
            });
            self.stopped.store(false, Ordering::SeqCst);
            if self.closed.load(Ordering::SeqCst) {
                Err(CodexError::ContextLost)
            } else {
                result.map(|s| vec![s])
            }
        })();
        {
            let mut last = self.last.lock().unwrap();
            *last = Instant::now();
            self.active.store(false, Ordering::SeqCst);
        }
        if result.is_err()
            && !matches!(
                result,
                Err(CodexError::TextTooLong | CodexError::NotSent | CodexError::Stopped)
            )
        {
            self.close();
        }
        if self.closed.load(Ordering::SeqCst) {
            self.live.lock().unwrap().take();
        }
        result
    }
    fn send_turn_dyn(
        &self,
        label: u64,
        text: &str,
        timeout: Duration,
        on_piece: &mut dyn FnMut(&Piece),
    ) -> Result<Vec<String>, CodexError> {
        let turn = self.turns.begin(label, timeout)?;
        self.run_dyn(&turn, text, &mut |event| {
            if let Event::Text(piece) = event {
                on_piece(piece)
            }
        })
    }
    fn steer(&self, _: u64, _: &str, _: Duration) -> Result<Steered, CodexError> {
        Err(unsupported())
    }
    fn stop(&self) {
        self.stop_at(None);
    }
    fn stop_at(&self, label: Option<u64>) {
        self.turns.claude_stop(label, || self.stopped.store(true, Ordering::SeqCst));
    }
    fn close(&self) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            self.kill();
        }
        if !self.active.load(Ordering::SeqCst) {
            self.live.lock().unwrap().take();
        }
    }
    fn release(&self) -> bool {
        self.turns.claude_release_idle(|| self.close())
    }
    fn in_use(&self, _: Duration) -> Option<InUse> {
        None
    }
    fn mcp_servers(&self, _: Duration) -> Result<Vec<McpServer>, CodexError> {
        Err(unsupported())
    }
    fn request(&self, _: &'static str, _: Value) -> Result<Value, CodexError> {
        Err(unsupported())
    }
    #[cfg(test)]
    fn process_id(&self) -> u32 {
        self.group.lock().unwrap().unwrap_or(0) as u32
    }
    #[cfg(test)]
    fn command_groups(&self) -> Vec<libc::pid_t> {
        Vec::new()
    }
}
impl Drop for ClaudeSession {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    #[ignore = "uses the owner-authorized Thoth smoke account and sends four messages to Claude"]
    fn live_haiku_remembers_context_and_keeps_the_session_after_stop() {
        let data = std::env::var_os("THOTH_CLAUDE_SMOKE_DATA")
            .map(PathBuf::from)
            .expect("set THOTH_CLAUDE_SMOKE_DATA to the signed-in smoke app data");
        assert_eq!(
            data.file_name().and_then(|name| name.to_str()),
            Some("dev.hotaq.agentworkspace.claudesmoke")
        );
        assert!(crate::runtime::auth_status(&data, "default").unwrap().logged_in);
        let timeout = Duration::from_secs(35);
        let engine = ClaudeEngine::new(data, "default".into(), "claude-haiku-5-5".into());
        let session = engine.new_chat_in(Arc::default(), timeout, "").unwrap();
        let ask = |turn, text| {
            session
                .send_turn_dyn(turn, text, timeout, &mut |_| {})
                .unwrap_or_else(|error| panic!("turn {turn}: {error:?}"))
        };

        let stop_turn = if std::env::var_os("THOTH_CLAUDE_SMOKE_STOP_ONLY").is_some() {
            1
        } else {
            assert!(ask(1, "Remember the word windmill-47 for this chat. Reply only OK.")
                .join("")
                .contains("OK"));
            assert!(ask(2, "What word did I ask you to remember? Reply only with that word.")
                .join("")
                .contains("windmill-47"));
            3
        };

        let mut streamed = false;
        let stopped = session.send_turn_dyn(
            stop_turn,
            "Write the numbers from 1 to 2000, one number per line, without commentary.",
            timeout,
            &mut |_| {
                if !streamed {
                    streamed = true;
                    session.stop_at(Some(stop_turn));
                }
            },
        );
        assert!(streamed, "no response arrived before Stop");
        assert_eq!(stopped.unwrap_err(), CodexError::Stopped);
        assert!(session.alive());
        assert!(ask(stop_turn + 1, "Reply only with PONG.").join("").contains("PONG"));
        session.close();
    }

    fn fake_session(mode: &str, idle: Duration) -> Arc<ClaudeSession> {
        let cwd = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-gate.py");
        let child = Command::new("/usr/bin/python3")
            .arg(fixture)
            .arg(mode)
            .env("FAKE_CWD", &cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        let id = "01234567-89ab-cdef-0123-456789abcdef".to_owned();
        let transport = process::Transport::new(child, "model-a", cwd, &id).unwrap();
        let group = transport.group();
        let stopped = transport.stop_handle();
        let session = Arc::new(ClaudeSession {
            id,
            turns: Arc::default(),
            live: Mutex::new(Some(Live {
                transport,
                #[cfg(target_os = "macos")]
                _runtime: None,
                _permit: Permit::take().unwrap(),
            })),
            group,
            closed: AtomicBool::new(false),
            active: AtomicBool::new(false),
            stopped,
            last: Mutex::new(Instant::now()),
        });
        ClaudeSession::watch_idle(&session, idle);
        session
    }
    #[test]
    fn session_keeps_context_until_idle_close() {
        let _lock = TEST_LOCK.lock().unwrap();
        let session = fake_session("repeat-ok", Duration::from_millis(300));
        assert_eq!(
            session
                .send_turn_dyn(1, "first", Duration::from_secs(2), &mut |_| {})
                .unwrap(),
            ["hello-1"]
        );
        assert_eq!(
            session
                .send_turn_dyn(2, "second", Duration::from_secs(2), &mut |_| {})
                .unwrap(),
            ["hello-2"]
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        while !session.closed.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(session.closed.load(Ordering::SeqCst));
        assert!(session.live.lock().unwrap().is_none());
        assert_eq!(
            session
                .send_turn_dyn(3, "again", Duration::from_secs(1), &mut |_| {})
                .unwrap_err(),
            CodexError::ContextLost
        );
    }
    #[test]
    fn release_refuses_a_turn_that_has_begun() {
        let _lock = TEST_LOCK.lock().unwrap();
        let session = fake_session("ok", Duration::from_secs(10));
        let turn = session.turns.begin(1, Duration::from_secs(2)).unwrap();
        assert!(!session.release());
        drop(turn);
        assert!(session.release());
        assert_eq!(
            session
                .send_turn_dyn(2, "again", Duration::from_secs(1), &mut |_| {})
                .unwrap_err(),
            CodexError::ContextLost
        );
    }

    #[test]
    fn idle_cannot_close_a_reserved_turn() {
        let _lock = TEST_LOCK.lock().unwrap();
        let session = fake_session("ok", Duration::from_millis(100));
        let guard = session.turns.begin(1, Duration::from_secs(3)).unwrap();
        std::thread::sleep(Duration::from_millis(350));
        assert!(session.alive());
        drop(guard);
        let deadline = Instant::now() + Duration::from_secs(3);
        while session.alive() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!session.alive());
    }

    #[test]
    fn stop_before_send_keeps_session() {
        let _lock = TEST_LOCK.lock().unwrap();
        let session = fake_session("ok", Duration::from_secs(10));
        let guard = session.turns.begin(1, Duration::from_secs(2)).unwrap();
        session.stop();
        assert_eq!(
            session.run_dyn(&guard, "first", &mut |_| {}).unwrap_err(),
            CodexError::NotSent
        );
        drop(guard);
        assert_eq!(
            session
                .send_turn_dyn(2, "again", Duration::from_secs(2), &mut |_| {})
                .unwrap(),
            ["hello-1"]
        );
        session.close();
    }

    fn stop_after_text(mode: &str) -> (Arc<ClaudeSession>, Result<Vec<String>, CodexError>) {
        let session = fake_session(mode, Duration::from_secs(20));
        let worker_session = Arc::clone(&session);
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            worker_session.send_turn_dyn(1, "first", Duration::from_secs(8), &mut |_| {
                let _ = tx.send(());
            })
        });
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        session.stop();
        (session, worker.join().unwrap())
    }

    #[test]
    fn acknowledged_interrupt_keeps_the_session_and_context() {
        let _lock = TEST_LOCK.lock().unwrap();
        for mode in ["interrupt-ok", "interrupt-result-first"] {
            let (session, result) = stop_after_text(mode);
            assert_eq!(result.unwrap_err(), CodexError::Stopped);
            assert!(session.alive());
            assert_eq!(
                session
                    .send_turn_dyn(2, "again", Duration::from_secs(2), &mut |_| {})
                    .unwrap(),
                ["hello-2"]
            );
            session.close();
        }
    }

    #[test]
    fn acknowledged_interrupt_returns_before_delayed_terminal_record() {
        let _lock = TEST_LOCK.lock().unwrap();
        let started = Instant::now();
        let (session, result) = stop_after_text("interrupt-delayed-result");
        assert_eq!(result.unwrap_err(), CodexError::Stopped);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(
            session
                .send_turn_dyn(2, "again", Duration::from_secs(8), &mut |_| {})
                .unwrap(),
            ["hello-2"]
        );
        session.close();
    }

    #[test]
    fn draining_rejects_an_unbounded_event_flood() {
        let _lock = TEST_LOCK.lock().unwrap();
        let (session, result) = stop_after_text("interrupt-flood");
        assert_eq!(result.unwrap_err(), CodexError::Stopped);
        assert!(matches!(
            session.send_turn_dyn(2, "again", Duration::from_secs(8), &mut |_| {}),
            Err(CodexError::Protocol(_))
        ));
        assert!(!session.alive());
    }

    #[test]
    fn missing_or_invalid_interrupt_response_loses_context() {
        let _lock = TEST_LOCK.lock().unwrap();
        for mode in [
            "interrupt-timeout",
            "interrupt-wrong-id",
            "interrupt-rejected",
            "interrupt-malformed",
        ] {
            let (session, result) = stop_after_text(mode);
            assert_eq!(result.unwrap_err(), CodexError::ContextLost, "{mode}");
            assert_eq!(
                session
                    .send_turn_dyn(2, "again", Duration::from_secs(1), &mut |_| {})
                    .unwrap_err(),
                CodexError::ContextLost
            );
        }
    }

    #[test]
    fn group_cannot_be_signalled_after_reap() {
        let _lock = TEST_LOCK.lock().unwrap();
        let session = fake_session("ok", Duration::from_secs(10));
        let group = Arc::clone(&session.group);
        session.close();
        assert!(!process::signal(&group));
        assert!(group.lock().unwrap().is_none());
    }

    #[test]
    fn close_from_stream_callback_does_not_deadlock() {
        let _lock = TEST_LOCK.lock().unwrap();
        let session = fake_session("stream-delay", Duration::from_secs(10));
        let worker_session = Arc::clone(&session);
        let callback_session = Arc::clone(&session);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result =
                worker_session.send_turn_dyn(1, "first", Duration::from_secs(4), &mut |_| {
                    callback_session.close()
                });
            tx.send(result).unwrap();
        });
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap_err(),
            CodexError::ContextLost
        );
    }

    #[test]
    fn engine_close_ends_every_session() {
        let _lock = TEST_LOCK.lock().unwrap();
        let one = fake_session("ok", Duration::from_secs(10));
        let two = fake_session("ok", Duration::from_secs(10));
        let engine = ClaudeEngine::new(PathBuf::new(), "test".into(), "model-a".into());
        engine
            .sessions
            .lock()
            .unwrap()
            .extend([Arc::downgrade(&one), Arc::downgrade(&two)]);
        engine.close();
        assert!(!one.alive() && !two.alive());
    }

    #[test]
    fn process_cap_is_three() {
        let _lock = TEST_LOCK.lock().unwrap();
        let a = Permit::take().unwrap();
        let b = Permit::take().unwrap();
        let c = Permit::take().unwrap();
        assert!(matches!(Permit::take(), Err(CodexError::Busy)));
        drop((a, b, c));
        assert!(Permit::take().is_ok());
    }
}
