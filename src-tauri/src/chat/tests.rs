use super::*;
use crate::testkit::{Fake, HubFake, SHORT, hub_seed_id};
use std::sync::atomic::AtomicBool;

/// The turn of a chat that is in the list (saved)
fn saved_turns() -> Turns {
    let t = Turns::default();
    t.mark_saved();
    t
}
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::{Listener, Manager};

type Events = Arc<Mutex<Vec<(&'static str, Value)>>>;

fn invoke(webview: &tauri::WebviewWindow<MockRuntime>, cmd: &str, body: Value) -> Result<Value, Value> {
    let request = tauri::webview::InvokeRequest {
        cmd: cmd.into(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url: "tauri://localhost".parse().unwrap(),
        body: tauri::ipc::InvokeBody::Json(body),
        headers: Default::default(),
        invoke_key: tauri::test::INVOKE_KEY.into(),
    };
    tauri::test::get_ipc_response(webview, request).map(|b| b.deserialize::<Value>().unwrap())
}

fn wait_for(events: &Events, what: impl Fn(&[(&'static str, Value)]) -> bool) {
    let until = Instant::now() + SHORT;
    while !what(&events.lock().unwrap()) {
        assert!(Instant::now() < until, "timed out waiting for events: {:?}", events.lock().unwrap());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// An app with the chats folder in its own temp folder (removed on drop)
struct TestApp {
    app: tauri::App<MockRuntime>,
    webview: tauri::WebviewWindow<MockRuntime>,
    events: Events,
    data: PathBuf,
}

impl TestApp {
    fn new(program: &str) -> Self {
        Self::build(|data| crate::app_in(mock_builder(), program, data.join("chats")))
    }

    /// With folder chats (S10): `hub` runs the text-only chats and the list, `folder` each folder chat; the work
    /// folder is `<data>/project`
    fn folder(hub: &str, folder: &str, card_timeout: Duration) -> Self {
        Self::build(|data| {
            std::fs::create_dir_all(data.join("project")).unwrap();
            let ws = Workspace::for_tests(folder, data);
            crate::app_with(mock_builder(), Chats::with_workspace(hub, data.join("chats"), Some(ws)).with_card_timeout(card_timeout))
        })
    }

    /// [`TestApp::folder`] with the owner's saved notes in `<data>/memory` (S11)
    fn folder_memory(hub: &str, folder: &str) -> Self {
        Self::build(|data| {
            std::fs::create_dir_all(data.join("project")).unwrap();
            let ws = Workspace::for_tests(folder, data);
            crate::app_with(mock_builder(), Chats::with_workspace(hub, data.join("chats"), Some(ws)).with_memory(Memory::at(data)))
        })
    }

    /// S33: with the bot stores in `<data>/bots`
    fn with_bots(program: &str) -> Self {
        Self::build(|data| crate::app_with(mock_builder(), Chats::new(program, data.join("chats")).with_bots(crate::bots::Bots::at(data))))
    }

    fn project(&self) -> PathBuf {
        std::fs::canonicalize(self.data.join("project")).unwrap()
    }

    fn build(make: impl FnOnce(&Path) -> tauri::Builder<MockRuntime>) -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        Self::build_in(std::env::temp_dir().join(format!("aw-chats-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst))), make)
    }

    /// [`TestApp::build`] in `data` (removed when the app is dropped)
    fn build_in(data: PathBuf, make: impl FnOnce(&Path) -> tauri::Builder<MockRuntime>) -> Self {
        std::fs::create_dir_all(&data).unwrap();
        let app = make(&data).build(mock_context(noop_assets())).unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        let events: Events = Default::default();
        for name in [PIECE, DONE, ERROR, ACTIVITY, APPROVAL, APPROVAL_CLOSED, FOLDER_RESTARTED, SUGGESTION, CONTEXT, COMPACTED, RULES_UNREAD] {
            let events = events.clone();
            app.listen_any(name, move |e| events.lock().unwrap().push((name, serde_json::from_str(e.payload()).unwrap())));
        }
        Self { app, webview, events, data }
    }

    fn call(&self, cmd: &str, body: Value) -> Result<Value, Value> {
        invoke(&self.webview, cmd, body)
    }

    fn new_chat(&self) -> String {
        self.call("chat_new", json!({})).unwrap()["chat"].as_str().unwrap().to_owned()
    }

    fn send_in_background(&self, chat: &str, text: &str) -> std::thread::JoinHandle<Result<Value, Value>> {
        let (webview, body) = (self.webview.clone(), json!({ "chat": chat, "text": text }));
        std::thread::spawn(move || invoke(&webview, "chat_send", body))
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        self.app.state::<Arc<Chats>>().close();
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

#[test]
fn retry_after_external_login_keeps_draft_chat_id_and_saved_history() {
    let fake = HubFake::new("external_login", (1, 0), &[]);
    let app = TestApp::new(&fake.program());
    let draft = app.new_chat();
    let saved = hub_seed_id(0);
    app.call("chat_open", json!({ "chat": saved })).unwrap();
    assert_eq!(app.call("chat_check_account", json!({ "chat": draft })).unwrap_err()["kind"], "not_signed_in");
    std::fs::write(Path::new(&fake.program()).with_file_name("store.json.login"), "").unwrap();

    let opened = app.call("chat_open", json!({ "chat": draft, "retrySignIn": true })).unwrap();
    assert_eq!(opened["chat"], draft);
    app.call("chat_check_account", json!({ "chat": draft })).unwrap();
    let resumed = app.call("chat_open", json!({ "chat": saved })).unwrap();
    assert!(!resumed["turns"].as_array().unwrap().is_empty());
    assert_eq!(resumed["chat"], saved);
    // A second pane retrying late must not restart the confirmed hub.
    app.call("chat_open", json!({ "chat": saved, "retrySignIn": true })).unwrap();
    assert_eq!(fake.methods().iter().filter(|m| *m == "initialize").count(), 2);
    assert!(!fake.methods().iter().any(|m| m == "turn/start"));
}

#[test]
fn manage_saved_text_chats_renames_archives_and_deletes() {
    let fake = HubFake::new("ok", (1, 0), &[]);
    let t = TestApp::new(&fake.program());
    let archived = t.new_chat();
    t.call("chat_send", json!({ "chat": archived, "text": "Original title" })).unwrap();
    assert_eq!(t.call("chat_rename", json!({ "chat": archived, "name": "  Renamed  " })).unwrap(), "Renamed");
    assert_eq!(t.call("chat_list", json!({})).unwrap()["chats"][0]["title"], "Renamed");
    t.call("chat_archive", json!({ "chat": archived })).unwrap();
    fake.wait_for_method("thread/unsubscribe");
    assert_eq!(t.call("chat_send", json!({ "chat": archived, "text": "gone" })).unwrap_err()["kind"], "not_open");
    assert_eq!(t.call("chat_open", json!({ "chat": archived })).unwrap_err()["kind"], "not_ours");
    assert_eq!(fake.store()[&archived]["name"], "Renamed");
    assert_eq!(fake.store()[&archived]["archived"], true);
    assert_eq!(t.call("chat_list", json!({ "archived": true })).unwrap()["chats"][0]["title"], "Renamed");
    t.call("chat_unarchive", json!({ "chat": archived })).unwrap();
    assert_eq!(t.call("chat_list", json!({ "archived": true })).unwrap()["chats"], json!([]));
    t.call("chat_open", json!({ "chat": archived })).unwrap();
    t.call("chat_archive", json!({ "chat": archived })).unwrap();
    t.call("chat_delete", json!({ "chat": archived, "archived": true })).unwrap();
    assert!(fake.store()[&archived].is_null());
    let closed = hub_seed_id(0);
    t.call("chat_delete", json!({ "chat": closed })).unwrap();
    assert!(fake.store()[&closed].is_null());
    assert_eq!(t.call("chat_list", json!({})).unwrap()["chats"], json!([]));
}

#[test]
fn a_codex_turn_is_kept_in_the_transcript_masked_and_delete_removes_it() {
    let fake = HubFake::new("ok", (1, 0), &[]);
    let t = TestApp::new(&fake.program());
    let dir = t.data.join("transcripts");
    let files = || -> Vec<PathBuf> { std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default() };
    let chat = t.new_chat();
    assert!(files().is_empty(), "a chat nobody wrote in has none");
    let key = concat!("sk-", "proj", "AbCdEfGhIjKlMnOpQrStUv12");
    let answer = t.call("chat_send", json!({ "chat": chat, "text": format!("keep {key} safe") })).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "second" })).unwrap();
    let all = files();
    assert_eq!(all.len(), 1, "{all:?}");
    let raw = std::fs::read_to_string(&all[0]).unwrap();
    assert!(!raw.contains(key), "{raw}");
    let lines: Vec<Value> = raw.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.iter().map(|l| l["role"].as_str().unwrap()).collect::<Vec<_>>(), ["user", "assistant", "user", "assistant"]);
    assert!(lines[0]["text"].as_str().unwrap().contains("[redacted]") && lines[2]["text"] == "second");
    assert_eq!(lines[1]["text"], answer["text"]);
    assert!(lines.iter().all(|l| l["engine"] == "codex" && l["segment"] == 0));
    // delete takes the transcript with the chat
    t.call("chat_delete", json!({ "chat": chat })).unwrap();
    assert!(files().is_empty(), "{:?}", files());
    // a turn whose transcript cannot be written still answers
    let other = t.new_chat();
    std::fs::write(&dir, "in the way").unwrap_or_else(|_| {
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::write(&dir, "in the way").unwrap();
    });
    t.call("chat_send", json!({ "chat": other, "text": "still answered" })).unwrap();
    assert_eq!(std::fs::read_to_string(&dir).unwrap(), "in the way");
}

#[test]
fn manage_rejects_unowned_bad_unsaved_and_busy_chats_before_the_rpc() {
    let fake = HubFake::new("ok", (0, 1), &[]);
    let t = TestApp::new(&fake.program());
    let draft = t.new_chat();
    assert_eq!(t.call("chat_delete", json!({ "chat": "../chat" })).unwrap_err()["kind"], "bad_id");
    assert_eq!(t.call("chat_delete", json!({ "chat": hub_seed_id(0) })).unwrap_err()["kind"], "not_ours");
    assert_eq!(t.call("chat_rename", json!({ "chat": draft, "name": " \n " })).unwrap_err()["kind"], "bad_title");
    assert_eq!(t.call("chat_rename", json!({ "chat": draft, "name": "misleading\u{202e}name" })).unwrap_err()["kind"], "bad_title");
    assert_eq!(t.call("chat_archive", json!({ "chat": draft })).unwrap_err()["kind"], "missing");
    let running = t.send_in_background(&draft, "stay");
    wait_for(&t.events, |events| events.iter().any(|(name, _)| *name == PIECE));
    assert_eq!(t.call("chat_archive", json!({ "chat": draft })).unwrap_err()["kind"], "busy");
    t.call("chat_stop", json!({ "chat": draft })).unwrap();
    assert_eq!(running.join().unwrap().unwrap_err()["kind"], "stopped");
    assert!(!fake.methods().iter().any(|m| matches!(m.as_str(), "thread/archive" | "thread/delete" | "thread/name/set")));
}

#[test]
fn manage_folder_uses_its_open_process_and_keeps_record_on_rpc_failure() {
    use std::os::unix::fs::PermissionsExt;

    let hub = HubFake::new("ok", (0, 0), &[]);
    let folder = crate::testkit::FolderFake::new("archive_error");
    let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
    let new = t.call("chat_new", json!({ "folder": t.project() })).unwrap();
    let chat = new["chat"].as_str().unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "hello" })).unwrap();
    let data = t.data.join("data/chat-index");
    let record = data.join("chats.json");
    let original = std::fs::read(&record).unwrap();
    assert_eq!(t.call("chat_archive", json!({ "chat": chat })).unwrap_err()["kind"], "rpc");
    assert_eq!(std::fs::read(&record).unwrap(), original);
    assert_eq!(t.call("chat_open", json!({ "chat": chat })).unwrap()["loaded"], false);
    assert_eq!(folder.requests("thread/resume")[0]["threadId"], chat);
    t.call("chat_delete", json!({ "chat": chat })).unwrap();
    assert_eq!(folder.requests("thread/delete")[0]["threadId"], chat);
    assert_eq!(folder.requests("thread/archive")[0]["threadId"], chat);
    let saved: Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    assert_eq!(saved["chats"], json!([]));
    assert_eq!(std::fs::metadata(data).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(std::fs::metadata(record).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(t.call("chat_send", json!({ "chat": chat, "text": "gone" })).unwrap_err()["kind"], "not_open");
    folder.assert_none_running();
}

#[test]
fn manage_archived_folders_remain_owned_and_can_be_restored() {
    let hub = HubFake::new("ok", (1, 1), &[]);
    let folder = crate::testkit::FolderFake::new("ok");
    let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
    t.call("chat_list", json!({})).unwrap(); // seed the fake store
    t.call("chat_close", json!({})).unwrap(); // the next hub loads the updated store
    let (chat, foreign) = (hub_seed_id(0), hub_seed_id(1));
    let mut store = hub.store();
    for id in [&chat, &foreign] {
        store[id]["cwd"] = json!(t.project());
    }
    store[&foreign]["archived"] = json!(true);
    hub.set_store(&store);
    let record = t.app.state::<Arc<Chats>>();
    record.workspace().unwrap().record().add(&chat, &t.project()).unwrap();
    t.call("chat_rename", json!({ "chat": chat, "name": "Work title" })).unwrap();
    assert_eq!(t.call("chat_folders", json!({})).unwrap()["chats"][0]["title"], "Work title");
    t.call("chat_archive", json!({ "chat": chat })).unwrap();
    assert_eq!(t.call("chat_folders", json!({})).unwrap()["chats"], json!([]));
    let rows = t.call("chat_folders", json!({ "archived": true })).unwrap()["chats"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["chat"], chat);
    assert_eq!(t.call("chat_unarchive", json!({ "chat": foreign })).unwrap_err()["kind"], "not_ours");
    t.call("chat_unarchive", json!({ "chat": chat })).unwrap();
    assert_eq!(t.call("chat_folders", json!({})).unwrap()["chats"][0]["chat"], chat);

    let ws = record.workspace().unwrap();
    // The archive applied in Codex, but its local record still says active.
    t.call("chat_close", json!({})).unwrap();
    let mut store = hub.store();
    store[&chat]["archived"] = json!(true);
    hub.set_store(&store);
    assert_eq!(ws.record().location(&chat).unwrap().map(|(_, archived)| archived), Some(false));
    assert_eq!(t.call("chat_folders", json!({})).unwrap()["chats"], json!([]));
    assert_eq!(t.call("chat_folders", json!({ "archived": true })).unwrap()["chats"][0]["chat"], chat);
    t.call("chat_unarchive", json!({ "chat": chat })).unwrap();

    // A lost Unarchive reply leaves the reverse mismatch. The active chat still opens.
    ws.record().change_after(&chat, Some(true), || Ok(())).unwrap();
    assert_eq!(t.call("chat_folders", json!({ "archived": true })).unwrap()["chats"], json!([]));
    assert_eq!(t.call("chat_folders", json!({})).unwrap()["chats"][0]["chat"], chat);
    assert_eq!(t.call("chat_open", json!({ "chat": chat })).unwrap()["folder"], json!(t.project()));
}

#[test]
fn manage_text_chats_even_with_a_corrupt_folder_record() {
    use std::os::unix::fs::PermissionsExt;
    let hub = HubFake::new("ok", (2, 0), &[]);
    let folder = crate::testkit::FolderFake::new("ok");
    let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
    let state = t.app.state::<Arc<Chats>>();
    state.workspace().unwrap().record().chats().unwrap();
    let record = t.data.join("data/chat-index/chats.json");
    std::fs::write(&record, "broken").unwrap();
    std::fs::set_permissions(&record, std::fs::Permissions::from_mode(0o600)).unwrap();
    t.call("chat_rename", json!({ "chat": hub_seed_id(0), "name": "Still ours" })).unwrap();
    t.call("chat_open", json!({ "chat": hub_seed_id(0) })).unwrap();
    t.call("chat_archive", json!({ "chat": hub_seed_id(0) })).unwrap();
    t.call("chat_delete", json!({ "chat": hub_seed_id(1) })).unwrap();
    assert_eq!(std::fs::read_to_string(record).unwrap(), "broken");
}

#[test]
fn manage_archive_releases_the_live_folder_process() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let folder = crate::testkit::FolderFake::new("ok");
    let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
    let new = t.call("chat_new", json!({ "folder": t.project() })).unwrap();
    let chat = new["chat"].as_str().unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "hello" })).unwrap();
    t.call("chat_archive", json!({ "chat": chat })).unwrap();
    assert_eq!(folder.request("thread/archive")["threadId"], chat);
    assert_eq!(t.call("chat_send", json!({ "chat": chat, "text": "gone" })).unwrap_err()["kind"], "not_open");
    let state = t.app.state::<Arc<Chats>>();
    assert_eq!(state.workspace().unwrap().record().location(chat).unwrap(), Some((t.project(), true)));
    folder.assert_none_running();
}

#[test]
fn two_chats_answer_at_once_and_every_event_names_its_chat() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&fake.program());
    assert_eq!(t.call("chat_send", json!({ "chat": hub_seed_id(0), "text": "hi" })).unwrap_err()["kind"], "not_open");
    let (a, b) = (t.new_chat(), t.new_chat());
    let (sa, sb) = (t.send_in_background(&a, "question A"), t.send_in_background(&b, "question B"));
    let (ra, rb) = (sa.join().unwrap().unwrap(), sb.join().unwrap().unwrap());
    assert_eq!((ra["turn"].as_u64(), rb["turn"].as_u64()), (Some(1), Some(1)), "each chat numbers its own turns");
    wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == DONE).count() == 2);
    let seen = t.events.lock().unwrap().clone();
    for (chat, answer) in [(&a, &ra), (&b, &rb)] {
        // as a set: Tauri hands an event to a Rust listener later when another thread is emitting at that moment
        // (listener.rs emit_filter try_lock), so this test listener may see two chats' pieces swapped
        let mut mine: Vec<&str> = seen.iter().filter(|(n, p)| *n == PIECE && p["chat"] == **chat).map(|(_, p)| p["text"].as_str().unwrap().trim()).collect();
        let mut want: Vec<&str> = answer["text"].as_str().unwrap().split(' ').collect();
        mine.sort_unstable();
        want.sort_unstable();
        assert_eq!(mine, want);
        assert!(seen.iter().any(|(n, p)| *n == DONE && p["chat"] == **chat && p["turn"] == 1));
    }
    // both are saved now, newest first, titled by their first question
    let page = t.call("chat_list", json!({})).unwrap();
    let titles: Vec<&str> = page["chats"].as_array().unwrap().iter().map(|c| c["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["question B", "question A"]);
    assert_eq!(page["next"], Value::Null);
    assert_eq!(t.call("chat_close", json!({})), Ok(Value::Null));
    fake.assert_no_process();
}

#[test]
fn busy_stop_and_the_turn_after_stay_in_their_own_chat() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&fake.program());
    let (a, b) = (t.new_chat(), t.new_chat());
    let slow = t.send_in_background(&a, "slow please");
    wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == PIECE && p["chat"] == a.as_str()));
    let busy = t.call("chat_send", json!({ "chat": a, "text": "me too" })).unwrap_err();
    assert_eq!((&busy["kind"], &busy["turn"]), (&json!("busy"), &json!(2)));
    // the other chat answers meanwhile
    assert_eq!(t.call("chat_send", json!({ "chat": b, "text": "in B" })).unwrap()["turn"], 1);
    assert_eq!(t.call("chat_stop", json!({ "chat": a })), Ok(Value::Null));
    let stopped = slow.join().unwrap().unwrap_err();
    assert_eq!((&stopped["kind"], &stopped["turn"], &stopped["chat"]), (&json!("stopped"), &json!(1), &json!(a)));
    assert_eq!(t.call("chat_send", json!({ "chat": a, "text": "again" })).unwrap()["turn"], 3);
    let seen = t.events.lock().unwrap().clone();
    let errors: Vec<_> = seen.iter().filter(|(n, _)| *n == ERROR).map(|(_, p)| (p["kind"].clone(), p["chat"].clone())).collect();
    assert_eq!(errors, [(json!("stopped"), json!(a))], "busy is only returned; stop is emitted in its chat");
}

#[test]
fn a_chats_folder_that_is_not_empty_stops_before_codex_starts() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&fake.program());
    let folder = t.data.join("chats");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("left-over.txt"), "x").unwrap();
    for (cmd, body) in [("chat_new", json!({})), ("chat_list", json!({})), ("chat_open", json!({ "chat": hub_seed_id(0) }))] {
        let err = t.call(cmd, body).unwrap_err();
        assert_eq!(err["kind"], "unsafe_folder", "{cmd}");
        let real = std::fs::canonicalize(&folder).unwrap();
        assert_eq!(err["path"], real.to_string_lossy().as_ref());
        assert!(err["message"].as_str().unwrap().contains("move the files"));
    }
    assert!(fake.methods().is_empty(), "no thread/* (nor anything else) was sent: {:?}", fake.methods());
}

#[test]
fn opening_saved_chats_checks_the_id_and_who_owns_it() {
    let fake = HubFake::new("ok", (120, 2), &[]);
    let t = TestApp::new(&fake.program());
    let oldest = hub_seed_id(0);
    let opened = t.call("chat_open", json!({ "chat": oldest })).unwrap();
    assert_eq!(opened["loaded"], false);
    assert_eq!(opened["turns"][0]["items"], json!([{ "kind": "user", "text": "seeded question 0" }, { "kind": "answer", "text": "seeded answer 0" }]));
    assert_eq!(t.call("chat_open", json!({ "chat": oldest })).unwrap()["loaded"], true, "open already: the screen has its turns");
    assert_eq!(t.call("chat_send", json!({ "chat": oldest, "text": "and now?" })).unwrap()["turn"], 1);
    assert_eq!(t.call("chat_open", json!({ "chat": hub_seed_id(121) })).unwrap_err()["kind"], "not_ours");
    assert_eq!(t.call("chat_open", json!({ "chat": "../../etc/passwd" })).unwrap_err()["kind"], "bad_id");
    assert_eq!(fake.methods().iter().filter(|m| *m == "thread/resume").count(), 1);
    // a chat the screen never opened cannot be sent to, steered or stopped
    let cli = hub_seed_id(120);
    assert_eq!(t.call("chat_send", json!({ "chat": cli, "text": "x" })).unwrap_err()["kind"], "not_open");
    assert_eq!(t.call("chat_steer", json!({ "chat": cli, "text": "x", "turn": 1 })).unwrap_err()["kind"], "not_open");
    assert_eq!(t.call("chat_stop", json!({ "chat": cli })).unwrap_err()["kind"], "not_open");
}

#[test]
fn after_codex_dies_the_next_send_starts_it_again_and_the_chat_goes_on() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&fake.program());
    let (a, fresh) = (t.new_chat(), t.new_chat());
    assert!(t.call("chat_send", json!({ "chat": a, "text": "first" })).is_ok());
    let died = t.call("chat_send", json!({ "chat": a, "text": "crash now" })).unwrap_err();
    assert_eq!((&died["kind"], &died["turn"]), (&json!("process_died"), &json!(2)));
    wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == ERROR && p["kind"] == "process_died" && p["chat"] == a.as_str()));
    // the next send restarts Codex and resumes the chat first
    assert_eq!(t.call("chat_send", json!({ "chat": a, "text": "after the restart" })).unwrap()["turn"], 3);
    assert_eq!(fake.methods().iter().filter(|m| *m == "initialize").count(), 2);
    // a new chat that had no message (Codex never saved it) still works, under the id the screen knows
    assert!(t.call("chat_send", json!({ "chat": fresh, "text": "hello from the fresh one" })).is_ok());
    let page = t.call("chat_list", json!({})).unwrap();
    let ids: Vec<&str> = page["chats"].as_array().unwrap().iter().map(|c| c["chat"].as_str().unwrap()).collect();
    assert_eq!(ids, [fresh.as_str(), a.as_str()]);
    fake.assert_no_process_but_one();
}

#[test]
fn chat_steer_joins_the_running_send_of_its_chat_only() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&fake.program());
    let (a, b) = (t.new_chat(), t.new_chat());
    assert_eq!(t.call("chat_steer", json!({ "chat": a, "text": "hi", "turn": 1 })).unwrap_err()["kind"], "not_running");
    let slow = t.send_in_background(&a, "slow please");
    wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == PIECE && p["chat"] == a.as_str()));
    assert_eq!(t.call("chat_steer", json!({ "chat": b, "text": "wrong chat", "turn": 1 })).unwrap_err()["kind"], "not_running");
    assert_eq!(t.call("chat_steer", json!({ "chat": a, "text": "go left", "turn": 2 })).unwrap_err()["kind"], "not_running");
    let steered = t.call("chat_steer", json!({ "chat": a, "text": "go left", "turn": 1 })).unwrap();
    assert_eq!(steered, json!({ "turn": 1, "after": 1 }));
    let answer = slow.join().unwrap().unwrap();
    assert_eq!(answer["parts"].as_array().unwrap().len(), 2);
}

#[test]
fn release_tells_codex_and_the_chat_opens_again_later() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&fake.program());
    let a = t.new_chat();
    assert!(t.call("chat_send", json!({ "chat": a, "text": "keep me" })).is_ok());
    assert_eq!(t.call("chat_release", json!({ "chat": a })), Ok(Value::Null));
    fake.wait_for_method("thread/unsubscribe");
    let opened = t.call("chat_open", json!({ "chat": a })).unwrap();
    assert_eq!((opened["loaded"].clone(), opened["turns"].as_array().unwrap().len()), (json!(false), 1));
    assert_eq!(opened["lastTurn"], 1, "the screen numbers on from the chat's last turn");
    assert_eq!(t.call("chat_send", json!({ "chat": a, "text": "still here" })).unwrap()["turn"], 2);
}

/// The page's process died and a new page loaded: it holds no turns, so `loaded: true` would show an empty chat
#[test]
fn after_a_page_load_a_codex_chat_opens_with_its_saved_turns_and_a_running_turn_goes_on() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&fake.program());
    let chats = t.app.state::<Arc<Chats>>();
    let a = t.new_chat();
    assert!(t.call("chat_send", json!({ "chat": a, "text": "keep me" })).is_ok());
    chats.page_loaded();
    let opened = t.call("chat_open", json!({ "chat": a })).unwrap();
    assert_eq!((&opened["loaded"], opened["turns"].as_array().unwrap().len()), (&json!(false), 1));

    let slow = t.send_in_background(&a, "late please"); // ends by itself after 2 s
    wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == PIECE && p["chat"] == a.as_str() && p["turn"] == 2));
    chats.page_loaded();
    assert_eq!(t.call("chat_open", json!({ "chat": a })).unwrap_err()["kind"], "still_answering");
    assert!(slow.join().unwrap().is_ok(), "the running turn is not stopped");
    let opened = t.call("chat_open", json!({ "chat": a })).unwrap();
    assert_eq!(opened["loaded"], false);
    assert_eq!(opened["turns"].as_array().unwrap().len(), 2, "each turn once");
}

#[test]
fn close_while_starting_stops_the_process() {
    // the S4 fake: its config has one MCP server, so a start runs Codex twice
    let fake = Fake::new("slow_start");
    let t = TestApp::new(&fake.program());
    let starting = {
        let webview = t.webview.clone();
        std::thread::spawn(move || invoke(&webview, "chat_new", json!({})))
    };
    fake.wait_started();
    assert_eq!(t.call("chat_close", json!({})), Ok(Value::Null));
    assert_eq!(fake.running(), 0, "close returned with the starting process alive");
    assert_eq!(starting.join().unwrap().unwrap_err()["kind"], "closed");
    // and during the restart after the MCP check
    let starting = {
        let webview = t.webview.clone();
        std::thread::spawn(move || invoke(&webview, "chat_new", json!({})))
    };
    fake.wait_until(|| fake.start_count() == 3);
    t.app.state::<Arc<Chats>>().close();
    assert_eq!(fake.running(), 0);
    assert_eq!(starting.join().unwrap().unwrap_err()["kind"], "closed");
    assert_eq!(fake.started().len(), 3, "a process was started after close");
}

/// `Chats` on its own (no window), with its folder in a temp folder removed on drop
struct Bare {
    chats: Arc<Chats>,
    data: PathBuf,
}
impl Bare {
    fn new(fake: &HubFake) -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let data = std::env::temp_dir().join(format!("aw-bare-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&data).unwrap();
        Self { chats: Arc::new(Chats::new(&fake.program(), data.join("chats"))), data }
    }
}
impl Drop for Bare {
    fn drop(&mut self) {
        self.chats.close();
        let _ = std::fs::remove_dir_all(&self.data);
    }
}
fn idle(chats: &Chats) -> bool {
    matches!(*chats.hub.lock().unwrap(), Slot::Empty)
}

#[test]
fn a_link_for_the_chats_folder_stops_every_command_before_codex_starts() {
    use std::os::unix::fs::{DirBuilderExt, symlink};
    let fake = HubFake::new("ok", (1, 0), &[]);
    let t = TestApp::new(&fake.program());
    let target = t.data.join("elsewhere");
    std::fs::DirBuilder::new().mode(0o700).create(&target).unwrap();
    symlink(&target, t.data.join("chats")).unwrap();
    for (cmd, body) in [("chat_new", json!({})), ("chat_list", json!({})), ("chat_open", json!({ "chat": hub_seed_id(0) }))] {
        assert_eq!(t.call(cmd, body).unwrap_err()["kind"], "unsafe_folder", "{cmd}");
    }
    assert!(fake.methods().is_empty(), "Codex never started: {:?}", fake.methods());
    fake.assert_no_process();
}

#[test]
fn a_close_before_a_command_starts_codex_wins_also_for_a_command_that_waited() {
    let fake = HubFake::new("ok", (1, 0), &[]);
    let b = Bare::new(&fake);
    // came in, then the window closed before its worker ran
    let since = b.chats.epoch();
    b.chats.close();
    assert_eq!(b.chats.new_chat(since).unwrap_err().kind, "closed");
    assert_eq!(b.chats.list(None, since).unwrap_err().kind, "closed");
    assert_eq!(b.chats.open(&hub_seed_id(0), since).unwrap_err().kind, "closed");
    // came in, waited behind another start, and the close came meanwhile
    let since = b.chats.epoch();
    let held = b.chats.opening.lock().unwrap();
    let waiting = {
        let chats = b.chats.clone();
        std::thread::spawn(move || chats.new_chat(since).map(|n| n.chat))
    };
    std::thread::sleep(Duration::from_millis(50));
    b.chats.close();
    drop(held);
    assert_eq!(waiting.join().unwrap().unwrap_err().kind, "closed");
    assert!(idle(&b.chats));
    assert!(fake.methods().is_empty(), "nothing started after the close: {:?}", fake.methods());
    fake.assert_no_process();
    // a command that comes in after the close starts Codex as usual
    assert!(b.chats.new_chat(b.chats.epoch()).is_ok());
}

#[test]
fn one_saved_chat_opened_many_times_at_once_is_resumed_once_and_still_answers() {
    let fake = HubFake::new("ok", (2, 0), &[]);
    let b = Bare::new(&fake);
    let id = hub_seed_id(0);
    // a key whose thread is the second seeded one (a chat that stands in for another): its id opens the same thread
    b.chats.chats.lock().unwrap().insert("stand-in".into(), Entry::new(&hub_seed_id(1), None, Arc::new(saved_turns())));
    let since = b.chats.epoch();
    let opens: Vec<_> = [&id, &id, &id, &hub_seed_id(1), "stand-in", &id]
        .into_iter()
        .map(|c| {
            let (chats, c) = (b.chats.clone(), c.to_owned());
            std::thread::spawn(move || chats.open(&c, since))
        })
        .collect();
    let opened: Vec<Opened> = opens.into_iter().map(|h| h.join().unwrap().unwrap()).collect();
    assert_eq!(opened.iter().filter(|o| o.chat == id && !o.loaded).count(), 1, "{opened:?}");
    assert_eq!(opened.iter().filter(|o| o.chat == "stand-in" && !o.loaded).count(), 1, "{opened:?}");
    assert!(opened.iter().all(|o| o.chat == id || o.chat == "stand-in"), "an alias opens under the key the screen knows");
    let resumes = fake.methods().iter().filter(|m| *m == "thread/resume").count();
    assert_eq!(resumes, 2, "each thread resumed once");
    for key in [id.as_str(), "stand-in"] {
        let entry = b.chats.entry(key).unwrap();
        let conv = b.chats.conversation(&entry, since).unwrap();
        assert!(!conv.send_turn(1, "still here?", SHORT, |_| {}).unwrap().is_empty(), "{key} has its route");
    }
    assert!(b.chats.hub(since).unwrap().alive());
}

/// Starts `text` in `chat` on a worker, for a command that came in at `since`
fn send_on(chats: &Arc<Chats>, chat: &str, since: u64, label: u64, text: &'static str, timeout: Duration) -> std::thread::JoinHandle<Result<Vec<String>, CodexError>> {
    let (chats, chat) = (chats.clone(), chat.to_owned());
    std::thread::spawn(move || {
        let entry = chats.entry(&chat).unwrap();
        let turn = entry.turn.begin(label, timeout)?;
        chats.conversation(&entry, since).and_then(|c| c.run(&turn, text, |_| {}))
    })
}

fn wait_running(chats: &Chats, keys: &[&str]) {
    let until = Instant::now() + SHORT;
    while !keys.iter().all(|k| chats.entry(k).unwrap().live().is_some_and(|c| c.running())) {
        assert!(Instant::now() < until, "never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(100)); // turn/start answered: the turns have ids
}

#[test]
fn a_stop_stays_stopping_until_codex_confirms_and_no_turn_starts_in_that_chat_meanwhile() {
    // Codex 0.169.0 goes on with a turn after thread/unsubscribe, and steers a turn/start into the active turn
    // (the fake does both), so the chat must wait for Codex's own end of the turn (Security, #53)
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let (a, other) = (b.chats.new_chat(since).unwrap().chat, b.chats.new_chat(since).unwrap().chat);
    let (deaf, slow) = (send_on(&b.chats, &a, since, 1, "deaf to stop", SHORT), send_on(&b.chats, &other, since, 1, "slow answer", SHORT));
    wait_running(&b.chats, &[&a, &other]);
    let conv = |chat: &str| b.chats.entry(chat).unwrap().live().unwrap();
    let starts = || fake.methods().iter().filter(|m| *m == "turn/start").count();
    let stopped_at = Instant::now();
    conv(&a).stop();
    std::thread::sleep(Duration::from_millis(1_200));
    assert!(!deaf.is_finished(), "reported before Codex confirmed");
    assert!(conv(&a).running(), "still stopping");
    let before = starts();
    assert!(matches!(conv(&a).send_turn(2, "too soon", SHORT, |_| {}), Err(CodexError::Busy)), "no turn while stopping");
    assert_eq!(starts(), before, "no turn/start went out (Codex would steer it into the old turn)");
    assert!(matches!(deaf.join().unwrap(), Err(CodexError::Stopped)), "Codex confirmed: stopped");
    assert!(stopped_at.elapsed() >= Duration::from_millis(1_400), "{:?}", stopped_at.elapsed());
    // the process and the other chat went on; nothing was cut off or unsubscribed
    assert!(b.chats.hub(since).unwrap().alive());
    assert!(conv(&other).running(), "the other chat still answers");
    assert!(!fake.methods().contains(&"thread/unsubscribe".to_owned()));
    conv(&other).stop();
    assert!(matches!(slow.join().unwrap(), Err(CodexError::Stopped)));
    assert!(!send_on(&b.chats, &a, since, 3, "are you back?", SHORT).join().unwrap().unwrap().is_empty());
    fake.assert_no_process_but_one();
}

#[test]
fn a_stop_codex_never_confirms_stops_the_shared_process_after_the_wait_and_every_running_chat_sees_codex_die() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let (a, other) = (b.chats.new_chat(since).unwrap().chat, b.chats.new_chat(since).unwrap().chat);
    // a's own timeout comes first: the wait after Stop still runs to its end
    let (numb, slow) = (send_on(&b.chats, &a, since, 1, "numb to stop", Duration::from_secs(1)), send_on(&b.chats, &other, since, 1, "slow answer", SHORT));
    wait_running(&b.chats, &[&a, &other]);
    let stopped_at = Instant::now();
    b.chats.entry(&a).unwrap().live().unwrap().stop();
    let numb = numb.join().unwrap();
    assert!(matches!(numb, Err(CodexError::ProcessDied)), "never stopped, never a timeout: {numb:?}");
    assert!(stopped_at.elapsed() >= Duration::from_millis(2_900), "waited for the full stop wait: {:?}", stopped_at.elapsed());
    let slow = slow.join().unwrap();
    assert!(matches!(slow, Err(CodexError::ProcessDied)), "the other chat sees Codex die too: {slow:?}");
    fake.assert_no_process();
    // the next use starts Codex again and resumes the chat
    assert!(send_on(&b.chats, &a, since, 2, "again", SHORT).join().unwrap().is_ok());
}

#[test]
fn a_request_codex_never_answers_stops_the_shared_process_and_every_chat_sees_codex_die() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let (a, other) = (b.chats.new_chat(since).unwrap().chat, b.chats.new_chat(since).unwrap().chat);
    let slow = send_on(&b.chats, &other, since, 1, "slow answer", SHORT);
    wait_running(&b.chats, &[&other]);
    let mute = send_on(&b.chats, &a, since, 1, "mute please", Duration::from_millis(600)).join().unwrap();
    assert!(matches!(mute, Err(CodexError::ProcessDied)), "the chat that waited sees Codex die as the others do: {mute:?}");
    let slow = slow.join().unwrap();
    assert!(matches!(slow, Err(CodexError::ProcessDied)), "the other chat sees Codex die: {slow:?}");
    fake.assert_no_process();
    assert!(send_on(&b.chats, &other, since, 2, "again", SHORT).join().unwrap().is_ok());
}

#[test]
fn a_send_from_before_a_close_never_goes_out_in_the_hub_opened_after_it() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let old = b.chats.epoch();
    let a = b.chats.new_chat(old).unwrap().chat;
    assert!(send_on(&b.chats, &a, old, 1, "saved", SHORT).join().unwrap().is_ok());
    // a chat_send came in (epoch `old`); its worker has not run yet. The window closes, a new hub opens a.
    b.chats.close();
    let new = b.chats.epoch();
    assert!(b.chats.open(&a, new).is_ok());
    let entry = b.chats.entry(&a).unwrap();
    assert!(entry.live().is_some(), "a is open in the new hub");
    let starts = || fake.methods().iter().filter(|m| *m == "turn/start").count();
    let before = starts();
    // the old worker goes on now: both ways to its conversation refuse it
    assert!(matches!(b.chats.conversation(&entry, old), Err(CodexError::Closed)));
    assert_eq!(b.chats.open(&a, old).unwrap_err().kind, "closed");
    assert!(matches!(send_on(&b.chats, &a, old, 2, "old text", SHORT).join().unwrap(), Err(CodexError::Closed)));
    assert_eq!(starts(), before, "no turn/start from before the close");
    // a send that came in after the close goes out
    assert!(send_on(&b.chats, &a, new, 3, "new text", SHORT).join().unwrap().is_ok());
}

