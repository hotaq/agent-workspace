//! S10: Codex works in a folder the owner picked (the engine, PR 2a; docs/stories/S10-work-folder.md).
//!
//! Each folder chat gets its own `codex app-server` (never the text-only one), started from a private empty folder
//! with only the core environment variables, and with Codex's own barrier on (Security rules 1, 7 and 9):
//! - the filesystem permission profile `aw_folder`: writes only in the chat's folder, the secret folders and `.env`
//!   files denied, no network
//! - approval policy `granular`: Codex itself rejects every request to run outside the sandbox and keeps only scoped
//!   permission requests and MCP tool prompts
//! - only `request_permissions_tool` turned on among the permission features; the rest of block 6 and more off
//!
//! Every setting is read back (`config/read` from the private folder, then from the chat's folder) and every thread
//! reply is checked; anything else stops the chat before a turn (fail closed). Until PR 2b forwards approvals, every
//! request is declined and every scoped permission request gets nothing ([`crate::codex`]'s `decline`).
//!
//! Also here: [`Guard`] (rule 8, the path filter every grant goes through), [`Activity`] (what a turn did, as plain
//! text), [`kill_command_groups`] (Stop ends a running command) and [`FolderRecord`] (which folder chats are the app's).

pub mod approvals;
pub mod folder;

use crate::bots::Who;
use crate::codex::{history_of, initialize_params, valid_id, CodexError, Conversation, HistoryTurn, MemoryLink, Proc, StartHandle, Turns, WorkDir};
use crate::engine::approval::{Change, Kind, MovePath, PathAsk};
use crate::workspace::folder::{check_folder, FolderRefusal};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod config;
mod guard;
mod activity;
mod groups;
mod record;
pub use config::*;
pub use guard::*;
pub use activity::*;
pub use groups::*;
pub use record::*;

// ---- folder chats ----

/// One open folder chat: its conversation (on its own process, which keeps its private folder) and its folder's
/// real path
pub struct FolderChat {
    pub conversation: Arc<Conversation>,
    pub folder: PathBuf,
}

/// Starts and reopens folder chats
pub struct Workspace {
    program: String,
    guard: Guard,
    record: FolderRecord,
    /// S35: says which folder is Default's own
    bots: std::sync::OnceLock<Arc<crate::bots::Bots>>,
    /// S28: the two memory stores; set when the app has both, then every folder chat started from now on has the three memory tools
    memory: Mutex<Option<(Arc<crate::memory::Memory>, Arc<crate::memory::Memory>)>>,
}

impl Workspace {
    /// `app_data`: the app's data folder (the record lives there); `chats`: the text-only chats folder (both are
    /// refused as work folders and denied to Codex)
    pub fn new(program: &str, app_data: &Path, chats: &Path) -> Result<Self, CodexError> {
        if !cfg!(target_os = "macos") {
            return Err(CodexError::Unsafe("folder chats need macOS (Stop must be able to end a running command)"));
        }
        Ok(Self::with(program, Guard::new(app_data, chats)?, FolderRecord::at(app_data)))
    }

    /// Only [`Workspace::new`] (which refuses systems where Stop cannot end a command) and the tests make one
    fn with(program: &str, guard: Guard, record: FolderRecord) -> Self {
        Self { program: program.to_owned(), guard, record, bots: Default::default(), memory: Mutex::new(None) }
    }

    pub(crate) fn set_bots(&self, bots: Arc<crate::bots::Bots>) {
        let _ = self.bots.set(bots);
    }

    /// S28: gives the folder chats started or opened from now on the three memory tools (the stores; the chat index is the record's)
    pub(crate) fn set_memory(&self, owner: Arc<crate::memory::Memory>, model: Arc<crate::memory::Memory>) {
        *self.memory.lock().unwrap_or_else(|e| e.into_inner()) = Some((owner, model));
    }

    fn memory_link(&self) -> Option<MemoryLink> {
        let stores = self.memory.lock().unwrap_or_else(|e| e.into_inner()).clone();
        stores.map(|(owner, model)| MemoryLink { owner, model, index: self.record.index(), rules: self.bots.get().cloned() })
    }

