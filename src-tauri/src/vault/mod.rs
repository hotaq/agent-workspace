//! S18 L1: the vault, Thoth's notes. One `.md` file per note under `<app data>/notes/` (0700), named `<id>.md` with an
//! id the app issued (`n_` and 32 hex digits). The folders are the categories.
//!
//! - **Who sees what (B1/B2):** [`access::Access::visible`] is the one decision, made in Rust from `access.json`. Reads
//!   for a bot ([`Vault::get`], [`Vault::list`], [`Vault::resolve_link`], [`Vault::backlinks`]) go through it, and a note
//!   a bot may not see is answered exactly like one that does not exist. The `owner_*` reads are the owner's own view.
//!   A new note has no rule, so no bot sees it.
//! - **Files (B7):** every level is opened with `openat` (`O_NOFOLLOW`, `O_DIRECTORY` for folders, `O_NONBLOCK` for
//!   files), and a file must be a regular file of ours with one link (`nlink == 1`) and at most [`NOTE_BYTES`]. A
//!   symlink, a hard link, a FIFO or a file of another owner is skipped. Names and titles are compared in NFC.
//! - **Caps (B5):** [`NOTE_BYTES`] a note, [`VAULT_BYTES`] in all, [`MAX_FILES`] files. [`Vault::truncated`] says if the
//!   last index stopped at a cap.
//! - **Secrets (B4):** a note whose title, tags or text looks like a secret (`memory::looks_secret`) is refused with
//!   `SecretDetected`, which never carries the text.
//! - **Search and context (L2):** [`context`] builds what a chat's bot is told of the notes it may see. Lists and context
//!   first call [`Vault::refresh`], so a file edited outside the app shows its new title and size.
//! - **Owner side (L3):** [`Vault::delete`], [`Vault::owner_search`] and [`Vault::owner_backlinks`]; the Tauri commands are in
//!   `crate::notes`. **Not here yet:** the S11 import, moving a note, an outside vault (L6).
//!   `notesRoot` must lie inside `<app data>` until L6 passes Security.

pub mod access;
pub(crate) mod aside;
pub mod context;

use crate::memory::{looks_secret, path_looks_secret};
use access::{Access, Bot, NoteRef};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use unicode_normalization::UnicodeNormalization;

/// One note on disk (B5)
pub const NOTE_BYTES: u64 = 128 * 1024;
/// All notes together (B5)
pub const VAULT_BYTES: u64 = 32 * 1024 * 1024;
/// Notes in the vault (B5)
pub const MAX_FILES: usize = 10_000;
const MAX_DEPTH: usize = 8;
const TITLE_CHARS: usize = 200;
const MAX_TAGS: usize = 32;
const TAG_CHARS: usize = 40;
const FOLDER_CHARS: usize = 64;
const SNIPPET_CHARS: usize = 40;
/// Results of a search or a backlink list (the screen shows a page, not the vault)
pub const HITS: usize = 50;
const QUERY_CHARS: usize = 100;

/// Which part of a note was refused, so the screen can point at it: the name only, never what is in it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Folder,
    Title,
    Tags,
    Text,
}

impl Field {
    pub fn name(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Title => "title",
            Self::Tags => "tags",
            Self::Text => "text",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultError {
    /// A path, file or folder is not what this module writes (a link, another owner, wrong mode)
    Unsafe,
    /// This field looks like a key or token. Never carries the text.
    SecretDetected(Field),
    /// A title, tag, folder or text that is empty, too long, or has control characters
    Invalid(Field),
    /// A note over [`NOTE_BYTES`], or the vault would pass [`VAULT_BYTES`] or [`MAX_FILES`]
    TooBig,
    /// The notes folder is bigger or deeper than the index holds (a cap or the depth limit), so nothing is written until
    /// the owner has made room (or moved a folder that is too deep or empty) and the notes are read again
    Truncated,
    /// The notes are still being read for the first time
    Indexing,
    /// The id's file was seen but the note could not be taken in (two files with one id, over [`NOTE_BYTES`], cannot be
    /// opened or parsed), so it is not said to be deleted
    Unreadable,
    /// Another note has this title (NFC, any case): a `[[link]]` to it would be ambiguous
    DuplicateTitle,
    /// No such note, or the asker may not see it (the same answer for both)
    NotFound,
    /// `baseRev` is not the note's current `rev`
    Conflict,
    Io,
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unsafe => "a notes path is not one the app wrote, so it was left as it is",
            Self::SecretDetected(_) => "the note looks like it holds a secret, so it was not saved",
            Self::Invalid(_) => "the title, tags, folder or text is not allowed",
            Self::TooBig => "the note or the vault is over its size limit",
            Self::Truncated => "the notes folder is too big, or has a folder nested deeper than 8 levels (even an empty one), so notes cannot be saved until that is fixed",
            Self::Indexing => "the notes are still being read, try again in a moment",
            Self::Unreadable => "the note's file is still there, but it cannot be used",
            Self::DuplicateTitle => "another note already has this title",
            Self::NotFound => "no such note",
            Self::Conflict => "the note changed since it was read",
            Self::Io => "the notes could not be read or written",
        })
    }
}
impl std::error::Error for VaultError {}

/// A note's line in a list (no text)
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub folder: String,
    pub title: String,
    pub tags: Vec<String>,
    pub size: u64,
    pub rev: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    #[serde(flatten)]
    pub summary: Summary,
    pub body: String,
}

/// A note with the words around what was found (S18 L3): one line, at most about [`SNIPPET_CHARS`] each side
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub note: Summary,
    pub snippet: String,
}

/// The owner's view of what points at a note: `[[links]]` to it, and notes that only write its title
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Backlinks {
    pub linked: Vec<Hit>,
    pub mentions: Vec<Hit>,
}

/// What a `[[title]]` points at, among the notes the asker may see
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    Found(String),
    Ambiguous,
    Missing,
}

/// What `fstat` said about a note file when it was indexed: if it is the same later, the file is not read again
#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Stamp {
    mtime: i64,
    nsec: i64,
    ino: u64,
    size: u64,
}

struct Entry {
    summary: Summary,
    stamp: Stamp,
    /// search terms (hashed, sorted) with their counts, and the number of words: what [`context`] ranks by
    terms: Vec<(u64, u16)>,
    words: u32,
    /// the folder's names as they are on disk (the NFC form is `summary.folder`)
    dirs: Vec<String>,
    /// `[[…]]` targets in the text, folded
    links: Vec<String>,
    /// The title, tags, text or a folder name looks like a secret (B4). A file can be edited outside the app, so this is
    /// found again on every index and read; a bot never sees such a note, the owner still does (to fix it).
    secret: bool,
}

#[derive(Default)]
struct Index {
    notes: HashMap<String, Arc<Entry>>,
    total: u64,
    truncated: bool,
    /// ids of note files the last walk saw but did not take in
    skipped: HashSet<String>,
    /// one of them is more than a link to a plain file (which hides no note), so the list lacks a note that is there
    lacks: bool,
    /// one of them is only a link to a plain file: never opened, so the owner is told (I85)
    linked: bool,
    /// a folder could not be opened or listed to its end, or is a link (never followed), or an entry's kind could not be
    /// told, so which ids are there is not known
    unopened: bool,
    /// raised by every write, so a read of the files that began before it is not swapped in over it
    epoch: u64,
}

impl Index {
    /// Whether the file of an id that is not in `notes` may still be on disk
    fn may_hold(&self, id: &str) -> bool {
        self.truncated || self.unopened || self.skipped.contains(id)
    }
}

