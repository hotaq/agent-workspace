//! Test helpers shared by the codex and chat tests: a fake `codex app-server`.

use crate::codex::{ask, CodexError};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub const SHORT: Duration = Duration::from_secs(10);

/// Makes `dir/codex`, a fake `codex` that runs `py` with `vars` (the file `dir/launch.env`). It is a symlink to the committed
/// `tests/fake-launch.sh`, never a script written here and run at once: a thread that forks while a script is still
/// open for writing hands the open file to its child until that child execs, and running the script meanwhile fails
/// with "Text file busy", which `Proc` reports as "could not start the app-server" (issue #137, Linux CI).
fn stand_in(dir: &Path, py: &str, vars: &[(&str, String)]) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    // FAKE_PY is a shell variable only (not exported): some fakes report the names of the variables they got
    let mut env = format!("FAKE_PY='{}'\n", root.join(py).display());
    for (name, value) in vars {
        env.push_str(&format!("{name}='{value}'\nexport {name}\n"));
    }
    std::fs::write(dir.join("launch.env"), env).unwrap(); // read by the launcher (`.`), never executed
    std::os::unix::fs::symlink(root.join("fake-launch.sh"), dir.join("codex")).unwrap();
}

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
        stand_in(&dir, "fake-codex.py", &[("FAKE_MODE", mode.into()), ("FAKE_PID_FILE", dir.join("pids").display().to_string())]);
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

// ---- S10: a fake folder app-server (tests/fake-codex-folder.py) ----

/// The S10 stand-in for a folder chat's app-server. Its environment is cleared by the app, so the mode and the
/// folder for its reports are written into its script.
pub struct FolderFake {
    dir: PathBuf,
}

