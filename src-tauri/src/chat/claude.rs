use super::*;
use crate::engine::claude::{self, ClaudeEngine, protocol, storage};
use crate::runtime::LoginControl;

pub const CLAUDE_ACCOUNT: &str = "default";
const ACCOUNT: &str = CLAUDE_ACCOUNT;
/// How long a cached Claude CLI status probe stays valid for `new_claude_chat` / `switch_to_claude` without a 2nd `auth status`.
pub(super) const STATUS_TTL: Duration = Duration::from_secs(20);

/// S18 B10: a Claude folder chat reads files with the CLI's own tools, inside the sandbox that has to let the CLI use its
/// account dir, where every chat's turns (notes included) are kept. The judge refuses every path to it, but a link in
/// the folder that points there is only as safe as the CLI's own check, so notes go to text chats only unless that is proven.
pub(super) const NOTES_IN_FOLDER_CHATS: bool = false;

/// S25: how long a compaction may take (a model request over the whole chat, not a quick reply; 2.5 s on a tiny chat in the probe)
const COMPACT_TIMEOUT: Duration = if cfg!(test) { Duration::from_secs(2) } else { Duration::from_secs(600) };

#[derive(Default)]
struct StatusCache {
    checking: bool,
    cached: Option<(ClaudeStatus, Instant)>,
    last: Option<(ClaudeStatus, u64)>,
    generation: u64,
}

#[derive(Default)]
pub(super) struct Claude {
    engine: Mutex<Option<Arc<ClaudeEngine>>>,
    setup: Mutex<Setup>,
    /// A Claude turn ended because the sign-in is no longer good (revoked or expired). The CLI's own status only sees that
    /// the login file exists, so it still says "logged in"; this says otherwise until the next sign-in succeeds. It is
    /// kept in memory only: nothing in the account folder is read, changed or deleted, and a restart asks again
    pub(super) signed_out: std::sync::atomic::AtomicBool,
    status_cache: Mutex<StatusCache>,
    status_cv: std::sync::Condvar,
    #[cfg(test)]
    status_probe: Mutex<Option<Arc<dyn Fn() -> ClaudeStatus + Send + Sync>>>,
    #[cfg(test)]
    test_status: Mutex<Option<ClaudeStatus>>,
    #[cfg(test)]
    test_spawner: Mutex<Option<claude::TestSpawnFn>>,
    #[cfg(test)]
    test_idle: Mutex<Option<Duration>>,
}

#[derive(Default)]
struct Setup {
    downloading: bool,
    download_failed: bool,
    signing_in: Option<Arc<LoginControl>>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeStatus {
    NotDownloaded,
    Downloading,
    SignedOut,
    SigningIn,
    Ready,
    Failed,
    Unsupported,
}

/// S23: the list `claude_models_list` answers
pub(super) fn protocol_model_list() -> Vec<ModelInfo> {
    protocol::model_list()
}

pub(super) fn error(kind: &'static str, message: &str) -> ErrorPayload {
    ErrorPayload { kind, message: message.into(), turn: None, chat: None, path: None, why: None, note: None }
}

/// What a Claude session that could not start tells the screen
fn start_error(e: CodexError) -> ErrorPayload {
    match e {
        CodexError::Busy => error("claude_max_chats", "Three Claude sessions are answering right now. Try again when one finishes."),
        CodexError::Closed => ErrorPayload::from(&e),
        _ => error("claude_start_failed", "Claude couldn't start"),
    }
}

impl Claude {
    pub(super) fn close(&self) {
        if let Some(cancel) = self.setup.lock().unwrap().signing_in.as_ref() {
            cancel.cancel();
        }
        if let Some(engine) = self.engine.lock().unwrap().take() {
            engine.close();
        }
        let mut cache = self.status_cache.lock().unwrap();
        cache.cached = None;
        cache.last = None;
        cache.generation = cache.generation.wrapping_add(1);
    }
}

impl Chats {
    fn claude_data(&self) -> &Path {
        self.folder.parent().expect("app data directory")
    }

    #[cfg(test)]
    pub(super) fn set_claude_test(
        &self,
        status: ClaudeStatus,
        idle: Duration,
        spawner: claude::TestSpawnFn,
    ) {
        *self.claude.test_status.lock().unwrap() = Some(status);
        *self.claude.test_idle.lock().unwrap() = Some(idle);
        *self.claude.test_spawner.lock().unwrap() = Some(spawner);
        self.claude.engine.lock().unwrap().take();
    }

    /// The chats that start from now on have commands on (their process starts at once, so it is told here)
    #[cfg(test)]
    pub(super) fn set_claude_test_commands(&self, on: bool) {
        self.claude_engine(self.epoch()).unwrap().set_test_commands(on);
    }

    #[cfg(test)]
    pub(super) fn set_claude_test_status(&self, status: ClaudeStatus) {
        *self.claude.test_status.lock().unwrap() = Some(status);
    }

    #[cfg(test)]
    pub(super) fn claude_live_processes(&self) -> usize {
        self.claude
            .engine
            .lock()
            .unwrap()
            .as_ref()
            .map_or(0, |e| e.live_process_count())
    }

    #[cfg(test)]
    pub(super) fn set_claude_after_spawn_hook(&self, hook: impl FnOnce() + Send + 'static) {
        self.claude
            .engine
            .lock()
            .unwrap()
            .as_ref()
            .expect("claude engine initialized")
            .set_after_spawn_hook(hook);
    }

    pub(super) fn claude_engine(&self, since: u64) -> Result<Arc<ClaudeEngine>, CodexError> {
        let mut slot = self.claude.engine.lock().unwrap();
        if self.epoch() != since {
            return Err(CodexError::Closed);
        }
        if let Some(engine) = slot.as_ref()
            && engine.alive()
        {
            return Ok(Arc::clone(engine));
        }
        #[cfg(test)]
        let engine = if let Some(spawner) = self.claude.test_spawner.lock().unwrap().clone() {
            let idle = self
                .claude
                .test_idle
                .lock()
                .unwrap()
                .unwrap_or(Duration::from_secs(60 * 60));
            Arc::new(ClaudeEngine::with_test_spawner(
                self.claude_data().to_owned(),
                ACCOUNT.into(),
                idle,
                spawner,
            ))
        } else {
            Arc::new(ClaudeEngine::new(
                self.claude_data().to_owned(),
                ACCOUNT.into(),
                protocol::ENGINE_MODEL.into(),
            ))
        };
        #[cfg(not(test))]
        let engine = Arc::new(ClaudeEngine::new(
            self.claude_data().to_owned(),
            ACCOUNT.into(),
            protocol::ENGINE_MODEL.into(),
        ));
        if let Some(bots) = &self.bots {
            engine.set_bots(Arc::clone(bots));
        }
        // S28: with both stores the chats have the three memory tools; a chat that held outside content is written to its record by session id
        if let Some((owner, model)) = self.memory_stores() {
            let index = Arc::clone(&self.index);
            let rules = self.bots.clone().map(|bots| crate::memory::tools::Rules { bots, index: Arc::clone(&self.index) });
            engine.set_memory(crate::engine::claude::MemoryLink {
                rules,
                owner,
                model,
                keep: Arc::new(move |native| index.set_tainted(EngineId::Claude, native).is_ok()),
            });
        }
        *slot = Some(Arc::clone(&engine));
        Ok(engine)
    }

    /// A sign-in just finished well: the "signed out" mark of a failed turn is gone
    pub(super) fn claude_signed_in(&self) {
        self.claude.signed_out.store(false, std::sync::atomic::Ordering::SeqCst);
        self.invalidate_claude_status();
    }

    /// The login command ended: only a finished, not cancelled one is a new token; a failed or cancelled one keeps the mark
    pub(super) fn claude_login_ended(&self, finished: bool, cancelled: bool) {
        if finished && !cancelled {
            self.claude_signed_in();
        }
    }

    #[cfg(test)]
    pub(super) fn set_claude_status_probe(&self, probe: impl Fn() -> ClaudeStatus + Send + Sync + 'static) {
        *self.claude.test_status.lock().unwrap() = None;
        *self.claude.status_probe.lock().unwrap() = Some(Arc::new(probe));
        self.invalidate_claude_status();
    }

