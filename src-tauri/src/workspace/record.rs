//! Which folder chats are the app's: the record on disk.

use super::*;

// ---- the app's record of its folder chats (rule 2) ----

/// Most folder chats kept in the record
pub const MAX_RECORDED: usize = 10_000;

/// Largest record file read or written (bytes); the oldest chats go first to stay under it
pub const MAX_RECORD_BYTES: usize = 8 << 20;

/// `(thread id, real folder path)` of every folder chat the app started, in `<app data>/folder-chats/record.json`:
/// a private folder (0700, this user's, not a link) and a private file (0600). This record, never `thread/list`,
/// decides which folder chats are the app's. A file that is not exactly what the app writes is refused, and never
/// overwritten.
pub struct FolderRecord {
    pub(super) dir: PathBuf,
    pub(super) file: PathBuf,
    pub(super) lock: Mutex<()>,
}

#[derive(serde::Serialize)]
pub(super) struct RecordedChat {
    pub(super) thread: String,
    pub(super) folder: PathBuf,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) archived: bool,
}

impl FolderRecord {
    pub fn at(app_data: &Path) -> Self {
        let dir = app_data.join("folder-chats");
        Self { file: dir.join("record.json"), dir, lock: Mutex::new(()) }
    }

    pub(super) fn unsafe_record(&self) -> CodexError {
        CodexError::UnsafeFolder(self.file.to_string_lossy().into_owned())
    }

    /// The record's folder: made (0700) if missing; it must be a real folder of this user's that no one else can use
    pub(super) fn private_dir(&self) -> Result<(), CodexError> {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        let unsafe_dir = || CodexError::UnsafeFolder(self.dir.to_string_lossy().into_owned());
        if let Some(parent) = self.dir.parent() {
            std::fs::create_dir_all(parent).map_err(|_| unsafe_dir())?;
        }
        match std::fs::DirBuilder::new().mode(0o700).create(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(unsafe_dir()),
            _ => {}
        }
        let meta = std::fs::symlink_metadata(&self.dir).map_err(|_| unsafe_dir())?;
        if !meta.file_type().is_dir() || meta.permissions().mode() & 0o777 != 0o700 || meta.uid() != crate::codex::user_id() {
            return Err(unsafe_dir());
        }
        Ok(())
    }

    pub(super) fn read(&self) -> Result<Vec<RecordedChat>, CodexError> {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        self.private_dir()?;
        let meta = match std::fs::symlink_metadata(&self.file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            other => other.map_err(|_| self.unsafe_record())?,
        };
        if !meta.file_type().is_file() || meta.permissions().mode() & 0o077 != 0 || meta.uid() != crate::codex::user_id() || meta.len() > MAX_RECORD_BYTES as u64 {
            return Err(self.unsafe_record());
        }
        let text = std::fs::read_to_string(&self.file).map_err(|_| self.unsafe_record())?;
        let doc: Value = serde_json::from_str(&text).map_err(|_| self.unsafe_record())?;
        if doc["version"] != 1 {
            return Err(self.unsafe_record());
        }
        let chats = doc["chats"].as_array().ok_or_else(|| self.unsafe_record())?;
        // every entry as the app writes it, or the whole file is refused (an entry dropped here would be lost when
        // the record is written next)
        let entry = |c: &Value| {
            let thread = c["thread"].as_str().filter(|t| valid_id(t))?;
            let folder = c["folder"].as_str().filter(|f| f.starts_with('/'))?;
            let archived = c.get("archived").map_or(Some(false), Value::as_bool)?;
            Some(RecordedChat { thread: thread.to_owned(), folder: PathBuf::from(folder), archived })
        };
        chats.iter().map(entry).collect::<Option<Vec<_>>>().ok_or_else(|| self.unsafe_record())
    }

    pub(super) fn doc(chats: &[RecordedChat]) -> String {
        json!({ "version": 1, "chats": chats }).to_string()
    }

