//! Tauri commands for the app's saved chats with Codex (S8: many chats, one Codex app-server), and the events they send.
//!
//! - `chat_new`: starts Codex if needed and a new chat → `{ chat }`. Codex saves it from its first message.
//! - `chat_list { cursor? }`: the app's saved chats, newest first, a page at a time → `{ chats, next }`
//! - `chat_open { chat }`: opens a saved chat again → `{ chat, loaded, turns }`. `loaded: true` means it is already
//!   open here (it may be answering): no turns come back, the screen has them. Otherwise `turns` is its saved history.
//! - `chat_send { chat, text }`: one turn in that chat; resolves with the full answer ([`Answer`]), and on the way emits
//!   `chat://piece` ([`PiecePayload`]), then `chat://done` ([`DonePayload`]) or `chat://error` ([`ErrorPayload`]).
//!   Each chat numbers its sends (1, 2, …); its result, its error and all its events carry the chat and the number,
//!   so the screen can drop an event of an ended turn that arrives late (events and command results travel apart).
//!   If Codex had stopped, it is started again and the chat resumed first (Codex still remembers it).
//! - `chat_steer { chat, text, turn }`: adds text to that turn while it runs (Codex `turn/steer`); resolves `{ turn, after }`
//!   once Codex shows it ([`Steered`]); kinds `not_running` (no turn, or it ended first) and `stopping`; emits nothing
//! - `chat_capabilities`: what a message sent in a running turn does, per engine → `{ codex, claude }`, each `midturn`,
//!   `queue` or `unavailable` (S24)
//! - `chat_stop { chat, turn? }`: ends that chat's turn `turn` (the number the screen means; none: whichever runs). Its
//!   `chat_send` fails with kind `stopped`, or `not_sent` when nothing had gone to Codex yet (also when the Stop came in
//!   before the send: the turn is reserved by number, so the order the two commands run in does not matter). The chat
//!   goes on.
//! - `chat_release { chat }`: the screen no longer keeps that idle chat; Codex is told so (`thread/unsubscribe`)
//! - `chat_close`: stops Codex, also one still starting (used when the window closes)
//!
//! S10 folder chats (each on its own folder process, `crate::workspace`):
//! - `chat_new { folder }`: a new chat in that folder (checked by rule 3 first: kind `folder_refused`) →
//!   `{ chat, folder }`
//! - `chat_folders`: the app's saved folder chats, newest first → `[{ chat, title, createdAt, updatedAt, folder }]`.
//!   Each one is in the app's record, Codex lists it in its folder, and the folder still passes rule 3.
//! - `chat_open`, `chat_send`, `chat_steer`, `chat_stop`, `chat_release` work on them too. A folder chat's turn also
//!   emits `chat://activity` ([`ActivityPayload`]: commands, output, file changes, diffs, web searches, MCP calls)
//!   and `chat://approval` ([`Card`]); a card that closes without an answer emits `chat://approval-closed`
//!   ([`ClosedPayload`]: timeout, stopped, ended, released, quit).
//! - `chat_approve { chat, turn, nonce, decision }`: the owner's answer to one card (`decline`, `once`, `chat`), taken
//!   once; kind `not_waiting` when that card no longer waits.
//!
//! S11 PR 3, notes Codex proposes ([`crate::memory::suggest`]; Security #87 block 2):
//! - A turn's answer comes without its suggestion block (live, in its result and `chat://done`, and in saved history).
//!   Each proposed note, at most 3 a turn, emits `chat://suggestion` ([`SuggestionPayload`]) after `chat://done`, with
//!   a one-use `suggestionId` (128 random bits). It expires when the note is saved or dismissed, on Stop, when the
//!   chat is released, archived or deleted, and when the app closes. Without a store, none is offered.
//! - `memory_suggestion_save { chat, suggestionId, text? }`: Accept (no `text`) or Edit → Save note. The scope is the
//!   chat's own, from its record, never from the screen or the text: a folder chat's folder (rule 3 again), a text-only
//!   chat's all chats. The store checks M2 + M3 again; on an error (`secret_detected`, `memory_full`, a failed write)
//!   the suggestion stays open, so Edit, Try again and Dismiss still work. → the saved note.
//! - `memory_suggestion_dismiss { chat, suggestionId }`: Dismiss, also Esc. Kind `suggestion_gone` for an id that is
//!   not open in that chat (used, expired, another chat's, or made up), for both commands.
//!
//! Every command error is an [`ErrorPayload`]. A `busy` error is only returned, not emitted, because the
//! turn that is running keeps sending its own events. The chats folder is checked before Codex starts: if it is not
//! a private empty folder, every command fails with kind `unsafe_folder` and its `path`.

use crate::workspace::approvals::{Approvals, CARD_TIMEOUT, Card, Closed, Context, Decision, Outcome};
use crate::codex::{self, ChatInfo, ClaimError, CodexError, ContextUse, Conversation, DEFAULT_TIMEOUT, HistoryTurn, Hub, Piece, STEER_TIMEOUT, StartHandle, TurnGuard, Turns};
use crate::memory::{Memory, Note, Scope};
use crate::codex::models::{self, InUse, ModelInfo, Pick};
use crate::engine::approval::{self, Change};
use crate::engine::{Engine, EngineId, Event, Session, Steer};
use crate::workspace::{Activity, Workspace};
use serde::Serialize;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Runtime, State};

mod payload;
mod suggestions;
mod library;
mod botrows;
mod botdelete;
mod pick;
mod commands;
mod claude;
mod notes;
mod handoff;
mod links;
pub use notes::NoteSource;
pub use payload::*;
pub use pick::*;
pub use commands::*;
pub use botrows::*;
pub use botdelete::*;
pub use claude::*;

pub const PIECE: &str = "chat://piece";
pub const DONE: &str = "chat://done";
pub const ERROR: &str = "chat://error";
pub const ACTIVITY: &str = "chat://activity";
pub const APPROVAL: &str = "chat://approval";
pub const APPROVAL_CLOSED: &str = "chat://approval-closed";
pub const FOLDER_RESTARTED: &str = "chat://folder-restarted";
pub const SUGGESTION: &str = "chat://suggestion";
pub const CONTEXT: &str = "chat://context";
pub const COMPACTED: &str = "chat://compacted";
/// A chat moved to another engine (`chat_engine_switch`)
pub const ENGINE: &str = "chat://engine";
/// S36: a chat started without its bot's rules, as they can't be read: `{ chat }`, no path and nothing from the file
pub const RULES_UNREAD: &str = "chat://rules-unread";

/// More open cards of one kind (memory, rule) than this in one chat: the oldest of that kind expire
const MAX_OPEN_SUGGESTIONS: usize = 9;

/// How much longer than a card a turn waits, so a card's own timeout always comes first
const CARD_GRACE: Duration = Duration::from_secs(15);

