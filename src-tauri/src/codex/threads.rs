//! The app's one app-server for the saved chats (S8): [`Hub`], its history, folder and id checks.

use super::*;

// ---- S8: one app-server for all of the app's saved chats ----

/// One saved chat in the list
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ChatInfo {
    pub chat: String,
    /// The saved name, or the first nonblank line of Codex's `preview`.
    pub title: String,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
    pub engine: crate::engine::EngineId,
    /// S18 L4: the engine the chat is in now, when it changed since it began (`engine` is the one it began in)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<crate::engine::EngineId>,
    /// S33: the bot the chat is tied to (`assign.json`); absent for a Default chat
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
}

/// One saved turn of a chat that was opened again
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct HistoryTurn {
    /// Codex's turn status: `completed`, `interrupted`, `failed`, `inProgress`
    pub status: String,
    pub items: Vec<HistoryItem>,
}

/// Pages of MCP servers read at most (100 a page by default: far more than anyone sets up)
pub(super) const MCP_PAGES: usize = 10;
/// The most `model/list` pages one list reads
pub(super) const MODEL_PAGES: usize = 5;

/// One MCP server of a chat, as the screen shows it (S10 PR 4)
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct McpServer {
    pub name: String,
    /// connected | signIn | starting | failed
    pub status: &'static str,
}

impl McpServer {
    /// Codex's status in 4 words. Turned off servers aren't in the chat (None); a status this app doesn't know is failed.
    pub(super) fn read(s: &Value) -> Option<Self> {
        let name = crate::workspace::plain(s["name"].as_str()?).chars().take(200).collect::<String>(); // as all Codex text (Security #80)
        if name.is_empty() {
            return None;
        }
        let status = match (s["runtimeStatus"].as_str(), s["authStatus"].as_str()) {
            (Some("disabled"), _) => return None,
            (Some("connected"), _) => "connected", // working, even if it could also sign in
            (Some("authenticationRequired"), _) | (_, Some("notLoggedIn")) => "signIn",
            (Some("starting" | "notStarted") | None, _) => "starting",
            _ => "failed",
        };
        Some(Self { name, status })
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct HistoryItem {
    /// `user` (the turn's question), `steer` (a later message in the same turn), `answer`, or `step` (S10: a
    /// folder chat's command, file change, web search or MCP call, in `step`)
    pub kind: &'static str,
    pub text: String,
    /// S10: the step as the screen gets it live (`chat://activity`, phase `completed`; Tester #76 item 7)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<crate::workspace::Activity>,
}

/// S10: the most bytes of step detail a chat's history sends; older steps beyond it keep their line, not their
/// output or diffs (`outputCut`, empty diffs). Each text is cut to its last 64 KiB already.
pub const HISTORY_STEP_BYTES: usize = 2 * 1024 * 1024;

/// The most turns `open` loads for one chat (the latest ones)
pub const HISTORY_TURNS: usize = 200;
pub(super) const LIST_PAGE: u32 = 100;

/// The app's chats folder: created (0700) if it is missing. It must be a real folder (not a link) right inside the
/// app data folder (Tauri's own folder for this app, the part that is trusted), this user's, private and **empty**.
/// Returns its real path, which every thread uses as its `cwd`. Codex runs there, so no project's `.codex` folder,
/// hooks or files apply. Checked before any Codex process starts.
pub fn app_folder(path: &Path) -> Result<PathBuf, CodexError> {
    app_folder_of(path, user_id())
}

unsafe extern "C" {
    /// POSIX `getuid`: cannot fail and touches no memory
    safe fn getuid() -> u32;
}

/// This process's user
pub fn user_id() -> u32 {
    getuid()
}

/// [`app_folder`] for the user `uid` (tests pass another user)
pub(super) fn app_folder_of(path: &Path, uid: u32) -> Result<PathBuf, CodexError> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let unsafe_at = |p: &Path| CodexError::UnsafeFolder(p.to_string_lossy().into_owned());
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return Err(unsafe_at(path)) };
    // the app data folder: made if missing; its real path is where the chats folder must be
    std::fs::create_dir_all(parent).map_err(|_| unsafe_at(path))?;
    let parent = std::fs::canonicalize(parent).map_err(|_| unsafe_at(path))?;
    let folder = parent.join(name);
    match std::fs::DirBuilder::new().mode(0o700).create(&folder) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(unsafe_at(&folder)),
        _ => {}
    }
    // the folder itself, never what a link points at
    let meta = std::fs::symlink_metadata(&folder).map_err(|_| unsafe_at(&folder))?;
    let kind = meta.file_type();
    let private = kind.is_dir() && !kind.is_symlink() && meta.permissions().mode() & 0o777 == 0o700 && meta.uid() == uid;
    let empty = private && std::fs::read_dir(&folder).map(|mut d| d.next().is_none()).unwrap_or(false);
    if !empty {
        return Err(unsafe_at(&folder));
    }
    Ok(folder)
}

