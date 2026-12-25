use super::access::{Access, Bot, Kind, Level, Mode, Rule};
use super::*;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

/// An app data folder for one test, removed on drop
pub(super) struct Data(pub(super) PathBuf);
impl Data {
    pub(super) fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("s18-vault-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(fs::canonicalize(p).unwrap())
    }
    pub(super) fn vault(&self) -> Vault {
        Vault::open(&self.0, None).unwrap()
    }
    pub(super) fn notes(&self) -> PathBuf {
        self.0.join("notes")
    }
}
impl Drop for Data {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) const BOT: Bot = Bot { agent: "a1", engine: "codex", chat: "c0" };

pub(super) fn rule(agent: &str, kind: Kind, target: &str) -> Rule {
    Rule { subject: format!("agent:{agent}"), kind, target: target.into(), mode: Mode::Read, level: Level::Relevant }
}

pub(super) fn access(rules: Vec<Rule>) -> Access {
    Access { rules, ..Access::default() }
}

/// `access` with every note of `v` shared: a folder or label rule only reaches shared notes
pub(super) fn shared_in(v: &Vault, rules: Vec<Rule>) -> Access {
    Access { shared: v.owner_list().into_iter().map(|s| s.id).collect(), ..access(rules) }
}

pub(super) fn new(v: &Vault, folder: &str, title: &str, body: &str) -> Summary {
    v.create(folder, title, &[], body).unwrap()
}

/// A note file written by hand, as an import or another program would
pub(super) fn put(dir: &Path, id: &str, text: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let file = dir.join(format!("{id}.md"));
    fs::write(&file, text).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    file
}

pub(super) const ID_A: &str = "n_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub(super) const ID_B: &str = "n_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

pub(super) fn doc(title: &str, extra: &str, body: &str) -> String {
    format!("---\ntitle: \"{title}\"\n{extra}---\n{body}")
}

pub(super) fn ids(list: &[Summary]) -> Vec<&str> {
    list.iter().map(|s| s.id.as_str()).collect()
}

#[test]
fn a_new_note_is_seen_by_no_bot() {
    let d = Data::new();
    let v = d.vault();
    let a = new(&v, "area3", "Plan", "text [[Other]]");
    assert!(a.id.starts_with("n_") && a.id.len() == 34);
    let none = Access::default();
    assert!(v.list(&none, &BOT).is_empty());
    assert_eq!(v.get(&none, &BOT, &a.id), Err(VaultError::NotFound));
    assert_eq!(v.resolve_link(&none, &BOT, "Plan"), Link::Missing);
    assert!(v.backlinks(&none, &BOT, &a.id).is_empty());
    // the owner sees it, and it reads back as written
    assert_eq!(ids(&v.owner_list()), [a.id.as_str()]);
    let n = v.owner_get(&a.id).unwrap();
    assert_eq!((n.summary.title.as_str(), n.body.as_str(), n.summary.folder.as_str()), ("Plan", "text [[Other]]", "area3"));
    // and still after the app starts again
    assert_eq!(ids(&d.vault().owner_list()), [a.id.as_str()]);
}

#[test]
fn each_rule_kind_grants_only_what_it_names() {
    let d = Data::new();
    let v = d.vault();
    let top = new(&v, "", "Top", "");
    let a = new(&v, "area3", "In area", "");
    let sub = new(&v, "area3/sub", "In sub", "");
    let near = new(&v, "area3x", "Near", "");
    let seen = |acc: &Access, bot: &Bot| {
        let mut acc = acc.clone();
        acc.shared = v.owner_list().into_iter().map(|s| s.id).collect();
        let mut l: Vec<String> = v.list(&acc, bot).into_iter().map(|s| s.title).collect();
        l.sort();
        l
    };
    assert_eq!(seen(&access(vec![rule("a1", Kind::Note, &top.id)]), &BOT), ["Top"]);
    assert_eq!(seen(&access(vec![rule("a1", Kind::Folder, "area3/")]), &BOT), ["In area", "In sub"]);
    assert_eq!(seen(&access(vec![rule("a1", Kind::Folder, "area3/sub")]), &BOT), ["In sub"]);
    // no folder name matches nothing, and a rule for another agent grants nothing
    for target in ["", "/", "//"] {
        assert!(seen(&access(vec![rule("a1", Kind::Folder, target)]), &BOT).is_empty(), "{target:?}");
    }
    let other = access(vec![rule("a2", Kind::Folder, "area3")]);
    assert!(seen(&other, &BOT).is_empty());
    assert_eq!(seen(&other, &Bot { agent: "a2", ..BOT }), ["In area", "In sub"]);
    // a label comes from `labels`, and an unset label or a work folder rule grants nothing
    let mut labelled = access(vec![rule("a1", Kind::Label, "infra")]);
    assert!(seen(&labelled, &BOT).is_empty());
    labelled.labels.insert(near.id.clone(), vec!["infra".into()]);
    assert_eq!(seen(&labelled, &BOT), ["Near"]);
    assert!(seen(&access(vec![rule("a1", Kind::WorkFolder, "/tmp/proj")]), &BOT).is_empty());
    let _ = (a, sub);
}

#[test]
fn nothing_in_a_note_file_grants_rights() {
    let d = Data::new();
    let v = d.vault();
    // a hand-made file claims a label, another note's id and an `access` line
    let extra = format!("tags: [infra]\nid: {ID_B}\naccess: all\nagent: a1\n");
    put(&d.notes(), ID_A, &doc("Claimed", &extra, "body"));
    v.reindex().unwrap();
    let by_label = access(vec![rule("a1", Kind::Label, "infra")]);
    assert!(v.list(&by_label, &BOT).is_empty(), "a `tags:` line is not an owner label");
    // a rule for the id it copied does not reach this file: the file name is the id
    let by_copied_id = access(vec![rule("a1", Kind::Note, ID_B)]);
    assert!(v.list(&by_copied_id, &BOT).is_empty());
    assert_eq!(ids(&v.list(&access(vec![rule("a1", Kind::Note, ID_A)]), &BOT)), [ID_A]);
    // names that are not an id the app issues are not notes at all
    put(&d.notes(), "plain-name", &doc("Plain", "", ""));
    put(&d.notes(), "n_XYZ", &doc("Short", "", ""));
    v.reindex().unwrap();
    assert_eq!(v.owner_list().len(), 1);
}

#[test]
fn the_engine_ceiling_and_the_chat_only_narrow() {
    let d = Data::new();
    let v = d.vault();
    let n = new(&v, "", "N", "");
    let m = new(&v, "", "M", "");
    let mut acc = access(vec![rule("a1", Kind::Folder, "")]); // matches nothing
    acc.rules = vec![rule("a1", Kind::Note, &n.id), rule("a1", Kind::Note, &m.id)];
    assert_eq!(v.list(&acc, &BOT).len(), 2);
    // B11: a ceiling of ["claude"] keeps `codex` out, and an empty ceiling keeps every engine out
    acc.engines.insert(n.id.clone(), vec!["claude".into()]);
    acc.engines.insert(m.id.clone(), vec![]);
    assert!(v.list(&acc, &BOT).is_empty());
    assert_eq!(ids(&v.list(&acc, &Bot { engine: "claude", ..BOT })), [n.id.as_str()]);
    acc.engines.clear();
    // a chat's list narrows; a chat that lists a note nobody granted gets nothing for it
    let other = new(&v, "", "Ungranted", "");
    acc.chat_narrow.insert("c1".into(), vec![n.id.clone(), other.id.clone()]);
    let chat = Bot { chat: "c1", ..BOT };
    assert_eq!(ids(&v.list(&acc, &chat)), [n.id.as_str()]);
    assert_eq!(v.list(&acc, &Bot { chat: "c2", ..BOT }).len(), 2, "a chat with no entry is not narrowed");
    acc.chat_narrow.insert("c1".into(), vec![]);
    assert!(v.list(&acc, &chat).is_empty());
}

#[test]
fn links_and_backlinks_never_show_a_note_the_bot_cannot_see() {
    let d = Data::new();
    let v = d.vault();
    let seen = new(&v, "", "Seen", "points to [[Hidden]] and [[hidden#part]]");
    let hidden = new(&v, "", "Hidden", "points to [[Seen|the seen one]]");
    let acc = access(vec![rule("a1", Kind::Note, &seen.id)]);
    assert_eq!(v.resolve_link(&acc, &BOT, "Hidden"), Link::Missing);
    assert_eq!(v.resolve_link(&acc, &BOT, "  seen "), Link::Found(seen.id.clone()));
    assert!(v.backlinks(&acc, &BOT, &seen.id).is_empty(), "the hidden note links to it, but is not counted");
    assert!(v.backlinks(&acc, &BOT, &hidden.id).is_empty(), "the target itself is not visible");
    assert_eq!(v.get(&acc, &BOT, &hidden.id), Err(VaultError::NotFound));
    // once both are granted the link and the backlink show
    let both = access(vec![rule("a1", Kind::Note, &seen.id), rule("a1", Kind::Note, &hidden.id)]);
    assert_eq!(ids(&v.backlinks(&both, &BOT, &seen.id)), [hidden.id.as_str()]);
    assert_eq!(ids(&v.backlinks(&both, &BOT, &hidden.id)), [seen.id.as_str()]);
    // the answer for "no such note" and "not allowed" is the same one
    assert_eq!(v.get(&acc, &BOT, &hidden.id), v.get(&acc, &BOT, ID_B));
}

