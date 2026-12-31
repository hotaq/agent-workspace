//! Claude text-only adapter with saved sessions, lazy `--resume`, and a 3-process LRU pool.
pub(crate) mod admin;
mod mcp;
pub mod once;
mod process;
mod servers;
pub(crate) mod protocol;
pub(crate) mod storage;

use crate::codex::{
    ChatInfo, CodexError, HistoryTurn, McpServer, Piece, Steered, TurnGuard, Turns,
    models::{InUse, ModelInfo},
};
use crate::engine::{Capabilities, Engine, EngineId, Event, Session};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

const MAX_PROCESSES: usize = 3;
const IDLE: Duration = Duration::from_secs(60 * 60);

#[cfg(test)]
pub(crate) type TestSpawnFn = Arc<
    dyn Fn(&Path, &str, &str, &str, bool, Option<&str>) -> Result<(std::process::Child, PathBuf), CodexError>
        + Send
        + Sync,
>;

struct Pool {
    /// S35: the app's bot store, for the owner's servers in a bot's folder ([`servers::Plan`])
    bots: std::sync::OnceLock<Arc<crate::bots::Bots>>,
    active: AtomicUsize,
    sessions: Mutex<Vec<Weak<ClaudeSession>>>,
    idle: Duration,
    #[cfg(test)]
    spawner: Option<TestSpawnFn>,
    #[cfg(test)]
    after_spawn: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// The protected places a test's folder judge knows (a real one comes from the spawned runtime)
    #[cfg(test)]
    test_deny: Mutex<Vec<PathBuf>>,
    /// Whether a test's folder judge writes an ordinary file with no card (a real one follows `COMMANDS_BY_DEFAULT`)
    #[cfg(test)]
    test_free_edits: AtomicBool,
    /// Whether a test's new chats start with commands on (a chat starts its process at once, so it cannot be turned on later)
    #[cfg(test)]
    test_commands: AtomicBool,
}

impl Pool {
    fn new(idle: Duration) -> Arc<Self> {
        Arc::new(Self {
            bots: Default::default(),
            active: AtomicUsize::new(0),
            sessions: Mutex::new(Vec::new()),
            idle,
            #[cfg(test)]
            spawner: None,
            #[cfg(test)]
            after_spawn: Mutex::new(None),
            #[cfg(test)]
            test_deny: Mutex::default(),
            #[cfg(test)]
            test_free_edits: AtomicBool::new(false),
            #[cfg(test)]
            test_commands: AtomicBool::new(false),
        })
    }

    #[cfg(test)]
    fn with_spawner(idle: Duration, spawner: TestSpawnFn) -> Arc<Self> {
        Arc::new(Self {
            bots: Default::default(),
            active: AtomicUsize::new(0),
            sessions: Mutex::new(Vec::new()),
            idle,
            spawner: Some(spawner),
            after_spawn: Mutex::new(None),
            test_deny: Mutex::default(),
            test_free_edits: AtomicBool::new(false),
            test_commands: AtomicBool::new(false),
        })
    }

    fn register(&self, session: &Arc<ClaudeSession>) {
        let mut sessions = self.sessions.lock().unwrap();
        sessions.retain(|s| s.strong_count() > 0);
        sessions.push(Arc::downgrade(session));
    }

    /// Takes a process permit, evicting the longest-idle non-answering session if 3 are running.
    /// Returns `Busy` only when all 3 live sessions are actively answering or starting a turn.
    fn acquire(self: &Arc<Self>, requester_id: &str) -> Result<Permit, CodexError> {
        let mut skipped: Vec<String> = Vec::new();
        loop {
            if let Ok(permit) = Permit::try_take(self) {
                return Ok(permit);
            }
            let candidate = {
                let mut sessions = self.sessions.lock().unwrap();
                sessions.retain(|w| w.strong_count() > 0);
                sessions
                    .iter()
                    .filter_map(Weak::upgrade)
                    .filter(|s| {
                        s.id != requester_id
                            && !skipped.iter().any(|id| id == &s.id)
                            && s.has_process()
                            && !s.turns.is_busy()
                    })
                    .min_by_key(|s| *s.last.lock().unwrap())
            };
            let Some(victim) = candidate else {
                return Err(CodexError::Busy);
            };
            if !victim.evict_if_idle() {
                skipped.push(victim.id.clone());
            }
        }
    }
}

struct Permit {
    pool: Arc<Pool>,
}

impl Permit {
    fn try_take(pool: &Arc<Pool>) -> Result<Self, CodexError> {
        pool.active
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                (n < MAX_PROCESSES).then_some(n + 1)
            })
            .map_err(|_| CodexError::Busy)?;
        Ok(Self {
            pool: Arc::clone(pool),
        })
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.pool.active.fetch_sub(1, Ordering::SeqCst);
    }
}

/// S28: what a chat's memory tools are made of: the owner's store and the model's, and how a chat that has held outside content is
/// written to its record (by the Claude session id; false when it could not be)
#[derive(Clone)]
pub(crate) struct MemoryLink {
    pub owner: Arc<crate::memory::Memory>,
    pub model: Arc<crate::memory::Memory>,
    pub keep: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    /// S36: set in an app that has the bots, for `rule_add`
    pub rules: Option<crate::memory::tools::Rules>,
}

impl MemoryLink {
    /// The memory tools of one chat. `tainted`: what its record says (a new chat has none: its own index decides)
    fn chat(&self, id: &str, folder: Option<&Path>, tainted: Option<bool>, who: Arc<crate::bots::WhoCell>) -> Arc<crate::memory::tools::Chat> {
        let (keep, session) = (Arc::clone(&self.keep), id.to_owned());
        Arc::new(crate::memory::tools::Chat::new(
            Arc::clone(&self.owner),
            Arc::clone(&self.model),
            folder.map(Path::to_owned),
            "claude",
            id,
            tainted,
            who,
            Box::new(move || keep(&session)),
        ).with_rules(self.rules.clone()))
    }
}

/// Manages Claude sessions for one account with a shared 3-process cap and LRU idle eviction.
pub(crate) struct ClaudeEngine {
    data: PathBuf,
    account: String,
    default_model: String,
    closed: AtomicBool,
    pool: Arc<Pool>,
    /// S28: set when the app has both memory stores; then every chat of this engine has the three memory tools
    memory: Mutex<Option<MemoryLink>>,
}

impl ClaudeEngine {
    pub(crate) fn new(data: PathBuf, account: String, default_model: String) -> Self {
        Self {
            data,
            account,
            default_model,
            closed: AtomicBool::new(false),
            pool: Pool::new(IDLE),
            memory: Mutex::new(None),
        }
    }

    /// S35: the bot store the owner's servers ask about a chat in a bot's folder
    pub(crate) fn set_bots(&self, bots: Arc<crate::bots::Bots>) {
        let _ = self.pool.bots.set(bots);
    }

    /// S28: gives the chats started from now on the three memory tools
    pub(crate) fn set_memory(&self, link: MemoryLink) {
        *self.memory.lock().unwrap() = Some(link);
    }

    fn memory_chat(&self, id: &str, folder: Option<&Path>, tainted: Option<bool>, turns: &Turns) -> Option<Arc<crate::memory::tools::Chat>> {
        self.memory.lock().unwrap().as_ref().map(|link| link.chat(id, folder, tainted, turns.who_cell()))
    }

    #[cfg(test)]
    pub(crate) fn with_test_spawner(
        data: PathBuf,
        account: String,
        idle: Duration,
        spawner: TestSpawnFn,
    ) -> Self {
        Self {
            data,
            account,
            default_model: protocol::ENGINE_MODEL.into(),
            closed: AtomicBool::new(false),
            pool: Pool::with_spawner(idle, spawner),
            memory: Mutex::new(None),
        }
    }

    /// Starts a brand-new Claude session with `model`, spawning its process immediately.
    /// `effort`: the Thinking level it starts with (`--effort`), if one is picked ([`protocol::is_allowed_effort`] decides)
    pub(crate) fn new_session(
        &self,
        model: &str,
        effort: Option<&str>,
        turns: Arc<Turns>,
        instructions: Option<String>,
    ) -> Result<Arc<ClaudeSession>, CodexError> {
        if !self.alive() {
            return Err(CodexError::Closed);
        }
        let id = new_id()?;
        let memory = self.memory_chat(&id, None, None, &turns);
        let session = ClaudeSession::create(
            self.data.clone(),
            self.account.clone(),
            id,
            model.to_owned(),
            effort.map(str::to_owned),
            turns,
            Arc::clone(&self.pool),
            false,
            None,
            instructions,
            memory,
        );
        self.pool.register(&session);
        session.spawn_now(false)?;
        if !self.alive() {
            session.close();
            return Err(CodexError::Closed);
        }
        Ok(session)
    }

    /// Starts a brand-new read-only folder session in `folder` (the real path `check_folder` gave), spawning its
    /// process now: no chat exists if the folder or its profile is refused (S17 PR 4).
    pub(crate) fn new_folder_session(
        &self,
        model: &str,
        effort: Option<&str>,
        folder: &Path,
        turns: Arc<Turns>,
        instructions: Option<String>,
    ) -> Result<Arc<ClaudeSession>, CodexError> {
        if !self.alive() {
            return Err(CodexError::Closed);
        }
        let id = new_id()?;
        let memory = self.memory_chat(&id, Some(folder), None, &turns);
        let session = ClaudeSession::create(
            self.data.clone(),
            self.account.clone(),
            id,
            model.to_owned(),
            effort.map(str::to_owned),
            turns,
            Arc::clone(&self.pool),
            false,
            Some(folder.to_owned()),
            instructions,
            memory,
        );
        self.pool.register(&session);
        session.spawn_now(false)?;
        if !self.alive() {
            session.close();
            return Err(CodexError::Closed);
        }
        Ok(session)
    }

    /// Creates a handle for an already-saved Claude chat WITHOUT starting a process.
    /// The process starts with `--resume <id>` on its first send.
    /// A saved folder chat has `folder` (its real folder, checked by the caller). `instructions`: the notes as they are now;
    /// the CLI keeps what the chat was told at its start (S26 probe P2), so these only reach a chat after `/compact`.
    /// `tainted` (S28): what the chat's record says about outside content; a record that says nothing is tainted
    pub(crate) fn open_lazy_session(
        &self,
        id: &str,
        model: &str,
        folder: Option<&Path>,
        turns: Arc<Turns>,
        instructions: Option<String>,
        tainted: bool,
    ) -> Result<Arc<ClaudeSession>, CodexError> {
        if !self.alive() {
            return Err(CodexError::Closed);
        }
        if !crate::codex::valid_id(id) {
            return Err(CodexError::BadId);
        }
        let memory = self.memory_chat(id, folder, Some(tainted), &turns);
        let session = ClaudeSession::create(
            self.data.clone(),
            self.account.clone(),
            id.to_owned(),
            model.to_owned(),
            None,
            turns,
            Arc::clone(&self.pool),
            true,
            folder.map(Path::to_owned),
            instructions,
            memory,
        );
        self.pool.register(&session);
        Ok(session)
    }

    #[cfg(test)]
    pub(crate) fn set_test_deny(&self, deny: Vec<PathBuf>) {
        *self.pool.test_deny.lock().unwrap() = deny;
    }

    #[cfg(test)]
    pub(crate) fn set_test_commands(&self, on: bool) {
        self.pool.test_commands.store(on, Ordering::SeqCst);
    }

    #[cfg(test)]
    pub(crate) fn set_test_free_edits(&self, on: bool) {
        self.pool.test_free_edits.store(on, Ordering::SeqCst);
    }

    #[cfg(test)]
    pub(crate) fn live_process_count(&self) -> usize {
        self.pool.active.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(crate) fn set_after_spawn_hook(&self, hook: impl FnOnce() + Send + 'static) {
        *self.pool.after_spawn.lock().unwrap() = Some(Box::new(hook));
    }
}

fn unsupported() -> CodexError {
    CodexError::Unsafe("Claude capability unavailable")
}

fn new_id() -> Result<String, CodexError> {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|_| CodexError::Protocol("session id unavailable"))?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}

struct Live {
    transport: process::Transport,
    #[cfg(target_os = "macos")]
    _runtime: Option<crate::runtime::TextProcess>,
    _permit: Permit,
    /// S37: the model this process was started with
    model: String,
}

/// Whether a Claude folder chat starts with commands on (S21: the owner approved the real-app run on 2026-12-17, so every
/// build says yes and `Edit`/`Write` of an ordinary file of the folder need no card). Unit tests start with the mode off
/// and turn it on for the one engine that needs it (`set_test_commands`, `set_test_free_edits`), so no test depends on it.
const COMMANDS_BY_DEFAULT: bool = cfg!(not(test));

pub(crate) struct ClaudeSession {
    data: PathBuf,
    account: String,
    id: String,
    /// S37: the model picked for the next message, and the one the last message went out with. A chat changes model by
    /// starting its process again (`--resume --model`), so both differ from a pick until a message is sent
    model: Mutex<(String, String)>,
    /// S37: the last turn put `model` back: the new model did not start
    fell_back: AtomicBool,
    /// S23: the Thinking level the owner picked for this chat (nothing is sent until one is picked). A new process starts
    /// with it (`--effort`) and a running one is told before the next message ([`process::Transport::want_effort`])
    effort: Mutex<Option<String>>,
    turns: Arc<Turns>,
    pool: Arc<Pool>,
    /// A read-only folder chat's real folder; none in a text chat
    folder: Option<PathBuf>,
    /// S26: the owner's notes this chat was told at its start, written fresh to a private file at every process start
    /// (the first one and one after the process was put to sleep). A chat opened from the saved list gets the notes as
    /// they are when it is opened; the CLI keeps the first text it was given on a resume, so this matters again after `/compact`
    instructions: Mutex<Option<String>>,
    /// S28: the chat's memory tools (the three tools of `thoth`, run in Rust); none when the app has no model store
    memory: Option<Arc<crate::memory::tools::Chat>>,
    /// S21: this chat can run shell commands (the server `thoth`). Off for every chat until a later PR turns it on; it is
    /// read when the process starts, so a change applies to the next process
    commands: AtomicBool,
    /// The process groups of the commands this chat runs now; ended with the chat
    running: Arc<Mutex<Vec<libc::pid_t>>>,
    /// Tests only: the time that the commands of one turn may run (the real one is 30 minutes)
    #[cfg(test)]
    budget_ms: std::sync::atomic::AtomicU64,
    saved: AtomicBool,
    live: Mutex<Option<Live>>,
    group: Mutex<Option<process::Group>>,
    generation: AtomicU64,
    closed: AtomicBool,
    active: AtomicBool,
    stopped: Arc<AtomicBool>,
    last: Mutex<Instant>,
}

impl ClaudeSession {
    fn create(
        data: PathBuf,
        account: String,
        id: String,
        model: String,
        effort: Option<String>,
        turns: Arc<Turns>,
        pool: Arc<Pool>,
        saved: bool,
        folder: Option<PathBuf>,
        instructions: Option<String>,
        memory: Option<Arc<crate::memory::tools::Chat>>,
    ) -> Arc<Self> {
        #[cfg(test)]
        let commands_on = COMMANDS_BY_DEFAULT || pool.test_commands.load(Ordering::SeqCst);
        #[cfg(not(test))]
        let commands_on = COMMANDS_BY_DEFAULT;
        Arc::new(Self {
            data,
            account,
            id,
            model: Mutex::new((model.clone(), model)),
            fell_back: AtomicBool::new(false),
            effort: Mutex::new(effort),
            turns,
            pool,
            folder,
            instructions: Mutex::new(instructions),
            memory,
            commands: AtomicBool::new(commands_on),
            running: Arc::default(),
            #[cfg(test)]
            budget_ms: std::sync::atomic::AtomicU64::new(process::COMMAND_BUDGET.as_millis() as u64),
            saved: AtomicBool::new(saved),
            live: Mutex::new(None),
            group: Mutex::new(None),
            generation: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            active: AtomicBool::new(false),
            stopped: Arc::new(AtomicBool::new(false)),
            last: Mutex::new(Instant::now()),
        })
    }

    /// Its Claude session id
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// The model the chat's next message goes to
    pub(crate) fn model(&self) -> String {
        self.model.lock().unwrap().0.clone()
    }

    /// S37: whether the turn that just failed put the chat back on its old model (asked once)
    pub(crate) fn take_fell_back(&self) -> bool {
        self.fell_back.swap(false, Ordering::SeqCst)
    }

    /// S37: the model the last message went out with
    pub(crate) fn sent_model(&self) -> String {
        self.model.lock().unwrap().1.clone()
    }

    /// S37: picks the model of the chat's next messages (one of [`protocol::MODELS`]). Like [`Self::set_effort`] it only
    /// keeps the pick: a reply that runs ends on its own model, and the next message starts the process again
    pub(crate) fn set_model(&self, model: &str) -> Result<(), CodexError> {
        if !protocol::is_allowed_model(model) {
            return Err(CodexError::Protocol("unsupported Claude model"));
        }
        self.model.lock().unwrap().0 = model.to_owned();
        Ok(())
    }

    /// The Thinking level picked for this chat; none until the owner picks one (nothing is sent before)
    pub(crate) fn effort(&self) -> Option<String> {
        self.effort.lock().unwrap().clone()
    }

    /// Picks the Thinking level of this chat. Only a level of this chat's model is taken ([`protocol::is_allowed_effort`]).
    /// It only keeps the pick, so it is allowed while a reply runs and never waits for it: the running process is told
    /// just before the chat's next message, and a process that starts again starts with it.
    pub(crate) fn set_effort(&self, level: &str) -> Result<(), CodexError> {
        if !protocol::is_allowed_effort(&self.model(), level) {
            return Err(CodexError::Protocol("invalid Claude effort"));
        }
        *self.effort.lock().unwrap() = Some(level.to_owned());
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn instructions(&self) -> Option<String> {
        self.instructions.lock().unwrap().clone()
    }

    /// S32: memory changed before this new chat's first message: it is told the notes as they are now. Its process (started
    /// at creation, nothing sent yet) is stopped when idle, so the first send starts one with the new text. A chat that has
    /// run keeps what it was told.
    /// `tainted`: the new index holds a tagged memory, so the chat starts tainted like a new chat that was told it (raised only,
    /// never lowered), before the text changes. False: the chat has run and keeps its text.
    pub(crate) fn retell(&self, text: Option<String>, tainted: bool) -> bool {
        if self.saved.load(Ordering::SeqCst) {
            return false;
        }
        if let (true, Some(memory)) = (tainted, &self.memory) {
            memory.start_tainted();
        }
        *self.instructions.lock().unwrap() = text;
        if self.has_process() {
            self.evict_if_idle();
        }
        true
    }

    /// S28: the chat's memory tools; none when it has none
    pub(crate) fn memory(&self) -> Option<&Arc<crate::memory::tools::Chat>> {
        self.memory.as_ref()
    }

    /// The real folder of a folder chat
    pub(crate) fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// Turns the commands mode of a folder chat on or off; it applies to the next process of the chat
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn set_commands(&self, on: bool) {
        self.commands.store(on, Ordering::SeqCst);
    }

    /// The commands setup of this chat's next process: only a folder chat with the mode on has one
    fn commands_setup(&self) -> Option<process::Commands> {
        (self.folder.is_some() && self.commands.load(Ordering::SeqCst)).then(|| process::Commands {
            data: self.data.clone(),
            account: self.account.clone(),
            running: Arc::clone(&self.running),
            #[cfg(test)]
            budget: Duration::from_millis(self.budget_ms.load(Ordering::SeqCst)),
            #[cfg(not(test))]
            budget: process::COMMAND_BUDGET,
        })
    }

    /// The servers this chat's next process may use: the owner's list in Thoth's settings (a folder chat only).
    /// A bad entry is dropped when the process starts; no list means none. S35: which chats in a bot's folder get any is
    /// decided when the servers start, when the chat's bot is known ([`servers::Plan`])
    fn servers_setup(&self) -> Option<servers::Plan> {
        let folder = std::fs::canonicalize(self.folder.as_ref()?).ok()?;
        let empty = !servers::any_on(&crate::settings::Settings::at(&self.data).mcp_servers());
        // no home to protect (Security L10): no server at all
        let home = crate::workspace::folder::account_home(crate::codex::user_id())?;
        (!empty).then(|| servers::Plan { home, data: self.data.clone(), folder, chat: self.id.clone(), bots: self.pool.bots.get().cloned() })
    }

    pub(crate) fn mark_saved(&self) {
        self.saved.store(true, Ordering::SeqCst);
    }

    pub(crate) fn has_process(&self) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        match self.live.try_lock() {
            Ok(live) => live.is_some(),
            Err(std::sync::TryLockError::WouldBlock) => true,
            Err(std::sync::TryLockError::Poisoned(_)) => false,
        }
    }

