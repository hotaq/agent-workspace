//! S15 PR 2: the app's own index of its chats, on disk (docs/stories/S15-providers.md).
//!
//! One file, `<app data>/chat-index/chats.json` (a private folder, 0700, and a private file, 0600), says for every chat
//! the app knows: the chat's id on the screen, its engine (`codex` or `claude`), the engine's own session id
//! ([`Entry::native`]), for a folder chat its folder, whether it is archived, and an optional user-set title for
//! engines without native rename (Claude), and the ids of notes reserved for delivery. It holds **no message text and no time**: those stay with the engine.
//!
//! - A Codex chat's id on the screen is its Codex thread id (`chat == native`), so nothing the screen knows changes.
//! - Who is the app's: a folder chat is the app's only if it is here (rule 2). A text chat is the app's if it is here, or
//!   else if Codex lists it in the app's chats folder; then it is added here ([`ChatIndex::observe`]), so the next
//!   question needs no walk through Codex's lists. A chat leaves the index when the engine deleted it. When the file is
//!   full, the oldest text chats a Codex list can bring back go first; a folder chat (the index is the only place that
//!   says it is the app's) or a chat of another engine is **never** dropped: if the file is still full, the new chat is
//!   refused ([`CodexError::IndexFull`]) and nothing that is kept changes.
//! - The index is a cache of who is the app's, not the truth about a chat's state: [`Hub::owns`](crate::codex::Hub)
//!   checks Codex's own `cwd` before it believes it, and an entry whose update failed is not believed at all
//!   ([`ChatIndex::distrust`]) until it was updated.
//! - Writes are atomic (a private temp file, `fsync`, rename) under an exclusive `flock` on the folder, so two app
//!   instances, or two parts of one, never lose each other's change. A file that is not exactly what the app writes is
//!   refused whole and never overwritten ([`CodexError::UnsafeFolder`]), as the folder record always was.
//! - Migration: the first time the index is read and does not exist, the S10 record of folder chats
//!   (`<app data>/folder-chats/record.json`) is read, checked as strictly as before, and written into the index in one
//!   atomic step. The record is never changed or deleted. Text chats move in as they are seen.

use crate::codex::{valid_id, CodexError};
use crate::engine::EngineId;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

pub(crate) mod transcript;
pub(crate) mod transcript_context;
pub(crate) mod transcript_recovery;

/// Most chats the index keeps
pub const MAX_ENTRIES: usize = 20_000;

/// Largest index file read or written (bytes). Twice the S10 record's largest (8 MiB), so every record the app could
/// write (at most 10,000 chats) moves in whole with the keys the index adds (about 64 bytes a chat).
pub const MAX_BYTES: usize = 16 << 20;

/// Most sessions one chat may have had (the first one, and the later ones after each change of engine; S18 L4)
pub const MAX_SEGMENTS: usize = 16;

/// A later session of a chat that changed engine: the engine, and its own session id
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub engine: EngineId,
    pub native: String,
}

/// One chat of the app
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The id the screen knows
    pub chat: String,
    pub engine: EngineId,
    /// The engine's own session id (for Codex, the thread id, the same as `chat`)
    pub native: String,
    /// A folder chat's folder (a real path); none for a text chat
    pub folder: Option<PathBuf>,
    pub archived: bool,
    /// User-assigned title for engines without native rename (Claude).
    pub title: Option<String>,
    /// S18 L4: the sessions after the first, oldest first (`engine` and `native` above are the first one). Empty for a
    /// chat that never changed engine, and for every row an older app wrote.
    pub later: Vec<Segment>,
    /// Absent on legacy and rediscovered chats. Preserve a malformed record verbatim,
    /// but never trust it. Verify only when adding notes or checking a handoff.
    pub(crate) sent_notes: Option<Value>,
    /// S28: the chat has held outside content (a file, a command's output, a page, a tagged memory): its model memories carry the tag.
    /// Only ever goes from false to true; a row without it (an older app's, or one an engine listed) is read as tainted (fail closed).
    pub(crate) tainted: Option<bool>,
    /// S37: the Claude model and Thinking level picked and not sent with yet. Written only while it waits.
    pub(crate) picked: Option<(String, String)>,
}

impl Entry {
    /// S28: whether the chat starts with the memory tools tainted: a row that does not say is tainted
    pub fn is_tainted(&self) -> bool {
        self.tainted_flag() != Some(false)
    }

    /// The flag as the record means it: a chat that was sent a note holds outside content, whatever an older row says
    pub(crate) fn tainted_flag(&self) -> Option<bool> {
        let noted = match self.note_ids() {
            Some(ids) => !ids.is_empty(),
            // what it was sent is not known: a record that does not add up, or a Codex folder chat with none
            None => self.sent_notes.is_some() || (self.engine == EngineId::Codex && self.folder.is_some()),
        };
        self.tainted.map(|t| t || noted)
    }

