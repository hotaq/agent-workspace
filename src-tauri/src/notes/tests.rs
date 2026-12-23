use super::*;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use tauri::Manager;
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};

/// An app data folder for one test, removed on drop
struct Data(PathBuf);
impl Data {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!("s18-notes-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(fs::canonicalize(p).unwrap())
    }
}
impl Drop for Data {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn add(n: &Notes, folder: &str, title: &str, body: &str) -> Summary {
    n.create(folder, title, &[], body).unwrap()
}

fn seen(n: &Notes, id: &str) -> Vec<(String, Level)> {
    n.get(id).unwrap().item.seen_by.into_iter().map(|s| (s.agent, s.level)).collect()
}

#[test]
fn a_new_note_is_seen_by_no_bot_even_in_a_folder_a_bot_sees_and_sharing_opens_it() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let old = add(&n, "work", "Old", "x");
    n.share(&old.id, true).unwrap();
    n.access_set("default", SetKind::Folder, "work", Setting::Relevant).unwrap();
    let fresh = add(&n, "work", "Fresh", "y");
    assert_eq!(seen(&n, &old.id), [("default".to_owned(), Level::Relevant)]);
    assert!(seen(&n, &fresh.id).is_empty(), "new: no bot, though the folder is seen");
    let l = n.list(false).unwrap();
    assert_eq!(l.notes.len(), 2);
    assert!(!l.notes.iter().find(|i| i.summary.id == fresh.id).unwrap().shared);
    // what a bot would really get comes from the same decision
    let (acc, v) = (n.access(), n.vault().unwrap());
    let bot = crate::vault::access::Bot { agent: "default", engine: "codex", chat: "c0" };
    assert_eq!(v.list(&acc, &bot).iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), [old.id.as_str()]);
    // sharing opens it, and unsharing closes it again
    assert_eq!(n.share(&fresh.id, true).unwrap().seen_by.len(), 1);
    assert_eq!(v.list(&n.access(), &bot).len(), 2);
    assert!(n.share(&fresh.id, false).unwrap().seen_by.is_empty());
    assert_eq!(v.list(&n.access(), &bot).len(), 1);
    assert_eq!(n.share("n_00000000000000000000000000000000", true).unwrap_err(), NotesError::Vault(VaultError::NotFound));
}

#[test]
fn a_list_that_could_not_see_into_a_folder_says_so_until_it_can() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    add(&n, "work", "Plan", "x");
    assert!(!n.list(true).unwrap().unread);
    let (folder, away) = (d.0.join("notes").join("work"), d.0.join("work-away"));
    fs::rename(&folder, &away).unwrap();
    std::os::unix::fs::symlink(&away, &folder).unwrap();
    let gone = n.list(true).unwrap();
    assert!(gone.notes.is_empty() && gone.unread, "no rows, and said to be unread, not to have no notes");
    fs::remove_file(&folder).unwrap();
    fs::rename(&away, &folder).unwrap();
    let back = n.list(true).unwrap();
    assert_eq!((back.notes.len(), back.unread), (1, false));
}

#[test]
fn levels_never_and_the_two_kinds_of_rule() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let a = add(&n, "work/deep", "A", "x");
    let b = add(&n, "other", "B", "y");
    n.share(&a.id, true).unwrap();
    n.access_set("default", SetKind::Folder, "work", Setting::Relevant).unwrap();
    assert_eq!(seen(&n, &a.id), [("default".to_owned(), Level::Relevant)], "a rule on a folder reaches the folders under it");
    n.access_set("default", SetKind::Note, &a.id, Setting::Always).unwrap();
    assert_eq!(seen(&n, &a.id), [("default".to_owned(), Level::Always)], "the larger level wins");
    n.access_set("default", SetKind::Note, &b.id, Setting::Relevant).unwrap();
    let p = n.access_preview("default").unwrap();
    assert_eq!((p.always.len(), p.relevant.len(), p.always_bytes, p.titles_bytes), (1, 1, a.size, 1));
    // never removes the rule, and only that one
    let v = n.access_set("default", SetKind::Note, &a.id, Setting::Never).unwrap();
    assert_eq!(seen(&n, &a.id), [("default".to_owned(), Level::Relevant)], "the folder rule is still there");
    assert_eq!(v.rules.len(), 2);
    n.access_set("default", SetKind::Folder, "work", Setting::Never).unwrap();
    assert!(seen(&n, &a.id).is_empty());
    // setting the same level twice writes one rule
    for _ in 0..3 {
        n.access_set("default", SetKind::Note, &b.id, Setting::Always).unwrap();
    }
    assert_eq!(n.access_get().rules, [RuleView { agent: "default".into(), kind: Kind::Note, target: b.id.clone(), level: Level::Always }]);
    // and it is on disk, 0600, and read again after a restart
    let file = d.0.join("access.json");
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(Notes::at(&d.0).access_get(), n.access_get());
}

