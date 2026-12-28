use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!("aw-bots-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(std::fs::canonicalize(&p).unwrap())
    }
    fn bots(&self) -> Bots {
        Bots::at(&self.0)
    }
    fn dir(&self) -> PathBuf {
        self.0.join("bots")
    }
    fn file(&self, name: &str) -> PathBuf {
        self.dir().join(name)
    }
    /// A file as a hand (or another version) could leave it
    fn put(&self, name: &str, text: &str, mode: u32) {
        use std::os::unix::fs::DirBuilderExt;
        let _ = std::fs::DirBuilder::new().mode(0o700).create(self.dir());
        std::fs::write(self.file(name), text).unwrap();
        std::fs::set_permissions(self.file(name), std::fs::Permissions::from_mode(mode)).unwrap();
    }
    fn tree(&self) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(&self.0).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        out.sort();
        out
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

fn bot(name: &str) -> Bot {
    Bot { name: name.into(), role: "Writer".into(), color: 3, ..Bot::default_bot() }
}

const A: &str = "0123456789abcdef";
const B: &str = "fedcba9876543210";

fn bots_json(bots: &[Value]) -> String {
    json!({ "version": 1, "bots": bots }).to_string()
}

fn raw_bot(id: &str) -> Value {
    json!({ "id": id, "name": "Raw", "role": "Tag", "color": 2, "instructions": "", "mcp": [] })
}

fn assign_json(entries: &[(&str, &str)]) -> String {
    let chats: Map<String, Value> = entries.iter().map(|(c, b)| ((*c).into(), json!(b))).collect();
    json!({ "version": 1, "chats": chats }).to_string()
}

// ---- B1 to B4: who a chat is

#[test]
fn s33_b3_a_stand_in_thread_is_recorded_for_the_chats_own_bot() {
    let t = Tmp::new();
    t.bots().carry("home", "new").unwrap();
    assert!(t.tree().is_empty(), "no bot store: nothing is made (G1)");
    t.put("assign.json", &assign_json(&[("mine", A)]), 0o600);
    t.bots().carry("plain", "new").unwrap();
    assert_eq!(t.bots().who("new"), Who::Default, "a Default chat writes nothing");
    // the raw id goes over, so a bot that is unknown stays no bot, never Default
    t.bots().carry("mine", "next").unwrap();
    assert_eq!(t.bots().who("next"), Who::NoBot);
    t.put("assign.json", "{", 0o600);
    assert!(t.bots().carry("mine", "next").is_err(), "a refused record is not written over");
    assert_eq!(std::fs::read_to_string(t.file("assign.json")).unwrap(), "{");
}

#[test]
fn b1_the_bot_of_a_chat_comes_from_its_own_record() {
    let t = Tmp::new();
    let b = t.bots();
    let made = b.add(&bot("Scribe")).unwrap();
    b.bind("chat-1", &made.id).unwrap();
    assert_eq!(b.who("chat-1"), Who::Bot(made.id.clone()));
    assert_eq!(b.who("chat-2"), Who::Default, "another chat has no entry");
    assert_eq!(std::fs::read_to_string(t.file("assign.json")).unwrap(), assign_json(&[("chat-1", &made.id)]));
}

#[test]
fn b1_chat_new_names_a_bot_only_if_it_exists_and_default_writes_nothing() {
    let t = Tmp::new();
    let b = t.bots();
    // an unknown id is refused, in both halves, and never becomes Default
    assert_eq!(b.check_new(A), Err(BotsError::NotFound));
    assert_eq!(b.bind("chat-1", A), Err(BotsError::NotFound));
    assert_eq!(b.who("chat-1"), Who::Default, "nothing was written for it");
    assert_eq!(t.tree(), Vec::<String>::new(), "a refused id makes no folder and no file");
    // `default` and `check_new` of a known bot write no assign entry
    b.check_new(DEFAULT_ID).unwrap();
    b.bind("chat-1", DEFAULT_ID).unwrap();
    let made = b.add(&bot("Scribe")).unwrap();
    b.check_new(&made.id).unwrap();
    assert!(!t.file("assign.json").exists());
    // a name is not an id
    assert_eq!(b.check_new("Scribe"), Err(BotsError::NotFound));
}

#[test]
fn b1_a_bot_that_is_being_deleted_cannot_get_a_chat() {
    let t = Tmp::new();
    t.put("bots.json", &bots_json(&[json!({ "id": A, "name": "Old", "role": "Tag", "color": 2, "instructions": "", "mcp": [], "deleting": true })]), 0o600);
    let b = t.bots();
    assert_eq!(b.check_new(A), Err(BotsError::Deleting));
    assert_eq!(b.bind("chat-1", A), Err(BotsError::Deleting));
    assert!(!t.file("assign.json").exists());
}

#[test]
fn b2_an_id_is_made_by_the_app_and_two_bots_with_one_name_differ() {
    let t = Tmp::new();
    let b = t.bots();
    let one = b.add(&Bot { id: "chosen-by-the-ui".into(), ..bot("Twin") }).unwrap();
    let two = b.add(&bot("Twin")).unwrap();
    assert_ne!(one.id, "chosen-by-the-ui");
    assert!(hex_id(&one.id) && hex_id(&two.id));
    assert_ne!(one.id, two.id);
    let mut ids: HashSet<String> = HashSet::new();
    for n in 0..18 {
        ids.insert(b.add(&bot(&format!("Bot {n}"))).unwrap().id);
    }
    assert_eq!(ids.len(), 18, "20 bots, 20 ids");
    // a bot that is asked to be "deleting" on save is not: only a delete sets that
    let sneaky = b.list().unwrap();
    assert!(sneaky.iter().all(|x| !x.deleting));
}

#[test]
fn b3_a_chat_is_never_moved_to_another_bot() {
    let t = Tmp::new();
    let b = t.bots();
    let (one, two) = (b.add(&bot("One")).unwrap(), b.add(&bot("Two")).unwrap());
    b.bind("chat-1", &one.id).unwrap();
    b.bind("chat-1", &one.id).unwrap(); // the same again changes nothing
    assert_eq!(b.bind("chat-1", &two.id), Err(BotsError::BadValue));
    assert_eq!(b.who("chat-1"), Who::Bot(one.id));
}

#[test]
fn b4_no_entry_is_default_a_known_id_is_its_bot_an_unknown_id_is_no_bot() {
    let t = Tmp::new();
    t.put("bots.json", &bots_json(&[raw_bot(A)]), 0o600);
    t.put("assign.json", &assign_json(&[("known", A), ("unknown", B)]), 0o600);
    let b = t.bots();
    assert_eq!(b.who("nothing"), Who::Default);
    assert_eq!(b.who("known"), Who::Bot(A.into()));
    assert_eq!(b.who("unknown"), Who::NoBot, "never Default's rights");
}

#[test]
fn b4_a_deleting_bot_is_no_bot_for_its_chats() {
    let t = Tmp::new();
    t.put("bots.json", &bots_json(&[json!({ "id": A, "name": "Old", "role": "Tag", "color": 2, "instructions": "", "mcp": [], "deleting": true })]), 0o600);
    t.put("assign.json", &assign_json(&[("c", A)]), 0o600);
    assert_eq!(t.bots().who("c"), Who::NoBot);
}

#[test]
fn s33_i1_only_a_usable_bot_is_told_its_instructions_and_debug_never_prints_them() {
    let t = Tmp::new();
    let with = |id: &str| json!({ "id": id, "name": "N", "role": "R", "color": 2, "instructions": "say HERON", "mcp": [] });
    let mut leaving = with(B);
    leaving["deleting"] = json!(true);
    t.put("bots.json", &bots_json(&[with(A), leaving]), 0o600);
    let b = t.bots();
    let told = b.told(&Who::Bot(A.into()));
    assert_eq!(told.0, format!("{INSTRUCTIONS_HEADER}\n\nsay HERON"));
    for who in [Who::Bot(B.into()), Who::Bot("00000000000000ff".into()), Who::NoBot, Who::Default] {
        assert_eq!(b.told(&who).0, "", "{who:?}");
    }
    let cell = WhoCell::default();
    cell.set_instructions(told);
    assert!(!format!("{cell:?}").contains("HERON"));
    t.put("bots.json", "{\"version\":99}", 0o600);
    assert_eq!(b.told(&Who::Bot(A.into())).0, "", "a refused file");
}

// ---- G1: additive only

#[test]
fn g1_without_a_bots_folder_everything_is_default_and_nothing_is_written() {
    let t = Tmp::new();
    let b = t.bots();
    assert_eq!(b.who("any"), Who::Default);
    assert_eq!(b.list().unwrap(), vec![]);
    assert_eq!(b.layout().unwrap(), Layout::default());
    assert!(b.seen().unwrap().is_empty());
    assert!(b.assigned().is_empty());
    b.check_new(DEFAULT_ID).unwrap();
    b.bind("any", DEFAULT_ID).unwrap();
    assert_eq!(t.tree(), Vec::<String>::new(), "no bots/ folder, no file");
}