    fn spawn_now(self: &Arc<Self>, resume: bool) -> Result<(), CodexError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(CodexError::Closed);
        }
        let permit = self.pool.acquire(&self.id)?;
        let model = self.model();
        let (transport, runtime) = self.spawn_transport(&model, resume)?;
        let group = transport.group();
        if self.closed.load(Ordering::SeqCst) {
            drop((transport, runtime, permit));
            return Err(CodexError::Closed);
        }
        #[cfg(test)]
        if let Some(hook) = self.pool.after_spawn.lock().unwrap().take() {
            hook();
        }
        let epoch = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut slot = self.live.lock().unwrap();
            *slot = Some(Live {
                transport,
                #[cfg(target_os = "macos")]
                _runtime: runtime,
                _permit: permit,
                model,
            });
        }
        *self.group.lock().unwrap() = Some(group);
        *self.last.lock().unwrap() = Instant::now();
        // Re-check after publishing Live + group so a close() in the gap cannot leak the child or permit.
        if self.closed.load(Ordering::SeqCst) {
            self.kill_group();
            self.live.lock().unwrap().take();
            self.group.lock().unwrap().take();
            return Err(CodexError::Closed);
        }
        Self::watch_idle(self, epoch, self.pool.idle);
        Ok(())
    }

    /// The judge of a folder session's tool calls: the one place that says whether an ordinary file of the folder is
    /// written with no card, which follows `COMMANDS_BY_DEFAULT` (S21). A test may turn it on
    /// for its own engine; no live session reads anything else (Tester R2 on #233)
    #[cfg(any(test, target_os = "macos"))]
    fn folder_judge(&self, folder: &Path, deny: Vec<PathBuf>) -> Arc<crate::runtime::Judge> {
        let free_edits = COMMANDS_BY_DEFAULT;
        #[cfg(test)]
        let free_edits = free_edits || self.pool.test_free_edits.load(Ordering::SeqCst);
        Arc::new(crate::runtime::Judge::new(folder.to_path_buf(), deny, free_edits))
    }

    fn with_memory(&self, transport: process::Transport) -> process::Transport {
        match &self.memory {
            Some(chat) => transport.with_memory(Arc::clone(chat)),
            None => transport,
        }
    }

    fn spawn_transport(
        &self,
        model: &str,
        resume: bool,
    ) -> Result<(process::Transport, Option<RuntimeHandle>), CodexError> {
        let effort = self.effort();
        #[cfg(test)]
        if let Some(spawner) = &self.pool.spawner {
            let (child, cwd) = spawner(&self.data, &self.account, model, &self.id, resume, effort.as_deref())?;
            let transport = match &self.folder {
                Some(folder) => process::Transport::new_folder(
                    child,
                    model,
                    cwd,
                    &self.id,
                    Arc::clone(&self.stopped),
                    self.folder_judge(folder, self.pool.test_deny.lock().unwrap().clone()),
                    self.commands_setup(),
                    self.servers_setup(),
                )?,
                None => process::Transport::new_with_stop(
                    child,
                    model,
                    cwd,
                    &self.id,
                    Arc::clone(&self.stopped),
                )?,
            }
            .started_with(effort);
            return Ok((self.with_memory(transport), None));
        }
        #[cfg(target_os = "macos")]
        {
            let told = self.instructions.lock().unwrap().clone();
            let started = match &self.folder {
                Some(folder) => crate::runtime::spawn_folder(&self.data, &self.account, model, &self.id, resume, folder, effort.as_deref(), told.as_deref()),
                None => crate::runtime::spawn_text(&self.data, &self.account, model, &self.id, resume, effort.as_deref(), told.as_deref(), self.memory.is_some()),
            };
            let mut runtime = started.map_err(|_| CodexError::Unsafe("Claude sandbox could not start"))?;
            let cwd = runtime
                .cwd()
                .map_err(|_| CodexError::Unsafe("Claude working directory unavailable"))?;
            let child = runtime
                .take_child()
                .map_err(|_| CodexError::Unsafe("Claude process unavailable"))?;
            let transport = match &self.folder {
                Some(folder) => process::Transport::new_folder(
                    child,
                    model,
                    cwd,
                    &self.id,
                    Arc::clone(&self.stopped),
                    self.folder_judge(folder, runtime.deny()),
                    self.commands_setup(),
                    self.servers_setup(),
                )?,
                None => process::Transport::new_with_stop(
                    child,
                    model,
                    cwd,
                    &self.id,
                    Arc::clone(&self.stopped),
                )?,
            }
            .started_with(effort);
            Ok((self.with_memory(transport), Some(runtime)))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (resume, &effort);
            Err(unsupported())
        }
    }

    fn watch_idle(session: &Arc<Self>, generation: u64, idle: Duration) {
        let weak = Arc::downgrade(session);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(idle.min(Duration::from_secs(1)));
                let Some(session) = weak.upgrade() else {
                    break;
                };
                if session.closed.load(Ordering::SeqCst)
                    || session.generation.load(Ordering::SeqCst) != generation
                    || !session.has_process()
                {
                    break;
                }
                let elapsed = session.last.lock().unwrap().elapsed();
                if !session.active.load(Ordering::SeqCst)
                    && elapsed >= idle
                    && session.evict_if_idle()
                {
                    break;
                }
            }
        });
    }

    fn kill_group(&self) {
        if let Some(group) = self.group.lock().unwrap().as_ref() {
            process::signal(group);
        }
        // a command is in a group of its own: it ends with the process that asked for it
        let commands: Vec<_> = self.running.lock().unwrap().drain(..).collect();
        crate::workspace::end_groups(&commands);
    }

    /// Stops and reaps the live OS process (freeing its permit) without permanently closing the chat.
    fn stop_process(&self) {
        self.kill_group();
        if !self.active.load(Ordering::SeqCst) {
            self.live.lock().unwrap().take();
            self.group.lock().unwrap().take();
        }
    }

    fn evict_if_idle(&self) -> bool {
        self.turns.claude_release_idle(|| self.stop_process())
    }

    /// Runs a turn on this session, lazily starting (`--session-id` or `--resume`) if no process is live.
    /// `before_spawn(resume)` runs only when a new process must be started (e.g. auth & index checks).
    /// `before_send(note_ids)` runs right after `initialize` succeeds and immediately before writing the prompt.
    pub(crate) fn run_with_hooks(
        self: &Arc<Self>,
        turn: &TurnGuard,
        text: &str,
        before_spawn: impl FnOnce(bool) -> Result<(), CodexError>,
        before_send: impl FnOnce(&[String]) -> Result<(), CodexError>,
        on_event: &mut dyn FnMut(Event),
    ) -> Result<Vec<String>, CodexError> {
        self.run_turn(turn, text, false, before_spawn, before_send, on_event)
    }

    /// S25: the chat's compaction, a turn of its own: Rust writes the bare `/compact` (a constant, no notes in front) and only this
    /// turn lets the decoder take the compaction's records (R9). Same process, same turn guard and Stop as a reply.
    pub(crate) fn compact_with_hooks(
        self: &Arc<Self>,
        turn: &TurnGuard,
        before_spawn: impl FnOnce(bool) -> Result<(), CodexError>,
        before_send: impl FnOnce() -> Result<(), CodexError>,
        on_event: &mut dyn FnMut(Event),
    ) -> Result<(), CodexError> {
        self.run_turn(turn, protocol::COMPACT, true, before_spawn, |_| before_send(), on_event).map(drop)
    }

    fn run_turn(
        self: &Arc<Self>,
        turn: &TurnGuard,
        text: &str,
        compaction: bool,
        before_spawn: impl FnOnce(bool) -> Result<(), CodexError>,
        before_send: impl FnOnce(&[String]) -> Result<(), CodexError>,
        on_event: &mut dyn FnMut(Event),
    ) -> Result<Vec<String>, CodexError> {
        let deadline =
            turn.claude_deadline(&self.turns, || self.stopped.store(false, Ordering::SeqCst))?;
        {
            let _last = self.last.lock().unwrap();
            if self.closed.load(Ordering::SeqCst) {
                return Err(CodexError::Closed);
            }
            if self.active.swap(true, Ordering::SeqCst) {
                return Err(CodexError::Busy);
            }
        }
        let picked = self.model();
        // S37: the CLI has this turn's line (a message, or `/compact`), and its process passed the init gate
        let mut handed = false;
        let mut started = false;
        let result = (|| {
            if self.stopped.swap(false, Ordering::SeqCst) {
                return Err(CodexError::NotSent);
            }
            // Drop dead transport if the child exited while idle.
            let need_spawn = {
                let mut slot = self.live.lock().unwrap();
                if let Some(live) = slot.as_mut()
                    && !live.transport.alive()
                {
                    slot.take();
                    self.group.lock().unwrap().take();
                }
                // S37: another model was picked: the running process ends and the chat resumes on the new one
                if slot.as_ref().is_some_and(|live| live.model != picked) {
                    self.kill_group();
                    slot.take();
                    self.group.lock().unwrap().take();
                }
                slot.is_none()
            };
            if need_spawn {
                // `saved` says the chat is in the app's record; `--resume` also needs the CLI's own file for the session.
                // A first turn that left none (signed out, stopped first) starts again under the same id.
                let resume = self.saved.load(Ordering::SeqCst)
                    && storage::session_saved(&self.data, &self.account, self.folder.as_deref(), &self.id)?;
                before_spawn(resume)?;
                if self.closed.load(Ordering::SeqCst) {
                    return Err(CodexError::Closed);
                }
                if self.stopped.swap(false, Ordering::SeqCst) {
                    return Err(CodexError::NotSent);
                }
                let permit = self.pool.acquire(&self.id)?;
                let (transport, runtime) = self.spawn_transport(&picked, resume)?;
                let group = transport.group();
                if self.closed.load(Ordering::SeqCst) {
                    drop((transport, runtime, permit));
                    return Err(CodexError::Closed);
                }
                if self.stopped.swap(false, Ordering::SeqCst) {
                    drop((transport, runtime, permit));
                    return Err(CodexError::NotSent);
                }
                #[cfg(test)]
                if let Some(hook) = self.pool.after_spawn.lock().unwrap().take() {
                    hook();
                }
                let epoch = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
                {
                    let mut slot = self.live.lock().unwrap();
                    *slot = Some(Live {
                        transport,
                        #[cfg(target_os = "macos")]
                        _runtime: runtime,
                        _permit: permit,
                        model: picked.clone(),
                    });
                }
                *self.group.lock().unwrap() = Some(group);
                // Re-check after publishing Live + group so a close() or stop() in the gap cleans up and sends nothing.
                if self.closed.load(Ordering::SeqCst) {
                    self.kill_group();
                    self.live.lock().unwrap().take();
                    self.group.lock().unwrap().take();
                    return Err(CodexError::Closed);
                }
                if self.stopped.swap(false, Ordering::SeqCst) {
                    self.kill_group();
                    self.live.lock().unwrap().take();
                    self.group.lock().unwrap().take();
                    return Err(CodexError::NotSent);
                }
                Self::watch_idle(self, epoch, self.pool.idle);
            }
            let timeout = deadline
                .checked_duration_since(Instant::now())
                .ok_or(CodexError::Timeout)?;
            let mut slot = self.live.lock().unwrap();
            let live = slot.as_mut().ok_or(CodexError::Closed)?;
            live.transport.want_effort(self.effort());
            // S18 L2b: the owner's notes go in front of the message, read now (after the spawn, right before the send);
            // the chat counts them as sent once the CLI has the message, whatever the turn becomes. The CLI keeps no system-prompt channel
            // that is neither in `ps` nor lost on a restart, so this is the prompt, and `storage` hides it again.
            // the turn's text and its cards both go to the one `on_event`, never at the same time
            let on_event = std::cell::RefCell::new(&mut *on_event);
            // (a compaction begins a fresh turn, which has no notes: its line is the bare command)
            let notes = turn
                .notes_source()
                .and_then(|read| read())
                .filter(|n| n.text.len() + 1 + text.len() <= crate::codex::MAX_TEXT_BYTES);
            let prompt = notes.as_ref().map(|n| format!("{}\n{text}", n.text));
            let result = live.transport.turn_asking(
                prompt.as_deref().unwrap_or(text),
                compaction,
                timeout,
                || before_send(notes.as_ref().map_or(&[], |n| n.ids.as_slice())),
                |event| {
                    if self.closed.load(Ordering::SeqCst) {
                        return;
                    }
                    // a command's row is told even after a Stop: the row ends (a command that was stopped is failed, with no exit)
                    if let protocol::Message::Activity(activity) = event {
                        (*on_event.borrow_mut())(Event::Activity(activity));
                        return;
                    }
                    if self.stopped.load(Ordering::SeqCst) {
                        return;
                    }
                    match event {
                        protocol::Message::Text(text) => {
                            let piece = Piece {
                                item: self.id.clone(),
                                text,
                            };
                            (*on_event.borrow_mut())(Event::Text(&piece));
                        }
                        protocol::Message::Usage(usage) => (*on_event.borrow_mut())(Event::Usage(usage)),
                        protocol::Message::Compacted { pre } => (*on_event.borrow_mut())(Event::Compacted { pre }),
                        _ => (),
                    }
                },
                // a write of one file in the folder: a card, answered once (a file granted for it is allowed)
                &mut |asking| {
                    use crate::engine::approval::{Answer, PathAsk, Request, Responder};
                    use crate::workspace::Access;
                    if self.closed.load(Ordering::SeqCst) || self.stopped.load(Ordering::SeqCst) {
                        return None;
                    }
                    let (tx, rx) = std::sync::mpsc::channel();
                    let (request, responder) = match asking {
                        process::Asking::Path { tool, path, shown } => {
                            let want = path.to_owned();
                            let responder = Responder::new(move |answer| {
                                let allowed = matches!(&answer, Answer::Grant(grants) if grants.iter().any(|g| g.path == want && g.access == Access::Write));
                                let _ = tx.send(allowed);
                            });
                            let verb = if tool == "Edit" { "edit" } else { "write" };
                            let request = Request::Permissions {
                                reason: Some(format!("Claude wants to {verb} this file.")),
                                entries: vec![PathAsk { path: path.to_str()?.to_owned(), access: Access::Write }],
                                shown: Some(shown),
                            };
                            (request, responder)
                        }
                        // one call of a server: an answer of yes (once or in chat) lets this call through, nothing else
                        process::Asking::Mcp { server, tool, arguments } => {
                            let responder = Responder::new(move |answer| {
                                let _ = tx.send(matches!(answer, Answer::Yes | Answer::Grant(_)));
                            });
                            let request = Request::Tool {
                                server: Some(server.to_owned()),
                                tool: Some(tool.to_owned()),
                                arguments: arguments.to_owned(),
                            };
                            (request, responder)
                        }
                    };
                    (*on_event.borrow_mut())(Event::Request { request, responder, this_turn: true });
                    Some(rx)
                },
            );
            let transport_dead = !live.transport.alive();
            let taken = live.transport.taken();
            handed = taken;
            started = live.transport.initialized();
            if transport_dead {
                slot.take();
                self.group.lock().unwrap().take();
            }
            drop(slot);
            self.stopped.store(false, Ordering::SeqCst);
            if self.closed.load(Ordering::SeqCst) {
                Err(CodexError::Closed)
            } else {
                // once the CLI has the message its record holds the block, so a turn that then failed does not send it again
                if let (true, Some(n)) = (taken, notes) {
                    (n.taken)();
                }
                result.map(|s| vec![s])
            }
        })();
        {
            // S37: a message that was answered, or stopped by the owner, has moved the chat to its model. A new model whose
            // process never passed the init gate puts the chat back on the old one. A turn that failed after it started keeps
            // the pick and the old row; a Stop, a full pool, a sign-in or a folder refusal says nothing about the model
            let failed = matches!(&result, Err(CodexError::Unsafe(_) | CodexError::Protocol(_) | CodexError::ProcessDied | CodexError::ContextLost | CodexError::Timeout))
                || matches!(&result, Err(CodexError::TurnFailed { reason }) if reason != protocol::SIGNED_OUT);
            let mut model = self.model.lock().unwrap();
            if !compaction && handed && matches!(result, Ok(_) | Err(CodexError::Stopped)) {
                model.1 = picked;
            } else if !compaction && !started && failed && model.0 == picked && model.1 != picked {
                model.0 = model.1.clone();
                self.fell_back.store(true, Ordering::SeqCst);
            }
        }
        {
            let mut last = self.last.lock().unwrap();
            *last = Instant::now();
            self.active.store(false, Ordering::SeqCst);
        }
        if result.is_err()
            && !matches!(
                result,
                Err(CodexError::TextTooLong | CodexError::NotSent | CodexError::Stopped)
            )
        {
            self.stop_process();
        }
        if self.closed.load(Ordering::SeqCst) {
            self.live.lock().unwrap().take();
            self.group.lock().unwrap().take();
        }
        result
    }
}

#[cfg(target_os = "macos")]
type RuntimeHandle = crate::runtime::TextProcess;
#[cfg(not(target_os = "macos"))]
type RuntimeHandle = ();

impl Engine for ClaudeEngine {
    fn id(&self) -> EngineId {
        EngineId::Claude
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            streaming: true,
            steer: EngineId::Claude.steer(),
            interrupt: true,
            usage: false,
            resume: true,
            history: true,
            models: false,
            folders: false,
        }
    }
    fn alive(&self) -> bool {
        !self.closed.load(Ordering::SeqCst)
    }
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        for session in self
            .pool
            .sessions
            .lock()
            .unwrap()
            .iter()
            .filter_map(Weak::upgrade)
        {
            session.close();
        }
    }
    fn new_chat_in(
        &self,
        turns: Arc<Turns>,
        _timeout: Duration,
        notes: &str,
    ) -> Result<Arc<dyn Session>, CodexError> {
        if !notes.is_empty() {
            return Err(unsupported());
        }
        self.new_session(&self.default_model, None, turns, None)
            .map(|s| s as Arc<dyn Session>)
    }
    fn open_chat(
        &self,
        _: &str,
        _: Duration,
    ) -> Result<(Arc<dyn Session>, Vec<HistoryTurn>), CodexError> {
        Err(unsupported())
    }
    fn open_chat_in(
        &self,
        _: &str,
        _: Arc<Turns>,
        _: Duration,
    ) -> Result<(Arc<dyn Session>, Vec<HistoryTurn>), CodexError> {
        Err(unsupported())
    }
    fn models(&self, _: Duration) -> Result<Vec<ModelInfo>, CodexError> {
        Err(unsupported())
    }
    fn list(
        &self,
        _: Option<&str>,
        _: Duration,
    ) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        Err(unsupported())
    }
    fn archived(
        &self,
        _: Option<&str>,
        _: Duration,
    ) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        Err(unsupported())
    }
    fn list_filtered(
        &self,
        _: &Path,
        _: Option<&str>,
        _: bool,
        _: Duration,
    ) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        Err(unsupported())
    }
    fn request(&self, _: &'static str, _: Value) -> Result<Value, CodexError> {
        Err(unsupported())
    }
    fn forget(&self, _: &str) {}
    fn history(&self, _: &str, _: Instant) -> Result<Vec<HistoryTurn>, CodexError> {
        Err(CodexError::Missing)
    }
    fn owns(&self, _: &str, _: Instant) -> Result<bool, CodexError> {
        Ok(false)
    }
    fn lists(&self, _: &Path, _: &str, _: bool, _: Instant) -> Result<bool, CodexError> {
        Ok(false)
    }
}

impl Drop for ClaudeEngine {
    fn drop(&mut self) {
        self.close();
    }
}