/// One walk of the vault
struct Walk {
    /// the id of every `<id>.md` entry, taken in or not
    seen: HashSet<String>,
    /// those of `seen` on an entry that is not a link to a plain file
    real: HashSet<String>,
    unopened: bool,
    found: Vec<Arc<Entry>>,
    bytes: u64,
    truncated: bool,
}

#[derive(Clone, Copy)]
struct Limits {
    note: u64,
    total: u64,
    files: usize,
}

/// The note deleted last, for its Undo: the file's bytes as they were, and the id it comes back under (made at the
/// delete, so a second try writes the same file). Only in memory. No `Debug` or `Serialize`: it holds the note's text.
struct Gone {
    id: String,
    next: String,
    dirs: Vec<String>,
    bytes: Vec<u8>,
}

pub struct Vault {
    root: OwnedFd,
    index: Mutex<Index>,
    /// Apart from the index, which a reindex replaces whole. Locked only while [`Vault::hold`] is held
    gone: Mutex<Option<Gone>>,
    limits: Limits,
    /// false until the first full read of the folder ends; until then nothing is written and a bot sees nothing
    ready: AtomicBool,
    /// When a full read of the folder last ended (a turn's context, the owner's list or Refresh), and how long a turn or the
    /// owner's list trusts that (the walk costs ~0.1 s at 10k notes, so it is not paid again at once). A write through the
    /// app keeps the index current itself.
    refreshed: Mutex<Option<std::time::Instant>>,
    refresh_gap: std::time::Duration,
    /// tests only: how many times the folder was walked, and a switch that makes the next walks fail
    #[cfg(test)]
    walks: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    walk_fails: AtomicBool,
    /// tests only: every folder listing breaks off before its first name, or gives no file types (as some file systems do)
    #[cfg(test)]
    cut_listing: AtomicBool,
    /// tests only: a new file of a change is written, but saving its folder reports a failure
    #[cfg(test)]
    pub(crate) lost_sync: AtomicBool,
    #[cfg(test)]
    untyped: AtomicBool,
    /// tests only: another program saves these bytes as this note's file right before a change moves it aside
    #[cfg(test)]
    pub(crate) saved_before_aside: Mutex<Option<(String, Vec<u8>)>>,
    /// tests only: runs once, after a walk has read the files and before its result is taken
    #[cfg(test)]
    pub(crate) after_walk: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

fn uid() -> u32 {
    crate::codex::user_id()
}

/// NFC, so `é` typed two ways is one name
pub(crate) fn nfc(s: &str) -> String {
    s.nfc().collect()
}

/// A character that shows blank space though it is not white space: the Hangul fillers and the Braille blank
fn blank(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{115f}' | '\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}')
}

/// A character that shows nothing, apart from [`hidden`]: the combining grapheme joiner, two Khmer inherent vowels, the
/// variation selectors
fn filler(c: char) -> bool {
    hidden(c) || matches!(c, '\u{34f}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
}

/// How titles and `[[links]]` are compared: NFC, lower case, every kind of blank one space, nothing for characters that
/// show nothing, trimmed. Two titles that look the same on screen (a non-breaking space, a zero width character, a
/// filler) are the same title.
fn fold(s: &str) -> String {
    let spaced: String = nfc(s).chars().map(|c| if blank(c) { ' ' } else { c }).filter(|&c| !filler(c)).collect();
    nfc(&spaced.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase())
}

pub(crate) fn is_id(s: &str) -> bool {
    s.len() == 34 && s.starts_with("n_") && s[2..].bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn last() -> io::Error {
    io::Error::last_os_error()
}

fn cstr(s: &str) -> io::Result<CString> {
    CString::new(s).map_err(|_| io::ErrorKind::InvalidInput.into())
}

fn open_at(parent: i32, name: &str, flags: i32, mode: u32) -> io::Result<OwnedFd> {
    let name = cstr(name)?;
    // SAFETY: `name` is a NUL-terminated string that outlives the call; `parent` is a descriptor or AT_FDCWD
    let fd = unsafe { libc::openat(parent, name.as_ptr(), flags | libc::O_CLOEXEC, mode) };
    if fd < 0 {
        return Err(last());
    }
    // SAFETY: `fd` is new and ours
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn fstat(fd: &OwnedFd) -> io::Result<libc::stat> {
    // SAFETY: an all-zero `stat` is valid, and fstat fills it for a descriptor we own
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
        return Err(last());
    }
    Ok(st)
}

/// One folder level, never through a link, and ours
fn dir_at(parent: i32, name: &str) -> io::Result<OwnedFd> {
    let fd = open_at(parent, name, libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0)?;
    if fstat(&fd)?.st_uid != uid() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(fd)
}

/// One note file (B7): a regular file of ours, one link, at most `cap` bytes. Never blocks (a FIFO is refused after the open).
fn file_at(parent: i32, name: &str, cap: u64) -> io::Result<File> {
    let fd = open_at(parent, name, libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK, 0)?;
    let st = fstat(&fd)?;
    if st.st_mode & libc::S_IFMT != libc::S_IFREG || st.st_uid != uid() || st.st_nlink != 1 || u64::try_from(st.st_size).map_or(true, |n| n > cap) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(File::from(fd))
}

/// The file type bits of `name` in `parent`; `flags` says whether a link is followed
fn type_at(parent: i32, name: &str, flags: i32) -> Option<libc::mode_t> {
    let name = cstr(name).ok()?;
    let mut st = std::mem::MaybeUninit::<libc::stat>::zeroed();
    // SAFETY: `name` is NUL-terminated, `st` is ours, and it is read only after fstatat filled it
    unsafe { (libc::fstatat(parent, name.as_ptr(), st.as_mut_ptr(), flags) == 0).then(|| st.assume_init().st_mode & libc::S_IFMT) }
}

/// Whether the link `name` is known to lead to a file, so no note can be behind it. Only the target's kind is read.
fn links_to_file(parent: i32, name: &str) -> bool {
    type_at(parent, name, 0) == Some(libc::S_IFREG)
}

/// The `d_type` of an entry the file system gave none for; still unknown if it cannot be asked
fn kind_at(parent: i32, name: &str) -> u8 {
    match type_at(parent, name, libc::AT_SYMLINK_NOFOLLOW) {
        Some(libc::S_IFDIR) => libc::DT_DIR,
        Some(libc::S_IFLNK) => libc::DT_LNK,
        Some(libc::S_IFREG) => libc::DT_REG,
        Some(_) => libc::DT_FIFO, // none of the three: nothing to read
        None => libc::DT_UNKNOWN,
    }
}

/// Sets this thread's errno to 0, for a call that answers "failed" and "no more" the same way
fn clear_errno() {
    // SAFETY: the pointer is to this thread's own errno
    #[cfg(target_vendor = "apple")]
    unsafe {
        *libc::__error() = 0;
    }
    #[cfg(not(target_vendor = "apple"))]
    unsafe {
        *libc::__errno_location() = 0;
    }
}

/// The names in a folder, sorted, with their `d_type`; `.` and `..` and names that are not UTF-8 left out. The `bool` is
/// false when the listing broke off, so there may be more names than these.
fn names(dir: &OwnedFd) -> io::Result<(Vec<(String, u8)>, bool)> {
    // SAFETY: dup gives a descriptor of our own that fdopendir then owns (closedir closes it)
    let fd = unsafe { libc::dup(dir.as_raw_fd()) };
    if fd < 0 {
        return Err(last());
    }
    let d = unsafe { libc::fdopendir(fd) };
    if d.is_null() {
        let e = last();
        unsafe { libc::close(fd) };
        return Err(e);
    }
    unsafe { libc::rewinddir(d) };
    let mut out = vec![];
    let whole = loop {
        clear_errno();
        // SAFETY: `d` is an open directory stream; the entry is read before the next readdir
        let e = unsafe { libc::readdir(d) };
        if e.is_null() {
            break last().raw_os_error() == Some(0);
        }
        let e = unsafe { &*e };
        if let Ok(n) = unsafe { CStr::from_ptr(e.d_name.as_ptr()) }.to_str()
            && n != "."
            && n != ".."
        {
            out.push((n.to_owned(), e.d_type));
        }
    };
    unsafe { libc::closedir(d) };
    out.sort();
    Ok((out, whole))
}

/// The folders `parts` one level at a time from `root` (made 0700 when `create`), as an open descriptor
fn dirs_at(root: &OwnedFd, parts: &[String], create: bool) -> io::Result<OwnedFd> {
    let mut cur = root.try_clone()?;
    for part in parts {
        if create {
            let name = cstr(part)?;
            // SAFETY: `name` is NUL-terminated and outlives the call
            if unsafe { libc::mkdirat(cur.as_raw_fd(), name.as_ptr(), 0o700) } != 0 && last().kind() != io::ErrorKind::AlreadyExists {
                return Err(last());
            }
        }
        cur = dir_at(cur.as_raw_fd(), part)?;
    }
    Ok(cur)
}

/// [`dirs_at`] with `create`, for a new note: a folder that exists with the same name in NFC and any case (APFS does not
/// tell them apart) is used under its name on disk, so the index and a rule see the same name before and after a reindex.
/// No folder is made after a listing that broke off.
fn make_dirs(v: &Vault, parts: &[String]) -> io::Result<(OwnedFd, Vec<String>)> {
    let (mut cur, mut disk) = (v.root.try_clone()?, vec![]);
    for part in parts {
        let (list, whole) = v.listed(&cur)?;
        if !whole {
            return Err(io::Error::other("the listing broke off")); // the folder may be there under another spelling
        }
        let same = list.into_iter().filter(|(n, k)| matches!(*k, libc::DT_DIR | libc::DT_UNKNOWN) && fold(n) == fold(part)).map(|(n, _)| n);
        let name = same.min_by_key(|n| nfc(n) != *part).unwrap_or_else(|| part.clone());
        cur = dirs_at(&cur, std::slice::from_ref(&name), true)?;
        disk.push(name);
    }
    Ok((cur, disk))
}

/// A temp file (0600, new) in `dir`, fsynced, renamed over `name`, then the folder fsynced
fn write_at(dir: &OwnedFd, name: &str, bytes: &[u8]) -> io::Result<()> {
    put_at(dir, name, bytes, true)
}

/// [`write_at`]; without `replace`, only if nothing has the name
fn put_at(dir: &OwnedFd, name: &str, bytes: &[u8], replace: bool) -> io::Result<()> {
    let tmp = format!(".tmp-{}-{}", std::process::id(), crate::workspace::approvals::nonce().ok_or(io::ErrorKind::Other)?);
    let fd = open_at(dir.as_raw_fd(), &tmp, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW, 0o600)?;
    let mut out = File::from(fd);
    let unlink = |e: io::Error| {
        if let Ok(t) = cstr(&tmp) {
            // SAFETY: NUL-terminated name, a descriptor we own
            unsafe { libc::unlinkat(dir.as_raw_fd(), t.as_ptr(), 0) };
        }
        e
    };
    out.write_all(bytes).and_then(|_| out.sync_all()).map_err(unlink)?;
    if replace {
        let (from, to) = (cstr(&tmp)?, cstr(name)?);
        // SAFETY: two NUL-terminated names and a descriptor we own
        if unsafe { libc::renameat(dir.as_raw_fd(), from.as_ptr(), dir.as_raw_fd(), to.as_ptr()) } != 0 {
            return Err(unlink(last()));
        }
    } else {
        aside::rename_new(dir, &tmp, name).map_err(unlink)?;
    }
    File::from(dir.try_clone()?).sync_all()
}

/// [`write_at`] for a folder by path (`access.json` in the app data)
pub(crate) fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let fd = open_at(libc::AT_FDCWD, &dir.to_string_lossy(), libc::O_RDONLY | libc::O_DIRECTORY, 0)?;
    write_at(&fd, name, bytes)
}

fn stamp_of(m: &std::fs::Metadata) -> Stamp {
    use std::os::unix::fs::MetadataExt;
    Stamp { mtime: m.mtime(), nsec: m.mtime_nsec(), ino: m.ino(), size: m.size() }
}

fn rev_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().take(16).map(|b| format!("{b:02x}")).collect()
}