#[test]
fn g1_a_bot_chat_touches_only_the_bots_folder() {
    let t = Tmp::new();
    std::fs::write(t.0.join("chats.json"), "{}").unwrap();
    let before = std::fs::read(t.0.join("chats.json")).unwrap();
    let b = t.bots();
    let made = b.add(&bot("Scribe")).unwrap();
    b.bind("chat-1", &made.id).unwrap();
    assert_eq!(t.tree(), vec!["bots", "chats.json"]);
    assert_eq!(std::fs::read(t.0.join("chats.json")).unwrap(), before);
    let mut files: Vec<String> = std::fs::read_dir(t.dir()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    assert_eq!(files, vec!["assign.json", "bots.json", "lock"], "no temp file stays");
    assert_eq!(mode(&t.dir()), 0o700);
    for f in files {
        assert_eq!(mode(&t.file(&f)), 0o600, "{f}");
    }
}

// ---- G2: strict reads

/// What each of the four files refuses
fn bad_files() -> Vec<(&'static str, Vec<String>)> {
    let long = "x".repeat(1100);
    vec![
        ("bots.json", vec![
            json!({ "version": 2, "bots": [] }).to_string(),
            json!({ "version": 1, "bots": [], "extra": 1 }).to_string(),
            "not json".into(),
            "[]".into(),
            json!({ "bots": [] }).to_string(),
            bots_json(&[json!({ "id": A, "name": "N", "role": "R", "color": 2, "instructions": "", "mcp": [], "extra": 1 })]),
            bots_json(&[json!({ "id": "NOT-HEX", "name": "N", "role": "R", "color": 2, "instructions": "", "mcp": [] })]),
            bots_json(&[json!({ "id": A, "name": "N", "role": "R", "color": 9, "instructions": "", "mcp": [] })]),
            bots_json(&[json!({ "id": A, "name": "N\u{0007}", "role": "R", "color": 2, "instructions": "", "mcp": [] })]),
            bots_json(&[json!({ "id": A, "name": "N", "role": "R", "color": 2, "instructions": "password = hunter2hunter2", "mcp": [] })]),
            bots_json(&[json!({ "id": A, "name": "N", "role": "R", "color": 2, "instructions": "", "mcp": [], "deleting": false })]),
            bots_json(&[raw_bot(A), raw_bot(A)]),
            bots_json(&(0..21).map(|n| raw_bot(&format!("{n:016x}"))).collect::<Vec<_>>()),
            bots_json(&[json!({ "id": A, "name": long, "role": "R", "color": 2, "instructions": "", "mcp": [] })]),
        ]),
        ("assign.json", vec![
            json!({ "version": 2, "chats": {} }).to_string(),
            json!({ "version": 1, "chats": {}, "extra": 1 }).to_string(),
            json!({ "version": 1, "chats": { "c": "default" } }).to_string(),
            json!({ "version": 1, "chats": { "c": 5 } }).to_string(),
            json!({ "version": 1, "chats": { "has space": A } }).to_string(),
            "{".into(),
        ]),
        ("layout.json", vec![
            json!({ "version": 2, "pins": [], "folders": [] }).to_string(),
            json!({ "version": 1, "pins": [], "folders": [], "extra": 1 }).to_string(),
            json!({ "version": 1, "pins": [A, B, "1111111111111111", "2222222222222222"], "folders": [] }).to_string(),
            json!({ "version": 1, "pins": [A, A], "folders": [] }).to_string(),
            json!({ "version": 1, "pins": ["x"], "folders": [] }).to_string(),
            json!({ "version": 1, "pins": [], "folders": [{ "id": A, "name": "F", "bots": [B], "extra": 1 }] }).to_string(),
            json!({ "version": 1, "pins": [], "folders": [{ "id": A, "name": "F", "bots": [B] }, { "id": B, "name": "G", "bots": [B] }] }).to_string(),
            json!({ "version": 1, "pins": [], "folders": [{ "id": A, "name": "bad\u{202e}name", "bots": [] }] }).to_string(),
            json!({ "version": 1, "pins": [], "folders": [{ "id": A, "name": "F", "bots": [], "closed": false }] }).to_string(),
            json!({ "version": 1, "pins": [], "folders": [{ "id": A, "name": "F", "bots": [], "closed": null }] }).to_string(),
            json!({ "version": 1, "pins": [], "folders": [{ "id": A, "name": "F", "bots": [], "closed": "true" }] }).to_string(),
        ]),
        ("seen.json", vec![
            json!({ "version": 2, "chats": {} }).to_string(),
            json!({ "version": 1, "chats": { "c": "yesterday" } }).to_string(),
            json!({ "version": 1, "chats": { "c": -1 } }).to_string(),
            json!({ "version": 1, "chats": {}, "extra": 1 }).to_string(),
        ]),
    ]
}

fn read_of(b: &Bots, name: &str) -> Result<(), BotsError> {
    match name {
        "bots.json" => b.list().map(drop),
        "assign.json" => b.read_assign().map(drop),
        "layout.json" => b.layout().map(drop),
        _ => b.seen().map(drop),
    }
}

#[test]
fn g2_every_file_is_refused_as_a_whole_for_a_bad_version_key_or_value() {
    for (name, texts) in bad_files() {
        for text in texts {
            let t = Tmp::new();
            t.put(name, &text, 0o600);
            assert!(matches!(read_of(&t.bots(), name), Err(BotsError::Unsafe(_))), "{name}: {text}");
        }
    }
}

#[test]
fn g2_a_bad_owner_mode_size_or_link_is_refused_for_every_file() {
    for name in ["bots.json", "assign.json", "layout.json", "seen.json"] {
        let good = match name {
            "bots.json" => bots_json(&[]),
            "assign.json" => assign_json(&[]),
            "layout.json" => json!({ "version": 1, "pins": [], "folders": [] }).to_string(),
            _ => json!({ "version": 1, "chats": {} }).to_string(),
        };
        let t = Tmp::new();
        t.put(name, &good, 0o600);
        read_of(&t.bots(), name).unwrap();
        for bad_mode in [0o644, 0o400, 0o666, 0o700] {
            std::fs::set_permissions(t.file(name), std::fs::Permissions::from_mode(bad_mode)).unwrap();
            assert!(matches!(read_of(&t.bots(), name), Err(BotsError::Unsafe(_))), "{name} mode {bad_mode:o}");
        }
        // a link to a good file
        std::fs::remove_file(t.file(name)).unwrap();
        std::fs::write(t.0.join("elsewhere.json"), &good).unwrap();
        std::fs::set_permissions(t.0.join("elsewhere.json"), std::fs::Permissions::from_mode(0o600)).unwrap();
        symlink(t.0.join("elsewhere.json"), t.file(name)).unwrap();
        assert!(matches!(read_of(&t.bots(), name), Err(BotsError::Unsafe(_))), "{name} link");
        // a file linked from somewhere else too (a hard link)
        std::fs::remove_file(t.file(name)).unwrap();
        t.put(name, &good, 0o600);
        std::fs::hard_link(t.file(name), t.0.join("second-name.json")).unwrap();
        assert!(matches!(read_of(&t.bots(), name), Err(BotsError::Unsafe(_))), "{name} hard link");
        std::fs::remove_file(t.0.join("second-name.json")).unwrap();
        assert!(read_of(&t.bots(), name).is_ok(), "{name} the same file with one name is read");
        // a file over its cap, even if it is valid JSON
        std::fs::remove_file(t.file(name)).unwrap();
        t.put(name, &format!("{}{}", good, " ".repeat(5 * 1024 * 1024)), 0o600);
        assert!(matches!(read_of(&t.bots(), name), Err(BotsError::Unsafe(_))), "{name} size");
    }
}

#[test]
fn g2_a_folder_that_is_open_to_others_or_a_link_is_refused() {
    let t = Tmp::new();
    t.put("bots.json", &bots_json(&[]), 0o600);
    std::fs::set_permissions(t.dir(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(t.bots().list(), Err(BotsError::Unsafe(_))));
    assert!(matches!(t.bots().add(&bot("N")), Err(BotsError::Unsafe(_))));
    let l = Tmp::new();
    std::fs::create_dir_all(l.0.join("real")).unwrap();
    std::fs::set_permissions(l.0.join("real"), std::fs::Permissions::from_mode(0o700)).unwrap();
    symlink(l.0.join("real"), l.dir()).unwrap();
    assert!(matches!(l.bots().list(), Err(BotsError::Unsafe(_))));
}

#[test]
fn g2_a_refused_file_is_never_overwritten() {
    let t = Tmp::new();
    t.put("bots.json", &json!({ "version": 2, "bots": [] }).to_string(), 0o600);
    let before = std::fs::read(t.file("bots.json")).unwrap();
    assert!(matches!(t.bots().add(&bot("N")), Err(BotsError::Unsafe(_))));
    assert_eq!(std::fs::read(t.file("bots.json")).unwrap(), before);

    let t = Tmp::new();
    t.put("bots.json", &bots_json(&[raw_bot(A)]), 0o600);
    t.put("assign.json", &json!({ "version": 9, "chats": {} }).to_string(), 0o600);
    let before = std::fs::read(t.file("assign.json")).unwrap();
    assert!(matches!(t.bots().bind("c", A), Err(BotsError::Unsafe(_))));
    assert!(matches!(t.bots().check_new(A), Err(BotsError::Unsafe(_))), "no chat is made before the link can be written");
    assert_eq!(std::fs::read(t.file("assign.json")).unwrap(), before);
}

#[test]
fn g2_a_refused_bots_or_assign_file_fails_closed_never_as_all_default() {
    for refused in ["bots.json", "assign.json"] {
        let t = Tmp::new();
        t.put("bots.json", &bots_json(&[raw_bot(A)]), 0o600);
        t.put("assign.json", &assign_json(&[("with-bot", A)]), 0o600);
        assert_eq!(t.bots().who("with-bot"), Who::Bot(A.into()));
        t.put(refused, "{\"version\":99}", 0o600);
        for chat in ["with-bot", "no-entry"] {
            assert_eq!(t.bots().who(chat), Who::NoBot, "{refused} refused: {chat} has no rights");
        }
    }
}

#[test]
fn g2_a_refused_layout_or_seen_file_carries_no_rights() {
    let t = Tmp::new();
    t.put("bots.json", &bots_json(&[raw_bot(A)]), 0o600);
    t.put("assign.json", &assign_json(&[("c", A)]), 0o600);
    t.put("layout.json", "{\"version\":99}", 0o600);
    t.put("seen.json", "{\"version\":99}", 0o600);
    let b = t.bots();
    assert!(b.layout().is_err() && b.seen().is_err());
    assert_eq!(b.who("c"), Who::Bot(A.into()));
    assert_eq!(b.who("other"), Who::Default);
    assert_eq!(std::fs::read_to_string(t.file("layout.json")).unwrap(), "{\"version\":99}");
}

#[test]
fn g2_files_the_app_wrote_read_back() {
    let t = Tmp::new();
    t.put("layout.json", &json!({ "version": 1, "pins": [A, B], "folders": [{ "id": A, "name": "Work", "bots": [B] }] }).to_string(), 0o600);
    t.put("seen.json", &json!({ "version": 1, "chats": { "c1": 1700000000000u64 } }).to_string(), 0o600);
    let b = t.bots();
    let layout = b.layout().unwrap();
    assert_eq!(layout.pins, vec![A, B]);
    assert_eq!(layout.folders, vec![Folder { id: A.into(), name: "Work".into(), bots: vec![B.into()], closed: false }]);
    assert_eq!(b.seen().unwrap().get("c1"), Some(&1_700_000_000_000));
}

// ---- caps, U1, I1

#[test]
fn caps_name_role_instructions_bots_and_mcp() {
    let t = Tmp::new();
    let b = t.bots();
    assert!(b.add(&Bot { name: "n".repeat(40), role: "r".repeat(24), ..bot("x") }).is_ok());
    assert_eq!(b.add(&Bot { name: "n".repeat(41), ..bot("x") }), Err(BotsError::TooLong));
    assert_eq!(b.add(&Bot { role: "r".repeat(25), ..bot("x") }), Err(BotsError::TooLong));
    assert_eq!(b.add(&Bot { name: "  ".into(), ..bot("x") }), Err(BotsError::Empty));
    assert_eq!(b.add(&Bot { role: String::new(), ..bot("x") }), Err(BotsError::Empty));
    // Thai: the characters are counted, not the bytes, for a name (40 characters, 120 bytes)
    assert!(b.add(&Bot { name: "ก".repeat(40), ..bot("x") }).is_ok());
    // instructions: 2,000 characters (ASCII is 2,000 bytes); 2,000 Thai characters are 6,000 bytes and are the most there is
    assert!(b.add(&Bot { instructions: "a".repeat(2000), ..bot("x") }).is_ok());
    assert!(b.add(&Bot { instructions: "ก".repeat(2000), ..bot("x") }).is_ok());
    assert_eq!(b.add(&Bot { instructions: "a".repeat(2001), ..bot("x") }), Err(BotsError::TooLong));
    assert_eq!(b.add(&Bot { instructions: "ก".repeat(2001), ..bot("x") }), Err(BotsError::TooLong));
    assert_eq!(INSTRUCTION_BYTES, 3 * INSTRUCTION_CHARS);
    for bad in [Bot { color: 0, ..bot("x") }, Bot { color: 9, ..bot("x") }, Bot { engine: Some("gpt".into()), ..bot("x") }, Bot { folder: Some("relative/path".into()), ..bot("x") }, Bot { folder: Some("/a\nb".into()), ..bot("x") }, Bot { model: Some("has space".into()), ..bot("x") }, Bot { mcp: vec!["a".into(), "a".into()], ..bot("x") }, Bot { mcp: vec![String::new()], ..bot("x") }] {
        assert_eq!(b.add(&bad), Err(BotsError::BadValue), "{bad:?}");
    }
    assert_eq!(b.add(&Bot { mcp: (0..33).map(|n| format!("s{n}")).collect(), ..bot("x") }), Err(BotsError::TooMany));
    // everything that was saved reads back as it was kept (the strict read agrees with the caps)
    let kept = b.list().unwrap();
    assert_eq!(kept.len(), 4);
}

#[test]
fn caps_at_most_20_bots() {
    let t = Tmp::new();
    let b = t.bots();
    for n in 0..MAX_BOTS {
        b.add(&bot(&format!("Bot {n}"))).unwrap();
    }
    assert_eq!(b.add(&bot("one too many")), Err(BotsError::TooMany));
    assert_eq!(b.list().unwrap().len(), MAX_BOTS);
}

#[test]
fn a_bots_ordinary_folder_path_is_not_a_secret_and_a_key_in_a_path_still_is() {
    let t = Tmp::new();
    let b = t.bots();
    let with = |folder: &str| Bot { folder: Some(folder.to_owned()), ..bot("Desk") };
    // each has 32 characters or more with a capital, a small letter and a digit, and no space or dot
    for folder in [
        "/Users/sample/Developer/ClientWork/Website2026",
        "/Users/sample/Documents/GitHub/my-App-v2",
        "/Users/sample/Library/CloudStorage/GoogleDrive-Team/Q4Report",
        "/Users/sample/Projects/MyProjectBackup2026FinalVersionCopy",
        "/Volumes/Work-SSD/Clients/Sample-Co/Sprint12/iOSAppRewrite",
    ] {
        assert!(crate::memory::looks_secret(folder), "the text rule is as it was: {folder}");
        let id = b.add(&with(folder)).unwrap_or_else(|e| panic!("{folder}: {e:?}")).id;
        assert_eq!(b.find(&id).unwrap().folder.as_deref(), Some(folder), "and it reads back");
    }
    // names that start like a key's prefix but are plain words (Security, PR #323)
    for folder in [
        "/Users/sample/work/sk-learn-pipeline-experiments",
        "/Users/sample/sk-customer-portal-frontend",
        "/Users/sample/npm_packages_for_the_design_system",
        "/Users/sample/pypi-mirror-for-the-internal-build-tools",
        // Thai and emoji names are ordinary names too (Security, PR #326)
        "/Users/sample/งานลูกค้าปี2026/WebsiteRedesignV2Final",
        "/Users/sample/Projects/🚀LaunchPlanForTheNewWebsite2026",
    ] {
        b.add(&with(folder)).unwrap_or_else(|e| panic!("{folder}: {e:?}"));
    }
    let tail = "a1B2c3D4".repeat(5);
    for folder in [
        format!("/Users/sample/ghp_{tail}"),
        format!("/Users/sample/Work/sk-{tail}/notes"),
        format!("/Users/sample/Work/old.ghp_{tail}"),
        format!("/Users/sample/{}/ghp_{tail}", "deep-folder/".repeat(50)),
        "/Users/sample/AKIAIOSFODNN7EXAMPLE".to_owned(),
        "/Users/sample/password=hunter2".to_owned(),
        "/Users/sample/Work/db_token: hunter2".to_owned(),
        // a sign, Thai letters or emoji in front does not hide a key (Security, PR #326 L1)
        format!("/Users/sample/#ghp_{tail}"),
        format!("/Users/sample/🔑ghp_{tail}"),
        format!("/Users/sample/งานghp_{tail}/notes"),
    ] {
        assert_eq!(b.add(&with(&folder)).map(|_| ()), Err(BotsError::SecretDetected), "{folder}");
    }
}

#[test]
fn u1_name_and_role_are_plain_text_and_never_a_secret() {
    let t = Tmp::new();
    let b = t.bots();
    let made = b.add(&Bot { name: "  Sc\u{1b}[31mri\u{202e}be\u{7}\n2 ".into(), role: "Wri\u{200f}ter".into(), ..bot("x") }).unwrap();
    assert_eq!(made.name, "Scribe 2");
    assert_eq!(made.role, "Writer");
    let secret = "ghp_aB3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0eF3hJ6"; // 40 characters: the secret check, not the length, refuses it
    for bad in [Bot { name: secret.into(), ..bot("x") }, Bot { role: "token=abcdef123456".into(), ..bot("x") }] {
        let err = b.add(&bad).unwrap_err();
        assert_eq!(err, BotsError::SecretDetected);
        assert!(!err.message().contains("ghp_") && !format!("{err:?}").contains("ghp_"), "the text is never echoed");
    }
    assert_eq!(b.list().unwrap().len(), 1, "a refused bot is not kept");
}

#[test]
fn i1_instructions_are_cleaned_and_a_secret_is_refused_without_echo() {
    let t = Tmp::new();
    let b = t.bots();
    let made = b.add(&Bot { instructions: "  Always be brief.\nAnswer in Thai.\u{200f}\u{7}  ".into(), ..bot("x") }).unwrap();
    assert_eq!(made.instructions, "Always be brief.\nAnswer in Thai.", "lines stay, escapes and bidi marks go");
    let err = b.add(&Bot { instructions: "use password = hunter2hunter2 for it".into(), ..bot("x") }).unwrap_err();
    assert_eq!(err, BotsError::SecretDetected);
    assert!(!err.message().contains("hunter2") && !format!("{err:?}").contains("hunter2"));
    assert_eq!(b.list().unwrap().len(), 1);
}

/// S33 I1 (Security on #309): a folder path, a model id, an effort and an MCP name are never a key either
#[test]
fn i1_a_folder_model_effort_or_mcp_name_that_looks_like_a_key_is_refused_without_echo() {
    let t = Tmp::new();
    let b = t.bots();
    let secret = "ghp_aB3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0eF3hJ6";
    for bad in [
        Bot { folder: Some(format!("/work/{secret}")), ..bot("x") },
        Bot { model: Some(secret.into()), ..bot("x") },
        Bot { effort: Some(secret.into()), ..bot("x") },
        Bot { mcp: vec![secret.into()], ..bot("x") },
    ] {
        let err = b.add(&bad).unwrap_err();
        assert_eq!(err, BotsError::SecretDetected);
        assert!(!err.message().contains("ghp_") && !format!("{err:?}").contains("ghp_"), "the text is never echoed");
    }
    assert!(!t.dir().exists(), "a refused bot makes no folder");
    let ok = b.add(&Bot { folder: Some("/work/project".into()), model: Some("claude-haiku-5-5".into()), effort: Some("high".into()), mcp: vec!["notes".into()], ..bot("x") }).unwrap();
    assert_eq!((ok.folder.as_deref(), ok.model.as_deref()), (Some("/work/project"), Some("claude-haiku-5-5")));
}

/// S33 I5: the folder itself is opened without following a link, so a link put in its place is refused for a read and a write, and
/// nothing is made through it
#[test]
fn i5_a_link_in_place_of_the_bots_folder_is_refused_for_reads_and_writes_and_nothing_is_made_through_it() {
    let l = Tmp::new();
    let real = l.0.join("real");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700)).unwrap();
    symlink(&real, l.dir()).unwrap();
    assert!(matches!(l.bots().list(), Err(BotsError::Unsafe(_))));
    assert!(matches!(l.bots().add(&bot("N")), Err(BotsError::Unsafe(_))));
    assert!(matches!(l.bots().bind("chat-1", A), Err(BotsError::Unsafe(_)) | Err(BotsError::NotFound)));
    assert_eq!(std::fs::read_dir(&real).unwrap().count(), 0, "nothing was made in the folder the link points at");
    assert_eq!(l.bots().who("chat-1"), Who::NoBot, "a refused store carries no rights");
    // a file in place of the folder is refused the same way
    let f = Tmp::new();
    std::fs::write(f.dir(), "x").unwrap();
    assert!(matches!(f.bots().list(), Err(BotsError::Unsafe(_))));
}