    /// A workspace for other modules' tests: any real folder inside `root` (not `root` itself) is a work folder;
    /// the record lives in `root/data`, the deny list under `root/home`
    #[cfg(test)]
    pub(crate) fn for_tests(program: &str, root: &Path) -> Self {
        let base = std::fs::canonicalize(root).unwrap();
        let inside = base.clone();
        let check: Checker = Box::new(move |p| {
            let meta = std::fs::symlink_metadata(p).map_err(|_| FolderRefusal::CannotCheck)?;
            if meta.file_type().is_symlink() {
                return Err(FolderRefusal::Symlink);
            }
            let real = std::fs::canonicalize(p).map_err(|_| FolderRefusal::CannotCheck)?;
            if !real.is_dir() {
                return Err(FolderRefusal::NotDirectory);
            }
            if !real.starts_with(&inside) || real == inside || real.starts_with(inside.join("data")) || real.starts_with(inside.join("home")) {
                return Err(FolderRefusal::System);
            }
            Ok(real)
        });
        Self::with(program, Guard::with(check, &base.join("home"), &base.join("data")), FolderRecord::at(&base.join("data")))
    }

    pub fn guard(&self) -> &Guard {
        &self.guard
    }

    /// Why Codex alone cannot work in `folder`, which passed the guard. Such a folder gets no folder process.
    pub(crate) fn codex_refusal(&self, folder: &Path) -> Option<FolderRefusal> {
        // I102: a deny path Codex would not keep as written
        if !self.guard.literal {
            return Some(FolderRefusal::PrivateName);
        }
        // Codex reads the folder's own path as a pattern too, and then shuts the whole folder
        folder.to_string_lossy().contains(['[', ']', '*', '?', '{', '}', '\\']).then_some(FolderRefusal::PatternName)
    }

    pub fn record(&self) -> &FolderRecord {
        &self.record
    }

    /// A new folder chat in `folder` (checked by rule 3 first). It is recorded at once; Codex saves it from its first turn.
    /// `notes` gives the owner's saved notes (S11) for the folder's real path.
    pub fn new_chat(&self, folder: &Path, timeout: Duration, handle: &StartHandle, notes: impl FnOnce(&Path) -> String) -> Result<FolderChat, CodexError> {
        self.new_chat_in(folder, Arc::default(), timeout, handle, notes)
    }

    /// [`Workspace::new_chat`] reusing an existing pane's [`Turns`] handle (e.g. stand-in after `retry_sign_in`).
    pub fn new_chat_in(&self, folder: &Path, turns: Arc<Turns>, timeout: Duration, handle: &StartHandle, notes: impl FnOnce(&Path) -> String) -> Result<FolderChat, CodexError> {
        let deadline = Instant::now() + timeout;
        let folder = self.guard.folder(folder).map_err(CodexError::FolderRefused)?;
        self.record.check_room(&folder)?; // no process is started for a chat the chat index could not keep
        let (proc, dir) = self.open(&folder, deadline, handle, turns.who_cell().get())?;
        // S28: a chat with the memory tools is told their index in place of the notes and the suggestion line, and declares them with the thread
        let link = self.memory_link();
        let text = match &link {
            Some(link) => link.index_text(Some(&folder), turns.who_cell().get()),
            None => notes(&folder),
        };
        let (bot, rules_unread) = turns.who_cell().instructions();
        let mut params = thread_start_params(&folder, &crate::memory::after_bot(&bot, &text), link.is_some()); // S33
        if link.as_ref().is_some_and(|l| l.rules_on()) {
            params["dynamicTools"] = crate::memory::tools::dynamic_tools(true).into(); // S36
        }
        let started = proc.request("thread/start", params, deadline)?;
        check_effective(&started, &folder)?;
        turns.set_thread_model(&started);
        turns.set_rules_unread(rules_unread); // S36
        let id = started["thread"]["id"].as_str().filter(|id| valid_id(id)).ok_or(CodexError::Protocol("thread/start without a thread id"))?.to_owned();
        // a new chat has no record yet: its own index says whether it starts tainted
        let host = link.map(|l| l.host(&id, Some(&folder), None, turns.who_cell()));
        turns.set_memory(host.clone());
        let lane = proc.lane_with(&id, host.clone())?;
        match &host {
            Some(host) => self.record.add_with_memory(&id, &folder, host.chat().tainted())?,
            None => self.record.add(&id, &folder)?,
        }
        let conversation = Conversation::on(&proc, id, lane, false, turns).with_dir(dir);
        Ok(FolderChat { conversation: Arc::new(conversation), folder })
    }

