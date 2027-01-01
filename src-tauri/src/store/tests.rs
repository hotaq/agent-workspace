use super::*;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

/// A temp "app data" folder, removed on drop
struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("aw-store-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        Self(std::fs::canonicalize(p).unwrap())
    }
    fn index(&self) -> ChatIndex {
        ChatIndex::at(&self.0)
    }
    fn file(&self) -> PathBuf {
        self.0.join("chat-index/chats.json")
    }
    fn legacy_dir(&self) -> PathBuf {
        self.0.join("folder-chats")
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn id(n: usize) -> String {
    format!("01a23c62-33c1-7d61-99f5-{n:012x}")
}

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

fn chats(i: &ChatIndex) -> Vec<String> {
    i.all().unwrap().into_iter().map(|e| e.chat).collect()
}

fn write_private(file: &Path, text: &str) {
    std::fs::write(file, text).unwrap();
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn the_index_keeps_every_engines_chats_privately_and_in_order() {
    let t = Tmp::new();
    let i = t.index();
    assert_eq!(i.all().unwrap(), vec![], "none yet, and nothing written to say so");
    assert!(!t.file().exists());
    let claude = Entry { chat: id(3), engine: EngineId::Claude, native: "sess_01-AbC.x".into(), folder: None, archived: false, title: None, later: vec![], sent_notes: None, tainted: None, picked: None };
    i.put(Entry::codex_text(&id(1))).unwrap();
    i.put(Entry::codex_folder(&id(2), Path::new("/work/a"))).unwrap();
    i.put(claude.clone()).unwrap();
    i.put(Entry::codex_text(&id(1))).unwrap(); // again: the newest, not twice
    assert_eq!(chats(&i), [id(2), id(3), id(1)]);
    assert_eq!(i.get(&id(3)).unwrap(), Some(claude), "a Claude chat is its engine and its own session id");
    assert_eq!(i.get(&id(9)).unwrap(), None);
    assert_eq!(i.get(&id(2)).unwrap().unwrap().folder, Some(PathBuf::from("/work/a")));
    assert_eq!((mode(&t.0.join("chat-index")), mode(&t.file())), (0o700, 0o600));
    i.remove(&id(3)).unwrap();
    i.remove(&id(9)).unwrap(); // not there: nothing to do
    assert_eq!(chats(&i), [id(2), id(1)]);
    assert_eq!(std::fs::read_dir(t.0.join("chat-index")).unwrap().count(), 1, "no temp file left");
    // the file says what is needed to find a chat again, and no title, text or time
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(t.file()).unwrap()).unwrap();
    assert_eq!(saved["chats"][0], json!({ "chat": id(2), "engine": "codex", "native": id(2), "folder": "/work/a" }));
    assert_eq!(saved["chats"][1], json!({ "chat": id(1), "engine": "codex", "native": id(1) }));
    // a new instance over the same folder (the next run of the app) finds the same chats
    assert_eq!(chats(&t.index()), [id(2), id(1)]);
    // the app data folder may not exist yet
    let fresh = ChatIndex::at(&t.0.join("new/data"));
    fresh.put(Entry::codex_text(&id(1))).unwrap();
    assert_eq!(fresh.all().unwrap().len(), 1);
}

#[test]
fn an_unsafe_or_odd_index_file_is_refused_whole_and_never_overwritten() {
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::codex_text(&id(1))).unwrap();
    let file = t.file();
    let good = format!(r#"{{"chat": "{0}", "engine": "codex", "native": "{0}"}}"#, id(1));
    let second = |extra: &str| format!(r#"{{"chat": "{0}", "engine": "codex", "native": "{0}"{extra}}}"#, id(2));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(i.all(), Err(CodexError::UnsafeFolder(_))), "readable by others");
    std::fs::remove_file(&file).unwrap();
    std::fs::write(t.0.join("elsewhere.json"), r#"{"version": 1, "chats": []}"#).unwrap();
    symlink(t.0.join("elsewhere.json"), &file).unwrap();
    assert!(matches!(i.all(), Err(CodexError::UnsafeFolder(_))), "a link");
    std::fs::remove_file(&file).unwrap();
    for doc in [
        "not json".to_owned(),
        String::new(),
        r#"{"version": 1, "chats": [{"chat": "01a23c"#.to_owned(), // cut short
        format!(r#"{{"chats": [{good}]}}"#),
        format!(r#"{{"version": 2, "chats": [{good}]}}"#),
        format!(r#"{{"version": 1, "chats": [{good}], "more": 1}}"#),
        r#"{"version": 1, "chats": {}}"#.to_owned(),
        format!(r#"{{"version": 1, "chats": [{good}, {good}]}}"#), // a chat twice
        format!(r#"{{"version": 1, "chats": [{good}, {}]}}"#, second(r#", "unknown": 1"#)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "not-an-id", "engine": "codex", "native": "not-an-id"}}]}}"#),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "codex", "native": "{1}"}}]}}"#, id(2), id(3)), // a Codex chat is its thread
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "gpt", "native": "{0}"}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude"}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude", "native": "a/b"}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude", "native": ""}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{good}, {}]}}"#, second(r#", "folder": "relative""#)),
        format!(r#"{{"version": 1, "chats": [{good}, {}]}}"#, second(r#", "archived": "yes""#)),
        format!(r#"{{"version": 1, "chats": [{good}, {}]}}"#, second(r#", "title": "Codex custom""#)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude", "native": "s-1", "title": ""}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude", "native": "s-1", "title": "  padded  "}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude", "native": "s-1", "title": "bad\u0007bell"}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude", "native": "s-1", "title": "bad\u202ebidi"}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude", "native": "s-1", "title": "{1}"}}]}}"#, id(2), "x".repeat(513)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude", "native": "s-1", "title": null}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude", "native": "s-1", "title": 123}}]}}"#, id(2)),
    ] {
        write_private(&file, &doc);
        assert!(i.all().is_err() && i.put(Entry::codex_text(&id(7))).is_err() && i.remove(&id(1)).is_err(), "{doc}");
        assert!(i.observe(&[Entry::codex_text(&id(8))]).is_err() && i.set_archived(&id(1), true).is_err(), "{doc}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), doc, "left as it was");
    }
    // an older index without "title" and one with a Claude custom title both read back cleanly
    write_private(&file, &format!(r#"{{"version": 1, "chats": [{good}, {{"chat": "{0}", "engine": "claude", "native": "s-1", "archived": true, "title": "Saved Claude"}}]}}"#, id(2)));
    assert_eq!(i.all().unwrap()[1], Entry { chat: id(2), engine: EngineId::Claude, native: "s-1".into(), folder: None, archived: true, title: Some("Saved Claude".into()), later: vec![], sent_notes: None, tainted: None, picked: None });
}

#[test]
fn a_chat_that_changed_engine_keeps_its_later_sessions_an_old_row_is_one_session_and_a_remove_takes_them_all() {
    let t = Tmp::new();
    let i = t.index();
    let seg = |engine, native: &str| Segment { engine, native: native.to_owned() };
    // a row an older app wrote has no `later`: one session, and the app writes it back the same
    i.put(Entry::claude_text("s-1")).unwrap_err(); // not an id the screen knows
    let one = Entry::claude_text(&id(1));
    i.put(one.clone()).unwrap();
    assert_eq!(i.get(&id(1)).unwrap().unwrap().segments().collect::<Vec<_>>(), [(EngineId::Claude, id(1).as_str())]);
    assert!(!std::fs::read_to_string(t.file()).unwrap().contains("later"), "nothing new on disk until a chat changes engine");
    // a chat with later sessions reads back whole, oldest first, and counts every one
    let moved = Entry { later: vec![seg(EngineId::Codex, &id(5)), seg(EngineId::Claude, &id(6))], ..one };
    i.put(moved.clone()).unwrap();
    i.put(Entry::codex_text(&id(2))).unwrap();
    assert_eq!(i.get(&id(1)).unwrap(), Some(moved.clone()));
    assert_eq!(moved.segments().map(|(_, n)| n.to_owned()).collect::<Vec<_>>(), [id(1), id(5), id(6)]);
    // a delete takes the chat with every session in one step, and leaves the others
    i.remove(&id(1)).unwrap();
    assert_eq!(chats(&i), [id(2)]);
    // what the app does not write is refused whole, and the file is left as it was
    let file = t.file();
    let good = format!(r#"{{"chat": "{}", "engine": "claude", "native": "s-1""#, id(1));
    for later in [
        r#""later": []"#.to_owned(),
        r#""later": {}"#.to_owned(),
        r#""later": [{"engine": "codex"}]"#.to_owned(),
        format!(r#""later": [{{"engine": "gpt", "native": "{}"}}]"#, id(6)),
        r#""later": [{"engine": "claude", "native": "a/b"}]"#.to_owned(),
        r#""later": [{"engine": "claude", "native": "s-2"}]"#.to_owned(), // fine for a first session, but a delete would refuse it
        format!(r#""later": [{{"engine": "claude", "native": "{}", "x": 1}}]"#, id(6)),
        r#""later": [{"engine": "codex", "native": "not-an-id"}]"#.to_owned(),
        r#""later": [{"engine": "claude", "native": "s-1"}]"#.to_owned(), // the first session twice
        format!(r#""later": [{{"engine": "claude", "native": "{0}"}}, {{"engine": "claude", "native": "{0}"}}]"#, id(6)),
        format!(r#""later": [{}]"#, (10..10 + MAX_SEGMENTS).map(|n| format!(r#"{{"engine": "claude", "native": "{}"}}"#, id(n))).collect::<Vec<_>>().join(", ")),
    ] {
        let doc = format!(r#"{{"version": 1, "chats": [{good}, {later}}}]}}"#);
        write_private(&file, &doc);
        assert!(i.all().is_err() && i.remove(&id(1)).is_err(), "{doc}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), doc, "left as it was");
    }
    // and the app never writes one: too many sessions, or a session that is not valid
    let many = (10..10 + MAX_SEGMENTS).map(|n| seg(EngineId::Claude, &id(n))).collect();
    assert!(i.put(Entry { later: many, ..Entry::claude_text(&id(3)) }).is_err());
    assert!(i.put(Entry { later: vec![seg(EngineId::Claude, "a/b")], ..Entry::claude_text(&id(3)) }).is_err());
    assert!(i.put(Entry { later: vec![seg(EngineId::Claude, "s-2")], ..Entry::claude_text(&id(3)) }).is_err());
}

#[test]
fn a_session_belongs_to_one_chat_and_what_an_engine_lists_of_it_is_not_a_chat_of_its_own() {
    let t = Tmp::new();
    let i = t.index();
    let seg = |engine, native: &str| Segment { engine, native: native.to_owned() };
    let moved = Entry { later: vec![seg(EngineId::Codex, &id(5))], ..Entry::claude_text(&id(1)) };
    assert_eq!(moved.active(), (EngineId::Codex, id(5).as_str()));
    assert_eq!(Entry::codex_text(&id(2)).active(), (EngineId::Codex, id(2).as_str()));
    i.put(moved.clone()).unwrap();
    // Codex lists its thread: the thread is the chat's session, not a new chat
    i.observe(&[Entry::codex_text(&id(5)), Entry::codex_text(&id(6))]).unwrap();
    assert_eq!(chats(&i), [id(1), id(6)]);
    // no other chat may have it, as its own chat or as a later session
    assert!(i.put(Entry::codex_text(&id(5))).is_err());
    assert!(i.put(Entry { later: vec![seg(EngineId::Codex, &id(5))], ..Entry::codex_text(&id(2)) }).is_err());
    assert_eq!(chats(&i), [id(1), id(6)], "nothing was written");
    // the same chat again (a change of its row) is fine
    i.put(Entry { archived: true, ..moved }).unwrap();
    // a later session that is the row's own first session is the same session twice
    assert!(i.put(Entry { later: vec![seg(EngineId::Claude, &id(4))], ..Entry::claude_text(&id(4)) }).is_err());
    assert_eq!(chats(&i), [id(6), id(1)], "nothing was written");
    // a file that has one session twice is refused whole
    let file = t.file();
    let doc = format!(
        r#"{{"version": 1, "chats": [{{"chat": "{0}", "engine": "claude", "native": "s-1", "later": [{{"engine": "codex", "native": "{2}"}}]}}, {{"chat": "{1}", "engine": "codex", "native": "{1}"}}]}}"#,
        id(1), id(2), id(2)
    );
    write_private(&file, &doc);
    assert!(i.all().is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), doc, "left as it was");
}

#[test]
fn a_folder_chat_keeps_one_engine_and_a_stale_answer_never_drops_a_chat_that_has_later_sessions() {
    let t = Tmp::new();
    let i = t.index();
    let seg = |engine, native: &str| Segment { engine, native: native.to_owned() };
    // a folder chat cannot have a later session
    assert!(i.put(Entry { later: vec![seg(EngineId::Codex, &id(5))], ..Entry::claude_folder(&id(1), Path::new("/work")) }).is_err());
    assert!(i.all().unwrap().is_empty());
    // the engine saying "not an active chat of the app" removes a chat without later sessions, not one with
    i.put(Entry { later: vec![seg(EngineId::Claude, &id(5))], ..Entry::codex_text(&id(2)) }).unwrap();
    i.put(Entry::codex_text(&id(3))).unwrap();
    i.drop_stale(&id(2));
    i.drop_stale(&id(3));
    assert_eq!(chats(&i), [id(2)]);
}

#[test]
fn the_index_folder_must_be_private() {
    let t = Tmp::new();
    let dir = t.0.join("chat-index");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let i = t.index();
    assert!(matches!(i.all(), Err(CodexError::UnsafeFolder(_))), "open to others");
    std::fs::remove_dir(&dir).unwrap();
    std::fs::create_dir_all(t.0.join("other")).unwrap();
    std::fs::set_permissions(t.0.join("other"), std::fs::Permissions::from_mode(0o700)).unwrap();
    symlink(t.0.join("other"), &dir).unwrap();
    assert!(matches!(i.all(), Err(CodexError::UnsafeFolder(_))), "a link");
    assert!(i.put(Entry::codex_text(&id(1))).is_err());
    assert_eq!(std::fs::read_dir(t.0.join("other")).unwrap().count(), 0, "nothing written through the link");
}

#[test]
fn many_writers_never_lose_each_others_changes() {
    let t = Tmp::new();
    let path = t.0.clone();
    // eight "app instances" (each its own `ChatIndex`, as two processes would have) add 25 chats each at once
    let workers: Vec<_> = (0..8usize)
        .map(|w| {
            let path = path.clone();
            std::thread::spawn(move || {
                let i = ChatIndex::at(&path);
                for n in 0..25 {
                    i.put(Entry::codex_text(&id(w * 100 + n))).unwrap();
                }
            })
        })
        .collect();
    for w in workers {
        w.join().unwrap();
    }
    let all = chats(&t.index());
    assert_eq!(all.len(), 200, "every change is there");
    assert_eq!(all.iter().collect::<HashSet<_>>().len(), 200);
    assert_eq!(std::fs::read_dir(t.0.join("chat-index")).unwrap().count(), 1, "no temp file left");
}

#[test]
fn a_half_written_temp_file_never_changes_the_index_and_is_swept() {
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::codex_text(&id(1))).unwrap();
    let before = std::fs::read(t.file()).unwrap();
    // an app that stopped between writing the temp file and the rename leaves it behind
    let half = t.0.join("chat-index/chats.json.424242.tmp");
    write_private(&half, r#"{"version": 1, "chats": [{"chat": "01a23c62-33c1-7d61-99f5-00"#);
    assert_eq!(chats(&i), [id(1)], "the real file is what counts");
    assert_eq!(std::fs::read(t.file()).unwrap(), before);
    i.put(Entry::codex_text(&id(2))).unwrap();
    assert_eq!(chats(&i), [id(1), id(2)]);
    assert!(!half.exists(), "swept by the next write");
    // a staged replacement that is never published (the request it waited for failed, or the app stopped) changes nothing
    let lock = i.lock().unwrap();
    let staged = i.stage(&lock, &[Entry::codex_text(&id(9))]).unwrap();
    drop(lock);
    assert!(staged.exists());
    assert_eq!(chats(&t.index()), [id(1), id(2)]);
    std::fs::remove_file(staged).unwrap();
}

#[test]
fn a_change_the_engine_must_accept_first_is_published_only_if_it_does() {
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::codex_folder(&id(1), Path::new("/w"))).unwrap();
    i.put(Entry::codex_folder(&id(2), Path::new("/w"))).unwrap();
    let before = std::fs::read(t.file()).unwrap();
    assert_eq!(i.change_after(&id(1), Some(true), || Err(CodexError::ProcessDied)), Err(CodexError::ProcessDied));
    assert_eq!(std::fs::read(t.file()).unwrap(), before, "a failed request leaves it as it was");
    assert_eq!(std::fs::read_dir(t.0.join("chat-index")).unwrap().count(), 1, "the staged file is gone");
    assert_eq!(i.change_after(&id(9), Some(true), || Ok(())), Err(CodexError::NotOurs), "a chat that is not here");
    let seen = std::cell::Cell::new(false);
    i.change_after(&id(1), Some(true), || {
        seen.set(std::fs::read(t.file()).unwrap() == before); // nothing is published while the request runs
        Ok(())
    })
    .unwrap();
    assert!(seen.get());
    let all = i.all().unwrap();
    assert_eq!((all[0].chat.as_str(), all[0].archived, all[1].archived), (id(1).as_str(), true, false), "same order");
    i.change_after(&id(1), None, || Ok(())).unwrap();
    assert_eq!(chats(&i), [id(2)]);
}

#[test]
fn what_an_engine_lists_is_added_without_reordering_or_needless_writes() {
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::codex_text(&id(1))).unwrap();
    i.put(Entry::codex_folder(&id(2), Path::new("/w"))).unwrap();
    let mut archived = Entry::codex_text(&id(1));
    archived.archived = true;
    let ino = |t: &Tmp| std::fs::metadata(t.file()).unwrap().ino();
    let before = ino(&t);
    i.observe(&[Entry::codex_text(&id(1)), Entry::codex_folder(&id(2), Path::new("/w"))]).unwrap();
    assert_eq!(ino(&t), before, "nothing new: nothing written");
    i.observe(&[Entry::codex_text(&id(3)), archived.clone()]).unwrap();
    let all = i.all().unwrap();
    assert_eq!(all.iter().map(|e| e.chat.clone()).collect::<Vec<_>>(), [id(1), id(2), id(3)], "the new one is last, none moved");
    assert!(all[0].archived, "a text chat's flag follows the engine");
    // a folder chat's state is the record's (rule 2): a list never changes it
    let mut as_text = Entry::codex_text(&id(2));
    as_text.archived = true;
    i.observe(&[as_text]).unwrap();
    assert_eq!(i.get(&id(2)).unwrap().unwrap(), Entry::codex_folder(&id(2), Path::new("/w")));
    i.set_archived(&id(1), false).unwrap();
    assert!(!i.get(&id(1)).unwrap().unwrap().archived);
}

/// `texts` text chats (the oldest), then folder chats with long paths until one more would not fit in the file
fn nearly_full(texts: usize, long: &Path) -> Vec<Entry> {
    let mut all: Vec<Entry> = (0..texts).map(|n| Entry::codex_text(&id(n))).collect();
    let (mut size, per) = (doc(&all).len(), doc(&[Entry::codex_folder(&id(0), long), Entry::codex_folder(&id(1), long)]).len() - doc(&[Entry::codex_folder(&id(0), long)]).len());
    let mut n = texts;
    while size + per <= MAX_BYTES {
        all.push(Entry::codex_folder(&id(n), long));
        size += per;
        n += 1;
    }
    all
}

#[test]
fn a_full_file_drops_only_text_chats_a_list_can_bring_back_and_refuses_what_it_cannot_keep() {
    let t = Tmp::new();
    let i = t.index();
    let long = PathBuf::from(format!("/{}", "x".repeat(4000)));
    let all = nearly_full(300, &long);
    let folders = all.iter().filter(|e| e.folder.is_some()).count();
    i.replace_all(all).unwrap();
    assert!(mode(&t.file()) == 0o600 && std::fs::metadata(t.file()).unwrap().len() < MAX_BYTES as u64);
    i.put(Entry::codex_folder(&id(500_000), &long)).unwrap();
    i.put(Entry::codex_folder(&id(500_001), &long)).unwrap();
    let kept = i.all().unwrap();
    assert_eq!(kept.iter().filter(|e| e.folder.is_some()).count(), folders + 2, "no folder chat was dropped while text chats could go");
    assert!(kept.iter().filter(|e| e.folder.is_none()).count() < 300, "the text chats made room");
    assert_eq!(kept.last().unwrap().chat, id(500_001), "the newest stays");
    assert!(std::fs::metadata(t.file()).unwrap().len() <= MAX_BYTES as u64);

    // only chats that cannot be dropped are left (folder chats, and one of another engine): nothing is dropped, ever
    let claude = Entry { chat: id(900_000), engine: EngineId::Claude, native: "sess-1".into(), folder: None, archived: false, title: None, later: vec![], sent_notes: None, tainted: None, picked: None };
    let mut all = vec![claude.clone()];
    all.extend(nearly_full(0, &long));
    ChatIndex::fill_to_the_brim(&mut all); // not even a short one fits any more
    i.replace_all(all).unwrap();
    let all = i.all().unwrap();
    let before = std::fs::read(t.file()).unwrap();
    assert_eq!(i.put(Entry::codex_folder(&id(900_001), &long)), Err(CodexError::IndexFull), "a new folder chat is refused, plainly");
    assert_eq!(i.put(Entry { chat: id(900_002), native: "s".repeat(128), ..claude.clone() }), Err(CodexError::IndexFull));
    assert_eq!(i.check_room(&long), Err(CodexError::IndexFull), "also before its process is started");
    assert_eq!(std::fs::read(t.file()).unwrap(), before, "not one byte of what is kept changed");
    assert_eq!(i.all().unwrap(), all, "every old chat is still there, in its place");
    // a text chat a list shows has no room either, and is simply not kept (Codex still lists it)
    i.observe(&[Entry::codex_text(&id(900_003))]).unwrap();
    assert_eq!(std::fs::read(t.file()).unwrap(), before);
    // an archive or a change of an old chat still works; a delete makes room again
    i.set_archived(&id(1), true).unwrap();
    i.set_archived(&id(1), false).unwrap();
    assert_eq!(i.all().unwrap(), all);
    for n in 1..=3 {
        i.remove(&id(n)).unwrap();
    }
    i.put(Entry::codex_folder(&id(900_001), &long)).unwrap();
    assert_eq!(i.check_room(&long), Ok(()), "room again for one more");
    assert!(std::fs::metadata(t.file()).unwrap().len() <= MAX_BYTES as u64);
    // a file that could not be read back is never written at all
    let lock = i.lock().unwrap();
    assert!(i.stage(&lock, &vec![Entry::codex_folder(&id(1), &long); 5_000]).is_err());
}

// ---- migration of the S10 record ----

fn legacy(t: &Tmp, doc: &str) -> PathBuf {
    std::fs::create_dir_all(t.legacy_dir()).unwrap();
    std::fs::set_permissions(t.legacy_dir(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let file = t.legacy_dir().join("record.json");
    write_private(&file, doc);
    file
}

#[test]
fn the_s10_record_moves_into_the_index_once_with_every_chat_and_is_left_alone() {
    let t = Tmp::new();
    let record = format!(
        r#"{{"version": 1, "chats": [{{"thread": "{}", "folder": "/work/a"}}, {{"thread": "{}", "folder": "/work/b", "archived": true}}, {{"thread": "{}", "folder": "/work/a"}}]}}"#,
        id(1),
        id(2),
        id(3)
    );
    let file = legacy(&t, &record);
    let i = t.index();
    let got = i.all().unwrap();
    assert_eq!(
        got,
        vec![
            Entry::codex_folder(&id(1), Path::new("/work/a")),
            Entry { archived: true, ..Entry::codex_folder(&id(2), Path::new("/work/b")) },
            Entry::codex_folder(&id(3), Path::new("/work/a")),
        ],
        "every chat, in its order, each as a Codex chat with its folder and archived state"
    );
    assert!(t.file().exists() && mode(&t.file()) == 0o600, "the index exists now");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), record, "the old record is never changed");
    // from now on the index is the truth: a later change of the old record is ignored, and a change of the index is kept
    write_private(&file, r#"{"version": 1, "chats": []}"#);
    i.put(Entry::codex_text(&id(4))).unwrap();
    assert_eq!(chats(&t.index()), [id(1), id(2), id(3), id(4)]);
    // a record written twice for one chat counts once, at its last place
    let t2 = Tmp::new();
    legacy(&t2, &format!(r#"{{"version": 1, "chats": [{{"thread": "{0}", "folder": "/a"}}, {{"thread": "{1}", "folder": "/a"}}, {{"thread": "{0}", "folder": "/b"}}]}}"#, id(1), id(2)));
    assert_eq!(t2.index().all().unwrap(), vec![Entry::codex_folder(&id(2), Path::new("/a")), Entry::codex_folder(&id(1), Path::new("/b"))]);
}

#[test]
fn a_record_that_is_not_exactly_as_the_app_wrote_it_is_refused_and_nothing_is_lost() {
    let ok = format!(r#"{{"thread": "{}", "folder": "/p"}}"#, id(1));
    for doc in [
        "not json".to_owned(),
        format!(r#"{{"chats": [{ok}]}}"#),
        format!(r#"{{"version": 2, "chats": [{ok}]}}"#),
        format!(r#"{{"version": 1, "chats": [{ok}, {{"thread": "not-an-id", "folder": "/p"}}]}}"#),
        format!(r#"{{"version": 1, "chats": [{ok}, {{"thread": "{}", "folder": "relative"}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{ok}, {{"thread": "{}"}}]}}"#, id(2)),
        format!(r#"{{"version": 1, "chats": [{ok}, {{"thread": "{}", "folder": "/p", "archived": 1}}]}}"#, id(2)),
    ] {
        let t = Tmp::new();
        let file = legacy(&t, &doc);
        let i = t.index();
        assert!(matches!(i.all(), Err(CodexError::UnsafeFolder(p)) if p.ends_with("folder-chats/record.json")), "{doc}");
        assert!(i.put(Entry::codex_text(&id(5))).is_err(), "no new chat is written over a record that could not be read: {doc}");
        assert!(!t.file().exists(), "no index made from a record that was refused: {doc}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), doc);
    }
    // open to others, a link, or a folder open to others
    let t = Tmp::new();
    let file = legacy(&t, r#"{"version": 1, "chats": []}"#);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(t.index().all().is_err() && !t.file().exists());
    std::fs::remove_file(&file).unwrap();
    symlink(t.0.join("elsewhere.json"), &file).unwrap();
    assert!(t.index().all().is_err());
    std::fs::remove_file(&file).unwrap();
    std::fs::set_permissions(t.legacy_dir(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(t.index().all().is_err());
    // no record at all: empty, and nothing is made
    let t = Tmp::new();
    assert_eq!(t.index().all().unwrap(), vec![]);
    assert!(!t.file().exists());
    // an index that exists is read as it is, whatever the old record says
    let t = Tmp::new();
    t.index().put(Entry::codex_text(&id(1))).unwrap();
    legacy(&t, "not json");
    assert_eq!(chats(&t.index()), [id(1)]);
}

// ---- Security #117 round 1: what is read, what is written, and which chat a view may change ----

#[test]
fn a_file_that_is_not_one_plain_private_file_of_this_user_is_never_read() {
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::codex_text(&id(1))).unwrap();
    let file = t.file();
    // a second hard link to it: anyone who can reach the other name can change what is read
    std::fs::hard_link(&file, t.0.join("other-name")).unwrap();
    assert!(matches!(i.all(), Err(CodexError::UnsafeFolder(_))), "two names");
    assert!(i.put(Entry::codex_text(&id(2))).is_err(), "nothing is written beside it either");
    std::fs::remove_file(t.0.join("other-name")).unwrap();
    assert_eq!(chats(&i), [id(1)]);
    // a file larger than the limit is refused without being read whole; a link and a pipe are no file
    let big = "x".repeat(MAX_BYTES + 1);
    std::fs::remove_file(&file).unwrap();
    write_private(&file, &big);
    assert!(i.all().is_err());
    std::fs::remove_file(&file).unwrap();
    let fifo = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
    // SAFETY: a valid NUL-ended path
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    assert!(i.all().is_err(), "a pipe is no file (and reading it would wait for ever)");
    std::fs::remove_file(&file).unwrap();
    // the legacy record gets the same care
    let t2 = Tmp::new();
    let record = legacy(&t2, r#"{"version": 1, "chats": []}"#);
    std::fs::hard_link(&record, t2.0.join("elsewhere")).unwrap();
    assert!(t2.index().all().is_err() && !t2.file().exists());
}

#[test]
fn nothing_is_written_if_the_index_folder_was_swapped_while_the_lock_was_held() {
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::codex_text(&id(1))).unwrap();
    let lock = i.lock().unwrap();
    // another folder (private, this user's) takes the place of the one the lock is on
    let moved = t.0.join("moved");
    std::fs::rename(t.0.join("chat-index"), &moved).unwrap();
    std::fs::create_dir(t.0.join("chat-index")).unwrap();
    std::fs::set_permissions(t.0.join("chat-index"), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(i.stage(&lock, &[Entry::codex_text(&id(9))]).is_err());
    assert_eq!(std::fs::read_dir(t.0.join("chat-index")).unwrap().count(), 0, "nothing in the new folder");
    assert_eq!(std::fs::read_dir(&moved).unwrap().count(), 1, "nothing but the index in the old one");
    // the same for a link put in its place
    std::fs::remove_dir(t.0.join("chat-index")).unwrap();
    symlink(&moved, t.0.join("chat-index")).unwrap();
    assert!(i.stage(&lock, &[Entry::codex_text(&id(9))]).is_err());
    assert!(i.commit(&lock, &moved.join("chats.json.1.tmp")).is_err());
    drop(lock);
    assert!(i.all().is_err(), "a link is never the folder");
}

#[test]
fn the_index_folder_must_sit_in_a_folder_no_one_else_can_write_to() {
    let t = Tmp::new();
    let data = t.0.join("data");
    std::fs::create_dir(&data).unwrap();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o775)).unwrap();
    let i = ChatIndex::at(&data);
    assert!(matches!(i.all(), Err(CodexError::UnsafeFolder(_))), "group can write");
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o757)).unwrap();
    assert!(i.put(Entry::codex_text(&id(1))).is_err(), "everyone can write");
    assert!(!data.join("chat-index").exists(), "nothing made there");
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
    i.put(Entry::codex_text(&id(1))).unwrap();
}

#[test]
fn an_entry_that_could_not_be_read_back_is_never_written() {
    use std::os::unix::ffi::OsStrExt;
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::codex_text(&id(1))).unwrap();
    let before = std::fs::read(t.file()).unwrap();
    let ok = Entry::codex_text(&id(2));
    let bad = [
        Entry { chat: "not-an-id".into(), native: "not-an-id".into(), ..ok.clone() },
        Entry { native: id(3), ..ok.clone() }, // a Codex chat is its thread
        Entry { engine: EngineId::Claude, native: "a/b".into(), ..ok.clone() },
        Entry { engine: EngineId::Claude, native: String::new(), ..ok.clone() },
        Entry { engine: EngineId::Claude, native: "x".repeat(129), ..ok.clone() },
        Entry { folder: Some(PathBuf::from("relative")), ..ok.clone() },
        Entry { folder: Some(PathBuf::from(std::ffi::OsStr::from_bytes(b"/not-utf8-\xff"))), ..ok.clone() },
    ];
    for entry in &bad {
        assert!(!entry.valid(), "{entry:?}");
        assert!(i.put(entry.clone()).is_err(), "{entry:?}");
        assert!(i.observe(&[ok.clone(), entry.clone()]).is_err(), "none of a group with a bad one: {entry:?}");
        assert_eq!(std::fs::read(t.file()).unwrap(), before, "{entry:?}");
    }
    assert!(ok.valid() && Entry::codex_folder(&id(3), Path::new("/w")).valid());
    assert!(Entry { engine: EngineId::Claude, native: "sess_01-AbC.x".into(), ..ok }.valid());
}

/// What Tester measured (QA #117): the record of 10,000 chats with a 742-byte path is 8,040,023 bytes, under the old
/// 8 MiB limit; the index's longer entries made it 8,670,023, and the whole migration was refused
#[test]
fn a_record_at_the_old_limit_moves_in_whole_and_is_left_as_it_was() {
    let t = Tmp::new();
    let path = format!("/{}", "x".repeat(741));
    let one = |n: usize| format!(r#"{{"thread": "{}", "folder": "{path}"}}"#, id(n));
    let record = format!(r#"{{"version": 1, "chats": [{}]}}"#, (0..10_000).map(one).collect::<Vec<_>>().join(", "));
    assert!(record.len() < 8 << 20, "a record the old app could have written: {}", record.len());
    let file = legacy(&t, &record);
    let got = t.index().all().unwrap();
    assert_eq!(got.len(), 10_000, "every chat, none dropped");
    assert_eq!((got[0].chat.clone(), got[9_999].chat.clone()), (id(0), id(9_999)));
    let size = std::fs::metadata(t.file()).unwrap().len();
    assert!(size > 8 << 20 && size <= MAX_BYTES as u64, "more than the old limit, within the new: {size}");
    assert_eq!(chats(&t.index()).len(), 10_000, "and it reads back");
    assert_eq!(std::fs::read_to_string(file).unwrap(), record, "the old record is as it was");
}

#[test]
fn a_record_that_could_not_fit_is_refused_whole_and_the_old_file_stays() {
    let t = Tmp::new();
    // more chats than the index keeps (a record the app never wrote: it keeps at most 10,000)
    let one = |n: usize| format!(r#"{{"thread": "{}", "folder": "/"}}"#, id(n));
    let record = format!(r#"{{"version": 1, "chats": [{}]}}"#, (0..MAX_ENTRIES + 1).map(one).collect::<Vec<_>>().join(", "));
    assert!(record.len() < 8 << 20);
    let file = legacy(&t, &record);
    assert!(matches!(t.index().all(), Err(CodexError::UnsafeFolder(p)) if p.ends_with("folder-chats/record.json")));
    assert!(t.index().put(Entry::codex_text(&id(1))).is_err(), "nothing is written over it");
    assert!(!t.file().exists(), "no index made from part of a record");
    assert_eq!(std::fs::read_to_string(file).unwrap(), record, "no chat lost: the old file is there");
}

#[test]
fn an_entry_that_may_be_stale_is_not_believed_until_it_was_updated() {
    let t = Tmp::new();
    let i = t.index();
    assert!(i.trusts(&id(1)));
    i.distrust(&id(1));
    i.distrust(&id(2));
    i.distrust(&id(3));
    assert!(!i.trusts(&id(1)));
    i.put(Entry::codex_text(&id(1))).unwrap();
    assert!(i.trusts(&id(1)), "an update of it worked");
    i.observe(&[Entry::codex_text(&id(2))]).unwrap();
    assert!(i.trusts(&id(2)));
    assert!(!i.trusts(&id(3)));
    i.remove(&id(3)).unwrap();
    assert!(i.trusts(&id(3)));
    // a failed update leaves it distrusted
    let t2 = Tmp::new();
    let broken = t2.index();
    broken.put(Entry::codex_text(&id(1))).unwrap();
    std::fs::set_permissions(t2.file(), std::fs::Permissions::from_mode(0o644)).unwrap();
    broken.drop_stale(&id(1));
    assert!(broken.remove(&id(1)).is_err());
    assert!(broken.get(&id(1)).is_err());
    broken.distrust(&id(1));
    assert!(broken.put(Entry::codex_text(&id(1))).is_err() && !broken.trusts(&id(1)));
}

#[test]
fn claude_title_and_archive_persist_atomically_and_fail_closed() {
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::codex_text(&id(1))).unwrap();
    i.put(Entry::claude_text(&id(2))).unwrap();

    // Codex and missing entries are rejected; invalid titles are rejected without touching the file.
    let before = std::fs::read(t.file()).unwrap();
    assert_eq!(i.set_title(&id(1), "Nope"), Err(CodexError::NotOurs));
    assert_eq!(i.set_title(&id(9), "Nope"), Err(CodexError::NotOurs));
    assert_eq!(i.set_title(&id(2), "  untrimmed  "), Err(CodexError::BadTitle));
    assert_eq!(i.set_title(&id(2), "bidi\u{202e}x"), Err(CodexError::BadTitle));
    assert_eq!(i.set_title(&id(2), &"a".repeat(513)), Err(CodexError::BadTitle));
    assert_eq!(i.set_claude_archived(&id(1), true), Err(CodexError::NotOurs));
    assert_eq!(i.set_claude_archived(&id(2), false), Err(CodexError::NotOurs));
    assert_eq!(std::fs::read(t.file()).unwrap(), before);

    // Valid rename updates atomically, keeps 0600, and skips needless rewrites when identical.
    i.set_title(&id(2), "My Claude Chat").unwrap();
    assert_eq!((mode(&t.0.join("chat-index")), mode(&t.file())), (0o700, 0o600));
    let ino_after_rename = std::fs::metadata(t.file()).unwrap().ino();
    i.set_title(&id(2), "My Claude Chat").unwrap();
    assert_eq!(std::fs::metadata(t.file()).unwrap().ino(), ino_after_rename);

    // Archive and unarchive keep the custom title and enforce prior state.
    i.set_claude_archived(&id(2), true).unwrap();
    assert_eq!(i.set_claude_archived(&id(2), true), Err(CodexError::NotOurs));
    assert_eq!(i.set_title(&id(2), "While archived"), Err(CodexError::NotOurs));
    let got = i.get(&id(2)).unwrap().unwrap();
    assert!(got.archived && got.title.as_deref() == Some("My Claude Chat"));
    i.set_claude_archived(&id(2), false).unwrap();
    assert!(!i.get(&id(2)).unwrap().unwrap().archived);
    assert_eq!(i.get(&id(2)).unwrap().unwrap().title.as_deref(), Some("My Claude Chat"));

    // Adding a 512-byte title that exceeds MAX_BYTES fails with IndexFull without losing any chat.
    let long = PathBuf::from(format!("/{}", "x".repeat(4000)));
    let mut full = vec![Entry::claude_text(&id(900_000))];
    full.extend(nearly_full(0, &long));
    ChatIndex::fill_to_the_brim(&mut full);
    i.replace_all(full).unwrap();
    let full_before = std::fs::read(t.file()).unwrap();
    assert_eq!(i.set_title(&id(900_000), &"T".repeat(512)), Err(CodexError::IndexFull));
    assert_eq!(std::fs::read(t.file()).unwrap(), full_before);
}

#[test]
fn a_chat_that_changes_engine_gets_its_new_session_in_one_edit_that_takes_the_listed_row_and_only_from_where_it_is() {
    let t = Tmp::new();
    let i = t.index();
    let seg = |engine, native: &str| Segment { engine, native: native.to_owned() };
    i.put(Entry::codex_text(&id(1))).unwrap();
    i.put(Entry::codex_text(&id(2))).unwrap();
    // an engine had listed the new session as a chat of its own
    i.put(Entry::claude_text(&id(7))).unwrap();
    i.add_segment(&id(1), (EngineId::Codex, &id(1)), seg(EngineId::Claude, &id(7))).unwrap();
    assert_eq!(chats(&i), [id(1), id(2)], "its place in the list is kept");
    assert_eq!(i.get(&id(1)).unwrap().unwrap().active(), (EngineId::Claude, id(7).as_str()));
    // only from where the chat is now: a second change that started from the first session finds it moved
    assert!(matches!(i.add_segment(&id(1), (EngineId::Codex, &id(1)), seg(EngineId::Claude, &id(8))), Err(CodexError::NotOurs)));
    // a folder chat, an archived chat and a chat that is not here keep their row, and nothing else is touched
    i.put(Entry::codex_folder(&id(3), Path::new("/w"))).unwrap();
    i.put(Entry { archived: true, ..Entry::codex_text(&id(4)) }).unwrap();
    i.put(Entry::claude_text(&id(9))).unwrap();
    for chat in [id(3), id(4), id(5)] {
        assert!(i.add_segment(&chat, (EngineId::Codex, &chat), seg(EngineId::Claude, &id(9))).is_err());
    }
    assert!(i.get(&id(9)).unwrap().is_some(), "the listed row stays when the change is refused");
    // a session another chat has is refused, and nothing is written
    assert!(i.add_segment(&id(2), (EngineId::Codex, &id(2)), seg(EngineId::Claude, &id(7))).is_err());
    assert!(i.get(&id(2)).unwrap().unwrap().later.is_empty());
    // the most a chat holds
    let mut row = i.get(&id(2)).unwrap().unwrap();
    for n in 0..MAX_SEGMENTS - 1 {
        row.later.push(seg(EngineId::Claude, &id(100 + n)));
    }
    i.put(row).unwrap();
    let last = id(100 + MAX_SEGMENTS - 2);
    assert!(i.add_segment(&id(2), (EngineId::Claude, &last), seg(EngineId::Codex, &id(300))).is_err());
}

#[test]
fn sent_notes_are_private_deduplicated_and_bound_to_the_chat() {
    let tmp = Tmp::new();
    let index = tmp.index();
    let chat = id(1);
    let row = Entry::codex_text(&chat);
    let base = doc(std::slice::from_ref(&row)).len();
    index.put(row.tracked()).unwrap();
    let size = || std::fs::metadata(tmp.file()).unwrap().len() as usize - base;
    let empty = size();
    let a = format!("n_{}", "a".repeat(32));
    let b = format!("n_{}", "b".repeat(32));
    index.remember_notes(&chat, std::slice::from_ref(&a)).unwrap();
    let one = size();
    index.remember_notes(&chat, &[a.clone(), b.clone()]).unwrap();
    assert_eq!((one - empty, size() - one), (36, 37));
    assert_eq!((mode(&tmp.file()), mode(&index.dir)), (0o600, 0o700));
    let mut reloaded = tmp.index().get(&chat).unwrap().unwrap();
    assert_eq!(reloaded.note_ids(), Some(BTreeSet::from([a, b])));
    reloaded.chat = id(2);
    assert_eq!(reloaded.note_ids(), None);
    assert!(index.remember_notes(&chat, &["not an id".into()]).is_err());
    println!("note history bytes: empty {empty}, one {one}, two {}", size());
}

#[test]
fn a_chat_that_held_outside_content_says_so_in_its_row_only_once_and_never_goes_back() {
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::claude_text(&id(1)).with_tainted(false)).unwrap();
    i.put(Entry::claude_text(&id(2))).unwrap();
    assert_eq!(i.get(&id(1)).unwrap().unwrap().tainted, Some(false));
    assert!(!i.get(&id(1)).unwrap().unwrap().is_tainted());
    assert!(i.get(&id(2)).unwrap().unwrap().is_tainted(), "a row that says nothing is tainted");
    assert_eq!(i.set_tainted(EngineId::Claude, &id(1)), Ok(()));
    assert_eq!(i.set_tainted(EngineId::Claude, &id(1)), Ok(()), "again: the same");
    assert!(i.get(&id(1)).unwrap().unwrap().is_tainted());
    assert_eq!(i.set_tainted(EngineId::Claude, &id(9)), Err(CodexError::NotOurs), "no row has this session");
    assert_eq!(i.set_tainted(EngineId::Codex, &id(1)), Err(CodexError::NotOurs), "another engine's session");
    // it is in the file, a bool, and a row of another type is not read
    let file = std::fs::read_to_string(t.file()).unwrap();
    assert!(file.contains(r#""tainted": true"#) || file.contains(r#""tainted":true"#), "{file}");
    write_private(&t.file(), &file.replace("true", r#""yes""#));
    assert!(matches!(t.index().all(), Err(CodexError::UnsafeFolder(_))), "not a bool");
}

#[test]
fn a_chat_with_no_row_or_a_row_that_says_nothing_opens_tainted_and_only_a_clean_row_opens_clean() {
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::claude_text(&id(1)).with_tainted(false)).unwrap();
    i.put(Entry::claude_text(&id(2)).with_tainted(true)).unwrap();
    i.put(Entry::claude_text(&id(3))).unwrap();
    assert!(!i.starts_tainted(&id(1)));
    assert!(i.starts_tainted(&id(2)));
    assert!(i.starts_tainted(&id(3)), "a row that says nothing");
    assert!(i.starts_tainted(&id(9)), "no row at all");
}

#[test]
fn a_session_of_a_later_segment_finds_its_chat_for_the_mark() {
    let t = Tmp::new();
    let i = t.index();
    i.put(Entry::codex_text(&id(1))).unwrap();
    i.add_segment(&id(1), (EngineId::Codex, &id(1)), Segment { engine: EngineId::Claude, native: id(5) }).unwrap();
    assert_eq!(i.set_tainted(EngineId::Claude, &id(5)), Ok(()));
    assert!(i.get(&id(1)).unwrap().unwrap().is_tainted());
}

#[test]
fn what_a_row_says_about_outside_content_depends_on_its_note_record() {
    let (id, folder) = ("01a23c62-33c1-7d61-99f5-000000000099", Path::new("/w"));
    let clean = |row: Entry| row.with_tainted(false);
    assert!(!clean(Entry::codex_text(id).tracked()).is_tainted());
    assert!(!clean(Entry::codex_folder(id, folder).tracked()).is_tainted());
    assert!(clean(Entry::codex_folder(id, folder)).is_tainted(), "older than the record: not known");
    // a Claude folder chat is sent no notes: its rows read as before
    assert!(!clean(Entry::claude_folder(id, folder)).is_tainted());
    for row in [Entry::codex_text(id), Entry::claude_text(id), Entry::codex_folder(id, folder)] {
        let mut row = clean(row.tracked());
        row.sent_notes = Some(row.note_record(&BTreeSet::from(["n_0123456789abcdef0123456789abcdef".to_owned()])));
        assert!(row.is_tainted(), "was sent a note");
        row.sent_notes = Some(json!({ "ids": [], "sha256": "0" }));
        assert!(row.is_tainted(), "a record that does not add up");
    }
    // no flag stays no flag: such a chat gets no memory tools again
    assert_eq!(Entry::codex_folder(id, folder).tracked().tainted_flag(), None);
}