/// A Codex thread id: a UUID in lower case (Codex 0.169.0 makes UUIDv7 ids)
pub fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_digit() || (b'a'..=b'f').contains(&b) })
}

/// One app-server for the app's saved chats, all in one private folder. Many chats can answer at once.
pub struct Hub {
    pub(super) proc: Arc<Proc>,
    pub(super) folder: PathBuf,
    /// Threads this hub started (they are the app's even before their first message is saved)
    pub(super) made: Mutex<std::collections::HashSet<String>>,
    /// S15 PR 2: the app's chat index. The chats this hub makes or sees are put in it, and a chat in it needs no walk
    /// through Codex's lists to be known as the app's. `None` in tests of the hub alone.
    index: Option<Arc<crate::store::ChatIndex>>,
    /// S28: every chat of this hub has the three memory tools (its process opted into the experimental API); none: as before
    memory: Option<MemoryLink>,
}

impl Hub {
    /// Starts Codex in `folder` (already checked by [`app_folder`]) with the safe settings.
    pub fn open(program: &str, folder: &Path, timeout: Duration, handle: &StartHandle) -> Result<Self, CodexError> {
        Self::open_with(program, folder, timeout, handle, None)
    }

    /// [`Hub::open`] whose chats have the three memory tools when `memory` is given (S28)
    pub(crate) fn open_with(program: &str, folder: &Path, timeout: Duration, handle: &StartHandle, memory: Option<MemoryLink>) -> Result<Self, CodexError> {
        let deadline = Instant::now() + timeout;
        let init = if memory.is_some() { initialize_params_with_tools() } else { initialize_params() };
        let proc = Proc::open_with(program, folder, deadline, handle, &init).map_err(|e| if handle.cancelled() { CodexError::Closed } else { e })?;
        Ok(Self { proc: Arc::new(proc), folder: folder.to_owned(), made: Mutex::default(), index: None, memory })
    }

    /// This hub keeps the app's chat index up to date and asks it first (S15 PR 2)
    pub fn with_index(mut self, index: Arc<crate::store::ChatIndex>) -> Self {
        self.index = Some(index);
        self
    }

    /// Chats of the app's folder that Codex listed: each is the app's, so each is put in the index. The index is a
    /// cache of what Codex already said, so a failure here (an index file that is refused, a full disk) changes nothing
    /// for the chat: it is asked about in Codex's lists as before.
    fn note(&self, chats: impl Iterator<Item = (String, bool)>) {
        if let Some(index) = &self.index {
            let seen: Vec<_> = chats.map(|(chat, archived)| crate::store::Entry { archived, ..crate::store::Entry::codex_text(&chat) }).collect();
            if !seen.is_empty() {
                let _ = index.observe(&seen);
            }
        }
    }

    /// False once the process has gone
    pub fn alive(&self) -> bool {
        self.proc.alive()
    }

    pub(crate) fn signed_out(&self) -> bool {
        self.proc.signed_out()
    }

    /// Stops the process now: every chat of this hub ends
    pub fn close(&self) {
        self.proc.kill();
    }

    /// A new saved chat (`ephemeral: false`). Codex writes nothing until its first message.
    pub fn new_chat(&self, timeout: Duration) -> Result<Conversation, CodexError> {
        self.new_chat_in(Arc::default(), timeout, "")
    }

    /// [`Hub::new_chat`] for a chat that has its [`Turns`] already (a new thread that stands in for it), told the
    /// owner's saved `notes` (S11)
    pub fn new_chat_in(&self, turns: Arc<Turns>, timeout: Duration, notes: &str) -> Result<Conversation, CodexError> {
        let chat = Conversation::new_thread(&self.proc, &self.folder, false, Instant::now() + timeout, turns, notes, self.memory.as_ref())?;
        self.made.lock().unwrap().insert(chat.thread_id.clone());
        if let Some(index) = &self.index {
            let row = crate::store::Entry::codex_text(&chat.thread_id).tracked();
            // S28: a chat with the memory tools says in its record whether it has held outside content; none says so for a chat without
            let row = match chat.turns.memory() {
                Some(host) => row.with_tainted(host.chat().tainted()),
                None => row,
            };
            let _ = index.observe(&[row]);
        }
        Ok(chat)
    }

