use super::*;
use crate::memory::swap::swap;
use crate::vault::access::{Kind as RuleKind, Level, Mode, Rule};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

struct Lab {
    dir: PathBuf,
    owner: Memory,
    model: Memory,
    bots: Arc<Bots>,
    vault: Vault,
    access: Access,
    /// A Codex bot and a Claude bot
    study: String,
    other: String,
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Lab {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("s34-links-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = fs::canonicalize(dir).unwrap();
        let bots = Arc::new(Bots::at(&dir));
        let bot = |name: &str, engine: Option<&str>| bots.add(&Bot { name: name.into(), role: "Tag".into(), color: 2, engine: engine.map(str::to_owned), ..Bot::default_bot() }).unwrap().id;
        let (study, other) = (bot("Studybot", None), bot("Otherbot", Some("claude")));
        let owner = Memory::at(&dir).with_bots(bots.clone());
        let model = Memory::model_at(&dir).with_bots(bots.clone());
        let vault = Vault::open(&dir, None).unwrap();
        Self { owner, model, bots, vault, access: Access::default(), study, other, dir }
    }

    /// A note that `agents` may read
    fn note(&mut self, title: &str, body: &str, agents: &[&str]) -> String {
        let id = self.vault.create("", title, &[], body).unwrap().id;
        for agent in agents {
            self.access.rules.push(Rule { subject: format!("agent:{agent}"), kind: RuleKind::Note, target: id.clone(), mode: Mode::Read, level: Level::Relevant });
        }
        self.access.save(&self.dir).unwrap();
        id
    }

    fn stores(&self) -> Stores<'_> {
        Stores { owner: &self.owner, model: Some(&self.model), vault: Some(&self.vault), bots: &self.bots, app_data: &self.dir }
    }

    fn run(&self) -> Run {
        collect(&self.stores(), "codex")
    }

    fn parse(&self, run: &Run, links: Value) -> Vec<Card> {
        parse(&json!({ "links": links }).to_string(), run, &self.dir, &self.bots).unwrap()
    }

    fn all(&self) -> (Vec<memory::Note>, Vec<memory::Note>) {
        (self.owner.list(&Scope::All).unwrap().notes, self.model.list(&Scope::All).unwrap().notes)
    }
}

/// The ref of the item whose text holds `marker`
fn of(run: &Run, marker: &str) -> String {
    let holds = |i: &&Item| match &i.source {
        Source::Memory { note, .. } => note.text.contains(marker),
        Source::Note { text, .. } => text.contains(marker),
    };
    run.items.iter().find(holds).unwrap_or_else(|| panic!("no item with {marker}")).reference.clone()
}

fn link(kind: &str, refs: &[&str], draft: Option<&str>) -> Value {
    json!({ "type": kind, "refs": refs, "why": "they say the same", "draft": draft })
}