#[test]
fn a_title_on_two_notes_is_ambiguous_and_a_hidden_twin_is_not_counted() {
    let d = Data::new();
    let v = d.vault();
    put(&d.notes(), ID_A, &doc("Same", "", "[[Same]]"));
    put(&d.notes().join("x"), ID_B, &doc("same", "", ""));
    v.reindex().unwrap();
    let both = access(vec![rule("a1", Kind::Note, ID_A), rule("a1", Kind::Note, ID_B)]);
    assert_eq!(v.resolve_link(&both, &BOT, "SAME"), Link::Ambiguous);
    assert!(v.backlinks(&both, &BOT, ID_A).is_empty(), "an ambiguous title is not followed");
    // with one twin hidden the bot cannot tell there is a second note
    let one = access(vec![rule("a1", Kind::Note, ID_A)]);
    assert_eq!(v.resolve_link(&one, &BOT, "same"), Link::Found(ID_A.into()));
}

#[test]
fn titles_differing_in_case_or_normalization_are_duplicates() {
    let d = Data::new();
    let v = d.vault();
    new(&v, "", "Caf\u{e9}", "");
    for t in ["caf\u{e9}", "Cafe\u{301}", " CAFE\u{301} "] {
        assert_eq!(v.create("", t, &[], "").unwrap_err(), VaultError::DuplicateTitle, "{t:?}");
    }
    assert!(v.create("", "Cafe", &[], "").is_ok());
    // a title can be changed to itself, but not to another note's
    let b = new(&v, "", "B", "");
    assert_eq!(v.update(&b.id, &b.rev, "caf\u{e9}", &[], "").unwrap_err(), VaultError::DuplicateTitle);
    assert!(v.update(&b.id, &b.rev, "b", &[], "again").is_ok());
}

#[test]
fn a_folder_name_in_nfc_and_nfd_is_one_folder_for_a_rule() {
    let d = Data::new();
    let v = d.vault();
    let n = new(&v, "Caf\u{e9}/sub", "N", "");
    assert_eq!(n.folder, "Caf\u{e9}/sub");
    assert_eq!(ids(&v.list(&shared_in(&v, vec![rule("a1", Kind::Folder, "Cafe\u{301}")]), &BOT)), [n.id.as_str()]);
}

#[test]
fn links_and_odd_files_are_skipped_and_nothing_blocks() {
    let d = Data::new();
    let v = d.vault();
    let ok = new(&v, "real", "Real", "");
    let elsewhere = Data::new();
    put(&elsewhere.0, ID_A, &doc("Outside", "", ""));
    fs::create_dir_all(elsewhere.0.join("dir")).unwrap();
    put(&elsewhere.0.join("dir"), ID_B, &doc("Outside dir", "", ""));
    symlink(elsewhere.0.join("dir"), d.notes().join("linked-dir")).unwrap();
    symlink(elsewhere.0.join(format!("{ID_A}.md")), d.notes().join(format!("{ID_A}.md"))).unwrap();
    // a hard link: both names have two links, and neither is trusted
    let twin = put(&d.notes().join("real"), "n_cccccccccccccccccccccccccccccccc", &doc("Twin", "", ""));
    fs::hard_link(&twin, d.notes().join("n_dddddddddddddddddddddddddddddddd.md")).unwrap();
    // a FIFO with a note's name must not hang the walk
    let fifo = d.notes().join("n_eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee.md");
    let c = CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    // hidden folders and non-markdown files
    put(&d.notes().join(".hidden"), ID_B, &doc("Hidden folder", "", ""));
    fs::write(d.notes().join("n_ffffffffffffffffffffffffffffffff.txt"), doc("Text", "", "")).unwrap();
    v.reindex().unwrap();
    assert_eq!(ids(&v.owner_list()), [ok.id.as_str()]);
    // a file swapped for a link after it was indexed is not read through the link
    let path = d.notes().join("real").join(format!("{}.md", ok.id));
    fs::remove_file(&path).unwrap();
    symlink(elsewhere.0.join(format!("{ID_A}.md")), &path).unwrap();
    assert_eq!(v.owner_get(&ok.id), Err(VaultError::Unreadable));
    // a folder swapped for a link is not entered
    fs::remove_file(&path).unwrap();
    fs::rename(d.notes().join("real"), d.notes().join("moved")).unwrap();
    symlink(d.notes().join("moved"), d.notes().join("real")).unwrap();
    // its file is gone, but what a link leads to is not looked into, so it is not said to be deleted
    assert_eq!(v.owner_get(&ok.id), Err(VaultError::Unsafe));
}

#[test]
fn a_file_of_another_mode_or_two_files_with_one_id_are_not_trusted() {
    let d = Data::new();
    let v = d.vault();
    put(&d.notes().join("one"), ID_A, &doc("First", "", ""));
    put(&d.notes().join("two"), ID_A, &doc("Second", "", ""));
    put(&d.notes(), ID_B, &doc("Fine", "", ""));
    v.reindex().unwrap();
    assert_eq!(ids(&v.owner_list()), [ID_B], "an id on two files drops both");
    // not a note: no title, no closing line, not valid text
    put(&d.notes(), "n_11111111111111111111111111111111", "no front matter");
    put(&d.notes(), "n_22222222222222222222222222222222", "---\ntitle: \"Open\"\nno end");
    put(&d.notes(), "n_33333333333333333333333333333333", "---\ntags: [a]\n---\nno title");
    fs::write(d.notes().join("n_44444444444444444444444444444444.md"), [0xff, 0xfe]).unwrap();
    v.reindex().unwrap();
    assert_eq!(v.owner_list().len(), 1);
}

#[test]
fn the_caps_hold_on_write_and_on_read() {
    let d = Data::new();
    let v = d.vault().with_limits(300, 1000, 3);
    let big = "x".repeat(300);
    assert_eq!(v.create("", "Big", &[], &big).unwrap_err(), VaultError::TooBig);
    new(&v, "", "One", &"y".repeat(100));
    new(&v, "a", "Two", "");
    new(&v, "b", "Three", "");
    assert_eq!(v.create("", "Four", &[], "").unwrap_err(), VaultError::TooBig, "files");
    // the total: each note is about 160 bytes
    let w = Data::new();
    let v2 = w.vault().with_limits(300, 400, 100);
    let body = "z".repeat(120);
    v2.create("", "A", &[], &body).unwrap();
    v2.create("", "B", &[], &body).unwrap();
    assert_eq!(v2.create("", "C", &[], &body).unwrap_err(), VaultError::TooBig, "total");
    // an update that grows a note past a cap is refused, one that shrinks it is not
    let a = &v2.owner_list()[0];
    assert_eq!(v2.update(&a.id, &a.rev, &a.title, &[], &"q".repeat(250)).unwrap_err(), VaultError::TooBig);
    assert!(v2.update(&a.id, &a.rev, &a.title, &[], "").is_ok());
    // on read: a file over the note cap is skipped, and a vault over its caps says it was cut
    let r = Data::new();
    let rv = r.vault().with_limits(300, 10_000, 100);
    put(&r.notes(), ID_A, &doc("Huge", "", &"h".repeat(5000)));
    put(&r.notes(), ID_B, &doc("Small", "", ""));
    rv.reindex().unwrap();
    assert_eq!(ids(&rv.owner_list()), [ID_B]);
    let many = Data::new();
    let mv = many.vault().with_limits(300, 10_000, 3);
    for i in 0..5 {
        put(&many.notes(), &format!("n_{i:032x}"), &doc(&format!("T{i}"), "", ""));
    }
    mv.reindex().unwrap();
    assert_eq!((mv.owner_list().len(), mv.truncated()), (3, true));
    let bytes = many.vault().with_limits(300, 50, 100);
    bytes.reindex().unwrap();
    assert!(bytes.truncated() && bytes.owner_list().len() < 5);
    // the real caps are the ones the spec names
    assert_eq!((NOTE_BYTES, VAULT_BYTES, MAX_FILES), (128 * 1024, 32 * 1024 * 1024, 10_000));
    assert_eq!(d.vault().create("", "Real big", &[], &"x".repeat(129 * 1024)).unwrap_err(), VaultError::TooBig);
}

#[test]
fn a_secret_is_refused_and_never_echoed() {
    let d = Data::new();
    let v = d.vault();
    let key = "sk-proj-Abc123Def456Ghi789Jkl012Mno345";
    for (title, tags, body, field) in [(key, vec![], "", Field::Title), ("T", vec!["password=hunter2abcd".to_string()], "", Field::Tags), ("T", vec![], &format!("see {key}")[..], Field::Text), ("T", vec![], "-----BEGIN PRIVATE KEY-----\nabc", Field::Text)] {
        let e = v.create("", title, &tags, body).unwrap_err();
        assert_eq!(e, VaultError::SecretDetected(field));
        assert!(!e.to_string().contains("sk-"));
    }
    let a = new(&v, "", "Fine", "");
    assert_eq!(v.update(&a.id, &a.rev, "Fine", &[], &format!("token: {key}")).unwrap_err(), VaultError::SecretDetected(Field::Text));
    assert_eq!(v.owner_list().len(), 1);
    // nothing was written for the refused ones
    assert_eq!(fs::read_dir(d.notes()).unwrap().filter_map(Result::ok).filter(|e| e.file_name().to_string_lossy().ends_with(".md")).count(), 1);
}