impl Session for ClaudeSession {
    fn thread_id(&self) -> &str {
        &self.id
    }
    fn turns(&self) -> &Arc<Turns> {
        &self.turns
    }
    fn running(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }
    fn alive(&self) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        let alive = match self.live.try_lock() {
            Ok(mut live) => live.as_mut().is_some_and(|l| l.transport.alive()),
            Err(std::sync::TryLockError::WouldBlock) => return true,
            Err(std::sync::TryLockError::Poisoned(_)) => false,
        };
        if !alive {
            self.stop_process();
        }
        alive
    }
    fn run_dyn(
        &self,
        turn: &TurnGuard,
        text: &str,
        on_event: &mut dyn FnMut(Event),
    ) -> Result<Vec<String>, CodexError> {
        let deadline =
            turn.claude_deadline(&self.turns, || self.stopped.store(false, Ordering::SeqCst))?;
        {
            let _last = self.last.lock().unwrap();
            if self.closed.load(Ordering::SeqCst) {
                return Err(CodexError::Closed);
            }
            if self.active.swap(true, Ordering::SeqCst) {
                return Err(CodexError::Busy);
            }
        }
        let result = (|| {
            if self.stopped.swap(false, Ordering::SeqCst) {
                return Err(CodexError::NotSent);
            }
            let timeout = deadline
                .checked_duration_since(Instant::now())
                .ok_or(CodexError::Timeout)?;
            let mut live = self.live.lock().unwrap();
            let live = live.as_mut().ok_or(CodexError::ContextLost)?;
            live.transport.want_effort(self.effort());
            let result = live
                .transport
                .turn_with_hook(text, timeout, || Ok(()), |event| {
                    if self.closed.load(Ordering::SeqCst) || self.stopped.load(Ordering::SeqCst) {
                        return;
                    }
                    match event {
                        protocol::Message::Text(text) => {
                            let piece = Piece {
                                item: self.id.clone(),
                                text,
                            };
                            on_event(Event::Text(&piece));
                        }
                        protocol::Message::Usage(usage) => on_event(Event::Usage(usage)),
                        protocol::Message::Compacted { pre } => on_event(Event::Compacted { pre }),
                        _ => (),
                    }
                });
            self.stopped.store(false, Ordering::SeqCst);
            if self.closed.load(Ordering::SeqCst) {
                Err(CodexError::ContextLost)
            } else {
                result.map(|s| vec![s])
            }
        })();
        {
            let mut last = self.last.lock().unwrap();
            *last = Instant::now();
            self.active.store(false, Ordering::SeqCst);
        }
        if result.is_err()
            && !matches!(
                result,
                Err(CodexError::TextTooLong | CodexError::NotSent | CodexError::Stopped)
            )
        {
            self.stop_process();
        }
        if self.closed.load(Ordering::SeqCst) {
            self.live.lock().unwrap().take();
            self.group.lock().unwrap().take();
        }
        result
    }
    fn send_turn_dyn(
        &self,
        label: u64,
        text: &str,
        timeout: Duration,
        on_piece: &mut dyn FnMut(&Piece),
    ) -> Result<Vec<String>, CodexError> {
        let turn = self.turns.begin(label, timeout)?;
        self.run_dyn(&turn, text, &mut |event| {
            if let Event::Text(piece) = event {
                on_piece(piece)
            }
        })
    }
    fn steer(&self, _: u64, _: &str, _: Duration) -> Result<Steered, CodexError> {
        Err(unsupported())
    }
    fn stop(&self) {
        self.stop_at(None);
    }
    fn stop_at(&self, label: Option<u64>) {
        self.turns
            .claude_stop(label, || self.stopped.store(true, Ordering::SeqCst));
    }
    fn close(&self) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            self.stopped.store(true, Ordering::SeqCst); // a command that is about to start does not
            self.kill_group();
        }
        if !self.active.load(Ordering::SeqCst) {
            self.live.lock().unwrap().take();
            self.group.lock().unwrap().take();
        }
    }
    fn release(&self) -> bool {
        self.evict_if_idle()
    }
    fn in_use(&self, _: Duration) -> Option<InUse> {
        None
    }
    fn mcp_servers(&self, _: Duration) -> Result<Vec<McpServer>, CodexError> {
        Err(unsupported())
    }
    fn request(&self, _: &'static str, _: Value) -> Result<Value, CodexError> {
        Err(unsupported())
    }
    #[cfg(test)]
    fn process_id(&self) -> u32 {
        self.group
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|g| *g.lock().unwrap())
            .unwrap_or(0) as u32
    }
    #[cfg(test)]
    fn command_groups(&self) -> Vec<libc::pid_t> {
        Vec::new()
    }
}

impl Drop for ClaudeSession {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    #[ignore = "uses the owner-authorized Thoth smoke account and sends four messages to Claude"]
    fn live_haiku_remembers_context_and_keeps_the_session_after_stop() {
        let data = std::env::var_os("THOTH_CLAUDE_SMOKE_DATA")
            .map(PathBuf::from)
            .expect("set THOTH_CLAUDE_SMOKE_DATA to the signed-in smoke app data");
        assert_eq!(
            data.file_name().and_then(|name| name.to_str()),
            Some("dev.hotaq.agentworkspace.claudesmoke")
        );
        assert!(crate::runtime::auth_status(&data, "default").unwrap().logged_in);
        let timeout = Duration::from_secs(35);
        let engine = ClaudeEngine::new(data, "default".into(), "claude-haiku-5-5".into());
        let session = engine.new_chat_in(Arc::default(), timeout, "").unwrap();
        let ask = |turn, text| {
            session
                .send_turn_dyn(turn, text, timeout, &mut |_| {})
                .unwrap_or_else(|error| panic!("turn {turn}: {error:?}"))
        };

        let stop_turn = if std::env::var_os("THOTH_CLAUDE_SMOKE_STOP_ONLY").is_some() {
            1
        } else {
            assert!(ask(1, "Remember the word windmill-47 for this chat. Reply only OK.")
                .join("")
                .contains("OK"));
            assert!(ask(2, "What word did I ask you to remember? Reply only with that word.")
                .join("")
                .contains("windmill-47"));
            3
        };

        let mut streamed = false;
        let stopped = session.send_turn_dyn(
            stop_turn,
            "Write the numbers from 1 to 2000, one number per line, without commentary.",
            timeout,
            &mut |_| {
                if !streamed {
                    streamed = true;
                    session.stop_at(Some(stop_turn));
                }
            },
        );
        assert!(streamed, "no response arrived before Stop");
        assert_eq!(stopped.unwrap_err(), CodexError::Stopped);
        assert!(session.alive());
        assert!(ask(stop_turn + 1, "Reply only with PONG.").join("").contains("PONG"));
        session.close();
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    #[ignore = "opt-in live resume + retention proof (sends 4 short Haiku messages to smoke account)"]
    fn live_haiku_resume_after_kill_and_mid_answer_and_retention() {
        assert_eq!(
            std::env::var("THOTH_CLAUDE_LIVE_RESUME").as_deref(),
            Ok("1"),
            "set THOTH_CLAUDE_LIVE_RESUME=1 to run the live resume proof"
        );
        let data = std::env::var_os("THOTH_CLAUDE_SMOKE_DATA")
            .map(PathBuf::from)
            .expect("set THOTH_CLAUDE_SMOKE_DATA to the signed-in smoke app data");
        assert_eq!(
            data.file_name().and_then(|name| name.to_str()),
            Some("dev.hotaq.agentworkspace.claudesmoke")
        );
        assert!(crate::runtime::auth_status(&data, "default").unwrap().logged_in);

        let timeout = Duration::from_secs(45);
        let model = "claude-haiku-5-5";
        let account = "default";
        let spawn = |id: &str, resume: bool| -> (process::Transport, crate::runtime::TextProcess) {
            let mut rt = crate::runtime::spawn_text(&data, account, model, id, resume, None, None, false)
                .unwrap_or_else(|e| panic!("spawn_text(resume={resume}): {e}"));
            let cwd = rt.cwd().unwrap();
            let child = rt.take_child().unwrap();
            let tr = process::Transport::new(child, model, cwd, id).unwrap();
            (tr, rt)
        };

        let id1 = new_id().unwrap();
        let (mut tr1, _rt1) = spawn(&id1, false);
        assert!(
            tr1.turn("Remember the word lantern-93. Reply only OK.", timeout, |_| {})
                .unwrap()
                .contains("OK")
        );
        tr1.close();
        drop((tr1, _rt1));

        let saved1 = storage::read_session(&data, account, &id1).unwrap();
        assert_eq!(saved1.model, model);
        assert_eq!(saved1.turns.len(), 1);
        assert_eq!(saved1.turns[0].status, "completed");

        let old_id = new_id().unwrap();
        let old_file = storage::test_session_path(&data, account, &old_id);
        std::fs::write(
            &old_file,
            "{\"type\":\"user\",\"timestamp\":\"2026-01-01T00:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"old\"}}\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&old_file, std::fs::Permissions::from_mode(0o600)).unwrap();
        let sixty_days_ago = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .saturating_sub(60 * 86400) as libc::time_t;
        let times = [
            libc::timeval { tv_sec: sixty_days_ago, tv_usec: 0 },
            libc::timeval { tv_sec: sixty_days_ago, tv_usec: 0 },
        ];
        let c_path = std::ffi::CString::new(old_file.as_os_str().as_encoded_bytes()).unwrap();
        assert_eq!(unsafe { libc::utimes(c_path.as_ptr(), times.as_ptr()) }, 0);

        let (mut tr2, _rt2) = spawn(&id1, true);
        assert!(
            tr2.turn(
                "What word did I ask you to remember? Reply only with that word.",
                timeout,
                |_| {}
            )
            .unwrap()
            .contains("lantern-93")
        );
        tr2.close();
        drop((tr2, _rt2));
        assert!(old_file.exists(), "60-day-old file swept during chat resume");

        let id2 = new_id().unwrap();
        let (mut tr3, _rt3) = spawn(&id2, false);
        let group3 = tr3.group();
        let mut killed = false;
        let r3 = tr3.turn(
            "Remember the word harbor-42, then write the numbers 1 to 2000, one number per line, without commentary.",
            timeout,
            |ev| {
                if matches!(ev, protocol::Message::Text(_)) && !killed {
                    killed = true;
                    process::signal(&group3);
                }
            },
        );
        assert!(killed && r3.is_err());
        tr3.close();
        drop((tr3, _rt3));

        let saved2 = storage::read_session(&data, account, &id2).unwrap();
        assert_eq!(saved2.model, model);
        assert_eq!(saved2.turns.len(), 1);
        assert_eq!(saved2.turns[0].status, "interrupted");

        let (mut tr4, _rt4) = spawn(&id2, true);
        assert!(
            tr4.turn(
                "What word did I ask you to remember? Reply only with that word.",
                timeout,
                |_| {}
            )
            .unwrap()
            .contains("harbor-42")
        );
        tr4.close();
        drop((tr4, _rt4));

        assert!(crate::runtime::auth_status(&data, account).unwrap().logged_in);
        assert!(old_file.exists(), "60-day-old file swept by auth_status");

        storage::delete_session(&data, account, &id1).unwrap();
        storage::delete_session(&data, account, &id2).unwrap();
        storage::delete_session(&data, account, &old_id).unwrap();
    }

    fn fake_spawner(mode: &'static str) -> TestSpawnFn {
        Arc::new(move |_data, _account, _model, _id, _resume, _effort| {
            let cwd = std::fs::canonicalize(std::env::temp_dir()).unwrap();
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-gate.py");
            let child = Command::new("/usr/bin/python3")
                .arg(fixture)
                .arg(mode)
                .env("FAKE_CWD", &cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .unwrap();
            Ok((child, cwd))
        })
    }

    /// A saved session of its own data folder, with the CLI's file of it if `file`: what the choice of `--resume` looks at
    fn saved_fake_session(mode: &'static str, idle: Duration, file: bool) -> (Arc<ClaudeSession>, TempBase) {
        use std::sync::atomic::AtomicUsize;
        static N: AtomicUsize = AtomicUsize::new(0);
        // removed when the test ends, also when it fails (the guard is made first, so a panic below drops it too)
        let data = TempBase(std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("aw-saved-session-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst))));
        std::fs::create_dir_all(&data.0).unwrap();
        std::fs::set_permissions(&data.0, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let id = "01234567-89ab-cdef-0123-456789abcdef".to_owned();
        let path = storage::test_session_path(&data.0, "test", &id);
        if file {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::set_permissions(path.parent().unwrap(), std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
            std::fs::write(&path, "{}\n").unwrap();
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
        }
        let pool = Pool::with_spawner(idle, fake_spawner(mode));
        let session = ClaudeSession::create(data.0.clone(), "test".into(), id, "model-a".into(), None, Arc::default(), Arc::clone(&pool), false, None, None, None);
        pool.register(&session);
        session.spawn_now(false).unwrap();
        (session, data)
    }

    fn fake_session(mode: &'static str, idle: Duration) -> Arc<ClaudeSession> {
        let pool = Pool::with_spawner(idle, fake_spawner(mode));
        let id = "01234567-89ab-cdef-0123-456789abcdef".to_owned();
        let session = ClaudeSession::create(
            PathBuf::new(),
            "test".into(),
            id,
            "model-a".into(),
            None,
            Arc::default(),
            Arc::clone(&pool),
            false,
            None,
            None,
            None,
        );
        pool.register(&session);
        session.spawn_now(false).unwrap();
        session
    }

    #[test]
    fn session_stops_process_on_idle_and_resumes_on_next_send() {
        let (session, _data) = saved_fake_session("repeat-ok", Duration::from_millis(250), true);
        session.mark_saved();
        let turn1 = session.turns.begin(1, Duration::from_secs(2)).unwrap();
        assert_eq!(
            session
                .run_with_hooks(&turn1, "first", |_| Ok(()), |_| Ok(()), &mut |_| {})
                .unwrap(),
            ["hello-1"]
        );
        drop(turn1);
        let deadline = Instant::now() + Duration::from_secs(3);
        while session.has_process() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!session.has_process(), "idle watcher did not stop process");
        assert!(!session.closed.load(Ordering::SeqCst));
        let mut resumed = false;
        let turn2 = session.turns.begin(2, Duration::from_secs(2)).unwrap();
        assert_eq!(
            session
                .run_with_hooks(
                    &turn2,
                    "again",
                    |is_resume| {
                        resumed = is_resume;
                        Ok(())
                    },
                    |_| Ok(()),
                    &mut |_| {}
                )
                .unwrap(),
            ["hello-1"]
        );
        drop(turn2);
        assert!(resumed, "idle-closed session must resume with --resume");
        session.close();
    }

    /// The owner's second failure (2026-12-14): a saved chat whose session the CLI never wrote cannot be resumed, so the
    /// process starts under the same id (`--session-id`); with the file there it resumes. Whatever the `saved` mark says.
    #[test]
    fn a_saved_session_resumes_only_when_the_cli_has_its_file_and_starts_under_its_id_when_it_has_none() {
        for (file, expect) in [(false, false), (true, true)] {
            let (session, _data) = saved_fake_session("repeat-ok", Duration::from_millis(250), file);
            session.mark_saved();
            session.stop_process(); // no live process: the next send must start one
            session.live.lock().unwrap().take();
            let turn = session.turns.begin(1, Duration::from_secs(2)).unwrap();
            let mut resumed = None;
            session
                .run_with_hooks(&turn, "go", |is_resume| { resumed = Some(is_resume); Ok(()) }, |_| Ok(()), &mut |_| {})
                .unwrap();
            drop(turn);
            assert_eq!(resumed, Some(expect), "file present: {file}");
            // a chat that is not saved never resumes, file or not
            session.close();
            }
        let (session, _data) = saved_fake_session("repeat-ok", Duration::from_secs(10), true);
        session.live.lock().unwrap().take();
        let turn = session.turns.begin(1, Duration::from_secs(2)).unwrap();
        let mut resumed = None;
        session.run_with_hooks(&turn, "go", |is_resume| { resumed = Some(is_resume); Ok(()) }, |_| Ok(()), &mut |_| {}).unwrap();
        assert_eq!(resumed, Some(false), "not saved: a new session");
        drop(turn);
        session.close();
    }

    #[test]
    fn release_refuses_a_turn_that_has_begun() {
        let session = fake_session("ok", Duration::from_secs(10));
        let turn = session.turns.begin(1, Duration::from_secs(2)).unwrap();
        assert!(!session.release());
        drop(turn);
        assert!(session.release());
        assert!(!session.has_process());
    }

    #[test]
    fn idle_cannot_close_a_reserved_turn() {
        let session = fake_session("ok", Duration::from_millis(100));
        let guard = session.turns.begin(1, Duration::from_secs(3)).unwrap();
        std::thread::sleep(Duration::from_millis(350));
        assert!(session.alive());
        drop(guard);
        let deadline = Instant::now() + Duration::from_secs(3);
        while session.alive() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!session.alive());
    }

    #[test]
    fn stop_before_send_keeps_session() {
        let session = fake_session("ok", Duration::from_secs(10));
        let guard = session.turns.begin(1, Duration::from_secs(2)).unwrap();
        session.stop();
        assert_eq!(
            session.run_dyn(&guard, "first", &mut |_| {}).unwrap_err(),
            CodexError::NotSent
        );
        drop(guard);
        assert_eq!(
            session
                .send_turn_dyn(2, "again", Duration::from_secs(2), &mut |_| {})
                .unwrap(),
            ["hello-1"]
        );
        session.close();
    }

    fn stop_after_text(mode: &'static str) -> (Arc<ClaudeSession>, Result<Vec<String>, CodexError>) {
        let session = fake_session(mode, Duration::from_secs(20));
        let worker_session = Arc::clone(&session);
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            worker_session.send_turn_dyn(1, "first", Duration::from_secs(8), &mut |_| {
                let _ = tx.send(());
            })
        });
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        session.stop();
        (session, worker.join().unwrap())
    }

    #[test]
    fn acknowledged_interrupt_keeps_the_session_and_context() {
        for mode in ["interrupt-ok", "interrupt-result-first"] {
            let (session, result) = stop_after_text(mode);
            assert_eq!(result.unwrap_err(), CodexError::Stopped);
            assert!(session.alive());
            assert_eq!(
                session
                    .send_turn_dyn(2, "again", Duration::from_secs(2), &mut |_| {})
                    .unwrap(),
                ["hello-2"]
            );
            session.close();
        }
    }

    #[test]
    fn acknowledged_interrupt_returns_before_delayed_terminal_record() {
        let started = Instant::now();
        let (session, result) = stop_after_text("interrupt-delayed-result");
        assert_eq!(result.unwrap_err(), CodexError::Stopped);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(
            session
                .send_turn_dyn(2, "again", Duration::from_secs(8), &mut |_| {})
                .unwrap(),
            ["hello-2"]
        );
        session.close();
    }

    #[test]
    fn an_auth_retry_of_the_old_turn_does_not_end_the_drain_before_its_result() {
        // the retry line comes between the ack and the old result: the next prompt must still be answered by its own reply
        let (session, result) = stop_after_text("interrupt-auth-retry");
        assert_eq!(result.unwrap_err(), CodexError::Stopped);
        assert_eq!(
            session
                .send_turn_dyn(2, "again", Duration::from_secs(8), &mut |_| {})
                .unwrap(),
            ["hello-2"]
        );
        session.close();
    }

    #[test]
    fn draining_rejects_an_unbounded_event_flood() {
        let (session, result) = stop_after_text("interrupt-flood");
        assert_eq!(result.unwrap_err(), CodexError::Stopped);
        assert!(matches!(
            session.send_turn_dyn(2, "again", Duration::from_secs(8), &mut |_| {}),
            Err(CodexError::Protocol(_))
        ));
        assert!(!session.alive());
    }

    #[test]
    fn missing_or_invalid_interrupt_response_drops_process() {
        for mode in [
            "interrupt-timeout",
            "interrupt-wrong-id",
            "interrupt-rejected",
            "interrupt-malformed",
        ] {
            let (session, result) = stop_after_text(mode);
            assert_eq!(result.unwrap_err(), CodexError::ContextLost, "{mode}");
            assert!(!session.alive());
        }
    }

    #[test]
    fn group_cannot_be_signalled_after_reap() {
        let session = fake_session("ok", Duration::from_secs(10));
        let group = session.group.lock().unwrap().clone().unwrap();
        session.close();
        assert!(!process::signal(&group));
        assert!(group.lock().unwrap().is_none());
    }

    #[test]
    fn close_from_stream_callback_does_not_deadlock() {
        let session = fake_session("stream-delay", Duration::from_secs(10));
        let worker_session = Arc::clone(&session);
        let callback_session = Arc::clone(&session);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result =
                worker_session.send_turn_dyn(1, "first", Duration::from_secs(4), &mut |_| {
                    callback_session.close()
                });
            tx.send(result).unwrap();
        });
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap_err(),
            CodexError::ContextLost
        );
    }