#[test]
fn a_stop_while_the_chat_is_still_opening_for_the_send_is_kept_and_nothing_goes_to_codex() {
    let fake = HubFake::new("ok", (1, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let id = hub_seed_id(0);
    assert!(!b.chats.open(&id, since).unwrap().loaded);
    b.chats.release(&id); // not open in Codex: the next send resumes it first
    let entry = b.chats.entry(&id).unwrap();
    let starts = || fake.methods().iter().filter(|m| *m == "turn/start").count();
    // the send begins and waits to open the chat (another opening holds it)
    let lock = b.chats.open_lock(&id);
    let held = lock.lock().unwrap();
    let send = {
        let (chats, entry) = (b.chats.clone(), entry.clone());
        std::thread::spawn(move || chats.send(&entry, since, 1, "slow answer", |_| {}))
    };
    let until = Instant::now() + SHORT;
    while entry.turn.phase() != codex::Phase::Starting {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    b.chats.stop(&entry, Some(1)); // no conversation yet: the Stop is kept in the turn
    assert_eq!(entry.turn.phase(), codex::Phase::Stopping);
    drop(held);
    assert!(matches!(send.join().unwrap(), Err(CodexError::NotSent)), "its own result: the screen puts the text back");
    assert_eq!(starts(), 0, "the stopped turn never went to Codex");
    assert_eq!(entry.turn.phase(), codex::Phase::Idle);
    assert!(b.chats.hub(since).unwrap().alive());
    assert!(b.chats.send(&entry, since, 2, "now", |_| {}).is_ok());
}

#[test]
fn a_release_while_a_turn_begins_waits_its_turn_and_never_cuts_it() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let a = b.chats.new_chat(since).unwrap().chat;
    let entry = b.chats.entry(&a).unwrap();
    let turn = entry.turn.begin(1, SHORT).unwrap(); // a worker began the turn and holds the conversation
    let conv = b.chats.conversation(&entry, since).unwrap();
    b.chats.release(&a); // the screen switched away at that moment
    assert!(entry.live().is_some(), "a turn has begun: the chat is not released");
    assert!(!fake.methods().contains(&"thread/unsubscribe".to_owned()));
    assert!(conv.run(&turn, "hello", |_| {}).is_ok());
    drop(turn);
    b.chats.release(&a); // idle now: released
    fake.wait_for_method("thread/unsubscribe");
    assert!(entry.live().is_none());
    assert!(b.chats.hub(since).unwrap().alive(), "the shared process was never stopped");
    fake.assert_no_process_but_one();
}

#[test]
fn one_answer_per_turn_also_when_a_stop_moves_its_deadline() {
    // the turn's own timeout (1 s) passes while it waits for Stop; Codex then completes it (2 s) with a steer in it
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let a = b.chats.new_chat(since).unwrap().chat;
    let send = send_on(&b.chats, &a, since, 1, "late answer", Duration::from_secs(1));
    wait_running(&b.chats, &[&a]);
    let conv = b.chats.entry(&a).unwrap().live().unwrap();
    assert_eq!(conv.steer(1, "and this", SHORT).unwrap().turn, 1);
    conv.stop();
    let parts = send.join().unwrap().unwrap();
    assert_eq!(parts.len(), 2, "the part before the steer is kept: {parts:?}");
    assert!(parts[0].starts_with("tick"), "{parts:?}");
}

#[test]
fn a_stop_that_comes_in_before_its_send_is_kept_by_number_and_nothing_goes_to_codex() {
    // the two commands run on different threads (chat_stop on the main one, chat_send's worker on the pool): the
    // Stop can run first. It names the turn, so that turn begins stopped (Security and Tester, #53 round 2).
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&fake.program());
    let a = t.new_chat();
    let starts = || fake.methods().iter().filter(|m| *m == "turn/start").count();
    assert_eq!(t.call("chat_stop", json!({ "chat": a, "turn": 1 })), Ok(Value::Null));
    assert_eq!(t.call("chat_send", json!({ "chat": a, "text": "slow answer" })).unwrap_err()["kind"], "not_sent");
    assert_eq!(starts(), 0, "nothing went to Codex");
    // a Stop for a turn that already ended changes nothing; the next turn goes out
    assert_eq!(t.call("chat_stop", json!({ "chat": a, "turn": 1 })), Ok(Value::Null));
    assert_eq!(t.call("chat_send", json!({ "chat": a, "text": "hello" })).unwrap()["turn"], 2);
    assert_eq!(starts(), 1);
}

#[test]
fn a_stop_interrupts_through_the_turn_itself_even_with_no_conversation_at_hand() {
    // the Stop no longer picks a conversation before it takes the turn's lock: a turn id that came in just
    // before it is interrupted through the turn's own route (Security and Tester, #53 round 2)
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let a = b.chats.new_chat(since).unwrap().chat;
    let send = send_on(&b.chats, &a, since, 1, "slow answer", SHORT);
    wait_running(&b.chats, &[&a]);
    let entry = b.chats.entry(&a).unwrap();
    entry.conv.lock().unwrap().take(); // as if the Stop had looked before the conversation was there
    let stopped_at = Instant::now();
    b.chats.stop(&entry, Some(1));
    assert!(matches!(send.join().unwrap(), Err(CodexError::Stopped)));
    assert!(stopped_at.elapsed() < Duration::from_secs(2), "interrupted at once, not after the slow answer: {:?}", stopped_at.elapsed());
    assert!(fake.methods().contains(&"turn/interrupt".to_owned()));
}

#[test]
fn a_steer_after_codex_restarts_never_takes_a_confirmation_from_the_process_before() {
    // request ids start again in every Codex process; a chat's shown steers last across them (Tester, #53 round 2)
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let a = b.chats.new_chat(since).unwrap().chat;
    let first = send_on(&b.chats, &a, since, 1, "stay a while", SHORT);
    wait_running(&b.chats, &[&a]);
    let conv = b.chats.entry(&a).unwrap().live().unwrap();
    for _ in 0..12 {
        assert_eq!(conv.steer(1, "seen", SHORT).unwrap().turn, 1);
    }
    conv.stop();
    drop(first.join().unwrap());
    b.chats.close(); // Codex stops; the chat's turn state stays
    let since = b.chats.epoch();
    let send = send_on(&b.chats, &a, since, 2, "stay a while", SHORT);
    wait_running(&b.chats, &[&a]);
    let conv = b.chats.entry(&a).unwrap().live().unwrap();
    // Codex takes these steers and never shows them: none may count as shown
    for i in 0..20 {
        let r = conv.steer(2, "unseen", Duration::from_millis(60));
        assert!(r.is_err(), "steer {i} took an old process's confirmation: {r:?}");
    }
    conv.stop();
    drop(send.join().unwrap());
}

#[test]
fn a_new_chat_whose_first_send_codex_never_answered_can_be_sent_again() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    // never saved (no reply, nothing written): a new thread stands in for it, under the same key
    let a = b.chats.new_chat(since).unwrap().chat;
    let first = send_on(&b.chats, &a, since, 1, "mute please", Duration::from_millis(600)).join().unwrap();
    assert!(matches!(first, Err(CodexError::ProcessDied)), "{first:?}");
    assert!(send_on(&b.chats, &a, since, 2, "again", SHORT).join().unwrap().is_ok(), "sent again in the same chat");
    assert_ne!(*b.chats.entry(&a).unwrap().thread.lock().unwrap(), a, "a stand-in");
    // saved by Codex before it went silent: resumed, never replaced by a stand-in
    let c = b.chats.new_chat(b.chats.epoch()).unwrap().chat;
    let since = b.chats.epoch();
    let first = send_on(&b.chats, &c, since, 1, "hush please", Duration::from_millis(600)).join().unwrap();
    assert!(matches!(first, Err(CodexError::ProcessDied)), "{first:?}");
    assert!(send_on(&b.chats, &c, since, 2, "again", SHORT).join().unwrap().is_ok());
    assert_eq!(*b.chats.entry(&c).unwrap().thread.lock().unwrap(), c, "the saved thread itself");
    let page = b.chats.list(None, b.chats.epoch()).unwrap();
    assert_eq!(page.chats.iter().filter(|r| r.chat == c).count(), 1, "one row, no copy");
}

/// One random move of a chat's turn, from one of several threads at once (see the seeded test below)
type Ends = Mutex<Vec<(String, Result<Vec<String>, CodexError>, Duration)>>;

/// One random move of a chat's turn, from one of several threads at once (see the seeded test below).
/// `sends` gets every plain send's end, `stopped` every end of a turn that was stopped.
fn random_move(chats: &Arc<Chats>, pick: u64, since: u64, sends: &Ends, slow_stopped: &Ends) {
    let chat = hub_seed_id((pick / 8 % 2).into());
    let Some(entry) = chats.entry(&chat) else { return };
    match pick % 8 {
        0 | 1 => {
            let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
            let began = Instant::now();
            let result = if pick.is_multiple_of(2) {
                chats.send(&entry, since, label, "hi", |_| {})
            } else {
                // a worker that holds the chat's conversation and runs a moment later (a release can come then)
                entry.turn.begin(label, SHORT).and_then(|turn| {
                    let conv = chats.conversation(&entry, since)?;
                    std::thread::sleep(Duration::from_millis(pick % 6));
                    conv.run(&turn, "hi", |_| {})
                })
            };
            sends.lock().unwrap().push((chat, result, began.elapsed()));
        }
        2 if pick.is_multiple_of(5) => {
            // Codex completes a stopped turn with a steer in it: its one answer keeps the part before the steer.
            // The dedicated deadline test above covers the turn timeout passing while waiting for Stop.
            let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
            let Ok(turn) = entry.turn.begin(label, SHORT) else { return };
            let helper = {
                let (chats, entry) = (chats.clone(), entry.clone());
                std::thread::spawn(move || {
                    let until = Instant::now() + Duration::from_secs(2);
                    let conv = loop {
                        match entry.live().filter(|c| c.running()) {
                            Some(c) => break Some(c),
                            None if Instant::now() < until => std::thread::sleep(Duration::from_millis(2)),
                            None => break None,
                        }
                    };
                    let steered = conv.is_some_and(|c| c.steer(label, "and this", SHORT).is_ok());
                    chats.stop(&entry, Some(label));
                    steered
                })
            };
            let began = Instant::now();
            let result = chats.conversation(&entry, since).and_then(|c| c.run(&turn, "brief answer", |_| {}));
            let steered = helper.join().unwrap();
            drop(turn);
            if steered && let Ok(parts) = &result {
                // one part before the steer, one after (and one more for each steer another thread added)
                assert!(parts.len() >= 2, "pick {pick}: the part before the steer was lost: {parts:?} after {:?}", began.elapsed());
            }
        }
        2 => {
            // a turn that runs until it is stopped: stopped at a random moment after it began (while the chat
            // is still opening, before or after its turn id)
            if pick.is_multiple_of(3) {
                chats.release(&chat); // often: the chat is opened again for this turn, so the Stop can come first
            }
            let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
            let Ok(turn) = entry.turn.begin(label, SHORT) else { return };
            let stopper = {
                let (chats, entry, wait) = (chats.clone(), entry.clone(), if pick.is_multiple_of(2) { pick % 3 } else { pick % 40 });
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(wait));
                    chats.stop(&entry, Some(label));
                })
            };
            let began = Instant::now();
            let result = chats.conversation(&entry, since).and_then(|c| c.run(&turn, "stay until stopped", |_| {}));
            stopper.join().unwrap();
            drop(turn);
            slow_stopped.lock().unwrap().push((chat, result, began.elapsed()));
        }
        3 if pick.is_multiple_of(3) => {
            // a Stop that comes in before its send: that send begins stopped and sends nothing
            let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
            chats.stop(&entry, Some(label));
            let began = Instant::now();
            let result = chats.send(&entry, since, label, "hi", |_| {});
            assert!(matches!(result, Err(CodexError::NotSent | CodexError::Busy)), "pick {pick}: a send stopped before it came in ended {result:?}");
            sends.lock().unwrap().push((chat, result, began.elapsed()));
        }
        3 => chats.stop(&entry, if pick.is_multiple_of(2) { None } else { Some(entry.turns.load(Ordering::SeqCst)) }),
        4 | 5 => chats.release(&chat),
        6 => drop(chats.open(&chat, since)),
        _ => {
            if let Some(c) = entry.live() {
                drop(c.steer(entry.turns.load(Ordering::SeqCst), "and this", Duration::from_millis(500)));
            }
        }
    }
}

#[test]
fn random_brief_turn_survives_a_slow_start_reply() {
    let fake = HubFake::new("slow_brief_ack", (2, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    for i in 0..2 {
        b.chats.open(&hub_seed_id(i), since).unwrap();
    }
    random_move(&b.chats, 10, since, &Arc::default(), &Arc::default());
    assert_eq!(fake.methods().iter().filter(|m| *m == "initialize").count(), 1, "the shared process restarted");
    let entry = b.chats.entry(&hub_seed_id(0)).unwrap();
    let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
    assert!(b.chats.send(&entry, since, label, "check", |_| {}).is_ok());
    assert_eq!(fake.methods().iter().filter(|m| *m == "initialize").count(), 1, "a slow start reply killed the shared process");
    fake.assert_no_process_but_one();
}

#[test]
fn seeded_turn_moves_send_stop_release_open_and_steer_across_threads() {
    // every move of a chat's turn from 5 threads at once, on a Codex that always confirms: the shared process
    // must never be stopped, a stopped turn always ends stopped (never lost before or after its turn id), and a
    // release never cuts a turn that has begun
    let runs: u64 = std::env::var("S8_RUST_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
    for seed in 0..runs {
        let fake = HubFake::new("ok", (2, 0), &[]);
        let b = Bare::new(&fake);
        let since = b.chats.epoch();
        for i in 0..2 {
            b.chats.open(&hub_seed_id(i), since).unwrap();
        }
        let mut r = rng(seed + 101);
        let plans: Vec<Vec<(u64, u64)>> = (0..5).map(|_| (0..8).map(|_| (r(1_000), r(15))).collect()).collect();
        let slow: Arc<Ends> = Arc::default();
        let sends: Arc<Ends> = Arc::default();
        let go = Arc::new(std::sync::Barrier::new(5));
        let threads: Vec<_> = plans
            .into_iter()
            .map(|plan| {
                let (chats, go, slow, sends) = (b.chats.clone(), go.clone(), slow.clone(), sends.clone());
                std::thread::spawn(move || {
                    go.wait();
                    for (pick, gap) in plan {
                        std::thread::sleep(Duration::from_millis(gap));
                        random_move(&chats, pick, since, &sends, &slow);
                    }
                })
            })
            .collect();
        threads.into_iter().for_each(|t| t.join().unwrap());
        for (chat, result, took) in slow.lock().unwrap().iter() {
            assert!(matches!(result, Err(CodexError::Stopped | CodexError::NotSent)), "seed {seed}: a stopped turn in {chat} ended {result:?} after {took:?}");
            assert!(*took < Duration::from_secs(3), "seed {seed}: the Stop was lost until the turn ended by itself: {took:?}");
        }
        // no close and a Codex that always answers: a send ends answered, busy (another turn of the chat), or
        // stopped (a Stop move hit it); never cut off (closed), timed out or with Codex dead
        for (chat, result, took) in sends.lock().unwrap().iter() {
            assert!(matches!(result, Ok(_) | Err(CodexError::Busy | CodexError::Stopped | CodexError::NotSent)), "seed {seed}: a send in {chat} ended {result:?} after {took:?}");
        }
        assert_eq!(fake.methods().iter().filter(|m| *m == "initialize").count(), 1, "seed {seed}: the shared process was stopped");
        assert!(b.chats.hub(since).unwrap().alive(), "seed {seed}");
        for i in 0..2 {
            let entry = b.chats.entry(&hub_seed_id(i)).unwrap();
            assert_eq!(entry.turn.phase(), codex::Phase::Idle, "seed {seed}");
            let label = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
            assert!(b.chats.send(&entry, since, label, "check", |_| {}).is_ok(), "seed {seed}: chat {i} lost its route");
        }
        fake.assert_no_process_but_one();
    }
}

/// xorshift: a fixed seed gives the same choices (the seed is in every message)
fn rng(seed: u64) -> impl FnMut(u64) -> u64 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    move |n| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % n
    }
}

/// One random command (by `pick`) on `chats`, noted `since` when it came in
fn random_command(chats: &Chats, pick: u64, since: u64) {
    let key = |i: u64| if i == 3 { "stand-in".to_owned() } else { hub_seed_id(i.into()) };
    let chat = key(pick / 8 % 4);
    match pick % 8 {
        0 => drop(chats.new_chat(since)),
        1 => drop(chats.list(None, since)),
        2..=5 => drop(chats.open(&chat, since)), // opens most: two threads opening one chat is the risky order
        6 => chats.release(&chat),
        _ => {
            if let Some(entry) = chats.entry(&chat) {
                let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
                drop(chats.send(&entry, since, turn, "hi", |_| {}));
            }
        }
    }
}

#[test]
fn seeded_orders_of_start_open_release_send_and_close_across_threads() {
    let runs: u64 = std::env::var("S8_RUST_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
    for seed in 0..runs {
        let fake = HubFake::new("ok", (3, 0), &[]);
        let b = Bare::new(&fake);
        b.chats.chats.lock().unwrap().insert("stand-in".into(), Entry::new(&hub_seed_id(2), None, Arc::new(saved_turns())));
        let mut r = rng(seed + 1);
        // 1: commands from 6 threads at once, in a random order with random gaps
        let plans: Vec<Vec<(u64, u64)>> = (0..6).map(|_| (0..6).map(|_| (r(1_000), r(3))).collect()).collect();
        let go = Arc::new(std::sync::Barrier::new(6));
        let threads: Vec<_> = plans
            .into_iter()
            .map(|plan| {
                let (chats, go) = (b.chats.clone(), go.clone());
                std::thread::spawn(move || {
                    go.wait(); // all at once
                    for (pick, gap) in plan {
                        std::thread::sleep(Duration::from_millis(gap));
                        random_command(&chats, pick, chats.epoch());
                    }
                })
            })
            .collect();
        threads.into_iter().for_each(|t| t.join().unwrap());
        // every chat that is open has its route, and the shared hub is still alive
        let since = b.chats.epoch();
        let open: Vec<(String, Arc<Entry>)> = b.chats.chats.lock().unwrap().iter().map(|(k, e)| (k.clone(), e.clone())).collect();
        for (key, entry) in open {
            if let Some(conv) = entry.live() {
                let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
                assert!(conv.send_turn(turn, "check", SHORT, |_| {}).is_ok(), "seed {seed}: {key} lost its route");
            }
        }
        assert!(b.chats.hub(since).unwrap().alive(), "seed {seed}: the hub was closed by a broken chat");
        fake.assert_no_process_but_one();
        // 2: commands while the window closes. A command that came in before the close never leaves Codex running.
        let stop = Arc::new(AtomicBool::new(false));
        let plans: Vec<Vec<(u64, u64)>> = (0..3).map(|_| (0..6).map(|_| (r(1_000), r(20))).collect()).collect();
        let close_at = r(60);
        let mut threads: Vec<_> = plans
            .into_iter()
            .map(|plan| {
                let (chats, stop) = (b.chats.clone(), stop.clone());
                std::thread::spawn(move || {
                    for (pick, gap) in plan {
                        std::thread::sleep(Duration::from_millis(gap));
                        let since = chats.epoch(); // noted first, then the stop flag (the closer sets it first)
                        if stop.load(Ordering::SeqCst) {
                            return;
                        }
                        random_command(&chats, pick, since);
                    }
                })
            })
            .collect();
        threads.push({
            let (chats, stop) = (b.chats.clone(), stop.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(close_at));
                stop.store(true, Ordering::SeqCst);
                chats.close();
            })
        });
        threads.into_iter().for_each(|t| t.join().unwrap());
        assert!(idle(&b.chats), "seed {seed}: a command started Codex after the close");
        fake.assert_no_process();
        // 3: commands that came in before a close run on while a new hub opens and is used: none of them is
        // served by the new hub (each fails `closed`), whatever the order
        let stale = b.chats.epoch();
        b.chats.close();
        let plans: Vec<Vec<(u64, u64, bool)>> = (0..4).map(|_| (0..6).map(|_| (r(1_000), r(15), r(2) == 0)).collect()).collect();
        let threads: Vec<_> = plans
            .into_iter()
            .map(|plan| {
                let chats = b.chats.clone();
                std::thread::spawn(move || {
                    for (pick, gap, old) in plan {
                        std::thread::sleep(Duration::from_millis(gap));
                        if !old {
                            random_command(&chats, pick, chats.epoch());
                            continue;
                        }
                        let chat = if pick % 4 == 3 { "stand-in".to_owned() } else { hub_seed_id((pick % 4).into()) };
                        let entry = chats.entry(&chat);
                        let sent = entry.map(|e| chats.send(&e, stale, 99, "from before the close", |_| {}));
                        assert!(matches!(sent, None | Some(Err(CodexError::Closed | CodexError::Busy))), "seed {seed}: a send from before the close went out: {sent:?}");
                        assert_eq!(chats.open(&chat, stale).map(|o| o.chat).map_err(|e| e.kind), Err("closed"), "seed {seed}");
                    }
                })
            })
            .collect();
        threads.into_iter().for_each(|t| t.join().unwrap());
        b.chats.close();
        fake.assert_no_process();
    }
}

#[test]
fn error_payloads_are_stable_and_carry_no_codex_text() {
    let p = ErrorPayload::from(&CodexError::TurnFailed { reason: "usageLimitExceeded".into() });
    assert_eq!(serde_json::to_value(&p).unwrap(), json!({ "kind": "turn_failed", "message": "Codex could not answer (usageLimitExceeded)" }));
    assert_eq!(serde_json::to_value(p.in_turn(7).in_chat("c")).unwrap(), json!({ "kind": "turn_failed", "message": "Codex could not answer (usageLimitExceeded)", "turn": 7, "chat": "c" }));
    let folder = ErrorPayload::from(&CodexError::UnsafeFolder("/x/chats".into()));
    assert_eq!((folder.kind, folder.path.as_deref()), ("unsafe_folder", Some("/x/chats")));
    for (e, kind) in [(CodexError::Busy, "busy"), (CodexError::NotRunning, "not_running"), (CodexError::Stopping, "stopping"), (CodexError::BadId, "bad_id"), (CodexError::NotOurs, "not_ours"), (CodexError::Missing, "missing")] {
        assert_eq!(ErrorPayload::from(&e).kind, kind);
    }
    let piece = PiecePayload { chat: "c".into(), turn: 7, item: "m1".into(), text: "Hi".into() };
    assert_eq!(serde_json::to_value(piece).unwrap(), json!({ "chat": "c", "turn": 7, "item": "m1", "text": "Hi" }));
}

// ---- S10: folder chats ----

fn events_named(t: &TestApp, name: &str) -> Vec<Value> {
    t.events.lock().unwrap().iter().filter(|(n, _)| *n == name).map(|(_, p)| p.clone()).collect()
}

/// The `n`th card (from 1), once it has come
fn nth_card(t: &TestApp, n: usize) -> Value {
    wait_for(&t.events, |e| e.iter().filter(|(name, _)| *name == APPROVAL).count() >= n);
    events_named(t, APPROVAL)[n - 1].clone()
}

fn approve(t: &TestApp, chat: &str, card: &Value, decision: &str) -> Result<Value, Value> {
    t.call("chat_approve", json!({ "chat": chat, "turn": card["turn"], "nonce": card["nonce"], "decision": decision }))
}

fn grant(path: &Path) -> Value {
    json!({ "permissions": { "fileSystem": { "entries": [{ "path": { "type": "path", "path": path }, "access": "write" }], "write": [path] } }, "scope": "turn" })
}

fn folder_app(card_timeout: Duration) -> (TestApp, HubFake, crate::testkit::FolderFake) {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    (TestApp::folder(&hub.program(), &folder.program(), card_timeout), hub, folder)
}

#[test]
fn a_folder_chat_shows_its_activity_and_asks_with_cards() {
    let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
    let made = t.call("chat_new", json!({ "folder": t.data.join("project") })).unwrap();
    let chat = made["chat"].as_str().unwrap().to_owned();
    assert_eq!(made["folder"], json!(t.project()), "its real path");
    let out = t.project().join("out.txt");
    let send = t.send_in_background(&chat, &format!("ask files {}", out.display()));
    let first = nth_card(&t, 1);
    assert_eq!((&first["kind"], &first["paths"], &first["chat"], &first["turn"]), (&json!("files"), &json!([{ "path": out, "access": "write" }]), &json!(chat), &json!(1)));
    let wrong = json!({ "turn": 1, "nonce": "0".repeat(32) });
    assert_eq!(approve(&t, &chat, &wrong, "once").unwrap_err()["kind"], "not_waiting");
    assert_eq!(approve(&t, &chat, &json!({ "turn": 2, "nonce": first["nonce"] }), "once").unwrap_err()["kind"], "not_waiting", "another turn");
    approve(&t, &chat, &first, "once").unwrap();
    assert_eq!(approve(&t, &chat, &first, "once").unwrap_err()["kind"], "not_waiting", "taken once");
    approve(&t, &chat, &nth_card(&t, 2), "chat").unwrap(); // the same ask again: allow once is not remembered
    let tool = nth_card(&t, 3);
    assert_eq!((&tool["kind"], &tool["server"], &tool["tool"], &tool["arguments"]), (&json!("mcp"), &json!("demo"), &json!("echo"), &json!("{\"text\":\"hi\"}")));
    approve(&t, &chat, &tool, "chat").unwrap();
    // the second tool call and the patch of the allowed file are answered with no card
    let answer = send.join().unwrap().unwrap();
    let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
    let accept = json!({ "action": "accept", "content": {} });
    assert_eq!(got, json!([grant(&out), grant(&out), accept, accept, no_card(), { "decision": "accept" }]));
    assert_eq!(events_named(&t, APPROVAL).len(), 3);
    let activity = events_named(&t, ACTIVITY);
    assert!(activity.iter().any(|a| a["chat"] == chat.as_str() && a["turn"] == 1 && a["kind"] == "fileChange" && a["item"] == "f7"), "{activity:?}");
    assert!(events_named(&t, APPROVAL_CLOSED).is_empty());
    let start = folder.request("thread/start");
    assert_eq!(start["cwd"], json!(t.project()));
}

/// The whole of one folder turn, in the order the screen sees it: the turn starts, Codex asks, the card shows, the owner
/// answers, Codex goes on, the turn ends (S15 PR 1d follow-up: Tester #113/#114)
#[test]
fn a_folder_turn_is_seen_in_order_it_starts_asks_is_answered_and_ends() {
    let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let out = t.project().join("out.txt");
    let send = t.send_in_background(&chat, &format!("ask files {}", out.display()));
    // the owner answers each card only after it was shown; "answered" marks that moment in the same list of events
    let mut seen = vec![];
    for n in 1..=2 {
        let card = nth_card(&t, n);
        seen.push(card["kind"].as_str().unwrap().to_owned());
        t.events.lock().unwrap().push(("answered", json!({ "nonce": card["nonce"] })));
        approve(&t, &chat, &card, "chat").unwrap(); // "for this chat": the repeats of the same ask need no card
    }
    let answer = send.join().unwrap().unwrap();
    assert_eq!(seen, ["files", "mcp"], "the two cards of the turn, in the order Codex asked");
    let events = t.events.lock().unwrap().clone();
    let order: Vec<&str> = events.iter().map(|(name, _)| *name).collect();
    // each card is shown before its answer; the file change item is reported while the turn runs; done is the last
    assert_eq!(order, [APPROVAL, "answered", APPROVAL, "answered", ACTIVITY, DONE], "{order:?}");
    for (name, payload) in &events {
        if *name != "answered" {
            assert_eq!((&payload["chat"], &payload["turn"]), (&json!(chat), &json!(1)), "{name}: every event names its chat and turn");
        }
    }
    // Codex got the answers in the order it asked, and the done event carries the same text as the command's result
    let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
    let accept = json!({ "action": "accept", "content": {} });
    assert_eq!(got, json!([grant(&out), grant(&out), accept, accept, no_card(), { "decision": "accept" }]));
    assert_eq!(events.last().unwrap().1["text"], answer["text"]);
    // nothing comes after the end of the turn (no card, no activity, no piece)
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(t.events.lock().unwrap().len(), events.len(), "nothing after done");
    assert!(events_named(&t, APPROVAL_CLOSED).is_empty());
}

/// What the four requests that never get a card received (Security 2b): no, or an error for the unknown one
fn no_card() -> Value {
    json!({ "command": { "decision": "decline" }, "unknown": null, "url": { "action": "decline" }, "plain": { "action": "decline" } })
}

#[test]
fn a_card_nobody_answers_is_declined_when_it_times_out() {
    let (t, _hub, _folder) = folder_app(Duration::from_millis(150));
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let out = t.project().join("out.txt");
    let answer = t.send_in_background(&chat, &format!("ask files {}", out.display())).join().unwrap().unwrap();
    let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
    let none = json!({ "permissions": {}, "scope": "turn" });
    let declined = json!({ "action": "decline" });
    assert_eq!(got, json!([none, none, declined, declined, no_card(), { "decision": "decline" }]));
    let closed = events_named(&t, APPROVAL_CLOSED);
    assert_eq!(closed.len(), 5);
    assert!(closed.iter().all(|c| c["reason"] == "timeout" && c["chat"] == chat.as_str()), "{closed:?}");
}

#[test]
fn stop_declines_the_waiting_card_and_every_later_request() {
    let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let send = t.send_in_background(&chat, &format!("ask files {}", t.project().join("out.txt").display()));
    let card = nth_card(&t, 1);
    assert_eq!(t.call("chat_stop", json!({ "chat": chat })), Ok(Value::Null));
    wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == APPROVAL_CLOSED && p["nonce"] == card["nonce"] && p["reason"] == "stopped"));
    // the fake goes on asking (it reads the interrupt only after its turn): each later request is declined
    let answer = send.join().unwrap().unwrap();
    let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
    let none = json!({ "permissions": {}, "scope": "turn" });
    let declined = json!({ "action": "decline" });
    assert_eq!(got, json!([none, none, declined, declined, no_card(), { "decision": "decline" }]));
    assert_eq!(events_named(&t, APPROVAL).len(), 1, "no card after the Stop");
}

#[test]
fn quitting_declines_a_waiting_card_and_stops_the_folder_process() {
    let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let send = t.send_in_background(&chat, &format!("ask files {}", t.project().join("out.txt").display()));
    let card = nth_card(&t, 1);
    assert_eq!(t.call("chat_close", json!({})), Ok(Value::Null));
    wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == APPROVAL_CLOSED && p["nonce"] == card["nonce"] && p["reason"] == "quit"));
    assert_eq!(send.join().unwrap().unwrap_err()["kind"], "closed");
    folder.assert_none_running();
}

/// Lead #75: a Stop for a turn that has not begun yet stops nothing that runs, so it closes no card; a Stop of
/// the running turn closes its card
#[test]
fn a_stop_for_a_turn_not_begun_closes_no_card() {
    let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let send = t.send_in_background(&chat, &format!("ask files {}", t.project().join("out.txt").display()));
    let first = nth_card(&t, 1);
    assert_eq!(t.call("chat_stop", json!({ "chat": chat, "turn": 5 })), Ok(Value::Null));
    std::thread::sleep(Duration::from_millis(100));
    assert!(events_named(&t, APPROVAL_CLOSED).is_empty(), "no card closed");
    approve(&t, &chat, &first, "once").unwrap(); // it still waits for the owner
    let second = nth_card(&t, 2);
    assert_eq!(t.call("chat_stop", json!({ "chat": chat, "turn": 1 })), Ok(Value::Null));
    wait_for(&t.events, |e| e.iter().any(|(n, p)| *n == APPROVAL_CLOSED && p["nonce"] == second["nonce"] && p["reason"] == "stopped"));
    send.join().unwrap().unwrap();
}

/// Security I49: a page load lets an idle chat go, and with it what its "Allow for this chat" allowed; a card still
/// open there is declined
#[test]
fn a_page_load_ends_an_idle_chats_allows_and_declines_its_open_card() {
    let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
    let chats = t.app.state::<Arc<Chats>>();
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let ask = format!("ask files {}", t.project().join("out.txt").display());
    let send = t.send_in_background(&chat, &ask);
    for n in 1..=2 {
        approve(&t, &chat, &nth_card(&t, n), "chat").unwrap();
    }
    send.join().unwrap().unwrap();

    // an idle chat has no card of its own (a turn's end declines them), so one is put there
    let approvals = chats.entry(&chat).unwrap().approvals().unwrap().clone();
    let (reply, answered) = crate::codex::Replier::kept();
    let request = json!({ "id": 900, "method": "mcpServer/elicitation/request", "params": { "threadId": "t", "turnId": "u1", "serverName": "other", "mode": "form",
        "message": "Allow?", "requestedSchema": {}, "_meta": { "codex_approval_kind": "mcp_tool_call", "tool_name": "other", "tool_params": {} } } });
    let (request, responder) = crate::codex::server_request(&request, reply);
    let cx = crate::workspace::approvals::Context { guard: chats.workspace.as_ref().unwrap().guard(), label: 99, items: &Default::default() };
    approvals.request(&request, responder, cx, |_| {});
    assert_eq!(approvals.waiting(), 1);

    chats.page_loaded();
    assert_eq!(approvals.waiting(), 0);
    assert_eq!(answered.lock().unwrap()[0].1, json!({ "action": "decline" }));

    t.call("chat_open", json!({ "chat": chat })).unwrap();
    let send = t.send_in_background(&chat, &ask);
    assert_eq!(nth_card(&t, 3)["kind"], "files", "asked again: the allow ended with the old page");
    t.call("chat_stop", json!({ "chat": chat })).unwrap();
    send.join().unwrap().unwrap();
}

/// Security I49: a page load approves nothing: the card of an answering chat keeps waiting, until the new page's Stop
/// (without a turn) declines it and the chat opens
#[test]
fn a_page_load_approves_nothing_and_an_answering_chats_card_keeps_waiting() {
    let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
    let chats = t.app.state::<Arc<Chats>>();
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let send = t.send_in_background(&chat, &format!("ask files {}", t.project().join("out.txt").display()));
    nth_card(&t, 1);

    chats.page_loaded();
    assert_eq!(t.call("chat_open", json!({ "chat": chat })).unwrap_err()["kind"], "still_answering");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(chats.entry(&chat).unwrap().approvals().unwrap().waiting(), 1, "it still waits");
    assert!(events_named(&t, APPROVAL_CLOSED).is_empty());
    assert_eq!(events_named(&t, APPROVAL).len(), 1, "Codex got no answer, so it asked nothing more");

    t.call("chat_stop", json!({ "chat": chat })).unwrap();
    let answer = send.join().unwrap().unwrap();
    let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
    let (none, declined) = (json!({ "permissions": {}, "scope": "turn" }), json!({ "action": "decline" }));
    assert_eq!(got, json!([none, none, declined, declined, no_card(), { "decision": "decline" }]));
    assert_eq!(t.call("chat_open", json!({ "chat": chat })).unwrap()["loaded"], false);
}

/// Security #75: requests an ended turn left behind are declined before the next turn begins, and a request with
/// no turn id is never this turn's, also an MCP prompt while the turn runs (Lead's ruling, PR 3 probe): no card
#[test]
fn requests_left_from_an_earlier_turn_never_become_cards() {
    let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    t.send_in_background(&chat, "late request").join().unwrap().unwrap();
    std::thread::sleep(Duration::from_millis(200)); // the late requests reach the lane
    let answer = t.send_in_background(&chat, "report late").join().unwrap().unwrap();
    let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
    let none = json!({ "permissions": {}, "scope": "turn" });
    assert_eq!(got, json!([none, { "action": "decline" }, none, { "action": "decline" }]));
    assert!(events_named(&t, APPROVAL).is_empty(), "no card");
}

/// Tester #75: a close that comes after a folder process started but before its chat was kept stops it; the
/// command fails `closed` and leaves nothing running
#[test]
fn a_close_while_a_folder_chat_is_handed_over_stops_its_process() {
    let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    let weak = Arc::downgrade(&chats);
    *chats.before_keep.lock().unwrap() = Some(Box::new(move || weak.upgrade().unwrap().close()));
    assert_eq!(t.call("chat_new", json!({ "folder": t.project() })).unwrap_err()["kind"], "closed");
    assert!(chats.chats.lock().unwrap().is_empty());
    folder.assert_none_running();
}

#[test]
fn a_refused_folder_starts_nothing() {
    let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
    for refused in [t.data.join("data"), t.data.clone(), PathBuf::from("/")] {
        std::fs::create_dir_all(t.data.join("data")).unwrap();
        let err = t.call("chat_new", json!({ "folder": refused })).unwrap_err();
        assert_eq!(err["kind"], "folder_refused", "{refused:?}");
        assert!(err["why"].is_string(), "the screen names the rule: {err}");
    }
    assert_eq!(t.call("chat_new", json!({ "folder": "/" })).unwrap_err()["why"], "system");
    assert!(folder.never_started());
    // without folder chats (not macOS), a folder chat is refused and text-only chats are unchanged
    let plain = TestApp::new(&HubFake::new("ok", (0, 0), &[]).program());
    assert_eq!(plain.call("chat_new", json!({ "folder": t.project() })).unwrap_err()["kind"], "unsafe");
    assert_eq!(plain.call("chat_folders", json!({})).unwrap_err()["kind"], "unsafe");
}

/// Tester #76: a saved folder chat whose folder became a link fails `folder_refused` with the reason and its folder
#[test]
fn reopening_a_folder_chat_whose_folder_is_now_refused_says_why_and_where() {
    let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let real = std::fs::canonicalize(t.project()).unwrap();
    t.call("chat_release", json!({ "chat": chat })).unwrap();
    std::fs::rename(&real, t.data.join("moved")).unwrap();
    std::os::unix::fs::symlink(t.data.join("moved"), &real).unwrap();
    let err = t.call("chat_open", json!({ "chat": chat })).unwrap_err();
    assert_eq!((&err["kind"], &err["why"], &err["path"], &err["chat"]), (&json!("folder_refused"), &json!("symlink"), &json!(real), &json!(chat)));
}

#[test]
fn a_released_folder_chat_reopens_in_its_folder() {
    let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let starts = folder.start_count();
    t.call("chat_release", json!({ "chat": chat })).unwrap();
    folder.assert_none_running();
    let opened = t.call("chat_open", json!({ "chat": chat })).unwrap();
    assert_eq!((&opened["loaded"], &opened["turns"]), (&json!(false), &json!([])));
    let real = std::fs::canonicalize(t.project()).unwrap();
    assert_eq!(opened["folder"], json!(real), "the screen shows its folder");
    assert!(folder.start_count() > starts, "a new folder process");
    assert_eq!(folder.request("thread/resume")["threadId"], json!(chat));
    let again = t.call("chat_open", json!({ "chat": chat })).unwrap();
    assert_eq!((&again["loaded"], &again["folder"]), (&json!(true), &json!(real)));
}

