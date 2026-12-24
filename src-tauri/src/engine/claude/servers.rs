//! S27 PR 1: the owner's own MCP servers, run by Thoth for a Claude folder chat (story `docs/stories/S27-claude-mcp.md`).
//!
//! The CLI never starts a server (X1). Thoth starts each one itself, as a child of the app under a narrow Seatbelt profile,
//! and answers the CLI's `mcp_message`s for it by `server_name` (the same SDK-server path the `thoth` server uses). What this
//! file holds:
//! - [`parse`]: the server list (a Thoth settings value, never the CLI's or Codex's) checked entry by entry; an entry that does
//!   not pass is left out, never repaired (X4: names; shells and `-c` refused; a command is an absolute path).
//! - [`Server`]: one running server: the sandbox, the clean environment (CORE_ENV and the variables it names, from the
//!   0600 secret file), the JSON-RPC session, the tool list checked once at start, a call with a time limit. The server's
//!   own requests (`elicitation/create`, `sampling/createMessage`, `roots/list`, `ping`) are answered here with fixed answers
//!   and never forwarded; its notifications are dropped.
//! - [`Bridge`]: the servers that started, the tools the owner's chat may use (fixed at start), and the one-use allows that tie a
//!   `tools/call` to the card the owner answered for exactly its (server, tool, raw arguments).
//!
//! No secret is ever written to argv, a log, the screen or an IPC reply: a value is read from its file into the child's
//! environment and nowhere else; `Debug` is not derived for anything that holds one.
use super::mcp;
use crate::bots::{Bots, Who};
use crate::settings::Settings;
use crate::workspace::{Activity, plain};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// Servers one chat runs, tools one server may list, and how much a tool list may weigh
pub(super) const MAX_SERVERS: usize = 8;
const MAX_TOOLS: usize = 64;
const MAX_LIST_BYTES: usize = 256 * 1024;
const MAX_SCHEMA_BYTES: usize = 32 * 1024;
const MAX_DESCRIPTION_CHARS: usize = 2000;
/// The longest the model's name for a tool may be (`mcp__<server>__<tool>`)
const MAX_FULL_NAME: usize = 64;
/// One line of a server, and the secret file
const MAX_LINE: usize = 1 << 20;
pub(super) const MAX_SECRET_FILE: u64 = 64 * 1024;
pub(super) const MAX_SECRET_VALUE: usize = 8 * 1024;
/// What Claude is given of one call's answer
const MAX_RESULT_BYTES: usize = 64 * 1024;
/// The arguments of one call (the CLI's own message is cut at 64 KiB)
pub(super) const MAX_ARGUMENTS_BYTES: usize = 32 * 1024;
/// Messages of a server that one request reads before it gives up (a flood of notifications is no answer)
const MAX_NOISE: usize = 10_000;
/// A request while a server starts (a first `npx` may download), and one call
const START_TIMEOUT: Duration = Duration::from_secs(60);
pub(super) const CALL_TIMEOUT: Duration = Duration::from_secs(120);
const TICK: Duration = Duration::from_millis(25);
/// The pages of `tools/list` that are followed
const MAX_PAGES: usize = 4;
/// Open allows that wait for their `tools/call`
const MAX_OPEN_ALLOWS: usize = 16;

/// Shells and the programs that run any program: not a server's command (X4)
const SHELLS: [&str; 11] = ["sh", "bash", "zsh", "dash", "ksh", "csh", "tcsh", "fish", "env", "osascript", "xargs"];

/// One entry of the owner's list, checked
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Config {
    pub name: String,
    /// an absolute path
    pub command: PathBuf,
    pub args: Vec<String>,
    /// the names of the variables the server gets; their values are in its secret file, never here
    pub env: Vec<String>,
    /// the server's own files it may read (absolute paths), besides the runtime's install folder
    pub files: Vec<PathBuf>,
    /// the owner switched it off: checked like any entry, but never prepared, its secret file never read, and not in a chat's
    /// server or tool set (the entry's `"off": true`; it applies to new chats)
    pub off: bool,
}

/// X4: `^[A-Za-z0-9-]{1,64}$`, never `thoth` (any case). The CLI changes any other character of a name to `_`, so a name
/// that passes is the name the model sees; `__` cannot occur.
pub(super) fn name_ok(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && !name.eq_ignore_ascii_case(mcp::SERVER)
}

/// A tool's own name: `^[A-Za-z0-9_-]{1,64}$`
fn tool_name_ok(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn text_ok(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && !text.contains('\0')
}

/// Variables that make an interpreter load other code or settings (a server run by node, python, perl, ruby or a shell would run
/// what they name): never a server's variable (Security P1)
const LOADER_ENV: [&str; 12] = ["NODE_OPTIONS", "NODE_PATH", "PYTHONPATH", "PYTHONHOME", "PYTHONSTARTUP", "PERL5OPT", "PERL5LIB", "PERLLIB", "RUBYOPT", "RUBYLIB", "BASH_ENV", "ENV"];

/// The entry of one server, or why it is refused
pub(super) fn parse_one(name: &str, entry: &Value) -> Result<Config, &'static str> {
    if !name_ok(name) {
        return Err("the name is not allowed");
    }
    let object = entry.as_object().ok_or("the entry is not an object")?;
    if object.keys().any(|k| !matches!(k.as_str(), "command" | "args" | "env" | "files" | "off")) {
        return Err("the entry has a field that is not known");
    }
    // `off` is a plain true or false; anything else is a refused entry (it must never read as "on" by mistake)
    let off = match object.get("off") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("off is not true or false"),
    };
    let command = object.get("command").and_then(Value::as_str).filter(|c| text_ok(c, 4096)).ok_or("the command is missing")?;
    let command = PathBuf::from(command);
    if !command.is_absolute() {
        return Err("the command is not an absolute path");
    }
    let base = command.file_name().and_then(|n| n.to_str()).ok_or("the command has no file name")?;
    if SHELLS.contains(&base) {
        return Err("a shell is not a server");
    }
    let strings = |key: &str, max_len: usize| -> Result<Vec<String>, &'static str> {
        match object.get(key) {
            None => Ok(Vec::new()),
            Some(Value::Array(all)) if all.len() <= 32 => all.iter().map(|v| v.as_str().filter(|s| text_ok(s, max_len)).map(str::to_owned).ok_or("a list has an entry that is not usable")).collect(),
            Some(_) => Err("a list is not a short list of texts"),
        }
    };
    let args = strings("args", 4096)?;
    if args.iter().any(|a| a == "-c") {
        return Err("a command string is not an argument of a server");
    }
    let env = strings("env", 128)?;
    if env.iter().any(|n| !crate::workspace::env_name(n) || crate::workspace::CORE_ENV.contains(&n.as_str()) || n.starts_with("DYLD_") || n.starts_with("LD_") || LOADER_ENV.contains(&n.as_str())) {
        return Err("a variable name is not allowed");
    }
    let files: Vec<PathBuf> = strings("files", 4096)?.into_iter().map(PathBuf::from).collect();
    if files.iter().any(|f| !f.is_absolute()) {
        return Err("a file is not an absolute path");
    }
    Ok(Config { name: name.to_owned(), command, args, env, files, off })
}