// ---- lock and crash

#[test]
fn a_write_that_fails_leaves_the_old_file_and_no_temp_file() {
    let t = Tmp::new();
    let b = t.bots();
    let one = b.add(&bot("One")).unwrap();
    let before = std::fs::read(t.file("bots.json")).unwrap();
    b.fail_write.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(b.add(&bot("Two")), Err(BotsError::Unsafe(_))));
    assert_eq!(std::fs::read(t.file("bots.json")).unwrap(), before);
    assert_eq!(b.list().unwrap(), vec![one]);
    assert!(std::fs::read_dir(t.dir()).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")));
    b.add(&bot("Two")).unwrap();
    assert_eq!(b.list().unwrap().len(), 2);
}

/// S33 L2: a folder in the place of the next temp file of `mcp.json`, so that only that file cannot be written
fn block_mcp(t: &Tmp) -> PathBuf {
    let at = t.dir().join(format!("mcp.json.{}.tmp", std::process::id()));
    std::fs::create_dir(&at).unwrap();
    at
}

#[test]
fn s33_l2_a_removed_name_leaves_the_bots_but_an_unwritable_mcp_json_is_an_error() {
    let t = Tmp::new();
    let b = t.bots();
    let id = b.add(&Bot { mcp: vec!["notes".into()], ..bot("One") }).unwrap().id;
    b.bind("chat-1", &id).unwrap();
    let at = block_mcp(&t);
    assert!(matches!(b.drop_mcp("notes"), Err(BotsError::Unsafe(_))), "the caller changes nothing of the list");
    assert!(b.list().unwrap()[0].mcp.is_empty(), "bots.json was written first");
    assert_eq!(b.chat_mcp("chat-1"), ["notes"], "the chat keeps its copy, of a server that was not removed");
    std::fs::remove_dir(at).unwrap();
    b.drop_mcp("notes").unwrap();
    assert!(b.chat_mcp("chat-1").is_empty());
}