#[test]
fn the_prompt_holds_only_what_the_engine_may_read() {
    let mut lab = Lab::new();
    let (study, other) = (lab.study.clone(), lab.other.clone());
    lab.owner.add(&Scope::All, "ALL-OWNER").unwrap();
    lab.model.add_model(&Scope::All, "ALL-MODEL", "claude", "c1", true).unwrap();
    lab.owner.add(&Scope::Bot(study.clone()), "STUDY-MEMORY").unwrap();
    lab.owner.add(&Scope::Bot(other.clone()), "OTHER-MARKER").unwrap();
    lab.owner.add(&Scope::Folder(PathBuf::from("/Users/sample/Projects/demo")), "FOLDER-MARKER").unwrap();
    let shared = lab.note("Shared", "SHARED-NOTE", &[DEFAULT_AGENT]);
    lab.note("Unshared", "UNSHARED-MARKER", &[]);
    lab.note("Elsewhere", "CLAUDEBOT-MARKER", &[&other]);
    let limited = lab.note("Limited", "ENGINE-MARKER", &[DEFAULT_AGENT]);
    lab.access.engines.insert(limited, vec!["claude".into()]);
    lab.access.save(&lab.dir).unwrap();
    // a secret written into a shared note by another program
    let keys = lab.note("Keys", "KEYS-MARKER", &[DEFAULT_AGENT]);
    let file = lab.dir.join(format!("notes/{keys}.md"));
    fs::write(&file, fs::read_to_string(&file).unwrap() + "\npassword=hunter2hunter2\n").unwrap();
    lab.vault.reindex().unwrap();

    let run = lab.run();
    let sent = prompt(&run.items);
    for marker in ["ALL-OWNER", "ALL-MODEL", "STUDY-MEMORY", "SHARED-NOTE", "\"bot\":\"b1\"", "\"fromFileOrWeb\":true"] {
        assert!(sent.contains(marker), "{marker}: {sent}");
    }
    for marker in ["OTHER-MARKER", "FOLDER-MARKER", "UNSHARED-MARKER", "CLAUDEBOT-MARKER", "ENGINE-MARKER", "KEYS-MARKER", "hunter2", "Studybot", &study, &shared, "/Users/"] {
        assert!(!sent.contains(marker), "{marker}: {sent}");
    }
    assert_eq!(run.left, LeftOut { over: 0, other_engine: 1 });

    // an unreadable access.json: memory only
    fs::write(lab.dir.join("access.json"), "no").unwrap();
    let sent = prompt(&lab.run().items);
    assert!(sent.contains("STUDY-MEMORY") && !sent.contains("SHARED-NOTE"), "{sent}");
    // an unreadable bots.json: All chats memory only
    lab.access.save(&lab.dir).unwrap();
    fs::write(lab.dir.join("bots/bots.json"), "no").unwrap();
    let run = lab.run();
    assert_eq!(run.items.len(), 2);
    assert!(run.items.iter().all(|i| matches!(i.source, Source::Memory { scope: Scope::All, .. })));
}

#[test]
fn the_limits_cut_the_oldest_notes() {
    let mut lab = Lab::new();
    for i in 0..5 {
        lab.owner.add(&Scope::All, &format!("memory {i}")).unwrap();
    }
    let long = "a \"quoted\"\nline ".repeat(100); // 1,600 characters
    for i in 0..60 {
        lab.note(&format!("Note {i:02}"), &format!("NOTE-{i:02} {long}"), &[DEFAULT_AGENT]);
    }
    let run = lab.run();
    assert!(run.items.len() < 65 && run.left.over == 65 - run.items.len(), "{} {:?}", run.items.len(), run.left);
    let Source::Note { text, chars, title, .. } = &run.items[5].source else { panic!("a note after the memory") };
    assert_eq!((title.as_str(), text.chars().count(), *chars > NOTE_HEAD), ("Note 59", NOTE_HEAD, true));
    assert!(!prompt(&run.items).contains("NOTE-00"));
    assert!(prompt(&run.items).len() <= 64 * 1024);

    // the count limit
    let lab = Lab::new();
    for i in 0..MAX_ITEMS + 3 {
        lab.owner.add(&Scope::All, &format!("m{i}")).unwrap();
    }
    let run = lab.run();
    assert_eq!((run.items.len(), run.left.over), (MAX_ITEMS, 3));
    assert!(prompt(&run.items).len() <= 64 * 1024);
}