    pub(super) fn invalidate_claude_status(&self) {
        let mut cache = self.claude.status_cache.lock().unwrap();
        cache.cached = None;
        cache.last = None;
        cache.generation = cache.generation.wrapping_add(1);
    }

    fn claude_setup_status(&self) -> Option<ClaudeStatus> {
        let setup = self.claude.setup.lock().unwrap();
        if setup.downloading { return Some(ClaudeStatus::Downloading); }
        if setup.signing_in.is_some() { return Some(ClaudeStatus::SigningIn); }
        if setup.download_failed { return Some(ClaudeStatus::Failed); }
        None
    }

    fn probe_claude_status(&self) -> ClaudeStatus {
        #[cfg(test)]
        if let Some(probe) = self.claude.status_probe.lock().unwrap().clone() {
            return probe();
        }
        if self.claude.signed_out.load(std::sync::atomic::Ordering::SeqCst) {
            return ClaudeStatus::SignedOut;
        }
        match crate::runtime::auth_status(self.claude_data(), ACCOUNT) {
            Ok(status) if status.logged_in => ClaudeStatus::Ready,
            Ok(_) => ClaudeStatus::SignedOut,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => ClaudeStatus::NotDownloaded,
            Err(_) => ClaudeStatus::Failed,
        }
    }

    pub(super) fn claude_status(&self) -> ClaudeStatus {
        self.claude_status_with(false, STATUS_TTL)
    }

    pub(super) fn refresh_claude_status(&self) -> ClaudeStatus {
        self.claude_status_with(true, STATUS_TTL)
    }

