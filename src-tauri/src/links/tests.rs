use super::*;
use crate::chat::ErrorPayload;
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
        parse(&json!({ "links": links }).to_string(), run).unwrap()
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

    let refused = |reply: &str| parse(reply, &run);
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
        let scope = add_scope(&run, &cards[0]);
        may_add(&run, &scope, &lab.stores()).then_some(scope)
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
    assert!(may_add(&run, &Scope::Bot(study.clone()), &lab.stores()));
    // asked again at the click: the bot lost the note meanwhile
    lab.access.rules.retain(|r| r.subject != format!("agent:{study}"));
    lab.access.save(&lab.dir).unwrap();
    assert!(!may_add(&run, &Scope::Bot(study), &lab.stores()));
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
    not(keep(&run, &cards[2], &plain, false)); // two scopes
    not(keep(&run, &cards[3], &plain, false));
    not(keep(&run, &cards[0], &bot, false));
    not(delete(&run, &cards[3], &pinned_ref, false)); // only the old one
    not(delete(&run, &cards[0], &plain, false));
    not(save(&run, &cards[0], &Scope::All, "x"));
    not(save(&run, &cards[4], &Scope::All, "x"));

    // the pin moves to an untagged memory, never to a tagged one
    let back = swap(&lab.owner, &lab.model, &keep(&run, &cards[0], &plain, false).unwrap()).unwrap();
    assert!(lab.all().0.iter().any(|n| n.text == "PLAIN" && n.pinned) && lab.all().0.len() == 1);
    swap(&lab.owner, &lab.model, &back).unwrap();
    // keeping the tagged one deletes the owner's words: it is asked first, and nothing else is
    assert_eq!((offers(&run, &cards[0]).confirm, offers(&run, &cards[1]).confirm), (vec![], vec![tagged_ref.clone()]));
    not(keep(&run, &cards[1], &tagged_ref, false));
    assert!(keep(&run, &cards[1], &pinned_ref, false).is_ok());
    let stale = lab.parse(&run, json!([link("stale", &[&plain, &tagged_ref], None)])).remove(0);
    assert_eq!(offers(&run, &stale).confirm, [plain.clone()]);
    not(delete(&run, &stale, &plain, false));
    assert!(delete(&run, &stale, &plain, true).is_ok());
    let stale = lab.parse(&run, json!([link("stale", &[&tagged_ref, &plain], None)])).remove(0);
    assert!(offers(&run, &stale).confirm.is_empty() && delete(&run, &stale, &tagged_ref, false).is_ok());
    let back = swap(&lab.owner, &lab.model, &keep(&run, &cards[1], &tagged_ref, true).unwrap()).unwrap();
    assert!(!lab.all().1[0].pinned && lab.all().1[0].id == tagged.id);
    swap(&lab.owner, &lab.model, &back).unwrap();

    // the old memory goes, the other on the card stays
    let back = swap(&lab.owner, &lab.model, &delete(&run, &cards[3], &plain, false).unwrap()).unwrap();
    assert!(lab.all().0.len() == 1 && lab.all().0[0].text == "PINNED");
    swap(&lab.owner, &lab.model, &back).unwrap();

    // a source that changed since the run: nothing is written, not even to the card's other memory
    lab.owner.edit(&Scope::All, &pinned.id, "PINNED, edited").unwrap();
    let now = lab.all();
    for change in [delete(&run, &cards[3], &plain, false), keep(&run, &cards[1], &tagged_ref, true)] {
        assert_eq!(swap(&lab.owner, &lab.model, &change.unwrap()), Err(crate::memory::swap::ChangeError::Changed));
    }
    assert_eq!(lab.all(), now);
}

#[test]
fn the_last_good_run_stays_until_its_items_change() {
    use super::session::Links;
    let mut lab = Lab::new();
    let one = lab.owner.add(&Scope::All, "ONE likes short replies").unwrap();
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
    assert_eq!((shown.read, shown.items.len(), shown.cards.len(), shown.gone.len()), (4, 3, 1, 0)); // a related link is no suggestion

    // a memory of the conflict is edited: that suggestion is gone, and counted
    lab.owner.edit(&Scope::All, &one.id, "ONE, edited").unwrap();
    let shown = links.view(&lab.stores(), "codex").result.unwrap();
    assert_eq!((shown.cards.len(), shown.gone.len()), (0, 1));
}