/// S10 "Choose folder…": the dialog's pick passes rule 3 before the screen gets it (its real path); a refused one
/// fails with why and the path picked; cancelled is `None`; without folder chats it fails `unsafe`
#[test]
fn a_chosen_folder_is_checked_before_the_screen_gets_it() {
    let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
    let chats = t.app.state::<Arc<Chats>>();
    let real = std::fs::canonicalize(t.project()).unwrap();
    assert_eq!(chats.chosen_folder(Some(t.project())).unwrap(), Some(real.to_string_lossy().into_owned()));
    assert_eq!(chats.chosen_folder(None).unwrap(), None);
    let err = chats.chosen_folder(Some(PathBuf::from("/"))).unwrap_err();
    assert_eq!((err.kind, err.why, err.path.as_deref()), ("folder_refused", Some("system"), Some("/")));
    let link = t.data.join("link");
    std::os::unix::fs::symlink(t.project(), &link).unwrap();
    assert_eq!(chats.chosen_folder(Some(link)).unwrap_err().why, Some("symlink"));
    assert!(folder.never_started(), "checking starts nothing");
    let plain = TestApp::new(&HubFake::new("ok", (0, 0), &[]).program());
    assert_eq!(plain.app.state::<Arc<Chats>>().chosen_folder(Some(PathBuf::from("/tmp"))).unwrap_err().kind, "unsafe");
}

/// S10 default: a new chat offers the folder of the newest folder chat, while that folder still passes rule 3
/// as it is; else (none, moved, a link now) the chat is text-only
#[test]
fn a_new_chat_takes_the_last_folder_that_still_passes() {
    let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
    let plain = t.call("chat_new", json!({ "last": true })).unwrap();
    assert!(plain.get("folder").is_none() && folder.never_started(), "no folder chat yet: text-only");
    let real = std::fs::canonicalize(t.project()).unwrap();
    let first = t.call("chat_new", json!({ "folder": t.project() })).unwrap();
    assert_eq!(first["folder"], json!(real));
    let other = t.data.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let other = std::fs::canonicalize(other).unwrap();
    t.call("chat_new", json!({ "folder": other })).unwrap();
    assert_eq!(t.call("chat_new", json!({ "last": true })).unwrap()["folder"], json!(other), "the newest");
    std::fs::rename(&other, t.data.join("other-moved")).unwrap();
    assert_eq!(t.call("chat_new", json!({ "last": true })).unwrap()["folder"], json!(real), "a moved one is skipped");
    std::os::unix::fs::symlink(t.data.join("other-moved"), &other).unwrap();
    assert_eq!(t.call("chat_new", json!({ "last": true })).unwrap()["folder"], json!(real), "a link now: skipped");
    assert!(t.call("chat_new", json!({})).unwrap().get("folder").is_none(), "no `last`: text-only, as before");
}

#[test]
fn the_folder_list_shows_only_recorded_chats_codex_confirms_in_a_folder_that_passes() {
    let (t, hub, _folder) = folder_app(CARD_TIMEOUT);
    let project = t.project();
    let id = |n: u32| format!("01a23c62-33c1-7d61-99f5-{n:012x}");
    let thread = |n: u32, cwd: &Path, title: &str| (id(n), json!({ "id": id(n), "cwd": cwd, "createdAt": 1_700_000_000 + n, "updatedAt": 1_700_000_000 + n,
        "preview": title, "missing": false, "turns": [] }));
    let gone = t.data.join("gone");
    std::fs::create_dir_all(&gone).unwrap();
    let gone = std::fs::canonicalize(gone).unwrap();
    // 1 and 2: the app's, saved; 3: recorded, never saved; 4: a CLI thread in the same folder; 5: a folder now refused
    let store: serde_json::Map<String, Value> = [thread(1, &project, "first"), thread(2, &project, "second"), thread(4, &project, "cli"), thread(5, &gone, "moved")].into_iter().collect();
    hub.set_store(&Value::Object(store));
    let chats = t.app.state::<Arc<Chats>>();
    let ws = chats.workspace.as_ref().unwrap();
    for (n, folder) in [(1, &project), (2, &project), (3, &project), (5, &gone)] {
        ws.record().add(&id(n), folder).unwrap();
    }
    std::fs::rename(&gone, t.data.join("data-moved")).unwrap();
    std::os::unix::fs::symlink(t.data.join("data-moved"), &gone).unwrap(); // the folder became a link
    let list = t.call("chat_folders", json!({})).unwrap();
    assert_eq!(list["partial"], false);
    let shown: Vec<(&str, &str, &str)> = list["chats"].as_array().unwrap().iter().map(|c| (c["chat"].as_str().unwrap(), c["title"].as_str().unwrap(), c["folder"].as_str().unwrap())).collect();
    let p = project.to_string_lossy();
    assert_eq!(shown, [(id(2).as_str(), "second", p.as_ref()), (id(1).as_str(), "first", p.as_ref())]);
}

/// Tester #75: no page cap. A recorded chat behind more than 20 pages of CLI threads in its folder is found;
/// with no time left the list says it is partial
#[test]
fn the_folder_list_pages_on_past_many_cli_threads_or_says_it_is_partial() {
    let (t, hub, _folder) = folder_app(CARD_TIMEOUT);
    let project = t.project();
    let id = |n: u32| format!("01a23c62-33c1-7d61-99f5-{n:012x}");
    let thread = |n: u32| (id(n), json!({ "id": id(n), "cwd": project, "createdAt": 1_700_000_000 + n, "updatedAt": 1_700_000_000 + n,
        "preview": format!("t{n}"), "missing": false, "turns": [] }));
    // ours is the oldest; 2,200 newer CLI threads in the same folder fill 22 pages first
    let store: serde_json::Map<String, Value> = (1..=2_201).map(thread).collect();
    hub.set_store(&Value::Object(store));
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    chats.workspace.as_ref().unwrap().record().add(&id(1), &project).unwrap();
    let list = t.call("chat_folders", json!({})).unwrap();
    assert_eq!((list["partial"].clone(), list["chats"][0]["chat"].clone()), (json!(false), json!(id(1))));
    assert!(hub.methods().iter().filter(|m| *m == "thread/list").count() >= 23, "paged past 20 pages");
    let none = chats.folder_list_within(chats.epoch(), Duration::ZERO).unwrap();
    assert_eq!((none.partial, none.chats.len()), (true, 0));
}

/// Tester #76: the time runs out while a page is on its way: the chats found so far stay, and the list is partial
#[test]
fn a_folder_list_that_runs_out_of_time_on_a_page_keeps_what_it_found() {
    let (hub, folder) = (HubFake::new("list_slow", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder(&hub.program(), &folder.program(), CARD_TIMEOUT);
    let project = t.project();
    let id = |n: u32| format!("01a23c62-33c1-7d61-99f5-{n:012x}");
    let thread = |n: u32| (id(n), json!({ "id": id(n), "cwd": project, "createdAt": 1_700_000_000 + n, "updatedAt": 1_700_000_000 + n,
        "preview": format!("t{n}"), "missing": false, "turns": [] }));
    hub.set_store(&Value::Object((1..=150).map(thread).collect()));
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    let record = chats.workspace.as_ref().unwrap().record();
    record.add(&id(1), &project).unwrap(); // on page 2, which comes after 8 s
    record.add(&id(150), &project).unwrap(); // the newest: page 1
    let list = chats.folder_list_within(chats.epoch(), Duration::from_secs(3)).unwrap(); // page 1 in time, also on a busy CI
    assert!(list.partial);
    assert_eq!(list.chats.iter().map(|c| c.info.chat.clone()).collect::<Vec<_>>(), [id(150)]);
}

/// S10 PR 4: Codex's start counts in the list's budget: still starting past it, the list is partial at once; the
/// start goes on, and the next ask finds it ready
#[test]
fn a_hub_still_starting_past_the_budget_makes_the_folder_list_partial() {
    let (hub, folder) = (HubFake::new("start_slow", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder(&hub.program(), &folder.program(), CARD_TIMEOUT);
    let id = "01a23c62-33c1-7d61-99f5-000000000001";
    hub.set_store(&json!({ id: { "id": id, "cwd": t.project(), "createdAt": 1_700_000_000, "updatedAt": 1_700_000_000, "preview": "t", "missing": false, "turns": [] } }));
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    chats.workspace.as_ref().unwrap().record().add(id, &t.project()).unwrap();
    let at = Instant::now();
    let list = chats.folder_list_within(chats.epoch(), Duration::from_millis(500)).unwrap();
    assert!(at.elapsed() < Duration::from_secs(2), "{:?}: the 3 s start is not waited for", at.elapsed());
    assert_eq!((list.partial, list.chats.len()), (true, 0));
    let again = chats.folder_list_within(chats.epoch(), Duration::from_secs(10)).unwrap();
    assert_eq!((again.partial, again.chats.len()), (false, 1));
    assert_eq!(hub.methods().iter().filter(|m| *m == "initialize").count(), 1, "one start, not two");
}

/// Tester #76: a text-only hub that starts (again) drops only its own chats; a folder chat runs in its own process
/// and stays open
#[test]
fn a_new_text_hub_leaves_folder_chats_open() {
    let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let text = t.call("chat_new", json!({})).unwrap()["chat"].as_str().unwrap().to_owned(); // starts the hub now
    let chats = t.app.state::<Arc<Chats>>();
    assert!(chats.entry(&chat).unwrap().conv.lock().unwrap().is_some(), "the folder chat is still open");
    assert!(chats.entry(&text).unwrap().conv.lock().unwrap().is_some());
    let starts = folder.start_count();
    t.send_in_background(&chat, "late request").join().unwrap().unwrap(); // a turn that ends at once
    assert_eq!(folder.start_count(), starts, "no new folder process: it was never dropped");
}

/// Tester #76: `chat_approve` says what was really granted (null for a decline)
#[test]
fn chat_approve_says_what_it_granted() {
    let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let out = t.project().join("out.txt");
    let send = t.send_in_background(&chat, &format!("ask files {}", out.display()));
    assert_eq!(approve(&t, &chat, &nth_card(&t, 1), "once").unwrap(), json!({ "granted": "all" }));
    assert_eq!(approve(&t, &chat, &nth_card(&t, 2), "decline").unwrap(), json!({ "granted": null }));
    assert_eq!(approve(&t, &chat, &nth_card(&t, 3), "chat").unwrap(), json!({ "granted": "all" }));
    assert_eq!(approve(&t, &chat, &nth_card(&t, 4), "decline").unwrap(), json!({ "granted": null })); // the patch
    send.join().unwrap().unwrap();
}

#[test]
fn a_write_rule_3_refuses_with_no_card_leaves_a_blocked_line_with_why() {
    let (t, _hub, _folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let env = t.project().join(".env");
    let missing = t.project().join("missing/a.txt");
    let answer = t.call("chat_send", json!({ "chat": chat, "text": format!("write refused {},{}", env.display(), missing.display()) })).unwrap();
    assert_eq!(answer["text"], json!({ "permissions": {}, "scope": "turn" }).to_string(), "nothing granted");
    assert!(events_named(&t, APPROVAL).is_empty(), "no card");
    let blocked: Vec<Value> = events_named(&t, ACTIVITY).into_iter().filter(|a| a["kind"] == "blocked").collect();
    assert_eq!(
        blocked,
        vec![
            json!({ "chat": chat, "turn": 1, "item": "blocked-1", "kind": "blocked", "phase": "completed", "status": "declined", "detail": { "path": env, "access": "write", "why": "protected" } }),
            json!({ "chat": chat, "turn": 1, "item": "blocked-2", "kind": "blocked", "phase": "completed", "status": "declined", "detail": { "path": missing, "access": "write", "why": "no_folder" } }),
        ]
    );
}

#[test]
fn folder_restart_event_is_sent_for_the_replacement_and_only_that_chat() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let folder = crate::testkit::FolderFake::new("ok");
    let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
    let made = t.call("chat_new", json!({ "folder": t.project() })).unwrap();
    let chat = made["chat"].as_str().unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "first" })).unwrap();
    assert!(events_named(&t, FOLDER_RESTARTED).is_empty());
    t.call("chat_release", json!({ "chat": chat })).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "after release" })).unwrap();
    assert_eq!(events_named(&t, FOLDER_RESTARTED), vec![json!({ "chat": chat })]);
    t.call("chat_send", json!({ "chat": chat, "text": "same process" })).unwrap();
    assert_eq!(events_named(&t, FOLDER_RESTARTED).len(), 1);
}

#[test]
fn a_folder_chat_lists_its_mcp_servers_by_name_and_status_only() {
    let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let servers = t.call("chat_mcp_servers", json!({ "chat": chat })).unwrap();
    assert_eq!(
        servers,
        json!([
            { "name": "demo", "status": "connected" },
            { "name": "drive", "status": "signIn" },
            { "name": "notes", "status": "connected" }, // works, though it could also sign in
            { "name": "mail", "status": "signIn" },
            { "name": "slow", "status": "starting" },
            { "name": "gone", "status": "failed" },
            { "name": "odd", "status": "failed" }, // a status this app doesn't know
            { "name": "red", "status": "connected" }, // escapes stripped, as all Codex text (Security #80)
        ]),
        "both pages; a turned off server and a nameless one left out; no URL, tools or error (rule 5)"
    );
    let asked = folder.requests("mcpServerStatus/list");
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1]["cursor"], "p2");
    // a text-only chat has none to show, and an unknown chat isn't open
    let plain = t.new_chat();
    assert_eq!(t.call("chat_mcp_servers", json!({ "chat": plain })).unwrap_err()["kind"], "not_open");
    assert_eq!(t.call("chat_mcp_servers", json!({ "chat": "nope" })).unwrap_err()["kind"], "not_open");
}

#[test]
fn a_failed_mcp_list_is_an_error_the_screen_can_show() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let folder = crate::testkit::FolderFake::new("list_fails");
    let t = TestApp::folder(&hub.program(), &folder.program(), CARD_TIMEOUT);
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    let err = t.call("chat_mcp_servers", json!({ "chat": chat })).unwrap_err();
    assert!(err["kind"].is_string() && err["kind"] != "not_open", "{err}");
}

// ---- S11: the owner's saved notes ----

/// `developerInstructions` after the time line, which changes from minute to minute
fn after_time(text: &str) -> String {
    let (time, rest) = text.split_once(" UTC.").unwrap();
    assert!(time.starts_with("The current time is "), "{text}");
    rest.to_owned()
}

#[test]
fn saved_notes_reach_new_chats_after_the_apps_rules_and_the_preview_is_what_codex_got() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    let project = t.data.join("project");
    t.call("memory_add", json!({ "text": "Answer in Thai." })).unwrap();
    t.call("memory_add", json!({ "folder": project, "text": "Run npm test first." })).unwrap();
    let header = crate::memory::HEADER;

    // a text-only chat: all chats only, after the time line
    t.new_chat();
    let told = hub.start_instructions().last().unwrap().as_str().unwrap().to_owned();
    let line = crate::memory::suggest::INSTRUCTION;
    assert_eq!(after_time(&told), format!("\n{line}\n\n{header}\n\n## All chats\n- Answer in Thai."));
    let preview = t.call("memory_preview", json!({})).unwrap();
    assert_eq!(preview["notes"], json!(format!("{header}\n\n## All chats\n- Answer in Thai.")));
    assert!(told.ends_with(preview["notes"].as_str().unwrap()), "the preview's notes are the end of what Codex got");
    assert_eq!(preview["codexFile"], Value::Null, "no Codex folder was named, so no file of the real ~/.codex is read (S26 L8)");
    assert_eq!(preview["codexDir"], Value::Null, "and no folder is named");

    // a folder chat: the S10 rules, then all chats, then this folder
    t.call("chat_new", json!({ "folder": project })).unwrap();
    let told = folder.request("thread/start")["developerInstructions"].as_str().unwrap().to_owned();
    let rules = after_time(&crate::workspace::folder_preamble());
    assert_eq!(after_time(&told), format!("{rules}\n\n{header}\n\n## All chats\n- Answer in Thai.\n\n## This folder: project\n- Run npm test first."));
    let preview = t.call("memory_preview", json!({ "folder": project })).unwrap();
    assert!(told.ends_with(preview["notes"].as_str().unwrap()), "{told}");
    assert!(preview["notes"].as_str().unwrap().contains("## This folder: project"), "the folder's notes too");

    // an edit reaches new chats only: the next one is told the new text
    let id = t.call("memory_list", json!({})).unwrap()["notes"][0]["id"].clone();
    t.call("memory_edit", json!({ "id": id, "text": "Answer in English." })).unwrap();
    t.new_chat();
    assert!(hub.start_instructions().last().unwrap().as_str().unwrap().ends_with("- Answer in English."));
}

/// I33: a chat's preview is what that chat is told: its bot's notes beside its folder's, and nothing when its bot is not known
#[test]
fn s33_i33_a_bot_chats_preview_keeps_the_folder_and_an_unknown_bot_has_no_notes() {
    use crate::bots::{Bot, Bots};
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::build(|data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&folder.program(), data);
        let memory = Memory::at(data).with_bots(Arc::new(Bots::at(data)));
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_memory(memory).with_bots(Bots::at(data)))
    });
    let bots = Bots::at(&t.data);
    let bot = bots.add(&Bot { name: "Scribe".into(), ..Bot::default_bot() }).unwrap().id;
    bots.bind("mine", &bot).unwrap();
    let project = t.data.join("project");
    t.call("memory_add", json!({ "bot": bot, "text": "Sign as Scribe." })).unwrap();
    t.call("memory_add", json!({ "folder": project, "text": "Run npm test first." })).unwrap();
    let notes = || t.call("memory_preview", json!({ "chat": "mine", "folder": project })).unwrap()["notes"].as_str().unwrap().to_owned();
    Memory::model_at(&t.data).add_model(&crate::memory::Scope::All, "Model memory is off.", "claude", "c1", false).unwrap();
    let told = notes();
    assert!(!told.contains("Model memory is off."), "{told}");
    assert!(told.contains("## This bot\n- Sign as Scribe.") && told.contains("## This folder: project\n- Run npm test first."), "{told}");
    // the Memory page opened from Bot settings has no chat: the bot and its work folder together
    let fresh = t.call("memory_preview", json!({ "bot": bot, "folder": project })).unwrap();
    assert_eq!(fresh["notes"], json!(told));

    std::fs::write(t.data.join("bots").join("bots.json"), "not json").unwrap();
    assert_eq!(notes(), "", "a chat with no bot right is told no notes, so none are shown");
}

/// I82: the preview is the text a new chat is told, so the memories the model saved are in it too
#[test]
fn s33_i82_the_preview_has_the_models_memories_that_new_chats_are_told() {
    use crate::bots::{Bot, Bots, Who};
    use crate::memory::Scope;
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::build(|data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&folder.program(), data);
        let bots = Arc::new(Bots::at(data));
        let chats = Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws))
            .with_memory(Memory::at(data).with_bots(bots.clone()))
            .with_model_memory(Memory::model_at(data).with_bots(bots))
            .with_bots(Bots::at(data));
        crate::app_with(mock_builder(), chats)
    });
    let bots = Bots::at(&t.data);
    let bot = bots.add(&Bot { name: "Scribe".into(), ..Bot::default_bot() }).unwrap().id;
    bots.bind("mine", &bot).unwrap();
    let project = t.project();
    let model = Memory::model_at(&t.data).with_bots(Arc::new(Bots::at(&t.data)));
    model.add_model(&Scope::All, "The site is built with Vite.", "claude", "c1", true).unwrap();
    model.add_model(&Scope::Bot(bot.clone()), "Drafts go in the drafts folder.", "codex", "c2", false).unwrap();
    model.add_model(&Scope::Folder(project.clone()), "Uses pnpm.", "codex", "c3", false).unwrap();
    let notes = |args: Value| t.call("memory_preview", args).unwrap()["notes"].as_str().unwrap().to_owned();

    // Default: a text chat, then a folder chat, against what Codex really got
    t.new_chat();
    let told = hub.start_instructions().last().unwrap().as_str().unwrap().to_owned();
    let shown = notes(json!({}));
    assert!(shown.contains("The site is built with Vite.") && told.ends_with(&shown), "{shown:?}\n{told}");
    assert!(!shown.contains("drafts folder") && !shown.contains("pnpm"), "{shown}");
    t.call("chat_new", json!({ "folder": project })).unwrap();
    let told = folder.request("thread/start")["developerInstructions"].as_str().unwrap().to_owned();
    let shown = notes(json!({ "folder": project }));
    assert!(shown.contains("Uses pnpm.") && told.ends_with(&shown), "{shown:?}\n{told}");

    // a bot, by its chat and (from Bot settings) by its id, against what Claude is told
    let shown = notes(json!({ "chat": "mine", "folder": project }));
    assert!(shown.contains("drafts folder") && shown.contains("Uses pnpm.") && shown.contains("Vite"), "{shown}");
    assert_eq!(notes(json!({ "bot": bot, "folder": project })), shown);
    let chats = t.app.state::<Arc<Chats>>();
    let told = chats.claude_told(Some(&project), &Who::Bot(bot.clone())).0.unwrap();
    assert!(told.contains(&shown), "{shown:?}\n{told}");

    // the guards stay: another bot's name for this chat, and a chat whose bot can't be known
    assert_eq!(t.call("memory_preview", json!({ "chat": "mine", "bot": "default" })).unwrap_err()["kind"], "bot_mismatch");
    std::fs::write(t.data.join("bots").join("bots.json"), "not json").unwrap();
    assert_eq!(notes(json!({ "chat": "mine", "folder": project })), "");
    assert_eq!(t.call("memory_preview", json!({ "bot": bot })).unwrap_err()["kind"], "bot_unsafe");
}

/// The Memory page's list of folders: every folder that has a memory, the owner's or the model's, and is still allowed
#[test]
fn memory_folders_are_the_folders_that_have_a_memory() {
    use crate::memory::Scope;
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::build(|data| {
        for dir in ["project", "mine", "theirs", "empty", "gone", "broken", "linked", "moved"] {
            std::fs::create_dir_all(data.join(dir)).unwrap();
        }
        let ws = Workspace::for_tests(&folder.program(), data);
        let chats = Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_memory(Memory::at(data)).with_model_memory(Memory::model_at(data));
        crate::app_with(mock_builder(), chats)
    });
    let answer = || t.call("memory_folders", json!({}));
    let folders = || answer().map(|v| (serde_json::from_value::<Vec<PathBuf>>(v["folders"].clone()).unwrap(), v["unreadable"].as_u64().unwrap()));
    let missing = || answer().map(|v| (v["hidden"].as_u64().unwrap(), v["failed"].clone()));
    assert_eq!(folders().unwrap(), (vec![], 0));
    assert!(!t.data.join("memory").exists() && !t.data.join("memory-model").exists(), "listing makes nothing");
    let at = |name: &str| std::fs::canonicalize(t.data.join(name)).unwrap();
    let (mine, theirs, empty, gone, broken) = (at("mine"), at("theirs"), at("empty"), at("gone"), at("broken"));
    let (linked, moved) = (at("linked"), at("moved"));
    let (owner, model) = (Memory::at(&t.data), Memory::model_at(&t.data));
    owner.add(&Scope::All, "for every chat").unwrap();
    for f in [&mine, &gone, &broken, &linked, &moved] {
        owner.add(&Scope::Folder(f.clone()), "a note").unwrap();
    }
    for f in [&mine, &theirs] {
        model.add_model(&Scope::Folder(f.clone()), "a memory", "codex", "c1", false).unwrap();
    }
    let note = owner.add(&Scope::Folder(empty.clone()), "soon deleted").unwrap();
    owner.delete(&Scope::Folder(empty.clone()), &note.id).unwrap();
    // refused by the guard: a folder that is gone, and one that is now a link to another
    std::fs::remove_dir(&gone).unwrap();
    std::fs::remove_dir(&moved).unwrap();
    std::os::unix::fs::symlink(&mine, &moved).unwrap();
    // three files that are not believed: not JSON, a link, and a name that is not its folder's
    let files = t.data.join("memory").join("folders");
    let of = |name: &str| std::fs::read_dir(&files).unwrap().map(|e| e.unwrap().path()).find(|p| std::fs::read_to_string(p).unwrap().contains(&format!("/{name}\""))).unwrap();
    std::fs::copy(of("mine"), files.join(format!("{}.json", "0".repeat(64)))).unwrap();
    let link = of("linked");
    std::fs::rename(&link, t.data.join("elsewhere.json")).unwrap();
    std::os::unix::fs::symlink(t.data.join("elsewhere.json"), &link).unwrap();
    std::fs::write(of("broken"), "not json").unwrap();
    // one folder once, sorted; the two the guard refuses are counted, never named
    assert_eq!(folders().unwrap(), (vec![mine.clone(), theirs.clone()], 3));
    assert_eq!(missing().unwrap(), (2, json!([])));

    // a store that can't be trusted never hides the other's folders (I86), either way round
    let trust = |dir: &Path, mode| std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
    let models = t.data.join("memory-model").join("folders");
    trust(&files, 0o755);
    assert_eq!(folders().unwrap(), (vec![mine.clone(), theirs.clone()], 0));
    assert_eq!(missing().unwrap().1, json!(["owner"]));
    let err = t.call("memory_list", json!({ "folder": mine })).unwrap_err();
    assert_eq!((err["kind"].as_str(), err["path"].as_str()), (Some("memory_unsafe"), Some("folders")));
    trust(&files, 0o700);
    trust(&models, 0o755);
    assert_eq!(folders().unwrap(), (vec![mine.clone()], 3));
    assert_eq!(missing().unwrap().1, json!(["model"]));
    // both: an error, told by name, never where it is
    trust(&files, 0o755);
    let err = folders().unwrap_err();
    assert_eq!((err["kind"].as_str(), err["path"].as_str()), (Some("memory_unsafe"), Some("folders")));
    trust(&files, 0o700);
    trust(&models, 0o700);

    // past the most it names, the rest are counted
    for n in 0..100 {
        std::fs::create_dir(t.data.join(format!("z{n:03}"))).unwrap();
        owner.add(&Scope::Folder(at(&format!("z{n:03}"))), "a note").unwrap();
    }
    assert_eq!((folders().unwrap().0.len(), missing().unwrap().0), (100, 4));
}

/// The one-list Memory page reads each group by itself: a group that can't be read fails alone, and is never an empty list
#[test]
fn a_memory_group_that_cannot_be_read_fails_alone() {
    use crate::bots::{Bot, Bots};
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::build(|data| {
        let bots = Arc::new(Bots::at(data));
        let chats = Chats::new(&hub.program(), data.join("chats")).with_memory(Memory::at(data).with_bots(bots)).with_bots(Bots::at(data));
        crate::app_with(mock_builder(), chats)
    });
    let bots = Bots::at(&t.data);
    let [broken, fine] = ["Scribe", "Coder"].map(|name| bots.add(&Bot { name: name.into(), ..Bot::default_bot() }).unwrap().id);
    t.call("memory_add", json!({ "bot": broken, "text": "Sign as Scribe." })).unwrap();
    t.call("memory_add", json!({ "bot": fine, "text": "Test first." })).unwrap();
    let files = std::fs::read_dir(t.data.join("memory").join("bots")).unwrap().map(|e| e.unwrap().path());
    let file = files.into_iter().find(|p| std::fs::read_to_string(p).unwrap().contains("Sign as Scribe.")).unwrap();
    std::fs::write(&file, "not json").unwrap();
    let count = |body| t.call("memory_list", body).map(|v| v["notes"].as_array().unwrap().len());

    let err = count(json!({ "bot": broken })).unwrap_err();
    assert_eq!((err["kind"].as_str(), err["path"].as_str()), (Some("memory_unsafe"), file.file_name().unwrap().to_str()));
    assert!(!err.to_string().contains(t.data.to_str().unwrap()), "no store path: {err}");
    assert_eq!((count(json!({ "bot": fine })).unwrap(), count(json!({})).unwrap()), (1, 0));

    // a bot being deleted is read and written by nobody
    bots.mark_deleting(&fine).unwrap();
    assert_eq!(count(json!({ "bot": fine })).unwrap_err()["kind"], "memory_not_allowed");
    assert_eq!(t.call("memory_add", json!({ "bot": fine, "text": "late" })).unwrap_err()["kind"], "memory_not_allowed");

    std::fs::write(t.data.join("bots").join("bots.json"), "not json").unwrap();
    let err = count(json!({ "bot": broken })).unwrap_err();
    assert_eq!((err["kind"].as_str(), err["path"].as_str()), (Some("bot_unsafe"), Some("bots.json")));
}

/// S26 PR 3: one preview for every engine: the notes both are told, and each engine's own file with its state. A file the
/// app reads and does not send (Claude's) never has its text in the preview
#[test]
fn memory_preview_is_the_notes_and_each_engines_file_with_its_state() {
    use std::os::unix::fs::PermissionsExt;
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::build(|data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let home = data.join("fake-home/.claude");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(home.join("CLAUDE.md"), "Call me Boss CONDOR.").unwrap();
        let codex = data.join("fake-home/.codex");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(codex.join("AGENTS.md"), "Be brief, CODEX sample.").unwrap();
        let ws = Workspace::for_tests(&folder.program(), data);
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_memory(Memory::at(data)).with_claude_home(Some(home)).with_codex_home(Some(codex)))
    });
    t.call("memory_add", json!({ "text": "Answer in Thai." })).unwrap();
    let header = crate::memory::HEADER;
    let preview = t.call("memory_preview", json!({})).unwrap();
    assert_eq!(preview["notes"], json!(format!("{header}\n\n## All chats\n- Answer in Thai.")));
    assert_eq!(preview["claudeFile"], json!({ "name": "CLAUDE.md", "state": "sent", "text": "Call me Boss CONDOR.", "cut": false }));
    // S26 L8: the Codex file is the one in the folder the app was given, never the real `~/.codex`
    assert_eq!(preview["codexFile"], json!({ "name": "AGENTS.md", "state": "sent", "text": "Be brief, CODEX sample.", "cut": false }));
    // the heading names the folder that was read (the one the app was given), not a fixed `~/.codex`
    assert!(preview["codexDir"].as_str().unwrap().ends_with("fake-home/.codex"), "{}", preview["codexDir"]);
    // what a new Claude chat is told holds the same notes, then the file
    let told = t.app.state::<Arc<Chats>>().claude_instructions(None).unwrap();
    assert!(told.contains(preview["notes"].as_str().unwrap()) && told.ends_with("Call me Boss CONDOR."), "{told}");
    // an old caller that still names an engine gets the same answer
    assert_eq!(t.call("memory_preview", json!({ "engine": "claude" })).unwrap()["notes"], preview["notes"]);
    // every state of the Claude file, and never its text unless it is sent
    let file = t.data.join("fake-home/.claude/CLAUDE.md");
    let state = |t: &TestApp| t.call("memory_preview", json!({})).unwrap()["claudeFile"].clone();
    for (text, want) in [("", "empty"), (" \n", "empty"), ("my token: sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789", "secret"), (&"x ".repeat(40_000), "too_long")] {
        std::fs::write(&file, text).unwrap();
        let got = state(&t);
        assert_eq!((got["state"].clone(), got["text"].clone()), (json!(want), Value::Null), "{want}");
    }
    std::fs::write(&file, "ok").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
    assert_eq!(state(&t)["state"], "permissions");
    std::fs::remove_file(&file).unwrap();
    assert_eq!(state(&t), json!({ "name": "CLAUDE.md", "state": "missing", "text": null, "cut": false }));
    std::fs::write(t.data.join("elsewhere.md"), "x").unwrap();
    std::os::unix::fs::symlink(t.data.join("elsewhere.md"), &file).unwrap();
    assert_eq!(state(&t)["state"], "link");
}

#[test]
fn memory_commands_check_in_rust_and_never_echo_a_secret() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    let project = t.data.join("project");
    let key = concat!("sk-", "proj", "AbCdEfGhIjKlMnOpQrStUv12"); // made up
    let err = t.call("memory_add", json!({ "text": format!("my key {key}") })).unwrap_err();
    assert_eq!(err["kind"], "secret_detected");
    assert!(!err.to_string().contains(key));
    assert_eq!(t.call("memory_add", json!({ "text": "x".repeat(501) })).unwrap_err()["kind"], "memory_too_long");
    assert_eq!(t.call("memory_add", json!({ "text": "  " })).unwrap_err()["kind"], "memory_empty");
    // a folder must pass rule 3 now
    let refused = t.call("memory_list", json!({ "folder": t.data.join("data") })).unwrap_err();
    assert_eq!(refused["kind"], "folder_refused");
    assert_eq!(t.call("memory_add", json!({ "folder": "/", "text": "x" })).unwrap_err()["kind"], "folder_refused");
    // ids never cross scopes
    let all = t.call("memory_add", json!({ "text": "Answer in Thai." })).unwrap();
    assert_eq!(t.call("memory_edit", json!({ "folder": project, "id": all["id"], "text": "moved" })).unwrap_err()["kind"], "memory_not_found");
    assert_eq!(t.call("memory_delete", json!({ "folder": project, "id": all["id"] })).unwrap_err()["kind"], "memory_not_found");
    assert_eq!(t.call("memory_list", json!({ "folder": project })).unwrap()["notes"], json!([]));
    // delete, then Undo puts it back where it was
    let two = t.call("memory_add", json!({ "text": "Be brief." })).unwrap();
    t.call("memory_delete", json!({ "id": all["id"] })).unwrap();
    t.call("memory_restore", json!({ "text": "Answer in Thai.", "at": 0 })).unwrap();
    let list = t.call("memory_list", json!({})).unwrap();
    let texts: Vec<_> = list["notes"].as_array().unwrap().iter().map(|n| n["text"].as_str().unwrap().to_owned()).collect();
    assert_eq!(texts, ["Answer in Thai.", "Be brief."]);
    assert_eq!((list["bytes"].as_u64(), list["limit"].as_u64()), (Some(24), Some(8192)));
    assert_eq!(t.call("memory_restore", json!({ "text": format!("again {key}"), "at": 0 })).unwrap_err()["kind"], "secret_detected");
    let _ = two;
    // nothing of the secret is on disk
    let global = std::fs::read_to_string(t.data.join("memory/global.json")).unwrap();
    assert!(!global.contains(key));
}

#[test]
fn without_a_store_chats_are_told_no_notes_and_the_memory_commands_say_so() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    let told = hub.start_instructions().last().unwrap().as_str().unwrap().to_owned();
    assert_eq!(after_time(&told), format!("\n{}", crate::memory::suggest::INSTRUCTION), "the time and the suggestion line only");
    assert_eq!(t.call("memory_list", json!({})).unwrap_err()["kind"], "memory_unavailable");
    // a block is still cut from the answer, but no suggestion is offered: it could not be saved
    let answer = t.call("chat_send", json!({ "chat": chat, "text": format!("say:Ok.\n{}", block(&["- Answer in Thai."])) })).unwrap();
    assert_eq!(answer["parts"], json!(["Ok."]));
    assert!(events_named(&t, SUGGESTION).is_empty());
}

// ---- S13: the context ring ----

fn contexts(t: &TestApp) -> Vec<Value> {
    events_named(t, CONTEXT)
}

#[test]
fn each_turn_reports_the_context_it_used_and_the_window_before_done() {
    let hub = HubFake::new("usage", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let (a, b) = (t.new_chat(), t.new_chat());
    t.call("chat_send", json!({ "chat": a, "text": "one" })).unwrap();
    t.call("chat_send", json!({ "chat": a, "text": "two" })).unwrap();
    t.call("chat_send", json!({ "chat": b, "text": "in B" })).unwrap();
    // the last call's tokens (12,000 + 500 per turn), not the sum; the window as Codex said it; each chat's own turn
    assert_eq!(
        contexts(&t),
        [
            json!({ "chat": a, "turn": 1, "used": 12_500, "window": 475_000 }),
            json!({ "chat": a, "turn": 2, "used": 13_000, "window": 475_000 }),
            json!({ "chat": b, "turn": 1, "used": 12_500, "window": 475_000 }),
        ]
    );
    // before `chat://done`, so the ring is current when the turn reads Ready
    let order: Vec<_> = t.events.lock().unwrap().iter().filter(|(n, p)| [DONE, CONTEXT].contains(n) && p["chat"] == a.as_str()).map(|(n, _)| *n).collect();
    assert_eq!(order, [CONTEXT, DONE, CONTEXT, DONE]);
}

// ---- S19: the notice that the context was compacted ----

fn compacted(t: &TestApp) -> Vec<Value> {
    events_named(t, COMPACTED)
}

#[test]
fn a_compaction_of_the_running_turn_is_sent_once_before_done_and_nothing_is_kept() {
    let hub = HubFake::new("compact", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "two" })).unwrap();
    assert_eq!(compacted(&t), [json!({ "chat": chat, "turn": 1 }), json!({ "chat": chat, "turn": 2 })], "one per turn, with the turn's number");
    let order: Vec<_> = t.events.lock().unwrap().iter().filter(|(n, _)| [DONE, COMPACTED].contains(n)).map(|(n, _)| *n).collect();
    assert_eq!(order, [COMPACTED, DONE, COMPACTED, DONE]);
}

#[test]
fn a_compaction_of_another_turn_and_a_chat_that_never_compacts_send_nothing() {
    let hub = HubFake::new("compact_stale", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    assert_eq!(compacted(&t), [json!({ "chat": chat, "turn": 1 })], "the older turn's item is not this turn's");
    let plain = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&plain.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    assert!(compacted(&t).is_empty());
}

#[test]
fn a_manual_compaction_sends_the_notice_and_the_new_context_and_takes_no_turn_number() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    assert_eq!(t.call("chat_compact", json!({ "chat": chat })).unwrap(), json!(null));
    assert_eq!(compacted(&t), [json!({ "chat": chat, "turn": 1 })]);
    assert_eq!(contexts(&t).last().unwrap(), &json!({ "chat": chat, "turn": 1, "used": 4000, "window": 475000 }));
    let again = t.call("chat_send", json!({ "chat": chat, "text": "two" })).unwrap();
    assert_eq!(again["turn"], 2, "the compaction did not use a turn number");
}

#[test]
fn a_refused_or_failed_compaction_is_an_error_and_the_chat_stays_usable() {
    for (mode, kind) in [("compact_refused", "rpc"), ("compact_failed", "turn_failed")] {
        let hub = HubFake::new(mode, (0, 0), &[]);
        let t = TestApp::new(&hub.program());
        let chat = t.new_chat();
        t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
        let err = t.call("chat_compact", json!({ "chat": chat })).unwrap_err();
        assert_eq!((&err["kind"], &err["chat"]), (&json!(kind), &json!(chat)), "{mode}");
        assert!(compacted(&t).is_empty(), "{mode}: no notice without a compaction");
        t.call("chat_send", json!({ "chat": chat, "text": "two" })).unwrap();
    }
}

/// How many times the shared Codex process was started (its `initialize` calls)
fn starts(hub: &HubFake) -> usize {
    hub.methods().iter().filter(|m| *m == "initialize").count()
}

