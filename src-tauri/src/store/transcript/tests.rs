use super::*;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

/// A temp "app data" folder, removed on drop
struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("aw-transcript-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        Self(std::fs::canonicalize(p).unwrap())
    }
    fn store(&self) -> Transcripts {
        Transcripts::at(&self.0)
    }
    fn dir(&self) -> PathBuf {
        self.0.join("transcripts")
    }
    fn file(&self, chat: &str) -> PathBuf {
        self.dir().join(format!("{chat}.jsonl"))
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

fn user(text: &str) -> Record<'_> {
    Record { role: Role::User, text, engine: EngineId::Codex, model: Some("gpt-5") }
}

fn assistant(text: &str) -> Record<'_> {
    Record { role: Role::Assistant, text, engine: EngineId::Codex, model: Some("gpt-5") }
}

fn texts(t: &Transcripts, chat: &str) -> Vec<String> {
    t.read(chat).unwrap().into_iter().map(|m| m.text).collect()
}

fn unsafe_err(e: CodexError) -> bool {
    matches!(e, CodexError::UnsafeFolder(_))
}

#[test]
fn messages_are_kept_in_order_with_their_engine_model_and_a_time() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    assert_eq!(s.read(&chat).unwrap(), vec![], "a chat with no file has no messages, and nothing is made by asking");
    assert!(!t.dir().exists());
    s.append(&chat, &[user("hello"), Record { model: None, engine: EngineId::Claude, ..assistant("hi, สวัสดี 👋") }]).unwrap();
    s.append(&chat, &[user("again")]).unwrap();
    let all = s.read(&chat).unwrap();
    assert_eq!(all.iter().map(|m| (m.role, m.text.as_str())).collect::<Vec<_>>(), [(Role::User, "hello"), (Role::Assistant, "hi, สวัสดี 👋"), (Role::User, "again")]);
    assert_eq!((all[0].engine, all[0].model.as_deref()), (EngineId::Codex, Some("gpt-5")));
    assert_eq!((all[1].engine, all[1].model.as_deref()), (EngineId::Claude, None));
    assert!(all.iter().all(|m| m.segment == 0 && m.ts > 1_700_000_000_000));
    assert_eq!(all[0].message().text, "hello");
    // another chat is another file
    assert_eq!(s.read(&id(2)).unwrap(), vec![]);
}

#[test]
fn the_folder_and_files_are_private() {
    let t = Tmp::new();
    let s = t.store();
    s.append(&id(1), &[user("hello")]).unwrap();
    assert_eq!(mode(&t.dir()), 0o700);
    assert_eq!(mode(&t.file(&id(1))), 0o600);
    // a rewrite (the trim) keeps them private too
    let big = "a".repeat(MESSAGE_BYTES - 100);
    for _ in 0..140 {
        s.append(&id(1), &[user(&big)]).unwrap();
    }
    assert_eq!(mode(&t.file(&id(1))), 0o600);
    assert_eq!(std::fs::read_dir(t.dir()).unwrap().count(), 1, "no temp file is left");
}

#[test]
fn every_text_is_masked_and_cut_before_it_is_written_whatever_the_caller_hands_over() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    let key = concat!("sk-", "proj", "AbCdEfGhIjKlMnOpQrStUv12");
    let block = format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----", "MIIEvQIBADANBgkqhkiG9w0BAQEFAASC".repeat(8));
    let long = format!("HEAD {} TAIL", "x".repeat(3 * MESSAGE_BYTES));
    s.append(&chat, &[user(&format!("my key is {key} ok")), assistant(&format!("pwd=hunter2\nnext\n{block}")), user(&long)]).unwrap();
    let raw = std::fs::read_to_string(t.file(&chat)).unwrap();
    assert!(!raw.contains(key) && !raw.contains("hunter2") && !raw.contains("MIIEvQ") && !raw.contains("PRIVATE KEY"), "{raw:.300}");
    let all = s.read(&chat).unwrap();
    assert_eq!(all.len(), 3);
    assert!(all[0].text.contains("[redacted]") && all[0].text.contains("ok"));
    assert!(all.iter().all(|m| m.text.len() <= MESSAGE_BYTES && !crate::memory::looks_secret(&m.text)));
    assert!(all[2].text.starts_with("HEAD") && all[2].text.ends_with("TAIL") && all[2].text.contains("bytes cut]"));
}