    pub(super) fn stage(&self, chats: &[RecordedChat]) -> Result<PathBuf, CodexError> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let doc = Self::doc(chats);
        if doc.len() > MAX_RECORD_BYTES {
            return Err(self.unsafe_record()); // never written: it could not be read back
        }
        let tmp = self.file.with_extension(format!("json.{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|_| self.unsafe_record())?;
        let written = out.write_all(doc.as_bytes()).and_then(|_| out.sync_all());
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(self.unsafe_record());
        }
        Ok(tmp)
    }

    pub(super) fn commit(&self, tmp: &Path) -> Result<(), CodexError> {
        if std::fs::rename(tmp, &self.file).is_err() {
            let _ = std::fs::remove_file(tmp);
            return Err(self.unsafe_record());
        }
        Ok(())
    }

    pub(super) fn write(&self, chats: &[RecordedChat]) -> Result<(), CodexError> {
        self.commit(&self.stage(chats)?)
    }

    /// Every recorded folder chat, newest first
    pub fn chats(&self) -> Result<Vec<(String, PathBuf)>, CodexError> {
        let _l = self.lock.lock().unwrap();
        Ok(self.read()?.into_iter().rev().filter(|c| !c.archived).map(|c| (c.thread, c.folder)).collect())
    }

    /// The ownership record can lag Codex after a lost reply or failed write.
    /// The active and archived lists take status from Codex.
    pub(crate) fn owned(&self) -> Result<Vec<(String, PathBuf)>, CodexError> {
        let _l = self.lock.lock().unwrap();
        Ok(self.read()?.into_iter().rev().map(|c| (c.thread, c.folder)).collect())
    }

    /// The recorded folder of `thread`
    pub fn folder_of(&self, thread: &str) -> Result<Option<PathBuf>, CodexError> {
        Ok(self.location(thread)?.filter(|(_, archived)| !archived).map(|(folder, _)| folder))
    }

    pub(crate) fn location(&self, thread: &str) -> Result<Option<(PathBuf, bool)>, CodexError> {
        let _l = self.lock.lock().unwrap();
        Ok(self.read()?.into_iter().find(|c| c.thread == thread).map(|c| (c.folder, c.archived)))
    }

    pub fn add(&self, thread: &str, folder: &Path) -> Result<(), CodexError> {
        let _l = self.lock.lock().unwrap();
        let mut chats = self.read()?;
        chats.retain(|c| c.thread != thread);
        chats.push(RecordedChat { thread: thread.to_owned(), folder: folder.to_owned(), archived: false });
        let over = chats.len().saturating_sub(MAX_RECORDED);
        chats.drain(..over); // the oldest go first
        while chats.len() > 1 && Self::doc(&chats).len() > MAX_RECORD_BYTES {
            let drop = (chats.len() / 10).max(1).min(chats.len() - 1); // also the oldest, a tenth at a time
            chats.drain(..drop);
        }
        self.write(&chats)
    }

    pub fn remove(&self, thread: &str) -> Result<(), CodexError> {
        let _l = self.lock.lock().unwrap();
        let mut chats = self.read()?;
        let before = chats.len();
        chats.retain(|c| c.thread != thread);
        if chats.len() == before { Ok(()) } else { self.write(&chats) }
    }

    /// Prepare the private replacement before asking Codex. Failed RPCs leave
    /// the original record in place. The final rename publishes the change.
    pub(crate) fn change_after(&self, thread: &str, archived: Option<bool>, change: impl FnOnce() -> Result<(), CodexError>) -> Result<(), CodexError> {
        let _l = self.lock.lock().unwrap();
        let mut chats = self.read()?;
        let at = chats.iter().position(|c| c.thread == thread).ok_or(CodexError::NotOurs)?;
        match archived {
            Some(value) => chats[at].archived = value,
            None => { chats.remove(at); }
        }
        let tmp = self.stage(&chats)?;
        if let Err(e) = change() {
            let _ = std::fs::remove_file(tmp);
            return Err(e);
        }
        self.commit(&tmp).map_err(|_| CodexError::RecordUpdate)
    }
}