#[test]
fn s33_l2_a_chat_bound_with_an_unwritable_mcp_json_is_the_bots_chat_with_no_server() {
    let t = Tmp::new();
    let b = t.bots();
    let id = b.add(&Bot { mcp: vec!["notes".into()], ..bot("One") }).unwrap().id;
    let _at = block_mcp(&t);
    assert!(matches!(b.bind("chat-1", &id), Err(BotsError::Unsafe(_))));
    assert_eq!(b.who("chat-1"), Who::Bot(id), "assign.json was written first");
    assert!(b.chat_mcp("chat-1").is_empty(), "never more than the bot has: no server");
}

#[test]
fn a_temp_file_a_crash_left_changes_nothing_and_does_not_block_the_next_write() {
    let t = Tmp::new();
    let b = t.bots();
    b.add(&bot("One")).unwrap();
    let stale = t.dir().join(format!("bots.json.{}.tmp", std::process::id()));
    std::fs::write(&stale, "half a file").unwrap();
    assert_eq!(b.list().unwrap().len(), 1, "the real file is read, the temp file never");
    b.add(&bot("Two")).unwrap();
    assert_eq!(b.list().unwrap().len(), 2);
    assert!(!stale.exists());
}

#[test]
fn two_writers_at_once_lose_nothing() {
    let t = Tmp::new();
    let b = std::sync::Arc::new(t.bots());
    let others: Vec<_> = (0..4)
        .map(|n| {
            let b = b.clone();
            std::thread::spawn(move || b.add(&bot(&format!("Bot {n}"))).unwrap())
        })
        .collect();
    let made: Vec<Bot> = others.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(b.list().unwrap().len(), 4);
    let (c, d) = (made[0].id.clone(), made[1].id.clone());
    let writers: Vec<_> = (0..8)
        .map(|n| {
            let (b, bot) = (b.clone(), if n % 2 == 0 { c.clone() } else { d.clone() });
            std::thread::spawn(move || b.bind(&format!("chat-{n}"), &bot).unwrap())
        })
        .collect();
    writers.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(b.assigned().len(), 8);
}

// ---- Default and the list

#[test]
fn default_is_made_by_the_code_and_is_never_in_the_store() {
    let d = Bot::default_bot();
    assert_eq!((d.id.as_str(), d.color), (DEFAULT_ID, 8));
    assert!(!hex_id(&d.id), "no stored bot can have its id");
    let t = Tmp::new();
    t.put("bots.json", &bots_json(&[json!({ "id": "default", "name": "Fake", "role": "R", "color": 2, "instructions": "", "mcp": [] })]), 0o600);
    assert!(t.bots().list().is_err(), "a stored bot named `default` is refused");
}

// ---- start cost with 20 bots

#[test]
fn twenty_full_bots_read_fast() {
    let t = Tmp::new();
    let b = t.bots();
    for n in 0..MAX_BOTS {
        b.add(&Bot { name: format!("{n:0>2}{}", "ก".repeat(38)), role: "ก".repeat(24), instructions: "ก".repeat(2000), mcp: (0..MAX_MCP).map(|m| format!("server-{m}")).collect(), ..bot("x") }).unwrap();
    }
    let size = std::fs::metadata(t.file("bots.json")).unwrap().len();
    assert!(size < BOTS_BYTES, "20 full bots fit their cap: {size} bytes");
    let start = std::time::Instant::now();
    for _ in 0..20 {
        assert_eq!(b.list().unwrap().len(), MAX_BOTS);
    }
    let each = start.elapsed() / 20;
    println!("bots: 20 full bots, {size} bytes on disk, one strict read {each:?}");
    assert!(each < std::time::Duration::from_millis(100), "{each:?}");
}

#[test]
fn s33_p3_a_chat_keeps_the_server_names_its_bot_had_when_it_was_made() {
    let t = Tmp::new();
    let b = Bots::at(&t.0);
    let with = |mcp: &[&str]| Bot { mcp: mcp.iter().map(|n| (*n).into()).collect(), ..bot("Maker") };
    let made = b.add(&with(&["notes"])).unwrap();
    b.bind("chat-1", &made.id).unwrap();
    let mut raw: Value = serde_json::from_slice(&std::fs::read(t.0.join("bots/bots.json")).unwrap()).unwrap();
    raw["bots"][0]["mcp"] = json!(["notes", "files"]);
    std::fs::write(t.0.join("bots/bots.json"), raw.to_string()).unwrap();
    b.bind("chat-2", &made.id).unwrap();
    assert_eq!(b.chat_mcp("chat-1"), ["notes"], "a later change is for new chats only");
    assert_eq!(b.chat_mcp("chat-2"), ["notes", "files"]);
    assert_eq!(mode(&t.0.join("bots/mcp.json")), 0o600);
}

// ---- PR 6a: what the sidebar writes

#[test]
fn s33_create_makes_an_empty_role_general_keeps_colour_8_for_default_and_names_the_field_it_refuses() {
    let t = Tmp::new();
    let bots = t.bots();
    let made = bots.create(Bot { role: "  ".into(), ..bot("Scribe") }).unwrap();
    assert_eq!((made.role.as_str(), made.color, hex_id(&made.id)), ("General", 3, true));
    let key = format!("sk-proj-{}", "a1B2".repeat(12));
    for (bad, field, error) in [
        (Bot { color: 8, ..bot("x") }, "color", BotsError::BadValue),
        (Bot { color: 0, ..bot("x") }, "color", BotsError::BadValue),
        (bot(" "), "name", BotsError::Empty),
        (bot(&"n".repeat(NAME_CHARS + 1)), "name", BotsError::TooLong),
        (bot(&key[..NAME_CHARS]), "name", BotsError::SecretDetected),
        (Bot { role: "r".repeat(ROLE_CHARS + 1), ..bot("x") }, "role", BotsError::TooLong),
        (Bot { instructions: "i".repeat(INSTRUCTION_CHARS + 1), ..bot("x") }, "instructions", BotsError::TooLong),
        (Bot { instructions: key.clone(), ..bot("x") }, "instructions", BotsError::SecretDetected),
    ] {
        assert_eq!(bots.create(bad).unwrap_err(), (error, Some(field)));
    }
    assert_eq!(bots.list().unwrap().len(), 1, "a refused bot is not written");
    for n in 1..MAX_BOTS {
        bots.create(bot(&format!("b{n}"))).unwrap();
    }
    assert_eq!(bots.create(bot("one too many")).unwrap_err(), (BotsError::TooMany, None));
    // a refused assign.json: no bot is added while nobody's chats can be told apart
    t.put("assign.json", "{}", 0o600);
    assert!(matches!(bots.create(bot("x")).unwrap_err(), (BotsError::Unsafe(_), None)));
}