#[test]
fn a_rule_must_name_a_real_bot_folder_or_note() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let a = add(&n, "work", "A", "x");
    for (agent, kind, target) in [
        ("nobody", SetKind::Folder, "work"),
        ("default", SetKind::Folder, "nope"),
        ("default", SetKind::Folder, ""),
        ("default", SetKind::Folder, "/"),
        ("default", SetKind::Folder, "wor"),
        ("default", SetKind::Note, "n_00000000000000000000000000000000"),
        ("default", SetKind::Note, "work"),
    ] {
        assert!(n.access_set(agent, kind, target, Setting::Always).is_err(), "{agent} {target}");
    }
    assert!(n.access_get().rules.is_empty());
    assert!(!d.0.join("access.json").exists(), "a refused rule writes nothing");
    assert_eq!(n.access_preview("nobody").unwrap_err(), NotesError::Invalid);
    n.access_set("default", SetKind::Folder, "WORK", Setting::Relevant).unwrap_err();
    n.access_set("default", SetKind::Folder, "/work/", Setting::Relevant).unwrap();
    assert_eq!(n.access_get().rules[0].target, "work");
    assert_eq!(n.get(&a.id).unwrap().item.seen_by.len(), 0, "not shared yet");
}

#[test]
fn a_flagged_note_is_shown_as_seen_by_nobody() {
    let d = Data::new();
    let notes = d.0.join("notes");
    fs::create_dir_all(&notes).unwrap();
    fs::set_permissions(&notes, fs::Permissions::from_mode(0o700)).unwrap();
    let id = "n_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let file = notes.join(format!("{id}.md"));
    fs::write(&file, "---\ntitle: \"Odd\"\n---\nsk-proj-Abc123Def456Ghi789Jkl012Mno345").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let n = Notes::at(&d.0);
    n.access_set("default", SetKind::Note, id, Setting::Always).unwrap();
    let item = n.get(id).unwrap().item;
    assert!(item.flagged && item.seen_by.is_empty());
    assert!(n.access_preview("default").unwrap().always.is_empty());
}

#[test]
fn delete_drops_every_rule_share_and_label_but_keeps_the_engine_ceiling_and_restore_is_new() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let a = n.create("work", "Plan", &["t".into()], "the text").unwrap();
    let keep = add(&n, "work", "Keep", "k");
    n.share(&a.id, true).unwrap();
    n.share(&keep.id, true).unwrap();
    n.access_set("default", SetKind::Note, &a.id, Setting::Always).unwrap();
    n.access_set("default", SetKind::Note, &keep.id, Setting::Relevant).unwrap();
    let mut acc = n.access();
    acc.labels.insert(a.id.clone(), vec!["x".into()]);
    acc.engines.insert(a.id.clone(), vec!["codex".into()]);
    acc.chat_narrow.insert("c1".into(), vec![a.id.clone(), keep.id.clone()]);
    acc.save(&d.0).unwrap();
    let n = Notes::at(&d.0);
    let gone = n.delete(&a.id).unwrap();
    assert_eq!(gone.title, "Plan");
    for acc in [n.access(), Access::load(&d.0).unwrap()] {
        assert!(!acc.shared.contains(&a.id) && acc.shared.contains(&keep.id));
        assert!(acc.rules.iter().all(|r| r.target != a.id) && acc.rules.len() == 1);
        assert!(acc.labels.is_empty());
        assert_eq!(acc.engines[&a.id], ["codex"], "the ceiling outlives the note");
        assert_eq!(acc.chat_narrow["c1"], [keep.id.clone()]);
    }
    assert_eq!(n.get(&a.id).unwrap_err(), NotesError::Vault(VaultError::NotFound));
    assert_eq!(n.delete(&a.id).unwrap_err(), NotesError::Vault(VaultError::NotFound));
    // the undo gives a new id: nobody sees it, the old share and rule do not come back, the ceiling does
    let back = n.restore(&a.id).unwrap();
    assert_ne!(back.id, a.id);
    let item = n.get(&back.id).unwrap().item;
    assert!(!item.shared && item.seen_by.is_empty());
    for acc in [n.access(), Access::load(&d.0).unwrap()] {
        assert_eq!((&acc.engines[&back.id], &acc.engines[&a.id]), (&vec!["codex".to_owned()], &vec!["codex".to_owned()]));
    }
}

