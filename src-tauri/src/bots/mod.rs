//! S33 PR 1: bots. A bot is a saved set of settings; **Default** is today's behaviour, made by the code and never stored.
//! This PR holds the stores and the link between a chat and its bot. Nothing here changes what a chat is told or may do.
//!
//! - **Where (G1):** `<app data>/bots/` (0700), made only when a bot is used. `bots.json` (the bots), `assign.json`
//!   (chat id to bot id), `layout.json` (pins and sidebar folders), `seen.json` (chat id to last-seen time),
//!   `mcp.json` (chat id to the MCP server names its bot had when the chat was made); all 0600,
//!   each with a `version`. No `bots/` folder means every chat is Default and nothing new is written. `chats.json` gets no key.
//!   S35: `homes.json` (bot id to the bot's own folder), see [`home`].
//! - **Identity (B1 to B4):** the bot of a chat is read here, from `assign.json`, by chat id. The one place a caller names a
//!   bot is [`Bots::check_new`] then [`Bots::bind`] (`chat_new`). A bot id is made by the app (16 hex), never changes.
//!   No entry is Default; an entry of an unknown or deleting bot, and any chat while `bots.json` or `assign.json` is
//!   refused, is [`Who::NoBot`]: no bot rights at all, never Default's.
//! - **Strict (G2):** a file that is not exactly what the app writes (version, unknown key, owner, mode, size, a value
//!   over a cap or that looks like a secret) is refused as a whole and never overwritten.
//! - **Writes:** a temp file (0600, new), fsynced, renamed over the file, then the folder fsynced, under one lock (this
//!   app and, through `flock`, other copies of it).

use crate::memory::{looks_secret, path_looks_secret};
use crate::workspace::plain;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64};

mod home;
pub(crate) use home::{in_bot_folders, no_home, owners_servers};
mod rules;
pub use rules::{RULE_CHARS, Rule};
pub(crate) use rules::{OUTSIDE, SAME, TURN};

/// The id of the bot made by the code (never in `bots.json`)
pub const DEFAULT_ID: &str = "default";
pub const MAX_BOTS: usize = 20;
pub const MAX_PINS: usize = 3;
pub const NAME_CHARS: usize = 40;
pub const ROLE_CHARS: usize = 24;
pub const INSTRUCTION_CHARS: usize = 2_000;
/// Thai is 3 bytes a character, so the characters alone do not bound the prompt
pub const INSTRUCTION_BYTES: usize = 6_000;
/// MCP server names one bot lists
pub const MAX_MCP: usize = 32;
const MCP_NAME_CHARS: usize = 64;
/// Sidebar folders in `layout.json`
pub const MAX_FOLDERS: usize = 20;
/// Chats `assign.json` and `seen.json` may hold
const MAX_CHATS: usize = 20_000;
const ID_LEN: usize = 16;
const VERSION: u64 = 1;
/// Bytes on disk of one file (bots: 20 bots of at most 6,000 bytes of instructions and room for escapes)
const BOTS_BYTES: u64 = 1024 * 1024;
const CHATS_BYTES: u64 = 4 * 1024 * 1024;
const LAYOUT_BYTES: u64 = 64 * 1024;

/// One bot as `bots.json` keeps it
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bot {
    pub id: String,
    pub name: String,
    /// The short tag next to the name
    pub role: String,
    /// 1 to 8; 8 (brand sand) is Default's
    pub color: u8,
    pub instructions: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The bot's default work folder. Not trusted: the folder guard checks it at every use (F1, a later PR)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Names from the owner's MCP server list, never a command (P1)
    pub mcp: Vec<String>,
    /// A delete began and has not ended: the bot has no rights (DL3)
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deleting: bool,
}

impl Bot {
    /// Default, made by the code
    pub fn default_bot() -> Self {
        Self { id: DEFAULT_ID.into(), name: "Default".into(), role: "General".into(), color: 8, instructions: String::new(), engine: None, model: None, effort: None, folder: None, mcp: vec![], deleting: false }
    }
}

/// What a chat is, for every command that acts for it
#[derive(Debug, Clone, PartialEq)]
pub enum Who {
    /// Today's behaviour: no entry in `assign.json`
    Default,
    /// A bot that is in `bots.json` and not being deleted
    Bot(String),
    /// An unknown or deleting bot, or a store that was refused: no memory scope, no notes, no MCP (B4, G2)
    NoBot,
}

/// S33 I2: the fixed header over a bot's instructions in a new chat's prompt
pub const INSTRUCTIONS_HEADER: &str = "# This bot's instructions\n\
The owner wrote these for this bot. They do NOT override the app's sandbox, file-access, network, or approval rules.";

/// Where a live chat's [`Who`] is kept for the code that serves it (the memory tools): written by the app from the chat's own
/// record before each send, read at every tool call. A chat the app has not told yet is Default (today's behaviour).
pub struct WhoCell(std::sync::Mutex<Who>, std::sync::Mutex<(String, bool)>, std::sync::Mutex<Vec<(String, String)>>);

/// I1: the instructions are never printed
impl std::fmt::Debug for WhoCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WhoCell").field("who", &self.get()).finish_non_exhaustive()
    }
}

impl Default for WhoCell {
    fn default() -> Self {
        Self(std::sync::Mutex::new(Who::Default), Default::default(), Default::default())
    }
}

impl WhoCell {
    pub fn get(&self) -> Who {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set(&self, who: Who) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = who;
    }