    /// S14: the models Codex lists, in its order (hidden ones left out; `crate::codex::models` checks every word)
    pub fn models(&self, timeout: Duration) -> Result<Vec<crate::codex::models::ModelInfo>, CodexError> {
        let deadline = Instant::now() + timeout;
        let mut models = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MODEL_PAGES {
            let mut params = json!({ "limit": 100 });
            if let Some(cursor) = &cursor {
                params["cursor"] = json!(cursor);
            }
            let page = self.proc.request("model/list", params, deadline)?;
            crate::codex::models::read_page(&page, &mut models);
            cursor = page["nextCursor"].as_str().filter(|c| !c.is_empty()).map(str::to_owned);
            // at the most models the app keeps, later pages are not asked: a page it would drop can't fail the list
            if cursor.is_none() || models.len() >= crate::codex::models::MAX_MODELS {
                break;
            }
        }
        Ok(models)
    }

    /// One page of the app's chats, newest first: only threads whose `cwd` is the app folder
    pub fn list(&self, cursor: Option<&str>, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        self.list_in(&self.folder, cursor, timeout)
    }

    pub(crate) fn archived(&self, cursor: Option<&str>, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        self.list_filtered(&self.folder, cursor, true, timeout)
    }

    /// One page of the saved threads whose `cwd` is `folder`, newest first (S10: confirms the app's folder chats;
    /// read only, nothing is resumed)
    pub fn list_in(&self, folder: &Path, cursor: Option<&str>, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        self.list_filtered(folder, cursor, false, timeout)
    }

    pub(crate) fn list_filtered(&self, folder: &Path, cursor: Option<&str>, archived: bool, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        let mut params = thread_list_params(folder, cursor, LIST_PAGE);
        if archived {
            params["archived"] = json!(true);
        }
        let page = self.proc.request("thread/list", params, Instant::now() + timeout)?;
        let data = page["data"].as_array().ok_or(CodexError::Protocol("thread/list without data"))?;
        let chats = data
            .iter()
            .filter(|t| t["cwd"].as_str().map(Path::new) == Some(folder)) // never trust the filter alone
            .filter_map(|t| {
                let id = t["id"].as_str().filter(|id| valid_id(id))?;
                let title = ["name", "preview"].into_iter().filter_map(|field| t[field].as_str())
                    .flat_map(str::lines).map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_owned();
                Some(ChatInfo { chat: id.into(), title, created_at: t["createdAt"].as_i64().unwrap_or(0), updated_at: t["updatedAt"].as_i64().unwrap_or(0), engine: crate::engine::EngineId::Codex, now: None, bot: None })
            })
            .collect::<Vec<ChatInfo>>();
        if folder == self.folder {
            self.note(chats.iter().map(|c| (c.chat.clone(), archived))); // the app's text chats, as Codex lists them
        }
        Ok((chats, page["nextCursor"].as_str().map(str::to_owned)))
    }

    pub(crate) fn request(&self, method: &'static str, params: Value) -> Result<Value, CodexError> {
        self.proc.request(method, params, Instant::now() + Duration::from_secs(10))
    }

    pub(crate) fn forget(&self, id: &str) {
        self.made.lock().unwrap().remove(id);
    }