/// The owner's list: an object of `name: entry`. An entry that fails is left out and named with its reason; at most
/// [`MAX_SERVERS`] are kept (sorted by name). Anything else than an object is an empty list.
pub(super) fn parse(list: &Value) -> (Vec<Config>, Vec<(String, &'static str)>) {
    let (mut kept, mut refused) = (Vec::new(), Vec::new());
    for (name, entry) in list.as_object().into_iter().flatten() {
        match parse_one(name, entry) {
            Ok(_) if kept.len() >= MAX_SERVERS => refused.push((name.clone(), "too many servers")),
            Ok(config) => kept.push(config),
            Err(why) => refused.push((name.clone(), why)),
        }
    }
    (kept, refused)
}

/// Is any server of the list on (checked and not switched off)? With none, no chat has a bridge at all
pub(super) fn any_on(list: &Value) -> bool {
    parse(list).0.iter().any(|c| !c.off)
}

/// What the owner's list can say of a server beyond its entry: a chat of this run has it running, or its last start failed.
/// Names, counts and fixed kinds only (never the server's own text). Lost when the app quits: a new run starts with none.
pub(super) mod board {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    /// name → (chats that have it running, kind of the last failed start)
    static BOARD: Mutex<BTreeMap<String, (usize, Option<&'static str>)>> = Mutex::new(BTreeMap::new());

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(in crate::engine::claude) enum Live {
        Running,
        /// the kind is a key of the screen's words: `start`, `tools` or `other`
        Failed(&'static str),
    }

    fn all() -> std::sync::MutexGuard<'static, BTreeMap<String, (usize, Option<&'static str>)>> {
        BOARD.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(in crate::engine::claude) fn running(name: &str, by: isize) {
        let mut all = all();
        let at = all.entry(name.to_owned()).or_default();
        at.0 = at.0.saturating_add_signed(by);
        if by > 0 {
            at.1 = None;
        }
    }

    fn kind_of(why: &str) -> &'static str {
        if why.contains("tool") {
            "tools"
        } else if why.starts_with("the server") || why == "timeout" || why == "stopped" {
            "start"
        } else {
            "other"
        }
    }

    /// Notes how one start went: a failure is the last one of that server until it runs or the owner changes it
    pub(in crate::engine::claude) fn note<T>(name: &str, started: Result<T, &'static str>) -> Option<T> {
        match started {
            Ok(v) => Some(v),
            Err(why) => {
                // a stop by the owner is no failure of the server
                if why != "stopped" {
                    all().entry(name.to_owned()).or_default().1 = Some(kind_of(why));
                }
                None
            }
        }
    }

    pub(in crate::engine::claude) fn live(name: &str) -> Option<Live> {
        let all = all();
        let (count, failed) = all.get(name)?;
        if *count > 0 { Some(Live::Running) } else { failed.map(Live::Failed) }
    }

    /// The owner changed the server (edit, off, remove): what was said of its last start is not about this entry any more
    pub(in crate::engine::claude) fn clear(name: &str) {
        if let Some(at) = all().get_mut(name) {
            at.1 = None;
        }
    }
}

/// S33 (Security L1): the owner's saves and removals of server names in this run, numbered, so that a running chat sees one
/// that left the entry as it was (removed and added again, or a new secret value)
static CHANGES: std::sync::Mutex<(u64, BTreeMap<(PathBuf, String), u64>)> = std::sync::Mutex::new((0, BTreeMap::new()));

fn changes() -> std::sync::MutexGuard<'static, (u64, BTreeMap<(PathBuf, String), u64>)> {
    CHANGES.lock().unwrap_or_else(|e| e.into_inner())
}

/// The owner switched off, saved or removed `name` in the list of the app's data folder `data`: no open chat may call it
/// again, and its program is ended in every chat that runs it, with a call that is under way (Security L1 and I28)
pub(super) fn changed(data: &Path, name: &str) {
    {
        let mut all = changes();
        all.0 += 1;
        let at = all.0;
        all.1.insert((data.to_path_buf(), name.to_owned()), at);
    }
    for run in running().iter_mut().filter(|run| run.data == data && run.name == name) {
        run.ended.store(true, Ordering::SeqCst);
        // SAFETY: a server leaves the list, under the lock held here, before it is reaped, so the group id is still ours.
        unsafe { libc::kill(-run.group, libc::SIGKILL) };
        // I38: the screen stops saying it runs now, not when the chat closes
        if std::mem::take(&mut run.counted) {
            board::running(&run.name, -1);
        }
    }
}

fn changed_since(data: &Path, name: &str, since: u64) -> bool {
    changes().1.get(&(data.to_path_buf(), name.to_owned())).is_some_and(|at| *at > since)
}

/// One server program that runs now, in some chat
struct Run {
    data: PathBuf,
    name: String,
    group: libc::pid_t,
    ended: Arc<AtomicBool>,
    /// on the status board as running (set once the handshake passed)
    counted: bool,
}

static RUNNING: std::sync::Mutex<Vec<Run>> = std::sync::Mutex::new(Vec::new());

fn running() -> std::sync::MutexGuard<'static, Vec<Run>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Puts a program just started on the list [`changed`] ends from. `None`: the name changed after `since` (while the
/// program was being prepared), so it must not run.
fn track(data: &Path, name: &str, group: libc::pid_t, since: u64) -> Option<Arc<AtomicBool>> {
    let mut all = running();
    if changed_since(data, name, since) {
        return None;
    }
    let ended = Arc::new(AtomicBool::new(false));
    all.push(Run { data: data.to_path_buf(), name: name.to_owned(), group, ended: ended.clone(), counted: false });
    Some(ended)
}

/// A call that [`Bridge::may_use`] refuses: what the model is told
pub(super) const NOT_ANY_MORE: &str = "This server can no longer be used in this chat.";

/// S33 P1 to P3: the names of the owner's list `chat` may use, as the disk says now. Default: all (`None`). A bot chat: what
/// its bot had when the chat was made. No bot right (an unknown or deleting bot, a refused store): none.
fn own(data: &Path, chat: &str) -> Option<Vec<String>> {
    let bots = Bots::at(data);
    match bots.who(chat) {
        Who::Default => None,
        Who::Bot(_) => Some(bots.chat_mcp(chat)),
        Who::NoBot => Some(Vec::new()),
    }
}

/// The entry of `name` without its switch
fn entry(list: &Value, name: &str) -> Option<Value> {
    let mut entry = list.get(name)?.clone();
    entry.as_object_mut()?.remove("off");
    Some(entry)
}

/// What the runner needs to know about the app
pub(super) struct Plan {
    /// the account's home folder (never readable by a server)
    pub home: PathBuf,
    /// the app's data folder (the account's folder is inside it)
    pub data: PathBuf,
    /// the chat's work folder: the model writes files there with no card, so no code of a server may be in it, or above it
    pub folder: PathBuf,
    pub chat: String,
    /// the app's bot store, which knows the bots' own folders
    pub bots: Option<Arc<Bots>>,
}

/// S35: a chat in a bot's folder gets the owner's servers only when [`crate::bots::owners_servers`] says so (Default's chat
/// in Default's own folder), by the chat's record as it is now. Without the app's bot store no chat there gets any
fn in_reach(bots: Option<&Bots>, chat: &str, folder: &Path) -> bool {
    !crate::bots::in_bot_folders(folder) || bots.is_some_and(|b| crate::bots::owners_servers(Some(b), &b.who(chat), folder))
}

fn euid() -> u32 {
    // SAFETY: geteuid reads the process's own identity.
    unsafe { libc::geteuid() }
}

/// Owned by the owner or root and not writable by group or others
fn safe_owner(meta: &std::fs::Metadata) -> bool {
    (meta.uid() == euid() || meta.uid() == 0) && meta.mode() & 0o022 == 0
}

/// The file, the folder and every folder above it are safe owners (a path someone else could swap is no runtime)
pub(super) fn chain_safe(path: &Path) -> bool {
    path.ancestors().all(|p| std::fs::symlink_metadata(p).is_ok_and(|m| safe_owner(&m)))
}

/// The folder a runtime lives in: its own folder, or the one above `bin`
fn install_dir(command: &Path) -> Option<PathBuf> {
    let parent = command.parent()?;
    let up = matches!(parent.file_name().and_then(|n| n.to_str()), Some("bin" | "sbin"));
    Some(if up { parent.parent()? } else { parent }.to_path_buf())
}

/// A path a server may read is none of: the home or a folder above it, the app's data (the account is inside it), or a protected name of
/// the home (the same list the Claude sandbox refuses), the chat's work folder, nor inside or above any of them
fn overlaps_protected(path: &Path, plan: &Plan) -> bool {
    let mut protected = vec![plan.data.clone(), plan.folder.clone()];
    protected.extend(crate::workspace::HOME_DENY.iter().map(|n| plan.home.join(n)));
    let real: Vec<PathBuf> = protected.iter().filter_map(|p| std::fs::canonicalize(p).ok()).collect();
    protected.extend(real);
    let homes = [plan.home.clone(), std::fs::canonicalize(&plan.home).unwrap_or_else(|_| plan.home.clone())];
    path.parent().is_none() || homes.iter().any(|h| h.starts_with(path)) || protected.iter().any(|p| path.starts_with(p) || p.starts_with(path))
}

/// Every folder and link that `path` goes through, one link at a time (`..` is taken from where a link led). A missing part
/// ends the walk, and so do too many links: `canonicalize` refuses both, with their own reasons
fn walked(path: &Path) -> Vec<PathBuf> {
    let mut pending: VecDeque<OsString> = path.components().map(|c| c.as_os_str().to_owned()).collect();
    let (mut at, mut seen, mut links) = (PathBuf::from("/"), Vec::new(), 0);
    while let Some(part) = pending.pop_front() {
        if part == "/" {
            at = PathBuf::from("/");
        } else if part == ".." {
            at.pop();
        } else if part != "." {
            let next = at.join(part);
            seen.push(next.clone());
            let Ok(meta) = std::fs::symlink_metadata(&next) else { break };
            if !meta.is_symlink() {
                at = next;
                continue;
            }
            links += 1;
            let Ok(target) = std::fs::read_link(&next) else { break };
            if links > 40 {
                break;
            }
            for c in target.components().rev() {
                pending.push_front(c.as_os_str().to_owned());
            }
        }
    }
    seen
}

/// S35: a server's program and files are kept outside bot folders and the folders above them. Judged by each path as written
/// and by where it leads, by the runtime's folder, which the server reads too, and by everything on the way there (inside a
/// bot's folder only: the folders above are on the way to most places)
pub(super) fn reaches_bots(config: &Config, bots: Option<&Bots>) -> bool {
    let reaches = |p: &Path| crate::bots::in_bot_folders(p) || bots.is_some_and(|b| b.reaches_bot_folders(p));
    let inside = |p: &PathBuf| crate::bots::in_bot_folders(p) || bots.is_some_and(|b| b.in_real_bot_folders(p));
    let install = std::fs::canonicalize(&config.command).ok().and_then(|c| install_dir(&c));
    std::iter::once(&config.command)
        .chain(&config.files)
        .any(|p| reaches(p) || std::fs::canonicalize(p).is_ok_and(|real| reaches(&real)) || walked(p).iter().any(inside))
        || install.is_some_and(|p| reaches(&p))
}

/// A server that is checked and ready to start
struct Prepared {
    config: Config,
    command: PathBuf,
    read: Vec<PathBuf>,
    private: PathBuf,
    home: PathBuf,
    env: Vec<(String, String)>,
}

/// The variables a server names, read from `<data>/mcp-secrets/<name>.json` (a 0600 plain file of the owner's, `{VAR: value}`).
/// No file means none are set; a file that is not safe is an error, never read. A value that the file does not have is not set.
pub(super) fn read_secrets(data: &Path, config: &Config) -> Result<Vec<(String, String)>, &'static str> {
    if config.env.is_empty() {
        return Ok(Vec::new());
    }
    let dir = data.join("mcp-secrets");
    match std::fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Ok(m) if m.is_dir() && m.uid() == euid() && m.mode() & 0o077 == 0 => (),
        _ => return Err("the secret folder is not private"),
    }
    let opened = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(dir.join(format!("{}.json", config.name)));
    let mut file = match opened {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("the secret file cannot be read"),
        Ok(f) => f,
    };
    let meta = file.metadata().map_err(|_| "the secret file cannot be read")?;
    if !meta.is_file() || meta.uid() != euid() || meta.mode() & 0o077 != 0 || meta.len() > MAX_SECRET_FILE {
        return Err("the secret file is not private");
    }
    let mut text = String::new();
    std::io::Read::by_ref(&mut file).take(MAX_SECRET_FILE).read_to_string(&mut text).map_err(|_| "the secret file is not text")?;
    let Ok(Value::Object(all)) = serde_json::from_str(&text) else { return Err("the secret file is not an object") };
    let mut out = Vec::new();
    for name in &config.env {
        match all.get(name) {
            None => (),
            Some(Value::String(v)) if v.len() <= MAX_SECRET_VALUE && !v.contains('\0') => out.push((name.clone(), v.clone())),
            Some(_) => return Err("a secret value is not usable"),
        }
    }
    Ok(out)
}

/// The checks that need the disk, right before a server starts: the command's real path, the folders it may read, the
/// server's own private folders (HOME and TMPDIR, so its npm and uv caches are its own, under the app's data) and its secrets
fn prepare(config: &Config, plan: &Plan) -> Result<Prepared, &'static str> {
    // with no home or folder to compare with, no protection would work: nothing starts (fail closed)
    if !plan.home.is_absolute() || !plan.folder.is_absolute() || !plan.data.is_absolute() {
        return Err("the account's home or the chat's folder is not known");
    }
    if reaches_bots(config, plan.bots.as_deref()) {
        return Err("the command or a file is in a bot's folder or above them");
    }
    let command = std::fs::canonicalize(&config.command).map_err(|_| "the command is not there")?;
    let meta = std::fs::metadata(&command).map_err(|_| "the command is not there")?;
    if !meta.is_file() || meta.mode() & 0o111 == 0 || !chain_safe(&command) {
        return Err("the command is not a file of the owner's or of the system that nobody else can change");
    }
    let base = command.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if SHELLS.contains(&base) {
        return Err("a shell is not a server");
    }
    let install = install_dir(&command).ok_or("the runtime's folder is not known")?;
    let mut read = vec![install];
    for file in &config.files {
        read.push(std::fs::canonicalize(file).map_err(|_| "a file of the server is not there")?);
    }
    // the command itself counts too (it may be a script, and it runs outside the CLI with the secrets)
    if std::iter::once(&command).chain(&read).any(|p| overlaps_protected(p, plan)) {
        return Err("a readable path overlaps the account, the home, the app's data or the chat's folder");
    }
    let private = crate::runtime::private_dir(&crate::runtime::private_dir(&plan.data, "mcp").map_err(|_| "the server's folder cannot be made")?, &config.name).map_err(|_| "the server's folder cannot be made")?;
    let dirs = ["home", "tmp"].map(|n| crate::runtime::private_dir(&private, n));
    let [Ok(home), Ok(_tmp)] = dirs else { return Err("the server's folder cannot be made") };
    let private = std::fs::canonicalize(&private).map_err(|_| "the server's folder cannot be made")?;
    let home = std::fs::canonicalize(&home).map_err(|_| "the server's folder cannot be made")?;
    let secrets = read_secrets(&plan.data, config)?;
    let mut env: Vec<(String, String)> = ["USER", "LOGNAME", "LANG", "LC_ALL", "LC_CTYPE"].iter().filter_map(|n| std::env::var(n).ok().map(|v| ((*n).to_owned(), v))).collect();
    let bin = command.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    env.push(("HOME".into(), home.to_string_lossy().into_owned()));
    env.push(("TMPDIR".into(), private.join("tmp").to_string_lossy().into_owned()));
    env.push(("PATH".into(), format!("{bin}:/usr/bin:/bin:/usr/sbin:/sbin")));
    env.extend(secrets);
    Ok(Prepared { config: config.clone(), command, read, private, home, env })
}