#[test]
fn a_reply_is_checked_link_by_link() {
    let mut lab = Lab::new();
    let study = lab.study.clone();
    let second = lab.bots.add(&Bot { name: "Second".into(), role: "Tag".into(), color: 3, ..Bot::default_bot() }).unwrap().id;
    lab.owner.add(&Scope::All, "ONE").unwrap();
    lab.owner.add(&Scope::All, "TWO").unwrap();
    lab.owner.add(&Scope::Bot(study.clone()), "STUDY").unwrap();
    lab.owner.add(&Scope::Bot(second), "SECOND").unwrap();
    lab.note("Plan", "NOTE-A", &[DEFAULT_AGENT]);
    lab.note("Plan 2", "NOTE-B", &[DEFAULT_AGENT]);
    let run = lab.run();
    let (one, two, bot_a, bot_b, note, note_b) = (of(&run, "ONE"), of(&run, "TWO"), of(&run, "STUDY"), of(&run, "SECOND"), of(&run, "NOTE-A"), of(&run, "NOTE-B"));

    let refused = |reply: &str| parse(reply, &run, &lab.dir, &lab.bots);
    for reply in ["not json", "[]", r#"{"links":{}}"#, r#"{"links":[],"more":1}"#, "{\"links\":[]} {}", r#"[[]]"#] {
        assert_eq!(refused(reply), Err(ReplyError::Shape), "{reply}");
    }
    assert_eq!(refused(&format!("{{\"links\":[]}}{}", " ".repeat(REPLY_BYTES))), Err(ReplyError::TooLarge));

    let ok = link("duplicate", &[&one, &two], Some("one and two"));
    let bad = [
        link("same", &[&one, &two], None),
        link("duplicate", &[&one, "i99"], None),
        link("duplicate", &[&one, &one], None),
        link("duplicate", &[&one, &two, &note], None),
        link("idea", &[&one], None),
        link("duplicate", &[&bot_a, &bot_b], None), // two bots' memories
        link("idea", &[&one, &bot_a, &bot_b], None),
        link("stale", &[&note, &one], None), // the old item is a memory
        link("conflict", &[&one, &two], Some("password=hunter2hunter2")),
        link("conflict", &[&one, &two], Some(&"x".repeat(501))),
        json!({ "type": "conflict", "refs": [one, two], "why": "x".repeat(201) }),
        json!({ "type": "conflict", "refs": [one, two], "why": "w", "scope": "all" }),
        json!(["conflict", [one, two], "w", null]),
    ];
    for link in bad {
        assert_eq!(lab.parse(&run, json!([link, ok])).len(), 1, "{link}");
    }
    // one per pair and type, at most 30
    let cards = lab.parse(&run, json!([ok, link("duplicate", &[&two, &one], None), link("conflict", &[&two, &one], None)]));
    assert_eq!(cards.iter().map(|c| c.kind).collect::<Vec<_>>(), [Kind::Duplicate, Kind::Conflict]);
    let many: Vec<Value> = run.items.iter().flat_map(|a| run.items.iter().map(move |b| (a, b))).flat_map(|(a, b)| ["related", "duplicate", "conflict"].map(|k| link(k, &[&a.reference, &b.reference], None))).collect();
    assert_eq!(lab.parse(&run, json!(many)).len(), MAX_CARDS.min(many.len()));
    // no suggested text for two notes
    let cards = lab.parse(&run, json!([link("duplicate", &[&note, &note_b], Some("both")), link("idea", &[&note, &note_b], Some("both"))]));
    assert_eq!(cards.iter().map(|c| c.draft.as_deref()).collect::<Vec<_>>(), [None, Some("both")]);
}