#[test]
fn an_empty_text_is_not_a_message() {
    let t = Tmp::new();
    let s = t.store();
    s.append(&id(1), &[user("  \n"), assistant("")]).unwrap();
    assert!(!t.dir().exists(), "nothing to keep, nothing made");
    s.append(&id(1), &[user("one"), assistant("\t")]).unwrap();
    assert_eq!(texts(&s, &id(1)), ["one"]);
}

#[test]
fn a_chat_id_that_is_not_one_never_reaches_the_disk() {
    let t = Tmp::new();
    let s = t.store();
    for bad in ["../x", "a/b", "", "01a23c62-33c1-7d61-99f5-00000000000g", "01A23C62-33C1-7D61-99F5-000000000001", "x.jsonl"] {
        assert_eq!(s.append(bad, &[user("x")]).unwrap_err(), CodexError::BadId, "{bad}");
        assert_eq!(s.read(bad).unwrap_err(), CodexError::BadId, "{bad}");
        assert_eq!(s.remove(bad).unwrap_err(), CodexError::BadId, "{bad}");
    }
    assert!(!t.dir().exists());
}

/// 64 KiB messages: 140 of them pass the 8 MiB limit
fn fill(s: &Transcripts, chat: &str, count: usize) -> Vec<String> {
    let mut all = vec![];
    for n in 0..count {
        let text = format!("m{n:04} {}", "z".repeat(MESSAGE_BYTES - 200));
        s.append(chat, &[if n % 2 == 0 { user(&text) } else { assistant(&text) }]).unwrap();
        all.push(text);
    }
    all
}

#[test]
fn a_transcript_never_passes_8_mib_the_oldest_go_the_first_user_message_stays() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    let sent = fill(&s, &chat, 300);
    let size = std::fs::metadata(t.file(&chat)).unwrap().len() as usize;
    assert!(size <= TRANSCRIPT_BYTES, "{size}");
    let kept = texts(&s, &chat);
    assert!(kept.len() > 60 && kept.len() < 300, "{}", kept.len());
    assert_eq!(kept[0], sent[0], "the first user message stays");
    assert_eq!(kept.last(), sent.last(), "the newest stays");
    // what is kept is the first message, then the newest ones in order, with no gap after the first
    let tail = &kept[1..];
    assert_eq!(tail, &sent[sent.len() - tail.len()..]);
}

#[test]
fn a_full_file_is_trimmed_to_three_quarters_so_it_is_not_rewritten_on_every_message() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    // append until the file gets smaller: that write was the trim
    let mut last = 0;
    let mut trimmed = None;
    for n in 0..200 {
        s.append(&chat, &[user(&format!("m{n:04} {}", "z".repeat(MESSAGE_BYTES - 200)))]).unwrap();
        let len = std::fs::metadata(t.file(&chat)).unwrap().len() as usize;
        assert!(len <= TRANSCRIPT_BYTES, "{len}");
        if len < last {
            trimmed = Some(len);
            break;
        }
        last = len;
    }
    let after_len = trimmed.expect("a file of 64 KiB messages must have been trimmed by 200 of them");
    assert!(after_len <= TRIM_TO, "{after_len}");
    assert!(after_len > TRIM_TO - 2 * MESSAGE_BYTES, "not trimmed further than needed: {after_len}");
    // room again: more messages are appended to the same file (the same inode), not written anew
    let ino = std::fs::metadata(t.file(&chat)).unwrap().ino();
    for _ in 0..5 {
        s.append(&chat, &[user("small"), assistant("answer")]).unwrap();
        assert_eq!(std::fs::metadata(t.file(&chat)).unwrap().ino(), ino);
    }
    assert!(std::fs::metadata(t.file(&chat)).unwrap().len() as usize > after_len);
    assert_eq!(texts(&s, &chat).last().map(String::as_str), Some("answer"));
}

#[test]
fn a_message_that_alone_fills_the_room_still_fits_after_the_trim() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    fill(&s, &chat, 140);
    // worst case for the size: every byte of the text escapes to six
    let nasty = "\u{1}".repeat(MESSAGE_BYTES);
    s.append(&chat, &[user(&nasty), assistant(&nasty)]).unwrap();
    assert!(std::fs::metadata(t.file(&chat)).unwrap().len() as usize <= TRANSCRIPT_BYTES);
    assert_eq!(s.read(&chat).unwrap().len() >= 2, true);
}