#[test]
fn a_secret_put_in_a_file_is_hidden_from_bots_on_every_path() {
    let d = Data::new();
    let v = d.vault();
    let key = "sk-proj-Abc123Def456Ghi789Jkl012Mno345";
    let tag = format!("tags: [\"{key}\"]\n");
    // written to disk by hand, not through `create`, so only the index can catch it (B4)
    put(&d.notes(), ID_A, &doc("Plain", "", &format!("see {key}")));
    put(&d.notes(), ID_B, &doc(key, "", ""));
    put(&d.notes(), "n_cccccccccccccccccccccccccccccccc", &doc("Tagged", &tag, ""));
    put(&d.notes(), "n_dddddddddddddddddddddddddddddddd", &doc("Fine", "", "links to [[Plain]]"));
    v.reindex().unwrap();
    let all = access(["n_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", ID_B, "n_cccccccccccccccccccccccccccccccc", "n_dddddddddddddddddddddddddddddddd"].map(|i| rule("a1", Kind::Note, i)).to_vec());
    assert_eq!(v.owner_list().len(), 4);
    assert_eq!(ids(&v.list(&all, &BOT)), ["n_dddddddddddddddddddddddddddddddd"]);
    for id in [ID_A, ID_B, "n_cccccccccccccccccccccccccccccccc"] {
        assert_eq!(v.get(&all, &BOT, id), Err(VaultError::NotFound), "{id}");
        assert!(v.backlinks(&all, &BOT, id).is_empty());
        assert!(v.owner_get(id).is_ok(), "the owner still sees it, to fix it");
    }
    assert!(v.backlinks(&all, &BOT, "n_dddddddddddddddddddddddddddddddd").is_empty());
    assert_eq!(v.resolve_link(&all, &BOT, "Plain"), Link::Missing);
    // a file edited after the index: `get` scans the text it reads now
    let file = put(&d.notes(), "n_eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", &doc("Late", "", "clean"));
    v.reindex().unwrap();
    let late = access(vec![rule("a1", Kind::Note, "n_eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee")]);
    assert!(v.get(&late, &BOT, "n_eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee").is_ok());
    fs::write(&file, doc("Late", "", &format!("token: {key}"))).unwrap();
    assert_eq!(v.get(&late, &BOT, "n_eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"), Err(VaultError::NotFound));
    assert!(v.owner_get("n_eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee").is_ok());
}

#[test]
fn a_new_note_in_a_folder_named_in_another_case_keeps_the_name_on_disk() {
    let d = Data::new();
    let v = d.vault();
    let first = new(&v, "Work/Sub", "First", "");
    let typed = new(&v, "work/sub", "Second", "");
    assert_eq!((first.folder.as_str(), typed.folder.as_str()), ("Work/Sub", "Work/Sub"));
    assert_eq!(fs::read_dir(d.notes()).unwrap().filter_map(Result::ok).filter(|e| e.path().is_dir()).count(), 1);
    // a folder rule gives the same answer before and after a reindex
    let acc = shared_in(&v, vec![rule("a1", Kind::Folder, "Work")]);
    let before = ids(&v.list(&acc, &BOT)).into_iter().map(str::to_owned).collect::<Vec<_>>();
    v.reindex().unwrap();
    assert_eq!(ids(&v.list(&acc, &BOT)), before);
    assert_eq!(before.len(), 2);
    assert_eq!(v.owner_get(&typed.id).unwrap().summary.folder, "Work/Sub");
    // a secret in a folder name is refused, since the folder is shown to the bot (I3)
    assert_eq!(v.create("sk-proj-Abc123Def456Ghi789Jkl012Mno345", "T", &[], "").unwrap_err(), VaultError::SecretDetected(Field::Folder));
}

#[test]
fn an_ordinary_long_folder_name_is_accepted_and_a_key_as_a_folder_name_is_refused() {
    let d = Data::new();
    let v = d.vault();
    // 32 or more characters with a capital, a small letter and a digit, no space or dot: a name, not a random token
    let names = ["ClientWorkWebsiteRedesignPhase2026", "Work/Quarterly_Report_Archive_For_Year_2026", "sk-learn-pipeline-experiments", "npm_packages_for_the_design_system", "งานลูกค้าปี2026WebsiteRedesignV2", "🚀LaunchPlanForTheNewWebsite2026"];
    for (i, name) in names.into_iter().enumerate() {
        assert_eq!(v.create(name, &format!("T{i}"), &[], "").map(|s| s.folder), Ok(name.to_owned()));
    }
    v.reindex().unwrap();
    assert!(v.secret_ids().is_empty(), "a note in such a folder stays visible to bots");

    let keys = ["sk-proj-Abc123Def456Ghi789Jkl012Mno345".to_owned(), format!("ghp_{}", "Ab12".repeat(9)), format!("AKIA{}", "IOSFODNN7EXAMPLE"), "password=hunter2abcd".to_owned(), format!("#ghp_{}", "Ab12".repeat(9)), format!("🔑ghp_{}", "Ab12".repeat(9)), format!("งานghp_{}", "Ab12".repeat(9))];
    for key in &keys {
        for folder in [key.clone(), format!("Work/{key}")] {
            assert_eq!(v.create(&folder, "Refused", &[], "").unwrap_err(), VaultError::SecretDetected(Field::Folder), "{folder}");
        }
    }
    // made on disk by another program: only the index can catch it
    for (i, key) in keys.iter().enumerate() {
        put(&d.notes().join(key), &format!("n_{i:032x}"), &doc(&format!("K{i}"), "", ""));
    }
    v.reindex().unwrap();
    assert_eq!(v.secret_ids().len(), keys.len());
}

#[test]
fn nothing_is_written_while_the_index_is_cut() {
    let d = Data::new();
    let v = d.vault().with_limits(300, 10_000, 2);
    for i in 0..3 {
        put(&d.notes(), &format!("n_{i:032x}"), &doc(&format!("T{i}"), "", ""));
    }
    v.reindex().unwrap();
    assert!(v.truncated());
    // the third title is not in the index, so a duplicate could not be seen: every write is refused
    for t in ["T0", "T1", "T2", "New"] {
        assert_eq!(v.create("", t, &[], "").unwrap_err(), VaultError::Truncated, "{t}");
    }
    let a = &v.owner_list()[0];
    assert_eq!(v.update(&a.id, &a.rev, &a.title, &[], "").unwrap_err(), VaultError::Truncated);
    // room made and reindexed: writes work again
    fs::remove_file(d.notes().join(format!("n_{:032x}.md", 2))).unwrap();
    v.reindex().unwrap();
    assert!(!v.truncated() && v.update(&a.id, &a.rev, &a.title, &[], "x").is_ok());
}

#[test]
fn a_folder_below_the_depth_limit_says_the_index_was_cut() {
    let d = Data::new();
    let v = d.vault();
    let deep = |n: usize| d.notes().join(vec!["f"; n].join("/"));
    put(&deep(MAX_DEPTH), ID_A, &doc("Level eight", "", ""));
    v.reindex().unwrap();
    assert_eq!((v.owner_list().len(), v.truncated()), (1, false));
    put(&deep(MAX_DEPTH + 1), ID_B, &doc("Level nine", "", ""));
    v.reindex().unwrap();
    assert_eq!((ids(&v.owner_list()), v.truncated()), ([ID_A].to_vec(), true));
}

#[test]
fn invisible_and_reversing_characters_are_refused_in_titles_tags_and_folders() {
    let d = Data::new();
    let v = d.vault();
    for c in ['\u{200b}', '\u{200c}', '\u{200d}', '\u{200f}', '\u{202a}', '\u{202e}', '\u{2066}', '\u{2069}', '\u{feff}', '\u{ad}', '\u{2028}', '\u{e0041}', '\u{7f}'] {
        let t = format!("a{c}b");
        assert_eq!(v.create("", &t, &[], "").unwrap_err(), VaultError::Invalid(Field::Title), "title {c:?}");
        assert_eq!(v.create("", "T", &[t.clone()], "").unwrap_err(), VaultError::Invalid(Field::Tags), "tag {c:?}");
        assert_eq!(v.create(&t, "T", &[], "").unwrap_err(), VaultError::Invalid(Field::Folder), "folder {c:?}");
    }
    let n = new(&v, "", "Fine", "");
    assert_eq!(v.update(&n.id, &n.rev, "a\u{202e}b", &[], "").unwrap_err(), VaultError::Invalid(Field::Title));
    // what people write is still accepted: Thai, accents, emoji with a skin tone, and these characters in the text
    v.create("", "\u{e01}\u{e32}\u{e41}\u{e1f}", &["caf\u{e9}".into(), "\u{1f44d}\u{1f3fd}".into()], "a\u{200b}b").unwrap();
    assert!(v.owner_list().len() == 2);
}