    /// S28: the chat's flag as it is when its row is first written
    pub fn with_tainted(mut self, tainted: bool) -> Self {
        self.tainted = Some(tainted);
        self
    }

    /// Only at creation, never when Codex lists or resumes an existing thread.
    pub(crate) fn tracked(mut self) -> Self {
        self.sent_notes = Some(self.note_record(&BTreeSet::new()));
        self
    }

    // Bind the checksum to this chat. A missing id or a record copied from another
    // row must not silently turn into permission to send the history. This detects
    // corruption, not forgery. IDs have fixed lengths; add separators if that changes.
    fn note_record(&self, ids: &BTreeSet<String>) -> Value {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(self.chat.as_bytes());
        for id in ids { hash.update(id.as_bytes()); }
        let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        json!({ "ids": ids, "sha256": digest })
    }

    pub(crate) fn note_ids(&self) -> Option<BTreeSet<String>> {
        let record = self.sent_notes.as_ref()?;
        let ids = record["ids"].as_array()?.iter()
            .map(|v| v.as_str().filter(|id| crate::vault::is_id(id)).map(str::to_owned))
            .collect::<Option<BTreeSet<_>>>()?;
        (self.note_record(&ids) == *record).then_some(ids)
    }

    /// Every session the chat has had, the first one first. A delete takes all of them.
    pub fn segments(&self) -> impl Iterator<Item = (EngineId, &str)> {
        std::iter::once((self.engine, self.native.as_str())).chain(self.later.iter().map(|s| (s.engine, s.native.as_str())))
    }

    /// The session the chat is in now: the last one (a chat that never changed engine is in its first)
    pub fn active(&self) -> (EngineId, &str) {
        self.segments().last().expect("a chat has its first session")
    }

    /// A Codex text chat
    pub fn codex_text(thread: &str) -> Self {
        Self { chat: thread.to_owned(), engine: EngineId::Codex, native: thread.to_owned(), folder: None, archived: false, title: None, later: vec![], sent_notes: None, tainted: None, picked: None }
    }

    /// A Codex folder chat
    pub fn codex_folder(thread: &str, folder: &Path) -> Self {
        Self { folder: Some(folder.to_owned()), ..Self::codex_text(thread) }
    }

    /// A Claude text chat
    pub fn claude_text(session: &str) -> Self {
        Self { chat: session.to_owned(), engine: EngineId::Claude, native: session.to_owned(), folder: None, archived: false, title: None, later: vec![], sent_notes: None, tainted: None, picked: None }
    }

    /// A Claude read-only folder chat (`folder` is a real path)
    pub fn claude_folder(session: &str, folder: &Path) -> Self {
        Self { folder: Some(folder.to_owned()), ..Self::claude_text(session) }
    }

    /// The invariants every entry in the file has (the same ones [`Entry::read`] checks), so one bad caller can never
    /// make the whole file unreadable
    pub fn valid(&self) -> bool {
        valid_id(&self.chat)
            && native_ok(&self.native)
            && (self.engine != EngineId::Codex || self.native == self.chat)
            && self.folder.as_ref().is_none_or(|f| f.to_str().is_some_and(|f| f.starts_with('/')))
            && self.title.as_deref().is_none_or(|t| self.engine != EngineId::Codex && valid_title(t))
            && self.later.len() < MAX_SEGMENTS
            && (self.later.is_empty() || self.folder.is_none()) // a folder chat keeps the one engine
            && self.later.iter().all(|s| valid_id(&s.native))
            && self.segments().map(|(e, n)| (e.as_str(), n)).collect::<HashSet<_>>().len() == 1 + self.later.len()
    }

    /// What a Codex list can bring back, so it is the first to go when the file is full
    fn restorable(&self) -> bool {
        self.engine == EngineId::Codex && self.folder.is_none()
    }

    fn json(&self) -> Value {
        let mut v = json!({ "chat": self.chat, "engine": self.engine.as_str(), "native": self.native });
        if let Some(folder) = &self.folder {
            v["folder"] = json!(folder);
        }
        if self.archived {
            v["archived"] = json!(true);
        }
        if let Some(title) = &self.title {
            v["title"] = json!(title);
        }
        if let Some(record) = &self.sent_notes {
            v["sentNotes"] = record.clone();
        }
        if let Some(tainted) = self.tainted {
            v["tainted"] = json!(tainted);
        }
        if let Some(picked) = &self.picked {
            v["picked"] = json!(picked);
        }
        if !self.later.is_empty() {
            v["later"] = json!(self.later.iter().map(|s| json!({ "engine": s.engine.as_str(), "native": s.native })).collect::<Vec<_>>());
        }
        v
    }