struct Parsed {
    title: String,
    tags: Vec<String>,
    body: String,
}

fn scalar(v: &str) -> String {
    let v = v.trim();
    if v.starts_with('"') && let Ok(s) = serde_json::from_str::<String>(v) { s } else { v.to_owned() }
}

/// `---`, `title: "…"`, `tags: ["…"]`, `---`, then the text. Other lines (an `id:`, `access:`) are ignored: they give no rights.
fn parse(text: &str) -> Option<Parsed> {
    let mut lines = text.split_inclusive('\n');
    let mut used = lines.next().filter(|l| l.trim_end() == "---")?.len();
    let (mut title, mut tags, mut closed) = (None, vec![], false);
    for line in lines {
        used += line.len();
        let line = line.trim_end();
        if line == "---" {
            closed = true;
            break;
        }
        match line.split_once(':') {
            Some(("title", v)) => title = Some(scalar(v)),
            Some(("tags", v)) => {
                let v = v.trim();
                tags = serde_json::from_str::<Vec<String>>(v).ok().unwrap_or_else(|| {
                    let inner = v.strip_prefix('[').and_then(|v| v.strip_suffix(']')).unwrap_or("");
                    inner.split(',').map(scalar).filter(|t| !t.is_empty()).collect()
                });
                tags.truncate(MAX_TAGS);
            }
            _ => {}
        }
    }
    let title = title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty() && t.chars().count() <= TITLE_CHARS && !t.chars().any(char::is_control))?;
    closed.then(|| Parsed { title, tags, body: text[used..].to_owned() })
}

/// Whether the header has lines, or a tag list, that [`parse`] does not read: a rewrite of the note drops them
fn more_header(bytes: &[u8]) -> bool {
    let (mut title, mut tags) = (false, false);
    String::from_utf8_lossy(bytes).lines().skip(1).map(str::trim_end).take_while(|l| *l != "---").any(|l| match l.split_once(':') {
        Some(("title", _)) => std::mem::replace(&mut title, true),
        Some(("tags", v)) => std::mem::replace(&mut tags, true) || !(v.trim().starts_with('[') && v.ends_with(']')),
        _ => !l.trim().is_empty(),
    })
}

/// `[[target]]`, `[[target|shown]]`, `[[target#heading]]`: the targets, folded
fn links(body: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = body;
    while let Some(i) = rest.find("[[") {
        let after = &rest[i + 2..];
        let Some(j) = after.find("]]") else { break };
        let target = after[..j].split(['|', '#']).next().unwrap_or("");
        if !target.contains('\n') && !target.trim().is_empty() {
            out.push(fold(target));
        }
        rest = &after[j + 2..];
    }
    out.sort();
    out.dedup();
    out
}