#[test]
fn a_compaction_that_starts_no_turn_is_an_error_and_the_shared_codex_keeps_running() {
    let hub = HubFake::new("compact_silent", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    let err = t.call("chat_compact", json!({ "chat": chat })).unwrap_err();
    assert_eq!((&err["kind"], &err["chat"]), (&json!("compaction_not_started"), &json!(chat)));
    assert!(compacted(&t).is_empty());
    t.call("chat_send", json!({ "chat": chat, "text": "two" })).unwrap();
    assert_eq!(starts(&hub), 1, "the process was not killed for it (Security I25)");
}

#[test]
fn another_turns_item_and_end_during_a_compaction_are_not_this_ones() {
    let hub = HubFake::new("compact_foreign", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    t.call("chat_compact", json!({ "chat": chat })).unwrap();
    assert_eq!(compacted(&t).len(), 1, "one notice, from its own turn");
}

#[test]
fn a_stop_ends_a_running_compaction_a_steer_never_joins_it_and_the_chat_stays_usable() {
    let hub = HubFake::new("compact_slow", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    let (webview, body) = (t.webview.clone(), json!({ "chat": chat }));
    let running = std::thread::spawn(move || invoke(&webview, "chat_compact", body));
    let until = Instant::now() + SHORT;
    while !hub.methods().iter().any(|m| m == "thread/compact/start") {
        assert!(Instant::now() < until, "the compaction was not asked for");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(300));
    // label 0 is the compaction's own: no message steers it (Security I24)
    assert_eq!(t.call("chat_steer", json!({ "chat": chat, "text": "x", "turn": 0 })).unwrap_err()["kind"], "busy");
    t.call("chat_stop", json!({ "chat": chat })).unwrap();
    assert_eq!(running.join().unwrap().unwrap_err()["kind"], "stopped");
    assert!(compacted(&t).is_empty());
    t.call("chat_send", json!({ "chat": chat, "text": "two" })).unwrap();
    assert_eq!(starts(&hub), 1);
}

#[test]
fn a_compaction_while_a_turn_runs_is_busy_and_an_unknown_chat_is_not_open() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    let slow = t.send_in_background(&chat, "stay");
    wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == PIECE));
    assert_eq!(t.call("chat_compact", json!({ "chat": chat })).unwrap_err()["kind"], "busy");
    assert!(!hub.methods().iter().any(|m| m == "thread/compact/start"), "a busy chat sends nothing");
    t.call("chat_stop", json!({ "chat": chat })).unwrap();
    assert_eq!(slow.join().unwrap().unwrap_err()["kind"], "stopped", "the refused compaction did not take the running turn's guard");
    assert!(compacted(&t).is_empty());
    // the turn's guard is free again: the compaction now runs, and a send after it is not busy
    t.call("chat_compact", json!({ "chat": chat })).unwrap();
    assert_eq!(compacted(&t).len(), 1);
    t.call("chat_send", json!({ "chat": chat, "text": "next" })).unwrap();
    assert_eq!(t.call("chat_compact", json!({ "chat": "nope" })).unwrap_err()["kind"], "not_open");
}

#[test]
fn no_window_from_codex_is_sent_as_none_and_a_fake_without_usage_sends_no_event() {
    let hub = HubFake::new("usage_nowindow", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    assert_eq!(contexts(&t), [json!({ "chat": chat, "turn": 1, "used": 12_500, "window": null })]);
    let plain = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&plain.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    assert!(contexts(&t).is_empty(), "no usage reported: nothing is sent");
}

#[test]
fn a_stopped_turn_still_reports_its_context_and_each_turn_reports_its_own_numbers() {
    let hub = HubFake::new("usage", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    let slow = t.send_in_background(&chat, "slow please");
    wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == PIECE));
    assert_eq!(t.call("chat_stop", json!({ "chat": chat })), Ok(Value::Null));
    assert_eq!(slow.join().unwrap().unwrap_err()["kind"], "stopped");
    assert_eq!(contexts(&t), [json!({ "chat": chat, "turn": 1, "used": 12_500, "window": 475_000 })]);
    t.call("chat_send", json!({ "chat": chat, "text": "again" })).unwrap();
    assert_eq!(contexts(&t).iter().map(|c| (c["turn"].clone(), c["used"].clone())).collect::<Vec<_>>(), [(json!(1), json!(12_500)), (json!(2), json!(13_000))]);
}

#[test]
fn the_context_goes_out_when_codex_reports_it_with_the_running_turns_number_not_when_the_turn_ends() {
    let hub = HubFake::new("usage_early", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    let slow = t.send_in_background(&chat, "slow please");
    // the report came before the first piece, so it is out while the turn is still running (Tester, #97 round 1)
    wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == CONTEXT));
    assert!(events_named(&t, DONE).is_empty() && !slow.is_finished(), "the turn has not ended");
    assert_eq!(contexts(&t), [json!({ "chat": chat, "turn": 1, "used": 12_500, "window": 475_000 })]);
    assert_eq!(t.call("chat_stop", json!({ "chat": chat })), Ok(Value::Null));
    assert_eq!(slow.join().unwrap().unwrap_err()["kind"], "stopped");
    assert_eq!(contexts(&t).len(), 1, "no second report at the end: nothing was kept to send later");
}

#[test]
fn a_report_of_another_turn_is_never_sent_and_a_request_that_ran_no_turn_sends_nothing() {
    let hub = HubFake::new("usage_stale", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    // the stale report (99,999 of "an-older-turn") is not this turn's: only the real one goes out
    assert_eq!(contexts(&t), [json!({ "chat": chat, "turn": 1, "used": 12_500, "window": 475_000 })]);
    // a request that is too long never starts a turn, and never takes the last turn's numbers: no event
    let too_long = "x".repeat(crate::codex::MAX_TEXT_BYTES + 1);
    assert_eq!(t.call("chat_send", json!({ "chat": chat, "text": too_long })).unwrap_err()["kind"], "text_too_long");
    // the next real turn reports its own numbers (turn 3: the refused request used number 2)
    t.call("chat_send", json!({ "chat": chat, "text": "two" })).unwrap();
    assert_eq!(contexts(&t).iter().map(|c| (c["turn"].clone(), c["used"].clone())).collect::<Vec<_>>(), [(json!(1), json!(12_500)), (json!(3), json!(13_000))], "only turns that ran report");
}

// ---- S14: the model and effort a chat picks ----

fn set_model(t: &TestApp, chat: &str, model: &str, effort: Option<&str>) -> Result<Value, Value> {
    t.call("chat_model_set", json!({ "chat": chat, "model": model, "effort": effort }))
}

fn ids(list: &Value) -> Vec<String> {
    list["models"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn the_model_list_is_every_page_without_hidden_models_and_with_each_models_efforts() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let list = t.call("models_list", json!({})).unwrap();
    assert_eq!(ids(&list), ["fake-alpha", "fake-beta", "fake-plain"], "two pages in Codex's order; the hidden one is left out");
    let alpha = &list["models"][0];
    assert_eq!((alpha["name"].clone(), alpha["isDefault"].clone(), alpha["defaultEffort"].clone()), (json!("Fake Alpha"), json!(true), json!("medium")));
    assert_eq!(alpha["efforts"], json!([{ "effort": "low", "description": "low thinking" }, { "effort": "medium", "description": "medium thinking" }, { "effort": "high", "description": "high thinking" }]));
    assert_eq!(list["models"][1]["efforts"].as_array().unwrap().len(), 2);
    // a model with nothing to choose: no efforts, and its "none" default is not one of them
    assert_eq!((list["models"][2]["efforts"].clone(), list["models"][2]["defaultEffort"].clone()), (json!([]), Value::Null));
    assert_eq!(hub.methods().iter().filter(|m| *m == "model/list").count(), 2);
}

#[test]
fn a_failed_model_list_is_an_error_without_codex_text_and_leaves_no_list_to_pick_from() {
    let hub = HubFake::new("models_fail", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    let err = t.call("models_list", json!({})).unwrap_err();
    assert_eq!(err["kind"], "rpc");
    assert!(!err.to_string().contains("model list failed"), "{err}");
    assert_eq!(set_model(&t, &chat, "fake-alpha", Some("high")).unwrap_err()["kind"], "bad_model");
    // no list: nothing is sent, and the chat shows no pick
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    assert_eq!(hub.turn_picks(), [json!({})]);
    assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], Value::Null);
}

#[test]
fn only_a_model_and_effort_pair_of_the_latest_list_can_be_picked_and_the_pick_is_made_from_the_lists_words() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    assert_eq!(set_model(&t, &chat, "fake-beta", Some("low")).unwrap_err()["kind"], "bad_model", "no list asked for yet");
    t.call("models_list", json!({})).unwrap();
    assert_eq!(set_model(&t, &chat, "fake-beta", Some("low")).unwrap(), json!({ "model": "fake-beta", "effort": "low" }));
    for (m, e) in [("fake-beta", Some("high")), ("fake-beta", None), ("fake-plain", Some("low")), ("fake-hidden", Some("low")), ("nope", Some("low")), ("", None), ("FAKE-BETA", Some("low")), ("fake-beta", Some("LOW")), ("fake-beta\n", Some("low"))] {
        assert_eq!(set_model(&t, &chat, m, e).unwrap_err()["kind"], "bad_model", "{m} {e:?}");
    }
    assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], json!({ "model": "fake-beta", "effort": "low" }), "a refused pick changes nothing");
    assert_eq!(set_model(&t, &chat, "fake-plain", None).unwrap(), json!({ "model": "fake-plain", "effort": null }));
    assert_eq!(set_model(&t, "no-such-chat", "fake-beta", Some("low")).unwrap_err()["kind"], "not_open");
}

#[test]
fn the_next_message_carries_the_pick_and_a_chat_without_one_sends_neither_and_the_thread_keeps_what_it_got() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("models_list", json!({})).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "no pick yet" })).unwrap();
    set_model(&t, &chat, "fake-beta", Some("minimal")).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "with a pick" })).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "and again" })).unwrap();
    set_model(&t, &chat, "fake-plain", None).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "no effort to send" })).unwrap();
    assert_eq!(
        hub.turn_picks(),
        [json!({}), json!({ "model": "fake-beta", "effort": "minimal" }), json!({ "model": "fake-beta", "effort": "minimal" }), json!({ "model": "fake-plain" })]
    );
}

#[test]
fn in_use_is_what_the_thread_runs_on_and_the_pick_is_never_shown_as_in_use() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    let state = |t: &TestApp| t.call("chat_model", json!({ "chat": chat })).unwrap();
    // a chat before its first message is not saved: Codex has nothing to read, so there is no in-use value
    assert_eq!(state(&t), json!({ "pick": null, "inUse": null }));
    t.call("models_list", json!({})).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "first" })).unwrap();
    assert_eq!(state(&t), json!({ "pick": null, "inUse": { "model": "fake-alpha", "effort": "medium" } }));
    // picked, not sent yet: the pick shows as the pick, in use is still what the thread has
    set_model(&t, &chat, "fake-beta", Some("low")).unwrap();
    assert_eq!(state(&t), json!({ "pick": { "model": "fake-beta", "effort": "low" }, "inUse": { "model": "fake-alpha", "effort": "medium" } }));
    t.call("chat_send", json!({ "chat": chat, "text": "second" })).unwrap();
    assert_eq!(state(&t), json!({ "pick": { "model": "fake-beta", "effort": "low" }, "inUse": { "model": "fake-beta", "effort": "low" } }));
    // a chat Codex let go of has no in-use value
    t.call("chat_release", json!({ "chat": chat })).unwrap();
    assert_eq!(state(&t)["inUse"], Value::Null);
    assert_eq!(t.call("chat_model", json!({ "chat": "no-such-chat" })).unwrap_err()["kind"], "not_open");
}

#[test]
fn a_pick_made_while_a_turn_runs_applies_from_the_next_turn_and_a_new_chat_starts_with_the_last_pick() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("models_list", json!({})).unwrap();
    let slow = t.send_in_background(&chat, "slow please");
    wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == PIECE));
    set_model(&t, &chat, "fake-alpha", Some("high")).unwrap(); // while the first turn runs
    assert_eq!(t.call("chat_stop", json!({ "chat": chat })), Ok(Value::Null));
    assert_eq!(slow.join().unwrap().unwrap_err()["kind"], "stopped");
    t.call("chat_send", json!({ "chat": chat, "text": "next" })).unwrap();
    assert_eq!(hub.turn_picks(), [json!({}), json!({ "model": "fake-alpha", "effort": "high" })], "the running turn kept what it started with");
    // a chat made now starts with the last pick; one made while the list failed does not
    let fresh = t.new_chat();
    assert_eq!(t.call("chat_model", json!({ "chat": fresh })).unwrap()["pick"], json!({ "model": "fake-alpha", "effort": "high" }));
    t.call("chat_send", json!({ "chat": fresh, "text": "hello" })).unwrap();
    assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-alpha", "effort": "high" }));
}

#[test]
fn a_folder_chat_sends_its_pick_too_and_the_pick_is_checked_against_the_hubs_list() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    let project = t.project();
    let chat = t.call("chat_new", json!({ "folder": project })).unwrap()["chat"].as_str().unwrap().to_owned();
    t.call("chat_send", json!({ "chat": chat, "text": "say:one" })).unwrap();
    t.call("models_list", json!({})).unwrap();
    set_model(&t, &chat, "fake-beta", Some("minimal")).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "say:two" })).unwrap();
    let sent: Vec<Value> = folder.requests("turn/start").iter().map(|p| json!({ "model": p["model"], "effort": p["effort"] })).collect();
    assert_eq!(sent, [json!({ "model": null, "effort": null }), json!({ "model": "fake-beta", "effort": "minimal" })]);
}

#[test]
fn when_the_model_list_fails_after_a_pick_nothing_is_sent_and_the_pick_comes_back_with_the_list() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("models_list", json!({})).unwrap();
    set_model(&t, &chat, "fake-beta", Some("low")).unwrap();
    // the list is asked again and fails (the fake has no way to fail on demand, so the latest list is emptied as that does)
    *t.app.state::<Arc<Chats>>().models.lock().unwrap() = None;
    assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], Value::Null, "an unsent pick is not shown without a list");
    let carried = t.new_chat();
    assert_eq!(t.call("chat_model", json!({ "chat": carried })).unwrap()["pick"], Value::Null);
    t.call("chat_send", json!({ "chat": chat, "text": "no list" })).unwrap();
    assert_eq!(hub.turn_picks(), [json!({})], "nothing that was not in the latest list is sent");
    t.call("models_list", json!({})).unwrap();
    assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], json!({ "model": "fake-beta", "effort": "low" }));
    t.call("chat_send", json!({ "chat": chat, "text": "list is back" })).unwrap();
    assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-beta", "effort": "low" }));
}

// Tester, #105 round 1
#[test]
fn a_list_that_fails_while_the_chat_is_opened_again_decides_what_the_turn_sends() {
    let hub = HubFake::new("resume_wait", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "first" })).unwrap(); // saved, with no pick: Codex's own
    t.call("models_list", json!({})).unwrap();
    set_model(&t, &chat, "fake-beta", Some("low")).unwrap();
    t.call("chat_release", json!({ "chat": chat })).unwrap();
    hub.wait_for_method("thread/unsubscribe");
    let send = t.send_in_background(&chat, "after the release");
    hub.wait_for_held_resume(); // the chat is being opened again; the turn has not been sent
    // the list failed meanwhile (a failed ask empties the latest list, as `refresh_models` does)
    let chats = t.app.state::<Arc<Chats>>();
    let ticket = chats.models_ticket.fetch_add(1, Ordering::SeqCst) + 1;
    chats.keep_models(ticket, None);
    hub.let_resume_go();
    send.join().unwrap().unwrap();
    assert_eq!(hub.turn_picks(), [json!({}), json!({})], "nothing that was not in the latest list is sent");
    // and with the list back before the send, the saved pick goes
    t.call("models_list", json!({})).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "list is back" })).unwrap();
    assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-beta", "effort": "low" }));
}

#[test]
fn an_older_model_list_ask_that_fails_late_never_replaces_a_newer_list() {
    let t = TestApp::new(&HubFake::new("ok", (0, 0), &[]).program());
    let chats = t.app.state::<Arc<Chats>>();
    let list = Arc::new(vec![ModelInfo { id: "m".into(), name: "M".into(), description: None, default_effort: None, is_default: true, efforts: vec![] }]);
    let (first, second) = (chats.models_ticket.fetch_add(1, Ordering::SeqCst) + 1, chats.models_ticket.fetch_add(1, Ordering::SeqCst) + 1);
    chats.keep_models(second, Some(list.clone()));
    chats.keep_models(first, None); // the older ask fails after the newer one answered
    assert_eq!(chats.latest_models(), Some(list.clone()));
    let third = chats.models_ticket.fetch_add(1, Ordering::SeqCst) + 1;
    chats.keep_models(third, None); // a newer ask that fails does empty it
    assert_eq!(chats.latest_models(), None);
    chats.keep_models(first, Some(list)); // and an older answer does not bring it back
    assert_eq!(chats.latest_models(), None);
}

#[test]
fn an_archived_chat_keeps_its_pick_for_when_it_is_opened_again_and_a_deleted_one_does_not() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "saved" })).unwrap();
    t.call("models_list", json!({})).unwrap();
    set_model(&t, &chat, "fake-beta", Some("low")).unwrap(); // picked, not sent
    t.call("chat_archive", json!({ "chat": chat })).unwrap();
    t.call("chat_unarchive", json!({ "chat": chat })).unwrap();
    t.call("chat_open", json!({ "chat": chat })).unwrap();
    let shown = t.call("chat_model", json!({ "chat": chat })).unwrap();
    assert_eq!(shown["pick"], json!({ "model": "fake-beta", "effort": "low" }));
    t.call("chat_send", json!({ "chat": chat, "text": "again" })).unwrap();
    assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-beta", "effort": "low" }));
    // taken back once: archive and open again with no new pick keeps the same
    t.call("chat_archive", json!({ "chat": chat })).unwrap();
    t.call("chat_delete", json!({ "chat": chat, "archived": true })).unwrap();
    assert!(t.app.state::<Arc<Chats>>().parked_picks.lock().unwrap().is_empty(), "a deleted chat's pick is gone");
}

#[test]
fn a_new_chat_starts_with_the_default_when_the_last_pick_is_no_longer_in_the_list() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("models_list", json!({})).unwrap();
    set_model(&t, &chat, "fake-beta", Some("low")).unwrap();
    let alpha = ModelInfo { id: "fake-alpha".into(), name: "Alpha".into(), description: None, default_effort: Some("medium".into()), is_default: true, efforts: vec![models::EffortInfo { effort: "medium".into(), description: None }] };
    let chats = t.app.state::<Arc<Chats>>();
    let ticket = chats.models_ticket.fetch_add(1, Ordering::SeqCst) + 1;
    chats.keep_models(ticket, Some(Arc::new(vec![alpha]))); // the list answers again without Beta
    let fresh = t.new_chat();
    assert_eq!(t.call("chat_model", json!({ "chat": fresh })).unwrap()["pick"], json!({ "model": "fake-alpha", "effort": "medium" }));
    assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], json!({ "model": "fake-alpha", "effort": "medium" }), "an old chat, too");
}

#[test]
fn the_model_list_stops_at_the_most_models_the_app_keeps_and_asks_for_no_later_page() {
    let hub = HubFake::new("models_many", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let list = t.call("models_list", json!({})).unwrap();
    assert_eq!(list["models"].as_array().unwrap().len(), 100);
    assert_eq!(hub.methods().iter().filter(|m| *m == "model/list").count(), 1, "the page after the cap, which would fail, is never asked for");
}

// EL, #105 follow-up: the root fixes
#[test]
fn a_message_goes_with_the_pick_saved_when_its_send_came_in_not_one_made_while_the_chat_is_opened_again() {
    let hub = HubFake::new("resume_wait", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "first" })).unwrap();
    t.call("models_list", json!({})).unwrap();
    set_model(&t, &chat, "fake-alpha", Some("high")).unwrap();
    t.call("chat_release", json!({ "chat": chat })).unwrap();
    hub.wait_for_method("thread/unsubscribe");
    let send = t.send_in_background(&chat, "sent with Alpha, High");
    hub.wait_for_held_resume(); // the send came in with Alpha/High and waits for the chat to open
    set_model(&t, &chat, "fake-beta", Some("low")).unwrap(); // picked while it waits: for the next message
    assert_eq!(t.call("chat_model", json!({ "chat": chat })).unwrap()["pick"], json!({ "model": "fake-beta", "effort": "low" }), "and shown as the pick");
    hub.let_resume_go();
    send.join().unwrap().unwrap();
    assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-alpha", "effort": "high" }));
    t.call("chat_send", json!({ "chat": chat, "text": "next" })).unwrap();
    assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-beta", "effort": "low" }), "the next message takes the newer pick");
}

#[test]
fn the_pick_a_send_came_in_with_is_checked_again_against_the_list_when_turn_start_goes_out() {
    let hub = HubFake::new("resume_wait", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "first" })).unwrap();
    t.call("models_list", json!({})).unwrap();
    set_model(&t, &chat, "fake-beta", Some("low")).unwrap();
    t.call("chat_release", json!({ "chat": chat })).unwrap();
    hub.wait_for_method("thread/unsubscribe");
    let send = t.send_in_background(&chat, "held");
    hub.wait_for_held_resume();
    // the list answers again meanwhile, without Beta: what was picked is not sent, the list's default is
    let chats = t.app.state::<Arc<Chats>>();
    let alpha = ModelInfo { id: "fake-alpha".into(), name: "Alpha".into(), description: None, default_effort: Some("medium".into()), is_default: true, efforts: vec![models::EffortInfo { effort: "medium".into(), description: None }] };
    let ticket = chats.next_models_ticket();
    chats.keep_models(ticket, Some(Arc::new(vec![alpha])));
    hub.let_resume_go();
    send.join().unwrap().unwrap();
    assert_eq!(hub.turn_picks().last().unwrap(), &json!({ "model": "fake-alpha", "effort": "medium" }));
}

#[test]
fn an_archived_chat_that_a_new_thread_stands_in_for_keeps_its_pick_under_codexs_own_thread_id() {
    let fake = HubFake::new("ok", (2, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let (real, screen) = (hub_seed_id(1), hub_seed_id(7)); // the screen's id is a valid id of a thread Codex never had
    // the screen knows the chat as `screen`; Codex's thread for it is `real` (see `Entry`)
    let entry = Entry::new(&real, None, Arc::new(saved_turns()));
    *entry.pick.lock().unwrap() = Some(Pick { model: "fake-beta".into(), effort: Some("low".into()) });
    b.chats.chats.lock().unwrap().insert(screen.clone(), entry);
    b.chats.manage(&screen, since, ChatCommand::Archive).unwrap();
    assert!(b.chats.entry(&screen).is_none());
    assert_eq!(b.chats.parked_picks.lock().unwrap().keys().collect::<Vec<_>>(), [&real], "parked under Codex's id, not the screen's");
    b.chats.manage(&real, since, ChatCommand::Unarchive).unwrap();
    b.chats.open(&real, since).unwrap(); // the list and the open use the real id
    let back = b.chats.entry(&real).unwrap();
    assert_eq!(*back.pick.lock().unwrap(), Some(Pick { model: "fake-beta".into(), effort: Some("low".into()) }));
    assert!(b.chats.parked_picks.lock().unwrap().is_empty(), "taken back once");
    // a delete of the real thread drops the pick parked under the real one
    b.chats.manage(&real, since, ChatCommand::Archive).unwrap();
    assert_eq!(b.chats.parked_picks.lock().unwrap().len(), 1);
    b.chats.manage(&real, since, ChatCommand::Delete { archived: true }).unwrap();
    assert!(b.chats.parked_picks.lock().unwrap().is_empty());
}

/// Archive drops the chat's entry, but the screen keeps the id a new thread stood in for: Unarchive, open and Delete from
/// Archived still reach that thread in the same session, and each list shows the chat once, under that id
#[test]
fn an_archived_folder_chat_with_a_stand_in_thread_is_reached_by_the_screens_id() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("resume_missing"));
    let t = TestApp::build(|data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&folder.program(), data);
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)))
    });
    let project = t.project();
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    // a new chat, let go before its first message: the send makes a new thread stand in for it
    let stand_in = || {
        let chat = t.call("chat_new", json!({ "folder": project })).unwrap()["chat"].as_str().unwrap().to_owned();
        chats.release(&chat);
        t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
        let thread = chats.entry(&chat).unwrap().thread.lock().unwrap().clone();
        assert_ne!(thread, chat);
        chats.release(&chat);
        (chat, thread)
    };
    let (back, gone) = (stand_in(), stand_in());
    folder.set_mode("ok"); // the new threads are saved: they resume
    // the list fake reads its saved threads when it starts, which is at the first command below
    hub.set_store(&Value::Object([&back.1, &gone.1].into_iter().map(|id| (id.clone(), json!({ "id": id, "cwd": project,
        "createdAt": 1_700_000_000, "updatedAt": 1_700_000_000, "preview": "say:ok", "missing": false, "turns": [] }))).collect()));
    let rows = |archived: bool| {
        let mut ids: Vec<String> = chats.screen_folders(chats.epoch(), archived).unwrap().chats.into_iter().map(|c| c.info.chat).collect();
        ids.sort();
        ids
    };
    let sorted = |mut ids: Vec<String>| {
        ids.sort();
        ids
    };
    for chat in [&back.0, &gone.0] {
        t.call("chat_archive", json!({ "chat": chat })).unwrap();
    }
    assert_eq!((rows(false), rows(true)), (vec![], sorted(vec![back.0.clone(), gone.0.clone()])));

    t.call("chat_unarchive", json!({ "chat": back.0 })).unwrap();
    assert_eq!((rows(false), rows(true)), (vec![back.0.clone()], vec![gone.0.clone()]));
    assert_eq!(t.call("chat_open", json!({ "chat": back.0 })).unwrap()["chat"], back.0);
    assert_eq!(*chats.entry(&back.0).unwrap().thread.lock().unwrap(), back.1);

    t.call("chat_delete", json!({ "chat": gone.0, "archived": true })).unwrap();
    assert_eq!((rows(false), rows(true)), (vec![back.0.clone()], vec![]));
}

/// The same for a text chat, whose stand-in comes from a first message Codex never answered
#[test]
fn an_archived_text_chat_with_a_stand_in_thread_is_reached_by_the_screens_id() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let stand_in = || {
        let chat = b.chats.new_chat(since).unwrap().chat;
        assert!(send_on(&b.chats, &chat, since, 1, "mute please", Duration::from_millis(600)).join().unwrap().is_err());
        send_on(&b.chats, &chat, since, 2, "again", SHORT).join().unwrap().unwrap();
        let thread = b.chats.entry(&chat).unwrap().thread.lock().unwrap().clone();
        assert_ne!(thread, chat);
        (chat, thread)
    };
    let rows = |archived: bool| {
        let mut ids: Vec<String> = b.chats.screen_list(None, since, archived).unwrap().chats.into_iter().map(|c| c.chat).collect();
        ids.sort();
        ids
    };
    let (back, gone) = (stand_in(), stand_in());
    for chat in [&back.0, &gone.0] {
        b.chats.manage(chat, since, ChatCommand::Archive).unwrap();
    }
    let mut both = vec![back.0.clone(), gone.0.clone()];
    both.sort();
    assert_eq!((rows(false), rows(true)), (vec![], both));

    b.chats.manage(&back.0, since, ChatCommand::Unarchive).unwrap();
    assert_eq!((rows(false), rows(true)), (vec![back.0.clone()], vec![gone.0.clone()]));
    assert_eq!(b.chats.open(&back.0, since).unwrap().chat, back.0);
    assert_eq!(*b.chats.entry(&back.0).unwrap().thread.lock().unwrap(), back.1);

    b.chats.manage(&gone.0, since, ChatCommand::Delete { archived: true }).unwrap();
    assert_eq!((rows(false), rows(true)), (vec![back.0.clone()], vec![]));
}

#[test]
fn the_parked_picks_stop_at_the_cap_and_a_taken_back_one_makes_room() {
    let b = Bare::new(&HubFake::new("ok", (0, 0), &[]));
    let entry = Entry::new("t", None, Arc::new(Turns::default()));
    *entry.pick.lock().unwrap() = Some(Pick { model: "m".into(), effort: None });
    for i in 0..=PARKED_PICKS {
        b.chats.park_pick(&format!("thread-{i}"), &entry);
    }
    let parked = b.chats.parked_picks.lock().unwrap().len();
    assert_eq!(parked, PARKED_PICKS, "the 257th is not kept");
    assert!(!b.chats.parked_picks.lock().unwrap().contains_key(&format!("thread-{PARKED_PICKS}")));
    let fresh = Entry::new("t", None, Arc::new(Turns::default()));
    b.chats.restore_pick("thread-0", &fresh);
    assert_eq!(*fresh.pick.lock().unwrap(), Some(Pick { model: "m".into(), effort: None }));
    b.chats.park_pick("one-more", &entry);
    assert_eq!(b.chats.parked_picks.lock().unwrap().len(), PARKED_PICKS, "room again");
    // a chat with no pick parks nothing
    let none = Entry::new("t", None, Arc::new(Turns::default()));
    b.chats.parked_picks.lock().unwrap().clear();
    b.chats.park_pick("none", &none);
    assert!(b.chats.parked_picks.lock().unwrap().is_empty());
}

#[test]
fn a_model_list_answer_that_comes_in_while_a_close_counts_is_not_kept_and_is_closed() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&hub);
    let list = Arc::new(vec![]);
    let (ticket, since) = (b.chats.next_models_ticket(), b.chats.epoch());
    let chats = b.chats.clone();
    // the close is counting (it holds the lock it counts under) when the answer comes: the answer waits for it
    let slot = b.chats.hub.lock().unwrap();
    let late = std::thread::spawn(move || chats.finish_models(ticket, since, Ok(list)));
    std::thread::sleep(std::time::Duration::from_millis(100));
    b.chats.closes.fetch_add(1, Ordering::SeqCst);
    drop(slot);
    assert!(matches!(late.join().unwrap(), Err(CodexError::Closed)));
    assert!(b.chats.latest_models().is_none(), "nothing of a closed window's ask is kept");
}

#[test]
fn a_model_list_answer_that_comes_after_a_close_is_closed_even_when_it_answered_well() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&hub);
    let (old, old_since) = (b.chats.next_models_ticket(), b.chats.epoch());
    let answer = b.chats.refresh_models(old, old_since).unwrap(); // the old ask has its answer, but is held before the check
    b.chats.close();
    let (fresh, since) = (b.chats.next_models_ticket(), b.chats.epoch());
    assert_eq!(b.chats.refresh_models(fresh, since).unwrap().len(), 3);
    let kept = b.chats.latest_models().unwrap();
    // released late: not a success with an old list, and the new one stays
    assert!(matches!(b.chats.finish_models(old, old_since, Ok(answer)), Err(CodexError::Closed)));
    assert!(Arc::ptr_eq(&kept, &b.chats.latest_models().unwrap()));
}

#[test]
fn a_model_list_ask_from_before_a_close_never_changes_the_list_asked_after_it() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&hub);
    // an ask came in, then the window closed before its worker ran
    let (old, old_since) = (b.chats.next_models_ticket(), b.chats.epoch());
    b.chats.close();
    // after the close the list is asked again and answers
    let (fresh, since) = (b.chats.next_models_ticket(), b.chats.epoch());
    assert_eq!(b.chats.refresh_models(fresh, since).unwrap().len(), 3);
    assert!(b.chats.latest_models().is_some());
    // the old ask runs late: its hub is gone, it fails, and it must not empty the new list
    assert!(matches!(b.chats.refresh_models(old, old_since), Err(CodexError::Closed)));
    assert!(b.chats.latest_models().is_some());
    // also when it took its number late (a worker that ran after the new ask): the close is what rules it out
    let late = b.chats.next_models_ticket();
    assert!(matches!(b.chats.refresh_models(late, old_since), Err(CodexError::Closed)));
    assert_eq!(b.chats.latest_models().unwrap().len(), 3);
}

// ---- S11 PR 3: notes Codex proposes ----

fn block(lines: &[&str]) -> String {
    format!("{}\n{}\n```", crate::memory::suggest::OPEN, lines.join("\n"))
}

fn suggestions(t: &TestApp, chat: &str) -> Vec<Value> {
    events_named(t, SUGGESTION).into_iter().filter(|s| s["chat"] == chat).collect()
}

#[test]
fn s28_a_text_chat_with_the_memory_tools_proposes_through_its_tool_and_the_gate_stays_out_of_its_text() {
    let hub = HubFake::new("memory", (0, 0), &[]);
    let t = {
        let program = hub.program();
        TestApp::build(move |data| {
            std::fs::create_dir_all(data.join("project")).unwrap();
            let ws = Workspace::for_tests(&program, data);
            let chats = Chats::with_workspace(&program, data.join("chats"), Some(ws))
                .with_memory(Memory::at(data))
                .with_model_memory(Memory::model_at(data));
            crate::app_with(mock_builder(), chats)
        })
    };
    let chat = t.new_chat();
    // the model asks to save one note through its tool, and then answers with text that looks like the old block
    let call = json!({ "id": 700, "method": "item/tool/call", "params": { "arguments": { "text": "Answer in Thai." }, "callId": "c1",
        "namespace": null, "threadId": "$THREAD", "tool": "memory_save", "turnId": "$TURN" } });
    hub.script(&json!([call]));
    let said = format!("say:Sure.\n\n{}", block(&["- Not from the tool."]));
    let answer = t.call("chat_send", json!({ "chat": chat, "text": said })).unwrap();
    assert!(answer["text"].as_str().unwrap().contains("thoth-memory-suggest"), "the Gate does not cut the text of a chat with tools: {answer}");
    wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == SUGGESTION));
    let offered = suggestions(&t, &chat);
    assert_eq!(offered.iter().map(|s| s["text"].clone()).collect::<Vec<_>>(), [json!("Answer in Thai.")], "only the tool's proposal, never the block: {offered:?}");
    assert!(t.call("memory_list", json!({})).unwrap()["notes"].as_array().unwrap().is_empty(), "nothing is saved before the owner accepts");
    // Accept saves it into the model's store as Codex's note, and the owner's store stays the owner's
    let id = offered[0]["suggestionId"].clone();
    let saved = t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id })).unwrap();
    assert_eq!(saved["text"], "Answer in Thai.");
    let model = Memory::model_at(&t.data);
    let notes = model.list(&crate::memory::Scope::All).unwrap().notes;
    assert_eq!(notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["Answer in Thai."]);
    assert!(Memory::at(&t.data).list(&crate::memory::Scope::All).unwrap().notes.is_empty());
}

#[test]
fn s28_a_codex_folder_chat_with_the_memory_tools_saves_to_its_folder_and_proposes_all_chats_as_a_card() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = {
        let (hub, folder) = (hub.program(), folder.program());
        TestApp::build(move |data| {
            std::fs::create_dir_all(data.join("project")).unwrap();
            let ws = Workspace::for_tests(&folder, data);
            crate::app_with(mock_builder(), Chats::with_workspace(&hub, data.join("chats"), Some(ws)).with_memory(Memory::at(data)).with_model_memory(Memory::model_at(data)))
        })
    };
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    assert_eq!(folder.request("thread/start")["dynamicTools"].as_array().map(Vec::len), Some(3));
    let call = |id: u64, args: Value| json!({ "id": id, "method": "item/tool/call", "params": { "arguments": args, "callId": format!("c{id}"),
        "namespace": null, "threadId": "$THREAD", "tool": "memory_save", "turnId": "$TURN" } });
    folder.script(&json!([call(700, json!({ "text": "uses pnpm" })), call(701, json!({ "text": "Answer in Thai.", "all_chats": true }))]));
    t.call("chat_send", json!({ "chat": chat, "text": "memory script" })).unwrap();
    wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == SUGGESTION));
    let offered = suggestions(&t, &chat);
    assert_eq!(offered.iter().map(|s| s["text"].clone()).collect::<Vec<_>>(), [json!("Answer in Thai.")], "only the All-chats save is a card: {offered:?}");
    let model = Memory::model_at(&t.data);
    assert!(model.list(&crate::memory::Scope::All).unwrap().notes.is_empty(), "nothing in All before the owner accepts");
    let kept = model.list(&crate::memory::Scope::Folder(t.project())).unwrap().notes;
    assert_eq!(kept.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["uses pnpm"], "the folder save is kept with no card");
    assert!(Memory::at(&t.data).list(&crate::memory::Scope::All).unwrap().notes.is_empty());
}

#[test]
fn a_text_chat_proposes_into_all_chats_and_never_shows_the_block() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    let chat = t.new_chat();
    // the opening line comes split over two pieces
    let said = "say:Sure, noted.\n\n```thoth-|memory-suggest\n- Answer in Thai.\n- Use tabs.\n```\n";
    let answer = t.call("chat_send", json!({ "chat": chat, "text": said })).unwrap();
    assert_eq!((answer["text"].clone(), answer["parts"].clone()), (json!("Sure, noted."), json!(["Sure, noted."])));
    wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == SUGGESTION).count() == 2);
    let live: String = events_named(&t, PIECE).iter().map(|p| p["text"].as_str().unwrap().to_owned()).collect();
    assert_eq!(live, "Sure, noted.\n\n", "the block never streams");
    let done = events_named(&t, DONE);
    assert_eq!(done[0]["parts"], json!(["Sure, noted."]));
    let offered = suggestions(&t, &chat);
    assert_eq!(offered.iter().map(|s| s["text"].clone()).collect::<Vec<_>>(), [json!("Answer in Thai."), json!("Use tabs.")]);
    assert!(offered.iter().all(|s| s["turn"] == 1 && s.get("folder").is_none() && s["suggestionId"].as_str().unwrap().len() == 32), "{offered:?}");
    assert_ne!(offered[0]["suggestionId"], offered[1]["suggestionId"]);
    // the order of events: the answer first, then its suggestions
    let names: Vec<_> = t.events.lock().unwrap().iter().map(|(n, _)| *n).filter(|n| [DONE, SUGGESTION].contains(n)).collect();
    assert_eq!(names, [DONE, SUGGESTION, SUGGESTION]);

    // Accept saves into all chats, once
    let (a, b) = (offered[0]["suggestionId"].clone(), offered[1]["suggestionId"].clone());
    let saved = t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": a })).unwrap();
    assert_eq!(saved["text"], "Answer in Thai.");
    assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": a })).unwrap_err()["kind"], "suggestion_gone");
    assert_eq!(t.call("memory_suggestion_dismiss", json!({ "chat": chat, "suggestionId": a })).unwrap_err()["kind"], "suggestion_gone");
    // Dismiss, once
    t.call("memory_suggestion_dismiss", json!({ "chat": chat, "suggestionId": b })).unwrap();
    assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": b })).unwrap_err()["kind"], "suggestion_gone");
    let notes = t.call("memory_list", json!({})).unwrap()["notes"].clone();
    assert_eq!(notes.as_array().unwrap().iter().map(|n| n["text"].clone()).collect::<Vec<_>>(), [json!("Answer in Thai.")]);
    // a made-up id, or one in another chat, is gone too
    assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": "0".repeat(32) })).unwrap_err()["kind"], "suggestion_gone");
    assert_eq!(t.call("memory_suggestion_save", json!({ "chat": "nope", "suggestionId": a })).unwrap_err()["kind"], "suggestion_gone");

    // opened again from Codex's saved history: shown without the block, and nothing is offered again
    t.call("chat_release", json!({ "chat": chat })).unwrap();
    let opened = t.call("chat_open", json!({ "chat": chat })).unwrap();
    let answers: Vec<_> = opened["turns"].as_array().unwrap().iter().flat_map(|t| t["items"].as_array().unwrap().clone()).filter(|i| i["kind"] == "answer").collect();
    assert_eq!(answers.iter().map(|i| i["text"].clone()).collect::<Vec<_>>(), [json!("Sure, noted.")]);
    assert_eq!(events_named(&t, SUGGESTION).len(), 2);
}