#[test]
fn one_click_only_when_every_reader_can_read_everything_sent() {
    let mut lab = Lab::new();
    let (study, other) = (lab.study.clone(), lab.other.clone());
    lab.owner.add(&Scope::All, "ONE").unwrap();
    lab.owner.add(&Scope::All, "TWO").unwrap();
    let add = |lab: &Lab, a: &str, b: &str| {
        let run = lab.run();
        let cards = lab.parse(&run, json!([link("idea", &[&of(&run, a), &of(&run, b)], Some("RESTRICTED-MARKER"))]));
        cards[0].add.clone()
    };
    assert_eq!(add(&lab, "ONE", "TWO"), Some(Scope::All));

    // a restricted note was sent: its words may be in the draft, whatever the refs say
    let note = lab.note("Private", "RESTRICTED-MARKER", &[DEFAULT_AGENT]);
    assert_eq!(add(&lab, "ONE", "TWO"), None);
    // every bot reads it, of either engine: one click again
    let note_rule = |agent: &str| Rule { subject: format!("agent:{agent}"), kind: RuleKind::Note, target: note.clone(), mode: Mode::Read, level: Level::Relevant };
    lab.access.rules.extend([note_rule(&study), note_rule(&other)]);
    lab.access.save(&lab.dir).unwrap();
    assert_eq!(add(&lab, "ONE", "TWO"), Some(Scope::All));
    // a narrowed chat that does not have it
    lab.access.chat_narrow.insert("c9".into(), vec![]);
    lab.access.save(&lab.dir).unwrap();
    assert_eq!(add(&lab, "ONE", "TWO"), None);
    lab.access.chat_narrow.clear();
    // an engine limit, even one that lists both
    lab.access.engines.insert(note.clone(), vec!["codex".into(), "claude".into()]);
    lab.access.save(&lab.dir).unwrap();
    assert_eq!(add(&lab, "ONE", "TWO"), None);
    lab.access.engines.clear();
    lab.access.save(&lab.dir).unwrap();

    // a bot memory in the run: never All chats; its own bot only when the rest is readable to it
    lab.owner.add(&Scope::Bot(study.clone()), "STUDY").unwrap();
    assert_eq!(add(&lab, "ONE", "TWO"), None);
    assert_eq!(add(&lab, "ONE", "STUDY"), Some(Scope::Bot(study.clone())));
    let run = lab.run();
    assert!(may_add(&run, &Scope::Bot(study.clone()), &lab.dir, &lab.bots));
    // asked again at the click: the bot lost the note meanwhile
    lab.access.rules.retain(|r| r.subject != format!("agent:{study}"));
    lab.access.save(&lab.dir).unwrap();
    assert!(!may_add(&run, &Scope::Bot(study), &lab.dir, &lab.bots));
}

#[test]
fn an_unchanged_draft_keeps_the_outside_tag_and_undo_gives_back_tag_and_pin() {
    let lab = Lab::new();
    let old = lab.model.add_model(&Scope::All, "run tests with npm", "claude", "c1", true).unwrap();
    lab.model.set_pinned(&Scope::All, &old.id, true, 0).unwrap();
    let newer = lab.owner.add(&Scope::All, "tests run with pnpm").unwrap();
    lab.owner.set_pinned(&Scope::All, &newer.id, true, 1).unwrap();
    let run = lab.run();
    let (a, b) = (of(&run, "with npm"), of(&run, "with pnpm"));
    let cards = lab.parse(&run, json!([link("duplicate", &[&a, &b], Some("Run tests with pnpm."))]));
    let before = lab.all();

    let change = save(&run, &cards[0], &Scope::All, "  Run tests with pnpm. ").unwrap();
    let back = swap(&lab.owner, &lab.model, &change).unwrap();
    let (owner, model) = lab.all();
    let by = model[0].by.as_ref().unwrap();
    assert!(owner.is_empty() && model.len() == 1);
    assert_eq!((model[0].text.as_str(), by.chat_id.as_str(), by.engine.as_str(), by.outside, model[0].pinned), ("Run tests with pnpm.", CHAT_ID, "codex", true, false));
    swap(&lab.owner, &lab.model, &back).unwrap();
    assert_eq!(lab.all(), before);

    // changed words are the owner's, and the pin moves over
    let back = swap(&lab.owner, &lab.model, &save(&run, &cards[0], &Scope::All, "Use pnpm test").unwrap()).unwrap();
    let (owner, model) = lab.all();
    assert!(model.is_empty() && owner[0].by.is_none() && owner[0].pinned);
    swap(&lab.owner, &lab.model, &back).unwrap();
    assert_eq!(lab.all(), before);

    // saving an old memory's words unchanged does not make them the owner's
    swap(&lab.owner, &lab.model, &save(&run, &cards[0], &Scope::All, "run tests with npm").unwrap()).unwrap();
    let (owner, model) = lab.all();
    assert!(owner.is_empty() && model[0].by == before.1[0].by);
}

