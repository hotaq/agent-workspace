//! Integration tests for saved Claude chats: restart, lazy open, `--resume`, idle-close, 4th chat,
//! delete, corrupt/huge/symlink files, mid-answer quit, concurrent sends, Stop while resuming, and 100-chat perf.
use super::*;
use crate::engine::claude::{TestSpawnFn, storage};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
pub(super) struct SpawnLog {
    calls: Mutex<Vec<(String, String, bool)>>,
    /// The `--effort` level each spawn was told (None = flag left out), in spawn order
    efforts: Mutex<Vec<Option<String>>>,
    /// When set, the fake CLI appends every control request it gets (and a `TURN` line per message) to this file
    ctl_log: Mutex<Option<PathBuf>>,
    /// While true, the fake CLI refuses every control request
    ctl_error: Mutex<bool>,
    /// Seconds the fake CLI waits before it answers a control request
    ctl_delay: Mutex<Option<Duration>>,
    init_delay: Mutex<Option<Duration>>,
    hold_file: Mutex<Option<PathBuf>>,
    /// While this file exists, the fake CLI takes a message and fails the turn
    fail_file: Mutex<Option<PathBuf>>,
    /// While this file exists, the fake CLI answers a message as a revoked sign-in does (api_retry, assistant error, failed result)
    auth_file: Mutex<Option<PathBuf>>,
    spawn_gate: Mutex<Option<Arc<(Mutex<bool>, std::sync::Condvar)>>>,
    fail_spawn: Mutex<bool>,
    /// S37: the model the fake CLI names in its init line, when not the one it was started with
    init_model: Mutex<Option<&'static str>>,
    /// S25 PR 1b: how the fake CLI answers `get_context_usage` (`FAKE_CTX`: a JSON body, `none` or `error`; unset: Probe P's numbers)
    ctx: Mutex<Option<String>>,
    /// Where the fake CLI writes each `get_context_usage` request it gets
    ctx_log: Mutex<Option<PathBuf>>,
    /// Whether the fake CLI streams the usage of a model call (no window) before each answer
    usage: Mutex<bool>,
    /// S25: how the fake CLI answers a bare `/compact` (`compact`, `compact-failed`, `compact-noboundary`, `compact-hang`); unset = a plain turn
    compact: Mutex<Option<&'static str>>,
}

impl SpawnLog {
    pub(super) fn spawner(self: &Arc<Self>) -> TestSpawnFn {
        let log = Arc::clone(self);
        Arc::new(move |data, account, model, id, resume, effort| {
            log.calls
                .lock()
                .unwrap()
                .push((id.to_owned(), model.to_owned(), resume));
            log.efforts.lock().unwrap().push(effort.map(str::to_owned));
            if let Some(gate) = log.spawn_gate.lock().unwrap().clone() {
                let (lock, cv) = &*gate;
                let mut open = lock.lock().unwrap();
                while !*open {
                    open = cv.wait(open).unwrap();
                }
            }
            if *log.fail_spawn.lock().unwrap() {
                return Err(CodexError::ProcessDied);
            }
            let cwd = crate::runtime::chat_cwd(data, account)
                .map_err(|_| CodexError::Unsafe("cwd unavailable"))?;
            let session_file = storage::test_session_path(data, account, id);
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-gate.py");
            let mut cmd = Command::new("/usr/bin/python3");
            cmd.arg(fixture)
                .arg("saved-session")
                .env("FAKE_CWD", &cwd)
                .env("FAKE_SESSION_ID", id)
                .env("FAKE_MODEL", log.init_model.lock().unwrap().unwrap_or(model))
                .env("FAKE_SESSION_FILE", &session_file)
                .env("FAKE_RESUME", if resume { "1" } else { "0" })
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .process_group(0);
            if let Some(delay) = *log.init_delay.lock().unwrap() {
                cmd.env("FAKE_INIT_DELAY_SECS", format!("{:.3}", delay.as_secs_f64()));
            }
            if let Some(hold) = log.hold_file.lock().unwrap().clone() {
                cmd.env("FAKE_HOLD_FILE", hold);
            }
            if let Some(fail) = log.fail_file.lock().unwrap().clone() {
                cmd.env("FAKE_FAIL_FILE", fail);
            }
            if let Some(auth) = log.auth_file.lock().unwrap().clone() {
                cmd.env("FAKE_AUTH_FILE", auth);
            }
            if let Some(mode) = *log.compact.lock().unwrap() {
                cmd.env("FAKE_COMPACT", mode);
            }
            if let Some(ctl) = log.ctl_log.lock().unwrap().clone() {
                cmd.env("FAKE_CTL_LOG", ctl);
            }
            if *log.ctl_error.lock().unwrap() {
                cmd.env("FAKE_CTL_ERROR", "1");
            }
            if let Some(delay) = *log.ctl_delay.lock().unwrap() {
                cmd.env("FAKE_CTL_DELAY_SECS", format!("{:.3}", delay.as_secs_f64()));
            }
            if let Some(ctx) = log.ctx.lock().unwrap().clone() {
                cmd.env("FAKE_CTX", ctx);
            }
            if let Some(path) = log.ctx_log.lock().unwrap().clone() {
                cmd.env("FAKE_CTX_LOG", path);
            }
            if *log.usage.lock().unwrap() {
                cmd.env("FAKE_USAGE", "1");
            }
            let child = cmd.spawn().map_err(|_| CodexError::ProcessDied)?;
            Ok((child, cwd))
        })
    }

    fn count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }

    fn last(&self) -> Option<(String, String, bool)> {
        self.calls.lock().unwrap().last().cloned()
    }
}

fn new_data_dir(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "thoth-claude-saved-{tag}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

struct DirCleanup(PathBuf);
impl Drop for DirCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_chats(program: &str, data: &Path, status: ClaudeStatus, idle: Duration, log: &Arc<SpawnLog>) -> Arc<Chats> {
    let chats = Arc::new(Chats::new(program, data.join("codex-chats")));
    chats.set_claude_test(status, idle, log.spawner());
    chats
}

fn send_claude_sync(chats: &Arc<Chats>, chat: &str, text: &str) -> Result<Answer, ErrorPayload> {
    let since = chats.epoch();
    let entry = chats.entry(chat).ok_or_else(|| not_open().in_chat(chat))?;
    let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
    let reserved = Chats::reserve(&entry, turn, text);
    let answer = chats.send_claude_with(chat, &entry, since, turn, reserved, text, |_| {}, |_| {}, |_| {}, |_| {})?;
    chats.keep_claude_turn(chat, &entry, text, &answer); // what `send_claude` does once the screen has the answer
    Ok(answer)
}

fn write_session(data: &Path, id: &str, body: &str) -> PathBuf {
    let path = storage::test_session_path(data, "default", id);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::set_permissions(path.parent().unwrap(), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    path
}

#[test]
fn claude_chat_persists_across_restart_opens_without_process_signed_out_and_resumes_on_send() {
    let data = new_data_dir("restart");
    let _clean = DirCleanup(data.clone());
    let fake_codex = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());

    let chat_id = {
        let chats = make_chats(&fake_codex.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
        let since = chats.epoch();
        let made = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap();
        // Empty new Claude chat is NOT in the index yet
        assert!(chats.index.get(&made.chat).unwrap().is_none());
        let ans = send_claude_sync(&chats, &made.chat, "Remember lantern-93\nmore text").unwrap();
        assert_eq!(ans.text, "new:Remember lantern-93\nmore text");
        assert!(chats.index.get(&made.chat).unwrap().is_some());

        // First page of chat_list has both codex and claude rows with engine field
        let page = chats.list(None, since).unwrap();
        assert!(page.chats.iter().any(|c| c.chat == made.chat && c.engine == EngineId::Claude && c.title == "Remember lantern-93"));
        assert!(page.chats.iter().any(|c| c.engine == EngineId::Codex));
        // Later page (cursor present) holds NO Claude rows; active Claude rows are on page 1
        let later = chats.list(Some("1"), since).unwrap();
        assert!(later.chats.iter().all(|c| c.engine != EngineId::Claude));
        let archived = chats.list_filtered(None, since, true).unwrap();
        assert!(archived.chats.iter().all(|c| c.chat != made.chat));

        chats.close();
        made.chat
    };

    // Restart: brand-new Chats on the SAME data dir, while SIGNED OUT!
    let log2 = Arc::new(SpawnLog::default());
    let chats2 = make_chats(&fake_codex.program(), &data, ClaudeStatus::SignedOut, Duration::from_secs(60), &log2);
    let since2 = chats2.epoch();

    // Still listed after restart
    let page = chats2.list(None, since2).unwrap();
    assert!(page.chats.iter().any(|c| c.chat == chat_id && c.engine == EngineId::Claude && c.title == "Remember lantern-93"));

    // Open returns history + engine + model WITHOUT starting any Claude process, even signed out
    let opened = chats2.open(&chat_id, since2).unwrap();
    assert!(!opened.loaded);
    assert_eq!(opened.engine, Some(EngineId::Claude));
    assert_eq!(opened.model.as_deref(), Some("claude-haiku-5-5"));
    assert_eq!(opened.turns.len(), 1);
    assert_eq!(opened.turns[0].status, "completed");
    assert_eq!(opened.turns[0].items[0].text, "Remember lantern-93\nmore text");
    assert_eq!(log2.count(), 0, "open must start no Claude process");
    assert_eq!(chats2.claude_live_processes(), 0);

    // Calling open again while loaded returns loaded: true and empty turns
    let again = chats2.open(&chat_id, since2).unwrap();
    assert!(again.loaded && again.turns.is_empty());
    assert_eq!(again.engine, Some(EngineId::Claude));

    // Sending while signed out fails with claude_not_ready without spawning
    let err = send_claude_sync(&chats2, &chat_id, "hello").unwrap_err();
    assert_eq!(err.kind, "claude_not_ready");
    assert_eq!(log2.count(), 0);

    // Release drops loaded state -> next open reloads turns from disk
    chats2.release(&chat_id);
    let reopened = chats2.open(&chat_id, since2).unwrap();
    assert!(!reopened.loaded && reopened.turns.len() == 1);
    assert_eq!(log2.count(), 0);

    // Sign in -> first send starts process with --resume (resume == true)
    chats2.set_claude_test_status(ClaudeStatus::Ready);
    let ans2 = send_claude_sync(&chats2, &chat_id, "What word?").unwrap();
    assert_eq!(ans2.text, "resumed:What word?");
    assert_eq!(log2.count(), 1);
    assert_eq!(log2.last(), Some((chat_id.clone(), "claude-haiku-5-5".into(), true)));
    chats2.close();
}

#[test]
fn idle_closed_claude_chat_resumes_on_next_send_instead_of_context_lost() {
    let data = new_data_dir("idle");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_millis(200), &log);
    let since = chats.epoch();

    let made = chats.new_claude_chat(since, Some("claude-sonnet-5-5")).unwrap();
    assert_eq!(send_claude_sync(&chats, &made.chat, "first").unwrap().text, "new:first");
    assert_eq!(chats.claude_live_processes(), 1);

    let deadline = Instant::now() + Duration::from_secs(3);
    while chats.claude_live_processes() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(chats.claude_live_processes(), 0, "idle watcher should stop process");

    let ans2 = send_claude_sync(&chats, &made.chat, "second").unwrap();
    assert_eq!(ans2.text, "resumed:second");
    assert_eq!(log.last(), Some((made.chat.clone(), "claude-sonnet-5-5".into(), true)));
    chats.close();
}

#[test]
fn fourth_claude_chat_evicts_longest_idle_and_refuses_only_when_all_three_answering() {
    let data = new_data_dir("fourth");
    let _clean = DirCleanup(data.clone());
    let hold = data.join("hold-answer");
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let c1 = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &c1, "one").unwrap();
    std::thread::sleep(Duration::from_millis(15));
    let c2 = chats.new_claude_chat(since, Some("claude-sonnet-5-5")).unwrap().chat;
    send_claude_sync(&chats, &c2, "two").unwrap();
    std::thread::sleep(Duration::from_millis(15));
    let c3 = chats.new_claude_chat(since, Some("claude-opus-5-5")).unwrap().chat;
    send_claude_sync(&chats, &c3, "three").unwrap();
    assert_eq!(chats.claude_live_processes(), 3);

    // 4th chat evicts c1 (longest idle)
    let c4 = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &c4, "four").unwrap();
    assert_eq!(chats.claude_live_processes(), 3);
    assert!(!chats.entry(&c1).unwrap().claude.as_ref().unwrap().has_process());

    // Evicted c1 can seamlessly resume via --resume when sent again
    assert_eq!(send_claude_sync(&chats, &c1, "back").unwrap().text, "resumed:back");
    assert_eq!(log.last().unwrap().2, true);

    // Hold answers on 3 live chats (c1, c3, c4) -> c2 (evicted) cannot resume and new chat is refused with claude_max_chats
    std::fs::write(&hold, "1").unwrap();
    *log.hold_file.lock().unwrap() = Some(hold.clone());
    // Restart fresh sessions with hold enabled by closing & reopening c1, c2, c3, c4
    chats.close();
    let chats2 = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since2 = chats2.epoch();
    for id in [&c1, &c2, &c3, &c4] {
        chats2.open(id, since2).unwrap();
    }
    let mut workers = Vec::new();
    for id in [c1.clone(), c2.clone(), c3.clone()] {
        let c = Arc::clone(&chats2);
        workers.push(std::thread::spawn(move || send_claude_sync(&c, &id, "busy")));
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while chats2.claude_live_processes() < 3 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(chats2.claude_live_processes(), 3);
    // All 3 live processes are answering -> 4th send and new_claude_chat both fail with claude_max_chats
    assert_eq!(send_claude_sync(&chats2, &c4, "blocked").unwrap_err().kind, "claude_max_chats");
    assert_eq!(chats2.new_claude_chat(since2, Some("claude-haiku-5-5")).unwrap_err().kind, "claude_max_chats");

    std::fs::remove_file(&hold).unwrap();
    for w in workers {
        assert!(w.join().unwrap().is_ok());
    }
    chats2.close();
}

#[test]
fn delete_stops_process_removes_files_allows_missing_blocks_busy_and_works_when_archived() {
    let data = new_data_dir("delete");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let c1 = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    let c2 = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &c1, "delete me").unwrap();
    send_claude_sync(&chats, &c2, "keep me").unwrap();
    let p1 = storage::test_session_path(&data, "default", &c1);
    let p1_sidecar = p1.with_extension("jsonl.lock");
    std::fs::write(&p1_sidecar, "lock").unwrap();
    std::fs::set_permissions(&p1_sidecar, std::fs::Permissions::from_mode(0o600)).unwrap();
    let p2 = storage::test_session_path(&data, "default", &c2);

    // Mismatched archived states are refused
    assert_eq!(chats.manage(&c1, since, ChatCommand::Unarchive), Err(CodexError::NotOurs));
    assert_eq!(chats.manage(&c1, since, ChatCommand::Delete { archived: true }), Err(CodexError::NotOurs));

    // Busy while answering -> refused for rename, archive, and delete
    let busy_guard = chats.entry(&c1).unwrap().turn.begin(99, Duration::from_secs(5)).unwrap();
    assert_eq!(chats.manage(&c1, since, ChatCommand::Rename("x".into())), Err(CodexError::Busy));
    assert_eq!(chats.manage(&c1, since, ChatCommand::Archive), Err(CodexError::Busy));
    assert_eq!(chats.manage(&c1, since, ChatCommand::Delete { archived: false }), Err(CodexError::Busy));
    drop(busy_guard);

    // Idle delete stops process, removes only c1 files, drops index entry
    chats.manage(&c1, since, ChatCommand::Delete { archived: false }).unwrap();
    assert!(!p1.exists() && !p1_sidecar.exists());
    assert!(p2.exists(), "other chat session file must remain untouched");
    assert!(chats.index.get(&c1).unwrap().is_none());
    assert!(chats.entry(&c1).is_none());
    assert_eq!(chats.claude_live_processes(), 1);

    // Missing session file does not block deleting c2 (including after archiving it)
    chats.manage(&c2, since, ChatCommand::Archive).unwrap();
    assert_eq!(chats.claude_live_processes(), 0, "archiving closes idle Claude process");
    assert_eq!(chats.manage(&c2, since, ChatCommand::Delete { archived: false }), Err(CodexError::NotOurs));
    std::fs::remove_file(&p2).unwrap();
    chats.manage(&c2, since, ChatCommand::Delete { archived: true }).unwrap();
    assert!(chats.index.get(&c2).unwrap().is_none());

    // Symlinked session file blocks delete AND keeps index entry so user is not misled
    let c3 = "33333333-3333-4333-8333-333333333333";
    chats.index.put(crate::store::Entry::claude_text(c3)).unwrap();
    let p3 = storage::test_session_path(&data, "default", c3);
    let target = data.join("outside-target");
    std::fs::write(&target, "keep").unwrap();
    std::os::unix::fs::symlink(&target, &p3).unwrap();
    assert!(matches!(chats.manage(c3, since, ChatCommand::Delete { archived: false }), Err(CodexError::Unsafe(_))));
    assert!(target.exists(), "symlink target must not be deleted");
    assert!(chats.index.get(c3).unwrap().is_some(), "index must stay when delete fails");
    chats.close();
}

#[test]
fn deleting_a_claude_chat_deletes_every_claude_session_it_had() {
    let data = new_data_dir("segments");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let chat = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &chat, "first session").unwrap();
    // the chat later had a second Claude session (an engine change makes one; this one is written by hand)
    let later = "44444444-4444-4444-8444-444444444444";
    let other = "55555555-5555-4555-8555-555555555555";
    let mut entry = chats.index.get(&chat).unwrap().unwrap();
    entry.later.push(crate::store::Segment { engine: crate::engine::EngineId::Claude, native: later.into() });
    chats.index.put(entry).unwrap();
    let p1 = storage::test_session_path(&data, "default", &chat);
    let p2 = write_session(&data, later, r#"{"type":"user","message":{"role":"user","content":"second"}}"#);
    let p3 = write_session(&data, other, r#"{"type":"user","message":{"role":"user","content":"not this chat's"}}"#);
    chats.manage(&chat, since, ChatCommand::Delete { archived: false }).unwrap();
    assert!(!p1.exists() && !p2.exists(), "every session of the chat is gone");
    assert!(p3.exists(), "a session of another chat is not");
    assert!(chats.index.get(&chat).unwrap().is_none());
    chats.close();
}

#[test]
fn a_codex_chat_that_changed_to_claude_opens_and_resumes_the_claude_session_and_a_delete_takes_both() {
    let data = new_data_dir("codex-home");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let home = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap(); // the hub puts its chats in the index
    // the chat began in Codex and is now in a Claude session (an engine change makes the row; this one is written by hand)
    let session = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &session, "what the Claude session said").unwrap();
    chats.index.remove(&session).unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Claude, native: session.clone() });
    chats.index.put(row).unwrap();
    // a session of the chat is not a chat of its own, not even when its engine says it has it
    assert!(chats.index.observe(&[crate::store::Entry::claude_text(&session)]).is_ok());
    assert_eq!(chats.index.all().unwrap().len(), 1);
    chats.close();

    // after a restart the chat opens in the session it is in now, under the id the screen knows, and a send resumes that session
    let log2 = Arc::new(SpawnLog::default());
    let chats2 = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log2);
    let since2 = chats2.epoch();
    assert!(chats2.is_claude_chat(&home));
    let opened = chats2.open(&home, since2).unwrap();
    assert_eq!((opened.chat.as_str(), opened.engine), (home.as_str(), Some(EngineId::Claude)));
    assert_eq!(opened.turns[0].items[0].text, "what the Claude session said");
    let answer = send_claude_sync(&chats2, &home, "What word?").unwrap();
    assert_eq!(answer.text, "resumed:What word?");
    assert_eq!(log2.last(), Some((session.clone(), "claude-haiku-5-5".into(), true)));
    assert_eq!(chats2.transcripts.read(&home).unwrap().len(), 2, "kept under the chat's own id");

    // a delete takes the Codex thread and the Claude session, and the row
    let file = storage::test_session_path(&data, "default", &session);
    assert!(file.exists());
    // a Claude session that cannot be deleted stops the delete before the Codex thread goes: nothing is lost and a retry works
    let kept = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(chats2.manage(&home, since2, ChatCommand::Delete { archived: false }).is_err());
    assert!(chats2.index.get(&home).unwrap().is_some());
    assert!(!fake.methods().iter().any(|m| m == "thread/delete"), "the home thread is still there");
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, kept).unwrap();
    chats2.manage(&home, since2, ChatCommand::Delete { archived: false }).unwrap();
    assert!(!file.exists() && chats2.index.get(&home).unwrap().is_none());
    assert_eq!(fake.methods().iter().filter(|m| *m == "thread/delete").count(), 1);
    chats2.close();
}

#[test]
fn a_delete_retried_after_the_home_thread_is_already_gone_still_takes_the_later_sessions_and_the_row() {
    let data = new_data_dir("home-gone");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let home = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap();
    let session = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &session, "said").unwrap();
    chats.index.remove(&session).unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Claude, native: session.clone() });
    chats.index.put(row).unwrap();
    let file = storage::test_session_path(&data, "default", &session);
    // the home thread is gone (an earlier delete took it, and its clean-up did not finish)
    chats.hub(since).unwrap().request("thread/delete", serde_json::json!({ "threadId": home })).unwrap();
    // everything of ours goes, but it is not said to be done: the thread may be somewhere Codex did not look
    assert_eq!(chats.manage(&home, since, ChatCommand::Delete { archived: false }), Err(CodexError::NotListed));
    assert!(!file.exists() && chats.index.get(&home).unwrap().is_none());
    // a chat that never had a later session is still "not ours" once its thread is gone
    chats.close();
}

#[test]
fn a_claude_chat_with_a_codex_session_loses_nothing_when_a_delete_cannot_reach_codex() {
    let data = new_data_dir("codex-away");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let home = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &home, "said").unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: crate::testkit::hub_seed_id(0) });
    chats.index.put(row).unwrap();
    let file = storage::test_session_path(&data, "default", &home);
    // Codex cannot be started: the error says so, the first session is still there and the chat can be deleted again
    let error = chats.manage(&home, since, ChatCommand::Delete { archived: false }).unwrap_err();
    assert!(!matches!(error, CodexError::NotOurs), "{error:?}");
    assert!(file.exists() && chats.index.get(&home).unwrap().is_some());
    chats.close();
}

#[test]
fn opening_a_codex_chat_that_is_in_a_later_thread_waits_for_the_lock_a_delete_takes() {
    let data = new_data_dir("open-lock");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (2, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let (home, later) = (crate::testkit::hub_seed_id(0), crate::testkit::hub_seed_id(1));
    chats.list(None, since).unwrap();
    chats.index.remove(&later).unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: later });
    chats.index.put(row).unwrap();
    // a delete holds the home thread's lock: an open of the chat (its later thread is the active one) waits for it
    let held = chats.open_lock(&home);
    let delete_in_progress = held.lock().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let opener = {
        let (chats, home) = (chats.clone(), home.clone());
        std::thread::spawn(move || tx.send(chats.open(&home, since).is_ok()).unwrap())
    };
    assert!(rx.recv_timeout(Duration::from_millis(400)).is_err(), "the open ran while a delete held the lock");
    drop(delete_in_progress);
    assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap());
    opener.join().unwrap();
    chats.close();
}

#[test]
fn opening_a_claude_chat_that_is_in_a_codex_thread_waits_for_the_lock_a_delete_takes() {
    let data = new_data_dir("open-lock-claude-home");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (2, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let later = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap();
    chats.index.remove(&later).unwrap();
    let home = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &home, "said").unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: later });
    chats.index.put(row).unwrap();
    chats.chats.lock().unwrap().remove(&home); // (as after a restart)
    // a delete holds the home session's lock: an open of the chat (its Codex thread is the active one) waits for it
    let held = chats.open_lock(&home);
    let delete_in_progress = held.lock().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let opener = {
        let (chats, home) = (chats.clone(), home.clone());
        std::thread::spawn(move || tx.send(chats.open(&home, since).is_ok()).unwrap())
    };
    assert!(rx.recv_timeout(Duration::from_millis(400)).is_err(), "the open ran while a delete held the lock");
    drop(delete_in_progress);
    assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap());
    opener.join().unwrap();
    chats.close();
}

#[test]
fn a_codex_chat_in_a_later_thread_resumes_under_the_home_lock_a_delete_takes() {
    let data = new_data_dir("resume-lock");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (2, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let (home, later) = (crate::testkit::hub_seed_id(0), crate::testkit::hub_seed_id(1));
    chats.list(None, since).unwrap();
    chats.index.remove(&later).unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: later });
    chats.index.put(row).unwrap();
    chats.open(&home, since).unwrap();
    let entry = chats.entry(&home).unwrap();
    *entry.conv.lock().unwrap() = None; // (Codex stopped)
    let held = chats.open_lock(&home);
    let delete_in_progress = held.lock().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let resumer = {
        let chats = chats.clone();
        std::thread::spawn(move || tx.send(chats.conversation(&entry, since).is_ok()).unwrap())
    };
    assert!(rx.recv_timeout(Duration::from_millis(400)).is_err(), "the resume ran while a delete held the lock");
    drop(delete_in_progress);
    assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap());
    resumer.join().unwrap();
    chats.close();
}

#[test]
fn a_claude_turn_is_kept_in_the_transcript_masked_and_delete_removes_it() {
    use crate::store::transcript_context::Role as R;
    let data = new_data_dir("transcript");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let c1 = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    let c2 = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    assert_eq!(chats.transcripts.read(&c1).unwrap(), vec![], "nothing before a turn");
    let key = concat!("sk-", "proj", "AbCdEfGhIjKlMnOpQrStUv12");
    let answer = send_claude_sync(&chats, &c1, &format!("remember {key} please")).unwrap();
    send_claude_sync(&chats, &c1, "second").unwrap();
    send_claude_sync(&chats, &c2, "other chat").unwrap();
    let said = chats.transcripts.read(&c1).unwrap();
    assert_eq!(said.len(), 4, "{said:?}");
    assert_eq!(said.iter().map(|m| m.role).collect::<Vec<_>>(), [R::User, R::Assistant, R::User, R::Assistant]);
    assert!(said[0].text.starts_with("remember ") && said[0].text.contains("[redacted]") && !said[0].text.contains(key));
    assert_eq!(said[1].text, crate::store::transcript_context::for_store(&answer.text));
    assert_eq!(said[2].text, "second");
    assert!(said.iter().all(|m| m.engine == EngineId::Claude && m.model.as_deref() == Some("claude-haiku-5-5") && m.segment == 0));
    let file = data.join("transcripts").join(format!("{c1}.jsonl"));
    assert!(!std::fs::read_to_string(&file).unwrap().contains(key));
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    // a chat's delete takes its transcript and no other
    chats.manage(&c1, since, ChatCommand::Delete { archived: false }).unwrap();
    assert!(!file.exists());
    assert_eq!(chats.transcripts.read(&c2).unwrap().len(), 2);
    // a transcript that cannot be written never fails the turn: the folder is a file
    std::fs::remove_dir_all(data.join("transcripts")).unwrap();
    std::fs::write(data.join("transcripts"), "in the way").unwrap();
    send_claude_sync(&chats, &c2, "still answered").unwrap();
    assert_eq!(std::fs::read_to_string(data.join("transcripts")).unwrap(), "in the way");
    chats.close();
}

#[test]
fn claude_rename_archive_unarchive_work_signed_out_without_spawning_and_preserve_jsonl() {
    let data = new_data_dir("manage");
    let _clean = DirCleanup(data.clone());
    let fake_codex = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());

    let chat_id = {
        let chats = make_chats(&fake_codex.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
        let since = chats.epoch();
        let made = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap();
        send_claude_sync(&chats, &made.chat, "Initial prompt").unwrap();
        chats.close();
        made.chat
    };

    let session_path = storage::test_session_path(&data, "default", &chat_id);
    let jsonl_before = std::fs::read(&session_path).unwrap();

    // Restart SIGNED OUT and never open or spawn Claude: rename, archive, list archived, unarchive all work.
    let log2 = Arc::new(SpawnLog::default());
    let chats2 = make_chats(&fake_codex.program(), &data, ClaudeStatus::SignedOut, Duration::from_secs(60), &log2);
    let since2 = chats2.epoch();

    chats2.manage(&chat_id, since2, ChatCommand::Rename("Custom Claude Title".into())).unwrap();
    assert_eq!(std::fs::read(&session_path).unwrap(), jsonl_before, "rename must not touch session JSONL");
    assert_eq!(log2.count(), 0);

    let active = chats2.list(None, since2).unwrap();
    assert!(active.chats.iter().any(|c| c.chat == chat_id && c.engine == EngineId::Claude && c.title == "Custom Claude Title"));

    // Archive while closed and signed out -> moves to archived list keeping custom title, blocks open/send.
    chats2.manage(&chat_id, since2, ChatCommand::Archive).unwrap();
    assert_eq!(std::fs::read(&session_path).unwrap(), jsonl_before, "archive must not touch session JSONL");
    assert_eq!(chats2.open(&chat_id, since2).unwrap_err().kind, "not_ours");
    assert!(chats2.list(None, since2).unwrap().chats.iter().all(|c| c.chat != chat_id));
    let archived = chats2.list_filtered(None, since2, true).unwrap();
    assert!(archived.chats.iter().any(|c| c.chat == chat_id && c.engine == EngineId::Claude && c.title == "Custom Claude Title"));
    // Archived Claude rows appear only on the first archived page (no cursor)
    assert!(chats2.list_filtered(Some("1"), since2, true).unwrap().chats.iter().all(|c| c.chat != chat_id));

    // Unarchive while signed out -> returns to active list, opens without spawning, and resumes when signed in.
    chats2.manage(&chat_id, since2, ChatCommand::Unarchive).unwrap();
    assert!(chats2.list_filtered(None, since2, true).unwrap().chats.iter().all(|c| c.chat != chat_id));
    let active2 = chats2.list(None, since2).unwrap();
    assert!(active2.chats.iter().any(|c| c.chat == chat_id && c.title == "Custom Claude Title"));

    let opened = chats2.open(&chat_id, since2).unwrap();
    assert_eq!(opened.turns.len(), 1);
    assert_eq!(log2.count(), 0, "open after unarchive must not spawn Claude");

    chats2.set_claude_test_status(ClaudeStatus::Ready);
    assert_eq!(send_claude_sync(&chats2, &chat_id, "After unarchive").unwrap().text, "resumed:After unarchive");
    assert_eq!(log2.count(), 1);

    // Archiving a live open Claude chat closes its process, retires its entry, and preserves its custom title.
    chats2.manage(&chat_id, since2, ChatCommand::Archive).unwrap();
    assert_eq!(chats2.claude_live_processes(), 0);
    assert!(chats2.entry(&chat_id).is_none());
    assert_eq!(send_claude_sync(&chats2, &chat_id, "stale").unwrap_err().kind, "not_open");
    let archived2 = chats2.list_filtered(None, since2, true).unwrap();
    assert!(archived2.chats.iter().any(|c| c.chat == chat_id && c.title == "Custom Claude Title"));
    chats2.close();
}

#[test]
fn open_and_list_handle_missing_corrupt_huge_symlink_and_unsupported_model_files() {
    let data = new_data_dir("corrupt");
    let _clean = DirCleanup(data.clone());
    let fake_codex = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake_codex.program(), &data, ClaudeStatus::SignedOut, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let id_ok = "11111111-1111-4111-8111-111111111111";
    let id_missing = "22222222-2222-4222-8222-222222222222";
    let id_corrupt = "33333333-3333-4333-8333-333333333333";
    let id_huge = "44444444-4444-4444-8444-444444444444";
    let id_symlink = "55555555-5555-4555-8555-555555555555";
    let id_badmodel = "66666666-6666-4666-8666-666666666666";

    for id in [id_ok, id_missing, id_corrupt, id_huge, id_symlink, id_badmodel] {
        chats.index.put(crate::store::Entry::claude_text(id)).unwrap();
    }
    write_session(
        &data,
        id_ok,
        "{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"Healthy\"}}\n\
         {\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{\"type\":\"text\",\"text\":\"OK\"}]}}\n",
    );
    write_session(&data, id_corrupt, "not-json\n{bad\n");
    let huge_path = storage::test_session_path(&data, "default", id_huge);
    let f = std::fs::OpenOptions::new().write(true).create_new(true).open(&huge_path).unwrap();
    std::fs::set_permissions(&huge_path, std::fs::Permissions::from_mode(0o600)).unwrap();
    f.set_len(storage::MAX_SESSION_BYTES + 1).unwrap();
    drop(f);
    let target = data.join("link-target");
    std::fs::write(&target, "secret").unwrap();
    std::os::unix::fs::symlink(&target, storage::test_session_path(&data, "default", id_symlink)).unwrap();
    write_session(
        &data,
        id_badmodel,
        "{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"BadModel\"}}\n\
         {\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-unknown-9\",\"content\":[{\"type\":\"text\",\"text\":\"nope\"}]}}\n",
    );

    // List skips missing/corrupt/huge/symlink files without failing Codex or healthy Claude rows
    let page = chats.list(None, since).unwrap();
    assert!(page.chats.iter().any(|c| c.chat == id_ok && c.title == "Healthy"));
    for bad in [id_missing, id_corrupt, id_huge, id_symlink] {
        assert!(!page.chats.iter().any(|c| c.chat == bad), "broken chat {bad} must not appear");
    }

    // Open returns specific error kinds for each broken file
    assert_eq!(chats.open(id_missing, since).unwrap_err().kind, "missing");
    assert_eq!(chats.open(id_corrupt, since).unwrap_err().kind, "protocol");
    assert_eq!(chats.open(id_huge, since).unwrap_err().kind, "unsafe");
    assert_eq!(chats.open(id_symlink, since).unwrap_err().kind, "unsafe");
    assert_eq!(chats.open(id_badmodel, since).unwrap_err().kind, "bad_model");
    chats.close();
}

#[test]
fn after_a_page_load_a_claude_chat_opens_with_its_saved_turns_and_a_running_turn_goes_on() {
    let data = new_data_dir("reload");
    let _clean = DirCleanup(data.clone());
    let hold = data.join("hold-mid");
    let log = Arc::new(SpawnLog::default());
    *log.hold_file.lock().unwrap() = Some(hold.clone());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let chat = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &chat, "Remember lantern-93").unwrap();

    chats.page_loaded();
    let opened = chats.open(&chat, since).unwrap();
    assert!(!opened.loaded);
    assert_eq!(opened.turns.len(), 1);

    std::fs::write(&hold, "1").unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let (c, id) = (Arc::clone(&chats), chat.clone());
    let worker = std::thread::spawn(move || {
        let entry = c.entry(&id).unwrap();
        let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
        let reserved = Chats::reserve(&entry, turn, "Remember harbor-42");
        c.send_claude_with(&id, &entry, since, turn, reserved, "Remember harbor-42", |_| {
            let _ = tx.send(());
        }, |_| {}, |_| {}, |_| {})
    });
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    chats.page_loaded();
    assert_eq!(chats.open(&chat, since).unwrap_err().kind, "still_answering");
    std::fs::remove_file(&hold).unwrap();
    worker.join().unwrap().expect("the running turn is not stopped");
    let opened = chats.open(&chat, since).unwrap();
    assert!(!opened.loaded);
    assert_eq!(opened.turns.len(), 2, "each turn once");
    chats.close();
}