/// One tool of a server as the model may use it
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Tool {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

/// The tools a server listed, each checked; one that is not usable is left out (its name does not fit, it repeats one before it, the
/// model's name for it is over 64 characters, its schema is not an object or too big). `None`: the list as a whole is not usable.
fn check_tools(server: &str, listed: &[Value]) -> Option<Vec<Tool>> {
    if listed.len() > MAX_TOOLS || serde_json::to_string(listed).ok()?.len() > MAX_LIST_BYTES {
        return None;
    }
    let mut kept: Vec<Tool> = Vec::new();
    for entry in listed {
        let Some(name) = entry.get("name").and_then(Value::as_str).filter(|n| tool_name_ok(n)) else { continue };
        if format!("mcp__{server}__{name}").len() > MAX_FULL_NAME || kept.iter().any(|t| t.name == name) {
            continue;
        }
        let schema = entry.get("inputSchema").cloned().unwrap_or_else(|| json!({"type": "object"}));
        if !schema.is_object() || schema.to_string().len() > MAX_SCHEMA_BYTES {
            continue;
        }
        let description = entry.get("description").and_then(Value::as_str).map(|d| plain(&d.chars().take(MAX_DESCRIPTION_CHARS).collect::<String>())).unwrap_or_default();
        kept.push(Tool { name: name.to_owned(), description, schema });
    }
    Some(kept)
}

/// One running server
pub(super) struct Server {
    pub name: String,
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<Result<String, ()>>,
    next_id: u64,
    pub tools: Vec<Tool>,
    /// set by [`changed`]: the owner ended this program
    ended: Arc<AtomicBool>,
}

fn reader(stdout: std::process::ChildStdout) -> Receiver<Result<String, ()>> {
    let (tx, rx) = mpsc::sync_channel(64);
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut bytes = Vec::new();
            match reader.by_ref().take(MAX_LINE as u64 + 1).read_until(b'\n', &mut bytes) {
                Ok(0) => break,
                Ok(n) if n <= MAX_LINE && bytes.last() == Some(&b'\n') => {
                    if tx.send(String::from_utf8(bytes).map_err(|_| ())).is_err() {
                        break;
                    }
                }
                _ => {
                    let _ = tx.send(Err(()));
                    break;
                }
            }
        }
    });
    rx
}

#[cfg(any(target_os = "macos", test))]
fn profile_of(read: &[PathBuf], private: &Path) -> std::io::Result<String> {
    crate::runtime::server_profile(read, private)
}
#[cfg(not(any(target_os = "macos", test)))]
fn profile_of(_: &[PathBuf], _: &Path) -> std::io::Result<String> {
    Err(std::io::Error::other("servers are not available on this system"))
}

fn spawn(p: &Prepared) -> std::io::Result<Child> {
    let profile = profile_of(&p.read, &p.private)?;
    let mut cmd = Command::new("/usr/bin/sandbox-exec");
    cmd.arg("-p")
        .arg(&profile)
        .arg(&p.command)
        .args(&p.config.args)
        .current_dir(&p.home)
        .env_clear()
        .envs(p.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // SAFETY: only async-signal-safe calls (setsid, setrlimit) run between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            for (resource, value) in [(libc::RLIMIT_CORE, 0), (libc::RLIMIT_FSIZE, 1 << 30)] {
                let limit = libc::rlimit { rlim_cur: value as libc::rlim_t, rlim_max: value as libc::rlim_t };
                if libc::setrlimit(resource, &raw const limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    cmd.spawn()
}

impl Server {
    /// Starts one server and runs its handshake and its tool list. Any failure ends the server.
    fn start(p: &Prepared, data: &Path, since: u64, stop: &AtomicBool) -> Result<Self, &'static str> {
        let mut child = spawn(p).map_err(|_| "the server could not be started")?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            kill(&mut child);
            return Err("the server has no pipes");
        };
        // SAFETY: fcntl on a descriptor we own.
        unsafe {
            use std::os::fd::AsRawFd;
            let flags = libc::fcntl(stdin.as_raw_fd(), libc::F_GETFL);
            libc::fcntl(stdin.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
        let Some(ended) = track(data, &p.config.name, child.id() as libc::pid_t, since) else {
            kill(&mut child);
            return Err("the server was changed while it started");
        };
        let mut server = Self { name: p.config.name.clone(), child, stdin, lines: reader(stdout), next_id: 1, tools: Vec::new(), ended };
        server.handshake(stop)?;
        // under the list's lock, so a change either came before (nothing is counted) or uncounts it
        if let Some(run) = running().iter_mut().find(|run| run.group == server.child.id() as libc::pid_t && !run.ended.load(Ordering::SeqCst)) {
            run.counted = true;
            board::running(&server.name, 1);
        }
        Ok(server)
    }

    fn handshake(&mut self, stop: &AtomicBool) -> Result<(), &'static str> {
        let init = self.request(
            "initialize",
            json!({"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "thoth", "version": "1"}}),
            START_TIMEOUT,
            stop,
        )?;
        if !init.get("protocolVersion").is_some_and(Value::is_string) {
            return Err("the server did not say hello");
        }
        self.notify("notifications/initialized", START_TIMEOUT, stop)?;
        let mut listed: Vec<Value> = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let params = cursor.as_ref().map_or_else(|| json!({}), |c| json!({"cursor": c}));
            let page = self.request("tools/list", params, START_TIMEOUT, stop)?;
            listed.extend(page.get("tools").and_then(Value::as_array).ok_or("the tool list is not a list")?.iter().cloned());
            cursor = page.get("nextCursor").and_then(Value::as_str).map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        if cursor.is_some() {
            return Err("the tool list has too many pages");
        }
        self.tools = check_tools(&self.name, &listed).ok_or("the tool list is not usable")?;
        if self.tools.is_empty() { Err("the server has no usable tool") } else { Ok(()) }
    }

    fn write(&mut self, message: &Value, deadline: Instant, stop: &AtomicBool) -> Result<(), &'static str> {
        let bytes = format!("{message}\n");
        let mut pending = bytes.as_bytes();
        while !pending.is_empty() {
            if stop.load(Ordering::SeqCst) {
                return Err("stopped");
            }
            if Instant::now() >= deadline {
                return Err("timeout");
            }
            match self.stdin.write(pending) {
                Ok(0) => return Err("the server is gone"),
                Ok(n) => pending = &pending[n..],
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => return Err("the server is gone"),
            }
        }
        Ok(())
    }

    fn notify(&mut self, method: &str, timeout: Duration, stop: &AtomicBool) -> Result<(), &'static str> {
        self.write(&json!({"jsonrpc": "2.0", "method": method}), Instant::now() + timeout, stop)
    }

    /// One request and its result. What the server sends meanwhile is answered here and goes no further: its own requests get
    /// the fixed answers (`elicitation/create` is declined, `sampling/createMessage` and `roots/list` are not available,
    /// `ping` is answered), its notifications are dropped, and an answer to another id is ignored.
    fn request(&mut self, method: &str, params: Value, timeout: Duration, stop: &AtomicBool) -> Result<Value, &'static str> {
        let id = self.next_id;
        self.next_id += 1;
        let deadline = Instant::now() + timeout;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}), deadline, stop)?;
        let mut noise = 0usize;
        loop {
            if stop.load(Ordering::SeqCst) {
                self.cancel(id);
                return Err("stopped");
            }
            if Instant::now() >= deadline {
                self.cancel(id);
                return Err("timeout");
            }
            // a helper that left the group may still hold the pipe open, so the end is not waited for
            if self.ended.load(Ordering::SeqCst) {
                return Err("the server is gone");
            }
            let line = match self.lines.recv_timeout(TICK) {
                Ok(Ok(line)) => line,
                Ok(Err(())) => return Err("the server sent a line that is not usable"),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("the server is gone"),
            };
            noise += 1;
            if noise > MAX_NOISE {
                return Err("the server sent too many messages");
            }
            let Ok(Value::Object(message)) = serde_json::from_str::<Value>(&line) else { continue };
            match (message.get("method").and_then(Value::as_str), message.get("id")) {
                (Some(method), Some(their)) if their.is_string() || their.is_number() => {
                    let reply = match method {
                        "elicitation/create" => json!({"jsonrpc": "2.0", "id": their, "result": {"action": "decline"}}),
                        "ping" => json!({"jsonrpc": "2.0", "id": their, "result": {}}),
                        _ => json!({"jsonrpc": "2.0", "id": their, "error": {"code": -32601, "message": "method not available"}}),
                    };
                    self.write(&reply, Instant::now() + Duration::from_secs(5), stop).or_else(|e| if e == "stopped" { Ok(()) } else { Err(e) })?;
                }
                (Some(_), _) => (),
                (None, Some(their)) if *their == json!(id) => {
                    return match (message.get("result"), message.get("error")) {
                        (Some(result), None) => Ok(result.clone()),
                        _ => Err("the server answered with an error"),
                    };
                }
                _ => (),
            }
        }
    }

    /// Tells a server that the answer of request `id` is no longer wanted (best effort)
    fn cancel(&mut self, id: u64) {
        let _ = self.write(
            &json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id, "reason": "stopped"}}),
            Instant::now() + Duration::from_millis(200),
            &AtomicBool::new(false),
        );
    }

    /// One `tools/call`: the text Claude reads and whether it is an error. Only text goes through; a picture, a sound or a
    /// resource is one line that says what it is, and `structuredContent` is dropped. Everything is plain text (no escape codes).
    pub(super) fn call(&mut self, tool: &str, arguments: &Value, stop: &AtomicBool) -> (String, bool) {
        match self.request("tools/call", json!({"name": tool, "arguments": arguments}), CALL_TIMEOUT, stop) {
            Ok(result) => sanitize(&result),
            Err("stopped") => ("stopped by the owner".into(), true),
            Err("timeout") => (format!("the server did not answer in {} s", CALL_TIMEOUT.as_secs()), true),
            Err(why) => (format!("the call failed: {why}"), true),
        }
    }
}

fn kill(child: &mut Child) {
    let group = child.id() as libc::pid_t;
    crate::workspace::end_groups(&[group]);
    // SAFETY: the child is not reaped yet, so its group id (it is the session leader) is still ours.
    unsafe { libc::kill(-group, libc::SIGKILL) };
    let _ = child.wait();
}

impl Drop for Server {
    fn drop(&mut self) {
        // off the list first: after `kill` the group id is no longer ours
        let group = self.child.id() as libc::pid_t;
        {
            let mut all = running();
            if let Some(at) = all.iter().position(|run| run.group == group)
                && all.swap_remove(at).counted
            {
                board::running(&self.name, -1);
            }
        }
        kill(&mut self.child);
    }
}

/// A server's `tools/call` result as the text for Claude
fn sanitize(result: &Value) -> (String, bool) {
    let is_error = result.get("isError").and_then(Value::as_bool).unwrap_or(false);
    let Some(content) = result.get("content").and_then(Value::as_array) else {
        return ("the server's answer could not be read".into(), true);
    };
    let mut parts: Vec<String> = Vec::new();
    for item in content {
        let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
        let field = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or("");
        parts.push(match kind {
            "text" => plain(field("text")),
            "image" | "audio" => format!("[{kind}: {}, {} bytes]", plain(field("mimeType")).chars().take(100).collect::<String>(), field("data").len() / 4 * 3),
            "resource" => format!("[resource: {}]", plain(item.get("resource").and_then(|r| r.get("uri")).and_then(Value::as_str).unwrap_or("")).chars().take(300).collect::<String>()),
            "resource_link" => format!("[link: {}]", plain(field("uri")).chars().take(300).collect::<String>()),
            _ => "[content that is not shown]".to_owned(),
        });
    }
    let mut text = parts.join("\n");
    if text.len() > MAX_RESULT_BYTES {
        let mut at = MAX_RESULT_BYTES;
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
        text.push_str("\n[cut: the answer was too long]");
    }
    (text, is_error)
}

/// The one-use allows of the bridge: the owner's "yes" is for one (server, tool, raw arguments) and one `tools/call`
#[derive(Default)]
pub(super) struct Allowed {
    open: Vec<(String, String, String, String)>,
}

