//! The JSON-RPC requests we send and the checks we make on what comes back (codex-schema/0.169.0).

use super::*;

// ---- requests (shapes from codex-schema/0.169.0) ----

pub(crate) fn initialize_params() -> Value {
    json!({ "clientInfo": { "name": "agent-workspace", "version": env!("CARGO_PKG_VERSION") } })
}

pub(super) fn config_read_params(cwd: &Path) -> Value {
    json!({ "cwd": cwd })
}

pub(super) fn thread_start_params(cwd: &Path, ephemeral: bool, notes: &str) -> Value {
    json!({
        "approvalPolicy": "never",
        "sandbox": "read-only",
        "ephemeral": ephemeral, // true: nothing saved in Codex's session history; false: a saved chat (S8)
        "cwd": cwd, // the same private folder the server runs in and the config was checked for
        "developerInstructions": crate::memory::instructions(&text_preamble(), notes),
    })
}

/// What a text-only chat is always told first: Codex has no tools here, so it can only know the time if we tell it
pub fn text_preamble() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("The current time is {} UTC.\n{}", utc(now), crate::memory::suggest::INSTRUCTION)
}

/// Unix seconds → "2026-12-02 10:05" (UTC), days-to-date from Howard Hinnant's `civil_from_days`
pub(super) fn utc(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}", rem / 3_600, rem % 3_600 / 60)
}

pub(super) fn turn_start_params(thread_id: &str, text: &str, pick: Option<&crate::codex::models::Pick>) -> Value {
    let mut p = json!({ "threadId": thread_id, "input": [{ "type": "text", "text": text }] });
    // S14: the pick, checked against the latest model list before it got here; no pick: Codex keeps what the thread has
    if let Some(pick) = pick {
        p["model"] = json!(pick.model);
        if let Some(effort) = &pick.effort {
            p["effort"] = json!(effort);
        }
    }
    p
}

pub(super) fn turn_interrupt_params(thread_id: &str, turn_id: &str) -> Value {
    json!({ "threadId": thread_id, "turnId": turn_id })
}

/// A steer Codex showed: the turn's label, and how many of the turn's agent messages (its `parts`) come before it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Steered {
    pub turn: u64,
    pub after: usize,
}

pub(super) fn turn_steer_params(thread_id: &str, turn_id: &str, text: &str, client_id: &str) -> Value {
    json!({
        "threadId": thread_id,
        "expectedTurnId": turn_id, // Codex refuses the steer if another turn (or none) is running
        "input": [{ "type": "text", "text": text }],
        "clientUserMessageId": client_id,
    })
}

/// Command-line settings for every app-server we start.
pub(super) fn safe_args(user_mcp: &[String]) -> Vec<String> {
    let mut args: Vec<String> = ["app-server", "--listen", "stdio://"].map(String::from).to_vec();
    for feature in FEATURES_OFF {
        args.extend(["--disable".into(), feature.into()]);
    }
    for setting in [
        "sandbox_mode=\"read-only\"", "approval_policy=\"never\"", "web_search=\"disabled\"", "notify=[]", "hooks={}",
        "allow_login_shell=false", "history.persistence=\"none\"", "check_for_update_on_startup=false",
    ] {
        args.extend(["-c".into(), setting.into()]);
    }
    for name in user_mcp {
        args.extend(["-c".into(), format!("mcp_servers.{name}.enabled=false")]);
    }
    args
}

/// Checks a `config/read` result: every feature in [`FEATURES_OFF`] is off, and returns the MCP servers
/// that are still on. Anything not shaped as expected stops the call.
/// (`features` and `mcp_servers` are extra keys of `Config` in the 0.169.0 schema; the version check keeps this honest.)
pub(super) fn check_config(read: &Value) -> Result<Vec<String>, CodexError> {
    let config = read["config"].as_object().ok_or(CodexError::Protocol("config/read without a config object"))?;
    let features = config.get("features").and_then(Value::as_object).ok_or(CodexError::Protocol("config without features"))?;
    if FEATURES_OFF.iter().any(|f| features.get(*f) != Some(&json!(false))) {
        return Err(CodexError::Unsafe("a Codex feature (hooks or a tool) could not be turned off"));
    }
    let servers = match config.get("mcp_servers") {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(Value::Object(servers)) => servers,
        Some(_) => return Err(CodexError::Protocol("mcp_servers is not a table")),
    };
    let mut on = vec![];
    for (name, server) in servers {
        let server = server.as_object().ok_or(CodexError::Protocol("an MCP server entry is not a table"))?;
        if server.get("enabled") != Some(&json!(false)) {
            on.push(name.clone());
        }
    }
    on.sort();
    Ok(on)
}