/// Undo keeps the engine ceiling: shared again, the restored note is still out of Claude's sight, also with an empty list
#[test]
fn a_restored_note_shared_again_keeps_its_engine_ceiling() {
    for ceiling in [vec!["codex".to_owned()], vec![]] {
        let d = Data::new();
        let n = Notes::at(&d.0);
        let a = n.create("work", "Plan", &[], "the text").unwrap();
        let mut acc = n.access();
        acc.engines.insert(a.id.clone(), ceiling.clone());
        acc.save(&d.0).unwrap();
        let n = Notes::at(&d.0);
        n.delete(&a.id).unwrap();
        let back = n.restore(&a.id).unwrap();
        n.share(&back.id, true).unwrap();
        n.access_set("default", SetKind::Note, &back.id, Setting::Always).unwrap();
        let sees = |engine| n.access().visible(&crate::vault::access::Bot { agent: "default", engine, chat: "c" }, &NoteRef { id: &back.id, folder: "work" });
        assert_eq!((sees("claude"), sees("codex")), (false, !ceiling.is_empty()), "{ceiling:?}");
    }
}

/// A ceiling that cannot be saved: the Undo fails, no copy without it is there, and it can be pressed again
#[test]
fn an_undo_whose_ceiling_cannot_be_saved_puts_nothing_back_and_can_be_tried_again() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let a = add(&n, "work", "Plan", "the text");
    let mut acc = n.access();
    acc.engines.insert(a.id.clone(), vec!["codex".into()]);
    acc.save(&d.0).unwrap();
    let n = Notes::at(&d.0);
    n.delete(&a.id).unwrap();
    // `access.json` is written by a new file in the data folder; the notes folder below it stays writable
    fs::set_permissions(&d.0, fs::Permissions::from_mode(0o500)).unwrap();
    let failed = n.restore(&a.id);
    fs::set_permissions(&d.0, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(failed.unwrap_err(), NotesError::Vault(VaultError::Io));
    assert!(n.list(true).unwrap().notes.is_empty(), "no copy");
    assert_eq!(n.access().engines.len(), 1);
    let back = n.restore(&a.id).unwrap();
    assert_eq!(Access::load(&d.0).unwrap().engines[&back.id], ["codex"]);
}

/// `access.json` refused at the start: the delete writes nothing there, so the Undo puts the note back under its old id and
/// leaves the file alone; once the file is right again everything about the note is as before the delete
#[test]
fn an_undo_with_a_refused_access_file_puts_the_note_back_as_it_was() {
    for (ceiling, repaired_early) in [(vec!["codex".to_owned()], false), (vec![], false), (vec!["codex".to_owned()], true), (vec![], true)] {
        let d = Data::new();
        let n = Notes::at(&d.0);
        let a = add(&n, "work", "Plan", "the text");
        n.share(&a.id, true).unwrap();
        n.access_set("default", SetKind::Note, &a.id, Setting::Always).unwrap();
        let mut acc = n.access();
        acc.engines.insert(a.id.clone(), ceiling.clone());
        acc.chat_narrow.insert("c".into(), vec![a.id.clone()]);
        acc.save(&d.0).unwrap();
        let file = d.0.join("access.json");
        let good = fs::read(&file).unwrap();
        fs::write(&file, "{").unwrap();
        let n = Notes::at(&d.0);
        n.delete(&a.id).unwrap();
        if repaired_early {
            fs::write(&file, &good).unwrap();
        }
        let left = fs::read(&file).unwrap();
        assert_eq!(n.restore(&a.id).unwrap().id, a.id);
        assert_eq!(fs::read(&file).unwrap(), left, "the file is not written");
        let item = n.get(&a.id).unwrap().item;
        assert!(!item.shared && item.seen_by.is_empty(), "no bot until the next start");
        fs::write(&file, &good).unwrap();
        let n = Notes::at(&d.0);
        assert_eq!(n.access(), acc);
        let sees = |engine| n.access().visible(&crate::vault::access::Bot { agent: "default", engine, chat: "c" }, &NoteRef { id: &a.id, folder: "work" });
        assert_eq!((sees("claude"), sees("codex")), (false, !ceiling.is_empty()), "{ceiling:?}");
        assert_eq!(n.get(&a.id).unwrap().body.trim(), "the text");
    }
}