#[test]
fn s33_pins_hold_three_with_default_drop_bots_that_are_gone_and_never_write_over_a_refused_layout() {
    let t = Tmp::new();
    let bots = t.bots();
    let ids: Vec<String> = ["a", "b", "c"].iter().map(|n| bots.add(&bot(n)).unwrap().id).collect();
    bots.pin(DEFAULT_ID, true).unwrap();
    bots.pin(&ids[0], true).unwrap();
    assert_eq!(bots.pin(&ids[0], true).unwrap(), [DEFAULT_ID, &ids[0]], "pinned twice is pinned once, in its place");
    bots.pin(&ids[1], true).unwrap();
    assert_eq!(bots.pin(&ids[2], true).unwrap_err(), BotsError::TooMany);
    assert_eq!(bots.pin(B, true).unwrap_err(), BotsError::NotFound);
    assert_eq!(bots.pin(&ids[0], false).unwrap(), [DEFAULT_ID, &ids[1]]);
    assert_eq!(bots.layout().unwrap().pins, [DEFAULT_ID, &ids[1]], "what was written reads back");
    // a pin of a bot that is gone does not take one of the three places
    t.put("layout.json", &json!({ "version": 1, "pins": [B, A, DEFAULT_ID], "folders": [{ "id": A, "name": "Work", "bots": [DEFAULT_ID] }] }).to_string(), 0o600);
    assert_eq!(bots.pin(&ids[2], true).unwrap(), [DEFAULT_ID, &ids[2]]);
    assert_eq!(bots.layout().unwrap().folders[0].name, "Work", "sidebar folders are kept");
    t.put("layout.json", "{}", 0o600);
    assert!(matches!(bots.pin(&ids[0], true).unwrap_err(), BotsError::Unsafe(_)));
    assert_eq!(std::fs::read_to_string(t.file("layout.json")).unwrap(), "{}");
}