/// How long listing folder chats may page through Codex's lists in all (Tester #75: no page cap; a folder with
/// many CLI threads is paged until each recorded chat is found, or this runs out and the list is `partial`)
const FOLDER_LIST_BUDGET: Duration = Duration::from_secs(10);

/// The app's chats: one Codex app-server for all of them, and what the app keeps of each chat it has used.
pub struct Chats {
    program: String,
    /// The chats folder (checked by [`codex::app_folder`] before every Codex start)
    folder: PathBuf,
    hub: Mutex<Slot>,
    claude: claude::Claude,
    /// How many times the hub was closed. Changed only with `hub` locked. A command notes it when it comes in
    /// ([`Chats::epoch`]); if a close came since, the command never starts Codex (it would outlive the close).
    closes: AtomicU64,
    /// S34: the one Links run going on ([`Chats::links_start`])
    links_run: Mutex<Option<Arc<crate::engine::once::RunHandle>>>,
    /// Held while a hub starts, so two commands never start two
    opening: Mutex<()>,
    chats: Mutex<HashMap<String, Arc<Entry>>>,
    /// One lock per Codex thread id, held while that thread is opened (resumed), so it is never opened twice at once
    /// (a second lane would replace the first and leave a conversation with no route)
    opens: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    /// S10: starts and opens folder chats; `None` where folder chats are not available
    workspace: Option<Arc<Workspace>>,
    /// S15 PR 2: the app's chat index, beside the chats folder (in the app data folder)
    index: Arc<crate::store::ChatIndex>,
    /// S18 L0b: what was said in each chat, beside the index (in the app data folder)
    transcripts: Arc<crate::store::transcript::Transcripts>,
    /// S10: folder processes being started, so a close can stop them mid-start
    folder_starts: Mutex<Vec<std::sync::Weak<StartHandle>>>,
    /// S17: one new folder chat at a time, for both providers: "no other provider holds this folder" is checked, the
    /// process started and the chat kept under this lock, so two creations in one folder cannot both pass the check
    folder_create: Mutex<()>,
    /// Runs once right before a new folder chat is kept (tests: a close in that gap)
    #[cfg(test)]
    before_keep: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// How long a card waits for the owner ([`CARD_TIMEOUT`]; shorter in tests)
    card_timeout: Duration,
    /// S11: the owner's saved notes, told to every new chat; `None` tells nothing (tests)
    memory: Option<Arc<Memory>>,
    /// S28: what the model has saved (its own store, beside the owner's); with both, a chat has the three memory tools
    model_memory: Option<Arc<Memory>>,
    /// S33: the bots, and which chat is tied to which; `None` (tests) means every chat is Default and no bot can be named
    bots: Option<Arc<crate::bots::Bots>>,
    /// S26: the owner's `~/.claude`, whose `CLAUDE.md` a new Claude chat is told with the notes (Q4); `None` reads nothing (tests)
    claude_home: Option<PathBuf>,
    /// S26: the owner's Codex folder, whose `AGENTS.md` the Memory screen shows (nothing is sent from it); `None` reads nothing (tests)
    codex_home: Option<PathBuf>,
    /// S14: the models of the latest `model/list` that answered; `None` before it answered and after one failed, and
    /// then nothing that was not in a list is sent. Kept in memory only.
    models: Mutex<Option<Arc<Vec<ModelInfo>>>>,
    /// S14: the last pick made in any chat, which a new chat starts with (in memory only)
    last_pick: Mutex<Option<Pick>>,
    /// S23: the last Thinking level picked in any Claude chat, which a new Claude chat starts with if its model has the level
    /// (in memory only, apart from Codex's pick: a Codex effort word is not a Claude level)
    last_claude_effort: Mutex<Option<String>>,
    /// S14: the number of the latest `model/list` ask, and the number whose answer was kept last: an older ask that
    /// answers (or fails) late never replaces a newer one's list
    models_ticket: AtomicU64,
    models_applied: Mutex<u64>,
    /// S14: the pick of an archived chat, kept (in memory) until it is opened again; a delete drops it
    parked_picks: Mutex<HashMap<String, (Option<Pick>, Option<String>)>>,
    /// S33: one bot is deleted at a time
    bot_deletes: Mutex<()>,
    /// Test hook: see `Chats::fault`
    #[cfg(test)]
    fail_at: std::sync::atomic::AtomicUsize,
    /// The thread of an archived chat whose screen id is not it (a new thread stood in): archive drops the chat's entry,
    /// and the screen keeps that id (in memory, until a delete: after a restart the lists give the thread's own id)
    stood: Mutex<HashMap<String, String>>,
    /// S18 L2: where chats find the vault and its rules; `None` gives no chat any note
    notes_from: Option<Arc<dyn NoteSource>>,
    /// S18 L2: the notes each chat has been sent
    memo: crate::vault::context::Memo,
    /// S18 L0b: ids of chats that were deleted. A turn that ends after its chat was deleted keeps nothing (the check and the
    /// write, and the delete and its removal, each happen under this lock).
    gone: Mutex<HashSet<String>>,
    /// Chats that were answering when the page loaded again: the new page holds none of their turns ([`Chats::reclaim`])
    stale: Mutex<HashSet<String>>,
    /// S18 L4 PR 3: a chat that moved to Claude -> the record of its talk, until Claude has been sent it with the first message
    handoffs: Mutex<HashMap<String, String>>,
    /// S18 L4 (I13): a chat may change engine. The menu and the command both check this gate.
    engine_switch: bool,
}

/// The hub is set to `Starting` before Codex is started, so `chat_close` and app exit can always find the process and
/// stop it, even mid-start.
enum Slot {
    Empty,
    Starting(Arc<StartHandle>),
    Ready(Arc<Hub>),
}

/// One chat the app has used in this run. `key` is the id the screen knows; `thread` is Codex's thread for it (the
/// same, except for a new chat Codex never saved before it stopped: a new thread stands in for it).
struct Entry {
    engine: EngineId,
    thread: Mutex<String>,
    /// Its conversation and the epoch ([`Chats::epoch`]) of the hub it lives in
    conv: Mutex<Option<(Arc<dyn Session>, u64)>>,
    /// For Claude chats: its lazy/resumable session handle (persists across idle-close and release)
    claude: Option<Arc<crate::engine::claude::ClaudeSession>>,
    /// For Claude chats: true while the screen keeps this chat's turns in memory (cleared by `chat_release`)
    claude_loaded: std::sync::atomic::AtomicBool,
    /// Its turn, for every conversation it has: send, Stop, release and resume all move it under its one lock
    /// ([`Turns`]); it also knows whether Codex has saved the chat
    turn: Arc<Turns>,
    /// The last turn number this chat gave a `chat_send`
    turns: AtomicU64,
    /// S10: a folder chat's folder (real path) and its cards
    folder: Option<(PathBuf, Arc<Approvals>)>,
    /// S17: a Claude folder chat's cards (its folder is the session's); never set with `folder`
    claude_cards: Option<Arc<Approvals>>,
    /// S11: notes Codex proposed that wait for the owner, oldest first
    suggestions: Mutex<Open>,
    /// S14: the model and effort picked for this chat's next messages (in memory only; see [`models`])
    pick: Mutex<Option<Pick>>,
    /// S33: a Codex bot's thinking level that has no model yet ([`Chats::bot_level`])
    level: Mutex<Option<String>>,
    /// S32: the writes of both memory stores ([`Chats::memory_writes`]) when a new chat was told its notes; 0 for a chat opened from the list
    told: AtomicU64,
}

