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
fn signed_out_hub_opens_a_checked_thread_but_never_starts_a_turn() {
    let fake = HubFake::new("signed_out", (0, 0), &[]);
    let data = Data::new();
    let hub = hub(&fake, &data);
    let chat = hub.new_chat(SHORT).unwrap();
    assert_eq!(chat.send("unsent", SHORT, |_| {}), Err(CodexError::NotSignedIn));
    assert!(!fake.methods().contains(&"turn/start".into()));
}

#[test]
fn a_checked_thread_is_ready_before_the_account_reply_and_sends_share_the_success() {
    let fake = HubFake::new("slow_account", (0, 0), &[]);
    let data = Data::new();
    let hub = hub(&fake, &data);
    let chat = hub.new_chat(SHORT).unwrap();
    assert!(!fake.methods().contains(&"account/read".into()));
    std::thread::scope(|scope| {
        let background = scope.spawn(|| chat.proc.check_account(Instant::now() + SHORT));
        fake.wait_for_method("account/read");
        chat.send("hello", SHORT, |_| {}).unwrap();
        background.join().unwrap().unwrap();
    });
    let methods = fake.methods();
    assert_eq!(methods.iter().filter(|m| *m == "account/read").count(), 1);
    assert!(methods.iter().position(|m| m == "account/read") < methods.iter().position(|m| m == "turn/start"));
}

#[test]
fn stop_during_the_first_account_check_returns_the_unsent_message() {
    let fake = HubFake::new("slow_account", (0, 0), &[]);
    let data = Data::new();
    let hub = hub(&fake, &data);
    let chat = hub.new_chat(SHORT).unwrap();
    std::thread::scope(|scope| {
        let send = scope.spawn(|| chat.send("unsent", SHORT, |_| {}));
        let until = Instant::now() + SHORT;
        while !fake.methods().contains(&"account/read".into()) {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
        chat.stop();
        assert_eq!(send.join().unwrap(), Err(CodexError::NotSent));
    });
    assert!(!fake.methods().contains(&"turn/start".into()));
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