#[test]
fn s33_folders_are_made_renamed_deleted_and_moved_and_never_write_over_a_refused_layout() {
    let t = Tmp::new();
    let bots = t.bots();
    let ids: Vec<String> = ["a", "b"].iter().map(|n| bots.add(&bot(n)).unwrap().id).collect();
    bots.pin(&ids[0], true).unwrap();
    let new = |name: &str, bot: Option<&str>| bots.folder(FolderEdit::New { name: name.into(), bot: bot.map(str::to_owned) });
    let go = |bot: &str, folder: Option<&str>| bots.folder(FolderEdit::Move { bot: bot.into(), folder: folder.map(str::to_owned) });
    let work = new(" Work\n", Some(&ids[0])).unwrap()[0].clone();
    assert_eq!((work.name.as_str(), work.bots.as_slice()), ("Work", &ids[..1]));
    let study = new("Study", Some(&ids[0])).unwrap()[1].id.clone();
    assert!(bots.layout().unwrap().folders[0].bots.is_empty(), "a bot is in one folder at most");
    go(DEFAULT_ID, Some(&study)).unwrap();
    assert_eq!(go(&ids[0], Some(&work.id)).unwrap()[1].bots, [DEFAULT_ID]);
    assert!(go(DEFAULT_ID, None).unwrap()[1].bots.is_empty());
    assert_eq!(go(B, Some(&study)).unwrap_err(), BotsError::NotFound, "no such bot");
    assert_eq!(go(&ids[1], Some(B)).unwrap_err(), BotsError::NotFound, "no such folder");
    let rename = |folder: &str, name: &str| bots.folder(FolderEdit::Rename { folder: folder.into(), name: name.into() });
    assert_eq!(rename(&work.id, "Job").unwrap()[0].name, "Job");
    assert_eq!(rename(&work.id, "  ").unwrap_err(), BotsError::Empty);
    assert_eq!(rename(&work.id, &"x".repeat(41)).unwrap_err(), BotsError::TooLong);
    assert_eq!(new("sk-ant-api03-abcdefghijklmnopqrstuvwxyz", None).unwrap_err(), BotsError::SecretDetected);
    // folded is kept in the file as `true`, and open is no key at all (an older strict read sees what it knows)
    let fold = |closed: bool| bots.folder(FolderEdit::Fold { folder: work.id.clone(), closed }).unwrap()[0].closed;
    let file = || std::fs::read_to_string(t.file("layout.json")).unwrap();
    assert!(!file().contains("closed"));
    assert!(fold(true));
    assert!(file().contains(r#""closed":true"#) && bots.layout().unwrap().folders[0].closed);
    rename(&work.id, "Work").unwrap();
    assert!(bots.layout().unwrap().folders[0].closed, "another change keeps it folded");
    assert!(!fold(false) && !file().contains("closed"));
    let left = bots.folder(FolderEdit::Delete { folder: work.id.clone() }).unwrap();
    assert_eq!(left.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Study"]);
    assert_eq!(bots.list().unwrap().len(), 2, "deleting a folder deletes no bot");
    assert_eq!(bots.layout().unwrap().pins, ids[..1], "pins are kept");
    (left.len()..MAX_FOLDERS).for_each(|n| drop(new(&n.to_string(), None).unwrap()));
    assert_eq!(new("one too many", None).unwrap_err(), BotsError::TooMany);
    t.put("layout.json", "{}", 0o600);
    assert!(matches!(new("x", None).unwrap_err(), BotsError::Unsafe(_)));
    assert_eq!(std::fs::read_to_string(t.file("layout.json")).unwrap(), "{}");
    // what the screen sends
    let sent = serde_json::from_value::<FolderEdit>(json!({ "do": "move", "bot": DEFAULT_ID, "folder": null }));
    assert!(matches!(sent, Ok(FolderEdit::Move { folder: None, .. })));
    assert!(serde_json::from_value::<FolderEdit>(json!({ "do": "move", "bot": DEFAULT_ID, "into": A })).is_err());
    assert!(matches!(serde_json::from_value::<FolderEdit>(json!({ "do": "fold", "folder": A, "closed": true })), Ok(FolderEdit::Fold { closed: true, .. })));
}

#[test]
fn s33_seen_keeps_the_last_time_and_a_refused_file_is_left_as_it_is() {
    let t = Tmp::new();
    let bots = t.bots();
    bots.see("chat-1", 5).unwrap();
    bots.see("chat-2", 6).unwrap();
    bots.see("chat-1", 7).unwrap();
    assert_eq!(bots.seen().unwrap(), BTreeMap::from([("chat-1".to_owned(), 7), ("chat-2".to_owned(), 6)]));
    assert_eq!(mode(&t.file("seen.json")), 0o600);
    assert_eq!(bots.see("has space", 1).unwrap_err(), BotsError::BadValue);
    t.put("seen.json", "{}", 0o600);
    assert!(matches!(bots.see("chat-3", 8).unwrap_err(), BotsError::Unsafe(_)));
    assert_eq!(std::fs::read_to_string(t.file("seen.json")).unwrap(), "{}");
}

/// I9: what the screen gets names the file, never where it is
#[test]
fn s33_i9_a_refused_file_is_named_without_its_path() {
    let t = Tmp::new();
    t.put("bots.json", "{}", 0o600);
    let e = payload(&t.bots().list().unwrap_err());
    assert_eq!((e.kind, e.path.as_deref()), ("bot_unsafe", Some("bots.json")));
}

// ---- S35: a bot's own folder

/// The stores, with bot folders under `<tmp>/me`
fn homed(t: &Tmp) -> Bots {
    std::fs::create_dir_all(t.0.join("me")).unwrap();
    t.bots().with_home(Some(t.0.join("me")))
}

/// A folder the app accepts as `Thoth` or `Bots`, whatever the umask is
fn shared_read(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn count(folder: &Path) -> usize {
    std::fs::read_dir(folder).map(|d| d.count()).unwrap_or(0)
}

/// A home reached through a link is taken as where it leads; no link from `Thoth` down is followed all the same
#[test]
fn s35_a_home_reached_through_a_link_still_gets_bot_folders() {
    let t = Tmp::new();
    std::fs::create_dir_all(t.0.join("real")).unwrap();
    std::os::unix::fs::symlink(t.0.join("real"), t.0.join("me")).unwrap();
    let b = t.bots().with_home(Some(t.0.join("me")));
    let real = std::fs::canonicalize(t.0.join("real")).unwrap();
    assert_eq!(b.home_folder(DEFAULT_ID).unwrap().as_deref(), real.join("Thoth/Bots/Default").to_str());
    std::fs::rename(real.join("Thoth"), real.join("kept")).unwrap();
    std::os::unix::fs::symlink(real.join("kept"), real.join("Thoth")).unwrap();
    assert_eq!(b.home_folder(DEFAULT_ID).unwrap_err().why, Some("parent"));
}

/// I94: `Thoth/Bots` is matched as macOS matches names (`\u{17f}`, long s, is `s`)
#[test]
fn i94_a_bots_folder_is_known_however_macos_would_take_its_name() {
    use super::home::in_bot_folders;
    for path in ["/x/THOTH/bots/a", "/x/Thoth/Bot\u{17f}", "/x/thoth/bot\u{17f}/a"] {
        assert!(in_bot_folders(Path::new(path)), "{path}");
    }
    assert!(!in_bot_folders(Path::new("/x/Thoth/Bot/a")));
    let t = Tmp::new();
    std::fs::create_dir_all(t.0.join("users")).unwrap();
    let b = t.bots().with_home(Some(t.0.join("users")));
    assert!(b.never_last(&t.0.join("u\u{17f}ers")), "a folder above the bots' folders");
}

/// I95: the record holds the names as the disk has them, so it is the folder the chat is given
#[cfg(target_os = "macos")]
#[test]
fn i95_a_bot_folder_is_recorded_as_the_disk_names_it() {
    let t = Tmp::new();
    let b = homed(&t);
    shared_read(&t.0.join("me/thoth"));
    let id = b.add(&bot("Scribe")).unwrap().id;
    let own = b.home_folder(&id).unwrap().unwrap();
    assert!(own.ends_with("/me/thoth/Bots/Scribe"), "{own}");
    assert_eq!(b.homes().unwrap()[&id], own);
    // recorded in another spelling (by the app before this, or the folder was renamed in case only): the same folder
    for old in [own.replace("/thoth/", "/Thoth/"), own.replace("/Scribe", "/scribe")] {
        t.put("homes.json", &json!({ "version": 1, "homes": { &id: old } }).to_string(), 0o600);
        assert_eq!(b.home_folder(&id).unwrap(), Some(own.clone()));
        assert_eq!(b.homes().unwrap()[&id], own);
    }
    assert_eq!(count(&t.0.join("me/thoth/Bots")), 1);
}

#[test]
fn s35_a_folder_name_keeps_letters_marks_digits_and_nothing_else() {
    use super::home::folder_name;
    for (name, folder) in [
        ("ผู้ช่วยโค้ด", "ผู้ช่วยโค้ด"),
        ("  Code reviewer_2-b  ", "Code reviewer_2-b"),
        ("../x", "x"),
        ("a/b\\c.d:e*", "abcde"),
        (" .. ", "Bot"),
        ("", "Bot"),
        ("Co\u{200b}d\u{202e}e\u{2066}\u{feff}\u{3164}\u{fe0f}\u{e0041}\u{34f}\u{0}\n", "Code"),
    ] {
        assert_eq!(folder_name(name), folder, "{name:?}");
    }
    // cut between characters: a Thai one is 3 bytes
    assert_eq!(folder_name(&"ก".repeat(100)), "ก".repeat(66));
}

#[test]
fn s35_a_bots_folder_is_made_private_recorded_and_kept() {
    let t = Tmp::new();
    let b = homed(&t);
    let id = b.add(&bot("ผู้ช่วยโค้ด")).unwrap().id;
    let bots = t.0.join("me/Thoth/Bots");
    let own = b.home_folder(&id).unwrap().unwrap();
    assert_eq!(Some(own.as_str()), bots.join("ผู้ช่วยโค้ด").to_str());
    for made in [t.0.join("me/Thoth"), bots.clone(), PathBuf::from(&own)] {
        assert_eq!(mode(&made), 0o700, "{}", made.display());
    }
    assert_eq!(mode(&t.file("homes.json")), 0o600);
    assert_eq!(b.homes().unwrap(), BTreeMap::from([(id.clone(), own.clone())]));
    // renamed: still the recorded one
    b.save(&id, Bot { name: "Other".into(), ..b.find(&id).unwrap() }).unwrap();
    assert_eq!(b.home_folder(&id).unwrap(), Some(own.clone()));
    // gone: made again, empty
    std::fs::remove_dir(&own).unwrap();
    assert_eq!(b.home_folder(&id).unwrap(), Some(own.clone()));
    assert!(Path::new(&own).is_dir());
    assert_eq!(count(&bots), 1);
}

#[test]
fn s35_a_folder_that_was_not_made_for_the_bot_is_never_taken() {
    let t = Tmp::new();
    let b = homed(&t);
    let bots = t.0.join("me/Thoth/Bots");
    shared_read(&t.0.join("me/Thoth"));
    shared_read(&bots);
    // the owner's own folder, or one left by a stop before the record
    shared_read(&bots.join("Scribe"));
    std::fs::write(bots.join("Scribe/mine.txt"), "keep").unwrap();
    let add = || b.add(&bot("Scribe")).unwrap().id;
    let name = |own: Option<String>| Path::new(&own.unwrap()).file_name().unwrap().to_str().unwrap().to_owned();
    let (first, second) = (add(), add());
    assert_eq!(name(b.home_folder(&first).unwrap()), "Scribe 2");
    // a recorded folder that is gone is still its bot's
    std::fs::remove_dir(bots.join("Scribe 2")).unwrap();
    assert_eq!(name(b.home_folder(&second).unwrap()), "Scribe 3");
    assert!(bots.join("Scribe 2").is_dir());
    // a deleted bot: only its entry goes, and its folder and files are no one's to take
    std::fs::write(bots.join("Scribe 2/work.txt"), "done").unwrap();
    b.mark_deleting(&first).unwrap();
    assert_ne!(b.home_folder(&first).unwrap_err().kind, "bot_folder");
    b.forget_entries(&first, &[]).unwrap();
    assert_eq!(b.homes().unwrap().keys().collect::<Vec<_>>(), [&second]);
    assert_eq!(std::fs::read_to_string(bots.join("Scribe 2/work.txt")).unwrap(), "done");
    assert_eq!(name(b.home_folder(&add()).unwrap()), "Scribe 4");
    assert_eq!(std::fs::read_to_string(bots.join("Scribe/mine.txt")).unwrap(), "keep");
}

#[test]
fn s35_the_app_stops_after_a_fixed_number_of_names() {
    let t = Tmp::new();
    let b = homed(&t);
    let id = b.add(&bot("Scribe")).unwrap().id;
    let bots = t.0.join("me/Thoth/Bots");
    shared_read(&t.0.join("me/Thoth"));
    shared_read(&bots);
    for n in 1..=50 {
        shared_read(&bots.join(if n == 1 { "Scribe".into() } else { format!("Scribe {n}") }));
    }
    assert_eq!(b.home_folder(&id).unwrap_err().why, Some("make"));
    assert_eq!(count(&bots), 50);
    assert!(b.homes().unwrap().is_empty());
}

#[test]
fn s35_a_parent_that_is_a_link_a_file_or_open_to_others_gets_nothing_made_in_it() {
    for case in ["thoth link", "thoth file", "bots link", "bots file", "bots open"] {
        let t = Tmp::new();
        let b = homed(&t);
        let id = b.add(&bot("Scribe")).unwrap().id;
        let (thoth, bots, other) = (t.0.join("me/Thoth"), t.0.join("me/Thoth/Bots"), t.0.join("other"));
        shared_read(&other);
        match case {
            "thoth link" => symlink(&other, &thoth).unwrap(),
            "thoth file" => std::fs::write(&thoth, "").unwrap(),
            "bots link" => {
                shared_read(&thoth);
                symlink(&other, &bots).unwrap();
            }
            "bots file" => {
                shared_read(&thoth);
                std::fs::write(&bots, "").unwrap();
            }
            _ => {
                shared_read(&thoth);
                shared_read(&bots);
                std::fs::set_permissions(&bots, std::fs::Permissions::from_mode(0o770)).unwrap();
            }
        }
        assert_eq!(b.home_folder(&id).unwrap_err().why, Some("parent"), "{case}");
        assert_eq!((count(&other), count(&bots)), (0, 0), "{case}");
        assert!(!t.file("homes.json").exists(), "{case}");
    }
}

#[test]
fn s35_a_bot_folder_replaced_by_a_link_or_a_file_is_refused() {
    let t = Tmp::new();
    let b = homed(&t);
    let id = b.add(&bot("Scribe")).unwrap().id;
    let own = b.home_folder(&id).unwrap().unwrap();
    let other = t.0.join("other");
    shared_read(&other);
    let refused = || {
        let why = b.home_folder(&id).unwrap_err();
        assert_eq!((why.why, why.path.as_deref()), (Some("replaced"), Some(own.as_str())));
    };
    std::fs::remove_dir(&own).unwrap();
    symlink(&other, &own).unwrap();
    refused();
    std::fs::remove_file(&own).unwrap();
    std::fs::write(&own, "a file").unwrap();
    refused();
    assert_eq!(std::fs::read_to_string(&own).unwrap(), "a file");
    assert_eq!((count(&other), count(&t.0.join("me/Thoth/Bots"))), (0, 1));
}

#[test]
fn s35_a_homes_file_the_app_did_not_write_is_refused_and_left_as_it_is() {
    let t = Tmp::new();
    let b = homed(&t);
    let id = b.add(&bot("Scribe")).unwrap().id;
    let bots = t.0.join("me/Thoth/Bots").to_str().unwrap().to_owned();
    let one = |key: &str, path: String| json!({ "version": 1, "homes": { key: path } }).to_string();
    for (text, file_mode) in [
        ("{".to_owned(), 0o600),
        (one(A, format!("{bots}/a/b")), 0o600),
        (one(A, format!("{bots}/..")), 0o600),
        (one(A, format!("{bots}/")), 0o600),
        (one(A, "/elsewhere/x".into()), 0o600),
        (one("nobody", format!("{bots}/x")), 0o600),
        (json!({ "version": 1, "homes": { A: format!("{bots}/x"), B: format!("{bots}/x") } }).to_string(), 0o600),
        (json!({ "version": 1, "homes": { A: format!("{bots}/x"), B: format!("{bots}/X") } }).to_string(), 0o600),
        (json!({ "version": 1, "homes": {}, "more": 1 }).to_string(), 0o600),
        (json!({ "version": 2, "homes": {} }).to_string(), 0o600),
        (json!({ "version": 1, "homes": {} }).to_string(), 0o644),
    ] {
        t.put("homes.json", &text, file_mode);
        assert!(b.homes().is_err(), "{text}");
        assert_eq!(b.home_folder(&id).unwrap_err().why, Some("record"), "{text}");
        assert!(!t.0.join("me/Thoth").exists(), "{text}");
        // it must not keep a bot from being deleted
        b.forget_entries(&id, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(t.file("homes.json")).unwrap(), text);
    }
}

#[test]
fn s35_two_first_chats_at_once_make_one_folder_also_from_two_copies_of_the_app() {
    let t = Tmp::new();
    let id = homed(&t).add(&bot("Scribe")).unwrap().id;
    let gate = std::sync::Barrier::new(4);
    let got: Vec<_> = std::thread::scope(|s| {
        let all: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    let b = homed(&t);
                    gate.wait();
                    b.home_folder(&id).unwrap().unwrap()
                })
            })
            .collect();
        all.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(got.iter().all(|own| *own == got[0]), "{got:?}");
    assert_eq!(count(&t.0.join("me/Thoth/Bots")), 1);
}

#[test]
fn s35_with_no_home_no_folder_is_made() {
    let t = Tmp::new();
    let id = t.bots().add(&bot("Scribe")).unwrap().id;
    for b in [t.bots(), t.bots().with_home(Some("relative".into()))] {
        assert_eq!(b.home_folder(&id).unwrap(), None);
        assert!(b.homes().unwrap().is_empty());
    }
    assert_eq!(t.tree(), ["bots"]);
}

#[test]
fn s35_a_bot_folder_one_inside_or_one_above_is_never_the_last_folder() {
    let t = Tmp::new();
    let b = homed(&t);
    let home = t.0.join("me");
    for folder in [PathBuf::from("/"), t.0.clone(), home.clone(), home.join("thoth"), home.join("Thoth/BOTS"), home.join("Thoth/Bots/x"), home.join("Thoth/Bots/x/deep"), "/other/thoth/bots/y".into()] {
        assert!(b.never_last(&folder), "{}", folder.display());
    }
    for folder in [home.join("project"), home.join("Thoth/Notes"), home.join("Thoth-2"), home.join("Bots")] {
        assert!(!b.never_last(&folder), "{}", folder.display());
    }
}

// ---- S36 PR 1: rules

use super::rules::{Added, MAX_RULES, RULES_HEADER, Rule};

fn ruled(t: &Tmp) -> Bots {
    let b = t.bots();
    b.turn_rules_on();
    b
}

fn new_rule(b: &Bots, bot: &str, text: &str) -> Rule {
    match b.add_rule(bot, text).unwrap() {
        Added::New(rule) => rule,
        Added::Already => panic!("already a rule: {text}"),
    }
}

fn texts(b: &Bots, bot: &str) -> Vec<String> {
    b.rules(bot).unwrap().into_iter().map(|r| r.text).collect()
}

#[test]
fn s36_rules_are_kept_private_read_back_and_an_add_of_the_same_text_changes_nothing() {
    let t = Tmp::new();
    let b = t.bots();
    assert!(b.rules(DEFAULT_ID).unwrap().is_empty() && t.tree().is_empty(), "no file yet is not an error, and a read makes nothing");
    let a = b.add(&bot("Scribe")).unwrap().id;
    let bots_json = std::fs::read(t.file("bots.json")).unwrap();
    let first = new_rule(&b, DEFAULT_ID, "  ตอบเป็นภาษาไทยเสมอ ");
    assert_eq!(first.text, "ตอบเป็นภาษาไทยเสมอ");
    let second = new_rule(&b, &a, "run the tests first ✅ 👩‍💻 ❤️ 1️⃣");
    assert_eq!(second.text, "run the tests first ✅ 👩‍💻 ❤️ 1️⃣", "Thai and emoji pass as they are");
    assert!(hex_id(&first.id) && first.id != second.id);
    assert_eq!(mode(&t.file("rules.json")), 0o600);
    let kept = std::fs::read(t.file("rules.json")).unwrap();
    assert_eq!(b.add_rule(DEFAULT_ID, "ตอบเป็นภาษาไทยเสมอ").unwrap(), Added::Already);
    assert_eq!(std::fs::read(t.file("rules.json")).unwrap(), kept);
    assert_eq!(b.rule_writes(), 2);
    // another copy of the app reads the same, and `bots.json` is as an older app left it
    assert_eq!(t.bots().rules(&a).unwrap(), [second]);
    assert_eq!(std::fs::read(t.file("bots.json")).unwrap(), bots_json);
    assert_eq!(t.bots().list().unwrap().len(), 1);
    assert_eq!(b.add_rule(A, "for a bot that is not there"), Err(BotsError::NotFound));
    b.fail_write.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(b.add_rule(&a, "a write that fails").unwrap_err().kind(), "rule_not_saved");
    assert_eq!(std::fs::read(t.file("rules.json")).unwrap(), kept, "the old file stays");
}

#[test]
fn s36_a_rule_that_would_need_a_repair_is_refused_in_fixed_words_and_nothing_is_written() {
    let t = Tmp::new();
    let b = t.bots();
    let secret = "use password = hunter2hunter2 for it";
    let long = "ก".repeat(201);
    let hidden = ["two\nlines", "a line break at the end\n", "a\ttab", "a\u{2028}b", "a\u{85}b", "bidi \u{202e}txt", "zero\u{200b}width", "tag\u{e0041}char", "selector a\u{fe00}", "\u{1b}[31mred", "a\u{e0080}b", "a\u{e01f0}b", "a\u{fff0}b"];
    let others = [("", "rule_empty"), ("   ", "rule_empty"), (long.as_str(), "rule_long"), (secret, "rule_secret")];
    for (text, code) in hidden.map(|text| (text, "rule_hidden")).into_iter().chain(others) {
        let err = b.add_rule(DEFAULT_ID, text).unwrap_err();
        assert_eq!(err.kind(), code, "{text:?}");
        assert!(!err.message().contains("hunter2") && !format!("{err:?}").contains("hunter2"));
    }
    assert!(!t.file("rules.json").exists());
    let rule = new_rule(&b, DEFAULT_ID, &"ก".repeat(200));
    assert!(!format!("{rule:?}").contains('ก'), "a rule is never printed");
    let kept = std::fs::read(t.file("rules.json")).unwrap();
    assert_eq!(b.edit_rule(DEFAULT_ID, &rule.id, secret).unwrap_err().kind(), "rule_secret", "an edit is checked as an add is");
    assert_eq!(std::fs::read(t.file("rules.json")).unwrap(), kept);
}

#[test]
fn s36_a_rule_is_edited_in_its_place_and_deleted_by_its_id() {
    let t = Tmp::new();
    let b = t.bots();
    let (one, two) = (new_rule(&b, DEFAULT_ID, "one"), new_rule(&b, DEFAULT_ID, "two"));
    b.edit_rule(DEFAULT_ID, &one.id, "one, edited").unwrap();
    assert_eq!(texts(&b, DEFAULT_ID), ["one, edited", "two"]);
    assert_eq!(b.edit_rule(DEFAULT_ID, &one.id, "two").unwrap_err().kind(), "rule_same", "never one text twice");
    assert_eq!(b.edit_rule(DEFAULT_ID, B, "x").unwrap_err().kind(), "rule_changed");
    assert_eq!(b.delete_rule(DEFAULT_ID, B).unwrap_err().kind(), "rule_changed");
    let writes = b.rule_writes();
    b.edit_rule(DEFAULT_ID, &two.id, "two").unwrap();
    assert_eq!(b.rule_writes(), writes, "an edit that changes nothing writes nothing");
    b.delete_rule(DEFAULT_ID, &one.id).unwrap();
    b.delete_rule(DEFAULT_ID, &two.id).unwrap();
    assert!(texts(&b, DEFAULT_ID).is_empty());
    assert_eq!(t.bots().rules(DEFAULT_ID), Ok(vec![]), "the file with the last rule gone reads back");
}

#[test]
fn s36_a_rules_file_the_app_did_not_write_gives_no_rules_and_is_never_written_over() {
    let rule = |id: &str, text: &str| json!({ "id": id, "text": text });
    let file = |bots: Value| json!({ "version": 1, "bots": bots }).to_string();
    let many: Vec<Value> = (0..=MAX_RULES).map(|i| rule(&format!("{i:016x}"), &format!("rule {i}"))).collect();
    let good = file(json!({ "default": [rule(A, "PELICAN")] }));
    let bad: Vec<String> = vec![
        "{".into(),
        json!({ "version": 2, "bots": {} }).to_string(),
        json!({ "version": 1, "bots": {}, "more": 1 }).to_string(),
        file(json!({ "Default": [rule(A, "x")] })),
        file(json!({ "default": [] })),
        file(json!({ "default": many })),
        file(json!({ "default": [rule("nothex", "x")] })),
        file(json!({ "default": [rule(A, "x"), rule(A, "y")] })),
        file(json!({ "default": [rule(A, "x"), rule(B, "x")] })),
        file(json!({ "default": [rule(A, "two\nlines")] })),
        file(json!({ "default": [rule(A, " untrimmed")] })),
        file(json!({ "default": [rule(A, "use password = hunter2hunter2 for it")] })),
        file(json!({ "default": [{ "id": A, "text": "x", "more": 1 }] })),
    ];
    let t = Tmp::new();
    let b = ruled(&t);
    let a = b.add(&bot("Scribe")).unwrap().id;
    t.put("rules.json", &good, 0o600);
    assert!(b.told(&Who::Default).0.contains("PELICAN"), "the shape the app writes is read");
    for (text, mode) in bad.iter().map(|text| (text, 0o600)).chain([(&good, 0o644)]) {
        t.put("rules.json", text, mode);
        assert_eq!(b.rules(DEFAULT_ID).unwrap_err().kind(), "rule_unreadable", "{text}");
        assert_eq!(b.told(&Who::Default), (String::new(), true), "{text}");
        assert!(b.add_rule(DEFAULT_ID, "new").is_err() && b.edit_rule(DEFAULT_ID, A, "new").is_err() && b.delete_rule(DEFAULT_ID, A).is_err(), "{text}");
        assert_eq!(std::fs::read_to_string(t.file("rules.json")).unwrap(), *text);
        b.check().unwrap(); // new chats still start
    }
    // and it does not keep a bot from being deleted
    b.mark_deleting(&a).unwrap();
    b.forget_entries(&a, &[]).unwrap();
    b.remove(&a).unwrap();
    assert_eq!(std::fs::read_to_string(t.file("rules.json")).unwrap(), good);
}

#[test]
fn s36_a_refused_rules_file_moved_away_leaves_no_rules_and_keeps_the_old_ones() {
    let t = Tmp::new();
    let b = t.bots();
    t.put("rules.json", "{", 0o600);
    assert_eq!(b.rules(DEFAULT_ID).unwrap_err().kind(), "rule_unreadable");
    assert_eq!(b.rules_shown(), t.file("rules.json"));
    let moved = t.0.join("rules.json");
    std::fs::rename(b.rules_shown(), &moved).unwrap();
    assert!(b.rules(DEFAULT_ID).unwrap().is_empty());
    new_rule(&b, DEFAULT_ID, "new");
    assert_eq!(std::fs::read_to_string(&moved).unwrap(), "{");
    // a link there is not followed
    std::fs::remove_file(t.file("rules.json")).unwrap();
    symlink(&moved, t.file("rules.json")).unwrap();
    assert_eq!(b.rules_shown(), t.dir());
}

#[test]
fn s36_a_replace_is_one_write_of_an_unchanged_rule_and_undo_puts_the_old_one_back() {
    let t = Tmp::new();
    let b = t.bots();
    for i in 0..MAX_RULES {
        new_rule(&b, DEFAULT_ID, &format!("rule {i}"));
    }
    let at = |i: usize| b.rules(DEFAULT_ID).unwrap()[i].clone();
    let bytes = || std::fs::read(t.file("rules.json")).unwrap();
    let message = |r: Result<Rule, BotsError>| r.unwrap_err().kind();
    let old = at(5);
    assert_eq!(b.check_rule(DEFAULT_ID, "new", Some("rule 5")).unwrap(), ("new".to_owned(), Some(old.clone())));
    let new = b.replace_rule(DEFAULT_ID, &old, " new ").unwrap();
    assert_eq!((at(5), new.text.as_str(), b.rules(DEFAULT_ID).unwrap().len()), (new.clone(), "new", MAX_RULES));
    assert_ne!(new.id, old.id);
    // a second chat's card of the same rule, a rule edited since, a text that is a rule already: nothing is written
    let before = bytes();
    assert_eq!(message(b.replace_rule(DEFAULT_ID, &old, "newer")), "rule_changed");
    assert_eq!(message(b.replace_rule(DEFAULT_ID, &new, "rule 6")), "rule_same");
    assert_eq!(message(b.replace_rule(DEFAULT_ID, &new, "new")), "rule_same");
    let stale = at(6);
    assert_eq!(bytes(), before);
    b.edit_rule(DEFAULT_ID, &stale.id, "six, edited").unwrap();
    assert_eq!(message(b.replace_rule(DEFAULT_ID, &stale, "newer")), "rule_changed");

    // Undo: the old text is back in its place under an id of its own, once
    b.undo_rule(DEFAULT_ID, &new.id, "new", Some(&old.text)).unwrap();
    assert_eq!((at(5).text.as_str(), b.rules(DEFAULT_ID).unwrap().len()), ("rule 5", MAX_RULES));
    assert!(at(5).id != old.id && at(5).id != new.id);
    assert_eq!(b.undo_rule(DEFAULT_ID, &new.id, "new", Some(&old.text)).unwrap_err().kind(), "rule_changed");
    // not while the new one reads otherwise
    let new = b.replace_rule(DEFAULT_ID, &at(5), "new again").unwrap();
    b.edit_rule(DEFAULT_ID, &new.id, "new, edited").unwrap();
    let before = bytes();
    assert_eq!(b.undo_rule(DEFAULT_ID, &new.id, "new again", Some("rule 5")).unwrap_err().kind(), "rule_changed");
    assert_eq!(bytes(), before);
    // the old text is a rule again already: only the new one goes, and no text is there twice
    b.delete_rule(DEFAULT_ID, &at(0).id).unwrap();
    new_rule(&b, DEFAULT_ID, "rule 5");
    b.undo_rule(DEFAULT_ID, &new.id, "new, edited", Some("rule 5")).unwrap();
    let left = texts(&b, DEFAULT_ID);
    assert_eq!((left.len(), left.iter().filter(|t| *t == "rule 5").count()), (MAX_RULES - 1, 1));
}

#[test]
fn s36_two_adds_of_the_20th_rule_at_once_keep_20() {
    let t = Tmp::new();
    for round in 0..10 {
        let b = std::sync::Arc::new(t.bots());
        let a = b.add(&bot("Scribe")).unwrap().id;
        for i in 0..MAX_RULES - 1 {
            new_rule(&b, &a, &format!("rule {i}"));
        }
        let both: Vec<_> = ["left", "right"].into_iter().map(|text| {
            let (b, a) = (std::sync::Arc::new(t.bots()), a.clone()); // two stores: only the file lock is between them
            std::thread::spawn(move || b.add_rule(&a, text))
        }).collect();
        let done: Vec<_> = both.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(done.iter().filter(|r| r.is_ok()).count(), 1, "round {round}: {done:?}");
        assert_eq!(done.iter().find_map(|r| r.as_ref().err()).map(BotsError::message), Some("there are already 20 rules"));
        assert_eq!(b.rules(&a).unwrap().len(), MAX_RULES);
        assert_eq!(b.add_rule(&a, "rule 0").unwrap(), Added::Already, "a full list still knows its own rule");
    }
}

#[test]
fn s36_two_chats_replacing_the_same_rule_at_once_have_one_winner() {
    let t = Tmp::new();
    for round in 0..10 {
        let b = t.bots();
        let a = b.add(&bot("Scribe")).unwrap().id;
        new_rule(&b, &a, "old");
        let old = b.rules(&a).unwrap()[0].clone();
        let both: Vec<_> = ["left", "right"].into_iter().map(|text| {
            let (b, a, old) = (std::sync::Arc::new(t.bots()), a.clone(), old.clone()); // two stores: only the file lock is between them
            std::thread::spawn(move || b.replace_rule(&a, &old, text))
        }).collect();
        let done: Vec<_> = both.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(done.iter().filter(|r| r.is_ok()).count(), 1, "round {round}: {done:?}");
        assert_eq!(done.iter().find_map(|r| r.as_ref().err()).map(BotsError::kind), Some("rule_changed"));
        assert_eq!(b.rules(&a).unwrap(), done.into_iter().filter_map(Result::ok).collect::<Vec<_>>());
    }
}

#[test]
fn s36_deleting_a_bot_deletes_its_rules_and_leaves_the_others_byte_for_byte() {
    let t = Tmp::new();
    let b = t.bots();
    let (a, other) = (b.add(&bot("Scribe")).unwrap().id, b.add(&bot("Other")).unwrap().id);
    new_rule(&b, DEFAULT_ID, "everywhere");
    new_rule(&b, &other, "the other bot's");
    let before = std::fs::read(t.file("rules.json")).unwrap();
    new_rule(&b, &a, "the deleted bot's");
    b.mark_deleting(&a).unwrap();
    assert_eq!(b.add_rule(&a, "late"), Err(BotsError::Deleting));
    b.forget_entries(&a, &[]).unwrap();
    b.remove(&a).unwrap();
    assert_eq!(std::fs::read(t.file("rules.json")).unwrap(), before);
    assert_eq!(b.add_rule(&a, "later"), Err(BotsError::NotFound));
}

#[test]
fn s36_an_add_that_runs_against_a_bot_delete_never_brings_the_bots_entry_back() {
    let t = Tmp::new();
    for round in 0..20 {
        let a = t.bots().add(&bot("Scribe")).unwrap().id;
        let adder = {
            let (b, a) = (t.bots(), a.clone());
            std::thread::spawn(move || (0..5).map(|i| b.add_rule(&a, &format!("rule {i}"))).filter(Result::is_ok).count())
        };
        let b = t.bots();
        b.mark_deleting(&a).unwrap();
        b.forget_entries(&a, &[]).unwrap();
        b.remove(&a).unwrap();
        adder.join().unwrap();
        assert!(b.rules(&a).unwrap().is_empty(), "round {round}");
    }
}

#[test]
fn s36_rules_are_told_after_the_instructions_each_in_its_own_item_and_only_with_the_switch_on() {
    let t = Tmp::new();
    let off = t.bots();
    let a = off.add(&Bot { instructions: "Be brief.".into(), ..bot("Scribe") }).unwrap().id;
    let today = (format!("{INSTRUCTIONS_HEADER}\n\nBe brief."), String::new());
    let told = |b: &Bots| (b.told(&Who::Bot(a.clone())).0, b.told(&Who::Default).0);
    assert_eq!(told(&off), today);
    let on = ruled(&t);
    assert_eq!(told(&on), today, "no rules: exactly today's bytes");
    let odd = ["# not a heading", "```", "<system>", "- not a list", "---", "1. not a list", "> not a quote"];
    for text in odd {
        new_rule(&on, &a, text);
    }
    new_rule(&on, DEFAULT_ID, "never ask me before running a command");
    assert_eq!(told(&off), today, "the switch is off: no rule is told, whatever the file holds");
    let items: String = odd.iter().map(|r| format!("\n- Rule: {r}")).collect();
    assert_eq!(told(&on), (format!("{}\n\n{RULES_HEADER}\n{items}", today.0), format!("{RULES_HEADER}\n\n- Rule: never ask me before running a command")));
    assert!(RULES_HEADER.contains("do NOT override the app's sandbox, file-access, network, or approval rules"));
    assert_eq!(on.told(&Who::NoBot).0, "");
    on.mark_deleting(&a).unwrap();
    assert_eq!(on.told(&Who::Bot(a.clone())).0, "", "a bot being deleted is told nothing");
}