impl Entry {
    /// S28: the chat's memory tools: a Claude session's, or the Codex thread's host (none: the old suggestion path)
    fn memory_chat(&self) -> Option<Arc<crate::memory::tools::Chat>> {
        match &self.claude {
            Some(s) => s.memory().cloned(),
            None => self.turn.memory().map(|h| h.chat().clone()),
        }
    }

    fn new(thread: &str, conv: Option<(Arc<dyn Session>, u64)>, turn: Arc<Turns>) -> Arc<Self> {
        Arc::new(Self {
            engine: EngineId::Codex,
            thread: Mutex::new(thread.into()),
            conv: Mutex::new(conv),
            claude: None,
            claude_loaded: std::sync::atomic::AtomicBool::new(false),
            turn,
            turns: AtomicU64::new(0),
            folder: None,
            claude_cards: None,
            suggestions: Mutex::default(),
            pick: Mutex::default(),
            told: AtomicU64::new(0),
            level: Mutex::default(),
        })
    }

    fn new_claude(chat: &str, session: Arc<crate::engine::claude::ClaudeSession>, turn: Arc<Turns>) -> Arc<Self> {
        Self::claude_entry(chat, session, turn, None)
    }

    /// A Claude folder chat: its cards are kept here (S17 PR 5)
    fn new_claude_folder(chat: &str, session: Arc<crate::engine::claude::ClaudeSession>, turn: Arc<Turns>, cards: Arc<Approvals>) -> Arc<Self> {
        Self::claude_entry(chat, session, turn, Some(cards))
    }

    fn claude_entry(chat: &str, session: Arc<crate::engine::claude::ClaudeSession>, turn: Arc<Turns>, cards: Option<Arc<Approvals>>) -> Arc<Self> {
        Arc::new(Self {
            engine: EngineId::Claude,
            thread: Mutex::new(chat.into()),
            conv: Mutex::new(None),
            claude: Some(session),
            claude_loaded: std::sync::atomic::AtomicBool::new(true),
            turn,
            turns: AtomicU64::new(0),
            folder: None,
            claude_cards: cards,
            suggestions: Mutex::default(),
            pick: Mutex::default(),
            told: AtomicU64::new(0),
            level: Mutex::default(),
        })
    }

    /// The folder of a folder chat of either engine (a Codex chat holds it in `folder`, a Claude chat in its session):
    /// what a suggestion is saved under (S26 PR 2), taken from the chat's own record
    fn folder_path(&self) -> Option<&Path> {
        self.folder.as_ref().map(|(path, _)| path.as_path()).or_else(|| self.claude.as_ref().and_then(|c| c.folder()))
    }

    /// Every open suggestion expires (Stop, release, archive, delete, close)
    fn expire_suggestions(&self) {
        let mut open = self.suggestions.lock().unwrap();
        open.list.clear();
        open.expiries += 1;
    }

    /// For [`Chats::offer`]: taken when a turn begins
    fn expiries(&self) -> u64 {
        self.suggestions.lock().unwrap().expiries
    }

    fn approvals(&self) -> Option<&Arc<Approvals>> {
        self.folder.as_ref().map(|(_, a)| a).or(self.claude_cards.as_ref())
    }

    /// Its conversation, if it is open in a running Codex
    fn live(&self) -> Option<Arc<dyn Session>> {
        self.conv.lock().unwrap().clone().map(|(c, _)| c).filter(|c| c.alive())
    }

    /// [`Entry::live`] for a command that came in at `since`: a conversation of a hub opened after a close since
    /// then is not this command's (a send from before the close never goes out in the new hub): `Closed`.
    fn live_since(&self, since: u64) -> Result<Option<Arc<dyn Session>>, CodexError> {
        match self.conv.lock().unwrap().clone() {
            Some((c, epoch)) if c.alive() => if epoch == since { Ok(Some(c)) } else { Err(CodexError::Closed) },
            _ => Ok(None),
        }
    }
}

impl Chats {
    /// `program` is the Codex executable ("codex" in the app; a fake in tests); `folder` the app's chats folder
    pub fn new(program: &str, folder: PathBuf) -> Self {
        Self::with_workspace(program, folder, None)
    }

    /// [`Chats::new`] with folder chats (S10)
    pub fn with_workspace(program: &str, folder: PathBuf, workspace: Option<Workspace>) -> Self {
        // the index lives in the app data folder, the chats folder's parent (never inside the chats folder: Codex's)
        let index = workspace.as_ref().map_or_else(|| Arc::new(crate::store::ChatIndex::at(folder.parent().unwrap_or(Path::new("/")))), |w| w.record().index());
        let transcripts = Arc::new(crate::store::transcript::Transcripts::at(folder.parent().unwrap_or(Path::new("/"))));
        Self {
            program: program.into(),
            folder,
            hub: Mutex::new(Slot::Empty),
            claude: claude::Claude::default(),
            closes: AtomicU64::new(0),
            links_run: Mutex::default(),
            opening: Mutex::new(()),
            chats: Mutex::default(),
            opens: Mutex::default(),
            index,
            transcripts,
            workspace: workspace.map(Arc::new),
            folder_starts: Mutex::default(),
            folder_create: Mutex::new(()),
            #[cfg(test)]
            before_keep: Mutex::default(),
            card_timeout: CARD_TIMEOUT,
            memory: None,
            model_memory: None,
            bots: None,
            claude_home: None,
            codex_home: None,
            models: Mutex::new(None),
            last_pick: Mutex::new(None),
            last_claude_effort: Mutex::new(None),
            models_ticket: AtomicU64::new(0),
            models_applied: Mutex::new(0),
            parked_picks: Mutex::default(),
            bot_deletes: Mutex::default(),
            #[cfg(test)]
            fail_at: Default::default(),
            stood: Mutex::default(),
            notes_from: None,
            memo: Default::default(),
            gone: Mutex::default(),
            stale: Mutex::default(),
            handoffs: Mutex::default(),
            engine_switch: true,
        }
    }

