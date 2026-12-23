//! S27 PR 2: the owner's list of MCP servers, changed from Settings.
//!
//! What the webview may know and send (Security's rules 7, 9 and 11, the answers to its design questions 1 to 6):
//! - It gets names and a status (`on`, `running`, `failed`, `off`), and for one server the names of its variables with
//!   whether a value is saved. Never a command, an argument, a file, or a value.
//! - It sends a whole new server only to `mcp_server_save`; every other change takes the server's **name only**
//!   (toggle, remove, undo, forget). The entry removed stays here, in Rust, for Undo; the webview never sends one back.
//! - Add and Edit show the Mac's own confirmation first (the dialog text is built here, from the entry that was checked, never
//!   from text of the webview, never with a value). Nothing is written before the owner confirms.
//! - Values go to `<app data>/mcp-secrets/<name>.json` (a 0700 folder, files 0600, written to a temp file in the same folder
//!   with `O_EXCL | O_NOFOLLOW`, then renamed) and nowhere else: not in `settings.json` or its `.bak`, not in a reply, a log or
//!   an error. The file holds only the names the entry has now.
//! - The Keychain is a follow-up; so is a hash of the program.
use super::servers::{self, board::{self, Live}};
use crate::chat::ErrorPayload;
use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// An OK sooner than this after the dialog opened is taken as a Cancel: nobody can read the line in that time, and a Return
/// meant for another window must not confirm (the Mac's dialog makes OK the default button)
const MIN_READ: Duration = Duration::from_secs(1);
/// After a refusal the dialog is not shown again for this long (a page that asks again and again gets `declined` at once)
const COOL_OFF: Duration = Duration::from_secs(10);
/// How long a removed server can be brought back; its copy is dropped on the screen's word (`forget`) or by this time
const UNDO_FOR: Duration = Duration::from_secs(120);
/// A rendered program line the owner can read whole in the dialog; a longer one is refused, never cut
const MAX_LINE_CHARS: usize = 4000;
const MAX_VALUE: usize = servers::MAX_SECRET_VALUE;
const MAX_BODY: usize = 60 * 1024;
static TMP: AtomicU64 = AtomicU64::new(0);

/// What the owner is asked on the Mac: the words, built here
pub struct Ask {
    pub title: String,
    pub body: String,
    /// the label of the button that confirms (the other is "Cancel")
    pub ok: &'static str,
}

/// Shows the Mac's own confirmation; `true` only when the owner confirmed
pub type Confirm = Arc<dyn Fn(&Ask) -> bool + Send + Sync>;

struct Removed {
    entry: Value,
    secrets: Option<Vec<u8>>,
    at: Instant,
}

pub struct McpAdmin {
    settings: Arc<Settings>,
    data: PathBuf,
    confirm: Confirm,
    /// one change at a time, from the first read to the last write
    gate: Mutex<()>,
    removed: Mutex<BTreeMap<String, Removed>>,
    /// (the least time before an OK counts, the quiet time after a refusal)
    guard: (Duration, Duration),
    /// when the owner last refused (or answered too fast)
    refused: Mutex<Option<Instant>>,
    /// S33: the bot store: a name that leaves or enters the list is first taken from every bot
    bots: crate::bots::Bots,
}

/// A server of the list as the screen shows it
#[derive(Serialize, Debug, PartialEq)]
pub struct ServerView {
    pub name: String,
    /// `on`, `running`, `failed` or `off`
    pub status: &'static str,
    /// `failed` only: `start`, `tools` or `other` (the screen has the words)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<&'static str>,
}

/// A variable of the server being edited: its name, and whether a value is saved. Never the value.
#[derive(Serialize, Debug, PartialEq)]
pub struct EnvInfo {
    pub name: String,
    pub set: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvIn {
    pub name: String,
    /// a new value; none keeps the saved one (if any)
    pub value: Option<String>,
}

/// What the form sends. No `Debug`: it holds values.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveInput {
    pub name: String,
    /// the server being edited (its name before this save); none when adding
    pub edit: Option<String>,
    /// a new program (the full path); none keeps the saved program and its arguments (edit only)
    pub program: Option<String>,
    pub args: Option<Vec<String>>,
    pub env: Vec<EnvIn>,
}

fn error(kind: &'static str) -> ErrorPayload {
    let message = match kind {
        "name_invalid" => "the name is not allowed",
        "name_reserved" => "the name is Thoth's own",
        "name_taken" => "there is a server with this name",
        "program_missing" => "there is no program at this path",
        "program_unsafe" => "the program can be changed by others",
        "program_shell" => "a shell is not a server",
        "program_in_bot_folder" => "the program or a file is in a bot's folder or above them",
        "var_not_allowed" => "the variable is not passed to servers",
        "too_many" => "there are too many servers",
        "declined" => "the owner did not confirm",
        "wait" => "the last refusal is still cooling off",
        _ => "the change was not made",
    };
    ErrorPayload { kind, message: message.into(), turn: None, chat: None, path: None, why: None, note: None }
}

/// A text the dialog shows as it is: no control character (Cc), no character that is not drawn or that turns the line
/// (format Cf: bidi marks and overrides, zero-width, joiners, the soft hyphen, tags; line and paragraph separators; private use;
/// noncharacters), and no space but the plain one. Letters of any script stay (a folder may be in Thai).
fn no_control(text: &str) -> bool {
    !text.chars().any(|c| {
        c.is_control()
            || (c.is_whitespace() && c != ' ')
            || matches!(c,
                '\u{00AD}' | '\u{0600}'..='\u{0605}' | '\u{061C}' | '\u{06DD}' | '\u{070F}' | '\u{08E2}' | '\u{180E}'
                | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FEFF}' | '\u{FFA0}'
                | '\u{FFF9}'..='\u{FFFB}' | '\u{110BD}' | '\u{110CD}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E007F}' | '\u{E000}'..='\u{F8FF}' | '\u{FDD0}'..='\u{FDEF}' | '\u{FFFE}' | '\u{FFFF}'
                | '\u{F0000}'..='\u{10FFFF}')
    })
}

/// An argument as the dialog shows it: bare when plain, else in single quotes
fn shown(arg: &str) -> String {
    let plain = !arg.is_empty() && arg.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-./:=@%+,".contains(&b));
    if plain { arg.to_owned() } else { format!("'{}'", arg.replace('\'', "'\\''")) }
}

fn secrets_dir(data: &Path) -> std::io::Result<PathBuf> {
    crate::runtime::private_dir(data, "mcp-secrets")
}

/// Writes `bytes` as `<name>.json` of the folder: a 0600 temp file made new (`O_EXCL`, never through a link), synced, renamed
fn write_secret_file(data: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let dir = secrets_dir(data)?;
    let tmp = dir.join(format!(".{name}.{}.{}.tmp", std::process::id(), TMP.fetch_add(1, Ordering::SeqCst)));
    let done = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()))
        .and_then(|_| std::fs::rename(&tmp, dir.join(format!("{name}.json"))));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// The secret file's bytes: none when there is no file, or it is not a plain private file of the owner's
fn read_secret_bytes(data: &Path, name: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let dir = data.join("mcp-secrets");
    let meta = std::fs::symlink_metadata(&dir).ok()?;
    if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
        return None;
    }
    let mut file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(dir.join(format!("{name}.json"))).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 || meta.len() > servers::MAX_SECRET_FILE {
        return None;
    }
    let mut bytes = Vec::new();
    std::io::Read::by_ref(&mut file).take(servers::MAX_SECRET_FILE).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn remove_secret_file(data: &Path, name: &str) {
    // a link is removed itself, never followed
    let _ = std::fs::remove_file(data.join("mcp-secrets").join(format!("{name}.json")));
}

/// Whether two names are one file on this disk (a case-blind disk: `Notes` and `notes`)
fn same_secret_file(data: &Path, a: &str, b: &str) -> bool {
    let at = |n: &str| std::fs::symlink_metadata(data.join("mcp-secrets").join(format!("{n}.json"))).ok().map(|m| (m.dev(), m.ino()));
    matches!((at(a), at(b)), (Some(x), Some(y)) if x == y)
}

