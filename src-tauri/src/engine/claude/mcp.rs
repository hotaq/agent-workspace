//! S21 PR 4: the SDK MCP server `thoth` that gives a chat with commands on its one tool, `run_command`.
//!
//! The CLI speaks JSON-RPC to Thoth over the same stream-json pipe (`control_request` `mcp_message`); this file is the
//! pure part: what a message means, what a call may say, and the one-use allow records that tie a `tools/call` to the
//! `can_use_tool` request the judge allowed (story `docs/stories/S21-claude-commands.md` §1). Nothing here runs a command.
use serde::de::{self, Deserialize, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};
#[cfg(any(target_os = "macos", test))]
use crate::runtime::command::{End, Outcome};
use crate::workspace::plain_tail;
use crate::workspace::{Activity, plain};
use std::collections::HashSet;

/// The one server name; any other `server_name` gets an error
pub(super) const SERVER: &str = "thoth";
pub(super) const TOOL: &str = "run_command";
/// The tool's name as the CLI lists it and asks about it
pub(super) const FULL_TOOL: &str = "mcp__thoth__run_command";
/// What the CLI puts before a bare tool name of the server `thoth`
pub(super) const MEMORY_PREFIX: &str = "mcp__thoth";

/// S28: the bare name of one of the three memory tools, from the name the model sees (`mcp__thoth__memory_save`); None for
/// anything else. An exact match against the list of three, never a prefix, so another tool of `thoth` is not this one
/// `rules`: the chat also has `rule_add` (S36)
pub(super) fn memory_bare(full: &str, rules: bool) -> Option<&'static str> {
    let bare = full.strip_prefix(MEMORY_PREFIX)?.strip_prefix("__")?;
    crate::memory::tools::names(rules).iter().copied().find(|name| *name == bare)
}
/// A control request that carries an `mcp_message` is refused over this many bytes
pub(super) const MAX_MESSAGE_BYTES: usize = 64 * 1024;
const MAX_COMMAND_BYTES: usize = 16384;
const MAX_CWD_BYTES: usize = 4096;
pub(super) const DEFAULT_TIMEOUT_S: u64 = 120;
const MAX_TIMEOUT_S: u64 = 600;
/// Allows that wait for their `tools/call` at once; a request over this is refused
const MAX_OPEN_ALLOWS: usize = 16;
/// The tool's description, as the story fixes it
const DESCRIPTION: &str = "Run a shell command in this chat's folder. No network. Output is cut if long.";

/// One command as the tool takes it, with the defaults filled in; two of these are equal when every field is
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Call {
    pub command: String,
    pub cwd: Option<String>,
    pub timeout_s: u64,
}

/// The parsed `arguments` of the tool, checked against the schema: only `command`, `cwd` and `timeout_s`; a string
/// `command` of 1..=16384 bytes with no NUL; a string `cwd`; an integer `timeout_s` of 1..=600 (default 120)
pub(super) fn parse_call(input: &Value) -> Result<Call, &'static str> {
    let object = input.as_object().ok_or("the arguments are not an object")?;
    if object.keys().any(|key| !matches!(key.as_str(), "command" | "cwd" | "timeout_s")) {
        return Err("the arguments have a field the tool does not take");
    }
    let command = object.get("command").and_then(Value::as_str).ok_or("command must be a string")?;
    if command.is_empty() || command.len() > MAX_COMMAND_BYTES || command.contains('\0') {
        return Err("command must be 1 to 16384 bytes with no NUL");
    }
    let cwd = match object.get("cwd") {
        None => None,
        Some(Value::String(cwd)) if !cwd.is_empty() && cwd.len() <= MAX_CWD_BYTES && !cwd.contains('\0') => Some(cwd.clone()),
        Some(_) => return Err("cwd must be a short string"),
    };
    let timeout_s = match object.get("timeout_s") {
        None => DEFAULT_TIMEOUT_S,
        Some(value) => value.as_u64().filter(|s| (1..=MAX_TIMEOUT_S).contains(s)).ok_or("timeout_s must be an integer from 1 to 600")?,
    };
    Ok(Call { command: command.to_owned(), cwd, timeout_s })
}

/// The tool as `tools/list` shows it
fn tool_entry() -> Value {
    json!({
        "name": TOOL,
        "description": DESCRIPTION,
        "inputSchema": {
            "type": "object",
            "properties": {
                "command": {"type": "string", "minLength": 1, "maxLength": MAX_COMMAND_BYTES},
                "cwd": {"type": "string", "minLength": 1, "maxLength": MAX_CWD_BYTES},
                "timeout_s": {"type": "integer", "minimum": 1, "maximum": MAX_TIMEOUT_S, "default": DEFAULT_TIMEOUT_S},
            },
            "required": ["command"],
            "additionalProperties": false,
        },
    })
}