#[test]
fn a_half_written_last_line_is_not_a_message_and_the_next_write_leaves_it_out() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    s.append(&chat, &[user("one"), assistant("two")]).unwrap();
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(t.file(&chat)).unwrap();
        f.write_all(br#"{"role":"user","text":"torn"#).unwrap();
    }
    assert_eq!(texts(&s, &chat), ["one", "two"]);
    s.append(&chat, &[user("three")]).unwrap();
    assert_eq!(texts(&s, &chat), ["one", "two", "three"]);
    let raw = std::fs::read_to_string(t.file(&chat)).unwrap();
    assert!(raw.ends_with('\n') && !raw.contains("torn"));
}

#[test]
fn a_file_that_is_not_what_the_app_writes_is_refused_and_never_overwritten() {
    let ok = r#"{"role":"user","text":"one","engine":"codex","ts":1,"segment":0}"#;
    let cases = [
        "not json".to_owned(),
        r#"{"role":"system","text":"x","engine":"codex","ts":1,"segment":0}"#.to_owned(),
        r#"{"role":"user","text":"x","engine":"gemini","ts":1,"segment":0}"#.to_owned(),
        r#"{"role":"user","text":"x","engine":"codex","ts":1,"segment":0,"extra":1}"#.to_owned(),
        r#"{"role":"user","text":"x","engine":"codex","ts":-1,"segment":0}"#.to_owned(),
        r#"{"role":"user","text":"x","engine":"codex","ts":1,"segment":4294967296}"#.to_owned(),
        r#"{"role":"user","text":"x","engine":"codex","ts":1}"#.to_owned(),
        r#"{"role":"user","text":"x","engine":"codex","ts":1,"segment":0,"model":""}"#.to_owned(),
        format!(r#"{{"role":"user","text":"{}","engine":"codex","ts":1,"segment":0}}"#, "x".repeat(MESSAGE_BYTES + 1)),
        "[]".to_owned(),
    ];
    for bad in cases {
        let t = Tmp::new();
        let s = t.store();
        let chat = id(1);
        s.append(&chat, &[user("seed")]).unwrap();
        let content = format!("{ok}\n{bad}\n{ok}\n");
        std::fs::write(t.file(&chat), &content).unwrap();
        std::fs::set_permissions(t.file(&chat), std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(unsafe_err(s.read(&chat).unwrap_err()), "{bad:.80}");
        assert!(unsafe_err(s.append(&chat, &[user("new")]).unwrap_err()), "{bad:.80}");
        assert_eq!(std::fs::read_to_string(t.file(&chat)).unwrap(), content, "left as it was: {bad:.80}");
    }
}

#[test]
fn a_file_or_folder_others_can_use_or_that_is_a_link_is_refused_and_left_alone() {
    let chat = id(1);
    // a file open to the group
    let t = Tmp::new();
    let s = t.store();
    s.append(&chat, &[user("one")]).unwrap();
    std::fs::set_permissions(t.file(&chat), std::fs::Permissions::from_mode(0o640)).unwrap();
    assert!(unsafe_err(s.read(&chat).unwrap_err()) && unsafe_err(s.append(&chat, &[user("x")]).unwrap_err()));
    // a second hard link
    let t = Tmp::new();
    let s = t.store();
    s.append(&chat, &[user("one")]).unwrap();
    std::fs::hard_link(t.file(&chat), t.0.join("elsewhere")).unwrap();
    assert!(unsafe_err(s.read(&chat).unwrap_err()) && unsafe_err(s.append(&chat, &[user("x")]).unwrap_err()));
    // a link in place of the file: nothing is read, written or removed through it
    let t = Tmp::new();
    let s = t.store();
    s.append(&id(2), &[user("x")]).unwrap();
    let target = t.0.join("target.jsonl");
    std::fs::write(&target, "keep\n").unwrap();
    symlink(&target, t.file(&chat)).unwrap();
    assert!(unsafe_err(s.read(&chat).unwrap_err()) && unsafe_err(s.append(&chat, &[user("x")]).unwrap_err()));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep\n");
    s.remove(&chat).unwrap();
    assert!(target.exists() && std::fs::symlink_metadata(t.file(&chat)).is_err(), "the link goes, what it points to stays");
    // a folder open to the group
    let t = Tmp::new();
    let s = t.store();
    s.append(&chat, &[user("one")]).unwrap();
    std::fs::set_permissions(t.dir(), std::fs::Permissions::from_mode(0o750)).unwrap();
    assert!(unsafe_err(s.read(&chat).unwrap_err()) && unsafe_err(s.append(&chat, &[user("x")]).unwrap_err()) && unsafe_err(s.remove(&chat).unwrap_err()));
    assert_eq!(texts(&{ std::fs::set_permissions(t.dir(), std::fs::Permissions::from_mode(0o700)).unwrap(); t.store() }, &chat), ["one"]);
    // a link in place of the folder
    let t = Tmp::new();
    let real = t.0.join("real");
    std::fs::create_dir(&real).unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700)).unwrap();
    symlink(&real, t.dir()).unwrap();
    let s = t.store();
    assert!(unsafe_err(s.append(&chat, &[user("x")]).unwrap_err()) && unsafe_err(s.read(&chat).unwrap_err()));
    assert_eq!(std::fs::read_dir(&real).unwrap().count(), 0);
    // a file past the limit
    let t = Tmp::new();
    let s = t.store();
    s.append(&chat, &[user("one")]).unwrap();
    let f = std::fs::OpenOptions::new().write(true).open(t.file(&chat)).unwrap();
    f.set_len(TRANSCRIPT_BYTES as u64 + 1).unwrap();
    assert!(unsafe_err(s.read(&chat).unwrap_err()) && unsafe_err(s.append(&chat, &[user("x")]).unwrap_err()));
}

