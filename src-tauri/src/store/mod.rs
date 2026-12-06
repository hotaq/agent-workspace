//! S15 PR 2: the app's own index of its chats, on disk (docs/stories/S15-providers.md).
//!
//! One file, `<app data>/chat-index/chats.json` (a private folder, 0700, and a private file, 0600), says for every chat
//! the app knows: the chat's id on the screen, its engine (`codex` or `claude`), the engine's own session id
//! ([`Entry::native`]), and for a folder chat its folder and whether it is archived. It holds **no title, no text and no
//! time**: those stay with the engine that has them, so no chat content is copied to a second place.
//!
//! - A Codex chat's id on the screen is its Codex thread id (`chat == native`), so nothing the screen knows changes.
//! - Who is the app's: a folder chat is the app's only if it is here (rule 2). A text chat is the app's if it is here, or
//!   else if Codex lists it in the app's chats folder; then it is added here ([`ChatIndex::observe`]), so the next
//!   question needs no walk through Codex's lists. Nothing is ever dropped on a guess: a chat leaves the index when the
//!   engine deleted it, and, only when the file is full, the oldest chats a Codex list can bring back come first.
//! - Writes are atomic (a private temp file, `fsync`, rename) under an exclusive `flock` on the folder, so two app
//!   instances, or two parts of one, never lose each other's change. A file that is not exactly what the app writes is
//!   refused whole and never overwritten ([`CodexError::UnsafeFolder`]), as the folder record always was.
//! - Migration: the first time the index is read and does not exist, the S10 record of folder chats
//!   (`<app data>/folder-chats/record.json`) is read, checked as strictly as before, and written into the index in one
//!   atomic step. The record is never changed or deleted. Text chats move in as they are seen.

use crate::codex::{valid_id, CodexError};
use crate::engine::EngineId;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Most chats the index keeps
pub const MAX_ENTRIES: usize = 20_000;

/// Largest index file read or written (bytes)
pub const MAX_BYTES: usize = 8 << 20;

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
}

impl Entry {
    /// A Codex text chat
    pub fn codex_text(thread: &str) -> Self {
        Self { chat: thread.to_owned(), engine: EngineId::Codex, native: thread.to_owned(), folder: None, archived: false }
    }

    /// A Codex folder chat
    pub fn codex_folder(thread: &str, folder: &Path) -> Self {
        Self { folder: Some(folder.to_owned()), ..Self::codex_text(thread) }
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
        v
    }

    /// An entry exactly as the app writes it, or `None`
    fn read(v: &Value) -> Option<Self> {
        let known = ["chat", "engine", "native", "folder", "archived"];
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
        Some(Self { chat, engine, native, folder, archived })
    }
}

/// A native session id: short, and plain enough to be a file or JSON-RPC value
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
}

impl ChatIndex {
    pub fn at(app_data: &Path) -> Self {
        let dir = app_data.join("chat-index");
        Self { file: dir.join("chats.json"), dir, legacy: app_data.join("folder-chats").join("record.json") }
    }

    fn unsafe_at(path: &Path) -> CodexError {
        CodexError::UnsafeFolder(path.to_string_lossy().into_owned())
    }

    fn unsafe_file(&self) -> CodexError {
        Self::unsafe_at(&self.file)
    }

    /// The index's folder: made (0700) if missing; it must be a real folder of this user's that no one else can use
    fn private_dir(&self) -> Result<(), CodexError> {
        use std::os::unix::fs::DirBuilderExt;
        let bad = || Self::unsafe_at(&self.dir);
        if let Some(parent) = self.dir.parent() {
            std::fs::create_dir_all(parent).map_err(|_| bad())?;
        }
        match std::fs::DirBuilder::new().mode(0o700).create(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(bad()),
            _ => {}
        }
        private_dir_ok(&self.dir).then_some(()).ok_or_else(bad)
    }