    /// Opens a recorded folder chat again: the record names its folder, which must pass rule 3 again and still be the
    /// same real path; then a new folder process resumes it, its settings are checked, and its latest turns are
    /// loaded. [`CodexError::Missing`] when Codex cannot resume it; the record still keeps it.
    pub fn open_chat(&self, id: &str, turns: Arc<Turns>, timeout: Duration, handle: &StartHandle) -> Result<(FolderChat, Vec<HistoryTurn>), CodexError> {
        let deadline = Instant::now() + timeout;
        if !valid_id(id) {
            return Err(CodexError::BadId);
        }
        let (recorded, _) = self.record.location(id)?.ok_or(CodexError::NotOurs)?;
        let folder = self.guard.folder(&recorded).map_err(CodexError::FolderRefused)?;
        if folder != recorded {
            return Err(CodexError::Unsafe("the chat's folder is not the same folder any more"));
        }
        let (proc, dir) = self.open(&folder, deadline, handle, turns.who_cell().get())?;
        // S28: a chat with the memory tools gets them again, as its record says; a record with no flag (the chat has none) gets none. A chat that
        // already has them (its process restarted) keeps its own, with the call ids it has seen
        let host = self.memory_link().and_then(|m| turns.memory().or_else(|| m.recorded(id).map(|tainted| m.host(id, Some(&folder), Some(tainted), turns.who_cell()))));
        let lane = proc.lane_with(id, host.clone())?;
        // -32600 is Codex's error for any bad request, not only a missing chat: the record keeps the chat (the owner
        // can remove it from the list)
        let resumed = match proc.request("thread/resume", thread_resume_params(id, &folder), deadline) {
            Err(CodexError::Rpc { code: -32600, .. }) => return Err(CodexError::Missing),
            other => other?,
        };
        check_effective(&resumed, &folder)?;
        let history = history_of(&proc, id, deadline)?;
        turns.set_memory(host);
        turns.mark_saved();
        let conversation = Conversation::on(&proc, id.to_owned(), lane, false, turns).with_dir(dir);
        Ok((FolderChat { conversation: Arc::new(conversation), folder }, history))
    }

    /// A checked folder process for `folder`. The first start (core environment, MCP servers as configured) reads
    /// which MCP servers the user has; with any, it starts again with each forced to `prompt` and the environment
    /// variables they declare. Its config is then checked from its private folder and from `folder`.
    /// I84: only Default's chats get those servers. For a bot or `NoBot` it starts again with each one off and none of
    /// their variables. S35: the same for any chat in a bot's folder.
    fn open(&self, folder: &Path, deadline: Instant, handle: &StartHandle, who: Who) -> Result<(Arc<Proc>, WorkDir), CodexError> {
        if let Some(why) = self.codex_refusal(folder) {
            return Err(CodexError::FolderRefused(why));
        }
        let closed = |e| if handle.cancelled() { CodexError::Closed } else { e };
        let dir = WorkDir::new()?;
        let get = |n: &str| std::env::var(n).ok();
        // `account/read` (~1.4 s) runs off the critical path via `check_account` / before `turn/start`, same as text chats.
        let start = |mcp: &Mcp, off: &[String]| -> Result<Proc, CodexError> {
            let env = folder_env(get, &mcp.env_vars);
            let mut args = folder_args(self.guard.deny(), mcp);
            args.extend(off.iter().flat_map(|name| ["-c".into(), format!("mcp_servers.{name}.enabled=false")]));
            let proc = handle.spawn(|| Proc::spawn_with(&self.program, &dir.0, args, Some((folder, &env)), handle.abort(deadline)))?;
            proc.handshake_with(folder_initialize_params(), deadline, false)?;
            Ok(proc)
        };
        let read = |proc: &Proc, cwd: &Path| proc.request("config/read", json!({ "cwd": cwd, "includeLayers": true }), deadline);
        let mut proc = start(&Mcp::default(), &[]).map_err(closed)?;
        let deny = self.guard.deny();
        let mut mcp = check_folder_config(&read(&proc, &dir.0).map_err(closed)?, deny, None)?;
        // With `mcp` left empty, the checks below refuse any server the config still reads as on
        let off = if crate::bots::owners_servers(self.bots.get().map(Arc::as_ref), &who, folder) { vec![] } else { std::mem::take(&mut mcp).names };
        let mut again: Vec<&Path> = vec![folder];
        if !mcp.names.is_empty() || !mcp.tools.is_empty() || !off.is_empty() {
            drop(proc); // stopped before the next one starts
            proc = start(&mcp, &off).map_err(closed)?;
            again.insert(0, &dir.0);
        }
        for cwd in again {
            let again = check_folder_config(&read(&proc, cwd).map_err(closed)?, deny, Some(&mcp))?;
            if again.names != mcp.names {
                return Err(CodexError::Unsafe("the MCP servers changed while the folder chat started"));
            }
        }
        Ok((Arc::new(proc), dir))
    }
}

#[cfg(test)]
mod tests;