    /// An entry exactly as the app writes it, or `None`
    fn read(v: &Value) -> Option<Self> {
        let known = ["chat", "engine", "native", "folder", "archived", "title", "later", "sentNotes", "tainted", "picked"];
        if !v.as_object()?.keys().all(|k| known.contains(&k.as_str())) {
            return None; // a field this version does not know would be lost on the next write
        }
        let chat = v["chat"].as_str().filter(|c| valid_id(c))?.to_owned();
        let engine = EngineId::parse(v["engine"].as_str()?)?;
        let native = v["native"].as_str().filter(|n| native_ok(n))?.to_owned();
        if engine == EngineId::Codex && native != chat {
            return None; // a Codex chat is its thread
        }
        let folder = match v.get("folder") {
            None => None,
            Some(f) => Some(PathBuf::from(f.as_str().filter(|f| f.starts_with('/'))?)),
        };
        let archived = v.get("archived").map_or(Some(false), Value::as_bool)?;
        let title = match v.get("title") {
            None => None,
            Some(t) => Some(t.as_str().filter(|t| engine != EngineId::Codex && valid_title(t))?.to_owned()),
        };
        let later = match v.get("later") {
            None => vec![],
            Some(l) => l
                .as_array()?
                .iter()
                .map(|s| {
                    if !s.as_object()?.keys().all(|k| k == "engine" || k == "native") {
                        return None;
                    }
                    Some(Segment { engine: EngineId::parse(s["engine"].as_str()?)?, native: s["native"].as_str()?.to_owned() })
                })
                .collect::<Option<Vec<_>>>()?,
        };
        let tainted = match v.get("tainted") {
            None => None,
            Some(t) => Some(t.as_bool()?),
        };
        let picked = match v.get("picked") {
            None => None,
            Some(p) => match p.as_array()?.as_slice() {
                [model, effort] => Some((model.as_str()?.to_owned(), effort.as_str()?.to_owned())),
                _ => return None,
            },
        };
        let entry = Self { chat, engine, native, folder, archived, title, later, sent_notes: v.get("sentNotes").cloned(), tainted, picked };
        // the app writes `later` only when it has a session in it, and only ones that are valid
        if v.get("later").is_some() && (entry.later.is_empty() || !entry.valid()) {
            return None;
        }
        Some(entry)
    }
}

