//! Claude's stream-json boundary.
use crate::codex::{CodexError, ContextUse};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Every Claude model Thoth accepts: the four it offers first (S37), then the earlier ones a chat or a bot may already be on.
/// What the menus offer is the screen's list (`providers.ts`).
pub(crate) const MODELS: [&str; 6] = [
    "claude-fable-5-2",
    "claude-opus-5-6",
    "claude-sonnet-5-6",
    "claude-haiku-5-5",
    "claude-opus-5-5",
    "claude-sonnet-5-5",
];
/// A new Claude chat or bot when neither the owner nor the bot says
pub(crate) const DEFAULT_MODEL: &str = "claude-sonnet-5-6";
/// What the engine runs where no one picks a model
pub(crate) const ENGINE_MODEL: &str = "claude-haiku-5-5";

pub(crate) fn is_allowed_model(model: &str) -> bool {
    MODELS.contains(&model)
}

/// The Thinking levels of a Claude model, in the order the slider shows them, and the model's own default (S23). The
/// CLI 2.1.309 lists the same five levels for every model alias (0-token probe, `initialize` answer) and reports
/// no default. The defaults are the CLI's own: the model catalog Anthropic serves to Claude Code (cached at
/// `~/.claude/cache/model-catalog/*-cc.json`, `runtime.default_effort`, read 2026-12-17) says `medium` for all three models.
/// The catalog is served, so it can change later; CLI 2.1.332 picks the level as: the user's setting, a remote flag, the
/// catalog's `default_effort`, then `high`. (The API docs' `high` for Sonnet is not what the CLI starts at.) The same
/// cache, read 2027-01-01, says `medium` for Fable 5.2, Opus 5.6 and Sonnet 5.6 too, and the CLI takes all five levels for
/// them (S37 probe, CLI 2.1.358). A model of
/// [`MODELS`] without a row here has no level to choose (`levels` empty); a test keeps the two lists together.
pub(crate) const LEVELS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
pub(crate) const MODEL_EFFORTS: [(&str, &[&str], &str); 6] = [
    ("claude-fable-5-2", &LEVELS, "medium"),
    ("claude-opus-5-6", &LEVELS, "medium"),
    ("claude-sonnet-5-6", &LEVELS, "medium"),
    ("claude-haiku-5-5", &LEVELS, "medium"),
    ("claude-opus-5-5", &LEVELS, "medium"),
    ("claude-sonnet-5-5", &LEVELS, "medium"),
];

/// The levels `model` takes (none for a model that is not in the table)
pub(crate) fn levels_of(model: &str) -> &'static [&'static str] {
    MODEL_EFFORTS.iter().find(|(m, _, _)| *m == model).map_or(&[], |(_, levels, _)| *levels)
}

/// Whether `level` is one of `model`'s levels. The one check before a level reaches a command line or a control request:
/// the CLI itself answers `success` to `apply_flag_settings` for any text, and only warns on stderr (which Thoth drops) for
/// a bad `--effort`, so nothing but this list says a level is real.
pub(crate) fn is_allowed_effort(model: &str, level: &str) -> bool {
    levels_of(model).contains(&level)
}

/// The list `claude_models_list` answers, in the shape of Codex's (`ModelInfo`): no text for the screen but the names
pub(crate) fn model_list() -> Vec<crate::codex::models::ModelInfo> {
    use crate::codex::models::{EffortInfo, ModelInfo};
    let name = |id: &str| match id {
        "claude-fable-5-2" => "Claude Fable 5.2",
        "claude-opus-5-6" => "Claude Opus 5.6",
        "claude-sonnet-5-6" => "Claude Sonnet 5.6",
        "claude-opus-5-5" => "Claude Opus 5.5",
        "claude-sonnet-5-5" => "Claude Sonnet 5.5",
        _ => "Claude Haiku 5.5",
    };
    MODEL_EFFORTS
        .iter()
        .map(|(id, levels, default)| ModelInfo {
            id: (*id).to_owned(),
            name: name(id).to_owned(),
            description: None,
            default_effort: Some((*default).to_owned()),
            is_default: *id == DEFAULT_MODEL,
            efforts: levels.iter().map(|l| EffortInfo { effort: (*l).to_owned(), description: None }).collect(),
        })
        .collect()
}

// The pinned CLI also loads optional product plugins without user settings.
// CLI 2.1.358 (S37) turns four more on by itself, even with `--safe-mode`; all four must be off, one left on still loads them.
// `switchModelsOnFlag: false`: a flagged message is never sent to another model (with the env in `runtime`, S37).
// Managed policy may still load plugins, in which case the init gate refuses the session.
// `autoMemoryEnabled: false` (the name is in the pinned CLI 2.1.309; its meaning, "false, Claude will not read or write the
// auto-memory directory", was read from a 2.1.332 CLI) keeps the CLI from saving what a chat says, notes included, into its own memory (S18 B8).
const TEXT_SETTINGS: &str = r#"{
    "autoMemoryEnabled": false,
    "cleanupPeriodDays": 36500,
    "disableClaudeAiConnectors": true,
    "syncClaudeAiPlugins": false,
    "syncClaudeAiSkills": false,
    "switchModelsOnFlag": false,
    "enabledPlugins": {
        "cc-plugin-agents-md@builtin": false,
        "cc-plugin-plugin-authoring@builtin": false,
        "cc-plugin-privacy@builtin": false,
        "cc-plugin-flag-gate@builtin": false,
        "cc-plugin-flag@builtin": false,
        "cc-plugin-verbs@builtin": false
    }
}"#;

fn valid_model_and_session(model: &str, session: &str) -> Result<(), CodexError> {
    if !crate::codex::valid_id(session)
        || model.starts_with('-')
        || model.is_empty()
        || model.len() > 128
        || !model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b'.')
    {
        return Err(CodexError::Protocol("invalid Claude model or session"));
    }
    Ok(())
}

/// Fixed text-only command arguments. The cwd is a fixed, private, empty read-only directory.
#[cfg(test)]
pub(crate) fn text_args(model: &str, session: &str, resume: bool, effort: Option<&str>) -> Result<Vec<String>, CodexError> {
    text_args_with(model, session, resume, effort, false)
}

/// The text-only arguments; with `memory` (S28) the permission flags of a folder chat instead of `--permission-prompts none`,
/// because that flag denies every tool before the host sees it, and the three memory tools need the host's one-use allow.
/// `--tools ""` stays: the CLI has no tool of its own in this chat.
pub(crate) fn text_args_with(model: &str, session: &str, resume: bool, effort: Option<&str>, memory: bool) -> Result<Vec<String>, CodexError> {
    valid_model_and_session(model, session)?;
    let session_flag = if resume { "--resume" } else { "--session-id" };
    let effort = effort_args(model, effort)?;
    Ok([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--safe-mode",
        "--setting-sources",
        "",
        "--settings",
        TEXT_SETTINGS,
        "--strict-mcp-config",
        "--mcp-config",
        r#"{"mcpServers":{}}"#,
        "--tools",
        "",
    ]
    .into_iter()
    .chain(if memory {
        // the init gate of a chat with tools wants no slash command and no skill, so the CLI's are off here as in a folder chat (without this
        // flag the first Claude chat with memory on never got past the gate: "Claude closed this chat")
        ["--disable-slash-commands", "--permission-mode", FOLDER_MODE, "--permission-prompts", "host", "--permission-prompt-tool", "stdio"].as_slice()
    } else {
        ["--permission-prompts", "none"].as_slice()
    }.iter().copied())
    .chain(["--model", model, session_flag, session])
    .map(str::to_owned)
    .chain(effort)
    .collect())
}

/// `--effort <level>` for a pick, nothing for none; a level that is not the model's is refused (S23)
fn effort_args(model: &str, effort: Option<&str>) -> Result<Vec<String>, CodexError> {
    match effort {
        None => Ok(Vec::new()),
        Some(level) if is_allowed_effort(model, level) => Ok(vec!["--effort".to_owned(), level.to_owned()]),
        Some(_) => Err(CodexError::Protocol("invalid Claude effort")),
    }
}

/// What a folder chat may use (S17 Approach 2); `Edit` and `Write` only through the owner's card, never `Bash`.
pub(crate) const FOLDER_TOOLS: [&str; 5] = ["Read", "Edit", "Write", "Glob", "Grep"];
/// The permission mode of a folder chat, written out on the command line and checked at `system/init`
pub(crate) const FOLDER_MODE: &str = "default";
/// The tools a `permissions.deny` rule of the folder settings names
/// The two texts the CLI writes itself when a turn is stopped (plain, and while a tool was running). Never the owner's words.
/// S25: the one command line Rust ever writes for the owner: the bare compaction, a constant. It is written only by a compaction turn
/// ([`super::process::Transport::turn_asking`] with `compaction`), never from the screen's text (`chat_send` refuses a command-shaped text).
pub(super) const COMPACT: &str = "/compact";

const INTERRUPT_MARKERS: [&str; 2] = ["[Request interrupted by user]", "[Request interrupted by user for tool use]"];

/// Whether a user text is exactly one of the CLI's own stop markers (a whole-text match, never a substring)
pub(super) fn is_interrupt_marker(text: &str) -> bool {
    INTERRUPT_MARKERS.contains(&text)
}

/// The model name the CLI writes on a message that it made up itself ("No response requested." after a Stop): the marker of
/// such a message is this model, never its text, so the owner's own words can say anything. Nothing of it is shown
pub(super) const SYNTHETIC_MODEL: &str = "<synthetic>";

const DENY_TOOLS: [&str; 5] = ["Read", "Edit", "Write", "Glob", "Grep"];

/// The settings of a folder chat, built here and given with `--settings`; `--setting-sources ""` leaves nothing else
/// to configure the CLI. `deny` (the account dir, the data dir and the protected places of the home) is refused to
/// every file tool, as a path and as a tree. A path that cannot be written as a rule safely is refused whole.
fn folder_settings(deny: &[PathBuf]) -> Result<String, CodexError> {
    let mut rules = Vec::new();
    for path in deny {
        let text = path
            .to_str()
            .filter(|t| t.starts_with('/') && !t.contains(['(', ')', '*', '?', '[', ']', '{', '}', '\\', '\n', '\0']))
            .ok_or(CodexError::Protocol("a protected path cannot be written as a rule"))?;
        let text = text.trim_end_matches('/');
        for tool in DENY_TOOLS {
            rules.push(format!("{tool}(/{text})")); // `//abs` is an absolute path in a rule
            rules.push(format!("{tool}(/{text}/**)"));
        }
    }
    let mut settings: Value = serde_json::from_str(TEXT_SETTINGS).map_err(|_| CodexError::Protocol("settings"))?;
    settings["permissions"] = serde_json::json!({ "deny": rules });
    Ok(settings.to_string())
}

/// Fixed command arguments of a read-only folder chat. Nothing of the folder (its settings, `.mcp.json`, `CLAUDE.md`,
/// hooks) can change them: they are the same for every folder, except the deny rules, which come from the app.
pub(crate) fn folder_args(model: &str, session: &str, resume: bool, deny: &[PathBuf], effort: Option<&str>) -> Result<Vec<String>, CodexError> {
    valid_model_and_session(model, session)?;
    let effort = effort_args(model, effort)?;
    let session_flag = if resume { "--resume" } else { "--session-id" };
    let settings = folder_settings(deny)?;
    Ok([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--safe-mode",
        "--disable-slash-commands",
        "--setting-sources",
        "",
        "--settings",
        &settings,
        "--strict-mcp-config",
        "--mcp-config",
        r#"{"mcpServers":{}}"#,
        "--tools",
        &FOLDER_TOOLS.join(","),
        "--permission-mode",
        FOLDER_MODE,
        "--permission-prompts",
        "host",
        "--permission-prompt-tool",
        "stdio",
        "--model",
        model,
        session_flag,
        session,
    ]
    .into_iter()
    .map(str::to_owned)
    .chain(effort)
    .collect())
}

/// The `initialize` request; the SDK MCP servers a chat serves are the only difference from a chat without (S21 §1): `thoth`
/// with commands or memory on, and the owner's servers that Thoth started itself and that passed (`servers`, S27)
pub(super) fn initialize(thoth: bool, servers: &[String]) -> String {
    let mut request = serde_json::json!({"subtype":"initialize"});
    let names: Vec<&str> = thoth.then_some(super::mcp::SERVER).into_iter().chain(servers.iter().map(String::as_str)).collect();
    if !names.is_empty() {
        request["sdkMcpServers"] = serde_json::json!(names);
    }
    serde_json::json!({"type":"control_request", "request_id":"init", "request":request}).to_string()
}
/// The answer to an `mcp_message`: the JSON-RPC message of the server `thoth`
pub(super) fn mcp_response(request_id: &str, message: &Value) -> String {
    serde_json::json!({"type":"control_response", "response":{"subtype":"success", "request_id":request_id,
        "response":{"mcp_response":message}}}).to_string()
}
/// The answer to an `mcp_message` that cannot be answered as JSON-RPC (an unknown server, a message too large)
pub(super) fn mcp_refused(request_id: &str, why: &str) -> String {
    serde_json::json!({"type":"control_response", "response":{"subtype":"error", "request_id":request_id, "error":why}}).to_string()
}
/// The id of the one `apply_flag_settings` request a process is sent at a time (the answer is read before the message goes)
pub(super) const EFFORT_REQUEST: &str = "effort";
/// Changes the Thinking level of the running process from its next message (SDK `applyFlagSettings`); `level` is checked
/// by the caller ([`is_allowed_effort`]), here it only is a plain JSON string
pub(super) fn apply_effort(level: &str) -> String {
    serde_json::json!({"type":"control_request", "request_id":EFFORT_REQUEST,
        "request":{"subtype":"apply_flag_settings", "settings":{"effortLevel":level}}}).to_string()
}
/// The id of the one `get_context_usage` request a process is asked after a turn (S25 PR 1b). Its answer is told apart by this
/// id wherever it comes ([`Message::Context`]), so one that is late never reads as an unknown control response
pub(super) const CONTEXT_REQUEST: &str = "ctx";
/// Asks the CLI how much of the model's context the chat uses now and how large the window is (SDK `getContextUsage`: no model
/// call, no user text in it)
pub(super) fn context_usage() -> String {
    serde_json::json!({"type":"control_request", "request_id":CONTEXT_REQUEST, "request":{"subtype":"get_context_usage"}}).to_string()
}
/// The most a token count of the CLI can be and still be a count the screen can show (a JavaScript safe integer)
const MAX_TOKENS: u64 = (1 << 53) - 1;
/// The tokens used and the window of an answer to [`context_usage`]. Both must be whole counts and the window above zero;
/// anything else is no answer (the ring shows nothing, a window is never guessed: S13). `autoCompactThreshold` and
/// `rawMaxTokens` are not read: the window is `maxTokens`, the one the CLI measures its own use against
fn context_of(response: &Value) -> Option<ContextUse> {
    let used = response["totalTokens"].as_u64().filter(|v| *v <= MAX_TOKENS)?;
    let window = response["maxTokens"].as_u64().filter(|v| (1..=MAX_TOKENS).contains(v))?;
    Some(ContextUse { used, window: Some(window) })
}
pub(super) fn interrupt() -> String {
    serde_json::json!({"type":"control_request", "request_id":"interrupt", "request":{"subtype":"interrupt"}}).to_string()
}
/// The answer to a `can_use_tool` request that is refused; `interrupt` (a Stop) also ends the turn
pub(super) fn tool_denied(request_id: &str, reason: &str, interrupt: bool) -> String {
    let mut response = serde_json::json!({"behavior":"deny", "message":reason});
    if interrupt {
        response["interrupt"] = true.into();
    }
    serde_json::json!({"type":"control_response", "response":{"subtype":"success", "request_id":request_id, "response":response}}).to_string()
}
/// The answer to a `can_use_tool` request the owner allowed: no `updatedInput` and no `updatedPermissions`, so the tool
/// runs with the input the card showed and nothing is remembered by the CLI (S17 Approach 5)
pub(super) fn tool_allowed(request_id: &str) -> String {
    serde_json::json!({"type":"control_response", "response":{"subtype":"success", "request_id":request_id,
        "response":{"behavior":"allow"}}}).to_string()
}
pub(super) fn user(text: &str, session: &str) -> String {
    serde_json::json!({"type":"user", "message":{"role":"user", "content":text}, "parent_tool_use_id":null, "session_id":session}).to_string()
}