    /// True when `id` is one of the app's chats: one this hub made, one the app's chat index has that Codex's own `cwd`
    /// agrees with, or one in `thread/list` with the app folder as its `cwd`. Pages through the whole list (never "not
    /// ours" from page 1); an error is an error, never `false`.
    ///
    /// The index is only a cache of "ours", never believed alone (S8: the `cwd` is checked before anything that could
    /// change it): a chat the index has is asked about once, by `thread/read`, and if Codex does not say the app folder
    /// the list decides and a stale entry is dropped. An entry whose last update failed is not believed at all.
    pub fn owns(&self, id: &str, deadline: Instant) -> Result<bool, CodexError> {
        if self.made.lock().unwrap().contains(id) {
            return Ok(true);
        }
        if self.cached_text_chat(id) {
            let read = self.proc.request("thread/read", json!({ "threadId": id }), deadline);
            if read.is_ok_and(|r| r["thread"]["cwd"].as_str().map(Path::new) == Some(self.folder.as_path())) {
                return Ok(true);
            }
            // Codex does not agree (gone, or moved to another folder): its list says, and the entry follows it
            let listed = self.lists(&self.folder, id, false, deadline)?;
            if !listed {
                self.forget_stale(id);
            }
            return Ok(listed);
        }
        let listed = self.lists(&self.folder, id, false, deadline)?;
        if listed {
            self.note(std::iter::once((id.to_owned(), false)));
        }
        Ok(listed)
    }

    /// The index has `id` as an active Codex text chat, and its entry is believed
    fn cached_text_chat(&self, id: &str) -> bool {
        let Some(index) = &self.index else { return false };
        index.trusts(id)
            && index
                .get(id)
                .ok()
                .flatten()
                // an archived chat is asked about in Codex's lists: Codex says what is active now
                .is_some_and(|e| e.engine == crate::engine::EngineId::Codex && e.folder.is_none() && !e.archived)
    }

    /// `id` is not an active chat of the app any more (Codex says so): its entry goes
    fn forget_stale(&self, id: &str) {
        if let Some(index) = &self.index {
            index.drop_stale(id);
        }
    }

    pub(crate) fn lists(&self, folder: &Path, id: &str, archived: bool, deadline: Instant) -> Result<bool, CodexError> {
        let mut cursor: Option<String> = None;
        loop {
            let left = deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
            let (chats, next) = self.list_filtered(folder, cursor.as_deref(), archived, left)?;
            if chats.iter().any(|c| c.chat == id) {
                return Ok(true);
            }
            match next {
                Some(next) if Some(&next) != cursor.as_ref() => cursor = Some(next),
                _ => return Ok(false),
            }
        }
    }

    /// Opens one of the app's saved chats again: checks the id, checks it is the app's (before anything else is
    /// asked about it: resuming would move a foreign thread into the app folder), resumes it with the safe settings,
    /// checks the effective settings, and loads its latest turns.
    pub fn open_chat(&self, id: &str, timeout: Duration) -> Result<(Conversation, Vec<HistoryTurn>), CodexError> {
        let turns = Arc::new(Turns::default());
        turns.mark_saved();
        self.open_chat_in(id, turns, timeout)
    }

    /// [`Hub::open_chat`] for a chat that has its [`Turns`] already
    pub fn open_chat_in(&self, id: &str, turns: Arc<Turns>, timeout: Duration) -> Result<(Conversation, Vec<HistoryTurn>), CodexError> {
        let deadline = Instant::now() + timeout;
        if !valid_id(id) {
            return Err(CodexError::BadId);
        }
        if !self.owns(id, deadline).map_err(|e| self.proc.open_error(e, deadline))? {
            return Err(self.proc.open_error(CodexError::NotOurs, deadline));
        }
        // S28: a chat with the memory tools gets them again, as its record says; a record with no flag (the chat has none) gets none. A chat
        // that already has them (the hub restarted) keeps its own, with the call ids it has seen
        let host = self.memory.as_ref().and_then(|m| turns.memory().or_else(|| m.recorded(id).map(|tainted| m.host(id, None, Some(tainted), turns.who_cell()))));
        let lane = self.proc.lane_with(id, host.clone())?; // before resume: its events come here
        let resumed = match self.proc.request("thread/resume", thread_resume_params(id, &self.folder), deadline).map_err(|e| self.proc.open_error(e, deadline)) {
            Err(CodexError::Rpc { code: -32600, .. }) => {
                // Codex refuses it: gone, or archived. A chat the index believed is looked up in the list once more: if
                // it is not an active chat of the app, that is `NotOurs` (the index was stale), not a missing file.
                if self.cached_text_chat(id) && !self.lists(&self.folder, id, false, deadline).unwrap_or(true) {
                    self.forget_stale(id);
                    return Err(CodexError::NotOurs);
                }
                return Err(CodexError::Missing);
            }
            other => other?,
        };
        if let Err(e) = check_effective(&resumed, &self.folder) {
            cut_off(&self.proc, true, id, lane.generation); // this opening's route only
            return Err(e);
        }
        let history = match self.history(id, deadline) {
            Ok(history) => history,
            Err(e) => {
                cut_off(&self.proc, true, id, lane.generation); // resumed but not opened: Codex is told at once
                return Err(e);
            }
        };
        turns.set_memory(host);
        Ok((Conversation::on(&self.proc, id.to_owned(), lane, true, turns), history))
    }