#[test]
fn bad_text_and_folders_are_refused() {
    let d = Data::new();
    let v = d.vault();
    let long = "t".repeat(201);
    for title in ["", "   ", "two\nlines", "esc\u{1b}[31m", long.as_str()] {
        assert_eq!(v.create("", title, &[], "").unwrap_err(), VaultError::Invalid(Field::Title), "{title:?}");
    }
    assert_eq!(v.create("", "T", &["a\nb".into()], "").unwrap_err(), VaultError::Invalid(Field::Tags));
    assert_eq!(v.create("", "T", &[" ".into()], "").unwrap_err(), VaultError::Invalid(Field::Tags));
    assert_eq!(v.create("", "T", &vec!["a".to_string(); 33], "").unwrap_err(), VaultError::Invalid(Field::Tags));
    assert_eq!(v.create("", "T", &["t".repeat(41)], "").unwrap_err(), VaultError::Invalid(Field::Tags));
    assert_eq!(v.create("", "T", &[], "bell\u{7}").unwrap_err(), VaultError::Invalid(Field::Text));
    for folder in ["..", "a/../b", "/abs", "a//b", ".hidden", "a/.git", "a:b", "a\\b", "x\ny", &"d/".repeat(9)] {
        assert_eq!(v.create(folder, "T", &[], "").unwrap_err(), VaultError::Invalid(Field::Folder), "{folder:?}");
    }
    // nothing was made on disk for any of them
    assert_eq!(fs::read_dir(d.notes()).unwrap().filter_map(Result::ok).filter(|e| e.file_name() != ".lock").count(), 0);
    // a title with quotes and a colon, tags and a front-matter-like body round-trip exactly
    let tags = vec!["a b".to_string(), "c,d".to_string(), "\"q\"".to_string()];
    let n = v.create("", "He said: \"hi\" # not a heading", &tags, "---\ntitle: other\n---\n[[x]]").unwrap();
    let back = d.vault().owner_get(&n.id).unwrap();
    assert_eq!((back.summary.title.as_str(), &back.summary.tags, back.body.as_str()), ("He said: \"hi\" # not a heading", &tags, "---\ntitle: other\n---\n[[x]]"));
}

#[test]
fn an_update_needs_the_current_rev_and_writes_a_whole_file() {
    let d = Data::new();
    let v = d.vault();
    let a = new(&v, "f", "A", "one");
    let b = v.update(&a.id, &a.rev, "A", &["t".into()], "two").unwrap();
    assert_ne!(a.rev, b.rev);
    assert_eq!(v.update(&a.id, &a.rev, "A", &[], "stale").unwrap_err(), VaultError::Conflict);
    assert_eq!(v.update(ID_B, &b.rev, "A", &[], "").unwrap_err(), VaultError::NotFound);
    assert_eq!(v.owner_get(&a.id).unwrap().body, "two");
    // a change made outside the app is seen as a conflict, and by the next index
    fs::write(d.notes().join("f").join(format!("{}.md", a.id)), doc("Outside", "", "edited")).unwrap();
    assert_eq!(v.update(&a.id, &b.rev, "A", &[], "mine").unwrap_err(), VaultError::Conflict);
    v.reindex().unwrap();
    assert_eq!(v.owner_list()[0].title, "Outside");
    // no temp file is left, and the file is 0600 in a 0700 folder
    let files: Vec<_> = fs::read_dir(d.notes().join("f")).unwrap().filter_map(Result::ok).collect();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::metadata(d.notes().join("f")).unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(fs::metadata(d.notes()).unwrap().permissions().mode() & 0o777, 0o700);
}