    /// The exclusive lock of the index, held until it is dropped: `flock` on the private folder itself
    fn lock(&self) -> Result<Lock, CodexError> {
        use std::os::fd::AsRawFd;
        self.private_dir()?;
        let dir = std::fs::File::open(&self.dir).map_err(|_| Self::unsafe_at(&self.dir))?;
        // SAFETY: a valid open descriptor and a constant operation
        if unsafe { libc::flock(dir.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(Self::unsafe_at(&self.dir));
        }
        Ok(Lock(dir))
    }

    /// Every chat, oldest first. The caller holds the lock.
    fn read(&self) -> Result<Vec<Entry>, CodexError> {
        let Some(text) = read_private(&self.file, MAX_BYTES).map_err(|_| self.unsafe_file())? else {
            return self.import();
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
        if entries.len() > MAX_ENTRIES || !entries.iter().all(|e| seen.insert(e.chat.clone())) {
            return Err(self.unsafe_file());
        }
        Ok(entries)
    }

    /// No index yet: the S10 record's folder chats (as strictly read as it always was), written as the first index.
    /// No record: empty, and nothing is written until the first change.
    fn import(&self) -> Result<Vec<Entry>, CodexError> {
        let bad = || Self::unsafe_at(&self.legacy);
        let Some(parent) = self.legacy.parent() else { return Ok(vec![]) };
        match std::fs::symlink_metadata(parent) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(_) => return Err(bad()),
            Ok(_) if !private_dir_ok(parent) => return Err(bad()),
            Ok(_) => {}
        }
        let Some(text) = read_private(&self.legacy, 8 << 20).map_err(|_| bad())? else { return Ok(vec![]) };
        let doc: Value = serde_json::from_str(&text).map_err(|_| bad())?;
        if doc["version"] != 1 {
            return Err(bad());
        }
        let chats = doc["chats"].as_array().ok_or_else(bad)?;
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
        self.commit(&self.stage(&entries)?)?;
        Ok(entries)
    }

    /// The most the file may hold: the oldest chats a Codex list brings back go first, then the oldest of all
    fn trim(entries: &mut Vec<Entry>) {
        while (entries.len() > MAX_ENTRIES || doc(entries).len() > MAX_BYTES) && entries.len() > 1 {
            let n = (entries.len() / 10).max(entries.len().saturating_sub(MAX_ENTRIES)).max(1).min(entries.len() - 1);
            let drop: Vec<usize> = entries.iter().enumerate().filter(|(_, e)| e.restorable()).map(|(i, _)| i).take(n).collect();
            if drop.is_empty() {
                entries.drain(..n); // nothing a list could bring back: the oldest, as the record always did
            } else {
                let mut at = 0;
                entries.retain(|_| {
                    at += 1;
                    !drop.contains(&(at - 1))
                });
            }
        }
    }

    /// Writes `entries` to a private temp file, ready for [`ChatIndex::commit`]. Left-over temp files of an app that
    /// stopped half way are removed first (the lock is ours, so none is in use).
    fn stage(&self, entries: &[Entry]) -> Result<PathBuf, CodexError> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let text = doc(entries);
        if text.len() > MAX_BYTES {
            return Err(self.unsafe_file()); // never written: it could not be read back
        }
        self.sweep();
        let tmp = self.file.with_extension(format!("json.{}.tmp", std::process::id()));
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|_| self.unsafe_file())?;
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
    fn commit(&self, tmp: &Path) -> Result<(), CodexError> {
        if std::fs::rename(tmp, &self.file).is_err() {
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
        let _lock = self.lock()?;
        let mut entries = self.read()?;
        if change(&mut entries) {
            Self::trim(&mut entries);
            self.commit(&self.stage(&entries)?)?;
        }
        Ok(())
    }

    /// Every chat, oldest first
    pub fn all(&self) -> Result<Vec<Entry>, CodexError> {
        let _lock = self.lock()?;
        self.read()
    }

    pub fn get(&self, chat: &str) -> Result<Option<Entry>, CodexError> {
        Ok(self.all()?.into_iter().find(|e| e.chat == chat))
    }

    /// The chat as the newest (an existing one moves to the end)
    pub fn put(&self, entry: Entry) -> Result<(), CodexError> {
        self.edit(|all| {
            all.retain(|e| e.chat != entry.chat);
            all.push(entry);
            true
        })
    }

    /// Chats an engine says it has: each one not here is added (newest last), and a text chat's archived flag follows the
    /// engine. Nothing else changes, nothing is reordered, and nothing is written when nothing changed.
    pub fn observe(&self, seen: &[Entry]) -> Result<(), CodexError> {
        self.edit(|all| {
            let mut changed = false;
            for s in seen {
                match all.iter_mut().find(|e| e.chat == s.chat) {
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
        })
    }

    pub fn set_archived(&self, chat: &str, archived: bool) -> Result<(), CodexError> {
        self.edit(|all| all.iter_mut().find(|e| e.chat == chat && e.archived != archived).map(|e| e.archived = archived).is_some())
    }

    pub fn remove(&self, chat: &str) -> Result<(), CodexError> {
        self.edit(|all| {
            let before = all.len();
            all.retain(|e| e.chat != chat);
            all.len() != before
        })
    }

    /// A change of `chat` that Codex must accept first (`archived`: the new state, or none to forget the chat): the
    /// replacement is staged before `change` runs and published only if it succeeds, so a failed request leaves the
    /// index as it was. Holds the lock meanwhile; `change` must not use the index.
    pub fn change_after(&self, chat: &str, archived: Option<bool>, change: impl FnOnce() -> Result<(), CodexError>) -> Result<(), CodexError> {
        let _lock = self.lock()?;
        let mut entries = self.read()?;
        let at = entries.iter().position(|e| e.chat == chat).ok_or(CodexError::NotOurs)?;
        match archived {
            Some(value) => entries[at].archived = value,
            None => {
                entries.remove(at);
            }
        }
        let tmp = self.stage(&entries)?;
        if let Err(e) = change() {
            let _ = std::fs::remove_file(tmp);
            return Err(e);
        }
        self.commit(&tmp).map_err(|_| CodexError::RecordUpdate)
    }
}

struct Lock(#[allow(dead_code)] std::fs::File);

/// A real folder of this user's that no one else can use
fn private_dir_ok(dir: &Path) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_dir() && m.permissions().mode() & 0o777 == 0o700 && m.uid() == crate::codex::user_id())
}

/// A private file's text: `Ok(None)` when there is no such file; an error when it is a link, not this user's, open to
/// others, too big, or unreadable
fn read_private(file: &Path, max: usize) -> Result<Option<String>, ()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let meta = match std::fs::symlink_metadata(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        other => other.map_err(drop)?,
    };
    if !meta.file_type().is_file() || meta.permissions().mode() & 0o077 != 0 || meta.uid() != crate::codex::user_id() || meta.len() > max as u64 {
        return Err(());
    }
    std::fs::read_to_string(file).map(Some).map_err(drop)
}

#[cfg(test)]
mod tests;
