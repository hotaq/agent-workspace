//! S18 L0b: the app's own record of what was said in each chat, on disk, one private file per chat:
//! `<app data>/transcripts/<chat>.jsonl` (the folder 0700, the files 0600), one JSON object a line:
//! `{"role":"user"|"assistant","text":…,"engine":"codex"|"claude","model":…?,"ts":ms,"segment":n}`.
//!
//! - Only user and assistant text is kept (nothing from tools, errors or paths), and every text goes through
//!   [`for_store`] first: secrets masked, then cut to [`MESSAGE_BYTES`]. The caller hands over the raw text; there is no
//!   way to write a line that did not.
//! - A file never grows past [`TRANSCRIPT_BYTES`]: when a write would pass it, the oldest messages go (the chat's first
//!   user message stays: it is the one a context keeps first) until the file is [`TRIM_TO`] full or less, so the file is
//!   not rewritten on every message once it is full. A message is dropped whole, never cut.
//! - Same file safety as the chat index: a private folder and files of this user's, no link followed (`O_NOFOLLOW`, checked
//!   on the descriptor), one link to a file, reads never past the limit, an exclusive `flock` on the folder, and
//!   atomic writes (a private temp file, `fsync`, rename) whenever more than an append is needed. A file that is not
//!   exactly what the app writes is refused whole and never overwritten ([`CodexError::UnsafeFolder`]). The one thing
//!   that is repaired is the last line of a file when it has no newline: the app stopped in the middle of writing it,
//!   so it is not a message, and the next rewrite leaves it out.
//! - [`Transcripts::remove`] deletes a chat's file (used when the chat is deleted).

use super::transcript_context::{for_store, mask_first_line, Message, Role, MESSAGE_BYTES, TRANSCRIPT_BYTES};
use super::{dir_meta_ok, private_dir_ok, Lock};
use crate::codex::{valid_id, CodexError};
use crate::engine::EngineId;
use crate::memory::ends_open;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// After a trim the file holds at most this much (three quarters of [`TRANSCRIPT_BYTES`])
pub const TRIM_TO: usize = TRANSCRIPT_BYTES / 4 * 3;

/// Longest model name kept
const MODEL_BYTES: usize = 256;

/// One message to keep: its text is as the owner or the engine wrote it (not yet masked or cut)
pub struct Record<'a> {
    pub role: Role,
    pub text: &'a str,
    pub engine: EngineId,
    pub model: Option<&'a str>,
}

/// One message as it is stored
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub role: Role,
    pub text: String,
    pub engine: EngineId,
    pub model: Option<String>,
    /// When it was kept (milliseconds since 1970)
    pub ts: u64,
    /// Which native session of the chat it belongs to (0 until a chat switches engine)
    pub segment: u32,
    /// The text as it was written ended with a secret's name and no value (`… token:`), so the next message's first line
    /// is that value and was masked when it was kept (see [`mask_first_line`]). Written only when true.
    pub open: bool,
}