#[test]
fn the_vault_stays_inside_the_app_data() {
    let d = Data::new();
    let out = Data::new();
    for root in [out.0.join("notes"), d.0.clone(), d.0.join("../elsewhere"), d.0.join("a/../../x"), PathBuf::from("/tmp/notes"), PathBuf::from("notes")] {
        assert_eq!(Vault::open(&d.0, Some(&root)).err(), Some(VaultError::Unsafe), "{root:?}");
    }
    // only `<app_data>/notes` itself: no other folder of the app data and none below `notes` (I4)
    for root in ["my/notes", "codex-chats/x", "transcripts", "notes/area"] {
        assert_eq!(Vault::open(&d.0, Some(&d.0.join(root))).err(), Some(VaultError::Unsafe), "{root}");
        assert!(!d.0.join(root).exists(), "{root}");
    }
    assert!(Vault::open(&d.0, Some(&d.0.join("notes"))).is_ok());
    // a link as the vault folder, a folder others can open, and a link on the way are refused
    let l = Data::new();
    symlink(&out.0, l.0.join("notes")).unwrap();
    assert_eq!(Vault::open(&l.0, None).err(), Some(VaultError::Unsafe));
    let m = Data::new();
    fs::create_dir(m.0.join("notes")).unwrap();
    fs::set_permissions(m.0.join("notes"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(Vault::open(&m.0, None).err(), Some(VaultError::Unsafe));
    assert!(!out.0.join("notes").exists());
}

#[test]
fn access_json_is_read_only_when_it_is_exactly_ours() {
    let d = Data::new();
    assert_eq!(Access::load(&d.0), Ok(Access::default()), "no file: nobody sees anything");
    let mut a = access(vec![rule("a1", Kind::Folder, "area3")]);
    a.labels.insert(ID_A.into(), vec!["infra".into()]);
    a.engines.insert(ID_A.into(), vec!["codex".into()]);
    a.chat_narrow.insert("c1".into(), vec![ID_A.into()]);
    a.rules.push(Rule { level: Level::Always, ..rule("a1", Kind::Note, ID_B) });
    a.shared.insert(ID_A.into());
    a.save(&d.0).unwrap();
    let file = d.0.join("access.json");
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(Access::load(&d.0), Ok(a.clone()));
    let text = fs::read_to_string(&file).unwrap();
    let write = |t: &str, mode: u32| {
        fs::remove_file(&file).ok();
        fs::write(&file, t).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
    };
    for (what, t, mode) in [
        ("group readable", text.clone(), 0o640),
        ("world writable", text.clone(), 0o666),
        ("unknown field", text.replace("\"rules\"", "\"extra\": 1, \"rules\""), 0o600),
        ("version", text.replace("\"version\": 1", "\"version\": 2"), 0o600),
        ("write mode", text.replace("\"read\"", "\"write\""), 0o600),
        ("subject", text.replace("agent:a1", "a1"), 0o600),
        ("empty agent", text.replace("agent:a1", "agent:"), 0o600),
        ("not json", "nope".into(), 0o600),
        ("too big", " ".repeat((1 << 20) + 1), 0o600),
    ] {
        write(&t, mode);
        assert_eq!(Access::load(&d.0), Err(VaultError::Unsafe), "{what}");
    }
    // a link, and a second hard link
    fs::remove_file(&file).unwrap();
    write(&text, 0o600);
    fs::hard_link(&file, d.0.join("copy.json")).unwrap();
    assert_eq!(Access::load(&d.0), Err(VaultError::Unsafe), "hard link");
    fs::remove_file(d.0.join("copy.json")).unwrap();
    fs::rename(&file, d.0.join("real.json")).unwrap();
    symlink(d.0.join("real.json"), &file).unwrap();
    assert_eq!(Access::load(&d.0), Err(VaultError::Unsafe), "symlink");
    // saving again replaces it whole
    fs::remove_file(&file).unwrap();
    a.rules.clear();
    a.save(&d.0).unwrap();
    a.save(&d.0).unwrap();
    assert_eq!(Access::load(&d.0), Ok(a));
}

#[test]
fn a_fifo_as_access_json_is_refused_and_does_not_block() {
    let d = Data::new();
    let c = CString::new(d.0.join("access.json").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    assert_eq!(Access::load(&d.0), Err(VaultError::Unsafe));
}

// ---- S18 L3: levels, sharing, and the owner's own view ----

#[test]
fn a_folder_rule_reaches_only_shared_notes_and_a_note_rule_needs_no_share() {
    let d = Data::new();
    let v = d.vault();
    let (a, b) = (new(&v, "area3", "Shared one", "x"), new(&v, "area3", "New one", "y"));
    let acc = Access { shared: [a.id.clone()].into(), ..access(vec![rule("a1", Kind::Folder, "area3")]) };
    assert_eq!(ids(&v.list(&acc, &BOT)), [a.id.as_str()], "a new note in a shared folder is seen by no bot");
    assert_eq!(v.get(&acc, &BOT, &b.id), Err(VaultError::NotFound));
    // a note rule names the note itself
    let acc = access(vec![rule("a1", Kind::Note, &b.id)]);
    assert_eq!(ids(&v.list(&acc, &BOT)), [b.id.as_str()]);
    // a label rule is gated the same way
    let mut acc = access(vec![rule("a1", Kind::Label, "infra")]);
    acc.labels.insert(a.id.clone(), vec!["infra".into()]);
    assert!(v.list(&acc, &BOT).is_empty());
    acc.shared.insert(a.id.clone());
    assert_eq!(ids(&v.list(&acc, &BOT)), [a.id.as_str()]);
}

#[test]
fn the_larger_level_wins_and_a_rule_without_one_is_the_smaller() {
    let n = NoteRef { id: ID_A, folder: "area3" };
    let always = |kind, target: &str| Rule { level: Level::Always, ..rule("a1", kind, target) };
    let acc = Access { shared: [ID_A.to_owned()].into(), rules: vec![rule("a1", Kind::Folder, "area3"), always(Kind::Note, ID_A)], ..Access::default() };
    assert_eq!(acc.rule_level("a1", &n), Some(Level::Always));
    assert_eq!(acc.level(&BOT, &n), Some(Level::Always));
    assert_eq!(acc.rule_level("a2", &n), None, "another agent");
    let acc = Access { rules: vec![rule("a1", Kind::Note, ID_A)], ..Access::default() };
    assert_eq!(acc.rule_level("a1", &n), Some(Level::Relevant));
    // an old file with no `level` or `shared` reads as the smaller level and nothing shared
    let d = Data::new();
    let old = r#"{"version":1,"rules":[{"subject":"agent:a1","kind":"folder","target":"x","mode":"read"}]}"#;
    let file = d.0.join("access.json");
    fs::write(&file, old).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let loaded = Access::load(&d.0).unwrap();
    assert_eq!((loaded.rules[0].level, loaded.shared.len()), (Level::Relevant, 0));
}

#[test]
fn delete_unlinks_the_file_and_restore_puts_it_back_under_a_new_id() {
    let d = Data::new();
    let v = d.vault();
    let a = v.create("area3", "Plan", &["t".into()], "the text").unwrap();
    let keep = new(&v, "", "Keep", "k");
    let before = fs::read(d.notes().join("area3").join(format!("{}.md", a.id))).unwrap();
    let gone = v.delete(&a.id).unwrap();
    assert_eq!((gone.title.as_str(), gone.tags.clone()), ("Plan", vec!["t".to_string()]));
    assert!(!d.notes().join("area3").join(format!("{}.md", a.id)).exists());
    assert_eq!(ids(&v.owner_list()), [keep.id.as_str()]);
    assert_eq!(v.delete(&a.id), Err(VaultError::NotFound));
    assert_eq!(ids(&d.vault().owner_list()), [keep.id.as_str()], "and after a restart");
    assert_eq!(d.vault().restore(&a.id), Err(VaultError::NotFound), "the bytes were only in memory");
    let back = v.restore(&a.id).unwrap();
    assert_ne!(back.id, a.id);
    assert_eq!((back.folder.as_str(), back.title.as_str()), ("area3", "Plan"));
    assert_eq!(fs::read(d.notes().join("area3").join(format!("{}.md", back.id))).unwrap(), before);
    assert_eq!(v.restore(&a.id), Err(VaultError::NotFound), "once");
    assert_eq!(v.restore(&keep.id), Err(VaultError::NotFound), "never deleted");
    assert_eq!(v.owner_list().len(), 2);
    assert_eq!(v.delete("../etc/passwd"), Err(VaultError::NotFound));
    assert_eq!(v.restore("../etc/passwd"), Err(VaultError::NotFound));
}

#[test]
fn restore_takes_a_note_with_a_key_back_flagged_and_no_bot_sees_it() {
    let d = Data::new();
    // written by another program: the app's own create and update refuse it
    let text = format!("---\ntitle: Hand\nextra: kept\n---\nsk-ant-api03-{}\n", "A1b2".repeat(20));
    d.vault(); // makes the notes folder, private
    put(&d.notes().join("work"), ID_A, &text);
    let v = d.vault();
    assert_eq!(v.create("work", "Again", &[], &text), Err(VaultError::SecretDetected(Field::Text)));
    v.delete(ID_A).unwrap();
    let back = v.restore(ID_A).unwrap();
    assert_eq!(fs::read_to_string(d.notes().join("work").join(format!("{}.md", back.id))).unwrap(), text);
    assert!(v.secret_ids().contains(&back.id));
    let always = Rule { level: Level::Always, ..rule("a1", Kind::Folder, "work") };
    assert!(v.list(&shared_in(&v, vec![always]), &BOT).is_empty());
}

#[test]
fn only_the_last_delete_is_kept_and_a_title_taken_meanwhile_does_not_lose_the_text() {
    let d = Data::new();
    let v = d.vault();
    let (a, b) = (new(&v, "", "A", "first"), new(&v, "", "B", "second"));
    v.delete(&a.id).unwrap();
    v.delete(&b.id).unwrap();
    assert_eq!(v.restore(&a.id), Err(VaultError::NotFound));
    new(&v, "", "B", "another note with that title");
    let back = v.restore(&b.id).unwrap();
    assert_eq!(v.owner_get(&back.id).unwrap().body, "second");
    assert_eq!(v.owner_list().len(), 2);
}

#[test]
fn a_restore_that_fails_keeps_the_bytes_and_leaves_one_file() {
    let d = Data::new();
    let v = d.vault();
    let a = new(&v, "work", "Plan", "the text");
    let dir = d.notes().join("work");
    let files = || fs::read_dir(&dir).unwrap().count();
    v.delete(&a.id).unwrap();
    // the folder cannot be written
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
    assert_eq!(v.restore(&a.id), Err(VaultError::Io));
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    // the folder is now a link to somewhere else
    let away = d.0.join("away");
    fs::rename(&dir, &away).unwrap();
    symlink(&away, &dir).unwrap();
    assert_eq!(v.restore(&a.id), Err(VaultError::Unsafe));
    assert_eq!(fs::read_dir(&away).unwrap().count(), 0);
    fs::remove_file(&dir).unwrap();
    fs::rename(&away, &dir).unwrap();
    // a reindex in between changes nothing
    v.reindex().unwrap();
    // a try that wrote the file and then failed: the next writes the same file
    let next = v.gone.lock().unwrap().as_ref().unwrap().next.clone();
    fs::write(dir.join(format!("{next}.md")), "half").unwrap();
    assert_eq!(v.restore(&a.id).unwrap().id, next);
    assert_eq!(files(), 1);
    assert_eq!(v.owner_get(&next).unwrap().body, "the text");
}

#[test]
fn a_restore_the_reindex_already_read_is_not_written_or_counted_again() {
    let d = Data::new();
    let v = d.vault();
    let a = new(&v, "", "Plan", "the text");
    let bytes = fs::read(d.notes().join(format!("{}.md", a.id))).unwrap();
    v.delete(&a.id).unwrap();
    let next = v.gone.lock().unwrap().as_ref().unwrap().next.clone();
    let file = d.notes().join(format!("{next}.md"));
    put(&d.notes(), &next, std::str::from_utf8(&bytes).unwrap());
    v.reindex().unwrap();
    let written = fs::metadata(&file).unwrap().modified().unwrap();
    assert_eq!(v.restore(&a.id).unwrap().id, next);
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), written);
    assert_eq!(v.index.lock().unwrap().total, bytes.len() as u64);
    assert_eq!(v.restore(&a.id), Err(VaultError::NotFound));
}

#[test]
fn two_restores_at_once_make_one_note() {
    let d = Data::new();
    let v = d.vault();
    let a = new(&v, "", "Plan", "the text");
    v.delete(&a.id).unwrap();
    let both = std::thread::scope(|s| [s.spawn(|| v.restore(&a.id)), s.spawn(|| v.restore(&a.id))].map(|t| t.join().unwrap()));
    assert_eq!(both.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(v.owner_list().len(), 1);
    assert_eq!(fs::read_dir(d.notes()).unwrap().filter(|f| f.as_ref().unwrap().path().extension().is_some_and(|e| e == "md")).count(), 1);
}

#[test]
fn an_undo_goes_past_a_full_vault_by_its_one_note_and_nothing_new_does() {
    let text = format!("---\ntitle: Hand\n---\nsk-ant-api03-{}\n", "A1b2".repeat(20));
    // full by the number of files, then full by the total size
    for (total, files) in [(VAULT_BYTES, 1), (text.len() as u64, MAX_FILES)] {
        let d = Data::new();
        let v = d.vault().with_limits(NOTE_BYTES, total, files);
        put(&d.notes().join("work"), ID_A, &text);
        v.reindex().unwrap();
        v.delete(ID_A).unwrap();
        // another program takes the room the delete made
        let other = put(&d.notes(), ID_B, &text);
        v.reindex().unwrap();
        assert!(!v.truncated());
        let back = v.restore(ID_A).unwrap();
        let file = d.notes().join("work").join(format!("{}.md", back.id));
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert!(v.secret_ids().contains(&back.id));
        assert_eq!(v.create("", "New", &[], ""), Err(VaultError::TooBig));
        // the next read finds more than it holds: the file stays on disk and no bot is given it
        v.reindex().unwrap();
        assert!(v.truncated() && file.exists());
        let always = Rule { level: Level::Always, ..rule("a1", Kind::Folder, "work") };
        assert!(v.list(&shared_in(&v, vec![always]), &BOT).is_empty());
        assert_eq!(v.create("", "New", &[], ""), Err(VaultError::Truncated));
        // room made again: it is listed, and still flagged
        fs::remove_file(other).unwrap();
        v.reindex().unwrap();
        assert!(!v.truncated() && v.secret_ids().contains(&back.id));
    }
}

#[test]
fn a_cut_index_lets_an_undo_through_and_nothing_new() {
    let d = Data::new();
    d.vault(); // makes the notes folder, private
    put(&d.notes().join("1/2/3/4/5/6/7/8/9"), ID_B, "---\ntitle: Too deep\n---\n");
    put(&d.notes(), ID_A, "---\ntitle: Plan\n---\nthe text");
    let v = d.vault();
    assert!(v.truncated());
    v.delete(ID_A).unwrap();
    assert_eq!(v.create("", "Plan", &[], "the text"), Err(VaultError::Truncated));
    let back = v.restore(ID_A).unwrap();
    assert_eq!(v.owner_get(&back.id).unwrap().body, "the text");
}

#[test]
fn the_owner_search_ranks_titles_then_tags_then_text_and_cuts_a_snippet() {
    let d = Data::new();
    let v = d.vault();
    let inside = new(&v, "", "My plan b", "nothing");
    let exact = new(&v, "", "plan", "nothing");
    let start = new(&v, "", "Planning day", "nothing");
    let tagged = v.create("", "Other", &["Plans".into()], "nothing").unwrap();
    let long = format!("{} the PLAN is here {}", "a".repeat(100), "b".repeat(100));
    let text = new(&v, "", "Third", &long);
    let hits = v.owner_search("  PLAN ");
    assert_eq!(hits.iter().map(|h| h.note.id.as_str()).collect::<Vec<_>>(), [exact.id.as_str(), start.id.as_str(), inside.id.as_str(), tagged.id.as_str(), text.id.as_str()]);
    let snip = &hits[4].snippet;
    assert!(snip.contains("the PLAN is here") && snip.starts_with('…') && snip.ends_with('…') && snip.chars().count() < 120, "{snip}");
    assert!(hits[0].snippet.is_empty(), "a title hit has no snippet");
    assert!(v.owner_search("").is_empty() && v.owner_search("   ").is_empty());
    assert!(v.owner_search("zzzz").is_empty());
    // a query is cut at 100 letters, a hostile text is scanned once
    assert!(v.owner_search(&"p".repeat(10_000)).is_empty());
    let hostile = "a".repeat(100_000);
    new(&v, "", "Hostile", &hostile);
    let t = std::time::Instant::now();
    assert!(v.owner_search(&format!("{}b", "a".repeat(90))).is_empty());
    assert!(t.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn the_owner_search_stops_at_fifty_notes() {
    let d = Data::new();
    let v = d.vault();
    for i in 0..60 {
        new(&v, "", &format!("Item {i}"), "x");
    }
    assert_eq!(v.owner_search("item").len(), HITS);
}

#[test]
fn owner_backlinks_split_links_from_plain_mentions() {
    let d = Data::new();
    let v = d.vault();
    let target = new(&v, "", "Deploy guide", "how");
    let linked = new(&v, "a", "Runbook", "see [[deploy GUIDE]] first");
    let said = new(&v, "b", "Notes", "I read the Deploy Guide yesterday");
    new(&v, "", "Unrelated", "nothing");
    let b = v.owner_backlinks(&target.id).unwrap();
    assert_eq!(b.linked.iter().map(|h| h.note.id.as_str()).collect::<Vec<_>>(), [linked.id.as_str()]);
    assert_eq!(b.mentions.iter().map(|h| h.note.id.as_str()).collect::<Vec<_>>(), [said.id.as_str()]);
    assert!(b.linked[0].snippet.contains("[[deploy GUIDE]]"));
    // a note that links is not also a mention, and the target never points at itself
    assert!(v.owner_backlinks(&linked.id).unwrap().linked.is_empty());
    assert_eq!(v.owner_backlinks("n_00000000000000000000000000000000"), Err(VaultError::NotFound));
}

#[test]
fn owner_backlinks_skip_a_short_title_and_an_ambiguous_one() {
    let d = Data::new();
    let v = d.vault();
    let short = new(&v, "", "Go", "x");
    let user = new(&v, "", "User", "we go there, see [[go]]");
    new(&v, "", "Other", "go go go");
    let b = v.owner_backlinks(&short.id).unwrap();
    assert_eq!(b.linked.len(), 1, "a [[link]] counts for any length");
    assert!(b.mentions.is_empty(), "a title under three letters is not searched as text");
    // two files with one title: a link is ambiguous, so nothing points at either
    put(&d.notes(), ID_A, &doc("User", "", "dup"));
    v.reindex().unwrap();
    let ids_user: Vec<_> = v.owner_list().into_iter().filter(|s| s.title == "User").map(|s| s.id).collect();
    assert_eq!(ids_user.len(), 2, "{ids_user:?} {}", user.id);
    for id in ids_user {
        assert_eq!(v.owner_backlinks(&id).unwrap(), Backlinks { linked: vec![], mentions: vec![] });
    }
}

#[test]
fn first_hidden_names_the_first_note_a_bot_may_not_see_and_fails_closed() {
    use std::collections::BTreeSet;
    let d = Data::new();
    let v = d.vault();
    let seen = new(&v, "", "Seen", "x");
    let hidden = new(&v, "", "Hidden", "x");
    let mut acc = access(vec![rule("a1", Kind::Note, &seen.id)]);
    let set = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<BTreeSet<String>>();
    assert_eq!(v.first_hidden(&acc, &BOT, &set(&[&seen.id])), None);
    assert_eq!(v.first_hidden(&acc, &BOT, &set(&[&seen.id, &hidden.id])), Some(hidden.id.clone()), "a note no rule grants");
    // a note that is gone is no reason by itself, but is one when the engine ceiling kept this bot out of it
    let gone = "n_cccccccccccccccccccccccccccccccc";
    assert_eq!(v.first_hidden(&acc, &BOT, &set(&[gone])), None);
    acc.engines.insert(gone.into(), vec!["claude".into()]);
    assert_eq!(v.first_hidden(&acc, &BOT, &set(&[gone])), Some(gone.into()));
    acc.engines.insert(gone.into(), vec!["codex".into()]);
    assert_eq!(v.first_hidden(&acc, &BOT, &set(&[gone])), None);
    // a vault that has not read its folder yet hides all of them
    let cold = Vault::bare(&d.0, None).unwrap();
    assert!(!cold.ready());
    assert_eq!(cold.first_hidden(&acc, &BOT, &set(&[&seen.id])), Some(seen.id.clone()));
}

/// Two notes in a vault that holds one: the second file is on disk, but the index is cut before it
fn one_note_left_out(d: &Data) -> Vault {
    let v = d.vault().with_limits(300, 10_000, 1);
    put(&d.notes(), ID_A, &doc("Kept", "", ""));
    put(&d.notes(), ID_B, &doc("Left out", "", ""));
    v.reindex().unwrap();
    assert_eq!((ids(&v.owner_list()), v.truncated()), ([ID_A].to_vec(), true));
    v
}

#[test]
fn a_note_a_cut_index_left_out_stays_hidden_from_a_bot() {
    let d = Data::new();
    let v = one_note_left_out(&d);
    // it could be one no bot is given: its rules and its secret mark cannot be read
    let sent = std::collections::BTreeSet::from([ID_B.to_string()]);
    assert_eq!(v.first_hidden(&access(vec![]), &BOT, &sent), Some(ID_B.into()));
}

#[test]
fn a_note_a_cut_index_left_out_is_not_called_deleted() {
    let d = Data::new();
    let v = one_note_left_out(&d);
    assert_eq!(v.owner_get(ID_B).map(|_| ()), Err(VaultError::Truncated));
    assert_eq!(v.update(ID_B, "x", "Left out", &[], "").map(|_| ()), Err(VaultError::Truncated));
    assert_eq!(v.delete(ID_B).map(|_| ()), Err(VaultError::Truncated));
    assert_eq!(v.owner_summary(ID_B).map(|_| ()), Err(VaultError::Truncated));
    assert!(d.notes().join(format!("{ID_B}.md")).exists());
}

#[test]
fn a_note_file_the_index_skipped_stays_hidden_from_a_bot_and_is_not_called_deleted() {
    // each leaves ID_A's file on disk but out of the index, with no cap passed
    let spoil: [(&str, fn(&Data)); 4] = [
        ("an id on two files", |d| {
            put(&d.notes().join("copy"), ID_A, &doc("Copy", "", ""));
        }),
        ("over 128 KB", |d| {
            put(&d.notes(), ID_A, &doc("Plan", "", &"x".repeat(NOTE_BYTES as usize)));
        }),
        ("cannot be parsed", |d| {
            put(&d.notes(), ID_A, "no front matter");
        }),
        ("cannot be opened", |d| fs::set_permissions(d.notes().join(format!("{ID_A}.md")), fs::Permissions::from_mode(0o000)).unwrap()),
    ];
    let sent = std::collections::BTreeSet::from([ID_A.to_string()]);
    let (mut let_through, mut called_deleted) = (vec![], vec![]);
    for (why, spoil) in spoil {
        let d = Data::new();
        let v = d.vault();
        put(&d.notes(), ID_A, &doc("Plan", "", "x"));
        v.reindex().unwrap();
        let allowed = access(vec![rule("a1", Kind::Note, ID_A)]);
        assert_eq!(v.first_hidden(&allowed, &BOT, &sent), None, "{why}");
        spoil(&d);
        v.reindex().unwrap();
        assert!(v.owner_list().is_empty() && !v.truncated(), "{why}");
        // the owner has taken the access away
        if v.first_hidden(&access(vec![]), &BOT, &sent).is_none() {
            let_through.push(why);
        }
        if v.owner_get(ID_A).map(|_| ()) == Err(VaultError::NotFound) || v.delete(ID_A).map(|_| ()) == Err(VaultError::NotFound) {
            called_deleted.push(why);
        }
        // a bot is told the same as for no such note
        assert_eq!(v.get(&allowed, &BOT, ID_A).map(|_| ()), Err(VaultError::NotFound), "{why}");
    }
    assert!(let_through.is_empty() && called_deleted.is_empty(), "let through: {let_through:?}; called deleted: {called_deleted:?}");
}

#[test]
fn a_listed_note_whose_file_broke_since_the_last_read_is_not_called_deleted() {
    let d = Data::new();
    let v = d.vault();
    put(&d.notes(), ID_A, &doc("Plan", "", "x"));
    v.reindex().unwrap();
    let rev = v.owner_get(ID_A).unwrap().summary.rev;
    let allowed = access(vec![rule("a1", Kind::Note, ID_A)]);
    for text in ["no front matter".to_owned(), doc("Plan", "", &"x".repeat(NOTE_BYTES as usize))] {
        put(&d.notes(), ID_A, &text);
        assert_eq!(v.owner_get(ID_A).map(|_| ()), Err(VaultError::Unreadable));
        assert_eq!(v.update(ID_A, &rev, "Plan", &[], "y").map(|_| ()), Err(VaultError::Unreadable));
        assert_eq!(v.delete(ID_A).map(|_| ()), Err(VaultError::Unreadable));
        assert_eq!(v.get(&allowed, &BOT, ID_A).map(|_| ()), Err(VaultError::NotFound));
    }
    fs::remove_file(d.notes().join(format!("{ID_A}.md"))).unwrap();
    assert_eq!(v.owner_get(ID_A).map(|_| ()), Err(VaultError::NotFound));
}

#[test]
fn a_listed_note_moved_since_the_last_read_is_looked_for_before_it_is_called_deleted() {
    let d = Data::new();
    let v = d.vault();
    let file = put(&d.notes(), ID_A, &doc("Plan", "", "x"));
    v.reindex().unwrap();
    let rev = v.owner_get(ID_A).unwrap().summary.rev;

    // to another folder: found there, and saved there
    let folder = d.notes().join("work");
    fs::create_dir_all(&folder).unwrap();
    let moved = folder.join(format!("{ID_A}.md"));
    fs::rename(&file, &moved).unwrap();
    let saved = v.update(ID_A, &rev, "Plan", &[], "y").unwrap();
    assert!(!file.exists() && fs::read_to_string(&moved).unwrap().ends_with('y'));

    // below the depth limit: not read, and not said to be deleted
    let deep = d.notes().join("1/2/3/4/5/6/7/8/9");
    fs::create_dir_all(&deep).unwrap();
    for at in ["get", "update", "delete"] {
        fs::rename(&moved, deep.join(format!("{ID_A}.md"))).unwrap();
        let said = match at {
            "get" => v.owner_get(ID_A).map(|_| ()),
            "update" => v.update(ID_A, &saved.rev, "Plan", &[], "z").map(|_| ()),
            _ => v.delete(ID_A).map(|_| ()),
        };
        assert_eq!(said, Err(VaultError::Truncated), "{at}");
        // back where the list had it, for the next one
        fs::rename(deep.join(format!("{ID_A}.md")), &moved).unwrap();
        v.reindex().unwrap();
    }
}

#[test]
fn what_the_owner_fixed_on_disk_works_at_the_next_try() {
    // nothing here calls `reindex` or `refresh` after the fix: trying again is enough
    let mut still_failing = vec![];
    let start = || {
        let d = Data::new();
        let v = d.vault();
        put(&d.notes().join("work"), ID_A, &doc("Plan", "", "x"));
        v.reindex().unwrap();
        let rev = v.owner_get(ID_A).unwrap().summary.rev;
        (d, v, rev)
    };
    let deep = "1/2/3/4/5/6/7/8/9";

    let (d, v, rev) = start();
    fs::create_dir_all(d.notes().join(deep)).unwrap();
    v.reindex().unwrap();
    assert_eq!(v.update(ID_A, &rev, "Plan", &[], "y").map(|_| ()), Err(VaultError::Truncated));
    assert_eq!(v.create("", "New", &[], "").map(|_| ()), Err(VaultError::Truncated));
    fs::remove_dir_all(d.notes().join("1")).unwrap();
    if v.create("", "New", &[], "").is_err() {
        still_failing.push("a new note after a too deep folder");
    }

    let (d, v, rev) = start();
    fs::create_dir_all(d.notes().join(deep)).unwrap();
    let (at, away) = (d.notes().join("work").join(format!("{ID_A}.md")), d.notes().join(deep).join(format!("{ID_A}.md")));
    fs::rename(&at, &away).unwrap();
    assert_eq!(v.update(ID_A, &rev, "Plan", &[], "y").map(|_| ()), Err(VaultError::Truncated));
    fs::rename(&away, &at).unwrap();
    fs::remove_dir_all(d.notes().join("1")).unwrap();
    if v.update(ID_A, &rev, "Plan", &[], "y").is_err() {
        still_failing.push("a note moved back from a too deep folder");
    }

    let (d, v, rev) = start();
    let copy = put(&d.notes().join("copy"), ID_A, &doc("Copy", "", ""));
    v.reindex().unwrap();
    assert_eq!(v.update(ID_A, &rev, "Plan", &[], "y").map(|_| ()), Err(VaultError::Unreadable));
    fs::remove_file(copy).unwrap();
    if v.update(ID_A, &rev, "Plan", &[], "y").is_err() {
        still_failing.push("an id on two files");
    }

    let (d, v, _) = start();
    let folder = d.notes().join("work");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).unwrap();
    v.reindex().unwrap();
    let said = v.owner_get(ID_A).map(|_| ());
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap(); // before any assert, so the folder can be removed
    assert_eq!(said, Err(VaultError::Unsafe));
    if v.owner_get(ID_A).is_err() {
        still_failing.push("a folder that can be opened again");
    }

    assert!(still_failing.is_empty(), "still failing after the fix on disk: {still_failing:?}");
}

#[test]
fn a_note_in_a_folder_turned_into_a_link_is_not_called_deleted_and_no_bot_is_given_it() {
    let d = Data::new();
    let v = d.vault();
    let folder = d.notes().join("work");
    put(&folder, ID_A, &doc("Plan", "", "x"));
    v.reindex().unwrap();
    let rev = v.owner_get(ID_A).unwrap().summary.rev;
    let allowed = access(vec![rule("a1", Kind::Note, ID_A)]);
    let sent = std::collections::BTreeSet::from([ID_A.to_string()]);
    // the folder is moved out of the vault and linked back: the note is still there, through the link
    let outside = Data::new();
    let away = outside.0.join("work");
    fs::rename(&folder, &away).unwrap();
    symlink(&away, &folder).unwrap();
    let text = fs::read(away.join(format!("{ID_A}.md"))).unwrap();
    assert_eq!(v.owner_get(ID_A).map(|_| ()), Err(VaultError::Unsafe));
    assert_eq!(v.update(ID_A, &rev, "Plan", &[], "y").map(|_| ()), Err(VaultError::Unsafe));
    assert_eq!(v.delete(ID_A).map(|_| ()), Err(VaultError::Unsafe));
    assert_eq!(v.first_hidden(&access(vec![]), &BOT, &sent), Some(ID_A.into()));
    assert!(v.unlisted(ID_A));
    // a bot gets nothing from behind the link, rule or no rule
    assert_eq!(v.get(&allowed, &BOT, ID_A).map(|_| ()), Err(VaultError::NotFound));
    assert!(v.list(&allowed, &BOT).is_empty());
    assert_eq!(fs::read(away.join(format!("{ID_A}.md"))).unwrap(), text, "nothing was written or removed through the link");
    // the link leads nowhere for now (a drive that is not plugged in)
    let unplugged = outside.0.join("unplugged");
    fs::rename(&away, &unplugged).unwrap();
    assert_eq!(v.owner_get(ID_A).map(|_| ()), Err(VaultError::Unsafe));
    // the folder is put back: the next try works
    fs::remove_file(&folder).unwrap();
    fs::rename(&unplugged, &folder).unwrap();
    assert!(v.owner_get(ID_A).is_ok());
}

#[test]
fn a_link_to_a_file_does_not_make_a_deleted_note_block() {
    let d = Data::new();
    let v = d.vault();
    let file = put(&d.notes(), ID_A, &doc("Plan", "", "x"));
    let outside = Data::new();
    fs::write(outside.0.join("readme.txt"), "text").unwrap();
    symlink(outside.0.join("readme.txt"), d.notes().join("readme.txt")).unwrap();
    symlink(outside.0.join("readme.txt"), d.notes().join(format!("{ID_B}.md"))).unwrap(); // named like a note
    v.reindex().unwrap();
    fs::remove_file(file).unwrap();
    assert_eq!(v.owner_get(ID_A).map(|_| ()), Err(VaultError::NotFound));
    assert_eq!(v.first_hidden(&access(vec![]), &BOT, &std::collections::BTreeSet::from([ID_A.to_string()])), None);
}

#[test]
fn a_link_to_a_plain_file_does_not_leave_the_list_unread_but_a_note_file_not_taken_in_does() {
    let d = Data::new();
    let v = d.vault();
    let outside = Data::new();
    fs::write(outside.0.join("readme.txt"), "text").unwrap();
    symlink(outside.0.join("readme.txt"), d.notes().join(format!("{ID_B}.md"))).unwrap(); // named like a note
    v.reindex().unwrap();
    assert!(!v.unread(), "no note is behind it");
    assert!(v.linked(), "but the link is said");
    assert_eq!(v.owner_get(ID_B).map(|_| ()), Err(VaultError::Unreadable), "its id is still not called deleted");
    // a real file that is not taken in (two names for one file) counts, also under the same id as the link
    let file = put(&d.notes().join("work"), ID_B, &doc("Plan", "", "x"));
    fs::hard_link(&file, outside.0.join("copy.md")).unwrap();
    v.reindex().unwrap();
    assert!(v.unread());
    assert!(!v.linked(), "a real file with that id is what is said");
    fs::remove_file(&file).unwrap();
    v.reindex().unwrap();
    assert!(!v.unread() && v.linked());
    // and so does a link to a folder
    symlink(&outside.0, d.notes().join("linked")).unwrap();
    v.reindex().unwrap();
    assert!(v.unread());
}

#[test]
fn a_link_named_like_a_note_that_leads_to_a_folder_is_a_folder_not_looked_into() {
    let d = Data::new();
    let v = d.vault();
    let folder = d.notes().join("work");
    put(&folder, ID_A, &doc("Plan", "", "x"));
    v.reindex().unwrap();
    let outside = Data::new();
    let away = outside.0.join("work");
    fs::rename(&folder, &away).unwrap();
    symlink(&away, d.notes().join(format!("{ID_B}.md"))).unwrap();
    assert_eq!(v.owner_get(ID_A).map(|_| ()), Err(VaultError::Unsafe));
    assert_eq!(v.first_hidden(&access(vec![]), &BOT, &std::collections::BTreeSet::from([ID_A.to_string()])), Some(ID_A.into()));
    assert!(v.list(&access(vec![rule("a1", Kind::Note, ID_A)]), &BOT).is_empty());
}

#[test]
fn a_folder_listing_that_breaks_off_does_not_mean_its_notes_are_deleted() {
    use std::sync::atomic::Ordering;
    let d = Data::new();
    let v = d.vault();
    let file = put(&d.notes(), ID_A, &doc("Plan", "", "x"));
    v.reindex().unwrap();
    v.cut_listing.store(true, Ordering::Relaxed);
    v.reindex().unwrap();
    assert_eq!(v.owner_get(ID_A).map(|_| ()), Err(VaultError::Unsafe));
    assert_eq!(v.delete(ID_A).map(|_| ()), Err(VaultError::Unsafe));
    assert!(file.exists());
    assert_eq!(v.first_hidden(&access(vec![]), &BOT, &std::collections::BTreeSet::from([ID_A.to_string()])), Some(ID_A.into()));
    assert_eq!(v.get(&access(vec![rule("a1", Kind::Note, ID_A)]), &BOT, ID_A).map(|_| ()), Err(VaultError::NotFound));
    // the folder can be read to its end again: the next try works
    v.cut_listing.store(false, Ordering::Relaxed);
    assert!(v.owner_get(ID_A).is_ok());
}

#[test]
fn a_folder_listing_that_breaks_off_makes_no_second_folder() {
    use std::sync::atomic::Ordering;
    let d = Data::new();
    let v = d.vault();
    put(&d.notes().join("Work"), ID_A, &doc("Plan", "", "x"));
    v.reindex().unwrap();
    let folders = || fs::read_dir(d.notes()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| !n.starts_with('.')).collect::<Vec<_>>();
    v.delete(ID_A).unwrap();
    v.cut_listing.store(true, Ordering::Relaxed);
    // "work" may be on disk already under another spelling: nothing is made or written
    assert_eq!(v.create("work", "New", &[], "x").map(|_| ()), Err(VaultError::Unsafe));
    assert_eq!(v.restore(ID_A).map(|_| ()), Err(VaultError::Unsafe));
    assert_eq!(folders(), ["Work"]);
    // the folder can be read to its end again: both work, in the folder that is there
    v.cut_listing.store(false, Ordering::Relaxed);
    assert!(v.restore(ID_A).is_ok());
    assert!(v.create("work", "New", &[], "x").is_ok());
    assert_eq!(folders(), ["Work"]);
}

#[test]
fn without_file_types_from_the_file_system_folders_and_links_are_still_told_apart() {
    use std::sync::atomic::Ordering;
    let start = || {
        let d = Data::new();
        let v = d.vault();
        v.untyped.store(true, Ordering::Relaxed);
        let folder = d.notes().join("work");
        put(&folder, ID_A, &doc("Plan", "", "x"));
        v.reindex().unwrap();
        assert_eq!(v.owner_list().len(), 1, "a folder is still walked");
        (d, v, folder)
    };
    let sent = std::collections::BTreeSet::from([ID_A.to_string()]);
    let mut called_deleted = vec![];

    let (_d, v, folder) = start();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).unwrap();
    v.reindex().unwrap();
    let said = v.owner_get(ID_A).map(|_| ());
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap(); // before any assert, so the folder can be removed
    if said != Err(VaultError::Unsafe) {
        called_deleted.push("a folder that cannot be opened");
    }

    // it can be listed but not entered, so what is in it cannot be told apart
    let (_d, v, folder) = start();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o400)).unwrap();
    v.reindex().unwrap();
    let hidden = v.first_hidden(&access(vec![]), &BOT, &sent);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    if hidden.is_none() {
        called_deleted.push("a folder that can be listed but not entered");
    }

    let (_d, v, folder) = start();
    let outside = Data::new();
    let away = outside.0.join("work");
    fs::rename(&folder, &away).unwrap();
    symlink(&away, &folder).unwrap();
    if v.owner_get(ID_A).map(|_| ()) != Err(VaultError::Unsafe) {
        called_deleted.push("a folder turned into a link");
    }
    assert!(called_deleted.is_empty(), "called deleted: {called_deleted:?}");

    // a note that really is gone is still just gone
    let (_d, v, folder) = start();
    fs::remove_file(folder.join(format!("{ID_A}.md"))).unwrap();
    assert_eq!(v.owner_get(ID_A).map(|_| ()), Err(VaultError::NotFound));
    assert_eq!(v.first_hidden(&access(vec![]), &BOT, &sent), None);
}