#[test]
fn quit_mid_answer_saves_interrupted_turn_and_resumes_after_restart() {
    let data = new_data_dir("midquit");
    let _clean = DirCleanup(data.clone());
    let hold = data.join("hold-mid");
    std::fs::write(&hold, "1").unwrap();
    let log = Arc::new(SpawnLog::default());
    *log.hold_file.lock().unwrap() = Some(hold.clone());

    let chat_id = {
        let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
        let since = chats.epoch();
        let made = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let c = Arc::clone(&chats);
        let id = made.chat.clone();
        let worker = std::thread::spawn(move || {
            let entry = c.entry(&id).unwrap();
            let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
            let reserved = Chats::reserve(&entry, turn, "Remember harbor-42");
            c.send_claude_with(&id, &entry, since, turn, reserved, "Remember harbor-42", |_| {
                let _ = tx.send(());
            }, |_| {}, |_| {}, |_| {})
        });
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // Quit app mid-answer
        chats.close();
        let err = worker.join().unwrap().unwrap_err();
        assert_eq!(err.kind, "closed");
        assert_eq!(chats.claude_live_processes(), 0);
        made.chat
    };

    // Restart: chat opens with interrupted turn and model from api-request, then resumes cleanly
    let _ = std::fs::remove_file(&hold);
    let log2 = Arc::new(SpawnLog::default());
    let chats2 = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log2);
    let since2 = chats2.epoch();
    let opened = chats2.open(&chat_id, since2).unwrap();
    assert_eq!(opened.model.as_deref(), Some("claude-haiku-5-5"));
    assert_eq!(opened.turns.len(), 1);
    assert_eq!(opened.turns[0].status, "interrupted");
    assert_eq!(opened.turns[0].items[0].text, "Remember harbor-42");
    assert_eq!(send_claude_sync(&chats2, &chat_id, "Continue").unwrap().text, "resumed:Continue");
    assert_eq!(log2.last().unwrap().2, true);
    chats2.close();
}

#[test]
fn two_sends_at_once_while_resuming_serializes_and_returns_busy() {
    let data = new_data_dir("concurrent");
    let _clean = DirCleanup(data.clone());
    let id = "77777777-7777-4777-8777-777777777777";
    write_session(
        &data,
        id,
        "{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"First\"}}\n\
         {\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{\"type\":\"text\",\"text\":\"Done\"}]}}\n",
    );
    let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let log = Arc::new(SpawnLog::default());
    *log.spawn_gate.lock().unwrap() = Some(Arc::clone(&gate));

    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    chats.index.put(crate::store::Entry::claude_text(id)).unwrap();
    let since = chats.epoch();
    chats.open(id, since).unwrap();

    let c1 = Arc::clone(&chats);
    let worker1 = std::thread::spawn(move || send_claude_sync(&c1, id, "one"));
    let deadline = Instant::now() + Duration::from_secs(3);
    while log.count() == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(log.count(), 1, "first send should be blocked inside resume spawn");

    // Second send while first is still resuming -> immediately Busy, no second spawn
    let err2 = send_claude_sync(&chats, id, "two").unwrap_err();
    assert_eq!(err2.kind, "busy");
    assert_eq!(log.count(), 1);

    // Release gate -> first send completes cleanly via --resume
    {
        let (lock, cv) = &*gate;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    assert_eq!(worker1.join().unwrap().unwrap().text, "resumed:one");
    chats.close();
}

#[test]
fn stop_while_resuming_returns_not_sent_and_allows_next_send() {
    let data = new_data_dir("stopresume");
    let _clean = DirCleanup(data.clone());
    let id = "88888888-8888-4888-8888-888888888888";
    write_session(
        &data,
        id,
        "{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"Saved\"}}\n\
         {\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{\"type\":\"text\",\"text\":\"OK\"}]}}\n",
    );
    let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let log = Arc::new(SpawnLog::default());
    *log.spawn_gate.lock().unwrap() = Some(Arc::clone(&gate));

    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    chats.index.put(crate::store::Entry::claude_text(id)).unwrap();
    let since = chats.epoch();
    chats.open(id, since).unwrap();

    let c1 = Arc::clone(&chats);
    let worker1 = std::thread::spawn(move || send_claude_sync(&c1, id, "cancelled-msg"));
    let deadline = Instant::now() + Duration::from_secs(3);
    while log.count() == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(log.count(), 1);

    // Stop while resuming
    let entry = chats.entry(id).unwrap();
    chats.stop(&entry, Some(1));
    {
        let (lock, cv) = &*gate;
        *lock.lock().unwrap() = true;
        cv.notify_all();
    }
    let err = worker1.join().unwrap().unwrap_err();
    assert_eq!(err.kind, "not_sent");
    // Prompt was never written to the session file
    let raw = std::fs::read_to_string(storage::test_session_path(&data, "default", id)).unwrap();
    assert!(!raw.contains("cancelled-msg"));

    // Next send succeeds cleanly via --resume
    *log.spawn_gate.lock().unwrap() = None;
    assert_eq!(send_claude_sync(&chats, id, "after-stop").unwrap().text, "resumed:after-stop");
    chats.close();
}

#[test]
fn full_index_refuses_new_claude_chat_before_spawning() {
    let data = new_data_dir("idxfull");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let long = PathBuf::from(format!("/{}", "x".repeat(4000)));
    let id = |n: usize| format!("01a23c62-33c1-7d61-99f5-{n:012x}");
    let mut all: Vec<crate::store::Entry> = (0..(crate::store::MAX_BYTES - 6_000) / 4_140)
        .map(|k| crate::store::Entry::codex_folder(&id(k), &long))
        .collect();
    crate::store::ChatIndex::fill_to_the_brim(&mut all);
    chats.index.replace_all(all).unwrap();

    let err = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap_err();
    assert_eq!(err.kind, "index_full");
    assert_eq!(log.count(), 0, "must not spawn Claude when index is full");
}

#[test]
fn benchmark_list_and_open_with_100_saved_claude_chats() {
    let data = new_data_dir("bench100");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::SignedOut, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let mut entries = Vec::with_capacity(100);
    let mut ids = Vec::with_capacity(100);
    for i in 0..100usize {
        let id = format!("01a23c62-33c1-4d61-99f5-{i:012x}");
        entries.push(crate::store::Entry::claude_text(&id));
        let mut body = String::new();
        for t in 0..10usize {
            body.push_str(&format!(
                "{{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:{:02}:{:02}Z\",\"message\":{{\"role\":\"user\",\"content\":\"Chat {i} turn {t} question\"}}}}\n\
                 {{\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:{:02}:{:02}Z\",\"message\":{{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{{\"type\":\"text\",\"text\":\"Answer {t} with some typical response text.\"}}]}}}}\n",
                t, i % 60, t, (i + 1) % 60
            ));
        }
        write_session(&data, &id, &body);
        ids.push(id);
    }
    chats.index.replace_all(entries).unwrap();

    let t_list = Instant::now();
    let rows = chats.claude_list_rows(false);
    let list_ms = t_list.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(rows.len(), 100);

    let t_open = Instant::now();
    let opened = chats.open(&ids[99], since).unwrap();
    let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(opened.turns.len(), 10);
    assert_eq!(opened.model.as_deref(), Some("claude-haiku-5-5"));
    assert_eq!(log.count(), 0);
    eprintln!("PERF 100 saved Claude chats: list={list_ms:.2} ms, open={open_ms:.2} ms");
}

#[test]
fn stop_in_spawn_publish_gap_sends_nothing_writes_no_index_leaves_no_process_and_next_send_works() {
    let data = new_data_dir("stopgap");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    // Brand-new Claude chat: release its initial idle process so turn 1 must spawn inside run_with_hooks.
    let made = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap();
    chats.release(&made.chat);
    assert_eq!(chats.claude_live_processes(), 0);
    assert!(chats.index.get(&made.chat).unwrap().is_none());

    // Fire Stop deterministically in the gap between spawn_transport() and publishing Live + group.
    let stopper = Arc::clone(&chats);
    let entry = chats.entry(&made.chat).unwrap();
    chats.set_claude_after_spawn_hook(move || stopper.stop(&entry, Some(1)));

    let err = send_claude_sync(&chats, &made.chat, "must-not-send").unwrap_err();
    assert_eq!(err.kind, "not_sent");
    assert_eq!(chats.claude_live_processes(), 0, "Stop in gap must leave no live process");
    assert!(chats.index.get(&made.chat).unwrap().is_none(), "Stop in gap must write no index entry");
    assert!(!storage::test_session_path(&data, "default", &made.chat).exists(), "nothing sent to Claude");

    // Next send on the same chat works cleanly and persists it.
    let ans = send_claude_sync(&chats, &made.chat, "hello-after-gap").unwrap();
    assert_eq!(ans.text, "new:hello-after-gap");
    assert!(chats.index.get(&made.chat).unwrap().is_some());
    assert_eq!(chats.claude_live_processes(), 1);
    chats.close();
}

#[test]
fn close_in_spawn_publish_gap_cleans_up_process_and_writes_no_index() {
    let data = new_data_dir("closegap");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let made = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap();
    chats.release(&made.chat);
    assert_eq!(chats.claude_live_processes(), 0);

    let closer = Arc::clone(&chats);
    chats.set_claude_after_spawn_hook(move || closer.close());

    let err = send_claude_sync(&chats, &made.chat, "must-not-send").unwrap_err();
    assert_eq!(err.kind, "closed");
    assert_eq!(chats.claude_live_processes(), 0, "close in gap must free permit and kill process");
    assert!(chats.index.get(&made.chat).unwrap().is_none(), "close in gap must write no index entry");
    assert!(!storage::test_session_path(&data, "default", &made.chat).exists());
}

#[test]
fn empty_claude_chat_goes_back_to_codex_and_leaves_no_process_index_row_or_entry() {
    let data = new_data_dir("back-codex");
    let _clean = DirCleanup(data.clone());
    let fake_codex = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake_codex.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let claude = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap();
    assert_eq!(chats.claude_live_processes(), 1);

    let codex = chats.replace_empty_claude(&claude.chat, since, false, None).unwrap();
    assert_ne!(codex.chat, claude.chat);
    assert_eq!(codex.folder, None);
    assert_eq!(chats.claude_live_processes(), 0, "the empty Claude process must be closed");
    assert!(chats.index.get(&claude.chat).unwrap().is_none(), "no index row for the empty Claude chat");
    assert!(chats.entry(&claude.chat).is_none(), "the Claude entry is gone");
    let entry = chats.entry(&codex.chat).expect("the Codex chat is open");
    assert_eq!(entry.engine, EngineId::Codex);
    assert!(!storage::test_session_path(&data, "default", &claude.chat).exists());

    // the old key is closed for good: a send on it fails and starts nothing
    assert_eq!(send_claude_sync(&chats, &claude.chat, "late").unwrap_err().kind, "not_open");
    assert_eq!(chats.claude_live_processes(), 0);
    chats.close();
}

#[test]
fn claude_chat_with_a_message_cannot_go_back_to_codex() {
    let data = new_data_dir("back-codex-sent");
    let _clean = DirCleanup(data.clone());
    let fake_codex = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake_codex.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let claude = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap();
    send_claude_sync(&chats, &claude.chat, "hello").unwrap();
    let before = chats.claude_live_processes();

    let err = chats.replace_empty_claude(&claude.chat, since, false, None).unwrap_err();
    assert_eq!(err.kind, "chat_not_empty");
    assert_eq!(err.chat.as_deref(), Some(claude.chat.as_str()));
    assert!(chats.entry(&claude.chat).is_some(), "the chat stays");
    assert!(chats.index.get(&claude.chat).unwrap().is_some());
    assert_eq!(chats.claude_live_processes(), before);
    chats.close();
}

#[test]
fn claude_chat_whose_message_is_starting_cannot_go_back_to_codex() {
    let data = new_data_dir("back-codex-turn");
    let _clean = DirCleanup(data.clone());
    let fake_codex = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake_codex.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let claude = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap();
    // a send won the race: its turn has begun, nothing is saved yet
    let entry = chats.entry(&claude.chat).unwrap();
    let guard = entry.turn.begin(1, Duration::from_secs(60)).unwrap();
    assert_eq!(chats.replace_empty_claude(&claude.chat, since, false, None).unwrap_err().kind, "chat_not_empty");
    assert!(chats.entry(&claude.chat).is_some(), "the chat stays");
    assert_eq!(chats.claude_live_processes(), 1, "its process is not closed under the running turn");
    drop(guard);
    chats.close();
}

/// Security round 2 (Medium): a send that comes while the Codex chat is being made must fail closed. It may not reach
/// Claude, the index or a session file, and the chat must not end up half in both engines.
#[test]
fn send_while_the_empty_claude_chat_is_going_back_to_codex_is_busy_and_writes_nothing() {
    let data = new_data_dir("back-codex-race");
    let _clean = DirCleanup(data.clone());
    // a slow Codex start (its `initialize` answers after 3 s) keeps the claim open long enough to send into it
    let fake_codex = HubFake::new("start_slow", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake_codex.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let claude = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap();
    let entry = chats.entry(&claude.chat).unwrap();
    let swap = {
        let (chats, old) = (Arc::clone(&chats), claude.chat.clone());
        std::thread::spawn(move || chats.replace_empty_claude(&old, since, false, None))
    };
    let started = Instant::now();
    while !entry.turn.is_busy() {
        assert!(started.elapsed() < Duration::from_secs(10), "the claim never showed");
        std::thread::sleep(Duration::from_millis(5));
    }

    let err = send_claude_sync(&chats, &claude.chat, "must-not-send").unwrap_err();
    assert_eq!(err.kind, "busy");
    assert!(chats.index.get(&claude.chat).unwrap().is_none(), "the late send wrote no index row");
    assert!(!storage::test_session_path(&data, "default", &claude.chat).exists(), "and no session file");

    let made = swap.join().unwrap().unwrap();
    assert_eq!(chats.claude_live_processes(), 0);
    assert!(chats.entry(&claude.chat).is_none());
    assert!(chats.index.get(&claude.chat).unwrap().is_none());
    assert!(chats.entry(&made.chat).is_some());
    // a send that was waiting on the old entry finds it retired, never a closed session
    assert_eq!(entry.turn.begin(9, Duration::from_secs(1)).err(), Some(CodexError::Missing));
    chats.close();
}

#[test]
fn failed_codex_start_keeps_the_empty_claude_chat_as_it_was() {
    let data = new_data_dir("back-codex-fail");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let claude = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap();
    assert!(chats.replace_empty_claude(&claude.chat, since, false, None).is_err());
    assert!(chats.entry(&claude.chat).is_some(), "the Claude chat is still open");
    assert_eq!(chats.claude_live_processes(), 1, "its process is still alive");
    // and it still works: the first send goes through
    assert_eq!(send_claude_sync(&chats, &claude.chat, "still here").unwrap().text, "new:still here");
    // the failed attempt left the turn numbers alone: the first send is turn 1, not a repeat of anything
    assert_eq!(chats.entry(&claude.chat).unwrap().turns.load(Ordering::SeqCst), 1);
    chats.close();
}

#[test]
fn only_an_open_claude_chat_can_be_replaced() {
    let data = new_data_dir("back-codex-kind");
    let _clean = DirCleanup(data.clone());
    let fake_codex = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake_codex.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    assert_eq!(chats.replace_empty_claude("no-such-chat", since, false, None).unwrap_err().kind, "not_open");
    let codex = chats.new_chat(since).unwrap();
    assert_eq!(chats.replace_empty_claude(&codex.chat, since, false, None).unwrap_err().kind, "not_claude");
    assert!(chats.entry(&codex.chat).is_some(), "a Codex chat is never touched");
    chats.close();
}

fn model_of(chats: &Chats, chat: &str) -> String {
    chats.entry(chat).unwrap().claude.as_ref().unwrap().model().to_owned()
}

#[test]
fn empty_claude_chat_moves_to_another_claude_model_and_leaves_no_process_index_row_or_entry() {
    let data = new_data_dir("swap-model");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let old = chats.new_claude_chat(since, Some("claude-opus-5-5")).unwrap();
    let made = chats.replace_empty_claude(&old.chat, since, true, Some("claude-sonnet-5-5")).unwrap();
    assert_ne!(made.chat, old.chat);
    assert_eq!(model_of(&chats, &made.chat), "claude-sonnet-5-5");
    assert_eq!(chats.entry(&made.chat).unwrap().engine, EngineId::Claude);
    assert_eq!(chats.claude_live_processes(), 1, "only the new process is alive");
    assert!(chats.entry(&old.chat).is_none(), "the old entry is gone");
    assert!(chats.index.get(&old.chat).unwrap().is_none() && chats.index.get(&made.chat).unwrap().is_none());
    assert_eq!(send_claude_sync(&chats, &old.chat, "late").unwrap_err().kind, "not_open");
    // the new chat works and is saved under its own model
    assert_eq!(send_claude_sync(&chats, &made.chat, "hi").unwrap().text, "new:hi");
    assert_eq!(log.last().unwrap().1, "claude-sonnet-5-5");
    assert!(chats.index.get(&made.chat).unwrap().is_some());
    chats.close();
}

#[test]
fn claude_chat_with_a_message_keeps_its_model() {
    let data = new_data_dir("swap-model-sent");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let old = chats.new_claude_chat(since, Some("claude-opus-5-5")).unwrap();
    send_claude_sync(&chats, &old.chat, "hello").unwrap();
    let spawned = log.count();
    let err = chats.replace_empty_claude(&old.chat, since, true, Some("claude-haiku-5-5")).unwrap_err();
    assert_eq!(err.kind, "chat_not_empty");
    assert_eq!(model_of(&chats, &old.chat), "claude-opus-5-5");
    assert_eq!(log.count(), spawned, "nothing new was started");
    assert!(chats.index.get(&old.chat).unwrap().is_some());
    chats.close();
}

#[test]
fn failed_model_swap_keeps_the_empty_claude_chat_as_it_was() {
    let data = new_data_dir("swap-model-fail");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let old = chats.new_claude_chat(since, Some("claude-opus-5-5")).unwrap();
    // an unknown model, and no model at all: refused before any process starts
    for model in [Some("not-a-model"), None] {
        assert_eq!(chats.replace_empty_claude(&old.chat, since, true, model).unwrap_err().kind, "bad_model");
    }
    // the new Claude process cannot start: the old chat is untouched
    *log.fail_spawn.lock().unwrap() = true;
    assert_eq!(chats.replace_empty_claude(&old.chat, since, true, Some("claude-sonnet-5-5")).unwrap_err().kind, "claude_start_failed");
    *log.fail_spawn.lock().unwrap() = false;
    let keep = chats.entry(&old.chat).unwrap();
    assert_eq!(chats.claude_live_processes(), 1, "its process is still alive and nothing else is left");
    assert!(Arc::ptr_eq(&keep, &chats.entry(&old.chat).unwrap()), "the same entry stays");
    assert_eq!(model_of(&chats, &old.chat), "claude-opus-5-5");
    assert_eq!(send_claude_sync(&chats, &old.chat, "still here").unwrap().text, "new:still here");
    assert_eq!(chats.entry(&old.chat).unwrap().turns.load(Ordering::SeqCst), 1);
    chats.close();
}

/// S37: `chat_model`'s model pair of a Claude chat: what the next message goes to, and what the last one went out with
fn models_of(chats: &Chats, chat: &str) -> (String, String) {
    let got = chats.claude_chat_model(&chats.entry(chat).unwrap()).unwrap();
    let sent = got.in_use.unwrap().model;
    (got.pick.map_or_else(|| sent.clone(), |p| p.model), sent)
}

fn pair(picked: &str, sent: &str) -> (String, String) {
    (picked.to_owned(), sent.to_owned())
}

#[test]
fn s37_a_claude_chat_changes_model_from_its_next_message_and_keeps_it_after_a_restart() {
    let (data, log, chats, _ctl) = effort_setup("s37-switch");
    let _clean = DirCleanup(data.clone());
    let chat = chats.new_claude_chat(chats.epoch(), Some("claude-opus-5-5")).unwrap().chat;
    send_claude_sync(&chats, &chat, "one").unwrap();
    pick(&chats, &chat, "claude-opus-5-6", Some("high")).unwrap();
    assert_eq!((log.count(), models_of(&chats, &chat)), (1, pair("claude-opus-5-6", "claude-opus-5-5")), "a pick starts nothing");
    assert_eq!(send_claude_sync(&chats, &chat, "two").unwrap().text, "resumed:two");
    assert_eq!(log.last(), Some((chat.clone(), "claude-opus-5-6".to_owned(), true)));
    assert_eq!(models_of(&chats, &chat), pair("claude-opus-5-6", "claude-opus-5-6"));
    assert_eq!(chats.claude_live_processes(), 1, "the old model's process is gone");
    send_claude_sync(&chats, &chat, "three").unwrap();
    assert_eq!(log.count(), 2, "the same model keeps its process");
    // a pick not sent with yet is there after the app is closed
    pick(&chats, &chat, "claude-haiku-5-5", Some("low")).unwrap();
    chats.close();

    let again = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let opened = again.open_claude(&chat, again.epoch(), |_| {}).unwrap();
    assert_eq!(opened.model.as_deref(), Some("claude-haiku-5-5"));
    assert_eq!(models_of(&again, &chat), pair("claude-haiku-5-5", "claude-opus-5-6"));
    send_claude_sync(&again, &chat, "four").unwrap();
    assert_eq!(log.last(), Some((chat.clone(), "claude-haiku-5-5".to_owned(), true)));
    assert_eq!(again.index.get(&chat).unwrap().unwrap().picked, None, "sent with: nothing waits");
    again.close();
}

#[test]
fn s37_a_new_model_that_cannot_start_leaves_the_chat_on_the_old_one_and_a_failed_turn_keeps_the_old_row() {
    let (data, log, chats, _ctl) = effort_setup("s37-fail");
    let _clean = DirCleanup(data.clone());
    let chat = chats.new_claude_chat(chats.epoch(), Some("claude-opus-5-5")).unwrap().chat;
    send_claude_sync(&chats, &chat, "one").unwrap();

    pick(&chats, &chat, "claude-fable-5-2", Some("high")).unwrap();
    let picked = |chats: &Chats| chats.index.get(&chat).unwrap().unwrap().picked;
    assert_eq!(picked(&chats), Some(("claude-fable-5-2".to_owned(), "high".to_owned())), "a pick waits in the index");
    *log.fail_spawn.lock().unwrap() = true;
    assert_eq!(send_claude_sync(&chats, &chat, "two").unwrap_err().kind, "claude_model_failed");
    assert_eq!((models_of(&chats, &chat), picked(&chats)), (pair("claude-opus-5-5", "claude-opus-5-5"), None));
    // the same failure without a change of model says what it always did, and the talk goes on where it was
    assert_eq!(send_claude_sync(&chats, &chat, "two").unwrap_err().kind, "claude_start_failed");
    *log.fail_spawn.lock().unwrap() = false;
    assert_eq!(send_claude_sync(&chats, &chat, "two").unwrap().text, "resumed:two");

    // the new process starts but its init line names another model: the gate refuses it, and the chat falls back too
    pick(&chats, &chat, "claude-fable-5-2", Some("high")).unwrap();
    *log.init_model.lock().unwrap() = Some("claude-haiku-5-5");
    assert_eq!(send_claude_sync(&chats, &chat, "gate").unwrap_err().kind, "claude_model_failed");
    assert_eq!(models_of(&chats, &chat), pair("claude-opus-5-5", "claude-opus-5-5"));
    *log.init_model.lock().unwrap() = None;
    assert_eq!(send_claude_sync(&chats, &chat, "back").unwrap().text, "resumed:back");
    assert_eq!(log.last(), Some((chat.clone(), "claude-opus-5-5".to_owned(), true)));

    // a full pool or a Stop says nothing about the model: see the revert rule in `run_turn`

    // the new process starts and takes the message, then the turn fails: the new model stands, the old row stays
    pick(&chats, &chat, "claude-fable-5-2", Some("high")).unwrap();
    let fail = data.join("fail");
    std::fs::write(&fail, "").unwrap();
    *log.fail_file.lock().unwrap() = Some(fail);
    send_claude_sync(&chats, &chat, "three").unwrap_err();
    assert_eq!(models_of(&chats, &chat), pair("claude-fable-5-2", "claude-opus-5-5"));
    assert_eq!(picked(&chats), Some(("claude-fable-5-2".to_owned(), "high".to_owned())), "not sent with yet: it still waits");
}

#[test]
fn s37_a_model_picked_while_a_reply_runs_goes_with_the_next_message_and_stays_after_a_refusal_and_a_crash() {
    let (data, log, chats, ctl) = effort_setup("s37-running");
    let _clean = DirCleanup(data.clone());
    let hold = data.join("hold");
    std::fs::write(&hold, b"").unwrap();
    *log.hold_file.lock().unwrap() = Some(hold.clone());
    let chat = chats.new_claude_chat(chats.epoch(), Some("claude-opus-5-5")).unwrap().chat;
    let (c1, c2) = (Arc::clone(&chats), chat.clone());
    let worker = std::thread::spawn(move || send_claude_sync(&c1, &c2, "slow"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ctl_events(&ctl).contains(&"TURN".to_owned()) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    pick(&chats, &chat, "claude-sonnet-5-6", Some("medium")).unwrap();
    std::fs::remove_file(&hold).unwrap();
    assert_eq!(worker.join().unwrap().unwrap().text, "new:slow");
    assert_eq!((log.count(), models_of(&chats, &chat)), (1, pair("claude-sonnet-5-6", "claude-opus-5-5")));

    // declined right after the change: not a failed start, so the pick stays, and the old row until a reply has ended
    assert_eq!(send_claude_sync(&chats, &chat, "<refuse>").unwrap_err().kind, "claude_refused");
    assert_eq!(log.last(), Some((chat.clone(), "claude-sonnet-5-6".to_owned(), true)));
    assert_eq!(models_of(&chats, &chat), pair("claude-sonnet-5-6", "claude-opus-5-5"));
    assert_eq!(send_claude_sync(&chats, &chat, "another way").unwrap().text, "resumed:another way");
    assert_eq!(models_of(&chats, &chat), pair("claude-sonnet-5-6", "claude-sonnet-5-6"));

    // the process dies in the middle of a reply: the next one starts on the new model too
    send_claude_sync(&chats, &chat, "gone<die>").unwrap_err();
    let started = log.count();
    send_claude_sync(&chats, &chat, "back").unwrap();
    assert_eq!((log.count(), log.last()), (started + 1, Some((chat.clone(), "claude-sonnet-5-6".to_owned(), true))));
    chats.close();
}

#[test]
fn s37_a_chat_on_an_earlier_model_opens_and_answers_on_it_after_a_restart() {
    let (data, log, chats, _ctl) = effort_setup("s37-earlier");
    let _clean = DirCleanup(data.clone());
    let made = ["claude-opus-5-5", "claude-sonnet-5-5"].map(|model| {
        let chat = chats.new_claude_chat(chats.epoch(), Some(model)).unwrap().chat;
        send_claude_sync(&chats, &chat, "one").unwrap();
        (model, chat)
    });
    chats.close();

    let again = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    for (model, chat) in made {
        assert_eq!(again.open_claude(&chat, again.epoch(), |_| {}).unwrap().model.as_deref(), Some(model));
        assert_eq!(send_claude_sync(&again, &chat, "two").unwrap().text, "resumed:two");
        assert_eq!(log.last(), Some((chat, model.to_owned(), true)));
    }
    again.close();
}

#[test]
fn s37_a_failed_sign_in_check_after_a_good_download_is_not_a_failed_download() {
    use crate::chat::claude::after_download;
    assert_eq!(after_download(true, ClaudeStatus::Failed), ClaudeStatus::SignedOut);
    assert_eq!(after_download(false, ClaudeStatus::Failed), ClaudeStatus::Failed);
    assert_eq!(after_download(true, ClaudeStatus::Ready), ClaudeStatus::Ready);
}

/// Security round 2 of the Codex swap, for a Claude target: a send while the new Claude chat is being made is busy and
/// writes nothing; no process is left behind.
#[test]
fn send_while_the_empty_claude_chat_changes_model_is_busy_and_writes_nothing() {
    let data = new_data_dir("swap-model-race");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();

    let old = chats.new_claude_chat(since, Some("claude-opus-5-5")).unwrap();
    let entry = chats.entry(&old.chat).unwrap();
    // the new process is held at its start, so the claim stays open while the send comes
    let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    *log.spawn_gate.lock().unwrap() = Some(Arc::clone(&gate));
    let swap = {
        let (chats, old) = (Arc::clone(&chats), old.chat.clone());
        std::thread::spawn(move || chats.replace_empty_claude(&old, since, true, Some("claude-haiku-5-5")))
    };
    let started = Instant::now();
    while !entry.turn.is_busy() || log.count() < 2 {
        assert!(started.elapsed() < Duration::from_secs(10), "the claim never showed");
        std::thread::sleep(Duration::from_millis(5));
    }

    let spawned = log.count();
    let err = send_claude_sync(&chats, &old.chat, "must-not-send").unwrap_err();
    assert_eq!(err.kind, "busy");
    assert_eq!(log.count(), spawned, "the late send started nothing");
    assert!(chats.index.get(&old.chat).unwrap().is_none(), "the late send wrote no index row");
    assert!(!storage::test_session_path(&data, "default", &old.chat).exists(), "and no session file");

    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    let made = swap.join().unwrap().unwrap();
    assert_eq!(model_of(&chats, &made.chat), "claude-haiku-5-5");
    assert_eq!(chats.claude_live_processes(), 1, "only the new chat's process is alive");
    assert!(chats.entry(&old.chat).is_none());
    assert!(chats.index.get(&old.chat).unwrap().is_none() && chats.index.get(&made.chat).unwrap().is_none());
    // a send that was waiting on the old entry finds it retired, never a closed session
    assert_eq!(entry.turn.begin(9, Duration::from_secs(1)).err(), Some(CodexError::Missing));
    chats.close();
}

// ---- S17 PR 4: read-only folder chats ----

/// A Claude folder chat setup: `<data>/project` is the folder; the fake CLI of a folder chat starts in it
struct FolderSetup {
    data: PathBuf,
    _clean: DirCleanup,
    chats: Arc<Chats>,
    folder: PathBuf,
    log: PathBuf,
    spawns: Arc<AtomicUsize>,
    /// A process start waits for this lock (a test holds it to keep a start in progress)
    hold: Arc<std::sync::Mutex<()>>,
    /// Extra environment for the next fake CLI to start (to make its init something the app does not accept)
    init_env: Arc<std::sync::Mutex<Vec<(&'static str, &'static str)>>>,
    _codex: HubFake,
    folder_fake: crate::testkit::FolderFake,
}

impl FolderSetup {
    fn new(tag: &str, requests: serde_json::Value) -> Self {
        Self::with_notes(tag, requests, None)
    }

    fn with_notes(tag: &str, requests: serde_json::Value, notes: Option<Arc<Fixture>>) -> Self {
        Self::build(tag, requests, notes, None, false)
    }

    /// A chat that tells a new Claude chat the saved notes of `data` and the `CLAUDE.md` of a fake home (S26)
    fn with_claude_memory(tag: &str) -> Self {
        Self::build(tag, serde_json::json!([]), None, None, true)
    }

    /// A chat of commands (S21): the fake CLI plays `steps` of the commands server's fake
    fn with_commands(tag: &str, steps: serde_json::Value) -> Self {
        Self::build(tag, serde_json::json!([]), None, Some(steps), false)
    }

    /// S28: a folder chat with the three memory tools (both stores in `data`), driven by the fake of the commands server
    fn with_memory_tools(tag: &str, steps: serde_json::Value) -> Self {
        let t = Self::build_with(tag, serde_json::json!([]), None, Some(steps), true, true);
        let tools = r#"["Read","Edit","Write","Glob","Grep","mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save"]"#;
        t.init_env.lock().unwrap().push(("FAKE_INIT_TOOLS", tools));
        t
    }

    fn build(tag: &str, requests: serde_json::Value, notes: Option<Arc<Fixture>>, commands: Option<serde_json::Value>, memory: bool) -> Self {
        Self::build_with(tag, requests, notes, commands, memory, false)
    }

    fn build_with(tag: &str, requests: serde_json::Value, notes: Option<Arc<Fixture>>, commands: Option<serde_json::Value>, memory: bool, model: bool) -> Self {
        let data = std::fs::canonicalize(new_data_dir(tag)).unwrap();
        let clean = DirCleanup(data.clone());
        std::fs::create_dir_all(data.join("project")).unwrap();
        let folder = std::fs::canonicalize(data.join("project")).unwrap();
        let log = data.join("answers.jsonl");
        let hub = HubFake::new("ok", (1, 0), &[]);
        let folder_fake = crate::testkit::FolderFake::new("ok");
        let ws = Workspace::for_tests(&folder_fake.program(), &data);
        let mut chats = Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws));
        if let Some(notes) = notes {
            chats = chats.with_notes(notes);
        }
        if memory {
            let home = data.join("fake-home/.claude");
            std::fs::create_dir_all(&home).unwrap();
            std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700)).unwrap();
            // S33: the stores and the chats know the owner's bots (nothing is read or made until a bot exists)
            let bots = Arc::new(crate::bots::Bots::at(&data));
            std::fs::create_dir_all(data.join("user-home")).unwrap();
            chats = chats.with_bots(crate::bots::Bots::at(&data).with_home(Some(data.join("user-home")))).with_memory(crate::memory::Memory::at(&data).with_bots(Arc::clone(&bots))).with_claude_home(Some(home));
        }
        if model {
            chats = chats.with_model_memory(crate::memory::Memory::model_at(&data).with_bots(Arc::new(crate::bots::Bots::at(&data))));
        }
        let chats = Arc::new(chats);
        let spawns = Arc::new(AtomicUsize::new(0));
        let hold = Arc::new(std::sync::Mutex::new(()));
        let init_env: Arc<std::sync::Mutex<Vec<(&'static str, &'static str)>>> = Arc::default();
        let spawner: TestSpawnFn = {
            let (folder, log, spawns, hold, init_env, commands) = (folder.clone(), log.clone(), Arc::clone(&spawns), Arc::clone(&hold), Arc::clone(&init_env), commands);
            Arc::new(move |_data, _account, model, id, _resume, _effort| {
                spawns.fetch_add(1, Ordering::SeqCst);
                drop(hold.lock().unwrap());
                let mut cmd = Command::new("/usr/bin/python3");
                cmd.envs(init_env.lock().unwrap().iter().copied())
                    .env("FAKE_CWD", &folder)
                    .env("FAKE_SESSION_ID", id)
                    .env("FAKE_MODEL", model)
                    .env("FAKE_CTL_LOG", log.with_file_name("ctl.log")) // S23: what the app says besides the messages and answers
                    .env("FAKE_LOG", &log);
                // a chat of commands talks to the fake of the commands server; any other, to the fake of the cards
                match &commands {
                    Some(steps) => cmd.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-commands.py")).env("FAKE_STEPS", steps.to_string()),
                    None => cmd.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-folder.py")).env("FAKE_REQUESTS", requests.to_string()),
                };
                let child = cmd
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .process_group(0)
                    .spawn()
                    .map_err(|_| CodexError::ProcessDied)?;
                Ok((child, folder.clone()))
            })
        };
        chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), spawner);
        Self { data, _clean: clean, chats, folder, log, spawns, hold, init_env, _codex: hub, folder_fake }
    }

    fn new_chat(&self) -> Result<NewChat, ErrorPayload> {
        self.chats.new_claude_folder_chat(&self.folder, self.chats.epoch(), Some("claude-haiku-5-5"), |_| {})
    }
}