fn wipe(bytes: &mut [u8]) {
    bytes.iter_mut().for_each(|b| *b = 0);
}

impl McpAdmin {
    pub fn new(settings: Arc<Settings>, data: PathBuf, confirm: Confirm) -> Self {
        let bots = crate::bots::Bots::at(&data);
        Self { bots, settings, data, confirm, gate: Mutex::new(()), removed: Mutex::new(BTreeMap::new()), guard: (MIN_READ, COOL_OFF), refused: Mutex::new(None) }
    }

    /// S35: where this app makes bot folders, to say which entry reaches them
    pub fn with_bot_home(mut self, home: Option<PathBuf>) -> Self {
        self.bots = self.bots.with_home(home);
        self
    }

    /// Other times for the dialog guard (tests, whose confirmation answers at once)
    #[cfg(test)]
    pub(super) fn with_guard(mut self, min_read: Duration, cool_off: Duration) -> Self {
        self.guard = (min_read, cool_off);
        self
    }

    /// Shows the dialog: `Ok` only for an OK that came after the owner could read. While a refusal cools off the dialog is not
    /// shown and the answer is `wait` (the owner was not asked); a refusal itself is `declined`
    fn confirmed(&self, ask: &Ask) -> Result<(), &'static str> {
        let mut refused = self.refused.lock().unwrap_or_else(|e| e.into_inner());
        if refused.is_some_and(|at| at.elapsed() < self.guard.1) {
            return Err("wait");
        }
        let shown = Instant::now();
        let ok = (self.confirm)(ask) && shown.elapsed() >= self.guard.0;
        *refused = if ok { None } else { Some(Instant::now()) };
        if ok { Ok(()) } else { Err("declined") }
    }

    /// S33 P2: before `name` leaves or enters the list. When the bot store cannot be changed, the list is not changed either:
    /// a half done change can only leave a bot with less.
    fn drop_from_bots(&self, name: &str) -> Result<(), ErrorPayload> {
        self.bots.drop_mcp(name).map_err(|e| crate::bots::payload(&e))
    }

    /// S33: runs `f` with the names of the owner's list, which no change of the list can touch meanwhile
    pub(crate) fn holding<T>(&self, f: impl FnOnce(&[String]) -> T) -> T {
        let _hold = self.hold();
        f(&self.entries().keys().cloned().collect::<Vec<_>>())
    }

    fn hold(&self) -> std::sync::MutexGuard<'_, ()> {
        self.gate.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn stash(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Removed>> {
        let mut all = self.removed.lock().unwrap_or_else(|e| e.into_inner());
        let old: Vec<String> = all.iter().filter(|(_, r)| r.at.elapsed() > UNDO_FOR).map(|(n, _)| n.clone()).collect();
        for name in old {
            Self::drop_removed(all.remove(&name));
        }
        all
    }

    fn drop_removed(removed: Option<Removed>) {
        if let Some(Removed { secrets: Some(mut bytes), .. }) = removed {
            wipe(&mut bytes);
        }
    }

    fn entries(&self) -> Map<String, Value> {
        match self.settings.mcp_servers() {
            Value::Object(o) => o,
            _ => Map::new(),
        }
    }

    /// Every server of the list by name, with its status
    pub fn list(&self) -> Vec<ServerView> {
        self.entries()
            .iter()
            .map(|(name, entry)| {
                let (status, why) = match servers::parse_one(name, entry) {
                    Err(_) => ("failed", Some("other")),
                    Ok(c) if c.off => ("off", None),
                    // said from the entry itself: no chat has to try the server first
                    Ok(c) if servers::reaches_bots(&c, Some(&self.bots)) => ("failed", Some("bot_folder")),
                    Ok(_) => match board::live(name) {
                        Some(Live::Running) => ("running", None),
                        Some(Live::Failed(kind)) => ("failed", Some(kind)),
                        None => ("on", None),
                    },
                };
                ServerView { name: name.clone(), status, why }
            })
            .collect()
    }

    /// The variables of one server and whether each has a value saved; nothing else of it
    pub fn edit_info(&self, name: &str) -> Result<Vec<EnvInfo>, ErrorPayload> {
        let entries = self.entries();
        let config = servers::parse_one(name, entries.get(name).ok_or_else(|| error("other"))?).map_err(|_| error("other"))?;
        let saved = servers::read_secrets(&self.data, &config).unwrap_or_default();
        Ok(config.env.iter().map(|n| EnvInfo { name: n.clone(), set: saved.iter().any(|(k, v)| k == n && !v.is_empty()) }).collect())
    }

    /// Adds a server, or changes one (`input.edit`). Everything is checked first, then the owner confirms on the Mac, and only
    /// then is anything written (the secrets, then the entry; the secrets go back if the entry cannot be written).
    pub fn save(&self, input: SaveInput) -> Result<Vec<ServerView>, ErrorPayload> {
        let _hold = self.hold();
        let entries = self.entries();
        let SaveInput { name, edit, program, args, env } = input;
        if name.eq_ignore_ascii_case(super::mcp::SERVER) {
            return Err(error("name_reserved"));
        }
        if !servers::name_ok(&name) {
            return Err(error("name_invalid"));
        }
        // names that differ in case are one name on a Mac's disk (the secret file's name): taken
        if entries.keys().any(|k| k.eq_ignore_ascii_case(&name) && Some(k) != edit.as_ref()) {
            return Err(error("name_taken"));
        }
        let old = match &edit {
            Some(e) => Some(entries.get(e).and_then(Value::as_object).ok_or_else(|| error("other"))?.clone()),
            None => None,
        };
        if old.is_none() && entries.len() >= servers::MAX_SERVERS {
            return Err(error("too_many"));
        }
        let mut entry = Map::new();
        match (&program, &old) {
            (Some(program), _) => {
                let args = args.unwrap_or_default();
                if !no_control(program) || args.iter().any(|a| !no_control(a)) {
                    return Err(error("other"));
                }
                let path = Path::new(program);
                if !path.is_absolute() {
                    return Err(error("program_missing"));
                }
                let real = std::fs::canonicalize(path).map_err(|_| error("program_missing"))?;
                let meta = std::fs::metadata(&real).map_err(|_| error("program_missing"))?;
                if !meta.is_file() || meta.mode() & 0o111 == 0 {
                    return Err(error("program_missing"));
                }
                if !servers::chain_safe(&real) {
                    return Err(error("program_unsafe"));
                }
                entry.insert("command".into(), json!(program));
                if !args.is_empty() {
                    entry.insert("args".into(), json!(args));
                }
            }
            (None, Some(old)) => {
                for key in ["command", "args"] {
                    if let Some(v) = old.get(key) {
                        entry.insert(key.into(), v.clone());
                    }
                }
            }
            (None, None) => return Err(error("program_missing")),
        }
        // what an edit does not touch: the files the server may read, and whether it is off
        for key in ["files", "off"] {
            if let Some(v) = old.as_ref().and_then(|o| o.get(key)) {
                entry.insert(key.into(), v.clone());
            }
        }
        let names: Vec<&str> = env.iter().map(|e| e.name.as_str()).collect();
        if names.iter().enumerate().any(|(i, n)| names[..i].contains(n)) {
            return Err(error("other"));
        }
        if !env.is_empty() {
            entry.insert("env".into(), json!(names));
        }
        let config = servers::parse_one(&name, &Value::Object(entry.clone())).map_err(|why| match why {
            "the name is not allowed" => error("name_invalid"),
            "the command is not an absolute path" => error("program_missing"),
            "a shell is not a server" | "a command string is not an argument of a server" => error("program_shell"),
            "a variable name is not allowed" => error("var_not_allowed"),
            _ => error("other"),
        })?;
        if servers::reaches_bots(&config, Some(&self.bots)) {
            return Err(error("program_in_bot_folder"));
        }
        let line = std::iter::once(config.command.to_string_lossy().into_owned()).chain(config.args.iter().map(|a| shown(a))).collect::<Vec<_>>().join(" ");
        let files = config.files.iter().map(|f| f.to_string_lossy().into_owned()).collect::<Vec<_>>();
        // the whole line, also a command and arguments an edit keeps: what the dialog shows is what runs (Security I46)
        if line.chars().count() > MAX_LINE_CHARS || !no_control(&line) || files.iter().any(|f| !no_control(f)) {
            return Err(error("other"));
        }
        // the values after this save: a new value, else the saved one; a name with none is simply not set
        let old_config = edit.as_deref().zip(old.as_ref()).and_then(|(e, o)| servers::parse_one(e, &Value::Object(o.clone())).ok());
        let saved: BTreeMap<String, String> = old_config.map(|c| servers::read_secrets(&self.data, &c).unwrap_or_default()).unwrap_or_default().into_iter().collect();
        let mut values: BTreeMap<String, String> = BTreeMap::new();
        for e in &env {
            let value = match &e.value {
                Some(v) if !v.is_empty() => Some(v.clone()),
                _ => saved.get(&e.name).cloned(),
            };
            if let Some(v) = value {
                if v.len() > MAX_VALUE || v.contains('\0') {
                    return Err(error("other"));
                }
                values.insert(e.name.clone(), v);
            }
        }
        let body = if values.is_empty() { None } else { Some(serde_json::to_vec(&values).map_err(|_| error("other"))?) };
        if body.as_ref().is_some_and(|b| b.len() > MAX_BODY) {
            return Err(error("other"));
        }
        let ask = Ask {
            title: if edit.is_some() { format!("Save changes to {name}?") } else { format!("Add the server {name}?") },
            body: format!(
                "Thoth will run this program on this Mac, outside Claude, when a Claude folder chat starts.\n\nProgram: {line}\nVariables it gets: {}\nFiles it may read: {}\n\nKeep the server\u{2019}s code outside any folder you use for chats.",
                match config.env.len() {
                    0 => "none".to_owned(),
                    1 => format!("{} (value hidden)", config.env[0]),
                    _ => format!("{} (values hidden)", config.env.join(", ")),
                },
                if files.is_empty() { "none".to_owned() } else { files.join(", ") },
            ),
            ok: if edit.is_some() { "Save" } else { "Add Server" },
        };
        self.confirmed(&ask).map_err(error)?;
        // S33 P2: an add or a rename; a server never comes to a bot by a name that was there before
        if edit.as_deref() != Some(name.as_str()) {
            for n in edit.iter().chain([&name]) {
                self.drop_from_bots(n)?;
            }
        }
        // the secrets first; the file of the name before it (an edit keeps its name or moves to a new one) is kept to put back
        let before = read_secret_bytes(&self.data, &name);
        let write = match &body {
            Some(bytes) => write_secret_file(&self.data, &name, bytes),
            None => {
                remove_secret_file(&self.data, &name);
                Ok(())
            }
        };
        write.map_err(|_| error("other"))?;
        let renamed = edit.as_deref().filter(|e| *e != name).map(str::to_owned);
        let put = self.settings.mcp_edit(|list| {
            if let Some(from) = &renamed {
                list.remove(from);
            }
            list.insert(name.clone(), Value::Object(entry));
            Ok(())
        });
        if put.is_err() {
            match before {
                Some(bytes) => drop(write_secret_file(&self.data, &name, &bytes)),
                None => remove_secret_file(&self.data, &name),
            }
            return Err(error("other"));
        }
        if let Some(from) = renamed {
            // a Mac's disk does not tell `Notes.json` from `notes.json`: after a change of case only, the old name is the file just
            // written, and it stays
            if !same_secret_file(&self.data, &from, &name) {
                remove_secret_file(&self.data, &from);
            }
            servers::changed(&self.data, &from);
            board::clear(&from);
        }
        servers::changed(&self.data, &name);
        board::clear(&name);
        Ok(self.list())
    }

    /// Switches a server on or off. Off is `"off": true` in its entry; on removes that. No confirmation: the owner confirmed the
    /// program when it was added, and a server that is on does nothing before a chat starts.
    pub fn toggle(&self, name: &str, on: bool) -> Result<Vec<ServerView>, ErrorPayload> {
        let _hold = self.hold();
        servers::parse_one(name, self.entries().get(name).ok_or_else(|| error("other"))?).map_err(|_| error("other"))?;
        self.settings
            .mcp_edit(|list| {
                let entry = list.get_mut(name).and_then(Value::as_object_mut).ok_or("there is no such server")?;
                if on {
                    entry.remove("off");
                } else {
                    entry.insert("off".into(), Value::Bool(true));
                }
                Ok(())
            })
            .map_err(|_| error("other"))?;
        if !on {
            servers::changed(&self.data, name);
        }
        board::clear(name);
        Ok(self.list())
    }

    /// Takes a server out of the list; its entry and its secret file are kept here for Undo only
    pub fn remove(&self, name: &str) -> Result<Vec<ServerView>, ErrorPayload> {
        let _hold = self.hold();
        let entry = self.entries().get(name).cloned().ok_or_else(|| error("other"))?;
        let secrets = read_secret_bytes(&self.data, name);
        self.drop_from_bots(name)?;
        self.settings
            .mcp_edit(|list| list.remove(name).map(drop).ok_or("there is no such server"))
            .map_err(|_| error("other"))?;
        remove_secret_file(&self.data, name);
        servers::changed(&self.data, name);
        board::clear(name);
        let mut all = self.stash();
        Self::drop_removed(all.insert(name.to_owned(), Removed { entry, secrets, at: Instant::now() }));
        drop(all);
        Ok(self.list())
    }

    /// Puts back what `remove` took, as it was (the entry and the secret file's bytes), unless the name is in use now
    pub fn undo(&self, name: &str) -> Result<Vec<ServerView>, ErrorPayload> {
        let _hold = self.hold();
        let mut all = self.stash();
        let Some(removed) = all.get(name) else { return Err(error("other")) };
        if self.entries().keys().any(|k| k.eq_ignore_ascii_case(name)) {
            return Err(error("name_taken"));
        }
        // a server added since the removal may have taken its place in the list: Undo never goes over the limit
        if self.entries().len() >= servers::MAX_SERVERS {
            return Err(error("too_many"));
        }
        self.drop_from_bots(name)?; // Undo brings the server back, not the bots' switches
        if let Some(bytes) = &removed.secrets {
            write_secret_file(&self.data, name, bytes).map_err(|_| error("other"))?;
        }
        let entry = removed.entry.clone();
        if self.settings.mcp_edit(|list| { list.insert(name.to_owned(), entry); Ok(()) }).is_err() {
            remove_secret_file(&self.data, name);
            return Err(error("other"));
        }
        Self::drop_removed(all.remove(name));
        drop(all);
        Ok(self.list())
    }

    /// The Undo time is over: drop the copy
    pub fn forget(&self, name: &str) {
        let _hold = self.hold();
        let mut all = self.stash();
        Self::drop_removed(all.remove(name));
    }

    /// At app start: a secret file that no entry has (a quit between a change and its end) is removed, and so is a temp file a
    /// crash left. Nothing is removed when the settings file cannot be read as it is.
    pub fn sweep(&self) {
        let _hold = self.hold();
        let Some(names) = self.settings.mcp_names() else { return };
        let dir = self.data.join("mcp-secrets");
        let Ok(meta) = std::fs::symlink_metadata(&dir) else { return };
        if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } {
            return;
        }
        let Ok(read) = std::fs::read_dir(&dir) else { return };
        for item in read.flatten() {
            let file = item.file_name();
            let Some(file) = file.to_str() else { continue };
            let stray = match (file.strip_suffix(".json"), file.starts_with('.') && file.ends_with(".tmp")) {
                (_, true) => true,
                (Some(stem), _) => servers::name_ok(stem) && !names.iter().any(|n| n == stem),
                _ => false,
            };
            if stray && !item.file_type().is_ok_and(|t| t.is_dir()) {
                let _ = std::fs::remove_file(item.path());
            }
        }
    }
}

