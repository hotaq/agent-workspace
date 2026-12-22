//! S33 PR 8b (DS3): `bot_delete`, with the fake engines only
use super::*;
use crate::bots::{Bot, Bots, Who};
use crate::memory::{Memory, Scope};
use crate::notes::Notes;
use crate::vault::access::{Access, Kind, Level, Mode, Rule};
use std::collections::BTreeMap;

/// Every file under `dir`, by its path from there (links are not followed)
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            match entry.file_type().unwrap() {
                t if t.is_dir() => walk(root, &path, out),
                t if t.is_file() => {
                    out.insert(path.strip_prefix(root).unwrap().to_string_lossy().into_owned(), std::fs::read(&path).unwrap());
                }
                _ => {}
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn start(program: &str, data: &Path, log: &Arc<SpawnLog>) -> Arc<Chats> {
    let bots = Arc::new(Bots::at(data));
    let chats = Arc::new(Chats::new(program, data.join("codex-chats")).with_bots(Bots::at(data)).with_memory(Memory::at(data).with_bots(bots)));
    chats.set_claude_test(ClaudeStatus::Ready, Duration::from_secs(60), log.spawner());
    chats
}

fn claude_chat(chats: &Arc<Chats>, bot: Option<&str>, text: &str) -> String {
    let chat = chats.new_claude_chat(chats.epoch(), Some("claude-haiku-5-5")).unwrap().chat;
    if let Some(bot) = bot {
        chats.bots().unwrap().bind(&chat, bot).unwrap();
    }
    send_claude_sync(chats, &chat, text).unwrap();
    chat
}

/// Bot `a` with a Claude chat, an archived Claude chat, a Codex chat, an archived Codex chat and a chat that changed
/// engine; bot `b` and Default with a Claude and a Codex chat each; notes rules, pins, a work folder and a vault note
struct World {
    data: PathBuf,
    _clean: DirCleanup,
    fake: HubFake,
    log: Arc<SpawnLog>,
    a: String,
    b: String,
    /// Every id that is `a`'s: its chats and their sessions
    mine: Vec<String>,
    /// And every id that is not
    others: Vec<String>,
}

impl World {
    fn new(tag: &str) -> (Self, Arc<Chats>) {
        let data = new_data_dir(tag);
        let clean = DirCleanup(data.clone());
        let fake = HubFake::new("ok", (5, 0), &[]);
        let log = Arc::new(SpawnLog::default());
        let chats = start(&fake.program(), &data, &log);
        let since = chats.epoch();
        for dir in ["project", "notes"] {
            std::fs::create_dir_all(data.join(dir)).unwrap();
            std::fs::write(data.join(dir).join("keep.md"), "the owner's own").unwrap();
        }
        let bots = Bots::at(&data);
        let make = |name: &str, folder: Option<String>| bots.add(&Bot { name: name.into(), role: "Writer".into(), color: 3, mcp: vec!["srv".into()], folder, ..Bot::default_bot() }).unwrap().id;
        let (a, b) = (make("Scribe", Some("/work/of/scribe".into())), make("Other", None));
        // the chat that changed engine goes through the real switch, after it is the bot's
        let switched = crate::testkit::hub_seed_id(0);
        chats.list(None, since).unwrap(); // the hub puts its chats in the index
        bots.bind(&switched, &a).unwrap();
        chats.open(&switched, since).unwrap();
        chats.index.put(crate::store::Entry::codex_text(&switched).tracked()).unwrap();
        chats.switch_to_claude(&switched, since, Some("claude-haiku-5-5")).unwrap();
        send_claude_sync(&chats, &switched, "said").unwrap();
        let session = chats.index.get(&switched).unwrap().unwrap().later[0].native.clone();
        let [codex, codex_old, codex_default, codex_b] = [1, 2, 3, 4].map(crate::testkit::hub_seed_id);
        for chat in [&codex, &codex_old] {
            bots.bind(chat, &a).unwrap();
        }
        bots.bind(&codex_b, &b).unwrap();
        chats.manage(&codex_old, since, ChatCommand::Archive).unwrap();
        let claude = claude_chat(&chats, Some(&a), "a says");
        let claude_old = claude_chat(&chats, Some(&a), "a said");
        chats.manage(&claude_old, since, ChatCommand::Archive).unwrap();
        let plain = claude_chat(&chats, None, "default says");
        let other = claude_chat(&chats, Some(&b), "b says");
        for bot in [&a, &b] {
            bots.pin(bot, true).unwrap();
        }
        for chat in [&claude, &plain, &codex, &codex_b] {
            bots.see(chat, 1).unwrap();
        }
        let memory = Memory::at(&data).with_bots(Arc::new(Bots::at(&data)));
        for scope in [Scope::All, Scope::Bot(a.clone()), Scope::Bot(b.clone())] {
            memory.add(&scope, "a note").unwrap();
        }
        let rule = |subject: &str| Rule { subject: subject.into(), kind: Kind::Folder, target: "shared".into(), mode: Mode::Read, level: Level::default() };
        Access { rules: vec![rule("agent:default"), rule(&format!("agent:{a}")), rule(&format!("agent:{b}"))], ..Access::default() }.save(&data).unwrap();
        let mine = vec![switched, session, codex, codex_old, claude, claude_old];
        let others = vec![codex_default, codex_b, plain, other];
        (Self { data, _clean: clean, fake, log, a, b, mine, others }, chats)
    }

    /// The app again, on the same files
    fn restart(&self, chats: Arc<Chats>) -> Arc<Chats> {
        chats.close();
        drop(chats);
        start(&self.fake.program(), &self.data, &self.log)
    }

    fn notes(&self) -> Notes {
        Notes::at(&self.data)
    }

    fn delete(&self, chats: &Arc<Chats>) -> Result<BotDeleted, ErrorPayload> {
        chats.bot_delete(&self.a, chats.epoch(), Some(&self.notes()))
    }

    /// Nothing of `a` is left, and everything that is not `a`'s is there
    fn assert_gone(&self, chats: &Arc<Chats>) {
        let bots = Bots::at(&self.data);
        let ids: Vec<String> = bots.list().unwrap().into_iter().map(|b| b.id).collect();
        assert!(!ids.contains(&self.a) && ids.contains(&self.b), "{ids:?}");
        let assign = bots.assignments().unwrap();
        assert!(!assign.values().any(|v| *v == self.a) && assign.values().any(|v| *v == self.b), "{assign:?}");
        assert_eq!(bots.layout().unwrap().pins, std::slice::from_ref(&self.b));
        let now = files(&self.data);
        for id in &self.mine {
            assert!(chats.index.get(id).unwrap().is_none(), "{id}: a row is left");
            assert!(chats.entry(id).is_none(), "{id}: still open");
            assert!(!now.keys().any(|p| p.contains(id.as_str())), "{id}: left {:?}", now.keys().filter(|p| p.contains(id.as_str())).collect::<Vec<_>>());
            assert!(bots.chat_mcp(id).is_empty());
        }
        let memory = Memory::at(&self.data).with_bots(Arc::new(Bots::at(&self.data)));
        assert!(memory.add(&Scope::Bot(self.a.clone()), "late").is_err(), "no save for a bot that is gone");
        assert_eq!(files(&self.data).keys().filter(|p| p.starts_with("memory/bots/") && p.ends_with(".json")).count(), 1, "only b's");
        let rules: Vec<String> = Access::load(&self.data).unwrap().rules.into_iter().map(|r| r.subject).collect();
        assert_eq!(rules, ["agent:default".to_owned(), format!("agent:{}", self.b)]);
        let store = self.fake.store().to_string();
        for seed in 0..5 {
            assert_eq!(store.contains(&crate::testkit::hub_seed_id(seed)), seed >= 3, "Codex thread {seed}: {store}");
        }
    }
}

#[test]
fn s33_ds3_a_delete_takes_all_of_the_bot_and_not_a_byte_of_anyone_elses() {
    let (w, chats) = World::new("bot-del");
    let before = files(&w.data);
    assert_eq!(w.delete(&chats).unwrap(), BotDeleted { deleted: true, chats_left: 0, why: vec![] });
    w.assert_gone(&chats);
    let after = files(&w.data);
    // the only files a delete may unlink: the bot's chats' own, and its memory file
    let memory_of_a = |p: &str| p.starts_with("memory/bots/") && !after.contains_key(p);
    for path in before.keys().filter(|p| !after.contains_key(*p)) {
        assert!(w.mine.iter().any(|id| path.contains(id.as_str())) || memory_of_a(path), "unlinked: {path}");
    }
    // and nothing of anyone else is rewritten
    for (path, bytes) in &before {
        let theirs = w.others.iter().any(|id| path.contains(id.as_str()));
        let kept = path.starts_with("project/") || path.starts_with("notes/") || (path.starts_with("memory/") && !memory_of_a(path));
        if theirs || kept {
            assert_eq!(after.get(path), Some(bytes), "changed: {path}");
        }
    }
    chats.close();
}

#[test]
fn s33_dl3_a_stop_after_any_step_leaves_a_deleting_bot_and_the_next_delete_finishes() {
    for step in 1..=6 {
        let (w, chats) = World::new("bot-fault");
        chats.fail_at.store(step, Ordering::SeqCst);
        assert!(w.delete(&chats).is_err(), "step {step}");
        let chats = w.restart(chats);
        let bots = Bots::at(&w.data);
        let bot = bots.list().unwrap().into_iter().find(|b| b.id == w.a).expect("the record is there until the end");
        assert!(bot.deleting, "step {step}");
        assert!(chats.bots().unwrap().check_new(&w.a).is_err(), "step {step}: no new chat");
        for (chat, id) in bots.assignments().unwrap() {
            if id == w.a {
                assert_eq!(bots.who(&chat), Who::NoBot, "step {step}");
                assert!(chats.refused_deleting(&chat).is_some(), "step {step}: nothing is sent");
            }
        }
        assert!(w.delete(&chats).unwrap().deleted, "step {step}");
        w.assert_gone(&chats);
        chats.close();
    }
}

#[test]
fn s33_dl4_a_chat_that_cannot_be_deleted_keeps_its_row_and_the_bot_keeps_deleting() {
    // Codex cannot be reached: the Codex chat stays, the Claude chat goes. Not listed (a CLI project's thread): the same.
    for (mode, seed, thread) in [("away", (1, 0), 0), ("ok", (1, 1), 1)] {
        let data = new_data_dir("bot-left");
        let _clean = DirCleanup(data.clone());
        let fake = HubFake::new(mode, seed, &[]);
        let log = Arc::new(SpawnLog::default());
        let chats = start(&if mode == "away" { "/nonexistent-codex".to_owned() } else { fake.program() }, &data, &log);
        let a = Bots::at(&data).add(&Bot { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
        let codex = crate::testkit::hub_seed_id(thread);
        chats.index.put(crate::store::Entry::codex_text(&codex).tracked()).unwrap();
        Bots::at(&data).bind(&codex, &a).unwrap();
        let claude = claude_chat(&chats, Some(&a), "said");
        let done = chats.bot_delete(&a, chats.epoch(), None).unwrap();
        assert_eq!((done.deleted, done.chats_left, done.why.len()), (false, 1, 1), "{mode}: {done:?}");
        assert!(chats.index.get(&codex).unwrap().is_some(), "{mode}: no row is lost");
        assert!(chats.index.get(&claude).unwrap().is_none(), "{mode}: the other chat is gone");
        assert!(!fake.methods().iter().any(|m| m == "thread/delete"), "{mode}");
        assert!(Bots::at(&data).list().unwrap().iter().any(|b| b.id == a && b.deleting), "{mode}");
        chats.close();
    }
}

#[test]
fn s33_dl5_a_chat_that_is_answering_is_stopped_before_it_is_deleted() {
    let (w, chats) = World::new("bot-busy");
    let chats = w.restart(chats);
    let hold = w.data.join("hold");
    std::fs::write(&hold, "").unwrap();
    *w.log.hold_file.lock().unwrap() = Some(hold.clone());
    let chat = w.mine[4].clone();
    chats.open(&chat, chats.epoch()).unwrap();
    let sending = std::thread::spawn({
        let (chats, chat) = (chats.clone(), chat.clone());
        move || send_claude_sync(&chats, &chat, "go on")
    });
    let entry = chats.entry(&chat).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while !(entry.turn.is_busy() && chats.claude_live_processes() > 0) {
        assert!(Instant::now() < until, "the turn never started");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(w.delete(&chats).unwrap().deleted);
    assert!(sending.join().unwrap().is_err(), "the turn was stopped");
    assert_eq!(chats.claude_live_processes(), 0);
    w.assert_gone(&chats);
    chats.close();
}

#[test]
fn s33_dl5_a_turn_that_will_not_end_keeps_its_chat() {
    let (w, chats) = World::new("bot-stuck");
    let chat = w.mine[4].clone();
    chats.open(&chat, chats.epoch()).unwrap();
    let stuck = chats.entry(&chat).unwrap().turn.begin(99, Duration::from_secs(5)).unwrap();
    let done = w.delete(&chats).unwrap();
    assert_eq!((done.deleted, done.chats_left, done.why), (false, 1, vec!["busy"]));
    assert!(chats.index.get(&chat).unwrap().is_some());
    drop(stuck);
    assert!(w.delete(&chats).unwrap().deleted);
    w.assert_gone(&chats);
    chats.close();
}

#[test]
fn s33_ds2_a_refused_access_file_stops_the_delete_and_is_not_written() {
    let (w, chats) = World::new("bot-access");
    let file = w.data.join("access.json");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let before = std::fs::read(&file).unwrap();
    assert_eq!(w.delete(&chats).unwrap_err().kind, "access_unsafe");
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert!(Bots::at(&w.data).list().unwrap().iter().any(|b| b.id == w.a && b.deleting));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(w.delete(&chats).unwrap().deleted);
    w.assert_gone(&chats);
    chats.close();
}

#[test]
fn s33_ds3_default_odd_ids_and_links_delete_nothing() {
    let (w, chats) = World::new("bot-odd");
    let before = files(&w.data);
    let ask = |id: &str| chats.bot_delete(id, chats.epoch(), Some(&w.notes())).unwrap_err().kind;
    assert_eq!(ask("default"), "bot_bad_value");
    for id in ["", "..", "../notes", "/etc", "fedcba9876543210"] {
        assert_eq!(ask(id), "bot_unknown", "{id:?}");
    }
    assert_eq!(files(&w.data), before, "nothing was written or removed");
    // a session file that is a link: the chat stays, what it points at is not touched
    let outside = new_data_dir("bot-odd-outside");
    let _clean = DirCleanup(outside.clone());
    let session = storage::test_session_path(&w.data, "default", &w.mine[4]);
    let target = outside.join("target");
    std::fs::write(&target, "keep").unwrap();
    std::fs::remove_file(&session).unwrap();
    std::os::unix::fs::symlink(&target, &session).unwrap();
    let done = w.delete(&chats).unwrap();
    assert_eq!((done.deleted, done.chats_left), (false, 1), "{done:?}");
    assert_eq!(std::fs::read(&target).unwrap(), b"keep");
    std::fs::remove_file(&session).unwrap();
    // the bot memory folder swapped for a link: nothing behind it is unlinked
    let memory = w.data.join("memory/bots");
    let moved = outside.join("bots");
    std::fs::rename(&memory, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &memory).unwrap();
    let kept = files(&moved);
    assert!(w.delete(&chats).is_err());
    assert_eq!(files(&moved), kept, "a linked folder is refused, not followed");
    assert!(Bots::at(&w.data).list().unwrap().iter().any(|b| b.id == w.a && b.deleting));
    chats.close();
}

#[test]
fn s33_i25_a_deleted_chat_takes_its_mcp_entry_with_it() {
    let (w, chats) = World::new("bot-mcp-entry");
    let chat = w.mine[4].clone();
    assert_eq!(chats.bots().unwrap().chat_mcp(&chat), ["srv"]);
    chats.manage(&chat, chats.epoch(), ChatCommand::Delete { archived: false }).unwrap();
    assert!(chats.bots().unwrap().chat_mcp(&chat).is_empty());
    assert_eq!(chats.bots().unwrap().chat_mcp(&w.mine[2]), ["srv"], "the others keep theirs");
    chats.close();
}