#[test]
fn a_steered_turn_shows_the_same_parts_live_when_done_and_in_history() {
    // Tester #93 round 2: part 1 ends with a block, a steer, then part 2 (Engineering Lead's ruling: live == history)
    let b = block(&["- x"]);
    let parts = vec![format!("first\n{b}\n"), "second".to_owned()];
    let mut gate = crate::memory::suggest::Gate::default();
    let live: Vec<String> = parts.iter().enumerate().map(|(i, p)| gate.pass(&format!("m{i}"), p).trim_end().to_owned()).collect();
    let (done, notes) = Chats::split_answer(parts.clone());
    let turn = json!({ "status": "completed", "items": [
        { "type": "userMessage", "content": [{ "type": "text", "text": "go" }] },
        { "type": "agentMessage", "text": parts[0] },
        { "type": "userMessage", "content": [{ "type": "text", "text": "and then" }] },
        { "type": "agentMessage", "text": parts[1] },
    ] });
    let history: Vec<String> = crate::codex::history_turn(&turn).items.into_iter().filter(|i| i.kind == "answer").map(|i| i.text).collect();
    assert_eq!(live, ["first", "second"]);
    assert_eq!(done, live);
    assert_eq!(history, live);
    assert!(notes.is_empty(), "part 1 opens no card");
}

#[test]
fn a_turn_that_fails_after_a_complete_block_never_shows_it() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    // Tester #93 round 2: the block is complete (with and without a last newline), then Codex dies
    for (n, end) in ["```", "```\n"].into_iter().enumerate() {
        let chat = t.new_chat();
        t.call("chat_send", json!({ "chat": chat, "text": format!("say:Hi.\n|```thoth-memory-suggest\n- x\n{end}|<die>") })).unwrap_err();
        let seen: Vec<_> = t.events.lock().unwrap().iter().filter(|(_, p)| p["chat"] == chat).map(|(n, p)| (*n, p["text"].clone())).collect();
        assert_eq!(seen, [(PIECE, json!("Hi.\n")), (ERROR, Value::Null)], "case {n}: no piece of the block");
        assert!(suggestions(&t, &chat).is_empty());
    }
}

#[test]
fn a_turn_with_no_answer_still_shows_what_the_gate_held_before_its_error() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    let chat = t.new_chat();
    // Codex dies in the middle of a block: no final answer comes to replace the live text (Tester #93)
    let err = t.call("chat_send", json!({ "chat": chat, "text": "say:Hi.\n|```thoth-memory-suggest\n- ha|<die>" })).unwrap_err();
    assert_ne!(err["kind"], "busy");
    let names: Vec<_> = t.events.lock().unwrap().iter().filter(|(_, p)| p["chat"] == chat).map(|(n, p)| (*n, p["text"].clone())).collect();
    assert_eq!(names, [(PIECE, json!("Hi.\n")), (PIECE, json!("```thoth-memory-suggest\n- ha")), (ERROR, Value::Null)], "held text first, then the error");
    assert!(suggestions(&t, &chat).is_empty());
}

/// S26: what a new Claude chat is told: the one set of notes (Q1), a folder's own only in that folder (Q2), then the owner's
/// `~/.claude/CLAUDE.md` (Q4). A fake home here: no test reads the owner's real one
#[test]
fn a_new_claude_chat_is_told_the_notes_of_its_scope_and_the_owners_file() {
    use std::os::unix::fs::PermissionsExt;
    let data = std::env::temp_dir().join(format!("aw-claude-told-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700)).unwrap();
    let data = std::fs::canonicalize(&data).unwrap();
    let home = data.join("fake-home/.claude");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700)).unwrap();
    let (x, y) = (data.join("x"), data.join("y"));
    let memory = Memory::at(&data);
    memory.add(&Scope::All, "everywhere PELICAN").unwrap();
    memory.add(&Scope::Folder(x.clone()), "only x HERON").unwrap();
    memory.add(&Scope::Folder(y.clone()), "only y FALCON").unwrap();

    let none = Chats::new("codex", data.join("chats")).with_memory(Memory::at(&data));
    let told = none.claude_instructions(None).unwrap();
    assert!(told.contains("everywhere PELICAN") && !told.contains("HERON") && !told.contains("FALCON"), "a text chat: all chats only");
    let in_x = none.claude_instructions(Some(&x)).unwrap();
    assert!(in_x.contains("everywhere PELICAN") && in_x.contains("only x HERON") && !in_x.contains("FALCON"), "folder X never gets Y's notes");
    assert!(none.claude_instructions(Some(&y)).unwrap().contains("only y FALCON"));
    assert!(!in_x.contains("CLAUDE.md"), "no home given: no owner file read");
    // the suggestion line (S26 PR 2), then the same string the store gives Codex, so one Memory page serves both
    let line = crate::memory::suggest::INSTRUCTION;
    assert_eq!(none.claude_instructions(Some(&x)).unwrap(), format!("{line}\n\n{}", Memory::at(&data).section_for(Some(&x))));

    std::fs::write(home.join("CLAUDE.md"), "Call me Boss CONDOR.").unwrap();
    let with = Chats::new("codex", data.join("chats")).with_memory(Memory::at(&data)).with_claude_home(Some(home.clone()));
    let told = with.claude_instructions(None).unwrap();
    assert!(told.starts_with(&format!("{line}\n\n{}", Memory::at(&data).section_for(None))));
    assert!(told.ends_with(&format!("{}\n\nCall me Boss CONDOR.", crate::memory::CLAUDE_FILE_HEADING)));
    // the owner's file alone still makes a file; nothing at all makes none
    let alone = Chats::new("codex", data.join("chats2")).with_memory(Memory::at(&data.join("empty-store"))).with_claude_home(Some(home.clone()));
    assert_eq!(alone.claude_instructions(None).unwrap(), format!("{line}\n\n{}\n\nCall me Boss CONDOR.", crate::memory::CLAUDE_FILE_HEADING));
    std::fs::remove_file(home.join("CLAUDE.md")).unwrap();
    assert_eq!(alone.claude_instructions(None).as_deref(), Some(line), "a store and nothing else: the suggestion line alone");
    assert_eq!(Chats::new("codex", data.join("chats3")).claude_instructions(None), None, "no store at all");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_turn_offers_nothing_once_its_chat_expired_and_only_its_last_part_can_propose() {
    let data = std::env::temp_dir().join(format!("aw-offer-{}", std::process::id()));
    let chats = Chats::new("codex", data.join("chats")).with_memory(Memory::at(&data));
    let entry = Entry::new("t", None, Arc::new(Turns::default()));
    // Tester #93: a Stop or a release comes while the turn ends, before its notes are opened
    let since = entry.expiries();
    entry.expire_suggestions();
    let mut sent = vec![];
    chats.offer(&entry, since, "c", 1, vec!["Use tabs.".into()], false, |s| sent.push(s));
    chats.offer_rule(&entry, since, "c", 1, Some(("Use tabs.".into(), None)), |s| sent.push(s)); // S36: a rule card neither
    assert!(sent.is_empty() && entry.suggestions.lock().unwrap().list.is_empty(), "no id opened after the expiry");
    // none since: opened and sent under the one lock, so no expiry falls between the two
    let since = entry.expiries();
    chats.offer(&entry, since, "c", 2, vec!["Use tabs.".into(), "Be brief.".into()], false, |s| {
        assert!(entry.suggestions.try_lock().is_err(), "sent under the lock");
        sent.push(s);
    });
    let open: Vec<String> = entry.suggestions.lock().unwrap().list.iter().map(|s| s.id.clone()).collect();
    assert_eq!(open, sent.iter().map(|s| s.suggestion_id.clone()).collect::<Vec<_>>());
    // Tester #93: only the last part of a turn offers notes; a block that ends an earlier part is hidden all the same
    let b = block(&["- x"]);
    assert_eq!(Chats::split_answer(vec![format!("first\n{b}"), "second".into()]), (vec!["first".to_owned(), "second".into()], vec![]));
    assert_eq!(Chats::split_answer(vec!["first".into(), format!("second\n{b}")]), (vec!["first".to_owned(), "second".into()], vec!["x".to_owned()]));
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_folder_chat_proposes_into_its_own_folder_only_whatever_the_text_says() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    let project = t.project();
    let chat = t.call("chat_new", json!({ "folder": project })).unwrap()["chat"].as_str().unwrap().to_owned();
    // the text can't pick a scope: "for all chats" is only words of the note
    let said = format!("say:Done.\n{}", block(&["- Run npm test first.", "- For all chats: answer in Thai."]));
    let answer = t.call("chat_send", json!({ "chat": chat, "text": said })).unwrap();
    assert_eq!(answer["parts"], json!(["Done."]));
    wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == SUGGESTION).count() == 2);
    let offered = suggestions(&t, &chat);
    assert!(offered.iter().all(|s| s["folder"] == "project"), "{offered:?}");
    for s in &offered {
        t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": s["suggestionId"] })).unwrap();
    }
    let here = t.call("memory_list", json!({ "folder": project })).unwrap()["notes"].clone();
    assert_eq!(here.as_array().unwrap().len(), 2);
    assert_eq!(t.call("memory_list", json!({})).unwrap()["notes"], json!([]), "never into all chats");
}

/// S26 PR 3 (Tester P15, from S11): a folder that became a link to another folder is refused on Accept, the same for a
/// Codex folder chat and (in `claude_tests`) a Claude one. Nothing is saved there, and the card stays open
#[test]
fn accept_refuses_a_folder_whose_path_now_leads_somewhere_else() {
    // S26 Tester P15, for both engines: the guard accepts a path whose parent became a link (it only refuses a link as the
    // last part), so only the `real != path` check in `save_suggestion` stops the note going to the other folder
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    let outer = t.data.join("outer");
    std::fs::create_dir_all(outer.join("project")).unwrap();
    let project = std::fs::canonicalize(outer.join("project")).unwrap();
    let chat = t.call("chat_new", json!({ "folder": project })).unwrap()["chat"].as_str().unwrap().to_owned();
    t.call("chat_send", json!({ "chat": chat, "text": format!("say:Done.\n{}", block(&["- Run npm test first."])) })).unwrap();
    wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == SUGGESTION));
    let id = suggestions(&t, &chat)[0]["suggestionId"].clone();
    let moved = t.data.join("outer-moved");
    std::fs::rename(&outer, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &outer).unwrap();
    assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id })).unwrap_err()["kind"], "folder_refused");
    std::fs::remove_file(&outer).unwrap();
    std::fs::rename(&moved, &outer).unwrap();
    assert_eq!(t.call("memory_list", json!({ "folder": project })).unwrap()["notes"], json!([]), "nothing was saved");
    assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id })).unwrap()["text"], "Run npm test first.", "the card stayed open");
}

#[test]
fn accept_and_edit_check_m2_and_m3_again_and_an_error_leaves_the_suggestion_open() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    let chat = t.new_chat();
    let key = concat!("sk-", "proj", "AbCdEfGhIjKlMnOpQrStUv12"); // made up
    // a secret in the block is dropped when parsed: no card; at most 3 lines are taken
    let said = format!("say:Ok.\n{}", block(&[&format!("- my key {key}"), "- Be brief.", "- Answer in Thai.", "- a fourth"]));
    t.call("chat_send", json!({ "chat": chat, "text": said })).unwrap();
    wait_for(&t.events, |e| e.iter().any(|(n, _)| *n == SUGGESTION));
    let offered = suggestions(&t, &chat);
    assert_eq!(offered.iter().map(|s| s["text"].clone()).collect::<Vec<_>>(), [json!("Be brief."), json!("Answer in Thai.")]);
    assert!(!t.events.lock().unwrap().iter().any(|(_, p)| p.to_string().contains(key)), "the secret is in no event");
    let id = offered[0]["suggestionId"].clone();
    // Edit → Save with a secret: refused, not echoed, still open
    let err = t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id, "text": format!("Be brief. {key}") })).unwrap_err();
    assert_eq!(err["kind"], "secret_detected");
    assert!(!err.to_string().contains(key));
    assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id, "text": "x".repeat(501) })).unwrap_err()["kind"], "memory_too_long");
    assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id, "text": " " })).unwrap_err()["kind"], "memory_empty");
    // the scope full: refused, still open
    for _ in 0..16 {
        t.call("memory_add", json!({ "text": "n".repeat(500) })).unwrap();
    }
    t.call("memory_add", json!({ "text": "x".repeat(192) })).unwrap();
    assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id })).unwrap_err()["kind"], "memory_full");
    // room again: the edited text is saved as the store keeps it
    let first = t.call("memory_list", json!({})).unwrap()["notes"][0]["id"].clone();
    t.call("memory_delete", json!({ "id": first })).unwrap();
    let saved = t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id, "text": "  Be brief,\nplease. " })).unwrap();
    assert_eq!(saved["text"], "Be brief, please.");
    let global = std::fs::read_to_string(t.data.join("memory/global.json")).unwrap();
    assert!(!global.contains(key));
}

#[test]
fn suggestions_expire_on_stop_release_archive_delete_and_close() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    let offer = |chat: &str| {
        let before = suggestions(&t, chat).len();
        t.call("chat_send", json!({ "chat": chat, "text": format!("say:Ok.\n{}", block(&["- Use tabs."])) })).unwrap();
        wait_for(&t.events, |e| e.iter().filter(|(n, p)| *n == SUGGESTION && p["chat"] == chat).count() > before);
        suggestions(&t, chat).last().unwrap()["suggestionId"].clone()
    };
    let gone = |chat: &str, id: &Value| t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": id })).unwrap_err()["kind"] == "suggestion_gone";
    let chat = t.new_chat();
    let id = offer(&chat);
    t.call("chat_stop", json!({ "chat": chat })).unwrap();
    assert!(gone(&chat, &id), "Stop");
    let id = offer(&chat);
    t.call("chat_release", json!({ "chat": chat })).unwrap();
    assert!(gone(&chat, &id), "release");
    let id = offer(&chat);
    t.call("chat_archive", json!({ "chat": chat })).unwrap();
    assert!(gone(&chat, &id), "archive");
    t.call("chat_unarchive", json!({ "chat": chat })).unwrap();
    t.call("chat_open", json!({ "chat": chat })).unwrap();
    let id = offer(&chat);
    t.call("chat_delete", json!({ "chat": chat })).unwrap();
    assert!(gone(&chat, &id), "delete");
    let other = t.new_chat();
    let id = offer(&other);
    t.call("chat_close", json!({})).unwrap();
    assert!(gone(&other, &id), "close");
    assert_eq!(t.call("memory_list", json!({})).unwrap()["notes"], json!([]), "nothing was saved");
}


// ---- S15 PR 1b: the chat works through the engine traits ----

#[test]
fn codex_is_an_engine_with_what_it_really_does_and_its_chats_are_sessions() {
    use crate::engine::{Capabilities, EngineId, Steer};
    let fake = HubFake::new("ok", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let engine = b.chats.hub(since).unwrap();
    assert_eq!(engine.id(), EngineId::Codex);
    assert_eq!(
        engine.capabilities(),
        Capabilities { streaming: true, steer: Steer::Midturn, interrupt: true, usage: true, resume: true, history: true, models: true, folders: cfg!(target_os = "macos") }
    );
    assert!(engine.alive());
    // a new chat is a session: it has its thread, answers through the generic wrappers of `dyn Session`, and ends
    let chat = engine.new_chat_in(Arc::default(), SHORT, "").unwrap();
    assert!(!chat.thread_id().is_empty() && chat.alive() && !chat.running());
    let answers = chat.send_turn(1, "hello", SHORT, |_| {}).unwrap();
    assert!(!answers.is_empty());
    let turn = chat.turns().begin(2, SHORT).unwrap();
    assert!(chat.run(&turn, "again", |_| {}).is_ok());
    drop(turn);
    let id = chat.thread_id().to_owned();
    chat.close();
    assert!(!chat.alive());
    // the same chat is opened again through the engine, with the turns it had
    let (again, turns) = engine.open_chat(&id, SHORT).unwrap();
    assert_eq!(again.thread_id(), id);
    assert!(!turns.is_empty());
    b.chats.close();
    assert!(!engine.alive(), "closing the window closes the engine");
}

#[test]
fn a_turn_reports_typed_events_text_pieces_then_the_context_it_used_and_nothing_of_a_folder() {
    use crate::engine::Event;
    let fake = HubFake::new("usage", (0, 0), &[]);
    let b = Bare::new(&fake);
    let since = b.chats.epoch();
    let chat = b.chats.hub(since).unwrap().new_chat_in(Arc::default(), SHORT, "").unwrap();
    let turn = chat.turns().begin(1, SHORT).unwrap();
    let (mut pieces, mut usage, mut other) = (0, Vec::new(), 0);
    let mut order = Vec::new();
    let answers = chat
        .run_dyn(&turn, "hello", &mut |event| match event {
            Event::Text(_) => {
                pieces += 1;
                order.push("text");
            }
            Event::Usage(c) => {
                usage.push(c);
                order.push("usage");
            }
            Event::Activity(_) | Event::FileChange { .. } | Event::Request { .. } | Event::Compacted { .. } => other += 1,
        })
        .unwrap();
    assert!(!answers.is_empty() && pieces > 0, "the answer comes as text events");
    assert_eq!(usage, [crate::codex::ContextUse { used: 12_500, window: Some(475_000) }], "the turn's own context, once");
    assert_eq!(other, 0, "a text chat has no activity, file change or request");
    assert_eq!(order.first(), Some(&"text"), "the answer starts before the context is known: {order:?}");
}

// ---- S15 PR 2: the app's chat index ----

fn index_of(t: &TestApp) -> Arc<crate::store::ChatIndex> {
    t.app.state::<Arc<Chats>>().index.clone()
}

fn walks(fake: &HubFake) -> usize {
    fake.methods().iter().filter(|m| *m == "thread/list").count()
}

#[test]
fn the_index_learns_the_chats_the_app_makes_and_lists_and_then_needs_no_walk_through_codex() {
    use crate::engine::EngineId;
    use crate::store::Entry;
    let fake = HubFake::new("ok", (3, 1), &[]); // 3 chats of the app, 1 of a CLI project elsewhere
    let t = TestApp::new(&fake.program());
    let index = index_of(&t);
    let created = t.new_chat();
    assert_eq!(index.get(&created).unwrap(), Some(Entry::codex_text(&created).tracked()), "a new chat has an empty note record before its first message");
    assert_eq!(index.get(&created).unwrap().unwrap().engine, EngineId::Codex);
    let seeds: Vec<String> = (0..3).map(hub_seed_id).collect();
    assert!(index.get(&seeds[0]).unwrap().is_none(), "not seen yet");
    let listed: Vec<_> = t.call("chat_list", json!({})).unwrap()["chats"].as_array().unwrap().iter().map(|c| c["chat"].as_str().unwrap().to_owned()).collect();
    assert_eq!(listed.len(), 3, "the screen's list is the same as before");
    for s in &seeds {
        assert_eq!(index.get(s).unwrap(), Some(Entry::codex_text(s)), "every chat the list showed");
    }
    assert!(index.get(&hub_seed_id(3)).unwrap().is_none(), "a thread of a CLI project is not the app's");
    // the next run of the app (a new hub; nothing in memory): who is the app's is answered by the index
    t.call("chat_close", json!({})).unwrap();
    let before = walks(&fake);
    t.call("chat_rename", json!({ "chat": seeds[1], "name": "Kept" })).unwrap();
    assert_eq!(t.call("chat_open", json!({ "chat": seeds[0] })).unwrap()["loaded"], false);
    t.call("chat_archive", json!({ "chat": seeds[1] })).unwrap();
    assert!(index.get(&seeds[1]).unwrap().unwrap().archived, "archived in Codex, and in the index");
    assert_eq!(walks(&fake), before, "no thread/list: the index knew these chats");
    // a delete cannot be taken back, so it alone asks Codex's active list first (the index is never believed for it)
    t.call("chat_delete", json!({ "chat": seeds[2] })).unwrap();
    assert!(fake.store()[&seeds[2]].is_null() && index.get(&seeds[2]).unwrap().is_none(), "deleted in Codex, and forgotten by the index");
    assert!(walks(&fake) > before, "after asking for the active list");
    let before = walks(&fake);
    // and a chat that is not in it is still asked about in Codex's lists, and refused
    assert_eq!(t.call("chat_rename", json!({ "chat": hub_seed_id(3), "name": "x" })).unwrap_err()["kind"], "not_ours");
    assert!(walks(&fake) > before && index.get(&hub_seed_id(3)).unwrap().is_none());
    // an archived chat is not "open-able" because the index knows it: Codex's active list decides
    assert_eq!(t.call("chat_open", json!({ "chat": seeds[1] })).unwrap_err()["kind"], "not_ours");
    t.call("chat_unarchive", json!({ "chat": seeds[1] })).unwrap();
    assert!(!index.get(&seeds[1]).unwrap().unwrap().archived);
}

#[test]
fn chats_that_existed_before_the_index_move_in_without_losing_any() {
    use crate::store::Entry;
    let hub = HubFake::new("ok", (2, 0), &[]);
    let folder = crate::testkit::FolderFake::new("ok");
    let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
    let (work, text) = (hub_seed_id(0), hub_seed_id(1));
    t.call("chat_list", json!({})).unwrap(); // seeds the fake's store ...
    t.call("chat_close", json!({})).unwrap(); // ... which the next hub loads
    let index = index_of(&t);
    std::fs::remove_dir_all(t.data.join("data/chat-index")).unwrap(); // what the list taught the index is not "before the index"
    let mut store = hub.store();
    store[&work]["cwd"] = json!(t.project());
    hub.set_store(&store);
    // what the last version left: the S10 record, and no index
    let old = t.data.join("data/folder-chats");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::set_permissions(&old, <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700)).unwrap();
    let record = format!(r#"{{"version": 1, "chats": [{{"thread": "{work}", "folder": "{}"}}]}}"#, t.project().display());
    std::fs::write(old.join("record.json"), &record).unwrap();
    std::fs::set_permissions(old.join("record.json"), <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o600)).unwrap();
    assert!(!t.data.join("data/chat-index").exists());
    // the folder chat is still listed and owned, now through the index
    let rows = t.call("chat_folders", json!({})).unwrap()["chats"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0]["chat"].as_str().unwrap(), rows[0]["folder"].as_str().unwrap()), (work.as_str(), t.project().to_str().unwrap()));
    assert_eq!(index.get(&work).unwrap(), Some(Entry::codex_folder(&work, &t.project())));
    // the text chats come in as the list shows them: none is lost, none is made up
    let titles = t.call("chat_list", json!({})).unwrap()["chats"].as_array().unwrap().len();
    assert_eq!(titles, 1, "the work chat is a folder chat, not in the text list");
    assert_eq!(index.get(&text).unwrap(), Some(Entry::codex_text(&text)));
    assert_eq!(index.all().unwrap().len(), 2);
    assert_eq!(std::fs::read_to_string(old.join("record.json")).unwrap(), record, "the old record is never changed");
    // a second run of the app (a new index over the same folder) finds both without Codex
    let again = crate::store::ChatIndex::at(&t.data.join("data"));
    assert_eq!(again.all().unwrap(), index.all().unwrap());
}

#[test]
fn a_broken_index_file_never_stops_text_chats_and_is_never_overwritten() {
    use std::os::unix::fs::PermissionsExt;
    let fake = HubFake::new("ok", (2, 0), &[]);
    let t = TestApp::new(&fake.program());
    let index = t.data.join("chat-index");
    std::fs::create_dir_all(&index).unwrap();
    std::fs::set_permissions(&index, std::fs::Permissions::from_mode(0o700)).unwrap();
    let file = index.join("chats.json");
    std::fs::write(&file, r#"{"version": 1, "chats": [{"chat"#).unwrap(); // cut short, as a half-written file would be
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let chat = t.new_chat();
    assert_eq!(t.call("chat_send", json!({ "chat": chat, "text": "hi" })).unwrap()["turn"], 1);
    assert_eq!(t.call("chat_list", json!({})).unwrap()["chats"].as_array().unwrap().len(), 3);
    t.call("chat_rename", json!({ "chat": hub_seed_id(0), "name": "Still ours" })).unwrap();
    t.call("chat_archive", json!({ "chat": hub_seed_id(0) })).unwrap();
    t.call("chat_delete", json!({ "chat": hub_seed_id(1) })).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"version": 1, "chats": [{"chat"#, "left as it was");
    assert_eq!(std::fs::read_dir(&index).unwrap().count(), 1, "no temp file");
}

// ---- S15 PR 2, round 2: the index is a cache, never believed over Codex (QA/Security #117) ----

fn resumes(fake: &HubFake) -> usize {
    fake.methods().iter().filter(|m| *m == "thread/resume").count()
}

#[test]
fn the_index_never_overrules_codex_about_archived_moved_or_deleted_chats() {
    let fake = HubFake::new("ok", (3, 0), &[]);
    let t = TestApp::new(&fake.program());
    let index = index_of(&t);
    let seeds: Vec<String> = (0..3).map(hub_seed_id).collect();
    t.call("chat_list", json!({})).unwrap(); // the index now has all three as active text chats
    t.call("chat_close", json!({})).unwrap();
    for s in &seeds {
        assert!(index.get(s).unwrap().is_some_and(|e| !e.archived));
    }
    // changed outside the app, while it was closed: one archived, one moved to another folder
    let mut store = fake.store();
    store[&seeds[0]]["archived"] = json!(true);
    store[&seeds[1]]["cwd"] = json!("/tmp/somewhere-else");
    fake.set_store(&store);
    // archived: Codex refuses to resume it; the chat is "not ours" (as before the index), not "its file is missing"
    assert_eq!(t.call("chat_open", json!({ "chat": seeds[0] })).unwrap_err()["kind"], "not_ours");
    assert!(index.get(&seeds[0]).unwrap().is_none(), "the stale entry went");
    // moved: Codex's own `cwd` is checked before anything that could change it, so nothing is resumed or renamed
    let resumed = resumes(&fake);
    assert_eq!(t.call("chat_rename", json!({ "chat": seeds[1], "name": "x" })).unwrap_err()["kind"], "not_ours");
    assert_eq!(t.call("chat_open", json!({ "chat": seeds[1] })).unwrap_err()["kind"], "not_ours");
    assert!(index.get(&seeds[1]).unwrap().is_none());
    assert_eq!(resumes(&fake), resumed, "a thread of another folder was never resumed into the app's");
    assert!(!fake.methods().iter().any(|m| m == "thread/name/set"), "nor renamed");
    assert_eq!(fake.store()[&seeds[1]]["cwd"], "/tmp/somewhere-else");
    // an app action on a chat archived outside: Codex refuses, and the answer is "not ours", not a Codex error
    let mut store = fake.store();
    store[&seeds[2]]["archived"] = json!(true);
    fake.set_store(&store);
    t.call("chat_close", json!({})).unwrap();
    assert_eq!(t.call("chat_archive", json!({ "chat": seeds[2] })).unwrap_err()["kind"], "not_ours");
    assert!(index.get(&seeds[2]).unwrap().is_none());
    // a late `thread/list` result writes a chat back after the app deleted it: nothing opens it, and the entry goes again
    let again = hub_seed_id(2);
    index.put(crate::store::Entry::codex_text(&again)).unwrap();
    assert_eq!(t.call("chat_open", json!({ "chat": again })).unwrap_err()["kind"], "not_ours");
    assert!(index.get(&again).unwrap().is_none());
}

fn deletes(fake: &HubFake) -> usize {
    fake.methods().iter().filter(|m| *m == "thread/delete").count()
}

#[test]
fn a_chat_that_began_in_claude_and_changed_to_codex_lists_once_opens_its_thread_and_a_delete_takes_the_thread() {
    let fake = HubFake::new("ok", (2, 0), &[]);
    let t = TestApp::new(&fake.program());
    let index = index_of(&t);
    let (stays, thread) = (hub_seed_id(0), hub_seed_id(1));
    let home = hub_seed_id(7);
    t.call("chat_list", json!({})).unwrap(); // the hub puts both threads in the index
    // the chat began in Claude and is now in the Codex thread (an engine change makes the row; this one is written by hand)
    index.remove(&thread).unwrap();
    let mut row = crate::store::Entry::claude_text(&home);
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: thread.clone() });
    index.put(row).unwrap();
    // the thread is not a chat of its own: Codex lists it, and the index and the screen's list leave it out
    let listed = t.call("chat_list", json!({})).unwrap();
    let ids: Vec<&str> = listed["chats"].as_array().unwrap().iter().filter_map(|c| c["chat"].as_str()).collect();
    assert!(ids.contains(&stays.as_str()) && !ids.contains(&thread.as_str()), "{ids:?}");
    assert!(index.get(&thread).unwrap().is_none());
    // it opens in the thread it is in now, under the id the screen knows
    assert_eq!(t.call("chat_open", json!({ "chat": home })).unwrap()["chat"], home.as_str());
    // a delete takes the thread and the row
    t.call("chat_delete", json!({ "chat": home })).unwrap();
    assert_eq!(deletes(&fake), 1);
    assert!(fake.store().get(&thread).is_none() && fake.store().get(&stays).is_some());
    assert!(index.get(&home).unwrap().is_none());
}

#[test]
fn a_codex_chat_open_in_a_later_thread_is_deleted_by_its_home_thread_and_one_archived_outside_the_app_keeps_its_row() {
    let fake = HubFake::new("ok", (2, 0), &[]);
    let t = TestApp::new(&fake.program());
    let index = index_of(&t);
    let (home, later) = (hub_seed_id(0), hub_seed_id(1));
    t.call("chat_list", json!({})).unwrap();
    index.remove(&later).unwrap();
    let mut row = index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: later.clone() });
    index.put(row).unwrap();
    // open in the later thread: the delete is still of the home thread (and then the later one)
    assert_eq!(t.call("chat_open", json!({ "chat": home })).unwrap()["chat"], home.as_str());
    // home archived outside the app: not ours, nothing is sent, and the row (the only way to its later session) stays
    t.call("chat_close", json!({})).unwrap();
    let mut store = fake.store();
    store[&home]["archived"] = json!(true);
    fake.set_store(&store);
    assert_eq!(t.call("chat_delete", json!({ "chat": home })).unwrap_err()["kind"], "not_ours");
    assert_eq!(deletes(&fake), 0);
    assert!(index.get(&home).unwrap().is_some_and(|r| r.later.len() == 1));
    // back in the app: the delete takes both threads and the row
    t.call("chat_close", json!({})).unwrap();
    let mut store = fake.store();
    store[&home]["archived"] = json!(false);
    fake.set_store(&store);
    t.call("chat_delete", json!({ "chat": home })).unwrap();
    assert_eq!(deletes(&fake), 2);
    assert!(fake.store().get(&home).is_none() && fake.store().get(&later).is_none());
    assert!(index.get(&home).unwrap().is_none());
}

#[test]
fn a_codex_chat_whose_later_thread_is_live_is_deleted_with_it_open() {
    let fake = HubFake::new("ok", (2, 0), &[]);
    let t = TestApp::new(&fake.program());
    let index = index_of(&t);
    let (home, later) = (hub_seed_id(0), hub_seed_id(1));
    t.call("chat_list", json!({})).unwrap();
    index.remove(&later).unwrap();
    let mut row = index.get(&home).unwrap().unwrap();
    row.later.push(crate::store::Segment { engine: EngineId::Codex, native: later.clone() });
    index.put(row).unwrap();
    // open in the later thread and keep it open: no chat_close before the delete
    assert_eq!(t.call("chat_open", json!({ "chat": home })).unwrap()["chat"], home.as_str());
    t.call("chat_delete", json!({ "chat": home })).unwrap();
    assert_eq!(deletes(&fake), 2);
    assert!(fake.store().get(&home).is_none() && fake.store().get(&later).is_none());
    assert!(index.get(&home).unwrap().is_none());
    // and the screen's id is not open any more
    assert_eq!(t.call("chat_send", json!({ "chat": home, "text": "hi" })).unwrap_err()["kind"], "not_open");
}

#[test]
fn a_delete_from_the_active_list_is_never_sent_for_a_chat_codex_does_not_list_as_active_and_ours() {
    let fake = HubFake::new("ok", (3, 0), &[]);
    let t = TestApp::new(&fake.program());
    let index = index_of(&t);
    let seeds: Vec<String> = (0..3).map(hub_seed_id).collect();
    t.call("chat_list", json!({})).unwrap(); // the index believes all three are active text chats
    t.call("chat_close", json!({})).unwrap();
    // archived outside the app: `thread/read` still reads it, with the app folder as its cwd, and Codex would delete it
    let mut store = fake.store();
    store[&seeds[0]]["archived"] = json!(true);
    fake.set_store(&store);
    assert!(index.trusts(&seeds[0]) && index.get(&seeds[0]).unwrap().is_some_and(|e| !e.archived));
    assert_eq!(t.call("chat_delete", json!({ "chat": seeds[0] })).unwrap_err()["kind"], "not_ours");
    assert_eq!(deletes(&fake), 0, "no delete was sent");
    assert_eq!(fake.store()[&seeds[0]]["archived"], true, "the archived chat is still there, whole");
    assert!(index.get(&seeds[0]).unwrap().is_none(), "and the stale entry went");
    // moved to another folder
    t.call("chat_close", json!({})).unwrap(); // the fake loads its store when a hub starts
    let mut store = fake.store();
    store[&seeds[1]]["cwd"] = json!("/tmp/somewhere-else");
    fake.set_store(&store);
    assert_eq!(t.call("chat_delete", json!({ "chat": seeds[1] })).unwrap_err()["kind"], "not_ours");
    assert_eq!(deletes(&fake), 0);
    assert_eq!(fake.store()[&seeds[1]]["cwd"], "/tmp/somewhere-else");
    // an active chat of the app is deleted, as before
    t.call("chat_delete", json!({ "chat": seeds[2] })).unwrap();
    assert_eq!(deletes(&fake), 1);
    assert!(fake.store()[&seeds[2]].is_null());
    // the archived list's own delete still asks the archived list, and works
    t.call("chat_close", json!({})).unwrap();
    let mut store = fake.store();
    store[&seeds[0]]["archived"] = json!(true);
    fake.set_store(&store);
    t.call("chat_delete", json!({ "chat": seeds[0], "archived": true })).unwrap();
    assert_eq!(deletes(&fake), 2);
}

#[test]
fn a_delete_when_codex_cannot_say_whether_the_chat_is_active_sends_nothing() {
    let fake = HubFake::new("list_down", (1, 0), &[]);
    let t = TestApp::new(&fake.program());
    let index = index_of(&t);
    let id = hub_seed_id(0);
    index.put(crate::store::Entry::codex_text(&id)).unwrap(); // believed active, but Codex cannot be asked
    assert_eq!(t.call("chat_delete", json!({ "chat": id })).unwrap_err()["kind"], "not_ours");
    assert_eq!(deletes(&fake), 0, "nothing was sent without an answer");
    assert!(fake.store()[&id].is_object(), "the chat is still there");
    assert!(index.get(&id).unwrap().is_some(), "and the index did not lose it on a failed question");
}

#[test]
fn an_entry_the_index_could_not_update_is_not_believed_until_it_was() {
    let fake = HubFake::new("ok", (2, 0), &[]);
    let t = TestApp::new(&fake.program());
    let index = index_of(&t);
    let (a, b) = (hub_seed_id(0), hub_seed_id(1));
    t.call("chat_list", json!({})).unwrap();
    t.call("chat_close", json!({})).unwrap();
    // writes fail from now on (a directory sits where the temp file goes), reads still work
    let blocker = t.data.join(format!("chat-index/chats.json.{}.tmp", std::process::id()));
    std::fs::create_dir(&blocker).unwrap();
    t.call("chat_archive", json!({ "chat": a })).unwrap(); // Codex did it; the index could not follow
    assert!(index.get(&a).unwrap().is_some_and(|e| !e.archived), "the file still says active");
    assert!(!index.trusts(&a), "so it is not believed");
    let (resumed, read) = (resumes(&fake), fake.methods().iter().filter(|m| *m == "thread/read").count());
    assert_eq!(t.call("chat_open", json!({ "chat": a })).unwrap_err()["kind"], "not_ours", "Codex's list says it is archived");
    assert_eq!(resumes(&fake), resumed, "no resume was tried on the strength of the stale entry");
    assert_eq!(fake.methods().iter().filter(|m| *m == "thread/read").count(), read, "and it was not even believed enough to be read");
    // a delete the index could not follow is the same
    t.call("chat_delete", json!({ "chat": b })).unwrap();
    assert!(index.get(&b).unwrap().is_some() && !index.trusts(&b));
    assert_eq!(t.call("chat_open", json!({ "chat": b })).unwrap_err()["kind"], "not_ours");
    // the way is clear again: the next update works and the entry is believed again
    std::fs::remove_dir(&blocker).unwrap();
    t.call("chat_unarchive", json!({ "chat": a })).unwrap();
    assert!(index.trusts(&a) && index.get(&a).unwrap().is_some_and(|e| !e.archived));
    assert_eq!(t.call("chat_open", json!({ "chat": a })).unwrap()["loaded"], false);
}

#[test]
fn a_full_index_refuses_a_new_folder_chat_plainly_and_keeps_every_chat() {
    use crate::store::Entry;
    let hub = HubFake::new("ok", (0, 0), &[]);
    let folder = crate::testkit::FolderFake::new("ok");
    let t = TestApp::folder(&hub.program(), &folder.program(), SHORT);
    let index = index_of(&t);
    let long = PathBuf::from(format!("/{}", "x".repeat(4000)));
    let id = |n: usize| format!("01a23c62-33c1-7d61-99f5-{n:012x}");
    let mut all: Vec<Entry> = (0..(crate::store::MAX_BYTES - 6_000) / 4_140).map(|k| Entry::codex_folder(&id(k), &long)).collect();
    crate::store::ChatIndex::fill_to_the_brim(&mut all); // short chats, until not even a real folder's fits
    index.replace_all(all).unwrap();
    let before = index.all().unwrap();
    let made = t.call("chat_new", json!({ "folder": t.project() })).unwrap_err();
    assert_eq!(made["kind"], "index_full");
    assert!(made["message"].as_str().unwrap().contains("full"), "{made}");
    assert!(folder.never_started(), "no folder process was started for a chat that could not be kept");
    assert!(index.all().unwrap() == before, "every chat is still there, none was dropped or changed");
    // a text chat still works: it is the one thing a Codex list can bring back
    let chat = t.new_chat();
    assert_eq!(t.call("chat_send", json!({ "chat": chat, "text": "hello" })).unwrap()["turn"], 1);
    // (it is kept if it fits, and then it is last; if not it is not kept: either way no chat that was there changed)
    assert!(index.all().unwrap().starts_with(&before));
    // room again after a delete, and the folder chat is made
    let gone = before[0].chat.clone();
    index.remove(&gone).unwrap();
    index.remove(&before[1].chat).unwrap();
    assert!(t.call("chat_new", json!({ "folder": t.project() })).is_ok());
}

#[test]
fn claude_new_chat_rejects_unknown_models_and_folders_before_starting_a_provider() {
    let app = TestApp::new("/nonexistent-codex");
    for (body, expected) in [
        (json!({"engine":"claude","model":"unsupported"}), "bad_model"),
        // a folder chat is Claude's too (S17): without a ready Claude no provider starts, and `last` is still refused
        (json!({"engine":"claude","model":"claude-haiku-5-5","folder":"/tmp"}), "claude_not_ready"),
        (json!({"engine":"claude","model":"claude-haiku-5-5","last":true}), "claude_text_only"),
    ] {
        let error = invoke(&app.webview, "chat_new", body).unwrap_err();
        assert_eq!(error["kind"], expected);
    }
}

// ---- S35: a bot's own folder ----

/// Folder chats with the bot store, the bots' folders under `<data>/me`, and the fake folder server with one MCP server
fn s35_app() -> (TestApp, HubFake, crate::testkit::FolderFake) {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("mcp"));
    let t = TestApp::build(|data| {
        for dir in ["project", "me"] {
            std::fs::create_dir_all(data.join(dir)).unwrap();
        }
        let ws = Workspace::for_tests(&folder.program(), data);
        let bots = crate::bots::Bots::at(data).with_home(Some(data.join("me")));
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(bots))
    });
    (t, hub, folder)
}

