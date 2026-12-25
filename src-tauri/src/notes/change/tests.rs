use super::*;
use crate::bots::{Bot, Bots};
use crate::links::{Stores, collect, parse};
use crate::memory::Memory;
use crate::vault::Field;
use crate::vault::access::{Kind as RuleKind, Mode, Rule};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;

struct Lab {
    dir: PathBuf,
    notes: Notes,
    bots: Arc<Bots>,
    /// Two Codex bots and a Claude bot
    b: String,
    c: String,
    d: String,
}

impl Drop for Lab {
    fn drop(&mut self) {
        // a test may have taken write access away
        for p in [self.dir.clone(), self.dir.join("notes"), self.dir.join("notes/Work")] {
            let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o700));
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Lab {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("s34-change-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = fs::canonicalize(dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let bots = Arc::new(Bots::at(&dir));
        let bot = |name: &str, engine: Option<&str>| bots.add(&Bot { name: name.into(), role: "Tag".into(), color: 2, engine: engine.map(str::to_owned), ..Bot::default_bot() }).unwrap().id;
        let (b, c, d) = (bot("Bbot", None), bot("Cbot", None), bot("Dbot", Some("claude")));
        Self { notes: Notes::at(&dir), dir, bots, b, c, d }
    }

    fn note(&self, folder: &str, title: &str, body: &str, agents: &[&str]) -> String {
        let id = self.notes.create(folder, title, &[], body).unwrap().id;
        self.edit_access(|a| {
            for agent in agents {
                a.rules.push(Rule { subject: format!("agent:{agent}"), kind: RuleKind::Note, target: id.clone(), mode: Mode::Read, level: Level::Relevant });
            }
        });
        id
    }

    fn edit_access(&self, change: impl FnOnce(&mut Access)) {
        let mut access = self.notes.access.lock().unwrap();
        change(&mut access);
        access.save(&self.dir).unwrap();
    }

    fn entries(&self, id: &str) -> Entries {
        self.notes.access().entries(id)
    }

    /// What is on disk for `id` in `folder`
    fn file(&self, folder: &str, id: &str) -> Option<Vec<u8>> {
        fs::read(self.dir.join("notes").join(folder).join(format!("{id}.md"))).ok()
    }

    /// Every file of the vault, by path
    fn disk(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &std::path::Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for e in fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.file_name().unwrap() != ".lock" {
                    out.insert(p.clone(), fs::read(&p).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.dir.join("notes"), &mut out);
        out
    }

    fn run(&self) -> Run {
        let owner = Memory::at(&self.dir).with_bots(self.bots.clone());
        collect(&Stores { owner: &owner, model: None, vault: self.notes.vault.as_deref(), bots: &self.bots, app_data: &self.dir }, "codex")
    }
}

fn of(run: &Run, id: &str) -> String {
    let holds = |i: &&crate::links::Item| matches!(&i.source, Source::Note { id: n, .. } if n == id);
    run.items.iter().find(holds).expect("the note was read").reference.clone()
}

fn card(run: &Run, kind: Kind, a: &str, b: &str) -> Card {
    Card { kind, refs: vec![of(run, a), of(run, b)], why: "same".into(), draft: None, tagged: true }
}

fn keep(run: &Run, id: &str) -> Ask {
    Ask::Keep { keep: of(run, id) }
}

fn edit(start: &Start, text: &str, keep_access: Option<bool>) -> Ask {
    Ask::Edit { kept: start.kept.clone(), text: text.into(), keep_access }
}

fn names(readers: &[Reader]) -> Vec<String> {
    readers.iter().map(|r| format!("{} ({})", r.name, r.engine)).collect()
}

/// Longer than what a run sends
fn long(end: &str) -> String {
    format!("{}{end}\n", "word ".repeat(400))
}

#[test]
fn keep_shows_the_whole_text_names_who_loses_it_and_undo_gives_everything_back() {
    let lab = Lab::new();
    let kept = lab.note("Work", "Plan", &long("keep-end"), &[&lab.b]);
    let gone = lab.note("Work", "Plan two", &long("gone-end"), &[&lab.c]);
    let other = lab.note("", "Index", "see [[Plan two]]\n", &[]);
    lab.edit_access(|a| {
        a.shared.insert(gone.clone());
        a.labels.insert(gone.clone(), vec!["x".into()]);
        a.engines.insert(gone.clone(), vec!["codex".into()]);
        a.chat_narrow.insert("chat".into(), vec![gone.clone(), kept.clone(), other.clone()]);
    });
    let run = lab.run();
    let card = card(&run, Kind::Conflict, &kept, &gone);
    let (files, access) = (lab.disk(), lab.notes.access());

    let view = lab.notes.view(&run, &card, &keep(&run, &kept)).unwrap();
    assert!(view.gone.text.ends_with("gone-end\n"), "the whole text, past what the run sent");
    assert_eq!(view.gone.folder, "Work");
    assert_eq!(names(&view.lost), ["Cbot (codex)"]);
    assert_eq!(names(&view.gone.seen_by), ["Cbot (codex)"]);
    assert!(view.gained.is_empty() && !view.unshare && view.text.is_none());
    assert_eq!(view.links, Some(1));
    assert_eq!((lab.disk(), lab.notes.access()), (files.clone(), access.clone()), "a view writes nothing");

    let kept_bytes = lab.file("Work", &kept).unwrap();
    let mut step = lab.notes.apply(&run, &card, &keep(&run, &kept), &view, &[]).unwrap();
    assert_eq!(lab.file("Work", &gone), None);
    assert_eq!(lab.file("Work", &kept).unwrap(), kept_bytes);
    assert_eq!(lab.entries(&kept), access.entries(&kept), "the kept note's access is as it was");
    assert_eq!(lab.entries(&gone), closed(&access.entries(&gone)));
    assert_eq!(lab.disk().len(), 2, "nothing is left aside");
    assert!(lab.notes.get(&gone).is_err());

    lab.notes.undo(&mut step, &[]).unwrap();
    assert_eq!(lab.disk(), files);
    assert_eq!(lab.entries(&gone), access.entries(&gone));
    assert_eq!(lab.entries(&kept), access.entries(&kept));
    assert_eq!(lab.notes.get(&gone).unwrap().item.summary.folder, "Work");
    lab.notes.undo(&mut step, &[]).unwrap(); // done: nothing more happens
    assert_eq!(lab.disk(), files);
}

#[test]
fn nothing_is_written_when_a_note_changed_moved_or_was_shared_again() {
    let changes: [(&str, fn(&Lab, &str)); 6] = [
        ("text past what was sent", |lab, id| {
            let path = lab.dir.join("notes").join(format!("{id}.md"));
            let text = fs::read_to_string(&path).unwrap();
            fs::write(path, text.replace("gone-end", "gone-new")).unwrap();
        }),
        ("moved", |lab, id| {
            fs::create_dir(lab.dir.join("notes/Work")).unwrap();
            fs::rename(lab.dir.join("notes").join(format!("{id}.md")), lab.dir.join("notes/Work").join(format!("{id}.md"))).unwrap();
        }),
        ("shared", |lab, id| lab.edit_access(|a| drop(a.shared.insert(id.to_owned())))),
        ("another bot", |lab, id| lab.edit_access(|a| a.rules.push(Rule { subject: format!("agent:{}", lab.c), kind: RuleKind::Note, target: id.into(), mode: Mode::Read, level: Level::Always }))),
        ("engine limit", |lab, id| lab.edit_access(|a| drop(a.engines.insert(id.to_owned(), vec![])))),
        ("deleted", |lab, id| drop(lab.notes.delete(id).unwrap())),
    ];
    for (what, change) in changes {
        // the note that would go, and then the one that would be kept
        for target in 0..2 {
            let lab = Lab::new();
            let kept = lab.note("", "Plan", &long("gone-end"), &[&lab.b]);
            let gone = lab.note("", "Plan two", &long("gone-end"), &[&lab.b]);
            let run = lab.run();
            let card = card(&run, Kind::Duplicate, &kept, &gone);
            let view = lab.notes.view(&run, &card, &keep(&run, &kept)).unwrap();
            change(&lab, [&gone, &kept][target]);
            let (files, access) = (lab.disk(), lab.notes.access());
            assert_eq!(lab.notes.view(&run, &card, &keep(&run, &kept)), Err(ChangeError::Changed), "{what} {target}");
            assert_eq!(lab.notes.apply(&run, &card, &keep(&run, &kept), &view, &[]).err(), Some(ChangeError::Changed), "{what} {target}");
            assert_eq!((lab.disk(), lab.notes.access()), (files, access), "{what} {target}");
        }
    }
}

#[test]
fn a_change_of_who_reads_shows_the_view_again() {
    let lab = Lab::new();
    let kept = lab.note("Work", "Plan", "a\n", &[&lab.b]);
    let gone = lab.note("Work", "Plan two", "b\n", &[&lab.b]);
    lab.edit_access(|a| a.shared.extend([kept.clone(), gone.clone()]));
    let run = lab.run();
    let card = card(&run, Kind::Duplicate, &kept, &gone);
    let shown = lab.notes.view(&run, &card, &keep(&run, &kept)).unwrap();
    // a rule of the category says nothing about either note, but changes who reads them
    lab.notes.access_set(&lab.c, crate::notes::SetKind::Folder, "Work", crate::notes::Setting::Relevant).unwrap();
    let files = lab.disk();
    let Err(ChangeError::Again(view)) = lab.notes.apply(&run, &card, &keep(&run, &kept), &shown, &[]) else { panic!("expected the view again") };
    assert_eq!(names(&view.gone.seen_by), ["Bbot (codex)", "Cbot (codex)"]);
    assert_eq!(lab.disk(), files);
    assert!(lab.notes.apply(&run, &card, &keep(&run, &kept), &view, &[]).is_ok());
}

#[test]
fn edit_that_would_widen_is_not_shared_unless_the_owner_keeps_the_access() {
    for choice in [None, Some(true)] {
        let lab = Lab::new();
        let kept = lab.note("", "Plan", "kept\n", &[&lab.b]);
        let gone = lab.note("", "Plan two", "gone\n", &[&lab.c, DEFAULT_AGENT]);
        lab.edit_access(|a| {
            // the other has more readers, so the first is kept
            a.shared.insert(kept.clone());
        });
        let run = lab.run();
        let card = card(&run, Kind::Duplicate, &kept, &gone);
        let start = lab.notes.edit_start(&run, &card).unwrap();
        assert_eq!((start.kept.clone(), start.into.text.as_str(), start.from.text.as_str(), start.widens), (of(&run, &kept), "kept\n", "gone\n", true));
        let ask = edit(&start, "kept and gone\n", choice);
        let view = lab.notes.view(&run, &card, &ask).unwrap();
        let (files, access) = (lab.disk(), lab.notes.access());
        let everyone = ["Default (codex)", "Default (claude)", "Cbot (codex)"];
        if choice.is_none() {
            assert!(view.unshare && view.gained.is_empty());
            assert_eq!(names(&view.lost), everyone, "nobody reads the combined note");
        } else {
            assert!(!view.unshare);
            assert_eq!(names(&view.gained), ["Bbot (codex)"]);
            assert_eq!(names(&view.lost), everyone);
        }
        let mut step = lab.notes.apply(&run, &card, &ask, &view, &[]).unwrap();
        assert_eq!(lab.notes.get(&kept).unwrap().body, "kept and gone\n");
        assert_eq!(lab.file("", &gone), None);
        let item = lab.notes.get(&kept).unwrap().item;
        if choice.is_none() {
            assert!(!item.shared && item.seen_by.is_empty(), "the Notes page shows the real access");
        } else {
            assert!(item.shared && item.seen_by.len() == 1);
        }
        lab.notes.undo(&mut step, &[]).unwrap();
        assert_eq!((lab.disk(), lab.entries(&kept), lab.entries(&gone)), (files, access.entries(&kept), access.entries(&gone)));
    }
}

#[test]
fn a_bot_that_gets_more_of_the_new_text_is_named_as_newly_reading_it() {
    let lab = Lab::new();
    let kept = lab.note("", "Plan", "kept\n", &[&lab.b]);
    let gone = lab.note("", "Plan two", "gone\n", &[&lab.b, &lab.c]);
    lab.edit_access(|a| a.rules.iter_mut().filter(|r| r.target == kept).for_each(|r| r.level = Level::Always));
    let run = lab.run();
    let card = card(&run, Kind::Duplicate, &kept, &gone);
    let start = lab.notes.edit_start(&run, &card).unwrap();
    let view = lab.notes.view(&run, &card, &edit(&start, "kept and gone\n", Some(true))).unwrap();
    for gained in [&start.gained, &view.gained] {
        assert_eq!(names(gained), ["Bbot (codex)"]);
        assert_eq!(gained[0].level, Some(Level::Always));
    }
}

#[test]
fn edit_keeps_only_what_both_engine_limits_and_both_narrowings_allow() {
    // the last pair has no engine in common: an empty list, not none
    for (one, two, combined) in [
        (None, None, None),
        (Some(vec!["codex"]), None, Some(vec!["codex"])),
        (None, Some(vec!["codex"]), Some(vec!["codex"])),
        (Some(vec!["codex", "claude"]), Some(vec!["codex"]), Some(vec!["codex"])),
        (Some(vec!["codex"]), Some(vec!["claude"]), Some(vec![])),
    ] {
        let lab = Lab::new();
        let owned = |l: &Option<Vec<&str>>| l.as_ref().map(|v| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        let first = lab.note("", "Plan", "one\n", &[DEFAULT_AGENT]);
        let second = lab.note("", "Plan two", "two\n", &[DEFAULT_AGENT]);
        lab.edit_access(|a| {
            // a Claude-only note is not read by a Codex run unless its limit lets Codex in
            for (id, limit) in [(&first, &one), (&second, &two)] {
                if let Some(limit) = owned(limit) {
                    a.engines.insert(id.clone(), limit);
                }
            }
            a.chat_narrow.insert("both".into(), vec![first.clone(), second.clone()]);
            a.chat_narrow.insert("first".into(), vec![first.clone()]);
            a.chat_narrow.insert("second".into(), vec![second.clone()]);
        });
        let mut run = lab.run();
        if two.as_ref().is_some_and(|l| l == &["claude"]) {
            // the Codex run cannot read the second: take it from a Claude run
            let owner = Memory::at(&lab.dir);
            run = collect(&Stores { owner: &owner, model: None, vault: lab.notes.vault.as_deref(), bots: &lab.bots, app_data: &lab.dir }, "claude");
            let codex = lab.run();
            let mut item = codex.items.iter().find(|i| matches!(&i.source, Source::Note { id, .. } if *id == first)).unwrap().clone();
            item.reference = "i9".into();
            run.items.push(item);
        }
        let card = card(&run, Kind::Duplicate, &first, &second);
        let start = lab.notes.edit_start(&run, &card).unwrap();
        let ask = edit(&start, "both\n", Some(true));
        let view = lab.notes.view(&run, &card, &ask).unwrap();
        let (kept, gone) = (view.kept.id.clone(), view.gone.id.clone());
        let access = lab.notes.access();
        let mut step = lab.notes.apply(&run, &card, &ask, &view, &[]).unwrap();
        assert_eq!(lab.entries(&kept).engines, owned(&combined), "{one:?} {two:?}");
        assert_eq!(lab.entries(&gone).engines, access.entries(&gone).engines, "the removed id keeps its limit");
        let narrowed = lab.notes.access().chat_narrow;
        assert_eq!(narrowed["both"], vec![kept.clone()]);
        assert!(narrowed[if kept == first { "first" } else { "second" }].is_empty(), "a chat without both loses the kept note");
        if combined == Some(vec![]) {
            assert!(view.kept.seen_by.len() == 1 && view.gained.is_empty());
            assert!(!names(&view.lost).is_empty());
        }
        lab.notes.undo(&mut step, &[]).unwrap();
        assert_eq!((lab.entries(&kept), lab.entries(&gone)), (access.entries(&kept), access.entries(&gone)));
    }
}

#[test]
fn only_a_card_of_two_notes_changes_notes_and_never_with_a_suggested_text() {
    let lab = Lab::new();
    let a = lab.note("", "Plan", "a\n", &[DEFAULT_AGENT]);
    let b = lab.note("", "Plan two", "b\n", &[DEFAULT_AGENT]);
    lab.note("", "Private", "third-note-marker\n", &[&lab.d]);
    let run = lab.run();
    let reply = serde_json::json!({ "links": [{ "type": "duplicate", "refs": [of(&run, &a), of(&run, &b)], "why": "same", "draft": "third-note-marker" }] });
    let parsed = parse(&reply.to_string(), &run).unwrap();
    assert_eq!(parsed[0].draft, None);
    for kind in [Kind::Related, Kind::Idea, Kind::Stale] {
        assert_eq!(lab.notes.view(&run, &card(&run, kind, &a, &b), &keep(&run, &a)), Err(ChangeError::NotAllowed), "{kind:?}");
    }
    let conflict = card(&run, Kind::Conflict, &a, &b);
    assert_eq!(lab.notes.edit_start(&run, &conflict), Err(ChangeError::NotAllowed));
    let same = card(&run, Kind::Duplicate, &a, &a);
    assert_eq!(lab.notes.view(&run, &same, &keep(&run, &a)), Err(ChangeError::NotAllowed));
    // a text the Notes page would refuse is refused here, before anything is written
    let duplicate = card(&run, Kind::Duplicate, &a, &b);
    let start = lab.notes.edit_start(&run, &duplicate).unwrap();
    let files = lab.disk();
    let refused = lab.notes.view(&run, &duplicate, &edit(&start, "bad\u{7}\n", None));
    assert!(matches!(refused, Err(ChangeError::Vault(VaultError::Invalid(_)))));
    assert_eq!(lab.disk(), files);
}

#[test]
fn a_note_open_with_an_unsaved_edit_is_left_alone() {
    let lab = Lab::new();
    let a = lab.note("", "Plan", "a\n", &[DEFAULT_AGENT]);
    let b = lab.note("", "Plan two", "b\n", &[DEFAULT_AGENT]);
    let run = lab.run();
    let card = card(&run, Kind::Duplicate, &a, &b);
    let view = lab.notes.view(&run, &card, &keep(&run, &a)).unwrap();
    let files = lab.disk();
    for open in [&a, &b] {
        assert_eq!(lab.notes.apply(&run, &card, &keep(&run, &a), &view, std::slice::from_ref(open)).err(), Some(ChangeError::Unsaved));
        assert_eq!(lab.disk(), files);
    }
    let mut step = lab.notes.apply(&run, &card, &keep(&run, &a), &view, &[]).unwrap();
    assert_eq!(lab.notes.undo(&mut step, std::slice::from_ref(&a)), Err(ChangeError::Unsaved));
    assert_eq!(lab.disk().len(), 1);
}

#[test]
fn undo_writes_nothing_over_what_happened_since() {
    let since: [(ChangeError, fn(&Lab, &str, &str)); 5] = [
        (ChangeError::Changed, |lab, kept, _| {
            let rev = lab.notes.get(kept).unwrap().item.summary.rev;
            lab.notes.update(kept, &rev, "Plan", &[], "edited since\n").unwrap();
        }),
        (ChangeError::Changed, |lab, kept, _| drop(lab.notes.share(kept, true).unwrap())),
        (ChangeError::Changed, |lab, kept, _| drop(lab.notes.delete(kept).unwrap())),
        (ChangeError::IdTaken, |lab, _, gone| fs::write(lab.dir.join("notes").join(format!("{gone}.md")), "---\ntitle: \"Other\"\n---\nput back by hand\n").unwrap()),
        (ChangeError::TitleTaken, |lab, _, _| drop(lab.notes.create("", "plan TWO", &[], "new\n").unwrap())),
    ];
    for (expected, happen) in since {
        let lab = Lab::new();
        let kept = lab.note("", "Plan", "a\n", &[DEFAULT_AGENT]);
        let gone = lab.note("", "Plan two", "b\n", &[DEFAULT_AGENT]);
        let run = lab.run();
        let card = card(&run, Kind::Duplicate, &kept, &gone);
        let view = lab.notes.view(&run, &card, &keep(&run, &kept)).unwrap();
        let mut step = lab.notes.apply(&run, &card, &keep(&run, &kept), &view, &[]).unwrap();
        happen(&lab, &kept, &gone);
        lab.notes.vault.as_ref().unwrap().reindex().unwrap();
        let (files, access) = (lab.disk(), lab.notes.access());
        assert_eq!(lab.notes.undo(&mut step, &[]), Err(expected));
        assert_eq!((lab.disk(), lab.notes.access()), (files, access));
    }
}

#[test]
fn a_title_already_shared_and_a_bot_removed_since_do_not_stop_undo() {
    let lab = Lab::new();
    let kept = lab.note("", "Plan", "a\n", &[DEFAULT_AGENT]);
    let gone = lab.note("", "Plan two", "b\n", &[DEFAULT_AGENT, &lab.c]);
    // a second note with that title, made outside the app before the change
    let twin = "n_0123456789abcdef0123456789abcdef";
    fs::write(lab.dir.join("notes").join(format!("{twin}.md")), "---\ntitle: \"Plan two\"\n---\ntwin\n").unwrap();
    let run = lab.run();
    let card = card(&run, Kind::Conflict, &kept, &gone);
    let view = lab.notes.view(&run, &card, &keep(&run, &kept)).unwrap();
    assert_eq!(view.links, None, "two notes with one title: cannot count");
    let mut step = lab.notes.apply(&run, &card, &keep(&run, &kept), &view, &[]).unwrap();
    lab.bots.mark_deleting(&lab.c).unwrap();
    lab.notes.forget_bot(&lab.c).unwrap();
    lab.notes.undo(&mut step, &[]).unwrap();
    assert_eq!(lab.entries(&gone).rules.iter().map(|r| r.subject.as_str()).collect::<Vec<_>>(), ["agent:default"]);
}

#[test]
fn a_failed_step_leaves_access_narrow_and_no_text_lost() {
    let mode = |p: &std::path::Path, m: u32| fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
    let lab = Lab::new();
    let kept = lab.note("", "Plan", "kept\n", &[&lab.b]);
    let gone = lab.note("Work", "Plan two", "gone\n", &[&lab.c, DEFAULT_AGENT]);
    let run = lab.run();
    let card = card(&run, Kind::Duplicate, &kept, &gone);
    let start = lab.notes.edit_start(&run, &card).unwrap();
    let ask = edit(&start, "kept and gone\n", Some(true));
    let view = lab.notes.view(&run, &card, &ask).unwrap();
    assert_eq!(view.gone.id, gone);
    let (files, access) = (lab.disk(), lab.notes.access());
    let (app, root, work) = (lab.dir.clone(), lab.dir.join("notes"), lab.dir.join("notes/Work"));

    // the access file cannot be saved: nothing is written
    mode(&app, 0o500);
    assert_eq!(lab.notes.apply(&run, &card, &ask, &view, &[]).err(), Some(ChangeError::Access));
    mode(&app, 0o700);
    assert_eq!((lab.disk(), lab.notes.access()), (files.clone(), access.clone()));

    // the kept note's file cannot be moved after the other one was: both are back as they were
    mode(&root, 0o500);
    assert!(lab.notes.apply(&run, &card, &ask, &view, &[]).is_err());
    mode(&root, 0o700);
    assert_eq!((lab.disk(), lab.notes.access()), (files.clone(), access.clone()));

    let mut step = lab.notes.apply(&run, &card, &ask, &view, &[]).unwrap();
    let (after, narrow) = (lab.disk(), lab.notes.access());
    // Undo step 1: the removed note cannot be made again
    mode(&work, 0o500);
    assert!(lab.notes.undo(&mut step, &[]).is_err());
    mode(&work, 0o700);
    assert_eq!((lab.disk(), lab.notes.access()), (after, narrow.clone()));
    // step 2: the kept note's old text cannot be put back
    mode(&root, 0o500);
    assert!(lab.notes.undo(&mut step, &[]).is_err());
    mode(&root, 0o700);
    assert_eq!(lab.file("Work", &gone).unwrap(), files[&work.join(format!("{gone}.md"))]);
    assert_eq!(lab.notes.get(&kept).unwrap().body, "kept and gone\n");
    assert_eq!(lab.notes.access(), narrow);
    // step 3: the access cannot be saved
    mode(&app, 0o500);
    assert_eq!(lab.notes.undo(&mut step, &[]), Err(ChangeError::Access));
    mode(&app, 0o700);
    assert_eq!(lab.disk(), files);
    assert_eq!(lab.notes.access(), narrow);
    // and it goes on: what Undo made itself does not block it
    lab.notes.undo(&mut step, &[]).unwrap();
    assert_eq!((lab.disk(), lab.entries(&kept), lab.entries(&gone)), (files, access.entries(&kept), access.entries(&gone)));
}

#[test]
fn a_save_that_reports_failure_after_writing_never_gives_the_new_text_the_old_access() {
    let lab = Lab::new();
    let kept = lab.note("", "Plan", "kept\n", &[&lab.b]);
    let gone = lab.note("", "Plan two", "gone\n", &[&lab.c, DEFAULT_AGENT]);
    lab.edit_access(|a| {
        a.shared.insert(kept.clone());
    });
    let run = lab.run();
    let card = card(&run, Kind::Duplicate, &kept, &gone);
    let start = lab.notes.edit_start(&run, &card).unwrap();
    let ask = edit(&start, "kept and gone\n", None);
    let view = lab.notes.view(&run, &card, &ask).unwrap();
    let lost = &lab.notes.vault.as_ref().unwrap().lost_sync;

    lost.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(lab.notes.apply(&run, &card, &ask, &view, &[]).err(), Some(ChangeError::BothKept));
    lost.store(false, std::sync::atomic::Ordering::Relaxed);
    // the combined text is under the kept id, and no more readable than the change asked for
    assert_eq!(lab.notes.get(&kept).unwrap().body, "kept and gone\n");
    let listed = lab.notes.list(true).unwrap().notes;
    assert_eq!(listed.len(), 3, "the combined text and both old ones");
    for n in &listed {
        assert!(!n.shared && n.seen_by.is_empty(), "{}", n.summary.id);
    }
}

#[test]
fn undo_goes_on_over_the_file_it_made_when_the_save_reported_a_failure() {
    let lab = Lab::new();
    let kept = lab.note("", "Plan", "kept\n", &[DEFAULT_AGENT]);
    let gone = lab.note("Work", "Plan two", "gone\n", &[DEFAULT_AGENT]);
    let run = lab.run();
    let card = card(&run, Kind::Duplicate, &kept, &gone);
    let (files, access) = (lab.disk(), lab.notes.access());
    let view = lab.notes.view(&run, &card, &keep(&run, &kept)).unwrap();
    let mut step = lab.notes.apply(&run, &card, &keep(&run, &kept), &view, &[]).unwrap();
    let lost = &lab.notes.vault.as_ref().unwrap().lost_sync;
    lost.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(lab.notes.undo(&mut step, &[]), Err(ChangeError::Vault(VaultError::Io)));
    lost.store(false, std::sync::atomic::Ordering::Relaxed);
    lab.notes.undo(&mut step, &[]).unwrap();
    assert_eq!((lab.disk(), lab.entries(&kept), lab.entries(&gone)), (files, access.entries(&kept), access.entries(&gone)));
}

#[test]
fn a_file_stays_aside_while_a_folder_cannot_be_listed() {
    let lab = Lab::new();
    let id = lab.note("", "Plan", "a\n", &[DEFAULT_AGENT]);
    lab.note("Work", "Other", "b\n", &[]);
    let (root, work) = (lab.dir.join("notes"), lab.dir.join("notes/Work"));
    fs::rename(root.join(format!("{id}.md")), root.join(aside(&id))).unwrap();
    fs::set_permissions(&work, fs::Permissions::from_mode(0o000)).unwrap();
    Notes::at(&lab.dir);
    assert!(root.join(aside(&id)).exists(), "the id may be taken in the folder that was not listed");
    fs::set_permissions(&work, fs::Permissions::from_mode(0o700)).unwrap();
    Notes::at(&lab.dir);
    assert!(root.join(format!("{id}.md")).exists());
}

/// The name a change gives a file it moved aside
fn aside(id: &str) -> String {
    format!(".links-aside-{id}-00000000000000000000000000000000")
}

#[test]
fn a_file_left_aside_comes_back_not_shared_and_replaces_nothing() {
    for new_file in [false, true] {
        let lab = Lab::new();
        let id = lab.note("Work", "Plan", "old\n", &[DEFAULT_AGENT]);
        lab.edit_access(|a| {
            a.shared.insert(id.clone());
            a.engines.insert(id.clone(), vec!["codex".into()]);
        });
        let work = lab.dir.join("notes/Work");
        let old = lab.file("Work", &id).unwrap();
        fs::rename(work.join(format!("{id}.md")), work.join(aside(&id))).unwrap();
        if new_file {
            fs::write(work.join(format!("{id}.md")), "---\ntitle: \"Plan\"\n---\nnew\n").unwrap();
        }
        let notes = Notes::at(&lab.dir);
        let listed = notes.list(true).unwrap().notes;
        assert_eq!(listed.len(), 1 + usize::from(new_file));
        let back = listed.iter().find(|n| notes.get(&n.summary.id).unwrap().body == "old\n").unwrap();
        assert_eq!(back.summary.id == id, !new_file);
        assert_eq!(fs::read(work.join(format!("{}.md", back.summary.id))).unwrap(), old);
        assert!(!back.shared && back.seen_by.is_empty());
        assert_eq!(notes.access().engines[&back.summary.id], vec!["codex".to_owned()], "the engine limit goes with it");
        if new_file {
            assert_eq!(fs::read_to_string(work.join(format!("{id}.md"))).unwrap(), "---\ntitle: \"Plan\"\n---\nnew\n");
        }
        assert!(!work.join(aside(&id)).exists());
    }
}

#[test]
fn only_a_plain_file_that_was_set_aside_is_brought_back_and_only_with_a_readable_access_file() {
    let lab = Lab::new();
    let id = lab.note("", "Plan", "a\n", &[DEFAULT_AGENT]);
    let root = lab.dir.join("notes");
    let outside = lab.dir.join("outside");
    fs::write(&outside, "---\ntitle: \"Outside\"\n---\nx\n").unwrap();
    let link = "n_0123456789abcdef0123456789abcdef";
    std::os::unix::fs::symlink(&outside, root.join(aside(link))).unwrap();
    fs::write(root.join(".links-aside-not-a-note"), "x").unwrap();
    fs::write(root.join(".other"), "x").unwrap();
    fs::rename(root.join(format!("{id}.md")), root.join(aside(&id))).unwrap();

    let good = fs::read(lab.dir.join("access.json")).unwrap();
    fs::write(lab.dir.join("access.json"), "{").unwrap();
    Notes::at(&lab.dir);
    assert!(root.join(aside(&id)).exists(), "it stays as it is until the access file can be read");

    fs::write(lab.dir.join("access.json"), good).unwrap();
    let notes = Notes::at(&lab.dir);
    assert_eq!(notes.list(true).unwrap().notes.len(), 1);
    assert!(notes.access().entries(&id).rules.is_empty());
    assert!(root.join(aside(link)).symlink_metadata().is_ok() && root.join(".links-aside-not-a-note").exists() && root.join(".other").exists());
}

#[test]
fn a_file_that_does_not_match_goes_back_and_no_name_is_taken_from_another_file() {
    let lab = Lab::new();
    let id = lab.note("", "Plan", "a\n", &[DEFAULT_AGENT]);
    let vault = lab.notes.vault.clone().unwrap();
    let path = lab.dir.join("notes").join(format!("{id}.md"));
    let files = lab.disk();
    let mut w = vault.writer().unwrap();
    let rev = w.read(&id).unwrap().rev;
    // saved by another program since it was read
    fs::write(&path, "---\ntitle: \"Plan\"\n---\nsaved just now\n").unwrap();
    let moved = w.set_aside(&id).unwrap();
    assert!(!moved.is(&rev) && !path.exists());
    assert!(w.put_back(&moved));
    assert_eq!(fs::read_to_string(&path).unwrap(), "---\ntitle: \"Plan\"\n---\nsaved just now\n");
    fs::write(&path, &files[&path]).unwrap();

    // a new file takes the name while the old one is aside
    let moved = w.set_aside(&id).unwrap();
    assert!(moved.is(&rev));
    fs::write(&path, "---\ntitle: \"Plan\"\n---\nnew\n").unwrap();
    assert!(!w.put_back(&moved));
    assert_eq!(w.create(&id, &[], b"---\ntitle: \"Plan\"\n---\nmine\n"), Err(VaultError::Conflict));
    assert_eq!(fs::read_to_string(&path).unwrap(), "---\ntitle: \"Plan\"\n---\nnew\n");
    let mut access = lab.notes.access.lock().unwrap();
    assert_eq!(lab.notes.recover(&mut w, &mut access), 1);
    let now = lab.disk();
    assert_eq!(now.len(), 2, "both are kept");
    assert!(now.values().any(|b| *b == files[&path]));
}

fn mode(path: &std::path::Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Another program saves `text` into the note right before a change moves its file aside; gives the file it saves
fn save_before_move(lab: &Lab, id: &str, text: &str) -> Vec<u8> {
    let bytes = format!("---\ntitle: \"Plan\"\n---\n{text}\n").into_bytes();
    *lab.notes.vault.as_ref().unwrap().saved_before_aside.lock().unwrap() = Some((id.to_owned(), bytes.clone()));
    bytes
}

/// An "Edit…" of two notes that is ready to apply: "Plan" is kept (fewer bots see it), "Plan two" in `folder` goes
struct Ready {
    lab: Lab,
    run: Run,
    card: Card,
    ask: Ask,
    view: View,
    kept: String,
    gone: String,
}

fn ready(folder: &str) -> Ready {
    let lab = Lab::new();
    let kept = lab.note("", "Plan", "kept\n", &[DEFAULT_AGENT]);
    let gone = lab.note(folder, "Plan two", "gone\n", &[DEFAULT_AGENT, &lab.c]);
    let run = lab.run();
    let card = card(&run, Kind::Duplicate, &kept, &gone);
    let start = lab.notes.edit_start(&run, &card).unwrap();
    let ask = edit(&start, "kept and gone\n", Some(true));
    let view = lab.notes.view(&run, &card, &ask).unwrap();
    assert_eq!((&view.kept.id, &view.gone.id), (&kept, &gone));
    Ready { lab, run, card, ask, view, kept, gone }
}

impl Ready {
    fn apply(&self) -> Result<NoteStep, ChangeError> {
        self.lab.notes.apply(&self.run, &self.card, &self.ask, &self.view, &[])
    }

    fn state(&self) -> (BTreeMap<PathBuf, Vec<u8>>, Access) {
        (self.lab.disk(), self.lab.notes.access())
    }
}

#[test]
fn a_save_by_another_program_between_reading_and_moving_a_file_stops_the_change() {
    for which in ["the note that goes", "the kept note"] {
        let r = ready("");
        let id = if which == "the kept note" { &r.kept } else { &r.gone };
        let (mut files, access) = r.state();
        let saved = save_before_move(&r.lab, id, "saved just now");
        assert_eq!(r.apply().err(), Some(ChangeError::Changed), "{which}");
        files.insert(r.lab.dir.join("notes").join(format!("{id}.md")), saved);
        assert_eq!(r.state(), (files, access), "{which}");
    }
}

#[test]
fn undo_stops_when_another_program_saves_the_kept_note_between_reading_and_moving_it() {
    let r = ready("");
    let mut step = r.apply().unwrap();
    let narrow = r.lab.notes.access();
    let saved = save_before_move(&r.lab, &r.kept, "saved just now");
    assert_eq!(r.lab.notes.undo(&mut step, &[]), Err(ChangeError::Changed));
    assert_eq!(r.lab.file("", &r.kept), Some(saved));
    assert_eq!(r.lab.disk().len(), 2, "the removed note is back and nothing is left aside");
    assert_eq!(r.lab.notes.access(), narrow);
}

#[test]
fn an_undo_that_stopped_half_way_does_not_go_on_once_the_restored_note_changed() {
    let changes: [(&str, fn(&Lab, &str)); 2] = [
        ("edited", |lab, id| {
            let rev = lab.notes.get(id).unwrap().item.summary.rev;
            lab.notes.update(id, &rev, "Plan two", &[], "edited since\n").unwrap();
        }),
        ("shared", |lab, id| drop(lab.notes.share(id, true).unwrap())),
    ];
    for (what, change) in changes {
        let r = ready("Work");
        let mut step = r.apply().unwrap();
        // the removed note comes back, the kept note's old text cannot
        let root = r.lab.dir.join("notes");
        mode(&root, 0o500);
        assert!(r.lab.notes.undo(&mut step, &[]).is_err());
        mode(&root, 0o700);
        assert!(r.lab.file("Work", &r.gone).is_some(), "{what}");
        change(&r.lab, &r.gone);
        let before = r.state();
        assert_eq!(r.lab.notes.undo(&mut step, &[]), Err(ChangeError::Changed), "{what}");
        assert_eq!(r.state(), before, "{what}");
    }
}

#[test]
fn undo_goes_on_only_over_the_very_file_it_wrote() {
    let changes: [(&str, fn(&Lab, &str)); 2] = [
        ("other text", |lab, id| fs::write(lab.dir.join("notes/Work").join(format!("{id}.md")), "---\ntitle: \"Plan two\"\n---\nother\n").unwrap()),
        ("moved", |lab, id| fs::rename(lab.dir.join("notes/Work").join(format!("{id}.md")), lab.dir.join("notes").join(format!("{id}.md"))).unwrap()),
    ];
    for (what, change) in changes {
        let lab = Lab::new();
        let kept = lab.note("", "Plan", "kept\n", &[DEFAULT_AGENT]);
        let gone = lab.note("Work", "Plan two", "gone\n", &[DEFAULT_AGENT]);
        let run = lab.run();
        let card = card(&run, Kind::Duplicate, &kept, &gone);
        let view = lab.notes.view(&run, &card, &keep(&run, &kept)).unwrap();
        let mut step = lab.notes.apply(&run, &card, &keep(&run, &kept), &view, &[]).unwrap();
        let lost = &lab.notes.vault.as_ref().unwrap().lost_sync;
        lost.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(lab.notes.undo(&mut step, &[]), Err(ChangeError::Vault(VaultError::Io)), "{what}");
        lost.store(false, std::sync::atomic::Ordering::Relaxed);
        change(&lab, &gone);
        let before = (lab.disk(), lab.notes.access());
        assert_eq!(lab.notes.undo(&mut step, &[]), Err(ChangeError::IdTaken), "{what}");
        assert_eq!((lab.disk(), lab.notes.access()), before, "{what}");
    }
}

#[test]
fn undo_is_refused_once_the_kept_note_was_moved() {
    let lab = Lab::new();
    let kept = lab.note("", "Plan", "a\n", &[DEFAULT_AGENT]);
    let gone = lab.note("", "Plan two", "b\n", &[DEFAULT_AGENT]);
    let run = lab.run();
    let card = card(&run, Kind::Duplicate, &kept, &gone);
    let view = lab.notes.view(&run, &card, &keep(&run, &kept)).unwrap();
    let mut step = lab.notes.apply(&run, &card, &keep(&run, &kept), &view, &[]).unwrap();
    let root = lab.dir.join("notes");
    fs::create_dir(root.join("Work")).unwrap();
    fs::rename(root.join(format!("{kept}.md")), root.join("Work").join(format!("{kept}.md"))).unwrap();
    let before = (lab.disk(), lab.notes.access());
    assert_eq!(lab.notes.undo(&mut step, &[]), Err(ChangeError::Changed));
    assert_eq!((lab.disk(), lab.notes.access()), before);
}

#[test]
fn a_conflict_card_takes_no_edit() {
    let r = ready("");
    // the same two notes, and the text a duplicate card would have started from
    let conflict = card(&r.run, Kind::Conflict, &r.kept, &r.gone);
    let before = r.state();
    assert_eq!(r.lab.notes.view(&r.run, &conflict, &r.ask), Err(ChangeError::NotAllowed));
    assert_eq!(r.lab.notes.apply(&r.run, &conflict, &r.ask, &r.view, &[]).err(), Some(ChangeError::NotAllowed));
    assert_eq!(r.state(), before);
}

#[test]
fn a_new_text_that_cannot_be_saved_is_refused_before_anything_is_written() {
    let r = ready("");
    let Ask::Edit { kept, .. } = r.ask.clone() else { unreachable!() };
    let refused = |what: &str, text: &str, why: VaultError| {
        let ask = Ask::Edit { kept: kept.clone(), text: text.into(), keep_access: Some(true) };
        let before = r.state();
        assert_eq!(r.lab.notes.view(&r.run, &r.card, &ask), Err(ChangeError::Vault(why)), "{what}");
        assert_eq!(r.state(), before, "{what}");
    };
    refused("a secret", "see sk-proj-Abc123Def456Ghi789Jkl012Mno345\n", VaultError::SecretDetected(Field::Text));
    refused("too big", &"word ".repeat(crate::vault::NOTE_BYTES as usize / 5 + 1), VaultError::TooBig);
    // a folder too deep to be read: the list may lack notes
    fs::create_dir_all(r.lab.dir.join("notes/a/b/c/d/e/f/g/h/i")).unwrap();
    refused("a list that is cut off", "kept and gone\n", VaultError::Truncated);
}

#[test]
fn an_access_file_damaged_while_the_app_is_open_stops_every_change_and_is_left_as_it_is() {
    let r = ready("");
    let path = r.lab.dir.join("access.json");
    let damaged = |run: &mut dyn FnMut()| {
        let good = fs::read(&path).unwrap();
        fs::write(&path, "{").unwrap();
        let files = r.lab.disk();
        run();
        assert_eq!(r.lab.disk(), files);
        assert_eq!(fs::read(&path).unwrap(), b"{");
        fs::write(&path, good).unwrap();
    };
    damaged(&mut || {
        assert_eq!(r.lab.notes.view(&r.run, &r.card, &r.ask), Err(ChangeError::Access));
        assert_eq!(r.apply().err(), Some(ChangeError::Access));
    });
    let mut step = r.apply().unwrap();
    damaged(&mut || assert_eq!(r.lab.notes.undo(&mut step, &[]), Err(ChangeError::Access)));
}

#[test]
fn a_read_of_the_folder_that_runs_while_a_file_is_moved_aside_starts_again() {
    let lab = Lab::new();
    let id = lab.note("", "Plan", "a\n", &[DEFAULT_AGENT]);
    let vault = lab.notes.vault.clone().unwrap();
    let (other, moving) = (vault.clone(), id.clone());
    *vault.after_walk.lock().unwrap() = Some(Box::new(move || drop(other.writer().unwrap().set_aside(&moving).unwrap())));
    vault.reindex().unwrap();
    assert_eq!(lab.file("", &id), None, "it was moved while the folder was being read");
    assert!(!vault.writer().unwrap().has(&id), "the list from before the move was not taken");
}

#[test]
fn a_file_left_aside_that_has_a_second_name_or_is_too_big_stays_aside() {
    let lab = Lab::new();
    let linked = lab.note("", "Plan", "a\n", &[DEFAULT_AGENT]);
    let big = lab.note("", "Plan two", "b\n", &[DEFAULT_AGENT]);
    let root = lab.dir.join("notes");
    for id in [&linked, &big] {
        fs::rename(root.join(format!("{id}.md")), root.join(aside(id))).unwrap();
    }
    fs::hard_link(root.join(aside(&linked)), lab.dir.join("second-name")).unwrap();
    fs::write(root.join(aside(&big)), "x".repeat(crate::vault::NOTE_BYTES as usize + 1)).unwrap();
    Notes::at(&lab.dir);
    for id in [&linked, &big] {
        assert!(root.join(aside(id)).exists() && !root.join(format!("{id}.md")).exists(), "{id}");
    }
}

#[test]
fn the_view_shows_tags_other_header_lines_and_how_much_each_bot_gets() {
    let lab = Lab::new();
    let kept = lab.note("", "Plan", "kept\n", &[&lab.b]);
    let gone = lab.note("", "Plan two", "gone\n", &[&lab.c]);
    let path = lab.dir.join("notes").join(format!("{gone}.md"));
    fs::write(&path, "---\ntitle: \"Plan two\"\ntags: [\"trip\"]\nsource: elsewhere\n---\ngone\n").unwrap();
    lab.notes.vault.as_deref().unwrap().refresh();
    let run = lab.run();
    let card = card(&run, Kind::Conflict, &kept, &gone);

    let view = lab.notes.view(&run, &card, &keep(&run, &kept)).unwrap();
    assert_eq!((view.gone.tags.as_slice(), view.gone.more, view.kept.more), (["trip".to_owned()].as_slice(), true, false));
    assert_eq!((names(&view.lost), view.lost[0].level), (vec!["Cbot (codex)".to_owned()], Some(Level::Relevant)));
    assert_eq!(view.kept.seen_by[0].level, Some(Level::Relevant));
    assert_eq!(view.after, view.kept.seen_by);
}