    #[test]
    fn engine_close_ends_every_session() {
        let engine = ClaudeEngine::with_test_spawner(
            PathBuf::new(),
            "test".into(),
            Duration::from_secs(10),
            fake_spawner("ok"),
        );
        let one = engine.new_session("model-a", None, Arc::default(), None).unwrap();
        let two = engine.new_session("model-a", None, Arc::default(), None).unwrap();
        engine.close();
        assert!(!one.alive() && !two.alive());
    }

    /// S26: a chat keeps the notes it was started with for every process it starts later (put to sleep, then resumed)
    #[test]
    fn a_session_keeps_the_notes_it_was_told_for_each_process_it_starts() {
        let engine = ClaudeEngine::with_test_spawner(PathBuf::new(), "test".into(), Duration::from_secs(10), fake_spawner("ok"));
        let text = "# Saved user notes (Thoth Memory)\n- sample";
        let text_chat = engine.new_session("model-a", None, Arc::default(), Some(text.to_owned())).unwrap();
        let folder = std::env::temp_dir();
        let folder_chat = engine.new_folder_session("model-a", None, &folder, Arc::default(), Some(text.to_owned())).unwrap();
        let plain = engine.new_session("model-a", None, Arc::default(), None).unwrap();
        let saved = engine.open_lazy_session("01234567-89ab-cdef-0123-456789abcdef", "model-a", None, Arc::default(), Some(text.to_owned()), false).unwrap();
        assert_eq!(text_chat.instructions().as_deref(), Some(text));
        assert_eq!(folder_chat.instructions().as_deref(), Some(text));
        assert_eq!(saved.instructions().as_deref(), Some(text));
        assert_eq!(plain.instructions(), None);
        engine.close();
    }

    #[test]
    fn pool_evicts_longest_idle_on_fourth_chat_and_refuses_when_all_three_busy() {
        let engine = ClaudeEngine::with_test_spawner(
            PathBuf::new(),
            "test".into(),
            Duration::from_secs(60),
            fake_spawner("ok"),
        );
        let s1 = engine.new_session("model-a", None, Arc::default(), None).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        let s2 = engine.new_session("model-a", None, Arc::default(), None).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        let s3 = engine.new_session("model-a", None, Arc::default(), None).unwrap();
        assert_eq!(engine.live_process_count(), 3);

        // 4th chat evicts s1 (longest idle)
        let s4 = engine.new_session("model-a", None, Arc::default(), None).unwrap();
        assert!(!s1.has_process(), "longest-idle s1 should be evicted");
        assert!(s2.has_process() && s3.has_process() && s4.has_process());
        assert_eq!(engine.live_process_count(), 3);

        // Hold active turns on all 3 live sessions -> 5th chat is refused with Busy
        let _g2 = s2.turns.begin(1, Duration::from_secs(10)).unwrap();
        let _g3 = s3.turns.begin(1, Duration::from_secs(10)).unwrap();
        let _g4 = s4.turns.begin(1, Duration::from_secs(10)).unwrap();
        assert!(matches!(
            engine.new_session("model-a", None, Arc::default(), None),
            Err(CodexError::Busy)
        ));
        drop((_g2, _g3, _g4));
        engine.close();
        assert_eq!(engine.live_process_count(), 0);
    }

    #[test]
    fn close_in_spawn_now_gap_kills_process_and_frees_permit() {
        let engine = Arc::new(ClaudeEngine::with_test_spawner(
            PathBuf::new(),
            "test".into(),
            Duration::from_secs(60),
            fake_spawner("ok"),
        ));
        let closer = Arc::clone(&engine);
        engine.set_after_spawn_hook(move || closer.close());
        assert_eq!(
            engine.new_session("model-a", None, Arc::default(), None).err(),
            Some(CodexError::Closed)
        );
        assert_eq!(engine.live_process_count(), 0);
    }

    /// The scratch folder of a test engine: removed when the test ends, also when it fails (a panic unwinds and drops it).
    /// Bind it first (`let (_base, engine, ..)`): locals drop in reverse order, so it goes after the engine.
    struct TempBase(PathBuf);

    impl Drop for TempBase {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn temp_base_is_removed_when_a_test_panics() {
        let dir = std::env::temp_dir().join(format!("aw-folder-engine-{}-guard", std::process::id()));
        std::fs::create_dir_all(dir.join("project")).unwrap();
        let guarded = dir.clone();
        let result = std::panic::catch_unwind(move || {
            let _base = TempBase(guarded);
            panic!("a failing test");
        });
        assert!(result.is_err());
        assert!(!dir.exists());
    }