#[test]
fn remove_deletes_that_chats_file_only_and_a_chat_without_one_is_fine() {
    let t = Tmp::new();
    let s = t.store();
    s.remove(&id(1)).unwrap(); // no folder yet
    assert!(!t.dir().exists());
    s.append(&id(1), &[user("one")]).unwrap();
    s.append(&id(2), &[user("two")]).unwrap();
    s.remove(&id(3)).unwrap();
    s.remove(&id(1)).unwrap();
    assert!(!t.file(&id(1)).exists());
    assert_eq!(s.read(&id(1)).unwrap(), vec![]);
    assert_eq!(texts(&s, &id(2)), ["two"]);
    s.remove(&id(1)).unwrap(); // twice is fine
    // a chat that is deleted and then talked in again starts a new file
    s.append(&id(1), &[user("fresh")]).unwrap();
    assert_eq!(texts(&s, &id(1)), ["fresh"]);
}

#[test]
fn a_rewrite_removes_temp_files_an_app_left_when_it_stopped_half_way() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    fill(&s, &chat, 2);
    let stale = t.dir().join(format!("{chat}.jsonl.99999.tmp"));
    std::fs::write(&stale, "half").unwrap();
    fill(&s, &chat, 140); // goes past the limit: a rewrite
    assert!(!stale.exists());
}

#[test]
fn many_writers_over_one_folder_never_lose_a_message() {
    let t = Tmp::new();
    let chat = id(1);
    let threads: Vec<_> = (0..8)
        .map(|n| {
            let app = t.0.clone();
            let chat = chat.clone();
            std::thread::spawn(move || {
                let s = Transcripts::at(&app); // one store each: they share only the folder
                for k in 0..25 {
                    s.append(&chat, &[user(&format!("t{n}-{k}"))]).unwrap();
                }
            })
        })
        .collect();
    for th in threads {
        th.join().unwrap();
    }
    let kept = texts(&t.store(), &chat);
    assert_eq!(kept.len(), 200);
    for n in 0..8 {
        let mine: Vec<&String> = kept.iter().filter(|m| m.starts_with(&format!("t{n}-"))).collect();
        assert_eq!(mine.len(), 25);
        assert!(mine.windows(2).all(|w| w[0].split('-').nth(1).unwrap().parse::<u32>().unwrap() < w[1].split('-').nth(1).unwrap().parse::<u32>().unwrap()), "a writer's own messages stay in order");
    }
}

#[test]
fn context_can_be_built_from_what_was_read() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    s.append(&chat, &[user("question"), assistant("answer")]).unwrap();
    let messages: Vec<Message> = s.read(&chat).unwrap().iter().map(Stored::message).collect();
    assert_eq!(super::super::transcript_context::context(&messages, 1_000).unwrap(), "User: question\nAssistant: answer\n");
}