    /// The chat's latest turns (at most [`HISTORY_TURNS`]), oldest first
    pub(crate) fn history(&self, id: &str, deadline: Instant) -> Result<Vec<HistoryTurn>, CodexError> {
        history_of(&self.proc, id, deadline)
    }
}

/// The latest turns (at most [`HISTORY_TURNS`]) of thread `id` on `proc`, oldest first
pub(crate) fn history_of(proc: &Proc, id: &str, deadline: Instant) -> Result<Vec<HistoryTurn>, CodexError> {
    let mut turns = vec![];
    let mut cursor: Option<String> = None;
    while turns.len() < HISTORY_TURNS {
        let page = proc.request("thread/turns/list", turns_list_params(id, cursor.as_deref()), deadline)?;
        let data = page["data"].as_array().ok_or(CodexError::Protocol("thread/turns/list without data"))?;
        turns.extend(data.iter().map(history_turn));
        match page["nextCursor"].as_str() {
            Some(next) if Some(next) != cursor.as_deref() && !data.is_empty() => cursor = Some(next.to_owned()),
            _ => break,
        }
    }
    turns.truncate(HISTORY_TURNS);
    trim_steps(&mut turns, HISTORY_STEP_BYTES); // newest first: the latest steps keep their output
    turns.reverse(); // pages come newest first
    Ok(turns)
}

/// Steps' output and diffs, newest first, until `budget` bytes; older ones lose them (their lines stay)
pub(crate) fn trim_steps(turns: &mut [HistoryTurn], budget: usize) {
    let mut used = 0usize;
    // once a step doesn't fit, every older one is cut too: the newest kept, never an older smaller one (Tester #80)
    let mut full = false;
    for item in turns.iter_mut().flat_map(|t| t.items.iter_mut().rev()) {
        let Some(step) = item.step.as_mut() else { continue };
        let d = &mut step.detail;
        let size = d["output"].as_str().map_or(0, str::len)
            + d["changes"].as_array().into_iter().flatten().map(|c| c["diff"].as_str().map_or(0, str::len)).sum::<usize>();
        if !full && used + size <= budget {
            used += size;
            continue;
        }
        full = true;
        if size == 0 {
            continue; // nothing to cut: an empty output stays "No output"
        }
        if d["output"].is_string() {
            d["output"] = json!("");
            d["outputCut"] = json!(true);
        }
        if let Some(changes) = d["changes"].as_array_mut().filter(|c| !c.is_empty()) {
            changes.iter_mut().for_each(|c| c["diff"] = json!(""));
            d["diffsCut"] = json!(true);
        }
    }
}

pub(crate) fn history_turn(turn: &Value) -> HistoryTurn {
    let mut items = vec![];
    for item in turn["items"].as_array().into_iter().flatten() {
        let (kind, text) = match item["type"].as_str() {
            Some("userMessage") => {
                let text: Vec<&str> = item["content"].as_array().into_iter().flatten().filter_map(|c| (c["type"] == "text").then(|| c["text"].as_str()).flatten()).collect();
                (if items.iter().any(|i: &HistoryItem| i.kind == "user") { "steer" } else { "user" }, text.join("\n"))
            }
            // S11: a saved answer is shown without its suggestion block, and its suggestions are not offered again
            Some("agentMessage") => ("answer", crate::memory::suggest::split(item["text"].as_str().unwrap_or("")).0),
            // S10: the same reader as the live events, as if the item had just completed (plain text, cut)
            Some("commandExecution" | "fileChange" | "webSearch" | "mcpToolCall") => {
                if let Some(step) = crate::workspace::Activity::read(&json!({ "method": "item/completed", "params": { "item": item } })) {
                    items.push(HistoryItem { kind: "step", text: String::new(), step: Some(step) });
                }
                continue;
            }
            _ => continue,
        };
        if !text.is_empty() {
            items.push(HistoryItem { kind, text, step: None });
        }
    }
    HistoryTurn { status: turn["status"].as_str().unwrap_or("unknown").to_owned(), items }
}