fn compose(title: &str, tags: &[String], body: &str) -> String {
    format!("---\ntitle: {}\ntags: {}\n---\n{body}", serde_json::to_string(title).unwrap_or_default(), serde_json::to_string(tags).unwrap_or_default())
}

/// A folder name is shown to a bot: a known key shape is refused, an ordinary long name is not. It is read with a `/` in
/// front, as in a bot's folder path, so `sk-learn-…` is a folder too (see [`path_looks_secret`]).
fn folder_secret(name: &str) -> bool {
    path_looks_secret(&format!("/{name}"))
}

fn entry(id: &str, dirs: Vec<String>, bytes: &[u8]) -> Option<Entry> {
    let p = parse(std::str::from_utf8(bytes).ok()?)?;
    let folder = dirs.iter().map(|d| nfc(d)).collect::<Vec<_>>().join("/");
    let links = links(&p.body);
    // a name (a title, a tag, a folder) with an invisible character is not shown to a bot either: it was made outside the app
    let odd = |s: &String| s.chars().any(hidden);
    let secret = looks_secret(&p.title) || p.tags.iter().any(|t| looks_secret(t)) || looks_secret(&p.body) || dirs.iter().any(|d| folder_secret(d))
        || odd(&p.title) || p.tags.iter().any(odd) || dirs.iter().any(odd);
    let (terms, words) = context::terms(&p.title, &p.tags, &p.body);
    Some(Entry { summary: Summary { id: id.to_owned(), folder, title: p.title, tags: p.tags, size: bytes.len() as u64, rev: rev_of(bytes) }, stamp: Stamp::default(), terms, words, dirs, links, secret })
}

/// A control character or an invisible or direction-changing one (Unicode Cf, and the line and paragraph separators):
/// two titles that look the same must be the same. This also refuses the zero width joiner, so a family emoji is
/// refused in a title, tag or folder name, and so is the Persian half-space; the text of a note is not checked.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}' | '\u{890}'..='\u{891}' | '\u{8e2}' | '\u{180e}'
            | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
            | '\u{110bd}' | '\u{110cd}' | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e007f}')
}

/// A folder name from the user as NFC parts, or `Invalid`: at most [`MAX_DEPTH`] levels, no empty, hidden or `..` part,
/// no `/`-like, `:`, control or invisible characters
fn folder_parts(folder: &str) -> Result<Vec<String>, VaultError> {
    let folder = nfc(folder);
    let folder = folder.strip_suffix('/').unwrap_or(&folder);
    if folder.is_empty() {
        return Ok(vec![]);
    }
    let parts: Vec<String> = folder.split('/').map(str::to_owned).collect();
    let ok = parts.len() <= MAX_DEPTH
        && parts.iter().all(|p| !p.is_empty() && !p.starts_with('.') && p.chars().count() <= FOLDER_CHARS && !p.chars().any(|c| hidden(c) || matches!(c, '\\' | ':')));
    if ok { Ok(parts) } else { Err(VaultError::Invalid(Field::Folder)) }
}

/// Where `needle` (already folded) is in `body` (NFC), ignoring case: the byte range of the match. The body is lowered
/// once and searched with `str::find`, so a text made to be slow is not slow; where lowering changes a letter's length
/// the range can sit a letter off, which only moves the snippet.
fn find_ci(body: &str, needle: &str) -> Option<(usize, usize)> {
    let lower = body.to_lowercase();
    let at = lower.find(needle).filter(|_| !needle.is_empty())?;
    let (from, len) = (lower[..at].chars().count(), needle.chars().count());
    let byte = |n: usize| body.char_indices().nth(n).map_or(body.len(), |(i, _)| i);
    Some((byte(from), byte(from + len)))
}

/// One line with the words around the match at `at` (a byte range of `body`), with `…` where it was cut
fn snippet(body: &str, at: (usize, usize)) -> String {
    let start = body[..at.0].char_indices().rev().nth(SNIPPET_CHARS - 1).map_or(0, |(i, _)| i);
    let end = body[at.1..].char_indices().nth(SNIPPET_CHARS).map_or(body.len(), |(i, _)| at.1 + i);
    let mut line = body[start..end].split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        line.insert(0, '…');
    }
    if end < body.len() {
        line.push('…');
    }
    line
}

impl Vault {
    /// The vault in `<app_data>/notes` (made 0700 if missing). `notes_root` must be `None` or exactly that path: until L6
    /// passes Security, a config change cannot move the vault (B3), and it must not name another folder of the app data
    /// (`codex-chats`, `transcripts`). It is opened one level at a time like every other path.
    pub fn open(app_data: &Path, notes_root: Option<&Path>) -> Result<Self, VaultError> {
        let vault = Self::bare(app_data, notes_root)?;
        vault.reindex()?;
        Ok(vault)
    }

    /// [`Vault::open`] that reads the folder on its own thread (a full vault takes most of a second): until it has,
    /// [`Vault::ready`] is false, a bot sees no note and nothing can be written (`Indexing`).
    pub fn open_background(app_data: &Path, notes_root: Option<&Path>) -> Result<Arc<Self>, VaultError> {
        let vault = Arc::new(Self::bare(app_data, notes_root)?);
        let reader = vault.clone();
        std::thread::Builder::new()
            .name("vault-index".into())
            .spawn(move || {
                // a failed read is tried again a little later; until one succeeds the vault stays closed
                for wait in [0u64, 1, 5, 30] {
                    std::thread::sleep(std::time::Duration::from_secs(wait));
                    if reader.reindex().is_ok() {
                        break;
                    }
                }
            })
            .map_err(|_| VaultError::Io)?;
        Ok(vault)
    }

    /// Whether the notes have been read once (see [`Vault::open_background`])
    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    /// The folder opened and checked, not read yet
    fn bare(app_data: &Path, notes_root: Option<&Path>) -> Result<Self, VaultError> {
        if notes_root.is_some_and(|p| p != app_data.join("notes")) {
            return Err(VaultError::Unsafe);
        }
        let rel = ["notes".to_owned()];
        std::fs::create_dir_all(app_data).map_err(|_| VaultError::Unsafe)?;
        let app = open_at(libc::AT_FDCWD, &app_data.to_string_lossy(), libc::O_RDONLY | libc::O_DIRECTORY, 0).map_err(|_| VaultError::Unsafe)?;
        let root = dirs_at(&app, &rel, true).map_err(|_| VaultError::Unsafe)?;
        if fstat(&root).map_err(|_| VaultError::Unsafe)?.st_mode & 0o077 != 0 {
            return Err(VaultError::Unsafe);
        }
        Ok(Self { root, index: Mutex::new(Index::default()), gone: Mutex::new(None), limits: Limits { note: NOTE_BYTES, total: VAULT_BYTES, files: MAX_FILES }, ready: AtomicBool::new(false),
            refreshed: Mutex::new(None), refresh_gap: if cfg!(test) { std::time::Duration::ZERO } else { std::time::Duration::from_secs(1) },
            #[cfg(test)]
            walks: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            walk_fails: AtomicBool::new(false),
            #[cfg(test)]
            cut_listing: AtomicBool::new(false),
            #[cfg(test)]
            lost_sync: AtomicBool::new(false),
            #[cfg(test)]
            untyped: AtomicBool::new(false),
            #[cfg(test)]
            saved_before_aside: Mutex::new(None),
            #[cfg(test)]
            after_walk: Mutex::new(None) })
    }

    #[cfg(test)]
    fn with_refresh_gap(mut self, gap: std::time::Duration) -> Self {
        self.refresh_gap = gap;
        self
    }

