//! What the commands and events carry to the screen (all plain data, no text from Codex) and the errors it is told.

use super::*;

/// One step of a folder chat's turn (`chat://activity`)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ActivityPayload {
    pub chat: String,
    pub turn: u64,
    #[serde(flatten)]
    pub activity: Activity,
}

/// A card that closed without the owner's answer (`chat://approval-closed`)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ClosedPayload {
    pub chat: String,
    pub turn: u64,
    pub nonce: String,
    pub reason: &'static str,
}

/// One saved folder chat (`chat_folders`)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FolderChatInfo {
    #[serde(flatten)]
    pub info: ChatInfo,
    pub folder: String,
}

/// `chat_folders`: the app's saved folder chats, newest first. `partial` when listing stopped at its time limit
/// before every recorded chat was looked for (the screen says some may be missing).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FolderList {
    pub chats: Vec<FolderChatInfo>,
    pub partial: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PiecePayload {
    pub chat: String,
    pub turn: u64,
    /// Changes when Codex starts another message in the same turn
    pub item: String,
    pub text: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DonePayload {
    pub chat: String,
    pub turn: u64,
    pub text: String,
    pub parts: Vec<String>,
}

/// `chat://context`: how much of the model's context the chat uses (S13), sent when Codex reports it during turn
/// `turn`, so it can come before the turn ends. The screen shows nothing while `window` is absent. Numbers only: no
/// text from Codex.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ContextPayload {
    pub chat: String,
    pub turn: u64,
    pub used: u64,
    pub window: Option<u64>,
}

/// `chat://compacted`: Codex compacted the chat's context during turn `turn` (S19). Only while the chat is open: it is
/// not kept, and nothing from Codex but the fact is sent.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CompactedPayload {
    pub chat: String,
    pub turn: u64,
}

/// `chat://suggestion`: one note Codex proposes for the chat's own scope (S11). `folder` is a folder chat's folder
/// name for the card's title; absent in a text-only chat (all chats).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SuggestionPayload {
    pub chat: String,
    pub turn: u64,
    #[serde(rename = "suggestionId")]
    pub suggestion_id: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// S28: a card the model's tool raised: it is always for all chats (a folder chat's `folder` stays absent) and the card asks "Save to memory for all chats?"
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub model: bool,
    /// S36: a card of `rule_add`: a rule for the chat's bot, answered with `rule_card_accept`
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rule: bool,
    /// S36: the rule this card's one would replace (`rule_card_replace`; `rule_card_accept` keeps both)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaces: Option<crate::bots::Rule>,
    /// S36: on every rule card: may the chat hold text its owner did not type? Read by Rust at the call; the card warns
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside: Option<bool>,
}

/// An open suggestion of one chat
pub(super) struct Suggested {
    pub(super) id: String,
    pub(super) text: String,
    /// S28: a note the model proposed with its tool: Accept saves the text Thoth kept, into the model's store
    pub(super) model: bool,
    /// S36: a rule of the chat's bot, not a note
    pub(super) rule: bool,
    /// S36: the rule it would replace, as it was when the card opened
    pub(super) replaces: Option<crate::bots::Rule>,
}

/// A chat's open suggestions, and how many times they all expired: a turn offers its notes only if none expired
/// since it began, decided under this one lock (Tester #93: a Stop or a release while the turn ends)
#[derive(Default)]
pub(super) struct Open {
    pub(super) list: Vec<Suggested>,
    pub(super) expiries: u64,
}

/// The result of `chat_send`: `parts` are the turn's agent messages in order (more than one after
/// a steer); `text` is the last one, as before S7.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Answer {
    pub turn: u64,
    pub text: String,
    pub parts: Vec<String>,
}

impl Answer {
    pub(super) fn new(turn: u64, parts: Vec<String>) -> Self {
        Self { turn, text: parts.last().cloned().unwrap_or_default(), parts }
    }
}

/// The result of `chat_steer`: the `chat_send` turn the steer joined, and how many of that turn's `parts`
/// come before it (where the screen shows the steer, whatever order the pieces arrived in)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Steered {
    pub turn: u64,
    pub after: usize,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct NewChat {
    pub chat: String,
    /// A folder chat's folder (its real path)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// S33 F1, S35: why the bot's folder was not used (the chat then has none)
    #[serde(rename = "folderSkipped", skip_serializing_if = "Option::is_none")]
    pub folder_skipped: Option<ErrorPayload>,
    /// S35: `folder` is the bot's own
    #[serde(rename = "ownFolder", skip_serializing_if = "std::ops::Not::not")]
    pub own_folder: bool,
}