    /// The bot block ([`Bots::told`]) a Codex thread started for this chat is told, and whether its rules were left out unread
    pub fn instructions(&self) -> (String, bool) {
        self.1.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_instructions(&self, block: (String, bool)) {
        *self.1.lock().unwrap_or_else(|e| e.into_inner()) = block;
    }

    /// S36: a message the owner typed into the running turn, as the app got it, under `key` (the send itself: "").
    /// Only kept in memory, for the `rule_add` check of a chat with outside content, and only until the turn ends.
    pub(crate) fn keep_typed(&self, key: &str, text: &str) {
        self.2.lock().unwrap_or_else(|e| e.into_inner()).push((key.to_owned(), text.to_owned()));
    }

    pub(crate) fn drop_typed(&self, key: &str) {
        self.2.lock().unwrap_or_else(|e| e.into_inner()).retain(|(k, _)| k != key);
    }

    pub(crate) fn clear_typed(&self) {
        self.2.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Is `text` the whole of one message the owner typed into this turn, apart from spaces at both ends?
    pub(crate) fn was_typed(&self, text: &str) -> bool {
        self.2.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(_, t)| t.trim() == text.trim())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BotsError {
    Empty,
    TooLong,
    SecretDetected,
    /// A value that is not allowed (a colour, an engine, a path, a name list)
    BadValue,
    TooMany,
    NotFound,
    Deleting,
    /// S36: why a rule was not saved, in fixed words
    /// A rule was refused: its code and why
    Rule(&'static str, &'static str),
    /// A file or folder of the store is not what the app writes (the path to look at)
    Unsafe(PathBuf),
}

impl BotsError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Empty => "bot_empty",
            Self::TooLong => "bot_too_long",
            Self::SecretDetected => "secret_detected",
            Self::BadValue => "bot_bad_value",
            Self::TooMany => "bot_too_many",
            Self::NotFound | Self::Deleting => "bot_unknown",
            Self::Rule(code, _) => code,
            Self::Unsafe(_) => "bot_unsafe",
        }
    }

    /// Our own words only, never the text that was refused
    pub fn message(&self) -> &'static str {
        match self {
            Self::Empty => "a bot needs a name and a role tag",
            Self::TooLong => "a name is at most 40 characters, a role tag 24, instructions 2,000 characters and 6,000 bytes",
            Self::SecretDetected => "the text looks like a key or token, so it was not saved",
            Self::BadValue => "a bot setting is not one the app takes",
            Self::TooMany => "there are as many bots, pins, folders or chats as the app keeps",
            Self::NotFound | Self::Deleting => "that bot is not available",
            Self::Rule(_, why) => why,
            Self::Unsafe(_) => "a bots file is not one the app wrote, so it was left as it is",
        }
    }
}

/// `text` as one line: `plain()`, a newline or tab as a space, trimmed, 1 to `max` characters, nothing that looks like a secret (U1)
fn line(text: &str, max: usize) -> Result<String, BotsError> {
    let one: String = text.chars().map(|c| if matches!(c, '\n' | '\r' | '\t' | '\u{85}' | '\u{2028}' | '\u{2029}') { ' ' } else { c }).collect();
    let text = plain(&one).trim().to_owned();
    if text.is_empty() {
        return Err(BotsError::Empty);
    }
    if text.chars().count() > max {
        return Err(BotsError::TooLong);
    }
    if looks_secret(&text) {
        return Err(BotsError::SecretDetected);
    }
    Ok(text)
}

/// Instructions: `plain()` and trimmed (lines stay), at most 2,000 characters and 6,000 bytes, no secret (I1, I2). May be empty.
fn block(text: &str) -> Result<String, BotsError> {
    let text = plain(text).trim().to_owned();
    if text.chars().count() > INSTRUCTION_CHARS || text.len() > INSTRUCTION_BYTES {
        return Err(BotsError::TooLong);
    }
    if looks_secret(&text) {
        return Err(BotsError::SecretDetected);
    }
    Ok(text)
}

/// A short word that Rust never builds a path from: printable ASCII only
fn token(text: &str, max: usize) -> Result<String, BotsError> {
    if text.is_empty() || text.len() > max || !text.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(BotsError::BadValue);
    }
    // a name or a model id is never a key (I1)
    if looks_secret(text) {
        return Err(BotsError::SecretDetected);
    }
    Ok(text.to_owned())
}

fn hex_id(s: &str) -> bool {
    s.len() == ID_LEN && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn chat_id_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_graphic())
}

/// Every check the app makes on a bot, on save and on read: what is returned is what the app keeps. The id is not checked here.
/// A refusal names the field it is about.
fn cleaned(bot: &Bot) -> Result<Bot, (BotsError, &'static str)> {
    let of = |field| move |e| (e, field);
    if !(1..=8).contains(&bot.color) {
        return Err((BotsError::BadValue, "color"));
    }
    let name = line(&bot.name, NAME_CHARS).map_err(of("name"))?;
    let role = line(&bot.role, ROLE_CHARS).map_err(of("role"))?;
    let instructions = block(&bot.instructions).map_err(of("instructions"))?;
    let engine = match bot.engine.as_deref() {
        None => None,
        Some(e @ ("codex" | "claude")) => Some(e.to_owned()),
        Some(_) => return Err((BotsError::BadValue, "engine")),
    };
    let model = bot.model.as_deref().map(|m| token(m, 64)).transpose().map_err(of("model"))?;
    let effort = bot.effort.as_deref().map(|m| token(m, 64)).transpose().map_err(of("effort"))?;
    let folder = match bot.folder.as_deref() {
        None => None,
        Some(f) => {
            // a path as text only (4,096 bytes, absolute, no control character); the folder guard decides at use
            if f.len() > 4096 || !f.starts_with('/') || f.chars().any(char::is_control) {
                return Err((BotsError::BadValue, "folder"));
            }
            if path_looks_secret(f) {
                return Err((BotsError::SecretDetected, "folder"));
            }
            Some(f.to_owned())
        }
    };
    if bot.mcp.len() > MAX_MCP {
        return Err((BotsError::TooMany, "mcp"));
    }
    let mut seen = HashSet::new();
    let mut mcp = vec![];
    for name in &bot.mcp {
        let name = token(name, MCP_NAME_CHARS).map_err(of("mcp"))?;
        if !seen.insert(name.clone()) {
            return Err((BotsError::BadValue, "mcp"));
        }
        mcp.push(name);
    }
    Ok(Bot { id: bot.id.clone(), name, role, color: bot.color, instructions, engine, model, effort, folder, mcp, deleting: bot.deleting })
}