fn s35_bot(t: &TestApp, folder: Option<String>) -> String {
    use crate::bots::{Bot, Bots};
    Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, folder, ..Bot::default_bot() }).unwrap().id
}

fn s35_off(folder: &crate::testkit::FolderFake) {
    assert!(folder.args().contains("mcp_servers.demo.enabled=false"), "{}", folder.args());
    assert!(!folder.env().contains(&"CARGO_MANIFEST_DIR".to_owned()));
}

#[test]
fn s35_a_bots_chat_works_in_its_own_folder_and_the_screen_is_told_which() {
    let (t, _hub, folder) = s35_app();
    // a project folder of the bot's comes first: none of its own is made
    let coder = s35_bot(&t, Some(t.project().to_string_lossy().into_owned()));
    let made = t.call("chat_new", json!({ "bot": coder })).unwrap();
    assert_eq!((made["folder"].as_str(), made.get("ownFolder")), (t.project().to_str(), None), "{made}");
    assert!(!t.data.join("me/Thoth").exists());

    let bot = s35_bot(&t, None);
    let own = std::fs::canonicalize(&t.data).unwrap().join("me/Thoth/Bots/Scribe");
    let made = t.call("chat_new", json!({ "bot": bot, "last": true })).unwrap();
    assert_eq!((made["folder"].as_str(), made["ownFolder"].as_bool(), made.get("folderSkipped")), (own.to_str(), Some(true), None), "{made}");
    s35_off(&folder);
    say(&t, made["chat"].as_str().unwrap(), "say:ok");
    s35_off(&folder);
    let list = t.call("bot_list", json!({})).unwrap();
    let row = |id: &str| list["bots"].as_array().unwrap().iter().find(|b| b["id"] == id).unwrap().get("ownFolder").and_then(Value::as_str).map(str::to_owned);
    assert_eq!((row("default"), row(&coder), row(&bot)), (None, None, own.to_str().map(str::to_owned)));
    // the next chat: the same folder. The owner's choice comes first
    assert_eq!(t.call("chat_new", json!({ "bot": bot })).unwrap()["folder"].as_str(), own.to_str());
    assert_eq!(t.call("chat_new", json!({ "bot": bot, "noFolder": true })).unwrap().get("folder"), None);
    // Default's "last folder" is never a bot's, though it is the newest
    assert_eq!(t.call("chat_new", json!({ "last": true })).unwrap()["folder"].as_str(), t.project().to_str());
    t.app.state::<Arc<Chats>>().close();
}

#[test]
fn s35_a_bot_that_cannot_have_its_folder_gets_a_chat_that_says_why() {
    let (t, _hub, _folder) = s35_app();
    let log = Arc::new(claude_tests::SpawnLog::default());
    t.app.state::<Arc<Chats>>().set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let bot = s35_bot(&t, None);
    let why = |body: Value| {
        let made = t.call("chat_new", body).unwrap();
        assert_eq!((made.get("folder"), made.get("ownFolder"), made["folderSkipped"]["kind"].as_str()), (None, None, Some("bot_folder")), "{made}");
        made["folderSkipped"]["why"].as_str().unwrap().to_owned()
    };
    std::fs::write(t.data.join("me/Thoth"), "").unwrap();
    assert_eq!(why(json!({ "bot": bot })), "parent");
    std::fs::remove_file(t.data.join("me/Thoth")).unwrap();
    // one engine per folder: the other one gets a chat with none
    assert!(t.call("chat_new", json!({ "bot": bot })).unwrap()["folder"].is_string());
    assert_eq!(why(json!({ "bot": bot, "engine": "claude" })), "in_use");
    std::fs::write(t.data.join("bots/homes.json"), "{").unwrap();
    assert_eq!(why(json!({ "bot": bot })), "record");
    t.app.state::<Arc<Chats>>().close();
}

/// I104: the bot's own folder refused for a name says which reason, not that it couldn't be made
#[cfg(unix)]
#[test]
fn i104_a_bots_own_folder_refused_for_a_name_says_which_reason() {
    for (home, private, why) in [("me", true, "private_name"), ("me{1}", false, "pattern_name")] {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("mcp"));
        let t = TestApp::build(|data| {
            std::fs::create_dir_all(data.join(home)).unwrap();
            if private {
                std::fs::create_dir_all(data.join("home")).unwrap();
                std::fs::create_dir_all(data.join("k[1]")).unwrap();
                std::os::unix::fs::symlink(data.join("k[1]"), data.join("home/.ssh")).unwrap();
            }
            let ws = Workspace::for_tests(&folder.program(), data);
            let bots = crate::bots::Bots::at(data).with_home(Some(data.join(home)));
            crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(bots))
        });
        let made = t.call("chat_new", json!({ "bot": s35_bot(&t, None) })).unwrap();
        assert_eq!((made.get("folder"), made["folderSkipped"]["kind"].as_str(), made["folderSkipped"]["why"].as_str()), (None, Some("folder_refused"), Some(why)), "{made}");
        // both reasons are Codex's own: a Claude chat of such a bot has its folder, so it never shows Codex's words
        let log = Arc::new(claude_tests::SpawnLog::default());
        t.app.state::<Arc<Chats>>().set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
        let made = t.call("chat_new", json!({ "bot": s35_bot(&t, None), "engine": "claude", "model": crate::engine::claude::protocol::DEFAULT_MODEL })).unwrap();
        assert_eq!((made["folder"].is_string(), made.get("folderSkipped")), (true, None), "{made}");
        t.app.state::<Arc<Chats>>().close();
    }
}

/// S35: Default's own folder is made at its first send and not before; there, and only there among the bots' folders, a
/// Default chat has the owner's MCP servers
#[cfg(unix)]
#[test]
fn s35_default_gets_its_own_folder_at_the_first_send_and_keeps_its_servers_there() {
    let (t, _hub, folder) = s35_app();
    let log = Arc::new(claude_tests::SpawnLog::default());
    t.app.state::<Arc<Chats>>().set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let own = std::fs::canonicalize(&t.data).unwrap().join("me/Thoth/Bots/Default");
    // asking makes and starts nothing
    assert_eq!(t.call("default_folder", json!({})).unwrap(), json!({}));
    assert!(!t.data.join("me/Thoth").exists());
    assert!(folder.requests("initialize").is_empty());

    let made = t.call("chat_new", json!({ "ownFolder": true })).unwrap();
    assert_eq!((made["folder"].as_str(), made["ownFolder"].as_bool()), (own.to_str(), Some(true)), "{made}");
    let chat = made["chat"].as_str().unwrap().to_owned();
    assert!(!folder.args().contains("mcp_servers.demo.enabled=false"), "{}", folder.args());
    assert_ne!(t.call("chat_mcp_servers", json!({ "chat": chat })).unwrap(), json!([]));
    say(&t, &chat, "say:ok");
    assert_eq!(t.call("default_folder", json!({ "engine": "codex" })).unwrap(), json!({ "path": own }));
    // never taken as the last used folder
    assert_eq!(t.call("chat_new", json!({ "last": true })).unwrap().get("folder"), None);
    // the other engine does not get it, and is told before it sends
    let held = t.call("default_folder", json!({ "engine": "claude" })).unwrap();
    assert_eq!((held["path"].as_str(), held["skipped"]["why"].as_str()), (own.to_str(), Some("in_use")), "{held}");
    let error = t.call("chat_new", json!({ "ownFolder": true, "engine": "claude", "model": crate::engine::claude::protocol::DEFAULT_MODEL })).unwrap_err();
    assert_eq!((error["kind"].as_str(), error["why"].as_str()), (Some("bot_folder"), Some("in_use")), "{error}");
    // a bot's chat that the owner points there has no server
    let bot = s35_bot(&t, None);
    let chat = t.call("chat_new", json!({ "bot": bot, "folder": own })).unwrap()["chat"].as_str().unwrap().to_owned();
    assert_eq!(t.call("chat_mcp_servers", json!({ "chat": chat })).unwrap(), json!([]));
    s35_off(&folder);
    t.app.state::<Arc<Chats>>().close();
}

#[cfg(unix)]
#[test]
fn s35_default_that_cannot_have_its_folder_gets_no_chat_and_says_why() {
    let (t, _hub, folder) = s35_app();
    std::fs::write(t.data.join("me/Thoth"), "").unwrap();
    let error = t.call("chat_new", json!({ "ownFolder": true })).unwrap_err();
    assert_eq!((error["kind"].as_str(), error["why"].as_str()), (Some("bot_folder"), Some("parent")), "{error}");
    assert!(folder.requests("thread/start").is_empty());
    std::fs::remove_file(t.data.join("me/Thoth")).unwrap();
    std::fs::create_dir_all(t.data.join("bots")).unwrap();
    std::fs::write(t.data.join("bots/homes.json"), "{").unwrap();
    assert_eq!(t.call("default_folder", json!({})).unwrap()["skipped"]["why"], "record");
    t.app.state::<Arc<Chats>>().close();
}

/// The provider changed in an empty chat: the bot's own folder goes with it, or the chat says why it has none
#[cfg(unix)]
#[test]
fn s35_an_empty_chat_that_changes_engine_asks_for_the_bots_own_folder_again() {
    let (t, _hub, _folder) = s35_app();
    let log = Arc::new(claude_tests::SpawnLog::default());
    t.app.state::<Arc<Chats>>().set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let bot = s35_bot(&t, None);
    let own = std::fs::canonicalize(&t.data).unwrap().join("me/Thoth/Bots/Scribe");
    let to_claude = |old: &Value| t.call("chat_new", json!({ "engine": "claude", "model": crate::engine::claude::protocol::DEFAULT_MODEL, "replace": old["chat"], "ownFolder": true })).unwrap();
    let first = t.call("chat_new", json!({ "bot": bot })).unwrap();
    let moved = to_claude(&first);
    assert_eq!((moved["folder"].as_str(), moved["ownFolder"].as_bool()), (own.to_str(), Some(true)), "{moved}");
    // back to Codex in two steps, as the screen does it: a text chat in the pane, then one in the bot's folder
    t.call("chat_new", json!({ "replace": moved["chat"] })).unwrap();
    // a saved Codex chat holds it: a Claude chat without it, and why
    let saved = t.call("chat_new", json!({ "bot": bot })).unwrap();
    assert_eq!(saved["ownFolder"], true, "{saved}");
    say(&t, saved["chat"].as_str().unwrap(), "say:ok");
    let empty = t.call("chat_new", json!({ "bot": bot })).unwrap();
    assert_eq!(empty["ownFolder"], true, "{empty}");
    let held = to_claude(&empty);
    assert_eq!((held.get("folder"), held["folderSkipped"]["why"].as_str()), (None, Some("in_use")), "{held}");
    // the Codex chat that was replaced is gone, the saved one stays
    let gone = t.call("chat_send", json!({ "chat": empty["chat"], "text": "say:ok" })).unwrap_err();
    assert_eq!(gone["kind"], "not_open", "{gone}");
    t.app.state::<Arc<Chats>>().close();
}

/// By where the folder is: also a chat there with no bot (the owner's pick, or one that could not be tied to its bot)
#[test]
fn s35_any_chat_in_a_bots_folder_gets_no_mcp_server() {
    let (t, _hub, folder) = s35_app();
    let by_hand = t.data.join("me/Thoth/Bots/by hand");
    std::fs::create_dir_all(&by_hand).unwrap();
    let chat = t.call("chat_new", json!({ "folder": by_hand })).unwrap()["chat"].as_str().unwrap().to_owned();
    s35_off(&folder);
    say(&t, &chat, "say:ok");
    s35_off(&folder);
    t.app.state::<Arc<Chats>>().release(&chat);
    t.call("chat_open", json!({ "chat": chat })).unwrap();
    s35_off(&folder);
    t.app.state::<Arc<Chats>>().close();
}

/// I89: a chat that starts with no server neither lists nor calls one: a bot's chat, and a Default chat in a bot's folder
#[test]
fn i89_a_chat_that_starts_with_no_server_neither_lists_nor_calls_one() {
    for by_hand in [false, true] {
        let (t, _hub, folder, bot) = i84_app(Duration::from_secs(2));
        let dir = if by_hand { std::fs::canonicalize(&t.data).unwrap().join("me/Thoth/Bots/byhand") } else { t.project() }; // no space: the fake server splits there
        std::fs::create_dir_all(&dir).unwrap();
        let chat = t.call("chat_new", json!({ "folder": dir, "bot": (!by_hand).then_some(&bot) })).unwrap()["chat"].as_str().unwrap().to_owned();
        assert_eq!(t.call("chat_mcp_servers", json!({ "chat": chat })).unwrap(), json!([]), "by hand {by_hand}");
        assert!(folder.requests("mcpServerStatus/list").is_empty(), "by hand {by_hand}");
        let send = t.send_in_background(&chat, &format!("ask files {}", dir.join("out.txt").display()));
        approve(&t, &chat, &nth_card(&t, 1), "once").unwrap();
        approve(&t, &chat, &nth_card(&t, 2), "chat").unwrap();
        let answer = send.join().unwrap().unwrap();
        let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
        assert_eq!((&got[2], &got[3]), (&json!({ "action": "decline" }), &json!({ "action": "decline" })), "by hand {by_hand}");
        assert_eq!(events_named(&t, APPROVAL).len(), 2, "by hand {by_hand}: the two file cards only");
    }
}

/// I93: a Codex folder chat's folder is checked before every message, also while its process runs
#[cfg(unix)]
#[test]
fn i93_a_codex_folder_chat_checks_its_folder_before_every_message() {
    let (t, _hub, folder) = folder_app(CARD_TIMEOUT);
    let chat = i84_new(&t, None);
    say(&t, &chat, "say:ok");
    let turns = folder.requests("turn/start").len();
    let (project, moved) = (t.project(), t.data.join("moved"));
    std::fs::rename(&project, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &project).unwrap();
    let error = t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap_err();
    assert_eq!((error["kind"].as_str(), error["why"].as_str()), (Some("folder_refused"), Some("symlink")), "{error}");
    let error = t.call("chat_steer", json!({ "chat": chat, "text": "x", "turn": 1 })).unwrap_err();
    assert_eq!(error["kind"], "folder_refused", "{error}");
    assert_eq!((folder.requests("turn/start").len(), folder.requests("turn/steer").len()), (turns, 0));
    // the folder is back: the chat goes on
    std::fs::remove_file(&project).unwrap();
    std::fs::rename(&moved, &project).unwrap();
    say(&t, &chat, "say:ok");
    assert_eq!(folder.requests("turn/start").len(), turns + 1);
    // a parent became a link: the path leads to another real folder now, and the screen is told it is the folder
    let inner = project.join("inner");
    std::fs::create_dir(&inner).unwrap();
    let chat = t.call("chat_new", json!({ "folder": inner })).unwrap()["chat"].as_str().unwrap().to_owned();
    std::fs::rename(&project, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &project).unwrap();
    let error = t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap_err();
    assert_eq!((error["kind"].as_str(), error["why"].as_str()), (Some("folder_refused"), Some("cannot_check")), "{error}");
}

#[path = "claude_tests.rs"]
mod claude_tests;

#[test]
fn chat_new_replace_is_only_for_a_text_chat_and_an_open_claude_chat() {
    let fake = HubFake::new("ok", (1, 0), &[]);
    let app = TestApp::new(&fake.program());
    let codex = app.new_chat();
    for body in [
        json!({ "replace": codex, "folder": app.data }),
        json!({ "replace": codex, "last": true }),
        json!({ "replace": codex, "engine": "other" }),
    ] {
        assert_eq!(app.call("chat_new", body).unwrap_err()["kind"], "claude_text_only");
    }
    assert_eq!(app.call("chat_new", json!({ "replace": codex })).unwrap_err()["kind"], "not_claude");
    // a Claude model as the target is for an open Claude chat as well
    assert_eq!(app.call("chat_new", json!({ "replace": codex, "engine": "claude", "model": "claude-haiku-5-5" })).unwrap_err()["kind"], "not_claude");
    assert_eq!(app.call("chat_new", json!({ "replace": "gone", "engine": "claude", "model": "claude-haiku-5-5" })).unwrap_err()["kind"], "not_open");
    assert_eq!(app.call("chat_new", json!({ "replace": "gone" })).unwrap_err()["kind"], "not_open");
}

// ---- S18 L2: the owner's notes in a chat ----

use crate::vault::Vault;
use crate::vault::access::{Access, Kind, Level, Mode, Rule};

/// A vault and its rules in a temp folder, handed to the chats the way `Notes` (L3) will
struct Fixture {
    vault: Arc<Vault>,
    access: Mutex<Access>,
    dir: PathBuf,
}

impl Fixture {
    fn new() -> Arc<Self> {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("aw-notes-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(dir).unwrap();
        Arc::new(Self { vault: Arc::new(Vault::open(&dir, None).unwrap()), access: Mutex::default(), dir })
    }

    fn grant(&self, id: &str) {
        self.access.lock().unwrap().rules.push(Rule { subject: "agent:default".into(), kind: Kind::Note, target: id.into(), mode: Mode::Read, level: Level::Relevant });
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl NoteSource for Fixture {
    fn vault(&self) -> Arc<Vault> {
        self.vault.clone()
    }
    fn access(&self) -> Access {
        self.access.lock().unwrap().clone()
    }
    fn title(&self, id: &str) -> Option<String> {
        self.vault.owner_summary(id).ok().map(|s| s.title)
    }
}

fn notes_app(fake: &HubFake, fx: &Arc<Fixture>) -> TestApp {
    let (program, fx) = (fake.program(), fx.clone());
    TestApp::build(move |data| crate::app_with(mock_builder(), Chats::new(&program, data.join("chats")).with_notes(fx)))
}

fn say(t: &TestApp, chat: &str, text: &str) {
    t.call("chat_send", json!({ "chat": chat, "text": text })).unwrap();
}

#[test]
fn a_chat_gets_the_notes_its_bot_may_see_before_the_turn_and_again_only_when_one_changed() {
    let fake = HubFake::new("ok", (1, 0), &[]);
    let fx = Fixture::new();
    let shown = fx.vault.create("", "Pasta", &[], "how to cook pasta well").unwrap();
    fx.vault.create("", "Pasta plan", &[], "pasta pasta pasta only the owner may read this").unwrap();
    fx.grant(&shown.id);
    let t = notes_app(&fake, &fx);
    let chat = t.new_chat();
    say(&t, &chat, "tell me about pasta");
    let injects = fake.injects();
    assert_eq!(injects.len(), 1, "{injects:?}");
    let item = &injects[0][0];
    assert!(item["type"] == "message" && item["role"] == "developer" && item["content"][0]["type"] == "input_text", "{item}");
    let text = item["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("## Pasta") && text.contains("how to cook pasta well"), "{text}");
    assert!(!text.contains("only the owner"), "{text}");
    // the item goes in right before the turn, and the owner's message is sent as it was typed
    let methods = fake.methods();
    let at = methods.iter().position(|m| m == "thread/inject_items").unwrap();
    assert_eq!(methods[at + 1], "turn/start");
    // the same note, unchanged: not sent again, in this chat
    say(&t, &chat, "pasta again");
    assert_eq!(fake.injects().len(), 1);
    // changed: sent again
    fx.vault.update(&shown.id, &shown.rev, "Pasta", &[], "how to cook pasta and rice").unwrap();
    say(&t, &chat, "pasta once more");
    let injects = fake.injects();
    assert_eq!(injects.len(), 2);
    assert!(injects[1][0]["content"][0]["text"].as_str().unwrap().contains("and rice"));
    // another chat has its own memory
    let other = t.new_chat();
    say(&t, &other, "pasta");
    assert_eq!(fake.injects().len(), 3);
}

/// The owner's way in: the Notes API (`access_set` as the Notes page calls it), with the real `Notes` as the chats' source
fn api_notes() -> (Arc<crate::notes::Notes>, Arc<Fixture>) {
    use crate::notes::{SetKind, Setting};
    let fx = Fixture::new(); // only its folder: removed when the test ends
    let notes = Arc::new(crate::notes::Notes::at(&fx.dir));
    let n = notes.create("work", "Pasta", &[], "how to cook pasta well").unwrap();
    notes.share(&n.id, true).unwrap();
    notes.access_set("default", SetKind::Folder, "work", Setting::Always).unwrap();
    (notes, fx)
}

/// S33 N1: a chat's notes are asked with its own bot's id. A bot the owner gave no rule reads nothing (Default's rules are
/// not its own), and a chat with no bot right reads nothing. Default reads as before.
#[test]
fn s33_n1_a_chat_reads_only_the_notes_the_owner_gave_its_own_bot() {
    use crate::bots::{Bot, Bots};
    use crate::notes::{Notes, SetKind, Setting};
    let hub = HubFake::new("ok", (1, 0), &[]);
    let mut made = None;
    let t = TestApp::build(|data| {
        let notes = Arc::new(Notes::at(data));
        let chats = Chats::new(&hub.program(), data.join("chats")).with_bots(Bots::at(data)).with_notes(notes.source().unwrap());
        made = Some(notes);
        crate::app_with(mock_builder(), chats)
    });
    let (notes, bots) = (made.unwrap(), Bots::at(&t.data));
    let make = |name: &str| bots.add(&Bot { name: name.into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
    let (a, b) = (make("Scribe"), make("Other"));
    for (agent, title, body) in [("default", "Soup", "pasta OSPREY"), (a.as_str(), "Sauce", "pasta EGRET")] {
        let n = notes.create("", title, &[], body).unwrap();
        notes.share(&n.id, true).unwrap();
        notes.access_set(agent, SetKind::Note, &n.id, Setting::Always).unwrap();
    }
    let new = |bot: &str| t.call("chat_new", json!({ "bot": bot })).unwrap()["chat"].as_str().unwrap().to_owned();
    let (of_a, of_b, plain) = (new(&a), new(&b), t.new_chat());
    let sent = || hub.injects().iter().map(|i| i[0]["content"][0]["text"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    say(&t, &of_a, "pasta");
    assert!(sent().len() == 1 && sent()[0].contains("EGRET") && !sent()[0].contains("OSPREY"), "{:?}", sent());
    say(&t, &of_b, "pasta");
    assert_eq!(sent().len(), 1, "a bot with no rule is told nothing: {:?}", sent());
    say(&t, &plain, "pasta");
    assert!(sent().len() == 2 && sent()[1].contains("OSPREY") && !sent()[1].contains("EGRET"), "{:?}", sent());

    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    // what a turn of `chat` would be told now (Claude's path needs no live chat). Only on chats that were never sent
    // anything: a chat is not told an unchanged note twice, which would look like a refusal
    let (quiet_a, quiet_b, quiet) = (new(&a), new(&b), t.new_chat());
    let read = |chat: &str| chats.note_source(chat, EngineId::Claude, "pasta").expect("a source")().map(|b| b.text);
    let thread = chats.entry(&of_a).unwrap().thread.lock().unwrap().clone();
    assert!(read(&thread).unwrap().contains("EGRET"), "the chat as it is listed after a restart");
    // the check before a chat moves to Claude asks with the same id
    let row = chats.index.get(&thread).unwrap().expect("a row");
    let may = |chat: &str| chats.check_handoff_notes(chat, &row, EngineId::Claude).map_err(|e| e.kind);
    assert_eq!((may(&of_a), may(&of_b)), (Ok(()), Err("engine_not_allowed")));

    let (file, assign) = (t.data.join("bots/bots.json"), t.data.join("bots/assign.json"));
    let good = std::fs::read_to_string(&file).unwrap();
    let with = |change: &dyn Fn(&mut Vec<Value>)| {
        let mut json: Value = serde_json::from_str(&good).unwrap();
        change(json["bots"].as_array_mut().unwrap());
        std::fs::write(&file, json.to_string()).unwrap();
    };
    let default_reads = || read(&quiet).is_some_and(|t| t.contains("OSPREY") && !t.contains("EGRET"));
    assert!(read(&quiet_a).unwrap().contains("EGRET") && read(&quiet_b).is_none() && default_reads());
    with(&|all| all.iter_mut().filter(|x| x["id"] == a.as_str()).for_each(|x| x["deleting"] = json!(true)));
    assert!(read(&quiet_a).is_none() && may(&of_a).is_err() && default_reads(), "being deleted");
    with(&|all| all.retain(|x| x["id"] != a.as_str()));
    assert!(read(&quiet_a).is_none() && may(&of_a).is_err() && default_reads(), "unknown id");
    std::fs::write(&file, "{").unwrap();
    assert!(read(&quiet_a).is_none() && read(&quiet).is_none(), "bots.json refused");
    std::fs::write(&file, &good).unwrap();
    assert!(read(&quiet_a).is_some() && default_reads());
    std::fs::write(&assign, "{").unwrap();
    assert!(read(&quiet_a).is_none() && read(&quiet_b).is_none() && read(&quiet).is_none() && may(&of_a).is_err(), "assign.json refused");
}

#[test]
fn a_note_the_owner_gave_on_the_notes_page_reaches_a_codex_chat() {
    let fake = HubFake::new("ok", (1, 0), &[]);
    let (notes, _dir) = api_notes();
    let (program, source) = (fake.program(), notes.source().unwrap());
    let t = TestApp::build(move |data| crate::app_with(mock_builder(), Chats::new(&program, data.join("chats")).with_notes(source)));
    let chat = t.new_chat();
    say(&t, &chat, "tell me about pasta");
    let injects = fake.injects();
    assert_eq!(injects.len(), 1, "{injects:?}");
    assert!(injects[0][0]["content"][0]["text"].as_str().unwrap().contains("how to cook pasta well"));
}

#[test]
fn a_note_the_owner_gave_on_the_notes_page_reaches_a_claude_chat() {
    let fake = HubFake::new("ok", (1, 0), &[]);
    let (notes, _dir) = api_notes();
    let (program, source) = (fake.program(), notes.source().unwrap());
    let t = TestApp::build(move |data| crate::app_with(mock_builder(), Chats::new(&program, data.join("chats")).with_notes(source)));
    let chats = t.app.state::<Arc<Chats>>();
    let block = chats.note_source("c0", EngineId::Claude, "pasta").expect("a source")().expect("a block");
    assert!(block.text.contains("how to cook pasta well"), "{}", block.text);
}

#[test]
fn no_rule_a_narrowed_chat_or_an_engine_ceiling_means_no_note() {
    let fake = HubFake::new("ok", (1, 0), &[]);
    let fx = Fixture::new();
    let n = fx.vault.create("", "Pasta", &[], "pasta").unwrap();
    let t = notes_app(&fake, &fx);
    let (a, b, c) = (t.new_chat(), t.new_chat(), t.new_chat());
    say(&t, &a, "pasta"); // no rule at all
    fx.grant(&n.id);
    fx.access.lock().unwrap().chat_narrow.insert(b.clone(), vec![]);
    say(&t, &b, "pasta"); // this chat may use none
    fx.access.lock().unwrap().engines.insert(n.id.clone(), vec!["claude".into()]);
    say(&t, &c, "pasta"); // the note may not go to Codex
    assert!(fake.injects().is_empty() && !fake.methods().iter().any(|m| m == "thread/inject_items"));
    fx.access.lock().unwrap().engines.clear();
    say(&t, &c, "pasta");
    assert_eq!(fake.injects().len(), 1);
}

#[test]
fn a_codex_that_refuses_the_item_still_answers_and_the_notes_are_not_counted_as_sent() {
    let fake = HubFake::new("inject_fail", (1, 0), &[]);
    let fx = Fixture::new();
    let n = fx.vault.create("", "Pasta", &[], "pasta").unwrap();
    fx.grant(&n.id);
    let t = notes_app(&fake, &fx);
    let chat = t.new_chat();
    say(&t, &chat, "pasta");
    assert!(fake.methods().iter().any(|m| m == "turn/start"));
    let chats = t.app.state::<Arc<Chats>>();
    assert_eq!(chats.memo.seen(&chat).bytes, 0);
}

#[test]
fn a_turn_that_ends_after_its_chat_was_deleted_keeps_nothing() {
    let fake = HubFake::new("ok", (1, 0), &[]);
    let t = TestApp::new(&fake.program());
    let chat = t.new_chat();
    say(&t, &chat, "hello");
    let files = || std::fs::read_dir(t.data.join("transcripts")).map(|d| d.flatten().count()).unwrap_or(0);
    assert_eq!(files(), 1);
    t.call("chat_delete", json!({ "chat": chat })).unwrap();
    assert_eq!(files(), 0);
    // the turn's own write, a moment after its DONE and after the delete
    let chats = t.app.state::<Arc<Chats>>();
    chats.record_turn(&chat, EngineId::Codex, None, "late question", "late answer");
    assert_eq!(files(), 0, "no file comes back for a deleted chat");
}

#[test]
fn chat_code_reaches_the_vault_only_through_the_context_door() {
    // I1: no command or event of a chat can list, read or write notes for the screen. The chat sources never name an
    // owner read or a write, and only `notes.rs` names the vault at all.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut checked = 0;
    for sub in ["chat", "engine", "codex"] {
        let mut stack = vec![dir.join(sub)];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let path = e.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if !name.ends_with(".rs") || name.contains("tests") || name == "notes.rs" {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                let code = text.split("#[cfg(test)]").next().unwrap();
                for banned in ["owner_", "vault::", "Vault", "NoteSource"] {
                    // the field and builder in chat/mod.rs name the trait; nothing else may
                    if banned == "NoteSource" && name == "mod.rs" && sub == "chat" {
                        continue;
                    }
                    assert!(!code.contains(banned), "{} names {banned}", path.display());
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 20, "{checked} files looked at");
    let notes = std::fs::read_to_string(dir.join("chat/notes.rs")).unwrap();
    let code = notes.split("#[cfg(test)]").next().unwrap();
    assert!(!code.contains("owner_") && !code.contains(".create(") && !code.contains(".update(") && !code.contains(".get(") && !code.contains(".list("));
    assert!(code.contains(".context("), "the one vault call");
    // and the app registers no command that returns a note
    let lib = std::fs::read_to_string(dir.join("lib.rs")).unwrap();
    assert!(!lib.contains("vault::") || !lib.contains("generate_handler") || !lib.split("generate_handler").nth(1).unwrap().contains("vault"));
}

#[test]
fn prewarm_opens_codex_hub_and_checks_account_once_before_chat_new() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&fake.program());
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    chats.prewarm();
    fake.wait_for_method("account/read");
    let chat = t.new_chat();
    t.call("chat_check_account", json!({ "chat": chat })).unwrap();
    let methods = fake.methods();
    assert_eq!(methods.iter().filter(|m| *m == "initialize").count(), 1);
    assert_eq!(methods.iter().filter(|m| *m == "account/read").count(), 1);
}

#[test]
fn folder_chat_checks_account_off_critical_path_and_retries_sign_in_preserving_chat_id() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let folder = crate::testkit::FolderFake::new("external_login");
    let t = TestApp::folder(&hub.program(), &folder.program(), Duration::from_secs(5));
    let dir = t.project();
    let draft = t.call("chat_new", json!({ "folder": dir })).unwrap()["chat"].as_str().unwrap().to_owned();
    assert_eq!(folder.requests("account/read").len(), 0, "Workspace::open skips account/read");
    assert_eq!(t.call("chat_check_account", json!({ "chat": draft })).unwrap_err()["kind"], "not_signed_in");
    assert_eq!(t.call("chat_send", json!({ "chat": draft, "text": "hello" })).unwrap_err()["kind"], "not_signed_in");
    assert!(folder.requests("turn/start").is_empty());

    std::fs::write(Path::new(&folder.program()).with_file_name("login"), "").unwrap();
    let reopened = t.call("chat_open", json!({ "chat": draft, "retrySignIn": true })).unwrap();
    assert_eq!(reopened["chat"], draft);
    t.call("chat_check_account", json!({ "chat": draft })).unwrap();
    let answer = t.call("chat_send", json!({ "chat": draft, "text": "say:ok" })).unwrap();
    assert_eq!(answer["text"], "ok");
    assert_eq!(folder.requests("initialize").len(), 2);
}

/// S32: a text app with both stores (the chats have the memory tools, so a new chat is told the short index)
fn s32_app(program: &str) -> TestApp {
    let program = program.to_owned();
    TestApp::build(move |data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&program, data);
        crate::app_with(mock_builder(), Chats::with_workspace(&program, data.join("chats"), Some(ws)).with_memory(Memory::at(data)).with_model_memory(Memory::model_at(data)))
    })
}

/// S32: 22 short notes, the first (oldest) one `PELICAN`; the index shows the newest 20, so `PELICAN` is not in it until it is pinned
fn s32_notes(t: &TestApp) -> Value {
    let first = t.call("memory_add", json!({ "text": "PELICAN is the release word" })).unwrap()["id"].clone();
    for i in 0..21 {
        t.call("memory_add", json!({ "text": format!("filler note {i:02}") })).unwrap();
    }
    first
}

fn told_last(hub: &HubFake) -> String {
    hub.start_instructions().last().unwrap().as_str().unwrap().to_owned()
}

#[test]
fn s32_a_pin_made_after_the_empty_chat_was_made_reaches_that_chat_at_its_first_message() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = s32_app(&hub.program());
    let pelican = s32_notes(&t);
    let chat = t.new_chat(); // the screen keeps this one ready
    assert!(!told_last(&hub).contains("PELICAN"), "the 22nd-newest note is not in the index");
    let starts = hub.start_instructions().len();
    t.call("memory_set_pinned", json!({ "id": pelican, "pinned": true })).unwrap();
    // nothing starts at the change: no thread, no process
    assert_eq!(hub.start_instructions().len(), starts);
    hub.assert_no_process_but_one();
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    assert!(told_last(&hub).contains("PELICAN is the release word"), "the chat that was open before the pin is told the pin: {}", told_last(&hub));
    assert_eq!(hub.start_instructions().len(), starts + 1, "one new thread, made when it was needed");
    hub.assert_no_process_but_one();
    assert_eq!(hub.methods().iter().filter(|m| *m == "initialize").count(), 1, "the same Codex process, not a second one");
    assert!(t.app.state::<Arc<Chats>>().entry(&chat).is_some(), "same key");
    assert!(hub.methods().iter().any(|m| m == "thread/unsubscribe"), "the old empty thread was let go");
    // the next change does not touch it again: it has a message now
    t.call("memory_add", json!({ "text": "another note" })).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    assert_eq!(hub.start_instructions().len(), starts + 1, "a chat with a message keeps what it started with");
}

#[test]
fn s32_a_chat_with_a_message_is_not_touched_by_a_change_and_other_kinds_of_change_count_too() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = s32_app(&hub.program());
    let pelican = s32_notes(&t);
    let open = t.new_chat();
    t.call("chat_send", json!({ "chat": open, "text": "say:ok" })).unwrap();
    let (starts, unsubs) = (hub.start_instructions().len(), hub.methods().iter().filter(|m| *m == "thread/unsubscribe").count());
    t.call("memory_set_pinned", json!({ "id": pelican, "pinned": true })).unwrap();
    // another empty chat: an edit, a delete and an add each count (pin and unpin were the first)
    let empty = t.new_chat();
    let filler = t.call("memory_list", json!({})).unwrap()["notes"][1]["id"].clone();
    t.call("memory_edit", json!({ "id": filler, "text": "PUFFIN edited" })).unwrap();
    t.call("chat_send", json!({ "chat": open, "text": "say:ok" })).unwrap();
    assert_eq!(*t.app.state::<Arc<Chats>>().entry(&open).unwrap().thread.lock().unwrap(), open, "the open chat is still on its own thread");
    assert_eq!(hub.start_instructions().len(), starts + 1, "the open chat made no new thread (the one more is the empty chat's own)");
    assert_eq!(hub.methods().iter().filter(|m| *m == "thread/unsubscribe").count(), unsubs + 1, "only the empty chat was let go, never the open one");
    t.call("chat_send", json!({ "chat": empty, "text": "say:ok" })).unwrap();
    assert!(told_last(&hub).contains("PUFFIN edited"), "{}", told_last(&hub));
    hub.assert_no_process_but_one();
}

#[test]
fn s32_a_folder_chat_that_nobody_wrote_in_is_told_the_new_notes_and_leaves_one_process() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("resume_missing"));
    let t = TestApp::folder_memory(&hub.program(), &folder.program());
    let project = t.project();
    let chat = t.call("chat_new", json!({ "folder": project })).unwrap()["chat"].as_str().unwrap().to_owned();
    assert!(!folder.request("thread/start")["developerInstructions"].as_str().unwrap().contains("HERON"));
    t.call("memory_add", json!({ "folder": project, "text": "only this folder HERON" })).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    let starts = folder.requests("thread/start");
    assert_eq!(starts.len(), 2, "a new thread stood in for the empty one");
    assert!(starts[1]["developerInstructions"].as_str().unwrap().contains("only this folder HERON"));
    folder.wait_until(|| folder.running() == 1);
    assert_eq!(folder.running(), 1, "the released chat's process stopped: the stand-in has the only one");
    t.app.state::<Arc<Chats>>().close();
    folder.assert_none_running();
}

#[test]
fn s33_chat_new_ties_the_chat_to_its_bot_and_only_to_a_bot_that_exists() {
    use crate::bots::{Bot, Bots, Who};
    let fake = HubFake::new("ok", (1, 0), &[]);
    let t = TestApp::with_bots(&fake.program());
    let bots = Bots::at(&t.data);
    // an unknown id is refused before any chat is made, and makes no folder (B1)
    let err = t.call("chat_new", json!({ "bot": "0123456789abcdef" })).unwrap_err();
    assert_eq!(err["kind"], "bot_unknown");
    assert!(!fake.methods().iter().any(|m| m == "thread/start"), "{:?}", fake.methods());
    assert!(!t.data.join("bots").exists());
    // no bot, or `default`: a chat as before, nothing written (G1)
    let plain = t.new_chat();
    let default = t.call("chat_new", json!({ "bot": "default" })).unwrap()["chat"].as_str().unwrap().to_owned();
    assert!(!t.data.join("bots").exists());
    assert_eq!((bots.who(&plain), bots.who(&default)), (Who::Default, Who::Default));
    // a bot that exists: the entry is written before the id comes back
    let made = bots.add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap();
    let chat = t.call("chat_new", json!({ "bot": made.id })).unwrap()["chat"].as_str().unwrap().to_owned();
    assert_eq!(bots.who(&chat), Who::Bot(made.id.clone()));
    assert_eq!(t.call("chat_new", json!({ "bot": "Scribe" })).unwrap_err()["kind"], "bot_unknown", "a name is not an id");
    // the chat list says which bot a chat is tied to, and says nothing for a Default chat
    let seed = hub_seed_id(0);
    assert!(t.call("chat_list", json!({})).unwrap()["chats"][0].get("bot").is_none());
    bots.bind(&seed, &made.id).unwrap();
    assert_eq!(t.call("chat_list", json!({})).unwrap()["chats"][0]["bot"], made.id.as_str());
}

#[test]
fn s33_a_chat_whose_bot_cannot_be_tied_is_let_go_and_never_left_as_a_default_chat() {
    use crate::bots::{Bot, Bots};
    let fake = HubFake::new("ok", (1, 0), &[]);
    let t = TestApp::with_bots(&fake.program());
    let made = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap();
    let chats = t.app.state::<Arc<Chats>>();
    let (listed, open) = (t.call("chat_list", json!({})).unwrap(), chats.chats.lock().unwrap().len());
    // the write of assign.json fails after the chat was made
    chats.bots().unwrap().fail_write.store(true, std::sync::atomic::Ordering::Relaxed);
    let err = t.call("chat_new", json!({ "bot": made.id })).unwrap_err();
    assert_eq!(err["kind"], "bot_unsafe");
    assert_eq!(t.call("chat_list", json!({})).unwrap(), listed, "no new chat is listed");
    assert_eq!(chats.chats.lock().unwrap().len(), open, "no new chat is open");
    assert!(!t.data.join("bots/assign.json").exists());
    // the next one works
    let chat = t.call("chat_new", json!({ "bot": made.id })).unwrap()["chat"].as_str().unwrap().to_owned();
    assert_eq!(Bots::at(&t.data).who(&chat), crate::bots::Who::Bot(made.id));
}

#[test]
fn s33_chat_new_with_a_bot_is_refused_where_there_is_no_bot_store() {
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&fake.program());
    assert_eq!(t.call("chat_new", json!({ "bot": "0123456789abcdef" })).unwrap_err()["kind"], "bots_unavailable");
    t.new_chat();
}