#[tauri::command]
pub fn mcp_servers_list(state: tauri::State<'_, Arc<McpAdmin>>) -> Vec<ServerView> {
    state.list()
}

#[tauri::command]
pub fn mcp_server_edit_info(state: tauri::State<'_, Arc<McpAdmin>>, name: String) -> Result<Vec<EnvInfo>, ErrorPayload> {
    state.edit_info(&name)
}

/// Add or edit one server. The Mac's confirmation blocks until the owner answers, so this runs off the main thread.
#[tauri::command]
pub async fn mcp_server_save(state: tauri::State<'_, Arc<McpAdmin>>, input: SaveInput) -> Result<Vec<ServerView>, ErrorPayload> {
    let admin = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || admin.save(input)).await.map_err(|_| error("other"))?
}

#[tauri::command]
pub fn mcp_server_toggle(state: tauri::State<'_, Arc<McpAdmin>>, name: String, on: bool) -> Result<Vec<ServerView>, ErrorPayload> {
    state.toggle(&name, on)
}

#[tauri::command]
pub fn mcp_server_remove(state: tauri::State<'_, Arc<McpAdmin>>, name: String) -> Result<Vec<ServerView>, ErrorPayload> {
    state.remove(&name)
}

#[tauri::command]
pub fn mcp_server_undo(state: tauri::State<'_, Arc<McpAdmin>>, name: String) -> Result<Vec<ServerView>, ErrorPayload> {
    state.undo(&name)
}