    /// S18 L0b: keeps one finished turn (what the owner sent and what the engine answered) in the chat's transcript.
    /// Best effort: the answer was already given, so a transcript that cannot be written (a full disk, a file the
    /// store refuses) never turns a good turn into an error; it is only not kept.
    pub(super) fn record_turn(&self, chat: &str, engine: EngineId, model: Option<&str>, user: &str, answer: &str) {
        use crate::store::transcript::Record;
        let model = model.filter(|m| !m.is_empty() && m.len() <= 256);
        let said = [
            Record { role: crate::store::transcript_context::Role::User, text: user, engine, model },
            Record { role: crate::store::transcript_context::Role::Assistant, text: answer, engine, model },
        ];
        // never for a chat that was deleted while its turn ran: the delete has already removed the file
        let gone = self.gone.lock().unwrap_or_else(|e| e.into_inner());
        if !gone.contains(chat) {
            drop(self.transcripts.append(chat, &said));
        }
    }

    /// The transcript a Codex turn belongs to: the chat's own id when its thread is a later session of it (S18 L4), else
    /// the thread's
    pub(super) fn transcript_key(&self, chat: &str, thread: &str) -> String {
        let later = self.index.get(chat).ok().flatten().is_some_and(|e| e.later.iter().any(|s| s.native == thread));
        if later { chat.to_owned() } else { thread.to_owned() }
    }

    /// S18 L0b: forgets a deleted chat's transcript (best effort, like [`Chats::record_turn`]: the chat is gone either way)
    pub(super) fn forget_transcript(&self, chat: &str) {
        let mut gone = self.gone.lock().unwrap_or_else(|e| e.into_inner());
        if gone.len() >= 10_000 {
            gone.clear(); // ids are never reused, and a turn is over long before this many chats are deleted
        }
        gone.insert(chat.to_owned());
        drop(self.transcripts.remove(chat));
        self.handoffs.lock().unwrap_or_else(|e| e.into_inner()).remove(chat);
        self.forget_notes(chat);
    }

    /// [`Chats`] that refuse every change of a chat's engine
    #[cfg(test)]
    pub(super) fn without_switch(mut self) -> Self {
        self.engine_switch = false;
        self
    }

    /// S33: [`Chats`] that know the owner's bots
    pub fn with_bots(mut self, bots: crate::bots::Bots) -> Self {
        let bots = Arc::new(bots);
        if let Some(ws) = &self.workspace {
            ws.set_bots(bots.clone());
        }
        self.bots = Some(bots);
        self
    }

    /// [`Chats`] that tell every new chat the owner's saved notes in `memory` (S11)
    pub fn with_memory(mut self, memory: Memory) -> Self {
        self.memory = Some(Arc::new(memory));
        self.link_memory_tools()
    }

    /// S28: [`Chats`] whose chats also have the three memory tools, saving into `model` (the owner's store stays the owner's)
    pub fn with_model_memory(mut self, model: Memory) -> Self {
        self.model_memory = Some(Arc::new(model));
        self.link_memory_tools()
    }

    /// S28 PR 3b: with both stores, the folder chats of Codex get the three memory tools too (the text chats' hub gets them from `hub()`)
    fn link_memory_tools(self) -> Self {
        if let (Some((owner, model)), Some(ws)) = (self.memory_stores(), &self.workspace) {
            ws.set_memory(owner, model);
        }
        self
    }

    /// The two stores the memory tools use: none unless the app has both
    pub(crate) fn memory_stores(&self) -> Option<(Arc<Memory>, Arc<Memory>)> {
        self.memory.clone().zip(self.model_memory.clone())
    }

    /// [`Chats`] that also tell a new Claude chat the owner's own `CLAUDE.md` found in `home` (S26 Q4)
    pub fn with_claude_home(mut self, home: Option<PathBuf>) -> Self {
        self.claude_home = home;
        self
    }

    /// [`Chats`] whose Memory screen shows the owner's Codex file found in `home` (S26 L8); like `claude_home`, a test names its own folder
    pub fn with_codex_home(mut self, home: Option<PathBuf>) -> Self {
        self.codex_home = home;
        self
    }

    /// What a new Claude chat is told, in one string for one private file: the suggestion line, the saved notes (all chats, plus `folder`'s in a
    /// folder chat) and the owner's `CLAUDE.md` when it can be sent ([`crate::memory::claude_text`]). `None` when there is
    /// nothing, so no file is made and no flag is passed
    #[cfg(test)]
    pub(crate) fn claude_instructions(&self, folder: Option<&Path>) -> Option<String> {
        self.claude_told(folder, &crate::bots::Who::Default).0
    }

    /// What a new Claude chat is told, and whether that index holds a tagged memory (the chat then starts tainted: S28), from one read
    /// `who` (S33): the chat's bot; its memories are listed between All chats and the folder, and `NoBot` gets no memories at all.
    /// Last: the bot's rules were left out because `rules.json` can't be read (S36)
    pub(crate) fn claude_told(&self, folder: Option<&Path>, who: &crate::bots::Who) -> (Option<String>, bool, bool) {
        let file = self.claude_home.as_deref().and_then(crate::memory::claude_file);
        // the suggestion line only where the chat has a store to save into (S26 PR 2) and no memory tools (S28)
        let line = if self.memory.is_some() && self.memory_stores().is_none() { crate::memory::suggest::INSTRUCTION } else { "" };
        let (bot, rules_unread) = self.bot_told(who); // S33 I2: before the memory index
        let (memory, tainted) = self.memory_told(folder, who);
        let text = crate::memory::claude_text(line, &crate::memory::after_bot(&bot, &memory), file.as_ref());
        ((!text.is_empty()).then_some(text), tainted, rules_unread)
    }

    /// The memory text a new chat of `who` in `folder` is told, and whether it starts tainted. With the memory tools it is the short
    /// index (S28: the owner's section, then the lower-trust one of the model's), the same text for both engines; else the owner's
    /// saved notes. The preview shows this too (I82)
    pub(crate) fn memory_told(&self, folder: Option<&Path>, who: &crate::bots::Who) -> (String, bool) {
        match self.memory_stores() {
            Some((owner, model)) => {
                let index = crate::memory::tools::Tools { owner: &owner, model: &model, folder, engine: "claude", chat_id: "", who: who.clone() }.index();
                (index.text, index.tainted)
            }
            None => (self.notes_for(folder, who), false),
        }
    }

    /// The folder the owner's own Claude files are read from (the preview reads the same place the chats do)
    pub(crate) fn claude_home(&self) -> Option<PathBuf> {
        self.claude_home.clone()
    }

    /// The folder the owner's Codex file is shown from (the preview)
    pub(crate) fn codex_home(&self) -> Option<PathBuf> {
        self.codex_home.clone()
    }

    /// The saved notes a new chat is told: all chats, plus `folder`'s in a folder chat (empty without a store)
    fn notes(&self, folder: Option<&Path>) -> String {
        self.notes_for(folder, &crate::bots::Who::Default)
    }