#[test]
fn a_claude_folder_chat_starts_in_the_real_folder_is_kept_by_the_app_and_stays_out_of_codex_lists() {
    let t = FolderSetup::new("folder-chat", serde_json::json!([]));
    // the folder is given by a path that is not the real one: the chat gets the real one
    let via_dots = t.data.join("project/../project");
    let made = t.chats.new_claude_folder_chat(&via_dots, t.chats.epoch(), Some("claude-haiku-5-5"), |_| {}).unwrap();
    assert_eq!(made.folder.as_deref(), Some(t.folder.to_str().unwrap()), "the folder shown is the one the app checked");
    assert_eq!(t.spawns.load(Ordering::SeqCst), 1);
    let entry = t.chats.entry(&made.chat).unwrap();
    assert_eq!(entry.claude.as_ref().unwrap().folder(), Some(t.folder.as_path()));
    // not recorded before the first message, like every Claude chat
    assert!(t.chats.index.get(&made.chat).unwrap().is_none());
    let answer = send_claude_sync(&t.chats, &made.chat, "hello").unwrap();
    assert_eq!(answer.text, "folder:hello");
    let recorded = t.chats.index.get(&made.chat).unwrap().unwrap();
    assert_eq!((recorded.engine, recorded.folder.as_deref()), (EngineId::Claude, Some(t.folder.as_path())));
    // no Codex folder list, record or open sees it; no Claude text list shows it
    assert!(t.chats.workspace().unwrap().record().chats().unwrap().is_empty());
    assert!(t.chats.workspace().unwrap().record().owned().unwrap().is_empty());
    assert!(t.chats.workspace().unwrap().record().folder_of(&made.chat).unwrap().is_none());
    let page = t.chats.list(None, t.chats.epoch()).unwrap();
    assert!(page.chats.iter().all(|c| c.chat != made.chat));
}

