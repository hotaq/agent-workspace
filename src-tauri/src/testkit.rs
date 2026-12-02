//! Test helpers shared by the codex and chat tests: a fake `codex app-server`.

use crate::codex::{ask, CodexError};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub const SHORT: Duration = Duration::from_secs(10);

/// A small `codex` stand-in: a shell script that runs tests/fake-codex.py in one mode.
pub struct Fake {
    dir: PathBuf,
}

impl Fake {
    pub fn new(mode: &str) -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aw-fake-codex-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let py = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-codex.py");
        let script = format!(
            "#!/bin/sh\nFAKE_MODE={mode} FAKE_PID_FILE='{}' exec python3 '{}' \"$@\"\n",
            dir.join("pids").display(),
            py.display()
        );
        let bin = dir.join("codex");
        std::fs::write(&bin, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self { dir }
    }

    /// Path of the stand-in, to use where the real app passes "codex"
    pub fn program(&self) -> String {
        self.dir.join("codex").to_string_lossy().into_owned()
    }

    pub fn ask(&self, timeout: Duration) -> Result<String, CodexError> {
        self.ask_text("what time is it?", timeout)
    }

    pub fn ask_text(&self, text: &str, timeout: Duration) -> Result<String, CodexError> {
        ask(&self.program(), text, timeout)
    }

    /// True when no fake process was ever started for this test
    pub fn never_started(&self) -> bool {
        !self.dir.join("pids").exists()
    }

    /// How many fake processes have started so far (0 before the first)
    pub fn start_count(&self) -> usize {
        std::fs::read_to_string(self.dir.join("pids")).unwrap_or_default().lines().count()
    }

    /// Waits until the fake has started at least once
    pub fn wait_started(&self) {
        self.wait_until(|| !std::fs::read_to_string(self.dir.join("pids")).unwrap_or_default().is_empty());
    }

    pub fn wait_until(&self, done: impl Fn() -> bool) {
        let until = std::time::Instant::now() + SHORT;
        while !done() {
            assert!(std::time::Instant::now() < until, "timed out waiting for the fake");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// How many fake processes are running now
    pub fn running(&self) -> usize {
        let alive = |pid: &str| Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success();
        self.started().iter().filter(|(pid, _)| alive(pid)).count()
    }

    /// (pid, working folder) of every fake process started for this test
    pub fn started(&self) -> Vec<(String, String)> {
        let started = std::fs::read_to_string(self.dir.join("pids")).unwrap_or_default();
        assert!(!started.trim().is_empty(), "the fake never started");
        started.lines().map(|l| l.split_once(' ').unwrap()).map(|(p, c)| (p.into(), c.into())).collect()
    }

    pub fn assert_no_process(&self) {
        for (pid, _) in self.started() {
            let alive = Command::new("kill").args(["-0", &pid]).stderr(Stdio::null()).status().unwrap().success();
            assert!(!alive, "fake app-server {pid} is still running");
        }
    }

    /// Every fake process started for this test has exited and its private folder is gone.
    pub fn assert_none_running(&self) {
        self.assert_no_process();
        for (_, cwd) in self.started() {
            assert!(!Path::new(&cwd).exists(), "work folder {cwd} was left behind");
        }
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