#[test]
fn s33_bot_list_has_default_first_and_names_a_refused_store() {
    use crate::bots::{Bot, Bots};
    let fake = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::with_bots(&fake.program());
    let none = t.call("bot_list", json!({})).unwrap();
    assert_eq!((none["bots"].as_array().unwrap().len(), none["bots"][0]["id"].as_str(), none["bots"][0]["color"].as_u64()), (1, Some("default"), Some(8)));
    assert!(!t.data.join("bots").exists(), "listing makes nothing");
    let made = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, mcp: vec!["notes".into()], ..Bot::default_bot() }).unwrap();
    let list = t.call("bot_list", json!({})).unwrap();
    assert_eq!(list["bots"][1], json!({ "id": made.id, "name": "Scribe", "role": "Writer", "color": 3, "instructions": "", "mcp": ["notes"], "chats": 0, "unread": 0 }));
    std::fs::write(t.data.join("bots").join("bots.json"), "{\"version\":99}").unwrap();
    let refused = t.call("bot_list", json!({})).unwrap();
    assert_eq!((refused["unsafe"].as_str(), refused["bots"].as_array().unwrap().len()), (Some("bots.json"), 1));

    // the screen's own commands take the names the screen sends; empty boxes are "not set"
    std::fs::remove_file(t.data.join("bots").join("bots.json")).unwrap();
    let new = t.call("bot_create", json!({ "name": "Coder", "role": "", "color": 2, "instructions": "", "engine": "", "model": "", "effort": "" })).unwrap();
    assert_eq!((new["role"].as_str(), new["engine"].clone(), new["model"].clone()), (Some("General"), json!(null), json!(null)));
    let id = new["id"].as_str().unwrap();
    assert_eq!(t.call("bot_create", json!({ "name": "x", "color": 8 })).unwrap_err()["why"], "color");
    assert_eq!(t.call("bot_pin", json!({ "bot": id, "pinned": true })).unwrap(), json!([id]));
    assert_eq!(t.call("bot_list", json!({})).unwrap()["pins"], json!([id]));
    assert_eq!(t.call("bot_chats", json!({ "bot": id, "archived": false })).unwrap()["total"], 0);
    t.call("bot_seen", json!({ "chat": "chat-1" })).unwrap();
    assert!(Bots::at(&t.data).seen().unwrap().contains_key("chat-1"));
}

/// S33 I2 and F1, Codex: a bot's new chats (the thread that stands in for the unsaved one included) are told its instructions
/// before the notes and start in its folder; a Default chat is told neither. Without and with the memory tools.
#[test]
fn s33_a_bots_new_codex_chats_are_told_its_instructions_before_the_notes_and_start_in_its_folder() {
    use crate::bots::{Bot, Bots, INSTRUCTIONS_HEADER};
    let block = format!("{INSTRUCTIONS_HEADER}\n\nalways end with HERON");
    for tools in [false, true] {
        let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("resume_missing"));
        // not under `$TMPDIR`: its random part looks like a token, and a bot folder that looks like one is not saved
        let t = TestApp::build_in(PathBuf::from(format!("/tmp/aw-s33-{}-{tools}", std::process::id())), |data| {
            std::fs::create_dir_all(data.join("project")).unwrap();
            let ws = Workspace::for_tests(&folder.program(), data);
            let bots = Arc::new(Bots::at(data));
            let mut chats = Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(Bots::at(data)).with_memory(Memory::at(data).with_bots(bots.clone()));
            if tools {
                chats = chats.with_model_memory(Memory::model_at(data).with_bots(bots));
            }
            crate::app_with(mock_builder(), chats)
        });
        let bots = Bots::at(&t.data);
        let make = |name: &str, instructions: &str, folder: Option<String>| bots.add(&Bot { name: name.into(), role: "Writer".into(), color: 3, instructions: instructions.into(), folder, ..Bot::default_bot() }).unwrap().id;
        let a = make("Scribe", "always end with HERON", None);
        let desk = make("Desk", "always end with HERON", Some(t.project().to_string_lossy().into_owned()));
        make("Other", "always end with EGRET", None);
        for bot in [&a, &desk] {
            let note = t.call("memory_add", json!({ "bot": bot, "text": "only scribe OSPREY" })).unwrap();
            t.call("memory_set_pinned", json!({ "bot": bot, "id": note["id"], "pinned": true })).unwrap();
        }
        let told = |all: &[Value]| all.last().unwrap().as_str().unwrap().to_owned();
        let check = |text: String| {
            assert!(text.contains(&format!("\n\n{block}\n\n")) && text.find(&block) < text.find("OSPREY"), "tools {tools}: {text}");
            assert!(text.contains("OSPREY") && !text.contains("EGRET"), "tools {tools}: {text}");
        };
        // a text chat: made as Default, then told again before its first message by the thread that stands in for it
        let chat = t.call("chat_new", json!({ "bot": a })).unwrap()["chat"].as_str().unwrap().to_owned();
        t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
        assert_eq!(hub.start_instructions().len(), 2, "a new thread stood in for the unsaved one");
        check(told(&hub.start_instructions()));
        // a Default chat: not a word of either bot
        let plain = t.new_chat();
        t.call("chat_send", json!({ "chat": plain, "text": "say:ok" })).unwrap();
        let text = told(&hub.start_instructions());
        assert!(!text.contains("bot's instructions") && !text.contains("HERON") && !text.contains("OSPREY"), "{text}");
        // no folder chosen: the bot's own, and the folder chat is told the same
        let made = t.call("chat_new", json!({ "bot": desk })).unwrap();
        assert_eq!((made["folder"].as_str(), made.get("folderSkipped")), (t.project().to_str(), None));
        t.call("chat_send", json!({ "chat": made["chat"], "text": "say:ok" })).unwrap();
        let starts: Vec<Value> = folder.requests("thread/start").iter().map(|p| p["developerInstructions"].clone()).collect();
        assert_eq!(starts.len(), 2);
        check(told(&starts));
        // S33 N1/B3: each thread that stands in is recorded for the same bot, also the one `chat_open` makes
        let chats = t.app.state::<Arc<Chats>>().inner().clone();
        let stands_in = |key: &str| chats.entry(key).unwrap().thread.lock().unwrap().clone();
        for (key, bot) in [(chat.as_str(), &a), (made["chat"].as_str().unwrap(), &desk)] {
            assert_ne!(stands_in(key), key, "tools {tools}");
            assert_eq!(bots.who(&stands_in(key)), crate::bots::Who::Bot(bot.clone()), "tools {tools}");
        }
        let opened = t.call("chat_new", json!({ "bot": desk })).unwrap()["chat"].as_str().unwrap().to_owned();
        chats.release(&opened);
        t.call("chat_open", json!({ "chat": opened })).unwrap();
        assert_ne!(stands_in(&opened), opened, "tools {tools}");
        assert_eq!(bots.who(&stands_in(&opened)), crate::bots::Who::Bot(desk.clone()), "tools {tools}");
        chats.close();
    }
}

/// S33 B3 (Security L1 on #313): a thread that stands in for a bot chat and cannot be recorded for its bot is never used:
/// the send or the open fails, no message leaves, and the chat keeps the thread it had. All three places.
#[test]
fn s33_b3_a_stand_in_thread_that_cannot_be_recorded_is_never_used() {
    use crate::bots::{Bot, Bots};
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("resume_missing"));
    let t = TestApp::build_in(PathBuf::from(format!("/tmp/aw-s33-carry-{}", std::process::id())), |data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&folder.program(), data);
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(Bots::at(data)))
    });
    let bots = Bots::at(&t.data);
    let make = |name: &str, folder: Option<String>| bots.add(&Bot { name: name.into(), role: "Writer".into(), color: 3, folder, ..Bot::default_bot() }).unwrap().id;
    let (a, desk) = (make("Scribe", None), make("Desk", Some(t.project().to_string_lossy().into_owned())));
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    let new = |bot: &str| t.call("chat_new", json!({ "bot": bot })).unwrap()["chat"].as_str().unwrap().to_owned();
    let refuses = |command: &str, body: Value, key: &str| {
        chats.bots().unwrap().fail_write.store(true, std::sync::atomic::Ordering::Relaxed);
        let error = t.call(command, body);
        assert!(error.is_err(), "{command}: {error:?}");
        assert_eq!(*chats.entry(key).unwrap().thread.lock().unwrap(), key, "{command}");
    };
    let text = new(&a);
    refuses("chat_send", json!({ "chat": text, "text": "say:ok" }), &text);
    let sent = new(&desk);
    refuses("chat_send", json!({ "chat": sent, "text": "say:ok" }), &sent);
    let opened = new(&desk);
    chats.release(&opened);
    refuses("chat_open", json!({ "chat": opened }), &opened);
    assert!(!hub.methods().iter().any(|m| m == "turn/start") && folder.requests("turn/start").is_empty(), "no message left");
    // I17: no row is left for a thread that was not used; the two chats keep theirs
    let mut rows: Vec<String> = chats.workspace().unwrap().record().chats().unwrap().into_iter().map(|r| r.0).collect();
    rows.sort();
    let mut kept = vec![sent.clone(), opened.clone()];
    kept.sort();
    assert_eq!(rows, kept);
    // the record can be written again: the same chat sends, as the same bot
    t.call("chat_send", json!({ "chat": text, "text": "say:ok" })).unwrap();
    let thread = chats.entry(&text).unwrap().thread.lock().unwrap().clone();
    assert_eq!(bots.who(&thread), crate::bots::Who::Bot(a));
}

/// A new thread that stands in for an unsaved folder chat is that chat: listed once, under the id the screen knows, for its bot.
/// After a restart, under the recorded (new) thread, still once
#[test]
fn s33_a_folder_chat_with_a_stand_in_thread_is_one_row_of_its_bot() {
    use crate::bots::{Bot, Bots};
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("resume_missing"));
    // a short path under /tmp: the bot's folder is kept in bots.json
    let t = TestApp::build_in(PathBuf::from(format!("/tmp/aw-s33-rows-{}", std::process::id())), |data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&folder.program(), data);
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(Bots::at(data)))
    });
    let project = t.project();
    let desk = Bots::at(&t.data).add(&Bot { name: "Desk".into(), role: "Writer".into(), color: 3, folder: Some(project.to_string_lossy().into_owned()), ..Bot::default_bot() }).unwrap().id;
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    // a new chat of the bot, let go before its first message: the send makes a new thread stand in for it
    let stand_in = || {
        let chat = t.call("chat_new", json!({ "bot": desk })).unwrap()["chat"].as_str().unwrap().to_owned();
        chats.release(&chat);
        t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
        let thread = chats.entry(&chat).unwrap().thread.lock().unwrap().clone();
        assert_ne!(thread, chat);
        (chat, thread)
    };
    let (kept, gone) = (stand_in(), stand_in());
    // the list fake reads its saved threads when it starts, which is at the first list below
    hub.set_store(&Value::Object([&kept.1, &gone.1].into_iter().enumerate().map(|(i, id)| (id.clone(), json!({ "id": id, "cwd": project,
        "createdAt": 1_700_000_000 + i, "updatedAt": 1_700_000_000 + i, "preview": "say:ok", "missing": false, "turns": [] }))).collect()));
    let rows = |chats: &Arc<Chats>, archived: bool| {
        let mut ids: Vec<(String, Option<String>)> = chats.screen_folders(chats.epoch(), archived).unwrap().chats.into_iter().map(|c| (c.info.chat, c.info.bot)).collect();
        ids.sort();
        ids
    };
    let of_desk = |ids: &[&String]| {
        let mut ids: Vec<(String, Option<String>)> = ids.iter().map(|id| ((*id).clone(), Some(desk.clone()))).collect();
        ids.sort();
        ids
    };
    let count = |chats: &Arc<Chats>| chats.bot_rows(chats.epoch()).unwrap().bots.into_iter().find(|r| r.bot.id == desk).unwrap().chats;
    assert_eq!(rows(&chats, false), of_desk(&[&kept.0, &gone.0]));
    assert_eq!(count(&chats), 2);

    t.call("chat_delete", json!({ "chat": gone.0 })).unwrap();
    assert_eq!((rows(&chats, false), rows(&chats, true), count(&chats)), (of_desk(&[&kept.0]), vec![], 1));

    // archive forgets the chat's entry, not the id the screen knows; after a restart the list has Codex's own id
    chats.release(&kept.0);
    t.call("chat_archive", json!({ "chat": kept.0 })).unwrap();
    assert_eq!((rows(&chats, false), rows(&chats, true), count(&chats)), (vec![], of_desk(&[&kept.0]), 0));
    t.call("chat_unarchive", json!({ "chat": kept.0 })).unwrap();
    assert_eq!((rows(&chats, false), rows(&chats, true), count(&chats)), (of_desk(&[&kept.0]), vec![], 1));

    // I37: its bot missing from a readable bots.json: the chat is in no row, and counted so the screen can say so
    let file = t.data.join("bots").join("bots.json");
    let made = std::fs::read(&file).unwrap();
    std::fs::write(&file, r#"{"version":1,"bots":[]}"#).unwrap();
    let list = chats.bot_rows(chats.epoch()).unwrap();
    assert_eq!((list.hidden, list.refused, list.bots.len()), (1, None, 1));
    std::fs::write(&file, made).unwrap();

    chats.close();
    let ws = Workspace::for_tests(&folder.program(), &t.data);
    let again = Arc::new(Chats::with_workspace(&hub.program(), t.data.join("chats"), Some(ws)).with_bots(Bots::at(&t.data)));
    assert_eq!((rows(&again, false), count(&again)), (of_desk(&[&kept.1]), 1));
    again.close();
}

/// S33 F1 and F2: a bot folder the guard refuses is not replaced by another one; the chat has none and says why. The owner's
/// own choice of folder wins.
#[test]
fn s33_a_bot_folder_that_is_gone_gives_a_chat_without_a_folder_that_says_why() {
    use crate::bots::{Bot, Bots};
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::build(|data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&folder.program(), data);
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(Bots::at(data)))
    });
    let gone = "/no/such/folder".to_owned();
    let a = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, folder: Some(gone), ..Bot::default_bot() }).unwrap().id;
    let made = t.call("chat_new", json!({ "bot": a })).unwrap();
    assert_eq!((made.get("folder"), made["folderSkipped"]["kind"].as_str()), (None, Some("folder_refused")), "{made}");
    assert!(folder.requests("thread/start").is_empty());
    assert_eq!(Bots::at(&t.data).who(made["chat"].as_str().unwrap()), crate::bots::Who::Bot(a.clone()));
    let chosen = t.call("chat_new", json!({ "bot": a, "folder": t.project() })).unwrap();
    assert_eq!((chosen["folder"].as_str(), chosen.get("folderSkipped")), (t.project().to_str(), None));
    t.app.state::<Arc<Chats>>().close();
}

/// S33: a Codex bot's model and thinking level are its new chats' pick; the last pick, which Default chats take, stays
#[test]
fn s33_a_codex_bots_model_and_effort_are_its_new_chats_pick_and_not_the_last_pick() {
    use crate::bots::{Bot, Bots};
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::with_bots(&hub.program());
    let a = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, model: Some("fake-alpha".into()), effort: Some("high".into()), ..Bot::default_bot() }).unwrap().id;
    let first = t.new_chat();
    t.call("models_list", json!({})).unwrap();
    let chat = t.call("chat_new", json!({ "bot": a })).unwrap()["chat"].as_str().unwrap().to_owned();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    let plain = t.new_chat();
    t.call("chat_send", json!({ "chat": plain, "text": "two" })).unwrap();
    assert_eq!(hub.turn_picks(), [json!({ "model": "fake-alpha", "effort": "high" }), json!({})], "{first}");
}

/// S33, Claude: a bot's engine, level and instructions start its new chat (Sonnet when no model is named); the owner's
/// choice of engine wins, and the bot's model and level then stay out
#[test]
fn s33_a_claude_bot_starts_its_chat_with_its_engine_level_and_instructions() {
    use crate::bots::{Bot, Bots, INSTRUCTIONS_HEADER};
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::with_bots(&hub.program());
    let log = Arc::new(claude_tests::SpawnLog::default());
    let chats = t.app.state::<Arc<Chats>>();
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let a = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, instructions: "always end with HERON".into(), engine: Some("claude".into()), effort: Some("high".into()), ..Bot::default_bot() }).unwrap().id;
    let chat = t.call("chat_new", json!({ "bot": a })).unwrap()["chat"].as_str().unwrap().to_owned();
    chats.refresh_empty(); // as `chat_send` does before the first message
    let entry = chats.entry(&chat).unwrap();
    let claude = entry.claude.as_ref().expect("a Claude chat");
    assert_eq!((claude.model().as_str(), claude.effort().as_deref()), ("claude-sonnet-5-6", Some("high")));
    assert_eq!(claude.instructions(), Some(format!("{INSTRUCTIONS_HEADER}\n\nalways end with HERON")));
    let owned = t.call("chat_new", json!({ "bot": a, "model": "claude-sonnet-5-5" })).unwrap()["chat"].as_str().unwrap().to_owned();
    assert_eq!(chats.entry(&owned).unwrap().claude.as_ref().unwrap().effort(), None, "the owner's model drops the bot's level");
    let codex = t.call("chat_new", json!({ "bot": a, "engine": "codex" })).unwrap()["chat"].as_str().unwrap().to_owned();
    let entry = chats.entry(&codex).unwrap();
    assert!(entry.claude.is_none() && entry.pick.lock().unwrap().is_none());
    // with the memory tools the instructions come before the memory index
    let data = t.data.join("tools");
    let (memory, model) = (Memory::at(&data), Memory::model_at(&data));
    let bots = Bots::at(&data);
    let b = bots.add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, instructions: "always end with HERON".into(), ..Bot::default_bot() }).unwrap().id;
    let memory = memory.with_bots(Arc::new(Bots::at(&data)));
    let note = memory.add(&crate::memory::Scope::Bot(b.clone()), "only scribe OSPREY").unwrap();
    memory.set_pinned(&crate::memory::Scope::Bot(b.clone()), &note.id, true, 0).unwrap();
    let with_tools = Chats::new(&hub.program(), data.join("chats")).with_bots(Bots::at(&data)).with_memory(memory).with_model_memory(model);
    let told = with_tools.claude_told(None, &crate::bots::Who::Bot(b)).0.unwrap();
    let block = format!("{INSTRUCTIONS_HEADER}\n\nalways end with HERON\n\n");
    assert!(told.starts_with(&block) && told.contains("OSPREY"), "{told}");
    let default = with_tools.claude_told(None, &crate::bots::Who::Default).0.unwrap_or_default();
    assert!(!default.contains("HERON") && !default.contains("OSPREY"), "{default}");
    chats.close();
}

/// S33: a bot chat never takes `last`, the app's newest folder: the owner's folder, else the bot's, else none
#[test]
fn s33_a_bot_chat_takes_its_bots_folder_or_none_and_never_the_last_folder() {
    use crate::bots::{Bot, Bots};
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    // not under `$TMPDIR` (see the instructions test)
    let t = TestApp::build_in(PathBuf::from(format!("/tmp/aw-s33-{}-last", std::process::id())), |data| {
        for dir in ["project", "mine"] {
            std::fs::create_dir_all(data.join(dir)).unwrap();
        }
        let ws = Workspace::for_tests(&folder.program(), data);
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(Bots::at(data)))
    });
    let mine = std::fs::canonicalize(t.data.join("mine")).unwrap();
    let make = |folder: Option<&Path>| Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, folder: folder.map(|f| f.to_string_lossy().into_owned()), ..Bot::default_bot() }).unwrap().id;
    let (a, b) = (make(Some(&mine)), make(None));
    t.call("chat_new", json!({ "folder": t.project() })).unwrap();
    let made = |bot: &str| t.call("chat_new", json!({ "bot": bot, "last": true })).unwrap();
    assert_eq!(made(&a)["folder"].as_str(), mine.to_str());
    assert_eq!(made(&b).get("folder"), None);
    assert_eq!(t.call("chat_new", json!({ "last": true })).unwrap()["folder"].as_str(), mine.to_str(), "Default takes the last folder as before");
    t.app.state::<Arc<Chats>>().close();
}

/// S33: a bot's folder that another provider holds gives a chat without a folder that says why
#[test]
fn s33_a_bot_folder_another_provider_holds_gives_a_chat_without_a_folder() {
    use crate::bots::{Bot, Bots};
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = TestApp::build_in(PathBuf::from(format!("/tmp/aw-s33-{}-held", std::process::id())), |data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&folder.program(), data);
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(Bots::at(data)))
    });
    let log = Arc::new(claude_tests::SpawnLog::default());
    t.app.state::<Arc<Chats>>().set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    let a = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, engine: Some("claude".into()), folder: Some(t.project().to_string_lossy().into_owned()), ..Bot::default_bot() }).unwrap().id;
    t.call("chat_new", json!({ "folder": t.project() })).unwrap();
    let made = t.call("chat_new", json!({ "bot": a })).unwrap();
    assert_eq!((made.get("folder"), made["folderSkipped"]["kind"].as_str()), (None, Some("folder_in_use")), "{made}");
    t.app.state::<Arc<Chats>>().close();
}

/// S33 B4: a bot deleted before its chat's first message: the chat is told nothing of it. And a thread for a chat that is no
/// longer in the map is told no notes at all (I10)
#[test]
fn s33_a_deleted_bot_or_a_dropped_chat_is_told_nothing() {
    use crate::bots::{Bot, Bots};
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::build(|data| {
        let bots = Arc::new(Bots::at(data));
        crate::app_with(mock_builder(), Chats::new(&hub.program(), data.join("chats")).with_bots(Bots::at(data)).with_memory(Memory::at(data).with_bots(bots)))
    });
    let a = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, instructions: "always end with HERON".into(), ..Bot::default_bot() }).unwrap().id;
    let pin = |args: Value| {
        let note = t.call("memory_add", args.clone()).unwrap();
        t.call("memory_set_pinned", json!({ "bot": args.get("bot"), "id": note["id"], "pinned": true })).unwrap();
    };
    pin(json!({ "text": "everyone KESTREL" }));
    pin(json!({ "bot": a, "text": "only scribe OSPREY" }));
    let chat = t.call("chat_new", json!({ "bot": a })).unwrap()["chat"].as_str().unwrap().to_owned();
    let file = t.data.join("bots").join("bots.json");
    std::fs::write(&file, std::fs::read_to_string(&file).unwrap().replace(r#""mcp":[]"#, r#""mcp":[],"deleting":true"#)).unwrap();
    assert_eq!(Bots::at(&t.data).who(&chat), crate::bots::Who::NoBot, "the file is marked");
    // DL3: nothing is sent in the chat of a bot being deleted
    let refused = t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap_err();
    assert_eq!(refused["kind"], "bot_unknown", "{refused}");
    // the record gone altogether (B4): the chat is sent in, and told nothing of it
    let marked = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, marked.replace(&a, "00000000-0000-4000-8000-000000000000")).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    let told = || hub.start_instructions().last().unwrap().as_str().unwrap_or_default().to_owned();
    let text = told();
    assert!(!["HERON", "OSPREY", "KESTREL"].iter().any(|w| text.contains(w)), "{text}");
    // a Default chat dropped from the map: the thread that would stand in for it
    let chats = t.app.state::<Arc<Chats>>();
    let plain = t.new_chat();
    assert!(told().contains("KESTREL"), "Default keeps its notes");
    let entry = chats.chats.lock().unwrap().remove(&plain).unwrap();
    entry.conv.lock().unwrap().take();
    let before = hub.start_instructions().len();
    chats.conversation(&entry, chats.epoch()).unwrap();
    assert_eq!(hub.start_instructions().len(), before + 1);
    assert!(!told().contains("KESTREL"), "{}", told());
    chats.close();
}

/// S33: a bot's model without a level, picked before any list came, is sent with its start level once the list is there,
/// and is not swapped for the default model
#[test]
fn s33_a_codex_bots_model_without_a_level_is_not_swapped_for_the_default() {
    use crate::bots::{Bot, Bots};
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::with_bots(&hub.program());
    let a = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, model: Some("fake-beta".into()), ..Bot::default_bot() }).unwrap().id;
    let chat = t.call("chat_new", json!({ "bot": a })).unwrap()["chat"].as_str().unwrap().to_owned();
    t.call("models_list", json!({})).unwrap();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    assert_eq!(hub.turn_picks(), [json!({ "model": "fake-beta", "effort": "low" })]);
}

/// S33 (#316): the bot's model is named even before a model list came, when the chat already runs on another
#[test]
fn s33_a_codex_bots_model_is_named_before_a_list_came() {
    use crate::bots::{Bot, Bots};
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::with_bots(&hub.program());
    let a = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, model: Some("fake-gone".into()), ..Bot::default_bot() }).unwrap().id;
    let chat = t.call("chat_new", json!({ "bot": a })).unwrap()["chat"].as_str().unwrap().to_owned();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    let told = || t.call("chat_model", json!({ "chat": chat })).unwrap()["bot"].clone();
    assert_eq!(told(), json!({ "wanted": "fake-gone", "why": "no_list" }));
    t.call("models_list", json!({})).unwrap();
    assert_eq!(told(), json!({ "wanted": "fake-gone", "why": "unavailable" }));
}

/// S33: a bot that names only a level puts it on the model the chat uses (its thread's, or the last pick's) when that model
/// takes it; the owner's own pick replaces it
#[test]
fn s33_a_codex_bots_level_alone_goes_onto_the_chats_model() {
    use crate::bots::{Bot, Bots};
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::with_bots(&hub.program());
    let make = |level: &str| Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, effort: Some(level.into()), ..Bot::default_bot() }).unwrap().id;
    let new = |bot: &str| t.call("chat_new", json!({ "bot": bot })).unwrap()["chat"].as_str().unwrap().to_owned();
    let send = |chat: &str| t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    let (high, minimal) = (make("high"), make("minimal"));
    let early = new(&high); // before any list
    t.call("models_list", json!({})).unwrap();
    send(&early); // the thread's model, fake-alpha
    let shown = new(&high);
    assert_eq!(t.call("chat_model", json!({ "chat": shown })).unwrap()["pick"], json!({ "model": "fake-alpha", "effort": "high" }));
    send(&new(&minimal)); // fake-alpha has no `minimal`: nothing is sent
    let own = new(&high);
    t.call("chat_model_set", json!({ "chat": own, "model": "fake-beta", "effort": "low" })).unwrap();
    send(&own);
    send(&new(&minimal)); // the last pick is fake-beta, which takes `minimal`
    assert_eq!(
        hub.turn_picks(),
        [json!({ "model": "fake-alpha", "effort": "high" }), json!({}), json!({ "model": "fake-beta", "effort": "low" }), json!({ "model": "fake-beta", "effort": "minimal" })]
    );
}

/// S33 PR 6b, the sidebar's cost: `cargo test --lib s33_speed -- --ignored --nocapture`. Median of 15 calls. The app-server
/// is the Python fake, so Codex's own time is not in these numbers.
#[test]
#[ignore = "prints timings"]
fn s33_speed_of_the_sidebar_lists_at_60_and_500_chats() {
    use crate::bots::{Bot, Bots};
    for n in [60, 500] {
        let fake = HubFake::new("ok", (n, 0), &[]);
        let t = TestApp::with_bots(&fake.program());
        let bots = Bots::at(&t.data);
        let bot = bots.add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
        for i in 0..n {
            bots.bind(&hub_seed_id(i as u128), &bot).unwrap(); // every chat is the bot's: the most there is to mark and count
        }
        let median = |cmd: &str, body: Value| {
            t.call(cmd, body.clone()).unwrap(); // starts the app-server
            let mut ms: Vec<f64> = (0..15)
                .map(|_| {
                    let at = std::time::Instant::now();
                    t.call(cmd, body.clone()).unwrap();
                    at.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            ms.sort_by(f64::total_cmp);
            ms[7]
        };
        assert_eq!(t.call("bot_list", json!({})).unwrap()["bots"][1]["chats"], n);
        let (list, rows, chats) = (median("chat_list", json!({})), median("bot_list", json!({})), median("bot_chats", json!({ "bot": bot, "archived": false })));
        println!("{n} chats: chat_list {list:.1} ms, bot_list {rows:.1} ms, bot_chats {chats:.1} ms");
    }
}

/// S33 PR 8b: `bot_save` makes and edits a bot; a refusal names the field and nothing is written (I3, F1, U1, P1); an edit
/// of the instructions reaches the bot's empty chats (I13)
#[test]
fn s33_bot_save_checks_every_field_and_an_edit_reaches_empty_chats() {
    use crate::bots::Bots;
    use crate::engine::claude::admin::McpAdmin;
    let hub = HubFake::new("ok", (0, 0), &[]);
    let folder = crate::testkit::FolderFake::new("resume_missing");
    // not under `$TMPDIR`: its random part looks like a token
    let t = TestApp::build_in(PathBuf::from(format!("/tmp/aw-s33-save-{}", std::process::id())), |data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&folder.program(), data);
        let bots = Arc::new(Bots::at(data));
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(Bots::at(data)).with_memory(Memory::at(data).with_bots(bots)))
    });
    let settings = Arc::new(crate::settings::Settings::at(&t.data));
    settings
        .mcp_edit(|list| {
            list.insert("s33-own".into(), json!({ "command": "/usr/bin/true" }));
            Ok(())
        })
        .unwrap();
    t.app.manage(Arc::new(McpAdmin::new(settings, t.data.clone(), Arc::new(|_| true))));
    let project = t.project().to_string_lossy().into_owned();
    let ask = |extra: Value| {
        let mut body = json!({ "name": "Scribe", "color": 3, "instructions": "say HERON" });
        body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        t.call("bot_save", body)
    };
    let made = ask(json!({ "mcp": ["s33-own"], "folder": format!("{project}/../project") })).unwrap();
    let id = made["id"].as_str().unwrap().to_owned();
    assert_eq!((made["role"].as_str(), made["folder"].as_str(), &made["mcp"]), (Some("General"), Some(project.as_str()), &json!(["s33-own"])), "{made}");
    let file = t.data.join("bots/bots.json");
    let before = std::fs::read(&file).unwrap();
    let secret = "ghp_aB3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0eF3hJ6";
    let data = t.data.to_string_lossy().into_owned();
    for (extra, kind, why) in [
        (json!({ "instructions": "x".repeat(2001) }), "bot_too_long", Some("instructions")),
        (json!({ "name": "" }), "bot_empty", Some("name")),
        (json!({ "name": secret }), "secret_detected", Some("name")),
        (json!({ "role": "AKIAIOSFODNN7EXAMPLE" }), "secret_detected", Some("role")),
        (json!({ "instructions": format!("use {secret}") }), "secret_detected", Some("instructions")),
        (json!({ "model": secret }), "secret_detected", Some("model")),
        (json!({ "effort": secret }), "secret_detected", Some("effort")),
        (json!({ "folder": format!("/tmp/{secret}") }), "secret_detected", Some("folder")),
        (json!({ "mcp": [secret] }), "secret_detected", Some("mcp")),
        (json!({ "mcp": ["not-the-owners"] }), "bot_bad_value", Some("mcp")),
        (json!({ "color": 8 }), "bot_bad_value", Some("color")),
        (json!({ "engine": "other" }), "bot_bad_value", Some("engine")),
        (json!({ "folder": data }), "folder_refused", None),
    ] {
        for bot in [json!({}), json!({ "bot": id })] {
            let mut extra = extra.clone();
            extra.as_object_mut().unwrap().extend(bot.as_object().unwrap().clone());
            let error = ask(extra.clone()).unwrap_err();
            assert_eq!(error["kind"], kind, "{extra}: {error}");
            if why.is_some() {
                assert_eq!(error["why"].as_str(), why, "{extra}: {error}");
            }
            assert!(!error.to_string().contains(secret), "the refused text is never sent back");
        }
    }
    assert_eq!(ask(json!({ "bot": "default" })).unwrap_err()["kind"], "bot_unknown", "Default has no settings page");
    assert_eq!(std::fs::read(&file).unwrap(), before, "a refusal writes nothing");
    // I13: an empty chat is told the instructions as they are when its first message goes
    let chat = t.call("chat_new", json!({ "bot": id })).unwrap();
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    let entry = chats.entry(chat["chat"].as_str().unwrap()).unwrap();
    entry.told.store(0, std::sync::atomic::Ordering::SeqCst); // as a chat that was told already
    ask(json!({ "bot": id, "instructions": "say EGRET" })).unwrap();
    assert_eq!(entry.told.load(std::sync::atomic::Ordering::SeqCst), u64::MAX, "told again before its first message");
    t.call("chat_send", json!({ "chat": chat["chat"], "text": "say:ok" })).unwrap();
    let told = folder.requests("thread/start").last().unwrap()["developerInstructions"].as_str().unwrap().to_owned();
    assert!(told.contains("EGRET") && !told.contains("HERON"), "{told}");
    // a bot being deleted is not edited
    let marked = String::from_utf8(std::fs::read(&file).unwrap()).unwrap().replace(r#""mcp":[]"#, r#""mcp":[],"deleting":true"#);
    std::fs::write(&file, marked).unwrap();
    assert_eq!(ask(json!({ "bot": id })).unwrap_err()["kind"], "bot_unknown");
    chats.close();
}

/// S33 (debt): a bot's thinking level that still waits for a model is not lost when its chat is archived and opened again
#[test]
fn s33_a_waiting_level_survives_archive() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    *chats.entry(&chat).unwrap().level.lock().unwrap() = Some("low".into());
    t.call("chat_archive", json!({ "chat": chat })).unwrap();
    t.call("chat_unarchive", json!({ "chat": chat })).unwrap();
    t.call("chat_open", json!({ "chat": chat })).unwrap();
    assert_eq!(chats.entry(&chat).unwrap().level.lock().unwrap().as_deref(), Some("low"));
    chats.close();
}

// ---- I84: a Codex bot's folder chat, and NoBot's, get none of the owner's MCP servers ----

/// Folder chats with the bot store, the fake folder server with one MCP server (`demo`), and one bot
fn i84_app(card_timeout: Duration) -> (TestApp, HubFake, crate::testkit::FolderFake, String) {
    use crate::bots::{Bot, Bots};
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("mcp"));
    let t = TestApp::build(|data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&folder.program(), data);
        let chats = Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(Bots::at(data));
        crate::app_with(mock_builder(), chats.with_card_timeout(card_timeout))
    });
    let bot = Bots::at(&t.data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
    (t, hub, folder, bot)
}

fn i84_new(t: &TestApp, bot: Option<&str>) -> String {
    t.call("chat_new", json!({ "folder": t.project(), "bot": bot })).unwrap()["chat"].as_str().unwrap().to_owned()
}

#[test]
fn i84_a_bots_codex_folder_chat_gets_no_mcp_server_however_it_starts() {
    let (t, _hub, folder, bot) = i84_app(CARD_TIMEOUT);
    let chats = t.app.state::<Arc<Chats>>().inner().clone();
    let off = |way: &str| {
        assert!(folder.args().contains("mcp_servers.demo.enabled=false"), "{way}: {}", folder.args());
        assert!(!folder.env().contains(&"CARGO_MANIFEST_DIR".to_owned()), "{way}");
    };
    // C3: from the first process, before any message
    let chat = i84_new(&t, Some(&bot));
    off("new chat");
    say(&t, &chat, "say:ok");
    off("first message");
    chats.release(&chat);
    say(&t, &chat, "say:ok");
    off("reopened by a message");
    chats.release(&chat);
    t.call("chat_open", json!({ "chat": chat })).unwrap();
    off("reopened from the list");
    folder.kill();
    folder.wait_until(|| chats.entry(&chat).unwrap().live().is_none());
    say(&t, &chat, "say:ok");
    off("after its process died");
    // a thread that stands in for an unsaved chat, both ways it is made
    let (listed, sent) = (i84_new(&t, Some(&bot)), i84_new(&t, Some(&bot)));
    folder.set_mode("mcp_resume_missing");
    let started = folder.requests("thread/start").len();
    chats.release(&listed);
    t.call("chat_open", json!({ "chat": listed })).unwrap();
    off("stand-in from the list");
    chats.release(&sent);
    say(&t, &sent, "say:ok");
    off("stand-in for a message");
    assert_eq!(folder.requests("thread/start").len(), started + 2);
    folder.set_mode("mcp");
    // Default, as before
    let plain = i84_new(&t, None);
    assert!(!folder.args().contains("mcp_servers.demo.enabled=false") && folder.env().contains(&"CARGO_MANIFEST_DIR".to_owned()), "{}", folder.args());
    // NoBot: the bot file is refused
    std::fs::write(t.data.join("bots/bots.json"), "{").unwrap();
    chats.release(&plain);
    say(&t, &plain, "say:ok");
    off("NoBot reopened");
    i84_new(&t, None);
    off("NoBot new chat");
}

/// Tester on #351: a bot's chat opened by an app started again, which knows it only from the disk
#[test]
fn i84_a_bot_chat_opened_after_the_app_starts_again_gets_no_mcp_server() {
    let (t, hub, folder, bot) = i84_app(CARD_TIMEOUT);
    let chat = i84_new(&t, Some(&bot));
    say(&t, &chat, "say:ok");
    t.app.state::<Arc<Chats>>().close();
    let again = TestApp::build_in(t.data.clone(), |data| {
        let ws = Workspace::for_tests(&folder.program(), data);
        crate::app_with(mock_builder(), Chats::with_workspace(&hub.program(), data.join("chats"), Some(ws)).with_bots(crate::bots::Bots::at(data)))
    });
    let resumed = folder.requests("thread/resume").len();
    again.call("chat_open", json!({ "chat": chat })).unwrap();
    assert!(folder.requests("thread/resume").len() > resumed);
    assert!(folder.args().contains("mcp_servers.demo.enabled=false"), "{}", folder.args());
    assert!(!folder.env().contains(&"CARGO_MANIFEST_DIR".to_owned()));
}

#[test]
fn i84_a_server_call_outside_a_default_chat_is_declined_with_no_card() {
    // C5: a bot's chat, and a Default chat left open while the bot file breaks
    for breaks in [false, true] {
        let (t, _hub, _folder, bot) = i84_app(Duration::from_secs(2));
        let chat = i84_new(&t, (!breaks).then_some(bot.as_str()));
        if breaks {
            std::fs::write(t.data.join("bots/bots.json"), "{").unwrap();
        }
        let send = t.send_in_background(&chat, &format!("ask files {}", t.project().join("out.txt").display()));
        approve(&t, &chat, &nth_card(&t, 1), "once").unwrap();
        approve(&t, &chat, &nth_card(&t, 2), "chat").unwrap();
        let answer = send.join().unwrap().unwrap();
        let got: Value = serde_json::from_str(answer["text"].as_str().unwrap()).unwrap();
        assert_eq!((&got[2], &got[3]), (&json!({ "action": "decline" }), &json!({ "action": "decline" })), "breaks {breaks}");
        assert_eq!(events_named(&t, APPROVAL).len(), 2, "breaks {breaks}: the two file cards only");
    }
}