#[test]
fn a_note_that_was_really_deleted_does_not_block_a_bot() {
    let d = Data::new();
    let v = d.vault();
    let file = put(&d.notes(), ID_A, &doc("Plan", "", "x"));
    v.reindex().unwrap();
    fs::remove_file(file).unwrap();
    v.reindex().unwrap();
    assert_eq!(v.first_hidden(&access(vec![]), &BOT, &std::collections::BTreeSet::from([ID_A.to_string()])), None);
    assert_eq!(v.owner_get(ID_A).map(|_| ()), Err(VaultError::NotFound));
}

#[test]
fn a_folder_that_cannot_be_opened_hides_the_notes_that_are_missing() {
    let d = Data::new();
    let v = d.vault();
    let folder = d.notes().join("work");
    put(&folder, ID_A, &doc("Plan", "", "x"));
    v.reindex().unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).unwrap();
    v.reindex().unwrap();
    let hidden = v.first_hidden(&access(vec![]), &BOT, &std::collections::BTreeSet::from([ID_A.to_string()]));
    let said = v.owner_get(ID_A).map(|_| ());
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap(); // so the folder can be removed
    assert_eq!(hidden, Some(ID_A.into()));
    assert_ne!(said, Err(VaultError::NotFound));
}

#[test]
fn secret_ids_names_the_notes_no_bot_is_given() {
    let d = Data::new();
    let v = d.vault();
    let ok = new(&v, "", "Fine", "x");
    put(&d.notes(), ID_A, &doc("Odd", "", "sk-proj-Abc123Def456Ghi789Jkl012Mno345"));
    v.reindex().unwrap();
    let secret = v.secret_ids();
    assert!(secret.contains(ID_A) && !secret.contains(&ok.id), "{secret:?}");
}

/// The same cases are run by `web/src/features/notes/foldTitle.test.ts`: the page's `foldTitle` must say what `fold` says
/// (S18 L3), or a `[[link]]` the page calls missing would be a note Rust calls a duplicate.
#[test]
fn fold_gives_the_answers_the_page_expects() {
    let cases: Vec<(String, String)> = serde_json::from_str(include_str!("../../tests/fold-cases.json")).unwrap();
    assert!(cases.len() > 30);
    for (input, want) in cases {
        assert_eq!(fold(&input), want, "{input:?}");
    }
}

#[test]
fn header_lines_a_rewrite_drops_are_seen() {
    let more = |head: &str| more_header(format!("---\n{head}---\ntext: not a header\n").as_bytes());
    assert!(!more("title: \"a\"\ntags: [\"x\"]\n") && !more("title: a\n\ntags: []\r\n") && !more("title: a\n"));
    for head in ["title: a\nid: 1\n", "title: a\ntitle: b\n", "title: a\ntags:\n  - x\n", "title: a\ntags: x, y\n", "title: a\ntags: []\ntags: []\n"] {
        assert!(more(head), "{head:?}");
    }
}