    pub(super) fn claude_status_with(&self, force_refresh: bool, ttl: Duration) -> ClaudeStatus {
        #[cfg(test)]
        if let Some(status) = *self.claude.test_status.lock().unwrap() {
            let signed_out = self.claude.signed_out.load(std::sync::atomic::Ordering::SeqCst);
            return if signed_out && status == ClaudeStatus::Ready { ClaudeStatus::SignedOut } else { status };
        }
        #[cfg(test)]
        let has_probe = self.claude.status_probe.lock().unwrap().is_some();
        #[cfg(not(test))]
        let has_probe = false;
        if !has_probe && !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            return ClaudeStatus::Unsupported;
        }
        struct CheckingGuard<'a> {
            claude: &'a Claude,
            done: bool,
        }
        impl Drop for CheckingGuard<'_> {
            fn drop(&mut self) {
                if !self.done {
                    self.claude.status_cache.lock().unwrap().checking = false;
                    self.claude.status_cv.notify_all();
                }
            }
        }
        loop {
            if let Some(status) = self.claude_setup_status() {
                return status;
            }
            if self.claude.signed_out.load(std::sync::atomic::Ordering::SeqCst) {
                return ClaudeStatus::SignedOut;
            }
            let mut cache = self.claude.status_cache.lock().unwrap();
            if !force_refresh
                && let Some((status, at)) = cache.cached
                && at.elapsed() < ttl
            {
                return status;
            }
            if cache.checking {
                let mut waited_gen = None;
                while cache.checking {
                    cache = self.claude.status_cv.wait(cache).unwrap();
                }
                if let Some((status, at)) = cache.cached
                    && at.elapsed() < ttl
                {
                    return status;
                }
                if let Some((status, probe_gen)) = cache.last
                    && probe_gen == cache.generation
                {
                    waited_gen = Some(status);
                }
                drop(cache);
                if let Some(status) = waited_gen {
                    if self.claude.signed_out.load(std::sync::atomic::Ordering::SeqCst) {
                        return self.claude_setup_status().unwrap_or(ClaudeStatus::SignedOut);
                    }
                    return self.claude_setup_status().unwrap_or(status);
                }
                continue;
            }
            let epoch = cache.generation;
            cache.checking = true;
            cache.last = None;
            drop(cache);
            let mut guard = CheckingGuard { claude: &self.claude, done: false };
            let status = self.probe_claude_status();
            let mut cache = self.claude.status_cache.lock().unwrap();
            cache.checking = false;
            if cache.generation == epoch && !self.claude.signed_out.load(std::sync::atomic::Ordering::SeqCst) {
                cache.last = Some((status, epoch));
                if matches!(status, ClaudeStatus::Ready | ClaudeStatus::SignedOut | ClaudeStatus::NotDownloaded) {
                    cache.cached = Some((status, Instant::now()));
                }
            }
            guard.done = true;
            drop(cache);
            self.claude.status_cv.notify_all();
            if self.claude.signed_out.load(std::sync::atomic::Ordering::SeqCst) {
                return self.claude_setup_status().unwrap_or(ClaudeStatus::SignedOut);
            }
            return self.claude_setup_status().unwrap_or(status);
        }
    }

    /// True if `chat` is a live or indexed Claude text chat.
    pub(super) fn is_claude_chat(&self, chat: &str) -> bool {
        if self.entry(chat).is_some_and(|e| e.engine == EngineId::Claude) {
            return true;
        }
        codex::valid_id(chat)
            && self
                .index
                .get(chat)
                .ok()
                .flatten()
                .is_some_and(|e| e.active().0 == EngineId::Claude)
    }

    /// Reads summaries of saved Claude chats matching `archived` (skipped if unreadable/missing), preferring any custom index title.
    pub(super) fn claude_list_rows(&self, archived: bool) -> Vec<ChatInfo> {
        let Ok(entries) = self.index.all() else {
            return Vec::new();
        };
        let items: Vec<(String, Option<String>)> = entries
            .into_iter()
            .filter(|e| e.engine == EngineId::Claude && e.folder.is_none() && e.archived == archived)
            .map(|e| (e.chat, e.title))
            .collect();
        if items.is_empty() {
            return Vec::new();
        }
        let Ok(Some(proj_dir)) = storage::open_project_dir(self.claude_data(), ACCOUNT) else {
            return Vec::new();
        };
        items
            .into_iter()
            .filter_map(|(id, custom)| {
                let mut info = storage::read_summary_in(&proj_dir, &id).ok()?;
                if let Some(title) = custom {
                    info.title = title;
                }
                Some(info)
            })
            .collect()
    }

    /// The summary of a saved Claude text chat's session `id`, if its file can be read
    pub(super) fn claude_text_summary(&self, id: &str) -> Option<ChatInfo> {
        let dir = storage::open_project_dir(self.claude_data(), ACCOUNT).ok().flatten()?;
        storage::read_summary_in(&dir, id).ok()
    }

    /// S17: the saved Claude folder chats matching `archived`, with their folder: only those whose folder passes rule 3
    /// again as it is (not moved, not a link), each read from its own folder's session directory
    pub(super) fn claude_folder_rows(&self, archived: bool) -> Vec<FolderChatInfo> {
        let (Ok(entries), Ok(ws)) = (self.index.all(), self.workspace()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut seen: Vec<PathBuf> = Vec::new();
        for folder in entries.iter().filter(|e| e.engine == EngineId::Claude && e.archived == archived).filter_map(|e| e.folder.clone()) {
            if seen.contains(&folder) {
                continue;
            }
            seen.push(folder.clone());
            if ws.guard().folder(&folder).ok().as_ref() != Some(&folder) {
                continue;
            }
            let Ok(Some(proj_dir)) = storage::open_project_dir_for(self.claude_data(), ACCOUNT, Some(&folder)) else {
                continue;
            };
            for e in entries.iter().filter(|e| e.engine == EngineId::Claude && e.archived == archived && e.folder.as_ref() == Some(&folder)) {
                if let Ok(mut info) = storage::read_summary_in(&proj_dir, &e.chat) {
                    if let Some(title) = &e.title {
                        info.title.clone_from(title);
                    }
                    out.push(FolderChatInfo { info, folder: folder.to_string_lossy().into_owned() });
                }
            }
        }
        out
    }

    /// S23: the Thinking level a new Claude session of `model` starts with: the last one picked in any Claude chat, if this
    /// model has it; none otherwise (then nothing is sent, and the CLI uses its own default)
    pub(super) fn claude_start_effort(&self, model: &str) -> Option<String> {
        self.last_claude_effort.lock().unwrap().clone().filter(|level| protocol::is_allowed_effort(model, level))
    }

    /// S23/S37: picks the model and Thinking level of the Claude chat `entry`'s next messages. The model is one of
    /// [`protocol::MODELS`] and the level one of that model's ([`protocol::is_allowed_effort`]); anything else is `bad_model`
    /// and changes nothing. Allowed while a reply runs: it applies from the next message. The level is also the one a new
    /// Claude chat starts with.
    pub(super) fn set_claude_pick(&self, entry: &Entry, model: &str, effort: Option<&str>) -> Result<Pick, ErrorPayload> {
        let bad = || error("bad_model", "That Claude model or thinking level is not available");
        let session = entry.claude.as_ref().ok_or_else(bad)?;
        let level = effort.ok_or_else(bad)?;
        if !protocol::is_allowed_effort(model, level) {
            return Err(bad());
        }
        session.set_model(model).map_err(|_| bad())?;
        session.set_effort(level).map_err(|_| bad())?;
        *self.last_claude_effort.lock().unwrap() = Some(level.to_owned());
        self.keep_claude_pick(&entry.thread.lock().unwrap(), session);
        Ok(Pick { model: model.to_owned(), effort: Some(level.to_owned()) })
    }

    /// S37: a picked model that no message has gone out with is kept in the chat's index row, so it is still picked after
    /// the app is closed. Best effort: unwritten, the chat reopens on the model of its last message.
    fn keep_claude_pick(&self, chat: &str, session: &claude::ClaudeSession) {
        drop(self.index.set_picked(chat, || {
            let model = session.model();
            session.effort().filter(|_| model != session.sent_model()).map(|level| (model, level))
        }));
    }

    /// S23/S37: `chat_model` of a Claude chat: its pick (none until a level is picked or a new chat took the last one) and
    /// the model its last message went out with (the screen keeps that one's row until a message goes out on another)
    pub(super) fn claude_chat_model(&self, entry: &Entry) -> Result<ChatModel, ErrorPayload> {
        let session = entry.claude.as_ref().ok_or_else(|| error("bad_model", "That Claude model or thinking level is not available"))?;
        let pick = session.effort().map(|level| Pick { model: session.model(), effort: Some(level) });
        Ok(ChatModel { pick, in_use: Some(InUse { model: session.sent_model(), effort: None }), bot: None })
    }

    pub(super) fn new_claude_chat(&self, since: u64, model: Option<&str>) -> Result<NewChat, ErrorPayload> {
        let model = protocol::MODELS
            .into_iter()
            .find(|name| Some(*name) == model)
            .ok_or_else(|| error("bad_model", "Choose a supported Claude model"))?;
        let fail = |e: CodexError| ErrorPayload::from(&e);
        if self.claude_status() != ClaudeStatus::Ready {
            return Err(error("claude_not_ready", "Set up and sign in to Claude first"));
        }
        let told = self.memory_writes(); // S32: before the notes are read
        // Check index room before spawning so a full index never creates an untracked chat.
        self.index.check_room_claude().map_err(fail)?;
        let engine = self.claude_engine(since).map_err(fail)?;
        let turn = Arc::new(Turns::default());
        let (text, _, rules_unread) = self.claude_told(None, &crate::bots::Who::Default);
        turn.set_rules_unread(rules_unread); // S36
        let session = engine.new_session(model, self.claude_start_effort(model).as_deref(), turn.clone(), text).map_err(|e| {
            self.invalidate_claude_status();
            start_error(e)
        })?;
        let chat = session.thread_id().to_owned();
        let mut entries = self.chats.lock().unwrap();
        if self.epoch() != since {
            session.close();
            return Err(fail(CodexError::Closed));
        }
        let entry = Entry::new_claude(&chat, session, turn);
        entry.told.store(told, Ordering::SeqCst);
        entries.insert(chat.clone(), entry);
        Ok(NewChat { chat, folder: None, folder_skipped: None, own_folder: false })
    }

    /// S17: a new read-only Claude chat in `folder`. The folder passes rule 3 first (`Guard::folder`: the real path is
    /// the one the process gets and the record keeps), no other provider may hold that real path, and the process starts
    /// now: a folder or a profile that is refused leaves no chat.
    pub(super) fn new_claude_folder_chat(&self, folder: &Path, since: u64, model: Option<&str>, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Result<NewChat, ErrorPayload> {
        self.new_claude_folder_chat_but(folder, since, model, emit, None)
    }

    /// [`Chats::new_claude_folder_chat`]; the open chat `but` (the one this replaces) does not count as holding the folder
    fn new_claude_folder_chat_but(&self, folder: &Path, since: u64, model: Option<&str>, emit: impl Fn(ClosedPayload) + Send + Sync + 'static, but: Option<&str>) -> Result<NewChat, ErrorPayload> {
        let model = protocol::MODELS
            .into_iter()
            .find(|name| Some(*name) == model)
            .ok_or_else(|| error("bad_model", "Choose a supported Claude model"))?;
        let fail = |e: CodexError| ErrorPayload::from(&e);
        if self.claude_status() != ClaudeStatus::Ready {
            return Err(error("claude_not_ready", "Set up and sign in to Claude first"));
        }
        let real = self.workspace().map_err(fail)?.guard().folder(folder).map_err(|e| fail(CodexError::FolderRefused(e)))?;
        // a case-sensitive volume (the folder or a parent) is refused by the sandbox at the start; said plainly here first
        if crate::runtime::folder_case_sensitive(&real) {
            return Err(ErrorPayload { why: Some("case_sensitive"), path: Some(real.to_string_lossy().into_owned()), ..error("folder_refused", "Claude can't work in a folder on a case-sensitive disk") });
        }
        // the provider check, the start and the keep are one step under the creation lock (Codex's new folder chat takes it too)
        let _creating = self.folder_create.lock().unwrap_or_else(|e| e.into_inner());
        let told = self.memory_writes(); // S32: before the notes are read
        self.claude_folder_free(&real, but)?;
        self.index.check_room(&real).map_err(fail)?;
        let engine = self.claude_engine(since).map_err(fail)?;
        let turn = Arc::new(Turns::default());
        let (text, _, rules_unread) = self.claude_told(Some(&real), &crate::bots::Who::Default);
        turn.set_rules_unread(rules_unread); // S36
        let session = engine.new_folder_session(model, self.claude_start_effort(model).as_deref(), &real, turn.clone(), text).map_err(|e| {
            self.invalidate_claude_status();
            match e {
                CodexError::Busy => error(
                    "claude_max_chats",
                    "Three Claude sessions are answering right now. Try again when one finishes.",
                ),
                CodexError::Closed => fail(e),
                _ => error("claude_start_failed", "Claude couldn't start"),
            }
        })?;
        let chat = session.thread_id().to_owned();
        let cards = self.approvals_for(&chat, emit);
        let mut entries = self.chats.lock().unwrap();
        if self.epoch() != since {
            session.close();
            return Err(fail(CodexError::Closed));
        }
        let entry = Entry::new_claude_folder(&chat, session, turn, cards);
        entry.told.store(told, Ordering::SeqCst);
        entries.insert(chat.clone(), entry);
        Ok(NewChat { chat, folder: Some(real.to_string_lossy().into_owned()), folder_skipped: None, own_folder: false })
    }

    /// One provider holds a real folder (S17): a folder with a chat of Codex, or of a Claude chat not yet saved, is
    /// refused to the other engine. A Claude folder chat may share its folder with other Claude folder chats.
    fn claude_folder_free(&self, real: &Path, but: Option<&str>) -> Result<(), ErrorPayload> {
        if self.folder_provider_but(real, but).map_err(|e| ErrorPayload::from(&e))?.is_some_and(|p| p != EngineId::Claude) {
            return Err(error("folder_in_use", "Another assistant already has chats in this folder"));
        }
        Ok(())
    }

    /// Who holds `real`: a chat in the record (saved) or an open chat of the app (not yet saved)
    pub(super) fn folder_provider(&self, real: &Path) -> Result<Option<EngineId>, CodexError> {
        self.folder_provider_but(real, None)
    }

    /// [`Chats::folder_provider`] without the open chat `but`
    fn folder_provider_but(&self, real: &Path, but: Option<&str>) -> Result<Option<EngineId>, CodexError> {
        if let Some(e) = self.index.all()?.into_iter().filter(|e| Some(e.chat.as_str()) != but).find(|e| e.folder.as_deref() == Some(real)) {
            return Ok(Some(e.engine));
        }
        Ok(self.chats.lock().unwrap().iter().filter(|(key, _)| Some(key.as_str()) != but).find_map(|(_, e)| match (&e.claude, &e.folder) {
            (Some(s), _) if s.folder() == Some(real) => Some(EngineId::Claude),
            (None, Some((f, _))) if f == real => Some(EngineId::Codex),
            _ => None,
        }))
    }

    /// S17: the pane's empty chat (a Codex folder chat or a Claude chat, no message, never saved) becomes a new Claude
    /// chat in `folder` (`None`: without one, S35). As [`Chats::replace_empty_claude`]: the new chat is made first (a refused folder leaves the old
    /// chat as it was), the old one is let go after, and the old one does not count as holding the folder.
    pub(super) fn replace_empty_with_claude(&self, old: &str, folder: Option<&Path>, since: u64, model: Option<&str>, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Result<NewChat, ErrorPayload> {
        let lock = self.open_lock(old);
        let _open = lock.lock().unwrap();
        let in_chat = |e: ErrorPayload| e.in_chat(old);
        let entry = self.entry(old).ok_or_else(|| not_open().in_chat(old))?;
        let not_empty = || in_chat(error("chat_not_empty", "This chat already has messages"));
        // a Codex folder chat is in the record from the moment it is made (nothing sent yet); a Claude chat is not
        let recorded = self.index.get(old).map_err(|e| ErrorPayload::from(&e).in_chat(old))?;
        if entry.turns.load(Ordering::SeqCst) != 0 || entry.turn.saved() || recorded.as_ref().is_some_and(|e| e.engine != EngineId::Codex || e.folder.is_none()) {
            return Err(not_empty());
        }
        let claim = entry.turn.claim_empty().map_err(|e| match e {
            ClaimError::NotEmpty => not_empty(),
            ClaimError::Busy => in_chat(ErrorPayload::from(&CodexError::Busy)),
            ClaimError::Gone => in_chat(not_open()),
        })?;
        let made = match folder {
            Some(folder) => self.new_claude_folder_chat_but(folder, since, model, emit, Some(old))?,
            None => self.new_claude_chat(since, model)?,
        };
        // the old record would keep holding the folder: if it cannot go, the new chat goes and the old one stays as it was
        if recorded.is_some() {
            if let Err(e) = self.index.remove(old) {
                if let Some(Some(session)) = self.entry(&made.chat).map(|n| n.claude.clone()) {
                    session.close();
                }
                self.chats.lock().unwrap().remove(&made.chat);
                return Err(ErrorPayload::from(&e).in_chat(old));
            }
        }
        claim.retire();
        match &entry.claude {
            Some(session) => session.close(),
            None => {
                self.release(old);
                if let Some((conv, _)) = entry.conv.lock().unwrap().take() {
                    conv.close();
                }
            }
        }
        self.chats.lock().unwrap().remove(old);
        Ok(made)
    }

    /// S16: an empty Claude chat (no message sent, never saved) becomes a new Codex text chat (`claude`: false) or a
    /// new Claude chat of `model` (`claude`: true) in the same pane. The new chat is made first, so a failure leaves
    /// the old Claude chat as it was; then its process is closed and the entry is dropped. Nothing stays behind: no
    /// process, no index row, no map entry.
    pub(super) fn replace_empty_claude(&self, old: &str, since: u64, claude: bool, model: Option<&str>) -> Result<NewChat, ErrorPayload> {
        let lock = self.open_lock(old);
        let _open = lock.lock().unwrap();
        let in_chat = |e: ErrorPayload| e.in_chat(old);
        let entry = self.entry(old).ok_or_else(|| not_open().in_chat(old))?;
        let session = entry
            .claude
            .as_ref()
            .filter(|_| entry.engine == EngineId::Claude)
            .ok_or_else(|| in_chat(error("not_claude", "Only a Claude chat can go back to Codex")))?;
        let not_empty = || in_chat(error("chat_not_empty", "This chat already has messages"));
        if entry.turn.saved() || self.index.get(old).map_err(|e| ErrorPayload::from(&e).in_chat(old))?.is_some() {
            return Err(not_empty());
        }
        // The claim is decided under the lock `chat_send` takes in `Turns::begin`: a send that began first makes the
        // chat not empty; a send that comes after finds the claim (busy) or the retired chat (gone). Held until the
        // Codex chat exists, so no send reaches Claude or the index in between.
        let claim = entry.turn.claim_empty().map_err(|e| match e {
            ClaimError::NotEmpty => not_empty(),
            ClaimError::Busy => in_chat(ErrorPayload::from(&CodexError::Busy)),
            ClaimError::Gone => in_chat(not_open()),
        })?;
        // on failure the claim is dropped: the chat is as it was
        let made = if claude { self.new_claude_chat(since, model)? } else { self.new_chat(since)? };
        claim.retire();
        session.close();
        self.chats.lock().unwrap().remove(old);
        Ok(made)
    }

    /// S18 L4: the text chat `chat` (Codex, with messages) goes on in a Claude session of `model` from its next message. The
    /// chat keeps its id and its first session; the new session joins the index with the first message (a switch nobody
    /// sends into leaves nothing behind). A running reply makes it `busy`; a note this chat was sent that Claude may not see
    /// makes it `engine_not_allowed` (B11). Nothing changes unless every check passes.
    pub(super) fn switch_to_claude(&self, chat: &str, since: u64, model: Option<&str>) -> Result<Switched, ErrorPayload> {
        if !self.engine_switch {
            return Err(error("switch_off", "Changing a chat's engine is off").in_chat(chat));
        }
        let model = protocol::MODELS.into_iter().find(|name| Some(*name) == model).ok_or_else(|| error("bad_model", "Choose a supported Claude model"))?;
        let key = self.key_of(chat);
        let entry = self.entry(&key).ok_or_else(|| not_open().in_chat(&key))?;
        if let Some(session) = entry.claude.as_ref().filter(|_| entry.engine == EngineId::Claude) {
            return Ok(Switched { chat: key, engine: EngineId::Claude, model: session.model().to_owned(), changed: false });
        }
        let in_chat = |e: ErrorPayload| e.in_chat(&key);
        let thread = entry.thread.lock().unwrap().clone();
        let lock = self.open_lock(&self.lock_thread(&key, &thread));
        let _one = lock.lock().unwrap();
        if self.epoch() != since {
            return Err(in_chat(ErrorPayload::from(&CodexError::Closed)));
        }
        if !self.entry(&key).is_some_and(|now| Arc::ptr_eq(&now, &entry)) {
            return Err(in_chat(not_open())); // changed while this waited
        }
        if entry.folder.is_some() {
            return Err(in_chat(error("claude_text_only", "A folder chat keeps its engine")));
        }
        if self.claude_status() != ClaudeStatus::Ready {
            return Err(in_chat(error("claude_not_ready", "Set up and sign in to Claude first")));
        }
        // a reply that is running, or a chat nothing was sent in yet (an empty chat is changed with `chat_new`)
        let change = entry.turn.change().map_err(|e| {
            in_chat(match e {
                CodexError::Missing => error("chat_empty", "Send a message first, or start a new chat in Claude"),
                e => ErrorPayload::from(&e),
            })
        })?;
        let row = self.index.get(&thread).map_err(|_| in_chat(notes::unknown_history()))?.ok_or_else(|| in_chat(notes::unknown_history()))?;
        if row.folder.is_some() || row.archived || row.active() != (EngineId::Codex, thread.as_str()) {
            return Err(in_chat(ErrorPayload::from(&CodexError::NotOurs)));
        }
        if row.later.len() + 1 >= crate::store::MAX_SEGMENTS {
            return Err(in_chat(error("switch_limit", "This chat has changed engine too many times")));
        }
        self.check_handoff_notes(&key, &row, EngineId::Claude).map_err(in_chat)?;
        // what Claude is handed with the first message; a chat whose talk cannot be told does not move (the divider says it did)
        let block = handoff::build(&self.said(&row.chat, &thread, since)).ok_or_else(|| in_chat(error("handoff_failed", "The talk so far could not be collected for Claude")))?;
        let engine = self.claude_engine(since).map_err(|e| in_chat(ErrorPayload::from(&e)))?;
        let turn = Arc::new(Turns::default());
        // S33 I3: told what its own bot may see (a chat with no bot right sees no notes), text and taint from one read
        let who = self.bot_of(&row.chat);
        self.serve(&turn, &who);
        let (told, told_tainted, rules_unread) = self.claude_told(None, &who);
        turn.set_rules_unread(rules_unread); // S36
        let session = engine.new_session(model, self.claude_start_effort(model).as_deref(), turn.clone(), told).map_err(|e| {
            self.invalidate_claude_status();
            in_chat(start_error(e))
        })?;
        // S28: a chat that holds outside content keeps the mark when it moves here; a row with no mark (every Codex row) counts as marked
        if (row.is_tainted() || told_tainted) && let Some(tools) = session.memory() {
            tools.start_tainted();
        }
        let mut map = self.chats.lock().unwrap();
        if self.epoch() != since {
            session.close();
            return Err(in_chat(ErrorPayload::from(&CodexError::Closed)));
        }
        change.retire();
        map.remove(&key);
        self.handoffs.lock().unwrap_or_else(|e| e.into_inner()).insert(row.chat.clone(), block);
        map.insert(row.chat.clone(), Entry::new_claude(&row.chat, session, turn));
        drop(map);
        // the old conversation lets go (best effort: the thread stays in Codex as the chat's first session), and what this chat
        // was sent is not what Claude was sent
        if let Some((conv, _)) = entry.conv.lock().unwrap().take() {
            conv.release();
        }
        entry.expire_suggestions();
        self.forget_notes(&key);
        self.forget_notes(&row.chat);
        Ok(Switched { chat: row.chat, engine: EngineId::Claude, model: model.to_owned(), changed: true })
    }

    /// What the model menu may show for `chat` before a tap (see [`SwitchOptions`]); decides nothing: `chat_engine_switch` checks again
    pub(super) fn switch_options(&self, chat: &str) -> SwitchOptions {
        let key = self.key_of(chat);
        let no = |why| SwitchOptions { claude: false, why: Some(why), note: None, busy: false };
        if !self.engine_switch {
            return no("off");
        }
        let Some(entry) = self.entry(&key) else { return no("not_open") };
        if entry.folder.is_some() {
            return no("folder");
        }
        if entry.engine == EngineId::Claude {
            return no("claude");
        }
        if self.claude_status() != ClaudeStatus::Ready {
            return no("claude_not_ready");
        }
        if !entry.turn.saved() {
            return no("empty");
        }
        let thread = entry.thread.lock().unwrap().clone();
        let Some(row) = self.index.get(&thread).ok().flatten() else { return no("note_history_unknown") };
        if let Err(e) = self.check_handoff_notes(&key, &row, EngineId::Claude) {
            let why = e.why.unwrap_or(if e.note.is_some() { "note" } else { "note_history_unknown" });
            return SwitchOptions { note: e.note, ..no(why) };
        }
        SwitchOptions { claude: true, why: None, note: None, busy: entry.turn.phase() != codex::Phase::Idle }
    }

    /// The sessions of `chat` before the one it is in now (`upto`: its id; a session not in the record yet ends nothing, so all
    /// of them are before it), as the screen shows them above this one. A session that cannot be read now is left out.
    fn earlier_parts(&self, chat: &str, upto: &str, since: u64) -> Vec<Earlier> {
        let Some(row) = self.index.get(chat).ok().flatten() else { return vec![] };
        let mut out = vec![];
        for (engine, native) in row.segments().take_while(|(_, n)| *n != upto) {
            let turns = match engine {
                EngineId::Claude => storage::read_session_for(self.claude_data(), ACCOUNT, row.folder.as_deref(), native).map(|s| s.turns).ok(),
                EngineId::Codex => self.hub(since).and_then(|hub| hub.history(native, Instant::now() + DEFAULT_TIMEOUT)).ok(),
            };
            out.extend(turns.map(|turns| Earlier { engine, turns }));
        }
        out
    }

    /// Opens a saved Claude chat without starting a process (works signed out).
    pub(super) fn open_claude(&self, chat: &str, since: u64, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Result<Opened, ErrorPayload> {
        let in_chat = |e: CodexError| {
            let mut p = ErrorPayload::from(&e).in_chat(chat);
            if matches!(e, CodexError::FolderRefused(_)) {
                // a saved folder chat whose folder was moved, replaced by a link or refused now: the screen names it
                p.path = self.index.get(chat).ok().flatten().and_then(|e| e.folder).map(|f| f.to_string_lossy().into_owned());
            }
            p
        };
        if !codex::valid_id(chat) {
            return Err(in_chat(CodexError::BadId));
        }
        let lock = self.open_lock(chat);
        let _one = lock.lock().unwrap();
        if self.epoch() != since {
            return Err(in_chat(CodexError::Closed));
        }
        if let Some(entry) = self.entry(chat)
            && let Some(session) = &entry.claude
        {
            if entry.claude_loaded.load(Ordering::SeqCst) {
                return Ok(Opened {
                    chat: chat.to_owned(),
                    loaded: true,
                    turns: vec![],
                    last_turn: entry.turns.load(Ordering::SeqCst),
                    folder: session.folder().map(|f| f.to_string_lossy().into_owned()),
                    engine: Some(EngineId::Claude),
                    earlier: vec![],
                    model: Some(session.model().to_owned()),
                });
            }
            if !entry.turn.saved() {
                entry.claude_loaded.store(true, Ordering::SeqCst);
                return Ok(Opened {
                    chat: chat.to_owned(),
                    loaded: false,
                    turns: vec![],
                    last_turn: entry.turns.load(Ordering::SeqCst),
                    folder: session.folder().map(|f| f.to_string_lossy().into_owned()),
                    engine: Some(EngineId::Claude),
                    earlier: self.earlier_parts(chat, session.id(), since), // a chat that changed engine and has not sent yet
                    model: Some(session.model().to_owned()),
                });
            }
        }
        let indexed = self.index.get(chat).map_err(in_chat)?;
        let Some(indexed) = indexed.filter(|e| e.active().0 == EngineId::Claude && !e.archived) else {
            return Err(in_chat(CodexError::NotOurs));
        };
        // S18 L4: the session it is in now (the chat's own id, unless it changed engine)
        let native = indexed.active().1.to_owned();
        let earlier = self.earlier_parts(chat, &native, since);
        let folder = indexed.folder;
        let picked = indexed.picked;
        if let Some(folder) = &folder {
            self.claude_folder_still(folder).map_err(in_chat)?;
        }
        let saved = storage::read_session_for(self.claude_data(), ACCOUNT, folder.as_deref(), &native).map_err(|e| match e {
            CodexError::Protocol("unsupported Claude model") => {
                error("bad_model", "Unsupported Claude model").in_chat(chat)
            }
            other => in_chat(other),
        })?;
        let engine = self.claude_engine(since).map_err(in_chat)?;
        let tainted = self.index.starts_tainted(chat); // S28: a record that says nothing is tainted
        let mut map = self.chats.lock().unwrap();
        if self.epoch() != since {
            return Err(in_chat(CodexError::Closed));
        }
        let (last_turn, model) = match map.get(chat) {
            Some(entry) => {
                entry.turn.mark_saved();
                entry.claude_loaded.store(true, Ordering::SeqCst);
                (entry.turns.load(Ordering::SeqCst), entry.claude.as_ref().map_or_else(|| saved.model.clone(), |s| s.model()))
            }
            None => {
                let turn = Arc::new(Turns::default());
                turn.mark_saved();
                // S33 I3: a reopened chat is told its own bot's notes (and no notes without a bot right), taint raised by what it is told
                let who = self.bot_of(chat);
                self.serve(&turn, &who);
                let (told, told_tainted, rules_unread) = self.claude_told(folder.as_deref(), &who);
                // S36: the CLI keeps the chat's first text on a resume; this one counts after a compaction (S26 P2)
                if saved.compacted {
                    turn.set_rules_unread(rules_unread);
                } else {
                    turn.set_rules_unread_once_compacted(rules_unread);
                }
                let session = engine
                    .open_lazy_session(&native, &saved.model, folder.as_deref(), turn.clone(), told, tainted || told_tainted)
                    .map_err(in_chat)?;
                // S37: a model picked before the app was closed, not sent with yet (one this app does not offer is left)
                if let Some((model, effort)) = &picked && session.set_model(model).is_ok() {
                    drop(session.set_effort(effort));
                }
                let model = session.model();
                let entry = match &folder {
                    Some(_) => Entry::new_claude_folder(chat, session, turn, self.approvals_for(chat, emit)),
                    None => Entry::new_claude(chat, session, turn),
                };
                map.insert(chat.to_owned(), entry);
                (0, model)
            }
        };
        Ok(Opened {
            chat: chat.to_owned(),
            loaded: false,
            turns: saved.turns,
            last_turn,
            folder: folder.map(|f| f.to_string_lossy().into_owned()),
            engine: Some(EngineId::Claude),
            model: Some(model),
            earlier,
        })
    }

    pub(super) fn send_claude<R: Runtime>(
        self: &Arc<Self>,
        chat: &str,
        entry: &Entry,
        since: u64,
        turn: u64,
        reserved: Result<TurnGuard, CodexError>,
        expiries: u64,
        text: &str,
        app: &AppHandle<R>,
    ) -> Result<Answer, ErrorPayload> {
        // S28: a chat with the memory tools has no suggestion block (the tools replace it), so nothing is cut from what it says
        let tools = entry.claude.as_ref().and_then(|s| s.memory().cloned());
        let mut gate = crate::memory::suggest::Gate::default(); // S26 PR 2: the suggestion block never shows while it streams
        let on_piece = |p: &Piece| {
            let text = if tools.is_some() { p.text.clone() } else { gate.pass(&p.item, &p.text) };
            if !text.is_empty() {
                drop(app.emit(PIECE, PiecePayload { chat: chat.into(), turn, item: p.item.clone(), text }));
            }
        };
        let on_card = |card: &Card| drop(app.emit(APPROVAL, card.clone()));
        // S21: a command's rows (started, output, ended, or not run) go to the screen as a Codex folder chat's steps do
        let on_activity = |activity: Activity| drop(app.emit(ACTIVITY, ActivityPayload { chat: chat.into(), turn, activity }));
        // S25 PR 1b: the CLI's own numbers, asked after the turn (the answer goes out right after them); tied to this turn like a Codex one
        let on_context = |c: ContextUse| drop(app.emit(CONTEXT, ContextPayload { chat: chat.into(), turn, used: c.used, window: c.window }));
        let answer = self.send_claude_with(chat, entry, since, turn, reserved, text, on_piece, on_card, on_activity, on_context);
        match answer {
            Ok(a) => {
                // the same split as a Codex answer: the block is cut from what is shown and kept, the notes become cards
                // S36: the rule is taken here too, before DONE, after which the next turn may clear it
                let (parts, notes, rule) = match &tools {
                    Some(tools) => (a.parts, tools.take_proposals(), tools.take_rule()),
                    None => {
                        let (parts, notes) = Chats::split_answer(a.parts);
                        (parts, notes, None)
                    }
                };
                let a = Answer::new(a.turn, parts);
                drop(app.emit(DONE, DonePayload { chat: chat.into(), turn, text: a.text.clone(), parts: a.parts.clone() }));
                self.keep_claude_turn(chat, entry, text, &a);
                self.offer(entry, expiries, chat, turn, notes, tools.is_some(), |s| drop(app.emit(SUGGESTION, s)));
                self.offer_rule(entry, expiries, chat, turn, rule, |s| drop(app.emit(SUGGESTION, s)));
                Ok(a)
            }
            Err(payload) => {
                if payload.kind != "busy" {
                    // no answer replaces the live text: what the gate still held comes out first
                    for (item, text) in gate.rest() {
                        drop(app.emit(PIECE, PiecePayload { chat: chat.into(), turn, item, text }));
                    }
                    drop(app.emit(ERROR, &payload));
                }
                Err(payload)
            }
        }
    }

    /// S18 L0b: a finished turn goes into the chat's transcript, after the screen has the answer (best effort)
    pub(super) fn keep_claude_turn(&self, chat: &str, entry: &Entry, user: &str, answer: &Answer) {
        self.record_turn(chat, EngineId::Claude, entry.claude.as_ref().map(|s| s.sent_model()).as_deref(), user, &answer.text);
    }

    /// What must hold before a Claude process of `chat`'s session starts (a reply's and a compaction's alike)
    fn claude_before_spawn(&self, chat: &str, session: &claude::ClaudeSession, since: u64, resume: bool) -> Result<(), CodexError> {
        if self.epoch() != since {
            return Err(CodexError::Closed);
        }
        if self.claude_status() != ClaudeStatus::Ready {
            return Err(CodexError::NotSignedIn);
        }
        if resume {
            if !codex::valid_id(session.id()) || !protocol::is_allowed_model(&session.model()) {
                return Err(CodexError::NotOurs);
            }
            let owned = self
                .index
                .get(chat)?
                .is_some_and(|e| e.active() == (EngineId::Claude, session.id()) && e.folder.as_deref() == session.folder() && !e.archived);
            if !owned {
                return Err(CodexError::NotOurs);
            }
        } else {
            self.index.check_room_claude()?;
        }
        if let Some(folder) = session.folder() {
            self.claude_folder_still(folder)?;
        }
        Ok(())
    }

    /// S25: compacts a Claude chat's context as a turn of its own (label 0, like Codex). The line is the constant `/compact`, written by
    /// [`claude::ClaudeSession::compact_with_hooks`], never the screen's text. `Busy` while a turn runs; a folder chat is `Unsupported`
    /// (R7: `--disable-slash-commands`, not probed); a chat the CLI has no message of is `compact_empty` and nothing starts. A failed
    /// compaction closes the CLI process and says so; the chat's next turn starts it again from its saved session.
    pub(super) fn compact_claude(&self, chat: &str, entry: &Entry, since: u64, mut on_compacted: impl FnMut(), mut on_context: impl FnMut(ContextUse)) -> Result<(), ErrorPayload> {
        let session = entry.claude.as_ref().ok_or(CodexError::ContextLost).map_err(|e| ErrorPayload::from(&e).in_chat(chat))?;
        if session.folder().is_some() {
            return Err(ErrorPayload::from(&CodexError::Unsupported).in_chat(chat));
        }
        let guard = entry.turn.begin(0, COMPACT_TIMEOUT).map_err(|e| ErrorPayload::from(&e).in_chat(chat))?;
        if !entry.turn.saved() {
            return Err(error("compact_empty", "Nothing to compact yet").in_chat(chat));
        }
        let boundary = std::cell::Cell::new(false);
        let outcome = session.compact_with_hooks(
            &guard,
            |resume| self.claude_before_spawn(chat, session, since, resume),
            || if self.epoch() == since { Ok(()) } else { Err(CodexError::Closed) },
            &mut |event| {
                match event {
                    Event::Compacted { .. } => {
                        boundary.set(true);
                        on_compacted();
                    }
                    // the ring after a compaction: the use after the summary, asked for like any turn's (S25 PR 1b)
                    Event::Usage(c) if c.window.is_some() => on_context(c),
                    _ => {}
                }
            },
        );
        // a `result` with no boundary before it is no compaction we can vouch for (the CLI's failure texts are not known)
        let outcome = outcome.and_then(|()| boundary.get().then_some(()).ok_or(CodexError::TurnFailed { reason: "compaction_failed".into() }));
        outcome.map_err(|e| {
            if !matches!(e, CodexError::Busy | CodexError::TextTooLong | CodexError::NotSent | CodexError::Stopped) {
                self.invalidate_claude_status();
            }
            match e {
                CodexError::NotSignedIn => error("claude_not_ready", "Set up and sign in to Claude first"),
                CodexError::TurnFailed { reason } if reason == protocol::SIGNED_OUT => {
                    self.claude.signed_out.store(true, std::sync::atomic::Ordering::SeqCst);
                    error("claude_signed_out", "Claude is signed out. Sign in again")
                }
                CodexError::Busy => error("claude_max_chats", "Three Claude sessions are answering right now. Try again when one finishes."),
                e => ErrorPayload::from(&e),
            }
            .in_chat(chat)
        })
    }

    /// Core Claude send logic (separated from `AppHandle` emission for direct unit tests).
    pub(super) fn send_claude_with(
        self: &Arc<Self>,
        chat: &str,
        entry: &Entry,
        since: u64,
        turn: u64,
        reserved: Result<TurnGuard, CodexError>,
        text: &str,
        mut on_piece: impl FnMut(&Piece),
        mut on_card: impl FnMut(&Card),
        mut on_activity: impl FnMut(Activity),
        mut on_context: impl FnMut(ContextUse),
    ) -> Result<Answer, ErrorPayload> {
        let guard = match reserved {
            Ok(g) => g,
            Err(CodexError::Busy) => {
                return Err(error("busy", "Claude is still answering").in_turn(turn).in_chat(chat));
            }
            Err(e) => return Err(ErrorPayload::from(&e).in_turn(turn).in_chat(chat)),
        };
        // S19: the CLI would run a `/command` itself (`/compact` Tester #208; `/model`, `/add-dir`, `/clear` ... #213): never sent as text, whatever the screen did
        if is_slash_command(text) {
            return Err(ErrorPayload::from(&CodexError::Unsupported).in_turn(turn).in_chat(chat));
        }
        // whether the CLI got the message (set once Claude's init passed and right before the prompt is written)
        let handed_over = std::cell::Cell::new(false);
        let outcome = (|| {
            if self.epoch() != since {
                return Err(CodexError::Closed);
            }
            let session = entry.claude.as_ref().ok_or(CodexError::ContextLost)?;
            // S18 L2b: the notes this chat's bot may have go in front of the message (text chats only: see [`NOTES_IN_FOLDER_CHATS`])
            let notes = (session.folder().is_none() || NOTES_IN_FOLDER_CHATS).then(|| self.note_source(chat, EngineId::Claude, text)).flatten();
            // S18 L4 PR 3: a chat that just moved here has the record of its talk in front of its first message
            if let Some(source) = self.with_handoff(chat, notes) {
                guard.set_notes(source);
            }
            let before_spawn = |resume: bool| self.claude_before_spawn(chat, session, since, resume);
            let before_send = |ids: &[String]| -> Result<(), CodexError> {
                if self.epoch() != since {
                    return Err(CodexError::Closed);
                }
                if let Some(folder) = session.folder() {
                    self.claude_folder_still(folder)?;
                }
                if !entry.turn.saved() {
                    match self.index.get(chat)? {
                        // S18 L4: the chat is in the record already, so it changed engine: this session is its newest
                        Some(row) => {
                            self.index.add_segment(chat, row.active(), crate::store::Segment { engine: EngineId::Claude, native: session.id().to_owned() })?;
                            // S28: a chat that came from another engine and holds outside content says so in its record
                            if session.memory().is_some_and(|m| m.tainted()) {
                                self.index.set_tainted(EngineId::Claude, session.id())?;
                            }
                        }
                        None => {
                            let row = match session.folder() {
                                Some(folder) => crate::store::Entry::claude_folder(chat, folder).tracked(),
                                None => crate::store::Entry::claude_text(chat).tracked(),
                            };
                            self.index.put(match session.memory() {
                                Some(m) => row.with_tainted(m.tainted()),
                                None => row,
                            })?
                        }
                    }
                    entry.turn.mark_saved();
                    session.mark_saved();
                }
                self.index.remember_notes(chat, ids)?;
                // S28: a note is outside content for the chat; marked before the message goes out
                if !ids.is_empty() && let Some(m) = session.memory() {
                    m.outside_content();
                }
                // past this point the CLI has the message: a later failure is an answer that failed, not a start
                handed_over.set(true);
                Ok(())
            };
            let cards = entry.approvals().zip(self.workspace.as_ref());
            let none = HashMap::new();
            let result = session.run_with_hooks(&guard, text, before_spawn, before_send, &mut |event| match event {
                Event::Text(piece) => on_piece(piece),
                // S17 PR 5: a write of one file in the folder is a card (the same cards as a Codex folder chat); with no
                // cards to show (a text chat) or a request that is not this turn's, it is answered No
                Event::Request { request, responder, this_turn } => match cards {
                    Some((approvals, ws)) if this_turn => {
                        let cx = Context { guard: ws.guard(), label: turn, items: &none };
                        approvals.request(&request, responder, cx, |card| on_card(card));
                    }
                    _ => responder.answer(approval::Answer::No),
                },
                Event::Activity(activity) => on_activity(activity),
                // S25 PR 1b: only a use that comes with its window is a ring. The window-less use of a model call that comes
                // while the turn runs is not (the screen shows nothing without a window, and a window is never guessed: S13)
                Event::Usage(c) if c.window.is_some() => on_context(c),
                Event::Compacted { .. } => entry.turn.compacted(), // S36: the CLI's own compaction
                _ => {}
            });
            if let Some((approvals, _)) = cards {
                approvals.end_turn(turn);
            }
            result
        })();
        // S37: a message that went out, or a new model that did not start, ends the wait of a pick
        if let Some(session) = &entry.claude {
            self.keep_claude_pick(chat, session);
        }
        match outcome {
            Ok(parts) => Ok(Answer::new(turn, parts)),
            Err(e) => {
                let fell_back = entry.claude.as_ref().is_some_and(|session| session.take_fell_back());
                if !matches!(e, CodexError::Busy | CodexError::TextTooLong | CodexError::NotSent | CodexError::Stopped) {
                    self.invalidate_claude_status();
                }
                let payload = match e {
                    _ if fell_back => error(
                        "claude_model_failed",
                        "Claude couldn't start the new model. This chat stays on its old model.",
                    ),
                    CodexError::NotSignedIn => {
                        error("claude_not_ready", "Set up and sign in to Claude first")
                    }
                    // the sign-in is no longer good: the status says so from now on, so the screen shows the sign-in card
                    CodexError::TurnFailed { reason } if reason == protocol::SIGNED_OUT => {
                        self.claude.signed_out.store(true, std::sync::atomic::Ordering::SeqCst);
                        error("claude_signed_out", "Claude is signed out. Sign in again")
                    }
                    CodexError::TurnFailed { reason } if reason == protocol::REFUSED => {
                        error("claude_refused", "Claude declined this message")
                    }
                    CodexError::Busy => error(
                        "claude_max_chats",
                        "Three Claude sessions are answering right now. Try again when one finishes.",
                    ),
                    // S37: not the shared error's own words, which name Codex; this also comes after the message was sent
                    CodexError::Unsafe(what) => error("unsafe", &format!("stopped for safety: {what}")),
                    CodexError::NotSent
                    | CodexError::Stopped
                    | CodexError::Closed
                    | CodexError::TextTooLong
                    | CodexError::NotOurs
                    | CodexError::Missing
                    | CodexError::IndexFull
                    | CodexError::UnsafeFolder(_)
                    // I93: it is the folder, whether Claude had started or not: the screen says so
                    | CodexError::FolderRefused(_) => ErrorPayload::from(&e),
                    // Claude did not start (or its init did not pass) and never got the message: not an answer that failed
                    _ if !handed_over.get() => error(
                        "claude_start_failed",
                        "Claude couldn't start. Try sending again.",
                    ),
                    _ => error(
                        "claude_answer_failed",
                        "Claude couldn't answer. Try sending again.",
                    ),
                }
                .in_turn(turn)
                .in_chat(chat);
                Err(payload)
            }
        }
    }

    /// A folder chat's folder must pass rule 3 again and still be the same real path, and still be held by no other
    /// provider, before each spawn and each send
    fn claude_folder_still(&self, folder: &Path) -> Result<(), CodexError> {
        let again = self.workspace()?.guard().folder(folder).map_err(CodexError::FolderRefused)?;
        if again != folder {
            return Err(CodexError::FolderRefused(crate::workspace::folder::FolderRefusal::CannotCheck));
        }
        if self.folder_provider(folder)?.is_some_and(|p| p != EngineId::Claude) {
            return Err(CodexError::NotOurs);
        }
        Ok(())
    }

    /// S18 L4: the sessions a chat had after it changed engine go with it: a Claude one is its file, a Codex one its
    /// thread. Codex deletes an archived thread as readily as an active one and a delete cannot be taken back, so only a
    /// thread its list of the app's active chats has is deleted (one not there is not touched).
    /// Whether a Codex thread of it was not in that list (`true`: it may still be in Codex).
    pub(super) fn delete_later_sessions(&self, row: &crate::store::Entry, since: u64) -> Result<bool, CodexError> {
        let mut unlisted = false;
        for (engine, native) in row.segments().skip(1) {
            if engine == EngineId::Claude {
                storage::delete_session_for(self.claude_data(), ACCOUNT, row.folder.as_deref(), native)?;
            } else {
                let hub = self.hub(since)?;
                if hub.lists(&codex::app_folder(&self.folder)?, native, false, Instant::now() + DEFAULT_TIMEOUT)? {
                    hub.request("thread/delete", json!({ "threadId": native }))?;
                    hub.forget(native);
                } else {
                    // Not active: gone, moved to another folder or account, or archived outside the app (#186). Codex cannot
                    // say which of the first two, and an archived thread was put away by its owner, not by the app: it is not
                    // deleted, and the chat goes with the part left in Codex said so.
                    unlisted = true;
                }
            }
        }
        Ok(unlisted)
    }

    /// Handles rename, archive, unarchive, and delete for a Claude chat under `open_lock` without needing login or a running process.
    pub(super) fn manage_claude(
        &self,
        key: &str,
        entry: Option<Arc<Entry>>,
        indexed: Option<crate::store::Entry>,
        action: ChatCommand,
        since: u64,
    ) -> Result<(), CodexError> {
        let expect_archived = action.archived();
        let in_index = indexed.is_some();
        let Some(indexed) = indexed.filter(|e| e.engine == EngineId::Claude && e.archived == expect_archived) else {
            // A chat of ours that is open but was never saved (its first turn failed before it was kept) has no row and
            // no files: deleting it only drops it from memory, which also frees its folder. Not an error.
            if !in_index
                && matches!(action, ChatCommand::Delete { archived: false })
                && let Some(entry) = entry.as_ref().filter(|e| e.engine == EngineId::Claude)
            {
                return match entry.turn.claim_unsaved() {
                    Ok(change) => {
                        if let Some(session) = &entry.claude {
                            session.close();
                        }
                        change.retire();
                        self.chats.lock().unwrap().remove(key);
                        self.forget_transcript(key);
                        Ok(())
                    }
                    Err(ClaimError::Busy) => Err(CodexError::Busy),
                    Err(ClaimError::Gone) => Ok(()), // already dropped by someone else
                    Err(ClaimError::NotEmpty) => Err(CodexError::NotOurs), // saved, but its row is not there: not for this to decide
                };
            }
            return Err(CodexError::NotOurs);
        };
        let change = entry.as_ref().map(|e| e.turn.change()).transpose()?;
        let close_session = || {
            if let Some(entry) = &entry
                && let Some(session) = &entry.claude
            {
                session.close();
            }
            // S18 L4: a later Codex thread may be open under this key: its conversation must not run while the thread goes
            if let Some(entry) = &entry
                && let Some((conv, _)) = entry.conv.lock().unwrap().take()
            {
                conv.close();
            }
        };
        let retire_entry = || {
            if let Some(change) = &change {
                change.retire();
            }
            self.chats.lock().unwrap().remove(key);
        };
        match action {
            ChatCommand::Rename(name) => self.index.set_title(key, &name),
            ChatCommand::Archive => {
                self.index.set_claude_archived(key, true)?;
                close_session();
                retire_entry();
                Ok(())
            }
            ChatCommand::Unarchive => self.index.set_claude_archived(key, false),
            ChatCommand::Delete { .. } => {
                close_session();
                // Delete only this chat's session file(s) (a folder chat's are in its folder's directory); refuse to drop
                // the index if unlink fails, so the folder stays held until they are gone.
                // S18 L4: the sessions it had after it changed engine go first: if they cannot (Codex not signed in), nothing is lost
                let unlisted = self.delete_later_sessions(&indexed, since)?;
                storage::delete_session_for(self.claude_data(), ACCOUNT, indexed.folder.as_deref(), key)?;
                self.index.remove(key)?;
                self.forget_transcript(key);
                retire_entry();
                if unlisted { Err(CodexError::NotListed) } else { Ok(()) }
            }
        }
    }
}

#[tauri::command]
pub async fn claude_status(state: State<'_, Arc<Chats>>, refresh: Option<bool>) -> Result<ClaudeStatus, ErrorPayload> {
    let chats = chats(&state);
    work(move || {
        Ok(if refresh == Some(true) {
            chats.refresh_claude_status()
        } else {
            chats.claude_status()
        })
    })
    .await
}

#[tauri::command]
pub async fn claude_download(state: State<'_, Arc<Chats>>) -> Result<ClaudeStatus, ErrorPayload> {
    let chats = chats(&state);
    work(move || {
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) { return Ok(ClaudeStatus::Unsupported); }
        {
            let mut setup = chats.claude.setup.lock().unwrap();
            if setup.downloading { return Ok(ClaudeStatus::Downloading); }
            if setup.signing_in.is_some() { return Ok(ClaudeStatus::SigningIn); }
            setup.downloading = true;
        }
        let installed = std::fs::create_dir_all(chats.claude_data())
            .and_then(|()| crate::runtime::install(chats.claude_data())).is_ok();
        {
            let mut setup = chats.claude.setup.lock().unwrap();
            setup.downloading = false;
            setup.download_failed = !installed;
        }
        chats.invalidate_claude_status();
        Ok(after_download(installed, chats.claude_status()))
    }).await
}

/// S37: once Claude is downloaded, a sign-in check that fails is not a failed download: the sign-in card takes over
pub(super) fn after_download(installed: bool, status: ClaudeStatus) -> ClaudeStatus {
    if installed && status == ClaudeStatus::Failed { ClaudeStatus::SignedOut } else { status }
}

#[tauri::command]
pub async fn claude_sign_in<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>) -> Result<ClaudeStatus, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || {
        let cancel = {
            let mut setup = chats.claude.setup.lock().unwrap();
            if chats.epoch() != since { return Err(ErrorPayload::from(&CodexError::Closed)); }
            if setup.downloading { return Ok(ClaudeStatus::Downloading); }
            if setup.signing_in.is_some() { return Ok(ClaudeStatus::SigningIn); }
            let cancel = Arc::new(LoginControl::default());
            setup.signing_in = Some(cancel.clone());
            cancel
        };
        let result = crate::runtime::login(chats.claude_data(), ACCOUNT, &cancel, |url| {
            use tauri_plugin_opener::OpenerExt;
            app.opener().open_url(url, None::<&str>).map_err(|_| ())
        });
        chats.claude.setup.lock().unwrap().signing_in = None;
        chats.claude_login_ended(result.is_ok(), cancel.cancelled()); // a new sign-in is a new token
        if let Err(reason) = &result {
            if !cancel.cancelled() {
                return Err(match reason {
                    crate::runtime::LoginError::Keychain => error("claude_keychain", "Claude couldn't save your sign-in in Keychain"),
                    _ => error("claude_sign_in_failed", "Claude couldn't sign in"),
                });
            }
        }
        let status = {
            chats.invalidate_claude_status();
            chats.claude_status()
        };
        if result.is_ok() && status != ClaudeStatus::Ready && !cancel.cancelled() {
            return Err(error("claude_sign_in_failed", "Claude sign-in could not be confirmed"));
        }
        Ok(status)
    }).await
}