#[test]
fn the_buttons_change_only_what_they_offer() {
    let lab = Lab::new();
    let study = lab.study.clone();
    let tagged = lab.model.add_model(&Scope::All, "TAGGED", "claude", "c1", true).unwrap();
    let pinned = lab.owner.add(&Scope::All, "PINNED").unwrap();
    lab.owner.set_pinned(&Scope::All, &pinned.id, true, 0).unwrap();
    lab.owner.add(&Scope::All, "PLAIN").unwrap();
    lab.owner.add(&Scope::Bot(study), "STUDY").unwrap();
    let run = lab.run();
    let (tagged_ref, pinned_ref, plain, bot) = (of(&run, "TAGGED"), of(&run, "PINNED"), of(&run, "PLAIN"), of(&run, "STUDY"));
    let cards = lab.parse(&run, json!([
        link("conflict", &[&pinned_ref, &plain], None),
        link("duplicate", &[&pinned_ref, &tagged_ref], None),
        link("duplicate", &[&plain, &bot], None),
        link("stale", &[&plain, &pinned_ref], None),
        link("related", &[&plain, &tagged_ref], None),
    ]));
    let not = |r: Result<Vec<Step>, MemoryError>| assert_eq!(r, Err(MemoryError::NotAllowed));
    not(keep(&run, &cards[2], &plain)); // two scopes
    not(keep(&run, &cards[3], &plain));
    not(keep(&run, &cards[0], &bot));
    not(delete(&run, &cards[3], &pinned_ref)); // only the old one
    not(delete(&run, &cards[0], &plain));
    not(save(&run, &cards[0], &Scope::All, "x"));
    not(save(&run, &cards[4], &Scope::All, "x"));

    // the pin moves to an untagged memory, never to a tagged one
    let back = swap(&lab.owner, &lab.model, &keep(&run, &cards[0], &plain).unwrap()).unwrap();
    assert!(lab.all().0.iter().any(|n| n.text == "PLAIN" && n.pinned) && lab.all().0.len() == 1);
    swap(&lab.owner, &lab.model, &back).unwrap();
    let back = swap(&lab.owner, &lab.model, &keep(&run, &cards[1], &tagged_ref).unwrap()).unwrap();
    assert!(!lab.all().1[0].pinned && lab.all().1[0].id == tagged.id);
    swap(&lab.owner, &lab.model, &back).unwrap();

    // the old memory goes, the other on the card stays
    let back = swap(&lab.owner, &lab.model, &delete(&run, &cards[3], &plain).unwrap()).unwrap();
    assert!(lab.all().0.len() == 1 && lab.all().0[0].text == "PINNED");
    swap(&lab.owner, &lab.model, &back).unwrap();

    // a source that changed since the run: nothing is written, not even to the card's other memory
    lab.owner.edit(&Scope::All, &pinned.id, "PINNED, edited").unwrap();
    let now = lab.all();
    for change in [delete(&run, &cards[3], &plain), keep(&run, &cards[1], &tagged_ref)] {
        assert_eq!(swap(&lab.owner, &lab.model, &change.unwrap()), Err(crate::memory::swap::ChangeError::Changed));
    }
    assert_eq!(lab.all(), now);
}