/// The old id may be on a file again by the time of that Undo: it is refused and the file stays as it is
#[test]
fn an_undo_under_the_old_id_never_writes_over_a_file() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let a = add(&n, "work", "Plan", "the text");
    let here = d.0.join(format!("notes/work/{}.md", a.id));
    let bytes = fs::read(&here).unwrap();
    fs::write(d.0.join("access.json"), "{").unwrap();
    fs::set_permissions(d.0.join("access.json"), fs::Permissions::from_mode(0o600)).unwrap();
    let n = Notes::at(&d.0);
    n.delete(&a.id).unwrap();
    for there in [here.clone(), d.0.join(format!("notes/{}.md", a.id))] {
        fs::write(&there, "# Mine\n\nput back by hand").unwrap();
        assert_eq!(n.restore(&a.id).unwrap_err(), NotesError::Vault(VaultError::Conflict));
        assert_eq!(fs::read_to_string(&there).unwrap(), "# Mine\n\nput back by hand");
        fs::remove_file(&there).unwrap();
    }
    std::os::unix::fs::symlink(d.0.join("nowhere"), &here).unwrap();
    assert_eq!(n.restore(&a.id).unwrap_err(), NotesError::Vault(VaultError::Conflict));
    assert!(fs::symlink_metadata(&here).unwrap().is_symlink());
    fs::remove_file(&here).unwrap();
    // the very same bytes there and in another folder too: an id on two files is not taken, and both stay
    let other = d.0.join(format!("notes/{}.md", a.id));
    for p in [&here, &other] {
        fs::write(p, &bytes).unwrap();
        fs::set_permissions(p, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert_eq!(n.restore(&a.id).unwrap_err(), NotesError::Vault(VaultError::Conflict));
    assert_eq!((fs::read(&here).unwrap(), fs::read(&other).unwrap()), (bytes.clone(), bytes.clone()));
    fs::remove_file(&other).unwrap();
    // the very same bytes there, as after a try that wrote the file and then failed: the note is back
    assert_eq!(n.restore(&a.id).unwrap().id, a.id);
    assert_eq!(fs::read(&here).unwrap(), bytes);
    assert_eq!(n.list(true).unwrap().notes.len(), 1);
}

/// S33 N1: the owner gives a bot rules by its id; Default's are not the bot's, and an id that is not a listed bot takes none
#[test]
fn s33_n1_the_owner_gives_each_bot_its_own_rules() {
    use crate::bots::{Bot as Own, Bots};
    let d = Data::new();
    let id = Bots::at(&d.0).add(&Own { name: "Scribe".into(), role: "Writer".into(), color: 3, ..Own::default_bot() }).unwrap().id;
    let n = Notes::at(&d.0);
    let a = add(&n, "work", "A", "x");
    n.share(&a.id, true).unwrap();
    n.access_set("default", SetKind::Folder, "work", Setting::Always).unwrap();
    let names = |n: &Notes| n.list(false).unwrap().bots.into_iter().map(|b| (b.agent, b.label)).collect::<Vec<_>>();
    assert_eq!(names(&n), [("default".into(), "Default".into()), (id.clone(), "Scribe".into())]);
    let new = n.access_preview(&id).unwrap();
    assert!(new.always.is_empty() && new.relevant.is_empty(), "Default's rules are not copied");
    n.access_set(&id, SetKind::Note, &a.id, Setting::Relevant).unwrap();
    assert_eq!(seen(&n, &a.id), [("default".into(), Level::Always), (id.clone(), Level::Relevant)]);
    assert_eq!(n.access_set("0000000000000000", SetKind::Note, &a.id, Setting::Always).unwrap_err(), NotesError::Invalid);
    // the bot's rule is read back by the next start
    let again = Notes::at(&d.0);
    assert!(!again.access_get().access_unsafe);
    assert_eq!(again.access_get().rules.iter().filter(|r| r.agent == id).count(), 1);
    // being deleted: not listed, takes no rule
    let file = d.0.join("bots/bots.json");
    let mut json: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    json["bots"].as_array_mut().unwrap().iter_mut().filter(|x| x["id"] == id.as_str()).for_each(|x| x["deleting"] = json!(true));
    fs::write(&file, json.to_string()).unwrap();
    assert_eq!(n.access_set(&id, SetKind::Note, &a.id, Setting::Always).unwrap_err(), NotesError::Invalid);
    assert_eq!(names(&n).len(), 1);
    fs::write(&file, "{").unwrap();
    assert_eq!(names(&n), [("default".into(), "Default".into())], "a refused bot store lists Default only");
}

#[test]
fn a_refused_access_file_shows_nobody_and_is_never_written_over() {
    let d = Data::new();
    let file = d.0.join("access.json");
    fs::write(&file, r#"{"version":1,"rules":[],"extra":1}"#).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let before = fs::read(&file).unwrap();
    let n = Notes::at(&d.0);
    let a = add(&n, "work", "A", "x");
    assert!(n.list(false).unwrap().access_unsafe && n.access_get().access_unsafe);
    assert_eq!(n.share(&a.id, true).unwrap_err(), NotesError::AccessUnsafe);
    assert_eq!(n.access_set("default", SetKind::Note, &a.id, Setting::Always).unwrap_err(), NotesError::AccessUnsafe);
    assert!(n.access().rules.is_empty() && n.access().shared.is_empty());
    // the owner can still edit and delete notes; the file stays as it was
    n.delete(&a.id).unwrap();
    assert_eq!(fs::read(&file).unwrap(), before);
    assert_eq!(NotesError::AccessUnsafe.kind(), "access_unsafe");
}

#[test]
fn a_vault_that_cannot_open_says_so_and_never_panics() {
    let d = Data::new();
    fs::write(d.0.join("notes"), "a file where the folder goes").unwrap();
    let n = Notes::at(&d.0);
    assert!(n.vault().is_none());
    assert_eq!(n.list(false).unwrap_err(), NotesError::Unavailable);
    assert_eq!(n.search("x").unwrap_err().kind(), "notes_unavailable");
    assert_eq!(n.delete("n_00000000000000000000000000000000").unwrap_err(), NotesError::Unavailable);
}

#[test]
fn list_counts_bytes_and_reindex_picks_up_a_file_dropped_in() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let a = add(&n, "", "A", "x");
    let l = n.list(false).unwrap();
    assert_eq!((l.bytes, l.limit, l.truncated, l.access_unsafe), (a.size, 32 * 1024 * 1024, false, false));
    assert_eq!(l.bots, [BotInfo { agent: "default".into(), label: "Default".into() }]);
    let file = d.0.join("notes/n_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.md");
    fs::write(&file, "---\ntitle: \"Dropped\"\n---\nhi").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    // since the vault refreshes before every owner list, a plain list and a forced one both see the dropped file
    assert_eq!(n.list(false).unwrap().notes.len(), 2);
    let l = n.list(true).unwrap();
    assert_eq!(l.notes.len(), 2);
    assert!(l.notes.iter().all(|i| !i.shared && i.seen_by.is_empty()), "a dropped-in file is seen by no bot");
}

#[test]
fn errors_have_one_kind_each_and_no_text_of_the_note() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let key = "sk-proj-Abc123Def456Ghi789Jkl012Mno345";
    let e = n.create("", "T", &[], key).unwrap_err();
    assert_eq!(e.kind(), "note_secret_detected");
    assert!(!ErrorPayload::from(e).message.contains("sk-"));
    let a = add(&n, "", "A", "x");
    assert_eq!(n.create("", "a", &[], "").unwrap_err().kind(), "note_duplicate_title");
    assert_eq!(n.update(&a.id, "stale", "A", &[], "y").unwrap_err().kind(), "note_conflict");
    assert_eq!(n.create("", "", &[], "").unwrap_err().kind(), "note_invalid");
    assert_eq!(n.create("", "Big", &[], &"x".repeat(200_000)).unwrap_err().kind(), "note_too_big");
    assert_eq!(n.get("nope").unwrap_err().kind(), "note_not_found");
    let kinds = [VaultError::Unsafe, VaultError::Io].map(|e| NotesError::from(e).kind());
    assert_eq!(kinds, ["note_unsafe", "note_io"]);
}