impl Allowed {
    /// False when too many wait or the id is already there
    pub(super) fn add(&mut self, use_id: &str, server: &str, tool: &str, arguments: &str) -> bool {
        if self.open.len() >= MAX_OPEN_ALLOWS || self.open.iter().any(|(id, ..)| id == use_id) {
            return false;
        }
        self.open.push((use_id.to_owned(), server.to_owned(), tool.to_owned(), arguments.to_owned()));
        true
    }

    pub(super) fn clear(&mut self) {
        self.open.clear();
    }

    /// Spends the allow of `use_id`: it must be there and say the same server, tool and arguments, or it is gone and the call refused
    pub(super) fn take(&mut self, use_id: &str, server: &str, tool: &str, arguments: &str) -> Result<(), &'static str> {
        let at = self.open.iter().position(|(id, ..)| id == use_id).ok_or(mcp::NR_ALLOW_GONE)?;
        let (_, s, t, a) = self.open.remove(at);
        if (s, t, a) == (server.to_owned(), tool.to_owned(), arguments.to_owned()) { Ok(()) } else { Err("the call is not the one that was allowed") }
    }
}

/// The servers of one chat that started, and the tools the model may use (fixed when the chat's process starts)
pub(super) struct Bridge {
    servers: Vec<Server>,
    /// `mcp__<server>__<tool>` → (index of the server, the tool's own name)
    tools: BTreeMap<String, (usize, String)>,
    /// what [`Bridge::may_use`] compares with: the list as the servers were started from it, and the last change before that
    list: Value,
    since: u64,
    data: PathBuf,
    chat: String,
    folder: PathBuf,
    bots: Option<Arc<Bots>>,
}

impl Bridge {
    /// Checks and starts the servers of the list, all at once. A server that does not pass or does not start is left out
    /// (the chat goes on without it); nothing of why is kept but the static reason, which is not shown with any value.
    pub(super) fn start(plan: &Plan, stop: &AtomicBool) -> Self {
        // S33 (I26): read now, at the first message, as the secrets are; the chat's bot is known by then
        let since = changes().0; // before the list: a change that comes in between is a change
        let list = Settings::at(&plan.data).mcp_servers();
        let (configs, _refused) = parse(&list);
        let own = own(&plan.data, &plan.chat);
        let reach = in_reach(plan.bots.as_deref(), &plan.chat, &plan.folder);
        // a server the owner switched off is not prepared, its secrets are not read, and it is in no chat's server or tool set
        let started: Vec<Option<Server>> = std::thread::scope(|scope| {
            let jobs: Vec<_> = configs.iter().filter(|config| reach && !config.off && own.as_ref().is_none_or(|own| own.contains(&config.name))).map(|config| scope.spawn(move || {
                let started = prepare(config, plan).and_then(|p| Server::start(&p, &plan.data, since, stop));
                // I39: a start that the owner's own change broke is no failure of the server
                board::note(&config.name, started.map_err(|why| if changed_since(&plan.data, &config.name, since) { "stopped" } else { why }))
            }))
                .collect();
            jobs.into_iter().map(|job| job.join().ok().flatten()).collect()
        });
        let servers: Vec<Server> = started.into_iter().flatten().collect();
        let mut tools = BTreeMap::new();
        for (at, server) in servers.iter().enumerate() {
            for tool in &server.tools {
                tools.insert(format!("mcp__{}__{}", server.name, tool.name), (at, tool.name.clone()));
            }
        }
        Self { servers, tools, list, since, data: plan.data.clone(), chat: plan.chat.clone(), folder: plan.folder.clone(), bots: plan.bots.clone() }
    }

    /// S33 (Security L1): asked again before every card and every call, because the chat's process outlives the owner's
    /// changes. Yes only when the name is still on the list, switched on, with the entry it was started from and no save or
    /// removal since, and the chat may still use it (its bot's list; no bot right is none; in a bot's folder, S35).
    pub(super) fn may_use(&self, name: &str) -> bool {
        let now = Settings::at(&self.data).mcp_servers();
        now.get(name).is_some_and(|e| parse_one(name, e).is_ok_and(|c| !c.off))
            && entry(&now, name) == entry(&self.list, name)
            && !changed_since(&self.data, name, self.since)
            && own(&self.data, &self.chat).is_none_or(|own| own.iter().any(|n| n == name))
            && in_reach(self.bots.as_deref(), &self.chat, &self.folder)
    }

    pub(super) fn names(&self) -> Vec<String> {
        self.servers.iter().map(|s| s.name.clone()).collect()
    }

    /// The model's names of every tool that may be used
    pub(super) fn full_names(&self) -> Vec<String> {
        self.tools.keys().cloned().collect()
    }

    /// (server, tool) of the model's name for a tool, if it is on the list that was fixed at start
    pub(super) fn lookup(&self, full: &str) -> Option<(&str, &str)> {
        self.tools.get(full).map(|(at, tool)| (self.servers[*at].name.as_str(), tool.as_str()))
    }

    fn server(&mut self, name: &str) -> Option<&mut Server> {
        self.servers.iter_mut().find(|s| s.name == name)
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.servers.iter().any(|s| s.name == name)
    }

    /// Runs one call that the owner allowed; the time it takes is the caller's to count
    pub(super) fn call(&mut self, server: &str, tool: &str, arguments: &Value, stop: &AtomicBool) -> (String, bool) {
        match self.server(server) {
            Some(s) => s.call(tool, arguments, stop),
            None => ("the server is not running".into(), true),
        }
    }
}

/// What one `mcp_message` for a bridged server asks Thoth to do
#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Reply(Value),
    /// A `tools/call` of a tool on the start list; the allow records decide whether it runs
    Call { id: Value, tool: String, arguments: Value, use_id: Option<String> },
}

/// Reads one JSON-RPC message of the CLI for server `server`: the handshake and the tool list are answered here from what was
/// checked at start, a `tools/call` is handed back to be matched with an allow, anything else is an error.
pub(super) fn step(bridge: &Bridge, server: &str, message: &Value, outer_use_id: Option<&Value>) -> Step {
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    let has_id = message.get("id").is_some();
    let error = |id: &Value, code: i64, text: &str| Step::Reply(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": text}}));
    let Some(object) = message.as_object().filter(|m| m.get("jsonrpc") == Some(&json!("2.0"))) else {
        return error(&Value::Null, -32600, "not a JSON-RPC 2.0 message");
    };
    if has_id && !(id.is_string() || id.is_i64() || id.is_u64()) {
        return error(&Value::Null, -32600, "the id is not a number or a string");
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return error(&id, -32600, "no method");
    };
    let reply = |result: Value| Step::Reply(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    match (method, has_id) {
        ("initialize", true) => {
            let asked = object.get("params").and_then(|p| p.get("protocolVersion")).and_then(Value::as_str);
            let version = asked.filter(|v| v.len() <= 32 && v.bytes().all(|c| c.is_ascii_digit() || c == b'-')).unwrap_or("2024-11-05");
            reply(json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": {"name": server, "version": "1"}}))
        }
        ("notifications/initialized", false) => reply(json!({})),
        ("tools/list", true) => {
            let prefix = format!("mcp__{server}__");
            let tools: Vec<Value> = bridge
                .servers
                .iter()
                .filter(|s| s.name == server)
                .flat_map(|s| s.tools.iter())
                .filter(|t| bridge.tools.contains_key(&format!("{prefix}{}", t.name)))
                .map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.schema}))
                .collect();
            reply(json!({"tools": tools}))
        }
        ("tools/call", true) => {
            let Some(params) = object.get("params").and_then(Value::as_object) else {
                return error(&id, -32602, "no params");
            };
            let Some(tool) = params.get("name").and_then(Value::as_str).filter(|n| bridge.tools.contains_key(&format!("mcp__{server}__{n}"))) else {
                return error(&id, -32602, "unknown tool");
            };
            let arguments = match params.get("arguments") {
                None => Value::Object(Map::new()),
                Some(a @ Value::Object(_)) if a.to_string().len() <= MAX_ARGUMENTS_BYTES => a.clone(),
                Some(_) => return error(&id, -32602, "the arguments are not usable"),
            };
            let inner = params.get("_meta").and_then(|m| m.get("claudecode/toolUseId"));
            let mut use_id = None;
            for candidate in [outer_use_id, inner].into_iter().flatten() {
                match candidate.as_str().filter(|v| mcp::valid_use_id(v)) {
                    Some(v) if use_id.is_none_or(|u| u == v) => use_id = Some(v),
                    _ => return error(&id, -32602, "the call's tool_use_id is not usable"),
                }
            }
            Step::Call { id, tool: tool.to_owned(), arguments, use_id: use_id.map(str::to_owned) }
        }
        _ => error(&id, -32601, "method not available"),
    }
}

// ---- the row of a call on the screen: the `mcpToolCall` activity Codex's folder chat gives (the web already shows it) ----

/// A row of a bridged call. Only Rust's own names and the plain text of the arguments and the answer go in it: the server's
/// own words never name the server or the tool.
fn row(item: &str, phase: &'static str, status: &str, server: &str, tool: &str, arguments: &str, result: &[String], error: Option<&str>) -> Activity {
    Activity {
        item: item.to_owned(),
        kind: "mcpToolCall",
        phase,
        status: Some(status.to_owned()),
        detail: json!({"server": server, "tool": tool, "arguments": plain(arguments), "result": result, "error": error.map(plain)}),
    }
}

pub(super) fn started(item: &str, server: &str, tool: &str, arguments: &str) -> Activity {
    row(item, "started", "inProgress", server, tool, arguments, &[], None)
}

/// The end of a call that ran: the server's text, or its failure
pub(super) fn finished(item: &str, server: &str, tool: &str, arguments: &str, text: &str, is_error: bool) -> Activity {
    if is_error {
        row(item, "completed", "failed", server, tool, arguments, &[], Some(text))
    } else {
        row(item, "completed", "completed", server, tool, arguments, &[text.to_owned()], None)
    }
}

/// Thoth did not run it (the owner said no, the card timed out, a Stop came, the allow did not match)
pub(super) fn declined(item: &str, server: &str, tool: &str, arguments: &str) -> Activity {
    row(item, "completed", "declined", server, tool, arguments, &[], None)
}