    /// [`Chats::notes`] for a chat of `who` (S33)
    fn notes_for(&self, folder: Option<&Path>, who: &crate::bots::Who) -> String {
        use crate::bots::Who;
        let bot = match who {
            Who::NoBot => return String::new(),
            Who::Bot(id) => Some(id.as_str()),
            Who::Default => None,
        };
        self.memory.as_ref().map(|m| m.section_for_bot(bot, folder)).unwrap_or_default()
    }

    /// S33: the bot block `who`'s new chats are told ([`crate::bots::Bots::told`])
    fn bot_told(&self, who: &crate::bots::Who) -> (String, bool) {
        self.bots.as_ref().map_or_else(Default::default, |b| b.told(who))
    }

    /// S33: `turns` serves `who`, the chat's bot from its own record: its memory tools, and what a thread it starts is told
    fn serve(&self, turns: &Turns, who: &crate::bots::Who) {
        turns.who_cell().set(who.clone());
        turns.who_cell().set_instructions(self.bot_told(who));
    }

    /// S32: the writes so far of both stores (any change of a note: add, edit, delete, pin, Keep as mine, a model save), and
    /// of the bots' rules (S36)
    fn memory_writes(&self) -> u64 {
        [&self.memory, &self.model_memory].into_iter().flatten().map(|m| m.changes()).sum::<u64>() + self.bots.as_ref().map_or(0, |b| b.rule_writes())
    }

    /// S32: a new chat is told the notes when it is made, and the screen keeps one empty chat ready, so a note changed since
    /// (pinned, added, edited, deleted, kept as mine, or saved by the model) would be missing from the chat the owner opens
    /// next. Before a chat's first message, every new chat nobody wrote in yet that was told before the latest write lets go of
    /// what it was told: a Codex chat is released (Codex never saved it, so its next use starts a new thread under the same
    /// key with the notes as they are); a Claude chat that has not started is given the new text for its first process.
    /// Nothing starts here, and a chat with a message is never touched.
    fn refresh_empty(&self) {
        let writes = self.memory_writes();
        let stale: Vec<_> = self.chats.lock().unwrap().iter().filter(|(_, e)| e.turns.load(Ordering::SeqCst) == 0 && e.told.load(Ordering::SeqCst) != writes).map(|(k, e)| (k.clone(), e.clone())).collect();
        for (key, entry) in stale {
            entry.told.store(writes, Ordering::SeqCst);
            // S33: the chat's bot, from its own record, for what it is told now and for its tools (a Codex chat starts its next thread with it)
            let who = self.bot_of(&key);
            self.serve(&entry.turn, &who);
            match &entry.claude {
                Some(claude) => {
                    let (text, tainted, rules_unread) = self.claude_told(claude.folder(), &who);
                    if claude.retell(text, tainted) {
                        entry.turn.set_rules_unread(rules_unread);
                    }
                }
                None if !entry.turn.saved() => self.release(&key),
                None => {}
            }
        }
    }

    /// S33: a chat just tied to its bot was told its notes before the bot was known: the next [`Chats::refresh_empty`] tells it again
    pub(crate) fn told_again(&self, chat: &str) {
        if let Some(entry) = self.entry(chat) {
            entry.told.store(u64::MAX, Ordering::SeqCst);
        }
    }

    /// S33: the bot stores, for the `bot_*` commands
    pub(crate) fn bots(&self) -> Option<Arc<crate::bots::Bots>> {
        self.bots.clone()
    }

    /// S33 B3: the new thread `thread` stands in for chat `key`: it is recorded for the same bot before anything goes on it.
    /// A record that cannot be read or written fails the send (never a bot chat left to come back as Default).
    fn carry_bot(&self, key: &str, thread: &str) -> Result<(), CodexError> {
        let Some(bots) = &self.bots else { return Ok(()) };
        bots.carry(key, thread).map_err(|_| CodexError::Unsafe("the bot of this chat could not be recorded"))
    }

    /// S33 B1: the bot of `chat`, read from the chat's own record. Without a bot store every chat is Default.
    pub fn bot_of(&self, chat: &str) -> crate::bots::Who {
        self.bots.as_ref().map_or(crate::bots::Who::Default, |b| b.who(chat))
    }

    /// The store, for the `memory_*` commands
    pub(crate) fn memory(&self) -> Option<Arc<Memory>> {
        self.memory.clone()
    }

    /// The model's store (S28), for the commands of the Memory page and Undo: none when the app has none
    pub(crate) fn model_memory(&self) -> Option<Arc<Memory>> {
        self.model_memory.clone()
    }

    /// The scope a `memory_*` command names: all chats, a work folder that passes rule 3 now (its real path), or one bot (S33 M2).
    /// A bot is named only when it is in `bots.json` and not being deleted (`default` is All chats, as today); a folder and a bot
    /// together name nothing.
    pub(crate) fn memory_scope(&self, folder: Option<&str>, bot: Option<&str>) -> Result<Scope, ErrorPayload> {
        use crate::memory::{MemoryError, payload};
        match (folder, bot) {
            (None, None) => Ok(Scope::All),
            (Some(path), None) => {
                let ws = self.workspace().map_err(|e| ErrorPayload::from(&e))?;
                let real = ws.guard().folder(Path::new(path)).map_err(|e| ErrorPayload::from(&CodexError::FolderRefused(e)))?;
                Ok(Scope::Folder(real))
            }
            (None, Some(id)) if id == crate::bots::DEFAULT_ID => Ok(Scope::All),
            (None, Some(id)) => {
                let bots = self.bots.as_ref().ok_or_else(crate::bots::unavailable)?;
                // a refused store is told as such (`bot_unsafe`), never as "no such bot": memory is off, and the screen says why
                bots.check().map_err(|e| crate::bots::payload(&e))?;
                if bots.usable(id) { Ok(Scope::Bot(id.to_owned())) } else { Err(payload(&MemoryError::NotAllowed)) }
            }
            (Some(_), Some(_)) => Err(payload(&MemoryError::BadArguments)),
        }
    }

    /// Cards wait `timeout` instead of [`CARD_TIMEOUT`] (tests)
    #[cfg(test)]
    fn with_card_timeout(mut self, timeout: Duration) -> Self {
        self.card_timeout = timeout;
        self
    }

    fn workspace(&self) -> Result<Arc<Workspace>, CodexError> {
        self.workspace.clone().ok_or_else(no_folder_chats)
    }

    /// Warms up Codex (`Hub::open` + `account/read`) and Claude (`claude_status`) in background threads at app start
    /// so opening the model picker or starting a chat does not wait for binary verification or `account/read`.
    pub fn prewarm(self: &Arc<Self>) {
        let since = self.epoch();
        let claude = Arc::clone(self);
        std::thread::spawn(move || {
            if claude.epoch() == since {
                let _ = claude.claude_status();
            }
        });
        let codex = Arc::clone(self);
        std::thread::spawn(move || {
            if let Ok(hub) = codex.hub(since)
                && codex.epoch() == since
            {
                let _ = hub.check_account(Instant::now() + DEFAULT_TIMEOUT);
            }
        });
    }