    #[cfg(test)]
    fn with_limits(mut self, note: u64, total: u64, files: usize) -> Self {
        self.limits = Limits { note, total, files };
        self
    }

    /// Held while the vault is written: the app's lock, and `flock` on `notes/.lock` across apps
    fn hold(&self) -> Result<(std::sync::MutexGuard<'_, Index>, OwnedFd), VaultError> {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let lock = open_at(self.root.as_raw_fd(), ".lock", libc::O_RDWR | libc::O_CREAT | libc::O_NOFOLLOW | libc::O_NONBLOCK, 0o600).map_err(|_| VaultError::Unsafe)?;
        let st = fstat(&lock).map_err(|_| VaultError::Unsafe)?;
        if st.st_mode & libc::S_IFMT != libc::S_IFREG || st.st_uid != uid() {
            return Err(VaultError::Unsafe);
        }
        loop {
            // SAFETY: a descriptor we own; flock touches no memory
            if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } == 0 {
                return Ok((index, lock));
            }
            if last().kind() != io::ErrorKind::Interrupted {
                return Err(VaultError::Unsafe);
            }
        }
    }

    /// Builds the index again from the files (the way to pick up changes made outside this app). A file whose `fstat`
    /// (time, size, inode) is what it was is not read again, so this is cheap when little changed. The files are read
    /// without the write lock; a write that lands meanwhile makes the read start again, and the last try holds the lock.
    pub fn reindex(&self) -> Result<(), VaultError> {
        for attempt in 0..3 {
            let last = attempt == 2;
            let held = if last { Some(self.hold()?) } else { None };
            let (epoch, cache) = match &held {
                Some((index, _)) => (index.epoch, index.notes.clone()),
                None => {
                    let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
                    (index.epoch, index.notes.clone())
                }
            };
            let mut walk = Walk { seen: HashSet::new(), real: HashSet::new(), unopened: false, found: vec![], bytes: 0, truncated: false };
            #[cfg(test)]
            {
                self.walks.fetch_add(1, Ordering::Relaxed);
                if self.walk_fails.load(Ordering::Relaxed) {
                    return Err(VaultError::Io);
                }
            }
            self.walk(&self.root, &mut vec![], &mut walk, &cache).map_err(|_| VaultError::Io)?;
            #[cfg(test)]
            {
                let hook = self.after_walk.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let Some(hook) = hook {
                    hook();
                }
            }
            // an id on two files is not trusted: both are left out
            let mut count: HashMap<&str, usize> = HashMap::new();
            for e in &walk.found {
                *count.entry(e.summary.id.as_str()).or_default() += 1;
            }
            let dup: HashSet<String> = count.into_iter().filter(|(_, n)| *n > 1).map(|(id, _)| id.to_owned()).collect();
            let (mut index, _lock) = match held {
                Some(h) => h,
                None => self.hold()?,
            };
            if index.epoch != epoch {
                continue; // a note was written while the files were read
            }
            let mut next = Index { truncated: walk.truncated, unopened: walk.unopened, epoch, ..Index::default() };
            for e in walk.found.into_iter().filter(|e| !dup.contains(&e.summary.id)) {
                next.total += e.summary.size;
                next.notes.insert(e.summary.id.clone(), e);
            }
            // collected anew, so a full list does not keep room for every id it saw
            next.lacks = walk.real.iter().any(|id| !next.notes.contains_key(id));
            next.linked = walk.seen.iter().any(|id| !walk.real.contains(id) && !next.notes.contains_key(id));
            next.skipped = walk.seen.into_iter().filter(|id| !next.notes.contains_key(id)).collect();
            *index = next;
            self.ready.store(true, Ordering::Release);
            *self.refreshed.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
            return Ok(());
        }
        Err(VaultError::Io)
    }

    /// The index brought up to date with the files, before a list or a context is made from it (a file edited since it
    /// was indexed shows its new title and size). Does nothing until the first read has ended.
    pub fn refresh(&self) {
        if self.ready() {
            let _ = self.reindex();
        }
    }

    /// [`refresh`](Self::refresh), but not again within `refresh_gap` of the last time (a file edited outside the app
    /// reaches a bot's notes at most that late)
    fn refresh_lately(&self) {
        let fresh = self.refreshed.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < self.refresh_gap);
        if !fresh {
            self.refresh(); // a full read stamps `refreshed` itself, so one made by the owner's Refresh counts too
        }
    }

    /// [`names`], with the tests' switches
    fn listed(&self, dir: &OwnedFd) -> io::Result<(Vec<(String, u8)>, bool)> {
        #[allow(unused_mut)]
        let (mut list, mut whole) = names(dir)?;
        #[cfg(test)]
        {
            if self.cut_listing.load(Ordering::Relaxed) {
                (list, whole) = (vec![], false);
            }
            if self.untyped.load(Ordering::Relaxed) {
                list.iter_mut().for_each(|e| e.1 = libc::DT_UNKNOWN);
            }
        }
        Ok((list, whole))
    }

    /// Folders and files in name order, so what a cap leaves out is the same every time. Hidden names, links, other
    /// owners, files with more than one link and files that are not `<id>.md` are skipped.
    fn walk(&self, dir: &OwnedFd, parts: &mut Vec<String>, w: &mut Walk, cache: &HashMap<String, Arc<Entry>>) -> io::Result<()> {
        let (list, whole) = self.listed(dir)?;
        w.unopened |= !whole;
        for (name, kind) in list {
            if name.starts_with('.') {
                continue;
            }
            let kind = if kind == libc::DT_UNKNOWN { kind_at(dir.as_raw_fd(), &name) } else { kind };
            if kind == libc::DT_DIR && let Ok(sub) = dir_at(dir.as_raw_fd(), &name) {
                if parts.len() >= MAX_DEPTH {
                    w.truncated = true; // a folder below the depth limit is not read
                    continue;
                }
                parts.push(name);
                self.walk(&sub, parts, w, cache)?;
                parts.pop();
                continue;
            }
            let id = name.strip_suffix(".md").filter(|id| is_id(id));
            // what may hold notes and was not walked: a folder that could not be opened (one that could be was walked above),
            // an entry whose kind cannot be told, a link that may lead to a folder (whatever it is named)
            let to_file = kind == libc::DT_LNK && links_to_file(dir.as_raw_fd(), &name);
            w.unopened |= matches!(kind, libc::DT_DIR | libc::DT_UNKNOWN) || (kind == libc::DT_LNK && !to_file);
            let Some(id) = id else { continue };
            w.seen.insert(id.to_owned());
            if !to_file {
                w.real.insert(id.to_owned());
            }
            if !matches!(kind, libc::DT_REG | libc::DT_UNKNOWN) {
                continue;
            }
            if w.found.len() >= self.limits.files {
                w.truncated = true;
                return Ok(());
            }
            let Ok(file) = file_at(dir.as_raw_fd(), &name, self.limits.note) else { continue };
            let stamp = file.metadata().map(|m| stamp_of(&m)).unwrap_or_default();
            if stamp != Stamp::default() && let Some(old) = cache.get(id).filter(|o| o.stamp == stamp && o.dirs == *parts) {
                if w.bytes + old.summary.size > self.limits.total {
                    w.truncated = true;
                    continue;
                }
                w.bytes += old.summary.size;
                w.found.push(old.clone());
                continue;
            }
            let mut buf = vec![];
            if file.take(self.limits.note + 1).read_to_end(&mut buf).is_err() || buf.len() as u64 > self.limits.note {
                continue;
            }
            if w.bytes + buf.len() as u64 > self.limits.total {
                w.truncated = true;
                continue;
            }
            if let Some(mut e) = entry(id, parts.clone(), &buf) {
                e.stamp = stamp;
                w.bytes += e.summary.size;
                w.found.push(Arc::new(e));
            }
        }
        Ok(())
    }

    /// Whether the last index stopped at a cap, so some notes on disk are not in it
    pub fn truncated(&self) -> bool {
        self.index.lock().unwrap_or_else(|e| e.into_inner()).truncated
    }

    /// The note's file read again (never trusting the index), parsed, with its `rev` and size
    fn read(&self, e: &Entry) -> Result<(Parsed, String, u64), VaultError> {
        self.read_file(&e.dirs, &e.summary.id)
    }

    fn read_file(&self, dirs: &[String], id: &str) -> Result<(Parsed, String, u64), VaultError> {
        Self::parsed(&self.read_bytes(dirs, id)?)
    }

    fn parsed(bytes: &[u8]) -> Result<(Parsed, String, u64), VaultError> {
        let text = std::str::from_utf8(bytes).map_err(|_| VaultError::Unreadable)?;
        Ok((parse(text).ok_or(VaultError::Unreadable)?, rev_of(bytes), bytes.len() as u64))
    }

    fn read_bytes(&self, dirs: &[String], id: &str) -> Result<Vec<u8>, VaultError> {
        // only a file that is not there is "no such note": one changed since the last read of the folder is still there
        let why = |e: io::Error| if e.kind() == io::ErrorKind::NotFound { VaultError::NotFound } else { VaultError::Unreadable };
        let dir = dirs_at(&self.root, dirs, false).map_err(why)?;
        let mut buf = vec![];
        file_at(dir.as_raw_fd(), &format!("{id}.md"), self.limits.note)
            .and_then(|f| f.take(self.limits.note + 1).read_to_end(&mut buf))
            .map_err(why)?;
        Ok(buf)
    }

    fn note(&self, e: &Entry) -> Result<Note, VaultError> {
        let (p, rev, size) = self.read(e)?;
        Ok(Note { summary: Summary { rev, size, title: p.title, tags: p.tags, ..e.summary.clone() }, body: p.body })
    }

    /// Checks the text, the title and the caps. `skip` is the note being updated (its title and size are not counted).
    fn check(&self, index: &Index, skip: Option<&str>, title: &str, tags: &[String], body: &str, size: u64) -> Result<(), VaultError> {
        // an index cut at a cap or at the depth limit does not hold every note on disk: its total and its titles are not
        // the vault's, so nothing is written until the owner has made room and reindexed
        if !self.ready() {
            return Err(VaultError::Indexing);
        }
        if index.truncated {
            return Err(VaultError::Truncated);
        }
        let bad = |s: &str| s.chars().any(hidden);
        if title.is_empty() || title.chars().count() > TITLE_CHARS || bad(title) {
            return Err(VaultError::Invalid(Field::Title));
        }
        if tags.len() > MAX_TAGS || tags.iter().any(|t| t.trim().is_empty() || t.chars().count() > TAG_CHARS || bad(t)) {
            return Err(VaultError::Invalid(Field::Tags));
        }
        if body.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r')) {
            return Err(VaultError::Invalid(Field::Text));
        }
        if looks_secret(title) {
            return Err(VaultError::SecretDetected(Field::Title));
        }
        if tags.iter().any(|t| looks_secret(t)) {
            return Err(VaultError::SecretDetected(Field::Tags));
        }
        if looks_secret(body) {
            return Err(VaultError::SecretDetected(Field::Text));
        }
        let key = fold(title);
        if index.notes.values().any(|e| Some(e.summary.id.as_str()) != skip && fold(&e.summary.title) == key) {
            return Err(VaultError::DuplicateTitle);
        }
        let old = skip.and_then(|id| index.notes.get(id)).map_or(0, |e| e.summary.size);
        if size > self.limits.note || index.total - old + size > self.limits.total || (skip.is_none() && index.notes.len() >= self.limits.files) {
            return Err(VaultError::TooBig);
        }
        Ok(())
    }

    /// A new note in `folder` (made if missing). No bot can see it until the owner adds a rule.
    pub fn create(&self, folder: &str, title: &str, tags: &[String], body: &str) -> Result<Summary, VaultError> {
        self.look_again(|| self.create_new(folder, title, tags, body))
    }

    fn create_new(&self, folder: &str, title: &str, tags: &[String], body: &str) -> Result<Summary, VaultError> {
        let parts = folder_parts(folder)?;
        if parts.iter().any(|p| folder_secret(p)) {
            return Err(VaultError::SecretDetected(Field::Folder));
        }
        let (mut index, _lock) = self.hold()?;
        let (title, text) = (title.trim(), compose(title.trim(), tags, body));
        self.check(&index, None, title, tags, body, text.len() as u64)?;
        let id = format!("n_{}", crate::workspace::approvals::nonce().ok_or(VaultError::Io)?);
        let (dir, parts) = make_dirs(self, &parts).map_err(|_| VaultError::Unsafe)?;
        write_at(&dir, &format!("{id}.md"), text.as_bytes()).map_err(|_| VaultError::Io)?;
        let e = entry(&id, parts, text.as_bytes()).ok_or(VaultError::Io)?;
        let summary = e.summary.clone();
        index.total += summary.size;
        index.epoch += 1;
        index.notes.insert(id, Arc::new(e));
        Ok(summary)
    }

    /// Replaces a note's title, tags and text; `base_rev` must be the `rev` it was read at
    pub fn update(&self, id: &str, base_rev: &str, title: &str, tags: &[String], body: &str) -> Result<Summary, VaultError> {
        self.look_again(|| self.update_listed(id, base_rev, title, tags, body))
    }

    fn update_listed(&self, id: &str, base_rev: &str, title: &str, tags: &[String], body: &str) -> Result<Summary, VaultError> {
        let (mut index, _lock) = self.hold()?;
        let old = index.notes.get(id).ok_or_else(|| Self::missing(&index, id))?;
        if self.read(old)?.1 != base_rev {
            return Err(VaultError::Conflict);
        }
        let (dirs, old_size) = (old.dirs.clone(), old.summary.size);
        let (title, text) = (title.trim(), compose(title.trim(), tags, body));
        self.check(&index, Some(id), title, tags, body, text.len() as u64)?;
        let dir = dirs_at(&self.root, &dirs, false).map_err(|_| VaultError::Unsafe)?;
        write_at(&dir, &format!("{id}.md"), text.as_bytes()).map_err(|_| VaultError::Io)?;
        let e = entry(id, dirs, text.as_bytes()).ok_or(VaultError::Io)?;
        let summary = e.summary.clone();
        index.total = index.total - old_size + summary.size;
        index.epoch += 1;
        index.notes.insert(id.to_owned(), Arc::new(e));
        Ok(summary)
    }

    /// Removes a note: its file is unlinked, and its bytes are kept in memory for [`Vault::restore`] (the last delete
    /// only: the screen offers no older one). Allowed on a cut index: it makes room.
    pub fn delete(&self, id: &str) -> Result<Summary, VaultError> {
        self.look_again(|| self.delete_listed(id))
    }

    fn delete_listed(&self, id: &str) -> Result<Summary, VaultError> {
        let (mut index, _lock) = self.hold()?;
        let e = index.notes.get(id).ok_or_else(|| Self::missing(&index, id))?;
        let bytes = self.read_bytes(&e.dirs, id)?;
        let (p, rev, size) = Self::parsed(&bytes)?;
        let note = Summary { rev, size, title: p.title, tags: p.tags, ..e.summary.clone() };
        let (dirs, indexed) = (e.dirs.clone(), e.summary.size);
        let next = format!("n_{}", crate::workspace::approvals::nonce().ok_or(VaultError::Io)?);
        let dir = dirs_at(&self.root, &dirs, false).map_err(|_| VaultError::Unsafe)?;
        let name = cstr(&format!("{id}.md")).map_err(|_| VaultError::Io)?;
        // SAFETY: a NUL-terminated name and a descriptor we own
        if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) } != 0 {
            return Err(VaultError::Io);
        }
        if let Ok(d) = dir.try_clone() {
            let _ = File::from(d).sync_all();
        }
        index.total = index.total.saturating_sub(indexed);
        // a reindex that read the file before it went must not bring it back
        index.epoch += 1;
        index.notes.remove(id);
        *self.gone.lock().unwrap_or_else(|e| e.into_inner()) = Some(Gone { id: id.to_owned(), next, dirs, bytes });
        Ok(note)
    }

    /// The id [`Vault::restore`] of `id` will give; `None` when it has nothing to put back
    pub fn restore_id(&self, id: &str) -> Option<String> {
        self.gone.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|g| g.id == id).map(|g| g.next.clone())
    }

    /// The Undo of the delete of `id`: the same bytes in the same folder, under a new id (shared with nobody). The text is
    /// not checked again: it was on disk already, and nothing from the screen is written. What looks like a secret is
    /// marked again, so no bot is given it. Neither a cap nor a cut index stops it: this puts back the one note that was
    /// just there, so the vault goes over by that note at most (the next read then cuts the index). A failed try keeps the
    /// bytes for the next.
    pub fn restore(&self, id: &str) -> Result<Summary, VaultError> {
        self.put_back(id, false)
    }

    /// [`Vault::restore`] under the old id, for a delete that left everything said about that id in place. A file with that
    /// id that is not this note, in any folder the list has seen, refuses it: nothing is written over.
    pub fn restore_as_before(&self, id: &str) -> Result<Summary, VaultError> {
        self.refresh(); // a file put back by hand since the last read
        self.put_back(id, true)
    }

    fn put_back(&self, id: &str, as_before: bool) -> Result<Summary, VaultError> {
        let (mut index, _lock) = self.hold()?;
        let mut gone = self.gone.lock().unwrap_or_else(|e| e.into_inner());
        let g = gone.as_ref().filter(|g| g.id == id).ok_or(VaultError::NotFound)?;
        let back = if as_before { &g.id } else { &g.next };
        // an earlier try wrote the file and then failed, and a reindex has since read it (a new id is nobody else's)
        if !as_before && let Some(found) = index.notes.get(back) {
            let summary = found.summary.clone();
            *gone = None;
            return Ok(summary);
        }
        let parts: Vec<String> = g.dirs.iter().map(|d| nfc(d)).collect();
        let (dir, disk) = make_dirs(self, &parts).map_err(|_| VaultError::Unsafe)?;
        let e = entry(back, disk.clone(), &g.bytes).ok_or(VaultError::Io)?;
        // under the old id a file may be there already: only one with these very bytes (an earlier try's) is taken
        let written = as_before
            && match self.read_bytes(&disk, back) {
                Ok(there) if there == g.bytes && !index.skipped.contains(back) => true,
                Err(VaultError::NotFound) if !index.notes.contains_key(back) && !index.skipped.contains(back) => false,
                _ => return Err(VaultError::Conflict),
            };
        if !written {
            write_at(&dir, &format!("{back}.md"), &g.bytes).map_err(|_| VaultError::Io)?;
        }
        let summary = e.summary.clone();
        if let Some(old) = index.notes.insert(back.clone(), Arc::new(e)) {
            index.total = index.total.saturating_sub(old.summary.size);
        }
        index.total += summary.size;
        index.epoch += 1;
        *gone = None;
        Ok(summary)
    }

    /// The list may be behind the files (a note moved, or the owner fixed what an answer asked for), so before a note is
    /// said to be deleted or out of use the folder is read again and `ask` asked once more. `ask` takes the locks itself
    /// and has changed no note when it gives one of these answers.
    fn look_again<T>(&self, ask: impl Fn() -> Result<T, VaultError>) -> Result<T, VaultError> {
        match ask() {
            Err(VaultError::NotFound | VaultError::Truncated | VaultError::Unreadable | VaultError::Unsafe) => {
                self.refresh();
                ask()
            }
            answer => answer,
        }
    }

    /// Why an id is not in the index: its file may have been left out, so it is only said to be deleted if no file for
    /// it can be there
    fn missing(index: &Index, id: &str) -> VaultError {
        if index.truncated {
            VaultError::Truncated
        } else if index.skipped.contains(id) {
            VaultError::Unreadable
        } else if index.unopened {
            VaultError::Unsafe
        } else {
            VaultError::NotFound
        }
    }

    /// Whether the last read could not see into something, so the list may lack notes that are there
    pub fn unread(&self) -> bool {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        index.unopened || index.lacks
    }

    /// Whether the last read saw a note that is only a link, which is never opened
    pub fn linked(&self) -> bool {
        self.index.lock().unwrap_or_else(|e| e.into_inner()).linked
    }

    /// Whether a note is not in the list though its file may be there, so who may see it cannot be checked
    pub fn unlisted(&self, id: &str) -> bool {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        !self.ready() || (!index.notes.contains_key(id) && index.may_hold(id))
    }

    /// One note's line, for the owner
    pub fn owner_summary(&self, id: &str) -> Result<Summary, VaultError> {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        index.notes.get(id).map(|e| e.summary.clone()).ok_or_else(|| Self::missing(&index, id))
    }

    /// The notes whose title, tags or text look like a secret (B4): no bot is given one, whatever the rules say. The
    /// owner's screen says so, so a note is not shown as "seen" by a bot that never gets it.
    pub fn secret_ids(&self) -> HashSet<String> {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        index.notes.values().filter(|e| e.secret).map(|e| e.summary.id.clone()).collect()
    }

    /// Every note with the folders as they are on disk, in the owner's list order
    fn listing(&self) -> Vec<(Summary, Vec<String>)> {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let mut all: Vec<(Summary, Vec<String>)> = index.notes.values().map(|e| (e.summary.clone(), e.dirs.clone())).collect();
        all.sort_by(|a, b| a.0.folder.cmp(&b.0.folder).then(fold(&a.0.title).cmp(&fold(&b.0.title))).then(a.0.id.cmp(&b.0.id)));
        all
    }

    /// The owner's search: titles first (the whole title, then its start, then inside it), then tags, then the text.
    /// Up to [`HITS`] notes. The text of each is read from its file now, off the index lock; a note that changed on disk
    /// since the index is read as it is. A query is cut at [`QUERY_CHARS`] letters.
    pub fn owner_search(&self, query: &str) -> Vec<Hit> {
        let q = fold(&query.chars().take(QUERY_CHARS).collect::<String>());
        if q.is_empty() {
            return vec![];
        }
        let mut hits: Vec<(u8, Hit)> = vec![];
        let mut rest = vec![];
        for (s, dirs) in self.listing() {
            let (title, tags) = (fold(&s.title), s.tags.iter().any(|t| fold(t).contains(&q)));
            let rank = if title == q { Some(0) } else if title.starts_with(&q) { Some(1) } else if title.contains(&q) { Some(2) } else if tags { Some(3) } else { None };
            match rank {
                Some(r) => hits.push((r, Hit { note: s, snippet: String::new() })),
                None => rest.push((s, dirs)),
            }
        }
        hits.sort_by_key(|(r, _)| *r);
        hits.truncate(HITS);
        for (s, dirs) in rest {
            if hits.len() >= HITS {
                break;
            }
            let Ok((p, ..)) = self.read_file(&dirs, &s.id) else { continue };
            let body = nfc(&p.body);
            if let Some(at) = find_ci(&body, &q) {
                hits.push((4, Hit { snippet: snippet(&body, at), note: s }));
            }
        }
        hits.into_iter().map(|(_, h)| h).collect()
    }

    /// The owner's view of what points at `id`: the notes with a `[[link]]` to its title, and (apart) the notes that
    /// write the title without one. Neither is limited by who a bot may see. Nothing when two notes have the title
    /// (a link to it is ambiguous), or when the title is under three letters (it would match everything).
    pub fn owner_backlinks(&self, id: &str) -> Result<Backlinks, VaultError> {
        let (key, others) = {
            let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
            let target = index.notes.get(id).ok_or(VaultError::NotFound)?;
            let key = fold(&target.summary.title);
            if index.notes.values().filter(|e| fold(&e.summary.title) == key).count() != 1 {
                return Ok(Backlinks { linked: vec![], mentions: vec![] });
            }
            let mut others: Vec<(Summary, Vec<String>, bool)> =
                index.notes.values().filter(|e| e.summary.id != id).map(|e| (e.summary.clone(), e.dirs.clone(), e.links.contains(&key))).collect();
            others.sort_by(|a, b| a.0.id.cmp(&b.0.id));
            (key, others)
        };
        let (mut linked, mut mentions) = (vec![], vec![]);
        let long = key.chars().count() >= 3;
        for (s, dirs, links) in others {
            if (!links && !long) || (linked.len() >= HITS && mentions.len() >= HITS) {
                continue;
            }
            let Ok((p, ..)) = self.read_file(&dirs, &s.id) else { continue };
            let body = nfc(&p.body);
            if links {
                if linked.len() < HITS {
                    let at = find_ci(&body, &format!("[[{key}")).unwrap_or((0, 0));
                    linked.push(Hit { snippet: snippet(&body, at), note: s });
                }
            } else if mentions.len() < HITS && let Some(at) = find_ci(&body, &key) {
                mentions.push(Hit { snippet: snippet(&body, at), note: s });
            }
        }
        Ok(Backlinks { linked, mentions })
    }

    fn sees(access: &Access, bot: &Bot, e: &Entry) -> bool {
        !e.secret && access.visible(bot, &NoteRef { id: &e.summary.id, folder: &e.summary.folder })
    }

    /// S18 L4 (B11): the first of `ids` (by id) that `bot` may not see now: a note it is not shown by the rules, the chat's
    /// narrowing or the engine ceiling, or one marked secret. A note that is gone is no reason, unless the ceiling kept `bot`
    /// out of it. A cut index cannot tell a gone note from one it left out, so there every missing note is hidden; a vault
    /// that has not read its folder yet hides all of them.
    pub fn first_hidden(&self, access: &Access, bot: &Bot, ids: &std::collections::BTreeSet<String>) -> Option<String> {
        if !self.ready() {
            return ids.iter().next().cloned();
        }
        self.refresh();
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        ids.iter()
            .find(|id| match index.notes.get(*id) {
                Some(e) => !Self::sees(access, bot, e),
                None => index.may_hold(id) || access.engines.get(*id).is_some_and(|e| !e.iter().any(|x| x == bot.engine)),
            })
            .cloned()
    }

    /// The owner's own list: every note. A file edited outside the app shows within `refresh_gap`, or at once on Refresh.
    pub fn owner_list(&self) -> Vec<Summary> {
        self.refresh_lately();
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let mut all: Vec<Summary> = index.notes.values().map(|e| e.summary.clone()).collect();
        // the folded title is made once per note, not on every comparison (10k notes: ~270k folds otherwise)
        all.sort_by_cached_key(|s| (s.folder.clone(), fold(&s.title), s.id.clone()));
        all
    }

    pub fn owner_get(&self, id: &str) -> Result<Note, VaultError> {
        self.look_again(|| {
            let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
            self.note(index.notes.get(id).ok_or_else(|| Self::missing(&index, id))?)
        })
    }

    /// When the indexed file of note `id` last changed, to read the newest first (S34)
    pub(crate) fn changed(&self, id: &str) -> (i64, i64) {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        index.notes.get(id).map_or((0, 0), |e| (e.stamp.mtime, e.stamp.nsec))
    }

    /// The notes `bot` may see. A bot that may see none gets an empty list.
    pub fn list(&self, access: &Access, bot: &Bot) -> Vec<Summary> {
        self.refresh();
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let mut all: Vec<Summary> = index.notes.values().filter(|e| Self::sees(access, bot, e)).map(|e| e.summary.clone()).collect();
        // the folded title is made once per note, not on every comparison (10k notes: ~270k folds otherwise)
        all.sort_by_cached_key(|s| (s.folder.clone(), fold(&s.title), s.id.clone()));
        all
    }

    /// One note, if `bot` may see it. A note it may not see is `NotFound`, like one that does not exist.
    pub fn get(&self, access: &Access, bot: &Bot, id: &str) -> Result<Note, VaultError> {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let e = index.notes.get(id).filter(|e| Self::sees(access, bot, e)).ok_or(VaultError::NotFound)?;
        // the file may have changed since the index: the text read now is scanned again before it is returned (B4)
        // a bot is told the same whatever is wrong with the file
        let note = self.note(e).map_err(|_| VaultError::NotFound)?;
        let s = &note.summary;
        if looks_secret(&s.title) || s.tags.iter().any(|t| looks_secret(t)) || looks_secret(&note.body) {
            return Err(VaultError::NotFound);
        }
        Ok(note)
    }

    /// `[[title]]` among the notes `bot` may see, by title (never by a path on disk). Two notes with the title is
    /// `Ambiguous` and neither is followed. A note it may not see is not counted, so a hidden twin cannot be detected.
    pub fn resolve_link(&self, access: &Access, bot: &Bot, text: &str) -> Link {
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        Self::resolve(&index, access, bot, &fold(text))
    }

    fn resolve(index: &Index, access: &Access, bot: &Bot, key: &str) -> Link {
        let mut hits = index.notes.values().filter(|e| Self::sees(access, bot, e) && fold(&e.summary.title) == key);
        match (hits.next(), hits.next()) {
            (Some(e), None) => Link::Found(e.summary.id.clone()),
            (Some(_), Some(_)) => Link::Ambiguous,
            _ => Link::Missing,
        }
    }

    /// The notes `bot` may see that link to `id`; nothing if it may not see `id` itself. Computed after `visible()`:
    /// a note it may not see never counts, and its name and number never show.
    pub fn backlinks(&self, access: &Access, bot: &Bot, id: &str) -> Vec<Summary> {
        self.refresh();
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let Some(target) = index.notes.get(id).filter(|e| Self::sees(access, bot, e)) else { return vec![] };
        let key = fold(&target.summary.title);
        if Self::resolve(&index, access, bot, &key) != Link::Found(id.to_owned()) {
            return vec![];
        }
        let mut out: Vec<Summary> = index.notes.values().filter(|e| e.summary.id != id && Self::sees(access, bot, e) && e.links.contains(&key)).map(|e| e.summary.clone()).collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }
}

#[cfg(test)]
mod tests;