/// S10: the server requests of a folder process the owner may answer (Security rules 4, 5, 7): a scoped permission
/// request, an apply_patch approval, and an MCP tool-call prompt (form mode only). Every other request, the command
/// approval included, is declined in the reader, also when a turn runs.
pub(super) fn forwarded(method: &str, params: &Value) -> bool {
    match method {
        "item/permissions/requestApproval" | "item/fileChange/requestApproval" => true,
        "mcpServer/elicitation/request" => params["mode"] == "form" && params["_meta"]["codex_approval_kind"] == "mcp_tool_call",
        _ => false,
    }
}

/// The reply to an approval request: always no. Requests we do not know get a JSON-RPC error.
pub(super) fn decline(method: &str) -> Result<Value, &'static str> {
    match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => Ok(json!({ "decision": "decline" })),
        "applyPatchApproval" | "execCommandApproval" => {
            Ok(json!({ "decision": { "denied": { "rejection": "agent-workspace does not allow commands or file changes" } } }))
        }
        "mcpServer/elicitation/request" => Ok(json!({ "action": "decline" })),
        // S10: a scoped permission request (folder chats) is answered with nothing granted, for this turn only
        "item/permissions/requestApproval" => Ok(json!({ "permissions": {}, "scope": "turn" })),
        _ => Err("agent-workspace does not allow this request"),
    }
}

/// A short code from Codex, kept only if it is plain letters (an enum value such as `usageLimitExceeded`).
pub(super) fn code_word(value: &Value) -> Option<String> {
    let word = match value {
        Value::String(s) => s.as_str(),
        Value::Object(map) if map.len() == 1 => map.keys().next()?.as_str(),
        _ => return None,
    };
    (!word.is_empty() && word.len() <= 40 && word.bytes().all(|b| b.is_ascii_alphabetic())).then(|| word.to_owned())
}

/// "agent-workspace/0.169.0 (Mac OS ...)" → "0.169.0"; anything that is not a plain version becomes "unknown"
pub(super) fn version_in(user_agent: &str) -> String {
    let v = user_agent.split_once('/').map_or("", |(_, rest)| rest.split(' ').next().unwrap_or(""));
    let plain = !v.is_empty() && v.len() <= 20 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    if plain { v.into() } else { "unknown".into() }
}

/// The settings Codex says a thread runs with (`thread/start` and `thread/resume` replies) must be ours.
pub(super) fn check_effective(reply: &Value, cwd: &Path) -> Result<(), CodexError> {
    let sandbox = &reply["sandbox"];
    let read_only = sandbox["type"] == "readOnly" && sandbox["networkAccess"] != json!(true);
    let here = reply["cwd"].as_str().and_then(|c| std::fs::canonicalize(c).ok());
    let same = here.is_some() && here == std::fs::canonicalize(cwd).ok();
    if reply["approvalPolicy"] != "never" || !read_only || !same {
        return Err(CodexError::Unsafe("Codex did not take the safe settings for this chat"));
    }
    Ok(())
}

pub(super) fn thread_list_params(folder: &Path, cursor: Option<&str>, limit: u32) -> Value {
    let mut p = json!({ "cwd": folder, "limit": limit, "sortKey": "created_at", "sortDirection": "desc" });
    if let Some(cursor) = cursor {
        p["cursor"] = json!(cursor);
    }
    p
}

pub(super) fn thread_resume_params(id: &str, folder: &Path) -> Value {
    // no `config`: nothing may change the safe settings; `excludeTurns`: the history comes from thread/turns/list
    json!({ "threadId": id, "cwd": folder, "sandbox": "read-only", "approvalPolicy": "never", "excludeTurns": true })
}

/// `toolsAndAuthOnly`: 31 ms on the real Codex, where `full` (resources too) took 2.5 s
pub(super) fn mcp_list_params(thread: &str, cursor: Option<&str>) -> Value {
    let mut p = json!({ "threadId": thread, "detail": "toolsAndAuthOnly" });
    if let Some(cursor) = cursor {
        p["cursor"] = json!(cursor);
    }
    p
}

pub(super) fn turns_list_params(id: &str, cursor: Option<&str>) -> Value {
    let mut p = json!({ "threadId": id, "itemsView": "full", "sortDirection": "desc", "limit": 50 });
    if let Some(cursor) = cursor {
        p["cursor"] = json!(cursor);
    }
    p
}