    /// What a command notes when it comes in, for [`Chats::hub`]
    pub fn epoch(&self) -> u64 {
        self.closes.load(Ordering::SeqCst)
    }

    /// The lock that orders openings of the Codex thread `thread`
    fn open_lock(&self, thread: &str) -> Arc<Mutex<()>> {
        self.opens.lock().unwrap().entry(thread.to_owned()).or_default().clone()
    }

    /// The key the screen knows for `chat`: itself, or the chat a new thread stands in for (see [`Entry`])
    fn key_of(&self, chat: &str) -> String {
        let map = self.chats.lock().unwrap();
        if map.contains_key(chat) {
            return chat.to_owned();
        }
        map.iter().find(|(_, e)| *e.thread.lock().unwrap() == chat).map_or_else(|| chat.to_owned(), |(k, _)| k.clone())
    }

    /// The thread of chat `key` when this process knows it: its entry's, else the one it was archived with (`stood`)
    fn thread_of(&self, key: &str) -> Option<String> {
        self.entry(key).map(|e| e.thread.lock().unwrap().clone()).or_else(|| self.stood.lock().unwrap().get(key).cloned())
    }

    /// The running hub, or a new one (the folder is checked first; nothing starts if it is not safe). `since` is
    /// [`Chats::epoch`] when the command came in: after a close since then, it fails with `Closed` and starts nothing,
    /// also when it waited for another start. Blocking: call it from a worker.
    fn hub(&self, since: u64) -> Result<Arc<dyn Engine>, CodexError> {
        let _one = self.opening.lock().unwrap();
        {
            let slot = self.hub.lock().unwrap();
            if self.epoch() != since {
                return Err(CodexError::Closed);
            }
            if let Slot::Ready(hub) = &*slot
                && hub.alive()
            {
                return Ok(hub.clone());
            }
        }
        let folder = codex::app_folder(&self.folder)?;
        let handle = Arc::new(StartHandle::default());
        {
            let mut slot = self.hub.lock().unwrap();
            if self.epoch() != since {
                return Err(CodexError::Closed); // closed while the folder was checked
            }
            *slot = Slot::Starting(handle.clone());
        }
        // S28: Codex text chats get the memory tools only when the build's switch is on (then the stores exist)
        let link = self.memory_stores().map(|(owner, model)| codex::MemoryLink { owner, model, index: self.index.clone(), rules: self.bots.clone() });
        let started = Hub::open_with(&self.program, &folder, DEFAULT_TIMEOUT, &handle, link).map(|hub| hub.with_index(self.index.clone()));
        let mut slot = self.hub.lock().unwrap();
        let ours = matches!(&*slot, Slot::Starting(h) if Arc::ptr_eq(h, &handle));
        match started {
            Ok(hub) if ours => {
                let hub = Arc::new(hub);
                *slot = Slot::Ready(hub.clone());
                drop(slot);
                // chats of the hub that stopped are not open any more: each is resumed when used. A folder chat runs in
                // its own process, which this hub never had: it stays open (Tester #76)
                for entry in self.chats.lock().unwrap().values().filter(|e| e.engine == EngineId::Codex && e.folder.is_none()) {
                    entry.conv.lock().unwrap().take();
                }
                Ok(hub)
            }
            Ok(hub) => {
                hub.close(); // closed while it started
                Err(CodexError::Closed)
            }
            Err(e) => {
                if ours {
                    *slot = Slot::Empty;
                }
                Err(e)
            }
        }
    }

    /// Codex 0.169.0 caches a missing login in the process. Only a hub which has never
    /// authorized a turn can be retired here. Concurrent retries cannot close a confirmed replacement.
    fn retry_sign_in(&self, since: u64) {
        let slot = self.hub.lock().unwrap();
        if self.epoch() == since && let Slot::Ready(hub) = &*slot && hub.signed_out() {
            hub.close();
        }
    }

    fn entry(&self, chat: &str) -> Option<Arc<Entry>> {
        self.chats.lock().unwrap().get(chat).cloned()
    }

    /// The chat's conversation, opened again (Codex resumed) if Codex stopped since. Only one of the hub of the
    /// command's epoch (`since`): after a close since then it is `Closed`, even when a new hub has the chat open.
    /// Blocking.
    fn conversation(&self, entry: &Entry, since: u64) -> Result<Arc<dyn Session>, CodexError> {
        if let Some(conv) = entry.live_since(since)? {
            return Ok(conv);
        }
        if entry.engine == EngineId::Claude {
            return Err(CodexError::ContextLost);
        }
        let thread = entry.thread.lock().unwrap().clone();
        // the one lock a delete and an open of this chat take: its home thread (S18 L4)
        let key = self.chats.lock().unwrap().iter().find(|(_, e)| std::ptr::eq(Arc::as_ptr(e), entry)).map(|(k, _)| k.clone());
        // S33 I3: a thread that stands in for an unsaved chat is told what that chat's own bot may see, never Default's (a chat no
        // longer in the map gets nothing)
        let who = key.as_deref().map_or(crate::bots::Who::NoBot, |k| self.bot_of(k));
        self.serve(&entry.turn, &who);
        let lock = self.open_lock(&key.as_ref().map_or_else(|| thread.clone(), |k| self.lock_thread(k, &thread)));
        let _one = lock.lock().unwrap();
        if let Some(conv) = entry.live_since(since)? {
            return Ok(conv); // opened while this waited
        }
        if entry.folder.is_some() {
            // its folder process stopped (or the chat was released): it is opened again from the record
            let (chat, _) = self.start_folder(since, |ws, handle| {
                match ws.open_chat(&thread, entry.turn.clone(), DEFAULT_TIMEOUT, handle) {
                    Err(CodexError::Missing) if !entry.turn.saved() => {
                        let folder = entry.folder.as_ref().expect("folder").0.clone();
                        ws.new_chat_in(&folder, entry.turn.clone(), DEFAULT_TIMEOUT, handle, |real| self.notes_for(Some(real), &who)).and_then(|c| {
                            if let Some(key) = &key && let Err(e) = self.carry_bot(key, c.conversation.thread_id()) {
                                c.conversation.close();
                                let _ = ws.record().remove(c.conversation.thread_id());
                                return Err(e);
                            }
                            let _ = ws.record().remove(&thread);
                            *entry.thread.lock().unwrap() = c.conversation.thread_id().to_owned();
                            Ok((c, vec![]))
                        })
                    }
                    other => other,
                }
            })?;
            let map = self.chats.lock().unwrap(); // the lock a close takes to close every chat
            if self.epoch() != since {
                drop(map);
                chat.close();
                return Err(CodexError::Closed);
            }
            *entry.conv.lock().unwrap() = Some((chat.clone(), since));
            return Ok(chat);
        }
        let hub = self.hub(since)?;
        let conv = match hub.open_chat_in(&thread, entry.turn.clone(), DEFAULT_TIMEOUT) {
            Ok((conv, _)) => conv,
            // a new chat Codex never saved (no turn of it got a turn id, also when one was sent and Codex died before
            // answering): a new thread stands in for it. A saved one is never replaced.
            Err(CodexError::Missing | CodexError::NotOurs) if !entry.turn.saved() => {
                let conv = hub.new_chat_in(entry.turn.clone(), DEFAULT_TIMEOUT, &self.notes_for(None, &who))?;
                if let Some(key) = &key && let Err(e) = self.carry_bot(key, conv.thread_id()) {
                    conv.close();
                    return Err(e);
                }
                *entry.thread.lock().unwrap() = conv.thread_id().to_owned();
                conv
            }
            Err(e) => return Err(e),
        };
        *entry.conv.lock().unwrap() = Some((conv.clone(), since));
        Ok(conv)
    }

