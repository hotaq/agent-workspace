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
fn s36_a_steer_counts_as_typed_only_once_codex_shows_it_in_the_turn_and_only_until_the_turn_ends() {
    let (fake, data) = (HubFake::new("ok", (0, 0), &[]), Data::new());
    let hub = hub(&fake, &data);
    let chat = Arc::new(hub.new_chat(SHORT).unwrap());
    let turn = { let c = chat.clone(); std::thread::spawn(move || c.send_turn(1, "stay a moment", SHORT, |_| {})) };
    let until = Instant::now() + SHORT;
    while !chat.running() || chat.turns.state.lock().unwrap().id.is_none() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    let typed = |text: &str| chat.turns.who_cell().was_typed(text);
    assert!(chat.steer(2, "for another turn", SHORT).is_err());
    // the caller stops waiting before Codex shows it: the message goes back to the owner, also when it is shown later
    assert!(chat.steer(1, "tardy and given up", Duration::from_millis(300)).is_err());
    let late = { let c = chat.clone(); std::thread::spawn(move || c.steer(1, "tardy but awaited", SHORT)) };
    let until = Instant::now() + SHORT;
    while !chat.turns.state.lock().unwrap().steering.values().any(|t| t == "tardy but awaited") {
        assert!(Instant::now() < until, "the steer is on its way");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!typed("tardy but awaited"), "taken by Codex is not yet typed");
    chat.steer(1, "and this", SHORT).unwrap();
    late.join().unwrap().unwrap();
    assert!(typed("and this") && typed("tardy but awaited"));
    assert!(!typed("tardy and given up") && !typed("for another turn"));
    chat.stop();
    drop(turn.join().unwrap());
    assert!(!typed("and this"), "dropped when the turn ends");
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

// ---- S28 PR 3: the memory tools in a Codex text chat (0 real calls: the fake plays the model, FAKE_MODE memory) ----

fn memory_link(data: &Data) -> MemoryLink {
    MemoryLink {
        rules: None,
        owner: Arc::new(crate::memory::Memory::at(&data.0)),
        model: Arc::new(crate::memory::Memory::model_at(&data.0)),
        index: Arc::new(crate::store::ChatIndex::at(&data.0)),
    }
}

fn memory_hub(fake: &HubFake, data: &Data, link: &MemoryLink) -> Hub {
    let folder = app_folder(&data.chats()).unwrap();
    Hub::open_with(&fake.program(), &folder, SHORT, &StartHandle::default(), Some(link.clone())).unwrap().with_index(link.index.clone())
}

fn tool_call(id: u64, call: &str, tool: &str, args: Value) -> Value {
    json!({ "id": id, "method": "item/tool/call", "params": { "arguments": args, "callId": call, "namespace": null, "threadId": "$THREAD", "tool": tool, "turnId": "$TURN" } })
}

fn item_event(method: &str, item: Value) -> Value {
    json!({ "method": method, "params": { "threadId": "$THREAD", "turnId": "$TURN", "item": item } })
}

/// A turn of `chat` in which the fake sends `steps` first; the app's answers to the requests among them, by request id
fn memory_turn(fake: &HubFake, chat: &Conversation, steps: Vec<Value>) -> HashMap<u64, Value> {
    let asked: Vec<u64> = steps.iter().filter(|s| s["method"] == "item/tool/call").map(|s| s["id"].as_u64().unwrap()).collect();
    fake.script(&Value::Array(steps));
    chat.send("say:ok", SHORT, |_| {}).unwrap();
    let until = Instant::now() + SHORT;
    loop {
        let got: HashMap<u64, Value> = fake.lines("replies").into_iter().map(|r| (r["id"].as_u64().unwrap(), r)).collect();
        if asked.iter().all(|id| got.contains_key(id)) {
            return got;
        }
        assert!(Instant::now() < until, "the app answered {:?} of {asked:?}", got.keys());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `(success, text)` of an answer that is a result; `None` for a JSON-RPC error
fn tool_result(reply: &Value) -> Option<(bool, String)> {
    let r = reply.get("result")?;
    assert_eq!(r["contentItems"].as_array().map(Vec::len), Some(1), "{reply}");
    assert_eq!(r["contentItems"][0]["type"], "inputText");
    Some((r["success"].as_bool().unwrap(), r["contentItems"][0]["text"].as_str().unwrap().to_owned()))
}

fn is_error(reply: &Value) -> bool {
    reply.get("error").is_some() && reply.get("result").is_none()
}

#[test]
fn a_hub_with_the_memory_tools_declares_them_with_the_thread_and_a_plain_hub_is_what_it_was() {
    // the switch off (no link): nothing of the tools is sent, and the old suggestion line is
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let plain = hub(&fake, &data);
    plain.new_chat(SHORT).unwrap();
    assert_eq!(fake.lines("inits"), [initialize_params()], "no capabilities");
    let started = fake.lines("startparams");
    assert_eq!(started.len(), 1);
    assert!(started[0].get("dynamicTools").is_none());
    assert!(started[0]["developerInstructions"].as_str().unwrap().contains(crate::memory::suggest::INSTRUCTION));
    // the switch on: the experimental API (dynamicTools needs it), the three tools, the index and no suggestion line
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let link = memory_link(&data);
    link.owner.add(&crate::memory::Scope::All, "owner note PELICAN").unwrap();
    let hub = memory_hub(&fake, &data, &link);
    hub.new_chat(SHORT).unwrap();
    assert_eq!(fake.lines("inits"), [json!({ "clientInfo": initialize_params()["clientInfo"], "capabilities": { "experimentalApi": true } })]);
    let started = fake.lines("startparams");
    let tools = started[0]["dynamicTools"].as_array().unwrap();
    assert_eq!(tools.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), crate::memory::tools::NAMES);
    assert!(tools.iter().all(|t| t["type"] == "function" && t["inputSchema"]["additionalProperties"] == false));
    let told = started[0]["developerInstructions"].as_str().unwrap();
    assert!(told.contains("PELICAN") && !told.contains(crate::memory::suggest::INSTRUCTION) && !told.contains("thoth-memory-suggest"), "{told}");
    // the rest of the settings are the text-only ones
    assert_eq!((started[0]["sandbox"].as_str(), started[0]["approvalPolicy"].as_str()), (Some("read-only"), Some("never")));
}

#[test]
fn a_new_chat_with_the_tools_writes_its_record_clean_and_its_save_is_a_card_with_nothing_saved() {
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let link = memory_link(&data);
    let hub = memory_hub(&fake, &data, &link);
    let chat = hub.new_chat(SHORT).unwrap();
    assert_eq!(link.index.get(chat.thread_id()).unwrap().unwrap().tainted, Some(false), "a chat that saw nothing outside is written clean");
    let got = memory_turn(&fake, &chat, vec![tool_call(901, "c1", "memory_save", json!({ "text": "prefers tabs" }))]);
    let (success, text) = tool_result(&got[&901]).expect("answered");
    assert!(success && text.contains("proposed"), "{text}");
    let host = chat.turns().memory().unwrap();
    assert_eq!(host.chat().take_proposals(), ["prefers tabs"], "the text Thoth kept, for the owner's card");
    assert!(link.model.list(&crate::memory::Scope::All).unwrap().notes.is_empty() && link.owner.list(&crate::memory::Scope::All).unwrap().notes.is_empty());
}

#[test]
fn g1_g3_a_call_for_another_thread_turn_tool_or_namespace_is_a_json_rpc_error_and_never_reaches_the_store() {
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let link = memory_link(&data);
    let chat = memory_hub(&fake, &data, &link).new_chat(SHORT).unwrap();
    let mut other = tool_call(902, "c2", "memory_save", json!({ "text": "x" }));
    other["params"]["threadId"] = json!("01a23c62-33c1-7d61-99f5-20e3981d2012");
    let mut turn = tool_call(903, "c3", "memory_save", json!({ "text": "x" }));
    turn["params"]["turnId"] = json!("another-turn");
    let mut namespace = tool_call(904, "c4", "memory_save", json!({ "text": "x" }));
    namespace["params"]["namespace"] = json!("mcp__thoth");
    let mut no_call = tool_call(905, "", "memory_save", json!({ "text": "x" }));
    no_call["params"]["callId"] = json!("");
    let got = memory_turn(&fake, &chat, vec![
        other,
        turn,
        tool_call(906, "c6", "memory_delete", json!({})), // a tool that is not one of ours
        tool_call(907, "c7", "request_user_input", json!({})),
        namespace,
        no_call,
        tool_call(908, "c8", "memory_save", json!({ "text": "ok" })), // and then one that is fine: the chat still works
    ]);
    for id in [902, 903, 904, 905, 906, 907] {
        assert!(is_error(&got[&id]), "{id}: {}", got[&id]);
    }
    assert!(tool_result(&got[&908]).unwrap().0);
    assert_eq!(chat.turns().memory().unwrap().chat().take_proposals(), ["ok"], "only the good call reached the store");
}

#[test]
fn g1_a_chat_of_a_hub_without_the_tools_answers_every_call_with_an_error() {
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let chat = hub(&fake, &data).new_chat(SHORT).unwrap();
    let got = memory_turn(&fake, &chat, vec![tool_call(901, "c1", "memory_save", json!({ "text": "x" }))]);
    assert!(is_error(&got[&901]), "{}", got[&901]);
}

#[test]
fn g2_a_call_with_no_running_turn_or_after_a_stop_is_refused() {
    let data = Data::new();
    let host = memory_link(&data).host("th-1", None, Some(false), Arc::default());
    let call = |turn: &str, id: &str| json!({ "threadId": "th-1", "turnId": turn, "callId": id, "tool": "memory_read", "namespace": null, "arguments": { "ref": "a1234567" } });
    let turns = Turns::default();
    assert!(host.answer(&turns, "th-1", true, &call("t1", "c1")).is_none(), "no turn runs");
    {
        let mut t = turns.state.lock().unwrap();
        (t.running, t.sent, t.id) = (1, true, Some("t1".into()));
    }
    assert!(host.answer(&turns, "th-1", true, &call("t1", "c1")).is_some(), "the running turn");
    assert!(host.answer(&turns, "th-1", true, &call("t0", "c2")).is_none(), "another turn");
    assert!(host.answer(&turns, "th-1", true, &call("t1", "c3")).is_some());
    assert!(host.answer(&turns, "th-1", false, &call("t1", "c4")).is_none(), "the conversation that reads is not open, or the call is not for its turn");
    assert!(host.answer(&turns, "th-2", true, &call("t1", "c5")).is_none(), "another thread's call");
    turns.state.lock().unwrap().ending = true;
    assert!(host.answer(&turns, "th-1", true, &call("t1", "c6")).is_none(), "the turn is ending");
    {
        let mut t = turns.state.lock().unwrap();
        (t.ending, t.stop_asked) = (false, true);
    }
    assert!(host.answer(&turns, "th-1", true, &call("t1", "c7")).is_none(), "after Stop");
    {
        let mut t = turns.state.lock().unwrap();
        (t.stop_asked, t.running) = (false, 0);
    }
    assert!(host.answer(&turns, "th-1", true, &call("t1", "c8")).is_none(), "after the turn ended");
}

#[test]
fn g4_g6_a_call_with_arguments_the_tool_does_not_take_answers_a_fixed_text_that_never_repeats_the_model() {
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let link = memory_link(&data);
    let chat = memory_hub(&fake, &data, &link).new_chat(SHORT).unwrap();
    let got = memory_turn(&fake, &chat, vec![
        tool_call(901, "c1", "memory_search", json!({ "query": "x", "extra": "SWIFT" })),
        tool_call(902, "c2", "memory_read", json!({ "ref": 5 })),
        tool_call(903, "c3", "memory_read", json!("SWIFT")),
        tool_call(904, "c4", "memory_save", json!({ "text": "ROBIN", "all_chats": "yes" })),
        tool_call(905, "c5", "memory_save", json!({ "text": "x".repeat(501) })),
        tool_call(906, "c6", "memory_save", json!({ "text": "a" })), // the 3rd save of the turn: it counts the two refused ones
        tool_call(907, "c7", "memory_save", json!({ "text": "b" })), // the 4th is refused
    ]);
    for id in [901, 902, 903, 904, 905] {
        let (success, text) = tool_result(&got[&id]).unwrap_or_else(|| panic!("{id}: {}", got[&id]));
        assert!(!success, "{id}");
        assert!(!text.contains("SWIFT") && !text.contains("ROBIN") && !text.contains("xxxxx"), "{id}: {text}");
    }
    assert!(tool_result(&got[&906]).unwrap().0);
    let (success, text) = tool_result(&got[&907]).unwrap();
    assert!(!success && text.contains(crate::memory::MemoryError::TurnLimit.message()), "{text}");
    assert_eq!(chat.turns().memory().unwrap().chat().take_proposals(), ["a"], "a refused call proposed nothing");
}

#[test]
fn g7_i60_a_call_id_is_answered_once_in_a_chat_even_in_a_later_turn() {
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let link = memory_link(&data);
    let chat = memory_hub(&fake, &data, &link).new_chat(SHORT).unwrap();
    let got = memory_turn(&fake, &chat, vec![
        tool_call(901, "same", "memory_save", json!({ "text": "once" })),
        tool_call(902, "same", "memory_save", json!({ "text": "twice" })),
        tool_call(903, "other", "memory_search", json!({ "query": "zzz" })),
    ]);
    assert!(tool_result(&got[&901]).unwrap().0);
    assert!(is_error(&got[&902]), "the same call id again: refused");
    assert!(tool_result(&got[&903]).unwrap().0, "another id is fine");
    assert_eq!(chat.turns().memory().unwrap().chat().take_proposals(), ["once"]);
    let got = memory_turn(&fake, &chat, vec![tool_call(904, "same", "memory_search", json!({ "query": "zzz" }))]);
    assert!(is_error(&got[&904]), "a later turn: still refused");
}

#[test]
fn g5_an_item_that_is_not_the_chats_own_talk_or_our_tools_taints_the_chat_and_its_record_before_the_next_call() {
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let link = memory_link(&data);
    let hub = memory_hub(&fake, &data, &link);
    let items = [
        json!({ "type": "imageView", "id": "i", "path": "/tmp/x.png" }),
        json!({ "type": "collabAgentToolCall", "id": "i" }),
        json!({ "type": "commandExecution", "id": "i", "command": "ls" }),
        json!({ "type": "webSearch", "id": "i", "query": "q" }),
        json!({ "type": "mcpToolCall", "id": "i" }),
        json!({ "type": "fileChange", "id": "i" }),
        json!({ "type": "somethingCodexAddsLater", "id": "i" }),
        json!({ "type": "dynamicToolCall", "id": "i", "tool": "request_user_input", "namespace": null }),
        json!({ "type": "dynamicToolCall", "id": "i", "tool": "memory_save", "namespace": "other" }),
    ];
    for (n, item) in items.into_iter().enumerate() {
        for method in ["item/started", "item/completed"] {
            let chat = hub.new_chat(SHORT).unwrap();
            let id = 900 + 2 * n as u64;
            let got = memory_turn(&fake, &chat, vec![item_event(method, item.clone()), tool_call(id, "c1", "memory_save", json!({ "text": "from outside" }))]);
            let (success, text) = tool_result(&got[&id]).unwrap();
            assert!(!success && text.contains(crate::memory::MemoryError::NotAllowed.message()), "{item} {method}: {text}");
            assert!(chat.turns().memory().unwrap().chat().take_proposals().is_empty(), "{item}: no card");
            assert_eq!(link.index.get(chat.thread_id()).unwrap().unwrap().tainted, Some(true), "{item} {method}: the record says so");
        }
    }
    // the chat's own talk and our own three tools do not
    let chat = hub.new_chat(SHORT).unwrap();
    let own = [
        item_event("item/started", json!({ "type": "reasoning", "id": "r" })),
        item_event("item/completed", json!({ "type": "agentMessage", "id": "m", "text": "hi" })),
        item_event("item/started", json!({ "type": "dynamicToolCall", "id": "d", "tool": "memory_search", "namespace": null, "arguments": {} })),
        item_event("item/completed", json!({ "type": "dynamicToolCall", "id": "d", "tool": "memory_search", "namespace": null, "arguments": {}, "success": true })),
        tool_call(990, "c1", "memory_save", json!({ "text": "clean" })),
    ];
    let got = memory_turn(&fake, &chat, own.to_vec());
    assert!(tool_result(&got[&990]).unwrap().0);
    assert_eq!(link.index.get(chat.thread_id()).unwrap().unwrap().tainted, Some(false));
}

#[test]
fn i59_a_line_longer_than_the_cap_is_skipped_to_its_end_and_taints_the_chat_and_the_next_message_is_read() {
    let mut r = std::io::BufReader::with_capacity(4, std::io::Cursor::new(b"ab\nabcdefgh\nijklm\ncd\nlast".to_vec()));
    assert_eq!(proc::read_capped(&mut r, 5).unwrap(), Some(Some(b"ab\n".to_vec())));
    assert_eq!(proc::read_capped(&mut r, 5).unwrap(), Some(None), "9 bytes with its newline: skipped");
    assert_eq!(proc::read_capped(&mut r, 5).unwrap(), Some(None), "6 bytes with its newline: too long; 5 would be read");
    assert_eq!(proc::read_capped(&mut r, 5).unwrap(), Some(Some(b"cd\n".to_vec())), "the one after is read whole");
    assert_eq!(proc::read_capped(&mut r, 5).unwrap(), Some(Some(b"last".to_vec())), "an end with no newline: the last line");
    assert_eq!(proc::read_capped(&mut r, 5).unwrap(), None);
    // through a real reader: 16 MiB of nothing JSON, then a call that is fine
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let link = memory_link(&data);
    let chat = memory_hub(&fake, &data, &link).new_chat(SHORT).unwrap();
    let got = memory_turn(&fake, &chat, vec![json!({ "big": proc::MAX_LINE }), tool_call(901, "c1", "memory_save", json!({ "text": "after the big line" }))]);
    let (success, text) = tool_result(&got[&901]).expect("the message after it was read");
    assert!(!success && text.contains(crate::memory::MemoryError::NotAllowed.message()), "{text}");
    assert_eq!(link.index.get(chat.thread_id()).unwrap().unwrap().tainted, Some(true));
}

#[test]
fn thread_read_state_changed_is_ignored_and_taints_nothing() {
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let link = memory_link(&data);
    let chat = memory_hub(&fake, &data, &link).new_chat(SHORT).unwrap();
    let state = json!({ "method": "thread/readState/changed", "params": { "threadId": "$THREAD", "readState": { "unread": true } } });
    let got = memory_turn(&fake, &chat, vec![state, tool_call(901, "c1", "memory_save", json!({ "text": "fine" }))]);
    assert!(tool_result(&got[&901]).unwrap().0);
    assert_eq!(link.index.get(chat.thread_id()).unwrap().unwrap().tainted, Some(false));
    assert!(chat.alive());
}

#[test]
fn a_chat_opened_again_has_its_tools_as_its_record_says_and_none_when_the_record_says_nothing() {
    let (fake, data) = (HubFake::new("memory", (0, 0), &[]), Data::new());
    let link = memory_link(&data);
    let hub = memory_hub(&fake, &data, &link);
    let (clean, tainted, legacy) = (hub.new_chat(SHORT).unwrap(), hub.new_chat(SHORT).unwrap(), hub.new_chat(SHORT).unwrap());
    let ids: Vec<String> = [&clean, &tainted, &legacy].iter().map(|c| c.thread_id().to_owned()).collect();
    for chat in [&clean, &tainted, &legacy] {
        chat.send("say:hi", SHORT, |_| {}).unwrap(); // a thread is saved from its first turn
    }
    link.index.set_tainted(crate::engine::EngineId::Codex, &ids[1]).unwrap();
    let mut row = link.index.get(&ids[2]).unwrap().unwrap();
    row.tainted = None; // a chat from before the tools (or whose record lost the flag)
    link.index.put(row).unwrap();
    drop((clean, tainted, legacy));
    drop(hub);
    // a new hub (a new process): each chat is opened again, as the chat layer does
    let hub = memory_hub(&fake, &data, &link);
    let host = |id: &str| hub.open_chat(id, SHORT).map(|(chat, _)| chat.turns().memory());
    assert!(!host(&ids[0]).unwrap().expect("the clean chat has its tools again").chat().tainted());
    assert!(host(&ids[1]).unwrap().expect("a tainted one has them, tainted").chat().tainted(), "it stays tainted");
    assert!(host(&ids[2]).unwrap().is_none(), "a record with no flag: no tools, so no saves (fail closed)");
    link.index.remove(&ids[0]).unwrap();
    if let Ok(none) = host(&ids[0]) {
        assert!(none.is_none(), "no record at all: never clean");
    }
}