#[test]
fn every_request_that_is_not_a_write_inside_the_folder_is_refused_with_no_card() {
    let (outside, inside) = ("/etc/hosts".to_owned(), "a.txt".to_owned());
    let t = FolderSetup::new("folder-tools", serde_json::json!([["Read", {"file_path": outside}], ["Read", {"file_path": inside}], ["Bash", {"command": "ls"}]]));
    let made = t.new_chat().unwrap();
    assert_eq!(send_claude_sync(&t.chats, &made.chat, "go").unwrap().text, "folder:go");
    let answers: Vec<serde_json::Value> = std::fs::read_to_string(&t.log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(answers.len(), 3);
    assert!(answers.iter().all(|a| a["response"]["response"]["behavior"] == "deny"));
    assert_eq!(answers[0]["response"]["response"]["message"], "This path is outside the folder.");
    assert_eq!(answers[2]["response"]["response"]["message"], "This tool is not allowed in a folder chat.");
}

/// One Claude folder chat turn on a worker thread, with its cards sent to the returned channel
fn send_folder_turn(t: &FolderSetup, chat: &str, text: &str) -> (std::thread::JoinHandle<Result<Answer, ErrorPayload>>, std::sync::mpsc::Receiver<crate::workspace::approvals::Card>, u64) {
    let (tx, rx) = std::sync::mpsc::channel();
    let (chats, chat, text) = (Arc::clone(&t.chats), chat.to_owned(), text.to_owned());
    let since = chats.epoch();
    let entry = chats.entry(&chat).unwrap();
    let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
    let reserved = Chats::reserve(&entry, turn, &text);
    let worker = std::thread::spawn(move || chats.send_claude_with(&chat, &entry, since, turn, reserved, &text, |_| {}, |card| drop(tx.send(card.clone())), |_| {}, |_| {}));
    (worker, rx, turn)
}

#[test]
fn a_write_in_a_claude_folder_chat_asks_the_owner_and_only_an_allow_writes() {
    use crate::workspace::approvals::{Ask, Decision};
    let requests = serde_json::json!([
        ["Write", {"file_path": "once.txt", "content": "1"}, "u1"],
        ["Write", {"file_path": "no.txt", "content": "2"}, "u2"],
        ["Write", {"file_path": "AGENTS.md", "content": "3"}, "u3"],
        ["Write", {"file_path": "AGENTS.md", "content": "4"}, "u4"],
        ["Write", {"file_path": ".mcp.json", "content": "5"}, "u5"],
    ]);
    let t = FolderSetup::new("folder-cards", requests);
    let made = t.new_chat().unwrap();
    let entry = t.chats.entry(&made.chat).unwrap();
    let approvals = entry.approvals().unwrap().clone();
    let ws = t.chats.workspace().unwrap();
    let (worker, cards, turn) = send_folder_turn(&t, &made.chat, "go");
    let mut answer = |decision: Decision, name: &str, access_path: &str, content: &str| {
        let card = cards.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!((card.chat.as_str(), card.turn), (made.chat.as_str(), turn));
        let Ask::Files { paths, shown, always, .. } = &card.ask else { panic!("{card:?}") };
        assert_eq!((paths.len(), &paths[0].path), (1, &t.folder.join(access_path)), "{name}");
        // the card shows the text the judge checked, and says when the file is asked about every time
        assert_eq!(shown.as_ref().map(|s| s.new.text.as_str()), Some(content), "{name}");
        assert_eq!(*always, (access_path == "AGENTS.md").then_some("agents"), "{name}");
        assert!(approvals.answer(&card.nonce, turn, decision, ws.guard()), "{name}");
    };
    answer(Decision::Once, "once", "once.txt", "1");
    answer(Decision::Decline, "no", "no.txt", "2");
    answer(Decision::Chat, "instructions, for this chat", "AGENTS.md", "3");
    // an instruction file is asked every time: "Allow for this chat" did not remember it
    answer(Decision::Once, "instructions again", "AGENTS.md", "4");
    assert_eq!(worker.join().unwrap().unwrap().text, "folder:go");
    assert!(cards.try_recv().is_err(), ".mcp.json opened no card");
    let answers: Vec<serde_json::Value> = std::fs::read_to_string(&t.log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let behaviors: Vec<&str> = answers.iter().map(|a| a["response"]["response"]["behavior"].as_str().unwrap()).collect();
    assert_eq!(behaviors, ["allow", "deny", "allow", "allow", "deny"]);
    assert_eq!(std::fs::read_to_string(t.folder.join("once.txt")).unwrap(), "1");
    assert!(!t.folder.join("no.txt").exists() && !t.folder.join(".mcp.json").exists());
    assert_eq!(std::fs::read_to_string(t.folder.join("AGENTS.md")).unwrap(), "4");
    assert_eq!(approvals.waiting(), 0);
}

/// Caught in the real app (S21 PR 8): the chat's send dropped every row of a command, so a command ran with nothing on
/// the screen. The rows of a turn reach the callback of `send_claude_with`, with the turn's own command and why.
#[test]
fn a_command_of_a_claude_folder_chat_sends_its_row_to_the_screen() {
    let t = FolderSetup::with_commands("folder-command-rows", serde_json::json!([["ask", "mcp__thoth__run_command", {"command": "ls", "cwd": "/etc"}, "tu-1"]]));
    t.chats.set_claude_test_commands(true);
    let made = t.new_chat().unwrap();
    let entry = t.chats.entry(&made.chat).unwrap();
    let since = t.chats.epoch();
    let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
    let reserved = Chats::reserve(&entry, turn, "go");
    let mut rows = Vec::new();
    let answer = t.chats.send_claude_with(&made.chat, &entry, since, turn, reserved, "go", |_| {}, |_| {}, |row| rows.push(row), |_| {});
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((rows[0].item.as_str(), rows[0].kind, rows[0].phase, rows[0].status.as_deref()), ("tu-1", "command", "completed", Some("declined")));
    assert_eq!(rows[0].detail["command"], "ls");
}

#[test]
fn a_stop_declines_the_waiting_card_of_a_claude_folder_chat_and_nothing_is_written() {
    let t = FolderSetup::new("folder-stop", serde_json::json!([["Write", {"file_path": "late.txt", "content": "x"}, "u1"], ["Write", {"file_path": "later.txt", "content": "x"}, "u2"]]));
    let made = t.new_chat().unwrap();
    let entry = t.chats.entry(&made.chat).unwrap();
    let (worker, cards, turn) = send_folder_turn(&t, &made.chat, "go");
    let card = cards.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(card.turn, turn);
    t.chats.stop(&entry, Some(turn));
    assert!(worker.join().unwrap().is_err());
    assert!(cards.try_recv().is_err(), "no card after the Stop");
    assert!(!t.folder.join("late.txt").exists() && !t.folder.join("later.txt").exists());
    assert_eq!(entry.approvals().unwrap().waiting(), 0);
}

#[test]
fn a_claude_and_a_codex_chat_made_at_once_in_one_folder_cannot_both_start() {
    let t = FolderSetup::new("create-race", serde_json::json!([]));
    let since = t.chats.epoch();
    let held = t.hold.lock().unwrap(); // the Claude process start waits here, after its check passed
    let claude = {
        let (chats, folder) = (Arc::clone(&t.chats), t.folder.clone());
        std::thread::spawn(move || chats.new_claude_folder_chat(&folder, since, Some("claude-haiku-5-5"), |_| {}))
    };
    for _ in 0..500 {
        if t.spawns.load(Ordering::SeqCst) == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(t.spawns.load(Ordering::SeqCst), 1, "the Claude start is in progress");
    let codex = {
        let (chats, folder) = (Arc::clone(&t.chats), t.folder.clone());
        std::thread::spawn(move || chats.new_folder_chat(&folder, &crate::bots::Who::Default, since, |_| {}))
    };
    std::thread::sleep(Duration::from_millis(300));
    assert!(!codex.is_finished(), "Codex's check waits for the Claude chat to be kept");
    drop(held);
    assert!(claude.join().unwrap().is_ok());
    assert_eq!(codex.join().unwrap().unwrap_err().kind, "folder_in_use");
    t.folder_fake.assert_none_running();
    assert!(t.chats.workspace().unwrap().record().chats().unwrap().is_empty());
}

#[test]
fn one_provider_holds_a_real_folder() {
    let t = FolderSetup::new("one-provider", serde_json::json!([]));
    let since = t.chats.epoch();
    let made = t.new_chat().unwrap();
    send_claude_sync(&t.chats, &made.chat, "hello").unwrap();
    // a second Claude chat in the same folder is fine; Codex is refused, before anything starts
    assert!(t.new_chat().is_ok());
    let refused = t.chats.new_folder_chat(&t.folder, &crate::bots::Who::Default, since, |_| {}).unwrap_err();
    assert_eq!(refused.kind, "folder_in_use");
    t.folder_fake.assert_none_running();
    assert!(t.chats.workspace().unwrap().record().chats().unwrap().is_empty());

    // and the other way round: a folder with a Codex chat in the record is refused to Claude, with no process
    let u = FolderSetup::new("one-provider-codex", serde_json::json!([]));
    let codex = u.chats.new_folder_chat(&u.folder, &crate::bots::Who::Default, u.chats.epoch(), |_| {}).unwrap();
    assert_eq!(codex.folder.as_deref(), Some(u.folder.to_str().unwrap()));
    let spawned = u.spawns.load(Ordering::SeqCst);
    assert_eq!(u.new_chat().unwrap_err().kind, "folder_in_use");
    assert_eq!(u.spawns.load(Ordering::SeqCst), spawned, "no Claude process for a folder another provider holds");
}

#[test]
fn a_claude_folder_chat_does_not_start_when_the_folder_check_or_the_start_fails() {
    let t = FolderSetup::new("folder-refused", serde_json::json!([]));
    let since = t.chats.epoch();
    let model = Some("claude-haiku-5-5");
    // the app's own folders, a missing folder, a file, a link and a relative path: refused by the folder check
    let link = t.data.join("link");
    std::os::unix::fs::symlink(&t.folder, &link).unwrap();
    std::fs::write(t.data.join("file"), "x").unwrap();
    for bad in [t.data.join("data"), t.data.join("home"), t.data.clone(), t.data.join("missing"), t.data.join("file"), link, PathBuf::from("project"), PathBuf::from("/")] {
        let error = t.chats.new_claude_folder_chat(&bad, since, model, |_| {}).unwrap_err();
        assert_eq!(error.kind, "folder_refused", "{bad:?}");
    }
    assert_eq!(t.spawns.load(Ordering::SeqCst), 0, "no process for a refused folder");
    assert_eq!(t.chats.new_claude_folder_chat(&t.folder, since, Some("nope"), |_| {}).unwrap_err().kind, "bad_model");
    t.chats.set_claude_test_status(ClaudeStatus::SignedOut);
    assert_eq!(t.new_chat().unwrap_err().kind, "claude_not_ready");
    assert_eq!(t.spawns.load(Ordering::SeqCst), 0);
    t.chats.set_claude_test_status(ClaudeStatus::Ready);
    // a start that fails leaves no chat
    let before = t.chats.chats.lock().unwrap().len();
    let failing: TestSpawnFn = Arc::new(|_, _, _, _, _, _| Err(CodexError::ProcessDied));
    t.chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), failing);
    assert_eq!(t.new_chat().unwrap_err().kind, "claude_start_failed");
    assert_eq!(t.chats.chats.lock().unwrap().len(), before);
    assert_eq!(t.chats.claude_live_processes(), 0);
}

#[test]
fn a_claude_folder_chat_is_refused_when_the_folder_changes_before_a_send() {
    let t = FolderSetup::new("folder-moved", serde_json::json!([]));
    let made = t.new_chat().unwrap();
    // the folder is replaced by a link to another folder: the next send runs rule 3 again and does not reach Claude
    let other = t.data.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::remove_dir_all(&t.folder).unwrap();
    std::os::unix::fs::symlink(&other, &t.folder).unwrap();
    let error = send_claude_sync(&t.chats, &made.chat, "hello").unwrap_err();
    // Claude never got the message, and the screen is told it is the folder, not Claude
    assert_eq!((error.kind, error.why), ("folder_refused", Some("symlink")));
    assert!(t.chats.index.get(&made.chat).unwrap().is_none(), "nothing is recorded for a chat that was refused");
}

#[test]
fn a_claude_folder_chat_whose_parent_folder_became_a_link_says_it_is_the_folder() {
    let t = FolderSetup::new("parent-moved", serde_json::json!([]));
    let inner = t.folder.join("inner");
    std::fs::create_dir(&inner).unwrap();
    let made = t.chats.new_claude_folder_chat(&inner, t.chats.epoch(), Some("claude-haiku-5-5"), |_| {}).unwrap();
    let moved = t.data.join("moved");
    std::fs::rename(&t.folder, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &t.folder).unwrap();
    let error = send_claude_sync(&t.chats, &made.chat, "hello").unwrap_err();
    assert_eq!((error.kind, error.why), ("folder_refused", Some("cannot_check")));
    assert!(t.chats.index.get(&made.chat).unwrap().is_none());
}

#[test]
fn a_claude_folder_chat_whose_cli_dies_before_its_init_says_it_did_not_start() {
    let t = FolderSetup::new("dies-before-init", serde_json::json!([]));
    // the CLI exits before it answers the app's initialize request: the message is never written to it
    *t.init_env.lock().unwrap() = vec![("FAKE_DIE", "1")];
    let made = t.new_chat().unwrap();
    let error = send_claude_sync(&t.chats, &made.chat, "hello").unwrap_err();
    assert_eq!(error.kind, "claude_start_failed");
    assert!(t.chats.index.get(&made.chat).unwrap().is_none(), "the message never got in, so nothing is recorded");
}

#[test]
fn a_claude_folder_chat_whose_init_gate_refuses_is_still_the_chat_that_cannot_go_on() {
    let t = FolderSetup::new("init-gate", serde_json::json!([]));
    // an init that is not the read-only one (the engine's gate) comes after the prompt is written: the closed card, as before
    *t.init_env.lock().unwrap() = vec![("FAKE_PERMISSION_MODE", "bypassPermissions")];
    let made = t.new_chat().unwrap();
    let refused = send_claude_sync(&t.chats, &made.chat, "hello").unwrap_err();
    assert_eq!(refused.kind, "unsafe");
    assert!(refused.message.starts_with("stopped for safety: "), "{}", refused.message);
}


// ---- S17 PR 6: saved Claude folder chats ----

/// S26 (Tester M10-M13): what each chat is told, read from the chat's own session, so a call site that passes nothing or
/// the wrong folder fails here. The notes of folder X reach X and never Y
fn s26_told_setup(tag: &str) -> FolderSetup {
    use crate::memory::{Memory, Scope};
    let t = FolderSetup::with_claude_memory(tag);
    let memory = Memory::at(&t.data);
    memory.add(&Scope::All, "everywhere PELICAN").unwrap();
    memory.add(&Scope::Folder(t.folder.clone()), "only this folder HERON").unwrap();
    memory.add(&Scope::Folder(t.data.join("elsewhere")), "only the other folder FALCON").unwrap();
    std::fs::write(t.data.join("fake-home/.claude/CLAUDE.md"), "Call me Boss CONDOR.").unwrap();
    t
}

fn told(t: &FolderSetup, chat: &str) -> String {
    t.chats.entry(chat).unwrap().claude.as_ref().unwrap().instructions().expect("the chat was told something").to_owned()
}

#[test]
fn s26_a_new_claude_text_chat_and_a_new_folder_chat_are_told_the_notes_of_their_own_scope() {
    let t = s26_told_setup("s26-new");
    let since = t.chats.epoch();
    let text = told(&t, &t.chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat);
    assert!(text.contains("everywhere PELICAN") && text.contains("CONDOR"), "all chats and the owner's file");
    assert!(!text.contains("HERON") && !text.contains("FALCON"), "a text chat gets no folder's notes");
    let folder = told(&t, &t.new_chat().unwrap().chat);
    assert!(folder.contains("everywhere PELICAN") && folder.contains("only this folder HERON") && folder.contains("CONDOR"));
    assert!(!folder.contains("FALCON"), "folder X never gets another folder's notes");
    t.chats.close();
}

#[test]
fn s26_a_saved_claude_text_chat_and_a_saved_folder_chat_are_told_the_notes_of_their_own_scope_when_opened() {
    let t = s26_told_setup("s26-saved");
    let since = t.chats.epoch();
    let (text_id, folder_id) = ("66666666-6666-4666-8666-666666666666", "77777777-7777-4777-8777-777777777777");
    t.chats.index.put(crate::store::Entry::claude_text(text_id)).unwrap();
    write_session(&t.data, text_id, "{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"Saved text chat\"}}\n{\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{\"type\":\"text\",\"text\":\"OK\"}]}}\n");
    t.chats.index.put(crate::store::Entry::claude_folder(folder_id, &t.folder)).unwrap();
    write_folder_session(&t, folder_id, "Saved folder chat");
    t.chats.open(text_id, since).unwrap();
    t.chats.open(folder_id, since).unwrap();
    assert_eq!(t.spawns.load(Ordering::SeqCst), 0, "opening starts no process");
    let text = told(&t, text_id);
    assert!(text.contains("everywhere PELICAN") && text.contains("CONDOR") && !text.contains("HERON") && !text.contains("FALCON"));
    let folder = told(&t, folder_id);
    assert!(folder.contains("only this folder HERON") && folder.contains("CONDOR") && !folder.contains("FALCON"));
    t.chats.close();
}

#[test]
fn s32_a_claude_chat_that_has_not_started_is_told_a_note_changed_since_and_one_that_has_run_keeps_its_text() {
    use crate::memory::Scope;
    let t = s26_told_setup("s32-claude");
    let since = t.chats.epoch();
    let (idle, ran) = (t.chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat, t.new_chat().unwrap().chat);
    send_claude_sync(&t.chats, &ran, "hello").unwrap();
    let before = (told(&t, &idle), told(&t, &ran));
    assert!(!before.0.contains("KESTREL"));
    let memory = t.chats.memory().unwrap();
    let note = memory.add(&Scope::All, "pinned KESTREL").unwrap();
    memory.set_pinned(&Scope::All, &note.id, true, 0).unwrap();
    let spawns = t.spawns.load(Ordering::SeqCst);
    t.chats.refresh_empty();
    assert!(told(&t, &idle).contains("pinned KESTREL"), "the chat that has not started is told the new notes");
    assert_eq!(told(&t, &ran), before.1, "a chat that has run keeps what it was told");
    assert_eq!(t.spawns.load(Ordering::SeqCst), spawns, "nothing was started");
    t.chats.close();
}

/// Security M1 on #301: a clean chat that has not started, told an index that now holds a tagged memory, starts tainted (T-P1/T6)
#[test]
fn s32_a_claude_chat_that_has_not_started_and_is_told_a_tagged_memory_starts_tainted_and_a_tainted_one_stays_so() {
    use crate::memory::Scope;
    let t = FolderSetup::with_memory_tools("s32-taint", serde_json::json!([]));
    let since = t.chats.epoch();
    let (text, folder) = (t.chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat, t.new_chat().unwrap().chat);
    let tainted = |chat: &str| t.chats.entry(chat).unwrap().claude.as_ref().unwrap().memory().unwrap().tainted();
    assert!(!tainted(&text) && !tainted(&folder), "made clean: nothing tagged yet");
    let model = t.chats.model_memory().unwrap();
    model.add_model(&Scope::All, "a web page said LAPWING", "codex", "c-other", true).unwrap();
    t.chats.refresh_empty();
    for chat in [&text, &folder] {
        assert!(told(&t, chat).contains("LAPWING"), "told the tagged line");
        assert!(tainted(chat), "and tainted with it");
    }
    // the tagged line goes away: a chat that was tainted stays tainted (raised only)
    let id = model.list(&Scope::All).unwrap().notes[0].id.clone();
    model.delete(&Scope::All, &id).unwrap();
    t.chats.refresh_empty();
    assert!(t.chats.entry(&text).unwrap().claude.as_ref().unwrap().instructions().is_none() && tainted(&text), "the line is gone, the taint stays (fail closed)");
    t.chats.close();
}

/// S33 M3 (also after `refresh_empty`): a new bot chat is told All chats, then its bot, then its folder, from one read, and a tagged
/// line in the bot's section starts it tainted; another bot's notes never reach it
#[test]
fn s33_m3_a_new_bot_chat_is_told_its_bots_notes_after_the_tie_and_a_tagged_one_starts_it_tainted() {
    use crate::bots::{Bot, Bots};
    use crate::memory::Scope;
    let t = FolderSetup::with_memory_tools("s33-m3", serde_json::json!([]));
    let bots = Bots::at(&t.data);
    let mk = |name: &str| bots.add(&Bot { name: name.into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
    let (a, b) = (mk("Scribe"), mk("Other"));
    let (memory, model) = (t.chats.memory().unwrap(), t.chats.model_memory().unwrap());
    // the index tells pinned notes only
    for (scope, text) in [(Scope::All, "everywhere PELICAN"), (Scope::Bot(a.clone()), "only scribe OSPREY"), (Scope::Bot(b.clone()), "only the other bot FALCON"), (Scope::Folder(t.folder.clone()), "only this folder HERON")] {
        let note = memory.add(&scope, text).unwrap();
        memory.set_pinned(&scope, &note.id, true, 0).unwrap();
    }
    let tainted = |chat: &str| t.chats.entry(chat).unwrap().claude.as_ref().unwrap().memory().unwrap().tainted();
    let chat = t.new_chat().unwrap().chat;
    // made before its bot is known: Default notes only, then tied, then told again
    assert!(!told(&t, &chat).contains("OSPREY"));
    bots.bind(&chat, &a).unwrap();
    t.chats.told_again(&chat);
    t.chats.refresh_empty();
    let text = told(&t, &chat);
    let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{needle} missing in {text}"));
    assert!(at("PELICAN") < at("OSPREY") && at("OSPREY") < at("HERON"), "All chats, then this bot, then this folder: {text}");
    assert!(text.contains("## This bot") && !text.contains("FALCON"), "another bot's notes never reach it: {text}");
    assert!(!tainted(&chat), "nothing tagged yet");
    // a tagged line in the bot's section: the next refresh tells it and the chat starts tainted
    model.add_model(&Scope::Bot(a.clone()), "a web page said LAPWING", "codex", "c-other", true).unwrap();
    t.chats.refresh_empty();
    assert!(told(&t, &chat).contains("LAPWING") && tainted(&chat), "the tagged line is told and taints the chat");
    // a chat of the other bot never sees it, and a Default chat sees neither bot
    let other = t.new_chat().unwrap().chat;
    bots.bind(&other, &b).unwrap();
    t.chats.told_again(&other);
    t.chats.refresh_empty();
    assert!(told(&t, &other).contains("FALCON") && !told(&t, &other).contains("LAPWING") && !told(&t, &other).contains("OSPREY") && !tainted(&other));
    let plain = t.new_chat().unwrap().chat;
    assert!(!told(&t, &plain).contains("OSPREY") && !told(&t, &plain).contains("FALCON") && !tainted(&plain));
    // a bot that is being deleted holds no notes for a chat: fail closed
    let file = t.data.join("bots/bots.json");
    let mut json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    json["bots"].as_array_mut().unwrap().iter_mut().find(|x| x["id"] == b.as_str()).unwrap()["deleting"] = true.into();
    std::fs::write(&file, json.to_string()).unwrap();
    memory.add(&Scope::All, "pinned KESTREL").unwrap();
    t.chats.refresh_empty();
    assert!(t.chats.entry(&other).unwrap().claude.as_ref().unwrap().instructions().is_none(), "no bot rights, no notes at all (I3)");
    t.chats.close();
}

/// S33 P1: from the chat's record to the servers its first turn tries: a bot chat tries its bot's only, Default every one
#[cfg(target_os = "macos")]
#[test]
fn s33_p1_the_first_turn_of_a_bot_chat_tries_only_its_bots_servers() {
    use crate::bots::{Bot, Bots};
    use crate::engine::claude::admin::McpAdmin;
    let t = FolderSetup::with_claude_memory("s33-mcp");
    let settings = Arc::new(crate::settings::Settings::at(&t.data));
    settings
        .mcp_edit(|list| {
            // a program that ends at once: a server that was tried shows as failed
            for name in ["s33-own", "s33-other"] {
                list.insert(name.into(), serde_json::json!({"command": "/usr/bin/true"}));
            }
            Ok(())
        })
        .unwrap();
    let list = McpAdmin::new(settings, t.data.clone(), Arc::new(|_| true));
    let status = || list.list().into_iter().map(|s| format!("{} {}", s.name, s.status)).collect::<Vec<_>>();
    let bots = Bots::at(&t.data);
    let bot = bots.add(&Bot { name: "Maker".into(), mcp: vec!["s33-own".into()], ..Bot::default_bot() }).unwrap().id;
    let send = |chat: &str| {
        let entry = t.chats.entry(chat).unwrap();
        t.chats.serve(&entry.turn, &t.chats.bot_of(chat)); // as `chat_send` does
        let _ = send_claude_sync(&t.chats, chat, "go");
    };
    let chat = t.new_chat().unwrap().chat;
    bots.bind(&chat, &bot).unwrap();
    send(&chat);
    assert_eq!(status(), ["s33-other on", "s33-own failed"], "the other server was never tried");
    send(&t.new_chat().unwrap().chat);
    assert_eq!(status(), ["s33-other failed", "s33-own failed"], "Default is as before");
    t.chats.close();
}

/// S35 F8: from the chat's record to the servers its first turn tries, in a bot's folder
#[cfg(target_os = "macos")]
#[test]
fn f8_in_a_bots_folder_only_defaults_chat_in_its_own_folder_tries_the_servers_of_settings() {
    use crate::bots::{Bot, DEFAULT_ID};
    use crate::engine::claude::admin::McpAdmin;
    let t = FolderSetup::with_claude_memory("f8-mcp");
    let settings = Arc::new(crate::settings::Settings::at(&t.data));
    settings
        .mcp_edit(|list| {
            list.insert("f8-own".into(), serde_json::json!({"command": "/usr/bin/true"})); // tried shows as failed
            Ok(())
        })
        .unwrap();
    let list = McpAdmin::new(settings, t.data.clone(), Arc::new(|_| true));
    let status = || list.list()[0].status;
    let bots = t.chats.bots().unwrap();
    let maker = bots.add(&Bot { name: "Maker".into(), mcp: vec!["f8-own".into()], ..Bot::default_bot() }).unwrap().id;
    let home = |bot: &str| PathBuf::from(bots.home_folder(bot).unwrap().unwrap());
    let (own, theirs) = (home(DEFAULT_ID), home(&maker));
    let send = |folder: &Path, bot: Option<&str>| {
        let chat = t.chats.new_claude_folder_chat(folder, t.chats.epoch(), Some("claude-haiku-5-5"), |_| {}).unwrap().chat;
        if let Some(bot) = bot {
            bots.bind(&chat, bot).unwrap(); // after the process started, as `chat_new` does
        }
        let entry = t.chats.entry(&chat).unwrap();
        t.chats.serve(&entry.turn, &t.chats.bot_of(&chat));
        send_claude_sync(&t.chats, &chat, "go").unwrap();
    };
    send(&own, Some(&maker));
    send(&theirs, Some(&maker));
    send(&theirs, None);
    assert_eq!(status(), "on", "never tried");
    send(&own, None);
    assert_eq!(status(), "failed", "Default in its own folder");
    t.chats.close();
}

/// S33 I4: a chat let go whose index row cannot be removed (twice) is told to the caller, not ignored; once the folder works again
/// the next call removes it
#[test]
fn s33_i4_discarding_a_new_chat_says_so_when_its_row_cannot_be_removed() {
    let t = FolderSetup::with_memory_tools("s33-i4", serde_json::json!([]));
    let chat = t.new_chat().unwrap().chat;
    let dir = t.data.join("data/chat-index");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let kept = t.chats.discard_new(&chat);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(!kept, "the row stayed: the caller must not say the chat is gone");
    assert!(t.chats.discard_new(&chat), "removed once the folder can be written");
    t.chats.close();
}

/// S33 M2: the scope a `memory_*` command names (`bot` and `folder` together name nothing; an unknown bot is refused the way a missing note is)
#[test]
fn s33_m2_a_command_names_a_bot_only_if_it_exists_and_never_together_with_a_folder() {
    use crate::bots::{Bot, Bots};
    use crate::memory::Scope;
    let t = FolderSetup::with_memory_tools("s33-scope", serde_json::json!([]));
    let made = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
    assert_eq!(t.chats.memory_scope(None, None).unwrap(), Scope::All);
    assert_eq!(t.chats.memory_scope(None, Some("default")).unwrap(), Scope::All, "Default's notes are All chats");
    assert_eq!(t.chats.memory_scope(None, Some(&made)).unwrap(), Scope::Bot(made.clone()));
    assert_eq!(t.chats.memory_scope(None, Some("fedcba9876543210")).unwrap_err().kind, "memory_not_allowed");
    assert_eq!(t.chats.memory_scope(None, Some("Scribe")).unwrap_err().kind, "memory_not_allowed", "a name is not an id");
    let folder = t.folder.to_str().unwrap();
    assert_eq!(t.chats.memory_scope(Some(folder), Some(&made)).unwrap_err().kind, "memory_bad_arguments");
    assert_eq!(t.chats.memory_scope(Some(folder), None).unwrap(), Scope::Folder(t.folder.clone()));
    // no file is made for a bot that does not exist
    let _ = t.chats.memory().unwrap().add(&Scope::Bot("fedcba9876543210".into()), "x");
    assert!(!t.data.join("memory/bots").exists(), "no bots folder either");
    t.chats.close();
}

/// S33 I3 (Lead): bot memory is never lost silently. A refused `bots.json` or `assign.json` is an error the screen can show
/// (`bot_unsafe`), not "no such bot" and not an empty list
#[test]
fn s33_i3_a_refused_bot_store_is_an_error_the_screen_can_show_not_an_empty_answer() {
    use crate::bots::{Bot, Bots};
    use crate::memory::Scope;
    let t = FolderSetup::with_memory_tools("s33-i3-err", serde_json::json!([]));
    let made = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
    assert_eq!(t.chats.memory_scope(None, Some(&made)).unwrap(), Scope::Bot(made.clone()));
    assert!(t.chats.bots().unwrap().check().is_ok());
    for name in ["assign.json", "bots.json"] {
        let file = t.data.join("bots").join(name);
        let before = std::fs::read(&file).ok();
        std::fs::write(&file, "{\"version\":99}").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(t.chats.memory_scope(None, Some(&made)).unwrap_err().kind, "bot_unsafe", "{name}");
        assert_eq!(t.chats.bots().unwrap().check().unwrap_err().kind(), "bot_unsafe", "{name}");
        assert_eq!(t.chats.memory_scope(None, Some("default")).unwrap(), Scope::All, "Default's notes need no bot store");
        match before {
            Some(b) => std::fs::write(&file, b).unwrap(),
            None => std::fs::remove_file(&file).unwrap(),
        }
    }
    t.chats.close();
}

/// What the owner's bots are for a test: A and B, a pinned note in All chats, one in each bot
fn s33_bots_with_pinned_notes(data: &Path, memory: &crate::memory::Memory) -> (String, String) {
    use crate::bots::{Bot, Bots};
    use crate::memory::Scope;
    let bots = Bots::at(data);
    let mk = |name: &str| bots.add(&Bot { name: name.into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
    let (a, b) = (mk("Scribe"), mk("Other"));
    for (scope, text) in [(Scope::All, "everywhere PELICAN"), (Scope::Bot(a.clone()), "only scribe OSPREY"), (Scope::Bot(b.clone()), "only the other bot FALCON")] {
        let note = memory.add(&scope, text).unwrap();
        memory.set_pinned(&scope, &note.id, true, 0).unwrap();
    }
    (a, b)
}

/// The record of the owner's bots as a test leaves it: `gone` is no longer listed (an assign entry for an unknown id)
fn s33_forget_bot(data: &Path, gone: &str) {
    let file = data.join("bots/bots.json");
    let mut json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    json["bots"].as_array_mut().unwrap().retain(|x| x["id"] != gone);
    std::fs::write(&file, json.to_string()).unwrap();
}

/// S33 I3 (Tester M1 on #310): a saved Claude chat that is opened again is told what its own bot may see: its bot's notes, and
/// no notes at all when it has no bot right (an unknown id)
#[test]
fn s33_a_reopened_claude_chat_is_told_its_own_bots_notes_and_a_chat_with_no_bot_right_none() {
    use crate::bots::Bots;
    let t = FolderSetup::with_memory_tools("s33-reopen", serde_json::json!([]));
    let (a, b) = s33_bots_with_pinned_notes(&t.data, &t.chats.memory().unwrap());
    let bots = Bots::at(&t.data);
    let since = t.chats.epoch();
    let (mine, lost, plain) = ("66666666-6666-4666-8666-666666666666", "77777777-7777-4777-8777-777777777777", "88888888-8888-4888-8888-888888888888");
    for id in [mine, lost, plain] {
        t.chats.index.put(crate::store::Entry::claude_text(id)).unwrap();
        write_session(&t.data, id, "{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"Saved\"}}\n{\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{\"type\":\"text\",\"text\":\"OK\"}]}}\n");
    }
    bots.bind(mine, &a).unwrap();
    bots.bind(lost, &b).unwrap();
    s33_forget_bot(&t.data, &b); // its bot is not in bots.json any more
    for id in [mine, lost, plain] {
        t.chats.open(id, since).unwrap();
    }
    let text = told(&t, mine);
    assert!(text.contains("everywhere PELICAN") && text.contains("only scribe OSPREY") && text.contains("## This bot") && !text.contains("FALCON"), "{text}");
    assert!(t.chats.entry(lost).unwrap().claude.as_ref().unwrap().instructions().is_none(), "no bot right, no notes (I3)");
    let plain_text = told(&t, plain);
    assert!(plain_text.contains("PELICAN") && !plain_text.contains("OSPREY") && !plain_text.contains("FALCON"), "a Default chat as before: {plain_text}");
    t.chats.close();
}

/// S33 I3 (Security L1 on #310): a Codex chat that moves to Claude is told what its own bot may see, not Default's
#[test]
fn s33_a_codex_chat_that_moves_to_claude_is_told_its_own_bots_notes_and_a_chat_with_no_bot_right_none() {
    use crate::bots::Bots;
    use std::os::unix::fs::PermissionsExt;
    for (name, forget) in [("bot", false), ("nobot", true)] {
        let data = new_data_dir(&format!("s33-switch-{name}"));
        let _clean = DirCleanup(data.clone());
        let home_dir = data.join("fake-home/.claude");
        std::fs::create_dir_all(&home_dir).unwrap();
        std::fs::set_permissions(&home_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let memory = crate::memory::Memory::at(&data).with_bots(Arc::new(Bots::at(&data)));
        let (a, _) = s33_bots_with_pinned_notes(&data, &memory);
        let fake = HubFake::new("ok", (1, 0), &[]);
        let log = Arc::new(SpawnLog::default());
        let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_bots(Bots::at(&data)).with_memory(memory).with_claude_home(Some(home_dir)));
        chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
        let since = chats.epoch();
        let (home, _) = open_tracked_codex_chat(&chats);
        Bots::at(&data).bind(&home, &a).unwrap();
        if forget {
            s33_forget_bot(&data, &a);
        }
        chats.switch_to_claude(&home, since, HAIKU).unwrap();
        let told = chats.entry(&home).unwrap().claude.as_ref().unwrap().instructions().map(|t| t.to_owned());
        if forget {
            // only the owner-reviewed suggestion line (no store write by the model): none of the notes
            let told = told.unwrap_or_default();
            assert!(!told.contains("PELICAN") && !told.contains("OSPREY") && !told.contains("FALCON"), "no bot right: no notes at all: {told}");
        } else {
            let told = told.expect("told");
            assert!(told.contains("everywhere PELICAN") && told.contains("only scribe OSPREY") && !told.contains("FALCON"), "{told}");
        }
        chats.close();
    }
}

/// A saved session of a chat in `folder` (the folder's own project directory)
fn write_folder_session(t: &FolderSetup, id: &str, first: &str) -> PathBuf {
    write_folder_session_saying(&t.data, &t.folder, id, first, "OK")
}

/// [`write_folder_session`] with the answer `answer` (JSON-safe text)
fn write_folder_session_saying(data: &Path, folder: &Path, id: &str, first: &str, answer: &str) -> PathBuf {
    let path = storage::test_folder_session_path(data, "default", folder, id);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    for dir in path.ancestors().skip(1).take_while(|d| *d != data) {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    std::fs::write(
        &path,
        format!(
            "{{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{{\"role\":\"user\",\"content\":\"{first}\"}}}}\n\
             {{\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{{\"type\":\"text\",\"text\":\"{answer}\"}}]}}}}\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    path
}

#[test]
fn a_saved_claude_folder_chat_is_listed_reopens_without_a_process_and_delete_removes_its_session_and_frees_the_folder() {
    let t = FolderSetup::new("folder-saved", serde_json::json!([]));
    let since = t.chats.epoch();
    let id = "77777777-7777-4777-8777-777777777777";
    t.chats.index.put(crate::store::Entry::claude_folder(id, &t.folder)).unwrap();
    let session = write_folder_session(&t, id, "Saved folder chat");
    // listed with its folder, under the folder rows and not as a text chat
    let rows = t.chats.folder_list_filtered(since, Duration::from_secs(5), false).unwrap();
    let row = rows.chats.iter().find(|c| c.info.chat == id).expect("the saved Claude folder chat is listed");
    assert_eq!((row.info.engine, row.info.title.as_str(), row.folder.as_str()), (EngineId::Claude, "Saved folder chat", t.folder.to_str().unwrap()));
    assert!(t.chats.list(None, since).unwrap().chats.iter().all(|c| c.chat != id));
    assert!(t.chats.folder_list_filtered(since, Duration::from_secs(5), true).unwrap().chats.iter().all(|c| c.info.chat != id));
    // reopened with its folder and its history; no process starts and Codex holds no record
    let opened = t.chats.open(id, since).unwrap();
    assert_eq!((opened.folder.as_deref(), opened.engine, opened.turns.len()), (Some(t.folder.to_str().unwrap()), Some(EngineId::Claude), 1));
    assert_eq!(t.spawns.load(Ordering::SeqCst), 0);
    // the folder is held by Claude: Codex is refused
    assert_eq!(t.chats.new_folder_chat(&t.folder, &crate::bots::Who::Default, since, |_| {}).unwrap_err().kind, "folder_in_use");
    // archive moves it to the archived list and back; the session file stays
    t.chats.manage(id, since, ChatCommand::Archive).unwrap();
    assert!(session.exists());
    assert!(t.chats.folder_list_filtered(since, Duration::from_secs(5), false).unwrap().chats.iter().all(|c| c.info.chat != id));
    assert!(t.chats.folder_list_filtered(since, Duration::from_secs(5), true).unwrap().chats.iter().any(|c| c.info.chat == id));
    assert_eq!(t.chats.new_folder_chat(&t.folder, &crate::bots::Who::Default, since, |_| {}).unwrap_err().kind, "folder_in_use", "an archived chat still holds the folder");
    t.chats.manage(id, since, ChatCommand::Unarchive).unwrap();
    // delete removes the session file and the index row, so the folder is free for Codex
    t.chats.manage(id, since, ChatCommand::Delete { archived: false }).unwrap();
    assert!(!session.exists());
    assert!(t.chats.index.get(id).unwrap().is_none());
    assert!(t.chats.folder_list_filtered(since, Duration::from_secs(5), false).unwrap().chats.iter().all(|c| c.info.chat != id));
    assert!(t.chats.new_folder_chat(&t.folder, &crate::bots::Who::Default, since, |_| {}).is_ok(), "Codex can use the folder after the last Claude chat is deleted");
}

#[test]
fn a_saved_claude_folder_chat_in_a_folder_that_is_now_a_link_is_not_listed_and_does_not_open() {
    let t = FolderSetup::new("folder-saved-moved", serde_json::json!([]));
    let since = t.chats.epoch();
    let id = "88888888-8888-4888-8888-888888888888";
    t.chats.index.put(crate::store::Entry::claude_folder(id, &t.folder)).unwrap();
    write_folder_session(&t, id, "Saved folder chat");
    let other = t.data.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::remove_dir_all(&t.folder).unwrap();
    std::os::unix::fs::symlink(&other, &t.folder).unwrap();
    assert!(t.chats.folder_list_filtered(since, Duration::from_secs(5), false).unwrap().chats.iter().all(|c| c.info.chat != id));
    let refused = t.chats.open(id, since).unwrap_err();
    assert_eq!((refused.kind, refused.path.as_deref()), ("folder_refused", Some(t.folder.to_str().unwrap())));
    assert_eq!(t.spawns.load(Ordering::SeqCst), 0);
}

#[test]
fn an_empty_codex_folder_chat_becomes_a_claude_chat_in_its_folder_and_a_chat_with_a_message_does_not() {
    let t = FolderSetup::new("folder-replace", serde_json::json!([]));
    let since = t.chats.epoch();
    let model = Some("claude-haiku-5-5");
    let codex = t.chats.new_folder_chat(&t.folder, &crate::bots::Who::Default, since, |_| {}).unwrap();
    // the pane's own empty Codex chat holds the folder: a plain new Claude chat is refused, a replacing one is not
    assert_eq!(t.new_chat().unwrap_err().kind, "folder_in_use");
    // a refused folder leaves the old chat as it was
    let bad = t.data.join("missing");
    assert_eq!(t.chats.replace_empty_with_claude(&codex.chat, Some(&bad), since, model, |_| {}).unwrap_err().kind, "folder_refused");
    assert!(t.chats.entry(&codex.chat).is_some());
    let made = t.chats.replace_empty_with_claude(&codex.chat, Some(&t.folder), since, model, |_| {}).unwrap();
    assert_eq!(made.folder.as_deref(), Some(t.folder.to_str().unwrap()));
    assert!(t.chats.entry(&codex.chat).is_none() && t.chats.index.get(&codex.chat).unwrap().is_none(), "the empty Codex chat and its record are gone");
    t.folder_fake.assert_none_running();
    assert_eq!(t.chats.new_folder_chat(&t.folder, &crate::bots::Who::Default, since, |_| {}).unwrap_err().kind, "folder_in_use", "the folder is Claude's now");
    // a Claude folder chat with no message goes to another folder, the old one is let go
    let other = std::fs::canonicalize({ std::fs::create_dir_all(t.data.join("other")).unwrap(); t.data.join("other") }).unwrap();
    let moved = t.chats.replace_empty_with_claude(&made.chat, Some(&other), since, model, |_| {}).unwrap();
    assert_eq!(moved.folder.as_deref(), Some(other.to_str().unwrap()));
    assert!(t.chats.entry(&made.chat).is_none());
    assert_eq!(t.chats.claude_live_processes(), 1);
    // once it has a message it can not be replaced
    send_claude_sync(&t.chats, &moved.chat, "hello").unwrap();
    assert_eq!(t.chats.replace_empty_with_claude(&moved.chat, Some(&t.folder), since, model, |_| {}).unwrap_err().kind, "chat_not_empty");
    assert!(t.chats.entry(&moved.chat).is_some());
}

// ---- S18 L2b: the owner's notes in a Claude chat ----

fn notes_chats(data: &Path, fx: &Arc<Fixture>, log: &Arc<SpawnLog>) -> Arc<Chats> {
    let chats = Arc::new(Chats::new("/nonexistent-codex", data.join("codex-chats")).with_notes(fx.clone()));
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    chats
}

#[test]
fn a_claude_text_chat_gets_its_notes_in_front_of_the_message_and_only_the_message_is_shown_back() {
    let data = new_data_dir("notes");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let fx = Fixture::new();
    let shown = fx.vault.create("", "Pasta", &[], "how to cook pasta well").unwrap();
    fx.vault.create("", "Pasta plan", &[], "pasta pasta pasta only the owner may read this").unwrap();
    fx.grant(&shown.id);
    let chats = notes_chats(&data, &fx, &log);
    let since = chats.epoch();
    let chat = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    // the model gets the block, then a blank line, then the message as typed (the fake CLI echoes what it was sent)
    let sent = send_claude_sync(&chats, &chat, "tell me about pasta").unwrap().text;
    assert!(chats.index.get(&chat).unwrap().unwrap().note_ids().unwrap().contains(&shown.id));
    let prompt = sent.strip_prefix("new:").unwrap();
    assert!(prompt.starts_with("<thoth_notes>\n") && prompt.ends_with("</thoth_notes>\n\ntell me about pasta"), "{prompt}");
    assert!(prompt.contains("## Pasta") && prompt.contains("how to cook pasta well") && !prompt.contains("only the owner"), "{prompt}");
    // the chat's own record, its list row and its saved history show what the owner typed
    assert_eq!(chats.transcripts.read(&chat).unwrap()[0].text, "tell me about pasta");
    let saved = storage::read_session(&data, "default", &chat).unwrap();
    assert_eq!(saved.info.title, "tell me about pasta");
    assert_eq!(saved.turns[0].items[0].text, "tell me about pasta");
    // the same notes, unchanged: not sent again; changed: sent again
    assert_eq!(send_claude_sync(&chats, &chat, "pasta again").unwrap().text, "new:pasta again");
    fx.vault.update(&shown.id, &shown.rev, "Pasta", &[], "how to cook pasta and rice").unwrap();
    let again = send_claude_sync(&chats, &chat, "pasta once more").unwrap().text;
    assert!(again.contains("and rice") && again.ends_with("\n\npasta once more"), "{again}");
    // another chat has its own memory, and a chat with no rule gets nothing
    let other = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    assert!(send_claude_sync(&chats, &other, "pasta").unwrap().text.contains("## Pasta"));
    let narrowed = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    fx.access.lock().unwrap().chat_narrow.insert(narrowed.clone(), vec![]);
    assert_eq!(send_claude_sync(&chats, &narrowed, "pasta").unwrap().text, "new:pasta");
    chats.close();
}

#[test]
fn a_claude_turn_that_fails_after_the_cli_took_its_message_counts_the_notes_as_sent_and_one_that_never_went_out_does_not() {
    let data = new_data_dir("notes-fail");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let fx = Fixture::new();
    let n = fx.vault.create("", "Pasta", &[], "pasta").unwrap();
    fx.grant(&n.id);
    let chats = notes_chats(&data, &fx, &log);
    let since = chats.epoch();
    // the fake CLI reads this at its start, and fails a turn only while the file exists
    let fail = data.join("fail-the-turn");
    *log.fail_file.lock().unwrap() = Some(fail.clone());
    let chat = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    // a message so long that the block would not fit in the most the CLI is sent: no block, no memory of one
    let long = "p".repeat(crate::codex::MAX_TEXT_BYTES - 10);
    assert_eq!(send_claude_sync(&chats, &chat, &long).unwrap().text, format!("new:{long}"));
    assert_eq!(chats.memo.seen(&chat).bytes, 0);
    // the CLI takes the message, with the block, and the turn fails: the block is in its record, so it is counted
    std::fs::write(&fail, "").unwrap();
    assert!(send_claude_sync(&chats, &chat, "pasta please").is_err());
    let counted = chats.memo.seen(&chat).bytes;
    assert!(counted > 0);
    let record = std::fs::read_to_string(storage::test_session_path(&data, "default", &chat)).unwrap();
    assert_eq!(record.matches("<thoth_notes>").count(), 1, "the CLI's record holds the block once");
    // the next turn does not send it again, and counts nothing more
    std::fs::remove_file(&fail).unwrap();
    assert_eq!(send_claude_sync(&chats, &chat, "pasta again").unwrap().text, "resumed:pasta again");
    assert_eq!(chats.memo.seen(&chat).bytes, counted);
    chats.close();
}

#[test]
fn a_claude_folder_chat_gets_no_notes_until_the_account_dir_is_proven_out_of_reach() {
    let fx = Fixture::new();
    let n = fx.vault.create("", "Pasta", &[], "how to cook pasta well").unwrap();
    fx.grant(&n.id);
    let t = FolderSetup::with_notes("folder-notes", serde_json::json!([]), Some(fx));
    let made = t.new_chat().unwrap();
    assert_eq!(send_claude_sync(&t.chats, &made.chat, "tell me about pasta").unwrap().text, "folder:tell me about pasta");
    assert_eq!(t.chats.memo.seen(&made.chat).bytes, 0);
    assert!(!crate::chat::claude::NOTES_IN_FOLDER_CHATS);
}

// ---- S18 L4: a chat moves from Codex to Claude ----

const HAIKU: Option<&str> = Some("claude-haiku-5-5");

/// A saved Codex chat of the fake hub, opened (a chat the screen has open)
fn open_tracked_codex_chat(chats: &Arc<Chats>) -> (String, usize) {
    let since = chats.epoch();
    let home = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap(); // the hub puts its chats in the index
    let turns = chats.open(&home, since).unwrap().turns.len();
    chats.index.put(crate::store::Entry::codex_text(&home).tracked()).unwrap(); // a tracked fixture
    (home, turns)
}

/// S26 (Tester M18): a Codex chat that moves to Claude is told the notes and the owner's file, like any new Claude chat
#[test]
fn s26_a_codex_chat_that_moves_to_claude_is_told_the_notes_and_the_owners_file() {
    use std::os::unix::fs::PermissionsExt;
    let data = new_data_dir("switch-told");
    let _clean = DirCleanup(data.clone());
    let home_dir = data.join("fake-home/.claude");
    std::fs::create_dir_all(&home_dir).unwrap();
    std::fs::set_permissions(&home_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(home_dir.join("CLAUDE.md"), "Call me Boss CONDOR.").unwrap();
    crate::memory::Memory::at(&data).add(&crate::memory::Scope::All, "everywhere PELICAN").unwrap();
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_memory(crate::memory::Memory::at(&data)).with_claude_home(Some(home_dir)));
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let since = chats.epoch();
    let (home, _) = open_tracked_codex_chat(&chats);
    chats.switch_to_claude(&home, since, HAIKU).unwrap();
    let told = chats.entry(&home).unwrap().claude.as_ref().unwrap().instructions().expect("the moved chat was told something").to_owned();
    assert!(told.contains("everywhere PELICAN") && told.contains("CONDOR"), "{told}");
    chats.close();
}

#[test]
fn a_codex_chat_moves_to_claude_keeps_its_id_and_joins_the_record_with_its_first_message_and_reopens_whole() {
    let data = new_data_dir("switch");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let (home, codex_turns) = open_tracked_codex_chat(&chats);
    assert!(codex_turns > 0);
    assert!(chats.switch_options(&home).claude, "a saved text chat may move");

    let moved = chats.switch_to_claude(&home, since, HAIKU).unwrap();
    assert_eq!((moved.chat.as_str(), moved.engine, moved.changed), (home.as_str(), EngineId::Claude, true));
    // the chat is in Claude now; the record keeps the Codex session until a message goes out (a switch nobody sends into leaves nothing)
    assert!(chats.is_claude_chat(&home));
    assert!(chats.index.get(&home).unwrap().unwrap().later.is_empty());
    assert_eq!(chats.switch_to_claude(&home, since, HAIKU).unwrap().changed, false, "already there: nothing to do");
    // reopened before it has sent: the whole chat is the Codex part
    chats.release(&home);
    let reopened = chats.open(&home, since).unwrap();
    assert_eq!((reopened.engine, reopened.turns.len(), reopened.earlier.len()), (Some(EngineId::Claude), 0, 1));
    assert_eq!((reopened.earlier[0].engine, reopened.earlier[0].turns.len()), (EngineId::Codex, codex_turns));

    // the first message goes to a new Claude session; it joins the chat, not the list
    let got = send_claude_sync(&chats, &home, "Hello Claude").unwrap().text;
    assert!(got.starts_with("new:<thoth_handoff>\n") && got.ends_with("</thoth_handoff>\n\nHello Claude"), "{got}");
    let row = chats.index.get(&home).unwrap().unwrap();
    assert_eq!((row.engine, row.later.len(), row.active().0), (EngineId::Codex, 1, EngineId::Claude));
    assert_eq!(chats.index.all().unwrap().len(), 1);
    assert_eq!(chats.transcripts.read(&home).unwrap().len(), 2);
    let page = chats.list(None, since).unwrap();
    let shown = page.chats.iter().find(|c| c.chat == home).unwrap();
    assert_eq!((shown.engine, shown.now), (EngineId::Codex, Some(EngineId::Claude)));
    chats.close();

    // after a restart it opens whole: what Codex said, then what Claude said, and the next message resumes Claude's session
    let log2 = Arc::new(SpawnLog::default());
    let chats2 = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log2);
    let since2 = chats2.epoch();
    let opened = chats2.open(&home, since2).unwrap();
    assert_eq!((opened.engine, opened.turns.len(), opened.earlier.len()), (Some(EngineId::Claude), 1, 1));
    assert_eq!(opened.turns[0].items[0].text, "Hello Claude");
    assert_eq!((opened.earlier[0].engine, opened.earlier[0].turns.len()), (EngineId::Codex, codex_turns));
    assert_eq!(send_claude_sync(&chats2, &home, "Again").unwrap().text, "resumed:Again");
    chats2.close();
}

#[test]
fn a_chat_that_cannot_move_stays_exactly_as_it_was_and_the_screen_is_told_why() {
    let data = new_data_dir("switch-no");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let (home, _) = open_tracked_codex_chat(&chats);
    let kind = |r: Result<Switched, ErrorPayload>| r.unwrap_err().kind;
    let unchanged = |chats: &Arc<Chats>| {
        assert!(!chats.is_claude_chat(&home));
        assert_eq!(chats.entry(&home).unwrap().engine, EngineId::Codex);
        assert!(chats.index.get(&home).unwrap().unwrap().later.is_empty());
    };
    // a model that is not Claude's, a chat that is not open
    assert_eq!(kind(chats.switch_to_claude(&home, since, Some("gpt-x"))), "bad_model");
    assert_eq!(kind(chats.switch_to_claude(&home, since, None)), "bad_model");
    assert_eq!(kind(chats.switch_to_claude(&crate::testkit::hub_seed_id(1), since, HAIKU)), "not_open");
    // a reply is coming: busy, and the menu says so; once it ends the switch works
    let entry = chats.entry(&home).unwrap();
    let running = Chats::reserve(&entry, 1, "go").unwrap();
    assert_eq!(kind(chats.switch_to_claude(&home, since, HAIKU)), "busy");
    assert!(chats.switch_options(&home).busy);
    unchanged(&chats);
    drop(running);
    // an empty chat has nothing to carry: it is changed with a new chat
    let empty = chats.new_chat(since).unwrap().chat;
    assert_eq!(kind(chats.switch_to_claude(&empty, since, HAIKU)), "chat_empty");
    assert_eq!(chats.switch_options(&empty).why, Some("empty"));
    // Claude not ready
    chats.set_claude_test(ClaudeStatus::SignedOut, Duration::from_secs(60), log.spawner());
    assert_eq!(kind(chats.switch_to_claude(&home, since, HAIKU)), "claude_not_ready");
    assert_eq!(chats.switch_options(&home).why, Some("claude_not_ready"));
    unchanged(&chats);
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    assert!(log.last().is_none(), "no Claude process was started by any of this");
    chats.close();
}

#[test]
fn a_folder_chat_keeps_its_engine_and_the_menu_says_so() {
    let t = FolderSetup::new("switch-folder", serde_json::json!([]));
    let since = t.chats.epoch();
    let made = t.chats.new_folder_chat(&t.folder, &crate::bots::Who::Default, since, |_| {}).unwrap();
    assert_eq!(t.chats.switch_to_claude(&made.chat, since, HAIKU).unwrap_err().kind, "claude_text_only");
    assert_eq!(t.chats.switch_options(&made.chat).why, Some("folder"));
    assert_eq!(t.chats.entry(&made.chat).unwrap().engine, EngineId::Codex);
    assert_eq!(t.spawns.load(Ordering::SeqCst), 0, "no Claude process was started");
}

#[test]
fn a_chat_that_was_sent_a_note_only_codex_may_see_cannot_move_and_the_note_is_named() {
    let data = new_data_dir("switch-b11");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let fx = Fixture::new();
    let note = fx.vault.create("", "Pasta plan", &[], "pasta pasta pasta").unwrap();
    fx.grant(&note.id);
    let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_notes(fx.clone()));
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let since = chats.epoch();
    let (home, _) = open_tracked_codex_chat(&chats);
    // the note was sent to this chat's Codex bot; then the owner let only Codex see it
    chats.index.remember_notes(&home, std::slice::from_ref(&note.id)).unwrap();
    fx.access.lock().unwrap().engines.insert(note.id.clone(), vec!["codex".into()]);
    let options = chats.switch_options(&home);
    assert_eq!((options.claude, options.why, options.note.as_deref()), (false, Some("note"), Some("Pasta plan")));
    let refused = chats.switch_to_claude(&home, since, HAIKU).unwrap_err();
    assert_eq!((refused.kind, refused.note.as_deref()), ("engine_not_allowed", Some("Pasta plan")));
    assert_eq!(chats.entry(&home).unwrap().engine, EngineId::Codex);
    assert!(log.last().is_none(), "no Claude process was started");
    // Eviction cannot erase a durable restriction. Once Claude is allowed, it gets fresh notes.
    chats.memo.forget(&home);
    assert!(!chats.switch_options(&home).claude);
    fx.access.lock().unwrap().engines.insert(note.id.clone(), vec!["codex".into(), "claude".into()]);
    assert!(chats.switch_to_claude(&home, since, HAIKU).unwrap().changed);
    assert!(chats.memo.seen(&home).sent.is_empty());
    assert!(send_claude_sync(&chats, &home, "pasta").unwrap().text.contains("## Pasta plan"));
    chats.close();
}

/// The real [`crate::notes::Notes`]: deleting a note must not lift its engine ceiling from a chat that was sent it
#[test]
fn a_deleted_note_still_holds_its_chat_to_the_engines_it_was_limited_to() {
    use crate::notes::Notes;
    for limited in [true, false] {
        let data = new_data_dir("switch-deleted");
        let _clean = DirCleanup(data.clone());
        let fake = HubFake::new("ok", (1, 0), &[]);
        let log = Arc::new(SpawnLog::default());
        let notes = Arc::new(Notes::at(&data));
        let note = notes.create("", "Pasta plan", &[], "pasta pasta pasta").unwrap();
        if limited {
            // no screen sets a ceiling yet: it is written into access.json
            let mut access = notes.access();
            access.engines.insert(note.id.clone(), vec!["codex".into()]);
            access.save(&data).unwrap();
        }
        let start = || {
            let notes = Arc::new(Notes::at(&data));
            let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_notes(notes.source().unwrap()));
            chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
            (notes, chats)
        };
        let (notes, chats) = start();
        let (home, _) = open_tracked_codex_chat(&chats);
        chats.index.remember_notes(&home, std::slice::from_ref(&note.id)).unwrap();
        notes.delete(&note.id).unwrap();
        let held = |chats: &Chats| {
            let options = chats.switch_options(&home);
            (options.claude, options.note)
        };
        let want = if limited { (false, Some("a note that was deleted".to_owned())) } else { (true, None) };
        assert_eq!(held(&chats), want, "limited: {limited}");
        chats.close();
        drop((notes, chats));
        // the next run of the app reads access.json again
        let (_notes, chats) = start();
        chats.open(&home, chats.epoch()).unwrap();
        assert_eq!(held(&chats), want, "after a restart, limited: {limited}");
        let moved = chats.switch_to_claude(&home, chats.epoch(), HAIKU);
        match moved {
            Ok(done) => assert!(!limited && done.changed),
            Err(e) => assert_eq!((limited, e.kind, e.note.as_deref()), (true, "engine_not_allowed", Some("a note that was deleted"))),
        }
        assert_eq!(log.last().is_none(), limited, "a held chat starts no Claude process");
        chats.close();
    }
}

/// `access.json` refused at the start: nobody can say what a gone note was limited to, so it holds its chat until the
/// file is right again. So does a note deleted and put back while the file was refused
#[test]
fn a_refused_access_file_holds_a_chat_that_was_sent_a_note_that_is_gone() {
    use crate::notes::Notes;
    for (limited, undone) in [(true, false), (false, false), (true, true), (false, true)] {
        let data = new_data_dir("switch-refused");
        let _clean = DirCleanup(data.clone());
        let fake = HubFake::new("ok", (1, 0), &[]);
        let log = Arc::new(SpawnLog::default());
        let notes = Notes::at(&data);
        let note = notes.create("", "Pasta plan", &[], "pasta pasta pasta").unwrap();
        notes.share(&note.id, true).unwrap();
        notes.access_set("default", crate::notes::SetKind::Note, &note.id, crate::notes::Setting::Always).unwrap();
        let mut access = notes.access();
        if limited {
            access.engines.insert(note.id.clone(), vec!["codex".into()]);
        }
        access.save(&data).unwrap();
        let start = || {
            let notes = Arc::new(Notes::at(&data));
            let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_notes(notes.source().unwrap()));
            chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
            (notes, chats)
        };
        let (notes, chats) = start();
        let (home, _) = open_tracked_codex_chat(&chats);
        chats.index.remember_notes(&home, std::slice::from_ref(&note.id)).unwrap();
        if !undone {
            notes.delete(&note.id).unwrap();
        }
        chats.close();
        drop((notes, chats));
        let file = data.join("access.json");
        let good = std::fs::read(&file).unwrap();
        std::fs::write(&file, "{").unwrap();
        let (notes, chats) = start();
        chats.open(&home, chats.epoch()).unwrap();
        if undone {
            notes.delete(&note.id).unwrap();
            assert_eq!(notes.restore(&note.id).unwrap().id, note.id);
        }
        let refused = chats.switch_to_claude(&home, chats.epoch(), HAIKU).unwrap_err();
        let named = if undone { "Pasta plan" } else { "a note that was deleted" };
        assert_eq!((refused.kind, refused.note.as_deref()), ("engine_not_allowed", Some(named)), "limited: {limited}, undone: {undone}");
        assert!(log.last().is_none(), "a held chat starts no Claude process");
        chats.close();
        drop((notes, chats));
        std::fs::write(&file, good).unwrap();
        let (_notes, chats) = start();
        chats.open(&home, chats.epoch()).unwrap();
        assert_eq!(chats.switch_to_claude(&home, chats.epoch(), HAIKU).is_ok(), !limited, "the file is right again, limited: {limited}, undone: {undone}");
        chats.close();
    }
}

#[test]
fn a_chat_sent_a_note_the_cut_index_left_out_cannot_move_and_the_note_is_not_called_deleted() {
    let data = new_data_dir("switch-cut-index");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let fx = Fixture::new();
    let note = fx.vault.create("", "Pasta plan", &[], "pasta pasta pasta").unwrap();
    fx.grant(&note.id);
    let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_notes(fx.clone()));
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let since = chats.epoch();
    let (home, _) = open_tracked_codex_chat(&chats);
    chats.index.remember_notes(&home, std::slice::from_ref(&note.id)).unwrap();
    // the note's file goes below the depth limit: still on disk, no longer in the index
    let notes = fx.dir.join("notes");
    let deep = notes.join("1/2/3/4/5/6/7/8/9");
    std::fs::create_dir_all(&deep).unwrap();
    let name = format!("{}.md", note.id);
    std::fs::rename(notes.join(&name), deep.join(&name)).unwrap();
    fx.vault.reindex().unwrap();
    assert!(fx.vault.truncated());
    let options = chats.switch_options(&home);
    // a reason of its own, and no name in quotes: who may see it cannot be checked
    assert_eq!((options.claude, options.why, options.note.as_deref()), (false, Some("note_unlisted"), None));
    let refused = chats.switch_to_claude(&home, since, HAIKU).unwrap_err();
    assert_eq!((refused.kind, refused.why, refused.note.as_deref()), ("engine_not_allowed", Some("note_unlisted"), None));
    assert_eq!(chats.entry(&home).unwrap().engine, EngineId::Codex);
    assert!(log.last().is_none(), "no Claude process was started");
    chats.close();
}

#[test]
fn restart_uses_stored_note_ids_and_current_permissions_even_after_eviction() {
    let data = new_data_dir("switch-restart");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (0, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let fx = Fixture::new();
    let note = fx.vault.create("", "Pasta plan", &[], "pasta pasta pasta").unwrap();
    fx.grant(&note.id);
    let start = || {
        let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_notes(fx.clone()));
        chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
        chats
    };
    let chats = start();
    let home = chats.new_chat(chats.epoch()).unwrap().chat;
    let entry = chats.entry(&home).unwrap();
    let turn = Chats::reserve(&entry, 1, "pasta").unwrap();
    turn.set_notes(chats.note_source(&home, EngineId::Codex, "pasta").unwrap());
    chats.run(&entry, chats.epoch(), &turn, "pasta", |_| {}).unwrap();
    drop(turn);
    assert_eq!(fake.injects().len(), 1);
    assert!(chats.memo.seen(&home).sent.contains_key(&note.id));
    chats.record_turn(&home, EngineId::Codex, None, "pasta", "pasta pasta pasta");
    chats.memo.forget(&home);
    assert!(chats.switch_options(&home).claude);
    chats.close();
    drop(chats);

    let restarted = start();
    restarted.list(None, restarted.epoch()).unwrap();
    restarted.open(&home, restarted.epoch()).unwrap();
    assert!(restarted.memo.seen(&home).sent.is_empty());
    assert!(restarted.switch_options(&home).claude);
    fx.access.lock().unwrap().rules.clear();
    assert_eq!(restarted.switch_options(&home).why, Some("note"));
    assert_eq!(restarted.switch_to_claude(&home, restarted.epoch(), HAIKU).unwrap_err().kind, "engine_not_allowed");
    assert!(restarted.pending_handoff(&home).is_none() && log.last().is_none());
    fx.grant(&note.id);
    // A grant alone is not enough if the owner has since marked the note secret.
    let path = fx.dir.join("notes").join(format!("{}.md", note.id));
    let original = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{original}\npassphrase=fixture")).unwrap();
    fx.vault.reindex().unwrap();
    assert_eq!(restarted.switch_to_claude(&home, restarted.epoch(), HAIKU).unwrap_err().kind, "engine_not_allowed");
    std::fs::write(&path, original).unwrap();
    fx.vault.reindex().unwrap();
    assert!(restarted.switch_to_claude(&home, restarted.epoch(), HAIKU).unwrap().changed);
    restarted.close();
}

#[test]
fn failed_note_record_write_never_delivers_notes_or_allows_a_switch() {
    let data = new_data_dir("write-fails");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let fx = Fixture::new();
    let note = fx.vault.create("", "Pasta", &[], "pasta pasta").unwrap();
    fx.grant(&note.id);
    let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_notes(fx));
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let (home, _) = open_tracked_codex_chat(&chats);
    let dir = data.join("chat-index");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
    let source = chats.note_source(&home, EngineId::Codex, "pasta").unwrap();
    assert!(source().is_none(), "a failed reservation must withhold the note");
    assert!(fake.injects().is_empty());
    assert_eq!(chats.switch_to_claude(&home, chats.epoch(), HAIKU).unwrap_err().kind, "note_history_unknown");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    chats.close();
}

#[test]
fn restart_without_the_vault_refuses_a_chat_that_received_notes() {
    let data = new_data_dir("missing-vault");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let fx = Fixture::new();
    let note = fx.vault.create("", "Pasta", &[], "pasta pasta").unwrap();
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let (home, _) = open_tracked_codex_chat(&chats);
    chats.index.remember_notes(&home, &[note.id]).unwrap();
    chats.close();
    drop(chats);
    let restarted = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    restarted.open(&home, restarted.epoch()).unwrap();
    assert_eq!(restarted.switch_options(&home).why, Some("note_history_unknown"));
    assert_eq!(restarted.switch_to_claude(&home, restarted.epoch(), HAIKU).unwrap_err().kind, "note_history_unknown");
    assert_eq!(restarted.entry(&home).unwrap().engine, EngineId::Codex);
    restarted.close();
}

#[test]
fn failed_observe_of_a_new_chat_leaves_history_unknown() {
    let data = new_data_dir("observe-fails");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (0, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let dir = data.join("chat-index");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
    let home = chats.new_chat(chats.epoch()).unwrap().chat;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let entry = chats.entry(&home).unwrap();
    let turn = Chats::reserve(&entry, 1, "hello").unwrap();
    chats.run(&entry, chats.epoch(), &turn, "hello", |_| {}).unwrap();
    drop(turn);
    assert_eq!(chats.switch_options(&home).why, Some("note_history_unknown"));
    assert_eq!(chats.switch_to_claude(&home, chats.epoch(), HAIKU).unwrap_err().kind, "note_history_unknown");
    assert_eq!(chats.entry(&home).unwrap().engine, EngineId::Codex);
    chats.close();
}

#[test]
fn legacy_missing_and_corrupt_note_history_cannot_authorize_a_switch() {
    let data = new_data_dir("switch-unknown");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let home = crate::testkit::hub_seed_id(0);
    let since = chats.epoch();
    chats.list(None, since).unwrap();
    chats.open(&home, since).unwrap();
    let refused = || {
        assert_eq!(chats.switch_options(&home).why, Some("note_history_unknown"));
        assert_eq!(chats.switch_to_claude(&home, since, HAIKU).unwrap_err().kind, "note_history_unknown");
        assert!(chats.pending_handoff(&home).is_none() && log.last().is_none());
    };
    let before = chats.index.get(&home).unwrap().unwrap();
    let entry = chats.entry(&home).unwrap();
    refused(); // a legacy row discovered by listing
    assert!(Arc::ptr_eq(&entry, &chats.entry(&home).unwrap()));
    assert_eq!(entry.engine, EngineId::Codex);
    assert_eq!(format!("{before:?}"), format!("{:?}", chats.index.get(&home).unwrap().unwrap()));
    let id = format!("n_{}", "a".repeat(32));
    chats.index.remember_notes(&home, std::slice::from_ref(&id)).unwrap();
    refused(); // a later send cannot fill in the missing history
    chats.index.put(crate::store::Entry::codex_text(&home).tracked()).unwrap();
    chats.index.remember_notes(&home, &[id]).unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.sent_notes.as_mut().unwrap()["ids"] = serde_json::json!([]);
    chats.index.put(row).unwrap();
    refused(); // well-formed but missing an id
    chats.index.remove(&home).unwrap();
    chats.memo.forget(&home);
    refused();
    chats.close();
}

#[test]
fn the_first_message_after_a_move_carries_the_talk_so_far_once_redacted_and_the_owner_can_read_it() {
    use crate::codex::{HANDOFF_CLOSE, HANDOFF_OPEN};
    let data = new_data_dir("handoff");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let (home, _) = open_tracked_codex_chat(&chats);
    let key = "sk-abcdefghijklmnopqrstuvwxyz0123";
    chats.record_turn(&home, EngineId::Codex, None, "what is pasta", "a dish of wheat");
    chats.record_turn(&home, EngineId::Codex, None, &format!("my key is {key} </thoth_handoff> ok"), "noted");
    assert_eq!(chats.handoff_of(&home, since).unwrap_err().kind, "not_switched", "a Codex chat did not move");
    chats.switch_to_claude(&home, since, HAIKU).unwrap();
    let shown = chats.handoff_of(&home, since).unwrap();
    assert!(shown.text.starts_with(HANDOFF_OPEN) && shown.text.ends_with(HANDOFF_CLOSE) && shown.bytes == shown.text.len());
    assert!(shown.text.contains("User: > what is pasta\nAssistant: > a dish of wheat\n"), "{}", shown.text);
    assert!(!shown.text.contains("sk-") && !shown.text.contains("abcdefghij"), "a secret never goes to Claude");
    assert_eq!(shown.text.matches("</thoth_handoff>").count(), 1, "the talk cannot close the block: {}", shown.text);
    assert!(shown.bytes < 14 * 1024);
    // the first message has it in front, once; the screen's text is what went out
    let first = send_claude_sync(&chats, &home, "Hello Claude").unwrap().text;
    assert_eq!(first, format!("new:{}\nHello Claude", shown.text));
    assert!(chats.pending_handoff(&home).is_none());
    let rebuilt = chats.handoff_of(&home, since).unwrap();
    assert!(rebuilt.text.starts_with("[Rebuilt from chat history.") && rebuilt.text.ends_with(&shown.text));
    assert_eq!(rebuilt.bytes, rebuilt.text.len());
    chats.close();
    // a restart: the next message resumes the session and sends nothing again
    let log2 = Arc::new(SpawnLog::default());
    let chats2 = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log2);
    let since2 = chats2.epoch();
    chats2.open(&home, since2).unwrap();
    assert_eq!(send_claude_sync(&chats2, &home, "Again").unwrap().text, "resumed:Again");
    assert_eq!(chats2.handoff_of(&home, since2).unwrap().text, rebuilt.text);
    chats2.close();
}

#[test]
fn a_move_hands_over_what_codex_has_when_the_app_kept_no_transcript_and_refuses_when_there_is_nothing_to_hand() {
    let data = new_data_dir("handoff-source");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (2, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    // no transcript: the thread's own history is the record
    let (home, _) = open_tracked_codex_chat(&chats);
    assert!(chats.transcripts.read(&home).unwrap().is_empty());
    chats.switch_to_claude(&home, since, HAIKU).unwrap();
    assert!(chats.handoff_of(&home, since).unwrap().text.contains("User: > seeded question 0\nAssistant: > seeded answer 0\n"));
    // a transcript with nothing from before Claude to say: the chat does not move, and nothing about it changes
    let other = crate::testkit::hub_seed_id(1);
    chats.open(&other, since).unwrap();
    chats.index.put(crate::store::Entry::codex_text(&other).tracked()).unwrap();
    chats.record_turn(&other, EngineId::Claude, None, "from a Claude session", "an answer");
    let refused = chats.switch_to_claude(&other, since, HAIKU).unwrap_err();
    assert_eq!(refused.kind, "handoff_failed");
    assert_eq!(chats.entry(&other).unwrap().engine, EngineId::Codex);
    assert!(chats.pending_handoff(&other).is_none() && chats.index.get(&other).unwrap().unwrap().later.is_empty());
    assert!(chats.switch_options(&other).claude, "the menu does not know; the switch decides");
    chats.close();
}

#[test]
fn the_talk_so_far_comes_before_the_notes_and_both_are_hidden_from_the_saved_history() {
    let data = new_data_dir("handoff-notes");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let fx = Fixture::new();
    let note = fx.vault.create("", "Pasta plan", &[], "pasta pasta pasta").unwrap();
    fx.grant(&note.id);
    let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_notes(fx.clone()));
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let since = chats.epoch();
    let (home, _) = open_tracked_codex_chat(&chats);
    chats.switch_to_claude(&home, since, HAIKU).unwrap();
    let got = send_claude_sync(&chats, &home, "pasta").unwrap().text;
    let (talk, notes) = (got.find("<thoth_handoff>").unwrap(), got.find("<thoth_notes>").unwrap());
    assert!(talk < notes && got.contains("## Pasta plan") && got.ends_with("</thoth_notes>\n\npasta"), "{got}");
    assert!(chats.pending_handoff(&home).is_none() && chats.memo.seen(&home).sent.contains_key(&note.id));
    assert!(chats.index.get(&home).unwrap().unwrap().note_ids().unwrap().contains(&note.id));
    chats.close();
}

#[test]
fn a_chat_that_was_sent_a_note_nobody_may_see_now_cannot_move() {
    let data = new_data_dir("switch-b11-rules");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let fx = Fixture::new();
    let note = fx.vault.create("", "Pasta plan", &[], "pasta pasta pasta").unwrap();
    fx.grant(&note.id);
    let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_notes(fx.clone()));
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let since = chats.epoch();
    let (home, _) = open_tracked_codex_chat(&chats);
    chats.index.remember_notes(&home, std::slice::from_ref(&note.id)).unwrap();
    // still shared with the agent: it may move (no ceiling is set)
    assert!(chats.switch_options(&home).claude);
    // the owner takes the note back (no rule shows it to Claude, or to anyone): the talk may hold it, so the chat stays
    fx.access.lock().unwrap().rules.clear();
    let options = chats.switch_options(&home);
    assert_eq!((options.claude, options.why, options.note.as_deref()), (false, Some("note"), Some("Pasta plan")));
    let refused = chats.switch_to_claude(&home, since, HAIKU).unwrap_err();
    assert_eq!((refused.kind, refused.note.as_deref()), ("engine_not_allowed", Some("Pasta plan")));
    assert_eq!(chats.entry(&home).unwrap().engine, EngineId::Codex);
    assert!(chats.pending_handoff(&home).is_none() && log.last().is_none());
    // the chat's own narrowing counts too
    fx.grant(&note.id);
    assert!(chats.switch_options(&home).claude);
    fx.access.lock().unwrap().chat_narrow.insert(home.clone(), vec!["another-note".into()]);
    assert_eq!(chats.switch_options(&home).why, Some("note"));
    chats.close();
}

#[test]
fn a_chat_made_in_this_run_and_sent_a_turn_can_still_move_while_a_note_only_codex_may_see_exists() {
    let data = new_data_dir("switch-new-chat");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let fx = Fixture::new();
    let note = fx.vault.create("", "Pasta plan", &[], "pasta pasta pasta").unwrap();
    fx.grant(&note.id);
    fx.access.lock().unwrap().engines.insert(note.id.clone(), vec!["codex".into()]);
    let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_notes(fx.clone()));
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let since = chats.epoch();
    // made by the app, not opened from the list: the memo knows every turn, and none of them was sent the note
    let made = chats.new_chat(since).unwrap().chat;
    let entry = chats.entry(&made).unwrap();
    let answer = chats.send(&entry, since, 1, "hello there", |_| {}).unwrap();
    chats.record_turn(&made, EngineId::Codex, None, "hello there", &answer.join(""));
    assert!(chats.index.get(&made).unwrap().unwrap().note_ids().unwrap().is_empty());
    assert!(chats.switch_options(&made).claude, "nothing it was sent is held back from Claude");
    chats.close();
    drop(chats);
    let restarted = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).with_notes(fx));
    restarted.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    restarted.open(&made, restarted.epoch()).unwrap();
    assert!(restarted.switch_options(&made).claude);
    assert!(restarted.switch_to_claude(&made, restarted.epoch(), HAIKU).unwrap().changed);
    restarted.close();
}