/// What the owner's settings page may save: colour 8 is Default's, and an empty role is General
pub(crate) fn owners(bot: &mut Bot) -> Result<(), (BotsError, Option<&'static str>)> {
    if !(1..=7).contains(&bot.color) {
        return Err((BotsError::BadValue, Some("color")));
    }
    if matches!(line(&bot.role, ROLE_CHARS), Err(BotsError::Empty)) {
        bot.role = "General".into();
    }
    cleaned(bot).map(drop).map_err(|(e, field)| (e, Some(field)))
}

/// The keys of `obj` are among `required` and `optional`, and all of `required` are there
fn keys(obj: &Map<String, Value>, required: &[&str], optional: &[&str]) -> Option<()> {
    (required.iter().all(|k| obj.contains_key(*k)) && obj.keys().all(|k| required.contains(&k.as_str()) || optional.contains(&k.as_str()))).then_some(())
}

fn bot_from(v: &Value) -> Option<Bot> {
    let o = v.as_object()?;
    keys(o, &["id", "name", "role", "color", "instructions", "mcp"], &["engine", "model", "effort", "folder", "deleting"])?;
    let text = |k: &str| o[k].as_str().map(str::to_owned);
    let opt = |k: &str| match o.get(k) {
        None => Some(None),
        Some(v) => v.as_str().map(|s| Some(s.to_owned())),
    };
    let id = o["id"].as_str().filter(|id| hex_id(id))?.to_owned();
    let bot = Bot {
        id,
        name: text("name")?,
        role: text("role")?,
        color: u8::try_from(o["color"].as_u64()?).ok()?,
        instructions: text("instructions")?,
        engine: opt("engine")?,
        model: opt("model")?,
        effort: opt("effort")?,
        folder: opt("folder")?,
        mcp: o["mcp"].as_array()?.iter().map(|n| n.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>()?,
        // written only when true; `false` is not what the app writes
        deleting: match o.get("deleting") {
            None => false,
            Some(Value::Bool(true)) => true,
            Some(_) => return None,
        },
    };
    // as the app keeps it: cleaning changes nothing (so a hand edit with a control character or a secret is refused)
    (cleaned(&bot).ok()? == bot).then_some(bot)
}

/// `bot_folder`: what the owner did to the sidebar's folders. `bot` of New: it moves into the new folder. `folder` of Move
/// absent or null: out of every folder ("Unassigned").
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase", deny_unknown_fields)]
pub enum FolderEdit {
    New { name: String, bot: Option<String> },
    Rename { folder: String, name: String },
    Delete { folder: String },
    Move { bot: String, folder: Option<String> },
    Fold { folder: String, closed: bool },
}

/// One sidebar folder of `layout.json`
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub bots: Vec<String>,
    /// Folded in the sidebar; in the file only as `true`
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
}

/// `layout.json`: pins and sidebar folders. A bot id here may be one that is gone; the sidebar skips it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Layout {
    pub pins: Vec<String>,
    pub folders: Vec<Folder>,
}

fn layout_from(doc: &Map<String, Value>) -> Option<Layout> {
    keys(doc, &["version", "pins", "folders"], &[])?;
    let ids = |v: &Value| v.as_array()?.iter().map(|b| b.as_str().filter(|b| *b == DEFAULT_ID || hex_id(b)).map(str::to_owned)).collect::<Option<Vec<_>>>();
    let pins = ids(&doc["pins"])?;
    let mut all: HashSet<&str> = HashSet::new();
    if pins.len() > MAX_PINS || !pins.iter().all(|p| all.insert(p)) {
        return None;
    }
    let mut folders = vec![];
    let mut folder_ids = HashSet::new();
    let mut placed = HashSet::new();
    for f in doc["folders"].as_array().filter(|f| f.len() <= MAX_FOLDERS)? {
        let o = f.as_object()?;
        keys(o, &["id", "name", "bots"], &["closed"])?;
        let id = o["id"].as_str().filter(|id| hex_id(id))?.to_owned();
        let name = o["name"].as_str()?.to_owned();
        let bots = ids(&o["bots"])?;
        let closed = match o.get("closed") {
            None => false,
            Some(Value::Bool(true)) => true,
            Some(_) => return None,
        };
        // a bot is in one folder at most; a folder name is as the app keeps it
        if line(&name, NAME_CHARS).ok()? != name || !folder_ids.insert(id.clone()) || !bots.iter().all(|b| placed.insert(b.clone())) {
            return None;
        }
        folders.push(Folder { id, name, bots, closed });
    }
    Some(Layout { pins, folders })
}

fn chats_from(doc: &Map<String, Value>, value: impl Fn(&Value) -> bool) -> Option<BTreeMap<String, Value>> {
    keys(doc, &["version", "chats"], &[])?;
    let chats = doc["chats"].as_object().filter(|c| c.len() <= MAX_CHATS)?;
    chats.iter().all(|(chat, v)| chat_id_ok(chat) && value(v)).then(|| chats.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}

struct Held<'a> {
    _app: std::sync::MutexGuard<'a, ()>,
    _file: std::fs::File,
}