    /// A read-only folder chat in a fresh folder, driven by `tests/fake-claude-folder.py`: `requests(folder)` are the
    /// tool requests the fake makes, `env` changes its init. Gives the engine, the folder and the file the answers go to.
    fn folder_engine(requests: impl FnOnce(&Path) -> serde_json::Value, env: Vec<(&'static str, &'static str)>) -> (TempBase, ClaudeEngine, PathBuf, PathBuf) {
        use std::sync::atomic::AtomicUsize;
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("aw-folder-engine-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let folder = base.join("project");
        std::fs::create_dir_all(&folder).unwrap();
        let log = base.join("answers.jsonl");
        let requests = requests(&folder).to_string();
        let (spawn_log, spawn_folder) = (log.clone(), folder.clone());
        let spawner: TestSpawnFn = Arc::new(move |_data, _account, model, id, _resume, _effort| {
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-folder.py");
            let mut cmd = Command::new("/usr/bin/python3");
            cmd.arg(fixture)
                .env("FAKE_CWD", &spawn_folder)
                .env("FAKE_SESSION_ID", id)
                .env("FAKE_MODEL", model)
                .env("FAKE_LOG", &spawn_log)
                .env("FAKE_REQUESTS", &requests)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .process_group(0);
            for (k, v) in &env {
                cmd.env(k, v);
            }
            Ok((cmd.spawn().unwrap(), spawn_folder.clone()))
        });
        let engine = ClaudeEngine::with_test_spawner(PathBuf::new(), "test".into(), Duration::from_secs(60), spawner);
        engine.set_test_deny(vec![folder.join(".private")]);
        (TempBase(base), engine, folder, log)
    }

    fn ask_folder(session: &Arc<ClaudeSession>, text: &str) -> Result<Vec<String>, CodexError> {
        ask_folder_with(session, text, &mut |_| {})
    }

    fn ask_folder_with(session: &Arc<ClaudeSession>, text: &str, on_event: &mut dyn FnMut(Event<'_>)) -> Result<Vec<String>, CodexError> {
        let turn = session.turns.begin(1, Duration::from_secs(10)).unwrap();
        session.run_with_hooks(&turn, text, |_| Ok(()), |_| Ok(()), on_event)
    }

    fn answers(log: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn behaviors(answers: &[serde_json::Value]) -> Vec<&str> {
        answers.iter().map(|a| a["response"]["response"]["behavior"].as_str().unwrap()).collect()
    }

    #[test]
    fn a_folder_chat_refuses_what_is_not_a_write_inside_the_folder_with_no_card() {
        let (_base, engine, folder, log) = folder_engine(
            |f| {
                serde_json::json!([
                    ["Read", {"file_path": f.join("a.txt")}],
                    ["Read", {"file_path": f.join(".private/key")}],
                    ["Read", {"file_path": "/etc/hosts"}],
                    ["Read", {"file_path": "~/notes.txt"}],
                    ["Grep", {"pattern": "x", "path": "/etc"}],
                    ["Glob", {"pattern": "/etc/*"}],
                    ["Bash", {"command": "ls"}],
                    ["Write", {"file_path": "/etc/hosts", "content": "x"}],
                    ["Write", {"file_path": f.join(".private/key"), "content": "x"}],
                    ["Write", {"file_path": f.join(".mcp.json"), "content": "x"}],
                    ["Edit", {"file_path": f.join(".claude/settings.json"), "content": "x"}],
                    ["Write", {"file_path": f.join("a.txt"), "content": "x"}, null],
                    ["Write", {"file_path": f.join("a.txt"), "content": "x", "host": "example.com"}],
                ])
            },
            vec![],
        );
        let session = engine.new_folder_session("claude-haiku-5-5", None, &folder, Arc::default(), None).unwrap();
        assert_eq!(session.folder(), Some(folder.as_path()));
        let mut cards = 0;
        let text = ask_folder_with(&session, "hi", &mut |event| {
            if let Event::Request { .. } = event {
                cards += 1;
            }
        });
        assert_eq!(text.unwrap(), ["folder:hi"]);
        assert_eq!(cards, 0, "none of these opens a card");
        let answers = answers(&log);
        assert_eq!(answers.len(), 13);
        assert!(behaviors(&answers).iter().all(|b| *b == "deny"), "{answers:?}");
        for (n, a) in answers.iter().enumerate() {
            assert_eq!(a["type"], "control_response");
            assert_eq!(a["response"]["subtype"], "success");
            assert_eq!(a["response"]["request_id"], format!("req-{n}"));
        }
        let message = |n: usize| answers[n]["response"]["response"]["message"].as_str().unwrap().to_owned();
        assert_eq!(message(0), "This needs an approval, which is not available.");
        assert_eq!(message(1), "This place is protected and cannot be used.");
        for n in 2..6 {
            assert_eq!(message(n), "This path is outside the folder.", "request {n}");
        }
        assert_eq!(message(6), "This tool is not allowed in a folder chat.");
        assert_eq!(message(7), "This path is outside the folder.");
        for n in 8..11 {
            assert_eq!(message(n), "This place is protected and cannot be used.", "request {n}");
        }
        assert_eq!(message(11), "This request cannot be used.", "no tool_use_id");
        assert_eq!(message(12), "Network access is not allowed in a folder chat.");
        assert!(!folder.join("a.txt").exists());
        session.close();
        engine.close();
    }

    #[test]
    fn a_file_that_is_asked_about_every_time_waits_for_a_card_and_only_an_allow_for_that_file_lets_it_through() {
        use crate::engine::approval::{Answer, Request};
        use crate::workspace::{Access, Grant};
        let (_base, engine, folder, log) = folder_engine(
            |f| {
                serde_json::json!([
                    ["Write", {"file_path": f.join("AGENTS.md"), "content": "one"}, "u1"],
                    ["Edit", {"file_path": f.join("CLAUDE.md"), "old_string": "was", "new_string": "two", "replace_all": true}, "u2"],
                    ["Write", {"file_path": f.join("agents.override.md"), "content": "three"}, "u3"],
                    ["Write", {"file_path": f.join("AGENTS.md"), "content": "four"}, "u1"],
                    ["Write", {"file_path": f.join("CLAUDE.local.md"), "content": "five"}, "u5"],
                ])
            },
            vec![],
        );
        let session = engine.new_folder_session("claude-haiku-5-5", None, &folder, Arc::default(), None).unwrap();
        let mut asked: Vec<(PathBuf, String)> = Vec::new();
        let mut seen: Vec<(Option<String>, String, bool)> = Vec::new();
        let text = ask_folder_with(&session, "hi", &mut |event| {
            let Event::Request { request: Request::Permissions { reason, entries, shown }, responder, this_turn } = event else { return };
            assert!(this_turn);
            assert_eq!(entries.len(), 1);
            let path = PathBuf::from(&entries[0].path);
            assert_eq!(entries[0].access, Access::Write);
            // the card carries the text the judge checked
            let shown = shown.expect("a card says what is written");
            seen.push((shown.old, shown.new, shown.all));
            asked.push((path.clone(), reason.unwrap_or_default()));
            match asked.len() {
                1 => responder.answer(Answer::Grant(vec![Grant { path, access: Access::Write }])), // allowed
                2 => responder.answer(Answer::No),
                3 => responder.answer(Answer::Grant(vec![Grant { path: folder.join("not-this.md"), access: Access::Write }])), // another file
                _ => drop(responder), // no answer ever: a dropped answer is a No
            }
        });
        assert_eq!(text.unwrap(), ["folder:hi"]);
        // the repeated tool_use_id never opens a second card
        assert_eq!(asked.len(), 4, "{asked:?}");
        assert_eq!(asked[0], (folder.join("AGENTS.md"), "Claude wants to write this file.".to_owned()));
        assert_eq!(asked[1].1, "Claude wants to edit this file.");
        assert_eq!((&seen[0], &seen[1]), (&(None, "one".to_owned(), false), &(Some("was".to_owned()), "two".to_owned(), true)));
        let answers = answers(&log);
        assert_eq!(behaviors(&answers), ["allow", "deny", "deny", "deny", "deny"]);
        assert_eq!(answers[0]["response"]["response"], serde_json::json!({"behavior": "allow"}), "an allow carries nothing else");
        assert_eq!(answers[3]["response"]["response"]["message"], "This request was already answered.");
        assert_eq!(std::fs::read_to_string(folder.join("AGENTS.md")).unwrap(), "one");
        for name in ["CLAUDE.md", "agents.override.md", "CLAUDE.local.md"] {
            assert!(!folder.join(name).exists(), "{name}");
        }
        session.close();
        engine.close();
    }

    #[test]
    fn an_ordinary_file_inside_the_folder_is_written_with_no_card_and_the_files_asked_every_time_still_open_one() {
        use crate::engine::approval::Request;
        let (_base, engine, folder, log) = folder_engine(
            |f| {
                std::fs::create_dir_all(f.join("sub")).unwrap();
                std::fs::create_dir_all(f.join("new/dir")).unwrap();
                std::fs::write(f.join("sub/b.txt"), "was").unwrap();
                serde_json::json!([
                    ["Write", {"file_path": f.join("a.txt"), "content": "one"}, "u1"],
                    ["Edit", {"file_path": f.join("sub/b.txt"), "old_string": "was", "new_string": "two", "replace_all": false}, "u2"],
                    ["Write", {"file_path": "new/dir/c.txt", "content": "three"}, "u3"],
                    ["Write", {"file_path": f.join(".github/actions/x/action.yml"), "content": "four"}, "u4"],
                    ["Write", {"file_path": f.join(".claude/settings.json"), "content": "five"}, "u5"],
                    ["Write", {"file_path": f.join("sub/../../out.txt"), "content": "six"}, "u6"],
                ])
            },
            vec![],
        );
        engine.set_test_free_edits(true); // the S21 default (on in every real chat) for this test engine
        let session = engine.new_folder_session("claude-haiku-5-5", None, &folder, Arc::default(), None).unwrap();
        let mut cards: Vec<String> = Vec::new();
        let text = ask_folder_with(&session, "hi", &mut |event| {
            if let Event::Request { request: Request::Permissions { entries, .. }, responder, .. } = event {
                cards.push(entries[0].path.clone());
                drop(responder); // no answer: a No
            }
        });
        assert_eq!(text.unwrap(), ["folder:hi"]);
        // only the file of a tree that is asked every time opened a card
        assert_eq!(cards, [folder.join(".github/actions/x/action.yml").to_string_lossy().into_owned()]);
        let answers = answers(&log);
        assert_eq!(behaviors(&answers), ["allow", "allow", "allow", "deny", "deny", "deny"]);
        assert_eq!(answers[0]["response"]["response"], serde_json::json!({"behavior": "allow"}), "an allow carries nothing else");
        assert_eq!(answers[4]["response"]["response"]["message"], "This place is protected and cannot be used.");
        assert_eq!(answers[5]["response"]["response"]["message"], "This path is outside the folder.");
        assert_eq!(std::fs::read_to_string(folder.join("a.txt")).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(folder.join("new/dir/c.txt")).unwrap(), "three");
        for name in [".github/actions/x/action.yml", ".claude/settings.json"] {
            assert!(!folder.join(name).exists(), "{name}");
        }
        assert!(!folder.parent().unwrap().join("out.txt").exists());
        session.close();
        engine.close();
    }

    #[test]
    fn without_the_build_gate_an_ordinary_file_still_opens_a_card_and_is_written_only_on_an_allow() {
        use crate::engine::approval::{Answer, Request};
        use crate::workspace::{Access, Grant};
        let (_base, engine, folder, log) = folder_engine(
            |f| {
                serde_json::json!([
                    ["Write", {"file_path": f.join("a.txt"), "content": "one"}, "u1"],
                    ["Write", {"file_path": "b.txt", "content": "two"}, "u2"],
                ])
            },
            vec![],
        );
        // the gate is off (a normal build, and the default of a test): nothing is set
        let session = engine.new_folder_session("claude-haiku-5-5", None, &folder, Arc::default(), None).unwrap();
        let mut cards: Vec<PathBuf> = Vec::new();
        let text = ask_folder_with(&session, "hi", &mut |event| {
            let Event::Request { request: Request::Permissions { entries, .. }, responder, .. } = event else { return };
            let path = PathBuf::from(&entries[0].path);
            cards.push(path.clone());
            if cards.len() == 1 {
                responder.answer(Answer::Grant(vec![Grant { path, access: Access::Write }]));
            } else {
                responder.answer(Answer::No);
            }
        });
        assert_eq!(text.unwrap(), ["folder:hi"]);
        assert_eq!(cards, [folder.join("a.txt"), folder.join("b.txt")]);
        assert_eq!(behaviors(&answers(&log)), ["allow", "deny"]);
        assert_eq!(std::fs::read_to_string(folder.join("a.txt")).unwrap(), "one");
        assert!(!folder.join("b.txt").exists());
        session.close();
        engine.close();
    }

    /// Tester R2 on #233: the judge of a live session follows `COMMANDS_BY_DEFAULT` and nothing else (a test's own switch
    /// only adds to it), so a mutation of that one argument is seen here and not only in the real-app run
    #[test]
    fn the_judge_of_a_folder_session_writes_an_ordinary_file_without_a_card_only_when_the_default_or_the_test_switch_says_so() {
        use crate::runtime::Verdict;
        let (_base, engine, folder, _log) = folder_engine(|_| serde_json::json!([]), vec![]);
        let session = engine.new_folder_session("claude-haiku-5-5", None, &folder, Arc::default(), None).unwrap();
        let write = serde_json::json!({"file_path": folder.join("a.txt"), "content": "x"});
        assert!(!COMMANDS_BY_DEFAULT);
        assert_eq!(session.folder_judge(&folder, vec![]).verdict("Write", &write), Verdict::Ask(folder.join("a.txt")));
        engine.set_test_free_edits(true);
        assert!(matches!(session.folder_judge(&folder, vec![]).verdict("Write", &write), Verdict::Allow(_)));
        // a file that tools run on their own is never free, with the gate on
        let envrc = serde_json::json!({"file_path": folder.join(".envrc"), "content": "x"});
        let got = session.folder_judge(&folder, vec![]).verdict("Write", &envrc);
        assert!(!matches!(got, Verdict::Allow(_)), "{got:?}");
        session.close();
        engine.close();
    }

    /// The flip of S21 (#236 was approved by the owner): no build flag is left that could turn commands off or on, and
    /// the one default is on for every build that is not a unit test. A unit test cannot see its own non-test value, so the
    /// source line itself is read
    #[test]
    fn commands_are_on_in_every_build_that_is_not_a_unit_test_and_no_feature_changes_that() {
        let toml = include_str!("../../../Cargo.toml");
        assert!(!toml.contains("[features]") && !toml.contains("s21-commands"), "a build flag came back");
        let mod_rs = include_str!("mod.rs");
        assert_eq!(mod_rs.lines().filter(|l| l.starts_with("const COMMANDS_BY_DEFAULT")).collect::<Vec<_>>(), ["const COMMANDS_BY_DEFAULT: bool = cfg!(not(test));"]);
        assert!(!mod_rs.contains("feature = \"s21"), "a cfg on the old feature came back");
        // the unit tests themselves start with the mode off
        assert!(!COMMANDS_BY_DEFAULT);
    }

    #[test]
    fn a_write_that_arrives_after_a_stop_is_not_made_even_with_no_card() {
        use crate::engine::approval::Request;
        let (_base, engine, folder, log) = folder_engine(
            |f| {
                serde_json::json!([
                    ["Write", {"file_path": f.join("AGENTS.md"), "content": "x"}, "u1"],
                    ["Write", {"file_path": f.join("plain.txt"), "content": "y"}, "u2"],
                    ["Edit", {"file_path": f.join("sub/b.txt"), "old_string": "was", "new_string": "z", "replace_all": false}, "u3"],
                ])
            },
            vec![],
        );
        engine.set_test_free_edits(true);
        let session = engine.new_folder_session("claude-haiku-5-5", None, &folder, Arc::default(), None).unwrap();
        // the first request opens a card; the Stop comes while it waits, and the fake's next asks come in right behind it
        let _ = ask_folder_with(&session, "hi", &mut |event| {
            if let Event::Request { request: Request::Permissions { .. }, responder, .. } = event {
                session.stop();
                drop(responder);
            }
        });
        // what the CLI got back: the stopped card was denied, and nothing was allowed after it
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(!text.contains(r#""behavior": "allow""#) && !text.contains(r#""behavior":"allow""#), "{text}");
        assert!(text.contains("The turn was stopped."), "{text}");
        // the second and third requests came in behind the Stop and were answered: denied, each
        assert_eq!(text.matches("The turn was stopped.").count(), 3, "{text}");
        for name in ["AGENTS.md", "plain.txt"] {
            assert!(!folder.join(name).exists(), "{name}");
        }
        session.close();
        engine.close();
    }

    #[test]
    fn a_folder_chat_does_not_start_when_the_init_is_not_the_read_only_one() {
        for env in [
            vec![("FAKE_PERMISSION_MODE", "bypassPermissions")],
            vec![("FAKE_PERMISSION_MODE", "acceptEdits")],
            vec![("FAKE_TOOLS", r#"["Read","Edit","Write","Glob","Grep","Bash"]"#)],
            vec![("FAKE_TOOLS", r#"["Read","Glob","Grep"]"#)],
            vec![("FAKE_TOOLS", r#"["Read","Edit","Glob","Grep"]"#)],
            vec![("FAKE_TOOLS", "[]")],
        ] {
            let (_base, engine, folder, _log) = folder_engine(|_| serde_json::json!([]), env.clone());
            let session = engine.new_folder_session("claude-haiku-5-5", None, &folder, Arc::default(), None).unwrap();
            assert!(ask_folder(&session, "hi").is_err(), "{env:?} must not pass the init gate");
            session.close();
            engine.close();
        }
    }

    #[test]
    fn a_text_chat_still_refuses_a_tool_request() {
        // the generic fake never asks; the folder fake against a text session must fail at its init (it lists tools)
        let (_base, engine, _folder, _log) = folder_engine(|_| serde_json::json!([]), vec![]);
        let session = engine.new_session("claude-haiku-5-5", None, Arc::default(), None).unwrap();
        assert!(ask_folder(&session, "hi").is_err());
        engine.close();
    }

    // ---- S21 PR 4a: the MCP server `thoth` and its one tool, with the chat's commands mode on ----

    use serde_json::json;

    const COMMANDS_CHAT: &str = "00000000-0000-4000-8000-0000000000c1";

    /// A folder chat driven by `tests/fake-claude-commands.py`: `early` (after its init answer; the host has sent nothing
    /// yet, so a step there waits on a reply that never comes: unused), `pre` (the handshake: after the first message) and `steps(folder)` are its three step lists
    /// (see the fixture), `env` changes its init. The data folder is private to the test, so no command can touch a real one.
    fn commands_engine_with(
        early: Value,
        pre: Value,
        steps: impl FnOnce(&Path) -> Value,
        env: Vec<(&'static str, &'static str)>,
    ) -> (TempBase, ClaudeEngine, PathBuf, PathBuf) {
        use std::os::unix::fs::DirBuilderExt;
        use std::sync::atomic::AtomicUsize;
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("aw-folder-engine-{}-c{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let folder = base.join("project");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(base.join("outside")).unwrap();
        let data = base.join("data");
        std::fs::DirBuilder::new().mode(0o700).create(&data).unwrap();
        let log = base.join("answers.jsonl");
        let (early, pre, steps) = (early.to_string(), pre.to_string(), steps(&folder).to_string());
        let (spawn_log, spawn_folder) = (log.clone(), folder.clone());
        let spawner: TestSpawnFn = Arc::new(move |_data, _account, model, id, _resume, _effort| {
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-claude-commands.py");
            let mut cmd = Command::new("/usr/bin/python3");
            cmd.arg(fixture)
                .env("FAKE_CWD", &spawn_folder)
                .env("FAKE_SESSION_ID", id)
                .env("FAKE_MODEL", model)
                .env("FAKE_LOG", &spawn_log)
                .env("FAKE_EARLY", &early)
                .env("FAKE_PRE", &pre)
                .env("FAKE_STEPS", &steps)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .process_group(0);
            for (k, v) in &env {
                cmd.env(k, v);
            }
            Ok((cmd.spawn().unwrap(), spawn_folder.clone()))
        });
        let engine = ClaudeEngine::with_test_spawner(data, "test".into(), Duration::from_secs(60), spawner);
        engine.set_test_deny(vec![folder.join(".private")]);
        (TempBase(base), engine, folder, log)
    }

    fn commands_engine(steps: impl FnOnce(&Path) -> Value) -> (TempBase, ClaudeEngine, PathBuf, PathBuf) {
        commands_engine_with(json!([]), json!([]), steps, vec![])
    }

    fn commands_session(engine: &ClaudeEngine, folder: &Path, on: bool) -> Arc<ClaudeSession> {
        let session = engine.open_lazy_session(COMMANDS_CHAT, "claude-haiku-5-5", Some(folder), Arc::default(), None, false).unwrap();
        if on {
            session.set_commands(true);
        }
        session
    }

    fn commands_done(engine: &ClaudeEngine, session: &Arc<ClaudeSession>, folder: &Path) {
        session.close();
        engine.close();
        let _ = std::fs::remove_dir_all(folder.parent().unwrap());
    }

    /// The host's `initialize` request and then every reply of the app, in order
    fn commands_log(log: &Path) -> (Value, Vec<Value>) {
        let mut all = answers(log);
        let init = all.remove(0);
        (init["initialize"].clone(), all)
    }

    fn rpc(id: u64, method: &str, params: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
    }

    fn run_call(id: u64, arguments: Value) -> Value {
        rpc(id, "tools/call", json!({"name": "run_command", "arguments": arguments}))
    }

    /// The `can_use_tool` request of the tool and the `tools/call` that stands on it (the id comes with the request)
    fn ask_run(arguments: Value, use_id: impl Into<Value>) -> Value {
        json!(["ask", "mcp__thoth__run_command", arguments, use_id.into()])
    }

    fn call_run(call_id: u64, arguments: Value, use_id: &str) -> Value {
        json!(["mcp", run_call(call_id, arguments), {"tool_use_id": use_id}])
    }

    fn mcp_reply(answer: &Value) -> &Value {
        &answer["response"]["response"]["mcp_response"]
    }

    /// The text and `isError` of a `tools/call` answer
    fn call_text(answer: &Value) -> (&str, bool) {
        let result = &mcp_reply(answer)["result"];
        (result["content"][0]["text"].as_str().unwrap(), result["isError"].as_bool().unwrap())
    }

    #[test]
    fn a_chat_has_no_commands_until_its_mode_is_turned_on() {
        let (_base, engine, folder, log) = commands_engine_with(json!([]), json!([["mcp", rpc(0, "initialize", json!({})), {}, null]]), |_| json!([]), vec![]);
        let session = commands_session(&engine, &folder, false);
        // nothing was asked for, so an MCP message is not a message of the CLI this chat speaks with
        assert!(ask_folder(&session, "hi").is_err());
        let (init, answers) = commands_log(&log);
        assert_eq!(init, json!({"type": "control_request", "request_id": "init", "request": {"subtype": "initialize"}}));
        assert!(answers.is_empty(), "{answers:?}");
        commands_done(&engine, &session, &folder);
    }

    #[test]
    fn the_server_thoth_answers_the_handshake_and_refuses_everything_else_without_running_a_command() {
        let early = json!([
            ["mcp", rpc(0, "initialize", json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "claude-code"}})), {}, null],
            ["mcp", {"jsonrpc": "2.0", "method": "notifications/initialized"}, {}, null],
            ["mcp", rpc(1, "tools/list", json!({})), {}, null],
        ]);
        let huge = json!({"type": "control_request", "request_id": "raw-huge", "request": {"subtype": "mcp_message", "server_name": "thoth",
            "message": {"jsonrpc": "2.0", "id": 1, "method": "tools/list", "pad": "x".repeat(70_000)}}})
        .to_string();
        let twice = r#"{"type":"control_request","request_id":"raw-twice","request":{"subtype":"mcp_message","server_name":"thoth","message":{"jsonrpc":"2.0","id":1,"id":2,"method":"tools/list"}}}"#;
        let steps = json!([
            ["mcp", rpc(2, "resources/list", json!({})), {}, null],
            ["mcp", rpc(3, "tools/list", json!({})), {}, "other"],
            ["rawmcp", huge],
            ["rawmcp", twice],
            ["mcp", rpc(4, "tools/call", json!({"name": "Bash", "arguments": {"command": "touch NOPE"}})), {}, null],
            ["mcp", rpc(5, "tools/call", json!({"name": "run_command", "arguments": {"command": "touch NOPE"}})), {}, null],
        ]);
        let (_base, engine, folder, log) = commands_engine_with(json!([]), early, |_| steps, vec![]);
        let session = commands_session(&engine, &folder, true);
        assert_eq!(ask_folder(&session, "hi").unwrap(), ["commands:hi"]);
        let (init, answers) = commands_log(&log);
        assert_eq!(init["request"], json!({"subtype": "initialize", "sdkMcpServers": ["thoth"]}));
        assert_eq!(answers.len(), 9, "{answers:?}");
        assert_eq!(mcp_reply(&answers[0])["id"], 0);
        assert_eq!(mcp_reply(&answers[0])["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(mcp_reply(&answers[0])["result"]["capabilities"], json!({"tools": {}}), "tools and nothing else");
        assert_eq!(mcp_reply(&answers[1])["result"], json!({}));
        let tools = &mcp_reply(&answers[2])["result"]["tools"];
        assert_eq!(tools.as_array().unwrap().len(), 1);
        assert_eq!(tools[0]["name"], "run_command");
        assert_eq!(tools[0]["inputSchema"]["additionalProperties"], false);
        assert_eq!(mcp_reply(&answers[3])["error"]["code"], -32601, "another method");
        for (n, why) in [(4, "another server"), (5, "a message too large"), (6, "a key twice")] {
            assert_eq!(answers[n]["response"]["subtype"], "error", "{why}: {:?}", answers[n]);
        }
        assert_eq!(answers[4]["response"]["error"], "no such server");
        assert_eq!(answers[5]["response"]["request_id"], "raw-huge");
        assert_eq!(answers[6]["response"]["request_id"], "raw-twice");
        assert_eq!(mcp_reply(&answers[7])["error"]["code"], -32602, "another tool");
        // a call nothing allowed is told that it was not run, and nothing ran
        assert_eq!(call_text(&answers[8]), ("not run: no allowed request matches this call", true));
        assert!(!folder.join("NOPE").exists());
        commands_done(&engine, &session, &folder);
    }

    #[test]
    fn the_judge_allows_the_tool_only_for_a_checked_call_in_the_folder_and_only_once() {
        let long = "a".repeat(16 * 1024);
        let too_long = "a".repeat(16 * 1024 + 1);
        let sub_abs = std::cell::RefCell::new(String::new());
        let (_base, engine, folder, log) = commands_engine(|f| {
            std::fs::create_dir_all(f.join("sub")).unwrap();
            std::fs::write(f.join("file.txt"), "x").unwrap();
            std::os::unix::fs::symlink(f.parent().unwrap().join("outside"), f.join("out")).unwrap();
            *sub_abs.borrow_mut() = f.join("sub").to_string_lossy().into_owned();
            json!([
                ask_run(json!({"command": "echo hi"}), "tu-a"),                                  // 0 allow
                ask_run(json!({"command": "pwd", "cwd": "sub"}), "tu-b"),                        // 1 allow: a folder inside
                ask_run(json!({"command": "pwd", "cwd": f.join("sub")}), "tu-c"),                // 2 allow: its full path
                ask_run(json!({"command": long}), "tu-d"),                                       // 3 allow: the longest command
                ask_run(json!({"command": "ls", "timeout_s": 600}), "tu-e"),                     // 4 allow: the longest time
                ask_run(json!({"command": "ls", "cwd": "/etc"}), "tu-f"),                        // 5 outside
                ask_run(json!({"command": "ls", "cwd": "../"}), "tu-g"),                         // 6 outside
                ask_run(json!({"command": "ls", "cwd": "missing"}), "tu-h"),                     // 7 not there
                ask_run(json!({"command": "ls", "cwd": "file.txt"}), "tu-i"),                    // 8 a file
                ask_run(json!({"command": "ls", "cwd": "out"}), "tu-j"),                         // 9 a link out
                ask_run(json!({"command": "ls", "cwd": ".private"}), "tu-k"),                    // 10 protected
                json!(["ask", "mcp__thoth__other", {"command": "ls"}, "tu-l"]),                  // 11 another tool of thoth
                json!(["ask", "mcp__other__run_command", {"command": "ls"}, "tu-m"]),           // 12 another server
                json!(["ask", "Bash", {"command": "ls"}, "tu-n"]),                               // 13 a shell
                ask_run(json!({"command": "echo again"}), "tu-a"),                               // 14 the id again
                ask_run(json!({"command": "echo none"}), Value::Null),                           // 15 no id
                ask_run(json!({"command": "echo twice"}), Value::String("dup".into())),          // 16 a key twice
                ask_run(json!({"command": "ls", "host": "example.com"}), "tu-o"),               // 17 a field more
                ask_run(json!({"command": ""}), "tu-p"),                                         // 18 empty
                ask_run(json!({"command": "ls", "timeout_s": 601}), "tu-q"),                     // 19 too long a time
                ask_run(json!({"command": "ls", "timeout_s": 0}), "tu-r"),                       // 20 no time
                ask_run(json!({"command": 5}), "tu-s"),                                          // 21 not text
                ask_run(json!({"command": too_long}), "tu-t"),                                   // 22 too long
                ask_run(json!({"cwd": "sub"}), "tu-u"),                                          // 23 no command
            ])
        });
        let session = commands_session(&engine, &folder, true);
        assert_eq!(ask_folder(&session, "hi").unwrap(), ["commands:hi"]);
        let (_, answers) = commands_log(&log);
        assert_eq!(answers.len(), 24);
        let got = behaviors(&answers);
        for n in 0..24 {
            assert_eq!(got[n], if n < 5 { "allow" } else { "deny" }, "request {n}: {:?}", answers[n]);
            assert_eq!(answers[n]["response"]["request_id"], format!("req-{}", n + 1));
        }
        for n in 0..5 {
            assert_eq!(answers[n]["response"]["response"], json!({"behavior": "allow"}), "an allow carries nothing else");
        }
        let message = |n: usize| answers[n]["response"]["response"]["message"].as_str().unwrap().to_owned();
        for n in 5..11 {
            assert_eq!(message(n), "This command's folder is outside the chat's folder.", "request {n}");
        }
        for n in 11..14 {
            assert_eq!(message(n), "This tool is not allowed in a folder chat.", "request {n}");
        }
        assert_eq!(message(14), "This request was already answered.");
        for n in [15, 16, 17, 18, 19, 20, 21, 22, 23] {
            assert_eq!(message(n), "This request cannot be used.", "request {n}");
        }
        commands_done(&engine, &session, &folder);
    }

    #[test]
    fn at_most_sixteen_allowed_commands_wait_for_their_call() {
        let (_base, engine, folder, log) = commands_engine(|_| {
            Value::Array((1..=17).map(|n| ask_run(json!({"command": format!("echo {n}")}), format!("tu-{n}"))).collect())
        });
        let session = commands_session(&engine, &folder, true);
        assert_eq!(ask_folder(&session, "hi").unwrap(), ["commands:hi"]);
        let (_, answers) = commands_log(&log);
        let got = behaviors(&answers);
        assert!(got[..16].iter().all(|b| *b == "allow") && got[16] == "deny", "{got:?}");
        assert_eq!(answers[16]["response"]["response"]["message"], "Too many commands are waiting.");
        commands_done(&engine, &session, &folder);
    }

    #[test]
    fn a_call_that_no_allow_stands_behind_is_answered_as_not_run() {
        let early = json!([call_run(1, json!({"command": "touch NOPE-0"}), "tu-0")]);
        let steps = json!([
            // the arguments changed after the allow: refused, and the allow is gone with it
            ask_run(json!({"command": "touch NOPE-1"}), "tu-1"),
            call_run(10, json!({"command": "touch NOPE-2"}), "tu-1"),
            call_run(11, json!({"command": "touch NOPE-1"}), "tu-1"),
            // an id nothing allowed, and a call without an id and with no allow
            call_run(12, json!({"command": "touch NOPE-3"}), "tu-9"),
            ["mcp", run_call(13, json!({"command": "touch NOPE-3"})), {}, null],
            // the cwd of the call is not the cwd allowed
            ask_run(json!({"command": "touch NOPE-4"}), "tu-2"),
            call_run(14, json!({"command": "touch NOPE-4", "cwd": "."}), "tu-2"),
            // two allows alike: a call without an id is ambiguous, and the ids still stand
            ask_run(json!({"command": "touch NOPE-5"}), "tu-3"),
            ask_run(json!({"command": "touch NOPE-5"}), "tu-4"),
            ["mcp", run_call(15, json!({"command": "touch NOPE-5"})), {}, null],
            // an id that the request and the message tell differently, and a field more
            ["mcp", rpc(16, "tools/call", json!({"name": "run_command", "arguments": {"command": "touch NOPE-5"}, "_meta": {"claudecode/toolUseId": "tu-3"}})), {"tool_use_id": "tu-4"}, null],
            call_run(17, json!({"command": "touch NOPE-5", "extra": 1}), "tu-3"),
            // a key twice in the arguments
            ["rawmcp", r#"{"type":"control_request","request_id":"raw-1","request":{"subtype":"mcp_message","server_name":"thoth","tool_use_id":"tu-3","message":{"jsonrpc":"2.0","id":18,"method":"tools/call","params":{"name":"run_command","arguments":{"command":"touch NOPE-6","command":"touch NOPE-5"}}}}}"#],
        ]);
        let (_base, engine, folder, log) = commands_engine_with(json!([]), early, |_| steps, vec![]);
        let session = commands_session(&engine, &folder, true);
        assert_eq!(ask_folder(&session, "hi").unwrap(), ["commands:hi"]);
        let (_, answers) = commands_log(&log);
        assert_eq!(answers.len(), 14, "{answers:?}");
        let refused = |n: usize, why: &str| assert_eq!(call_text(&answers[n]), (format!("not run: {why}").as_str(), true), "answer {n}");
        refused(0, "no command can run now");
        assert_eq!(behaviors(&[answers[1].clone()]), ["allow"]);
        refused(2, "the arguments are not the ones that were allowed");
        refused(3, "this request was not allowed, or was already used");
        refused(4, "this request was not allowed, or was already used");
        refused(5, "no allowed request matches this call");
        refused(7, "the arguments are not the ones that were allowed");
        assert_eq!(behaviors(&[answers[8].clone(), answers[9].clone()]), ["allow", "allow"]);
        refused(10, "more than one allowed request matches this call");
        assert_eq!(mcp_reply(&answers[11])["error"]["code"], -32602, "two ids that differ");
        assert_eq!(mcp_reply(&answers[12])["error"]["code"], -32602, "a field more");
        assert_eq!(answers[13]["response"]["subtype"], "error", "a key twice");
        let left: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert!(left.is_empty(), "no command ran: {left:?}");
        commands_done(&engine, &session, &folder);
    }

    #[test]
    fn the_gate_cuts_a_chat_with_commands_whose_init_is_not_the_one_it_asked_for() {
        for (why, env) in [
            ("the tool is not there", vec![("FAKE_INIT_TOOLS", r#"["Read","Edit","Write","Glob","Grep"]"#)]),
            ("a shell is there", vec![("FAKE_INIT_TOOLS", r#"["Read","Edit","Write","Glob","Grep","mcp__thoth__run_command","Bash"]"#)]),
            ("no server", vec![("FAKE_INIT_SERVERS", "[]")]),
            ("another server", vec![("FAKE_INIT_SERVERS", r#"[{"name":"thoth","status":"connected","source":"stdio"}]"#)]),
            ("not connected", vec![("FAKE_INIT_SERVERS", r#"[{"name":"thoth","status":"failed","source":"sdk"}]"#)]),
            ("another mode", vec![("FAKE_PERMISSION_MODE", "acceptEdits")]),
            ("a plugin", vec![("FAKE_INIT_EXTRA", r#"{"plugins":[{"name":"x"}]}"#)]),
        ] {
            let (_base, engine, folder, _log) = commands_engine_with(json!([]), json!([]), |_| json!([]), env);
            let session = commands_session(&engine, &folder, true);
            assert!(ask_folder(&session, "hi").is_err(), "{why}");
            commands_done(&engine, &session, &folder);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_allowed_call_runs_once_in_the_folder_and_its_result_goes_back_to_claude() {
        let (_base, engine, folder, log) = commands_engine(|f| {
            std::fs::create_dir_all(f.join("sub")).unwrap();
            json!([
                ask_run(json!({"command": "echo hi"}), "tu-1"),
                call_run(1, json!({"command": "echo hi"}), "tu-1"),
                ask_run(json!({"command": "echo oops; exit 3"}), "tu-2"),
                call_run(2, json!({"command": "echo oops; exit 3"}), "tu-2"),
                ask_run(json!({"command": "pwd", "cwd": "sub"}), "tu-3"),
                call_run(3, json!({"command": "pwd", "cwd": "sub"}), "tu-3"),
                ask_run(json!({"command": "echo x >> count.txt"}), "tu-4"),
                call_run(4, json!({"command": "echo x >> count.txt"}), "tu-4"),
                call_run(5, json!({"command": "echo x >> count.txt"}), "tu-4"),
            ])
        });
        let session = commands_session(&engine, &folder, true);
        assert_eq!(ask_folder(&session, "hi").unwrap(), ["commands:hi"]);
        let (_, answers) = commands_log(&log);
        assert_eq!(call_text(&answers[1]), ("hi\nexit 0", false));
        assert_eq!(call_text(&answers[3]), ("oops\nexit 3", true));
        let sub = format!("{}\nexit 0", folder.join("sub").display());
        assert_eq!(call_text(&answers[5]), (sub.as_str(), false));
        assert_eq!(call_text(&answers[8]), ("not run: this request was not allowed, or was already used", true));
        assert_eq!(std::fs::read_to_string(folder.join("count.txt")).unwrap(), "x\n", "one allow, one run");
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_swapped_for_a_link_after_the_allow_is_not_used() {
        let (_base, engine, folder, log) = commands_engine(|f| {
            std::fs::create_dir_all(f.join("swap")).unwrap();
            json!([
                ask_run(json!({"command": "touch pwned", "cwd": "swap"}), "tu-1"),
                ["link", f.join("swap"), f.parent().unwrap().join("outside")],
                call_run(1, json!({"command": "touch pwned", "cwd": "swap"}), "tu-1"),
            ])
        });
        let session = commands_session(&engine, &folder, true);
        assert_eq!(ask_folder(&session, "hi").unwrap(), ["commands:hi"]);
        let (_, answers) = commands_log(&log);
        assert_eq!(call_text(&answers[1]), ("not run: the working folder is not inside the chat's folder", true));
        assert!(!folder.parent().unwrap().join("outside/pwned").exists());
        commands_done(&engine, &session, &folder);
    }

    /// Waits until the command wrote its process id, then reads it
    #[cfg(target_os = "macos")]
    fn running_pid(folder: &Path) -> libc::pid_t {
        let file = folder.join("pid.txt");
        for _ in 0..200 {
            if let Some(pid) = std::fs::read_to_string(&file).ok().and_then(|t| t.trim().parse().ok()) {
                return pid;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the command never started");
    }

    #[cfg(target_os = "macos")]
    fn gone(pid: libc::pid_t) -> bool {
        for _ in 0..60 {
            if unsafe { libc::kill(pid, 0) } != 0 {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    #[cfg(target_os = "macos")]
    const LONG: &str = "echo $$ > pid.txt; exec sleep 30";

    #[cfg(target_os = "macos")]
    #[test]
    fn stop_ends_a_running_command_and_the_turn() {
        let (_base, engine, folder, log) = commands_engine(|_| {
            json!([ask_run(json!({"command": LONG}), "tu-1"), call_run(1, json!({"command": LONG}), "tu-1"), ["interrupt"]])
        });
        let session = commands_session(&engine, &folder, true);
        let (stopper, watched) = (Arc::clone(&session), folder.clone());
        let thread = std::thread::spawn(move || {
            let pid = running_pid(&watched);
            stopper.stopped.store(true, Ordering::SeqCst);
            pid
        });
        let began = Instant::now();
        assert_eq!(ask_folder(&session, "hi").err(), Some(CodexError::Stopped));
        assert!(began.elapsed() < Duration::from_secs(20), "the stop did not wait for the command");
        assert!(gone(thread.join().unwrap()), "the command's process is gone");
        let (_, answers) = commands_log(&log);
        assert_eq!(call_text(&answers[1]).1, true);
        assert!(call_text(&answers[1]).0.contains("stopped: by the owner"), "{:?}", answers[1]);
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn closing_the_chat_ends_a_running_command() {
        let (_base, engine, folder, _log) = commands_engine(|_| json!([ask_run(json!({"command": LONG}), "tu-1"), call_run(1, json!({"command": LONG}), "tu-1")]));
        let session = commands_session(&engine, &folder, true);
        let asking = Arc::clone(&session);
        let thread = std::thread::spawn(move || ask_folder(&asking, "hi"));
        let pid = running_pid(&folder);
        session.close();
        assert!(gone(pid), "the command's process is gone");
        assert!(thread.join().unwrap().is_err());
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_turns_clock_stands_still_while_a_command_runs() {
        // the turn of `ask_folder` ends after 10 s: a command of 11 s must not be cut by it
        let slow = "sleep 11; echo late";
        let (_base, engine, folder, log) = commands_engine(|_| json!([ask_run(json!({"command": slow}), "tu-1"), call_run(1, json!({"command": slow}), "tu-1")]));
        let session = commands_session(&engine, &folder, true);
        assert_eq!(ask_folder(&session, "hi").unwrap(), ["commands:hi"]);
        let (_, answers) = commands_log(&log);
        assert_eq!(call_text(&answers[1]), ("late\nexit 0", false));
        commands_done(&engine, &session, &folder);
    }

    /// What a turn told the screen of its commands, in order
    fn ask_rows(session: &Arc<ClaudeSession>, text: &str) -> (Result<Vec<String>, CodexError>, Vec<crate::workspace::Activity>) {
        let mut rows = Vec::new();
        let result = ask_folder_with(session, text, &mut |event| {
            if let Event::Activity(row) = event {
                rows.push(row);
            }
        });
        (result, rows)
    }

    #[cfg(target_os = "macos")]
    fn pieces(rows: &[crate::workspace::Activity]) -> String {
        rows.iter().filter(|r| r.phase == "output").map(|r| r.detail["delta"].as_str().unwrap()).collect()
    }

    fn turns_env(turns: Value) -> Vec<(&'static str, &'static str)> {
        vec![("FAKE_TURNS", Box::leak(turns.to_string().into_boxed_str()))]
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_running_command_is_a_row_with_its_own_text_its_output_as_it_comes_and_its_end() {
        let command = "printf 'one\\n'; sleep 0.4; printf 'tw\\303\\251\\n'; exit 3";
        let (_base, engine, folder, log) = commands_engine(|_| json!([ask_run(json!({"command": command}), "tu-1"), call_run(1, json!({"command": command}), "tu-1")]));
        let session = commands_session(&engine, &folder, true);
        let (result, rows) = ask_rows(&session, "hi");
        assert_eq!(result.unwrap(), ["commands:hi"]);
        assert!(rows.iter().all(|r| r.item == "tu-1" && r.kind == "command"), "{rows:?}");
        let first = &rows[0];
        assert_eq!((first.phase, first.status.as_deref()), ("started", Some("inProgress")));
        assert_eq!(first.detail["command"], command, "the command itself");
        assert_eq!(first.detail["cwd"], folder.to_string_lossy().as_ref());
        assert_eq!(rows.iter().filter(|r| r.phase == "started").count(), 1);
        assert_eq!(pieces(&rows), "one\ntwé\n");
        assert!(rows.iter().filter(|r| r.phase == "output").count() >= 2, "the output came in more than one piece: {rows:?}");
        let last = rows.last().unwrap();
        assert_eq!((last.phase, last.status.as_deref()), ("completed", Some("completed")));
        assert_eq!(last.detail["exitCode"], 3);
        assert!(last.detail["durationMs"].as_u64().unwrap() >= 350, "{last:?}");
        assert_eq!(last.detail["output"], "one\ntwé\n");
        assert_eq!(rows.iter().filter(|r| r.phase == "completed").count(), 1);
        let (_, answers) = commands_log(&log);
        assert_eq!(call_text(&answers[1]), ("one\ntwé\nexit 3", true));
        commands_done(&engine, &session, &folder);
    }

    #[test]
    fn a_command_that_thoth_refuses_is_a_declined_row_and_a_request_that_is_no_command_is_none() {
        let (_base, engine, folder, _log) = commands_engine(|_| {
            json!([
                ask_run(json!({"command": "ls", "cwd": "/etc"}), "tu-1"),                // outside the folder
                ask_run(json!({"command": "ls -la", "timeout_s": 601}), "tu-2"),         // arguments that do not fit
                ask_run(json!({"command": "ls", "cwd": "../"}), "tu-3"),                 // outside again
                ask_run(json!({"command": "echo again"}), "tu-1"),                       // an id used before: no row
                ask_run(json!({"command": 5}), "tu-4"),                                  // not text: nothing to show
                ask_run(json!({"command": ""}), "tu-5"),                                 // empty: nothing to show
                ask_run(json!({"command": "echo none"}), Value::Null),                   // no id: no row
                json!(["ask", "Bash", {"command": "ls"}, "tu-6"]),                       // a shell of Claude's own: not this
                ask_run(json!({"command": "echo ok"}), "tu-7"),                          // allowed: no row until it runs
            ])
        });
        let session = commands_session(&engine, &folder, true);
        let (result, rows) = ask_rows(&session, "hi");
        assert_eq!(result.unwrap(), ["commands:hi"]);
        let got: Vec<_> = rows.iter().map(|r| (r.item.as_str(), r.phase, r.status.as_deref(), r.detail["command"].as_str().unwrap(), r.detail["cwd"].as_str().unwrap())).collect();
        assert_eq!(
            got,
            [
                ("tu-1", "completed", Some("declined"), "ls", "/etc"),
                ("tu-2", "completed", Some("declined"), "ls -la", ""),
                ("tu-3", "completed", Some("declined"), "ls", "../"),
            ]
        );
        assert!(rows.iter().all(|r| r.kind == "command" && r.detail["why"] == "command"));
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_swapped_for_a_link_after_the_allow_is_a_declined_row_and_nothing_runs() {
        let (_base, engine, folder, _log) = commands_engine(|f| {
            std::fs::create_dir_all(f.join("swap")).unwrap();
            json!([
                ask_run(json!({"command": "touch pwned", "cwd": "swap"}), "tu-1"),
                ["link", f.join("swap"), f.parent().unwrap().join("outside")],
                call_run(1, json!({"command": "touch pwned", "cwd": "swap"}), "tu-1"),
            ])
        });
        let session = commands_session(&engine, &folder, true);
        let (result, rows) = ask_rows(&session, "hi");
        assert_eq!(result.unwrap(), ["commands:hi"]);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!((rows[0].item.as_str(), rows[0].phase, rows[0].status.as_deref(), &rows[0].detail["why"]), ("tu-1", "completed", Some("declined"), &json!("command")));
        assert_eq!(rows[0].detail["command"], "touch pwned");
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn stop_ends_the_row_of_a_running_command_as_failed_with_no_exit_even_after_the_stop() {
        let (_base, engine, folder, _log) = commands_engine(|_| {
            json!([ask_run(json!({"command": LONG}), "tu-1"), call_run(1, json!({"command": LONG}), "tu-1"), ["interrupt"]])
        });
        let session = commands_session(&engine, &folder, true);
        let (stopper, watched) = (Arc::clone(&session), folder.clone());
        let thread = std::thread::spawn(move || {
            let pid = running_pid(&watched);
            stopper.stopped.store(true, Ordering::SeqCst);
            pid
        });
        let (result, rows) = ask_rows(&session, "hi");
        assert_eq!(result.err(), Some(CodexError::Stopped));
        assert!(gone(thread.join().unwrap()));
        let phases: Vec<_> = rows.iter().map(|r| (r.phase, r.status.as_deref())).collect();
        assert_eq!(phases.first(), Some(&("started", Some("inProgress"))));
        assert_eq!(phases.last(), Some(&("completed", Some("failed"))), "the row is told its end after the stop: {phases:?}");
        assert_eq!(rows.last().unwrap().detail["exitCode"], Value::Null);
        commands_done(&engine, &session, &folder);
    }

    /// Tester's survivor Q8 on #232: the pieces of output that go to the screen stop at `MAX_STREAMED`; the end of the row
    /// still brings the output (cut), and Claude gets it too
    #[cfg(target_os = "macos")]
    #[test]
    fn the_pieces_of_a_long_output_stop_at_the_cap_and_the_end_of_the_row_has_the_cut_output() {
        let command = "head -c 2000000 /dev/zero | tr '\\0' 'a'";
        let (_base, engine, folder, log) = commands_engine(|_| json!([ask_run(json!({"command": command}), "tu-1"), call_run(1, json!({"command": command}), "tu-1")]));
        let session = commands_session(&engine, &folder, true);
        let (result, rows) = ask_rows(&session, "hi");
        assert_eq!(result.unwrap(), ["commands:hi"]);
        let streamed = pieces(&rows).len();
        // a read of the pipe is 64 KiB at most, so the last piece may go past the cap by that much
        assert!((mcp::MAX_STREAMED..=mcp::MAX_STREAMED + 64 * 1024).contains(&streamed), "{streamed} bytes streamed");
        let last = rows.last().unwrap();
        assert_eq!((last.phase, last.status.as_deref()), ("completed", Some("completed")));
        assert_eq!(last.detail["exitCode"], 0);
        let shown = last.detail["output"].as_str().unwrap().len();
        assert!(shown > 0 && shown < mcp::MAX_STREAMED, "the end of the row has the cut output: {shown} bytes");
        let (_, answers) = commands_log(&log);
        assert!(call_text(&answers[1]).0.len() < mcp::MAX_STREAMED, "Claude gets the cut output too");
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_command_that_runs_past_its_time_is_a_failed_row_with_no_exit() {
        let (_base, engine, folder, log) = commands_engine(|_| {
            json!([ask_run(json!({"command": "echo start; sleep 30", "timeout_s": 1}), "tu-1"), call_run(1, json!({"command": "echo start; sleep 30", "timeout_s": 1}), "tu-1")])
        });
        let session = commands_session(&engine, &folder, true);
        let (result, rows) = ask_rows(&session, "hi");
        assert_eq!(result.unwrap(), ["commands:hi"]);
        let last = rows.last().unwrap();
        assert_eq!((last.phase, last.status.as_deref()), ("completed", Some("failed")));
        assert_eq!(last.detail["exitCode"], Value::Null);
        assert!(last.detail["durationMs"].as_u64().unwrap() >= 900, "{last:?}");
        assert_eq!(last.detail["output"], "start\n");
        let (_, answers) = commands_log(&log);
        assert!(call_text(&answers[1]).0.contains("stopped: timeout after 1 s"), "{answers:?}");
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_commands_of_one_turn_have_a_total_time_and_a_new_turn_has_it_whole_again() {
        let (a, b, c) = ("echo first; sleep 30", "touch second", "echo third");
        let turns = json!([
            [ask_run(json!({"command": a}), "tu-1"), call_run(1, json!({"command": a}), "tu-1"), ask_run(json!({"command": b}), "tu-2"), call_run(2, json!({"command": b}), "tu-2")],
            [ask_run(json!({"command": c}), "tu-3"), call_run(3, json!({"command": c}), "tu-3")],
        ]);
        let (_base, engine, folder, log) = commands_engine_with(json!([]), json!([]), |_| json!([]), turns_env(turns));
        let session = commands_session(&engine, &folder, true);
        session.budget_ms.store(1000, Ordering::SeqCst);
        let (result, rows) = ask_rows(&session, "one");
        assert_eq!(result.unwrap(), ["commands:one"]);
        // the first command has the whole budget as its limit, though it asked for 120 s (Security I1 of #231): Thoth ends it at 1 s
        let first = rows.iter().find(|r| r.item == "tu-1" && r.phase == "completed").unwrap();
        assert_eq!((first.status.as_deref(), &first.detail["exitCode"]), (Some("failed"), &Value::Null));
        assert!(first.detail["durationMs"].as_u64().unwrap() < 5000, "{first:?}");
        // the second is refused, as a row that was not run
        let second: Vec<_> = rows.iter().filter(|r| r.item == "tu-2").collect();
        assert_eq!(second.len(), 1, "{rows:?}");
        assert_eq!((second[0].phase, second[0].status.as_deref(), &second[0].detail["why"]), ("completed", Some("declined"), &json!("command_time")));
        assert!(!folder.join("second").exists());
        let (result, rows) = ask_rows(&session, "two");
        assert_eq!(result.unwrap(), ["commands:two"]);
        assert_eq!(rows.last().unwrap().detail["exitCode"], 0, "the next turn has its time again");
        let (_, answers) = commands_log(&log);
        let first = call_text(&answers[1]);
        assert!(first.0.starts_with("first\n") && first.0.contains("stopped: timeout after 1 s") && first.1, "{first:?}");
        assert_eq!(call_text(&answers[3]), ("not run: this turn has used its time for commands", true));
        assert_eq!(call_text(&answers[5]), ("third\nexit 0", false));
        commands_done(&engine, &session, &folder);
    }

    #[test]
    fn what_was_allowed_in_one_turn_is_not_used_by_a_call_of_the_next() {
        let turns = json!([
            [ask_run(json!({"command": "touch late"}), "tu-1")],
            [call_run(1, json!({"command": "touch late"}), "tu-1")],
        ]);
        let (_base, engine, folder, log) = commands_engine_with(json!([]), json!([]), |_| json!([]), turns_env(turns));
        let session = commands_session(&engine, &folder, true);
        assert_eq!(ask_folder(&session, "one").unwrap(), ["commands:one"]);
        assert_eq!(ask_folder(&session, "two").unwrap(), ["commands:two"]);
        let (_, answers) = commands_log(&log);
        assert_eq!(behaviors(&answers[..1]), ["allow"]);
        assert_eq!(call_text(&answers[1]), ("not run: this request was not allowed, or was already used", true));
        assert!(!folder.join("late").exists());
        commands_done(&engine, &session, &folder);
    }

    #[test]
    fn a_call_that_comes_while_a_stop_is_going_on_is_not_run() {
        let (_base, engine, folder, log) = commands_engine(|_| {
            json!([ask_run(json!({"command": "touch late"}), "tu-1"), ["interrupt", [call_run(1, json!({"command": "touch late"}), "tu-1")]]])
        });
        let session = commands_session(&engine, &folder, true);
        let stopper = Arc::clone(&session);
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            stopper.stopped.store(true, Ordering::SeqCst);
        });
        assert_eq!(ask_folder(&session, "hi").err(), Some(CodexError::Stopped));
        thread.join().unwrap();
        let (_, answers) = commands_log(&log);
        let call = answers.iter().find(|a| a["response"]["response"]["mcp_response"].is_object()).unwrap();
        assert_eq!(call_text(call), ("not run: no command can run now", true));
        assert!(!folder.join("late").exists());
        commands_done(&engine, &session, &folder);
    }

    /// S25: a compaction in a Claude turn reaches the chat as an event with the context before it, and the turn goes on to its result
    #[test]
    fn a_compaction_in_a_claude_turn_is_an_event_with_its_pre_tokens() {
        let session = fake_session("compact-auto", Duration::from_secs(30));
        let turn1 = session.turns.begin(1, Duration::from_secs(3)).unwrap();
        session.run_with_hooks(&turn1, "first", |_| Ok(()), |_| Ok(()), &mut |_| {}).unwrap();
        drop(turn1);
        let turn2 = session.turns.begin(2, Duration::from_secs(3)).unwrap();
        let mut seen = Vec::new();
        let done = session.run_with_hooks(&turn2, "long", |_| Ok(()), |_| Ok(()), &mut |event| {
            if let Event::Compacted { pre } = event {
                seen.push(pre);
            }
        });
        assert_eq!(done.unwrap(), [""]);
        assert_eq!(seen, [Some(2800)]);
        session.close();
    }

    // ---- S27 PR 1: the owner's servers, with the fake CLI, a fake server (perl) on a fake HOME and data folder, and no real call ----

    const FAKE_TOOLS: [&str; 8] = ["echo", "env", "read", "write", "elicit", "argv", "secret", "ansi"];
    const FAKE_SECRET: &str = "s3cr3t-value-123";

    /// The init the fake CLI gives: the five tools, the server `fake` with its eight tools (and `thoth` with its one), and what the test changes
    fn servers_env(thoth: bool, more_tools: &[&str], more_servers: &[&str], turns: Option<Value>) -> Vec<(&'static str, &'static str)> {
        let leak = |v: Value| -> &'static str { Box::leak(v.to_string().into_boxed_str()) };
        let mut tools: Vec<String> = ["Read", "Edit", "Write", "Glob", "Grep"].map(String::from).to_vec();
        if thoth {
            tools.push("mcp__thoth__run_command".into());
        }
        tools.extend(FAKE_TOOLS.iter().map(|t| format!("mcp__fake__{t}")));
        tools.extend(more_tools.iter().map(|t| (*t).to_owned()));
        let mut servers: Vec<Value> = if thoth { vec![json!({"name": "thoth", "status": "connected", "source": "sdk"})] } else { vec![] };
        servers.extend(["fake"].iter().chain(more_servers).map(|n| json!({"name": n, "status": "connected", "source": "sdk"})));
        let mut env = vec![("FAKE_INIT_TOOLS", leak(json!(tools))), ("FAKE_INIT_SERVERS", leak(json!(servers)))];
        if let Some(turns) = turns {
            env.push(("FAKE_TURNS", leak(turns)));
        }
        env
    }

    /// Writes the fake server, its secret and the owner's list (one more server, `broken`, that cannot start) into the test's data folder
    fn write_servers(folder: &Path) {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let base = folder.parent().unwrap();
        std::fs::create_dir_all(base.join("srv")).unwrap();
        std::fs::write(base.join("srv/server.pl"), servers::FAKE_SERVER).unwrap();
        let data = base.join("data");
        std::fs::DirBuilder::new().mode(0o700).create(data.join("mcp-secrets")).unwrap();
        std::fs::write(data.join("mcp-secrets/fake.json"), json!({"SECRET_TOKEN": FAKE_SECRET}).to_string()).unwrap();
        std::fs::set_permissions(data.join("mcp-secrets/fake.json"), std::fs::Permissions::from_mode(0o600)).unwrap();
        let list = json!({
            "fake": {"command": "/usr/bin/perl", "args": [base.join("srv/server.pl")], "env": ["SECRET_TOKEN"], "files": [base.join("srv")]},
            "broken": {"command": "/usr/bin/true"},
            "shell": {"command": "/bin/sh"},
        });
        std::fs::write(data.join("settings.json"), json!({"version": 1, "mcpServers": list}).to_string()).unwrap();
        std::fs::set_permissions(data.join("settings.json"), std::fs::Permissions::from_mode(0o600)).unwrap();
    }

    fn servers_engine(steps: impl FnOnce(&Path) -> Value, env: Vec<(&'static str, &'static str)>) -> (TempBase, ClaudeEngine, PathBuf, PathBuf) {
        let (base, engine, folder, log) = commands_engine_with(json!([]), json!([]), steps, env);
        write_servers(&folder);
        (base, engine, folder, log)
    }

    fn ask_fake(tool: &str, arguments: Value, use_id: &str) -> Value {
        json!(["ask", format!("mcp__fake__{tool}"), arguments, use_id])
    }

    fn call_fake(call_id: u64, tool: &str, arguments: Value, use_id: &str) -> Value {
        json!(["mcp", rpc(call_id, "tools/call", json!({"name": tool, "arguments": arguments})), {"tool_use_id": use_id}, "fake"])
    }

    /// Runs one turn and answers each card of a call with `answer(n, request)` (n counts from 1); gives the cards, the rows and the result
    fn ask_servers(
        session: &Arc<ClaudeSession>,
        mut answer: impl FnMut(usize, &crate::engine::approval::Request) -> Option<bool>,
    ) -> (Result<Vec<String>, CodexError>, Vec<crate::engine::approval::Request>, Vec<crate::workspace::Activity>) {
        use crate::engine::approval::Answer;
        let (mut cards, mut rows) = (Vec::new(), Vec::new());
        let result = ask_folder_with(session, "hi", &mut |event| match event {
            Event::Request { request, responder, .. } => {
                let said = answer(cards.len() + 1, &request);
                cards.push(request);
                match said {
                    Some(true) => responder.answer(Answer::Yes),
                    Some(false) => responder.answer(Answer::No),
                    None => drop(responder),
                }
            }
            Event::Activity(row) => rows.push(row),
            _ => (),
        });
        (result, cards, rows)
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_server_call_asks_on_every_call_and_a_yes_is_for_exactly_that_call() {
        use crate::engine::approval::Request;
        let (_base, engine, folder, log) = servers_engine(
            |_| {
                json!([
                    ["mcp", rpc(0, "initialize", json!({"protocolVersion": "2025-11-25"})), {}, "fake"],           // 0 the handshake is answered
                    ask_fake("echo", json!({"b": 1, "a": [true]}), "tu-1"),                                       // 1 card 1: yes
                    call_fake(1, "echo", json!({"b": 1, "a": [true]}), "tu-1"),                                    // 2 runs
                    ask_fake("echo", json!({"b": 1, "a": [true]}), "tu-2"),                                       // 3 card 2: the same call again asks again
                    call_fake(2, "echo", json!({"b": 1, "a": [false]}), "tu-2"),                                   // 4 other arguments than the card showed: refused
                    ask_fake("echo", json!({"x": 1}), "tu-3"),                                                    // 5 card 3: no
                    call_fake(3, "echo", json!({"x": 1}), "tu-3"),                                                 // 6 nothing was allowed: refused
                    ask_fake("missing", json!({}), "tu-4"),                                                       // 7 not on the start list: denied, no card
                    call_fake(4, "missing", json!({}), "tu-4"),                                                    // 8 not on the list: an error
                    ask_fake("echo", json!({"y": 1}), "tu-5"),                                                    // 9 card 4: no answer at all
                    ask_fake("read", json!({"path": "/etc/hosts"}), "tu-6"),                                      // 10 card 5: yes, but never called
                    call_fake(5, "read", json!({"path": "/etc/hosts"}), "tu-7"),                                   // 11 another call id: refused
                    ["mcp", rpc(6, "resources/list", json!({})), {}, "fake"],                                      // 12 resources: no
                    ["mcp", rpc(7, "tools/call", json!({"name": "echo", "arguments": {}})), {}, "fake"],           // 13 a call with no id: refused
                    ["mcp", rpc(8, "tools/call", json!({"name": "echo", "arguments": {}})), {"tool_use_id": "tu-1"}, "nope"], // 14 no such server
                ])
            },
            servers_env(false, &[], &[], None),
        );
        let session = commands_session(&engine, &folder, false);
        let raw_args = json!({"b": 1, "a": [true]}).to_string();
        let (result, cards, rows) = ask_servers(&session, |n, _| match n {
            1 | 2 | 5 => Some(true),
            3 => Some(false),
            _ => None,
        });
        assert_eq!(result.unwrap(), ["commands:hi"]);
        // a card for each call and for nothing else: the server and the tool are Rust's names, the arguments are the raw text
        assert_eq!(cards.len(), 5, "{cards:?}");
        assert_eq!(cards[0], Request::Tool { server: Some("fake".into()), tool: Some("echo".into()), arguments: raw_args.clone() });
        assert_eq!(cards[4], Request::Tool { server: Some("fake".into()), tool: Some("read".into()), arguments: json!({"path": "/etc/hosts"}).to_string() });
        let (init, answers) = commands_log(&log);
        assert_eq!(init["request"]["sdkMcpServers"], json!(["fake"]), "only the server that started, and no thoth with commands off");
        assert_eq!(answers.len(), 15);
        let behavior = |i: usize| answers[i]["response"]["response"]["behavior"].as_str().unwrap();
        // the yes is a bare allow: nothing else in it (no `updatedPermissions`, no rule that outlives the call)
        assert_eq!(answers[1]["response"]["response"], json!({"behavior": "allow"}));
        assert_eq!(answers[3]["response"]["response"], json!({"behavior": "allow"}));
        assert_eq!((behavior(5), behavior(7), behavior(9)), ("deny", "deny", "deny"), "no, a tool not on the list, and no answer");
        assert_eq!(answers[9]["response"]["response"]["interrupt"], Value::Null, "an owner's no is not a Stop");
        assert_eq!(behavior(10), "allow");
        assert!(answers.iter().all(|a| a["response"]["response"].get("updatedPermissions").is_none() && !a.to_string().contains("updatedPermissions")));
        // the handshake, then the one call that ran
        assert_eq!(mcp_reply(&answers[0])["result"]["protocolVersion"], "2025-11-25");
        let (echoed, is_error) = call_text(&answers[2]);
        assert!(!is_error && echoed.lines().next() == Some(raw_args.as_str()), "{echoed}");
        // each other call is "not run" and says so; the server saw none of them
        for i in [4, 6, 11, 13] {
            let (text, is_error) = call_text(&answers[i]);
            assert!(is_error && text.starts_with("not run: "), "{i}: {text}");
        }
        assert!(call_text(&answers[4]).0.contains("not the one that was allowed"), "{:?}", answers[4]);
        assert_eq!(mcp_reply(&answers[8])["error"]["code"], -32602);
        assert_eq!(mcp_reply(&answers[12])["error"]["code"], -32601);
        assert_eq!(answers[14]["response"]["subtype"], "error", "a server that is not on the list is refused");
        // the screen: a row for the call that ran (started, then completed), and a declined row for each call that was not run
        let of = |item: &str| rows.iter().filter(|r| r.item == item).map(|r| (r.kind, r.phase, r.status.clone().unwrap())).collect::<Vec<_>>();
        assert_eq!(of("tu-1"), [("mcpToolCall", "started", "inProgress".into()), ("mcpToolCall", "completed", "completed".into())]);
        for (item, count) in [("tu-3", 1), ("tu-5", 1)] {
            assert!(of(item).iter().filter(|r| r.2 == "declined").count() >= count, "{item}: {:?}", of(item));
        }
        assert!(of("tu-4").is_empty(), "a tool that is not on the list has no row: {:?}", of("tu-4"));
        let started = rows.iter().find(|r| r.item == "tu-1" && r.phase == "started").unwrap();
        assert_eq!(started.detail["server"], "fake");
        assert_eq!(started.detail["tool"], "echo");
        assert_eq!(started.detail["arguments"], raw_args.as_str());
        commands_done(&engine, &session, &folder);
    }

    /// S33 (Security L1): the server is used in the first turn, the owner then does `change`, and the second turn of the same
    /// process is refused with no card (so an answer remembered by "Allow for this chat" is not asked for either), unless
    /// `still` says it may go on
    #[cfg(target_os = "macos")]
    fn after_a_change(bot: bool, still: bool, change: impl FnOnce(&admin::McpAdmin, &Path)) {
        let turn = |use_id: &str| json!([ask_fake("echo", json!({}), use_id), call_fake(1, "echo", json!({}), use_id)]);
        let (_base, engine, folder, log) = servers_engine(|_| json!([]), servers_env(false, &[], &[], Some(json!([turn("tu-1"), turn("tu-2")]))));
        let data = folder.parent().unwrap().join("data");
        if bot {
            let bots = crate::bots::Bots::at(&data);
            let id = bots.add(&crate::bots::Bot { name: "Maker".into(), mcp: vec!["fake".into()], ..crate::bots::Bot::default_bot() }).unwrap().id;
            bots.bind(COMMANDS_CHAT, &id).unwrap();
        }
        let settings = Arc::new(crate::settings::Settings::at(&data));
        let admin = admin::McpAdmin::new(settings, data.clone(), Arc::new(|_| true)).with_guard(Duration::ZERO, Duration::ZERO);
        let session = commands_session(&engine, &folder, false);
        let (result, cards, _) = ask_servers(&session, |_, _| Some(true));
        assert_eq!((result.unwrap(), cards.len()), (vec!["commands:hi".to_owned()], 1), "bot {bot}: the first turn");
        change(&admin, &data);
        let (result, cards, rows) = ask_servers(&session, |_, _| Some(true));
        result.unwrap();
        let (_, answers) = commands_log(&log);
        assert_eq!(answers.len(), 4);
        assert!(!call_text(&answers[1]).1, "bot {bot}: the first turn's call ran");
        let said = &answers[2]["response"]["response"];
        if still {
            assert_eq!((cards.len(), said["behavior"].as_str(), call_text(&answers[3]).1), (1, Some("allow"), false), "bot {bot}");
        } else {
            assert!(cards.is_empty(), "bot {bot}: {cards:?}");
            assert_eq!((said["behavior"].as_str(), said["message"].as_str()), (Some("deny"), Some(servers::NOT_ANY_MORE)), "bot {bot}");
            assert!(call_text(&answers[3]).1, "bot {bot}: nothing runs");
            assert_eq!(rows.iter().map(|r| r.status.as_deref()).collect::<Vec<_>>(), [Some("declined")], "bot {bot}");
        }
        commands_done(&engine, &session, &folder);
    }

    /// The same program again, as the owner's screen saves it (`more` is one more argument)
    #[cfg(target_os = "macos")]
    fn save_fake(admin: &admin::McpAdmin, data: &Path, edit: bool, more: &[&str], secret: &str) {
        let base = data.parent().unwrap();
        let mut args = vec![base.join("srv/server.pl").to_string_lossy().into_owned()];
        args.extend(more.iter().map(|a| (*a).to_owned()));
        let env = serde_json::from_value(json!([{"name": "SECRET_TOKEN", "value": secret}])).unwrap();
        let input = admin::SaveInput { name: "fake".into(), edit: edit.then(|| "fake".into()), program: Some("/usr/bin/perl".into()), args: Some(args), env };
        admin.save(input).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn s33_l1_a_server_switched_off_removed_or_changed_is_refused_in_a_chat_that_runs() {
        for bot in [false, true] {
            after_a_change(bot, false, |admin, _| drop(admin.toggle("fake", false).unwrap()));
            after_a_change(bot, false, |admin, _| drop(admin.remove("fake").unwrap()));
            after_a_change(bot, false, |admin, data| {
                // removed and added again, the entry as it was
                let before = crate::settings::Settings::at(data).mcp_servers()["fake"].clone();
                admin.remove("fake").unwrap();
                admin.undo("fake").unwrap();
                assert_eq!(crate::settings::Settings::at(data).mcp_servers()["fake"], before);
            });
            after_a_change(bot, false, |admin, data| {
                admin.remove("fake").unwrap();
                save_fake(admin, data, false, &[], FAKE_SECRET);
            });
            after_a_change(bot, false, |admin, data| save_fake(admin, data, true, &["more"], FAKE_SECRET));
            // I30: only the secret's value is new, so the entry is the same and the save itself must be seen
            after_a_change(bot, false, |admin, data| {
                let before = crate::settings::Settings::at(data).mcp_servers()["fake"].clone();
                save_fake(admin, data, true, &[], "another-secret-value");
                assert_eq!(crate::settings::Settings::at(data).mcp_servers()["fake"], before);
            });
            // by hand in the settings file: no save of the screen's, the entry itself differs
            after_a_change(bot, false, |_, data| {
                let settings = crate::settings::Settings::at(data);
                settings.mcp_edit(|list| { list["fake"]["args"].as_array_mut().unwrap().push(json!("more")); Ok(()) }).unwrap();
            });
            after_a_change(bot, false, |_, data| {
                use std::os::unix::fs::DirBuilderExt;
                std::fs::DirBuilder::new().recursive(true).mode(0o700).create(data.join("bots")).unwrap();
                std::fs::write(data.join("bots/bots.json"), "{").unwrap();
            });
            // switched off and on again: its program was ended, so this chat does not call it again
            after_a_change(bot, false, |admin, _| {
                admin.toggle("fake", false).unwrap();
                admin.toggle("fake", true).unwrap();
            });
        }
        // a bot chat whose own list cannot be read
        after_a_change(true, false, |_, data| std::fs::write(data.join("bots/mcp.json"), "{").unwrap());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn s33_l1_an_allow_given_while_the_server_was_switched_off_runs_nothing() {
        let (_base, engine, folder, log) = servers_engine(|_| json!([ask_fake("echo", json!({}), "tu-1"), call_fake(1, "echo", json!({}), "tu-1")]), servers_env(false, &[], &[], None));
        let settings = crate::settings::Settings::at(&folder.parent().unwrap().join("data"));
        let session = commands_session(&engine, &folder, false);
        let (result, cards, rows) = ask_servers(&session, |_, _| {
            // the card is open
            settings.mcp_edit(|list| { list["fake"]["off"] = json!(true); Ok(()) }).unwrap();
            Some(true)
        });
        result.unwrap();
        assert_eq!(cards.len(), 1);
        let (_, answers) = commands_log(&log);
        assert_eq!(answers[0]["response"]["response"], json!({"behavior": "allow"}));
        let (text, is_error) = call_text(&answers[1]);
        assert!(is_error && text.contains(servers::NOT_ANY_MORE), "{text}");
        assert_eq!(rows.iter().map(|r| r.status.as_deref()).collect::<Vec<_>>(), [Some("declined")]);
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_stop_denies_the_call_that_waits_and_any_call_after_it_with_no_card() {
        use crate::engine::approval::Answer;
        let (_base, engine, folder, log) = servers_engine(
            |_| json!([ask_fake("echo", json!({}), "tu-1"), ["interrupt", [ask_fake("echo", json!({}), "tu-2"), call_fake(1, "echo", json!({}), "tu-2")]]]),
            servers_env(false, &[], &[], None),
        );
        let session = commands_session(&engine, &folder, false);
        let mut cards = 0;
        let mut held = Vec::new();
        let result = ask_folder_with(&session, "hi", &mut |event| {
            if let Event::Request { responder, .. } = event {
                cards += 1;
                session.stopped.store(true, Ordering::SeqCst); // the owner pressed Stop while the card was open
                held.push(responder);
            }
        });
        assert_eq!(result.err(), Some(CodexError::Stopped));
        assert_eq!(cards, 1, "no card after the Stop");
        held.into_iter().for_each(|r| r.answer(Answer::Yes)); // an answer that comes too late allows nothing
        let (_, answers) = commands_log(&log);
        assert_eq!(answers[0]["response"]["response"]["behavior"], "deny");
        assert_eq!(answers[0]["response"]["response"]["interrupt"], true);
        assert_eq!(answers[1]["request"]["subtype"], "interrupt");
        assert_eq!(answers[2]["response"]["response"]["behavior"], "deny");
        assert!(call_text(&answers[3]).1, "the call after the Stop is not run");
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_server_is_run_in_the_sandbox_and_what_it_says_is_text_with_no_secret_in_the_cli_s_view() {
        let (_base, engine, folder, log) = servers_engine(
            |f| {
                let base = f.parent().unwrap();
                let calls = [
                    ("env", json!({})),
                    ("secret", json!({})),
                    ("argv", json!({})),
                    ("ansi", json!({})),
                    ("elicit", json!({})),
                    ("read", json!({"path": base.join("srv/server.pl")})),
                    ("read", json!({"path": base.join("data/mcp-secrets/fake.json")})),
                    ("read", json!({"path": base.join("data/settings.json")})),
                    ("write", json!({"path": base.join("srv/new.txt")})),
                ];
                let mut steps = Vec::new();
                for (i, (tool, args)) in calls.iter().enumerate() {
                    steps.push(ask_fake(tool, args.clone(), &format!("tu-{i}")));
                    steps.push(call_fake(i as u64 + 1, tool, args.clone(), &format!("tu-{i}")));
                }
                Value::Array(steps)
            },
            servers_env(false, &[], &[], None),
        );
        let session = commands_session(&engine, &folder, false);
        let (result, cards, rows) = ask_servers(&session, |_, _| Some(true));
        assert_eq!(result.unwrap(), ["commands:hi"]);
        assert_eq!(cards.len(), 9, "the servers' own questions (elicitation, sampling, roots) opened no card");
        let (init, answers) = commands_log(&log);
        let text = |i: usize| call_text(&answers[i * 2 + 1]).0.lines().next().unwrap_or("").to_owned();
        let names: Vec<String> = text(0).split(',').map(str::to_owned).collect();
        for name in &names {
            assert!(crate::workspace::CORE_ENV.contains(&name.as_str()) || name == "SECRET_TOKEN" || name == "__CF_USER_TEXT_ENCODING", "{name}");
        }
        assert!(names.iter().any(|n| n == "SECRET_TOKEN"));
        assert_eq!(text(1), format!("len:{}", FAKE_SECRET.len()));
        assert!(!text(2).contains(FAKE_SECRET));
        assert_eq!(text(3), "red ok", "plain text: no escape codes");
        assert_eq!(text(4), r#"[{"action":"decline"},{"code":-32601,"message":"method not available"},{"code":-32601,"message":"method not available"}]"#);
        assert!(text(5).starts_with("ok:"), "the server's own file");
        assert_eq!((text(6).as_str(), text(7).as_str(), text(8).as_str()), ("denied", "denied", "denied"), "not the secret store, not the settings, not outside its folders");
        // the secret is in no line the CLI got or sent, no row on the screen and no card
        let seen = std::fs::read_to_string(&log).unwrap();
        assert!(!seen.contains(FAKE_SECRET) && !init.to_string().contains(FAKE_SECRET));
        assert!(!format!("{rows:?}{cards:?}").contains(FAKE_SECRET));
        assert!(!folder.parent().unwrap().join("srv/new.txt").exists());
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_init_must_name_exactly_the_servers_and_tools_that_started() {
        // the right init passes, with commands on or off; `broken` and `shell` never started and are not in it
        for commands in [false, true] {
            let (_base, engine, folder, log) = servers_engine(|_| json!([]), servers_env(commands, &[], &[], None));
            let session = commands_session(&engine, &folder, commands);
            assert_eq!(ask_folder(&session, "hi").unwrap(), ["commands:hi"], "{commands}");
            let (init, _) = commands_log(&log);
            let want = if commands { json!(["thoth", "fake"]) } else { json!(["fake"]) };
            assert_eq!(init["request"]["sdkMcpServers"], want);
            commands_done(&engine, &session, &folder);
        }
        // each of these is not the init that was asked for: the chat is cut before any message of it is read
        for (name, env) in [
            ("an extra server", servers_env(false, &[], &["extra"], None)),
            ("a server that did not start", servers_env(false, &[], &["broken"], None)),
            ("an extra tool of a started server", servers_env(false, &["mcp__fake__more"], &[], None)),
            ("an extra tool", servers_env(false, &["Bash"], &[], None)),
        ] {
            let (_base, engine, folder, _log) = servers_engine(|_| json!([]), env);
            let session = commands_session(&engine, &folder, false);
            assert!(ask_folder(&session, "hi").is_err(), "{name} must not pass");
            commands_done(&engine, &session, &folder);
        }
        // a server the list names, that failed: the init that names it fails the gate, and one that left it out is the init that passes
        let failed = json!([{"name": "fake", "status": "failed", "source": "sdk"}]).to_string().leak() as &'static str;
        let mut env = servers_env(false, &[], &[], None);
        env.retain(|(k, _)| *k != "FAKE_INIT_SERVERS");
        env.push(("FAKE_INIT_SERVERS", failed));
        let (_base, engine, folder, _log) = servers_engine(|_| json!([]), env);
        let session = commands_session(&engine, &folder, false);
        assert!(ask_folder(&session, "hi").is_err());
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_chat_without_a_list_is_the_chat_it_was_and_a_name_the_cli_would_change_never_starts() {
        // no list: the same line of arguments as before, and a server message for any name is refused
        let (_base, engine, folder, log) = commands_engine(|_| json!([["mcp", rpc(0, "initialize", json!({})), {}, "fake"]]));
        let session = commands_session(&engine, &folder, true);
        let _ = ask_folder(&session, "hi");
        let (init, _) = commands_log(&log);
        assert_eq!(init["request"]["sdkMcpServers"], json!(["thoth"]));
        commands_done(&engine, &session, &folder);
        // a list whose only entries are not allowed (names the CLI changes, `thoth`, a shell): none of it starts
        let (_base, engine, folder, log) = commands_engine(|_| json!([]));
        let data = folder.parent().unwrap().join("data");
        let list = json!({"my_server": {"command": "/usr/bin/perl"}, "a__b": {"command": "/usr/bin/perl"}, "Thoth": {"command": "/usr/bin/perl"}, "sh": {"command": "/bin/sh"}, "x.y": {"command": "/usr/bin/perl"}});
        std::fs::write(data.join("settings.json"), json!({"version": 1, "mcpServers": list}).to_string()).unwrap();
        let session = commands_session(&engine, &folder, true);
        assert_eq!(ask_folder(&session, "hi").unwrap(), ["commands:hi"]);
        let (init, _) = commands_log(&log);
        assert_eq!(init["request"]["sdkMcpServers"], json!(["thoth"]), "none of them started");
        commands_done(&engine, &session, &folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_call_that_was_allowed_before_a_stop_does_not_run_after_it() {
        // Tester's gap on #271: the allow of tu-1 is open when the owner presses Stop at the card of tu-2; the call of tu-1 that comes after
        // the Stop is not run and the server never sees it
        let (_base, engine, folder, log) = servers_engine(
            |_| {
                json!([
                    ask_fake("echo", json!({"a": 1}), "tu-1"),
                    ask_fake("echo", json!({"b": 1}), "tu-2"),
                    ["interrupt", [call_fake(1, "echo", json!({"a": 1}), "tu-1")]],
                ])
            },
            servers_env(false, &[], &[], None),
        );
        let session = commands_session(&engine, &folder, false);
        let (mut cards, mut held) = (0, Vec::new());
        let mut rows = Vec::new();
        let result = ask_folder_with(&session, "hi", &mut |event| match event {
            Event::Request { responder, .. } => {
                cards += 1;
                if cards == 1 {
                    responder.answer(crate::engine::approval::Answer::Yes);
                } else {
                    session.stopped.store(true, Ordering::SeqCst);
                    held.push(responder);
                }
            }
            Event::Activity(row) => rows.push(row),
            _ => (),
        });
        assert_eq!(result.err(), Some(CodexError::Stopped));
        assert_eq!(cards, 2);
        drop(held);
        let (_, answers) = commands_log(&log);
        assert_eq!(answers[0]["response"]["response"], json!({"behavior": "allow"}));
        assert_eq!(answers[1]["response"]["response"]["behavior"], "deny");
        let (text, is_error) = call_text(answers.last().unwrap());
        assert!(is_error && text.starts_with("not run: "), "{text}");
        assert!(rows.iter().all(|r| r.item != "tu-1"), "the server was not called: no row {rows:?}");
        commands_done(&engine, &session, &folder);
    }

    // ---- S28 PR 2: the three memory tools of `thoth`, against the fake CLI (0 real calls) ----

    const MEMORY_TOOLS: &str = r#"["mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save"]"#;
    const FOLDER_AND_MEMORY: &str = r#"["Read","Edit","Write","Glob","Grep","mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save"]"#;
    const FOLDER_MEMORY_AND_RUN: &str = r#"["Read","Edit","Write","Glob","Grep","mcp__thoth__run_command","mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save"]"#;

    struct MemoryRig {
        owner: Arc<crate::memory::Memory>,
        model: Arc<crate::memory::Memory>,
        marks: Arc<std::sync::atomic::AtomicUsize>,
    }

    /// The two stores in a private folder of the test's, given to the engine; `marks` counts how often a chat was written down as tainted
    fn with_memory(engine: &ClaudeEngine, base: &Path) -> MemoryRig {
        use std::os::unix::fs::DirBuilderExt;
        let app = base.join("app");
        std::fs::DirBuilder::new().mode(0o700).create(&app).unwrap();
        let (owner, model) = (Arc::new(crate::memory::Memory::at(&app)), Arc::new(crate::memory::Memory::model_at(&app)));
        let marks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&marks);
        engine.set_memory(MemoryLink {
            rules: None,
            owner: Arc::clone(&owner),
            model: Arc::clone(&model),
            keep: Arc::new(move |_| {
                counted.fetch_add(1, Ordering::SeqCst);
                true
            }),
        });
        MemoryRig { owner, model, marks }
    }

    fn mem_ask(tool: &str, arguments: Value, use_id: &str) -> Value {
        json!(["ask", format!("mcp__thoth__{tool}"), arguments, use_id])
    }

    fn mem_call(call_id: u64, tool: &str, arguments: Value, use_id: &str) -> Value {
        json!(["mcp", rpc(call_id, "tools/call", json!({"name": tool, "arguments": arguments})), {"tool_use_id": use_id}, null])
    }

    fn handshake() -> Value {
        json!([
            ["mcp", rpc(0, "initialize", json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "claude-code"}})), {}, null],
            ["mcp", {"jsonrpc": "2.0", "method": "notifications/initialized"}, {}, null],
            ["mcp", rpc(1, "tools/list", json!({})), {}, null],
        ])
    }

    fn tool_names(answer: &Value) -> Vec<String> {
        mcp_reply(answer)["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect()
    }

    fn collect_rows(session: &Arc<ClaudeSession>, text: &str) -> (Result<Vec<String>, CodexError>, Vec<crate::workspace::Activity>, usize) {
        let (mut rows, mut cards) = (Vec::new(), 0);
        let out = ask_folder_with(session, text, &mut |event| match event {
            Event::Activity(row) => rows.push(row),
            Event::Request { .. } => cards += 1,
            _ => {}
        });
        (out, rows, cards)
    }

    /// Story tests 1, 4, 8: a folder chat with commands OFF lists the memory tools only, allows them with no card and no
    /// `updatedPermissions`, saves in Rust into the model store by the session's id, and every other tool of `thoth` is still refused
    #[test]
    fn memory_tools_are_listed_allowed_with_no_card_and_saved_by_rust_with_commands_off() {
        let (base, engine, folder, log) = commands_engine_with(
            json!([]),
            handshake(),
            |_| {
                json!([
                    mem_ask("memory_save", json!({"text": "I prefer tabs"}), "tu-1"),
                    mem_call(10, "memory_save", json!({"text": "I prefer tabs"}), "tu-1"),
                    mem_ask("memory_search", json!({"query": "tabs"}), "tu-2"),
                    mem_call(11, "memory_search", json!({"query": "tabs"}), "tu-2"),
                    mem_ask("run_command", json!({"command": "touch NOPE"}), "tu-3"),          // 4 commands are off here
                    mem_ask("memory_save_all", json!({"text": "x"}), "tu-4"),                   // 5 a name that only starts like ours
                    mem_ask("memory_delete", json!({"ref": "x"}), "tu-5"),                      // 6 no such tool
                    mem_ask("memory_save", json!({"text": "again"}), "tu-1"),                   // 7 the use id again
                    mem_call(12, "memory_save", json!({"text": "never allowed"}), "tu-9"),      // 8 no allow
                    mem_ask("memory_save", json!({"text": "allowed text"}), "tu-6"),
                    mem_call(13, "memory_save", json!({"text": "another text"}), "tu-6"),       // 10 not the allowed arguments
                ])
            },
            vec![("FAKE_INIT_TOOLS", FOLDER_AND_MEMORY)],
        );
        let rig = with_memory(&engine, base.0.as_path());
        let session = commands_session(&engine, &folder, false);
        let (out, rows, cards) = collect_rows(&session, "hi");
        assert_eq!(out.unwrap(), ["commands:hi"]);
        assert_eq!(cards, 0, "no card for a memory tool");
        let (init, answers) = commands_log(&log);
        assert_eq!(init["request"], json!({"subtype": "initialize", "sdkMcpServers": ["thoth"]}));
        assert_eq!(mcp_reply(&answers[0])["result"]["capabilities"], json!({"tools": {}}));
        assert_eq!(tool_names(&answers[2]), ["memory_read", "memory_search", "memory_save"], "commands off: the memory tools only");
        let schema = &mcp_reply(&answers[2])["result"]["tools"];
        assert!(schema.as_array().unwrap().iter().all(|t| t["inputSchema"]["additionalProperties"] == false));
        let rest = &answers[3..];
        // the allows carry nothing but the behaviour: no updatedPermissions
        for n in [0, 2, 9] {
            assert_eq!(rest[n]["response"]["response"], json!({"behavior": "allow"}), "request {n}");
        }
        assert!(rest.iter().all(|a| a["response"]["response"].get("updatedPermissions").is_none()));
        for (n, why) in [(4, "commands are off"), (5, "a lookalike name"), (6, "an unknown tool"), (7, "a use id again")] {
            assert_eq!(rest[n]["response"]["response"]["behavior"], "deny", "{why}: {:?}", rest[n]);
        }
        // the save ran in Rust, once, and the result went back to the CLI
        assert_eq!(call_text(&rest[1]).1, false, "{:?}", rest[1]);
        assert_eq!(call_text(&rest[8]), ("not run: this request was not allowed, or was already used", true));
        assert_eq!(call_text(&rest[10]).1, true, "the arguments are not the ones that were allowed");
        assert!(!folder.join("NOPE").exists());
        let saved = rig.model.list(&crate::memory::Scope::Folder(folder.clone())).unwrap().notes;
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!(saved[0].text, "I prefer tabs");
        let by = saved[0].by.as_ref().unwrap();
        assert_eq!((by.engine.as_str(), by.outside), ("claude", false));
        assert!(rig.owner.list(&crate::memory::Scope::Folder(folder.clone())).unwrap().notes.is_empty(), "the owner's store is not touched");
        assert!(rig.model.list(&crate::memory::Scope::All).unwrap().notes.is_empty());
        assert_eq!(rig.marks.load(Ordering::SeqCst), 0, "a clean chat is never marked");
        // the chat line came before the result, from Rust: one row of kind memory for the save
        let memory_rows: Vec<_> = rows.iter().filter(|r| r.kind == "memory").collect();
        assert!(!memory_rows.is_empty(), "{rows:?}");
        assert!(memory_rows.iter().any(|r| r.detail["tool"] == "memory_save" && r.detail["text"] == "I prefer tabs"));
        commands_done(&engine, &session, &folder);
    }

    /// With commands ON the same server lists the memory tools and `run_command`; a memory call and a command are told apart by name
    #[test]
    fn with_commands_on_the_list_has_run_command_too_and_both_keep_their_gates() {
        let (base, engine, folder, log) = commands_engine_with(
            json!([]),
            handshake(),
            |_| {
                json!([
                    mem_ask("memory_save", json!({"text": "note one"}), "tu-1"),
                    mem_call(10, "memory_save", json!({"text": "note one"}), "tu-1"),
                    mem_ask("run_command", json!({"command": "echo hi", "cwd": "/etc"}), "tu-2"),   // still judged: outside the folder
                    mem_ask("memory_save_all", json!({"text": "x"}), "tu-3"),
                ])
            },
            vec![("FAKE_INIT_TOOLS", FOLDER_MEMORY_AND_RUN)],
        );
        let rig = with_memory(&engine, base.0.as_path());
        let session = commands_session(&engine, &folder, true);
        let (out, _rows, cards) = collect_rows(&session, "hi");
        assert_eq!(out.unwrap(), ["commands:hi"]);
        assert_eq!(cards, 0);
        let (_, answers) = commands_log(&log);
        let mut names = tool_names(&answers[2]);
        names.sort();
        assert_eq!(names, ["memory_read", "memory_save", "memory_search", "run_command"]);
        let rest = &answers[3..];
        assert_eq!(rest[0]["response"]["response"], json!({"behavior": "allow"}));
        assert_eq!(rest[2]["response"]["response"]["message"], "This command's folder is outside the chat's folder.");
        assert_eq!(rest[3]["response"]["response"]["behavior"], "deny");
        assert_eq!(rig.model.list(&crate::memory::Scope::Folder(folder.clone())).unwrap().notes.len(), 1);
        commands_done(&engine, &session, &folder);
    }

    /// Story test 16 (text-only): the three tools and the one server, commands off or not; the exact init is taken, anything else ends the chat
    #[test]
    fn a_text_only_chat_serves_exactly_the_memory_tools_and_refuses_any_other_init() {
        let (base, engine, folder, log) = commands_engine_with(
            json!([]),
            handshake(),
            |_| {
                json!([
                    mem_ask("memory_save", json!({"text": "likes short answers"}), "tu-1"),
                    mem_call(10, "memory_save", json!({"text": "likes short answers"}), "tu-1"),
                    mem_ask("run_command", json!({"command": "ls"}), "tu-2"),
                    json!(["ask", "Read", {"file_path": "/etc/hosts"}, "tu-3"]),
                ])
            },
            vec![("FAKE_INIT_TOOLS", MEMORY_TOOLS)],
        );
        let rig = with_memory(&engine, base.0.as_path());
        let session = engine.new_session("claude-haiku-5-5", None, Arc::default(), None).unwrap();
        let (out, _rows, cards) = collect_rows(&session, "hi");
        assert_eq!(out.unwrap(), ["commands:hi"]);
        assert_eq!(cards, 0);
        let (init, answers) = commands_log(&log);
        assert_eq!(init["request"], json!({"subtype": "initialize", "sdkMcpServers": ["thoth"]}));
        assert_eq!(tool_names(&answers[2]), ["memory_read", "memory_search", "memory_save"]);
        let rest = &answers[3..];
        assert_eq!(rest[0]["response"]["response"], json!({"behavior": "allow"}));
        assert_eq!(rest[2]["response"]["response"]["behavior"], "deny");
        assert_eq!(rest[3]["response"]["response"]["behavior"], "deny");
        // no folder: the memory goes to All, and that needs the owner's card, so the model store has nothing yet
        assert!(rig.model.list(&crate::memory::Scope::All).unwrap().notes.is_empty());
        assert_eq!(call_text(&rest[1]), (r#"{"proposed":true}"#, false));
        assert_eq!(session.memory().unwrap().take_proposals(), ["likes short answers"], "the text Thoth kept waits for the owner's card");
        commands_done(&engine, &session, &folder);

        for (why, env) in [
            ("a tool more", vec![("FAKE_INIT_TOOLS", r#"["mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save","Bash"]"#)]),
            ("a tool less", vec![("FAKE_INIT_TOOLS", r#"["mcp__thoth__memory_read","mcp__thoth__memory_search"]"#)]),
            ("run_command", vec![("FAKE_INIT_TOOLS", r#"["mcp__thoth__memory_read","mcp__thoth__memory_search","mcp__thoth__memory_save","mcp__thoth__run_command"]"#)]),
            ("a server more", vec![("FAKE_INIT_TOOLS", MEMORY_TOOLS), ("FAKE_INIT_SERVERS", r#"[{"name":"thoth","status":"connected","source":"sdk"},{"name":"x","status":"connected","source":"sdk"}]"#)]),
            ("no server", vec![("FAKE_INIT_TOOLS", MEMORY_TOOLS), ("FAKE_INIT_SERVERS", "[]")]),
            ("a server that is not ours", vec![("FAKE_INIT_TOOLS", MEMORY_TOOLS), ("FAKE_INIT_SERVERS", r#"[{"name":"thoth","status":"connected","source":"stdio"}]"#)]),
            ("another mode", vec![("FAKE_INIT_TOOLS", MEMORY_TOOLS), ("FAKE_PERMISSION_MODE", "acceptEdits")]),
            ("a plugin", vec![("FAKE_INIT_TOOLS", MEMORY_TOOLS), ("FAKE_INIT_EXTRA", r#"{"plugins":[{"name":"x"}]}"#)]),
        ] {
            let (base, engine, folder, _log) = commands_engine_with(json!([]), json!([]), |_| json!([]), env);
            let _rig = with_memory(&engine, base.0.as_path());
            let session = engine.new_session("claude-haiku-5-5", None, Arc::default(), None).unwrap();
            assert!(ask_folder(&session, "hi").is_err(), "{why}");
            commands_done(&engine, &session, &folder);
        }
    }

    /// Without the memory stores nothing changes: the memory tools in the init are an unexpected tool
    #[test]
    fn a_chat_without_memory_refuses_an_init_that_lists_the_memory_tools() {
        let (_base, engine, folder, _log) = commands_engine_with(json!([]), json!([]), |_| json!([]), vec![("FAKE_INIT_TOOLS", FOLDER_AND_MEMORY)]);
        let session = commands_session(&engine, &folder, false);
        assert!(ask_folder(&session, "hi").is_err());
        commands_done(&engine, &session, &folder);
    }
}