/// `chat_approve`: what the answer granted (`null` for a decline)
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Approved {
    pub granted: Option<crate::workspace::approvals::Granted>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ChatPage {
    pub chats: Vec<ChatInfo>,
    pub next: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Opened {
    pub chat: String,
    /// Already open here: `turns` is empty, the screen has them
    pub loaded: bool,
    pub turns: Vec<HistoryTurn>,
    /// The last turn number this chat gave a `chat_send` in this run (the screen numbers on from it)
    #[serde(rename = "lastTurn")]
    pub last_turn: u64,
    /// A folder chat's folder (its real path)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Present on Claude chats (`"claude"`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<EngineId>,
    /// Present on Claude chats (one of the 3 allowed Claude models)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// S18 L4: a chat that changed engine shows what it said before, oldest session first; `turns` are the session it is in now
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<Earlier>,
}

/// One session of a chat that changed engine, before the one it is in now
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Earlier {
    pub engine: EngineId,
    pub turns: Vec<HistoryTurn>,
}

/// `chat_handoff`: what Claude was handed when the chat moved to it
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Handoff {
    pub text: String,
    pub bytes: usize,
}

/// `chat_engine_switch`: the chat after it moved to another engine. `chat` is the id the screen uses from now on
/// (it can differ from the one it asked with: a new chat's pane id).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Switched {
    pub chat: String,
    pub engine: EngineId,
    pub model: String,
    /// False when the chat was already in that engine (nothing was done)
    pub changed: bool,
}

/// `chat_capabilities`: what a message sent in a running turn does, per engine (`midturn`, `queue` or `unavailable`)
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct SteerModes {
    pub codex: Steer,
    pub claude: Steer,
}

/// `chat_engine_options`: what the model menu shows for a chat before the owner taps
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SwitchOptions {
    /// May the chat move to Claude now?
    pub claude: bool,
    /// Why not: `folder` (a folder chat keeps its engine), `note` (see `note`), `note_unlisted` (a note it used is not in the note list, so who may see it cannot be checked), `note_history_unknown` (incomplete note history), `claude_not_ready`, `empty` (an empty chat is changed with `chat_new`), `claude` (it is on Claude already), `not_open`, `off` (changing engine is off). The limit of switches is not told here: `chat_engine_switch` answers `switch_limit`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<&'static str>,
    /// `why` is `note`: the title of the note only Codex may see
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A reply is still coming: the screen waits for `chat://done`, then switches
    pub busy: bool,
}

/// `kind` is stable (see [`CodexError::kind`], plus `not_started`, `not_open`); `message` is for people and never
/// holds Codex text.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ErrorPayload {
    pub kind: &'static str,
    pub message: String,
    /// The `chat_send` turn this error ended; absent for other commands
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<u64>,
    /// The chat of an emitted error
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// `unsafe_folder`: the folder to clear
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// `folder_refused`: which rule refused it ([`FolderRefusal::code`]; the screen has the words).
    /// `note_secret_detected` / `note_invalid`: the name of the note's refused field.
    /// `engine_not_allowed`: `note_unlisted`, and then no `note`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<&'static str>,
    /// `engine_not_allowed`: the title of the note that keeps the chat from the other engine (B11)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl From<&CodexError> for ErrorPayload {
    fn from(e: &CodexError) -> Self {
        let path = match e {
            CodexError::UnsafeFolder(path) => Some(path.clone()),
            _ => None,
        };
        let why = match e {
            CodexError::FolderRefused(why) => Some(why.code()),
            _ => None,
        };
        Self { kind: e.kind(), message: e.to_string(), turn: None, chat: None, path, why, note: None }
    }
}

impl ErrorPayload {
    pub(super) fn in_turn(mut self, turn: u64) -> Self {
        self.turn = Some(turn);
        self
    }

    pub(super) fn in_chat(mut self, chat: &str) -> Self {
        self.chat = Some(chat.to_owned());
        self
    }
}

pub(super) fn suggestion_gone() -> ErrorPayload {
    ErrorPayload { kind: "suggestion_gone", message: "this suggestion is no longer open".into(), turn: None, chat: None, path: None, why: None, note: None }
}

pub(super) fn suggestion_not_editable() -> ErrorPayload {
    ErrorPayload { kind: "suggestion_not_editable", message: "a note the model suggested can be saved or dismissed, not edited".into(), turn: None, chat: None, path: None, why: None, note: None }
}

pub(super) fn not_open() -> ErrorPayload {
    ErrorPayload { kind: "not_open", message: "open or start that chat first".into(), turn: None, chat: None, path: None, why: None, note: None }
}

pub(super) fn worker_failed() -> ErrorPayload {
    ErrorPayload { kind: "internal", message: "the chat worker stopped unexpectedly".into(), turn: None, chat: None, path: None, why: None, note: None }
}

pub(super) fn not_waiting() -> ErrorPayload {
    ErrorPayload { kind: "not_waiting", message: "that request no longer waits for an answer".into(), turn: None, chat: None, path: None, why: None, note: None }
}

pub(super) fn no_folder_chats() -> CodexError {
    CodexError::Unsafe("folder chats are not available on this computer")
}