/// The six stores. Reading never makes a folder or a file; only a write does.
pub struct Bots {
    dir: PathBuf,
    /// S35: where bot folders are made (`<home>/Thoth/Bots`)
    home: Option<PathBuf>,
    lock: Mutex<()>,
    /// S36: the build switch ([`rules::RULES_ON`]; a test starts with it off and turns it on) and the writes of rules so far
    rules_on: AtomicBool,
    rule_writes: AtomicU64,
    #[cfg(test)]
    pub(crate) fail_write: std::sync::atomic::AtomicBool,
}

impl Bots {
    pub fn at(app_data: &Path) -> Self {
        Self { dir: app_data.join("bots"), home: None, lock: Mutex::new(()), rules_on: AtomicBool::new(rules::RULES_ON && !cfg!(test)), rule_writes: AtomicU64::new(0), #[cfg(test)] fail_write: Default::default() }
    }

    fn unsafe_at(p: &Path) -> BotsError {
        BotsError::Unsafe(p.to_path_buf())
    }

    /// The store's lock: this app's mutex and `bots/lock` (0600, never a link) under `flock`
    fn hold(&self) -> Result<Held<'_>, BotsError> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
        let app = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(parent) = self.dir.parent() {
            std::fs::create_dir_all(parent).map_err(|_| Self::unsafe_at(&self.dir))?;
        }
        Self::private_dir(&self.dir)?;
        let path = self.dir.join("lock");
        let bad = || Self::unsafe_at(&path);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)
            .map_err(|_| bad())?;
        let meta = file.metadata().map_err(|_| bad())?;
        if !meta.is_file() || meta.permissions().mode() & 0o777 != 0o600 || meta.uid() != crate::codex::user_id() {
            return Err(bad());
        }
        loop {
            // SAFETY: a valid fd we own; flock touches no memory
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
                break;
            }
            if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                return Err(bad());
            }
        }
        Ok(Held { _app: app, _file: file })
    }

    /// `dir` (made 0700 if missing) must be a real folder of this user's that no one else can use
    fn private_dir(dir: &Path) -> Result<(), BotsError> {
        use std::os::unix::fs::DirBuilderExt;
        match std::fs::DirBuilder::new().mode(0o700).create(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(Self::unsafe_at(dir)),
            _ => {}
        }
        Self::dir_state(dir)?.then_some(()).ok_or_else(|| Self::unsafe_at(dir))
    }

    /// `Ok(false)`: there is no folder. A folder that is not this user's own private one is refused. The folder is opened
    /// with `O_DIRECTORY | O_NOFOLLOW` and checked on the descriptor, so a link in its place is refused, not followed (I5).
    fn dir_state(dir: &Path) -> Result<bool, BotsError> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
        let d = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK).open(dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            other => other.map_err(|_| Self::unsafe_at(dir))?,
        };
        match d.metadata() {
            Ok(m) if m.file_type().is_dir() && m.permissions().mode() & 0o777 == 0o700 && m.uid() == crate::codex::user_id() => Ok(true),
            _ => Err(Self::unsafe_at(dir)),
        }
    }

    /// One file as a whole JSON object with the right `version`; a missing file (or folder) is `None`. Opened without
    /// following a link and checked on the descriptor it is read from (nothing can be swapped in between), and never
    /// read past `cap` (as `store::read_private`).
    fn read(&self, name: &str, cap: u64) -> Result<Option<Map<String, Value>>, BotsError> {
        use std::io::Read;
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
        if !Self::dir_state(&self.dir)? {
            return Ok(None);
        }
        let path = self.dir.join(name);
        let bad = || Self::unsafe_at(&path);
        // O_NONBLOCK: a pipe left there must not make the open wait for a writer (it is no file: refused below)
        let mut f = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            other => other.map_err(|_| bad())?,
        };
        let meta = f.metadata().map_err(|_| bad())?;
        // exactly as the app writes it: a regular file, 0600, ours, linked from nowhere else, not over its cap
        if !meta.file_type().is_file() || meta.permissions().mode() & 0o777 != 0o600 || meta.uid() != crate::codex::user_id() || meta.nlink() != 1 || meta.len() > cap {
            return Err(bad());
        }
        let mut text = String::new();
        f.by_ref().take(cap + 1).read_to_string(&mut text).map_err(|_| bad())?;
        if text.len() as u64 > cap {
            return Err(bad()); // grew while it was read
        }
        match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(o)) if o.get("version").and_then(Value::as_u64) == Some(VERSION) => Ok(Some(o)),
            _ => Err(bad()),
        }
    }

    /// A temp file (0600, new), fsynced, renamed over `name`, then the folder fsynced. The lock is held by the caller.
    fn write(&self, name: &str, doc: &Value, cap: u64) -> Result<(), BotsError> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let path = self.dir.join(name);
        let bad = || Self::unsafe_at(&path);
        let text = doc.to_string();
        if text.len() as u64 > cap {
            return Err(BotsError::TooMany); // never written: it could not be read back
        }
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|_| bad())?;
        #[cfg(test)]
        let failed = self.fail_write.swap(false, std::sync::atomic::Ordering::Relaxed);
        #[cfg(not(test))]
        let failed = false;
        if out.write_all(text.as_bytes()).and_then(|_| out.sync_all()).is_err() || failed || std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(bad());
        }
        if let Ok(d) = std::fs::File::open(&self.dir) {
            let _ = d.sync_all();
        }
        Ok(())
    }

    fn read_bots(&self) -> Result<Vec<Bot>, BotsError> {
        let path = self.dir.join("bots.json");
        let Some(doc) = self.read("bots.json", BOTS_BYTES)? else { return Ok(vec![]) };
        let bad = || Self::unsafe_at(&path);
        keys(&doc, &["version", "bots"], &[]).ok_or_else(bad)?;
        let list = doc["bots"].as_array().filter(|l| l.len() <= MAX_BOTS).ok_or_else(bad)?;
        let bots = list.iter().map(bot_from).collect::<Option<Vec<_>>>().ok_or_else(bad)?;
        // two bots with one id: the app never writes that, and a lookup could hit the wrong one
        if bots.iter().map(|b| b.id.as_str()).collect::<HashSet<_>>().len() != bots.len() {
            return Err(bad());
        }
        Ok(bots)
    }

    fn read_assign(&self) -> Result<BTreeMap<String, String>, BotsError> {
        let path = self.dir.join("assign.json");
        let Some(doc) = self.read("assign.json", CHATS_BYTES)? else { return Ok(BTreeMap::new()) };
        let map = chats_from(&doc, |v| v.as_str().is_some_and(hex_id)).ok_or_else(|| Self::unsafe_at(&path))?;
        Ok(map.into_iter().filter_map(|(k, v)| v.as_str().map(|v| (k, v.to_owned()))).collect())
    }

    fn read_chat_mcp(&self) -> Result<BTreeMap<String, Vec<String>>, BotsError> {
        let path = self.dir.join("mcp.json");
        let Some(doc) = self.read("mcp.json", CHATS_BYTES)? else { return Ok(BTreeMap::new()) };
        let names = |v: &Value| v.as_array().is_some_and(|a| a.len() <= MAX_MCP && a.iter().all(|n| n.as_str().is_some_and(|n| token(n, MCP_NAME_CHARS).is_ok())));
        let map = chats_from(&doc, names).ok_or_else(|| Self::unsafe_at(&path))?;
        Ok(map.into_iter().filter_map(|(k, v)| serde_json::from_value(v).ok().map(|v| (k, v))).collect())
    }

    /// S33 P1, P3: the MCP server names bot chat `chat` may use of the owner's list, as its bot had them when the chat was
    /// made. None for a chat with no entry, or while the file is refused.
    pub(crate) fn chat_mcp(&self, chat: &str) -> Vec<String> {
        self.read_chat_mcp().ok().and_then(|mut all| all.remove(chat)).unwrap_or_default()
    }

    /// S33 P2: takes the server name `name` from every bot and every chat. The caller does this before the name leaves the
    /// owner's list, or enters it, and changes nothing when it fails: a bot never gets a server by its name alone.
    pub(crate) fn drop_mcp(&self, name: &str) -> Result<(), BotsError> {
        if !Self::dir_state(&self.dir)? {
            return Ok(());
        }
        let _l = self.hold()?;
        let (mut bots, mut chats) = (self.read_bots()?, self.read_chat_mcp()?);
        if bots.iter().any(|b| b.mcp.iter().any(|n| n == name)) {
            bots.iter_mut().for_each(|b| b.mcp.retain(|n| n != name));
            self.write("bots.json", &json!({ "version": VERSION, "bots": bots }), BOTS_BYTES)?;
        }
        if chats.values().any(|own| own.iter().any(|n| n == name)) {
            chats.values_mut().for_each(|own| own.retain(|n| n != name));
            self.write("mcp.json", &json!({ "version": VERSION, "chats": chats }), CHATS_BYTES)?;
        }
        Ok(())
    }

    /// The bots the owner made, Default not among them. A refused `bots.json` is an error, never an empty list.
    pub fn list(&self) -> Result<Vec<Bot>, BotsError> {
        self.read_bots()
    }

    /// Both files that decide a chat's rights, read strictly. A refused one is an error the screen shows ("bot settings can't
    /// be read; memory is off until fixed"): the owner never loses bot memory silently (I3).
    pub fn check(&self) -> Result<(), BotsError> {
        self.read_bots().map(drop)?;
        self.read_assign().map(drop)?;
        self.read_chat_mcp().map(drop)
    }

    /// `assign.json` (chat id to bot id), read strictly: a refused file means no chat's owner is known
    pub(crate) fn assignments(&self) -> Result<BTreeMap<String, String>, BotsError> {
        self.read_assign()
    }

    /// `layout.json`; a missing file is an empty layout. A refused file is an error: the caller shows it and uses an empty layout.
    pub fn layout(&self) -> Result<Layout, BotsError> {
        let path = self.dir.join("layout.json");
        match self.read("layout.json", LAYOUT_BYTES)? {
            None => Ok(Layout::default()),
            Some(doc) => layout_from(&doc).ok_or_else(|| Self::unsafe_at(&path)),
        }
    }

    /// `seen.json`: chat id to the time the owner last had it open (ms); a missing file is empty
    pub fn seen(&self) -> Result<BTreeMap<String, u64>, BotsError> {
        let path = self.dir.join("seen.json");
        let Some(doc) = self.read("seen.json", CHATS_BYTES)? else { return Ok(BTreeMap::new()) };
        let map = chats_from(&doc, |v| v.is_u64()).ok_or_else(|| Self::unsafe_at(&path))?;
        Ok(map.into_iter().filter_map(|(k, v)| v.as_u64().map(|v| (k, v))).collect())
    }

    /// The bot of `chat`, from the chat's own record (B1). Fail closed (B4, G2): any refused `bots.json` or `assign.json`
    /// gives [`Who::NoBot`], and so does an entry whose bot is not in `bots.json` or is being deleted.
    pub fn who(&self, chat: &str) -> Who {
        let (Ok(bots), Ok(assign)) = (self.read_bots(), self.read_assign()) else { return Who::NoBot };
        match assign.get(chat) {
            None => Who::Default,
            Some(id) if bots.iter().any(|b| b.id == *id && !b.deleting) => Who::Bot(id.clone()),
            Some(_) => Who::NoBot,
        }
    }

    /// The bot id of every chat that has an entry, for the chat list (empty when the store is refused: the list is not
    /// the place that decides rights)
    pub fn assigned(&self) -> BTreeMap<String, String> {
        self.read_assign().unwrap_or_default()
    }

    /// The first half of B1's exception: `bot` is `default` (or none), or in `bots.json` and not being deleted, and
    /// `assign.json` can be read. An unknown id is refused, never turned into Default.
    pub fn check_new(&self, bot: &str) -> Result<(), BotsError> {
        if bot == DEFAULT_ID {
            return Ok(());
        }
        // no `bots/` folder: no bot can exist, and refusing it makes nothing
        if !Self::dir_state(&self.dir)? {
            return Err(BotsError::NotFound);
        }
        let _l = self.hold()?;
        self.find(bot)?;
        self.read_assign().map(drop)
    }

    /// Whether memory (or any other right) may be given to `bot`: it is in `bots.json` and not being deleted. A refused
    /// `bots.json` is `false`: no rights, never "all Default" (G2).
    pub fn usable(&self, bot: &str) -> bool {
        self.find(bot).is_ok()
    }

    /// What a new chat of `who` is told for its bot (S33 I2): [`INSTRUCTIONS_HEADER`], then the instructions as the strict
    /// read gives them (cleaned, capped, no secret), then its rules (S36). Default has rules only. Empty for `NoBot`, or with
    /// neither. With it (S36): were its rules left out because `rules.json` can't be read?
    pub fn told(&self, who: &Who) -> (String, bool) {
        let (id, instructions) = match who {
            Who::Default => (DEFAULT_ID, String::new()),
            Who::Bot(id) => match self.find(id) {
                Ok(b) => (id.as_str(), b.instructions),
                Err(_) => return Default::default(),
            },
            Who::NoBot => return Default::default(),
        };
        let block = if instructions.is_empty() { instructions } else { format!("{INSTRUCTIONS_HEADER}\n\n{instructions}") };
        let (rules, unread) = self.rules_block(id);
        (crate::memory::after_bot(&block, &rules), unread)
    }

    pub(crate) fn find(&self, bot: &str) -> Result<Bot, BotsError> {
        match self.read_bots()?.into_iter().find(|b| b.id == bot) {
            None => Err(BotsError::NotFound),
            Some(b) if b.deleting => Err(BotsError::Deleting),
            Some(b) => Ok(b),
        }
    }

    /// The second half: under the lock, the bot is checked again and `chat` is written to `assign.json`, before the chat
    /// can send. A chat already tied to another bot is refused: no command moves a chat (B3). `default` writes nothing.
    /// Only `chat_new` calls it, for the chat it has just made (not `pub`: no other code ties an old chat).
    pub(crate) fn bind(&self, chat: &str, bot: &str) -> Result<(), BotsError> {
        if bot == DEFAULT_ID {
            return Ok(());
        }
        if !chat_id_ok(chat) {
            return Err(BotsError::BadValue);
        }
        if !Self::dir_state(&self.dir)? {
            return Err(BotsError::NotFound);
        }
        let _l = self.hold()?;
        let own = self.find(bot)?.mcp;
        let assign = self.read_assign()?;
        self.put_assign(assign, chat, bot)?;
        if own.is_empty() {
            return Ok(()); // no entry is no server
        }
        // P3: the chat keeps the names its bot has now
        let mut all = self.read_chat_mcp()?;
        if all.len() >= MAX_CHATS {
            return Err(BotsError::TooMany);
        }
        all.insert(chat.to_owned(), own);
        self.write("mcp.json", &json!({ "version": VERSION, "chats": all }), CHATS_BYTES)
    }

    /// S33 B3: thread `to` stands in for chat `from` (Codex never saved it), and after a restart the screen knows the chat by
    /// `to`: it gets the same record, as written (an unknown or deleting bot stays one). Nothing for a chat without a bot.
    pub(crate) fn carry(&self, from: &str, to: &str) -> Result<(), BotsError> {
        if !Self::dir_state(&self.dir)? {
            return Ok(());
        }
        let _l = self.hold()?;
        let assign = self.read_assign()?;
        let Some(bot) = assign.get(from).cloned() else { return Ok(()) };
        if !chat_id_ok(to) {
            return Err(BotsError::BadValue);
        }
        self.put_assign(assign, to, &bot)
    }

    /// Adds `chat` to `assign.json` (the caller holds the lock). A chat of another bot is refused, and so is one too many:
    /// the file could not be read back.
    fn put_assign(&self, mut assign: BTreeMap<String, String>, chat: &str, bot: &str) -> Result<(), BotsError> {
        match assign.get(chat) {
            Some(old) if old == bot => return Ok(()),
            Some(_) => return Err(BotsError::BadValue),
            None if assign.len() >= MAX_CHATS => return Err(BotsError::TooMany),
            None => {}
        }
        assign.insert(chat.to_owned(), bot.to_owned());
        self.write("assign.json", &json!({ "version": VERSION, "chats": assign }), CHATS_BYTES)
    }

    /// `bot_create`, the owner's New bot page. With [`Bots::save`], the only writers of instructions the app has (I3: no
    /// tool of a model reaches them). A refusal names the field it is about.
    pub(crate) fn create(&self, mut bot: Bot) -> Result<Bot, (BotsError, Option<&'static str>)> {
        owners(&mut bot)?;
        self.check().and_then(|()| self.add(&bot)).map_err(|e| (e, None))
    }

    /// `bot_save`, the owner's settings page: every field of bot `id` is replaced by `bot`'s. A bot being deleted is not
    /// edited.
    pub(crate) fn save(&self, id: &str, mut bot: Bot) -> Result<Bot, (BotsError, Option<&'static str>)> {
        owners(&mut bot)?;
        self.check().map_err(|e| (e, None))?;
        let bot = Bot { id: id.to_owned(), deleting: false, ..cleaned(&bot).map_err(|(e, field)| (e, Some(field)))? };
        self.change_bot(id, |slot| {
            if slot.deleting {
                return Err(BotsError::Deleting);
            }
            *slot = bot.clone();
            Ok(())
        })
        .map_err(|e| (e, None))?;
        Ok(bot)
    }

    /// Changes one bot of `bots.json` under the lock; nothing is written when `change` leaves it as it was
    fn change_bot(&self, id: &str, change: impl FnOnce(&mut Bot) -> Result<(), BotsError>) -> Result<(), BotsError> {
        if !Self::dir_state(&self.dir)? {
            return Err(BotsError::NotFound);
        }
        let _l = self.hold()?;
        let mut bots = self.read_bots()?;
        let slot = bots.iter_mut().find(|b| b.id == id).ok_or(BotsError::NotFound)?;
        let old = slot.clone();
        change(slot)?;
        if *slot != old {
            self.write("bots.json", &json!({ "version": VERSION, "bots": bots }), BOTS_BYTES)?;
        }
        Ok(())
    }

    /// S33 DL3: from here on bot `id` has no rights, until [`Bots::remove`] takes it out. Safe to repeat.
    pub(crate) fn mark_deleting(&self, id: &str) -> Result<(), BotsError> {
        self.change_bot(id, |bot| {
            bot.deleting = true;
            Ok(())
        })
    }

    /// Is `chat` of a bot that is being deleted? Nothing is sent in such a chat (DL3).
    pub(crate) fn deleting_chat(&self, chat: &str) -> bool {
        let (Ok(bots), Ok(assign)) = (self.read_bots(), self.read_assign()) else { return false };
        assign.get(chat).is_some_and(|id| bots.iter().any(|b| b.id == *id && b.deleting))
    }

    /// The chats `assign.json` gives bot `id`: the only list a delete goes by (DL2)
    pub(crate) fn chats_of(&self, id: &str) -> Result<Vec<String>, BotsError> {
        Ok(self.read_assign()?.into_iter().filter_map(|(chat, bot)| (bot == id).then_some(chat)).collect())
    }

    /// I25: a deleted chat's `mcp.json` entry goes with it
    pub(crate) fn drop_chat_mcp(&self, chats: &[String]) -> Result<(), BotsError> {
        if !Self::dir_state(&self.dir)? {
            return Ok(());
        }
        let _l = self.hold()?;
        let mut all = self.read_chat_mcp()?;
        let before = all.len();
        all.retain(|chat, _| !chats.contains(chat));
        if all.len() != before {
            self.write("mcp.json", &json!({ "version": VERSION, "chats": all }), CHATS_BYTES)?;
        }
        Ok(())
    }

    /// S33 DL2: takes the `mcp.json`, `seen.json`, `layout.json` and then `assign.json` entries of bot `id`, whose chats
    /// `chats` are all deleted. `assign.json` goes last: until it does, a retry still knows the chats. A chat that got an
    /// entry since `chats` was read (not deleted) stops it.
    pub(crate) fn forget_entries(&self, id: &str, chats: &[String]) -> Result<(), BotsError> {
        self.drop_chat_mcp(chats)?;
        let _l = self.hold()?;
        self.forget_home(id)?;
        self.forget_rules(id)?; // S36
        let mut seen = self.seen()?;
        let before = seen.len();
        seen.retain(|chat, _| !chats.contains(chat));
        if seen.len() != before {
            self.write("seen.json", &json!({ "version": VERSION, "chats": seen }), CHATS_BYTES)?;
        }
        let mut layout = self.layout()?;
        let old = layout.clone();
        layout.pins.retain(|p| p != id);
        layout.folders.iter_mut().for_each(|f| f.bots.retain(|b| b != id));
        if layout != old {
            self.write("layout.json", &json!({ "version": VERSION, "pins": layout.pins, "folders": layout.folders }), LAYOUT_BYTES)?;
        }
        let mut assign = self.read_assign()?;
        if assign.iter().any(|(chat, bot)| bot == id && !chats.contains(chat)) {
            return Err(BotsError::Deleting);
        }
        let before = assign.len();
        assign.retain(|_, bot| bot != id);
        if assign.len() != before {
            self.write("assign.json", &json!({ "version": VERSION, "chats": assign }), CHATS_BYTES)?;
        }
        Ok(())
    }

    /// S33 DL3: the bot record, last: only of a bot marked for delete that no chat names any more
    pub(crate) fn remove(&self, id: &str) -> Result<(), BotsError> {
        let _l = self.hold()?;
        let mut bots = self.read_bots()?;
        let at = bots.iter().position(|b| b.id == id && b.deleting).ok_or(BotsError::NotFound)?;
        if self.read_assign()?.values().any(|bot| bot == id) {
            return Err(BotsError::Deleting);
        }
        bots.remove(at);
        self.write("bots.json", &json!({ "version": VERSION, "bots": bots }), BOTS_BYTES)
    }

    /// A new bot at the end of the list, with an id the app makes (B2). `bot.id` and `bot.deleting` are ignored. Every cap
    /// and the secret check run here, in Rust (U1, I1).
    pub(crate) fn add(&self, bot: &Bot) -> Result<Bot, BotsError> {
        let mut bot = Bot { deleting: false, ..cleaned(bot).map_err(|(e, _)| e)? };
        let _l = self.hold()?;
        let mut bots = self.read_bots()?;
        if bots.len() >= MAX_BOTS {
            return Err(BotsError::TooMany);
        }
        bot.id = new_id(&bots)?;
        bots.push(bot.clone());
        self.write("bots.json", &json!({ "version": VERSION, "bots": bots }), BOTS_BYTES)?;
        Ok(bot)
    }

    /// Pins or unpins `bot` (Default too), at most [`MAX_PINS`]. A pin of a bot that is gone does not count. A refused
    /// `layout.json` is never written over.
    pub(crate) fn pin(&self, bot: &str, pinned: bool) -> Result<Vec<String>, BotsError> {
        let _l = self.hold()?;
        let mut layout = self.layout()?;
        let mut live: Vec<String> = self.read_bots()?.into_iter().filter(|b| !b.deleting).map(|b| b.id).collect();
        live.push(DEFAULT_ID.into());
        layout.pins.retain(|p| live.contains(p) && (pinned || p != bot));
        if pinned && !layout.pins.iter().any(|p| p == bot) {
            if !live.iter().any(|b| b == bot) {
                return Err(BotsError::NotFound);
            }
            if layout.pins.len() >= MAX_PINS {
                return Err(BotsError::TooMany);
            }
            layout.pins.push(bot.to_owned());
        }
        self.write("layout.json", &json!({ "version": VERSION, "pins": layout.pins, "folders": layout.folders }), LAYOUT_BYTES)?;
        Ok(layout.pins)
    }

    /// The sidebar's folders, one change at a time: the new list. A bot is in one folder at most; deleting a folder deletes
    /// no bot and no chat, its bots are in none. A refused `layout.json` is never written over.
    pub(crate) fn folder(&self, edit: FolderEdit) -> Result<Vec<Folder>, BotsError> {
        let _l = self.hold()?;
        let mut layout = self.layout()?;
        let named = match &edit {
            FolderEdit::New { bot, .. } => bot.as_deref(),
            FolderEdit::Move { bot, .. } => Some(bot.as_str()),
            _ => None,
        };
        if let Some(bot) = named.filter(|b| *b != DEFAULT_ID) {
            if !self.read_bots()?.iter().any(|b| b.id == bot && !b.deleting) {
                return Err(BotsError::NotFound);
            }
        }
        let folders = &mut layout.folders;
        let at = |folders: &[Folder], id: &str| folders.iter().position(|f| f.id == id).ok_or(BotsError::NotFound);
        let leave = |folders: &mut Vec<Folder>, bot: &str| folders.iter_mut().for_each(|f| f.bots.retain(|b| b != bot));
        match edit {
            FolderEdit::New { name, bot } => {
                let name = line(&name, NAME_CHARS)?;
                if folders.len() >= MAX_FOLDERS {
                    return Err(BotsError::TooMany);
                }
                if let Some(bot) = &bot {
                    leave(folders, bot);
                }
                folders.push(Folder { id: new_id(&[])?, name, bots: bot.into_iter().collect(), closed: false });
            }
            FolderEdit::Rename { folder, name } => {
                let i = at(folders, &folder)?;
                folders[i].name = line(&name, NAME_CHARS)?;
            }
            FolderEdit::Delete { folder } => {
                let i = at(folders, &folder)?;
                folders.remove(i);
            }
            FolderEdit::Fold { folder, closed } => {
                let i = at(folders, &folder)?;
                folders[i].closed = closed;
            }
            FolderEdit::Move { bot, folder } => {
                let to = folder.map(|f| at(folders, &f)).transpose()?;
                leave(folders, &bot);
                if let Some(i) = to {
                    folders[i].bots.push(bot);
                }
            }
        }
        self.write("layout.json", &json!({ "version": VERSION, "pins": layout.pins, "folders": layout.folders }), LAYOUT_BYTES)?;
        Ok(layout.folders)
    }

    /// The owner has `chat` on screen at `now` (ms). When the file is full, the chat seen longest ago makes room.
    pub(crate) fn see(&self, chat: &str, now: u64) -> Result<(), BotsError> {
        if !chat_id_ok(chat) {
            return Err(BotsError::BadValue);
        }
        let _l = self.hold()?;
        let mut seen = self.seen()?;
        if seen.len() >= MAX_CHATS && !seen.contains_key(chat) {
            let oldest = seen.iter().min_by_key(|(_, at)| **at).map(|(chat, _)| chat.clone());
            oldest.map(|chat| seen.remove(&chat));
        }
        seen.insert(chat.to_owned(), now);
        self.write("seen.json", &json!({ "version": VERSION, "chats": seen }), CHATS_BYTES)
    }
}