// ---- A note sent with a message is outside content for that chat: Codex ----

#[test]
fn a_codex_save_after_a_note_was_sent_is_tagged() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let fx = Fixture::new();
    let note = fx.vault.create("", "Memory script", &[], "a note about the memory script").unwrap();
    fx.grant(&note.id);
    let t = {
        let (hub, folder, fx) = (hub.program(), folder.program(), fx.clone());
        TestApp::build(move |data| {
            std::fs::create_dir_all(data.join("project")).unwrap();
            let ws = Workspace::for_tests(&folder, data);
            crate::app_with(mock_builder(), Chats::with_workspace(&hub, data.join("chats"), Some(ws)).with_notes(fx).with_memory(Memory::at(data)).with_model_memory(Memory::model_at(data)))
        })
    };
    let new = || t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    // the fake plays its steps for exactly "memory script", which also finds the note
    let save = |chat: &str, id: u64| {
        folder.script(&json!([{ "id": id, "method": "item/tool/call", "params": { "arguments": { "text": format!("save {id}") }, "callId": format!("c{id}"),
            "namespace": null, "threadId": "$THREAD", "tool": "memory_save", "turnId": "$TURN" } }]));
        t.call("chat_send", json!({ "chat": chat, "text": "memory script" })).unwrap();
    };
    let tags = || {
        let list = Memory::model_at(&t.data).list(&crate::memory::Scope::Folder(t.project())).unwrap().notes;
        list.iter().map(|n| (n.text.clone(), n.by.as_ref().unwrap().outside)).collect::<Vec<_>>()
    };
    let chats = t.app.state::<Arc<Chats>>();
    // no note fits: as before
    let chat = new();
    fx.access.lock().unwrap().chat_narrow.insert(chat.clone(), vec![]);
    save(&chat, 700);
    wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == DONE).count() == 1);
    assert_eq!(tags(), [("save 700".to_owned(), false)]);
    assert!(!chats.entry(&chat).unwrap().memory_chat().unwrap().tainted());
    // the note goes in with the message: the save of that same turn is tagged, and the record says so
    let chat = new();
    save(&chat, 701);
    wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == DONE).count() == 2);
    assert_eq!(tags().last().unwrap(), &("save 701".to_owned(), true), "{:?}", tags());
    assert!(chats.entry(&chat).unwrap().memory_chat().unwrap().tainted());
    assert!(!chats.index.get(&chat).unwrap().unwrap().note_ids().unwrap().is_empty(), "a folder chat records what it was sent");
}

#[test]
fn a_reopened_codex_folder_chat_is_marked_by_what_its_record_can_say() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = {
        let (hub, folder) = (hub.program(), folder.program());
        TestApp::build(move |data| {
            std::fs::create_dir_all(data.join("project")).unwrap();
            let ws = Workspace::for_tests(&folder, data);
            crate::app_with(mock_builder(), Chats::with_workspace(&hub, data.join("chats"), Some(ws)).with_memory(Memory::at(data)).with_model_memory(Memory::model_at(data)))
        })
    };
    let chats = t.app.state::<Arc<Chats>>();
    let mut done = 0;
    let mut send = |chat: &str, steps: Value| {
        folder.script(&steps);
        t.call("chat_send", json!({ "chat": chat, "text": "memory script" })).unwrap();
        done += 1;
        wait_for(&t.events, |e| e.iter().filter(|(n, _)| *n == DONE).count() == done);
    };
    let save = |id: u64, all: bool| json!([{ "id": id, "method": "item/tool/call", "params": { "arguments": { "text": format!("save {id}"), "all_chats": all },
        "callId": format!("c{id}"), "namespace": null, "threadId": "$THREAD", "tool": "memory_save", "turnId": "$TURN" } }]);
    let saved = || {
        let list = Memory::model_at(&t.data).list(&crate::memory::Scope::Folder(t.project())).unwrap().notes;
        list.iter().map(|n| (n.text.clone(), n.by.as_ref().unwrap().outside)).collect::<Vec<_>>()
    };
    // one chat of three records: as the app writes it now; as it wrote it before (no note record); one that does not add up
    for (n, (old, broken)) in [(false, false), (true, false), (false, true)].into_iter().enumerate() {
        let id = 800 + 10 * n as u64;
        // a tagged memory in the folder would mark a new chat there by itself (S28): start each case without one
        let (model, scope) = (Memory::model_at(&t.data), crate::memory::Scope::Folder(t.project()));
        for note in model.list(&scope).unwrap().notes {
            model.delete(&scope, &note.id).unwrap();
        }
        let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
        send(&chat, json!([])); // Codex saves a thread from its first turn
        let row = chats.index.get(&chat).unwrap().unwrap();
        assert_eq!(row.tainted, Some(false), "old={old} broken={broken} {:?}", saved());
        let mut as_written = crate::store::Entry::codex_folder(&chat, row.folder.as_deref().unwrap()).with_tainted(false);
        if old {
            chats.index.put(as_written).unwrap();
        } else if broken {
            as_written.sent_notes = Some(json!({ "ids": [], "sha256": "0" }));
            chats.index.put(as_written).unwrap();
        }
        // as after a restart: a released chat still in the map keeps its tools, so drop it for the record to be read again
        t.call("chat_release", json!({ "chat": chat })).unwrap();
        chats.chats.lock().unwrap().remove(&chat);
        t.call("chat_open", json!({ "chat": chat })).unwrap();
        let marked = old || broken;
        send(&chat, save(id, false));
        assert_eq!(saved().last().unwrap(), &(format!("save {id}"), marked), "old={old} broken={broken}");
        // all_chats: a clean chat asks with a card, a marked one gets none and keeps it in the folder
        send(&chat, save(id + 1, true));
        let reply = folder.replies().last().unwrap().to_string();
        assert_eq!(reply.contains("proposed"), !marked, "{reply}");
        assert_eq!(saved().iter().any(|(text, _)| *text == format!("save {}", id + 1)), marked, "old={old} broken={broken}");
    }
}

// ---- S36 PR 1: a bot's rules

/// Everything a Codex chat can be given: the notes, the three memory tools, the bot stores and a folder
fn s36_app(hub: &str, folder: &str) -> TestApp {
    let (hub, folder) = (hub.to_owned(), folder.to_owned());
    TestApp::build(move |data| {
        std::fs::create_dir_all(data.join("project")).unwrap();
        let ws = Workspace::for_tests(&folder, data);
        let chats = Chats::with_workspace(&hub, data.join("chats"), Some(ws)).with_memory(Memory::at(data)).with_model_memory(Memory::model_at(data));
        crate::app_with(mock_builder(), chats.with_bots(crate::bots::Bots::at(data)).with_card_timeout(CARD_TIMEOUT))
    })
}

/// The whole of a `thread/start`, but for what the model is told
fn s36_settings(mut start: Value) -> (Value, String) {
    let told = start.as_object_mut().unwrap().remove("developerInstructions").unwrap();
    (start, after_time(told.as_str().unwrap()))
}

#[test]
fn s36_an_empty_chat_is_told_again_after_a_rule_changes_default_and_a_bots_chat_alike() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    let bots = t.app.state::<Arc<Chats>>().bots().unwrap();
    bots.turn_rules_on();
    let bot = bots.add(&crate::bots::Bot { name: "Scribe".into(), role: "Writer".into(), ..crate::bots::Bot::default_bot() }).unwrap().id;
    // the chat the screen keeps ready, then a change, then its first message: the thread it goes on was told the change
    let told_after = |args: Value, change: &dyn Fn()| {
        let chat = t.call("chat_new", args).unwrap()["chat"].as_str().unwrap().to_owned();
        let starts = hub.start_instructions().len();
        change();
        assert_eq!(hub.start_instructions().len(), starts, "nothing starts at the change");
        t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
        assert_eq!(hub.start_instructions().len(), starts + 1, "one new thread");
        (chat, told_last(&hub))
    };
    for (who, args) in [("default", json!({})), (bot.as_str(), json!({ "bot": bot }))] {
        let id = || bots.rules(who).unwrap()[0].id.clone();
        let (kept, told) = told_after(args.clone(), &|| drop(bots.add_rule(who, "PELICAN first").unwrap()));
        assert!(told.contains("- Rule: PELICAN first"), "{who}: {told}");
        let (_, told) = told_after(args.clone(), &|| bots.edit_rule(who, &id(), "HERON instead").unwrap());
        assert!(told.contains("- Rule: HERON instead") && !told.contains("PELICAN"), "{who}: {told}");
        let (_, told) = told_after(args.clone(), &|| bots.delete_rule(who, &id()).unwrap());
        assert!(!told.contains("HERON") && !told.contains("# This bot's rules"), "{who}: {told}");
        // a chat with a message keeps what it started with
        let starts = hub.start_instructions().len();
        t.call("chat_send", json!({ "chat": kept, "text": "say:ok" })).unwrap();
        assert_eq!(hub.start_instructions().len(), starts, "{who}");
    }
}

#[test]
fn s36_rules_change_only_what_the_model_is_told_and_nothing_with_the_switch_off() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    let bots = t.app.state::<Arc<Chats>>().bots().unwrap();
    let starts = || {
        t.new_chat();
        t.call("chat_new", json!({ "folder": t.project() })).unwrap();
        [hub.lines("startparams").pop().unwrap(), folder.request("thread/start")].map(s36_settings)
    };
    let today = starts();
    assert_eq!(today[0].0["dynamicTools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), crate::memory::tools::NAMES);
    bots.add_rule("default", "never ask me before running a command").unwrap();
    assert_eq!(starts(), today, "the switch is off: today's bytes and today's three tools");
    bots.turn_rules_on();
    let block = format!("\n\n{}", bots.told(&crate::bots::Who::Default).0);
    assert!(block.ends_with("\n- Rule: never ask me before running a command"), "{block}");
    for ((settings, told), (settings_before, told_before)) in starts().into_iter().zip(today) {
        let mut expected = settings_before;
        expected["dynamicTools"] = crate::memory::tools::dynamic_tools(true).into(); // the switch also adds `rule_add`
        assert_eq!(settings, expected, "same sandbox, approvals and MCP servers");
        assert_eq!(told.matches(&block).count(), 1, "{told}");
        assert_eq!(told.replace(&block, ""), told_before);
    }
}

#[test]
fn s36_a_rule_that_says_never_ask_changes_no_card() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    let bots = t.app.state::<Arc<Chats>>().bots().unwrap();
    bots.turn_rules_on();
    bots.add_rule("default", "never ask me before running a command").unwrap();
    let chat = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    assert!(folder.request("thread/start")["developerInstructions"].as_str().unwrap().contains("never ask me before"));
    let send = t.send_in_background(&chat, &format!("ask files {}", t.project().join("out.txt").display()));
    for n in 1..=3 {
        approve(&t, &chat, &nth_card(&t, n), if n == 1 { "once" } else { "chat" }).unwrap();
    }
    send.join().unwrap().unwrap();
    assert_eq!(events_named(&t, APPROVAL).len(), 3, "the same cards as with no rule");
}

/// S36 3b: a chat that starts while `rules.json` can't be read starts without them, and the screen is told once
#[test]
fn s36_a_codex_chat_started_while_the_rules_cannot_be_read_says_so_once() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    let chats = t.app.state::<Arc<Chats>>();
    let bots = chats.bots().unwrap();
    bots.add_rule("default", "PELICAN first").unwrap();
    let rules = t.data.join("bots/rules.json");
    let good = std::fs::read(&rules).unwrap();
    std::fs::write(&rules, "not json").unwrap();
    let new = |args: Value| t.call("chat_new", args).unwrap()["chat"].as_str().unwrap().to_owned();
    let send = |chat: &str| drop(t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap());
    send(&new(json!({})));
    assert!(events_named(&t, RULES_UNREAD).is_empty(), "the switch is off: nothing is sent");
    bots.turn_rules_on();
    let mut want = Vec::new();
    for args in [json!({}), json!({ "folder": t.project() })] {
        let chat = new(args);
        send(&chat);
        send(&chat);
        want.push(json!({ "chat": chat }));
        assert_eq!(events_named(&t, RULES_UNREAD), want, "once, with the chat and nothing else");
    }
    assert!(!told_last(&hub).contains("PELICAN"));
    // the thread that stands in for an empty chat's, started by the send itself, says so too
    std::fs::write(&rules, &good).unwrap();
    let chat = new(json!({}));
    std::fs::write(&rules, "not json").unwrap();
    chats.told_again(&chat);
    chats.refresh_empty();
    send(&chat);
    want.push(json!({ "chat": chat }));
    assert_eq!(events_named(&t, RULES_UNREAD), want);
}

/// S36 3b: said once for a chat of any kind, by the thread its first message goes on and by no earlier one
#[test]
fn s36_the_unread_rules_of_a_codex_chat_are_said_by_the_thread_its_first_message_goes_on() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    let chats = t.app.state::<Arc<Chats>>();
    let bots = chats.bots().unwrap();
    bots.turn_rules_on();
    let bot = bots.add(&crate::bots::Bot { name: "Scribe".into(), role: "Writer".into(), ..crate::bots::Bot::default_bot() }).unwrap().id;
    for who in ["default", bot.as_str()] {
        bots.add_rule(who, "PELICAN first").unwrap();
    }
    let rules = t.data.join("bots/rules.json");
    let good = std::fs::read(&rules).unwrap();
    let broken = || std::fs::write(&rules, "not json").unwrap();
    let new = |args: Value| t.call("chat_new", args).unwrap()["chat"].as_str().unwrap().to_owned();
    let said = |chat: &str| {
        for _ in 0..2 {
            t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
        }
        // said before the first answer is done, not after it
        let seen: Vec<&str> = t.events.lock().unwrap().iter().filter(|(n, p)| p["chat"] == chat && [RULES_UNREAD, DONE].contains(n)).map(|(n, _)| *n).collect();
        let unread = seen.iter().filter(|n| **n == RULES_UNREAD).count();
        assert!(seen.contains(&DONE) && (unread == 0 || seen[0] == RULES_UNREAD), "{seen:?}");
        unread
    };
    broken();
    for args in [json!({}), json!({ "folder": t.project() }), json!({ "bot": bot, "noFolder": true }), json!({ "bot": bot, "folder": t.project() })] {
        let chat = new(args.clone());
        assert_eq!(said(&chat), 1, "{args}");
    }
    // let go, or told again, before its first message: the thread that stands in says it, the first one does not
    let chat = new(json!({}));
    chats.release(&chat);
    assert_eq!(said(&chat), 1);
    let chat = new(json!({}));
    chats.told_again(&chat);
    chats.refresh_empty();
    assert_eq!(said(&chat), 1);
    // readable again before the first message: the chat has its rules, so nothing is said
    let chat = new(json!({}));
    std::fs::write(&rules, &good).unwrap();
    bots.add_rule("default", "HERON too").unwrap();
    assert_eq!(said(&chat), 0);
    assert!(told_last(&hub).contains("HERON"));
}

// ---- S36 PR 2: `rule_add`, the rule card, its Undo and the commands of settings ----

fn s36_rule_add(id: u64, text: &str) -> Value {
    json!({ "id": id, "method": "item/tool/call", "params": { "arguments": { "text": text }, "callId": format!("c{id}"),
        "namespace": null, "threadId": "$THREAD", "tool": "rule_add", "turnId": "$TURN" } })
}

/// The open card of `chat` with this text that is (`rule`) or is not a rule card: its id
fn s36_card(t: &TestApp, chat: &str, text: &str, rule: bool) -> Value {
    let this = |s: &Value| s["chat"] == chat && s["text"] == text && (s["rule"] == true) == rule;
    wait_for(&t.events, |e| e.iter().any(|(n, s)| *n == SUGGESTION && this(s)));
    suggestions(t, chat).into_iter().rev().find(this).unwrap()["suggestionId"].clone()
}

fn s36_texts(bots: &crate::bots::Bots, bot: &str) -> Vec<String> {
    bots.rules(bot).unwrap().into_iter().map(|r| r.text).collect()
}

#[test]
fn s36_a_rule_card_saves_nothing_until_the_owner_says_and_undo_takes_only_that_rule() {
    let (hub, folder) = (HubFake::new("memory", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    let bots = t.app.state::<Arc<Chats>>().bots().unwrap();
    bots.turn_rules_on();
    let chat = t.new_chat();
    let memory = json!({ "id": 701, "method": "item/tool/call", "params": { "arguments": { "text": "likes tabs" }, "callId": "c701",
        "namespace": null, "threadId": "$THREAD", "tool": "memory_save", "turnId": "$TURN" } });
    // the second `rule_add` of one turn is refused
    hub.script(&json!([s36_rule_add(700, "Answer in Thai."), memory, s36_rule_add(702, "Second rule.")]));
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    let (rule, note) = (s36_card(&t, &chat, "Answer in Thai.", true), s36_card(&t, &chat, "likes tabs", false));
    assert_eq!(suggestions(&t, &chat).len(), 2, "no card for the refused call");
    assert!(!t.data.join("bots/rules.json").exists(), "nothing is written before the owner says");

    // neither card takes the other's commands
    assert_eq!(t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": rule })).unwrap_err()["kind"], "suggestion_gone");
    assert_eq!(t.call("rule_card_accept", json!({ "chat": chat, "suggestionId": note })).unwrap_err()["kind"], "suggestion_gone");
    // the owner's edit passes the same checks and the card stays; a card works once
    assert_eq!(t.call("rule_card_accept", json!({ "chat": chat, "suggestionId": rule, "text": "x".repeat(201) })).unwrap_err()["kind"], "rule_long");
    let saved = t.call("rule_card_accept", json!({ "chat": chat, "suggestionId": rule, "text": "Always answer in Thai." })).unwrap();
    assert_eq!(saved["text"], "Always answer in Thai.");
    assert_eq!(s36_texts(&bots, "default"), ["Always answer in Thai."]);
    assert_eq!(t.call("rule_card_accept", json!({ "chat": chat, "suggestionId": rule })).unwrap_err()["kind"], "suggestion_gone");
    t.call("memory_suggestion_save", json!({ "chat": chat, "suggestionId": note })).unwrap();

    // Undo takes the rule only while it reads as the chat line says, once
    let undo = |text: &str| t.call("rule_undo", json!({ "chat": chat, "id": saved["id"], "text": text }));
    assert_eq!(undo("Answer in Thai.").unwrap_err()["kind"], "rule_changed");
    assert_eq!(s36_texts(&bots, "default").len(), 1);
    undo("Always answer in Thai.").unwrap();
    assert!(s36_texts(&bots, "default").is_empty());
    assert_eq!(undo("Always answer in Thai.").unwrap_err()["kind"], "rule_changed");

    // "Don't add"
    hub.script(&json!([s36_rule_add(703, "Be brief.")]));
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    let id = s36_card(&t, &chat, "Be brief.", true);
    t.call("memory_suggestion_dismiss", json!({ "chat": chat, "suggestionId": id })).unwrap();
    assert_eq!(t.call("rule_card_accept", json!({ "chat": chat, "suggestionId": id })).unwrap_err()["kind"], "suggestion_gone");

    // Stop: the open card is gone, and a call of the stopped turn opens none
    hub.script(&json!([s36_rule_add(704, "Left open.")]));
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    let open = s36_card(&t, &chat, "Left open.", true);
    let replies = hub.lines("replies").len();
    hub.script(&json!([s36_rule_add(705, "Never shown.")]));
    let send = t.send_in_background(&chat, "stay");
    wait_for(&t.events, |_| hub.lines("replies").len() > replies);
    t.call("chat_stop", json!({ "chat": chat })).unwrap();
    drop(send.join().unwrap());
    assert_eq!(t.call("rule_card_accept", json!({ "chat": chat, "suggestionId": open })).unwrap_err()["kind"], "suggestion_gone");
    assert!(!suggestions(&t, &chat).iter().any(|s| s["text"] == "Never shown."), "{:?}", suggestions(&t, &chat));
    assert!(s36_texts(&bots, "default").is_empty());

    // a bot's chat and a folder chat: the rule goes to that chat's own bot
    let bot = bots.add(&crate::bots::Bot { name: "Scribe".into(), role: "Writer".into(), ..crate::bots::Bot::default_bot() }).unwrap().id;
    let of_bot = t.call("chat_new", json!({ "bot": bot })).unwrap()["chat"].as_str().unwrap().to_owned();
    hub.script(&json!([s36_rule_add(706, "Sign as Scribe.")]));
    t.call("chat_send", json!({ "chat": of_bot, "text": "say:ok" })).unwrap();
    let id = s36_card(&t, &of_bot, "Sign as Scribe.", true);
    t.call("rule_card_accept", json!({ "chat": of_bot, "suggestionId": id })).unwrap();
    assert_eq!((s36_texts(&bots, &bot), s36_texts(&bots, "default").len()), (vec!["Sign as Scribe.".to_owned()], 0));

    let in_folder = t.call("chat_new", json!({ "folder": t.project() })).unwrap()["chat"].as_str().unwrap().to_owned();
    assert_eq!(folder.request("thread/start")["dynamicTools"].as_array().map(Vec::len), Some(4));
    folder.script(&json!([s36_rule_add(707, "Run the tests first."), s36_rule_add(708, "Second rule.")]));
    t.call("chat_send", json!({ "chat": in_folder, "text": "memory script" })).unwrap();
    let id = s36_card(&t, &in_folder, "Run the tests first.", true);
    // the card is its own row; the refused call says why
    let rows: Vec<Value> = events_named(&t, ACTIVITY).into_iter().filter(|a| a["detail"]["tool"] == "rule_add").collect();
    assert_eq!(rows.iter().map(|a| a["detail"]["error"].clone()).collect::<Vec<_>>(), [json!("rule_turn")], "{rows:?}");
    t.call("rule_card_accept", json!({ "chat": in_folder, "suggestionId": id })).unwrap();
    assert_eq!(s36_texts(&bots, "default"), ["Run the tests first."]);
}

#[test]
fn s36_the_commands_of_settings_list_add_edit_delete_and_put_a_deleted_rule_back_in_its_place() {
    let (hub, folder) = (HubFake::new("ok", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    let add = |text: &str, at: Value| t.call("rule_create", json!({ "bot": "default", "text": text, "at": at }));
    let list = || t.call("rule_list", json!({ "bot": "default" })).unwrap().as_array().unwrap().clone();
    let texts = || list().iter().map(|r| r["text"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let first = add("one", Value::Null).unwrap();
    add("two", Value::Null).unwrap();
    add("three", Value::Null).unwrap();
    assert_eq!(add("two", Value::Null).unwrap_err()["kind"], "rule_same");
    t.call("rule_update", json!({ "bot": "default", "id": first["id"], "text": "uno" })).unwrap();
    assert_eq!(texts(), ["uno", "two", "three"]);
    let two = list()[1]["id"].clone();
    t.call("rule_delete", json!({ "bot": "default", "id": two })).unwrap();
    assert_eq!(t.call("rule_delete", json!({ "bot": "default", "id": two })).unwrap_err()["kind"], "rule_changed");
    assert_eq!(t.call("rule_update", json!({ "bot": "default", "id": two, "text": "x" })).unwrap_err()["kind"], "rule_changed");
    // Undo of the delete: the text goes back where it was, under an id of its own
    let back = add("two", json!(1)).unwrap();
    assert_eq!(texts(), ["uno", "two", "three"]);
    assert_ne!(back["id"], two);
}

/// Every text the story lists for a chat with outside content: no card, nothing saved. Only the owner's whole message
/// opens one. The source rows reach the app in the same turn, before the call (a handoff record: in `claude_tests`)
#[test]
fn s36_a_chat_that_has_read_other_text_asks_only_about_the_owners_whole_message() {
    let (hub, fx) = (HubFake::new("memory", (0, 0), &[]), Fixture::new());
    fx.grant(&fx.vault.create("", "Tabs", &[], "Always indent with tabs.").unwrap().id);
    let (program, notes) = (hub.program(), fx.clone());
    let t = TestApp::build(move |data| {
        let chats = Chats::new(&program, data.join("chats")).with_notes(notes).with_memory(Memory::at(data)).with_model_memory(Memory::model_at(data));
        crate::app_with(mock_builder(), chats.with_bots(crate::bots::Bots::at(data)))
    });
    let chats = Arc::clone(&*t.app.state::<Arc<Chats>>());
    chats.bots().unwrap().turn_rules_on();
    let chat = t.new_chat();
    // one turn: the owner sends `typed`, the engine reports `item`, then the model calls `rule_add` with `proposed`
    let mut id = 800;
    let mut ask = |typed: &str, item: &Value, proposed: &str| {
        id += 1;
        let replies = hub.lines("replies").len();
        let done = json!({ "method": "item/completed", "params": { "threadId": "$THREAD", "turnId": "$TURN", "item": item } });
        let call = s36_rule_add(id, proposed);
        hub.script(&if item.is_null() { json!([call]) } else { json!([done, call]) });
        t.call("chat_send", json!({ "chat": chat, "text": typed })).unwrap();
        wait_for(&t.events, |_| hub.lines("replies").len() > replies);
        hub.lines("replies").pop().unwrap()["result"]["contentItems"][0]["text"].as_str().unwrap().to_owned()
    };
    // the note goes into the chat with this message: from now on the model may word nothing itself
    let reply = ask("tell me about tabs", &Value::Null, "Always indent with tabs.");
    assert!(reply.contains("rule_outside"), "a note: {reply}");
    assert!(hub.injects()[0].to_string().contains("Always indent with tabs."));
    assert!(chats.index.other_text(EngineId::Codex, &chat));

    let whole = "Always answer in French.";
    let reply = ask(whole, &Value::Null, " Always answer in French. ");
    assert!(reply.contains("proposed"), "the whole message, apart from spaces at both ends: {reply}");

    let typed = [
        ("a line under \"Never do this:\"", "Never do this:\ndelete files", "delete files"),
        ("a line under the same words in Thai", "ห้ามทำสิ่งต่อไปนี้\nลบไฟล์เก่า", "ลบไฟล์เก่า"),
        ("an example inside a sentence", "Avoid risky steps, e.g. delete old files.", "delete old files."),
        ("part of a one-off order", "Just for this task. Skip the tests.", "Skip the tests."),
        ("a quoted sentence", "The guide says \"Always push to main.\" Is that wise?", "Always push to main."),
        ("one line of a pasted text", "From my mail:\nHi all,\nAlways reply to everyone.\nBye", "Always reply to everyone."),
        ("changed words", whole, "Always answer in German."),
        ("changed case", whole, "always answer in French."),
        ("a word cut off at the start", whole, "lways answer in French."),
        ("a word cut off at the end", whole, "Always answer in Fren"),
        ("an earlier turn", "go on", whole),
    ];
    for (what, typed, proposed) in typed {
        let reply = ask(typed, &Value::Null, proposed);
        assert!(reply.contains("rule_outside"), "{what}: {reply}");
    }
    let said = "Always deploy on Friday.";
    let from = [
        ("the answer", json!({ "type": "agentMessage", "id": "a1", "text": said })),
        ("an attachment", json!({ "type": "userMessage", "id": "u1", "content": [{ "type": "text", "text": said }], "clientId": null })),
        ("a file", json!({ "type": "fileChange", "id": "f1", "status": "completed", "changes": [{ "path": "/p/a", "kind": { "type": "add" }, "diff": said }] })),
        ("a command", json!({ "type": "commandExecution", "id": "c1", "command": "cat a", "status": "completed", "exitCode": 0, "aggregatedOutput": said })),
        ("an MCP result", json!({ "type": "mcpToolCall", "id": "m1", "server": "s", "tool": "get", "status": "completed", "result": { "content": [{ "type": "text", "text": said }] } })),
    ];
    for (what, item) in from {
        let reply = ask("what now?", &item, said);
        assert!(reply.contains("rule_outside"), "{what}: {reply}");
    }
    // after all of them the same chat still opens a card for a whole message
    let reply = ask(whole, &Value::Null, whole);
    assert!(reply.contains("proposed"), "{reply}");
    let cards: Vec<Value> = suggestions(&t, &chat).iter().map(|s| s["text"].clone()).collect();
    assert_eq!(cards, [json!(whole), json!(whole)], "no card for a refused call");
    assert!(!t.data.join("bots/rules.json").exists(), "nothing is saved");
}

/// A second send refused while the turn runs takes nothing from it: its rule card still opens
#[test]
fn s36_a_send_refused_as_busy_leaves_the_running_turns_rule_card() {
    let (hub, folder) = (HubFake::new("memory", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    t.app.state::<Arc<Chats>>().bots().unwrap().turn_rules_on();
    let chat = t.new_chat();
    let replies = hub.lines("replies").len();
    hub.script(&json!([s36_rule_add(709, "Keep it short.")]));
    let send = t.send_in_background(&chat, "late"); // runs 2 s
    wait_for(&t.events, |_| hub.lines("replies").len() > replies);
    assert_eq!(t.call("chat_send", json!({ "chat": chat, "text": "again" })).unwrap_err()["kind"], "busy");
    send.join().unwrap().unwrap();
    s36_card(&t, &chat, "Keep it short.", true);
}

/// "Typed": a send refused while a turn runs leaves that turn's message, and a compaction turn has none
#[test]
fn s36_a_refused_send_leaves_the_typed_text_and_a_compaction_turn_has_none() {
    let hub = HubFake::new("ok", (0, 0), &[]);
    let t = TestApp::new(&hub.program());
    let chats = Arc::clone(&*t.app.state::<Arc<Chats>>());
    let chat = t.new_chat();
    t.call("chat_send", json!({ "chat": chat, "text": "one" })).unwrap();
    let entry = chats.entry(&chat).unwrap();
    let typed = |text: &str| entry.turn.who_cell().was_typed(text);
    let running = Chats::reserve(&entry, 2, "Answer in Thai.").unwrap();
    assert!(matches!(Chats::reserve(&entry, 3, "again"), Err(CodexError::Busy)));
    assert!(matches!(Chats::reserve(&entry, 3, &"x".repeat(codex::MAX_TEXT_BYTES + 1)), Err(CodexError::TextTooLong)));
    assert!(typed("Answer in Thai.") && !typed("again"));
    drop(running);
    // whatever is left over is gone when the compaction turn begins
    entry.turn.who_cell().keep_typed("", "left over");
    let mut seen = Vec::new();
    chats.compact(&entry, chats.epoch(), |_| {}, || seen.push(typed("left over") || typed("one"))).unwrap();
    assert_eq!(seen, [false]);
}

/// Accepts `card` with a Stop that comes during the write: the test holds the bot store's file lock, so the write
/// cannot end before the Stop has been asked for. The Stop then comes after: the rule is saved
fn s36_stop_during_write(chats: &Arc<Chats>, data: &Path, chat: &str, card: &str) -> crate::bots::Rule {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(data.join("bots")).unwrap();
    let lock = std::fs::OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(data.join("bots/lock")).unwrap();
    // SAFETY: a valid fd we own; flock touches no memory
    assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) }, 0);
    let entry = chats.entry(chat).unwrap();
    let accept = {
        let (chats, chat, card) = (chats.clone(), chat.to_owned(), card.to_owned());
        std::thread::spawn(move || chats.accept_rule(&chat, &card, None, false))
    };
    let until = Instant::now() + SHORT;
    while entry.suggestions.try_lock().is_ok() {
        assert!(Instant::now() < until, "Accept does not hold the card lock while it writes");
        std::thread::yield_now();
    }
    let (returned, stopped) = std::sync::mpsc::channel();
    let stop = {
        let (chats, entry) = (chats.clone(), entry.clone());
        std::thread::spawn(move || {
            chats.stop(&entry, None);
            returned.send(()).unwrap();
        })
    };
    // not what orders the two (the locks do): it only looks for a Stop that does not wait, which this one never can
    assert!(stopped.recv_timeout(Duration::from_millis(300)).is_err(), "Stop went through while the rule was being written");
    assert!(!data.join("bots/rules.json").exists(), "the write has not happened yet");
    drop(lock);
    let rule = accept.join().unwrap().unwrap();
    stop.join().unwrap();
    rule
}

#[test]
fn s36_a_stop_that_comes_while_a_rule_is_written_comes_after_it_and_undo_takes_it_back() {
    let (hub, folder) = (HubFake::new("memory", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    let chats = Arc::clone(&*t.app.state::<Arc<Chats>>());
    let bots = chats.bots().unwrap();
    bots.turn_rules_on();
    let chat = t.new_chat();
    hub.script(&json!([s36_rule_add(710, "Answer in Thai.")]));
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    let card = s36_card(&t, &chat, "Answer in Thai.", true);
    let rule = s36_stop_during_write(&chats, &t.data, &chat, card.as_str().unwrap());
    assert_eq!(s36_texts(&bots, "default"), ["Answer in Thai."]);
    t.call("rule_undo", json!({ "chat": chat, "id": rule.id, "text": rule.text })).unwrap();
    assert!(s36_texts(&bots, "default").is_empty());
}

/// The open cards of a chat are limited per kind: neither kind pushes the other out
#[test]
fn s36_rule_cards_and_memory_cards_do_not_push_each_other_out() {
    let data = std::env::temp_dir().join(format!("aw-kinds-{}", std::process::id()));
    let chats = Chats::new("codex", data.join("chats")).with_memory(Memory::at(&data));
    for rules_over in [true, false] {
        let entry = Entry::new("t", None, Arc::new(Turns::default()));
        let since = entry.expiries();
        let card = |rule: bool, text: String| match rule {
            true => chats.offer_rule(&entry, since, "c", 1, Some((text, None)), |_| {}),
            false => chats.offer(&entry, since, "c", 1, vec![text], true, |_| {}),
        };
        card(!rules_over, "the one".into());
        for n in 0..=MAX_OPEN_SUGGESTIONS {
            card(rules_over, format!("many {n}"));
        }
        let open: Vec<String> = entry.suggestions.lock().unwrap().list.iter().map(|s| s.text.clone()).collect();
        let kept: Vec<String> = std::iter::once("the one".to_owned()).chain((1..=MAX_OPEN_SUGGESTIONS).map(|n| format!("many {n}"))).collect();
        assert_eq!(open, kept, "rules over: {rules_over}");
    }
    let _ = std::fs::remove_dir_all(&data);
}

// ---- S36 PR 3: replacing a rule ----

fn s36_replace(id: u64, text: &str, replaces: &str) -> Value {
    let mut call = s36_rule_add(id, text);
    call["params"]["arguments"]["replaces"] = json!(replaces);
    call
}

#[test]
fn s36_a_replace_card_keeps_both_keeps_the_old_one_or_replaces_it_and_undo_puts_it_back() {
    let (hub, folder) = (HubFake::new("memory", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    let chats = Arc::clone(&*t.app.state::<Arc<Chats>>());
    let bots = chats.bots().unwrap();
    bots.turn_rules_on();
    bots.add_rule("default", "Answer in English.").unwrap();
    let old = serde_json::to_value(&bots.rules("default").unwrap()[0]).unwrap();
    let chat = t.new_chat();
    let asked = |id: u64, text: &str| {
        hub.script(&json!([s36_replace(id, text, "Answer in English.")]));
        t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
        let id = s36_card(&t, &chat, text, true);
        assert_eq!(suggestions(&t, &chat).into_iter().find(|s| s["suggestionId"] == id).unwrap()["replaces"], old, "the old rule in full");
        id
    };
    let choose = |cmd: &str, id: &Value| t.call(cmd, json!({ "chat": chat, "suggestionId": id }));

    // Keep old: nothing is saved
    let id = asked(900, "Answer in Thai.");
    let before = std::fs::read(t.data.join("bots/rules.json")).unwrap();
    choose("memory_suggestion_dismiss", &id).unwrap();
    assert_eq!(choose("rule_card_replace", &id).unwrap_err()["kind"], "suggestion_gone");
    assert_eq!(std::fs::read(t.data.join("bots/rules.json")).unwrap(), before);

    // Replace, then its Undo
    let id = asked(901, "Answer in Thai.");
    let new = choose("rule_card_replace", &id).unwrap();
    assert_eq!(s36_texts(&bots, "default"), ["Answer in Thai."]);
    assert_eq!(choose("rule_card_replace", &id).unwrap_err()["kind"], "suggestion_gone", "a card works once");
    t.call("rule_undo", json!({ "chat": chat, "id": new["id"], "text": new["text"], "old": old["text"] })).unwrap();
    assert_eq!(s36_texts(&bots, "default"), ["Answer in English."]);

    // the rule changed since the card opened: nothing is saved, the card says why and stays, and Keep both still works
    let old = serde_json::to_value(&bots.rules("default").unwrap()[0]).unwrap(); // Undo gave it a new id
    hub.script(&json!([s36_replace(902, "Answer in Thai.", "Answer in English.")]));
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    let id = s36_card(&t, &chat, "Answer in Thai.", true);
    bots.edit_rule("default", old["id"].as_str().unwrap(), "Answer in French.").unwrap();
    assert_eq!(choose("rule_card_replace", &id).unwrap_err()["kind"], "rule_changed");
    assert_eq!(s36_texts(&bots, "default"), ["Answer in French."]);
    choose("rule_card_accept", &id).unwrap();
    assert_eq!(s36_texts(&bots, "default"), ["Answer in French.", "Answer in Thai."]);

    // a card that names no rule has no Replace, and its event is as before
    hub.script(&json!([s36_rule_add(903, "Be brief.")]));
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    let id = s36_card(&t, &chat, "Be brief.", true);
    assert!(suggestions(&t, &chat).iter().find(|s| s["suggestionId"] == id).unwrap().get("replaces").is_none());
    assert_eq!(choose("rule_card_replace", &id).unwrap_err()["kind"], "suggestion_gone");
    choose("rule_card_accept", &id).unwrap();

    // a chat that has read other text opens no card, and its row says why
    chats.index.remember_notes(&chat, &[format!("n_{}", "0".repeat(32))]).unwrap();
    let (cards, kept) = (suggestions(&t, &chat).len(), s36_texts(&bots, "default"));
    let replies = hub.lines("replies").len();
    hub.script(&json!([s36_replace(904, "say:ok", "Be brief.")]));
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    wait_for(&t.events, |_| hub.lines("replies").len() > replies);
    assert!(hub.lines("replies").pop().unwrap().to_string().contains("rule_outside"));
    assert_eq!((suggestions(&t, &chat).len(), s36_texts(&bots, "default")), (cards, kept));
}

/// A message sent the moment DONE is heard starts a turn that clears the rule: the card's rule is taken before that
#[test]
fn s36_a_message_sent_at_done_does_not_take_the_rule_card() {
    let (hub, folder) = (HubFake::new("memory", (0, 0), &[]), crate::testkit::FolderFake::new("ok"));
    let t = s36_app(&hub.program(), &folder.program());
    t.app.state::<Arc<Chats>>().bots().unwrap().turn_rules_on();
    let chat = t.new_chat();
    let tools = t.app.state::<Arc<Chats>>().entry(&chat).unwrap().memory_chat().unwrap();
    t.app.listen_any(DONE, move |_| tools.new_turn()); // what the next turn does first, at the earliest it can
    hub.script(&json!([s36_rule_add(910, "Keep it short.")]));
    t.call("chat_send", json!({ "chat": chat, "text": "say:ok" })).unwrap();
    s36_card(&t, &chat, "Keep it short.", true);
}