/// True when some object in `text` has the same key twice (the parsed value would keep only one of them, and the two
/// messages of one call could then disagree about which). Text that is not JSON gives false: it is refused elsewhere.
pub(super) fn has_duplicate_key(text: &str) -> bool {
    struct Checked;
    struct Walk;
    impl<'de> Visitor<'de> for Walk {
        type Value = Checked;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("JSON")
        }
        fn visit_bool<E>(self, _: bool) -> Result<Checked, E> {
            Ok(Checked)
        }
        fn visit_i64<E>(self, _: i64) -> Result<Checked, E> {
            Ok(Checked)
        }
        fn visit_u64<E>(self, _: u64) -> Result<Checked, E> {
            Ok(Checked)
        }
        fn visit_f64<E>(self, _: f64) -> Result<Checked, E> {
            Ok(Checked)
        }
        fn visit_str<E>(self, _: &str) -> Result<Checked, E> {
            Ok(Checked)
        }
        fn visit_unit<E>(self) -> Result<Checked, E> {
            Ok(Checked)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Checked, A::Error> {
            while seq.next_element::<Checked>()?.is_some() {}
            Ok(Checked)
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Checked, A::Error> {
            let mut seen = HashSet::new();
            while let Some(key) = map.next_key::<String>()? {
                if !seen.insert(key) {
                    return Err(de::Error::custom("duplicate key"));
                }
                map.next_value::<Checked>()?;
            }
            Ok(Checked)
        }
    }
    impl<'de> Deserialize<'de> for Checked {
        fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            d.deserialize_any(Walk)
        }
    }
    match serde_json::from_str::<Checked>(text) {
        Ok(_) => false,
        Err(e) => e.to_string().starts_with("duplicate key"),
    }
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn result(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// The JSON-RPC answer of a finished call: the text Claude reads, and whether it is an error
pub(super) fn call_result(id: &Value, text: &str, is_error: bool) -> Value {
    result(id, json!({"content": [{"type": "text", "text": text}], "isError": is_error}))
}

/// A refused call: an answer that tells Claude the command was not run
pub(super) fn call_refused(id: &Value, why: &str) -> Value {
    call_result(id, &format!("not run: {why}"), true)
}

/// What one `mcp_message` asks Thoth to do
#[derive(Debug, PartialEq)]
pub(super) enum Step {
    /// Answer with this JSON-RPC message
    Reply(Value),
    /// A `tools/call` whose arguments fit the schema; the allow records decide whether it runs
    Call { id: Value, call: Call, use_id: Option<String> },
    /// S28: a `tools/call` of one of the three memory tools (the arguments are checked by the memory tools, not here)
    Memory { id: Value, tool: &'static str, arguments: Value, use_id: Option<String> },
}

pub(super) fn valid_use_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// Reads one JSON-RPC message of the CLI. `outer_use_id` is a `tool_use_id` that came with the control request itself.
/// Only `initialize`, `notifications/initialized`, `tools/list` and `tools/call` are answered; the capability is `tools`
/// alone; anything else is an error, and nothing here ever runs a command.
#[cfg(test)]
pub(super) fn step(message: &Value, outer_use_id: Option<&Value>) -> Step {
    step_with(message, outer_use_id, true, false, false)
}

/// [`step`] for a chat that has `run_command` (`commands`) and/or the three memory tools (`memory`); `tools/list` shows
/// exactly these, and a call of a tool the chat does not have is an unknown tool
pub(super) fn step_with(message: &Value, outer_use_id: Option<&Value>, commands: bool, memory: bool, rules: bool) -> Step {
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    let has_id = message.get("id").is_some();
    let Some(object) = message.as_object().filter(|m| m.get("jsonrpc") == Some(&json!("2.0"))) else {
        return Step::Reply(error(&Value::Null, -32600, "not a JSON-RPC 2.0 message"));
    };
    if has_id && !(id.is_string() || id.is_i64() || id.is_u64()) {
        return Step::Reply(error(&Value::Null, -32600, "the id is not a number or a string"));
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return Step::Reply(error(&id, -32600, "no method"));
    };
    match (method, has_id) {
        ("initialize", true) => {
            let asked = object.get("params").and_then(|p| p.get("protocolVersion")).and_then(Value::as_str);
            let version = asked.filter(|v| v.len() <= 32 && v.bytes().all(|c| c.is_ascii_digit() || c == b'-')).unwrap_or("2024-11-05");
            Step::Reply(result(
                &id,
                json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": {"name": SERVER, "version": "1"}}),
            ))
        }
        ("notifications/initialized", false) => Step::Reply(result(&id, json!({}))),
        ("tools/list", true) => {
            let mut tools: Vec<Value> = Vec::new();
            if memory {
                tools.extend(crate::memory::tools::specs(rules));
            }
            if commands {
                tools.push(tool_entry());
            }
            Step::Reply(result(&id, json!({"tools": tools})))
        }
        ("tools/call", true) => {
            let params = object.get("params").and_then(Value::as_object);
            let name = params.and_then(|p| p.get("name")).and_then(Value::as_str);
            let Some(params) = params.filter(|_| (commands && name == Some(TOOL)) || (memory && name.is_some_and(|n| crate::memory::tools::names(rules).contains(&n)))) else {
                return Step::Reply(error(&id, -32602, "unknown tool"));
            };
            // the id may come with the control request, in the message's `_meta`, both or neither; two ids must agree
            let inner = params.get("_meta").and_then(|m| m.get("claudecode/toolUseId"));
            let mut use_id = None;
            for candidate in [outer_use_id, inner].into_iter().flatten() {
                match candidate.as_str().filter(|v| valid_use_id(v)) {
                    Some(v) if use_id.is_none_or(|u| u == v) => use_id = Some(v),
                    _ => return Step::Reply(error(&id, -32602, "the call's tool_use_id is not usable")),
                }
            }
            if let Some(tool) = name.and_then(|n| crate::memory::tools::names(rules).iter().copied().find(|t| *t == n)) {
                let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
                return Step::Memory { id, tool, arguments, use_id: use_id.map(str::to_owned) };
            }
            let call = match params.get("arguments") {
                Some(arguments) => parse_call(arguments),
                None => Err("the call has no arguments"),
            };
            let call = match call {
                Ok(call) => call,
                Err(why) => return Step::Reply(error(&id, -32602, why)),
            };
            Step::Call { id, call, use_id: use_id.map(str::to_owned) }
        }
        _ => Step::Reply(error(&id, -32601, "method not available")),
    }
}

// ---- S28: the row of a memory call on the screen ----

/// The row a memory call shows, or None where nothing shows: a save is "Saved memory “…” [Undo]" (or the fixed refusal), a read or a
/// search is one step that the screen folds into "Read N memories". It is built from what Thoth kept, never from the model's words.
pub(super) fn memory_row(item: &str, tool: &str, done: &crate::memory::tools::Done) -> Option<Activity> {
    Activity::memory(item, tool, done)
}

// ---- the row of a command on the screen: the same `command` activity Codex's folder chat gives (S21 PR 5) ----

/// The why codes of a command Thoth refused before it ran, each with its own text on the screen (the web's
/// `T.step.blockedWhy`): the folder or the call is not one it runs, the turn's time for commands is spent, the disk is
/// too full, and anything else that kept it from starting
pub(super) const WHY: &str = "command";
pub(super) const WHY_TIME: &str = "command_time";
/// Pieces of output streamed to the screen, at most this many bytes in all: the screen keeps only the tail, and the end
/// of the row brings the whole (cut) output
#[cfg(any(target_os = "macos", test))]
pub(super) const MAX_STREAMED: usize = 256 * 1024;

fn row(item: &str, phase: &'static str, status: Option<&str>, detail: Value) -> Activity {
    Activity { item: item.to_owned(), kind: "command", phase, status: status.map(str::to_owned), detail }
}

/// The command began: its text is the command itself, never Claude's own description of it
#[cfg(any(target_os = "macos", test))]
pub(super) fn started(item: &str, command: &str, cwd: &str) -> Activity {
    row(item, "started", Some("inProgress"), json!({"command": plain(command), "cwd": plain(cwd), "exitCode": null, "durationMs": null, "output": null, "outputCut": false}))
}

/// A piece of the output, as it is read
#[cfg(any(target_os = "macos", test))]
pub(super) fn delta(item: &str, text: &str) -> Activity {
    row(item, "output", None, json!({"delta": plain(text)}))
}

/// Thoth did not run it (a folder outside, arguments that do not fit, a sandbox that could not be built): one neutral why
pub(super) fn declined(item: &str, command: &str, cwd: &str, why: &str) -> Activity {
    row(item, "completed", Some("declined"), json!({"command": plain(command), "cwd": plain(cwd), "exitCode": null, "durationMs": null, "output": null, "outputCut": false, "why": why}))
}

/// The end of a command that ran. An exit code is `completed` (the screen shows a code other than 0 as failed); a command
/// that Thoth ended (the limit, the output cap, the disk, the owner's Stop) is `failed` with no exit code
#[cfg(any(target_os = "macos", test))]
pub(super) fn finished(item: &str, command: &str, cwd: &str, outcome: &Outcome) -> Activity {
    let (exit, status) = match outcome.end {
        End::Exit(code) => (json!(code), "completed"),
        _ => (Value::Null, "failed"),
    };
    let (output, cut) = plain_tail(&outcome.output);
    let millis = u64::try_from(outcome.duration.as_millis()).unwrap_or(u64::MAX);
    row(item, "completed", Some(status), json!({"command": plain(command), "cwd": plain(cwd), "exitCode": exit, "durationMs": millis, "output": output, "outputCut": cut}))
}

/// The words of a refusal at the permission stage (`can_use_tool`): the CLI gives them back as the tool's error text. The
/// row of such a command is `declined`, live and read back
pub(super) const DENY_REQUEST: &str = "This request cannot be used.";
pub(super) const DENY_FOLDER: &str = "This command's folder is outside the chat's folder.";
pub(super) const DENY_QUEUE: &str = "Too many commands are waiting.";
/// The reasons of a `tools/call` that Thoth answers as not run, after `not run: `
pub(super) const NR_NOT_NOW: &str = "no command can run now";
pub(super) const NR_ALLOW_GONE: &str = "this request was not allowed, or was already used";
pub(super) const NR_ALLOW_NONE: &str = "no allowed request matches this call";
pub(super) const NR_ALLOW_MANY: &str = "more than one allowed request matches this call";
pub(super) const NR_OUTSIDE: &str = "the working folder is not inside the chat's folder";
pub(super) const NR_TIME: &str = "this turn has used its time for commands";
/// What the runner (`runtime/command.rs`) says when it did not start a command: a Stop that came first, a folder that is
/// not there or not the chat's, and a disk below the floor (the text goes on with the numbers)
pub(super) const NR_STOPPED: &str = "stopped by the owner";
pub(super) const NR_FOLDERS: [&str; 3] = ["the folder is not there", "the working folder is not there", NR_OUTSIDE];
pub(super) const NR_DISK: &str = "low disk space (";

/// The why code of the row that a "not run" reason has live (the same codes as `declined` gets there), or None when
/// there is no row live: a Stop that came first, and a call that nothing allowed ("Claude's own mistake")
fn not_run_why(why: &str) -> Option<&'static str> {
    if why == NR_STOPPED || [NR_NOT_NOW, NR_ALLOW_GONE, NR_ALLOW_NONE, NR_ALLOW_MANY].contains(&why) {
        None
    } else if why == NR_TIME {
        Some(WHY_TIME)
    } else if NR_FOLDERS.contains(&why) {
        Some(WHY)
    } else if why.starts_with(NR_DISK) {
        Some("command_disk")
    } else {
        Some("command_failed")
    }
}

/// A command read back from the CLI's saved chat: the pair of the model's `tool_use` (the command) and its `tool_result`
/// (the text the tool gave back). The row is what the screen got live, but with no duration, and `None` where there was
/// no row live. The LAST line tells first: `exit N` or `stopped: ...` means the command ran, whatever its output says
/// before (a command can print "not run: x" itself). A text that is one line `not run: <why>` with an error is a refusal,
/// with the why code of that reason; the words of a refusal at the permission stage are `declined` too; the CLI's own
/// rejection (the owner's Stop while it ran) is `failed` with no output; any other text is `failed` with the text as output
pub(super) fn saved(item: &str, command: &str, cwd: &str, result: &str, is_error: bool) -> Option<Activity> {
    let (body, last) = result.rsplit_once('\n').unwrap_or(("", result));
    let exit = last.strip_prefix("exit ").and_then(|code| code.parse::<i64>().ok());
    let ran = exit.is_some() || last.starts_with("stopped: ");
    if !ran && is_error {
        if !result.contains('\n') && let Some(why) = result.strip_prefix("not run: ") {
            return not_run_why(why).map(|code| declined(item, command, cwd, code));
        }
        if [DENY_REQUEST, DENY_FOLDER, DENY_QUEUE].iter().any(|deny| result.contains(deny)) {
            return Some(declined(item, command, cwd, WHY));
        }
    }
    let rejected = !ran && is_error && result.starts_with("The user doesn't want to proceed with this tool use");
    let output = if rejected { "" } else if ran { body } else { result };
    let (output, cut) = plain_tail(output);
    let (code, status) = match exit {
        Some(code) => (json!(code), "completed"),
        None => (Value::Null, "failed"),
    };
    Some(row(item, "completed", Some(status), json!({"command": plain(command), "cwd": plain(cwd), "exitCode": code, "durationMs": null, "output": output, "outputCut": cut})))
}

/// Turns the bytes of a pipe into text for the screen: a character cut in two by a read waits for its other half; bytes
/// that are not UTF-8 become U+FFFD
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
pub(super) struct Utf8Pieces(Vec<u8>);

#[cfg(any(target_os = "macos", test))]
impl Utf8Pieces {
    /// What waits at the end of the output: a character that never got its other half is one U+FFFD
    pub(super) fn finish(&mut self) -> String {
        let rest = std::mem::take(&mut self.0);
        String::from_utf8_lossy(&rest).into_owned()
    }

    pub(super) fn push(&mut self, bytes: &[u8]) -> String {
        self.0.extend_from_slice(bytes);
        let (text, rest) = match std::str::from_utf8(&self.0) {
            Ok(all) => (all.to_owned(), 0),
            Err(e) if e.error_len().is_none() => (String::from_utf8_lossy(&self.0[..e.valid_up_to()]).into_owned(), self.0.len() - e.valid_up_to()),
            Err(_) => (String::from_utf8_lossy(&self.0).into_owned(), 0),
        };
        let keep = self.0.len() - rest;
        self.0.drain(..keep);
        text
    }
}

/// What the judge allowed and no `tools/call` has used yet: one record per `tool_use_id`, with the parsed input
#[derive(Default)]
pub(super) struct Allows {
    open: Vec<(String, Call)>,
}

impl Allows {
    /// Records an allow; false when too many wait (the request is then refused)
    pub(super) fn add(&mut self, use_id: &str, call: Call) -> bool {
        if self.open.len() >= MAX_OPEN_ALLOWS || self.open.iter().any(|(id, _)| id == use_id) {
            return false;
        }
        self.open.push((use_id.to_owned(), call));
        true
    }

    pub(super) fn clear(&mut self) {
        self.open.clear();
    }

    /// Spends the allow a `tools/call` stands on: with an id, that one (the arguments must be the allowed ones, or the
    /// allow is gone and the call refused); without one, the only open allow that matches. An allow serves one call.
    pub(super) fn take(&mut self, use_id: Option<&str>, call: &Call) -> Result<(), &'static str> {
        let at = match use_id {
            Some(id) => self.open.iter().position(|(open, _)| open == id).ok_or(NR_ALLOW_GONE)?,
            None => {
                let mut matching = self.open.iter().enumerate().filter(|(_, (_, allowed))| allowed == call).map(|(at, _)| at);
                match (matching.next(), matching.next()) {
                    (Some(at), None) => at,
                    (None, _) => return Err(NR_ALLOW_NONE),
                    _ => return Err(NR_ALLOW_MANY),
                }
            }
        };
        let (_, allowed) = self.open.remove(at);
        if &allowed == call { Ok(()) } else { Err("the arguments are not the ones that were allowed") }
    }
}

/// S28: what the host allowed of a memory tool and no `tools/call` has used yet: one record per `tool_use_id`, with the tool
/// and the arguments as they were allowed. The same one-use rule as [`Allows`]
#[derive(Default)]
pub(super) struct MemoryAllows {
    open: Vec<(String, &'static str, Value)>,
}

impl MemoryAllows {
    pub(super) fn add(&mut self, use_id: &str, tool: &'static str, arguments: Value) -> bool {
        if self.open.len() >= MAX_OPEN_ALLOWS || self.open.iter().any(|(id, ..)| id == use_id) {
            return false;
        }
        self.open.push((use_id.to_owned(), tool, arguments));
        true
    }

    pub(super) fn clear(&mut self) {
        self.open.clear();
    }

    /// Spends the allow a `tools/call` stands on: by id, that one (the tool and the arguments must be the allowed ones);
    /// without an id, the only open allow that matches. An allow serves one call.
    pub(super) fn take(&mut self, use_id: Option<&str>, tool: &str, arguments: &Value) -> Result<(), &'static str> {
        let at = match use_id {
            Some(id) => self.open.iter().position(|(open, ..)| open == id).ok_or(NR_ALLOW_GONE)?,
            None => {
                let mut matching = self.open.iter().enumerate().filter(|(_, (_, t, a))| *t == tool && a == arguments).map(|(at, _)| at);
                match (matching.next(), matching.next()) {
                    (Some(at), None) => at,
                    (None, _) => return Err(NR_ALLOW_NONE),
                    _ => return Err(NR_ALLOW_MANY),
                }
            }
        };
        let (_, allowed_tool, allowed) = self.open.remove(at);
        if allowed_tool == tool && &allowed == arguments { Ok(()) } else { Err("the arguments are not the ones that were allowed") }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(command: &str) -> Call {
        Call { command: command.into(), cwd: None, timeout_s: DEFAULT_TIMEOUT_S }
    }
    fn tools_call(id: u64, arguments: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": "run_command", "arguments": arguments}})
    }
    fn reply(step: Step) -> Value {
        match step {
            Step::Reply(v) => v,
            other => panic!("expected a reply, got {other:?}"),
        }
    }

    #[test]
    fn the_arguments_are_checked_against_the_schema() {
        assert_eq!(parse_call(&json!({"command": "ls"})), Ok(call("ls")));
        assert_eq!(
            parse_call(&json!({"command": "ls", "cwd": "sub", "timeout_s": 600})),
            Ok(Call { command: "ls".into(), cwd: Some("sub".into()), timeout_s: 600 })
        );
        let long = "x".repeat(MAX_COMMAND_BYTES + 1);
        let fine = "x".repeat(MAX_COMMAND_BYTES);
        assert!(parse_call(&json!({ "command": fine })).is_ok());
        for bad in [
            json!(null),
            json!([]),
            json!({}),
            json!({"command": ""}),
            json!({"command": long}),
            json!({"command": "a\u{0}b"}),
            json!({"command": 1}),
            json!({"command": "ls", "extra": 1}),
            json!({"command": "ls", "cwd": ""}),
            json!({"command": "ls", "cwd": 1}),
            json!({"command": "ls", "cwd": "a\u{0}"}),
            json!({"command": "ls", "timeout_s": 0}),
            json!({"command": "ls", "timeout_s": 601}),
            json!({"command": "ls", "timeout_s": -1}),
            json!({"command": "ls", "timeout_s": 1.5}),
            json!({"command": "ls", "timeout_s": 120.0}),
            json!({"command": "ls", "timeout_s": "5"}),
            json!({"command": "ls", "timeout_s": null}),
        ] {
            assert!(parse_call(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_duplicate_key_anywhere_is_seen() {
        assert!(has_duplicate_key(r#"{"a":1,"a":2}"#));
        assert!(has_duplicate_key(r#"{"a":{"b":1,"b":1}}"#));
        assert!(has_duplicate_key(r#"[{"x":1},{"y":1,"y":2}]"#));
        assert!(has_duplicate_key(r#"{"command":"ls","command":"rm -rf x"}"#));
        assert!(!has_duplicate_key(r#"{"a":1,"b":{"a":2},"c":[{"a":3},{"a":4}]}"#));
        assert!(!has_duplicate_key(r#"{"a":"a","b":null,"c":1.5,"d":true}"#));
        assert!(!has_duplicate_key("not json"));
        // the same key written two ways is still one key
        assert!(has_duplicate_key(r#"{"a":1,"a":2}"#));
    }

    #[test]
    fn initialize_answers_with_the_tools_capability_only() {
        let init = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {"roots": {}, "sampling": {}}, "clientInfo": {"name": "x", "version": "1"}}});
        let answer = reply(step(&init, None));
        assert_eq!(answer["id"], 0);
        assert_eq!(answer["result"]["capabilities"], json!({"tools": {}}));
        assert_eq!(answer["result"]["serverInfo"]["name"], "thoth");
        assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
        // an odd version is not echoed
        let odd = json!({"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {"protocolVersion": "<script>"}});
        assert_eq!(reply(step(&odd, None))["result"]["protocolVersion"], "2024-11-05");
        let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        assert_eq!(reply(step(&note, None))["result"], json!({}));
    }

    #[test]
    fn tools_list_names_the_one_tool() {
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        let answer = reply(step(&list, None));
        let tools = answer["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], "run_command");
        assert_eq!(tools[0]["description"], "Run a shell command in this chat's folder. No network. Output is cut if long.");
        assert_eq!(tools[0]["inputSchema"]["additionalProperties"], false);
        assert_eq!(tools[0]["inputSchema"]["required"], json!(["command"]));
    }

    #[test]
    fn any_other_method_or_shape_is_an_error() {
        for message in [
            json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "prompts/list"}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "completion/complete"}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "notifications/initialized"}), // a notification has no id
            json!({"jsonrpc": "2.0", "method": "tools/list"}),                          // a request has one
            json!({"jsonrpc": "2.0", "method": "notifications/cancelled"}),
            json!({"jsonrpc": "1.0", "id": 1, "method": "tools/list"}),
            json!({"id": 1, "method": "tools/list"}),
            json!({"jsonrpc": "2.0", "id": 1}),
            json!({"jsonrpc": "2.0", "id": 1, "method": 5}),
            json!({"jsonrpc": "2.0", "id": {"a": 1}, "method": "tools/list"}),
            json!({"jsonrpc": "2.0", "id": 1.5, "method": "tools/list"}),
            json!([]),
            json!("tools/list"),
            json!(null),
        ] {
            let answer = reply(step(&message, None));
            assert!(answer.get("error").is_some(), "{message}");
            assert!(answer.get("result").is_none(), "{message}");
        }
    }

    #[test]
    fn a_call_is_read_only_when_the_tool_and_arguments_fit() {
        let ok = step(&tools_call(7, json!({"command": "ls", "cwd": "sub"})), None);
        assert_eq!(
            ok,
            Step::Call { id: json!(7), call: Call { command: "ls".into(), cwd: Some("sub".into()), timeout_s: 120 }, use_id: None }
        );
        for bad in [
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "Bash", "arguments": {"command": "ls"}}}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "mcp__thoth__run_command", "arguments": {"command": "ls"}}}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"arguments": {"command": "ls"}}}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "run_command"}}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": "run_command"}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call"}),
            tools_call(1, json!({"command": "ls", "extra": true})),
            tools_call(1, json!({"command": ["ls"]})),
            tools_call(1, json!({"command": "ls", "timeout_s": 9999})),
        ] {
            assert!(reply(step(&bad, None)).get("error").is_some(), "{bad}");
        }
    }

    #[test]
    fn the_tool_use_id_of_a_call_comes_from_either_place_and_both_must_agree() {
        let with_meta = |meta: Value| {
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "run_command", "arguments": {"command": "ls"}, "_meta": meta}})
        };
        let id_of = |step: Step| match step {
            Step::Call { use_id, .. } => Some(use_id),
            _ => None,
        };
        assert_eq!(id_of(step(&with_meta(json!({"claudecode/toolUseId": "tu-1"})), None)), Some(Some("tu-1".into())));
        assert_eq!(id_of(step(&tools_call(1, json!({"command": "ls"})), Some(&json!("tu-2")))), Some(Some("tu-2".into())));
        assert_eq!(id_of(step(&with_meta(json!({"claudecode/toolUseId": "tu-3"})), Some(&json!("tu-3")))), Some(Some("tu-3".into())));
        assert_eq!(id_of(step(&with_meta(json!({"other": 1})), None)), Some(None));
        // two ids that differ, or one that is not an id, are an error
        assert_eq!(id_of(step(&with_meta(json!({"claudecode/toolUseId": "tu-3"})), Some(&json!("tu-4")))), None);
        assert_eq!(id_of(step(&with_meta(json!({"claudecode/toolUseId": 5})), None)), None);
        assert_eq!(id_of(step(&with_meta(json!({"claudecode/toolUseId": "a b"})), None)), None);
        assert_eq!(id_of(step(&tools_call(1, json!({"command": "ls"})), Some(&json!(["x"])))), None);
    }

    #[test]
    fn an_allow_serves_one_call_with_the_allowed_arguments() {
        let mut allows = Allows::default();
        assert!(allows.add("tu-1", call("ls")));
        assert!(!allows.add("tu-1", call("ls")), "one record per id");
        assert_eq!(allows.take(Some("tu-1"), &call("ls")), Ok(()));
        assert!(allows.take(Some("tu-1"), &call("ls")).is_err(), "used once");
        assert!(allows.take(Some("tu-9"), &call("ls")).is_err(), "an unknown id");
        // different arguments are refused and burn the allow
        assert!(allows.add("tu-2", call("ls")));
        assert!(allows.take(Some("tu-2"), &call("ls -la")).is_err());
        assert!(allows.take(Some("tu-2"), &call("ls")).is_err());
        // one field of three
        for other in [
            Call { cwd: Some("x".into()), ..call("ls") },
            Call { timeout_s: 5, ..call("ls") },
            Call { command: "ls ".into(), ..call("ls") },
            Call { command: "LS".into(), ..call("ls") },
        ] {
            assert!(allows.add("tu-3", call("ls")));
            assert!(allows.take(Some("tu-3"), &other).is_err(), "{other:?}");
        }
    }

    #[test]
    fn a_call_with_no_id_runs_only_on_exactly_one_matching_allow() {
        let mut allows = Allows::default();
        assert!(allows.take(None, &call("ls")).is_err(), "nothing allowed");
        assert!(allows.add("tu-1", call("ls")));
        assert!(allows.add("tu-2", call("pwd")));
        assert!(allows.take(None, &call("date")).is_err(), "none matches");
        assert_eq!(allows.take(None, &call("pwd")), Ok(()));
        assert!(allows.take(None, &call("pwd")).is_err(), "consumed");
        assert!(allows.add("tu-3", call("ls")));
        assert!(allows.take(None, &call("ls")).is_err(), "two match: which one is not known");
        assert!(allows.take(Some("tu-1"), &call("ls")).is_ok(), "and the id settles it");
        assert_eq!(allows.take(None, &call("ls")), Ok(()), "now exactly one");
    }

    #[test]
    fn the_open_allows_are_few() {
        let mut allows = Allows::default();
        for n in 0..MAX_OPEN_ALLOWS {
            assert!(allows.add(&format!("tu-{n}"), call("ls")));
        }
        assert!(!allows.add("tu-more", call("ls")));
        allows.clear();
        assert!(allows.add("tu-more", call("ls")));
    }

    #[test]
    fn a_result_is_text_with_the_error_flag() {
        let ok = call_result(&json!(3), "hi\nexit 0", false);
        assert_eq!(ok["id"], 3);
        assert_eq!(ok["result"], json!({"content": [{"type": "text", "text": "hi\nexit 0"}], "isError": false}));
        let refused = call_refused(&json!("a"), "no");
        assert_eq!(refused["result"]["isError"], true);
        assert_eq!(refused["result"]["content"][0]["text"], "not run: no");
    }

    fn outcome(end: End, output: &str) -> Outcome {
        Outcome { end, output: output.into(), output_bytes: output.len() as u64, cut: false, duration: std::time::Duration::from_millis(1500), group: 1 }
    }

    #[test]
    fn a_command_row_shows_the_command_itself_and_ends_with_what_happened() {
        let start = started("tu-1", "ls -la", "/work");
        assert_eq!((start.item.as_str(), start.kind, start.phase, start.status.as_deref()), ("tu-1", "command", "started", Some("inProgress")));
        assert_eq!(start.detail["command"], "ls -la");
        assert_eq!(start.detail["cwd"], "/work");
        let piece = delta("tu-1", "a\u{1b}[31mb\n");
        assert_eq!((piece.phase, piece.status), ("output", None));
        assert_eq!(piece.detail["delta"], "ab\n", "no escape sequence reaches the screen");
        // an exit code of any value is a command that ran to its end (the screen shows a code other than 0 as failed)
        let done = finished("tu-1", "ls -la", "/work", &outcome(End::Exit(3), "oops\n"));
        assert_eq!((done.phase, done.status.as_deref()), ("completed", Some("completed")));
        assert_eq!(done.detail["exitCode"], 3);
        assert_eq!(done.detail["durationMs"], 1500);
        assert_eq!(done.detail["output"], "oops\n");
        // a command that Thoth ended has no exit code
        for end in [End::Timeout(5), End::Owner, End::TooMuchOutput, End::LowDisk] {
            let ended = finished("tu-1", "sleep 9", "/work", &outcome(end, ""));
            assert_eq!(ended.status.as_deref(), Some("failed"));
            assert_eq!(ended.detail["exitCode"], Value::Null);
        }
        let refused = declined("tu-2", "rm -rf x", "../x", WHY);
        assert_eq!((refused.phase, refused.status.as_deref()), ("completed", Some("declined")));
        assert_eq!(refused.detail["why"], WHY);
        assert_eq!(WHY, "command", "the web's blockedWhy has this key");
    }

    /// What a saved result becomes: (status, why or exit code, output), or None when the screen had no row live
    fn read_back(command: &str, result: &str, is_error: bool) -> Option<(String, String, String)> {
        saved("tu-9", command, "/work", result, is_error).map(|row| {
            assert_eq!((row.item.as_str(), row.kind, row.phase), ("tu-9", "command", "completed"));
            assert_eq!(row.detail["command"], command);
            let what = if row.status.as_deref() == Some("declined") { row.detail["why"].as_str().unwrap().to_owned() } else { row.detail["exitCode"].to_string() };
            (row.status.unwrap(), what, row.detail["output"].as_str().unwrap_or("<none>").to_owned())
        })
    }
    fn row3(status: &str, what: &str, output: &str) -> Option<(String, String, String)> {
        Some((status.into(), what.into(), output.into()))
    }

    #[test]
    fn the_reasons_of_the_runner_and_the_reasons_read_back_are_one_list() {
        use crate::runtime::command::{floor, not_run, Kind, NotRun, WHY_DISK, WHY_FOLDERS, WHY_STOPPED};
        assert_eq!((NR_STOPPED, NR_FOLDERS, NR_DISK), (WHY_STOPPED, WHY_FOLDERS, WHY_DISK));
        // every reason the runner can give: the live row has the why code of its kind, and the saved text gives the same one
        let mut all = vec![
            NotRun(WHY_STOPPED.into(), Kind::Stopped),
            floor(Some(1), 2).unwrap_err(),
            floor(None, 2).unwrap_err(),
            not_run("the command is empty, too long or has a NUL byte"),
            not_run("the time limit is out of range"),
            not_run("no private temp could be made"),
            not_run("the sandbox cannot be built (x)"),
            not_run("the command could not start (x)"),
        ];
        all.extend(WHY_FOLDERS.iter().map(|why| NotRun((*why).into(), Kind::Folder)));
        for gone in all {
            let line = gone.line();
            let why = line.strip_prefix("not run: ").unwrap();
            assert_eq!(not_run_why(why), gone.why_code(), "{line}");
            let saved = read_back("x", &line, true);
            match gone.why_code() {
                Some(code) => assert_eq!(saved, row3("declined", code, "<none>"), "{line}"),
                None => assert_eq!(saved, None, "{line}"),
            }
        }
        assert_eq!(WHY_TIME, "command_time");
    }

    #[test]
    fn a_saved_result_gives_the_row_that_the_screen_had_and_none_where_it_had_none() {
        // no row live: a Stop that came first, no command could run now, a call that nothing allowed
        for text in [
            "not run: stopped by the owner",
            "not run: no command can run now",
            "not run: this request was not allowed, or was already used",
            "not run: no allowed request matches this call",
            "not run: more than one allowed request matches this call",
        ] {
            assert_eq!(read_back("ls", text, true), None, "{text}");
        }
        // a row live, with the code it had
        assert_eq!(read_back("ls", "not run: this turn has used its time for commands", true), row3("declined", "command_time", "<none>"));
        assert_eq!(read_back("ls", "not run: the working folder is not inside the chat's folder", true), row3("declined", "command", "<none>"));
        assert_eq!(read_back("ls", "not run: low disk space (1 GiB free, 2 GiB needed)", true), row3("declined", "command_disk", "<none>"));
        assert_eq!(read_back("ls", "not run: the free disk space cannot be read", true), row3("declined", "command_failed", "<none>"));
        assert_eq!(read_back("ls", "not run: the sandbox cannot be built (x)", true), row3("declined", "command_failed", "<none>"));
        // a reason that nothing knows is a failure of the runner, the same word as any other
        assert_eq!(read_back("ls", "not run: something new", true), row3("declined", "command_failed", "<none>"));
        // the permission stage: three texts, all `command` (the screen showed them as declined; the CLI saves them as errors)
        for text in [DENY_REQUEST, DENY_FOLDER, DENY_QUEUE] {
            assert_eq!(read_back("ls", text, true), row3("declined", "command", "<none>"), "{text}");
        }
    }

    #[test]
    fn what_the_last_line_says_comes_before_anything_the_command_printed() {
        // a command that printed a refusal of its own and then ran to its end is a command that ran (Security L2 of #236)
        assert_eq!(read_back("echo", "not run: x\nexit 1", true), row3("completed", "1", "not run: x"));
        assert_eq!(read_back("echo", "not run: stopped by the owner\nexit 0", false), row3("completed", "0", "not run: stopped by the owner"));
        assert_eq!(read_back("echo", "not run: x\nstopped: timeout after 5 s", true), row3("failed", "null", "not run: x"));
        assert_eq!(read_back("echo", "This request cannot be used.\nexit 2", true), row3("completed", "2", "This request cannot be used."));
        assert_eq!(read_back("echo", "The user doesn't want to proceed with this tool use\nexit 1", true), row3("completed", "1", "The user doesn't want to proceed with this tool use"));
        // only a text that is one line of `not run: ...` is a refusal
        assert_eq!(read_back("echo", "not run: low disk space (1 GiB free, 2 GiB needed)\nand more", true), row3("failed", "null", "not run: low disk space (1 GiB free, 2 GiB needed)\nand more"));
        // an output with no status line at all is not a command that ran
        assert_eq!(read_back("echo", "exit", false), row3("failed", "null", "exit"));
        // a command that ran, with and without output
        assert_eq!(read_back("ls", "a\nb\nexit 0", false), row3("completed", "0", "a\nb"));
        assert_eq!(read_back("true", "exit 0", false), row3("completed", "0", ""));
        assert_eq!(read_back("sleep 9", "stopped: by the owner", true), row3("failed", "null", ""));
        // the CLI's own rejection (the owner's Stop while it ran) is a failure with no output
        let stop = "The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). STOP what you are doing.";
        assert_eq!(read_back("sleep 9", stop, true), row3("failed", "null", ""));
    }

    #[test]
    fn text_cut_between_two_reads_is_joined_and_bytes_that_are_not_text_are_replaced() {
        let mut pieces = Utf8Pieces::default();
        let e = "é".as_bytes();
        assert_eq!(pieces.push(b"a"), "a");
        assert_eq!(pieces.push(&e[..1]), "", "half of a character waits");
        assert_eq!(pieces.push(&e[1..]), "é");
        let thai = "ก".as_bytes();
        assert_eq!(pieces.push(&[b'x', thai[0], thai[1]]), "x");
        assert_eq!(pieces.push(&[thai[2], b'y']), "กy");
        // bytes that no character starts with are replaced at once; the next read goes on as normal
        assert_eq!(pieces.push(&[b'a', 0xff, b'b']), "a\u{fffd}b");
        assert_eq!(pieces.push(b"c"), "c");
        // a lead byte that is followed by a wrong byte: it is replaced and the next byte is kept
        assert_eq!(pieces.push(&[0xc3, b'z']), "\u{fffd}z");
        // the output ends in the middle of a character: it is one U+FFFD at the end, and nothing waits after that
        assert_eq!(pieces.push(&e[..1]), "");
        assert_eq!(pieces.finish(), "\u{fffd}");
        assert_eq!(pieces.finish(), "");
        assert_eq!(pieces.push(b"ok"), "ok");
    }

    // ---- S28: the three memory tools of `thoth` ----

    fn names_of(step: Step) -> Vec<String> {
        reply(step)["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect()
    }

    #[test]
    fn the_memory_names_are_exactly_the_three_of_thoth_and_nothing_that_merely_starts_like_them() {
        assert_eq!(memory_bare("mcp__thoth__memory_save", false), Some("memory_save"));
        assert_eq!(memory_bare("mcp__thoth__memory_read", false), Some("memory_read"));
        assert_eq!(memory_bare("mcp__thoth__memory_search", false), Some("memory_search"));
        for other in ["memory_save", "mcp__thoth__memory_save2", "mcp__thoth__memory_", "mcp__thoth__run_command", "mcp__other__memory_save", "mcp__thoth__memory_save ", "MCP__thoth__memory_save", "mcp__thoth__memory_delete", ""] {
            assert_eq!(memory_bare(other, false), None, "{other:?}");
        }
    }

    #[test]
    fn tools_list_has_the_memory_tools_alone_with_commands_off_and_with_run_command_when_on() {
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        assert_eq!(names_of(step_with(&list, None, false, true, false)), ["memory_read", "memory_search", "memory_save"]);
        assert_eq!(names_of(step_with(&list, None, true, true, false)), ["memory_read", "memory_search", "memory_save", "run_command"]);
        assert_eq!(names_of(step_with(&list, None, true, false, false)), ["run_command"]);
        let tools = reply(step_with(&list, None, false, true, false))["result"]["tools"].clone();
        for tool in tools.as_array().unwrap() {
            assert_eq!(tool["inputSchema"]["additionalProperties"], false, "{tool}");
            let keys: Vec<&str> = tool["inputSchema"]["properties"].as_object().unwrap().keys().map(String::as_str).collect();
            for banned in ["scope", "folder", "path", "chat", "author", "engine", "source", "tag", "id"] {
                assert!(!keys.contains(&banned), "{} has {banned}", tool["name"]);
            }
        }
    }

    #[test]
    fn s36_a_chat_with_the_rules_on_also_lists_and_takes_rule_add_and_one_with_them_off_refuses_it() {
        let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        assert_eq!(names_of(step_with(&list, None, false, true, true)), ["memory_read", "memory_search", "memory_save", "rule_add"]);
        let add = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "rule_add", "arguments": {"text": "Use tabs"}}});
        assert!(matches!(step_with(&add, None, false, true, true), Step::Memory { tool: "rule_add", .. }));
        assert_eq!(reply(step_with(&add, None, false, true, false))["error"]["code"], -32602);
        assert_eq!((memory_bare("mcp__thoth__rule_add", true), memory_bare("mcp__thoth__rule_add", false)), (Some("rule_add"), None));
    }

    #[test]
    fn a_memory_call_is_a_memory_step_only_for_a_chat_that_has_the_tools_and_run_command_only_for_one_with_commands() {
        let save = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "memory_save", "arguments": {"text": "Use tabs"}}});
        let id = json!("tu-1");
        match step_with(&save, Some(&id), false, true, false) {
            Step::Memory { tool, arguments, use_id, .. } => assert_eq!((tool, arguments, use_id.as_deref()), ("memory_save", json!({"text": "Use tabs"}), Some("tu-1"))),
            other => panic!("{other:?}"),
        }
        assert_eq!(reply(step_with(&save, None, true, false, false))["error"]["code"], -32602, "a chat without the memory tools");
        let run = tools_call(8, json!({"command": "ls"}));
        assert_eq!(reply(step_with(&run, None, false, true, false))["error"]["code"], -32602, "a chat without commands");
        assert!(matches!(step_with(&run, None, true, true, false), Step::Call { .. }));
        // two ids that disagree are no call
        let meta = json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": "memory_read", "arguments": {"ref": "a1234567"}, "_meta": {"claudecode/toolUseId": "tu-2"}}});
        assert_eq!(reply(step_with(&meta, Some(&id), false, true, false))["error"]["code"], -32602);
    }

    #[test]
    fn a_memory_allow_serves_one_call_with_the_arguments_that_were_allowed() {
        let mut allows = MemoryAllows::default();
        let args = json!({"text": "one"});
        assert!(allows.add("tu-1", "memory_save", args.clone()));
        assert!(!allows.add("tu-1", "memory_save", args.clone()), "an id asks once");
        assert_eq!(allows.take(Some("tu-1"), "memory_save", &json!({"text": "two"})), Err("the arguments are not the ones that were allowed"));
        assert_eq!(allows.take(Some("tu-1"), "memory_save", &args), Err(NR_ALLOW_GONE), "spent even by a call that did not fit");
        assert!(allows.add("tu-2", "memory_save", args.clone()));
        assert_eq!(allows.take(Some("tu-2"), "memory_save", &args), Ok(()));
        assert_eq!(allows.take(Some("tu-2"), "memory_save", &args), Err(NR_ALLOW_GONE), "one allow, one call");
        // without an id: the only open allow that matches
        assert!(allows.add("tu-3", "memory_search", json!({"query": "a"})));
        assert_eq!(allows.take(None, "memory_save", &args), Err(NR_ALLOW_NONE));
        assert_eq!(allows.take(None, "memory_search", &json!({"query": "a"})), Ok(()));
        // a new turn starts with none
        assert!(allows.add("tu-4", "memory_read", json!({"ref": "a1234567"})));
        allows.clear();
        assert_eq!(allows.take(Some("tu-4"), "memory_read", &json!({"ref": "a1234567"})), Err(NR_ALLOW_GONE));
        // never more than the cap are open
        for n in 0..MAX_OPEN_ALLOWS {
            assert!(allows.add(&format!("u{n}"), "memory_read", json!({"ref": "a1234567"})));
        }
        assert!(!allows.add("one-more", "memory_read", json!({"ref": "a1234567"})));
    }

    #[test]
    fn the_row_of_a_memory_call_comes_from_what_thoth_kept() {
        use crate::memory::tools::{Done, Saved};
        use crate::memory::Scope;
        let saved = Done {
            result: json!({"saved": true}),
            is_error: false,
            saved: Some(Saved { scope: Scope::All, id: "i".into(), reference: "a1234567".into(), text: "Use tabs".into(), outside: true }),
            proposal: None,
            same_rule: None,
        };
        let row = memory_row("tu-1", "memory_save", &saved).unwrap();
        assert_eq!((row.kind, row.phase, row.status.as_deref()), ("memory", "completed", Some("completed")));
        assert_eq!((row.detail["scope"].as_str(), row.detail["text"].as_str(), row.detail["outside"].as_bool()), (Some("all"), Some("Use tabs"), Some(true)));
        let refused = Done { result: json!({"error": "memory_not_allowed", "message": "No."}), is_error: true, saved: None, proposal: None, same_rule: None };
        assert_eq!(memory_row("tu-2", "memory_save", &refused).unwrap().status.as_deref(), Some("declined"));
        let card = Done { result: json!({"proposed": true}), is_error: false, saved: None, proposal: Some("x".into()), same_rule: None };
        assert!(memory_row("tu-3", "memory_save", &card).is_none(), "the card is its own row");
        let search = Done { result: json!({"results": [1, 2]}), is_error: false, saved: None, proposal: None, same_rule: None };
        assert_eq!(memory_row("tu-4", "memory_search", &search).unwrap().detail["count"], 2);
        let bad = Done { result: json!({"error": "memory_bad_arguments"}), is_error: true, saved: None, proposal: None, same_rule: None };
        assert!(memory_row("tu-5", "memory_read", &bad).is_none());
    }
}