#[derive(Debug, PartialEq)]
pub(super) enum Message {
    Init,
    ControlResponse { request_id: String, ok: bool },
    /// The answer to `get_context_usage` ([`CONTEXT_REQUEST`]): the use and the window, or `None` for an error answer, one
    /// with no numbers, or numbers that are not counts
    Context(Option<ContextUse>),
    Text(String),
    /// A folder chat's tool asks for permission (`can_use_tool`); only a folder decoder gives this. `use_id` is the
    /// request's `tool_use_id`: `None` when it has none or an odd one (the request is then refused)
    ToolRequest { id: String, use_id: Option<String>, tool: String, input: Value },
    /// A message of the SDK MCP server `thoth` (a chat with commands on only). `flaw` says why it cannot be answered
    /// (too large, a duplicate key); `use_id` is a `tool_use_id` the request itself carries
    Mcp { request_id: String, server: String, message: Value, use_id: Option<Value>, flaw: Option<&'static str> },
    /// The row of a command on the screen. Made by the host while it runs one, never by the decoder
    Activity(crate::workspace::Activity),
    Usage(ContextUse),
    /// `system/status` `compacting`: the CLI is compacting (it says so again every 30 s while it works)
    Compacting,
    /// A compaction that Rust asked for ended `compact_result: failed` (S25). The CLI's own text (`compact_error`) is never kept
    CompactFailed,
    /// `system/compact_boundary` (S25): the context was compacted, by Rust's request or by the CLI itself (`auto`). `pre` is
    /// `pre_tokens`; `post_tokens` is not read: in the probe it was 521 while the CLI itself counted 3150 afterwards (F5-3)
    Compacted { pre: Option<u64> },
    Result(String),
    Failure(&'static str),
    /// An `api_retry` that says the sign-in is no good. Not the end of the turn's lines: the assistant and result lines
    /// still follow, so a drain or an interrupt keeps reading to the result; a turn that is running ends as SIGNED_OUT
    AuthRetry,
    Ignore,
}

/// The reason of a turn that ended because Claude's own sign-in is no longer good (an expired or revoked token): the
/// status check only sees that the login file exists, so this is the one place the app learns it. The text of the
/// error (it can name the token) is never kept or shown
pub(crate) const SIGNED_OUT: &str = "authentication_failed";

/// The reason of a turn whose message the model's safeguards declined. The switch to another model is off, so the turn ends
pub(crate) const REFUSED: &str = "refusal";

/// Claude says `authentication_failed` in three places: `system/api_retry` (`error`), `assistant` (`error`) and a failed
/// `result` (the same `error`, an `api_error_status` of 401, or the CLI's own "Failed to authenticate" text)
fn auth_failed(value: &Value) -> bool {
    value["error"].as_str() == Some(SIGNED_OUT)
}

/// Where a compaction that Rust itself asked for is (S25, R9). The CLI answers a typed `/compact` with the records in F5's
/// order: `status compacting`, `status compact_result`, a second `init`, `compact_boundary`, a `user` record it made
/// itself (`isSynthetic`), a `user` record that echoes it (`isReplay`), `result`. A `user` record is a hard stop in a text
/// chat (it could be a tool's), so these two are taken only in this order, after the boundary, and only here
#[derive(Clone, Copy, Debug, PartialEq)]
enum Compact {
    /// Not asked: every `user` record is refused
    No,
    /// The CLI compacted by itself (`auto`): its one summary record may follow
    Auto,
    /// Rust wrote its compaction line; the boundary is not here yet
    Asked,
    Boundary,
    Summary,
    Echo,
}

pub(super) struct Decoder {
    compact: Compact,
    initialized: bool,
    failed: bool,
    model: String,
    cwd: PathBuf,
    session: String,
    input_tokens: Option<u64>,
    content_seen: bool,
    /// S34: model requests seen so far (`message_start`), and the input tokens of the last one
    requests: u32,
    interrupt_marker_pending: bool,
    /// S37: the one record of a refusal's second try has come (`refusal_retry`)
    refusal_retried: bool,
    /// A read-only folder chat: its own init gate, and its tools' records and permission requests are read
    folder: bool,
    /// A folder chat with commands on: also the SDK MCP server `thoth` and its one tool (the commands init gate)
    commands: bool,
    /// S27: the owner's servers that Thoth started for this chat, and the model's names of their tools (`mcp__<server>__<tool>`);
    /// both are set before `initialize` is written and are what the init gate and the tool gate hold the CLI to
    servers: Vec<String>,
    server_tools: Vec<String>,
    /// S28: the chat has the three memory tools of `thoth` (text-only or folder): its init gate is exact, and its tool records are read
    memory: bool,
    /// S36: and `rule_add` with them
    rules: bool,
    /// S28: a tool of this chat that is not a memory tool was used (a file, a command, an owner server): the chat has seen outside content
    outside: bool,
}

impl Decoder {
    /// S34: how many model requests the stream has shown, and the input tokens of the last one
    pub(super) fn requests(&self) -> (u32, Option<u64>) {
        (self.requests, self.input_tokens)
    }
    pub(super) fn new(model: &str, cwd: PathBuf, session: &str) -> Self {
        Self {
            compact: Compact::No,
            initialized: false,
            failed: false,
            model: model.to_owned(),
            cwd,
            session: session.to_owned(),
            input_tokens: None,
            content_seen: false,
            requests: 0,
            interrupt_marker_pending: false,
            refusal_retried: false,
            folder: false,
            commands: false,
            servers: Vec::new(),
            server_tools: Vec::new(),
            memory: false, rules: false,
            outside: false,
        }
    }

    /// S28: this chat has the memory tools
    pub(super) fn set_memory(&mut self) {
        self.memory = true;
    }

    /// S36: and `rule_add` with them
    pub(super) fn set_rules(&mut self) {
        self.rules = true;
    }

    /// Did a tool other than the memory tools show up since this was last asked? Read once, then false. The host reads it after each
    /// line and marks the chat before the same message's `memory_save` is handled
    pub(super) fn take_outside(&mut self) -> bool {
        std::mem::take(&mut self.outside)
    }

    /// Does this chat have tools of its own to read (a folder, or the memory tools)?
    fn tools_on(&self) -> bool {
        self.folder || self.memory
    }

    /// A `tool_use` of this chat's own, by the name the model sees; one that is not a memory tool marks the chat as having seen outside content
    fn own_tool_use(&mut self, name: &str) -> bool {
        let own = self.own_tool_name(name);
        if own && !(self.memory && super::mcp::memory_bare(name, self.rules).is_some()) {
            self.outside = true;
        }
        own
    }

    /// The servers and tools of this chat's bridge (S27), fixed before the CLI is asked to start; nothing else is accepted
    pub(super) fn expect_servers(&mut self, servers: Vec<String>, tools: Vec<String>) {
        self.servers = servers;
        self.server_tools = tools;
    }

    /// Does this chat serve any SDK MCP server (`thoth` or the owner's)?
    fn mcp(&self) -> bool {
        self.commands || self.memory || !self.servers.is_empty()
    }

    /// The decoder of a read-only folder chat in `cwd` (the folder's real path)
    pub(super) fn for_folder(model: &str, cwd: PathBuf, session: &str) -> Self {
        Self { folder: true, ..Self::new(model, cwd, session) }
    }

    /// The decoder of a folder chat with commands on: the folder's, and `thoth` with its tool
    pub(super) fn for_commands(model: &str, cwd: PathBuf, session: &str) -> Self {
        Self { folder: true, commands: true, ..Self::new(model, cwd, session) }
    }

    /// A tool of this chat's own: the file tools, with commands on `run_command` of `thoth`, and the tools of the bridge's start list
    fn own_tool_name(&self, name: &str) -> bool {
        (self.folder && FOLDER_TOOLS.contains(&name))
            || (self.memory && super::mcp::memory_bare(name, self.rules).is_some())
            || (self.commands && name == super::mcp::FULL_TOOL) || self.server_tools.iter().any(|t| t == name)
    }

    pub(super) fn start_turn(&mut self) {
        self.compact = Compact::No;
        self.input_tokens = None;
        self.content_seen = false;
        self.interrupt_marker_pending = false;
        self.refusal_retried = false;
    }

    /// S25: the turn that has begun is a compaction that Rust asked for; the host calls it right after `start_turn`
    pub(super) fn compaction_asked(&mut self) {
        self.compact = Compact::Asked;
    }

    /// One of the two `user` records of a compaction Rust asked for (see [`Compact`]); false for anything else, which stays a hard stop
    fn compaction_user(&mut self, record: &Value) -> bool {
        let (flag, next) = match self.compact {
            Compact::Boundary => ("isSynthetic", Compact::Summary),
            Compact::Summary => ("isReplay", Compact::Echo),
            Compact::Auto => ("isSynthetic", Compact::No),
            _ => return false,
        };
        // text only: a tool's result or any other block is never taken, and a record with no content says nothing
        let text_only = match &record["message"]["content"] {
            Value::String(_) => true,
            Value::Array(parts) => !parts.is_empty() && parts.iter().all(|part| part["type"] == "text"),
            _ => false,
        };
        // the keys a CLI's replay record has (2.1.332 binary text; the interrupt marker's list plus the two flags); any other key is not this record
        let keys = record.as_object().is_some_and(|r| {
            r.keys().all(|k| matches!(k.as_str(), "type" | "message" | "session_id" | "parent_tool_use_id" | "uuid" | "timestamp" | "isSynthetic" | "isReplay" | "origin" | "file_attachments" | "local_command_run"))
        });
        // CLI 2.1.358 names the command on its replay record: only that record, and only our own `/compact`
        let run = record.get("local_command_run").is_none_or(|run| {
            flag == "isReplay" && run.as_object().is_some_and(|r| r.len() == 2) && run["command"] == "compact" && run["args"].is_string()
        });
        let ok = keys
            && run
            && record[flag] == true
            && record["session_id"] == self.session
            && record["message"]["role"] == "user"
            && record.get("parent_tool_use_id").is_none_or(Value::is_null)
            && text_only;
        if ok {
            self.compact = next;
        }
        ok
    }

    /// S37: after a safeguard refusal CLI 2.1.358 tries the same model once more (switching is off) and writes this
    /// record for it. Once a turn, text only, and only these keys; the turn then ends with its own `result`
    fn refusal_retry(&mut self, record: &Value) -> bool {
        let text_only = record["message"]["content"].as_array().is_some_and(|parts| !parts.is_empty() && parts.iter().all(|part| part["type"] == "text"));
        let ok = !self.refusal_retried
            && record.as_object().is_some_and(|r| {
                r.keys().all(|k| matches!(k.as_str(), "type" | "message" | "session_id" | "parent_tool_use_id" | "uuid" | "timestamp" | "isSynthetic" | "refusal_retry" | "refused_message_id"))
            })
            && record["isSynthetic"] == true
            && record["refusal_retry"] == true
            && record["refused_message_id"].is_string()
            && record["session_id"] == self.session
            && record["message"]["role"] == "user"
            && record.get("parent_tool_use_id").is_none_or(Value::is_null)
            && text_only;
        self.refusal_retried |= ok;
        ok
    }

    /// S37: the model that answers is the one this process was started with, or the turn stops before its text is shown.
    /// `<synthetic>` is a line the CLI wrote itself; a dated name of the same model (`-20270101`) is the same model
    fn check_model(&self, message: &Value) -> Result<(), CodexError> {
        let same = |got: &str| {
            got == "<synthetic>"
                || got.strip_prefix(self.model.as_str()).is_some_and(|date| {
                    date.is_empty() || (date.len() == 9 && date.starts_with('-') && date[1..].bytes().all(|b| b.is_ascii_digit()))
                })
        };
        match message["model"].as_str() {
            Some(got) if !same(got) => Err(CodexError::Unsafe("Claude answered with another model")),
            _ => Ok(()),
        }
    }

    pub(super) fn interrupt_sent(&mut self) {
        self.interrupt_marker_pending = true;
    }

    pub(super) fn read(&mut self, line: &str) -> Result<Message, CodexError> {
        if self.failed {
            return Err(CodexError::Protocol("Claude decoder closed"));
        }
        let result = self.read_inner(line);
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    fn read_inner(&mut self, line: &str) -> Result<Message, CodexError> {
        if line.len() > 1_048_576 {
            return Err(CodexError::Protocol("Claude message too large"));
        }
        let value: Value =
            serde_json::from_str(line).map_err(|_| CodexError::Protocol("invalid Claude JSON"))?;
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .ok_or(CodexError::Protocol("missing Claude message type"))?;
        // CLI 2.1.333+ may send this while nothing has happened yet; after init it falls through to `Ignore` anyway
        if !self.initialized && value == serde_json::json!({"type": "keep_alive"}) {
            return Ok(Message::Ignore);
        }
        if value
            .get("parent_tool_use_id")
            .is_some_and(|id| !id.is_null())
        {
            return Err(CodexError::Unsafe(
                "Claude emitted a tool-associated message",
            ));
        }
        if kind == "user" && self.initialized && self.interrupt_marker_pending
            && value["session_id"] == self.session
            && value.get("parent_tool_use_id").is_some_and(Value::is_null)
            && INTERRUPT_MARKERS.iter().any(|marker| value["message"] == serde_json::json!({
                "role": "user",
                "content": [{"type": "text", "text": marker}],
            }))
            && value.as_object().is_some_and(|record| record.keys().all(|key| {
                matches!(key.as_str(), "type" | "message" | "session_id"
                    | "parent_tool_use_id" | "uuid" | "timestamp" | "isSynthetic")
            }))
        {
            // The SDK can emit its own interruption message while Stop drains the result.
            self.interrupt_marker_pending = false;
            return Ok(Message::Ignore);
        }
        if self.tools_on() && self.initialized {
            // what a chat's own tools report back: a record of what a tool read, never an instruction to the app
            let results_only = kind == "user"
                && value["message"]["content"].as_array().is_some_and(|parts| {
                    !parts.is_empty() && parts.iter().all(|part| part["type"] == "tool_result")
                });
            if results_only || matches!(kind, "tool_result" | "tool_progress" | "tool_use_summary") {
                self.content_seen = true;
                return Ok(Message::Ignore);
            }
        }
        if kind == "user" && self.initialized && (self.compaction_user(&value) || self.refusal_retry(&value)) {
            return Ok(Message::Ignore);
        }
        if matches!(
            kind,
            "user" | "tool_result" | "tool_progress" | "tool_use_summary"
        ) || (kind == "system"
            && value
                .get("subtype")
                .and_then(Value::as_str)
                .is_some_and(|s| s.starts_with("hook_")))
        {
            #[cfg(test)]
            if std::env::var_os("THOTH_CLAUDE_SMOKE_DATA").is_some() {
                let category = match kind {
                    "user" if value["message"]["content"].as_array().is_some_and(|parts| {
                        parts.iter().any(|part| part["text"].as_str().is_some_and(is_interrupt_marker))
                    }) => "interrupt marker",
                    "user" => "other user record",
                    "system" => "hook event",
                    _ => "tool event",
                };
                eprintln!("Claude refused {category}; expecting interrupt marker: {}", self.interrupt_marker_pending);
            }
            return Err(CodexError::Unsafe("Claude emitted a tool or hook event"));
        }
        if kind == "control_request" {
            // only a folder chat asks to use a tool; any other request is refused
            let request = &value["request"];
            let id = value["request_id"].as_str().filter(|v| {
                !v.is_empty() && v.len() <= 128 && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            });
            if self.mcp() && request["subtype"].as_str() == Some("mcp_message") {
                // the server `thoth` talks before `system/init` too (its handshake), so this needs no init
                let Some(id) = id else {
                    return Err(CodexError::Unsafe("Claude requested a control operation"));
                };
                let flaw = if line.len() > super::mcp::MAX_MESSAGE_BYTES {
                    Some("the message is too large")
                } else if super::mcp::has_duplicate_key(line) {
                    Some("the message has a key twice")
                } else {
                    None
                };
                return Ok(Message::Mcp {
                    request_id: id.to_owned(),
                    server: request["server_name"].as_str().unwrap_or_default().to_owned(),
                    message: if flaw.is_some() { Value::Null } else { request["message"].clone() },
                    use_id: request.get("tool_use_id").cloned(),
                    flaw,
                });
            }
            let twice = self.mcp() && super::mcp::has_duplicate_key(line);
            return match (self.tools_on() && self.initialized, id, request["subtype"].as_str(), request["tool_name"].as_str()) {
                (true, Some(id), Some("can_use_tool"), Some(tool)) if request["input"].is_object() => {
                    self.content_seen = true;
                    // a request that names a key twice has no id: it is refused
                    let use_id = request["tool_use_id"].as_str().filter(|v| {
                        !twice && !v.is_empty() && v.len() <= 128 && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
                    });
                    Ok(Message::ToolRequest { id: id.to_owned(), use_id: use_id.map(str::to_owned), tool: tool.to_owned(), input: request["input"].clone() })
                }
                _ => Err(CodexError::Unsafe("Claude requested a control operation")),
            };
        }
        if kind == "control_response" {
            let response = value
                .get("response")
                .and_then(Value::as_object)
                .ok_or(CodexError::Protocol("invalid Claude control response"))?;
            let request_id = response
                .get("request_id")
                .and_then(Value::as_str)
                .filter(|v| {
                    v.len() <= 64
                        && v.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
                })
                .ok_or(CodexError::Protocol("invalid Claude request id"))?;
            let subtype = response
                .get("subtype")
                .and_then(Value::as_str)
                .ok_or(CodexError::Protocol("invalid Claude control response"))?;
            if subtype != "success" && subtype != "error" {
                return Err(CodexError::Protocol("invalid Claude control response"));
            }
            if request_id == CONTEXT_REQUEST {
                return Ok(Message::Context(if subtype == "success" { response.get("response").and_then(context_of) } else { None }));
            }
            return Ok(Message::ControlResponse {
                request_id: request_id.to_owned(),
                ok: subtype == "success",
            });
        }
        if kind == "system" && value.get("subtype").and_then(Value::as_str) == Some("init") {
            if self.content_seen {
                return Err(CodexError::Protocol("Claude init after content"));
            }
            let empty = |name: &str| {
                value
                    .get(name)
                    .and_then(Value::as_array)
                    .is_some_and(Vec::is_empty)
            };
            let optional_empty = |name: &str| {
                value
                    .get(name)
                    .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
            };
            if self.tools_on() && !self.folder_init_ok(&value) {
                return Err(CodexError::Unsafe("Claude init does not match safe configuration"));
            }
            let cwd = value
                .get("cwd")
                .and_then(Value::as_str)
                .map(Path::new)
                .and_then(|p| std::fs::canonicalize(p).ok());
            if !crate::codex::valid_id(&self.session)
                || self.model.is_empty()
                || self.model.starts_with('-')
                || self.model.len() > 128
                || !self
                    .model
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b'.')
                || value.get("model").and_then(Value::as_str) != Some(self.model.as_str())
                || value.get("session_id").and_then(Value::as_str) != Some(self.session.as_str())
                || cwd.as_deref() != Some(self.cwd.as_path())
                || (!self.tools_on() && !empty("tools"))
                || (!self.mcp() && !empty("mcp_servers"))
                || !empty("plugins")
                || !optional_empty("agents")
            {
                #[cfg(test)]
                if std::env::var_os("THOTH_CLAUDE_SMOKE_DATA").is_some() {
                    for kind in ["tools", "mcp_servers", "plugins", "agents"] {
                        let count = value.get(kind).and_then(Value::as_array).map(Vec::len);
                        eprintln!("Claude init {kind}: {count:?}");
                    }
                    let mut plugin_counts = [0; 5];
                    if let Some(plugins) = value["plugins"].as_array() {
                        for plugin in plugins {
                            let source = plugin["source"].as_str().unwrap_or_default();
                            let kind = match source {
                                "cc-plugin-sec-default@builtin" | "sec-default@builtin" => 0,
                                "cc-plugin-telemetry@builtin" => 1,
                                s if s.ends_with("@builtin") => 2,
                                s if s.ends_with("@synced") => 3,
                                _ => 4,
                            };
                            plugin_counts[kind] += 1;
                        }
                    }
                    eprintln!("Claude plugin categories (policy, telemetry, other built-in, synced, other): {plugin_counts:?}");
                    eprintln!(
                        "Claude init matches: model={}, session={}, cwd={}",
                        value.get("model").and_then(Value::as_str) == Some(self.model.as_str()),
                        value.get("session_id").and_then(Value::as_str)
                            == Some(self.session.as_str()),
                        cwd.as_deref() == Some(self.cwd.as_path()),
                    );
                }
                return Err(CodexError::Unsafe(
                    "Claude init does not match safe configuration",
                ));
            }
            self.initialized = true;
            return Ok(Message::Init);
        }
        if !self.initialized {
            return Err(CodexError::Protocol("Claude message before init"));
        }
        if kind == "system" && value.get("subtype").and_then(Value::as_str) == Some("api_retry") && auth_failed(&value) {
            return Ok(Message::AuthRetry); // no use waiting for the retries: the sign-in is not good
        }
        match kind {
            "stream_event" => {
                self.content_seen = true;
                let event = &value["event"];
                if event["type"] == "message_start" {
                    self.check_model(&event["message"])?;
                    self.requests = self.requests.saturating_add(1);
                    let usage = &event["message"]["usage"];
                    self.input_tokens = usage["input_tokens"]
                        .as_u64()
                        .zip(usage["cache_read_input_tokens"].as_u64())
                        .zip(usage["cache_creation_input_tokens"].as_u64())
                        .and_then(|((input, read), created)| {
                            input.checked_add(read)?.checked_add(created)
                        });
                }
                if event["type"] == "message_delta" {
                    if let Some(used) = self
                        .input_tokens
                        .zip(event["usage"]["output_tokens"].as_u64())
                        .and_then(|(a, b)| a.checked_add(b))
                    {
                        return Ok(Message::Usage(ContextUse { used, window: None }));
                    }
                }
                let block = event["content_block"]["type"].as_str();
                let delta = event["delta"]["type"].as_str();
                let own_tool = self.tools_on()
                    && block == Some("tool_use")
                    && event["content_block"]["name"].as_str().is_some_and(|n| self.own_tool_use(n));
                if (block.is_some_and(|kind| {
                    matches!(
                        kind,
                        "tool_use" | "server_tool_use" | "mcp_tool_use" | "tool_result"
                    ) || kind.ends_with("_tool_result")
                }) && !own_tool)
                    || (delta == Some("input_json_delta") && !self.tools_on())
                {
                    return Err(CodexError::Unsafe("Claude attempted tool use"));
                }
                if event["type"] == "content_block_delta" && delta == Some("text_delta") {
                    let text = event["delta"]["text"]
                        .as_str()
                        .ok_or(CodexError::Protocol("invalid Claude text"))?;
                    Ok(Message::Text(text.to_owned()))
                } else {
                    Ok(Message::Ignore)
                }
            }
            "assistant" => {
                self.content_seen = true;
                if auth_failed(&value) {
                    return Ok(Message::Failure(SIGNED_OUT));
                }
                self.check_model(&value["message"])?;
                let content = value["message"]["content"]
                    .as_array()
                    .ok_or(CodexError::Protocol("invalid Claude assistant message"))?;
                let tools_on = self.tools_on();
                if content.iter().any(|block| {
                    block["type"].as_str().is_some_and(|kind| {
                        (matches!(
                            kind,
                            "tool_use" | "server_tool_use" | "mcp_tool_use" | "tool_result"
                        ) || kind.ends_with("_tool_result"))
                            && !(tools_on
                                && kind == "tool_use"
                                && block["name"].as_str().is_some_and(|n| self.own_tool_use(n)))
                    })
                }) {
                    return Err(CodexError::Unsafe("Claude attempted tool use"));
                }
                Ok(Message::Ignore)
            }
            "system" => Ok(match value["subtype"].as_str() {
                Some("status") if value["status"] == "compacting" => Message::Compacting,
                Some("status") if value["compact_result"] == "failed" && self.compact != Compact::No => Message::CompactFailed,
                Some("compact_boundary") => {
                    if self.compact == Compact::Asked {
                        self.compact = Compact::Boundary;
                    } else if self.compact == Compact::No && value["compact_metadata"]["trigger"] == "auto" {
                        self.compact = Compact::Auto;
                    }
                    Message::Compacted { pre: value["compact_metadata"]["pre_tokens"].as_u64() }
                }
                _ => Message::Ignore,
            }),
            // S37: what the CLI says about the plan's limits and extra usage (times and fixed words, no secret), on the
            // first reply of a process and on a change. Shown to a developer's terminal only, for the real-app try.
            "rate_limit_event" => {
                if cfg!(debug_assertions) {
                    eprintln!("Claude rate_limit_event: {}", value["rate_limit_info"]);
                }
                Ok(Message::Ignore)
            }
            "result" => {
                self.compact = Compact::No;
                let is_error = value["is_error"]
                    .as_bool()
                    .ok_or(CodexError::Protocol("invalid Claude result"))?;
                if is_error {
                    if auth_failed(&value) || value["api_error_status"].as_u64() == Some(401) {
                        return Ok(Message::Failure(SIGNED_OUT));
                    }
                    if value["stop_reason"] == REFUSED {
                        return Ok(Message::Failure(REFUSED));
                    }
                    let reason = match value.get("subtype").and_then(Value::as_str) {
                        Some("error_during_execution") => "execution",
                        Some("error_max_turns") => "turn_limit",
                        Some("error_max_budget_usd") => "budget_limit",
                        _ => "claude_error",
                    };
                    return Ok(Message::Failure(reason));
                }
                let text = value["result"]
                    .as_str()
                    .ok_or(CodexError::Protocol("invalid Claude result"))?;
                Ok(Message::Result(text.to_owned()))
            }
            _ => Ok(Message::Ignore),
        }
    }
}

impl Decoder {
    /// The init gate of a read-only folder chat (S17 Approach 3): exactly the allowed tools, the written-out
    /// permission mode, nothing from a project or a plugin, and a key source that is the app's own sign-in.
    fn folder_init_ok(&self, init: &Value) -> bool {
        let empty = |name: &str| init.get(name).is_none_or(|v| v.as_array().is_some_and(Vec::is_empty));
        // the five file tools, and with commands on also `run_command` of `thoth`: exactly these, as a set
        // (S27: and the tools of the servers Thoth started; a tool or a server that is not on the start list fails the gate)
        // S28: and with memory on, the three memory tools of `thoth`; a text-only chat has these and nothing else
        let files = if self.folder { FOLDER_TOOLS.len() } else { 0 };
        let want = files + usize::from(self.commands) + if self.memory { crate::memory::tools::names(self.rules).len() } else { 0 } + self.server_tools.len();
        let has = |name: &str| init["tools"].as_array().is_some_and(|t| t.iter().any(|v| v.as_str() == Some(name)));
        let tools_ok = init["tools"].as_array().is_some_and(|t| t.len() == want)
            && (!self.folder || FOLDER_TOOLS.iter().all(|name| has(name)))
            && (!self.commands || has(super::mcp::FULL_TOOL))
            && (!self.memory || crate::memory::tools::names(self.rules).iter().all(|name| has(&format!("{}__{name}", super::mcp::MEMORY_PREFIX))))
            && self.server_tools.iter().all(|name| has(name));
        // no server at all; else exactly the SDK servers of this chat (`thoth` with commands on, the bridge's), each connected
        let servers_ok = if self.mcp() {
            let want: Vec<Value> = (self.commands || self.memory)
                .then_some(super::mcp::SERVER)
                .into_iter()
                .chain(self.servers.iter().map(String::as_str))
                .map(|name| serde_json::json!({"name": name, "source": "sdk", "status": "connected"}))
                .collect();
            init["mcp_servers"].as_array().is_some_and(|got| got.len() == want.len() && want.iter().all(|w| got.contains(w)))
                && empty("slash_commands")
        } else {
            init["mcp_servers"].as_array().is_some_and(Vec::is_empty)
        };
        tools_ok
            && servers_ok
            && is_allowed_model(&self.model)
            && init["permissionMode"].as_str() == Some(FOLDER_MODE)
            && init["plugins"].as_array().is_some_and(Vec::is_empty)
            && empty("agents")
            && empty("skills")
            && init.get("apiKeySource").is_none_or(|k| matches!(k.as_str(), Some("none" | "oauth")))
    }
}

/// Test hook for the runtime tests: does the folder init gate take this init line?
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn folder_gate_takes(model: &str, cwd: PathBuf, session: &str, line: &str) -> bool {
    Decoder::for_folder(model, cwd, session).read(line).is_ok_and(|m| m == Message::Init)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn decoder() -> Decoder {
        Decoder::new(
            "model-a",
            std::fs::canonicalize(std::env::temp_dir()).unwrap(),
            "01234567-89ab-cdef-0123-456789abcdef",
        )
    }
    /// S25 PR 1b: the answer to `get_context_usage` is told by its id, and only a whole use with a window above zero is a number
    #[test]
    fn the_answer_to_get_context_usage_gives_use_and_window_or_nothing() {
        let line = |id: &str, subtype: &str, body: serde_json::Value| {
            serde_json::json!({"type":"control_response","response":{"subtype":subtype,"request_id":id,"response":body}}).to_string()
        };
        let mut d = decoder();
        // Probe P's answer, under the app's own flags: `rawMaxTokens` and `autoCompactThreshold` are not read
        let probe = serde_json::json!({"totalTokens":3150,"maxTokens":1000000,"rawMaxTokens":1000000,"autoCompactThreshold":967000,"categories":[]});
        assert_eq!(d.read(&line("ctx", "success", probe)).unwrap(), Message::Context(Some(ContextUse { used: 3150, window: Some(1_000_000) })));
        // it is told before init too (an answer is never an unknown control response), and an error answer is `Context(None)`
        assert_eq!(d.read(&line("ctx", "error", serde_json::json!({}))).unwrap(), Message::Context(None));
        for body in [
            serde_json::json!({}),
            serde_json::json!(null),
            serde_json::json!([1, 2]),
            serde_json::json!({"totalTokens":5}),
            serde_json::json!({"maxTokens":5}),
            serde_json::json!({"totalTokens":5,"maxTokens":0}),
            serde_json::json!({"totalTokens":-1,"maxTokens":5}),
            serde_json::json!({"totalTokens":"5","maxTokens":5}),
            serde_json::json!({"totalTokens":1.5,"maxTokens":5}),
            serde_json::json!({"totalTokens":5,"maxTokens":9_007_199_254_740_993u64}),
            serde_json::json!({"totalTokens":9_007_199_254_740_993u64,"maxTokens":5}),
            // 2^53 itself is no JavaScript safe integer (the ring checks `Number.isSafeInteger`)
            serde_json::json!({"totalTokens":5,"maxTokens":9_007_199_254_740_992u64}),
            serde_json::json!({"totalTokens":9_007_199_254_740_992u64,"maxTokens":5}),
        ] {
            assert_eq!(d.read(&line("ctx", "success", body.clone())).unwrap(), Message::Context(None), "{body}");
        }
        // the largest safe integer is still a count
        let top = serde_json::json!({"totalTokens":9_007_199_254_740_991u64,"maxTokens":9_007_199_254_740_991u64});
        assert_eq!(
            d.read(&line("ctx", "success", top)).unwrap(),
            Message::Context(Some(ContextUse { used: 9_007_199_254_740_991, window: Some(9_007_199_254_740_991) }))
        );
        // an answer with no `response` at all
        let bare = serde_json::json!({"type":"control_response","response":{"subtype":"success","request_id":"ctx"}}).to_string();
        assert_eq!(d.read(&bare).unwrap(), Message::Context(None));
        // another id stays an ordinary control response
        let other = line("init", "success", serde_json::json!({"totalTokens":5,"maxTokens":5}));
        assert_eq!(d.read(&other).unwrap(), Message::ControlResponse { request_id: "init".into(), ok: true });
        // the request: a fixed id and no text
        assert_eq!(context_usage(), r#"{"request":{"subtype":"get_context_usage"},"request_id":"ctx","type":"control_request"}"#);
    }

    fn init() -> String {
        serde_json::json!({"type":"system","subtype":"init","model":"model-a","cwd":std::env::temp_dir(),"session_id":"01234567-89ab-cdef-0123-456789abcdef","tools":[],"mcp_servers":[],"plugins":[],"agents":[]}).to_string()
    }

    #[test]
    fn text_arguments_are_fixed_and_forbid_tools() {
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        let args = text_args("model-a", id, false, None).unwrap();
        for flag in [
            "--safe-mode",
            "--strict-mcp-config",
            "--include-partial-messages",
        ] {
            assert!(args.iter().any(|arg| arg == flag));
        }
        assert!(!args.iter().any(|arg| arg == "--no-session-persistence"));
        assert!(!args.iter().any(|arg| arg == "--fork-session"));
        let i = args.iter().position(|a| a == "--session-id").unwrap();
        assert_eq!(args[i + 1], id);

        let resume = text_args("model-a", id, true, None).unwrap();
        assert!(!resume.iter().any(|arg| arg == "--no-session-persistence"));
        assert!(!resume.iter().any(|arg| arg == "--fork-session"));
        assert!(!resume.iter().any(|arg| arg == "--session-id"));
        let r = resume.iter().position(|a| a == "--resume").unwrap();
        assert_eq!(resume[r + 1], id);

        for flag in ["--setting-sources", "--tools"] {
            let i = args.iter().position(|a| a == flag).unwrap();
            assert_eq!(args[i + 1], "");
        }
        for (flag, value) in [
            ("--mcp-config", r#"{"mcpServers":{}}"#),
            ("--permission-prompts", "none"),
            ("--input-format", "stream-json"),
            ("--output-format", "stream-json"),
        ] {
            let i = args.iter().position(|a| a == flag).unwrap();
            assert_eq!(args[i + 1], value);
        }
        let settings = args.iter().position(|arg| arg == "--settings").unwrap();
        let settings: Value = serde_json::from_str(&args[settings + 1]).unwrap();
        assert_eq!(settings["autoMemoryEnabled"], false);
        assert!(settings.get("autoMemoryDirectory").is_none(), "S26 Q5: no folder for the CLI's own memory");
        assert_eq!(settings["cleanupPeriodDays"], 36500);
        assert_eq!(settings["disableClaudeAiConnectors"], true);
        assert_eq!(settings["syncClaudeAiPlugins"], false);
        assert_eq!(settings["syncClaudeAiSkills"], false);
        let disabled = settings["enabledPlugins"].as_object().unwrap();
        assert!(!disabled.contains_key("sec-default@builtin"));
        assert!(!disabled.contains_key("cc-plugin-sec-default@builtin"));
        assert!(disabled.values().all(|value| value == false));
        assert!(text_args("--bad", id, false, None).is_err());
        assert!(text_args("model-a", "../bad", false, None).is_err());
        assert!(text_args("model-a", "../bad", true, None).is_err());
    }
    #[test]
    fn checks_init_and_latches_on_failure() {
        let mut d = decoder();
        assert!(d.read(r#"{"type":"stream_event"}"#).is_err());
        assert!(d.read(&init()).is_err());
        let mut d = decoder();
        assert_eq!(d.read(&init()).unwrap(), Message::Init);
        assert_eq!(d.read(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"hi"}}}"#).unwrap(), Message::Text("hi".into()));
    }
    #[test]
    fn rejects_unsafe_init() {
        for (key, value) in [
            ("tools", serde_json::json!(["Bash"])),
            ("mcp_servers", serde_json::json!(["server"])),
            ("plugins", serde_json::json!(["plugin"])),
            ("agents", serde_json::json!(["agent"])),
            ("model", serde_json::json!("wrong")),
            ("cwd", serde_json::json!("/")),
            ("session_id", serde_json::json!("other")),
        ] {
            let mut init: Value = serde_json::from_str(&init()).unwrap();
            init[key] = value;
            assert!(decoder().read(&init.to_string()).is_err(), "{key}");
        }
    }
    #[test]
    fn usage_is_one_model_call_not_a_cumulative_result() {
        let mut d = decoder();
        d.read(&init()).unwrap();
        assert_eq!(d.read(r#"{"type":"stream_event","event":{"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":20,"cache_creation_input_tokens":5}}}}"#).unwrap(), Message::Ignore);
        assert_eq!(d.read(r#"{"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":3}}}"#).unwrap(), Message::Usage(ContextUse {used:38, window:None}));
    }
    #[test]
    fn missing_plugins_fail_closed_but_empty_is_allowed() {
        let mut value: Value = serde_json::from_str(&init()).unwrap();
        value.as_object_mut().unwrap().remove("plugins");
        assert!(decoder().read(&value.to_string()).is_err());
        assert_eq!(decoder().read(&init()).unwrap(), Message::Init);
    }
    #[test]
    fn control_responses_are_typed() {
        assert_eq!(decoder().read(r#"{"type":"control_response","response":{"subtype":"success","request_id":"init"}}"#).unwrap(), Message::ControlResponse {request_id:"init".into(), ok:true});
        assert!(decoder().read(r#"{"type":"control_response","response":{"subtype":"other","request_id":"init"}}"#).is_err());
    }
    #[test]
    fn only_one_text_only_interrupt_marker_is_ignored_while_draining_stop() {
        let marker = serde_json::json!({
            "type": "user",
            "session_id": "01234567-89ab-cdef-0123-456789abcdef",
            "parent_tool_use_id": null,
            "message": {
                "role": "user",
                "content": [{"type": "text", "text": "[Request interrupted by user]"}],
            },
        });
        let mut d = decoder();
        d.read(&init()).unwrap();
        assert!(d.read(&marker.to_string()).is_err());

        let mut d = decoder();
        d.read(&init()).unwrap();
        d.interrupt_sent();
        assert_eq!(d.read(&marker.to_string()).unwrap(), Message::Ignore);
        assert!(d.read(&marker.to_string()).is_err());

        for (field, value) in [
            ("parent_tool_use_id", serde_json::json!("tool")),
            ("session_id", serde_json::json!("other")),
            ("tool_use_result", serde_json::json!({})),
            ("message", serde_json::json!({"role":"user", "content":[
                {"type":"text", "text":"[Request interrupted by user]"},
                {"type":"tool_result"},
            ]})),
        ] {
            let mut invalid = marker.clone();
            invalid[field] = value;
            let mut d = decoder();
            d.read(&init()).unwrap();
            d.interrupt_sent();
            assert!(d.read(&invalid.to_string()).is_err(), "{field}");
        }
    }

    #[test]
    fn the_stop_marker_of_a_running_tool_is_ignored_too_but_only_as_a_whole_text() {
        let marker = |text: &str| serde_json::json!({
            "type": "user",
            "session_id": "01234567-89ab-cdef-0123-456789abcdef",
            "parent_tool_use_id": null,
            "message": {"role": "user", "content": [{"type": "text", "text": text}]},
        }).to_string();
        let mut d = decoder();
        d.read(&init()).unwrap();
        d.interrupt_sent();
        assert_eq!(d.read(&marker("[Request interrupted by user for tool use]")).unwrap(), Message::Ignore);
        assert!(d.read(&marker("[Request interrupted by user for tool use]")).is_err());
        // a text that only contains a marker is a message of the owner or the model, never the marker
        let mut d = decoder();
        d.read(&init()).unwrap();
        d.interrupt_sent();
        assert!(d.read(&marker("say [Request interrupted by user for tool use]")).is_err());
        assert!(d.read(&marker("[Request interrupted by user for tool use] now")).is_err());
        assert!(super::is_interrupt_marker("[Request interrupted by user]"));
        assert!(!super::is_interrupt_marker("[Request interrupted by user] "));
    }

    #[test]
    fn the_message_the_cli_made_up_after_a_stop_is_never_text_of_the_turn() {
        // live the answer comes only from the streamed text; the whole `assistant` line is ignored, with the made-up model too
        let mut d = decoder();
        d.read(&init()).unwrap();
        let line = format!(r#"{{"type":"assistant","message":{{"role":"assistant","model":"{}","content":[{{"type":"text","text":"No response requested."}}]}}}}"#, super::SYNTHETIC_MODEL);
        assert_eq!(d.read(&line).unwrap(), Message::Ignore);
        assert_eq!(super::SYNTHETIC_MODEL, "<synthetic>");
        // and as a model it is no model of the chat
        assert!(!super::is_allowed_model(super::SYNTHETIC_MODEL));
    }

    #[test]
    fn rejects_tools_and_redacts_errors() {
        for line in [
            r#"{"type":"control_request"}"#,
            r#"{"type":"user"}"#,
            r#"{"type":"tool_result"}"#,
            r#"{"type":"tool_progress"}"#,
            r#"{"type":"tool_use_summary"}"#,
            r#"{"type":"system","subtype":"hook_started"}"#,
            r#"{"type":"stream_event","parent_tool_use_id":"unexpected","event":{}}"#,
            r#"{"type":"stream_event","event":{"content_block":{"type":"server_tool_use"}}}"#,
            r#"{"type":"stream_event","event":{"content_block":{"type":"web_search_tool_result"}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"mcp_tool_result"}]}}"#,
            r#"{"type":"stream_event","event":{"content_block":{"type":"mcp_tool_use"}}}"#,
            r#"{"type":"stream_event","event":{"delta":{"type":"input_json_delta"}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use"}]}}"#,
        ] {
            let mut d = decoder();
            d.read(&init()).unwrap();
            assert!(d.read(line).is_err());
            assert!(d.read(&init()).is_err());
        }
        let mut d = decoder();
        d.read(&init()).unwrap();
        assert_eq!(
            d.read(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["private path"]}"#).unwrap(),
            Message::Failure("execution")
        );
    }

    /// The turn of a revoked sign-in, line by line as the CLI 2.1.309 sent it (owner's machine, 2026-12-14; fixture, no real call)
    const REVOKED: [&str; 4] = [
        r#"{"type":"system","subtype":"api_retry","attempt":1,"error_status":401,"error":"authentication_failed"}"#,
        r#"{"type":"system","subtype":"api_retry","attempt":2,"error_status":401,"error":"authentication_failed"}"#,
        r#"{"type":"assistant","error":"authentication_failed","message":{"role":"assistant","content":[{"type":"text","text":"Failed to authenticate: OAuth token revoked. Please log in again."}]}}"#,
        r#"{"type":"result","subtype":"success","is_error":true,"result":"Failed to authenticate: OAuth token revoked. Please log in again.","api_error_status":401}"#,
    ];

    #[test]
    fn a_revoked_sign_in_is_a_failure_with_its_own_reason_at_each_of_the_three_places_the_cli_reports_it() {
        // the retries are not the end of the turn's lines (the assistant and result lines still come): their own message
        for (i, line) in REVOKED.into_iter().enumerate() {
            let mut d = decoder();
            d.read(&init()).unwrap();
            let want = if i < 2 { Message::AuthRetry } else { Message::Failure(SIGNED_OUT) };
            assert_eq!(d.read(line).unwrap(), want, "{line}");
        }
        // a result with only the 401, or only the error field, is the same
        for line in [
            r#"{"type":"result","subtype":"success","is_error":true,"result":"x","api_error_status":401}"#,
            r#"{"type":"result","subtype":"success","is_error":true,"result":"x","error":"authentication_failed"}"#,
        ] {
            let mut d = decoder();
            d.read(&init()).unwrap();
            assert_eq!(d.read(line).unwrap(), Message::Failure(SIGNED_OUT), "{line}");
        }
    }

    #[test]
    fn other_retries_and_other_failed_results_are_not_a_sign_in_failure() {
        for line in [
            r#"{"type":"system","subtype":"api_retry","attempt":1,"error_status":529,"error":"overloaded"}"#,
            r#"{"type":"system","subtype":"api_retry","attempt":1,"error_status":500,"error":"server_error"}"#,
            r#"{"type":"system","subtype":"api_retry","attempt":1}"#,
            r#"{"type":"assistant","error":"rate_limit","message":{"role":"assistant","content":[{"type":"text","text":"x"}]}}"#,
        ] {
            let mut d = decoder();
            d.read(&init()).unwrap();
            assert_eq!(d.read(line).unwrap(), Message::Ignore, "{line}");
        }
        for line in [
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Please log in with your authentication details","api_error_status":500}"#,
            r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#,
            // the CLI's words alone (no 401, no error field) are text, not a sign: they could be quoted by anyone
            r#"{"type":"result","subtype":"success","is_error":true,"result":"Failed to authenticate: x"}"#,
        ] {
            let mut d = decoder();
            d.read(&init()).unwrap();
            assert!(matches!(d.read(line).unwrap(), Message::Failure(r) if r != SIGNED_OUT), "{line}");
        }
        // a declined message ends as its own reason: the card says so, not that Claude could not answer
        let mut d = decoder();
        d.read(&init()).unwrap();
        let line = r#"{"type":"result","subtype":"success","is_error":true,"stop_reason":"refusal","result":"x"}"#;
        assert_eq!(d.read(line).unwrap(), Message::Failure(REFUSED));
        // before init nothing counts: the init gate still comes first
        let mut d = decoder();
        assert!(d.read(REVOKED[0]).is_err());
    }

    const SESSION: &str = "01234567-89ab-cdef-0123-456789abcdef";

    fn folder_decoder() -> Decoder {
        Decoder::for_folder("claude-haiku-5-5", std::fs::canonicalize(std::env::temp_dir()).unwrap(), SESSION)
    }

    fn folder_init(change: impl FnOnce(&mut Value)) -> String {
        let mut init = serde_json::json!({"type":"system","subtype":"init","model":"claude-haiku-5-5","cwd":std::env::temp_dir(),"session_id":SESSION,
            "tools":["Read","Edit","Write","Glob","Grep"],"mcp_servers":[],"plugins":[],"agents":[],"permissionMode":"default"});
        change(&mut init);
        init.to_string()
    }

    #[test]
    fn folder_arguments_are_exactly_these_and_the_same_for_every_folder() {
        let deny = [PathBuf::from("/data/account"), PathBuf::from("/home/u/.ssh")];
        let args = folder_args("claude-haiku-5-5", SESSION, false, &deny, None).unwrap();
        let settings = folder_settings(&deny).unwrap();
        let expected: Vec<&str> = vec![
            "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages",
            "--safe-mode", "--disable-slash-commands", "--setting-sources", "", "--settings", &settings, "--strict-mcp-config", "--mcp-config", r#"{"mcpServers":{}}"#,
            "--tools", "Read,Edit,Write,Glob,Grep", "--permission-mode", "default", "--permission-prompts", "host", "--permission-prompt-tool", "stdio",
            "--model", "claude-haiku-5-5", "--session-id", SESSION,
        ];
        // a flag missing, extra or moved fails here
        assert_eq!(args, expected);
        let resumed = folder_args("claude-haiku-5-5", SESSION, true, &deny, None).unwrap();
        assert_eq!(resumed[resumed.len() - 2], "--resume");
        assert_eq!(resumed[..resumed.len() - 2], args[..args.len() - 2]);
        // nothing of the folder is in them: the argument list is built from the app's own values only
        assert!(!args.iter().any(|a| a.contains("--allowedTools") || a.contains("bypass") || a.contains("--add-dir") || a == "--dangerously-skip-permissions"));
    }

    /// S27 G1: the data folder holds the MCP secret files; the CLI's own deny rules cover it for Read, Glob and Grep (and Edit, Write)
    #[test]
    fn the_cli_s_deny_rules_cover_the_mcp_secret_store() {
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("thoth-s27-deny-{}", std::process::id()));
        let _clean = Cleanup(root.clone()); // removed when the test ends, also when an assert fails
        let (home, data, account) = (root.join("home"), root.join("home/Library/Application Support/app"), root.join("home/Library/Application Support/app/acct"));
        std::fs::create_dir_all(&account).unwrap();
        let deny = crate::runtime::deny_list_for_tests(&home, &data, &account).unwrap();
        let settings: Value = serde_json::from_str(&folder_settings(&deny).unwrap()).unwrap();
        let rules: Vec<&str> = settings["permissions"]["deny"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        for tool in ["Read", "Edit", "Write", "Glob", "Grep"] {
            let tree = format!("{tool}(/{}/**)", data.display());
            assert!(rules.contains(&tree.as_str()), "{tree}: the whole data folder, `mcp-secrets` with it");
        }
    }

    #[test]
    fn folder_settings_deny_every_file_tool_the_protected_paths_and_their_trees() {
        let settings: Value = serde_json::from_str(&folder_settings(&[PathBuf::from("/data/account/")]).unwrap()).unwrap();
        let rules: Vec<&str> = settings["permissions"]["deny"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(rules.len(), 10);
        for tool in ["Read", "Edit", "Write", "Glob", "Grep"] {
            assert!(rules.contains(&format!("{tool}(//data/account)").as_str()), "{tool}");
            assert!(rules.contains(&format!("{tool}(//data/account/**)").as_str()), "{tool}");
        }
        assert_eq!(settings["disableClaudeAiConnectors"], true);
        assert_eq!(settings["autoMemoryEnabled"], false);
        assert!(settings.get("autoMemoryDirectory").is_none());
        for bad in ["/a(b", "/a*b", "/a]b", "/a{b", "/a\\b", "/a\nb", "relative", ""] {
            assert!(folder_settings(&[PathBuf::from(bad)]).is_err(), "{bad:?}");
        }
    }

    /// The init line CLI 2.1.309 wrote in a folder chat started with these arguments (every other key kept as
    /// it was, text of the long ones cut): the app's own first Claude folder chat never got past it, because without
    /// `--disable-slash-commands` the CLI lists its 15 built-in skills in `skills` and the gate takes no skill
    #[test]
    fn the_init_of_the_pinned_cli_in_a_folder_chat_passes_the_gate_for_every_model() {
        assert!(folder_args("claude-opus-5-5", SESSION, false, &[], None).unwrap().iter().any(|a| a == "--disable-slash-commands"));
        for model in MODELS {
            let cwd = std::fs::canonicalize(std::env::temp_dir()).unwrap();
            let init = serde_json::json!({"type":"system","subtype":"init","cwd":cwd,"session_id":SESSION,
                "tools":["Edit","Glob","Grep","Read","Write"],"mcp_servers":[],"model":model,"permissionMode":"default",
                "slash_commands":[],"apiKeySource":"none","claude_code_version":"2.1.309","output_style":"default",
                "agents":[],"skills":[],"plugins":[],"uuid":"u","original_cwd":cwd});
            let mut decoder = Decoder::for_folder(model, cwd, SESSION);
            assert_eq!(decoder.read(&init.to_string()).unwrap(), Message::Init, "{model}");
        }
        // with the built-in skills listed (what the CLI does without the flag) the gate refuses
        let mut decoder = folder_decoder();
        assert!(decoder.read(&folder_init(|v| v["skills"] = serde_json::json!(["deep-research", "dataviz"]))).is_err());
    }

    #[test]
    fn the_folder_init_gate_takes_only_the_folder_setup() {
        let mut ok = folder_decoder();
        assert_eq!(ok.read(&folder_init(|_| {})).unwrap(), Message::Init);
        for (name, change) in [
            ("a fourth tool", Box::new(|v: &mut Value| v["tools"] = serde_json::json!(["Read", "Edit", "Write", "Glob", "Grep", "Bash"])) as Box<dyn Fn(&mut Value)>),
            ("a tool missing", Box::new(|v| v["tools"] = serde_json::json!(["Read", "Edit", "Glob", "Grep"]))),
            ("the old read-only list", Box::new(|v| v["tools"] = serde_json::json!(["Read", "Glob", "Grep"]))),
            ("Bash instead of a tool", Box::new(|v| v["tools"] = serde_json::json!(["Read", "Edit", "Write", "Glob", "Bash"]))),
            ("another mode", Box::new(|v| v["permissionMode"] = serde_json::json!("bypassPermissions"))),
            ("no mode", Box::new(|v| drop(v.as_object_mut().unwrap().remove("permissionMode")))),
            ("an mcp server", Box::new(|v| v["mcp_servers"] = serde_json::json!([{"name": "x"}]))),
            ("a plugin", Box::new(|v| v["plugins"] = serde_json::json!([{"name": "x"}]))),
            ("an agent", Box::new(|v| v["agents"] = serde_json::json!(["x"]))),
            ("a skill", Box::new(|v| v["skills"] = serde_json::json!(["x"]))),
            ("an api key", Box::new(|v| v["apiKeySource"] = serde_json::json!("ANTHROPIC_API_KEY"))),
            ("another cwd", Box::new(|v| v["cwd"] = serde_json::json!("/"))),
        ] {
            assert!(folder_decoder().read(&folder_init(|v| change(v))).is_err(), "{name} must not pass");
        }
        // a text chat still takes no tool at all, and the folder tools are not its tools
        assert!(decoder().read(&folder_init(|_| {})).is_err());
    }

    #[test]
    fn a_tool_request_reaches_only_a_started_folder_chat() {
        let request = serde_json::json!({"type":"control_request","request_id":"r-1","request":{"subtype":"can_use_tool","tool_name":"Read","tool_use_id":"toolu_01","input":{"file_path":"/x"}}}).to_string();
        assert!(folder_decoder().read(&request).is_err(), "before init");
        let started = || {
            let mut folder = folder_decoder();
            folder.read(&folder_init(|_| {})).unwrap();
            folder
        };
        let mut folder = started();
        assert_eq!(folder.read(&request).unwrap(), Message::ToolRequest { id: "r-1".into(), use_id: Some("toolu_01".into()), tool: "Read".into(), input: serde_json::json!({"file_path":"/x"}) });
        // a missing or odd `tool_use_id` still decodes, without one: the transport refuses it
        for use_id in [serde_json::json!(null), serde_json::json!(""), serde_json::json!("a b"), serde_json::json!(7), serde_json::json!("x".repeat(129))] {
            let odd = serde_json::json!({"type":"control_request","request_id":"r-2","request":{"subtype":"can_use_tool","tool_name":"Write","tool_use_id":use_id,"input":{"file_path":"/x"}}}).to_string();
            assert_eq!(started().read(&odd).unwrap(), Message::ToolRequest { id: "r-2".into(), use_id: None, tool: "Write".into(), input: serde_json::json!({"file_path":"/x"}) });
        }
        for bad in [
            serde_json::json!({"type":"control_request","request_id":"","request":{"subtype":"can_use_tool","tool_name":"Read","input":{}}}),
            serde_json::json!({"type":"control_request","request_id":"a b","request":{"subtype":"can_use_tool","tool_name":"Read","input":{}}}),
            serde_json::json!({"type":"control_request","request_id":"r","request":{"subtype":"can_use_tool","tool_name":"Read","input":"x"}}),
            serde_json::json!({"type":"control_request","request_id":"r","request":{"subtype":"set_permission_mode","mode":"bypassPermissions"}}),
            serde_json::json!({"type":"control_request","request_id":"r","request":{"subtype":"hook_callback"}}),
        ] {
            assert!(started().read(&bad.to_string()).is_err(), "{bad}");
        }
        // a text chat refuses any request
        let mut text = decoder();
        text.read(&init()).unwrap();
        assert!(text.read(&request).is_err());
    }

    #[test]
    fn the_answers_are_a_deny_or_a_bare_allow_to_that_request() {
        let v: Value = serde_json::from_str(&tool_denied("r-1", "no", false)).unwrap();
        assert_eq!(v, serde_json::json!({"type":"control_response","response":{"subtype":"success","request_id":"r-1","response":{"behavior":"deny","message":"no"}}}));
        let v: Value = serde_json::from_str(&tool_denied("r-1", "stopped", true)).unwrap();
        assert_eq!(v["response"]["response"], serde_json::json!({"behavior":"deny","message":"stopped","interrupt":true}));
        // an allow carries nothing else: no `updatedInput`, no `updatedPermissions`
        let v: Value = serde_json::from_str(&tool_allowed("r-1")).unwrap();
        assert_eq!(v, serde_json::json!({"type":"control_response","response":{"subtype":"success","request_id":"r-1","response":{"behavior":"allow"}}}));
    }
    fn commands_decoder() -> Decoder {
        Decoder::for_commands("claude-haiku-5-5", std::fs::canonicalize(std::env::temp_dir()).unwrap(), SESSION)
    }

    fn commands_init(change: impl FnOnce(&mut Value)) -> String {
        let mut init = serde_json::json!({"type":"system","subtype":"init","model":"claude-haiku-5-5","cwd":std::env::temp_dir(),"session_id":SESSION,
            "tools":["Read","Edit","Write","Glob","Grep","mcp__thoth__run_command"],
            "mcp_servers":[{"name":"thoth","status":"connected","source":"sdk"}],
            "plugins":[],"agents":[],"skills":[],"slash_commands":[],"permissionMode":"default","apiKeySource":"none"});
        change(&mut init);
        init.to_string()
    }

    #[test]
    fn initialize_names_the_server_only_when_commands_are_on() {
        let off: Value = serde_json::from_str(&initialize(false, &[])).unwrap();
        let on: Value = serde_json::from_str(&initialize(true, &[])).unwrap();
        assert_eq!(off, serde_json::json!({"type":"control_request","request_id":"init","request":{"subtype":"initialize"}}));
        assert_eq!(on, serde_json::json!({"type":"control_request","request_id":"init","request":{"subtype":"initialize","sdkMcpServers":["thoth"]}}));
    }

    #[test]
    fn the_commands_gate_takes_exactly_the_five_tools_and_thoth_and_nothing_else() {
        let mut d = commands_decoder();
        assert_eq!(d.read(&commands_init(|_| {})).unwrap(), Message::Init);
        // the order of the tools does not matter, and a missing apiKeySource, skills or slash_commands is fine
        let mut d = commands_decoder();
        assert_eq!(
            d.read(&commands_init(|v| {
                v["tools"] = serde_json::json!(["mcp__thoth__run_command", "Grep", "Glob", "Write", "Edit", "Read"]);
                v["apiKeySource"] = serde_json::json!("oauth");
                for key in ["skills", "slash_commands"] {
                    v.as_object_mut().unwrap().remove(key);
                }
            }))
            .unwrap(),
            Message::Init
        );
        type Change = Box<dyn Fn(&mut Value)>;
        for (name, change) in [
            ("the five tools only", Box::new(|v: &mut Value| v["tools"] = serde_json::json!(["Read", "Edit", "Write", "Glob", "Grep"])) as Change),
            ("an extra tool", Box::new(|v| v["tools"] = serde_json::json!(["Read", "Edit", "Write", "Glob", "Grep", "mcp__thoth__run_command", "Bash"]))),
            ("a file tool missing", Box::new(|v| v["tools"] = serde_json::json!(["Read", "Edit", "Glob", "Grep", "mcp__thoth__run_command"]))),
            ("a file tool twice", Box::new(|v| v["tools"] = serde_json::json!(["Read", "Read", "Write", "Glob", "Grep", "mcp__thoth__run_command"]))),
            ("another server's tool", Box::new(|v| v["tools"] = serde_json::json!(["Read", "Edit", "Write", "Glob", "Grep", "mcp__other__run_command"]))),
            ("another tool of thoth", Box::new(|v| v["tools"] = serde_json::json!(["Read", "Edit", "Write", "Glob", "Grep", "mcp__thoth__other"]))),
            ("no server", Box::new(|v| v["mcp_servers"] = serde_json::json!([]))),
            ("no server key", Box::new(|v| drop(v.as_object_mut().unwrap().remove("mcp_servers")))),
            ("two servers", Box::new(|v| v["mcp_servers"] = serde_json::json!([{"name":"thoth","status":"connected","source":"sdk"},{"name":"x","status":"connected","source":"sdk"}]))),
            ("thoth twice", Box::new(|v| v["mcp_servers"] = serde_json::json!([{"name":"thoth","status":"connected","source":"sdk"},{"name":"thoth","status":"connected","source":"sdk"}]))),
            ("another name", Box::new(|v| v["mcp_servers"] = serde_json::json!([{"name":"thoth2","status":"connected","source":"sdk"}]))),
            ("a name in other case", Box::new(|v| v["mcp_servers"] = serde_json::json!([{"name":"Thoth","status":"connected","source":"sdk"}]))),
            ("a stdio server", Box::new(|v| v["mcp_servers"] = serde_json::json!([{"name":"thoth","status":"connected","source":"stdio"}]))),
            ("no source", Box::new(|v| v["mcp_servers"] = serde_json::json!([{"name":"thoth","status":"connected"}]))),
            ("not connected", Box::new(|v| v["mcp_servers"] = serde_json::json!([{"name":"thoth","status":"failed","source":"sdk"}]))),
            ("pending", Box::new(|v| v["mcp_servers"] = serde_json::json!([{"name":"thoth","status":"pending","source":"sdk"}]))),
            ("a field more in the entry", Box::new(|v| v["mcp_servers"] = serde_json::json!([{"name":"thoth","status":"connected","source":"sdk","url":"http://x"}]))),
            ("a plugin", Box::new(|v| v["plugins"] = serde_json::json!([{"name": "x"}]))),
            ("an agent", Box::new(|v| v["agents"] = serde_json::json!(["x"]))),
            ("a skill", Box::new(|v| v["skills"] = serde_json::json!(["x"]))),
            ("a slash command", Box::new(|v| v["slash_commands"] = serde_json::json!(["compact"]))),
            ("another mode", Box::new(|v| v["permissionMode"] = serde_json::json!("acceptEdits"))),
            ("an api key", Box::new(|v| v["apiKeySource"] = serde_json::json!("ANTHROPIC_API_KEY"))),
            ("another model", Box::new(|v| v["model"] = serde_json::json!("claude-other"))),
            ("another cwd", Box::new(|v| v["cwd"] = serde_json::json!("/"))),
        ] {
            assert!(commands_decoder().read(&commands_init(|v| change(v))).is_err(), "{name} must not pass");
        }
        // the gate follows the mode chosen in Rust: a chat without commands refuses the commands init (and takes the old one)
        assert!(folder_decoder().read(&commands_init(|_| {})).is_err());
        assert!(commands_decoder().read(&folder_init(|_| {})).is_err());
        // a text chat takes neither
        assert!(decoder().read(&commands_init(|_| {})).is_err());
    }

    fn bridged(commands: bool) -> Decoder {
        let mut d = if commands { commands_decoder() } else { folder_decoder() };
        d.expect_servers(vec!["fake".into(), "notes".into()], vec!["mcp__fake__echo".into(), "mcp__fake__read".into(), "mcp__notes__find".into()]);
        d
    }

    fn bridged_init(commands: bool, change: impl FnOnce(&mut Value)) -> String {
        let mut init = serde_json::from_str::<Value>(&if commands { commands_init(|_| {}) } else { folder_init(|_| {}) }).unwrap();
        let mut tools: Vec<Value> = init["tools"].as_array().unwrap().clone();
        tools.extend(["mcp__fake__echo", "mcp__fake__read", "mcp__notes__find"].map(Value::from));
        init["tools"] = Value::Array(tools);
        let mut servers: Vec<Value> = init["mcp_servers"].as_array().unwrap().clone();
        servers.extend(["fake", "notes"].map(|n| serde_json::json!({"name": n, "status": "connected", "source": "sdk"})));
        init["mcp_servers"] = Value::Array(servers);
        init["slash_commands"] = serde_json::json!([]);
        change(&mut init);
        init.to_string()
    }

    /// S27: the init of a chat with the owner's servers names exactly the servers and the tools Rust started, with or without `thoth`
    #[test]
    fn the_init_of_a_chat_with_servers_takes_exactly_the_started_servers_and_tools() {
        for commands in [false, true] {
            assert_eq!(bridged(commands).read(&bridged_init(commands, |_| {})).unwrap(), Message::Init, "{commands}");
            // the order of the servers and tools does not matter
            let mut d = bridged(commands);
            let reversed = bridged_init(commands, |v| {
                v["tools"].as_array_mut().unwrap().reverse();
                v["mcp_servers"].as_array_mut().unwrap().reverse();
            });
            assert_eq!(d.read(&reversed).unwrap(), Message::Init);
            type Change = Box<dyn Fn(&mut Value)>;
            for (name, change) in [
                ("an extra server", Box::new(|v: &mut Value| v["mcp_servers"].as_array_mut().unwrap().push(serde_json::json!({"name":"extra","status":"connected","source":"sdk"}))) as Change),
                ("an extra tool of a started server", Box::new(|v| v["tools"].as_array_mut().unwrap().push("mcp__fake__write".into()))),
                ("an extra tool", Box::new(|v| v["tools"].as_array_mut().unwrap().push("Bash".into()))),
                ("a tool of an extra server", Box::new(|v| v["tools"].as_array_mut().unwrap().push("mcp__extra__x".into()))),
                ("a tool missing", Box::new(|v| v["tools"].as_array_mut().unwrap().retain(|t| t != "mcp__fake__read"))),
                ("a tool twice", Box::new(|v| v["tools"].as_array_mut().unwrap().push("mcp__fake__echo".into()))),
                ("a server missing", Box::new(|v| v["mcp_servers"].as_array_mut().unwrap().retain(|s| s["name"] != "notes"))),
                ("a server that failed", Box::new(|v| v["mcp_servers"].as_array_mut().unwrap().iter_mut().for_each(|s| if s["name"] == "fake" { s["status"] = "failed".into() }))),
                ("a server that is pending", Box::new(|v| v["mcp_servers"].as_array_mut().unwrap().iter_mut().for_each(|s| if s["name"] == "fake" { s["status"] = "pending".into() }))),
                ("a server of the CLI's own kind", Box::new(|v| v["mcp_servers"].as_array_mut().unwrap().iter_mut().for_each(|s| if s["name"] == "fake" { s["source"] = "stdio".into() }))),
                ("a server twice", Box::new(|v| v["mcp_servers"].as_array_mut().unwrap().push(serde_json::json!({"name":"fake","status":"connected","source":"sdk"})))),
                ("a field more in an entry", Box::new(|v| v["mcp_servers"][0]["url"] = "http://x".into())),
                ("a slash command", Box::new(|v| v["slash_commands"] = serde_json::json!(["x"]))),
                ("a skill", Box::new(|v| v["skills"] = serde_json::json!(["x"]))),
                ("a plugin", Box::new(|v| v["plugins"] = serde_json::json!([{"name": "x"}]))),
                ("another mode", Box::new(|v| v["permissionMode"] = "acceptEdits".into())),
            ] {
                assert!(bridged(commands).read(&bridged_init(commands, |v| change(v))).is_err(), "{name} must not pass ({commands})");
            }
        }
        // without `thoth` the init may not name it, and with it it must
        assert!(bridged(false).read(&bridged_init(true, |_| {})).is_err());
        assert!(bridged(true).read(&bridged_init(false, |_| {})).is_err());
        // a chat with no servers keeps its gate: a server it did not start is refused
        assert!(folder_decoder().read(&bridged_init(false, |_| {})).is_err());
        assert!(commands_decoder().read(&bridged_init(true, |_| {})).is_err());
    }

    #[test]
    fn initialize_names_the_started_servers_and_a_server_message_is_read_before_and_after_init() {
        let servers = ["fake".to_owned(), "notes".to_owned()];
        let with: Value = serde_json::from_str(&initialize(false, &servers)).unwrap();
        assert_eq!(with["request"]["sdkMcpServers"], serde_json::json!(["fake", "notes"]));
        let with: Value = serde_json::from_str(&initialize(true, &servers)).unwrap();
        assert_eq!(with["request"]["sdkMcpServers"], serde_json::json!(["thoth", "fake", "notes"]));
        let line = mcp_request(serde_json::json!({"server_name": "fake"}));
        assert!(matches!(bridged(false).read(&line).unwrap(), Message::Mcp { server, .. } if server == "fake"));
        let mut started = bridged(false);
        started.read(&bridged_init(false, |_| {})).unwrap();
        assert!(matches!(started.read(&line).unwrap(), Message::Mcp { flaw: None, .. }));
        // a chat with no server of its own refuses it, as before
        assert!(folder_decoder().read(&line).is_err());
        // a tool request names whatever it names; Thoth's own answer decides (the bridge's list is the only way in)
        let ask = serde_json::json!({"type":"control_request","request_id":"r-1","request":{"subtype":"can_use_tool","tool_name":"mcp__fake__echo","input":{"a":1},"tool_use_id":"tu-1"}}).to_string();
        assert!(matches!(started.read(&ask).unwrap(), Message::ToolRequest { tool, .. } if tool == "mcp__fake__echo"));
    }

    fn mcp_request(extra: Value) -> String {
        let mut request = serde_json::json!({"subtype":"mcp_message","server_name":"thoth","message":{"jsonrpc":"2.0","id":0,"method":"initialize"}});
        for (k, v) in extra.as_object().unwrap() {
            request[k] = v.clone();
        }
        serde_json::json!({"type":"control_request","request_id":"m-1","request":request}).to_string()
    }

    #[test]
    fn an_mcp_message_reaches_only_a_chat_with_commands_and_may_come_before_init() {
        let line = mcp_request(serde_json::json!({}));
        let message = serde_json::json!({"jsonrpc":"2.0","id":0,"method":"initialize"});
        // the handshake comes before `system/init`
        assert_eq!(
            commands_decoder().read(&line).unwrap(),
            Message::Mcp { request_id: "m-1".into(), server: "thoth".into(), message: message.clone(), use_id: None, flaw: None }
        );
        let mut started = commands_decoder();
        started.read(&commands_init(|_| {})).unwrap();
        assert!(matches!(started.read(&line).unwrap(), Message::Mcp { flaw: None, .. }));
        // the server name is passed on as it came; the transport refuses any but thoth
        assert!(matches!(commands_decoder().read(&mcp_request(serde_json::json!({"server_name":"other"}))).unwrap(), Message::Mcp { server, .. } if server == "other"));
        assert!(matches!(commands_decoder().read(&mcp_request(serde_json::json!({"tool_use_id":"tu-1"}))).unwrap(), Message::Mcp { use_id: Some(v), .. } if v == "tu-1"));
        // any other chat refuses it
        assert!(folder_decoder().read(&line).is_err());
        let mut folder = folder_decoder();
        folder.read(&folder_init(|_| {})).unwrap();
        assert!(folder.read(&line).is_err());
        assert!(decoder().read(&line).is_err());
        // no request id
        let bad = serde_json::json!({"type":"control_request","request":{"subtype":"mcp_message","server_name":"thoth","message":{}}}).to_string();
        assert!(commands_decoder().read(&bad).is_err());
    }

    #[test]
    fn a_message_too_large_or_with_a_key_twice_is_flagged_and_not_read() {
        let big = mcp_request(serde_json::json!({"message":{"jsonrpc":"2.0","id":1,"method":"tools/list","pad":"x".repeat(70_000)}}));
        assert!(matches!(commands_decoder().read(&big).unwrap(), Message::Mcp { flaw: Some(_), message: Value::Null, .. }));
        let at_limit = mcp_request(serde_json::json!({"message":{"jsonrpc":"2.0","id":1,"method":"tools/list","pad":"x".repeat(60_000)}}));
        assert!(matches!(commands_decoder().read(&at_limit).unwrap(), Message::Mcp { flaw: None, .. }));
        let twice = r#"{"type":"control_request","request_id":"m-1","request":{"subtype":"mcp_message","server_name":"thoth","message":{"jsonrpc":"2.0","id":1,"id":2,"method":"tools/list"}}}"#;
        assert!(matches!(commands_decoder().read(twice).unwrap(), Message::Mcp { flaw: Some(_), message: Value::Null, .. }));
        // the same for a permission request: a key twice leaves it without an id, so it is refused
        let mut started = commands_decoder();
        started.read(&commands_init(|_| {})).unwrap();
        let twice = r#"{"type":"control_request","request_id":"r-1","request":{"subtype":"can_use_tool","tool_name":"mcp__thoth__run_command","tool_use_id":"tu-1","input":{"command":"a"},"input":{"command":"b"}}}"#;
        assert!(matches!(started.read(twice).unwrap(), Message::ToolRequest { use_id: None, .. }));
    }

    #[test]
    fn the_tool_of_thoth_may_be_used_only_in_a_chat_with_commands() {
        let stream = |name: &str| {
            serde_json::json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"tu-1","name":name}}}).to_string()
        };
        let assistant = |name: &str| serde_json::json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu-1","name":name,"input":{}}]}}).to_string();
        let started = |commands: bool| {
            let mut d = if commands { commands_decoder() } else { folder_decoder() };
            d.read(&if commands { commands_init(|_| {}) } else { folder_init(|_| {}) }).unwrap();
            d
        };
        for name in ["mcp__thoth__run_command", "Read"] {
            assert!(started(true).read(&stream(name)).is_ok(), "{name}");
            assert!(started(true).read(&assistant(name)).is_ok(), "{name}");
        }
        for name in ["mcp__thoth__other", "mcp__other__run_command", "Bash", "run_command", "mcp__thoth__run_command "] {
            assert!(started(true).read(&stream(name)).is_err(), "{name}");
            assert!(started(true).read(&assistant(name)).is_err(), "{name}");
        }
        // without commands the tool is not this chat's
        assert!(started(false).read(&stream("mcp__thoth__run_command")).is_err());
        assert!(started(false).read(&assistant("mcp__thoth__run_command")).is_err());
        assert!(started(false).read(&stream("Read")).is_ok());
    }

    // ---- S28: the memory tools of the text-only and folder chats ----
    const MEM: [&str; 3] = ["mcp__thoth__memory_read", "mcp__thoth__memory_search", "mcp__thoth__memory_save"];

    fn memory_init(files: bool, change: impl FnOnce(&mut Value)) -> String {
        let mut tools: Vec<&str> = if files { FOLDER_TOOLS.to_vec() } else { Vec::new() };
        tools.extend(MEM);
        let mut init = serde_json::json!({"type":"system","subtype":"init","model":"claude-haiku-5-5","cwd":std::env::temp_dir(),"session_id":SESSION,
            "tools":tools,"mcp_servers":[{"name":"thoth","source":"sdk","status":"connected"}],"plugins":[],"agents":[],"permissionMode":"default"});
        change(&mut init);
        init.to_string()
    }
    fn memory_decoder(files: bool) -> Decoder {
        let cwd = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let mut d = if files { Decoder::for_folder("claude-haiku-5-5", cwd, SESSION) } else { Decoder::new("claude-haiku-5-5", cwd, SESSION) };
        d.set_memory();
        d
    }

    #[test]
    fn text_only_memory_arguments_ask_the_host_and_keep_every_other_lock() {
        let args = text_args_with("claude-haiku-5-5", SESSION, false, None, true).unwrap();
        let value = |flag: &str| args.iter().position(|a| a == flag).map(|i| args[i + 1].as_str());
        assert_eq!(value("--permission-mode"), Some("default"));
        assert_eq!(value("--permission-prompts"), Some("host"));
        assert_eq!(value("--permission-prompt-tool"), Some("stdio"));
        assert_eq!(value("--tools"), Some(""));
        assert!(args.iter().any(|a| a == "--disable-slash-commands"), "the pinned CLI lists 43 slash commands and 15 skills without it, which the init gate of a chat with tools refuses");
        assert_eq!(value("--mcp-config"), Some(r#"{"mcpServers":{}}"#));
        assert_eq!(value("--setting-sources"), Some(""));
        assert!(args.iter().any(|a| a == "--strict-mcp-config" || a == "--safe-mode"));
        assert!(!args.iter().any(|a| a == "none"), "the flag that denies the memory tool is not used");
        // without memory the lock is the old one
        let plain = text_args_with("claude-haiku-5-5", SESSION, false, None, false).unwrap();
        assert!(plain.windows(2).any(|w| w == ["--permission-prompts", "none"]));
        assert!(!plain.iter().any(|a| a == "--permission-prompt-tool"));
        assert!(!plain.iter().any(|a| a == "--disable-slash-commands"));
    }

    #[test]
    fn the_text_only_memory_init_is_exactly_the_three_tools_and_the_one_server() {
        assert_eq!(memory_decoder(false).read(&memory_init(false, |_| {})).unwrap(), Message::Init);
        for (what, change) in [
            ("an extra tool", Box::new(|i: &mut Value| i["tools"].as_array_mut().unwrap().push("Bash".into())) as Box<dyn Fn(&mut Value)>),
            ("a file tool", Box::new(|i| i["tools"].as_array_mut().unwrap().push("Read".into()))),
            ("run_command", Box::new(|i| i["tools"].as_array_mut().unwrap().push("mcp__thoth__run_command".into()))),
            ("a lookalike", Box::new(|i| i["tools"][2] = "mcp__thoth__memory_save_all".into())),
            ("a missing tool", Box::new(|i| { i["tools"].as_array_mut().unwrap().pop(); })),
            ("no server", Box::new(|i| i["mcp_servers"] = serde_json::json!([]))),
            ("an extra server", Box::new(|i| i["mcp_servers"].as_array_mut().unwrap().push(serde_json::json!({"name":"s27","source":"sdk","status":"connected"})))),
            ("a server that is not connected", Box::new(|i| i["mcp_servers"][0]["status"] = "failed".into())),
            ("a server not of the SDK", Box::new(|i| i["mcp_servers"][0]["source"] = "user".into())),
            ("another permission mode", Box::new(|i| i["permissionMode"] = "acceptEdits".into())),
            ("a plugin", Box::new(|i| i["plugins"] = serde_json::json!(["p"]))),
        ] {
            let mut change_once = Some(change);
            let line = memory_init(false, |i| (change_once.take().unwrap())(i));
            assert!(memory_decoder(false).read(&line).is_err(), "{what}");
        }
        // a chat without memory must not take the memory tools
        assert!(decoder().read(&memory_init(false, |_| {})).is_err());
        // and the folder chat's gate is its files and these three, nothing more
        assert_eq!(memory_decoder(true).read(&memory_init(true, |_| {})).unwrap(), Message::Init);
        assert!(memory_decoder(true).read(&memory_init(false, |_| {})).is_err(), "a folder chat misses its file tools");
        assert!(memory_decoder(true).read(&memory_init(true, |i| i["tools"].as_array_mut().unwrap().push("Bash".into()))).is_err());
    }

    #[test]
    fn initialize_names_thoth_for_memory_even_without_commands() {
        let v: Value = serde_json::from_str(&initialize(true, &[])).unwrap();
        assert_eq!(v["request"]["sdkMcpServers"], serde_json::json!(["thoth"]));
        let v: Value = serde_json::from_str(&initialize(false, &[])).unwrap();
        assert!(v["request"].get("sdkMcpServers").is_none());
    }

    #[test]
    fn outside_content_is_any_tool_that_is_not_a_memory_tool_and_is_read_once() {
        let assistant = |tools: &[&str]| {
            let content: Vec<Value> = tools.iter().map(|n| serde_json::json!({"type":"tool_use","id":"tu-1","name":n,"input":{}})).collect();
            serde_json::json!({"type":"assistant","message":{"content":content}}).to_string()
        };
        let stream = |name: &str| serde_json::json!({"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","id":"tu-1","name":name}}}).to_string();
        let started = || {
            let mut d = memory_decoder(true);
            d.read(&memory_init(true, |_| {})).unwrap();
            d
        };
        // the memory tools are not outside content
        for name in MEM {
            let mut d = started();
            d.read(&stream(name)).unwrap();
            d.read(&assistant(&[name])).unwrap();
            assert!(!d.take_outside(), "{name}");
        }
        // a file tool is, from the stream and from the whole message; so is one that comes in the same message as a save
        for line in [stream("Read"), assistant(&["Read"]), assistant(&["Grep", "mcp__thoth__memory_save"]), assistant(&["mcp__thoth__memory_save", "Read"])] {
            let mut d = started();
            d.read(&line).unwrap();
            assert!(d.take_outside(), "{line}");
            assert!(!d.take_outside(), "read once");
        }
        // a tool that is not this chat's stops the chat; it never reaches the flag as an allowed tool
        assert!(started().read(&stream("mcp__thoth__run_command")).is_err());
        assert!(started().read(&assistant(&["Bash"])).is_err());
    }

    #[test]
    fn the_mcp_answers_are_a_success_with_the_message_or_an_error() {
        let v: Value = serde_json::from_str(&mcp_response("m-1", &serde_json::json!({"jsonrpc":"2.0","id":0,"result":{}}))).unwrap();
        assert_eq!(v, serde_json::json!({"type":"control_response","response":{"subtype":"success","request_id":"m-1","response":{"mcp_response":{"jsonrpc":"2.0","id":0,"result":{}}}}}));
        let v: Value = serde_json::from_str(&mcp_refused("m-2", "no such server")).unwrap();
        assert_eq!(v, serde_json::json!({"type":"control_response","response":{"subtype":"error","request_id":"m-2","error":"no such server"}}));
    }

    // ---- S23: Thinking level ----

    #[test]
    fn the_effort_table_and_the_model_list_agree() {
        // every model has a row, every row is a model, each level appears once, and the default is one of the levels
        assert_eq!(MODEL_EFFORTS.len(), MODELS.len());
        for model in MODELS {
            let row = MODEL_EFFORTS.iter().find(|(m, _, _)| *m == model).unwrap_or_else(|| panic!("{model} has no effort row"));
            assert!(!row.1.is_empty(), "{model}");
            assert!(row.1.contains(&row.2), "{model}: default {} is not a level", row.2);
            let mut seen = row.1.to_vec();
            seen.dedup();
            assert_eq!(seen.len(), row.1.len(), "{model}: a level twice");
        }
        let list = model_list();
        assert_eq!(list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), MODELS);
        for m in &list {
            assert_eq!(m.efforts.iter().map(|e| e.effort.as_str()).collect::<Vec<_>>(), LEVELS, "{}", m.id);
            assert!(m.description.is_none() && m.is_default == (m.id == DEFAULT_MODEL) && m.efforts.iter().all(|e| e.description.is_none()), "{}: no text but the name", m.id);
            assert!(!m.name.is_empty());
        }
        let default = |id: &str| list.iter().find(|m| m.id == id).unwrap().default_effort.clone();
        // the default is this model by name, whatever the order of the list is
        assert_eq!((DEFAULT_MODEL, ENGINE_MODEL), ("claude-sonnet-5-6", "claude-haiku-5-5"));
        assert!(MODELS.iter().all(|id| default(id).as_deref() == Some("medium")));
    }

    #[test]
    fn every_claude_model_starts_at_medium_like_the_cli_catalog() {
        // CLI model catalog `runtime.default_effort`, read 2026-12-17 and 2027-01-01: medium for all six. Served data, so a change
        // there means this table (and the pill word of a fresh chat) must change with it.
        for model in MODELS {
            let row = MODEL_EFFORTS.iter().find(|(m, _, _)| *m == model).unwrap();
            assert_eq!(row.2, "medium", "{model}");
        }
    }

    #[test]
    fn only_a_listed_level_of_a_listed_model_is_an_effort() {
        for model in MODELS {
            for level in LEVELS {
                assert!(is_allowed_effort(model, level), "{model} {level}");
            }
            // the CLI would answer `success` to all of these; only this list says no
            for bad in ["", "banana", "LOW", "Low", " low", "low ", "low\n", "--max", "xhigh;", "ultra", "none", "minimal", "0", "\u{0}"] {
                assert!(!is_allowed_effort(model, bad), "{model} {bad:?}");
            }
        }
        // a model that is not listed has no level, whatever the text
        for model in ["", "model-a", "claude-opus-4", "claude-opus-5-5 ", "--model"] {
            assert!(levels_of(model).is_empty(), "{model:?}");
            assert!(!is_allowed_effort(model, "low"), "{model:?}");
        }
    }

    #[test]
    fn the_effort_flag_is_added_only_for_a_pick_and_only_a_real_level() {
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        // no pick: no flag at all, so the CLI's own default stands
        for resume in [false, true] {
            let args = text_args("claude-haiku-5-5", id, resume, None).unwrap();
            assert!(!args.iter().any(|a| a == "--effort"));
        }
        for level in LEVELS {
            for resume in [false, true] {
                let args = text_args("claude-haiku-5-5", id, resume, Some(level)).unwrap();
                let at = args.iter().position(|a| a == "--effort").unwrap_or_else(|| panic!("{level}"));
                assert_eq!(args[at + 1], level);
                assert_eq!(args.iter().filter(|a| *a == "--effort").count(), 1);
                assert_eq!(args.len(), text_args("claude-haiku-5-5", id, resume, None).unwrap().len() + 2);
            }
        }
        // a bad level never reaches the command line, for either kind of chat
        for bad in ["banana", "", "--model", "low --max", "MAX"] {
            assert!(text_args("claude-haiku-5-5", id, false, Some(bad)).is_err(), "{bad:?}");
            assert!(folder_args("claude-haiku-5-5", id, false, &[], Some(bad)).is_err(), "{bad:?}");
        }
        // and a model that is not listed takes none
        assert!(text_args("model-a", id, false, Some("low")).is_err());
        let folder = folder_args("claude-sonnet-5-5", id, false, &[], Some("xhigh")).unwrap();
        let at = folder.iter().position(|a| a == "--effort").unwrap();
        assert_eq!(folder[at + 1], "xhigh");
        assert!(!folder_args("claude-sonnet-5-5", id, false, &[], None).unwrap().iter().any(|a| a == "--effort"));
    }

    #[test]
    fn a_pick_changes_nothing_in_a_folder_chats_command_line_but_the_two_effort_words() {
        // the deny rules and the tools of a folder chat ride on the same command line; a level adds `--effort <level>` and
        // takes nothing away
        let id = "01234567-89ab-cdef-0123-456789abcdef";
        let deny = vec![PathBuf::from("/private/protected")];
        let plain = folder_args("claude-sonnet-5-5", id, false, &deny, None).unwrap();
        for level in LEVELS {
            let mut with = folder_args("claude-sonnet-5-5", id, false, &deny, Some(level)).unwrap();
            assert_eq!(&with[with.len() - 2..], ["--effort", level]);
            with.truncate(with.len() - 2);
            assert_eq!(with, plain, "{level}");
        }
        assert!(plain.iter().any(|a| a.contains("/private/protected")), "the deny rule is in the settings");
    }

    #[test]
    fn the_apply_request_is_one_line_with_the_level_as_a_json_string() {
        for level in LEVELS {
            let line = apply_effort(level);
            assert!(!line.contains('\n'), "one line");
            let v: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(
                v,
                serde_json::json!({"type":"control_request","request_id":EFFORT_REQUEST,"request":{"subtype":"apply_flag_settings","settings":{"effortLevel":level}}})
            );
        }
        assert_eq!(EFFORT_REQUEST, "effort");
    }

    #[test]
    fn an_answer_to_the_effort_request_decodes_as_a_control_response() {
        let mut d = decoder();
        let ok = serde_json::json!({"type":"control_response","response":{"subtype":"success","request_id":"effort","response":{}}}).to_string();
        assert!(matches!(d.read(&ok), Ok(Message::ControlResponse { ref request_id, ok: true }) if request_id == "effort"));
        let refused = serde_json::json!({"type":"control_response","response":{"subtype":"error","request_id":"effort","error":"no"}}).to_string();
        assert!(matches!(d.read(&refused), Ok(Message::ControlResponse { ref request_id, ok: false }) if request_id == "effort"));
    }

    // S25 (R9): the records of a compaction, taken only when Rust asked for it
    const ID: &str = "01234567-89ab-cdef-0123-456789abcdef";
    fn status(status: Value, result: Value) -> String {
        serde_json::json!({"type":"system","subtype":"status","status":status,"compact_result":result,"session_id":ID}).to_string()
    }
    fn boundary(meta: Value) -> String {
        serde_json::json!({"type":"system","subtype":"compact_boundary","compact_metadata":meta,"session_id":ID}).to_string()
    }
    fn compact_user(flag: &str) -> Value {
        serde_json::json!({"type":"user","message":{"role":"user","content":[{"type":"text","text":"x"}]},"session_id":ID,
            "parent_tool_use_id":null,"uuid":"00000000-0000-4000-8000-000000000000", flag:true})
    }
    fn after_init(asked: bool) -> Decoder {
        let mut d = decoder();
        d.read(&init()).unwrap();
        if asked {
            d.compaction_asked();
        }
        d
    }
    /// An asked decoder that has read the boundary, so the records of F5 may come
    fn after_boundary() -> Decoder {
        let mut d = after_init(true);
        d.read(&boundary(serde_json::json!({"trigger":"manual","pre_tokens":2800}))).unwrap();
        d
    }
    const UNSAFE: CodexError = CodexError::Unsafe("Claude emitted a tool or hook event");

    #[test]
    fn a_compaction_rust_asked_for_is_read_in_the_order_of_the_probe() {
        let mut d = after_init(true);
        assert_eq!(d.read(&status("compacting".into(), Value::Null)).unwrap(), Message::Compacting);
        assert_eq!(d.read(&status(Value::Null, "success".into())).unwrap(), Message::Ignore);
        assert_eq!(d.read(&init()).unwrap(), Message::Init); // the second init: the same full gate
        assert_eq!(d.read(&boundary(serde_json::json!({"trigger":"manual","pre_tokens":2800,"post_tokens":521,"cumulative_dropped_tokens":2279,"duration_ms":2507}))).unwrap(), Message::Compacted { pre: Some(2800) });
        assert_eq!(d.read(&compact_user("isSynthetic").to_string()).unwrap(), Message::Ignore);
        assert_eq!(d.read(&compact_user("isReplay").to_string()).unwrap(), Message::Ignore);
        assert_eq!(d.read(r#"{"type":"result","subtype":"success","is_error":false,"result":"","num_turns":0}"#).unwrap(), Message::Result(String::new()));
    }

    #[test]
    fn the_boundary_says_what_the_context_was_and_never_what_it_is_now() {
        for (meta, pre) in [
            (serde_json::json!({"trigger":"manual","pre_tokens":2800,"post_tokens":521}), Some(2800)),
            (serde_json::json!({"trigger":"manual","pre_tokens":2800}), Some(2800)),
            (serde_json::json!({"trigger":"manual","post_tokens":521}), None), // post_tokens is no size (F5-3)
            (serde_json::json!({"trigger":"manual","pre_tokens":"2800"}), None),
            (Value::Null, None),
        ] {
            assert_eq!(after_init(false).read(&boundary(meta.clone())).unwrap(), Message::Compacted { pre }, "{meta}");
        }
    }

    #[test]
    fn a_user_record_outside_a_compaction_rust_asked_for_is_a_hard_stop() {
        // never asked and no boundary: the two records are refused
        for flag in ["isSynthetic", "isReplay"] {
            assert_eq!(after_init(false).read(&compact_user(flag).to_string()).unwrap_err(), UNSAFE, "{flag}");
        }
        // asked, but no boundary yet: a record that comes before it is no part of the compaction
        assert_eq!(after_init(true).read(&compact_user("isSynthetic").to_string()).unwrap_err(), UNSAFE);
        // a turn that starts again is not asked any more, and neither is the turn after the result
        let mut d = after_boundary();
        d.start_turn();
        assert_eq!(d.read(&compact_user("isSynthetic").to_string()).unwrap_err(), UNSAFE);
        let mut d = after_boundary();
        d.read(r#"{"type":"result","is_error":false,"result":""}"#).unwrap();
        assert_eq!(d.read(&compact_user("isSynthetic").to_string()).unwrap_err(), UNSAFE);
        // a failed decoder stays closed
        let mut d = after_init(false);
        d.read(&compact_user("isSynthetic").to_string()).unwrap_err();
        assert_eq!(d.read(&status("compacting".into(), Value::Null)).unwrap_err(), CodexError::Protocol("Claude decoder closed"));
    }

    #[test]
    fn inside_a_compaction_only_the_two_records_in_their_order_are_taken_and_only_as_text() {
        let line = |v: &Value| v.to_string();
        // the replay first, a record twice, a third record
        assert_eq!(after_boundary().read(&line(&compact_user("isReplay"))).unwrap_err(), UNSAFE);
        let mut d = after_boundary();
        d.read(&line(&compact_user("isSynthetic"))).unwrap();
        assert_eq!(d.read(&line(&compact_user("isSynthetic"))).unwrap_err(), UNSAFE);
        let mut d = after_boundary();
        d.read(&line(&compact_user("isSynthetic"))).unwrap();
        d.read(&line(&compact_user("isReplay"))).unwrap();
        assert_eq!(d.read(&line(&compact_user("isReplay"))).unwrap_err(), UNSAFE);
        // each of these makes the record a different one
        let flaws: [(&str, Value); 11] = [
            ("isSynthetic", false.into()),
            ("isSynthetic", "true".into()),
            ("session_id", "other".into()),
            ("parent_tool_use_id", "tool".into()),
            ("message", serde_json::json!({"role":"assistant","content":"x"})),
            ("message", serde_json::json!({"role":"user","content":[{"type":"text","text":"x"},{"type":"tool_result","content":"x"}]})),
            ("message", serde_json::json!({"role":"user","content":[{"type":"image"}]})),
            ("message", serde_json::json!({"role":"user","content":7})),
            // S25 PR 2 (Security I1): an empty array is no text, and a key the probe never showed is a record we do not know
            ("message", serde_json::json!({"role":"user","content":[]})),
            ("tool_use_result", serde_json::json!({"x":1})),
            ("parent_tool_use_id", 0.into()),
        ];
        for (key, value) in flaws {
            let mut record = compact_user("isSynthetic");
            record[key] = value;
            assert!(after_boundary().read(&line(&record)).is_err(), "{key}: {record}");
        }
        // a string is text too
        let mut record = compact_user("isSynthetic");
        record["message"]["content"] = "the summary".into();
        assert_eq!(after_boundary().read(&line(&record)).unwrap(), Message::Ignore);
        // an ordinary user record, or one with a tool's result, is refused in the middle of a compaction as everywhere
        let plain = serde_json::json!({"type":"user","message":{"role":"user","content":"x"},"session_id":ID,"parent_tool_use_id":null});
        assert_eq!(after_boundary().read(&line(&plain)).unwrap_err(), UNSAFE);
    }

    /// S37: 420,000 tokens are enough for CLI 2.1.358 to compact by itself; its one summary record is taken, nothing more
    #[test]
    fn the_cli_s_own_compaction_brings_one_summary_record() {
        let auto = || {
            let mut d = after_init(false);
            assert_eq!(d.read(&boundary(serde_json::json!({"trigger":"auto","pre_tokens":9}))).unwrap(), Message::Compacted { pre: Some(9) });
            d
        };
        let mut d = auto();
        assert_eq!(d.read(&compact_user("isSynthetic").to_string()).unwrap(), Message::Ignore);
        assert_eq!(d.read(&compact_user("isSynthetic").to_string()).unwrap_err(), UNSAFE);
        assert_eq!(auto().read(&compact_user("isReplay").to_string()).unwrap_err(), UNSAFE);
        let mut d = after_init(false);
        d.read(&boundary(serde_json::json!({"trigger":"other"}))).unwrap();
        assert_eq!(d.read(&compact_user("isSynthetic").to_string()).unwrap_err(), UNSAFE);
    }

    /// S37: CLI 2.1.358 names the command on the replay record of `/compact`
    #[test]
    fn the_replay_record_of_compact_may_name_its_command_and_nothing_else() {
        let replay = |run: Value, flag: &str| {
            let mut record = compact_user(flag);
            record["local_command_run"] = run;
            record.to_string()
        };
        let summary = || {
            let mut d = after_boundary();
            d.read(&compact_user("isSynthetic").to_string()).unwrap();
            d
        };
        let good = serde_json::json!({"command":"compact","args":""});
        assert_eq!(summary().read(&replay(good.clone(), "isReplay")).unwrap(), Message::Ignore);
        assert_eq!(after_boundary().read(&replay(good, "isSynthetic")).unwrap_err(), UNSAFE);
        for run in [
            serde_json::json!({"command":"clear","args":""}),
            serde_json::json!({"command":"compact"}),
            serde_json::json!({"command":"compact","args":1}),
            serde_json::json!({"command":"compact","args":"","more":1}),
            serde_json::json!("compact"),
            Value::Null,
        ] {
            assert_eq!(summary().read(&replay(run.clone(), "isReplay")).unwrap_err(), UNSAFE, "{run}");
        }
    }

    /// S37: the record CLI 2.1.358 writes when it tries a refused message once more
    #[test]
    fn a_refusal_s_second_try_is_one_text_record() {
        let record = || {
            let mut record = compact_user("isSynthetic");
            record["refusal_retry"] = true.into();
            record["refused_message_id"] = "msg_1".into();
            record
        };
        let mut d = after_init(false);
        assert_eq!(d.read(&record().to_string()).unwrap(), Message::Ignore);
        assert_eq!(d.read(&record().to_string()).unwrap_err(), UNSAFE);
        // the next turn has its own one
        let mut d = after_init(false);
        d.read(&record().to_string()).unwrap();
        d.start_turn();
        assert_eq!(d.read(&record().to_string()).unwrap(), Message::Ignore);
        for (key, value) in [
            ("refusal_retry", Value::from(false)),
            ("refused_message_id", Value::Null),
            ("isSynthetic", false.into()),
            ("session_id", "other".into()),
            ("tool_use_result", 1.into()),
            ("message", serde_json::json!({"role":"user","content":[{"type":"tool_result","content":"x"}]})),
            ("message", serde_json::json!({"role":"assistant","content":[{"type":"text","text":"x"}]})),
        ] {
            let mut record = record();
            record[key] = value;
            assert!(after_init(false).read(&record.to_string()).is_err(), "{key}");
        }
    }

    /// S37: switching models after a refusal is off; an answer of another model stops the turn all the same
    #[test]
    fn an_answer_of_another_model_is_a_hard_stop() {
        let lines = |model: &str| {
            [
                serde_json::json!({"type":"stream_event","event":{"type":"message_start","message":{"model":model}}}).to_string(),
                serde_json::json!({"type":"assistant","message":{"model":model,"content":[{"type":"text","text":"x"}]}}).to_string(),
            ]
        };
        for model in ["model-a", "model-a-20270101", "<synthetic>"] {
            for line in lines(model) {
                assert!(after_init(false).read(&line).is_ok(), "{model}");
            }
        }
        for model in ["model-b", "model-a-1", "model-a-2027010x", "model-a-fallback"] {
            for line in lines(model) {
                assert_eq!(after_init(false).read(&line).unwrap_err(), CodexError::Unsafe("Claude answered with another model"), "{model}");
            }
        }
    }

    /// S37: CLI 2.1.333+ may send it before init; only this exact line is passed over
    #[test]
    fn a_bare_keep_alive_before_init_is_passed_over() {
        let mut d = decoder();
        assert_eq!(d.read(r#"{"type":"keep_alive"}"#).unwrap(), Message::Ignore);
        assert_eq!(d.read(&init()).unwrap(), Message::Init);
        assert!(decoder().read(r#"{"type":"keep_alive","more":1}"#).is_err());
    }

    /// S37: CLI 2.1.358 has plugins of its own that `--safe-mode` leaves on, and it may answer a refusal with another model
    #[test]
    fn the_settings_turn_the_new_plugins_and_the_model_switch_off() {
        let settings: Value = serde_json::from_str(TEXT_SETTINGS).unwrap();
        for plugin in ["cc-plugin-privacy", "cc-plugin-flag-gate", "cc-plugin-flag", "cc-plugin-verbs"] {
            assert_eq!(settings["enabledPlugins"][format!("{plugin}@builtin")], false, "{plugin}");
        }
        assert_eq!(settings["switchModelsOnFlag"], false);
    }

    #[test]
    fn the_second_init_of_a_compaction_passes_the_same_gate_as_the_first() {
        let mut changed = serde_json::from_str::<Value>(&init()).unwrap();
        changed["tools"] = serde_json::json!(["Bash"]);
        let mut d = after_init(true);
        d.read(&status(Value::Null, "success".into())).unwrap();
        assert_eq!(d.read(&changed.to_string()).unwrap_err(), CodexError::Unsafe("Claude init does not match safe configuration"));
        // and an init that comes after the turn streamed is refused whatever asked for it
        let mut d = after_init(true);
        d.read(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"a"}}}"#).unwrap();
        assert_eq!(d.read(&init()).unwrap_err(), CodexError::Protocol("Claude init after content"));
    }

    #[test]
    fn a_failed_compaction_is_told_only_inside_one_rust_asked_for() {
        assert_eq!(after_init(true).read(&status(Value::Null, "failed".into())).unwrap(), Message::CompactFailed);
        assert_eq!(after_init(false).read(&status(Value::Null, "failed".into())).unwrap(), Message::Ignore);
        assert_eq!(after_init(true).read(&status("requesting".into(), Value::Null)).unwrap(), Message::Ignore);
        assert_eq!(after_init(true).read(&status(Value::Null, "other".into())).unwrap(), Message::Ignore);
        assert_eq!(after_init(false).read(&status("compacting".into(), Value::Null)).unwrap(), Message::Compacting);
    }
}