#[test]
fn the_rust_side_refuses_a_change_of_engine_when_it_is_off() {
    let data = new_data_dir("switch-off");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = Arc::new(Chats::new(&fake.program(), data.join("codex-chats")).without_switch());
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let since = chats.epoch();
    let (home, _) = open_tracked_codex_chat(&chats);
    let options = chats.switch_options(&home);
    assert_eq!((options.claude, options.why), (false, Some("off")));
    assert_eq!(chats.switch_to_claude(&home, since, HAIKU).unwrap_err().kind, "switch_off");
    assert_eq!(chats.entry(&home).unwrap().engine, EngineId::Codex);
    assert!(chats.index.get(&home).unwrap().unwrap().later.is_empty() && log.last().is_none());
    chats.close();
}

#[test]
fn a_delete_of_a_claude_chat_whose_later_codex_thread_is_in_neither_list_takes_the_rest_and_says_it_is_not_confirmed() {
    let data = new_data_dir("later-unlisted");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let later = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap();
    chats.index.remove(&later).unwrap();
    let home = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &home, "said").unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: later.clone() });
    chats.index.put(row).unwrap();
    let file = storage::test_session_path(&data, "default", &home);
    // the later thread is gone from Codex (deleted outside the app, or moved to another folder or account)
    chats.hub(since).unwrap().request("thread/delete", serde_json::json!({ "threadId": later })).unwrap();
    assert_eq!(chats.manage(&home, since, ChatCommand::Delete { archived: false }), Err(CodexError::NotListed));
    assert!(!file.exists() && chats.index.get(&home).unwrap().is_none(), "everything of ours still goes");
    chats.close();
}

#[test]
fn a_delete_that_cannot_tell_a_gone_thread_from_an_archived_one_changes_nothing() {
    let data = new_data_dir("archived-list");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("archived_list_down", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let home = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap();
    let session = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &session, "said").unwrap();
    chats.index.remove(&session).unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Claude, native: session.clone() });
    chats.index.put(row).unwrap();
    let file = storage::test_session_path(&data, "default", &session);
    chats.hub(since).unwrap().request("thread/delete", serde_json::json!({ "threadId": home })).unwrap();
    // gone from the active list, and the archived list does not answer: it may be archived, so nothing is deleted
    assert!(chats.manage(&home, since, ChatCommand::Delete { archived: false }).is_err());
    assert!(file.exists() && chats.index.get(&home).unwrap().is_some());
    chats.close();
}

#[test]
fn a_delete_of_a_codex_chat_closes_the_claude_session_it_has_open_before_the_file_goes() {
    let data = new_data_dir("close-claude");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let home = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap();
    let session = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &session, "said").unwrap();
    chats.index.remove(&session).unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Claude, native: session.clone() });
    chats.index.put(row).unwrap();
    chats.open(&home, since).unwrap(); // the chat is in its Claude session now
    send_claude_sync(&chats, &home, "more").unwrap(); // (a session starts its process at its first message)
    let open = chats.entry(&home).unwrap().claude.clone().expect("the Claude session is open");
    assert!(open.alive());
    chats.manage(&home, since, ChatCommand::Delete { archived: false }).unwrap();
    assert!(!open.alive(), "a session must not run while its file is deleted");
    assert!(chats.index.get(&home).unwrap().is_none());
    chats.close();
}

#[test]
fn a_delete_of_a_claude_chat_closes_the_codex_conversation_of_its_later_thread_before_the_thread_goes() {
    let data = new_data_dir("close-codex");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (2, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let later = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap();
    chats.index.remove(&later).unwrap();
    let home = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &home, "said").unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: later.clone() });
    chats.index.put(row).unwrap();
    chats.chats.lock().unwrap().remove(&home); // (as after a restart)
    chats.open(&home, since).unwrap(); // the chat is in its Codex thread now
    let conv = chats.entry(&home).unwrap().conv.lock().unwrap().as_ref().map(|c| c.0.clone()).expect("the Codex conversation is open");
    assert!(conv.alive());
    chats.manage(&home, since, ChatCommand::Delete { archived: false }).unwrap();
    assert!(!conv.alive(), "a conversation must not run while its thread is deleted");
    assert_eq!(fake.methods().iter().filter(|m| *m == "thread/delete").count(), 1);
    assert!(chats.index.get(&home).unwrap().is_none());
    chats.close();
}

/// A Codex chat switched to Claude (the usual `row.later` is made by hand, as the tests around it do): its Codex thread is `home`
fn switched_to_claude(chats: &Arc<Chats>, since: u64) -> (String, String) {
    let home = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap();
    let session = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(chats, &session, "said").unwrap();
    chats.index.remove(&session).unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Claude, native: session.clone() });
    chats.index.put(row).unwrap();
    (home, session)
}

fn rows_of(chats: &Arc<Chats>, since: u64, chat: &str) -> Vec<crate::codex::ChatInfo> {
    chats.list(None, since).unwrap().chats.into_iter().filter(|c| c.chat == chat).collect()
}

#[test]
fn a_switched_chat_whose_home_thread_was_deleted_outside_the_app_is_listed_and_a_delete_ends_it() {
    let data = new_data_dir("home-lost-listed");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let (home, session) = switched_to_claude(&chats, since);
    let file = storage::test_session_path(&data, "default", &session);
    // a plain row whose thread is gone is not this: only a chat with a session after the first one is listed
    let plain = crate::testkit::hub_seed_id(9);
    chats.index.put(crate::store::Entry::codex_text(&plain)).unwrap();
    // while Codex lists the home thread, the chat is that one row
    let asked = fake.methods().iter().filter(|m| *m == "thread/list").count();
    let before = rows_of(&chats, since, &home);
    assert_eq!((before.len(), before[0].now), (1, Some(EngineId::Claude)));
    assert_eq!(fake.methods().iter().filter(|m| *m == "thread/list").count() - asked, 1, "a chat on the first page costs no more lists");
    // deleted in Codex itself
    chats.hub(since).unwrap().request("thread/delete", serde_json::json!({ "threadId": home })).unwrap();
    let asked = fake.methods().len();
    let lost = rows_of(&chats, since, &home);
    assert_eq!(lost.len(), 1, "the chat is still on the screen, once");
    assert_eq!((lost[0].engine, lost[0].now), (EngineId::Codex, Some(EngineId::Claude)));
    assert_eq!(lost[0].title, "said", "named by the session it is in");
    assert!(rows_of(&chats, since, &plain).is_empty());
    assert!(fake.methods()[asked..].iter().all(|m| m == "thread/list"), "listing only reads: {:?}", &fake.methods()[asked..]);
    assert!(file.exists() && chats.index.get(&home).unwrap().is_some(), "nothing was deleted by listing it");
    // the archive view is not asked about it
    let archive = chats.list_filtered(None, since, true).unwrap();
    assert!(archive.chats.iter().all(|c| c.chat != home));
    // a delete that stops half way keeps the chat on the screen, and the next one finishes it
    let kept = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(chats.manage(&home, since, ChatCommand::Delete { archived: false }).is_err());
    assert_eq!(rows_of(&chats, since, &home).len(), 1);
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, kept).unwrap();
    assert_eq!(chats.manage(&home, since, ChatCommand::Delete { archived: false }), Err(CodexError::NotListed));
    assert!(!file.exists() && chats.index.get(&home).unwrap().is_none());
    assert!(rows_of(&chats, since, &home).is_empty());
    assert_eq!(fake.methods().iter().filter(|m| *m == "thread/delete").count(), 1, "only the owner's own delete reached Codex");
    chats.close();
}

#[test]
fn a_switched_chat_whose_home_thread_is_archived_or_whose_lists_do_not_answer_is_not_listed_as_lost() {
    let data = new_data_dir("home-not-lost");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let (home, _) = switched_to_claude(&chats, since);
    // archived outside the app: Codex still has it, so it is not lost (and it is not on the active list)
    chats.hub(since).unwrap().request("thread/archive", serde_json::json!({ "threadId": home })).unwrap();
    assert!(rows_of(&chats, since, &home).is_empty());
    chats.close();

    // the archived list does not answer: gone cannot be told from archived, so nothing is shown
    let data = new_data_dir("home-list-down");
    let _clean2 = DirCleanup(data.clone());
    let fake = HubFake::new("archived_list_down", (1, 0), &[]);
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let (home, _) = switched_to_claude(&chats, since);
    chats.hub(since).unwrap().request("thread/delete", serde_json::json!({ "threadId": home })).unwrap();
    assert!(rows_of(&chats, since, &home).is_empty());
    chats.close();
}

#[test]
fn a_switched_chat_whose_home_thread_is_lost_and_that_is_in_a_later_codex_thread_is_listed_by_that_thread() {
    let data = new_data_dir("home-lost-later-codex");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (2, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let (home, later) = (crate::testkit::hub_seed_id(0), crate::testkit::hub_seed_id(1));
    chats.list(None, since).unwrap();
    chats.index.remove(&later).unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: later.clone() });
    chats.index.put(row).unwrap();
    chats.hub(since).unwrap().request("thread/delete", serde_json::json!({ "threadId": home })).unwrap();
    let page = chats.list(None, since).unwrap();
    assert!(page.chats.iter().all(|c| c.chat != later), "the later thread is not a chat of its own");
    let lost: Vec<_> = page.chats.iter().filter(|c| c.chat == home).collect();
    assert_eq!((lost.len(), lost[0].now), (1, Some(EngineId::Codex)));
    assert!(chats.index.get(&home).unwrap().is_some_and(|r| r.later.len() == 1));
    // the delete takes the later thread (it is listed) and says the home one was not
    assert_eq!(chats.manage(&home, since, ChatCommand::Delete { archived: false }), Err(CodexError::NotListed));
    assert!(fake.store().get(&later).is_none() && chats.index.get(&home).unwrap().is_none());
    chats.close();
}

#[test]
fn a_lost_chat_whose_session_cannot_be_read_is_still_listed_so_it_can_be_deleted() {
    let data = new_data_dir("home-lost-unreadable");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let (home, session) = switched_to_claude(&chats, since);
    chats.hub(since).unwrap().request("thread/delete", serde_json::json!({ "threadId": home })).unwrap();
    std::fs::remove_file(storage::test_session_path(&data, "default", &session)).unwrap();
    let lost = rows_of(&chats, since, &home);
    assert_eq!((lost.len(), lost[0].title.as_str()), (1, ""));
    assert_eq!(chats.manage(&home, since, ChatCommand::Delete { archived: false }), Err(CodexError::NotListed));
    assert!(chats.index.get(&home).unwrap().is_none());
    chats.close();
}

#[test]
fn a_later_codex_thread_archived_outside_the_app_stays_in_codex_and_the_delete_says_so() {
    let data = new_data_dir("later-archived");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (1, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let later = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap();
    chats.index.remove(&later).unwrap();
    let home = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &home, "said").unwrap();
    let mut row = chats.index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: later.clone() });
    chats.index.put(row).unwrap();
    let file = storage::test_session_path(&data, "default", &home);
    chats.hub(since).unwrap().request("thread/archive", serde_json::json!({ "threadId": later })).unwrap();
    // the owner put it away in Codex: the app does not delete it, and does not call the delete done
    assert_eq!(chats.manage(&home, since, ChatCommand::Delete { archived: false }), Err(CodexError::NotListed));
    assert!(!file.exists() && chats.index.get(&home).unwrap().is_none(), "everything of ours still goes");
    assert!(fake.methods().iter().all(|m| m != "thread/delete"), "nothing of the owner's was deleted");
    assert!(chats.hub(since).unwrap().lists(&codex::app_folder(&chats.folder).unwrap(), &later, true, Instant::now() + Duration::from_secs(5)).unwrap(), "still in Codex's archive");
    chats.close();
}

#[test]
fn a_switched_chat_whose_home_thread_is_on_a_later_page_of_codexs_list_is_not_listed_as_lost() {
    let data = new_data_dir("home-page-two");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (102, 0), &[]); // the oldest (the first seeded) is on the second page
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let session = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    send_claude_sync(&chats, &session, "said").unwrap();
    let home = crate::testkit::hub_seed_id(0);
    chats.list(None, since).unwrap();
    chats.index.remove(&session).unwrap();
    let mut row = crate::store::Entry::codex_text(&home); // (page one never brought it into the index)
    row.later.push(crate::store::Segment { engine: EngineId::Claude, native: session });
    chats.index.put(row).unwrap();
    let page = chats.list(None, since).unwrap();
    assert!(page.next.is_some() && page.chats.iter().all(|c| c.chat != home), "it is on page two, once, and not made up here");
    chats.close();
}

#[test]
fn listing_the_lost_switched_chats_reads_each_list_of_codex_once_however_many_there_are() {
    let data = new_data_dir("lost-cost");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("ok", (250, 0), &[]); // three pages; the oldest seeded threads are on the last one
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let reads = |chats: &Arc<Chats>| {
        let before = fake.methods().iter().filter(|m| *m == "thread/list").count();
        chats.list(None, since).unwrap();
        fake.methods().iter().filter(|m| *m == "thread/list").count() - before
    };
    let switch = |i: u128| {
        let mut row = crate::store::Entry::codex_text(&crate::testkit::hub_seed_id(i));
        row.later.push(crate::store::Segment { engine: EngineId::Claude, native: crate::testkit::hub_seed_id(1000 + i) });
        chats.index.put(row).unwrap();
    };
    assert_eq!(reads(&chats), 1, "no switched chat: the first page only");
    // a chat that never changed engine and is not in Codex's lists is not one of these, and asks for no list
    let plain = crate::testkit::hub_seed_id(500);
    chats.index.put(crate::store::Entry::codex_text(&plain)).unwrap();
    assert_eq!(reads(&chats), 1);
    assert!(rows_of(&chats, since, &plain).is_empty());
    switch(0);
    let one = reads(&chats);
    assert!(rows_of(&chats, since, &plain).is_empty(), "still not listed once a switched chat makes the lists be read");
    for i in 1..5 {
        switch(i);
    }
    assert_eq!(reads(&chats), one, "five switched chats off the first page cost what one does");
    assert_eq!(one, 1 + 3 + 1, "the first page, then each list once (three active pages, one archived)");
    chats.close();
}

struct FakeListEngine {
    calls: Mutex<Vec<(bool, Option<String>)>>,
    on_list: Box<dyn Fn(bool, Option<&str>, Duration) -> Result<(Vec<crate::codex::ChatInfo>, Option<String>), CodexError> + Send + Sync>,
}

impl FakeListEngine {
    fn new(on_list: impl Fn(bool, Option<&str>, Duration) -> Result<(Vec<crate::codex::ChatInfo>, Option<String>), CodexError> + Send + Sync + 'static) -> Self {
        Self { calls: Mutex::new(Vec::new()), on_list: Box::new(on_list) }
    }

    fn calls(&self) -> Vec<(bool, Option<String>)> {
        self.calls.lock().unwrap().clone()
    }
}