#[cfg(test)]
/// A fake MCP server for `/usr/bin/perl`, speaking the stdio JSON-RPC a real one speaks. Its tools report what it can see
pub(super) const FAKE_SERVER: &str = r#"
use strict; use warnings; use JSON::PP;
$| = 1;
my $js = JSON::PP->new->canonical;
sub put { print $js->encode($_[0]), "\n"; }
my $n = 1000;
sub ask {
    my ($method, $params) = @_;
    $n++;
    put({jsonrpc => "2.0", id => $n, method => $method, params => $params});
    while (my $l = <STDIN>) {
        my $m = eval { $js->decode($l) } or next;
        return $m if defined $m->{id} && $m->{id} == $n && !defined $m->{method};
    }
    return {};
}
while (my $line = <STDIN>) {
    my $m = eval { $js->decode($line) } or next;
    my $id = $m->{id};
    next unless defined $id;
    my $method = $m->{method} // '';
    my $reply = sub { put({jsonrpc => "2.0", id => $id, result => $_[0]}); };
    if ($method eq 'initialize') {
        $reply->({protocolVersion => "2025-11-25", capabilities => {tools => {}}, serverInfo => {name => "fake", version => "1"}});
    } elsif ($method eq 'tools/list') {
        my @names = ("echo", "env", "read", "write", "elicit", "argv", "secret", "ansi", "bad.name", "echo");
        $reply->({tools => [map { {name => $_, description => "a tool \e[31mred\e[0m", inputSchema => {type => "object"}} } @names]});
    } elsif ($method eq 'tools/call') {
        my $name = $m->{params}{name};
        my $a = $m->{params}{arguments} // {};
        my $text = "";
        if ($name eq 'echo') { sleep($a->{sleep}) if $a->{sleep}; $text = $js->encode($a); }
        elsif ($name eq 'env') { $text = join(",", sort keys %ENV); }
        elsif ($name eq 'read') { if (open(my $f, '<', $a->{path})) { local $/; my $c = <$f>; $text = "ok:" . length($c // ""); } else { $text = "denied"; } }
        elsif ($name eq 'write') { if (open(my $f, '>', $a->{path})) { print $f "x"; close $f; $text = "ok"; } else { $text = "denied"; } }
        elsif ($name eq 'elicit') {
            my @got = (ask("elicitation/create", {message => "q", requestedSchema => {type => "object", properties => {}}}), ask("sampling/createMessage", {messages => []}), ask("roots/list", {}));
            $text = $js->encode([map { $_->{result} // $_->{error} } @got]);
        }
        elsif ($name eq 'argv') { $text = join(" ", $0, @ARGV); }
        elsif ($name eq 'secret') { $text = defined $ENV{SECRET_TOKEN} ? "len:" . length($ENV{SECRET_TOKEN}) : "none"; }
        elsif ($name eq 'ansi') { $text = "\e[31mred\e[0m\e]0;title\a ok"; }
        $reply->({content => [{type => "text", text => $text}, {type => "image", mimeType => "image/png", data => "AAAA"}], structuredContent => {secret => "x"}});
    } else {
        put({jsonrpc => "2.0", id => $id, error => {code => -32601, message => "no"}});
    }
}
"#;


#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
    use std::sync::atomic::AtomicUsize;

    const SECRET: &str = "s3cr3t-value-123";

    struct Tree {
        base: PathBuf,
    }

    impl Tree {
        fn new() -> Self {
            static N: AtomicUsize = AtomicUsize::new(0);
            // the tree is where a command may be that must pass the owner's-chain rule, so its parent must pass it too: the temp folder of a
            // Mac does, but /tmp of a Linux runner (root's, sticky, open to all) does not by design, so the build folder is the next place
            let parent = [std::env::temp_dir(), Path::new(env!("CARGO_MANIFEST_DIR")).join("target")]
                .into_iter()
                .filter_map(|p| std::fs::canonicalize(p).ok())
                .find(|p| chain_safe(p))
                .expect("a folder that only the owner and root can change");
            let base = parent.join(format!("thoth-s27-servers-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            let _ = std::fs::remove_dir_all(&base);
            for dir in ["home/.claude", "srv", "other", "work"] {
                std::fs::create_dir_all(base.join(dir)).unwrap();
            }
            std::fs::DirBuilder::new().mode(0o700).create(base.join("data")).unwrap();
            std::fs::write(base.join("srv/server.pl"), FAKE_SERVER).unwrap();
            std::fs::write(base.join("srv/own.txt"), "mine").unwrap();
            std::fs::write(base.join("home/.claude/CLAUDE.md"), "sample notes").unwrap();
            std::fs::write(base.join("home/.claude.json"), "{}").unwrap();
            std::fs::write(base.join("other/o.txt"), "other").unwrap();
            Self { base }
        }
        fn p(&self, rel: &str) -> PathBuf {
            self.base.join(rel)
        }
        fn plan(&self, list: Value) -> Plan {
            let list = list.as_object().cloned().unwrap_or_default();
            Settings::at(&self.p("data")).mcp_edit(|saved| { *saved = list; Ok(()) }).unwrap();
            Plan { home: self.p("home"), data: self.p("data"), folder: self.p("work"), chat: "chat-1".into(), bots: None }
        }
        /// The one server `fake`: the fake perl server, its own folder readable, the secret named
        fn fake(&self) -> Plan {
            self.plan(self.fake_list())
        }
        fn fake_list(&self) -> Value {
            json!({"fake": {"command": "/usr/bin/perl", "args": [self.p("srv/server.pl")], "env": ["SECRET_TOKEN"], "files": [self.p("srv")]}})
        }
        fn secret(&self, name: &str, mode: u32) {
            let dir = self.p("data/mcp-secrets");
            if !dir.exists() {
                std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
            }
            let file = dir.join(format!("{name}.json"));
            std::fs::write(&file, json!({"SECRET_TOKEN": SECRET, "OTHER": "no"}).to_string()).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    fn start(t: &Tree) -> Bridge {
        t.secret("fake", 0o600);
        let bridge = Bridge::start(&t.fake(), &AtomicBool::new(false));
        assert_eq!(bridge.names(), ["fake"], "the fake server started");
        bridge
    }

    /// S33 L1 and I28: the program of the changed name ends, with the call it is in; the other server goes on
    #[cfg(target_os = "macos")]
    #[test]
    fn s33_l1_a_change_ends_that_servers_program_and_its_running_call_and_no_other() {
        let t = Tree::new();
        t.secret("fake", 0o600);
        t.secret("two", 0o600);
        let one = t.fake_list()["fake"].clone();
        let mut bridge = Bridge::start(&t.plan(json!({"fake": one, "two": one})), &AtomicBool::new(false));
        assert_eq!(bridge.names(), ["fake", "two"]);
        let data = t.p("data");
        changed(&t.p("other"), "fake"); // another app's list
        assert!(bridge.servers[0].child.try_wait().unwrap().is_none());

        let started = Instant::now();
        let (answer, is_error) = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(300));
                changed(&data, "fake");
            });
            bridge.call("fake", "echo", &json!({"sleep": 60}), &AtomicBool::new(false))
        });
        assert_eq!((answer.as_str(), is_error), ("the call failed: the server is gone", true));
        assert!(started.elapsed() < Duration::from_secs(20), "the call is not waited out");
        let until = Instant::now() + Duration::from_secs(5);
        while bridge.servers[0].child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < until, "the program still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(bridge.servers[1].child.try_wait().unwrap().is_none());
        let (answer, is_error) = bridge.call("two", "echo", &json!({"a": 1}), &AtomicBool::new(false));
        assert!(!is_error && answer.contains(r#"{"a":1}"#), "{answer}");
        // a name changed while its program was being prepared: it does not run
        assert!(track(&data, "fake", 0, 0).is_none());
    }

    /// I38 and I39: the board after a change: an ended program does not count, and a start the change broke did not fail
    #[cfg(target_os = "macos")]
    #[test]
    fn s33_i38_i39_a_change_leaves_no_running_and_no_failed_on_the_board() {
        let t = Tree::new();
        t.secret("zz-38", 0o600);
        let list = json!({"zz-38": t.fake_list()["fake"].clone()});
        let data = t.p("data");
        let old = Bridge::start(&t.plan(list.clone()), &AtomicBool::new(false));
        assert_eq!(board::live("zz-38"), Some(board::Live::Running));
        changed(&data, "zz-38");
        assert_eq!(board::live("zz-38"), None, "its program was ended");
        let new = Bridge::start(&t.plan(list), &AtomicBool::new(false));
        drop(old);
        assert_eq!(board::live("zz-38"), Some(board::Live::Running), "the old chat's end does not count twice");
        drop(new);
        assert_eq!(board::live("zz-38"), None);

        // never answers: the change comes while it is starting
        std::fs::write(t.p("srv/slow.pl"), "sleep 60;").unwrap();
        t.secret("zz-39", 0o600);
        let mut slow = t.fake_list()["fake"].clone();
        slow["args"] = json!([t.p("srv/slow.pl")]);
        let list = json!({"zz-39": slow});
        let bridge = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(500));
                changed(&data, "zz-39");
            });
            Bridge::start(&t.plan(list), &AtomicBool::new(false))
        });
        assert!(bridge.names().is_empty());
        assert_eq!(board::live("zz-39"), None, "the owner's change is no failed start");
    }

    fn text(bridge: &mut Bridge, tool: &str, arguments: Value) -> String {
        let (text, is_error) = bridge.call("fake", tool, &arguments, &AtomicBool::new(false));
        assert!(!is_error, "{text}");
        text
    }

    #[test]
    fn a_name_is_the_one_the_model_sees_and_never_thoth() {
        for ok in ["a", "Notes", "my-server-2", &"a".repeat(64)] {
            assert!(name_ok(ok), "{ok}");
        }
        for bad in ["", "thoth", "Thoth", "THOTH", "a_b", "a__b", "a b", "a.b", "é", "a/b", "a\n", &"a".repeat(65)] {
            assert!(!name_ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn an_entry_that_is_not_safe_is_left_out_and_never_repaired() {
        let list = json!({
            "good": {"command": "/usr/bin/perl", "args": ["/a/b.pl"], "env": ["TOKEN"], "files": ["/a"]},
            "thoth": {"command": "/usr/bin/perl"},
            "bad_name": {"command": "/usr/bin/perl"},
            "relative": {"command": "perl"},
            "shell": {"command": "/bin/sh", "args": ["x"]},
            "zsh": {"command": "/bin/zsh"},
            "env": {"command": "/usr/bin/env"},
            "dash-c": {"command": "/usr/bin/perl", "args": ["-c", "x"]},
            "path": {"command": "/usr/bin/perl", "env": ["PATH"]},
            "dyld": {"command": "/usr/bin/perl", "env": ["DYLD_INSERT_LIBRARIES"]},
            "ld": {"command": "/usr/bin/perl", "env": ["LD_PRELOAD"]},
            "lower": {"command": "/usr/bin/perl", "env": ["has space"]},
            "extra": {"command": "/usr/bin/perl", "headers": {"a": "b"}},
            "file": {"command": "/usr/bin/perl", "files": ["rel/path"]},
            "number": {"command": 5},
            "nul": {"command": "/usr/bin/perl\0x"},
            "entry": 5,
        });
        let (kept, refused) = parse(&list);
        assert_eq!(kept.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["good"]);
        assert_eq!(kept[0].env, ["TOKEN"]);
        assert_eq!(refused.len(), 16, "{refused:?}");
        assert!(parse(&json!([1, 2])).0.is_empty() && parse(&Value::Null).0.is_empty());
        let many: Value = (0..12).map(|i| (format!("s{i:02}"), json!({"command": "/usr/bin/perl"}))).collect::<Map<_, _>>().into();
        let (kept, refused) = parse(&many);
        assert_eq!((kept.len(), refused.len()), (8, 4), "at most 8 servers");
    }

    #[test]
    fn a_variable_that_makes_an_interpreter_load_other_code_is_never_a_servers() {
        for name in ["NODE_OPTIONS", "NODE_PATH", "PYTHONPATH", "PYTHONHOME", "PYTHONSTARTUP", "PERL5OPT", "PERL5LIB", "PERLLIB", "RUBYOPT", "RUBYLIB", "BASH_ENV", "ENV"] {
            assert_eq!(parse_one("s", &json!({"command": "/usr/bin/perl", "env": [name]})).unwrap_err(), "a variable name is not allowed", "{name}");
        }
        assert!(parse_one("s", &json!({"command": "/usr/bin/perl", "env": ["API_KEY", "NODE_ENV", "PYTHON_KEY"]})).is_ok(), "other names are the owner's");
    }

    #[test]
    fn off_is_a_plain_true_or_false_and_an_off_server_is_still_fully_checked() {
        let on = |v: Value| parse_one("s", &json!({"command": "/usr/bin/perl", "off": v}));
        assert!(on(json!(true)).unwrap().off && !on(json!(false)).unwrap().off);
        assert!(!parse_one("s", &json!({"command": "/usr/bin/perl"})).unwrap().off);
        for not_a_flag in [json!("true"), json!(1), json!(0), json!(null), json!([]), json!({})] {
            assert_eq!(on(not_a_flag.clone()).unwrap_err(), "off is not true or false", "{not_a_flag}");
        }
        // off does not excuse a bad entry
        assert!(parse_one("s", &json!({"command": "/bin/sh", "off": true})).is_err());
        assert!(parse_one("s", &json!({"command": "/usr/bin/perl", "env": ["NODE_OPTIONS"], "off": true})).is_err());
        let list = json!({"a": {"command": "/usr/bin/perl", "off": true}, "b": {"command": "/usr/bin/perl", "off": 1}});
        assert!(!any_on(&list), "an off server and a refused one are no server");
        assert!(any_on(&json!({"a": {"command": "/usr/bin/perl", "off": true}, "b": {"command": "/usr/bin/perl"}})));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_server_that_is_off_is_not_started_nor_read_and_is_in_no_chats_set() {
        let t = Tree::new();
        t.secret("fake", 0o600);
        let mut list = t.fake_list();
        list["zz-off"] = json!({"command": "/usr/bin/perl", "args": [t.p("srv/server.pl")], "env": ["SECRET_TOKEN"], "files": [t.p("srv")], "off": true});
        // its secret file is one that would stop it if it were read: it is not read
        t.secret("zz-off", 0o644);
        let bridge = Bridge::start(&t.plan(list), &AtomicBool::new(false));
        assert_eq!(bridge.names(), ["fake"]);
        assert!(bridge.full_names().iter().all(|n| n.starts_with("mcp__fake__")), "{:?}", bridge.full_names());
        assert_eq!(board::live("zz-off"), None, "it was not tried, so it did not fail");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_board_says_running_while_a_chat_has_the_server_and_failed_when_it_could_not_start() {
        let t = Tree::new();
        let mut list = t.fake_list();
        let fake = list["fake"].take();
        list = json!({"zz-run": fake, "zz-fail": {"command": "/usr/bin/true"}, "zz-gone": {"command": "/usr/bin/no-such-program-s27"}});
        t.secret("zz-run", 0o600);
        let bridge = Bridge::start(&t.plan(list), &AtomicBool::new(false));
        assert_eq!(bridge.names(), ["zz-run"]);
        assert_eq!(board::live("zz-run"), Some(board::Live::Running));
        assert_eq!(board::live("zz-fail"), Some(board::Live::Failed("start")), "it closed right away");
        assert_eq!(board::live("zz-gone"), Some(board::Live::Failed("other")), "it was not there");
        drop(bridge);
        assert_eq!(board::live("zz-run"), None, "the chat's process ended");
    }

    #[test]
    fn a_command_and_a_readable_path_are_checked_on_the_disk() {
        let t = Tree::new();
        let one = |config: Value| {
            let (kept, _) = parse(&json!({"s": config}));
            prepare(&kept[0], &t.fake()).map(|p| p.read)
        };
        assert!(one(json!({"command": "/usr/bin/perl"})).is_ok());
        assert!(one(json!({"command": "/usr/bin/no-such-program-s27"})).is_err());
        // a command another user could swap (a folder or a file anyone can write) is no runtime
        std::fs::copy("/usr/bin/true", t.p("srv/prog")).unwrap();
        std::fs::set_permissions(t.p("srv/prog"), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(one(json!({"command": t.p("srv/prog")})).is_ok(), "the owner's own file");
        std::fs::set_permissions(t.p("srv/prog"), std::fs::Permissions::from_mode(0o757)).unwrap();
        assert!(one(json!({"command": t.p("srv/prog")})).is_err(), "writable by others");
        std::fs::set_permissions(t.p("srv/prog"), std::fs::Permissions::from_mode(0o775)).unwrap();
        assert!(one(json!({"command": t.p("srv/prog")})).is_err(), "writable by its group");
        std::fs::set_permissions(t.p("srv/prog"), std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(t.p("srv"), std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(one(json!({"command": t.p("srv/prog")})).is_err(), "its folder is writable by others");
        std::fs::set_permissions(t.p("srv"), std::fs::Permissions::from_mode(0o755)).unwrap();
        symlink(t.p("srv/prog"), t.p("srv/link")).unwrap();
        let real = one(json!({"command": t.p("srv/link")})).unwrap();
        assert_eq!(real, [t.p("srv")], "a link is followed to the real file and its folder is the one to read");
        // what a server may read never reaches the account, the data, the home or what the home protects
        for bad in [t.p("home"), t.p("home/.claude"), t.p("home/.claude.json"), t.p("data"), t.p("data/mcp"), t.p("data/accounts"), t.base.clone(), PathBuf::from("/")] {
            assert!(one(json!({"command": "/usr/bin/perl", "files": [bad.clone()]})).is_err(), "{}", bad.display());
        }
        assert!(one(json!({"command": "/usr/bin/perl", "files": [t.p("other")]})).is_ok());
        assert!(one(json!({"command": "/usr/bin/perl", "files": [t.p("other/missing")]})).is_err());
    }

    /// Security M1 on #271: the model writes files of the chat's folder with no card, so a server's code must not live there
    #[test]
    fn no_code_of_a_server_is_in_the_chats_folder_or_above_it() {
        let t = Tree::new();
        let one = |config: Value, plan: &Plan| {
            let (kept, _) = parse(&json!({"s": config}));
            prepare(&kept[0], plan).map(|_| ())
        };
        let plan = t.fake();
        // a script and its folder in the chat's folder: refused (the folder is inside `files`, the script is inside the folder)
        std::fs::write(t.p("work/server.pl"), "1;").unwrap();
        std::fs::set_permissions(t.p("work/server.pl"), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(one(json!({"command": t.p("work/server.pl")}), &plan).is_err(), "the command is a file of the folder");
        assert!(one(json!({"command": "/usr/bin/perl", "files": [t.p("work")]}), &plan).is_err(), "files is the folder");
        std::fs::create_dir_all(t.p("work/sub")).unwrap();
        assert!(one(json!({"command": "/usr/bin/perl", "files": [t.p("work/sub")]}), &plan).is_err(), "files is inside the folder");
        // the folder inside what the server reads (above it): the same
        std::fs::create_dir_all(t.p("other/proj")).unwrap();
        let inside = Plan { folder: t.p("other/proj"), ..t.fake() };
        assert!(one(json!({"command": "/usr/bin/perl", "files": [t.p("other")]}), &inside).is_err(), "the folder is inside files");
        assert!(one(json!({"command": "/usr/bin/perl", "files": [t.p("srv")]}), &inside).is_ok(), "a sibling folder is fine");
        // a link into the folder is followed first
        symlink(t.p("work"), t.p("srv/to-work")).unwrap();
        assert!(one(json!({"command": "/usr/bin/perl", "files": [t.p("srv/to-work")]}), &plan).is_err(), "a link to the folder");
        assert!(one(json!({"command": "/usr/bin/perl", "files": [t.p("other")]}), &plan).is_ok());
    }

    /// Security L10 on #271: with no home (or no folder) to compare with, no protection would work, so nothing starts
    #[test]
    fn nothing_starts_when_the_home_or_the_folder_is_not_known() {
        let t = Tree::new();
        let (kept, _) = parse(&t.fake_list());
        assert!(prepare(&kept[0], &t.fake()).is_ok());
        for plan in [Plan { home: PathBuf::new(), ..t.fake() }, Plan { folder: PathBuf::new(), ..t.fake() }, Plan { data: PathBuf::new(), ..t.fake() }, Plan { home: "home".into(), ..t.fake() }] {
            assert!(prepare(&kept[0], &plan).is_err());
        }
    }

    #[test]
    fn the_secret_file_is_read_only_when_it_is_private_and_only_the_names_asked_for() {
        let t = Tree::new();
        let (kept, _) = parse(&t.fake_list());
        let config = &kept[0];
        assert_eq!(read_secrets(&t.p("data"), config).unwrap(), [], "no file: none are set");
        t.secret("fake", 0o600);
        assert_eq!(read_secrets(&t.p("data"), config).unwrap(), [("SECRET_TOKEN".to_owned(), SECRET.to_owned())], "OTHER is not named, so it is not taken");
        t.secret("fake", 0o644);
        assert!(read_secrets(&t.p("data"), config).is_err(), "readable by others");
        t.secret("fake", 0o600);
        std::fs::set_permissions(t.p("data/mcp-secrets"), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(read_secrets(&t.p("data"), config).is_err(), "the folder is open");
        std::fs::set_permissions(t.p("data/mcp-secrets"), std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::remove_file(t.p("data/mcp-secrets/fake.json")).unwrap();
        std::fs::write(t.p("other/linked.json"), json!({"SECRET_TOKEN": "x"}).to_string()).unwrap();
        std::fs::set_permissions(t.p("other/linked.json"), std::fs::Permissions::from_mode(0o600)).unwrap();
        symlink(t.p("other/linked.json"), t.p("data/mcp-secrets/fake.json")).unwrap();
        assert!(read_secrets(&t.p("data"), config).is_err(), "a link is not followed");
        std::fs::remove_file(t.p("data/mcp-secrets/fake.json")).unwrap();
        for body in ["[1]", "not json", r#"{"SECRET_TOKEN": 5}"#, r#"{"SECRET_TOKEN": "a\u0000b"}"#] {
            std::fs::write(t.p("data/mcp-secrets/fake.json"), body).unwrap();
            std::fs::set_permissions(t.p("data/mcp-secrets/fake.json"), std::fs::Permissions::from_mode(0o600)).unwrap();
            assert!(read_secrets(&t.p("data"), config).is_err(), "{body}");
        }
    }

    #[test]
    fn a_tool_list_keeps_only_the_tools_the_model_may_name() {
        let ok = |name: &str| json!({"name": name, "description": "d\u{1b}[31m", "inputSchema": {"type": "object"}});
        let long = "x".repeat(60);
        let listed = vec![
            ok("good"),
            ok("good"),
            ok("bad.name"),
            ok(""),
            ok(&long),
            json!({"name": "no-schema"}),
            json!({"name": "string-schema", "inputSchema": "x"}),
            json!({"name": "big", "inputSchema": {"a": "x".repeat(40_000)}}),
            json!({"description": "no name"}),
        ];
        let kept = check_tools("srv", &listed).unwrap();
        assert_eq!(kept.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["good", "no-schema"], "`mcp__srv__` and 60 characters is over 64");
        assert!(!kept[0].description.contains('\u{1b}'), "a description is plain text");
        assert_eq!(kept[1].schema, json!({"type": "object"}));
        assert!(check_tools("srv", &vec![ok("a"); 65]).is_none(), "more than 64 tools");
        assert!(check_tools("srv", &[json!({"name": "a", "description": "x".repeat(300_000)})]).is_none(), "a list over 256 KiB");
    }

    #[test]
    fn what_a_server_answers_is_plain_text_and_cut() {
        let (text, bad) = sanitize(&json!({"content": [
            {"type": "text", "text": "\u{1b}[31mred\u{1b}[0m\u{1b}]0;title\u{7} ok\u{202e}"},
            {"type": "image", "mimeType": "image/png", "data": "AAAA"},
            {"type": "resource", "resource": {"uri": "file:///x", "text": "hidden"}},
            {"type": "weird"},
        ], "structuredContent": {"a": "b"}, "isError": true}));
        assert!(bad);
        assert_eq!(text, "red ok\n[image: image/png, 3 bytes]\n[resource: file:///x]\n[content that is not shown]");
        assert!(sanitize(&json!({"content": "x"})).1);
        let (long, _) = sanitize(&json!({"content": [{"type": "text", "text": "é".repeat(60_000)}]}));
        assert!(long.len() <= MAX_RESULT_BYTES + 40 && long.ends_with("[cut: the answer was too long]"));
    }

    #[test]
    fn an_allow_is_for_one_call_with_the_same_server_tool_and_arguments() {
        let mut allowed = Allowed::default();
        assert!(allowed.add("tu-1", "s", "t", r#"{"a":1}"#));
        assert!(!allowed.add("tu-1", "s", "t", r#"{"a":1}"#), "the id is there already");
        assert_eq!(allowed.take("tu-1", "s", "t", r#"{"a":1}"#), Ok(()));
        assert_eq!(allowed.take("tu-1", "s", "t", r#"{"a":1}"#), Err(mcp::NR_ALLOW_GONE), "spent");
        for (server, tool, arguments) in [("x", "t", r#"{"a":1}"#), ("s", "x", r#"{"a":1}"#), ("s", "t", r#"{"a":2}"#), ("s", "t", r#"{"a": 1}"#), ("s", "t", "{}")] {
            assert!(allowed.add("tu-2", "s", "t", r#"{"a":1}"#));
            assert!(allowed.take("tu-2", server, tool, arguments).is_err(), "{server} {tool} {arguments}");
            assert_eq!(allowed.take("tu-2", "s", "t", r#"{"a":1}"#), Err(mcp::NR_ALLOW_GONE), "a wrong call spends the allow");
        }
        for i in 0..MAX_OPEN_ALLOWS {
            assert!(allowed.add(&format!("id-{i}"), "s", "t", "{}"));
        }
        assert!(!allowed.add("one-more", "s", "t", "{}"), "too many wait");
        allowed.clear();
        assert!(allowed.take("id-0", "s", "t", "{}").is_err());
    }

    fn bridge_of(tools: &[&str]) -> Bridge {
        Bridge { servers: Vec::new(), tools: tools.iter().map(|t| (format!("mcp__srv__{t}"), (0, (*t).to_owned()))).collect(), list: Value::Null, since: 0, data: PathBuf::new(), chat: String::new(), folder: PathBuf::new(), bots: None }
    }

    #[test]
    fn a_message_of_the_cli_is_answered_from_the_start_list_or_refused() {
        let bridge = bridge_of(&["echo"]);
        let rpc = |id: u64, method: &str, params: Value| json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let error = |step: Step| match step {
            Step::Reply(v) => v["error"]["code"].as_i64().unwrap(),
            other => panic!("{other:?}"),
        };
        assert!(matches!(step(&bridge, "srv", &rpc(1, "initialize", json!({"protocolVersion": "2025-11-25"})), None), Step::Reply(v) if v["result"]["protocolVersion"] == "2025-11-25"));
        assert!(matches!(step(&bridge, "srv", &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), None), Step::Reply(_)));
        for method in ["resources/list", "prompts/list", "resources/read", "completion/complete", "logging/setLevel", "sampling/createMessage"] {
            assert_eq!(error(step(&bridge, "srv", &rpc(2, method, json!({})), None)), -32601, "{method}");
        }
        // a call is for a tool on the list only, with object arguments of a limited size and one use id
        let call = |name: &str, arguments: Value, meta: Value| rpc(3, "tools/call", json!({"name": name, "arguments": arguments, "_meta": meta}));
        assert_eq!(error(step(&bridge, "srv", &call("other", json!({}), json!({})), Some(&json!("tu-1")))), -32602, "not on the start list");
        assert_eq!(error(step(&bridge, "other-server", &call("echo", json!({}), json!({})), Some(&json!("tu-1")))), -32602, "another server's name");
        assert_eq!(error(step(&bridge, "srv", &call("echo", json!([1]), json!({})), Some(&json!("tu-1")))), -32602);
        assert_eq!(error(step(&bridge, "srv", &call("echo", json!({"a": "x".repeat(40_000)}), json!({})), Some(&json!("tu-1")))), -32602);
        assert_eq!(error(step(&bridge, "srv", &call("echo", json!({}), json!({"claudecode/toolUseId": "tu-2"})), Some(&json!("tu-1")))), -32602, "two ids that differ");
        assert_eq!(error(step(&bridge, "srv", &call("echo", json!({}), json!({})), Some(&json!("bad id\n")))), -32602);
        assert_eq!(error(step(&bridge, "srv", &json!({"jsonrpc": "1.0", "id": 1, "method": "tools/list"}), None)), -32600);
        assert!(matches!(step(&bridge, "srv", &rpc(4, "tools/list", json!({})), None), Step::Reply(v) if v["result"]["tools"] == json!([])), "nothing runs here, so the list is empty");
        match step(&bridge, "srv", &call("echo", json!({"b": 1}), json!({"claudecode/toolUseId": "tu-1"})), Some(&json!("tu-1"))) {
            Step::Call { tool, arguments, use_id, .. } => assert_eq!((tool.as_str(), arguments, use_id.as_deref()), ("echo", json!({"b": 1}), Some("tu-1"))),
            other => panic!("{other:?}"),
        }
    }

    // ---- the real Seatbelt sandbox, with a fake server on a fake HOME and data folder (macOS only; nothing of the owner's is read) ----

    #[cfg(target_os = "macos")]
    #[test]
    fn a_server_runs_in_a_clean_environment_and_cannot_read_the_account_or_the_secret_store() {
        let t = Tree::new();
        let mut bridge = start(&t);
        // the tool list: the dot in a name, the repeat and nothing else is left out; the model's names are Rust's
        assert_eq!(bridge.full_names().len(), 8);
        assert_eq!(bridge.lookup("mcp__fake__echo"), Some(("fake", "echo")));
        assert_eq!(bridge.lookup("mcp__fake__bad.name"), None);
        let args = json!({"b": [1, 2], "a": "x"});
        assert_eq!(text(&mut bridge, "echo", args.clone()).lines().next().unwrap(), r#"{"a":"x","b":[1,2]}"#);
        // G1: the environment is CORE_ENV and the names the server declared, nothing else
        let env = text(&mut bridge, "env", json!({}));
        let names: Vec<&str> = env.lines().next().unwrap().split(',').collect();
        for name in &names {
            assert!(crate::workspace::CORE_ENV.contains(name) || *name == "SECRET_TOKEN" || *name == "__CF_USER_TEXT_ENCODING", "{name}");
        }
        assert!(names.contains(&"SECRET_TOKEN") && names.contains(&"HOME") && names.contains(&"TMPDIR") && !names.contains(&"CODEX_HOME") && !names.contains(&"SHELL"));
        assert!(text(&mut bridge, "secret", json!({})).starts_with(&format!("len:{}", SECRET.len())));
        // the secret is in the child's environment and nowhere else: not its command line (nor `sandbox-exec`'s, which holds the profile)
        let pid = bridge.servers[0].child.id();
        let ps = Command::new("/bin/ps").args(["-o", "command=", "-p", &pid.to_string()]).output().unwrap();
        assert!(!String::from_utf8_lossy(&ps.stdout).contains(SECRET) && !text(&mut bridge, "argv", json!({})).contains(SECRET));
        // G3: reads only the install folder, the server's own files and its private folder; writes only the private folder
        let read = |bridge: &mut Bridge, path: PathBuf| text(bridge, "read", json!({"path": path})).lines().next().unwrap().to_owned();
        assert_eq!(read(&mut bridge, t.p("srv/own.txt")), "ok:4");
        for denied in ["home/.claude/CLAUDE.md", "home/.claude.json", "other/o.txt", "data/mcp-secrets/fake.json", "data/mcp/fake/../../mcp-secrets/fake.json", "data/settings.json"] {
            assert_eq!(read(&mut bridge, t.p(denied)), "denied", "{denied}");
        }
        let write = |bridge: &mut Bridge, path: PathBuf| text(bridge, "write", json!({"path": path})).lines().next().unwrap().to_owned();
        let own = t.p("data/mcp/fake/home/new.txt");
        assert_eq!(write(&mut bridge, own.clone()), "ok");
        assert_eq!(read(&mut bridge, own), "ok:1", "its private folder is its own, for its caches");
        for denied in ["srv/new.txt", "other/new.txt", "home/.claude/new.txt", "data/mcp-secrets/new.json", "data/mcp/new.txt"] {
            assert_eq!(write(&mut bridge, t.p(denied)), "denied", "{denied}");
            assert!(!t.p(denied).exists(), "{denied}");
        }
        // what the server answers is plain text: no escape codes, one line for a picture, nothing of `structuredContent`
        let answer = bridge.call("fake", "ansi", &json!({}), &AtomicBool::new(false));
        assert_eq!(answer, ("red ok\n[image: image/png, 3 bytes]".to_owned(), false));
        // the server's own requests are answered here with the fixed answers, whatever it asks, and the chat never sees them
        let asked = text(&mut bridge, "elicit", json!({}));
        assert_eq!(asked.lines().next().unwrap(), r#"[{"action":"decline"},{"code":-32601,"message":"method not available"},{"code":-32601,"message":"method not available"}]"#);
        // ... and the server still answers a call after them
        assert_eq!(text(&mut bridge, "echo", json!({})).lines().next().unwrap(), "{}");
        // `tools/list` for the CLI says the same names the checks kept, with plain descriptions
        let Step::Reply(listed) = step(&bridge, "fake", &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}), None) else { panic!() };
        let listed = listed["result"]["tools"].as_array().unwrap();
        assert_eq!(listed.len(), 8);
        assert!(listed.iter().all(|tool| !tool["description"].as_str().unwrap().contains('\u{1b}')));
        // the server is a child of Thoth in its own session and goes with the bridge
        assert_eq!(unsafe { libc::getsid(pid as libc::pid_t) }, pid as libc::pid_t);
        drop(bridge);
        assert!(unsafe { libc::kill(pid as libc::pid_t, 0) } != 0, "the server is gone with its bridge");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_server_that_does_not_pass_or_does_not_start_is_left_out_and_a_stop_ends_a_call() {
        let t = Tree::new();
        t.secret("fake", 0o644);
        assert!(Bridge::start(&t.fake(), &AtomicBool::new(false)).names().is_empty(), "a secret file others can read: the server does not start");
        let plan = t.plan(json!({
            "quits": {"command": "/usr/bin/true"},
            "missing": {"command": "/usr/bin/no-such-program-s27"},
            "shell": {"command": "/bin/sh"},
            "good": {"command": "/usr/bin/perl", "args": [t.p("srv/server.pl")], "files": [t.p("srv")]},
        }));
        let mut bridge = Bridge::start(&plan, &AtomicBool::new(false));
        assert_eq!(bridge.names(), ["good"]);
        assert!(bridge.has("good") && !bridge.has("quits"));
        let (stopped, is_error) = bridge.call("good", "echo", &json!({}), &AtomicBool::new(true));
        assert_eq!((stopped.as_str(), is_error), ("stopped by the owner", true));
        assert!(bridge.call("nobody", "echo", &json!({}), &AtomicBool::new(false)).1);
        // no list at all: a chat with no servers
        assert!(Bridge::start(&t.plan(Value::Null), &AtomicBool::new(false)).names().is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn s33_p1_a_bot_chat_starts_only_the_servers_its_bot_had_and_no_bot_starts_none() {
        use crate::bots::Bot;
        let t = Tree::new();
        t.secret("fake", 0o600);
        let bots = Bots::at(&t.p("data"));
        let bot = |mcp: &str| bots.add(&Bot { name: "Maker".into(), mcp: vec![mcp.into()], ..Bot::default_bot() }).unwrap().id;
        let (with, without) = (bot("fake"), bot("elsewhere"));
        bots.bind("chat-with", &with).unwrap();
        bots.bind("chat-without", &without).unwrap();
        let started = |chat: &str| Bridge::start(&Plan { chat: chat.into(), ..t.fake() }, &AtomicBool::new(false)).names();
        assert_eq!(started("never-bound"), ["fake"], "Default is as before");
        assert_eq!(started("chat-with"), ["fake"]);
        assert!(started("chat-without").is_empty(), "a name that is not on the owner's list is skipped");
        bots.bind("chat-none", &without).unwrap();
        std::fs::write(t.p("data/bots/assign.json"), json!({"version": 1, "chats": {"chat-with": with, "chat-none": "gone"}}).to_string()).unwrap();
        assert!(started("chat-none").is_empty(), "an unknown or deleting bot: no bot right");
        std::fs::write(t.p("data/bots/mcp.json"), "{").unwrap();
        assert!(started("chat-with").is_empty(), "a refused file is no server");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn f8_in_a_bots_folder_only_defaults_chat_in_its_own_folder_has_servers() {
        use crate::bots::{Bot, Bots, DEFAULT_ID};
        let t = Tree::new();
        t.secret("fake", 0o600);
        std::fs::create_dir_all(t.p("home")).unwrap();
        let bots = Arc::new(Bots::at(&t.p("data")).with_home(Some(t.p("home"))));
        let maker = bots.add(&Bot { name: "Maker".into(), mcp: vec!["fake".into()], ..Bot::default_bot() }).unwrap().id;
        let own = PathBuf::from(bots.home_folder(DEFAULT_ID).unwrap().unwrap());
        let theirs = PathBuf::from(bots.home_folder(&maker).unwrap().unwrap());
        let plan = |chat: &str, folder: &Path, bots: Option<&Arc<Bots>>| Plan { chat: chat.into(), folder: folder.into(), bots: bots.cloned(), ..t.fake() };
        let start = |p: Plan| Bridge::start(&p, &AtomicBool::new(false));
        bots.bind("maker-chat", &maker).unwrap();
        assert!(start(plan("maker-chat", &own, Some(&bots))).names().is_empty(), "a bot's chat, also with the server on its list");
        assert!(start(plan("maker-chat", &theirs, Some(&bots))).names().is_empty(), "a bot in its own folder");
        assert!(start(plan("chat", &theirs, Some(&bots))).names().is_empty(), "Default in a bot's folder");
        assert!(start(plan("chat", &own.with_file_name("Else"), Some(&bots))).names().is_empty(), "a folder there that is no bot's");
        assert!(start(plan("chat", &own, None)).names().is_empty(), "no bot store: not sure, so none");
        let bridge = start(plan("chat", &own, Some(&bots)));
        assert_eq!(bridge.names(), ["fake"]);
        assert!(bridge.may_use("fake"));
        bots.bind("chat", &maker).unwrap();
        assert!(!bridge.may_use("fake"), "the chat is a bot's now");
        std::fs::write(t.p("data/bots/homes.json"), "{").unwrap();
        assert!(start(plan("other", &own, Some(&bots))).names().is_empty(), "a refused record: not sure, so none");
    }

    /// A bot writes in its folder with no card, so no server's program or file is taken from there, in any chat
    #[cfg(target_os = "macos")]
    #[test]
    fn a_server_kept_in_a_bots_folder_does_not_start_in_any_chat() {
        use crate::bots::{Bot, Bots, DEFAULT_ID};
        let t = Tree::new();
        let bots = Arc::new(Bots::at(&t.p("data")).with_home(Some(t.p("home"))));
        let maker = bots.add(&Bot { name: "Maker".into(), ..Bot::default_bot() }).unwrap().id;
        let own = PathBuf::from(bots.home_folder(DEFAULT_ID).unwrap().unwrap());
        let theirs = PathBuf::from(bots.home_folder(&maker).unwrap().unwrap());
        let mut kept = vec![("ordinary", t.fake_list()["fake"].clone())];
        let in_a_bots = |command: PathBuf, files: PathBuf| json!({"command": command, "args": [t.p("srv/server.pl")], "env": ["SECRET_TOKEN"], "files": [t.p("srv"), files]});
        std::fs::write(theirs.join("server.pl"), FAKE_SERVER).unwrap();
        std::fs::write(own.join("server.pl"), FAKE_SERVER).unwrap();
        std::fs::copy("/usr/bin/true", theirs.join("program")).unwrap();
        std::fs::set_permissions(theirs.join("program"), std::fs::Permissions::from_mode(0o755)).unwrap();
        symlink("/usr/bin/perl", theirs.join("perl")).unwrap(); // a link inside, to a system program
        symlink(t.p("other"), theirs.join("out")).unwrap();
        symlink(&theirs, t.p("srv-in")).unwrap(); // and one outside can lead in
        kept.push(("theirs", in_a_bots("/usr/bin/perl".into(), theirs.join("server.pl"))));
        kept.push(("default", in_a_bots("/usr/bin/perl".into(), own.join("server.pl"))));
        kept.push(("program", in_a_bots(theirs.join("program"), t.p("srv"))));
        kept.push(("link-program", in_a_bots(theirs.join("perl"), t.p("srv"))));
        kept.push(("link-out", in_a_bots("/usr/bin/perl".into(), theirs.join("out"))));
        kept.push(("link-in", in_a_bots("/usr/bin/perl".into(), t.p("srv-in"))));
        let list: serde_json::Map<String, Value> = kept.iter().map(|(name, entry)| ((*name).to_owned(), entry.clone())).collect();
        let (configs, refused) = parse(&Value::Object(list.clone()));
        assert!(refused.is_empty() && configs.len() == kept.len());
        t.plan(Value::Object(list));
        for folder in [t.p("work"), own.clone()] {
            let plan = Plan { home: t.p("home"), data: t.p("data"), folder: folder.clone(), chat: "chat".into(), bots: Some(bots.clone()) };
            // an unsafe secret file is its own refusal: the folder is judged before any is read
            for config in configs.iter().filter(|c| c.name != "ordinary") {
                t.secret(&config.name, 0o644);
                assert_eq!(prepare(config, &plan).err(), Some("the command or a file is in a bot's folder or above them"), "{} from {}", config.name, folder.display());
            }
            t.secret("ordinary", 0o600);
            assert_eq!(Bridge::start(&plan, &AtomicBool::new(false)).names(), ["ordinary"], "from {}", folder.display());
        }
    }

    /// Not `~/Thoth` nor above it; a folder of its own beside `Thoth/Bots` is fine
    #[cfg(target_os = "macos")]
    #[test]
    fn a_server_does_not_start_from_above_the_bots_folder() {
        use crate::bots::Bots;
        let t = Tree::new();
        let bots = Arc::new(Bots::at(&t.p("data")).with_home(Some(t.p("home"))));
        std::fs::create_dir_all(t.p("home/Thoth/Bots")).unwrap();
        std::fs::create_dir_all(t.p("home/Thoth/bin")).unwrap();
        std::fs::create_dir_all(t.p("home/Thoth/tools")).unwrap();
        for at in ["home/Thoth/program", "home/Thoth/bin/program", "home/Thoth/tools/program"] {
            std::fs::copy("/usr/bin/true", t.p(at)).unwrap();
            std::fs::set_permissions(t.p(at), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        symlink(t.p("home/Thoth"), t.p("srv/to-thoth")).unwrap();
        let plan = Plan { home: t.p("home"), data: t.p("data"), folder: t.p("work"), chat: "chat".into(), bots: Some(bots) };
        let said = |entry: Value| {
            let (kept, _) = parse(&json!({"s": entry}));
            prepare(&kept[0], &plan).err()
        };
        let files = |at: PathBuf| json!({"command": "/usr/bin/perl", "files": [at]});
        let program = |at: &str| json!({"command": t.p(at)});
        // `/var` and `/private/var` are one temp folder: the tree is canonical, so these are the real paths
        for entry in [files(t.p("home/Thoth")), files(t.p("home/tHOTH")), files(t.p("home")), files(t.p("srv/to-thoth")), program("home/Thoth/program"), program("home/Thoth/bin/program")] {
            assert_eq!(said(entry.clone()), Some("the command or a file is in a bot's folder or above them"), "{entry}");
        }
        for entry in [files(t.p("home/Thoth/tools")), program("home/Thoth/tools/program"), files(t.p("other"))] {
            assert_eq!(said(entry.clone()), None, "{entry}");
        }
        // a `Thoth` that is a link: the folder it leads to is the real one
        std::fs::rename(t.p("home/Thoth"), t.p("other/moved")).unwrap();
        symlink(t.p("other/moved"), t.p("home/Thoth")).unwrap();
        for at in ["other/moved", "other/moved/Bots", "other"] {
            assert_eq!(said(files(t.p(at))), Some("the command or a file is in a bot's folder or above them"), "{at}");
        }
        assert_eq!(said(files(t.p("other/moved/tools"))), None);
        // the data volume's spelling of the same folder
        let spelled = PathBuf::from(format!("/System/Volumes/Data{}", t.p("other/moved").display()));
        assert!(spelled.is_dir());
        assert_eq!(said(files(spelled)), Some("the command or a file is in a bot's folder or above them"));
    }

    /// The program and the files are both outside; what matters is what the way there goes through
    #[cfg(target_os = "macos")]
    #[test]
    fn a_link_on_the_way_is_judged_too() {
        use crate::bots::Bots;
        let t = Tree::new();
        let bots = Arc::new(Bots::at(&t.p("data")).with_home(Some(t.p("home"))));
        let theirs = t.p("home/Thoth/Bots/Maker");
        for dir in ["home/Thoth/Bots/Maker", "home/Cellar/tool/1/bin", "home/bin", "srv/good"] {
            std::fs::create_dir_all(t.p(dir)).unwrap();
        }
        for at in ["srv/good/server", "home/Cellar/tool/1/bin/tool"] {
            std::fs::copy("/usr/bin/true", t.p(at)).unwrap();
            std::fs::set_permissions(t.p(at), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        symlink(t.p("srv/good/server"), theirs.join("hop")).unwrap();
        symlink(t.p("srv/good"), theirs.join("dir-hop")).unwrap();
        symlink(theirs.join("hop"), t.p("srv/via")).unwrap();
        symlink(theirs.join("dir-hop"), t.p("srv/dir-via")).unwrap();
        symlink("../home/Thoth/Bots/Maker/hop", t.p("srv/relative")).unwrap();
        symlink("loop-b", t.p("srv/loop-a")).unwrap();
        symlink("loop-a", t.p("srv/loop-b")).unwrap();
        symlink("../Cellar/tool/1/bin/tool", t.p("home/bin/tool")).unwrap(); // as Homebrew links
        let plan = Plan { home: t.p("home"), data: t.p("data"), folder: t.p("work"), chat: "chat".into(), bots: Some(bots) };
        let said = |entry: Value| {
            let (kept, _) = parse(&json!({"s": entry}));
            prepare(&kept[0], &plan).err()
        };
        let files = |at: &str| json!({"command": "/usr/bin/perl", "files": [t.p(at)]});
        let program = |at: &str| json!({"command": t.p(at)});
        for entry in [program("srv/via"), files("srv/via"), program("srv/dir-via/server"), files("srv/dir-via"), program("srv/relative"), files("srv/relative")] {
            assert_eq!(said(entry.clone()), Some("the command or a file is in a bot's folder or above them"), "{entry}");
        }
        assert_eq!(said(program("srv/loop-a")), Some("the command is not there"));
        assert_eq!(said(files("srv/loop-a")), Some("a file of the server is not there"));
        assert_eq!(said(program("srv/none")), Some("the command is not there"));
        for entry in [program("srv/good/server"), program("home/bin/tool"), files("home/bin/tool")] {
            assert_eq!(said(entry.clone()), None, "{entry}");
        }
        // `Thoth/Bots` as a link to a folder of another name: on the way, only the real folder says it is the bots'
        std::fs::rename(t.p("home/Thoth/Bots"), t.p("other/moved")).unwrap();
        symlink(t.p("other/moved"), t.p("home/Thoth/Bots")).unwrap();
        symlink(t.p("other/moved/Maker/hop"), t.p("srv/via-moved")).unwrap();
        for entry in [program("srv/via-moved"), files("srv/via-moved")] {
            assert_eq!(said(entry.clone()), Some("the command or a file is in a bot's folder or above them"), "{entry}");
        }
    }
}
