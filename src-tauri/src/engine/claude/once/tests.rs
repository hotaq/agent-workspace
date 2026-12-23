use super::*;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder for one fake run, removed when the test ends
struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("thoth-s34-claude-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        Self(std::fs::canonicalize(dir).unwrap())
    }

    /// One run against `tests/fake-claude-once.py` in `case`
    fn run(&self, case: &str, text: &str, timeout: Duration, handle: &RunHandle) -> Result<Reply, CodexError> {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-once.py");
        let start = |session: &str| {
            let child = Command::new("/usr/bin/python3")
                .arg(&script)
                .arg(case)
                .env("FAKE_CWD", &self.0)
                .env("FAKE_SESSION_ID", session)
                .env("FAKE_PID_FILE", self.0.join("pid"))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .process_group(0)
                .spawn()
                .unwrap();
            Ok((child, self.0.clone(), ()))
        };
        ask_with(start, "model-a", text, timeout, handle)
    }

    fn pid(&self) -> Option<i32> {
        std::fs::read_to_string(self.0.join("pid")).ok()?.parse().ok()
    }

    /// The fake is gone: ended and reaped
    fn assert_ended(&self) {
        let pid = self.pid().expect("the fake ran");
        assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "the process of the run is still there");
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const LONG: Duration = Duration::from_secs(20);

#[test]
fn s34_one_answer_from_one_model_request_is_kept_with_its_input_tokens() {
    let dir = Dir::new();
    let reply = dir.run("ok", "[1]", LONG, &RunHandle::default());
    assert_eq!(reply.unwrap(), Reply { text: "read: [1]".into(), input_tokens: 60 });
    dir.assert_ended();
}

#[test]
fn s34_an_answer_that_came_with_a_tool_or_a_second_request_is_dropped() {
    for case in ["twice", "silent", "offers_tool", "uses_tool"] {
        let dir = Dir::new();
        let reply = dir.run(case, "[1]", LONG, &RunHandle::default());
        assert!(matches!(reply, Err(CodexError::Unsafe(_))), "{case}: {reply:?}");
        dir.assert_ended();
    }
}

#[test]
fn s34_an_answer_over_the_limit_is_dropped() {
    let dir = Dir::new();
    let reply = dir.run("ok", &"a".repeat(crate::codex::MAX_TEXT_BYTES), LONG, &RunHandle::default());
    assert!(matches!(reply, Err(CodexError::Protocol("the answer is too long"))), "{reply:?}");
    dir.assert_ended();
}

#[test]
fn s34_the_time_limit_ends_the_process() {
    let dir = Dir::new();
    let reply = dir.run("hang", "[1]", Duration::from_secs(2), &RunHandle::default());
    assert!(matches!(reply, Err(CodexError::Timeout)), "{reply:?}");
    dir.assert_ended();
}

#[test]
fn s34_cancel_ends_the_process() {
    let dir = Arc::new(Dir::new());
    let handle = Arc::new(RunHandle::default());
    let run = {
        let (dir, handle) = (dir.clone(), handle.clone());
        std::thread::spawn(move || dir.run("hang", "[1]", LONG, &handle))
    };
    let until = Instant::now() + LONG;
    while dir.pid().is_none() {
        assert!(Instant::now() < until, "the fake never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    let cancelled = Instant::now();
    handle.cancel();
    let reply = run.join().unwrap();
    assert!(matches!(reply, Err(CodexError::Stopped)), "{reply:?}");
    assert!(cancelled.elapsed() < Duration::from_secs(5), "Cancel does not wait for the time limit");
    dir.assert_ended();
}

#[test]
fn s34_a_run_cancelled_before_it_starts_answers_nothing() {
    let dir = Dir::new();
    let handle = RunHandle::default();
    handle.cancel();
    let reply = dir.run("ok", "[1]", LONG, &handle);
    assert!(matches!(reply, Err(CodexError::Stopped)), "{reply:?}");
}

#[test]
fn s34_a_text_over_the_limit_starts_nothing() {
    let dir = Dir::new();
    let text = "a".repeat(crate::codex::MAX_TEXT_BYTES + 1);
    let reply = dir.run("ok", &text, LONG, &RunHandle::default());
    assert!(matches!(reply, Err(CodexError::TextTooLong)), "{reply:?}");
    assert_eq!(dir.pid(), None);
}