/// 16 lowercase hex digits from the system's random source, not the id of a bot in `bots`
fn new_id(bots: &[Bot]) -> Result<String, BotsError> {
    use std::io::Read;
    loop {
        let mut b = [0u8; ID_LEN / 2];
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|_| BotsError::BadValue)?;
        let id: String = b.iter().map(|b| format!("{b:02x}")).collect();
        if !bots.iter().any(|x| x.id == id) {
            return Ok(id);
        }
    }
}

pub(crate) fn payload(e: &BotsError) -> crate::chat::ErrorPayload {
    // I9: the file's name only, never where it is on this Mac
    let path = match e {
        BotsError::Unsafe(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()),
        _ => None,
    };
    crate::chat::ErrorPayload { kind: e.kind(), message: e.message().into(), turn: None, chat: None, path, why: None, note: None }
}

/// I7, I14: the screen named a bot that is not the chat's own
pub(crate) fn mismatch() -> crate::chat::ErrorPayload {
    crate::chat::ErrorPayload { kind: "bot_mismatch", message: "that chat belongs to another bot".into(), turn: None, chat: None, path: None, why: None, note: None }
}

/// A new bot chat that could not be tied to its bot and could not be removed from the chat list either (I4)
pub(crate) fn payload_chat_left() -> crate::chat::ErrorPayload {
    crate::chat::ErrorPayload { kind: "bot_chat_left", message: "the new chat could not be tied to its bot and is still in the list as a plain chat: delete it".into(), turn: None, chat: None, path: None, why: None, note: None }
}

pub(crate) fn unavailable() -> crate::chat::ErrorPayload {
    crate::chat::ErrorPayload { kind: "bots_unavailable", message: "bots are not available".into(), turn: None, chat: None, path: None, why: None, note: None }
}

#[cfg(test)]
mod tests;