#[test]
fn only_the_suggestion_whose_item_changed_is_gone_and_it_carries_no_text() {
    use super::session::Links;
    let lab = Lab::new();
    let one = lab.owner.add(&Scope::All, "ONE likes short replies").unwrap();
    for text in ["TWO wants long replies", "THREE", "FOUR", "FIVE"] {
        lab.owner.add(&Scope::All, text).unwrap();
    }
    let links = Links::default();
    let run = lab.run();
    let pair = |kind: &str, a: &str, b: &str| link(kind, &[&of(&run, a), &of(&run, b)], None);
    let reply = json!({ "links": [pair("conflict", "ONE", "TWO"), pair("conflict", "THREE", "FOUR"), pair("stale", "FOUR", "FIVE"), pair("related", "ONE", "FIVE")] }).to_string();
    links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap();

    lab.owner.edit(&Scope::All, &one.id, "ONE, edited").unwrap();
    let shown = links.view(&lab.stores(), "codex").result.unwrap();
    assert_eq!(shown.cards.len(), 2); // the related link of ONE went too, and is not counted
    let gone = json!([{ "kind": "conflict", "refs": [of(&run, "ONE"), of(&run, "TWO")] }]);
    assert_eq!(serde_json::to_value(&shown.gone).unwrap(), gone);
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

/// An All chats memory and a bot's on one card: only the bot's can go, whatever is asked
#[test]
fn between_all_chats_and_a_bot_only_the_bots_memory_can_go() {
    let lab = Lab::new();
    let study = lab.study.clone();
    lab.owner.add(&Scope::All, "ALL").unwrap();
    lab.model.add_model(&Scope::All, "FROMWEB", "codex", "c1", true).unwrap();
    lab.owner.add(&Scope::Bot(study.clone()), "STUDY").unwrap();
    let run = lab.run();
    let (all, web, own) = (of(&run, "ALL"), of(&run, "FROMWEB"), of(&run, "STUDY"));
    let not = |r: Result<Vec<Step>, MemoryError>| assert_eq!(r, Err(MemoryError::NotAllowed));
    // conflict, duplicate, stale with the bot's old, stale with the All chats one old, the All chats one tagged
    let cases = [
        ("conflict", [&all, &own], Some(Reason::Reads), Some(&own), Some(&all), false),
        ("duplicate", [&all, &own], Some(Reason::Keeps), Some(&own), None, false),
        ("stale", [&own, &all], None, Some(&own), None, true),
        ("stale", [&all, &own], Some(Reason::Newer), None, Some(&all), false),
        ("conflict", [&web, &own], Some(Reason::Tagged), None, Some(&web), false),
        ("stale", [&own, &web], Some(Reason::Tagged), None, Some(&web), false),
    ];
    for (kind, refs, note, delete_offered, open, edit) in cases {
        let card = lab.parse(&run, json!([link(kind, &[refs[0], refs[1]], Some("merged"))])).remove(0);
        let offered = offers(&run, &card);
        // none asks first: a bot's memory only goes when it is tagged, or no All chats one is
        let want = Offers { keep: vec![], delete: delete_offered.into_iter().cloned().collect(), edit, add: false, open: open.cloned(), note, confirm: vec![], loses: None };
        assert_eq!(offered, want, "{kind} {refs:?}");
        for reference in refs {
            not(keep(&run, &card, reference, true));
            if Some(reference) != delete_offered {
                not(delete(&run, &card, reference, true));
            }
        }
        if !edit {
            not(save(&run, &card, &Scope::All, "merged"));
            not(save(&run, &card, &Scope::Bot(study.clone()), "merged"));
        }
    }
    // saving over a stale bot memory leaves the All chats one as it is, and takes no folder
    let card = lab.parse(&run, json!([link("stale", &[&own, &all], Some("newer"))])).remove(0);
    not(save(&run, &card, &Scope::Folder(PathBuf::from("/Users/sample/Projects/demo")), "x"));
    let before = lab.all();
    swap(&lab.owner, &lab.model, &save(&run, &card, &Scope::Bot(study.clone()), "newer").unwrap()).unwrap();
    assert_eq!(lab.all(), before);
    let own: Vec<_> = lab.model.list(&Scope::Bot(study)).unwrap().notes.into_iter().map(|n| n.text).collect();
    assert_eq!(own, ["newer"]);
}

/// A run that sent a note and no tagged memory: what is saved from its draft is tagged
#[test]
fn a_note_in_the_run_tags_the_draft() {
    let mut lab = Lab::new();
    lab.owner.add(&Scope::All, "ONE").unwrap();
    lab.owner.add(&Scope::All, "TWO").unwrap();
    lab.note("Plan", "NOTE", &[DEFAULT_AGENT]);
    let run = lab.run();
    let card = lab.parse(&run, json!([link("duplicate", &[&of(&run, "ONE"), &of(&run, "TWO")], Some("one, two"))])).remove(0);
    assert!(card.tagged);
}

fn four(lab: &mut Lab) -> Run {
    lab.owner.add(&Scope::All, "ONE likes short replies").unwrap();
    lab.owner.add(&Scope::All, "TWO wants long replies").unwrap();
    lab.owner.add(&Scope::All, "THREE").unwrap();
    lab.note("Plan", "FOUR in a note", &[DEFAULT_AGENT]);
    lab.run()
}

#[test]
fn a_click_uses_the_card_rust_holds_and_undo_takes_it_back() {
    use super::session::{Act, Did, Links};
    let mut lab = Lab::new();
    // a fifth item: a run needs four, also after one is deleted
    lab.owner.add(&Scope::All, "FIVE").unwrap();
    let run = four(&mut lab);
    let (one, two, three, note) = (of(&run, "ONE"), of(&run, "TWO"), of(&run, "THREE"), of(&run, "FOUR"));
    let links = Links::default();
    let reply = json!({ "links": [link("conflict", &[&one, &two], None), link("duplicate", &[&three, &note], None)] }).to_string();
    let seen = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap();
    let result = seen.result.unwrap();
    let (at, conflict, pair) = (result.at, vec![one.clone(), two.clone()], vec![three.clone(), note.clone()]);
    assert_eq!((result.cards[0].offers.keep.len(), &result.cards[1].offers.delete), (2, &vec![three.clone()]));
    let before = lab.all();
    let change = |links: &Links, at, kind, refs: &[String], act| links.change(links.leaves(), &lab.stores(), "codex", at, kind, refs, act);
    let nothing = |r: Result<_, ErrorPayload>, kind: &str| {
        assert_eq!(r.map(|_: super::session::View| ()).unwrap_err().kind, kind);
        assert_eq!(lab.all(), before);
    };
    // another run's card, a card there is not, and a button the card does not have
    nothing(change(&links, at + 1, Kind::Conflict, &conflict, Act::Keep { item: one.clone(), confirmed: false }), "links_changed");
    nothing(change(&links, at, Kind::Duplicate, &conflict, Act::Keep { item: one.clone(), confirmed: false }), "links_changed");
    nothing(change(&links, at, Kind::Conflict, &conflict, Act::Delete { item: one.clone(), confirmed: false, loses: None }), "memory_not_allowed");
    nothing(change(&links, at, Kind::Conflict, &conflict, Act::Add), "links_changed");

    let seen = change(&links, at, Kind::Conflict, &conflict, Act::Keep { item: one.clone(), confirmed: false }).unwrap();
    let line = seen.undo.unwrap();
    assert_eq!((line.did, line.text.as_str(), line.pin_left, seen.result.unwrap().cards.len()), (Did::Deleted, "TWO wants long replies", false, 1));
    assert_eq!(lab.all().0.len(), 3);
    nothing_twice(change(&links, at, Kind::Conflict, &conflict, Act::Keep { item: one.clone(), confirmed: false }));
    // a new run keeps what can be undone
    links.run(&lab.stores(), "codex", |_| Ok(r#"{"links":[]}"#.into())).unwrap();
    let seen = links.undo(&lab.stores(), "codex", None, &[]).unwrap();
    assert!(seen.undo.is_none() && lab.all() == before);

    // the card comes back with its Undo, in its place
    let seen = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap();
    let at = seen.result.unwrap().at;
    change(&links, at, Kind::Conflict, &conflict, Act::Keep { item: one.clone(), confirmed: false }).unwrap();
    let cards = links.undo(&lab.stores(), "codex", None, &[]).unwrap().result.unwrap().cards;
    assert_eq!(cards.iter().map(|c| c.card.kind).collect::<Vec<_>>(), [Kind::Conflict, Kind::Duplicate]);

    // the note of the pair changed: its memory stays
    let id = match &run.items.iter().find(|i| i.reference == note).unwrap().source {
        Source::Note { id, .. } => id.clone(),
        _ => panic!("a note"),
    };
    lab.vault.delete(&id).unwrap();
    nothing(change(&links, at, Kind::Duplicate, &pair, Act::Delete { item: three.clone(), confirmed: false, loses: None }), "links_deleted");

    // leaving the page drops Undo
    change(&links, at, Kind::Conflict, &conflict, Act::Keep { item: two.clone(), confirmed: false }).unwrap();
    links.leave();
    let seen = links.undo(&lab.stores(), "codex", None, &[]).unwrap();
    assert!(seen.undo.is_none() && lab.all().0.len() == 3);
}

fn nothing_twice<T>(r: Result<T, ErrorPayload>) {
    assert_eq!(r.map(|_| ()).unwrap_err().kind, "links_changed");
}

#[test]
fn add_in_one_click_asks_again_and_a_later_edit_stops_undo() {
    use super::session::{Act, Did, Links};
    let mut lab = Lab::new();
    let run = four(&mut lab);
    let refs = vec![of(&run, "ONE"), of(&run, "TWO")];
    let links = Links::default();
    let reply = json!({ "links": [link("idea", &[&refs[0], &refs[1]], Some("Study plan"))] }).to_string();
    let seen = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap().result.unwrap();
    // the note is readable to Default only: no one click for All chats
    assert!(!seen.cards[0].offers.add && seen.cards[0].offers.edit);
    let act = |act| links.change(links.leaves(), &lab.stores(), "codex", seen.at, Kind::Idea, &refs, act).map(|v| v.undo.unwrap());
    assert_eq!(act(Act::Add).unwrap_err().kind, "links_changed");
    // "Edit…" saves what the owner read, for the reader they chose
    let line = act(Act::Save { bot: Some(lab.study.clone()), text: "Study plan".into() }).unwrap();
    assert_eq!((line.did, line.text.as_str()), (Did::Added, "Study plan"));
    let saved = lab.model.list(&Scope::Bot(lab.study.clone())).unwrap().notes.remove(0);
    assert!(saved.by.unwrap().outside);

    lab.model.edit(&Scope::Bot(lab.study.clone()), &saved.id, "Study plan, edited").unwrap();
    assert_eq!(links.undo(&lab.stores(), "codex", None, &[]).unwrap_err().kind, "links_undo_changed");
    assert_eq!(lab.model.list(&Scope::Bot(lab.study.clone())).unwrap().notes[0].text, "Study plan, edited");
    assert!(links.view(&lab.stores(), "codex").undo.is_none());
}

#[test]
fn no_one_click_after_a_memory_of_the_run_is_gone_or_a_note_moved() {
    let mut lab = Lab::new();
    lab.owner.add(&Scope::All, "ONE").unwrap();
    let gone = lab.owner.add(&Scope::All, "GONE").unwrap();
    let run = lab.run();
    assert!(may_add(&run, &Scope::All, &lab.stores()));
    lab.owner.delete(&Scope::All, &gone.id).unwrap();
    assert!(!may_add(&run, &Scope::All, &lab.stores()));

    // a category rule: the note moves to a category no one may read
    let (study, other) = (lab.study.clone(), lab.other.clone());
    let id = lab.vault.create("Team", "Moved", &[], "MOVED").unwrap().id;
    for agent in [DEFAULT_AGENT, &study, &other] {
        lab.access.rules.push(Rule { subject: format!("agent:{agent}"), kind: RuleKind::Folder, target: "Team".into(), mode: Mode::Read, level: Level::Relevant });
    }
    lab.access.shared.insert(id.clone()); // a category rule reaches shared notes only
    lab.access.save(&lab.dir).unwrap();
    let run = lab.run();
    assert!(run.items.iter().any(|i| matches!(i.source, Source::Note { .. })));
    assert!(may_add(&run, &Scope::All, &lab.stores()));
    // moved in Finder: the same file and words, another category
    fs::rename(lab.dir.join("notes/Team"), lab.dir.join("notes/Private")).unwrap();
    lab.vault.reindex().unwrap();
    assert_eq!(lab.vault.owner_summary(&id).unwrap().folder, "Private");
    assert!(!may_add(&run, &Scope::All, &lab.stores()));
}

#[test]
fn a_bot_being_deleted_is_not_sent_not_offered_and_not_written() {
    let lab = Lab::new();
    let study = lab.study.clone();
    lab.owner.add(&Scope::All, "ONE").unwrap();
    let own = lab.owner.add(&Scope::Bot(study.clone()), "STUDY").unwrap();
    let run = lab.run();
    lab.bots.mark_deleting(&study).unwrap();
    assert!(!prompt(&lab.run().items).contains("STUDY"));
    assert!(!may_add(&run, &Scope::Bot(study.clone()), &lab.stores()));
    let step = Step { scope: Scope::Bot(study), before: Some(own), after: None, at: 0 };
    assert!(swap(&lab.owner, &lab.model, &[step]).is_err());
}

/// Saying yes does not skip the check of what is saved now
#[test]
fn a_click_that_must_be_confirmed_writes_nothing_without_it() {
    use super::session::{Act, Links};
    let mut lab = Lab::new();
    lab.owner.add(&Scope::All, "MINE").unwrap();
    let web = lab.model.add_model(&Scope::All, "FROMWEB", "codex", "c1", true).unwrap();
    lab.owner.add(&Scope::All, "THREE").unwrap();
    lab.note("Plan", "FOUR in a note", &[DEFAULT_AGENT]);
    let run = lab.run();
    let (mine, from_web) = (of(&run, "MINE"), of(&run, "FROMWEB"));
    let refs = vec![mine.clone(), from_web.clone()];
    let links = Links::default();
    let reply = json!({ "links": [link("conflict", &[&mine, &from_web], None)] }).to_string();
    let seen = links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap().result.unwrap();
    assert_eq!(seen.cards[0].offers.confirm, [from_web.clone()]);
    let keep = |confirmed| links.change(links.leaves(), &lab.stores(), "codex", seen.at, Kind::Conflict, &refs, Act::Keep { item: from_web.clone(), confirmed }).map(|_| ()).map_err(|e| e.kind);
    let before = lab.all();
    assert_eq!(keep(false), Err("memory_not_allowed"));
    assert_eq!(lab.all(), before);
    // the one to keep was edited while the question was open
    lab.model.edit(&Scope::All, &web.id, "FROMWEB, edited").unwrap();
    let now = lab.all();
    assert_eq!(keep(true), Err("links_changed"));
    assert_eq!(lab.all(), now);
}

/// A draft may quote any item that was sent: once one is deleted, one click can't bring its words back
#[test]
fn a_draft_is_not_added_in_one_click_after_an_item_it_quotes_is_deleted() {
    use super::session::{Act, Links};
    let lab = Lab::new();
    lab.owner.add(&Scope::All, "ONE").unwrap();
    lab.owner.add(&Scope::All, "TWO").unwrap();
    let three = lab.owner.add(&Scope::All, "the door code is in the drawer").unwrap();
    lab.owner.add(&Scope::All, "FOUR").unwrap();
    let run = lab.run();
    let refs = vec![of(&run, "ONE"), of(&run, "TWO")];
    let links = Links::default();
    let reply = json!({ "links": [link("idea", &[&refs[0], &refs[1]], Some("Note that the door code is in the drawer"))] }).to_string();
    let seen = links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap().result.unwrap();
    assert!(seen.cards[0].offers.add);
    lab.owner.delete(&Scope::All, &three.id).unwrap();
    let now = links.view(&lab.stores(), "codex").result.unwrap();
    // "Edit…" is left: the owner reads the text before it is saved
    assert!(!now.cards[0].offers.add && now.cards[0].offers.edit && now.cards[0].card.tagged == seen.cards[0].card.tagged);
    let before = lab.all();
    assert_eq!(links.change(links.leaves(), &lab.stores(), "codex", seen.at, Kind::Idea, &refs, Act::Add).unwrap_err().kind, "links_changed");
    assert_eq!(lab.all(), before);
}

#[test]
fn a_card_goes_when_its_text_or_its_note_access_changes() {
    use super::session::Links;
    let mut lab = Lab::new();
    let one = lab.owner.add(&Scope::All, "ONE").unwrap();
    lab.owner.add(&Scope::All, "TWO").unwrap();
    let edited = lab.note("Edited", "THREE in a note", &[DEFAULT_AGENT]);
    let shared = lab.note("Shared", "FOUR in a note", &[DEFAULT_AGENT]);
    lab.owner.add(&Scope::All, "FIVE").unwrap();
    let links = Links::default();
    let run = lab.run();
    let reply = json!({ "links": [
        link("related", &[&of(&run, "ONE"), &of(&run, "TWO")], None),
        link("related", &[&of(&run, "THREE"), &of(&run, "TWO")], None),
        link("related", &[&of(&run, "FOUR"), &of(&run, "FIVE")], None),
    ] })
    .to_string();
    links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap();
    let cards = |lab: &Lab| links.view(&lab.stores(), "codex").result.unwrap().cards.len();
    assert_eq!(cards(&lab), 3);
    lab.owner.edit(&Scope::All, &one.id, "ONE, edited").unwrap();
    assert_eq!(cards(&lab), 2);
    let rev = lab.vault.owner_summary(&edited).unwrap().rev;
    lab.vault.update(&edited, &rev, "Edited", &[], "THREE, edited").unwrap();
    assert_eq!(cards(&lab), 1);
    // another bot may read it now: the same words, but not the note that was read
    lab.access.rules.push(Rule { subject: format!("agent:{}", lab.study), kind: RuleKind::Note, target: shared, mode: Mode::Read, level: Level::Relevant });
    lab.access.save(&lab.dir).unwrap();
    assert_eq!(cards(&lab), 0);
}

/// Each item is still there, but no one bot reads both any more
#[test]
fn a_card_with_no_common_reader_left_goes() {
    use super::session::Links;
    let mut lab = Lab::new();
    let more = lab.bots.add(&Bot { name: "Morebot".into(), role: "Tag".into(), color: 2, ..Bot::default_bot() }).unwrap().id;
    let third = lab.bots.add(&Bot { name: "Thirdbot".into(), role: "Tag".into(), color: 2, ..Bot::default_bot() }).unwrap().id;
    let study = lab.study.clone();
    lab.note("Left", "LEFT in a note", &[&study, &more]);
    lab.note("Right", "RIGHT in a note", &[&study, &third]);
    lab.owner.add(&Scope::All, "ONE").unwrap();
    lab.owner.add(&Scope::All, "TWO").unwrap();
    let links = Links::default();
    let run = lab.run();
    let reply = json!({ "links": [link("related", &[&of(&run, "LEFT"), &of(&run, "RIGHT")], None)] }).to_string();
    links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap();
    lab.bots.mark_deleting(&study).unwrap();
    let view = links.view(&lab.stores(), "codex").result.unwrap();
    assert_eq!((view.items.len(), view.cards.len()), (4, 0));
}

/// The screen says which memory it was, and whether it was edited or deleted
#[test]
fn a_refused_click_and_a_blocked_undo_say_what_happened() {
    use super::session::{Act, Links};
    let lab = Lab::new();
    let ids: Vec<String> = ["ONE", "TWO", "THREE", "FOUR"].iter().map(|t| lab.owner.add(&Scope::All, t).unwrap().id).collect();
    let run = lab.run();
    let (one, two) = (of(&run, "ONE"), of(&run, "TWO"));
    let refs = vec![one.clone(), two.clone()];
    let links = Links::default();
    let reply = json!({ "links": [link("conflict", &[&one, &two], None)] }).to_string();
    let at = || links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap().result.unwrap().at;
    let keep = |at| links.change(links.leaves(), &lab.stores(), "codex", at, Kind::Conflict, &refs, Act::Keep { item: one.clone(), confirmed: false });
    let why = |r: Result<super::session::View, ErrorPayload>| r.map(|_| ()).map_err(|e| (e.kind, e.message)).unwrap_err();

    let first = at();
    lab.owner.edit(&Scope::All, &ids[0], "ONE, edited").unwrap();
    assert_eq!(why(keep(first)), ("links_changed", one.clone()));
    lab.owner.edit(&Scope::All, &ids[0], "ONE").unwrap();

    let gone = lab.owner.list(&Scope::All).unwrap().notes.into_iter().find(|n| n.id == ids[1]).unwrap();
    let restore = || swap(&lab.owner, &lab.model, &[Step { scope: Scope::All, before: None, after: Some(gone.clone()), at: 1 }]).is_ok();
    let second = at();
    lab.owner.delete(&Scope::All, &ids[1]).unwrap();
    assert_eq!(why(keep(second)), ("links_deleted", two.clone()));
    assert!(restore());

    // the click deletes TWO; then what it left, or what it removed, is changed elsewhere
    let undo = |elsewhere: &dyn Fn(), expected: &str| {
        keep(at()).unwrap();
        elsewhere();
        assert_eq!(why(links.undo(&lab.stores(), "codex", None, &[])), ("links_undo_changed", expected.to_owned()));
    };
    undo(&|| drop(lab.owner.edit(&Scope::All, &ids[0], "ONE, after").unwrap()), "edited");
    lab.owner.edit(&Scope::All, &ids[0], "ONE").unwrap();
    assert!(restore());
    undo(&|| assert!(restore()), "back");
    undo(&|| drop(lab.owner.delete(&Scope::All, &ids[0]).unwrap()), "deleted");
}

/// A bot that was deleted takes its step with it, and the step before it can still be undone. A click for a page that
/// was left keeps no Undo.
#[test]
fn a_step_that_can_never_be_undone_does_not_block_the_one_before() {
    use super::session::{Act, Links};
    let lab = Lab::new();
    for text in ["ONE", "TWO", "THREE", "FOUR"] {
        lab.owner.add(&Scope::All, text).unwrap();
    }
    lab.owner.add(&Scope::Bot(lab.study.clone()), "STUDY").unwrap();
    let run = lab.run();
    let pair = vec![of(&run, "ONE"), of(&run, "TWO")];
    let cross = vec![of(&run, "THREE"), of(&run, "STUDY")];
    let reply = json!({ "links": [link("conflict", &[&pair[0], &pair[1]], None), link("duplicate", &[&cross[0], &cross[1]], None)] }).to_string();
    let links = Links::default();
    let at = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap().result.unwrap().at;
    let since = links.leaves();
    links.change(since, &lab.stores(), "codex", at, Kind::Conflict, &pair, Act::Keep { item: pair[0].clone(), confirmed: false }).unwrap();
    links.change(since, &lab.stores(), "codex", at, Kind::Duplicate, &cross, Act::Delete { item: cross[1].clone(), confirmed: false, loses: None }).unwrap();
    lab.bots.mark_deleting(&lab.study).unwrap();
    let e = links.undo(&lab.stores(), "codex", None, &[]).unwrap_err();
    assert_eq!((e.kind, e.message.as_str()), ("links_undo_changed", "bot"));
    let seen = links.undo(&lab.stores(), "codex", None, &[]).unwrap();
    assert!(seen.undo.is_none() && lab.all().0.len() == 4);

    // clicked before the page was left, written after it
    let at = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap().result.unwrap().at;
    let run = lab.run();
    let pair = vec![of(&run, "ONE"), of(&run, "TWO")];
    links.leave();
    let seen = links.change(since, &lab.stores(), "codex", at, Kind::Conflict, &pair, Act::Keep { item: pair[0].clone(), confirmed: false }).unwrap();
    assert!(seen.undo.is_none() && lab.all().0.len() == 3);
}

/// The bot the way the app deletes it: marked, its two memory files, then its record
fn delete_bot(lab: &Lab) {
    lab.bots.mark_deleting(&lab.study).unwrap();
    lab.owner.forget_bot(&lab.study).unwrap();
    lab.model.forget_bot(&lab.study).unwrap();
    lab.bots.remove(&lab.study).unwrap();
}

/// "Edit…" of one card, saved for `bot` (none: All chats)
fn saved(lab: &Lab, links: &super::session::Links, kind: &str, refs: &[String], bot: Option<&str>) {
    use super::session::Act;
    let reply = json!({ "links": [link(kind, &refs.iter().map(String::as_str).collect::<Vec<_>>(), None)] }).to_string();
    let at = links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap().result.unwrap().at;
    let kind = if kind == "stale" { Kind::Stale } else { Kind::Duplicate };
    links.change(links.leaves(), &lab.stores(), "codex", at, kind, refs, Act::Save { bot: bot.map(str::to_owned), text: "NEW words".into() }).unwrap();
}

/// The new memory went with its bot, so it counts as taken out: every old one comes back and so does the card
#[test]
fn undo_gives_back_all_chats_memories_after_the_bot_they_were_saved_for_is_deleted() {
    use super::session::Links;
    for (kind, being_deleted) in [("stale", false), ("duplicate", false), ("duplicate", true)] {
        let lab = Lab::new();
        for text in ["ONE", "TWO", "THREE", "FOUR", "FIVE"] {
            lab.owner.add(&Scope::All, text).unwrap();
        }
        let run = lab.run();
        let refs = vec![of(&run, "ONE"), of(&run, "TWO")];
        let before = lab.all();
        let links = Links::default();
        saved(&lab, &links, kind, &refs, Some(&lab.study));
        assert_eq!(lab.all().0.len(), if kind == "stale" { 4 } else { 3 });
        if being_deleted {
            lab.bots.mark_deleting(&lab.study).unwrap();
        } else {
            delete_bot(&lab);
        }
        // no room yet: nothing is written and the step stays
        let mut fill = vec![];
        while let Ok(n) = lab.owner.add(&Scope::All, &format!("{} {}", fill.len(), "y".repeat(450))) {
            fill.push(n.id);
        }
        while let Ok(n) = lab.owner.add(&Scope::All, &format!("z{}", fill.len())) {
            fill.push(n.id);
        }
        let full = lab.all();
        assert_ne!(links.undo(&lab.stores(), "codex", None, &[]).unwrap_err().kind, "links_undo_changed");
        assert_eq!(lab.all(), full);
        for id in fill {
            lab.owner.delete(&Scope::All, &id).unwrap();
        }
        let seen = links.undo(&lab.stores(), "codex", None, &[]).unwrap();
        assert!(seen.undo.is_none() && lab.all() == before, "{kind}");
        assert_eq!(seen.result.unwrap().cards.len(), 1);
    }
}

/// An old memory of a deleted bot can't come back, so what was saved for All chats stays
#[test]
fn undo_writes_nothing_after_the_bot_of_an_old_memory_is_deleted() {
    use super::session::Links;
    for being_deleted in [false, true] {
        let lab = Lab::new();
        for text in ["THREE", "FOUR", "FIVE"] {
            lab.owner.add(&Scope::All, text).unwrap();
        }
        for text in ["ONE", "TWO"] {
            lab.owner.add(&Scope::Bot(lab.study.clone()), text).unwrap();
        }
        let run = lab.run();
        let links = Links::default();
        saved(&lab, &links, "duplicate", &[of(&run, "ONE"), of(&run, "TWO")], None);
        if being_deleted {
            lab.bots.mark_deleting(&lab.study).unwrap();
        } else {
            delete_bot(&lab);
        }
        let now = lab.all();
        let e = links.undo(&lab.stores(), "codex", None, &[]).unwrap_err();
        assert_eq!((e.kind, e.message.as_str()), ("links_undo_changed", "bot"));
        assert_eq!(lab.all(), now);
        assert!(now.0.iter().any(|n| n.text == "NEW words"));
        assert!(links.view(&lab.stores(), "codex").undo.is_none(), "the step is dropped");
    }
}

/// With the bot still there a later edit stops Undo as before, and an unreadable list of bots keeps the step
#[test]
fn undo_of_a_save_for_a_bot_waits_for_a_readable_list_and_keeps_a_later_edit() {
    use super::session::Links;
    let lab = Lab::new();
    for text in ["ONE", "TWO", "THREE", "FOUR", "FIVE"] {
        lab.owner.add(&Scope::All, text).unwrap();
    }
    let run = lab.run();
    let links = Links::default();
    saved(&lab, &links, "stale", &[of(&run, "ONE"), of(&run, "TWO")], Some(&lab.study));
    let (file, scope) = (lab.dir.join("bots/bots.json"), Scope::Bot(lab.study.clone()));
    let good = fs::read(&file).unwrap();
    fs::write(&file, "no").unwrap();
    let now = lab.all();
    assert_eq!(links.undo(&lab.stores(), "codex", None, &[]).unwrap_err().kind, "memory_unavailable");
    assert_eq!(lab.all(), now);
    fs::write(&file, good).unwrap();
    // a list that is gone altogether, with the bot's memories still on disk
    fs::rename(&file, file.with_extension("away")).unwrap();
    let kept = lab.owner.list(&scope).unwrap().notes;
    assert_eq!(links.undo(&lab.stores(), "codex", None, &[]).unwrap_err().kind, "memory_unavailable");
    assert_eq!((lab.all(), lab.owner.list(&scope).unwrap().notes), (now.clone(), kept));
    fs::rename(file.with_extension("away"), &file).unwrap();
    assert!(links.view(&lab.stores(), "codex").undo.is_some(), "the step is kept");
    let id = lab.owner.list(&scope).unwrap().notes[0].id.clone();
    lab.owner.edit(&scope, &id, "edited since").unwrap();
    let e = links.undo(&lab.stores(), "codex", None, &[]).unwrap_err();
    assert_eq!((e.kind, e.message.as_str()), ("links_undo_changed", "edited"));
    assert_eq!(lab.all(), now);
}

#[test]
fn a_bot_deleted_while_undo_writes_does_not_lose_the_old_memories() {
    use super::session::{BETWEEN, Links};
    let lab = Lab::new();
    for text in ["ONE", "TWO", "THREE", "FOUR", "FIVE"] {
        lab.owner.add(&Scope::All, text).unwrap();
    }
    let run = lab.run();
    let before = lab.all();
    let links = Links::default();
    saved(&lab, &links, "stale", &[of(&run, "ONE"), of(&run, "TWO")], Some(&lab.study));
    let (bots, dir, study) = (lab.bots.clone(), lab.dir.clone(), lab.study.clone());
    BETWEEN.set(Some(Box::new(move || {
        bots.mark_deleting(&study).unwrap();
        Memory::at(&dir).with_bots(bots.clone()).forget_bot(&study).unwrap();
    })));
    links.undo(&lab.stores(), "codex", None, &[]).unwrap();
    assert_eq!(lab.all(), before);
}

/// A memory of a deleted bot that the save left as it was is not asked about
#[test]
fn undo_is_not_stopped_by_an_untouched_memory_of_a_deleted_bot() {
    use super::session::{Act, Links};
    let lab = Lab::new();
    for text in ["ONE", "THREE", "FOUR", "FIVE"] {
        lab.owner.add(&Scope::All, text).unwrap();
    }
    lab.owner.add(&Scope::Bot(lab.study.clone()), "TWO").unwrap();
    let run = lab.run();
    let refs = vec![of(&run, "ONE"), of(&run, "TWO")];
    let before = lab.all();
    let links = Links::default();
    let reply = json!({ "links": [link("idea", &[&refs[0], &refs[1]], Some("DRAFT"))] }).to_string();
    let at = links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap().result.unwrap().at;
    links.change(links.leaves(), &lab.stores(), "codex", at, Kind::Idea, &refs, Act::Save { bot: None, text: "NEW words".into() }).unwrap();
    delete_bot(&lab);
    links.undo(&lab.stores(), "codex", None, &[]).unwrap();
    assert_eq!(lab.all(), before);
}

/// An Undo that fails after the page was left does not come back on the next visit
#[test]
fn a_page_left_while_undo_fails_keeps_no_undo() {
    use super::session::{BETWEEN, Links};
    use std::os::unix::fs::PermissionsExt;
    let lab = Lab::new();
    for text in ["ONE", "TWO", "THREE", "FOUR", "FIVE"] {
        lab.owner.add(&Scope::All, text).unwrap();
    }
    let run = lab.run();
    let links = Arc::new(Links::default());
    saved(&lab, &links, "stale", &[of(&run, "ONE"), of(&run, "TWO")], None);
    let file = lab.dir.join("memory/global.json");
    let mode = |mode| fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
    let (page, path) = (links.clone(), file.clone());
    BETWEEN.set(Some(Box::new(move || {
        page.leave();
        fs::set_permissions(path, fs::Permissions::from_mode(0o400)).unwrap();
    })));
    assert!(links.undo(&lab.stores(), "codex", None, &[]).is_err());
    mode(0o600);
    assert!(links.view(&lab.stores(), "codex").undo.is_none());
}

/// Who reads it can't be told: the delete still asks, and names no one
#[test]
fn who_loses_the_note_is_empty_while_the_bots_or_the_rules_cannot_be_read() {
    use super::{Loses, loses};
    for file in ["bots/bots.json", "access.json"] {
        let mut lab = Lab::new();
        lab.note("Plan", "NOTE", &["default"]);
        for text in ["ONE", "TWO", "THREE"] {
            lab.owner.add(&Scope::All, text).unwrap();
        }
        let run = lab.run();
        let card = lab.parse(&run, json!([link("duplicate", &[&of(&run, "ONE"), &of(&run, "NOTE")], None)])).remove(0);
        assert!(!loses(&run, &card, &lab.stores()).unwrap().bots.is_empty());
        fs::write(lab.dir.join(file), "no").unwrap();
        assert_eq!(loses(&run, &card, &lab.stores()), Some(Loses::default()), "{file}");
    }
}

/// An old change taken back after a new run puts no old card into the new result
#[test]
fn an_undo_after_a_new_run_brings_no_old_card() {
    use super::session::{Act, Links};
    let mut lab = Lab::new();
    let run = four(&mut lab);
    let refs = vec![of(&run, "ONE"), of(&run, "TWO")];
    let links = Links::default();
    let reply = json!({ "links": [link("conflict", &[&refs[0], &refs[1]], None)] }).to_string();
    let at = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap().result.unwrap().at;
    links.change(links.leaves(), &lab.stores(), "codex", at, Kind::Conflict, &refs, Act::Keep { item: refs[0].clone(), confirmed: false }).unwrap();
    for i in 0..2 {
        lab.owner.add(&Scope::All, &format!("MORE {i}")).unwrap();
    }
    std::thread::sleep(std::time::Duration::from_millis(2)); // a run is named by its time
    links.run(&lab.stores(), "codex", |_| Ok(json!({ "links": [] }).to_string())).unwrap();
    let seen = links.undo(&lab.stores(), "codex", None, &[]).unwrap();
    assert!(seen.undo.is_none() && seen.result.unwrap().cards.is_empty());
}

/// "Add memory" is for an idea with a suggested text, and nothing else
#[test]
fn only_an_idea_with_a_draft_can_be_added() {
    use super::session::{Act, Links};
    let mut lab = Lab::new();
    let run = four(&mut lab);
    let refs = vec![of(&run, "ONE"), of(&run, "TWO")];
    for reply in [link("duplicate", &[&refs[0], &refs[1]], Some("Both")), link("idea", &[&refs[0], &refs[1]], None)] {
        let kind = if reply["type"] == "idea" { Kind::Idea } else { Kind::Duplicate };
        let reply = json!({ "links": [reply] }).to_string();
        let links = Links::default();
        let seen = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap().result.unwrap();
        assert!(!seen.cards[0].offers.add);
        let before = lab.all();
        assert_eq!(links.change(links.leaves(), &lab.stores(), "codex", seen.at, kind, &refs, Act::Add).unwrap_err().kind, "links_changed");
        assert_eq!(lab.all(), before);
    }
}

/// A memory beside a note: its delete asks when any reader of the memory, on either engine, can't read the note
#[test]
fn deleting_a_memory_asks_when_the_note_does_not_reach_all_its_readers() {
    use super::Loses;
    use super::session::{Act, Links};
    // who the note is shared with, an engine limit, and what the card then says
    let all = ["default", "study", "other"];
    let default = Bot::default_bot().name;
    for (shared, limited, lose) in [
        (&["default", "study"][..], false, Some(vec!["Otherbot"])), // a Claude bot, on a Codex run
        (&["default", "other"][..], false, Some(vec!["Studybot"])),
        (&["study", "other"][..], false, Some(vec![&*default])),
        (&all[..], true, Some(vec![])),
        (&all[..], false, None),
    ] {
        let mut lab = Lab::new();
        let agents: Vec<String> = shared.iter().map(|a| match *a { "study" => lab.study.clone(), "other" => lab.other.clone(), a => a.to_owned() }).collect();
        let note = lab.note("Plan", "NOTE", &agents.iter().map(String::as_str).collect::<Vec<_>>());
        if limited {
            lab.access.engines.insert(note, vec!["codex".into()]);
            lab.access.save(&lab.dir).unwrap();
        }
        for text in ["ONE", "TWO", "THREE"] {
            lab.owner.add(&Scope::All, text).unwrap();
        }
        let run = lab.run();
        let refs = vec![of(&run, "ONE"), of(&run, "NOTE")];
        let reply = json!({ "links": [link("duplicate", &[&refs[0], &refs[1]], None)] }).to_string();
        let links = Links::default();
        let seen = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap().result.unwrap();
        let offers = &seen.cards[0].offers;
        let want = lose.map(|bots| Loses { bots: bots.into_iter().map(str::to_owned).collect(), limited });
        assert_eq!(offers.loses, want, "{shared:?} {limited}");
        assert_eq!(offers.confirm, if want.is_some() { vec![refs[0].clone()] } else { vec![] });
        let delete = |confirmed| links.change(links.leaves(), &lab.stores(), "codex", seen.at, Kind::Duplicate, &refs, Act::Delete { item: refs[0].clone(), confirmed, loses: want.clone() }).map(|_| ()).map_err(|e| e.kind);
        let before = lab.all();
        if want.is_some() {
            assert_eq!(delete(false), Err("links_confirm"));
            assert_eq!(lab.all(), before);
        }
        assert_eq!(delete(want.is_some()), Ok(()));
        assert_eq!(lab.all().0.len(), 2);
    }
}

/// Who reads the note is asked again at the click: a yes to an older question deletes nothing
#[test]
fn a_change_of_readers_after_the_card_was_shown_stops_the_delete() {
    use super::Loses;
    use super::session::{Act, Links};
    let mut lab = Lab::new();
    let agents = ["default".to_owned(), lab.study.clone(), lab.other.clone()];
    let note = lab.note("Plan", "NOTE", &agents.iter().map(String::as_str).collect::<Vec<_>>());
    for text in ["ONE", "TWO", "THREE"] {
        lab.owner.add(&Scope::All, text).unwrap();
    }
    let run = lab.run();
    let refs = vec![of(&run, "ONE"), of(&run, "NOTE")];
    let reply = json!({ "links": [link("duplicate", &[&refs[0], &refs[1]], None)] }).to_string();
    let links = Links::default();
    let at = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap().result.unwrap().at;
    let delete = |lab: &Lab, loses: Option<Loses>| links.change(links.leaves(), &lab.stores(), "codex", at, Kind::Duplicate, &refs, Act::Delete { item: refs[0].clone(), confirmed: true, loses }).map(|_| ()).map_err(|e| e.kind);
    let shown = |lab: &Lab| links.view(&lab.stores(), "codex").result.unwrap().cards[0].offers.loses.clone();
    let bot = |name: &str| lab.bots.add(&Bot { name: name.into(), role: "Tag".into(), color: 3, ..Bot::default_bot() }).unwrap();
    let before = lab.all();
    // a bot made after the run can't read the note: nothing on the card changed, the click still asks
    bot("Newbot");
    assert_eq!(delete(&lab, None), Err("links_confirm"));
    let first = shown(&lab);
    assert_eq!(first.as_ref().unwrap().bots, ["Newbot"]);
    // one more since the question: its name was never shown
    bot("Later");
    assert_eq!(delete(&lab, first), Err("links_confirm"));
    let second = shown(&lab);
    // the note's own access changes while the owner is asked: saying yes does not skip the check
    lab.access.rules.retain(|r| r.target != note || r.subject != format!("agent:{}", agents[2]));
    lab.access.save(&lab.dir).unwrap();
    assert_eq!(delete(&lab, second), Err("links_moved"));
    assert_eq!(lab.all(), before);
}

/// A bot on its way out is not asked about
#[test]
fn a_bot_being_deleted_is_not_a_reader() {
    let mut lab = Lab::new();
    let study = lab.study.clone();
    lab.note("Plan", "NOTE", &["default", &study]);
    for text in ["ONE", "TWO", "THREE"] {
        lab.owner.add(&Scope::All, text).unwrap();
    }
    let run = lab.run();
    let refs = [of(&run, "ONE"), of(&run, "NOTE")];
    let card = lab.parse(&run, json!([link("duplicate", &[&refs[0], &refs[1]], None)])).remove(0);
    assert_eq!(super::loses(&run, &card, &lab.stores()).unwrap().bots, ["Otherbot"]);
    lab.bots.mark_deleting(&lab.other).unwrap();
    assert_eq!(super::loses(&run, &card, &lab.stores()), None);
}

mod journeys {
    use super::super::Loses;
    use super::super::session::{Act, Did, Links};
    use super::*;

    fn tree(dir: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
        let (mut out, mut todo) = (vec![], vec![dir.to_path_buf()]);
        while let Some(d) = todo.pop() {
            for e in fs::read_dir(d).unwrap().flatten() {
                if e.path().is_dir() { todo.push(e.path()) } else { out.push((e.path(), fs::read(e.path()).unwrap())) }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn note_edited_past_the_first_thousand_characters() {
        let mut lab = Lab::new();
        lab.owner.add(&Scope::All, "ONE").unwrap();
        lab.owner.add(&Scope::All, "TWO").unwrap();
        lab.owner.add(&Scope::All, "THREE").unwrap();
        let body = format!("FOUR {}", "word ".repeat(400));
        let id = lab.note("Plan", &body, &[DEFAULT_AGENT]);
        let run = lab.run();
        let refs = vec![of(&run, "THREE"), of(&run, "FOUR")];
        let links = Links::default();
        let reply = json!({ "links": [link("conflict", &[&refs[0], &refs[1]], None)] }).to_string();
        let at = links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap().result.unwrap().at;
        let rev = lab.vault.owner_summary(&id).unwrap().rev;
        lab.vault.update(&id, &rev, "Plan", &[], &format!("{body}and one more")).unwrap();
        let before = tree(&lab.dir);
        let e = links.change(links.leaves(), &lab.stores(), "codex", at, Kind::Conflict, &refs, Act::Delete { item: refs[0].clone(), confirmed: true, loses: None }).unwrap_err();
        assert_eq!((e.kind, e.message), ("links_changed", refs[1].clone()));
        assert!(tree(&lab.dir) == before);
    }

    #[test]
    fn undo_that_does_not_fit_stays_and_works_later() {
        let lab = Lab::new();
        for t in ["ONE", "THREE", "FOUR"] { lab.owner.add(&Scope::All, t).unwrap(); }
        let long = format!("TWO {}", "x".repeat(400));
        lab.owner.add(&Scope::All, &long).unwrap();
        let run = lab.run();
        let refs = vec![of(&run, "ONE"), of(&run, "TWO")];
        let links = Links::default();
        let reply = json!({ "links": [link("conflict", &[&refs[0], &refs[1]], None)] }).to_string();
        let at = links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap().result.unwrap().at;
        links.change(links.leaves(), &lab.stores(), "codex", at, Kind::Conflict, &refs, Act::Keep { item: refs[0].clone(), confirmed: false }).unwrap();
        let mut fill = vec![];
        while let Ok(n) = lab.owner.add(&Scope::All, &format!("{} {}", fill.len(), "y".repeat(450))) { fill.push(n.id); }
        let now = lab.all();
        let e = links.undo(&lab.stores(), "codex", None, &[]).unwrap_err();
        assert_ne!(e.kind, "links_undo_changed");
        assert_eq!(lab.all(), now);
        assert!(links.view(&lab.stores(), "codex").undo.is_some(), "the step is kept");
        for id in fill { lab.owner.delete(&Scope::All, &id).unwrap(); }
        assert!(links.undo(&lab.stores(), "codex", None, &[]).unwrap().undo.is_none());
        assert!(lab.all().0.iter().any(|n| n.text == long));
    }

    #[test]
    fn tag_pin_source_and_place_come_back_and_a_merge_is_whole() {
        let lab = Lab::new();
        lab.owner.add(&Scope::All, "ONE").unwrap();
        let web = lab.model.add_model(&Scope::All, "FROMWEB", "claude", "c9", true).unwrap();
        lab.model.set_pinned(&Scope::All, &web.id, true, 0).unwrap();
        lab.model.add_model(&Scope::All, "OWNWORDS", "codex", "c2", false).unwrap();
        lab.owner.add(&Scope::All, "THREE").unwrap();
        let start = lab.all();
        let run = lab.run();
        let (one, w, o, t) = (of(&run, "ONE"), of(&run, "FROMWEB"), of(&run, "OWNWORDS"), of(&run, "THREE"));
        let (c, d) = (vec![one.clone(), w.clone()], vec![o.clone(), t.clone()]);
        let links = Links::default();
        let reply = json!({ "links": [link("conflict", &[&c[0], &c[1]], None), link("duplicate", &[&d[0], &d[1]], Some("a draft"))] }).to_string();
        let at = links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap().result.unwrap().at;
        let go = |k, r: &[String], act| links.change(links.leaves(), &lab.stores(), "codex", at, k, r, act).map(|v| v.undo.unwrap());
        let line = go(Kind::Conflict, &c, Act::Delete { item: w.clone(), confirmed: true, loses: None });
        assert!(line.is_err(), "a conflict of one scope offers no Delete");
        let line = go(Kind::Conflict, &c, Act::Keep { item: one.clone(), confirmed: false }).unwrap();
        assert_eq!((line.did, line.pin_left), (Did::Deleted, false));
        // the draft as it was: the model's, tagged; two memories into one
        let line = go(Kind::Duplicate, &d, Act::Save { bot: None, text: "  a draft ".into() }).unwrap();
        assert_eq!(line.did, Did::Merged);
        let saved = lab.all().1.into_iter().find(|n| n.text == "a draft").unwrap();
        let by = saved.by.unwrap();
        assert!(by.outside && by.chat_id == CHAT_ID);
        assert_eq!((lab.all().0.len(), lab.all().1.len()), (1, 1));
        // newest first
        links.undo(&lab.stores(), "codex", None, &[]).unwrap();
        assert_eq!((lab.all().0.len(), lab.all().1.len()), (2, 1));
        let last = links.undo(&lab.stores(), "codex", None, &[]).unwrap();
        assert!(last.undo.is_none());
        assert_eq!(lab.all(), start);
        // words the owner changed are the owner's
        go(Kind::Duplicate, &d, Act::Save { bot: None, text: "a draft, mine".into() }).unwrap();
        assert!(lab.all().0.iter().any(|n| n.text == "a draft, mine"));
    }

    #[test]
    fn two_clicks_at_once_and_what_only_reads_writes_nothing() {
        let mut lab = Lab::new();
        let run = four(&mut lab);
        let refs = vec![of(&run, "ONE"), of(&run, "TWO")];
        let links = Links::default();
        let reply = json!({ "links": [link("conflict", &[&refs[0], &refs[1]], None)] }).to_string();
        let files = tree(&lab.dir);
        let at = links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap().result.unwrap().at;
        links.view(&lab.stores(), "codex");
        assert!(links.change(links.leaves(), &lab.stores(), "codex", at, Kind::Conflict, &refs, Act::Add).is_err());
        assert!(tree(&lab.dir) == files);
        let (l, r, s) = (&links, &refs, lab.stores());
        let s = &s;
        let done: Vec<bool> = std::thread::scope(|scope| {
            let h: Vec<_> = (0..2).map(|i| scope.spawn(move || l.change(l.leaves(), s, "codex", at, Kind::Conflict, r, Act::Keep { item: r[i].clone(), confirmed: false }).is_ok())).collect();
            h.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(done.iter().filter(|d| **d).count(), 1);
        assert_eq!(lab.all().0.len(), 2);
    }

    fn set(lab: &Lab) { lab.access.save(&lab.dir).unwrap(); }

    #[test]
    fn own_memory_folder_rule_and_narrowed_chat() {
        // a bot's own memory: only that bot counts
        let mut lab = Lab::new();
        let study = lab.study.clone();
        let note = lab.note("Plan", "NOTE", &[&study]);
        lab.owner.add(&Scope::Bot(study.clone()), "MINE").unwrap();
        for t in ["ONE", "TWO"] { lab.owner.add(&Scope::All, t).unwrap(); }
        let run = lab.run();
        let refs = vec![of(&run, "MINE"), of(&run, "NOTE")];
        let reply = json!({ "links": [link("duplicate", &[&refs[0], &refs[1]], None)] }).to_string();
        let links = Links::default();
        let seen = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap().result.unwrap();
        assert!(seen.cards[0].offers.loses.is_none() && seen.cards[0].offers.confirm.is_empty());
        let del = |lab: &Lab, confirmed| links.change(links.leaves(), &lab.stores(), "codex", seen.at, Kind::Duplicate, &refs, Act::Delete { item: refs[0].clone(), confirmed, loses: None }).map(|_| ()).map_err(|e| e.kind);
        // a chat narrowed without the note, made after the card was shown
        lab.access.chat_narrow.insert("some-chat".into(), vec![]);
        set(&lab);
        let l = links.view(&lab.stores(), "codex").result.unwrap().cards[0].offers.loses.clone().unwrap();
        assert!(l.limited && l.bots.is_empty());
        assert_eq!(del(&lab, false), Err("links_confirm"));
        // narrowed with the note in it: the note's own access changed since the run, so the click is refused
        lab.access.chat_narrow.insert("some-chat".into(), vec![note.clone()]);
        set(&lab);
        assert_eq!(del(&lab, true), Err("links_moved"));
    }

    #[test]
    fn folder_rule_taken_away_while_asked() {
        let mut lab = Lab::new();
        let agents = ["default".to_owned(), lab.study.clone(), lab.other.clone()];
        let id = lab.vault.create("Work", "Plan", &[], "NOTE").unwrap().id;
        for a in &agents { lab.access.rules.push(Rule { subject: format!("agent:{a}"), kind: RuleKind::Folder, target: "Work".into(), mode: Mode::Read, level: Level::Relevant }); }
        lab.access.shared.insert(id);
        set(&lab);
        for t in ["ONE", "TWO", "THREE"] { lab.owner.add(&Scope::All, t).unwrap(); }
        let run = lab.run();
        let refs = vec![of(&run, "ONE"), of(&run, "NOTE")];
        let reply = json!({ "links": [link("duplicate", &[&refs[0], &refs[1]], None)] }).to_string();
        let links = Links::default();
        let seen = links.run(&lab.stores(), "codex", |_| Ok(reply.clone())).unwrap().result.unwrap();
        assert!(seen.cards[0].offers.loses.is_none());
        let del = |lab: &Lab, confirmed| links.change(links.leaves(), &lab.stores(), "codex", seen.at, Kind::Duplicate, &refs, Act::Delete { item: refs[0].clone(), confirmed, loses: None }).map(|_| ()).map_err(|e| e.kind);
        let before = lab.all();
        lab.access.rules.retain(|r| r.subject != format!("agent:{}", agents[2]));
        set(&lab);
        assert_eq!(del(&lab, false), Err("links_confirm"));
        assert_eq!(lab.all(), before);
        // access.json that can't be read: nothing goes, confirmed or not
        fs::write(lab.dir.join("access.json"), "{").unwrap();
        assert!(del(&lab, false).is_err() && del(&lab, true).is_err());
        assert_eq!(lab.all(), before);
        // the question named Otherbot; Studybot loses the note too before the yes
        lab.access.rules.retain(|r| r.subject != format!("agent:{}", agents[1]));
        set(&lab);
        // yes to the question as it was, one bot short
        let shown = Some(Loses { bots: vec!["Otherbot".into()], limited: false });
        let yes = links.change(links.leaves(), &lab.stores(), "codex", seen.at, Kind::Duplicate, &refs, Act::Delete { item: refs[0].clone(), confirmed: true, loses: shown });
        assert_eq!(yes.unwrap_err().kind, "links_confirm");
        assert_eq!(lab.all(), before);
    }

    #[test]
    fn leaving_never_waits_and_leaves_nothing() {
        let mut lab = Lab::new();
        let run = four(&mut lab);
        let refs = vec![of(&run, "ONE"), of(&run, "TWO")];
        let links = Links::default();
        let reply = json!({ "links": [link("conflict", &[&refs[0], &refs[1]], None)] }).to_string();
        let at = links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap().result.unwrap().at;
        let since = links.leaves();
        let (l, s, r) = (&links, lab.stores(), &refs);
        let s = &s;
        std::thread::scope(|scope| {
            let h = scope.spawn(move || l.change(since, s, "codex", at, Kind::Conflict, r, Act::Keep { item: r[0].clone(), confirmed: false }).is_ok());
            links.leave();
            assert!(h.join().unwrap());
        });
        assert!(links.view(&lab.stores(), "codex").undo.is_none());
        assert_eq!(lab.all().0.len(), 2);
    }
}

/// Two notes that Default reads, two memories beside them (a run needs four items), and a run with one card of the notes
fn two_notes(kind: &str) -> (Lab, crate::notes::Notes, super::session::Links, u64, Vec<String>, [String; 2]) {
    let mut lab = Lab::new();
    let a = lab.note("Plan", "NOTE-A", &[DEFAULT_AGENT]);
    let b = lab.note("Plan two", "NOTE-B", &[DEFAULT_AGENT]);
    for text in ["ONE", "TWO"] {
        lab.owner.add(&Scope::All, text).unwrap();
    }
    let notes = crate::notes::Notes::at(&lab.dir);
    let run = lab.run();
    let pair = vec![of(&run, "NOTE-A"), of(&run, "NOTE-B")];
    let reply = json!({ "links": [link(kind, &[&pair[0], &pair[1]], Some("no text for two notes"))] }).to_string();
    let links = super::session::Links::default();
    let at = links.run(&lab.stores(), "codex", |_| Ok(reply)).unwrap().result.unwrap().at;
    (lab, notes, links, at, pair, [a, b])
}

fn named<T>(result: Result<T, ErrorPayload>) -> (&'static str, String) {
    result.map(drop).map_err(|e| (e.kind, e.message)).unwrap_err()
}

#[test]
fn two_notes_change_only_on_the_second_press_and_undo_brings_the_card_back() {
    use super::session::{Act, Did};
    use crate::notes::change::Ask;
    let (lab, notes, links, at, pair, [a, b]) = two_notes("duplicate");
    let vault = notes.vault();
    let from = Stores { vault: vault.as_deref(), ..lab.stores() };
    let (kind, since) = (Kind::Duplicate, links.leaves());
    let card = |seen: &super::session::View| seen.result.as_ref().unwrap().cards.iter().map(|c| (c.offers.keep.clone(), c.offers.edit, c.offers.delete.clone(), c.card.draft.clone())).collect::<Vec<_>>();
    let both = vec![(pair.clone(), true, vec![], None)];
    assert_eq!(card(&links.view(&from, "codex")), both);

    // a note is never changed as a memory is, and nothing is applied that was not shown
    for act in [Act::Keep { item: pair[0].clone(), confirmed: true }, Act::Save { bot: None, text: "both".into() }] {
        assert!(links.change(since, &from, "codex", at, kind, &pair, act).is_err());
    }
    assert_eq!(named(links.note_apply(since, &notes, &from, "codex", at, kind, &pair, 1, &[])).0, "links_changed");

    let keep = Ask::Keep { keep: pair[0].clone() };
    let unsaved = [b.clone()];
    assert_eq!(named(links.note_view(&notes, &from, "codex", at, kind, &pair, keep.clone(), &unsaved)), ("links_unsaved", pair[1].clone()));
    let shown = links.note_view(&notes, &from, "codex", at, kind, &pair, keep, &[]).unwrap();
    assert_eq!((shown.view.gone.title.as_str(), shown.view.kept.title.as_str()), ("Plan two", "Plan"));
    assert!(vault.as_deref().unwrap().owner_summary(&b).is_ok(), "the first press writes nothing");
    assert_eq!(named(links.note_apply(since, &notes, &from, "codex", at, kind, &pair, shown.ticket + 1, &[])).0, "links_changed");
    assert_eq!(named(links.note_apply(since, &notes, &from, "codex", at, kind, &pair, shown.ticket, &unsaved)).0, "links_unsaved");

    let seen = links.note_apply(since, &notes, &from, "codex", at, kind, &pair, shown.ticket, &[]).unwrap();
    let line = seen.undo.unwrap();
    assert_eq!((line.did, line.note, line.text.as_str()), (Did::Deleted, true, "Plan two"));
    assert!(seen.result.unwrap().cards.is_empty() && vault.as_deref().unwrap().owner_summary(&b).is_err());
    assert_eq!(named(links.note_apply(since, &notes, &from, "codex", at, kind, &pair, shown.ticket, &[])).0, "links_changed");

    // an unsaved edit keeps the Undo for later
    let open = [a.clone()];
    assert_eq!(named(links.undo(&from, "codex", Some(&notes), &open)).0, "links_unsaved");
    let back = links.undo(&from, "codex", Some(&notes), &[]).unwrap();
    assert!(back.undo.is_none());
    assert_eq!(card(&back), both);

    let start = links.note_start(&notes, &from, "codex", at, kind, &pair, &[]).unwrap();
    let ask = Ask::Edit { kept: start.kept.clone(), text: "NOTE-A and NOTE-B".into(), keep_access: None };
    let shown = links.note_view(&notes, &from, "codex", at, kind, &pair, ask, &[]).unwrap();
    let seen = links.note_apply(since, &notes, &from, "codex", at, kind, &pair, shown.ticket, &[]).unwrap();
    assert_eq!(seen.undo.map(|u| u.did), Some(Did::Merged));
    // the kept note was edited since: the Undo writes nothing and is gone
    let id = &shown.view.kept.id;
    let rev = vault.as_deref().unwrap().owner_summary(id).unwrap().rev;
    notes.update(id, &rev, &shown.view.kept.title, &[], "edited since").unwrap();
    assert_eq!(named(links.undo(&from, "codex", Some(&notes), &[])), ("links_undo_changed", "noteEdited".into()));
    assert!(links.view(&from, "codex").undo.is_none());
}

#[test]
fn a_ticket_is_good_once_and_only_for_the_view_card_and_run_it_was_given_for() {
    use crate::notes::change::Ask;
    let (lab, notes, links, _, pair, [_, b]) = two_notes("duplicate");
    let vault = notes.vault();
    let from = Stores { vault: vault.as_deref(), ..lab.stores() };
    let (since, unsaved) = (links.leaves(), [b]);
    // the same two notes on two cards
    let reply = json!({ "links": [link("duplicate", &[&pair[0], &pair[1]], None), link("conflict", &[&pair[0], &pair[1]], None)] }).to_string();
    let run = || {
        std::thread::sleep(std::time::Duration::from_millis(2)); // a run is named by its time
        links.run(&from, "codex", |_| Ok(reply.clone())).unwrap().result.unwrap().at
    };
    let view = |at: u64, keep: usize| links.note_view(&notes, &from, "codex", at, Kind::Duplicate, &pair, Ask::Keep { keep: pair[keep].clone() }, &[]).unwrap().ticket;
    let apply = |at: u64, kind: Kind, ticket: u64| links.note_apply(since, &notes, &from, "codex", at, kind, &pair, ticket, &[]);
    let at = run();

    assert_eq!(named(links.note_start(&notes, &from, "codex", at, Kind::Duplicate, &pair, &unsaved)).0, "links_unsaved");
    let first = view(at, 0);
    view(at, 1);
    assert_eq!(named(apply(at, Kind::Duplicate, first)).0, "links_changed", "an older view");
    let ticket = view(at, 0);
    assert_eq!(named(apply(at, Kind::Conflict, ticket)).0, "links_changed", "another card");
    let ask = Ask::Keep { keep: pair[0].clone() };
    assert!(links.note_view(&notes, &from, "codex", at, Kind::Duplicate, &pair, ask, &unsaved).is_err());
    assert_eq!(named(apply(at, Kind::Duplicate, ticket)).0, "links_changed", "a view asked after it was refused");
    let ticket = view(at, 0);
    let at = run();
    assert_eq!(named(apply(at, Kind::Duplicate, ticket)).0, "links_changed", "another run");

    let ticket = view(at, 0);
    apply(at, Kind::Duplicate, ticket).unwrap();
    links.undo(&from, "codex", Some(&notes), &[]).unwrap();
    assert_eq!(named(apply(at, Kind::Duplicate, ticket)).0, "links_changed", "used already, though the card is back");
}

#[test]
fn a_conflict_of_two_notes_offers_no_edit_and_its_undo_waits_for_the_vault_but_not_for_a_taken_id() {
    use crate::notes::change::Ask;
    let (lab, notes, links, at, pair, [_, b]) = two_notes("conflict");
    let vault = notes.vault();
    let from = Stores { vault: vault.as_deref(), ..lab.stores() };
    let card = links.view(&from, "codex").result.unwrap().cards.remove(0);
    assert!(!card.offers.edit);
    assert!(super::keep(&lab.run(), &card.card, &pair[0], true).is_err(), "notes are not kept as memories are");

    let ask = Ask::Keep { keep: pair[0].clone() };
    let ticket = links.note_view(&notes, &from, "codex", at, Kind::Conflict, &pair, ask, &[]).unwrap().ticket;
    links.note_apply(links.leaves(), &notes, &from, "codex", at, Kind::Conflict, &pair, ticket, &[]).unwrap();
    assert!(links.undo(&from, "codex", None, &[]).is_err());
    assert!(links.view(&from, "codex").undo.is_some());
    fs::write(lab.dir.join("notes").join(format!("{b}.md")), "---\ntitle: \"Other\"\n---\nput back by hand\n").unwrap();
    assert_eq!(named(links.undo(&from, "codex", Some(&notes), &[])), ("links_undo_changed", "back".into()));
    assert!(links.view(&from, "codex").undo.is_none());
}

#[test]
fn a_note_that_changed_is_told_apart_from_one_that_only_moved() {
    use crate::notes::change::Ask;
    for what in ["moved", "changed", "deleted"] {
        let (lab, notes, links, at, pair, [_, b]) = two_notes("conflict");
        let vault = notes.vault();
        let from = Stores { vault: vault.as_deref(), ..lab.stores() };
        let path = lab.dir.join("notes").join(format!("{b}.md"));
        match what {
            "moved" => {
                fs::create_dir(lab.dir.join("notes/Work")).unwrap();
                fs::rename(&path, lab.dir.join("notes/Work").join(format!("{b}.md"))).unwrap();
            }
            "changed" => fs::write(&path, fs::read_to_string(&path).unwrap().replace("NOTE-B", "NOTE-C")).unwrap(),
            _ => fs::remove_file(&path).unwrap(),
        }
        vault.as_deref().unwrap().refresh();
        let ask = Ask::Keep { keep: pair[0].clone() };
        let got = named(links.note_view(&notes, &from, "codex", at, Kind::Conflict, &pair, ask, &[]));
        assert_eq!(got, (match what { "moved" => "links_moved", "changed" => "links_changed", _ => "links_deleted" }, pair[1].clone()), "{what}");
    }
}

#[test]
fn a_file_still_set_aside_is_counted() {
    let (lab, notes, links, _, _, [a, _]) = two_notes("conflict");
    let vault = notes.vault();
    let from = Stores { vault: vault.as_deref(), ..lab.stores() };
    assert_eq!(links.view(&from, "codex").waiting, 0);
    fs::write(lab.dir.join("notes").join(format!(".links-aside-{a}-{}", "0".repeat(32))), "x").unwrap();
    assert_eq!(links.view(&from, "codex").waiting, 1);
}