impl FolderFake {
    pub fn new(mode: &str) -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aw-fake-folder-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        stand_in(&dir, "fake-codex-folder.py", &[("FAKE_MODE", mode.into()), ("FAKE_DIR", dir.display().to_string())]);
        Self { dir }
    }

    pub fn program(&self) -> String {
        self.dir.join("codex").to_string_lossy().into_owned()
    }

    /// The mode of the processes started from now on (`launch.env` is read at each start; the later line wins)
    pub fn set_mode(&self, mode: &str) {
        std::fs::write(self.dir.join("launch.env"), format!("{}FAKE_MODE='{mode}'\n", self.read("launch.env"))).unwrap();
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap_or_default()
    }

    /// The params of every `method` request the fake got, in order
    pub fn requests(&self, method: &str) -> Vec<serde_json::Value> {
        self.read("requests.jsonl")
            .lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
            .filter(|r| r["method"] == method)
            .map(|r| r["params"].clone())
            .collect()
    }

    /// The params of the last `method` request
    pub fn request(&self, method: &str) -> serde_json::Value {
        self.requests(method).pop().unwrap_or_else(|| panic!("the fake never got {method}"))
    }

    /// The command line of the latest start
    pub fn args(&self) -> String {
        self.read("args")
    }

    /// S28: the steps the next "memory script" turn sends (see the fake's header)
    pub fn script(&self, steps: &serde_json::Value) {
        std::fs::write(self.dir.join("script"), steps.to_string()).unwrap();
    }

    /// S28: what the app answered to each request of the script, in order
    pub fn replies(&self) -> Vec<serde_json::Value> {
        self.read("replies.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// Kills every process started so far, as a crash would
    pub fn kill(&self) {
        for pid in self.read("pids").lines().filter_map(|l| l.split(' ').next()) {
            let _ = Command::new("kill").args(["-9", pid]).stderr(Stdio::null()).status();
        }
    }

    /// The environment variable names of the latest start
    pub fn env(&self) -> Vec<String> {
        self.read("env").lines().map(str::to_owned).collect()
    }

    pub fn start_count(&self) -> usize {
        self.read("pids").lines().count()
    }

    pub fn never_started(&self) -> bool {
        self.start_count() == 0
    }

    /// How many of the fake processes started so far are running now
    pub fn running(&self) -> usize {
        let alive = |pid: &str| Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success();
        self.read("pids").lines().filter_map(|l| l.split(' ').next()).filter(|p| alive(p)).count()
    }

    /// The process group of the running "slow command", once started
    pub fn command_group(&self) -> Option<i32> {
        self.read("group").trim().parse().ok()
    }

    /// The process group of the command started as a Stop came in ("command during stop")
    pub fn command_group2(&self) -> Option<i32> {
        self.read("group2").trim().parse().ok()
    }

    pub fn wait_until(&self, done: impl Fn() -> bool) {
        let until = std::time::Instant::now() + SHORT;
        while !done() {
            assert!(std::time::Instant::now() < until, "timed out waiting for the fake");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Every fake process has exited and its private folder is gone
    pub fn assert_none_running(&self) {
        for line in self.read("pids").lines() {
            let (pid, cwd) = line.split_once(' ').unwrap();
            self.wait_until(|| !Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success());
            assert!(!Path::new(cwd).exists(), "work folder {cwd} was left behind");
        }
    }
}

impl Drop for FolderFake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ---- S8: a fake app-server with many saved threads (tests/fake-codex-hub.py) ----

/// The S8 stand-in: one process, many threads, a store file standing in for `~/.codex`, and a log of every method
/// it received. The store outlives the process, so a test can kill it and start again like after a crash.
pub struct HubFake {
    dir: PathBuf,
}

impl HubFake {
    /// `seed` = (threads in the app folder, threads of a CLI project elsewhere); `missing` = seeded threads whose file is gone
    pub fn new(mode: &str, seed: (usize, usize), missing: &[usize]) -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aw-fake-hub-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing: Vec<String> = missing.iter().map(|i| i.to_string()).collect();
        let vars = [
            ("FAKE_MODE", mode.to_owned()),
            ("FAKE_SEED", format!("{},{}", seed.0, seed.1)),
            ("FAKE_MISSING", missing.join(",")),
            ("FAKE_STORE", dir.join("store.json").display().to_string()),
            ("FAKE_LOG", dir.join("methods").display().to_string()),
            ("FAKE_PID_FILE", dir.join("pids").display().to_string()),
        ];
        stand_in(&dir, "fake-codex-hub.py", &vars);
        Self { dir }
    }

    pub fn program(&self) -> String {
        self.dir.join("codex").to_string_lossy().into_owned()
    }

    /// Every method the fake received, in order, over all its processes
    pub fn methods(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("methods"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// With FAKE_MODE `resume_wait`: waits until a `thread/resume` is held
    pub fn wait_for_held_resume(&self) {
        let until = std::time::Instant::now() + SHORT;
        while !self.dir.join("methods.resume").exists() {
            assert!(std::time::Instant::now() < until, "the fake never got a thread/resume");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// With FAKE_MODE `resume_wait`: lets the held `thread/resume` (and every later one) answer
    pub fn let_resume_go(&self) {
        std::fs::write(self.dir.join("methods.go"), "").unwrap();
    }

    /// The `model` and `effort` keys of every `turn/start`, in order (an empty object: neither was sent)
    pub fn turn_picks(&self) -> Vec<serde_json::Value> {
        std::fs::read_to_string(self.dir.join("methods.turns")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// The items of every `thread/inject_items`, in order (S18 L2)
    pub fn injects(&self) -> Vec<serde_json::Value> {
        std::fs::read_to_string(self.dir.join("methods.injects")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// The `developerInstructions` of every `thread/start`, in order
    pub fn start_instructions(&self) -> Vec<serde_json::Value> {
        std::fs::read_to_string(self.dir.join("methods.starts")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// S28: the JSON lines of `FAKE_LOG` + `.<ext>`: `inits` (the `initialize` params), `startparams` (each `thread/start`'s), `replies` (what the app
    /// answered to each request of the fake)
    pub fn lines(&self, ext: &str) -> Vec<serde_json::Value> {
        std::fs::read_to_string(self.dir.join(format!("methods.{ext}"))).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// S28, with FAKE_MODE `memory`: what the next turn sends right after it starts (see the fake's header)
    pub fn script(&self, steps: &serde_json::Value) {
        std::fs::write(self.dir.join("store.json.script"), steps.to_string()).unwrap();
    }

    /// The saved threads (what `~/.codex` would hold), by id
    pub fn store(&self) -> serde_json::Value {
        serde_json::from_str(
            &std::fs::read_to_string(self.dir.join("store.json")).unwrap_or_else(|_| "{}".into()),
        )
        .unwrap()
    }

    /// Replaces the saved threads (to make a file go missing between two steps of a test)
    pub fn set_store(&self, store: &serde_json::Value) {
        std::fs::write(self.dir.join("store.json"), store.to_string()).unwrap();
    }

    fn alive_pids(&self) -> Vec<String> {
        let started = std::fs::read_to_string(self.dir.join("pids")).unwrap_or_default();
        let alive = |pid: &str| Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success();
        started.lines().filter_map(|l| l.split(' ').next()).filter(|p| alive(p)).map(str::to_owned).collect()
    }

    /// Waits until the fake has received `method`
    pub fn wait_for_method(&self, method: &str) {
        let until = std::time::Instant::now() + SHORT;
        while !self.methods().iter().any(|m| m == method) {
            assert!(std::time::Instant::now() < until, "the fake never got {method}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// At most one fake process runs (the current hub's)
    pub fn assert_no_process_but_one(&self) {
        let alive = self.alive_pids();
        assert!(alive.len() <= 1, "fake hubs still running: {alive:?}");
    }

    pub fn assert_no_process(&self) {
        let started = std::fs::read_to_string(self.dir.join("pids")).unwrap_or_default();
        for pid in started.lines().filter_map(|l| l.split(' ').next()) {
            let alive = Command::new("kill")
                .args(["-0", pid])
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success();
            assert!(!alive, "fake hub {pid} is still running");
        }
    }
}

impl Drop for HubFake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The folder the fake's CLI threads use (not the app folder)
pub fn hub_cli_dir() -> &'static str {
    "/elsewhere/cli-project"
}

/// The id of the fake's i-th seeded thread (the app folder's come first, then the CLI ones)
pub fn hub_seed_id(i: u128) -> String {
    uuid_string(0x01A2_3C00_0000_7000_8000_0000_0000_0000 + i)
}

fn uuid_string(v: u128) -> String {
    let h = format!("{v:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

#[cfg(test)]
mod hub_fake {
    //! The S8 fake behaves like real Codex 0.169.0 did in docs/probes/s8-resume-probe.log and s8-concurrency-probe.log.
    //! A bare JSON-RPC client drives it, so these tests do not depend on the hub code they will later test.
    use super::*;
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader, Write};
    use std::sync::mpsc::{Receiver, channel};

    /// A private empty folder (0700), as the hub will make
    struct AppFolder(PathBuf);
    impl AppFolder {
        fn new() -> Self {
            use std::os::unix::fs::DirBuilderExt;
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("aw-hub-folder-{}-{n}", std::process::id()));
            std::fs::DirBuilder::new().mode(0o700).create(&p).unwrap();
            Self(std::fs::canonicalize(p).unwrap())
        }
        fn path(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
    }
    impl Drop for AppFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Client {
        child: std::process::Child,
        stdin: std::process::ChildStdin,
        lines: Receiver<Value>,
        id: u64,
        notes: Vec<Value>,
    }

    impl Client {
        fn start(fake: &HubFake, folder: &AppFolder) -> Self {
            let mut child = Command::new(fake.program())
                .args(["app-server", "--disable", "shell_tool"])
                .current_dir(&folder.0)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let stdin = child.stdin.take().unwrap();
            let out = child.stdout.take().unwrap();
            let (tx, lines) = channel();
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if tx.send(serde_json::from_str(&line).unwrap()).is_err() {
                        break;
                    }
                }
            });
            Self {
                child,
                stdin,
                lines,
                id: 0,
                notes: vec![],
            }
        }

        fn send(&mut self, method: &str, params: Value) -> u64 {
            self.id += 1;
            writeln!(
                self.stdin,
                "{}",
                json!({ "id": self.id, "method": method, "params": params })
            )
            .unwrap();
            self.id
        }

        /// The reply to one request; notifications that come meanwhile are kept in `notes`
        fn request(&mut self, method: &str, params: Value) -> Value {
            let id = self.send(method, params);
            loop {
                let m = self
                    .lines
                    .recv_timeout(SHORT)
                    .expect("no reply from the fake");
                if m.get("method").is_none() && m["id"] == id {
                    return m;
                }
                self.notes.push(m);
            }
        }

        /// Notifications until `turn/completed` for each of `threads`, plus what was already kept
        fn until_done(&mut self, threads: &[&str]) -> Vec<Value> {
            let mut out = std::mem::take(&mut self.notes);
            let done = |out: &[Value], t: &str| {
                out.iter()
                    .any(|m| m["method"] == "turn/completed" && m["params"]["threadId"] == t)
            };
            while !threads.iter().all(|t| done(&out, t)) {
                out.push(self.lines.recv_timeout(SHORT).expect("turn did not end"));
            }
            out
        }

        fn safe(folder: &AppFolder) -> Value {
            json!({ "cwd": folder.path(), "sandbox": "read-only", "approvalPolicy": "never" })
        }

        fn new_thread(&mut self, folder: &AppFolder) -> String {
            let mut p = Self::safe(folder);
            p["ephemeral"] = json!(false);
            self.request("thread/start", p)["result"]["thread"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        }

        fn turn(&mut self, thread: &str, text: &str) -> String {
            let r = self.request(
                "turn/start",
                json!({ "threadId": thread, "input": [{ "type": "text", "text": text }] }),
            );
            r["result"]["turn"]["id"].as_str().unwrap().to_owned()
        }

        fn list_all(&mut self, cwd: &str) -> Vec<String> {
            let (mut ids, mut cursor) = (vec![], Value::Null);
            loop {
                let r = self.request(
                    "thread/list",
                    json!({ "cwd": cwd, "limit": 50, "cursor": cursor }),
                );
                ids.extend(
                    r["result"]["data"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|t| t["id"].as_str().unwrap().to_owned()),
                );
                cursor = r["result"]["nextCursor"].clone();
                if cursor.is_null() {
                    return ids;
                }
            }
        }
    }

    impl Drop for Client {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[test]
    fn two_threads_answer_at_once_and_every_event_names_its_thread() {
        let (fake, folder) = (HubFake::new("ok", (0, 0), &[]), AppFolder::new());
        let mut c = Client::start(&fake, &folder);
        let (a, b) = (c.new_thread(&folder), c.new_thread(&folder));
        c.turn(&a, "question A");
        c.turn(&b, "question B");
        let events = c.until_done(&[&a, &b]);
        // interleaved: deltas of A and B alternate at least once
        let deltas: Vec<&str> = events
            .iter()
            .filter(|m| m["method"] == "item/agentMessage/delta")
            .map(|m| m["params"]["threadId"].as_str().unwrap())
            .collect();
        assert!(deltas.windows(2).any(|w| w[0] != w[1]), "{deltas:?}");
        for t in [&a, &b] {
            let mine: Vec<&Value> = events
                .iter()
                .filter(|m| m["params"]["threadId"] == **t)
                .collect();
            let joined: String = mine
                .iter()
                .filter(|m| m["method"] == "item/agentMessage/delta")
                .map(|m| m["params"]["delta"].as_str().unwrap())
                .collect();
            let done = mine
                .iter()
                .find(|m| m["method"] == "item/completed")
                .unwrap();
            assert_eq!(joined.trim(), done["params"]["item"]["text"]);
        }
        assert!(
            events.iter().all(|m| m["params"]["threadId"].is_string()),
            "every event names its thread"
        );
        drop(c);
        fake.assert_no_process();
    }

    #[test]
    fn a_thread_is_saved_from_its_first_turn_and_listed_only_by_its_own_folder() {
        let (fake, folder) = (HubFake::new("ok", (0, 2), &[]), AppFolder::new());
        let mut c = Client::start(&fake, &folder);
        let empty = c.new_thread(&folder);
        let used = c.new_thread(&folder);
        c.turn(&used, "first question");
        c.until_done(&[&used]);
        assert_eq!(c.list_all(&folder.path()), vec![used.clone()]); // not the empty one, not the CLI ones
        assert!(fake.store().get(&empty).is_none());
        assert_eq!(c.list_all(hub_cli_dir()).len(), 2);
        // a list without a cwd filter shows the CLI threads too: that is why the hub always filters
        assert_eq!(
            c.request("thread/list", json!({}))["result"]["data"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn the_list_pages_over_120_chats_newest_first() {
        let (fake, folder) = (HubFake::new("ok", (120, 5), &[]), AppFolder::new());
        let mut c = Client::start(&fake, &folder);
        let first = c.request("thread/list", json!({ "cwd": folder.path(), "limit": 50 }));
        assert_eq!(first["result"]["data"].as_array().unwrap().len(), 50);
        assert!(first["result"]["nextCursor"].is_string());
        let all = c.list_all(&folder.path());
        assert_eq!(all.len(), 120);
        let oldest = hub_seed_id(0);
        assert_eq!(
            all.last(),
            Some(&oldest),
            "the oldest chat is on the last page"
        );
        assert!(
            !all.contains(&hub_seed_id(120)),
            "a CLI thread is never in the app folder's list"
        );
    }

    #[test]
    fn list_fail_mode_fails_page_two() {
        let (fake, folder) = (HubFake::new("list_fail", (60, 0), &[]), AppFolder::new());
        let mut c = Client::start(&fake, &folder);
        let first = c.request("thread/list", json!({ "cwd": folder.path(), "limit": 50 }));
        let cursor = first["result"]["nextCursor"].clone();
        assert!(
            c.request(
                "thread/list",
                json!({ "cwd": folder.path(), "cursor": cursor })
            )["error"]["code"]
                == -32603
        );
    }

    #[test]
    fn resume_rewrites_the_cwd_and_reports_the_effective_settings() {
        let (fake, folder) = (HubFake::new("ok", (0, 1), &[]), AppFolder::new());
        let mut c = Client::start(&fake, &folder);
        let cli = hub_seed_id(0);
        let mut p = Client::safe(&folder);
        p["threadId"] = json!(cli);
        p["excludeTurns"] = json!(true);
        let r = c.request("thread/resume", p);
        assert_eq!(r["result"]["approvalPolicy"], "never");
        assert_eq!(r["result"]["sandbox"]["type"], "readOnly");
        assert_eq!(r["result"]["thread"]["turns"], json!([]));
        // the CLI thread now belongs to the app folder, as on real Codex: the hub must check ownership before resume
        assert_eq!(fake.store()[&cli]["cwd"], folder.path());
    }

    #[test]
    fn unsafe_resume_mode_answers_another_approval_policy() {
        let (fake, folder) = (HubFake::new("unsafe_resume", (1, 0), &[]), AppFolder::new());
        let mut c = Client::start(&fake, &folder);
        let mut p = Client::safe(&folder);
        p["threadId"] = json!(hub_seed_id(0));
        assert_eq!(
            c.request("thread/resume", p)["result"]["approvalPolicy"],
            "on-request"
        );
    }

    #[test]
    fn a_missing_file_gives_32600_and_drops_out_of_the_list() {
        let (fake, folder) = (HubFake::new("ok", (3, 0), &[1]), AppFolder::new());
        let mut c = Client::start(&fake, &folder);
        assert_eq!(c.list_all(&folder.path()).len(), 2);
        let mut p = Client::safe(&folder);
        p["threadId"] = json!(hub_seed_id(1));
        assert_eq!(c.request("thread/resume", p)["error"]["code"], -32600);
    }

    #[test]
    fn turns_list_pages_the_history_with_steers_as_user_messages() {
        let (fake, folder) = (HubFake::new("ok", (0, 0), &[]), AppFolder::new());
        let mut c = Client::start(&fake, &folder);
        let t = c.new_thread(&folder);
        let turn = c.turn(&t, "slow question");
        let r = c.request("turn/steer", json!({ "threadId": t, "expectedTurnId": turn, "input": [{ "type": "text", "text": "and this" }] }));
        assert_eq!(r["result"]["turnId"], turn);
        c.until_done(&[&t]);
        let r = c.request(
            "thread/turns/list",
            json!({ "threadId": t, "itemsView": "full", "sortDirection": "asc" }),
        );
        let kinds: Vec<&str> = r["result"]["data"][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["type"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["userMessage", "userMessage", "agentMessage"]); // the cut-off message is not saved
        let _ = fake;
    }

    #[test]
    fn a_crash_saves_running_turns_as_interrupted_and_resume_works_after() {
        let (fake, folder) = (HubFake::new("ok", (0, 0), &[]), AppFolder::new());
        let mut c = Client::start(&fake, &folder);
        let (a, b) = (c.new_thread(&folder), c.new_thread(&folder));
        c.turn(&a, "slow question");
        c.turn(&b, "crash now");
        let status = c.child.wait().unwrap();
        assert!(!status.success());
        let mut c = Client::start(&fake, &folder);
        assert_eq!(c.list_all(&folder.path()).len(), 2);
        for t in [&a, &b] {
            let r = c.request(
                "thread/turns/list",
                json!({ "threadId": t, "itemsView": "full" }),
            );
            let last = &r["result"]["data"][0];
            assert_eq!(last["status"], "interrupted");
            assert_eq!(
                last["items"].as_array().unwrap().len(),
                1,
                "only the question is kept"
            );
        }
        let mut p = Client::safe(&folder);
        p["threadId"] = json!(a);
        assert!(c.request("thread/resume", p).get("result").is_some());
        c.turn(&a, "after the restart"); // (a text with "crash" in it would crash the fake again)
        assert!(c.until_done(&[&a]).iter().any(
            |m| m["method"] == "turn/completed" && m["params"]["turn"]["status"] == "completed"
        ));
    }

    #[test]
    fn the_log_lists_every_method_received() {
        let (fake, folder) = (HubFake::new("ok", (0, 0), &[]), AppFolder::new());
        let mut c = Client::start(&fake, &folder);
        c.request("initialize", json!({}));
        c.new_thread(&folder);
        drop(c);
        assert_eq!(fake.methods(), ["initialize", "thread/start"]);
    }
}