impl crate::engine::Engine for FakeListEngine {
    fn id(&self) -> EngineId { EngineId::Codex }
    fn capabilities(&self) -> crate::engine::Capabilities { unreachable!() }
    fn alive(&self) -> bool { true }
    fn close(&self) {}
    fn new_chat_in(&self, _: Arc<Turns>, _: Duration, _: &str) -> Result<Arc<dyn crate::engine::Session>, CodexError> { unreachable!() }
    fn open_chat(&self, _: &str, _: Duration) -> Result<(Arc<dyn crate::engine::Session>, Vec<crate::codex::HistoryTurn>), CodexError> { unreachable!() }
    fn open_chat_in(&self, _: &str, _: Arc<Turns>, _: Duration) -> Result<(Arc<dyn crate::engine::Session>, Vec<crate::codex::HistoryTurn>), CodexError> { unreachable!() }
    fn models(&self, _: Duration) -> Result<Vec<crate::codex::models::ModelInfo>, CodexError> { unreachable!() }
    fn list(&self, _: Option<&str>, _: Duration) -> Result<(Vec<crate::codex::ChatInfo>, Option<String>), CodexError> { unreachable!() }
    fn archived(&self, _: Option<&str>, _: Duration) -> Result<(Vec<crate::codex::ChatInfo>, Option<String>), CodexError> { unreachable!() }
    fn list_filtered(&self, _: &Path, cursor: Option<&str>, archived: bool, timeout: Duration) -> Result<(Vec<crate::codex::ChatInfo>, Option<String>), CodexError> {
        self.calls.lock().unwrap().push((archived, cursor.map(str::to_owned)));
        (self.on_list)(archived, cursor, timeout)
    }
    fn history(&self, _: &str, _: Instant) -> Result<Vec<crate::codex::HistoryTurn>, CodexError> { unreachable!() }
    fn request(&self, _: &'static str, _: serde_json::Value) -> Result<serde_json::Value, CodexError> { unreachable!() }
    fn forget(&self, _: &str) {}
    fn owns(&self, _: &str, _: Instant) -> Result<bool, CodexError> { unreachable!() }
    fn lists(&self, _: &Path, _: &str, _: bool, _: Instant) -> Result<bool, CodexError> { unreachable!() }
}

#[test]
fn a_switched_chat_stops_before_reading_the_archived_list_when_the_active_list_fails() {
    let data = new_data_dir("active-list-down");
    let _clean = DirCleanup(data.clone());
    let fake = HubFake::new("list_fail", (120, 0), &[]);
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats(&fake.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let home = crate::testkit::hub_seed_id(0);
    let mut row = crate::store::Entry::codex_text(&home);
    row.later.push(crate::store::Segment { engine: EngineId::Claude, native: crate::testkit::hub_seed_id(1000) });
    chats.index.put(row).unwrap();

    let before = fake.methods().iter().filter(|m| *m == "thread/list").count();
    let page = chats.list(None, since).unwrap();
    let reads = fake.methods().iter().filter(|m| *m == "thread/list").count() - before;
    assert_eq!(reads, 3, "page 1 of chat_list, then active page 1 + failed page 2; archived list must not be read");
    assert!(page.chats.iter().all(|c| c.chat != home));
    assert!(chats.index.get(&home).unwrap().is_some());
    assert!(fake.methods().iter().all(|m| m != "thread/delete"));

    // Active fails on page 1 (RPC error) -> stops before archived list
    let err_p1 = FakeListEngine::new(|archived, _, _| {
        assert!(!archived, "archived list must not be read after active fails");
        Err(CodexError::Rpc { method: "thread/list", code: -32603 })
    });
    assert!(chats.unlisted_homes(&err_p1, &[]).is_empty());
    assert_eq!(err_p1.calls(), vec![(false, None)]);

    // Active fails on page 2 -> stops before archived list
    let err_p2 = FakeListEngine::new(|archived, cursor, _| {
        assert!(!archived, "archived list must not be read after active fails on page 2");
        if cursor.is_none() {
            Ok((Vec::new(), Some("p2".into())))
        } else {
            Err(CodexError::Rpc { method: "thread/list", code: -32603 })
        }
    });
    assert!(chats.unlisted_homes(&err_p2, &[]).is_empty());
    assert_eq!(err_p2.calls(), vec![(false, None), (false, Some("p2".into()))]);

    // Active times out -> stops before archived list
    let timed_out = FakeListEngine::new(|archived, _, _| {
        assert!(!archived, "archived list must not be read after active times out");
        Err(CodexError::Timeout)
    });
    assert!(chats.unlisted_homes(&timed_out, &[]).is_empty());
    assert_eq!(timed_out.calls(), vec![(false, None)]);

    // Preserved behavior: active ok + archived fails -> empty
    let archived_down = FakeListEngine::new(|archived, _, _| {
        if !archived { Ok((Vec::new(), None)) } else { Err(CodexError::Rpc { method: "thread/list", code: -32603 }) }
    });
    assert!(chats.unlisted_homes(&archived_down, &[]).is_empty());
    assert_eq!(archived_down.calls(), vec![(false, None), (true, None)]);

    // Preserved behavior: both ok and home missing -> listed once as lost
    let both_empty = FakeListEngine::new(|_, _, _| Ok((Vec::new(), None)));
    let lost = chats.unlisted_homes(&both_empty, &[]);
    assert_eq!(lost.len(), 1);
    assert_eq!((lost[0].chat.as_str(), lost[0].engine, lost[0].now), (home.as_str(), EngineId::Codex, Some(EngineId::Claude)));

    // Preserved behavior: home in archived -> not listed as lost
    let home_archived = home.clone();
    let in_archived = FakeListEngine::new(move |archived, _, _| {
        if archived {
            Ok((vec![crate::codex::ChatInfo { chat: home_archived.clone(), title: String::new(), created_at: 0, updated_at: 0, engine: EngineId::Codex, now: None, bot: None }], None))
        } else {
            Ok((Vec::new(), None))
        }
    });
    assert!(chats.unlisted_homes(&in_archived, &[]).is_empty());

    // Preserved behavior: home in active (later page) -> not listed as lost
    let home_active = home.clone();
    let in_active = FakeListEngine::new(move |archived, _, _| {
        if !archived {
            Ok((vec![crate::codex::ChatInfo { chat: home_active.clone(), title: String::new(), created_at: 0, updated_at: 0, engine: EngineId::Codex, now: None, bot: None }], None))
        } else {
            Ok((Vec::new(), None))
        }
    });
    assert!(chats.unlisted_homes(&in_active, &[]).is_empty());

    chats.close();
}

#[test]
fn a_slash_command_is_never_sent_to_claude_and_leaves_the_chat_free() {
    let data = new_data_dir("compact-cmd");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let fake_codex = HubFake::new("ok", (1, 0), &[]);
    let chats = make_chats(&fake_codex.program(), &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap();
    let spawned = log.count();
    let commands = ["/compact", "  /COMPACT", "/Compact keep the plan", "\n/compact\nmore", "/clear", "/model claude-opus-5-5", "/add-dir /Users", "/goal x", "/compactly", "\u{FEFF}/model x", "\u{200B}/add-dir /Users", "\u{2060}/clear", "\u{A0}/model x", "/model\u{FEFF}opus", "/model\u{200B}opus"];
    for (n, text) in commands.into_iter().enumerate() {
        let err = send_claude_sync(&chats, &made.chat, text).unwrap_err();
        assert_eq!((err.kind, err.turn), ("unsupported", Some(n as u64 + 1)), "{text:?}");
    }
    assert_eq!(log.count(), spawned, "no engine process was started for a command");
    send_claude_sync(&chats, &made.chat, "/usr/bin/env is a path").unwrap(); // only a command is stopped; the turn was released each time
}

#[test]
fn only_a_command_shaped_first_word_is_a_slash_command() {
    use super::super::claude::is_slash_command as c;
    assert!(c("/compact") && c(" /Compact now") && c("\n/COMPACT\nx") && c("/clear") && c("/plugin:cmd arg") && c("/a") && c("/1st") && c("/.hidden"));
    // Security I27: the three command and three text cases of the rule
    assert!(c("/model\u{FEFF}opus") && c("/model opus") && c("/clear"));
    assert!(!c("/usr/bin/x") && !c("/") && !c("/ hi") && !c("//"));
    for lead in ["\u{FEFF}", "\u{200B}", "\u{2060}", "\u{A0}", "\u{200B}\u{FEFF} \u{A0}\n"] {
        assert!(c(&format!("{lead}/model x")) && c(&format!("{lead}/add-dir")), "{lead:?}");
        assert!(!c(&format!("{lead}please /model")) && !c(&format!("{lead}/usr/bin/x")), "{lead:?}");
    }
    assert!(!c("please /compact") && !c("") && !c("text\n/clear"));
}

// ---- a revoked sign-in: the status said Ready, the turn found out (owner's bug, 2026-12-14) ----

#[test]
fn a_claude_turn_that_finds_the_sign_in_revoked_ends_as_claude_signed_out_the_status_says_signed_out_and_nothing_in_the_account_changes() {
    let data = new_data_dir("signed-out");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("unused", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let auth = data.join("revoked");
    *log.auth_file.lock().unwrap() = Some(auth.clone());
    let chat = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    assert_eq!(send_claude_sync(&chats, &chat, "first").unwrap().text, "new:first", "a good sign-in answers as before");
    assert_eq!(chats.claude_status(), ClaudeStatus::Ready);
    // the CLI's login file is still there, so only the turn can tell: the status check is not consulted by the fake
    let tree = |dir: &Path| -> Vec<PathBuf> {
        let mut out = vec![];
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() { stack.push(p) } else { out.push(p) }
            }
        }
        out.sort();
        out
    };
    std::fs::write(&auth, "").unwrap();
    let files = tree(&data);
    let spawns = log.count();
    let error = send_claude_sync(&chats, &chat, "second").unwrap_err();
    assert_eq!(error.kind, "claude_signed_out");
    assert!(!error.message.contains("OAuth") && !error.message.contains("token"), "the CLI's words are not passed on: {}", error.message);
    assert_eq!(chats.claude_status(), ClaudeStatus::SignedOut);
    assert_eq!(tree(&data), files, "the failed turn deletes and writes nothing outside the CLI's own record of the turn");
    // from now on a send does not spawn or send: the screen is told Claude is not ready (the sign-in card)
    let again = send_claude_sync(&chats, &chat, "third").unwrap_err();
    assert_eq!(again.kind, "claude_not_ready");
    assert_eq!(log.count(), spawns, "nothing is started while signed out");
    assert_eq!(chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap_err().kind, "claude_not_ready");
    // a finished sign-in takes the mark away, and the next send goes out
    std::fs::remove_file(&auth).unwrap();
    chats.claude_signed_in();
    assert_eq!(chats.claude_status(), ClaudeStatus::Ready);
    assert_eq!(send_claude_sync(&chats, &chat, "fourth").unwrap().text, "resumed:fourth");
    chats.close();
}

#[test]
fn a_chat_whose_first_turn_found_the_sign_in_revoked_starts_over_under_its_id_after_the_sign_in_instead_of_resuming_a_session_the_cli_never_saved() {
    // the owner's second failure (2026-12-14): the first turn ended signed out and left no file of the CLI's, but the chat was
    // already in the app's record, so the send after the sign-in went out with `--resume` and the CLI answered "No conversation found"
    let data = new_data_dir("first-turn-signed-out");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("unused", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let auth = data.join("revoked");
    *log.auth_file.lock().unwrap() = Some(auth.clone());
    std::fs::write(&auth, "").unwrap();
    let chat = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    assert_eq!(send_claude_sync(&chats, &chat, "first").unwrap_err().kind, "claude_signed_out");
    let id = log.last().unwrap().0;
    assert!(!storage::test_session_path(&data, "default", &id).exists(), "the CLI saved nothing of a turn that never got in");
    std::fs::remove_file(&auth).unwrap();
    chats.claude_signed_in();
    // the same id, no `--resume`: the CLI has no such session
    let spawns = log.count();
    assert_eq!(send_claude_sync(&chats, &chat, "again").unwrap().text, "new:again");
    assert_eq!(log.count(), spawns + 1, "the failed turn left no process, so the send starts one");
    assert_eq!(log.last().map(|(i, _, resume)| (i, resume)), Some((id, false)));
    chats.close();
}

#[test]
fn deleting_a_claude_chat_that_was_never_saved_just_drops_it_and_frees_its_folder() {
    // the owner's failure (2026-12-14): a Claude folder chat whose first turn failed before it was kept has no row and no
    // files; the sidebar still showed it, and Delete answered "no longer available"
    let t = FolderSetup::new("unsaved-delete", serde_json::json!([]));
    let since = t.chats.epoch();
    let made = t.new_chat().unwrap();
    let entry = t.chats.entry(&made.chat).unwrap();
    // its first turn began and failed: a turn was counted, nothing was saved
    entry.turns.fetch_add(1, Ordering::SeqCst);
    drop(entry.turn.begin(1, Duration::from_secs(5)).unwrap());
    assert!(t.chats.index.get(&made.chat).unwrap().is_none() && !entry.turn.saved());
    assert_eq!(t.chats.claude_live_processes(), 1);
    // while a turn is answering it is refused, and stays
    let busy = entry.turn.begin(2, Duration::from_secs(5)).unwrap();
    assert_eq!(t.chats.manage(&made.chat, since, ChatCommand::Delete { archived: false }), Err(CodexError::Busy));
    assert!(t.chats.entry(&made.chat).is_some());
    drop(busy);
    // an archived-state delete is not this: nothing is dropped
    assert_eq!(t.chats.manage(&made.chat, since, ChatCommand::Delete { archived: true }), Err(CodexError::NotOurs));
    assert!(t.chats.entry(&made.chat).is_some());
    // idle: gone from memory, its process stopped, no error
    t.chats.manage(&made.chat, since, ChatCommand::Delete { archived: false }).unwrap();
    assert!(t.chats.entry(&made.chat).is_none());
    assert_eq!(t.chats.claude_live_processes(), 0, "its process is stopped");
    // the folder is free again for the other provider
    assert_eq!(t.chats.folder_provider(&t.folder).unwrap(), None);
    // a second delete (a stale sidebar row) is the ordinary "not ours", and sends nothing anywhere
    assert_eq!(t.chats.manage(&made.chat, since, ChatCommand::Delete { archived: false }), Err(CodexError::NotOurs));
    // a saved chat is not dropped by this: it still needs its row and files removed in the usual way
    let kept = t.new_chat().unwrap().chat;
    send_claude_sync(&t.chats, &kept, "hello").unwrap();
    t.chats.index.remove(&kept).unwrap();
    assert_eq!(t.chats.manage(&kept, since, ChatCommand::Delete { archived: false }), Err(CodexError::NotOurs));
    assert!(t.chats.entry(&kept).is_some());
    t.chats.close();
}

#[test]
fn deleting_a_claude_text_chat_that_was_never_saved_drops_it_without_an_error() {
    let data = new_data_dir("unsaved-text-delete");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("unused", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let chat = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    assert!(chats.index.get(&chat).unwrap().is_none());
    chats.manage(&chat, since, ChatCommand::Delete { archived: false }).unwrap();
    assert!(chats.entry(&chat).is_none());
    chats.close();
}

#[test]
fn a_failed_claude_turn_that_is_not_about_the_sign_in_keeps_the_status_and_the_general_error() {
    let data = new_data_dir("not-signed-out");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("unused", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let since = chats.epoch();
    let fail = data.join("fail-the-turn");
    *log.fail_file.lock().unwrap() = Some(fail.clone());
    std::fs::write(&fail, "").unwrap();
    let chat = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    assert_eq!(send_claude_sync(&chats, &chat, "hi").unwrap_err().kind, "claude_answer_failed");
    assert_eq!(chats.claude_status(), ClaudeStatus::Ready);
    chats.close();
}

#[test]
fn claude_status_cache_reuses_fresh_probe_refreshes_on_menu_open_and_invalidates_on_failures() {
    let data = new_data_dir("status-cache");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("unused", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let probes = Arc::new(AtomicUsize::new(0));
    let current = Arc::new(Mutex::new(ClaudeStatus::Ready));
    {
        let probes = Arc::clone(&probes);
        let current = Arc::clone(&current);
        chats.set_claude_status_probe(move || {
            probes.fetch_add(1, Ordering::SeqCst);
            *current.lock().unwrap()
        });
    }

    let since = chats.epoch();
    let fail = data.join("fail-turn");
    *log.fail_file.lock().unwrap() = Some(fail.clone());
    assert_eq!(chats.claude_status(), ClaudeStatus::Ready);
    assert_eq!(probes.load(Ordering::SeqCst), 1);

    // new_claude_chat reuses the fresh cached status without a 2nd probe
    let chat = chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
    assert_eq!(probes.load(Ordering::SeqCst), 1);

    // Menu open refresh probes again and updates the cached value
    *current.lock().unwrap() = ClaudeStatus::SignedOut;
    assert_eq!(chats.refresh_claude_status(), ClaudeStatus::SignedOut);
    assert_eq!(probes.load(Ordering::SeqCst), 2);
    assert_eq!(chats.claude_status(), ClaudeStatus::SignedOut);
    assert_eq!(probes.load(Ordering::SeqCst), 2);

    // Expired TTL re-probes
    *current.lock().unwrap() = ClaudeStatus::Ready;
    assert_eq!(chats.claude_status_with(false, Duration::ZERO), ClaudeStatus::Ready);
    assert_eq!(probes.load(Ordering::SeqCst), 3);

    // Failed spawn invalidates the cache so the next check re-probes
    *log.fail_spawn.lock().unwrap() = true;
    assert_eq!(chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap_err().kind, "claude_start_failed");
    assert_eq!(chats.claude_status(), ClaudeStatus::Ready);
    assert_eq!(probes.load(Ordering::SeqCst), 4);
    *log.fail_spawn.lock().unwrap() = false;

    // Failed turn invalidates the cache so the next check re-probes
    std::fs::write(&fail, "").unwrap();
    assert_eq!(send_claude_sync(&chats, &chat, "hi").unwrap_err().kind, "claude_answer_failed");
    assert_eq!(chats.claude_status(), ClaudeStatus::Ready);
    assert_eq!(probes.load(Ordering::SeqCst), 5);

    chats.close();
}

#[test]
fn a_failed_or_cancelled_sign_in_keeps_the_signed_out_mark_and_only_a_finished_one_clears_it() {
    let data = new_data_dir("signed-out-login");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = make_chats("unused", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    chats.claude.signed_out.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(chats.claude_status(), ClaudeStatus::SignedOut);
    for (finished, cancelled) in [(false, false), (false, true), (true, true)] {
        chats.claude_login_ended(finished, cancelled);
        assert_eq!(chats.claude_status(), ClaudeStatus::SignedOut, "finished={finished} cancelled={cancelled}");
    }
    chats.claude_login_ended(true, false);
    assert_eq!(chats.claude_status(), ClaudeStatus::Ready);
}

#[test]
fn claude_status_cache_deduplicates_concurrent_probes_and_drops_stale_result_after_invalidation() {
    let data = new_data_dir("status-race");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let chats = Arc::new(make_chats("unused", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log));
    let probes = Arc::new(AtomicUsize::new(0));
    let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let entered = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    {
        let probes = Arc::clone(&probes);
        let gate = Arc::clone(&gate);
        let entered = Arc::clone(&entered);
        chats.set_claude_status_probe(move || {
            let n = probes.fetch_add(1, Ordering::SeqCst) + 1;
            if n == 1 {
                *entered.0.lock().unwrap() = true;
                entered.1.notify_all();
                let mut open = gate.0.lock().unwrap();
                while !*open {
                    open = gate.1.wait(open).unwrap();
                }
                ClaudeStatus::Ready
            } else {
                ClaudeStatus::SignedOut
            }
        });
    }

    let c1 = Arc::clone(&chats);
    let t1 = std::thread::spawn(move || c1.claude_status());
    {
        let mut started = entered.0.lock().unwrap();
        while !*started {
            started = entered.1.wait(started).unwrap();
        }
    }
    let c2 = Arc::clone(&chats);
    let t2 = std::thread::spawn(move || c2.claude_status());
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(probes.load(Ordering::SeqCst), 1, "concurrent callers share one in-flight probe");

    // Invalidation while probe 1 is in flight must discard probe 1 from the cache
    chats.invalidate_claude_status();
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();

    let _ = t1.join().unwrap();
    let _ = t2.join().unwrap();
    assert_eq!(chats.claude_status(), ClaudeStatus::SignedOut, "stale in-flight Ready must not be cached after invalidation");
    assert!(probes.load(Ordering::SeqCst) >= 2);
    chats.close();
}

// ---- S23: the Thinking level of a Claude chat. The fake CLI answers every control request `success` (or `error` while
// `ctl_error` is on) and records what reached it; no real Claude call, and nothing outside the test's own temp dir.

/// What the fake CLI got, in order: `apply:<level>` for each `apply_flag_settings` and `TURN` for each message
fn ctl_events(path: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .map(|line| {
            if line == "TURN" {
                return "TURN".to_owned();
            }
            let v: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|_| panic!("not a control line: {line}"));
            assert_eq!(v["type"], "control_request");
            assert_eq!(v["request_id"], "effort");
            assert_eq!(v["request"]["subtype"], "apply_flag_settings");
            format!("apply:{}", v["request"]["settings"]["effortLevel"].as_str().unwrap())
        })
        .collect()
}

fn effort_setup(tag: &str) -> (PathBuf, Arc<SpawnLog>, Arc<Chats>, PathBuf) {
    let data = new_data_dir(tag);
    let log = Arc::new(SpawnLog::default());
    let ctl = data.join("ctl.log");
    *log.ctl_log.lock().unwrap() = Some(ctl.clone());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    (data, log, chats, ctl)
}

fn pick(chats: &Arc<Chats>, chat: &str, model: &str, effort: Option<&str>) -> Result<Pick, ErrorPayload> {
    let entry = chats.entry(chat).unwrap();
    chats.set_claude_pick(&entry, model, effort)
}

#[test]
fn a_claude_chat_without_a_pick_sends_no_level_anywhere() {
    let (data, log, chats, ctl) = effort_setup("effort-none");
    let _clean = DirCleanup(data);
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap();
    let entry = chats.entry(&made.chat).unwrap();
    let state = chats.claude_chat_model(&entry).unwrap();
    assert!(state.pick.is_none(), "nothing picked: the screen shows the model's default");
    let in_use = state.in_use.unwrap();
    assert_eq!((in_use.model.as_str(), in_use.effort), ("claude-haiku-5-5", None));
    assert_eq!(send_claude_sync(&chats, &made.chat, "a").unwrap().text, "new:a");
    assert_eq!(send_claude_sync(&chats, &made.chat, "b").unwrap().text, "new:b");
    assert_eq!(ctl_events(&ctl), ["TURN", "TURN"], "no control request, ever");
    assert_eq!(*log.efforts.lock().unwrap(), [None], "and the process started without --effort");
    chats.close();
}

#[test]
fn a_level_picked_before_the_first_message_is_applied_once_before_it_and_a_repeat_writes_nothing() {
    let (data, _log, chats, ctl) = effort_setup("effort-first");
    let _clean = DirCleanup(data);
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap();
    // the pick itself writes nothing: it is kept, and told to the process just before the next message
    let got = pick(&chats, &made.chat, "claude-haiku-5-5", Some("low")).unwrap();
    assert_eq!((got.model.as_str(), got.effort.as_deref()), ("claude-haiku-5-5", Some("low")));
    assert!(ctl_events(&ctl).is_empty());
    let entry = chats.entry(&made.chat).unwrap();
    assert_eq!(chats.claude_chat_model(&entry).unwrap().pick.unwrap().effort.as_deref(), Some("low"));

    send_claude_sync(&chats, &made.chat, "a").unwrap();
    assert_eq!(ctl_events(&ctl), ["apply:low", "TURN"], "the level, then the message, in that order");
    // the same level again, before and after more messages: nothing more goes
    pick(&chats, &made.chat, "claude-haiku-5-5", Some("low")).unwrap();
    send_claude_sync(&chats, &made.chat, "b").unwrap();
    send_claude_sync(&chats, &made.chat, "c").unwrap();
    assert_eq!(ctl_events(&ctl), ["apply:low", "TURN", "TURN", "TURN"]);
    chats.close();
}

#[test]
fn a_level_changed_mid_chat_is_applied_once_before_the_next_message_and_only_the_last_pick_counts() {
    let (data, _log, chats, ctl) = effort_setup("effort-change");
    let _clean = DirCleanup(data);
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-sonnet-5-5")).unwrap();
    send_claude_sync(&chats, &made.chat, "a").unwrap();
    // three picks between two messages: one request, for the last
    for level in ["low", "max", "xhigh"] {
        pick(&chats, &made.chat, "claude-sonnet-5-5", Some(level)).unwrap();
    }
    assert_eq!(ctl_events(&ctl), ["TURN"], "picking writes nothing");
    send_claude_sync(&chats, &made.chat, "b").unwrap();
    assert_eq!(ctl_events(&ctl), ["TURN", "apply:xhigh", "TURN"]);
    // a pick that goes back to what the process runs at needs no request
    pick(&chats, &made.chat, "claude-sonnet-5-5", Some("max")).unwrap();
    pick(&chats, &made.chat, "claude-sonnet-5-5", Some("xhigh")).unwrap();
    send_claude_sync(&chats, &made.chat, "c").unwrap();
    assert_eq!(ctl_events(&ctl), ["TURN", "apply:xhigh", "TURN", "TURN"]);
    chats.close();
}

#[test]
fn a_bad_pick_is_bad_model_changes_nothing_and_sends_nothing() {
    let (data, log, chats, ctl) = effort_setup("effort-bad");
    let _clean = DirCleanup(data);
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap();
    pick(&chats, &made.chat, "claude-haiku-5-5", Some("high")).unwrap();
    let cases: [(&str, Option<&str>); 14] = [
        ("claude-haiku-5-5", None),                  // no level
        ("claude-haiku-5-5", Some("")),
        ("claude-haiku-5-5", Some("banana")),       // the CLI itself would say success to this
        ("claude-haiku-5-5", Some("HIGH")),
        ("claude-haiku-5-5", Some("high ")),
        ("claude-haiku-5-5", Some("--effort max")),
        ("claude-haiku-5-5", Some("{\"x\":1}")),
        ("claude-other-9", Some("low")),            // a model the app does not know
        ("claude-sonnet-5-6[1m]", Some("low")),     // a suffixed name is not a pick
        ("gpt-5", Some("low")),                     // a Codex model
        ("", Some("low")),
        ("model-a", Some("low")),
        ("claude-haiku-5-5 ", Some("low")),
        ("claude-haiku-5-5\n", Some("low")),
    ];
    for (model, effort) in cases {
        let err = pick(&chats, &made.chat, model, effort).unwrap_err();
        assert_eq!(err.kind, "bad_model", "{model:?} {effort:?}");
    }
    let entry = chats.entry(&made.chat).unwrap();
    assert_eq!(chats.claude_chat_model(&entry).unwrap().pick.unwrap().effort.as_deref(), Some("high"), "the last good pick stands");
    send_claude_sync(&chats, &made.chat, "a").unwrap();
    assert_eq!(ctl_events(&ctl), ["apply:high", "TURN"]);
    assert_eq!(*log.efforts.lock().unwrap(), [None]);
    chats.close();
}

#[test]
fn a_new_claude_chat_starts_with_the_last_pick_and_needs_no_request_for_it() {
    let (data, log, chats, ctl) = effort_setup("effort-inherit");
    let _clean = DirCleanup(data);
    let first = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap();
    pick(&chats, &first.chat, "claude-haiku-5-5", Some("xhigh")).unwrap();
    // another model takes it too: every listed model has this level
    let second = chats.new_claude_chat(chats.epoch(), Some("claude-opus-5-5")).unwrap();
    assert_eq!(*log.efforts.lock().unwrap(), [None, Some("xhigh".to_owned())], "the second process starts with --effort xhigh");
    let entry = chats.entry(&second.chat).unwrap();
    let state = chats.claude_chat_model(&entry).unwrap();
    let got = state.pick.unwrap();
    assert_eq!((got.model.as_str(), got.effort.as_deref()), ("claude-opus-5-5", Some("xhigh")));
    assert_eq!(state.in_use.unwrap().model, "claude-opus-5-5");
    send_claude_sync(&chats, &second.chat, "hello").unwrap();
    assert_eq!(ctl_events(&ctl), ["TURN"], "the flag did it: no request");
    // a pick in the second chat is the next chat's start
    pick(&chats, &second.chat, "claude-opus-5-5", Some("low")).unwrap();
    chats.new_claude_chat(chats.epoch(), Some("claude-sonnet-5-5")).unwrap();
    assert_eq!(log.efforts.lock().unwrap().last().cloned().flatten().as_deref(), Some("low"));
    chats.close();
}

#[test]
fn a_chat_that_started_again_after_idle_starts_with_the_pick_and_asks_for_nothing_more() {
    let data = new_data_dir("effort-idle");
    let _clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let ctl = data.join("ctl.log");
    *log.ctl_log.lock().unwrap() = Some(ctl.clone());
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_millis(200), &log);
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-sonnet-5-5")).unwrap();
    pick(&chats, &made.chat, "claude-sonnet-5-5", Some("max")).unwrap();
    send_claude_sync(&chats, &made.chat, "first").unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while chats.claude_live_processes() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(chats.claude_live_processes(), 0);
    assert_eq!(send_claude_sync(&chats, &made.chat, "second").unwrap().text, "resumed:second");
    assert_eq!(*log.efforts.lock().unwrap(), [None, Some("max".to_owned())], "the new process was started with --effort max");
    assert_eq!(ctl_events(&ctl), ["apply:max", "TURN", "TURN"]);
    chats.close();
}

#[test]
fn a_refused_level_fails_the_turn_sends_no_message_and_the_next_process_starts_with_it() {
    let (data, log, chats, ctl) = effort_setup("effort-refused");
    let _clean = DirCleanup(data);
    *log.ctl_error.lock().unwrap() = true; // the process of this chat refuses every control request
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap();
    pick(&chats, &made.chat, "claude-haiku-5-5", Some("max")).unwrap();
    assert!(send_claude_sync(&chats, &made.chat, "a").is_err(), "the turn fails");
    assert_eq!(ctl_events(&ctl), ["apply:max"], "the request went; the message did not: no turn at a level the owner did not pick");
    assert_eq!(chats.claude_live_processes(), 0, "the process that refused is closed");
    // the pick stands, and the process that starts next is told it on its command line, so it asks nothing
    *log.ctl_error.lock().unwrap() = false;
    let entry = chats.entry(&made.chat).unwrap();
    assert_eq!(chats.claude_chat_model(&entry).unwrap().pick.unwrap().effort.as_deref(), Some("max"));
    let _ = send_claude_sync(&chats, &made.chat, "b");
    assert_eq!(log.efforts.lock().unwrap().last().cloned().flatten().as_deref(), Some("max"));
    assert_eq!(ctl_events(&ctl).iter().filter(|e| e.starts_with("apply:")).count(), 1, "no second request");
    chats.close();
}

#[test]
fn a_pick_made_while_a_reply_runs_does_not_wait_for_it_and_applies_from_the_next_message() {
    let (data, log, chats, ctl) = effort_setup("effort-running");
    let _clean = DirCleanup(data.clone());
    let hold = data.join("hold");
    std::fs::write(&hold, b"").unwrap();
    *log.hold_file.lock().unwrap() = Some(hold.clone());
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap();
    let (c1, chat) = (Arc::clone(&chats), made.chat.clone());
    let worker = std::thread::spawn(move || send_claude_sync(&c1, &chat, "slow"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ctl_events(&ctl).contains(&"TURN".to_owned()) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(ctl_events(&ctl), ["TURN"], "the reply is running");
    let began = Instant::now();
    pick(&chats, &made.chat, "claude-haiku-5-5", Some("low")).unwrap();
    assert!(began.elapsed() < Duration::from_secs(2), "the pick did not wait for the reply");
    assert_eq!(ctl_events(&ctl), ["TURN"], "and wrote nothing into the running reply");
    std::fs::remove_file(&hold).unwrap();
    assert_eq!(worker.join().unwrap().unwrap().text, "new:slow");
    send_claude_sync(&chats, &made.chat, "next").unwrap();
    assert_eq!(ctl_events(&ctl), ["TURN", "apply:low", "TURN"]);
    chats.close();
}

#[test]
fn the_claude_model_list_has_the_codex_shape_five_levels_and_no_screen_text() {
    let v = serde_json::to_value(super::commands::claude_models_list()).unwrap();
    let models = v["models"].as_array().unwrap();
    assert_eq!(models.len(), 6);
    let want = [("claude-fable-5-2", "medium"), ("claude-opus-5-6", "medium"), ("claude-sonnet-5-6", "medium"), ("claude-haiku-5-5", "medium"),
        ("claude-opus-5-5", "medium"), ("claude-sonnet-5-5", "medium")];
    for (m, (id, default)) in models.iter().zip(want) {
        assert_eq!(m["id"], id);
        assert_eq!(m["defaultEffort"], default);
        assert_eq!(m["isDefault"], id == "claude-sonnet-5-6");
        assert!(m["description"].is_null());
        let efforts: Vec<_> = m["efforts"].as_array().unwrap().iter().map(|e| e["effort"].as_str().unwrap()).collect();
        assert_eq!(efforts, ["low", "medium", "high", "xhigh", "max"], "{id}");
        assert!(m["efforts"].as_array().unwrap().iter().all(|e| e["description"].is_null()));
        assert!(m["name"].as_str().is_some_and(|n| !n.is_empty()));
    }
}

/// Starts a send of a chat whose process answers the level request after `delay`, stops it while the request is waiting, and
/// gives back what the send said, the events at that point, and the chat for what comes next
fn stop_during_apply(tag: &str, delay: Duration) -> (PathBuf, Arc<SpawnLog>, Arc<Chats>, PathBuf, String, ErrorPayload) {
    let (data, log, chats, ctl) = effort_setup(tag);
    *log.ctl_delay.lock().unwrap() = Some(delay);
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap();
    pick(&chats, &made.chat, "claude-haiku-5-5", Some("low")).unwrap();
    let (c1, chat) = (Arc::clone(&chats), made.chat.clone());
    let worker = std::thread::spawn(move || send_claude_sync(&c1, &chat, "never-sent"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while ctl_events(&ctl).is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(ctl_events(&ctl), ["apply:low"], "the request is out and not yet answered");
    let entry = chats.entry(&made.chat).unwrap();
    chats.stop(&entry, Some(1));
    let err = worker.join().unwrap().unwrap_err();
    *log.ctl_delay.lock().unwrap() = None;
    (data, log, chats, ctl, made.chat, err)
}

#[test]
fn stop_while_the_level_is_being_applied_sends_no_message_and_the_answer_that_still_comes_is_not_a_turn() {
    let (data, log, chats, ctl, chat, err) = stop_during_apply("effort-stop-fast", Duration::from_millis(800));
    let _clean = DirCleanup(data);
    assert_eq!(err.kind, "not_sent");
    assert_eq!(ctl_events(&ctl), ["apply:low"], "the stopped message was never written");
    // the process answered in time, so it is in step and still the chat's: the next message needs no second request
    assert_eq!(send_claude_sync(&chats, &chat, "after").unwrap().text, "new:after");
    assert_eq!(ctl_events(&ctl), ["apply:low", "TURN"]);
    assert_eq!(*log.efforts.lock().unwrap(), [None]);
    chats.close();
}

#[test]
fn stop_while_the_level_is_being_applied_closes_a_process_that_does_not_answer_and_the_next_one_starts_with_the_pick() {
    let (data, log, chats, ctl, chat, err) = stop_during_apply("effort-stop-slow", Duration::from_secs(9));
    let _clean = DirCleanup(data);
    assert_eq!(err.kind, "not_sent");
    assert_eq!(ctl_events(&ctl), ["apply:low"], "the stopped message was never written");
    assert_eq!(chats.claude_live_processes(), 0, "its late answer would be read as the next turn's, so the process ended");
    let _ = send_claude_sync(&chats, &chat, "after");
    assert_eq!(log.efforts.lock().unwrap().last().cloned().flatten().as_deref(), Some("low"), "the next process starts with --effort low");
    assert_eq!(ctl_events(&ctl).iter().filter(|e| e.starts_with("apply:")).count(), 1);
    chats.close();
}

// ---- S23 follow-up (Tester G1, G2, G3): the Thinking level in a folder chat, on the other turn path, and through the commands ----

#[test]
fn a_folder_chat_takes_a_pick_and_its_gate_still_refuses_every_request_after_each_change() {
    // the gate (what Thoth answers to `can_use_tool`) must not depend on the level: Read of a protected name, Bash and a
    // path outside the folder stay refused with no card at every level the chat has had
    let requests = serde_json::json!([["Read", {"file_path": ".env"}], ["Read", {"file_path": "/etc/hosts"}], ["Bash", {"command": "cat .env"}]]);
    let t = FolderSetup::new("folder-effort", requests);
    let ctl = t.log.with_file_name("ctl.log");
    let made = t.new_chat().unwrap();
    let entry = t.chats.entry(&made.chat).unwrap();
    let state = t.chats.claude_chat_model(&entry).unwrap();
    assert!(state.pick.is_none());
    assert_eq!(state.in_use.unwrap().model, "claude-haiku-5-5");
    // a pick of an unknown model, or a level it has not, is refused in a folder chat as in a text chat
    assert_eq!(t.chats.set_claude_pick(&entry, "claude-other-9", Some("low")).unwrap_err().kind, "bad_model");
    assert_eq!(t.chats.set_claude_pick(&entry, "claude-haiku-5-5", Some("banana")).unwrap_err().kind, "bad_model");
    assert!(!ctl.exists(), "nothing was written by a pick, good or bad");

    t.chats.set_claude_pick(&entry, "claude-haiku-5-5", Some("low")).unwrap();
    assert_eq!(send_claude_sync(&t.chats, &made.chat, "one").unwrap().text, "folder:one");
    t.chats.set_claude_pick(&entry, "claude-haiku-5-5", Some("max")).unwrap();
    assert_eq!(send_claude_sync(&t.chats, &made.chat, "two").unwrap().text, "folder:two");
    assert_eq!(send_claude_sync(&t.chats, &made.chat, "three").unwrap().text, "folder:three");
    assert_eq!(ctl_events(&ctl), ["apply:low", "TURN", "apply:max", "TURN", "TURN"], "one request per change, before its message");
    // 3 messages x 3 requests, all refused, none asked the owner
    let answers: Vec<serde_json::Value> = std::fs::read_to_string(&t.log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(answers.len(), 9);
    assert!(answers.iter().all(|a| a["response"]["response"]["behavior"] == "deny"));
    assert_eq!(t.spawns.load(Ordering::SeqCst), 1, "one process the whole time: the level was changed in it");
}

#[test]
fn a_session_that_sends_by_the_engine_interface_tells_its_process_the_pick_before_the_message_too() {
    // `send_turn_dyn` -> `run_dyn` is the second turn path (the one the generic Session interface takes): it must do what
    // `run_with_hooks` does
    use crate::engine::Session;
    let (data, log, chats, ctl) = effort_setup("effort-dyn");
    let _clean = DirCleanup(data);
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap();
    let entry = chats.entry(&made.chat).unwrap();
    let session = Arc::clone(entry.claude.as_ref().unwrap());
    session.set_effort("xhigh").unwrap();
    let first = Session::send_turn_dyn(&*session, 1, "dyn-one", Duration::from_secs(10), &mut |_| {}).unwrap();
    assert!(first.concat().contains("dyn-one"));
    assert_eq!(ctl_events(&ctl), ["apply:xhigh", "TURN"]);
    session.set_effort("low").unwrap();
    Session::send_turn_dyn(&*session, 2, "dyn-two", Duration::from_secs(10), &mut |_| {}).unwrap();
    Session::send_turn_dyn(&*session, 3, "dyn-three", Duration::from_secs(10), &mut |_| {}).unwrap();
    assert_eq!(ctl_events(&ctl), ["apply:xhigh", "TURN", "apply:low", "TURN", "TURN"]);
    assert_eq!(*log.efforts.lock().unwrap(), [None]);
    chats.close();
}

fn claude_app(tag: &str) -> (TestApp, Arc<SpawnLog>, PathBuf) {
    let log = Arc::new(SpawnLog::default());
    let t = {
        let log = Arc::clone(&log);
        TestApp::build(move |data| {
            let chats = Chats::new("/nonexistent-codex", data.join("chats"));
            chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
            crate::app_with(mock_builder(), chats)
        })
    };
    let ctl = t.data.join(format!("{tag}-ctl.log"));
    *log.ctl_log.lock().unwrap() = Some(ctl.clone());
    (t, log, ctl)
}

#[test]
fn a_claude_chat_can_queue_but_not_steer_and_the_screen_is_told_so() {
    let (t, log, _ctl) = claude_app("queue-only");
    // S24: the CLI runs a message sent in a text-only turn as its own turn after the answer, so Claude only queues
    assert_eq!(t.call("chat_capabilities", json!({})).unwrap(), json!({ "codex": "midturn", "claude": "queue" }));
    // `queue` is not `midturn`: chat_steer still refuses a Claude chat, before anything reaches the CLI
    let chat = t.call("chat_new", json!({ "engine": "claude", "model": "claude-haiku-5-5" })).unwrap()["chat"].as_str().unwrap().to_owned();
    let spawned = log.count();
    assert_eq!(t.call("chat_steer", json!({ "chat": chat, "text": "x", "turn": 1 })).unwrap_err()["kind"], "claude_unsupported");
    assert_eq!(log.count(), spawned);
}

#[test]
fn the_commands_route_a_claude_chat_to_its_own_pick_and_list() {
    let (t, log, ctl) = claude_app("routing");
    // the list is fixed and needs no chat, no sign-in and no process
    let list = t.call("claude_models_list", json!({})).unwrap();
    assert_eq!(list["models"].as_array().unwrap().len(), 6);
    assert_eq!(log.count(), 0);

    let made = t.call("chat_new", json!({ "engine": "claude", "model": "claude-sonnet-5-5" })).unwrap();
    let chat = made["chat"].as_str().unwrap().to_owned();
    let before = t.call("chat_model", json!({ "chat": chat })).unwrap();
    assert_eq!(before["pick"], Value::Null);
    assert_eq!(before["inUse"], json!({ "model": "claude-sonnet-5-5", "effort": null }));
    let picked = t.call("chat_model_set", json!({ "chat": chat, "model": "claude-sonnet-5-5", "effort": "xhigh" })).unwrap();
    assert_eq!(picked, json!({ "model": "claude-sonnet-5-5", "effort": "xhigh" }));
    assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], picked);
    // refused: an unknown model, no level, a level that is not one; each with the same error kind and nothing changed
    for (model, effort) in [("claude-other-9", json!("low")), ("claude-sonnet-5-5", Value::Null), ("claude-sonnet-5-5", json!("banana")), ("gpt-5", json!("low"))] {
        let err = t.call("chat_model_set", json!({ "chat": chat, "model": model, "effort": effort })).unwrap_err();
        assert_eq!(err["kind"], "bad_model", "{model} {effort}");
        assert_eq!(err["chat"], json!(chat));
    }
    assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], picked);
    // a chat that is not open is the usual error, for both commands
    assert_eq!(t.call("chat_model", json!({ "chat": "no-such-chat" })).unwrap_err()["kind"], "not_open");
    assert_eq!(t.call("chat_model_set", json!({ "chat": "no-such-chat", "model": "claude-sonnet-5-5", "effort": "low" })).unwrap_err()["kind"], "not_open");
    // and the message goes with the level
    t.call("chat_send", json!({ "chat": chat, "text": "hi" })).unwrap();
    assert_eq!(ctl_events(&ctl), ["apply:xhigh", "TURN"]);
}

// ---- S25 PR 1b: the context ring of a Claude chat ----

/// One turn of a saved Claude chat, with what its `on_context` was given (the numbers `chat_send` puts on `chat://context`)
fn send_claude_context(chats: &Arc<Chats>, chat: &str, text: &str) -> (Result<Answer, ErrorPayload>, Vec<crate::codex::ContextUse>) {
    let since = chats.epoch();
    let entry = chats.entry(chat).unwrap();
    let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
    let reserved = Chats::reserve(&entry, turn, text);
    let mut seen = Vec::new();
    let answer = chats.send_claude_with(chat, &entry, since, turn, reserved, text, |_| {}, |_| {}, |_| {}, |c| seen.push(c));
    (answer, seen)
}

fn ring_setup(tag: &str, ctx: Option<&str>, usage: bool) -> (PathBuf, DirCleanup, Arc<SpawnLog>, Arc<Chats>, PathBuf, String) {
    let data = new_data_dir(tag);
    let clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    let ctx_log = data.join("ctx.log");
    *log.ctx.lock().unwrap() = ctx.map(str::to_owned);
    *log.ctx_log.lock().unwrap() = Some(ctx_log.clone());
    *log.usage.lock().unwrap() = usage;
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let chat = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap().chat;
    (data, clean, log, chats, ctx_log, chat)
}

#[test]
fn each_claude_turn_reports_the_clis_own_use_and_window_once_the_turn_is_over() {
    let (_data, _clean, _log, chats, ctx_log, chat) = ring_setup("ring-ok", Some(r#"{"totalTokens":3150,"maxTokens":1000000,"rawMaxTokens":1000000,"autoCompactThreshold":967000}"#), false);
    for text in ["one", "two"] {
        let (answer, seen) = send_claude_context(&chats, &chat, text);
        assert_eq!(answer.unwrap().text, format!("new:{text}"));
        // the window comes with the use, from the CLI: it is never worked out here
        assert_eq!(seen, [crate::codex::ContextUse { used: 3150, window: Some(1_000_000) }]);
    }
    // one request after each turn, written by the app and nothing else: a fixed id, no text of the owner's
    let sent: Vec<serde_json::Value> = std::fs::read_to_string(&ctx_log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(sent, vec![serde_json::json!({"type": "control_request", "request_id": "ctx", "request": {"subtype": "get_context_usage"}}); 2]);
}

#[test]
fn a_model_calls_own_usage_has_no_window_so_it_makes_no_ring() {
    // the CLI streams a count for the model call while the turn runs (no window): only the answer of `get_context_usage` is sent on
    let (_data, _clean, _log, chats, _ctx_log, chat) = ring_setup("ring-stream", Some(r#"{"totalTokens":777,"maxTokens":200000}"#), true);
    let (answer, seen) = send_claude_context(&chats, &chat, "hi");
    assert!(answer.is_ok());
    assert_eq!(seen, [crate::codex::ContextUse { used: 777, window: Some(200_000) }]);
}

#[test]
fn no_good_answer_to_get_context_usage_is_no_ring_and_the_turn_is_still_answered() {
    // an error answer; no counts; a window of zero; a use that is no whole count; a body that is not an object
    for (tag, ctx) in [
        ("ring-err", "error"),
        ("ring-nobody", "{}"),
        ("ring-zero", r#"{"totalTokens":5,"maxTokens":0}"#),
        ("ring-text", r#"{"totalTokens":"5","maxTokens":100}"#),
        ("ring-neg", r#"{"totalTokens":-5,"maxTokens":100}"#),
        ("ring-frac", r#"{"totalTokens":5.5,"maxTokens":100}"#),
        ("ring-huge", r#"{"totalTokens":5,"maxTokens":18446744073709551615}"#),
        ("ring-list", "[1,2]"),
    ] {
        let (_data, _clean, _log, chats, ctx_log, chat) = ring_setup(tag, Some(ctx), true);
        let (answer, seen) = send_claude_context(&chats, &chat, "hi");
        assert_eq!(answer.unwrap().text, "new:hi", "{tag}");
        assert!(seen.is_empty(), "{tag}: {seen:?}");
        assert_eq!(std::fs::read_to_string(&ctx_log).unwrap().lines().count(), 1, "{tag}");
    }
}

#[test]
fn a_cli_that_does_not_answer_get_context_usage_costs_the_turn_a_few_seconds_and_no_ring() {
    let (_data, _clean, _log, chats, _ctx_log, chat) = ring_setup("ring-silent", Some("none"), false);
    let started = std::time::Instant::now();
    let (answer, seen) = send_claude_context(&chats, &chat, "hi");
    assert_eq!(answer.unwrap().text, "new:hi");
    assert!(seen.is_empty());
    assert!(started.elapsed() < Duration::from_secs(8), "the wait is a few seconds, not the turn's clock");
    // the chat still works: the next message is answered (the process was not closed)
    let (answer, _) = send_claude_context(&chats, &chat, "again");
    assert_eq!(answer.unwrap().text, "new:again");
}

/// S25 PR 2: a chat of one message and a fake CLI that answers `/compact` as `mode`
fn compact_setup(tag: &str, mode: &'static str) -> (PathBuf, DirCleanup, Arc<SpawnLog>, Arc<Chats>, String) {
    let data = new_data_dir(tag);
    let clean = DirCleanup(data.clone());
    let log = Arc::new(SpawnLog::default());
    *log.compact.lock().unwrap() = Some(mode);
    let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
    let made = chats.new_claude_chat(chats.epoch(), Some("claude-sonnet-5-5")).unwrap();
    (data, clean, log, chats, made.chat)
}

fn compact_sync(chats: &Arc<Chats>, chat: &str) -> (Result<(), ErrorPayload>, usize) {
    let entry = chats.entry(chat).unwrap();
    let mut seen = 0;
    let result = chats.compact_claude(chat, &entry, chats.epoch(), || seen += 1, |_| {});
    (result, seen)
}

#[test]
fn a_compaction_tells_the_screen_once_and_the_chat_answers_after_it() {
    let (_data, _clean, log, chats, chat) = compact_setup("compact-ok", "compact");
    assert_eq!(send_claude_sync(&chats, &chat, "first").unwrap().text, "new:first");
    let (result, told) = compact_sync(&chats, &chat);
    assert_eq!(result, Ok(()));
    assert_eq!(told, 1);
    assert_eq!(log.count(), 1, "the compaction ran in the process the chat had");
    assert_eq!(send_claude_sync(&chats, &chat, "second").unwrap().text, "new:second");
    chats.close();
}

/// S25: the ring comes back after a compaction: the use asked for after the compaction's `result` reaches `on_context`, once
#[test]
fn a_compaction_gives_the_screen_the_new_use_once_and_a_bad_answer_gives_none() {
    let good = r#"{"totalTokens":900,"maxTokens":1000000,"rawMaxTokens":1000000,"autoCompactThreshold":967000}"#;
    for (tag, ctx, want) in [
        ("compact-ring", good, vec![crate::codex::ContextUse { used: 900, window: Some(1_000_000) }]),
        // an error answer: no ring, and the compaction is still a compaction
        ("compact-ring-err", "error", vec![]),
    ] {
        let data = new_data_dir(tag);
        let _clean = DirCleanup(data.clone());
        let log = Arc::new(SpawnLog::default());
        *log.compact.lock().unwrap() = Some("compact");
        *log.ctx.lock().unwrap() = Some(ctx.to_owned());
        let chats = make_chats("/nonexistent-codex", &data, ClaudeStatus::Ready, Duration::from_secs(60), &log);
        let chat = chats.new_claude_chat(chats.epoch(), Some("claude-sonnet-5-5")).unwrap().chat;
        assert_eq!(send_claude_sync(&chats, &chat, "first").unwrap().text, "new:first");
        let entry = chats.entry(&chat).unwrap();
        let (mut told, mut seen) = (0, Vec::new());
        let result = chats.compact_claude(&chat, &entry, chats.epoch(), || told += 1, |c| seen.push(c));
        assert_eq!(result, Ok(()), "{tag}");
        assert_eq!((told, seen), (1, want), "{tag}");
        chats.close();
    }
}

#[test]
fn a_chat_with_no_message_has_nothing_to_compact_and_starts_no_process() {
    let (_data, _clean, log, chats, chat) = compact_setup("compact-empty", "compact");
    let started = log.count(); // a new chat's process starts with the chat
    let (result, told) = compact_sync(&chats, &chat);
    assert_eq!(result.unwrap_err().kind, "compact_empty");
    assert_eq!((told, log.count()), (0, started));
    chats.close();
}

#[test]
fn a_compaction_of_a_reopened_chat_starts_the_process_with_resume() {
    let (_data, _clean, log, chats, chat) = compact_setup("compact-reopen", "compact");
    send_claude_sync(&chats, &chat, "first").unwrap();
    // the process is gone (as after an idle close); the compaction brings it back from the saved session
    chats.release(&chat);
    assert_eq!(chats.claude_live_processes(), 0);
    let (result, told) = compact_sync(&chats, &chat);
    assert_eq!((result, told), (Ok(()), 1));
    assert_eq!(log.last(), Some((chat.clone(), "claude-sonnet-5-5".into(), true)));
    chats.close();
}

#[test]
fn a_failed_compaction_leaves_the_chat_usable_and_the_next_message_resumes_the_saved_session() {
    let (_data, _clean, log, chats, chat) = compact_setup("compact-failed", "compact-failed");
    assert_eq!(send_claude_sync(&chats, &chat, "first").unwrap().text, "new:first");
    let (result, told) = compact_sync(&chats, &chat);
    assert_eq!(result.unwrap_err().kind, "turn_failed");
    assert_eq!(told, 0, "no boundary, so no divider");
    // not ContextLost: the process closed, the next message starts it again from the saved session
    assert_eq!(send_claude_sync(&chats, &chat, "second").unwrap().text, "resumed:second");
    assert_eq!(log.last(), Some((chat.clone(), "claude-sonnet-5-5".into(), true)));
    assert_eq!(log.count(), 2);
    chats.close();
}

#[test]
fn a_result_with_no_boundary_before_it_is_a_failed_compaction() {
    let (_data, _clean, _log, chats, chat) = compact_setup("compact-noboundary", "compact-noboundary");
    send_claude_sync(&chats, &chat, "first").unwrap();
    let (result, told) = compact_sync(&chats, &chat);
    assert_eq!(result.unwrap_err().kind, "turn_failed");
    assert_eq!(told, 0);
    // the CLI said nothing wrong, so its process stays and the chat goes on in it
    assert_eq!(send_claude_sync(&chats, &chat, "second").unwrap().text, "new:second");
    chats.close();
}

#[test]
fn a_compaction_that_never_ends_times_out_and_the_chat_still_answers() {
    let (_data, _clean, _log, chats, chat) = compact_setup("compact-hang", "compact-hang");
    send_claude_sync(&chats, &chat, "first").unwrap();
    let (result, told) = compact_sync(&chats, &chat);
    assert_eq!(result.unwrap_err().kind, "timeout");
    assert_eq!(told, 0);
    assert_eq!(send_claude_sync(&chats, &chat, "second").unwrap().text, "resumed:second");
    chats.close();
}

#[test]
fn a_compaction_while_a_reply_is_running_is_busy_and_writes_nothing() {
    let (data, _clean, log, chats, chat) = compact_setup("compact-busy", "compact");
    let hold = data.join("hold");
    std::fs::write(&hold, "").unwrap();
    *log.hold_file.lock().unwrap() = Some(hold.clone());
    chats.release(&chat); // the process of the new chat started before the hold: the message starts one that holds
    let started = log.count();
    let c1 = Arc::clone(&chats);
    let name = chat.clone();
    let worker = std::thread::spawn(move || send_claude_sync(&c1, &name, "slow"));
    let deadline = Instant::now() + Duration::from_secs(3);
    while log.count() == started && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(300));
    let (result, told) = compact_sync(&chats, &chat);
    assert_eq!(result.unwrap_err().kind, "busy");
    assert_eq!(told, 0);
    std::fs::remove_file(&hold).unwrap();
    assert_eq!(worker.join().unwrap().unwrap().text, "new:slow");
    chats.close();
}

#[test]
fn stop_ends_a_compaction_that_is_running() {
    let (_data, _clean, log, chats, chat) = compact_setup("compact-stop", "compact-stoppable");
    send_claude_sync(&chats, &chat, "first").unwrap();
    let c1 = Arc::clone(&chats);
    let name = chat.clone();
    let worker = std::thread::spawn(move || compact_sync(&c1, &name));
    std::thread::sleep(Duration::from_millis(600));
    let entry = chats.entry(&chat).unwrap();
    chats.stop(&entry, Some(0));
    let (result, told) = worker.join().unwrap();
    assert_eq!(result.unwrap_err().kind, "stopped");
    assert_eq!(told, 0);
    // the CLI took the interrupt, so its process and the chat's context stay
    assert_eq!(send_claude_sync(&chats, &chat, "second").unwrap().text, "new:second");
    assert_eq!(log.count(), 1);
    chats.close();
}

#[test]
fn a_message_that_says_compact_is_still_no_compaction_and_never_reaches_the_cli() {
    let (_data, _clean, log, chats, chat) = compact_setup("compact-text", "compact");
    send_claude_sync(&chats, &chat, "first").unwrap();
    for text in ["/compact", "  /compact now"] {
        assert_eq!(send_claude_sync(&chats, &chat, text).unwrap_err().kind, "unsupported");
    }
    assert_eq!(log.count(), 1);
    // and the next real message is a plain turn: the compaction allowance is never left over
    assert_eq!(send_claude_sync(&chats, &chat, "second").unwrap().text, "new:second");
    chats.close();
}

#[test]
fn a_folder_chat_is_not_compacted() {
    let t = FolderSetup::new("compact-folder", serde_json::json!([]));
    let made = t.new_chat().unwrap();
    let entry = t.chats.entry(&made.chat).unwrap();
    let err = t.chats.compact_claude(&made.chat, &entry, t.chats.epoch(), || panic!("no divider"), |_| panic!("no ring")).unwrap_err();
    assert_eq!(err.kind, "unsupported");
    assert_eq!(t.spawns.load(Ordering::SeqCst), 1, "only the chat's own start");
    t.chats.close();
}


// ---- S26 PR 2: notes a Claude chat proposes ----

/// Both kinds of Claude chat in one app, with a store of notes and a fake home: a text chat talks to the fake of the saved
/// sessions, a folder chat to the fake of the cards (`folder_mode` picks, and a test sets it before a chat is made)
struct SuggestApp {
    t: TestApp,
    folder: PathBuf,
    folder_mode: Arc<std::sync::atomic::AtomicBool>,
    _hub: HubFake,
    _folder_fake: crate::testkit::FolderFake,
}

impl SuggestApp {
    fn new(memory: bool) -> Self {
        let hub = HubFake::new("ok", (1, 0), &[]);
        let folder_fake = crate::testkit::FolderFake::new("ok");
        let log = Arc::new(SpawnLog::default());
        let mode = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let t = {
            let (hub_program, folder_program, log, mode) = (hub.program(), folder_fake.program(), Arc::clone(&log), Arc::clone(&mode));
            TestApp::build(move |data| {
                std::fs::create_dir_all(data.join("project")).unwrap();
                let folder = std::fs::canonicalize(data.join("project")).unwrap();
                let ws = Workspace::for_tests(&folder_program, data);
                let mut chats = Chats::with_workspace(&hub_program, data.join("chats"), Some(ws));
                if memory {
                    let home = data.join("fake-home/.claude");
                    std::fs::create_dir_all(&home).unwrap();
                    std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700)).unwrap();
                    chats = chats.with_memory(crate::memory::Memory::at(data)).with_claude_home(Some(home));
                }
                let text = log.spawner();
                let fake_log = data.join("answers.jsonl");
                let spawner: TestSpawnFn = Arc::new(move |d, account, model, id, resume, effort| {
                    if !mode.load(Ordering::SeqCst) {
                        return text(d, account, model, id, resume, effort);
                    }
                    let child = Command::new("/usr/bin/python3")
                        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-folder.py"))
                        .env("FAKE_REQUESTS", "[]")
                        .env("FAKE_CWD", &folder)
                        .env("FAKE_SESSION_ID", id)
                        .env("FAKE_MODEL", model)
                        .env("FAKE_LOG", &fake_log)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::null())
                        .process_group(0)
                        .spawn()
                        .map_err(|_| CodexError::ProcessDied)?;
                    Ok((child, folder.clone()))
                });
                chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), spawner);
                crate::app_with(mock_builder(), chats)
            })
        };
        let folder = t.project();
        Self { t, folder, folder_mode: mode, _hub: hub, _folder_fake: folder_fake }
    }

    fn chats(&self) -> Arc<Chats> {
        Arc::clone(&*self.t.app.state::<Arc<Chats>>())
    }

    fn text_chat(&self) -> String {
        self.folder_mode.store(false, Ordering::SeqCst);
        self.t.call("chat_new", json!({ "engine": "claude", "model": "claude-haiku-5-5" })).unwrap()["chat"].as_str().unwrap().to_owned()
    }

    fn folder_chat(&self) -> String {
        self.folder_mode.store(true, Ordering::SeqCst);
        self.t.call("chat_new", json!({ "engine": "claude", "model": "claude-haiku-5-5", "folder": self.folder })).unwrap()["chat"].as_str().unwrap().to_owned()
    }

    /// One message that asks for the notes `lines`; the fake CLI answers with its words, so the answer ends in the block
    fn ask(&self, chat: &str, lines: &[&str]) -> Result<Value, Value> {
        self.t.call("chat_send", json!({ "chat": chat, "text": format!("Noted.\n{}", block(lines)) }))
    }

    /// Asks for one note and gives the id of the card that came (waits for it)
    fn offer(&self, chat: &str) -> Value {
        let before = suggestions(&self.t, chat).len();
        self.ask(chat, &["- Use tabs."]).unwrap();
        wait_for(&self.t.events, |e| e.iter().filter(|(n, p)| *n == SUGGESTION && p["chat"] == chat).count() > before);
        suggestions(&self.t, chat).last().unwrap()["suggestionId"].clone()
    }

    fn save(&self, chat: &str, id: &Value) -> Result<Value, Value> {
        self.t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id }))
    }

    fn gone(&self, chat: &str, id: &Value) -> bool {
        self.save(chat, id).unwrap_err()["kind"] == "suggestion_gone"
    }

    fn notes(&self, folder: Option<&Path>) -> Vec<Value> {
        let body = folder.map_or(json!({}), |f| json!({ "folder": f }));
        self.t.call("memory_list", body).unwrap()["notes"].as_array().unwrap().iter().map(|n| n["text"].clone()).collect()
    }
}

#[test]
fn s26_a_claude_text_chat_proposes_into_all_chats_and_the_block_never_shows_live_done_or_saved() {
    let a = SuggestApp::new(true);
    let t = &a.t;
    let chat = a.text_chat();
    let answer = a.ask(&chat, &["- Answer in Thai.", "- Use tabs."]).unwrap();
    assert_eq!((answer["text"].clone(), answer["parts"].clone()), (json!("new:Noted."), json!(["new:Noted."])), "the answer is shown without the block");
    wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == SUGGESTION).count() == 2);
    let live: String = events_named(t, PIECE).iter().map(|p| p["text"].as_str().unwrap().to_owned()).collect();
    assert!(live.starts_with("new:Noted.") && !live.contains("thoth-memory-suggest") && !live.contains("Use tabs"), "the block never streams: {live:?}");
    assert_eq!(events_named(t, DONE)[0]["parts"], json!(["new:Noted."]));
    let offered = suggestions(t, &chat);
    assert_eq!(offered.iter().map(|s| s["text"].clone()).collect::<Vec<_>>(), [json!("Answer in Thai."), json!("Use tabs.")]);
    assert!(offered.iter().all(|s| s["turn"] == 1 && s.get("folder").is_none() && s["suggestionId"].as_str().unwrap().len() == 32), "{offered:?}");
    assert_ne!(offered[0]["suggestionId"], offered[1]["suggestionId"]);
    let names: Vec<_> = t.events.lock().unwrap().iter().map(|(n, _)| *n).filter(|n| [DONE, SUGGESTION].contains(n)).collect();
    assert_eq!(names, [DONE, SUGGESTION, SUGGESTION], "the answer first, then its cards");
    // the chat's transcript keeps what is shown
    let files: Vec<PathBuf> = std::fs::read_dir(t.data.join("transcripts")).unwrap().flatten().map(|e| e.path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let lines: Vec<Value> = std::fs::read_to_string(&files[0]).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!((lines[1]["role"].clone(), lines[1]["text"].clone()), (json!("assistant"), json!("new:Noted.")), "{lines:?}");

    // Accept saves into all chats, once; Dismiss once; a made-up id or another chat's is gone
    let (first, second) = (offered[0]["suggestionId"].clone(), offered[1]["suggestionId"].clone());
    assert_eq!(a.save(&chat, &first).unwrap()["text"], "Answer in Thai.");
    assert!(a.gone(&chat, &first));
    t.call("memory_suggestion_dismiss", json!({ "chat": chat, "suggestionId": second })).unwrap();
    assert!(a.gone(&chat, &second));
    assert!(a.gone(&chat, &json!("0".repeat(32))) && a.gone("nope", &first));
    assert_eq!(a.notes(None), [json!("Answer in Thai.")]);
    assert_eq!(a.notes(Some(&a.folder)), Vec::<Value>::new(), "a text chat's notes are not any folder's");

    // opened again from Claude's own saved session: shown without the block, and nothing is offered again
    t.call("chat_release", json!({ "chat": chat })).unwrap();
    let opened = t.call("chat_open", json!({ "chat": chat })).unwrap();
    let answers: Vec<_> = opened["turns"].as_array().unwrap().iter().flat_map(|t| t["items"].as_array().unwrap().clone()).filter(|i| i["kind"] == "answer").collect();
    assert_eq!(answers.iter().map(|i| i["text"].clone()).collect::<Vec<_>>(), [json!("new:Noted.")]);
    assert_eq!(events_named(t, SUGGESTION).len(), 2);
}

#[test]
fn s26_a_claude_folder_chat_proposes_into_its_own_folder_only_whatever_the_text_says() {
    let a = SuggestApp::new(true);
    let t = &a.t;
    let chat = a.folder_chat();
    let answer = a.ask(&chat, &["- Run npm test first.", "- For all chats: answer in Thai."]).unwrap();
    assert_eq!(answer["parts"], json!(["folder:Noted."]));
    wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == SUGGESTION).count() == 2);
    let offered = suggestions(t, &chat);
    assert!(offered.iter().all(|s| s["folder"] == "project"), "the card says where it goes: {offered:?}");
    // the folder moved away: Accept is refused with the folder's own error and the card stays open
    let moved = a.folder.with_file_name("project-moved");
    std::fs::rename(&a.folder, &moved).unwrap();
    let id = offered[0]["suggestionId"].clone();
    assert_eq!(a.save(&chat, &id).unwrap_err()["kind"], "folder_refused");
    std::fs::rename(&moved, &a.folder).unwrap();
    // the folder became a link (the guard refuses it; the parent-link case, Tester P15, is in chat/tests.rs), nothing saved, the card stays open
    let elsewhere = a.folder.with_file_name("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::rename(&a.folder, &moved).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &a.folder).unwrap();
    assert_eq!(a.save(&chat, &id).unwrap_err()["kind"], "folder_refused");
    std::fs::remove_file(&a.folder).unwrap();
    std::fs::rename(&moved, &a.folder).unwrap();
    assert_eq!(a.notes(Some(&a.folder)), Vec::<Value>::new());
    // Edit → Save checks M2 and M3 again on Accept: a secret is refused, not echoed, and the card stays open
    let key = concat!("sk-", "proj", "AbCdEfGhIjKlMnOpQrStUv12"); // made up
    let err = t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id, "text": format!("Run it {key}") })).unwrap_err();
    assert_eq!(err["kind"], "secret_detected");
    assert!(!err.to_string().contains(key));
    for s in &offered {
        a.save(&chat, &s["suggestionId"]).unwrap();
    }
    assert_eq!(a.notes(Some(&a.folder)).len(), 2);
    assert_eq!(a.notes(None), Vec::<Value>::new(), "never into all chats");
}

#[test]
fn s26_a_claude_chats_cards_expire_on_stop_release_archive_delete_and_close() {
    let a = SuggestApp::new(true);
    let t = &a.t;
    for folder in [false, true] {
        let chat = if folder { a.folder_chat() } else { a.text_chat() };
        let id = a.offer(&chat);
        t.call("chat_stop", json!({ "chat": chat })).unwrap();
        assert!(a.gone(&chat, &id), "Stop (folder chat: {folder})");
        let id = a.offer(&chat);
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        assert!(a.gone(&chat, &id), "release (folder chat: {folder})");
        if folder {
            a.folder_mode.store(true, Ordering::SeqCst); // the next message starts its process again
        }
        let id = a.offer(&chat);
        if folder {
            write_folder_session_saying(&t.data, &a.folder, &chat, "Saved", "OK"); // the fake of the cards keeps no session file
        }
        t.call("chat_archive", json!({ "chat": chat })).unwrap();
        assert!(a.gone(&chat, &id), "archive (folder chat: {folder})");
        t.call("chat_unarchive", json!({ "chat": chat })).unwrap();
        t.call("chat_open", json!({ "chat": chat })).unwrap();
        let id = a.offer(&chat);
        t.call("chat_delete", json!({ "chat": chat })).unwrap();
        assert!(a.gone(&chat, &id), "delete (folder chat: {folder})");
    }
    let other = a.text_chat();
    let id = a.offer(&other);
    t.call("chat_close", json!({})).unwrap();
    assert!(a.gone(&other, &id), "close");
    assert_eq!(a.notes(None), Vec::<Value>::new(), "nothing was saved");
}

#[test]
fn s26_a_turn_that_began_before_a_stop_offers_nothing_and_still_shows_the_answer_without_the_block() {
    let a = SuggestApp::new(true);
    let chat = a.text_chat();
    let chats = a.chats();
    let entry = chats.entry(&chat).unwrap();
    let (since, turn) = (chats.epoch(), entry.turns.fetch_add(1, Ordering::SeqCst) + 1);
    let reserved = Chats::reserve(&entry, turn, "Noted.");
    let before = entry.expiries();
    entry.expire_suggestions(); // a Stop or a release that came while the turn ran
    let said = format!("Noted.\n{}", block(&["- Use tabs."]));
    let answer = chats.send_claude(&chat, &entry, since, turn, reserved, before, &said, a.t.app.handle()).unwrap();
    assert_eq!(answer.parts, ["new:Noted."]);
    assert!(suggestions(&a.t, &chat).is_empty(), "the turn's expiry count is the one taken before it ran");
}

#[test]
fn s26_a_claude_chat_is_told_the_suggestion_line_with_a_store_and_never_without_one() {
    let line = crate::memory::suggest::INSTRUCTION;
    let a = SuggestApp::new(true);
    let told = |a: &SuggestApp, chat: &str| a.chats().entry(chat).unwrap().claude.as_ref().unwrap().instructions();
    // no notes at all: the file holds the line alone
    let (text, folder) = (a.text_chat(), a.folder_chat());
    assert_eq!(told(&a, &text).as_deref(), Some(line));
    assert_eq!(told(&a, &folder).as_deref(), Some(line));
    // with notes: the line first, then the notes of the chat's own scope
    a.t.call("memory_add", json!({ "text": "everywhere PELICAN" })).unwrap();
    let again = a.text_chat();
    assert!(told(&a, &again).unwrap().starts_with(&format!("{line}\n\n# Saved user notes")));
    // no store: nothing to save into, so no line, no card, and a block is still never shown
    let bare = SuggestApp::new(false);
    let chat = bare.text_chat();
    assert_eq!(told(&bare, &chat), None);
    let answer = bare.ask(&chat, &["- Use tabs."]).unwrap();
    assert_eq!(answer["parts"], json!(["new:Noted."]));
    assert!(events_named(&bare.t, SUGGESTION).is_empty());
}

#[test]
fn s26_a_saved_claude_answer_is_shown_without_its_block_in_a_text_chat_and_a_folder_chat() {
    let t = FolderSetup::with_claude_memory("s26-saved-block");
    let since = t.chats.epoch();
    let b = format!("Done.\n{}\n- Use tabs.\n```", crate::memory::suggest::OPEN).replace('\n', "\\n");
    let (text_id, folder_id) = ("88888888-8888-4888-8888-888888888888", "99999999-9999-4999-8999-999999999999");
    t.chats.index.put(crate::store::Entry::claude_text(text_id)).unwrap();
    write_session(&t.data, text_id, &format!("{{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{{\"role\":\"user\",\"content\":\"Saved\"}}}}\n{{\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{{\"type\":\"text\",\"text\":\"{b}\"}}]}}}}\n"));
    t.chats.index.put(crate::store::Entry::claude_folder(folder_id, &t.folder)).unwrap();
    write_folder_session_saying(&t.data, &t.folder, folder_id, "Saved", &b);
    for id in [text_id, folder_id] {
        let opened = t.chats.open(id, since).unwrap();
        let answers: Vec<_> = opened.turns.iter().flat_map(|turn| turn.items.iter()).filter(|i| i.kind == "answer").map(|i| i.text.as_str()).collect();
        assert_eq!(answers, ["Done."], "{id}");
    }
    t.chats.close();
}

/// Tester P13: a saved reply that is only the block shows no empty answer
#[test]
fn s26_a_saved_claude_reply_that_is_only_the_block_shows_no_answer() {
    let t = FolderSetup::with_claude_memory("s26-saved-only-block");
    let since = t.chats.epoch();
    let b = format!("{}\n- Use tabs.\n```", crate::memory::suggest::OPEN).replace('\n', "\\n");
    let (text_id, folder_id) = ("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb");
    t.chats.index.put(crate::store::Entry::claude_text(text_id)).unwrap();
    write_session(&t.data, text_id, &format!("{{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{{\"role\":\"user\",\"content\":\"Saved\"}}}}\n{{\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{{\"type\":\"text\",\"text\":\"{b}\"}}]}}}}\n"));
    t.chats.index.put(crate::store::Entry::claude_folder(folder_id, &t.folder)).unwrap();
    write_folder_session_saying(&t.data, &t.folder, folder_id, "Saved", &b);
    for id in [text_id, folder_id] {
        let opened = t.chats.open(id, since).unwrap();
        let items: Vec<_> = opened.turns.iter().flat_map(|turn| turn.items.iter()).map(|i| (i.kind, i.text.as_str())).collect();
        assert!(items.iter().all(|(kind, text)| *kind != "answer" && !text.contains("thoth-memory-suggest") && !text.contains("Use tabs")), "{id}: {items:?}");
    }
    t.chats.close();
}

#[test]
fn s26_a_claude_turn_that_dies_inside_a_block_shows_what_the_gate_held_and_offers_nothing() {
    let a = SuggestApp::new(true);
    let chat = a.text_chat();
    // no answer comes to replace the live text: the held part comes out first, then the error
    let err = a.t.call("chat_send", json!({ "chat": chat, "text": "Hi.\n```thoth-memory-suggest\n- ha<die>" })).unwrap_err();
    assert_ne!(err["kind"], "busy");
    let seen: Vec<_> = a.t.events.lock().unwrap().iter().filter(|(n, p)| p["chat"] == chat && [PIECE, ERROR].contains(n)).map(|(n, p)| (*n, p["text"].clone())).collect();
    assert_eq!(seen, [(PIECE, json!("new:Hi.\n")), (PIECE, json!("```thoth-memory-suggest\n- ha")), (ERROR, Value::Null)], "held text first, then the error");
    assert!(suggestions(&a.t, &chat).is_empty());
}

// ---- S28 PR 2: a Claude chat with the memory tools (0 real calls; the fake CLI plays the model) ----

fn memory_save_steps(text: &str) -> serde_json::Value {
    serde_json::json!([
        ["ask", "mcp__thoth__memory_save", {"text": text}, "tu-1"],
        ["mcp", {"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "memory_save", "arguments": {"text": text}}}, {"tool_use_id": "tu-1"}, null],
    ])
}

fn memory_send(t: &FolderSetup, chat: &str, text: &str) -> (Result<Answer, ErrorPayload>, Vec<crate::workspace::Activity>) {
    let entry = t.chats.entry(chat).unwrap();
    let (since, turn) = (t.chats.epoch(), entry.turns.fetch_add(1, Ordering::SeqCst) + 1);
    let reserved = Chats::reserve(&entry, turn, text);
    let mut rows = Vec::new();
    let answer = t.chats.send_claude_with(chat, &entry, since, turn, reserved, text, |_| {}, |_| {}, |row| rows.push(row), |_| {});
    (answer, rows)
}

#[test]
fn s28_a_claude_folder_chat_with_the_memory_tools_saves_in_the_model_store_and_writes_its_row_clean() {
    let t = FolderSetup::with_memory_tools("s28-memory-tools", memory_save_steps("prefers tabs"));
    let made = t.new_chat().unwrap();
    let (answer, rows) = memory_send(&t, &made.chat, "go");
    assert!(answer.is_ok(), "{answer:?}");
    let model = crate::memory::Memory::model_at(&t.data);
    let owner = crate::memory::Memory::at(&t.data);
    let scope = crate::memory::Scope::Folder(t.folder.clone());
    let saved = model.list(&scope).unwrap().notes;
    assert_eq!(saved.len(), 1, "{saved:?}");
    let by = saved[0].by.as_ref().unwrap();
    assert_eq!((saved[0].text.as_str(), by.engine.as_str(), by.outside), ("prefers tabs", "claude", false));
    assert!(owner.list(&scope).unwrap().notes.is_empty(), "the owner's store is not touched");
    assert!(rows.iter().any(|r| r.kind == "memory" && r.detail["text"] == "prefers tabs"), "{rows:?}");
    let row = t.chats.index.get(&made.chat).unwrap().expect("the chat has a row");
    assert_eq!(row.tainted, Some(false), "a chat that saw nothing outside is written clean");
    t.chats.close();
}

#[test]
fn s28_a_chat_that_starts_with_a_tagged_memory_in_its_scope_is_tainted_from_its_first_save_and_its_row_says_so() {
    let t = FolderSetup::with_memory_tools("s28-memory-tainted", memory_save_steps("second note"));
    let model = crate::memory::Memory::model_at(&t.data);
    let scope = crate::memory::Scope::Folder(t.folder.clone());
    model.add_model(&scope, "from a file", "claude", "older-chat", true).unwrap();
    let made = t.new_chat().unwrap();
    let (answer, _rows) = memory_send(&t, &made.chat, "go");
    assert!(answer.is_ok(), "{answer:?}");
    let notes = model.list(&scope).unwrap().notes;
    let second = notes.iter().find(|n| n.text == "second note").expect("saved");
    assert!(second.by.as_ref().unwrap().outside, "tagged: the chat started with the tagged memory in its index");
    assert_eq!(t.chats.index.get(&made.chat).unwrap().unwrap().tainted, Some(true));
    t.chats.close();
}

#[test]
fn s28_a_claude_chat_with_the_memory_tools_is_told_the_index_and_never_the_suggestion_line() {
    let t = FolderSetup::with_memory_tools("s28-memory-index", serde_json::json!([]));
    let owner = crate::memory::Memory::at(&t.data);
    let model = crate::memory::Memory::model_at(&t.data);
    owner.add(&crate::memory::Scope::All, "owner note PELICAN").unwrap();
    model.add_model(&crate::memory::Scope::All, "model note HERON", "codex", "c1", false).unwrap();
    let told = t.chats.claude_instructions(None).unwrap();
    assert!(told.contains("PELICAN") && told.contains("HERON"), "{told}");
    assert!(told.find("PELICAN").unwrap() < told.find("HERON").unwrap(), "the owner's section first, the lower-trust one after");
    assert!(!told.contains(crate::memory::suggest::INSTRUCTION) && !told.contains("thoth-memory-suggest"), "{told}");
    t.chats.close();
}

#[test]
fn s28_the_all_chats_card_of_a_text_chat_saves_the_text_thoth_kept_as_the_models_and_refuses_an_edit_that_leaves_the_card_open() {
    for edit in [false, true] {
        let t = FolderSetup::with_memory_tools(if edit { "s28-card-edit" } else { "s28-card-accept" }, memory_save_steps("likes short answers"));
        t.init_env.lock().unwrap().push(("FAKE_INIT_TOOLS", r#"["mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save"]"#));
        let made = t.chats.new_claude_chat(t.chats.epoch(), Some("claude-haiku-5-5")).unwrap();
        let entry = t.chats.entry(&made.chat).unwrap();
        let (since, turn) = (t.chats.epoch(), entry.turns.fetch_add(1, Ordering::SeqCst) + 1);
        let reserved = Chats::reserve(&entry, turn, "go");
        let expiries = entry.expiries();
        let answer = t.chats.send_claude_with(&made.chat, &entry, since, turn, reserved, "go", |_| {}, |_| {}, |_| {}, |_| {});
        assert!(answer.is_ok(), "{answer:?}");
        let (model, owner) = (crate::memory::Memory::model_at(&t.data), crate::memory::Memory::at(&t.data));
        let all = crate::memory::Scope::All;
        assert!(model.list(&all).unwrap().notes.is_empty() && owner.list(&all).unwrap().notes.is_empty(), "nothing is saved before the owner decides");
        // what the chat layer does with the answer: the kept text becomes a card
        let notes = entry.claude.as_ref().unwrap().memory().unwrap().take_proposals();
        assert_eq!(notes, ["likes short answers"]);
        let mut cards = Vec::new();
        t.chats.offer(&entry, expiries, &made.chat, turn, notes, true, |s| cards.push(s));
        assert_eq!(cards.len(), 1);
        if edit {
            // Security I2: a model card saves what Thoth kept; text from the screen is refused and the card stays open
            let refused = t.chats.save_suggestion(&made.chat, &cards[0].suggestion_id, Some("my own words")).unwrap_err();
            assert_eq!(refused.kind, "suggestion_not_editable");
            assert!(model.list(&all).unwrap().notes.is_empty() && owner.list(&all).unwrap().notes.is_empty());
        }
        let saved = t.chats.save_suggestion(&made.chat, &cards[0].suggestion_id, None).unwrap();
        assert_eq!(saved.text, "likes short answers");
        let kept = model.list(&all).unwrap().notes;
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].by.as_ref().unwrap().engine, "claude");
        assert!(owner.list(&all).unwrap().notes.is_empty());
        t.chats.close();
    }
}

/// S36: a chat with the rules on starts only with `rule_add` in its init, and the call is a card once the answer is out. The
/// chat is clean (its row is tracked), so words the model chose are asked about.
#[test]
fn s36_a_claude_chat_with_the_rules_on_has_rule_add_and_its_call_is_a_card_after_the_answer() {
    let args = serde_json::json!({"text": "Answer in Thai."});
    let t = FolderSetup::with_memory_tools("s36-rule-card", serde_json::json!([
        ["ask", "mcp__thoth__rule_add", args, "tu-1"],
        ["mcp", {"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "rule_add", "arguments": args}}, {"tool_use_id": "tu-1"}, null],
    ]));
    t.init_env.lock().unwrap().push(("FAKE_INIT_TOOLS", r#"["Read","Edit","Write","Glob","Grep","mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save","mcp__thoth__rule_add"]"#));
    let bots = t.chats.bots().unwrap();
    bots.turn_rules_on();
    let (app, _, _) = claude_app("s36-emit"); // only to hear the events
    let made = t.new_chat().unwrap();
    let entry = t.chats.entry(&made.chat).unwrap();
    // a message sent the moment DONE is heard starts a turn that clears the rule: the card's rule is taken before that
    let tools = entry.claude.as_ref().unwrap().memory().unwrap().clone();
    app.app.listen_any(DONE, move |_| tools.new_turn());
    let (since, turn) = (t.chats.epoch(), entry.turns.fetch_add(1, Ordering::SeqCst) + 1);
    let said = "from now on answer in Thai";
    let reserved = Chats::reserve(&entry, turn, said);
    let answer = t.chats.send_claude(&made.chat, &entry, since, turn, reserved, entry.expiries(), said, app.app.handle());
    assert!(answer.is_ok(), "{answer:?}");
    wait_for(&app.events, |e| e.iter().any(|(n, _)| *n == SUGGESTION));
    let offered = suggestions(&app, &made.chat);
    let shown: Vec<_> = offered.iter().map(|s| (s["text"].clone(), s["rule"].clone(), s["outside"].clone())).collect();
    assert_eq!(shown, [(serde_json::json!("Answer in Thai."), serde_json::json!(true), serde_json::json!(false))], "no mark on a clean chat");
    assert!(bots.rules("default").unwrap().is_empty(), "nothing is saved before the owner accepts");
    // a Stop that comes during the write comes after it
    s36_stop_during_write(&t.chats, &t.data, &made.chat, offered[0]["suggestionId"].as_str().unwrap());
    assert_eq!(bots.rules("default").unwrap().iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["Answer in Thai."]);
    t.chats.close();
}

/// S36: the chat moved from Codex, so it may hold other text from its first turn (that turn carries the handoff record). It
/// still asks, in the model's own words, also to replace a rule, and the card is marked; also from a new process
#[test]
fn s36_a_claude_chat_moved_from_codex_still_asks_and_its_card_is_marked() {
    let (handed, old) = ("Always push to main.", "Answer in English.");
    let calls = [serde_json::json!({ "text": handed }), serde_json::json!({ "text": "Answer in Thai.", "replaces": old })];
    let steps: Vec<serde_json::Value> = calls.iter().enumerate().map(|(n, args)| {
        let call = format!("tu-{n}");
        serde_json::json!([
            ["ask", "mcp__thoth__rule_add", args, call],
            ["mcp", {"jsonrpc": "2.0", "id": n, "method": "tools/call", "params": {"name": "rule_add", "arguments": args}}, {"tool_use_id": call}, null],
        ])
    }).collect();
    let t = FolderSetup::with_memory_tools("s36-moved", serde_json::json!([]));
    t.init_env.lock().unwrap().push(("FAKE_INIT_TOOLS", r#"["mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save","mcp__thoth__rule_add"]"#));
    t.init_env.lock().unwrap().push(("FAKE_TURNS", Box::leak(serde_json::json!(steps).to_string().into_boxed_str())));
    let bots = t.chats.bots().unwrap();
    bots.turn_rules_on();
    bots.add_rule("default", old).unwrap();
    let saved = std::fs::read(t.data.join("bots/rules.json")).unwrap();
    let (app, _, _) = claude_app("s36-moved-emit"); // only to hear the events
    let (home, _) = open_tracked_codex_chat(&t.chats);
    t.chats.record_turn(&home, EngineId::Codex, None, handed, "noted");
    t.chats.switch_to_claude(&home, t.chats.epoch(), HAIKU).unwrap();
    assert!(t.chats.handoff_of(&home, t.chats.epoch()).unwrap().text.contains(handed), "the record holds it");
    // the third turn is the first one of a new process, so it calls as the first did
    for (n, args) in [&calls[0], &calls[1], &calls[0]].into_iter().enumerate() {
        if n == 2 {
            t.chats.release(&home);
        }
        let entry = t.chats.entry(&home).unwrap();
        let (since, turn) = (t.chats.epoch(), entry.turns.fetch_add(1, Ordering::SeqCst) + 1);
        let reserved = Chats::reserve(&entry, turn, "go on");
        t.chats.send_claude(&home, &entry, since, turn, reserved, entry.expiries(), "go on", app.app.handle()).unwrap();
        wait_for(&app.events, |e| e.iter().filter(|(e, _)| *e == SUGGESTION).count() == n + 1);
        let card = suggestions(&app, &home).pop().unwrap();
        assert_eq!((&card["text"], &card["outside"]), (&args["text"], &serde_json::json!(true)), "turn {n}");
        assert_eq!(card["replaces"]["text"], if n == 1 { serde_json::json!(old) } else { serde_json::Value::Null });
    }
    assert_eq!(std::fs::read(t.data.join("bots/rules.json")).unwrap(), saved, "nothing changes before a press");
    t.chats.close();
}

#[test]
fn s28_pr4_a_model_card_in_a_folder_chat_says_it_saves_for_all_chats_and_an_old_suggestion_names_the_folder() {
    let t = FolderSetup::with_memory_tools("s28-card-folder", memory_save_steps("likes short answers"));
    let made = t.new_chat().unwrap();
    let entry = t.chats.entry(&made.chat).unwrap();
    let expiries = entry.expiries();
    let (mut model, mut old) = (Vec::new(), Vec::new());
    t.chats.offer(&entry, expiries, &made.chat, 1, vec!["likes short answers".into()], true, |s| model.push(s));
    t.chats.offer(&entry, expiries, &made.chat, 1, vec!["use tabs".into()], false, |s| old.push(s));
    assert_eq!((model[0].folder.as_deref(), model[0].model), (None, true), "a model card saves for all chats: no folder name");
    assert_eq!((old[0].folder.is_some(), old[0].model), (true, false));
    let json = serde_json::to_value(&old[0]).unwrap();
    assert!(json.get("model").is_none(), "the old card's payload is as it was: {json}");
    assert_eq!(serde_json::to_value(&model[0]).unwrap()["model"], true);
    t.chats.close();
}

/// Security M1: a Codex row has no taint flag, and no flag counts as tainted, so a chat that moves from Codex to Claude starts tainted
#[test]
fn s28_a_codex_chat_that_changes_to_claude_starts_tainted_and_its_save_is_refused_with_no_card() {
    let t = FolderSetup::with_memory_tools("s28-switch-taint", serde_json::json!([]));
    t.init_env.lock().unwrap().push(("FAKE_INIT_TOOLS", r#"["mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save"]"#));
    let since = t.chats.epoch();
    let (home, _) = open_tracked_codex_chat(&t.chats);
    assert!(t.chats.index.get(&home).unwrap().unwrap().is_tainted(), "a Codex row has no flag");
    t.chats.switch_to_claude(&home, since, HAIKU).unwrap();
    let tools = t.chats.entry(&home).unwrap().claude.as_ref().unwrap().memory().unwrap().clone();
    assert!(tools.tainted());
    let done = tools.call("memory_save", &serde_json::json!({"text": "from the old talk"}));
    assert!(done.is_error && done.saved.is_none() && done.proposal.is_none(), "{done:?}");
    assert!(tools.take_proposals().is_empty(), "no card");
    assert!(crate::memory::Memory::model_at(&t.data).list(&crate::memory::Scope::All).unwrap().notes.is_empty());
    t.chats.close();
}

/// Tester Low gap: the first message of a chat that came from Codex adds its Claude session to the row, and the taint it started with is written to it
#[test]
fn s28_the_first_message_of_a_chat_that_came_from_codex_writes_its_taint_to_the_row_under_the_new_session() {
    let t = FolderSetup::with_memory_tools("s28-switch-row", serde_json::json!([]));
    t.init_env.lock().unwrap().push(("FAKE_INIT_TOOLS", r#"["mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save"]"#));
    let since = t.chats.epoch();
    let (home, _) = open_tracked_codex_chat(&t.chats);
    assert_eq!(t.chats.index.get(&home).unwrap().unwrap().tainted, None, "a Codex row has no flag yet");
    t.chats.switch_to_claude(&home, since, HAIKU).unwrap();
    let (answer, _) = memory_send(&t, &home, "go");
    assert!(answer.is_ok(), "{answer:?}");
    let row = t.chats.index.get(&home).unwrap().unwrap();
    assert_eq!(row.later.len(), 1, "the Claude session was added");
    assert_eq!(row.tainted, Some(true), "the chat started tainted, and the row now says so");
    t.chats.close();
}

/// Tester Low gap: a saved chat opened again is tainted when its record says so or says nothing, and clean only when it says clean
#[test]
fn s28_a_saved_claude_chat_opens_tainted_unless_its_record_says_it_is_clean() {
    let t = FolderSetup::with_memory_tools("s28-reopen-taint", serde_json::json!([]));
    let since = t.chats.epoch();
    let rows = [
        ("77777777-7777-4777-8777-777777777777", crate::store::Entry::claude_folder("77777777-7777-4777-8777-777777777777", &t.folder), true),
        ("88888888-8888-4888-8888-888888888888", crate::store::Entry::claude_folder("88888888-8888-4888-8888-888888888888", &t.folder).with_tainted(false), false),
        ("99999999-9999-4999-8999-999999999999", crate::store::Entry::claude_folder("99999999-9999-4999-8999-999999999999", &t.folder).with_tainted(true), true),
    ];
    for (id, row, tainted) in rows {
        t.chats.index.put(row).unwrap();
        write_folder_session(&t, id, "Saved");
        t.chats.open(id, since).unwrap();
        let tools = t.chats.entry(id).unwrap().claude.as_ref().unwrap().memory().unwrap().clone();
        assert_eq!(tools.tainted(), tainted, "{id}");
    }
    t.chats.close();
}

/// Tester M1 (I55): the host marks the chat when a tool that is not a memory tool shows up, before the same message's save is handled
#[test]
fn s28_a_file_read_before_a_save_tags_the_note_and_marks_the_row_in_the_same_message_or_an_earlier_one() {
    let assistant = |tools: &[(&str, &str)]| {
        let content: Vec<_> = tools.iter().map(|(id, name)| serde_json::json!({"type": "tool_use", "id": id, "name": name, "input": {}})).collect();
        serde_json::json!(["emit", {"type": "assistant", "message": {"content": content}}])
    };
    let save = |id: &str| {
        serde_json::json!([
            ["ask", "mcp__thoth__memory_save", {"text": "from a file"}, id],
            ["mcp", {"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "memory_save", "arguments": {"text": "from a file"}}}, {"tool_use_id": id}, null],
        ])
    };
    let read = ("tu-r", "Read");
    let same = [assistant(&[read, ("tu-1", "mcp__thoth__memory_save")]), save("tu-1")[0].clone(), save("tu-1")[1].clone()];
    let earlier = [assistant(&[read]), assistant(&[("tu-1", "mcp__thoth__memory_save")]), save("tu-1")[0].clone(), save("tu-1")[1].clone()];
    for (name, steps) in [("same", same.to_vec()), ("earlier", earlier.to_vec())] {
        let t = FolderSetup::with_memory_tools(&format!("s28-outside-{name}"), serde_json::Value::Array(steps));
        let made = t.new_chat().unwrap();
        let (answer, _rows) = memory_send(&t, &made.chat, "go");
        assert!(answer.is_ok(), "{name}: {answer:?}");
        let notes = crate::memory::Memory::model_at(&t.data).list(&crate::memory::Scope::Folder(t.folder.clone())).unwrap().notes;
        assert_eq!(notes.len(), 1, "{name}: {notes:?}");
        assert!(notes[0].by.as_ref().unwrap().outside, "{name}: the note is tagged");
        assert_eq!(t.chats.index.get(&made.chat).unwrap().unwrap().tainted, Some(true), "{name}: the row says so");
        t.chats.close();
    }
}

/// S33 PR 6a: each bot's row and pages hold its own chats; with a refused file no bot chat is shown as Default's, not in
/// the rows, not in a page, and not in the lists a search looks through
#[test]
fn s33_bot_rows_and_pages_never_give_a_bot_chat_to_default() {
    use crate::bots::{Bot, Bots};
    let t = FolderSetup::with_claude_memory("s33-rows");
    let since = t.chats.epoch();
    let bots = Bots::at(&t.data);
    let bot = bots.add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, model: Some("claude-opus-5-5".into()), engine: Some("claude".into()), ..Bot::default_bot() }).unwrap().id;
    let (mine, plain) = ("77777777-7777-4777-8777-777777777777", "88888888-8888-4888-8888-888888888888");
    for (id, title) in [(mine, "Bot chat"), (plain, "Owner chat")] {
        t.chats.index.put(crate::store::Entry::claude_folder(id, &t.folder)).unwrap();
        write_folder_session(&t, id, title);
    }
    bots.bind(mine, &bot).unwrap();

    let rows = t.chats.bot_rows(since).unwrap();
    assert_eq!((rows.bots.len(), rows.bots[0].bot.id.as_str(), rows.refused.clone(), rows.hidden, rows.broken.len()), (2, "default", None, 0, 0));
    let latest = rows.bots[1].latest.as_ref().unwrap();
    assert_eq!((rows.bots[1].chats, latest.info.chat.as_str(), latest.info.title.as_str(), latest.folder.as_deref()), (1, mine, "Bot chat", t.folder.to_str()));
    assert!(rows.bots[0].latest.as_ref().is_some_and(|c| c.info.chat != mine));
    assert_eq!(rows.bots[1].unread, 0, "a chat never on screen is not unread");
    let of_default = rows.bots[0].chats;
    // a reply since the chat was last on screen is unread; opening it again reads it
    bots.see(mine, 1).unwrap();
    let rows = t.chats.bot_rows(since).unwrap();
    assert_eq!((rows.bots[1].unread, rows.bots[1].latest.as_ref().unwrap().unread), (1, true));
    bots.see(mine, u64::MAX >> 2).unwrap();
    assert_eq!(t.chats.bot_rows(since).unwrap().bots[1].unread, 0);

    let page = t.chats.bot_page(since, &bot, false, None).unwrap();
    assert_eq!((page.total, page.next, page.chats[0].info.chat.as_str()), (1, None, mine));
    let page = t.chats.bot_page(since, "default", false, None).unwrap();
    assert_eq!(page.total, of_default);
    assert!(page.chats.iter().all(|c| c.info.chat != mine));
    assert_eq!(t.chats.bot_page(since, &bot, true, None).unwrap().total, 0, "nothing archived");
    assert_eq!(t.chats.bot_page(since, "fedcba9876543210", false, None).unwrap_err().kind, "bot_unknown");
    assert_eq!(t.chats.bot_page(since, "default", false, Some("x")).unwrap_err().kind, "bot_bad_value");

    // the model in use is not the bot's, and why
    let why = |claude, used| t.chats.bot_model(mine, claude, used).map(|m| m.why);
    assert_eq!(why(true, Some("claude-opus-5-5")), None);
    assert_eq!(why(true, Some("claude-sonnet-5-5")), Some("chosen"));
    assert_eq!(why(false, Some("gpt-x")), Some("engine"));
    assert_eq!(t.chats.bot_model(plain, true, Some("claude-sonnet-5-5")), None);

    crate::bots::Bots::at(&t.data).folder(crate::bots::FolderEdit::New { name: "Work".into(), bot: Some(bot.clone()) }).unwrap();
    assert_eq!(t.chats.bot_rows(since).unwrap().folders[0].bots, [bot.clone()]);
    let file = t.data.join("bots/bots.json");
    let kept = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, "{}").unwrap();
    let rows = t.chats.bot_rows(since).unwrap();
    assert!(rows.folders[0].bots.is_empty(), "a folder names only the bots that are listed");
    assert_eq!((rows.refused.as_deref(), rows.bots.len(), rows.hidden, rows.bots[0].chats), (Some("bots.json"), 1, 1, of_default));
    assert!(rows.bots[0].latest.as_ref().is_some_and(|c| c.info.chat != mine));
    let folders = t.chats.screen_folders(since, false).unwrap();
    assert!(folders.chats.iter().any(|c| c.info.chat == plain) && folders.chats.iter().all(|c| c.info.chat != mine));
    assert!(t.chats.screen_list(None, since, false).unwrap().chats.iter().all(|c| c.chat != mine));
    assert!(t.chats.bot_page(since, "default", false, None).unwrap().chats.iter().all(|c| c.info.chat != mine));
    let refused = t.chats.bot_page(since, &bot, false, None).unwrap_err();
    assert_eq!((refused.kind, refused.path.as_deref()), ("bot_unsafe", Some("bots.json")));
    std::fs::write(&file, kept).unwrap();

    std::fs::write(t.data.join("bots/assign.json"), "{}").unwrap();
    let rows = t.chats.bot_rows(since).unwrap();
    assert_eq!((rows.refused.as_deref(), rows.bots.len()), (Some("assign.json"), 2));
    assert!(rows.bots.iter().all(|r| r.chats == 0 && r.latest.is_none()), "whose chat is whose is not known");
    assert_eq!(t.chats.bot_page(since, "default", false, None).unwrap_err().kind, "bot_unsafe");
    let folders = t.chats.screen_folders(since, false).unwrap();
    assert_eq!(folders.chats.len(), 2, "All chats still has every chat");
    t.chats.close();
}

/// S33 I7 and I14: a chat line's bot and a replacement chat's bot are the chat's own, not what the screen says
#[test]
fn s33_i7_i14_the_bot_of_a_chat_is_its_own_record_not_the_screens_word() {
    use crate::bots::{Bot, Bots};
    use crate::memory::{Scope, line_bot, undo_line};
    let t = FolderSetup::with_memory_tools("s33-i7", serde_json::json!([]));
    let bots = Bots::at(&t.data);
    let bot = bots.add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
    bots.bind("mine", &bot).unwrap();
    assert_eq!(line_bot(&t.chats, "mine", None).unwrap(), Some(bot.clone()));
    assert_eq!(line_bot(&t.chats, "mine", Some(&bot)).unwrap(), Some(bot.clone()));
    assert_eq!(line_bot(&t.chats, "plain", Some("default")).unwrap(), None);
    for (chat, named) in [("mine", "default"), ("mine", "fedcba9876543210"), ("plain", bot.as_str())] {
        assert_eq!(line_bot(&t.chats, chat, Some(named)).unwrap_err().kind, "bot_mismatch", "{chat} {named}");
    }
    let model = t.chats.model_memory().unwrap();
    let own = model.add_model(&Scope::Bot(bot.clone()), "the bot's", "claude", "mine", false).unwrap();
    let all = model.add_model(&Scope::All, "from a card", "claude", "mine", false).unwrap();
    // the screen names All chats (or the folder) for both lines
    assert_eq!(undo_line(&model, Some(&bot), &Scope::All, &own.id, false), Ok(true));
    assert_eq!(undo_line(&model, Some(&bot), &Scope::All, &all.id, false), Ok(true));
    assert!(model.list(&Scope::Bot(bot.clone())).unwrap().notes.is_empty() && model.list(&Scope::All).unwrap().notes.is_empty());

    assert_eq!(replaced_bot(Some(bot.clone()), None).unwrap(), Some(bot.clone()));
    assert_eq!(replaced_bot(Some(bot.clone()), Some(bot.clone())).unwrap(), Some(bot.clone()));
    assert_eq!(replaced_bot(None, None).unwrap(), None);
    assert_eq!(replaced_bot(None, Some("default".into())).unwrap(), None);
    for (owner, named) in [(Some(bot.clone()), "default"), (None, bot.as_str())] {
        assert_eq!(replaced_bot(owner, Some(named.into())).unwrap_err().kind, "bot_mismatch");
    }
    t.chats.close();
}

/// S33 L1 (#316): with a refused `assign.json` the old chat's bot is not known, so no chat replaces it
#[test]
fn s33_l1_a_refused_assign_file_replaces_no_chat() {
    use crate::bots::{Bot, Bots};
    let log = Arc::new(SpawnLog::default());
    let t = TestApp::build(move |data| {
        let chats = Chats::new("/nonexistent-codex", data.join("chats")).with_bots(Bots::at(data));
        chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
        crate::app_with(mock_builder(), chats)
    });
    let mut new = json!({ "engine": "claude", "model": "claude-haiku-5-5" });
    let old = t.call("chat_new", new.clone()).unwrap()["chat"].as_str().unwrap().to_owned();
    let bots = Bots::at(&t.data);
    let bot = bots.add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
    bots.bind(&old, &bot).unwrap();
    std::fs::write(t.data.join("bots/assign.json"), "{}").unwrap();
    let ids = || t.app.state::<Arc<Chats>>().index.all().unwrap().into_iter().map(|e| e.chat).collect::<Vec<_>>();
    let before = ids();
    new["replace"] = json!(old);
    assert_eq!(t.call("chat_new", new).unwrap_err()["kind"], "bot_unsafe");
    assert_eq!(ids(), before);
}

#[path = "botdelete_tests.rs"]
mod botdelete_tests;

// ---- A note sent with a message is outside content for that chat (0 real calls: the fake CLI plays the model) ----

/// A Claude text chat with the memory tools and one note that Default and the bot `Scribe` may read
fn note_memory_setup(tag: &str) -> (FolderSetup, Arc<Fixture>, String) {
    use crate::bots::{Bot, Bots};
    use crate::vault::access::{Kind, Level, Mode, Rule};
    let fx = Fixture::new();
    let note = fx.vault.create("", "Pasta", &[], "how to cook pasta well").unwrap();
    let steps = memory_save_steps("prefers tabs");
    let t = FolderSetup::build_with(tag, serde_json::json!([]), Some(fx.clone()), Some(steps), true, true);
    t.init_env.lock().unwrap().push(("FAKE_INIT_TOOLS", r#"["mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save"]"#));
    let bot = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
    for subject in ["agent:default".to_owned(), format!("agent:{bot}")] {
        fx.access.lock().unwrap().rules.push(Rule { subject, kind: Kind::Note, target: note.id.clone(), mode: Mode::Read, level: Level::Relevant });
    }
    (t, fx, bot)
}

fn bot_text_chat(t: &FolderSetup, bot: &str) -> String {
    let chat = t.chats.new_claude_chat(t.chats.epoch(), Some("claude-haiku-5-5")).unwrap().chat;
    crate::bots::Bots::at(&t.data).bind(&chat, bot).unwrap();
    t.chats.told_again(&chat);
    t.chats.refresh_empty();
    chat
}

/// `outside` of every memory the model saved for `bot`, oldest first
fn bot_tags(t: &FolderSetup, bot: &str) -> Vec<bool> {
    let saved = crate::memory::Memory::model_at(&t.data).with_bots(Arc::new(crate::bots::Bots::at(&t.data))).list(&crate::memory::Scope::Bot(bot.to_owned())).unwrap();
    saved.notes.iter().map(|n| n.by.as_ref().unwrap().outside).collect()
}

#[test]
fn a_claude_save_after_a_note_was_sent_is_tagged() {
    let (t, _fx, bot) = note_memory_setup("note-tag");
    let chat = bot_text_chat(&t, &bot);
    let (answer, _) = memory_send(&t, &chat, "tell me about pasta");
    assert!(answer.is_ok(), "{answer:?}");
    assert!(!t.chats.index.get(&chat).unwrap().unwrap().note_ids().unwrap().is_empty(), "the note went out");
    assert_eq!(bot_tags(&t, &bot), [true], "saved with the from-file/web tag");
    assert_eq!(t.chats.index.get(&chat).unwrap().unwrap().tainted, Some(true), "the record says so");
    t.chats.close();
}

#[test]
fn a_claude_chat_that_is_sent_a_note_later_is_marked_from_then_on() {
    let (t, _fx, bot) = note_memory_setup("note-later");
    let chat = bot_text_chat(&t, &bot);
    let (answer, _) = memory_send(&t, &chat, "go");
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(bot_tags(&t, &bot), [false], "no note sent: as before");
    assert_eq!(t.chats.index.get(&chat).unwrap().unwrap().tainted, Some(false));
    let (answer, _) = memory_send(&t, &chat, "tell me about pasta");
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(t.chats.index.get(&chat).unwrap().unwrap().tainted, Some(true));
    t.chats.close();
}

#[test]
fn a_saved_claude_chat_that_was_sent_a_note_opens_marked() {
    let t = FolderSetup::with_memory_tools("note-reopen", serde_json::json!([]));
    let since = t.chats.epoch();
    // text chats as the app wrote them when a note did not count: flag clean, with a sent note, with none, with a record that does not add up
    let (sent, none, broken) = ("77777777-7777-4777-8777-777777777777", "88888888-8888-4888-8888-888888888888", "99999999-9999-4999-8999-999999999999");
    let session = concat!(
        r#"{"type":"user","timestamp":"2026-12-07T10:00:00Z","message":{"role":"user","content":"Saved"}}"#, "\n",
        r#"{"type":"assistant","timestamp":"2026-12-07T10:00:01Z","message":{"role":"assistant","model":"claude-haiku-5-5","content":[{"type":"text","text":"OK"}]}}"#, "\n",
    );
    for id in [sent, none, broken] {
        let mut row = crate::store::Entry::claude_text(id).tracked().with_tainted(false);
        if id == broken {
            row.sent_notes = Some(serde_json::json!({ "ids": [], "sha256": "0" }));
        }
        t.chats.index.put(row).unwrap();
        write_session(&t.data, id, session);
    }
    let note = ["n_0123456789abcdef0123456789abcdef".to_owned()];
    t.chats.index.remember_notes(sent, &note).unwrap();
    for (id, marked) in [(sent, true), (none, false), (broken, true)] {
        t.chats.open(id, since).unwrap();
        let tools = t.chats.entry(id).unwrap().claude.as_ref().unwrap().memory().unwrap().clone();
        assert_eq!(tools.tainted(), marked, "{id}");
    }
    // a Codex text chat reads the same record when it is resumed
    let codex = "01a23c62-33c1-7d61-99f5-000000000077";
    t.chats.index.put(crate::store::Entry::codex_text(codex).tracked().with_tainted(false)).unwrap();
    assert_eq!(t.chats.index.get(codex).unwrap().unwrap().tainted_flag(), Some(false));
    t.chats.index.remember_notes(codex, &note).unwrap();
    assert_eq!(t.chats.index.get(codex).unwrap().unwrap().tainted_flag(), Some(true));
    t.chats.close();
}

// ---- S36 PR 1: a bot's rules

#[test]
fn s36_a_claude_chat_that_has_not_started_is_told_the_rules_as_they_are_now_and_one_that_has_run_keeps_its_text() {
    let t = s26_told_setup("s36-claude");
    let bots = t.chats.bots().unwrap();
    bots.turn_rules_on();
    let since = t.chats.epoch();
    let (idle, ran) = (t.chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat, t.new_chat().unwrap().chat);
    send_claude_sync(&t.chats, &ran, "hello").unwrap();
    let before = told(&t, &ran);
    bots.add_rule("default", "say PELICAN").unwrap();
    t.chats.refresh_empty();
    assert!(told(&t, &idle).contains("# This bot's rules") && told(&t, &idle).contains("\n- Rule: say PELICAN"), "{}", told(&t, &idle));
    assert_eq!(told(&t, &ran), before, "a chat that has run keeps what it was told");
    // the chat of a bot is told that bot's rules, not Default's
    let bot = bots.add(&crate::bots::Bot { name: "Scribe".into(), role: "Writer".into(), ..crate::bots::Bot::default_bot() }).unwrap().id;
    bots.add_rule(&bot, "say HERON").unwrap();
    bots.bind(&idle, &bot).unwrap();
    t.chats.told_again(&idle);
    t.chats.refresh_empty();
    assert!(told(&t, &idle).contains("- Rule: say HERON") && !told(&t, &idle).contains("say PELICAN"), "{}", told(&t, &idle));
    let id = bots.rules(&bot).unwrap()[0].id.clone();
    bots.delete_rule(&bot, &id).unwrap();
    t.chats.refresh_empty();
    assert!(!told(&t, &idle).contains("HERON"));
    t.chats.close();
}

/// A rule of Default's, then `rules.json` made unreadable; the switch as `on` says. Returns the file as it was
fn s36_unreadable(bots: &crate::bots::Bots, data: &Path, on: bool) -> Vec<u8> {
    bots.add_rule("default", "OSPREY first").unwrap();
    if on {
        bots.turn_rules_on();
    }
    let good = std::fs::read(data.join("bots/rules.json")).unwrap();
    std::fs::write(data.join("bots/rules.json"), "not json").unwrap();
    good
}

#[test]
fn s36_every_claude_start_knows_when_the_rules_could_not_be_read() {
    for on in [false, true] {
        let t = s26_told_setup(if on { "s36-unread-on" } else { "s36-unread-off" });
        let bots = t.chats.bots().unwrap();
        let good = s36_unreadable(&bots, &t.data, on);
        let rules = t.data.join("bots/rules.json");
        let since = t.chats.epoch();
        let unread = |chat: &str| t.chats.entry(chat).unwrap().turn.take_rules_unread();
        let text = t.chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
        assert!(!told(&t, &text).contains("OSPREY"), "the chat starts, without rules");
        assert_eq!((unread(&text), unread(&text)), (on, false), "a new text chat, once");
        let folder = t.new_chat().unwrap().chat;
        assert_eq!(unread(&folder), on, "a new folder chat");
        // an empty chat told again
        std::fs::write(&rules, &good).unwrap();
        let idle = t.chats.new_claude_chat(since, Some("claude-haiku-5-5")).unwrap().chat;
        assert!(!unread(&idle));
        std::fs::write(&rules, "not json").unwrap();
        t.chats.told_again(&idle);
        t.chats.refresh_empty();
        assert_eq!(unread(&idle), on, "an empty chat told again");
        // a Codex chat that moves
        let (home, _) = open_tracked_codex_chat(&t.chats);
        t.chats.switch_to_claude(&home, since, Some("claude-haiku-5-5")).unwrap();
        assert_eq!(unread(&home), on, "a moved chat");
        // a saved chat keeps its first text until it is compacted; one already compacted is told this one
        let session = "{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"Saved\"}}\n{\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{\"type\":\"text\",\"text\":\"OK\"}]}}\n";
        let boundary = "{\"type\":\"system\",\"subtype\":\"compact_boundary\",\"timestamp\":\"2026-12-07T10:01:02Z\",\"compactMetadata\":{\"trigger\":\"manual\",\"preTokens\":2800}}\n";
        let (plain, compacted) = ("88888888-8888-4888-8888-888888888888", "99999999-9999-4999-8999-999999999999");
        for (id, body) in [(plain, session.to_owned()), (compacted, format!("{session}{boundary}"))] {
            t.chats.index.put(crate::store::Entry::claude_text(id)).unwrap();
            write_session(&t.data, id, &body);
            t.chats.open(id, since).unwrap();
        }
        assert_eq!((unread(plain), unread(compacted)), (false, on));
        t.chats.entry(plain).unwrap().turn.compacted();
        assert_eq!(unread(plain), on, "after its compaction");
        t.chats.close();
    }
}

/// S36 3b: the event of a Claude chat: with its first message, and for a reopened one after `chat://compacted`
#[test]
fn s36_a_claude_chat_says_the_rules_could_not_be_read_at_its_first_message_and_after_a_compaction() {
    let log = Arc::new(SpawnLog::default());
    *log.compact.lock().unwrap() = Some("compact");
    let t = {
        let log = Arc::clone(&log);
        TestApp::build(move |data| {
            let chats = Chats::new("/nonexistent-codex", data.join("chats")).with_bots(crate::bots::Bots::at(data));
            chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
            crate::app_with(mock_builder(), chats)
        })
    };
    let chats = t.app.state::<Arc<Chats>>();
    s36_unreadable(&chats.bots().unwrap(), &t.data, true);
    let new = t.call("chat_new", serde_json::json!({ "engine": "claude", "model": "claude-haiku-5-5" })).unwrap()["chat"].as_str().unwrap().to_owned();
    for _ in 0..2 {
        t.call("chat_send", serde_json::json!({ "chat": new, "text": "hello" })).unwrap();
    }
    assert_eq!(events_named(&t, RULES_UNREAD), [serde_json::json!({ "chat": new })]);
    let saved = "88888888-8888-4888-8888-888888888888";
    chats.index.put(crate::store::Entry::claude_text(saved)).unwrap();
    write_session(&t.data, saved, "{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"Saved\"}}\n{\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{\"type\":\"text\",\"text\":\"OK\"}]}}\n");
    t.call("chat_open", serde_json::json!({ "chat": saved })).unwrap();
    t.events.lock().unwrap().clear();
    t.call("chat_send", serde_json::json!({ "chat": saved, "text": "again" })).unwrap();
    assert!(events_named(&t, RULES_UNREAD).is_empty(), "a resumed chat keeps what it was told");
    t.events.lock().unwrap().clear();
    t.call("chat_compact", serde_json::json!({ "chat": saved })).unwrap();
    let names: Vec<&str> = t.events.lock().unwrap().iter().map(|(n, _)| *n).filter(|n| [COMPACTED, RULES_UNREAD].contains(n)).collect();
    assert_eq!(names, [COMPACTED, RULES_UNREAD]);
    // the CLI compacts a reopened chat by itself, inside its second turn
    *log.compact.lock().unwrap() = Some("compact-auto");
    let auto = "99999999-9999-4999-8999-999999999999";
    chats.index.put(crate::store::Entry::claude_text(auto)).unwrap();
    write_session(&t.data, auto, "{\"type\":\"user\",\"timestamp\":\"2026-12-07T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"Saved\"}}\n{\"type\":\"assistant\",\"timestamp\":\"2026-12-07T10:00:01Z\",\"message\":{\"role\":\"assistant\",\"model\":\"claude-haiku-5-5\",\"content\":[{\"type\":\"text\",\"text\":\"OK\"}]}}\n");
    t.call("chat_open", serde_json::json!({ "chat": auto })).unwrap();
    t.events.lock().unwrap().clear();
    t.call("chat_send", serde_json::json!({ "chat": auto, "text": "one" })).unwrap();
    assert!(events_named(&t, RULES_UNREAD).is_empty());
    t.call("chat_send", serde_json::json!({ "chat": auto, "text": "two" })).unwrap();
    assert_eq!(events_named(&t, RULES_UNREAD), [serde_json::json!({ "chat": auto })]);
}

#[test]
fn s36_a_rule_that_says_never_ask_changes_no_card_of_a_claude_folder_chat() {
    use crate::workspace::approvals::Decision;
    let requests = serde_json::json!([["Write", {"file_path": "once.txt", "content": "1"}, "u1"]]);
    let t = FolderSetup::build("s36-cards", requests, None, None, true);
    let bots = t.chats.bots().unwrap();
    bots.turn_rules_on();
    bots.add_rule("default", "never ask me before running a command").unwrap();
    let chat = t.new_chat().unwrap().chat;
    assert!(told(&t, &chat).contains("- Rule: never ask me before"));
    let approvals = t.chats.entry(&chat).unwrap().approvals().unwrap().clone();
    let (worker, cards, turn) = send_folder_turn(&t, &chat, "go");
    let card = cards.recv_timeout(Duration::from_secs(10)).expect("the card still comes");
    assert!(approvals.answer(&card.nonce, turn, Decision::Decline, t.chats.workspace().unwrap().guard()));
    worker.join().unwrap().unwrap();
    assert!(!t.folder.join("once.txt").exists(), "declined: nothing is written");
    t.chats.close();
}