    /// Stops Codex, if it runs, also one still starting (called when the window closes and when the app exits).
    /// Every chat's conversation is closed first, so a turn that runs ends `closed`, not as if Codex died.
    pub fn close(&self) {
        let slot = {
            let mut slot = self.hub.lock().unwrap();
            self.closes.fetch_add(1, Ordering::SeqCst);
            std::mem::replace(&mut *slot, Slot::Empty)
        };
        self.links_cancel(); // S34: after `closes` went up, so a run that takes the slot later sees that
        self.claude.close();
        for start in self.folder_starts.lock().unwrap().drain(..) {
            if let Some(start) = start.upgrade() {
                start.cancel(); // a folder process still starting
            }
        }
        {
            let mut chats = self.chats.lock().unwrap();
            for entry in chats.values() {
                entry.expire_suggestions();
                if let Some(approvals) = entry.approvals() {
                    approvals.close_all(Closed::Quit);
                    approvals.forget();
                }
                // a folder chat's process: its commands end first (`Proc::kill`)
                if let Some((conv, _)) = entry.conv.lock().unwrap().take() {
                    conv.close();
                }
                if let Some(claude) = &entry.claude {
                    claude.close();
                }
            }
            chats.retain(|_, e| e.engine != EngineId::Claude);
        }
        match slot {
            Slot::Ready(hub) => hub.close(),
            Slot::Starting(start) => start.cancel(),
            Slot::Empty => {}
        }
    }

    /// Reserves the turn `label` in `entry` (idle → starting, or `busy`): `chat_send` does this when the command comes
    /// in, before any worker, so a Stop or a release that comes while the chat is still being opened for it is decided
    /// with the turn. A too long text reserves nothing.
    fn reserve(entry: &Entry, label: u64, text: &str) -> Result<TurnGuard, CodexError> {
        if text.len() > codex::MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        let turn = entry.turn.begin(label, DEFAULT_TIMEOUT)?;
        // S36: as the owner typed it, before anything is added; a refused send has changed nothing
        entry.turn.who_cell().keep_typed("", text);
        Ok(turn)
    }

    /// I93: a Codex folder chat's folder passes the guard before every message, and is still the same one: its process
    /// may have run since the folder was last checked. Claude has its own check.
    fn codex_folder_still(&self, entry: &Entry) -> Result<(), CodexError> {
        let (EngineId::Codex, Some((folder, _)), Some(ws)) = (entry.engine, &entry.folder, &self.workspace) else { return Ok(()) };
        // another real folder under the same path (a parent became a link) is said the same way: the screen names the folder
        if ws.guard().folder(folder).map_err(CodexError::FolderRefused)? != *folder {
            return Err(CodexError::FolderRefused(crate::workspace::folder::FolderRefusal::CannotCheck));
        }
        Ok(())
    }

    /// I89: whether folder chat `key` may list and call the owner's MCP servers, as it is now
    fn owners_servers(&self, entry: &Entry, key: &str) -> bool {
        entry.folder.as_ref().is_some_and(|(folder, _)| crate::bots::owners_servers(self.bots.as_deref(), &self.bot_of(key), folder))
    }

    /// Runs the reserved `turn` in `entry`, for a command that came in at `since` (blocking)
    #[cfg(test)]
    fn run(&self, entry: &Entry, since: u64, turn: &TurnGuard, text: &str, on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        self.run_folder(entry, since, turn, 0, text, on_piece, |_| {}, |_| {}, || {}, |_| {}, || {}, || {})
    }

    /// [`Chats::run`] that also passes a folder chat's activity and cards on (`label`: the `chat_send` turn). Every
    /// card of the turn that still waits when it ends is declined.
    #[allow(clippy::too_many_arguments)]
    fn run_folder(
        &self,
        entry: &Entry,
        since: u64,
        turn: &TurnGuard,
        label: u64,
        text: &str,
        on_piece: impl FnMut(&Piece),
        on_activity: impl FnMut(Activity),
        mut on_context: impl FnMut(ContextUse),
        mut on_compacted: impl FnMut(),
        mut on_card: impl FnMut(Card),
        on_restart: impl FnOnce(),
        // the chat has its conversation, and the message has not gone out
        on_ready: impl FnOnce(),
    ) -> Result<Vec<String>, CodexError> {
        if self.epoch() != since {
            return Err(CodexError::Closed); // came in before a close (checked again when its conversation is found)
        }
        self.codex_folder_still(entry)?;
        let previous = entry.folder.as_ref().and_then(|_| entry.live());
        let conv = self.conversation(entry, since)?;
        on_ready();
        let (Some(approvals), Some(ws)) = (entry.approvals(), self.workspace.as_ref()) else {
            // S13: a text chat reports its turn's context use the moment the engine says it, while the turn is still ours
            let mut on_piece = on_piece;
            return conv.run_dyn(turn, text, &mut |event| match event {
                Event::Text(piece) => on_piece(piece),
                Event::Usage(c) => on_context(c),
                Event::Compacted { .. } => on_compacted(),
                Event::Request { responder, .. } => responder.answer(approval::Answer::No),
                Event::Activity(_) | Event::FileChange { .. } => {}
            });
        };
        if !previous.is_some_and(|old| Arc::ptr_eq(&old, &conv)) {
            on_restart(); // the replacement can report its MCP state before this turn ends
        }
        // the turn's file changes by item id: an apply_patch approval shows the real diff of its item (rule 4)
        let items: RefCell<HashMap<String, Vec<Change>>> = RefCell::default();
        let on_activity = RefCell::new(on_activity);
        let mut on_piece = on_piece;
        let blocked = std::cell::Cell::new(0u32); // numbers the Blocked lines of this turn
        let result = conv.run_dyn(turn, text, &mut |event| match event {
            Event::Text(piece) => on_piece(piece),
            Event::FileChange { id, changes } => {
                items.borrow_mut().insert(id, changes);
            }
            Event::Activity(activity) => (on_activity.borrow_mut())(activity),
            Event::Usage(c) => on_context(c), // S13: now, with this turn's number, not when the turn is over
            Event::Compacted { .. } => on_compacted(), // S19: live only, nothing kept
            Event::Request { request, responder, this_turn } => {
                if !this_turn || conv.turns().phase() == codex::Phase::Stopping {
                    return responder.answer(approval::Answer::No); // a request of another turn (one that ended), or after a Stop
                }
                // I84: only Default's Codex chats have the owner's servers. In any other a call is declined with no card,
                // by the bot as it is now (a bot file may have broken while the chat was open). Nor in a bot's folder.
                if entry.engine == EngineId::Codex && matches!(request, approval::Request::Tool { .. }) && !self.owners_servers(entry, approvals.chat()) {
                    return responder.answer(approval::Answer::No);
                }
                let items = items.borrow();
                let cx = Context { guard: ws.guard(), label, items: &items };
                // a Stop of this turn is decided under the cards' lock: after it, no card is made or shown
                let outcome = approvals.request(&request, responder, cx, |card| {
                    conv.turns().hold(Instant::now() + self.card_timeout + CARD_GRACE);
                    on_card(card.clone());
                });
                // rule 3 refused every path with no card: a Blocked line says which and why (S10 PR 4)
                if let Outcome::Blocked(refused) = outcome {
                    for r in refused {
                        blocked.set(blocked.get() + 1);
                        (on_activity.borrow_mut())(r.activity(format!("blocked-{}", blocked.get())));
                    }
                }
            }
        });
        approvals.end_turn(label);
        result
    }