pub(crate) fn is_unsafe_title_char(c: char) -> bool {
    c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A user-visible chat title: trimmed, non-empty, <= 512 bytes, and free of control or bidi-override characters.
pub fn valid_title(title: &str) -> bool {
    !title.is_empty() && title.trim() == title && title.len() <= 512 && !title.chars().any(is_unsafe_title_char)
}

/// A native session id: short, and plain enough to be a file or JSON-RPC value
/// No session (an engine's id) belongs to two chats, or twice to one
fn sessions_apart(entries: &[Entry]) -> bool {
    let mut seen = HashSet::new();
    entries.iter().flat_map(Entry::segments).all(|(e, n)| seen.insert((e.as_str(), n)))
}

fn native_ok(n: &str) -> bool {
    !n.is_empty() && n.len() <= 128 && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

/// The index file's document
fn doc(entries: &[Entry]) -> String {
    json!({ "version": 1, "chats": entries.iter().map(Entry::json).collect::<Vec<_>>() }).to_string()
}

/// The app's chat index. Cheap to make: it only knows its paths, and reads the file under a lock each time, so any
/// number of these over one folder (and any number of app processes) agree.
pub struct ChatIndex {
    dir: PathBuf,
    file: PathBuf,
    /// The S10 record of folder chats, read once when there is no index yet
    legacy: PathBuf,
    /// Chats whose entry may not be what Codex says (a change was made in Codex, and the index could not be updated):
    /// they are never answered from the index until the index was updated for them. In memory only.
    distrusted: std::sync::Mutex<HashSet<String>>,
}

impl ChatIndex {
    pub fn at(app_data: &Path) -> Self {
        let dir = app_data.join("chat-index");
        Self { file: dir.join("chats.json"), dir, legacy: app_data.join("folder-chats").join("record.json"), distrusted: Default::default() }
    }

    /// `chat`'s entry may be stale: the index is not asked about it until an update of it succeeds
    pub fn distrust(&self, chat: &str) {
        self.distrusted.lock().unwrap().insert(chat.to_owned());
    }

    /// False for a chat whose entry may be stale ([`ChatIndex::distrust`])
    pub fn trusts(&self, chat: &str) -> bool {
        !self.distrusted.lock().unwrap().contains(chat)
    }

    /// `chat` is not an active text chat of the app any more (the engine says so): its entry goes, if it is a text chat's.
    /// If it cannot be removed, it is not believed again until an update of it works.
    /// A chat with later sessions stays: its row is the only way left to delete them.
    pub fn drop_stale(&self, chat: &str) {
        if self.get(chat).ok().flatten().is_some_and(|e| e.folder.is_none() && e.later.is_empty()) && self.remove(chat).is_err() {
            self.distrust(chat);
        }
    }

    fn trust_again(&self, chats: impl IntoIterator<Item = String>) {
        let mut set = self.distrusted.lock().unwrap();
        for c in chats {
            set.remove(&c);
        }
    }

    fn unsafe_at(path: &Path) -> CodexError {
        CodexError::UnsafeFolder(path.to_string_lossy().into_owned())
    }

    fn unsafe_file(&self) -> CodexError {
        Self::unsafe_at(&self.file)
    }

    /// The index's folder: made (0700) if missing; it must be a real folder of this user's that no one else can use,
    /// in a folder no one else can write to
    fn private_dir(&self) -> Result<(), CodexError> {
        use std::os::unix::fs::DirBuilderExt;
        let bad = || Self::unsafe_at(&self.dir);
        if let Some(parent) = self.dir.parent() {
            std::fs::create_dir_all(parent).map_err(|_| bad())?;
            if !std::fs::metadata(parent).is_ok_and(|m| m.is_dir() && std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o022 == 0) {
                return Err(bad()); // anyone who can write there could swap the index's folder
            }
        }
        match std::fs::DirBuilder::new().mode(0o700).create(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(bad()),
            _ => {}
        }
        private_dir_ok(&self.dir).then_some(()).ok_or_else(bad)
    }

    /// The exclusive lock of the index, held until it is dropped: `flock` on the private folder itself, opened without
    /// following a link and checked on the descriptor it locks
    fn lock(&self) -> Result<Lock, CodexError> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;
        self.private_dir()?;
        let bad = || Self::unsafe_at(&self.dir);
        let dir = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY).open(&self.dir).map_err(|_| bad())?;
        let meta = dir.metadata().map_err(|_| bad())?;
        if !dir_meta_ok(&meta) {
            return Err(bad());
        }
        // SAFETY: a valid open descriptor and a constant operation
        if unsafe { libc::flock(dir.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(bad());
        }
        Ok(Lock { _dir: dir, id: (std::os::unix::fs::MetadataExt::dev(&meta), std::os::unix::fs::MetadataExt::ino(&meta)) })
    }

    /// The folder this lock holds is still the one at the index's path (nothing swapped it for another folder or a link
    /// since the lock was taken): a file is written there only if so
    fn held(&self, lock: &Lock) -> Result<(), CodexError> {
        use std::os::unix::fs::MetadataExt;
        match std::fs::symlink_metadata(&self.dir) {
            Ok(m) if m.file_type().is_dir() && (m.dev(), m.ino()) == lock.id && dir_meta_ok(&m) => Ok(()),
            _ => Err(Self::unsafe_at(&self.dir)),
        }
    }

    /// Every chat, oldest first. The caller holds the lock.
    fn read(&self, lock: &Lock) -> Result<Vec<Entry>, CodexError> {
        let Some(text) = read_private(&self.file, MAX_BYTES).map_err(|_| self.unsafe_file())? else {
            return self.import(lock);
        };
        let doc: Value = serde_json::from_str(&text).map_err(|_| self.unsafe_file())?;
        if doc["version"] != 1 || doc.as_object().is_none_or(|o| o.len() != 2) {
            return Err(self.unsafe_file());
        }
        let chats = doc["chats"].as_array().ok_or_else(|| self.unsafe_file())?;
        // every entry as the app writes it, or the whole file is refused (an entry dropped here would be lost when the
        // file is written next); one chat once
        let entries = chats.iter().map(Entry::read).collect::<Option<Vec<_>>>().ok_or_else(|| self.unsafe_file())?;
        let mut seen = HashSet::new();
        if entries.len() > MAX_ENTRIES || !entries.iter().all(|e| seen.insert(e.chat.clone())) || !sessions_apart(&entries) {
            return Err(self.unsafe_file());
        }
        Ok(entries)
    }

    /// No index yet: the S10 record's folder chats (as strictly read as it always was), written as the first index.
    /// No record: empty, and nothing is written until the first change.
    fn import(&self, lock: &Lock) -> Result<Vec<Entry>, CodexError> {
        let bad = || Self::unsafe_at(&self.legacy);
        let Some(parent) = self.legacy.parent() else { return Ok(vec![]) };
        match std::fs::symlink_metadata(parent) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(_) => return Err(bad()),
            Ok(_) if !private_dir_ok(parent) => return Err(bad()),
            Ok(_) => {}
        }
        let Some(text) = read_private(&self.legacy, 8 << 20).map_err(|_| bad())? else { return Ok(vec![]) };
        let record: Value = serde_json::from_str(&text).map_err(|_| bad())?;
        if record["version"] != 1 {
            return Err(bad());
        }
        let chats = record["chats"].as_array().ok_or_else(bad)?;
        let entry = |c: &Value| {
            let thread = c["thread"].as_str().filter(|t| valid_id(t))?;
            let folder = c["folder"].as_str().filter(|f| f.starts_with('/'))?;
            let archived = c.get("archived").map_or(Some(false), Value::as_bool)?;
            Some(Entry { archived, ..Entry::codex_folder(thread, Path::new(folder)) })
        };
        let mut entries = chats.iter().map(entry).collect::<Option<Vec<_>>>().ok_or_else(bad)?;
        // a chat twice in the record counts once, at its last place
        let mut seen = HashSet::new();
        entries.reverse();
        entries.retain(|e| seen.insert(e.chat.clone()));
        entries.reverse();
        // every chat of the record moves in, or none does: a folder chat is never dropped to make it fit. A record the app
        // wrote always fits (see [`MAX_BYTES`]); one that does not (written by hand) is refused, as one that is not as the
        // app writes it, and the old file stays as it is.
        if entries.len() > MAX_ENTRIES || doc(&entries).len() > MAX_BYTES {
            return Err(bad());
        }
        self.commit(lock, &self.stage(lock, &entries)?)?;
        Ok(entries)
    }

    /// Makes `entries` fit in the file: the oldest text chats a Codex list brings back go first, a tenth of the chats at a
    /// time. A folder chat or a chat of another engine is never dropped: with none left to drop,
    /// [`CodexError::IndexFull`] and `entries` is left as it was.
    fn fit(entries: &mut Vec<Entry>) -> Result<(), CodexError> {
        let full = |e: &[Entry]| e.len() > MAX_ENTRIES || doc(e).len() > MAX_BYTES;
        if !full(entries) {
            return Ok(());
        }
        let mut kept = entries.clone();
        while full(&kept) {
            let restorable: Vec<usize> = kept.iter().enumerate().filter(|(_, e)| e.restorable()).map(|(i, _)| i).collect();
            if restorable.is_empty() {
                return Err(CodexError::IndexFull);
            }
            let n = (kept.len() / 10).max(kept.len().saturating_sub(MAX_ENTRIES)).max(1).min(restorable.len());
            let gone: HashSet<usize> = restorable.into_iter().take(n).collect();
            let mut at = 0;
            kept.retain(|_| {
                at += 1;
                !gone.contains(&(at - 1))
            });
        }
        *entries = kept;
        Ok(())
    }

    /// Whether one more folder chat in `folder` fits now (checked before a folder process is started for it)
    pub fn check_room(&self, folder: &Path) -> Result<(), CodexError> {
        let lock = self.lock()?;
        let mut entries = self.read(&lock)?;
        entries.push(Entry::codex_folder("01a23c62-33c1-7d61-99f5-000000000000", folder));
        Self::fit(&mut entries)
    }

    /// Whether one more Claude chat fits now (checked before a new Claude chat starts)
    pub fn check_room_claude(&self) -> Result<(), CodexError> {
        let lock = self.lock()?;
        let mut entries = self.read(&lock)?;
        entries.push(Entry::claude_text("01a23c62-33c1-7d61-99f5-000000000000"));
        Self::fit(&mut entries)
    }

    /// Writes `entries` to a private temp file, ready for [`ChatIndex::commit`]. Left-over temp files of an app that
    /// stopped half way are removed first (the lock is ours, so none is in use).
    fn stage(&self, lock: &Lock, entries: &[Entry]) -> Result<PathBuf, CodexError> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let text = doc(entries);
        if text.len() > MAX_BYTES {
            return Err(self.unsafe_file()); // never written: it could not be read back
        }
        self.held(lock)?;
        self.sweep();
        let tmp = self.file.with_extension(format!("json.{}.tmp", std::process::id()));
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&tmp).map_err(|_| self.unsafe_file())?;
        if out.write_all(text.as_bytes()).and_then(|_| out.sync_all()).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(self.unsafe_file());
        }
        Ok(tmp)
    }

    fn sweep(&self) {
        let Ok(dir) = std::fs::read_dir(&self.dir) else { return };
        for f in dir.flatten() {
            let name = f.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("chats.json.") && name.ends_with(".tmp") {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }

    /// The atomic step: the staged file replaces the index
    fn commit(&self, lock: &Lock, tmp: &Path) -> Result<(), CodexError> {
        if self.held(lock).is_err() || std::fs::rename(tmp, &self.file).is_err() {
            let _ = std::fs::remove_file(tmp);
            return Err(self.unsafe_file());
        }
        if let Ok(dir) = std::fs::File::open(&self.dir) {
            let _ = dir.sync_all(); // the rename itself reaches the disk
        }
        Ok(())
    }

    /// Changes the chats under the lock: `change` edits the list (oldest first) and says whether it did
    fn edit(&self, change: impl FnOnce(&mut Vec<Entry>) -> bool) -> Result<(), CodexError> {
        let lock = self.lock()?;
        let mut entries = self.read(&lock)?;
        if change(&mut entries) {
            Self::fit(&mut entries)?;
            self.commit(&lock, &self.stage(&lock, &entries)?)?;
        }
        Ok(())
    }

    /// Adds short folder chats to `entries` until not one more fits in the file, worked out (the file is 16 MiB: writing
    /// it a chat at a time would take a minute)
    #[cfg(test)]
    pub(crate) fn fill_to_the_brim(entries: &mut Vec<Entry>) {
        let short = |n: usize| Entry::codex_folder(&format!("01a23c62-33c1-7d61-99f5-{n:012x}"), Path::new("/w"));
        let per = doc(&[short(0), short(1)]).len() - doc(&[short(0)]).len();
        let room = MAX_BYTES - doc(entries).len();
        let count = (room / per).min(MAX_ENTRIES - entries.len());
        entries.extend((0..count).map(|n| short(7_000_000 + n)));
        assert!(doc(entries).len() <= MAX_BYTES && (doc(entries).len() + per > MAX_BYTES || entries.len() == MAX_ENTRIES));
    }

    /// The chats become exactly `entries` (tests: a file that is nearly full)
    #[cfg(test)]
    pub(crate) fn replace_all(&self, entries: Vec<Entry>) -> Result<(), CodexError> {
        self.edit(|all| {
            *all = entries;
            true
        })
    }

    /// Every chat, oldest first
    pub fn all(&self) -> Result<Vec<Entry>, CodexError> {
        let lock = self.lock()?;
        self.read(&lock)
    }

    pub fn get(&self, chat: &str) -> Result<Option<Entry>, CodexError> {
        Ok(self.all()?.into_iter().find(|e| e.chat == chat))
    }

    /// S28: whether a chat opens with the memory tools tainted: no row at all, an unreadable index, or a row that says nothing means tainted
    pub fn starts_tainted(&self, chat: &str) -> bool {
        self.get(chat).ok().flatten().is_none_or(|row| row.is_tainted())
    }

    /// The chat as the newest (an existing one moves to the end)
    pub fn put(&self, entry: Entry) -> Result<(), CodexError> {
        if !entry.valid() {
            return Err(CodexError::Protocol("a chat that cannot be kept in the index"));
        }
        let chat = entry.chat.clone();
        let mut clash = false;
        self.edit(|all| {
            all.retain(|e| e.chat != entry.chat);
            all.push(entry);
            clash = !sessions_apart(all);
            !clash
        })?;
        if clash {
            return Err(CodexError::Protocol("a session that another chat has")); // nothing was written
        }
        self.trust_again([chat]);
        Ok(())
    }

    /// S36: may the chat with this session have been told text its owner did not type? Yes with a sent note or a move
    /// between engines, and yes when the record does not say (no row, unreadable, or from before it was kept).
    pub(crate) fn other_text(&self, engine: EngineId, native: &str) -> bool {
        let typed_only = |e: &Entry| e.later.is_empty() && e.note_ids().is_some_and(|ids| ids.is_empty());
        !self.all().is_ok_and(|all| all.iter().any(|e| e.segments().any(|s| s == (engine, native)) && typed_only(e)))
    }

    /// Reserve ids before handing notes to a process. A crash or ambiguous transport
    /// failure can overcount, never undercount. Unknown histories must stay unknown.
    pub(crate) fn remember_notes(&self, chat: &str, ids: &[String]) -> Result<(), CodexError> {
        if ids.is_empty() { return Ok(()); }
        if !ids.iter().all(|id| crate::vault::is_id(id)) {
            return Err(CodexError::Protocol("invalid note id"));
        }
        // Never evict a chat to make room for note ids. A failed write prevents delivery.
        let lock = self.lock()?;
        let mut all = self.read(&lock)?;
        // No row means unknown history, not an empty history. Never create one here.
        let Some(row) = all.iter_mut().find(|e| e.chat == chat) else { return Ok(()) };
        let Some(mut sent) = row.note_ids() else { return Ok(()) };
        let count = sent.len();
        sent.extend(ids.iter().cloned());
        if sent.len() == count { return Ok(()); }
        row.sent_notes = Some(row.note_record(&sent));
        self.commit(&lock, &self.stage(&lock, &all)?)
    }

    /// S18 L4: the chat changed engine. Adds `seg` as its newest session if `from` is still the one it is in (so two
    /// changes cannot both win), and drops a row of its own that an engine listed for the same session. One edit: the
    /// session is never a chat and a session of the chat at the same time. `NotOurs` if the chat is not a text chat that
    /// is in `from`.
    pub fn add_segment(&self, chat: &str, from: (EngineId, &str), seg: Segment) -> Result<(), CodexError> {
        let mut found = false;
        let mut clash = false;
        self.edit(|all| {
            let ours = |e: &Entry| e.chat == chat && e.folder.is_none() && !e.archived && e.active() == from;
            if !all.iter().any(ours) {
                return false;
            }
            found = true;
            all.retain(|e| !(e.chat == seg.native && e.chat != chat && e.engine == seg.engine && e.later.is_empty()));
            let row = all.iter_mut().find(|e| ours(e)).expect("checked above");
            row.later.push(seg);
            clash = !row.valid() || !sessions_apart(all);
            !clash
        })?;
        if clash {
            return Err(CodexError::Protocol("a session that cannot be added to the chat")); // nothing was written
        }
        if !found {
            return Err(CodexError::NotOurs);
        }
        self.trust_again([chat.to_owned()]);
        Ok(())
    }

    /// Chats an engine says it has: each one not here is added (newest last), and a text chat's archived flag follows the
    /// engine. Nothing else changes, nothing is reordered, and nothing is written when nothing changed.
    pub fn observe(&self, seen: &[Entry]) -> Result<(), CodexError> {
        if !seen.iter().all(Entry::valid) {
            return Err(CodexError::Protocol("a chat that cannot be kept in the index")); // none of them is kept
        }
        self.edit(|all| {
            let mut changed = false;
            for s in seen {
                // a session a chat that changed engine has is not a chat of its own
                let owned = all.iter().any(|e| e.segments().any(|(en, n)| en == s.engine && n == s.native));
                match all.iter_mut().find(|e| e.chat == s.chat) {
                    None if owned => {}
                    None => {
                        all.push(s.clone());
                        changed = true;
                    }
                    Some(e) if e.folder.is_none() && s.folder.is_none() && e.archived != s.archived => {
                        e.archived = s.archived;
                        changed = true;
                    }
                    Some(_) => {}
                }
            }
            changed
        })?;
        self.trust_again(seen.iter().map(|e| e.chat.clone()));
        Ok(())
    }

    pub fn set_archived(&self, chat: &str, archived: bool) -> Result<(), CodexError> {
        self.edit(|all| all.iter_mut().find(|e| e.chat == chat && e.archived != archived).map(|e| e.archived = archived).is_some())?;
        self.trust_again([chat.to_owned()]);
        Ok(())
    }

    fn edit_claude(&self, chat: &str, expect_archived: bool, f: impl FnOnce(&mut Entry) -> bool) -> Result<(), CodexError> {
        let mut found = false;
        self.edit(|all| {
            let Some(e) = all.iter_mut().find(|e| e.chat == chat && e.engine == EngineId::Claude && e.archived == expect_archived) else {
                return false;
            };
            found = true;
            f(e)
        })?;
        if !found {
            return Err(CodexError::NotOurs);
        }
        self.trust_again([chat.to_owned()]);
        Ok(())
    }

    /// Sets the custom title of an active saved Claude chat in the index.
    pub fn set_title(&self, chat: &str, title: &str) -> Result<(), CodexError> {
        if !valid_title(title) {
            return Err(CodexError::BadTitle);
        }
        self.edit_claude(chat, false, |e| {
            if e.title.as_deref() == Some(title) {
                return false;
            }
            e.title = Some(title.to_owned());
            true
        })
    }

    /// S28: the chat whose session is `native` (of any of its sessions) has held outside content. Written before the call that
    /// follows is answered; never undone. Fails when no row has this session (nothing is kept then, and the caller refuses saves).
    pub fn set_tainted(&self, engine: EngineId, native: &str) -> Result<(), CodexError> {
        let mut found = false;
        self.edit(|all| {
            let Some(e) = all.iter_mut().find(|e| e.segments().any(|(en, n)| en == engine && n == native)) else { return false };
            found = true;
            let changed = e.tainted != Some(true);
            e.tainted = Some(true);
            changed
        })?;
        if found { Ok(()) } else { Err(CodexError::NotOurs) }
    }

    /// S37: writes what [`Entry::picked`] is to be, read by `picked` inside the lock so the last writer has the newest.
    /// A chat with no row yet has nothing to keep.
    pub fn set_picked(&self, chat: &str, picked: impl FnOnce() -> Option<(String, String)>) -> Result<(), CodexError> {
        self.edit(|all| {
            let Some(e) = all.iter_mut().find(|e| e.chat == chat) else { return false };
            let picked = picked();
            let changed = e.picked != picked;
            e.picked = picked;
            changed
        })
    }

    /// Archives or unarchives a saved Claude chat in the index (requiring the opposite prior state).
    pub fn set_claude_archived(&self, chat: &str, archived: bool) -> Result<(), CodexError> {
        self.edit_claude(chat, !archived, |e| {
            e.archived = archived;
            true
        })
    }

    pub fn remove(&self, chat: &str) -> Result<(), CodexError> {
        self.edit(|all| {
            let before = all.len();
            all.retain(|e| e.chat != chat);
            all.len() != before
        })?;
        self.trust_again([chat.to_owned()]);
        Ok(())
    }

    /// [`ChatIndex::remove`] for a folder chat only: a text chat of that id is left alone (`NotOurs`)
    pub fn remove_folder(&self, chat: &str) -> Result<(), CodexError> {
        let mut text = false;
        self.edit(|all| {
            text = all.iter().any(|e| e.chat == chat && e.folder.is_none());
            let before = all.len();
            if !text {
                all.retain(|e| e.chat != chat);
            }
            all.len() != before
        })?;
        if text { Err(CodexError::NotOurs) } else { Ok(()) }
    }

    /// A change of `chat` that Codex must accept first (`archived`: the new state, or none to forget the chat): the
    /// replacement is staged before `change` runs and published only if it succeeds, so a failed request leaves the
    /// index as it was. Holds the lock meanwhile; `change` must not use the index.
    pub fn change_after(&self, chat: &str, archived: Option<bool>, change: impl FnOnce() -> Result<(), CodexError>) -> Result<(), CodexError> {
        self.change_after_in(chat, false, archived, change)
    }

    /// [`ChatIndex::change_after`] for a folder chat only: a text chat of that id is `NotOurs`, decided under the lock
    pub fn change_folder_after(&self, chat: &str, archived: Option<bool>, change: impl FnOnce() -> Result<(), CodexError>) -> Result<(), CodexError> {
        self.change_after_in(chat, true, archived, change)
    }

    fn change_after_in(&self, chat: &str, folder_only: bool, archived: Option<bool>, change: impl FnOnce() -> Result<(), CodexError>) -> Result<(), CodexError> {
        let lock = self.lock()?;
        let mut entries = self.read(&lock)?;
        let at = entries.iter().position(|e| e.chat == chat && (!folder_only || e.folder.is_some())).ok_or(CodexError::NotOurs)?;
        match archived {
            Some(value) => entries[at].archived = value,
            None => {
                entries.remove(at);
            }
        }
        let tmp = self.stage(&lock, &entries)?;
        if let Err(e) = change() {
            let _ = std::fs::remove_file(tmp);
            return Err(e);
        }
        self.commit(&lock, &tmp).map_err(|_| CodexError::RecordUpdate)
    }
}

/// The held lock: the folder's descriptor (closing it unlocks) and which folder it is
struct Lock {
    _dir: std::fs::File,
    id: (u64, u64),
}

/// What makes a folder private: a folder (never a link), this user's, 0700
fn dir_meta_ok(m: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    m.file_type().is_dir() && m.permissions().mode() & 0o777 == 0o700 && m.uid() == crate::codex::user_id()
}

/// A real folder of this user's that no one else can use
fn private_dir_ok(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir).is_ok_and(|m| dir_meta_ok(&m))
}

/// A private file's text: `Ok(None)` when there is no such file; an error when it is a link, not a plain file of this
/// user's, open to others, linked from anywhere else, too big, or unreadable. It is opened without following a link
/// and checked on the descriptor it is read from (nothing can be swapped in between), and never read past `max`.
fn read_private(file: &Path, max: usize) -> Result<Option<String>, ()> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    // O_NONBLOCK: a pipe left there must not make the open wait for a writer (it is no file: refused below)
    let mut f = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        other => other.map_err(drop)?,
    };
    let meta = f.metadata().map_err(drop)?;
    if !meta.file_type().is_file() || meta.permissions().mode() & 0o077 != 0 || meta.uid() != crate::codex::user_id() || meta.nlink() != 1 || meta.len() > max as u64 {
        return Err(());
    }
    let mut text = String::new();
    f.by_ref().take(max as u64 + 1).read_to_string(&mut text).map_err(drop)?;
    if text.len() > max {
        return Err(()); // grew while it was read
    }
    Ok(Some(text))
}

#[cfg(test)]
mod tests;