#[test]
fn the_last_good_run_stays_until_its_items_change() {
    use super::session::Links;
    let mut lab = Lab::new();
    lab.owner.add(&Scope::All, "ONE likes short replies").unwrap();
    lab.owner.add(&Scope::All, "TWO wants long replies").unwrap();
    lab.owner.add(&Scope::All, "THREE").unwrap();
    let links = Links::default();

    // three items: nothing to compare, no call
    assert_eq!(links.run(&lab.stores(), "codex", |_| panic!("asked")).unwrap_err().kind, "links_few");
    let note = lab.note("Plan", "FOUR in a note", &[DEFAULT_AGENT]);
    let run = lab.run();
    let reply = json!({ "links": [link("conflict", &[&of(&run, "ONE"), &of(&run, "TWO")], None), link("related", &[&of(&run, "THREE"), &of(&run, "FOUR")], None)] }).to_string();
    let seen = links.run(&lab.stores(), "codex", |_| Ok(reply.clone()));
    assert_eq!(seen.unwrap().result.unwrap().cards.len(), 2);

    // a run that fails keeps the result before it
    assert_eq!(links.run(&lab.stores(), "codex", |_| Ok("no".into())).unwrap_err().kind, "links_failed");
    assert_eq!(links.view(&lab.stores(), "codex").result.unwrap().cards.len(), 2);

    // the note is deleted: it and its card are gone, the other card stays
    lab.vault.delete(&note).unwrap();
    let shown = links.view(&lab.stores(), "codex").result.unwrap();
    assert_eq!((shown.read, shown.items.len(), shown.cards.len()), (4, 3, 1));
}

#[test]
fn pinning_a_memory_keeps_its_card() {
    use super::session::Links;
    let mut lab = Lab::new();
    let one = lab.owner.add(&Scope::All, "ONE likes short replies").unwrap();
    lab.owner.add(&Scope::All, "TWO wants long replies").unwrap();
    lab.note("Plan", "THREE in a note", &[DEFAULT_AGENT]);
    lab.note("Study", "FOUR in a note", &[DEFAULT_AGENT]);
    let links = Links::default();
    let run = lab.run();
    let reply = json!({ "links": [link("conflict", &[&of(&run, "ONE"), &of(&run, "TWO")], None)] }).to_string();
    links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap();
    for pinned in [true, false] {
        lab.owner.set_pinned(&Scope::All, &one.id, pinned, 0).unwrap();
        let shown = links.view(&lab.stores(), "codex").result.unwrap();
        assert_eq!(shown.cards.len(), 1);
        assert!(shown.items.iter().any(|i| matches!(&i.source, Source::Memory { note, .. } if note.id == one.id && note.pinned == pinned)));
    }
}

#[test]
fn a_card_pushed_past_the_limit_stays() {
    use super::session::Links;
    let mut lab = Lab::new();
    for n in 0..4 {
        lab.note(&format!("Plan {n}"), &format!("KEPT{n} in a note"), &[DEFAULT_AGENT]);
    }
    let links = Links::default();
    let run = lab.run();
    let reply = json!({ "links": [link("related", &[&of(&run, "KEPT0"), &of(&run, "KEPT1")], None)] }).to_string();
    links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap();

    // newer memories fill the whole limit: the notes are no longer read, but they are still there
    for n in 0..MAX_ITEMS {
        lab.owner.add(&Scope::All, &format!("g{n}")).unwrap();
    }
    assert!(lab.run().items.iter().all(|i| matches!(i.source, Source::Memory { .. })));
    let view = links.view(&lab.stores(), "codex");
    assert!(view.over > 0);
    assert_eq!(view.result.unwrap().cards.len(), 1);
}

#[test]
fn two_hundred_items_of_newlines_and_quotes_still_fit_the_message() {
    let mut pile = Pile::default();
    for n in 0..MAX_ITEMS + 50 {
        let by = Prov { engine: "codex".into(), chat_id: CHAT_ID.into(), created_at: 1, outside: true };
        let note = memory::Note { id: format!("{n:016x}"), text: "\"\n".repeat(60), updated_at: 1, by: Some(by), pinned: false };
        pile.add(Source::Memory { scope: Scope::Bot(format!("bot{n}")), note }, BTreeSet::new());
    }
    assert!(pile.items.len() > 190 && pile.over >= 50);
    assert!(prompt(&pile.items).len() <= crate::codex::MAX_TEXT_BYTES);
}