/// Security #167 L1: `pwd=abc token:` is one `[redacted]` once it is stored, so what the name is waiting for has to be
/// decided on the text as it came, and kept: the value in the next message must reach neither the file nor a context
#[test]
fn a_secret_name_left_open_masks_the_next_message_in_the_file_and_in_the_context() {
    for (open, value) in [("pwd=abc token:", "hunter2"), ("password: abc\nand the secret:", "4921"), ("my password:", "correct-horse"), ("{\"password\":", "swordfish"), ("export API_KEY=", "abcd1234")] {
        for restart in [false, true] {
            let t = Tmp::new();
            let chat = id(1);
            let s = t.store();
            // one turn ends open, the answer carries the value; a later turn follows
            s.append(&chat, &[user(open), assistant(&format!("{value}\nthen the rest"))]).unwrap();
            s.append(&chat, &[user("a plain question"), assistant("a plain answer")]).unwrap();
            let s = if restart { t.store() } else { s };
            s.append(&chat, &[user(open)]).unwrap();
            s.append(&chat, &[assistant("   "), user(&format!("{value}\nmore"))]).unwrap(); // an empty message in between is not a message
            let raw = std::fs::read_to_string(t.file(&chat)).unwrap();
            assert!(!raw.contains(value), "{open:?} {value:?} on disk: {raw}");
            let all = s.read(&chat).unwrap();
            let messages: Vec<Message> = all.iter().map(Stored::message).collect();
            let text = super::super::transcript_context::context(&messages, 10_000).unwrap();
            assert!(!text.contains(value), "{open:?} in the context: {text}");
            assert!(text.contains("then the rest") && text.contains("a plain answer") && text.contains("more"), "{text}");
            // only the first line of the one message after it is masked
            assert_eq!(all.iter().filter(|m| m.open).count(), 2, "{open:?}");
            assert!(all[0].open && !all[1].open && !all[2].open);
        }
    }
}

#[test]
fn a_message_that_does_not_end_open_leaves_the_next_one_alone() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    s.append(&chat, &[user("the token: is what we talked about, and the password manager"), assistant("hunter2 is a film")]).unwrap();
    s.append(&chat, &[user("password"), assistant("a word, no sign")]).unwrap();
    assert_eq!(texts(&s, &chat)[1], "hunter2 is a film");
    assert_eq!(texts(&s, &chat)[3], "a word, no sign");
    assert!(s.read(&chat).unwrap().iter().all(|m| !m.open));
}

#[test]
fn the_open_mark_is_only_written_when_true_and_only_true_is_accepted() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    s.append(&chat, &[user("token:"), assistant("x")]).unwrap();
    let raw = std::fs::read_to_string(t.file(&chat)).unwrap();
    let lines: Vec<&str> = raw.lines().collect();
    assert!(lines[0].contains(r#""open":true"#) && !lines[1].contains("open"));
    for bad in [r#","open":false"#, r#","open":1"#, r#","open":"yes""#] {
        let content = raw.replacen(r#""open":true"#, &bad[1..], 1);
        std::fs::write(t.file(&chat), &content).unwrap();
        assert!(unsafe_err(s.read(&chat).unwrap_err()), "{bad}");
    }
}

/// Tester #167: an app that stopped inside a Thai letter (3 bytes) left half of it as the last line; that line is not a
/// message, and the file is not refused for it
#[test]
fn a_last_line_cut_inside_a_thai_letter_is_left_out_and_the_chat_goes_on() {
    let t = Tmp::new();
    let s = t.store();
    let chat = id(1);
    s.append(&chat, &[user("สวัสดี"), assistant("ดีครับ")]).unwrap();
    let torn = r#"{"role":"user","text":"ก"#.as_bytes().to_vec();
    for cut in 1..=2 {
        let mut half = torn.clone();
        half.extend_from_slice(&"ก".as_bytes()[..cut]);
        let mut content = std::fs::read(t.file(&chat)).unwrap();
        let whole = content.iter().rposition(|&b| b == b'\n').unwrap() + 1;
        content.truncate(whole);
        content.extend_from_slice(&half);
        std::fs::write(t.file(&chat), &content).unwrap();
        assert!(std::str::from_utf8(&half).is_err());
        assert_eq!(texts(&s, &chat), ["สวัสดี", "ดีครับ"], "cut {cut}");
        s.append(&chat, &[user("ต่อ")]).unwrap();
        assert_eq!(texts(&s, &chat), ["สวัสดี", "ดีครับ", "ต่อ"], "cut {cut}");
        let again = std::fs::read(t.file(&chat)).unwrap();
        assert!(std::str::from_utf8(&again).is_ok() && again.ends_with(b"\n"));
        s.remove(&chat).unwrap();
        s.append(&chat, &[user("สวัสดี"), assistant("ดีครับ")]).unwrap();
    }
    // a complete line with a bad byte inside is still a refused file
    let mut content = std::fs::read(t.file(&chat)).unwrap();
    content.splice(0..0, b"\xff\n".iter().copied());
    std::fs::write(t.file(&chat), &content).unwrap();
    assert!(unsafe_err(s.read(&chat).unwrap_err()));
}