#[test]
fn a_refused_note_names_its_field_and_nothing_that_was_typed() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let key = format!("ghp_{}", "Ab12".repeat(9));
    let sent = |e: NotesError| serde_json::to_value(ErrorPayload::from(e)).unwrap();
    let tag = [key.clone()];
    for (folder, title, tags, body, field) in
        [(key.as_str(), "T", &[][..], "", "folder"), ("", key.as_str(), &[][..], "", "title"), ("", "T", &tag[..], "", "tags"), ("", "T", &[][..], key.as_str(), "text")]
    {
        let p = sent(n.create(folder, title, tags, body).unwrap_err());
        assert_eq!((p["kind"].as_str(), p["why"].as_str()), (Some("note_secret_detected"), Some(field)), "{field}");
        assert!(!p.to_string().contains("ghp_"), "{p}");
    }
    let p = sent(n.create("a:b", "T", &[], "").unwrap_err());
    assert_eq!((p["kind"].as_str(), p["why"].as_str()), (Some("note_invalid"), Some("folder")));
    assert_eq!(sent(n.get("nope").unwrap_err())["why"], Value::Null);
}

#[test]
fn a_full_or_too_deep_folder_and_a_vault_still_being_read_each_have_their_own_kind_and_words() {
    let truncated = ErrorPayload::from(NotesError::from(VaultError::Truncated));
    assert_eq!(truncated.kind, "note_truncated");
    assert!(truncated.message.contains("too big") && truncated.message.contains("8 levels"), "{}", truncated.message);
    let indexing = ErrorPayload::from(NotesError::from(VaultError::Indexing));
    assert_eq!(indexing.kind, "note_indexing");
    assert!(indexing.message.contains("still being read"), "{}", indexing.message);
}