#[tauri::command]
pub fn mcp_server_forget(state: tauri::State<'_, Arc<McpAdmin>>, name: String) {
    state.forget(&name);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::sync::atomic::AtomicUsize;

    const SECRET: &str = "s3cr3t-value-123";
    const NEW_SECRET: &str = "n3w-value-456";
    /// a program every Mac has, that is no shell and that only the system can change
    const PROGRAM: &str = "/usr/bin/perl";

    /// A folder of its own (removed when the test ends, also when it fails)
    struct Base(PathBuf);

    impl Base {
        fn new() -> Self {
            static N: AtomicUsize = AtomicUsize::new(0);
            // a program saved by a test lies here, so it must pass the owner's-chain rule: the temp folder of a Mac does, but /tmp of
            // a Linux runner (open to all) does not by design, so the build folder is the next place (as in the tests of `servers`)
            let parent = [std::env::temp_dir(), Path::new(env!("CARGO_MANIFEST_DIR")).join("target")]
                .into_iter()
                .filter_map(|p| std::fs::canonicalize(p).ok())
                .find(|p| servers::chain_safe(p))
                .expect("a folder that only the owner and root can change");
            let dir = parent.join(format!("thoth-s27-admin-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Base {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    type Asked = Arc<Mutex<Vec<(String, String, &'static str)>>>;

    struct T {
        base: Base,
        admin: Arc<McpAdmin>,
        settings: Arc<Settings>,
        asked: Asked,
        yes: Arc<std::sync::atomic::AtomicBool>,
    }

    impl T {
        fn new() -> Self {
            let base = Base::new();
            let settings = Arc::new(Settings::at(&base.0));
            let (asked, yes): (Asked, _) = (Arc::default(), Arc::new(std::sync::atomic::AtomicBool::new(true)));
            let (log, answer) = (asked.clone(), yes.clone());
            let confirm: Confirm = Arc::new(move |ask| {
                log.lock().unwrap().push((ask.title.clone(), ask.body.clone(), ask.ok));
                answer.load(Ordering::SeqCst)
            });
            let admin = Arc::new(McpAdmin::new(settings.clone(), base.0.clone(), confirm).with_guard(Duration::ZERO, Duration::ZERO));
            Self { base, admin, settings, asked, yes }
        }
        fn dir(&self) -> &Path {
            &self.base.0
        }
        fn input(&self, name: &str) -> SaveInput {
            SaveInput { name: name.into(), edit: None, program: Some(PROGRAM.into()), args: Some(vec!["a b".into(), "it's".into(), "--x".into()]), env: vec![EnvIn { name: "TOKEN".into(), value: Some(SECRET.into()) }] }
        }
        fn names(&self) -> Vec<String> {
            self.admin.list().into_iter().map(|s| s.name).collect()
        }
        fn secret_file(&self, name: &str) -> PathBuf {
            self.dir().join("mcp-secrets").join(format!("{name}.json"))
        }
        fn entry(&self, name: &str) -> Value {
            self.settings.mcp_servers()[name].clone()
        }
        /// every file of the folder, as text: what a leak of a value into a file would show
        fn everything_but_the_secrets(&self) -> String {
            let mut all = String::new();
            for item in std::fs::read_dir(self.dir()).unwrap().flatten() {
                if item.path().is_file() {
                    all.push_str(&std::fs::read_to_string(item.path()).unwrap_or_default());
                }
            }
            all
        }
    }

    fn kind(e: Result<Vec<ServerView>, ErrorPayload>) -> &'static str {
        e.err().expect("must be refused").kind
    }

    #[test]
    fn an_add_shows_the_full_line_on_the_mac_then_writes_the_entry_and_the_secret_apart() {
        let t = T::new();
        let list = t.admin.save(t.input("notes")).unwrap();
        assert_eq!(list, [ServerView { name: "notes".into(), status: "on", why: None }]);
        let asked = t.asked.lock().unwrap();
        assert_eq!(asked.len(), 1);
        let (title, body, ok) = &asked[0];
        assert_eq!((title.as_str(), *ok), ("Add the server notes?", "Add Server"));
        assert_eq!(
            body,
            "Thoth will run this program on this Mac, outside Claude, when a Claude folder chat starts.\n\nProgram: /usr/bin/perl 'a b' 'it'\\''s' --x\nVariables it gets: TOKEN (value hidden)\nFiles it may read: none\n\nKeep the server\u{2019}s code outside any folder you use for chats."
        );
        assert!(!format!("{asked:?}").contains(SECRET), "the dialog never shows a value");
        // the entry has the program and the names; the value is in the 0600 file of a 0700 folder, and nowhere else
        assert_eq!(t.entry("notes"), json!({"command": PROGRAM, "args": ["a b", "it's", "--x"], "env": ["TOKEN"]}));
        assert!(!t.everything_but_the_secrets().contains(SECRET), "not in settings.json or its .bak");
        let file = t.secret_file("notes");
        assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(file.parent().unwrap()).unwrap().mode() & 0o777, 0o700);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), json!({"TOKEN": SECRET}).to_string());
        assert!(!format!("{list:?}{}", serde_json::to_string(&list).unwrap()).contains(SECRET));
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1, "no temp file is left");
    }

    /// An admin with the real guard (an OK needs 1 s, a refusal cools off for 10 s) over a confirmation that answers `yes` after `after`
    fn guarded(after: Duration, min_read: Duration, cool_off: Duration) -> (T, Arc<std::sync::atomic::AtomicUsize>) {
        let t = T::new();
        let shown = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = shown.clone();
        let confirm: Confirm = Arc::new(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(after);
            true
        });
        let admin = Arc::new(McpAdmin::new(t.settings.clone(), t.dir().to_path_buf(), confirm).with_guard(min_read, cool_off));
        (T { admin, ..t }, shown)
    }

    #[test]
    fn an_ok_that_comes_before_anyone_could_read_is_a_cancel_and_the_dialog_then_waits() {
        let (t, shown) = guarded(Duration::ZERO, Duration::from_millis(300), Duration::from_secs(30));
        assert_eq!(kind(t.admin.save(t.input("notes"))), "declined", "an OK at once (a Return meant for another window)");
        assert!(t.names().is_empty() && !t.secret_file("notes").exists());
        // asked again at once: refused without showing the dialog again
        assert_eq!(kind(t.admin.save(t.input("notes"))), "wait", "not asked again: the page says to wait, not that the owner refused");
        assert_eq!(shown.load(Ordering::SeqCst), 1, "no second dialog while it cools off");
        assert!(t.names().is_empty());
    }

    #[test]
    fn an_ok_after_the_time_to_read_counts_and_a_refusal_cools_off_only_for_its_time() {
        let (t, shown) = guarded(Duration::from_millis(120), Duration::from_millis(60), Duration::from_millis(150));
        assert_eq!(t.admin.save(t.input("notes")).unwrap().len(), 1, "a slow OK confirms");
        // a refusal: the next ask within the quiet time is not shown, a later one is
        let (t, shown2) = guarded(Duration::ZERO, Duration::from_millis(60), Duration::from_millis(150));
        assert_eq!(kind(t.admin.save(t.input("a"))), "declined");
        assert_eq!(kind(t.admin.save(t.input("b"))), "wait");
        assert_eq!(shown2.load(Ordering::SeqCst), 1);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(kind(t.admin.save(t.input("c"))), "declined");
        assert_eq!(shown2.load(Ordering::SeqCst), 2, "after the quiet time the dialog is shown again");
        assert_eq!(shown.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn nothing_is_written_when_the_owner_does_not_confirm() {
        let t = T::new();
        t.yes.store(false, Ordering::SeqCst);
        assert_eq!(kind(t.admin.save(t.input("notes"))), "declined");
        assert_eq!(t.asked.lock().unwrap().len(), 1);
        assert!(t.names().is_empty());
        assert!(!t.secret_file("notes").exists());
        assert!(!t.dir().join("settings.json").exists(), "not even a settings file");
    }

    #[test]
    fn a_save_that_is_refused_never_asks_and_never_writes() {
        let t = T::new();
        let with = |change: &dyn Fn(&mut SaveInput)| {
            let mut i = t.input("notes");
            change(&mut i);
            t.admin.save(i)
        };
        let cases: Vec<(&str, &str, Box<dyn Fn(&mut SaveInput)>)> = vec![
            ("a name with a space", "name_invalid", Box::new(|i| i.name = "no tes".into())),
            ("an empty name", "name_invalid", Box::new(|i| i.name = String::new())),
            ("a name with a dot", "name_invalid", Box::new(|i| i.name = "a.b".into())),
            ("Thoth's own name", "name_reserved", Box::new(|i| i.name = "Thoth".into())),
            ("a program that is not a full path", "program_missing", Box::new(|i| i.program = Some("perl".into()))),
            ("a program that is not there", "program_missing", Box::new(|i| i.program = Some("/usr/bin/no-such-thoth-program".into()))),
            ("a folder as the program", "program_missing", Box::new(|i| i.program = Some("/usr/bin".into()))),
            ("a program that cannot run", "program_missing", Box::new(|i| i.program = Some("/etc/hosts".into()))),
            ("a shell", "program_shell", Box::new(|i| i.program = Some("/bin/sh".into()))),
            ("-c", "program_shell", Box::new(|i| i.args = Some(vec!["-c".into(), "x".into()]))),
            ("a line break in the program", "other", Box::new(|i| i.program = Some("/usr/bin/perl\nProgram: /bin/ls".into()))),
            ("a control character in an argument", "other", Box::new(|i| i.args = Some(vec!["a\u{1b}[2J".into()]))),
            ("a right-to-left override in an argument", "other", Box::new(|i| i.args = Some(vec!["a\u{202E}b".into()]))),
            ("a line separator in an argument", "other", Box::new(|i| i.args = Some(vec!["a\u{2028}Variables it gets: none".into()]))),
            ("a zero-width space in an argument", "other", Box::new(|i| i.args = Some(vec!["a\u{200B}b".into()]))),
            ("a no-break space in the program", "other", Box::new(|i| i.program = Some("/usr/bin/perl\u{00A0}".into()))),
            ("a loader variable", "var_not_allowed", Box::new(|i| i.env[0].name = "NODE_OPTIONS".into())),
            ("a core variable", "var_not_allowed", Box::new(|i| i.env[0].name = "PATH".into())),
            ("a variable name twice", "other", Box::new(|i| i.env.push(EnvIn { name: "TOKEN".into(), value: None }))),
            ("a value with a NUL", "other", Box::new(|i| i.env[0].value = Some("a\0b".into()))),
            ("a value that is too long", "other", Box::new(|i| i.env[0].value = Some("x".repeat(MAX_VALUE + 1)))),
            ("a program line too long to read whole", "other", Box::new(|i| i.args = Some(vec!["x".repeat(MAX_LINE_CHARS)]))),
            ("no program on an add", "program_missing", Box::new(|i| i.program = None)),
            ("an edit of a server that is not there", "other", Box::new(|i| i.edit = Some("ghost".into()))),
        ];
        for (what, expected, change) in &cases {
            assert_eq!(kind(with(change.as_ref())), *expected, "{what}");
        }
        assert!(t.asked.lock().unwrap().is_empty(), "the owner is asked about nothing that is refused");
        assert!(t.names().is_empty() && !t.dir().join("settings.json").exists() && !t.dir().join("mcp-secrets").exists());
    }

    #[test]
    fn a_program_that_others_can_change_is_refused() {
        let t = T::new();
        let open = t.dir().join("open");
        std::fs::create_dir(&open).unwrap();
        let program = open.join("server");
        std::fs::write(&program, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
        let mut i = t.input("notes");
        i.program = Some(program.to_string_lossy().into_owned());
        assert_eq!(kind(t.admin.save(i)), "program_unsafe");
        assert!(t.asked.lock().unwrap().is_empty() && t.names().is_empty());
    }

    #[test]
    fn a_name_that_differs_only_in_case_is_taken_and_a_ninth_server_is_refused() {
        let t = T::new();
        t.admin.save(t.input("Notes")).unwrap();
        assert_eq!(kind(t.admin.save(t.input("notes"))), "name_taken");
        for n in 1..8 {
            t.admin.save(t.input(&format!("s{n}"))).unwrap();
        }
        assert_eq!(t.names().len(), 8);
        assert_eq!(kind(t.admin.save(t.input("ninth"))), "too_many");
        // an edit of one of the eight is not an add
        let mut again = t.input("s1");
        again.edit = Some("s1".into());
        again.env[0].value = None;
        t.admin.save(again).unwrap();
        assert_eq!(t.asked.lock().unwrap().len(), 9);
    }

    #[test]
    fn an_edit_keeps_what_it_does_not_replace_and_drops_what_it_removes() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        // the files and the off flag of the entry are the owner's own; an edit never changes them
        t.settings
            .mcp_edit(|list| {
                let entry = list.get_mut("notes").unwrap().as_object_mut().unwrap();
                entry.insert("files".into(), json!(["/usr/share"]));
                entry.insert("env".into(), json!(["TOKEN", "OTHER"]));
                Ok(())
            })
            .unwrap();
        std::fs::write(t.secret_file("notes"), json!({"TOKEN": SECRET, "OTHER": "o"}).to_string()).unwrap();
        assert_eq!(t.admin.edit_info("notes").unwrap(), [EnvInfo { name: "TOKEN".into(), set: true }, EnvInfo { name: "OTHER".into(), set: true }]);
        t.admin.toggle("notes", false).unwrap();
        // no program, no arguments: the saved ones stay; TOKEN kept (no value), OTHER removed, NEW added
        let keep = SaveInput { name: "notes".into(), edit: Some("notes".into()), program: None, args: None, env: vec![EnvIn { name: "TOKEN".into(), value: None }, EnvIn { name: "NEW".into(), value: Some(NEW_SECRET.into()) }] };
        t.admin.save(keep).unwrap();
        assert_eq!(t.entry("notes"), json!({"command": PROGRAM, "args": ["a b", "it's", "--x"], "env": ["TOKEN", "NEW"], "files": ["/usr/share"], "off": true}));
        assert_eq!(std::fs::read_to_string(t.secret_file("notes")).unwrap(), json!({"NEW": NEW_SECRET, "TOKEN": SECRET}).to_string(), "only the names the entry has now");
        let asked = t.asked.lock().unwrap();
        let (title, body, ok) = asked.last().unwrap();
        assert_eq!((title.as_str(), *ok), ("Save changes to notes?", "Save"));
        assert!(body.contains("Files it may read: /usr/share") && body.contains("TOKEN, NEW (values hidden)"), "{body}");
        drop(asked);
        // Replace: a new value for TOKEN
        let replace = SaveInput { name: "notes".into(), edit: Some("notes".into()), program: None, args: None, env: vec![EnvIn { name: "TOKEN".into(), value: Some(NEW_SECRET.into()) }] };
        t.admin.save(replace).unwrap();
        assert_eq!(std::fs::read_to_string(t.secret_file("notes")).unwrap(), json!({"TOKEN": NEW_SECRET}).to_string());
        // no variable has a value: no secret file at all
        let none = SaveInput { name: "notes".into(), edit: Some("notes".into()), program: None, args: None, env: Vec::new() };
        t.admin.save(none).unwrap();
        assert!(!t.secret_file("notes").exists());
        assert!(!t.everything_but_the_secrets().contains(NEW_SECRET) && !t.everything_but_the_secrets().contains(SECRET));
    }

    #[test]
    fn a_new_program_in_an_edit_asks_again_and_a_rename_moves_the_secret() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        let mut moved = t.input("notes2");
        moved.edit = Some("notes".into());
        moved.program = Some("/usr/bin/python3".into());
        moved.args = None;
        moved.env = vec![EnvIn { name: "TOKEN".into(), value: None }];
        t.admin.save(moved).unwrap();
        assert_eq!(t.names(), ["notes2"]);
        assert_eq!(t.entry("notes2"), json!({"command": "/usr/bin/python3", "env": ["TOKEN"]}));
        assert!(!t.secret_file("notes").exists());
        assert_eq!(std::fs::read_to_string(t.secret_file("notes2")).unwrap(), json!({"TOKEN": SECRET}).to_string());
        assert!(t.asked.lock().unwrap().last().unwrap().1.contains("Program: /usr/bin/python3\n"));
    }

    #[test]
    fn a_rename_that_only_changes_the_case_keeps_the_secret() {
        let t = T::new();
        t.admin.save(t.input("Notes")).unwrap();
        let mut renamed = t.input("notes");
        renamed.edit = Some("Notes".into());
        renamed.program = None;
        renamed.env = vec![EnvIn { name: "TOKEN".into(), value: None }];
        t.admin.save(renamed).unwrap();
        assert_eq!(t.names(), ["notes"]);
        // whatever the disk calls the file (it does not tell the two names apart), the value is there and one file only
        let files: Vec<_> = std::fs::read_dir(t.dir().join("mcp-secrets")).unwrap().flatten().collect();
        assert_eq!(files.len(), 1, "one secret file");
        assert_eq!(std::fs::read_to_string(t.secret_file("notes")).unwrap(), json!({"TOKEN": SECRET}).to_string());
        assert_eq!(t.admin.edit_info("notes").unwrap(), [EnvInfo { name: "TOKEN".into(), set: true }]);
    }

    #[test]
    fn an_edit_that_keeps_the_saved_command_refuses_a_line_the_dialog_would_not_show_as_it_is() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        // a settings file edited by hand: an argument with a right-to-left override
        t.settings
            .mcp_edit(|list| {
                list.get_mut("notes").and_then(Value::as_object_mut).unwrap().insert("args".into(), json!(["a\u{202E}b"]));
                Ok(())
            })
            .unwrap();
        let asked = t.asked.lock().unwrap().len();
        let mut keep = t.input("notes");
        keep.edit = Some("notes".into());
        keep.program = None;
        keep.env = vec![EnvIn { name: "TOKEN".into(), value: None }];
        assert_eq!(kind(t.admin.save(keep)), "other");
        assert_eq!(t.asked.lock().unwrap().len(), asked, "the owner is not asked to confirm a line that is not shown as it is");
    }

    #[test]
    fn undo_never_goes_over_the_limit_and_keeps_the_copy_for_later() {
        let t = T::new();
        for i in 0..servers::MAX_SERVERS {
            let mut input = t.input(&format!("s{i}"));
            input.env = Vec::new();
            t.admin.save(input).unwrap();
        }
        t.admin.remove("s0").unwrap();
        let mut input = t.input("extra");
        input.env = Vec::new();
        t.admin.save(input).unwrap();
        assert_eq!(t.names().len(), servers::MAX_SERVERS);
        assert_eq!(kind(t.admin.undo("s0")), "too_many");
        assert_eq!(t.names().len(), servers::MAX_SERVERS, "still 8");
        t.admin.remove("extra").unwrap();
        assert_eq!(t.admin.undo("s0").unwrap().len(), servers::MAX_SERVERS, "with room, Undo works");
    }

    #[test]
    fn a_save_says_nothing_of_the_last_start_of_the_server_before_it() {
        let t = T::new();
        t.admin.save(t.input("zz-board-save")).unwrap();
        servers::board::note::<()>("zz-board-save", Err("the server is gone"));
        assert_eq!(t.admin.list()[0].status, "failed");
        let mut again = t.input("zz-board-save");
        again.edit = Some("zz-board-save".into());
        again.program = None;
        again.env = vec![EnvIn { name: "TOKEN".into(), value: None }];
        let after = t.admin.save(again).unwrap();
        assert_eq!(after[0].status, "on", "a changed entry has not been started yet");
        // a rename: what was said of the old name is gone too
        servers::board::note::<()>("zz-board-save", Err("the server is gone"));
        let mut moved = t.input("zz-board-save2");
        moved.edit = Some("zz-board-save".into());
        moved.program = None;
        moved.env = vec![EnvIn { name: "TOKEN".into(), value: None }];
        t.admin.save(moved).unwrap();
        assert!(servers::board::live("zz-board-save").is_none());
    }

    #[test]
    fn a_change_that_cannot_be_written_puts_the_secret_file_back() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        let before = std::fs::read(t.secret_file("notes")).unwrap();
        // the settings file's folder cannot take a new file now
        std::fs::set_permissions(t.dir(), std::fs::Permissions::from_mode(0o500)).unwrap();
        let mut replace = t.input("notes");
        replace.edit = Some("notes".into());
        replace.program = None;
        replace.env[0].value = Some(NEW_SECRET.into());
        let refused = t.admin.save(replace);
        std::fs::set_permissions(t.dir(), std::fs::Permissions::from_mode(0o700)).unwrap();
        // (as root the folder takes the file anyway: nothing to check then)
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(kind(refused), "other");
            assert_eq!(std::fs::read(t.secret_file("notes")).unwrap(), before, "the value before the save is back");
        }
    }

    #[test]
    fn off_and_on_change_only_the_flag_and_never_ask() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        let (entry, secret) = (t.entry("notes"), std::fs::read(t.secret_file("notes")).unwrap());
        let asked = t.asked.lock().unwrap().len();
        assert_eq!(t.admin.toggle("notes", false).unwrap(), [ServerView { name: "notes".into(), status: "off", why: None }]);
        assert_eq!(t.entry("notes"), json!({"command": PROGRAM, "args": ["a b", "it's", "--x"], "env": ["TOKEN"], "off": true}));
        assert_eq!(t.admin.toggle("notes", true).unwrap()[0].status, "on");
        assert_eq!((t.entry("notes"), std::fs::read(t.secret_file("notes")).unwrap()), (entry, secret));
        assert_eq!(t.asked.lock().unwrap().len(), asked, "no confirmation for on or off");
        assert_eq!(kind(t.admin.toggle("ghost", true)), "other");
        // a server whose entry is refused cannot be switched
        t.settings.mcp_edit(|l| { l.insert("bad".into(), json!({"command": "/bin/sh"})); Ok(()) }).unwrap();
        assert_eq!(kind(t.admin.toggle("bad", true)), "other");
        assert_eq!(t.admin.list().iter().find(|s| s.name == "bad").unwrap().status, "failed");
    }

    #[test]
    fn remove_keeps_a_copy_in_rust_and_undo_puts_back_the_same_bytes() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        t.admin.toggle("notes", false).unwrap();
        t.settings.mcp_edit(|l| { l.get_mut("notes").unwrap().as_object_mut().unwrap().insert("files".into(), json!(["/usr/share"])); Ok(()) }).unwrap();
        let (entry, secret) = (t.entry("notes"), std::fs::read(t.secret_file("notes")).unwrap());
        assert!(t.admin.remove("notes").unwrap().is_empty());
        assert!(!t.secret_file("notes").exists(), "the secret file is gone with the entry");
        assert!(!std::fs::read_to_string(t.dir().join("settings.json")).unwrap().contains("notes"), "not in settings.json");
        assert_eq!(t.admin.undo("notes").unwrap()[0].name, "notes");
        assert_eq!((t.entry("notes"), std::fs::read(t.secret_file("notes")).unwrap()), (entry, secret));
        assert_eq!(std::fs::metadata(t.secret_file("notes")).unwrap().mode() & 0o777, 0o600);
        assert_eq!(kind(t.admin.undo("notes")), "other", "the copy is used once");
    }

    #[test]
    fn undo_is_refused_for_a_name_that_is_in_use_or_after_the_time_is_over() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        t.admin.remove("notes").unwrap();
        t.admin.save({ let mut i = t.input("Notes"); i.env.clear(); i }).unwrap();
        assert_eq!(kind(t.admin.undo("notes")), "name_taken");
        t.admin.remove("Notes").unwrap();
        t.admin.forget("notes");
        assert_eq!(kind(t.admin.undo("notes")), "other", "after forget the copy is gone");
        t.admin.save(t.input("late")).unwrap();
        t.admin.remove("late").unwrap();
        t.admin.removed.lock().unwrap().get_mut("late").unwrap().at = Instant::now() - UNDO_FOR - Duration::from_secs(1);
        assert_eq!(kind(t.admin.undo("late")), "other", "after the time is over");
        assert_eq!(kind(t.admin.undo("never-removed")), "other");
        assert_eq!(kind(t.admin.remove("ghost")), "other");
    }

    #[test]
    fn what_edit_gives_the_screen_is_names_and_whether_a_value_is_saved() {
        let t = T::new();
        let mut i = t.input("notes");
        i.env.push(EnvIn { name: "EMPTY".into(), value: None });
        t.admin.save(i).unwrap();
        let info = t.admin.edit_info("notes").unwrap();
        assert_eq!(info, [EnvInfo { name: "TOKEN".into(), set: true }, EnvInfo { name: "EMPTY".into(), set: false }]);
        let text = serde_json::to_string(&info).unwrap();
        assert_eq!(text, r#"[{"name":"TOKEN","set":true},{"name":"EMPTY","set":false}]"#);
        assert_eq!(kind(t.admin.edit_info("ghost").map(|_| Vec::new())), "other");
    }

    /// A program or a file kept in a bot's folder: not added, and one already on the list says why it is not used
    #[test]
    fn a_server_kept_in_a_bots_folder_is_refused_and_the_list_says_why() {
        let t = T::new();
        let folder = t.dir().join("Thoth/Bots/Maker");
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("server");
        std::fs::copy("/usr/bin/true", &program).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let program = program.to_string_lossy().into_owned();
        let mut i = t.input("notes");
        i.program = Some(program.clone());
        assert_eq!(kind(t.admin.save(i)), "program_in_bot_folder");
        assert!(t.asked.lock().unwrap().is_empty() && t.names().is_empty() && !t.secret_file("notes").exists(), "nothing asked or written");
        t.settings
            .mcp_edit(|l| {
                l.insert("a-program".into(), json!({"command": program}));
                l.insert("b-file".into(), json!({"command": PROGRAM, "files": [folder]}));
                l.insert("c-off".into(), json!({"command": program, "off": true}));
                l.insert("d-ordinary".into(), json!({"command": PROGRAM, "files": ["/usr/share"]}));
                Ok(())
            })
            .unwrap();
        let said: Vec<_> = t.admin.list().into_iter().map(|s| (s.status, s.why)).collect();
        assert_eq!(said, [("failed", Some("bot_folder")), ("failed", Some("bot_folder")), ("off", None), ("on", None)]);
        // the folder that holds `Thoth/Bots`, by where this app makes it
        std::fs::create_dir_all(t.dir().join("Thoth/tools")).unwrap();
        let home = t.dir().to_path_buf();
        let admin = McpAdmin::new(t.settings.clone(), home.clone(), t.admin.confirm.clone()).with_bot_home(Some(home.clone()));
        t.settings
            .mcp_edit(|l| {
                l.clear();
                l.insert("a-thoth".into(), json!({"command": PROGRAM, "files": [home.join("Thoth")]}));
                l.insert("b-tools".into(), json!({"command": PROGRAM, "files": [home.join("Thoth/tools")]}));
                Ok(())
            })
            .unwrap();
        let before = t.settings.mcp_servers();
        let said: Vec<_> = admin.list().into_iter().map(|s| (s.status, s.why)).collect();
        assert_eq!(said, [("failed", Some("bot_folder")), ("on", None)]);
        assert_eq!(t.settings.mcp_servers(), before, "a saved entry is said, not changed");
        t.settings.mcp_edit(|l| { l.insert("b-file".into(), json!({"command": PROGRAM, "files": [folder]})); Ok(()) }).unwrap();
        // an edit cannot keep such a file
        let mut i = t.input("b-file");
        i.edit = Some("b-file".into());
        assert_eq!(kind(t.admin.save(i)), "program_in_bot_folder");
    }

    #[test]
    fn the_status_is_what_a_chat_did_with_the_server() {
        let t = T::new();
        t.admin.save(t.input("zz-board")).unwrap();
        assert_eq!(t.admin.list()[0].status, "on");
        servers::board::note::<()>("zz-board", Err("the server is gone"));
        assert_eq!((t.admin.list()[0].status, t.admin.list()[0].why), ("failed", Some("start")));
        servers::board::note::<()>("zz-board", Err("the tool list is not usable"));
        assert_eq!(t.admin.list()[0].why, Some("tools"));
        servers::board::note::<()>("zz-board", Err("the command is not there"));
        assert_eq!(t.admin.list()[0].why, Some("other"));
        servers::board::running("zz-board", 1);
        assert_eq!(t.admin.list()[0].status, "running");
        servers::board::running("zz-board", -1);
        servers::board::note::<()>("zz-board", Err("the server is gone"));
        // a change of the server: what was said of its last start is not about this entry
        t.admin.toggle("zz-board", false).unwrap();
        t.admin.toggle("zz-board", true).unwrap();
        assert_eq!(t.admin.list()[0].status, "on");
        // off wins over anything a chat did
        servers::board::running("zz-board", 1);
        t.admin.toggle("zz-board", false).unwrap();
        assert_eq!(t.admin.list()[0].status, "off");
        servers::board::running("zz-board", -1);
    }

    #[test]
    fn the_start_up_sweep_removes_only_secret_files_that_no_entry_has() {
        let t = T::new();
        t.admin.save(t.input("kept")).unwrap();
        t.admin.save(t.input("gone")).unwrap();
        let dir = t.dir().join("mcp-secrets");
        std::fs::write(dir.join(".left.1.0.tmp"), "x").unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        std::fs::write(dir.join("bad name.json"), "x").unwrap();
        std::os::unix::fs::symlink("/usr/bin", dir.join("link.json")).unwrap();
        std::fs::create_dir(dir.join("dir.json")).unwrap();
        // "gone" lost its entry (a quit while Undo was open)
        t.settings.mcp_edit(|l| l.remove("gone").map(drop).ok_or("no")).unwrap();
        t.admin.sweep();
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["bad name.json", "dir.json", "kept.json", "notes.txt"], "the link too is removed (itself, not what it points to)");
        assert!(std::path::Path::new("/usr/bin").is_dir());
    }

    #[test]
    fn nothing_is_swept_when_the_settings_cannot_be_read_as_they_are() {
        let t = T::new();
        t.admin.save(t.input("kept")).unwrap();
        for bad in ["not json", "[]", r#"{"mcpServers": 5}"#] {
            std::fs::write(t.dir().join("settings.json"), bad).unwrap();
            t.admin.sweep();
            assert!(t.secret_file("kept").exists(), "{bad}");
        }
        std::fs::remove_file(t.dir().join("settings.json")).unwrap();
        t.admin.sweep();
        assert!(t.secret_file("kept").exists(), "no settings file");
        // a list that is not an object is not wiped by a change either
        std::fs::write(t.dir().join("settings.json"), r#"{"mcpServers": 5}"#).unwrap();
        assert_eq!(kind(t.admin.save(t.input("other"))), "other");
        assert_eq!(std::fs::read_to_string(t.dir().join("settings.json")).unwrap(), r#"{"mcpServers": 5}"#);
    }

    #[test]
    fn a_secret_file_is_written_new_and_never_through_a_link() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        let target = t.dir().join("victim");
        std::fs::write(&target, "mine").unwrap();
        std::fs::remove_file(t.secret_file("notes")).unwrap();
        std::os::unix::fs::symlink(&target, t.secret_file("notes")).unwrap();
        let mut replace = t.input("notes");
        replace.edit = Some("notes".into());
        replace.program = None;
        t.admin.save(replace).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "mine", "the link's target is not written");
        assert!(std::fs::symlink_metadata(t.secret_file("notes")).unwrap().is_file(), "the link itself is replaced");
        // a folder that others can use is not used
        std::fs::set_permissions(t.dir().join("mcp-secrets"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut again = t.input("more");
        again.env[0].value = Some(NEW_SECRET.into());
        assert_eq!(kind(t.admin.save(again)), "other");
        assert!(!t.secret_file("more").exists());
    }

    #[test]
    fn the_form_cannot_send_more_than_the_form_has() {
        let ok: SaveInput = serde_json::from_value(json!({"name": "a", "program": PROGRAM, "args": [], "env": [{"name": "T", "value": "v"}, {"name": "U"}]})).unwrap();
        assert_eq!(ok.env.len(), 2);
        for extra in [json!({"name": "a", "env": [], "url": "https://x"}), json!({"name": "a", "env": [], "files": ["/"]}), json!({"name": "a", "env": [], "off": true}), json!({"name": "a", "env": [{"name": "T", "x": 1}]})] {
            assert!(serde_json::from_value::<SaveInput>(extra).is_err());
        }
    }

    /// The commands through the app's own IPC: shapes, names only, and the value in no reply
    #[test]
    fn the_commands_answer_with_names_and_statuses_and_a_refusal_with_a_kind() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tauri::Manager;
        let t = T::new();
        let app = crate::with_commands(mock_builder()).manage(t.admin.clone()).build(mock_context(noop_assets())).unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        let call = |cmd: &str, body: Value| -> Result<Value, Value> {
            let request = tauri::webview::InvokeRequest {
                cmd: cmd.into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: tauri::ipc::InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.into(),
            };
            tauri::test::get_ipc_response(&webview, request).map(|b| b.deserialize::<Value>().unwrap())
        };
        assert_eq!(call("mcp_servers_list", json!({})).unwrap(), json!([]));
        let saved = call("mcp_server_save", json!({"input": {"name": "notes", "program": PROGRAM, "args": ["--x"], "env": [{"name": "TOKEN", "value": SECRET}]}})).unwrap();
        assert_eq!(saved, json!([{"name": "notes", "status": "on"}]));
        assert_eq!(call("mcp_server_edit_info", json!({"name": "notes"})).unwrap(), json!([{"name": "TOKEN", "set": true}]));
        assert_eq!(call("mcp_server_toggle", json!({"name": "notes", "on": false})).unwrap(), json!([{"name": "notes", "status": "off"}]));
        assert_eq!(call("mcp_server_remove", json!({"name": "notes"})).unwrap(), json!([]));
        assert_eq!(call("mcp_server_undo", json!({"name": "notes"})).unwrap(), json!([{"name": "notes", "status": "off"}]));
        assert_eq!(call("mcp_server_forget", json!({"name": "notes"})).unwrap(), Value::Null);
        t.yes.store(false, Ordering::SeqCst);
        let declined = call("mcp_server_save", json!({"input": {"name": "two", "program": PROGRAM, "env": [{"name": "TOKEN", "value": SECRET}]}})).unwrap_err();
        assert_eq!(declined["kind"], "declined");
        let bad = call("mcp_server_save", json!({"input": {"name": "two", "program": PROGRAM, "env": [], "command": "/bin/sh"}})).unwrap_err();
        assert!(!bad.to_string().contains(SECRET) && !declined.to_string().contains(SECRET));
        // the webview cannot hand an entry back or ask for the secret files
        for (cmd, body) in [("mcp_server_undo", json!({"name": "x", "entry": {"command": PROGRAM}})), ("mcp_server_toggle", json!({"name": "x", "on": true, "env": {}}))] {
            let _ = call(cmd, body); // extra keys of a command's own arguments are ignored by Tauri; they reach nothing
        }
        assert!(app.state::<Arc<McpAdmin>>().list().iter().all(|s| s.name == "notes"));
    }

    /// The bot store of the folder, with one bot that has `mcp`; `chat_mcp("chat-1")` is what a chat made then may use
    fn bot_with(t: &T, mcp: &[&str]) -> (crate::bots::Bots, String) {
        use crate::bots::{Bot, Bots};
        let bots = Bots::at(t.dir());
        let id = bots.add(&Bot { name: "Maker".into(), mcp: mcp.iter().map(|n| (*n).into()).collect(), ..Bot::default_bot() }).unwrap().id;
        bots.bind("chat-1", &id).unwrap();
        (bots, id)
    }

    /// (the bot's names, the started chat's names)
    fn may_use(bots: &crate::bots::Bots, id: &str) -> (Vec<String>, Vec<String>) {
        (bots.find(id).unwrap().mcp, bots.chat_mcp("chat-1"))
    }

    #[test]
    fn s33_p2_a_removed_server_leaves_every_bot_and_does_not_come_back_by_its_name() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        t.admin.save(t.input("files")).unwrap();
        let (bots, id) = bot_with(&t, &["notes", "files"]);
        t.admin.remove("notes").unwrap();
        let left = (vec!["files".to_owned()], vec!["files".to_owned()]);
        assert_eq!(may_use(&bots, &id), left);
        t.admin.undo("notes").unwrap();
        assert_eq!(may_use(&bots, &id), left, "Undo brings the server back, not the bot's switch");
        t.admin.remove("notes").unwrap();
        t.admin.save(t.input("notes")).unwrap();
        assert_eq!(may_use(&bots, &id), left, "the same name added again is a new server");
    }

    #[test]
    fn s33_p2_a_rename_and_an_add_never_hand_a_bot_a_server_by_a_stale_name() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        // "later" is a name the bot has and the list does not (settings.json edited by hand)
        let (bots, id) = bot_with(&t, &["notes", "later"]);
        t.admin.save(t.input("later")).unwrap();
        assert_eq!(bots.find(&id).unwrap().mcp, ["notes"]);
        // an edit that keeps the name changes no bot
        t.admin.save(SaveInput { edit: Some("notes".into()), ..t.input("notes") }).unwrap();
        assert_eq!(bots.find(&id).unwrap().mcp, ["notes"]);
        t.admin.save(SaveInput { edit: Some("notes".into()), ..t.input("papers") }).unwrap();
        assert_eq!(may_use(&bots, &id), (vec![], vec![]), "a rename: neither the old name nor the new one");
    }

    #[test]
    fn s33_p2_a_change_that_stops_half_way_never_leaves_a_bot_with_more() {
        let t = T::new();
        t.admin.save(t.input("notes")).unwrap();
        let (bots, id) = bot_with(&t, &["notes"]);
        let had = (vec!["notes".to_owned()], vec!["notes".to_owned()]);
        let fail = || t.admin.bots.fail_write.store(true, Ordering::SeqCst);

        fail(); // bots.json cannot be written: nothing changes
        assert_eq!(kind(t.admin.remove("notes")), "bot_unsafe");
        assert_eq!((t.names(), may_use(&bots, &id)), (vec!["notes".to_owned()], had));

        // settings.json cannot be written after the bots were: the server stays, the bots lost it
        std::fs::set_permissions(t.dir(), std::fs::Permissions::from_mode(0o500)).unwrap();
        let refused = t.admin.remove("notes");
        std::fs::set_permissions(t.dir(), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(kind(refused), "other");
        assert_eq!((t.names(), may_use(&bots, &id)), (vec!["notes".to_owned()], (vec![], vec![])));

        // a refused bot file: no add and no remove, but the server can still be switched off
        std::fs::write(t.dir().join("bots/mcp.json"), "{").unwrap();
        assert_eq!(kind(t.admin.remove("notes")), "bot_unsafe");
        assert_eq!(kind(t.admin.save(t.input("files"))), "bot_unsafe");
        assert_eq!(t.names(), ["notes"]);
        assert!(!t.secret_file("files").exists(), "no value was written for a refused add");
        assert_eq!(t.admin.toggle("notes", false).unwrap()[0].status, "off");
    }
}