#[tauri::command]
pub fn claude_cancel_sign_in(state: State<'_, Arc<Chats>>) {
    if let Some(cancel) = state.claude.setup.lock().unwrap().signing_in.as_ref() {
        cancel.cancel();
    }
}

/// S19 (#213 I26, I27): a message that starts with a command of the Claude CLI. Skip leading white space and invisible
/// format characters (BOM, zero-width, word joiner ...: JS `trim()` drops a BOM, Rust's white space does not; Security L4),
/// then if the next char is `/`, the name is the run of `[A-Za-z0-9_.:-]` right after it. It is a command when the name is
/// not empty and the char after it is not `/` (so `/model<invisible>opus` is a command; `/usr/bin/x`, `//`, `/` and `/ hi`
/// are text). In `-p` mode the pinned CLI 2.1.309 runs such a first word as a command (`/model` shown in the S19 probe B; `/clear`,
/// `/compact` and `/goal` are in its `slash_commands` but were not run; any other name answers "Unknown command" and
/// never reaches the model), so none of it goes out as text. The web mirrors this rule exactly.
pub(super) fn is_slash_command(text: &str) -> bool {
    let Some(rest) = text.trim_start_matches(skipped).strip_prefix('/') else { return false };
    let name = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || "_.:-".contains(c)).len();
    name > 0 && !rest[name..].starts_with('/')
}

/// White space or a Unicode format (Cf) character: nothing a reader sees
fn skipped(c: char) -> bool {
    c.is_whitespace()
        || matches!(c, '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{180E}' | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
}