#[test]
fn the_list_of_a_vault_read_in_the_background_says_indexing_until_it_has_been_read() {
    let d = Data::new();
    add(&Notes::at(&d.0), "", "Plan", "x");
    let n = Notes::in_background(&d.0);
    let mut listing = None;
    for _ in 0..500 {
        match n.list(false) {
            Ok(l) => {
                listing = Some(l);
                break;
            }
            Err(e) => {
                assert_eq!(e.kind(), "note_indexing", "nothing else may come before the first read");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
    assert_eq!(listing.expect("read within five seconds").notes.len(), 1);
}

#[test]
fn update_keeps_the_note_id_shares_and_rules() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let a = add(&n, "work", "A", "x");
    n.share(&a.id, true).unwrap();
    n.access_set("default", SetKind::Note, &a.id, Setting::Always).unwrap();
    let b = n.update(&a.id, &a.rev, "A2", &["t".into()], "y [[Other]]").unwrap();
    assert_eq!((b.id.as_str(), b.title.as_str()), (a.id.as_str(), "A2"));
    let item = n.get(&a.id).unwrap();
    assert!(item.item.shared && item.item.seen_by.len() == 1 && item.body == "y [[Other]]");
    assert_eq!(n.search("A2").unwrap().len(), 1);
}

// ---- the commands, through Tauri's own IPC ----

struct App {
    app: tauri::App<MockRuntime>,
    webview: tauri::WebviewWindow<MockRuntime>,
    data: Data,
}

impl App {
    fn new() -> Self {
        let data = Data::new();
        let notes = Arc::new(Notes::at(&data.0));
        let app = crate::with_commands(mock_builder()).manage(notes).build(mock_context(noop_assets())).unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        Self { app, webview, data }
    }

    fn call(&self, cmd: &str, body: Value) -> Result<Value, Value> {
        let request = tauri::webview::InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: tauri::ipc::InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.into(),
        };
        tauri::test::get_ipc_response(&self.webview, request).map(|b| b.deserialize::<Value>().unwrap())
    }
}

#[test]
fn the_commands_exist_and_answer_in_the_shape_the_screen_reads() {
    let t = App::new();
    let made = t.call("note_create", json!({ "folder": "work", "title": "Plan", "tags": ["a"], "body": "see [[Other]]" })).unwrap();
    let id = made["id"].as_str().unwrap().to_owned();
    assert_eq!((made["folder"].as_str(), made["title"].as_str(), made["tags"].clone()), (Some("work"), Some("Plan"), json!(["a"])));
    let list = t.call("note_list", json!({})).unwrap();
    assert_eq!(list["bots"], json!([{ "agent": "default", "label": "Default" }]));
    assert_eq!((list["truncated"].clone(), list["accessUnsafe"].clone(), list["limit"].clone()), (json!(false), json!(false), json!(33_554_432)));
    let item = &list["notes"][0];
    assert_eq!((item["id"].as_str(), item["shared"].clone(), item["flagged"].clone(), item["seenBy"].clone()), (Some(id.as_str()), json!(false), json!(false), json!([])));
    let got = t.call("note_get", json!({ "id": id })).unwrap();
    assert_eq!(got["body"], "see [[Other]]");
    let upd = t.call("note_update", json!({ "id": id, "baseRev": got["rev"], "title": "Plan", "tags": [], "body": "new" })).unwrap();
    assert_ne!(upd["rev"], got["rev"]);
    assert_eq!(t.call("note_update", json!({ "id": id, "baseRev": got["rev"], "title": "Plan", "tags": [], "body": "x" })).unwrap_err()["kind"], "note_conflict");
    assert_eq!(t.call("note_search", json!({ "query": "new" })).unwrap()[0]["note"]["id"], id.as_str());
    assert_eq!(t.call("note_backlinks", json!({ "id": id })).unwrap(), json!({ "linked": [], "mentions": [] }));
    assert_eq!(t.call("note_share", json!({ "id": id, "shared": true })).unwrap()["shared"], true);
    t.call("access_set", json!({ "agent": "default", "kind": "folder", "target": "work", "level": "always" })).unwrap();
    let access = t.call("access_get", json!({})).unwrap();
    assert_eq!(access["rules"], json!([{ "agent": "default", "kind": "folder", "target": "work", "level": "always" }]));
    let preview = t.call("access_preview", json!({ "agent": "default" })).unwrap();
    assert_eq!(preview["always"][0]["id"], id.as_str());
    assert_eq!(preview["relevant"], json!([]));
    assert!(t.call("access_set", json!({ "agent": "default", "kind": "folder", "target": "work", "level": "sometimes" })).is_err());
    let deleted = t.call("note_delete", json!({ "id": id })).unwrap();
    assert!(deleted.get("body").is_none(), "the text stays on this side");
    // whatever else the screen sends is not written
    let restored = t.call("note_restore", json!({ "id": id, "body": "from the screen" })).unwrap();
    assert_ne!(restored["id"], id.as_str());
    assert_eq!(t.call("note_get", json!({ "id": restored["id"] })).unwrap()["body"], "new");
    assert_eq!(t.call("note_get", json!({ "id": id })).unwrap_err()["kind"], "note_not_found");
    assert!(t.app.try_state::<Arc<Notes>>().is_some());
    assert!(t.data.0.join("notes").is_dir());
}

#[test]
fn rows_lost_while_a_folder_could_not_be_seen_come_back_with_the_next_list() {
    let d = Data::new();
    let n = Notes::at(&d.0);
    let a = add(&n, "work", "Plan", "x");
    let (folder, away) = (d.0.join("notes").join("work"), d.0.join("work-away"));
    fs::rename(&folder, &away).unwrap();
    std::os::unix::fs::symlink(&away, &folder).unwrap();
    // an action that fails reads the folders again, so the list now leaves the note out
    assert!(n.get(&a.id).is_err());
    assert!(n.list(false).unwrap().notes.is_empty());
    fs::remove_file(&folder).unwrap();
    fs::rename(&away, &folder).unwrap();
    assert_eq!(n.list(false).unwrap().notes.len(), 1, "the folder is back: no Refresh needed");
}