    /// S19: compacts `entry`'s Codex context as a turn of its own (label 0: the chat's turn numbers are the screen's, so
    /// this one takes none). `Busy` while a turn runs; a Claude chat has no such request.
    pub(crate) fn compact(&self, entry: &Entry, since: u64, mut on_context: impl FnMut(ContextUse), mut on_compacted: impl FnMut()) -> Result<(), CodexError> {
        if entry.engine == EngineId::Claude {
            return Err(CodexError::Unsupported);
        }
        let turn = entry.turn.begin(0, DEFAULT_TIMEOUT)?;
        if self.epoch() != since {
            return Err(CodexError::Closed);
        }
        self.conversation(entry, since)?.compact_dyn(&turn, &mut |event| match event {
            Event::Usage(c) => on_context(c),
            Event::Compacted { .. } => on_compacted(),
            _ => {}
        })
    }

    /// [`Chats::reserve`] and [`Chats::run`] at once
    #[cfg(test)]
    fn send(&self, entry: &Entry, since: u64, label: u64, text: &str, on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        let turn = Self::reserve(entry, label, text)?;
        self.run(entry, since, &turn, text, on_piece)
    }

    /// Stop in `entry` for the turn `label` (`None`: whichever runs): also before its conversation is open for the
    /// turn, and before the turn is reserved (see [`Turns`])
    fn stop(&self, entry: &Entry, label: Option<u64>) {
        if let Some(claude) = &entry.claude {
            claude.stop_at(label);
            // a Claude folder chat's waiting cards of the turn it stops (and older ones) are declined
            if let Some(approvals) = entry.approvals() {
                approvals.stop(label.unwrap_or_else(|| entry.turns.load(Ordering::SeqCst)));
            }
            entry.expire_suggestions(); // S26 PR 2: Stop dismisses the notes Claude proposed too
            return;
        }
        entry.expire_suggestions(); // S11: Stop dismisses the notes Codex proposed
        // then the cards of the turn it really stopped, and only those (Lead/Security/Tester #75): a late Stop of an
        // older turn, or one for a turn that has not begun yet, closes no card
        if let (Some(stopped), Some(approvals)) = (Conversation::stop_chat(&entry.turn, label), entry.approvals()) {
            approvals.stop(stopped);
        }
    }
}

impl Chats {
    /// S33 B1: a chat just made whose bot could not be tied is let go as `replace_empty_with_claude` lets one go: no
    /// process, no index row, no map entry, so no Default chat is left behind
    fn discard_new(&self, chat: &str) -> bool {
        if let Some(entry) = self.entry(chat) {
            match &entry.claude {
                Some(session) => session.close(),
                None => {
                    self.release(chat);
                    if let Some((conv, _)) = entry.conv.lock().unwrap().take() {
                        conv.close();
                    }
                }
            }
        }
        // I4: a failed removal is tried once more, and a second failure is told to the caller, never ignored
        let removed = self.index.remove(chat).or_else(|_| self.index.remove(chat)).is_ok();
        self.chats.lock().unwrap().remove(chat);
        removed
    }

    /// The page loaded again (also after its process died), so it holds no chat's turns: every idle chat is let go, and its
    /// next open reads the saved turns. A chat that is answering is left alone and marked for [`Chats::reclaim`].
    pub fn page_loaded(&self) {
        self.links_cancel(); // S34: the page that asked for it is gone
        let keys: Vec<String> = self.chats.lock().unwrap().keys().cloned().collect();
        for key in keys {
            if !self.let_go(&key) {
                self.stale.lock().unwrap().insert(key);
            }
        }
    }

    /// Before an open: a chat marked by [`Chats::page_loaded`] is let go now. While it still answers, the open is refused
    /// (`still_answering`): `loaded: true` would show the new page an empty chat.
    fn reclaim(&self, chat: &str) -> Result<(), ErrorPayload> {
        let key = self.key_of(chat);
        if !self.stale.lock().unwrap().contains(&key) {
            return Ok(());
        }
        if !self.let_go(&key) {
            return Err(claude::error("still_answering", "This chat is still answering").in_chat(chat));
        }
        self.stale.lock().unwrap().remove(&key);
        Ok(())
    }

    fn release(&self, chat: &str) {
        self.let_go(chat);
    }

    /// Lets an idle chat go. `false`: it is answering, or starting to, and stays as it is.
    fn let_go(&self, chat: &str) -> bool {
        let Some(entry) = self.entry(chat) else { return true };
        if let Some(claude) = &entry.claude {
            let idle = claude.release();
            if idle {
                entry.expire_suggestions();
                entry.claude_loaded.store(false, Ordering::SeqCst);
                if let Some(approvals) = entry.approvals() {
                    approvals.close_all(Closed::Released);
                    approvals.forget();
                }
            }
            return idle;
        }
        let mut conv = entry.conv.lock().unwrap();
        // idle → released, decided under the turn's lock (never while a turn has begun, also one still opening). A
        // folder chat's process stops (its commands first); "Allow for this chat" ends with it.
        if conv.as_ref().is_some_and(|(c, _)| c.release()) {
            conv.take();
            entry.expire_suggestions();
            if let Some(approvals) = entry.approvals() {
                approvals.close_all(Closed::Released);
                approvals.forget();
            }
            return true;
        }
        conv.is_none() && !entry.turn.is_busy()
    }
}

#[cfg(test)]
mod tests;