fn role_name(role: &Role) -> &'static str {
    match role {
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

impl Stored {
    fn line(&self) -> String {
        let mut v = json!({ "role": role_name(&self.role), "text": self.text, "engine": self.engine.as_str(), "ts": self.ts, "segment": self.segment });
        if let Some(model) = &self.model {
            v["model"] = json!(model);
        }
        if self.open {
            v["open"] = json!(true);
        }
        let mut line = v.to_string();
        line.push('\n');
        line
    }

    /// A message as the app writes it, or `None`: no unknown field (it would be lost on the next rewrite), a text of at
    /// most [`MESSAGE_BYTES`], a model that fits, a time and a segment that are numbers
    fn read(line: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(line).ok()?;
        let known = ["role", "text", "engine", "model", "ts", "segment", "open"];
        if !v.as_object()?.keys().all(|k| known.contains(&k.as_str())) {
            return None;
        }
        let role = match v["role"].as_str()? {
            "user" => Role::User,
            "assistant" => Role::Assistant,
            _ => return None,
        };
        let text = v["text"].as_str().filter(|t| t.len() <= MESSAGE_BYTES)?.to_owned();
        let engine = EngineId::parse(v["engine"].as_str()?)?;
        let model = match v.get("model") {
            None => None,
            Some(m) => Some(m.as_str().filter(|m| !m.is_empty() && m.len() <= MODEL_BYTES)?.to_owned()),
        };
        let ts = v["ts"].as_u64()?;
        let segment = u32::try_from(v["segment"].as_u64()?).ok()?;
        let open = match v.get("open") {
            None => false,
            Some(o) => o.as_bool().filter(|&o| o)?,
        };
        Some(Self { role, text, engine, model, ts, segment, open })
    }

    /// For [`super::transcript_context::context`]
    pub fn message(&self) -> Message {
        Message { role: self.role, text: self.text.clone() }
    }
}

/// The app's transcripts. Cheap to make: it only knows its folder, and works under a lock each time, so any number of these
/// over one folder (and any number of app processes) agree.
pub struct Transcripts {
    dir: PathBuf,
}

impl Transcripts {
    pub fn at(app_data: &Path) -> Self {
        Self { dir: app_data.join("transcripts") }
    }

    fn bad(&self) -> CodexError {
        CodexError::UnsafeFolder(self.dir.to_string_lossy().into_owned())
    }

    fn file(&self, chat: &str) -> Result<PathBuf, CodexError> {
        if !valid_id(chat) {
            return Err(CodexError::BadId);
        }
        Ok(self.dir.join(format!("{chat}.jsonl")))
    }

    /// The folder, made (0700) if missing: a real folder of this user's that no one else can use, in a folder no one else
    /// can write to
    fn private_dir(&self) -> Result<(), CodexError> {
        use std::os::unix::fs::DirBuilderExt;
        if let Some(parent) = self.dir.parent() {
            std::fs::create_dir_all(parent).map_err(|_| self.bad())?;
            if !std::fs::metadata(parent).is_ok_and(|m| m.is_dir() && std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o022 == 0) {
                return Err(self.bad());
            }
        }
        match std::fs::DirBuilder::new().mode(0o700).create(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(self.bad()),
            _ => {}
        }
        private_dir_ok(&self.dir).then_some(()).ok_or_else(|| self.bad())
    }

    /// The exclusive lock, held until it is dropped: `flock` on the private folder, opened without following a link and
    /// checked on the descriptor it locks
    fn lock(&self, make: bool) -> Result<Option<Lock>, CodexError> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;
        if make {
            self.private_dir()?;
        } else {
            match std::fs::symlink_metadata(&self.dir) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None), // nothing was ever kept
                Err(_) => return Err(self.bad()),
                Ok(_) => {}
            }
        }
        let dir = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY).open(&self.dir).map_err(|_| self.bad())?;
        let meta = dir.metadata().map_err(|_| self.bad())?;
        if !dir_meta_ok(&meta) {
            return Err(self.bad());
        }
        // SAFETY: a valid open descriptor and a constant operation
        if unsafe { libc::flock(dir.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(self.bad());
        }
        Ok(Some(Lock { _dir: dir, id: (std::os::unix::fs::MetadataExt::dev(&meta), std::os::unix::fs::MetadataExt::ino(&meta)) }))
    }

    /// The folder this lock holds is still the one at the path (nothing swapped it for another folder or a link)
    fn held(&self, lock: &Lock) -> Result<(), CodexError> {
        use std::os::unix::fs::MetadataExt;
        match std::fs::symlink_metadata(&self.dir) {
            Ok(m) if m.file_type().is_dir() && (m.dev(), m.ino()) == lock.id && dir_meta_ok(&m) => Ok(()),
            _ => Err(self.bad()),
        }
    }

    /// Opens a chat's file for reading and appending without following a link, and checks it on the descriptor: a plain
    /// file of this user's, private, with one link, and not past the limit. `create`: made (0600) when there is none.
    fn open(&self, file: &Path, create: bool) -> Result<Option<std::fs::File>, CodexError> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
        let mut options = std::fs::OpenOptions::new();
        options.read(true).append(true).mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).create(create);
        let f = match options.open(file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !create => return Ok(None),
            other => other.map_err(|_| self.bad())?,
        };
        let m = f.metadata().map_err(|_| self.bad())?;
        if !m.file_type().is_file() || m.permissions().mode() & 0o077 != 0 || m.uid() != crate::codex::user_id() || m.nlink() != 1 || m.len() > TRANSCRIPT_BYTES as u64 {
            return Err(self.bad());
        }
        Ok(Some(f))
    }

    /// The whole file's messages (the file is at most [`TRANSCRIPT_BYTES`], and never read past that). A last line with no
    /// newline is an interrupted write and is not one of them.
    fn load(&self, mut f: &std::fs::File) -> Result<Vec<Stored>, CodexError> {
        let mut bytes = Vec::new();
        (&mut f).take(TRANSCRIPT_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|_| self.bad())?;
        if bytes.len() > TRANSCRIPT_BYTES {
            return Err(self.bad());
        }
        // the whole lines first, then text: an interrupted write can stop inside a character (3 bytes of Thai)
        let whole = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |at| at + 1);
        let text = std::str::from_utf8(&bytes[..whole]).map_err(|_| self.bad())?;
        text.lines().map(|line| Stored::read(line).ok_or_else(|| self.bad())).collect()
    }

    /// Every message of `chat`, oldest first (none for a chat that has no file)
    pub fn read(&self, chat: &str) -> Result<Vec<Stored>, CodexError> {
        let file = self.file(chat)?;
        let Some(_lock) = self.lock(false)? else { return Ok(vec![]) };
        match self.open(&file, false)? {
            None => Ok(vec![]),
            Some(f) => self.load(&f),
        }
    }

    /// Keeps `records` in `chat`'s transcript: each text is masked and cut ([`for_store`]), empty ones are left out. If the
    /// file would pass [`TRANSCRIPT_BYTES`], the oldest messages go first (see the module's note).
    pub fn append(&self, chat: &str, records: &[Record]) -> Result<(), CodexError> {
        let file = self.file(chat)?;
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let records: Vec<&Record> = records.iter().filter(|r| !r.text.trim().is_empty()).collect();
        if records.is_empty() {
            return Ok(());
        }
        let lock = self.lock(true)?.ok_or_else(|| self.bad())?;
        let mut f = self.open(&file, true)?.ok_or_else(|| self.bad())?;
        let len = f.metadata().map_err(|_| self.bad())?.len() as usize;
        // every message is read and checked first: a file that is not what the app writes is refused here, not added to
        let mut all = if len == 0 { vec![] } else { self.load(&f)? };
        // A secret's name that the message before ended with and gave no value (`pwd=abc token:`): the first line of the
        // next one is its value. That is decided on the text as it came (once it is masked the name is not there to see),
        // and kept with the message (`open`), so it holds for the next turn and after the app was opened again.
        let mut open = all.last().is_some_and(|m| m.open);
        let add: Vec<Stored> = records
            .iter()
            .map(|r| {
                let text = if open { for_store(&mask_first_line(r.text)) } else { for_store(r.text) };
                open = ends_open(r.text);
                Stored { role: r.role, text, engine: r.engine, model: r.model.filter(|m| !m.is_empty() && m.len() <= MODEL_BYTES).map(str::to_owned), ts, segment: 0, open }
            })
            .collect();
        let new: String = add.iter().map(Stored::line).collect();
        // the cheap way: the file ends at a line end and there is room: the new lines are appended, nothing is rewritten
        if len + new.len() <= TRANSCRIPT_BYTES && (len == 0 || ends_with_newline(&f, len)) {
            return match f.write_all(new.as_bytes()).and_then(|_| f.sync_all()) {
                Ok(()) => Ok(()),
                Err(_) => {
                    let _ = f.set_len(len as u64); // a half-written line is taken back
                    Err(self.bad())
                }
            };
        }
        // the other way: the oldest are dropped to make room (or the half-written last line is left out), the rest written whole
        all.extend(add);
        let sizes: Vec<usize> = all.iter().map(|m| m.line().len()).collect();
        let mut total: usize = sizes.iter().sum();
        if total > TRANSCRIPT_BYTES {
            // the first user message stays; from the one after it, the oldest go until the file is [`TRIM_TO`] full
            let pin = usize::from(all.first().is_some_and(|m| m.role == Role::User));
            let mut drop_to = pin;
            while total > TRIM_TO && drop_to < all.len().saturating_sub(1) {
                total -= sizes[drop_to];
                drop_to += 1;
            }
            if total > TRANSCRIPT_BYTES {
                return Err(self.bad());
            }
            all.drain(pin..drop_to);
        }
        let text: String = all.iter().map(Stored::line).collect();
        self.replace(&lock, &file, &text)
    }

    /// The atomic step: `text` replaces the file (a private temp file, `fsync`, rename, `fsync` of the folder)
    fn replace(&self, lock: &Lock, file: &Path, text: &str) -> Result<(), CodexError> {
        use std::os::unix::fs::OpenOptionsExt;
        self.held(lock)?;
        self.sweep();
        let tmp = file.with_extension(format!("jsonl.{}.tmp", std::process::id()));
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&tmp).map_err(|_| self.bad())?;
        if out.write_all(text.as_bytes()).and_then(|_| out.sync_all()).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(self.bad());
        }
        if self.held(lock).is_err() || std::fs::rename(&tmp, file).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(self.bad());
        }
        if let Ok(dir) = std::fs::File::open(&self.dir) {
            let _ = dir.sync_all();
        }
        Ok(())
    }

    /// Left-over temp files of an app that stopped half way (the lock is ours, so none is in use)
    fn sweep(&self) {
        let Ok(dir) = std::fs::read_dir(&self.dir) else { return };
        for f in dir.flatten() {
            if f.file_name().to_string_lossy().ends_with(".tmp") {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }

    /// Deletes `chat`'s transcript. A chat with none is fine (`Ok`). A link at the path is removed as the link it is, and
    /// what it points to is left alone.
    pub fn remove(&self, chat: &str) -> Result<(), CodexError> {
        let file = self.file(chat)?;
        let Some(lock) = self.lock(false)? else { return Ok(()) };
        self.held(&lock)?;
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(self.bad()),
            _ => {}
        }
        self.sweep();
        if let Ok(dir) = std::fs::File::open(&self.dir) {
            let _ = dir.sync_all();
        }
        Ok(())
    }
}

/// Whether the last byte of the first `len` bytes of `f` is a newline
fn ends_with_newline(f: &std::fs::File, len: usize) -> bool {
    use std::os::unix::fs::FileExt;
    let mut last = [0u8; 1];
    f.read_exact_at(&mut last, len as u64 - 1).is_ok() && last[0] == b'\n'
}

#[cfg(test)]
mod tests;
