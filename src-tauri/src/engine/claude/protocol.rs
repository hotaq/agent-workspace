//! Claude's stream-json boundary. This module is not connected to a process yet.
use crate::codex::{CodexError, ContextUse};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Fixed text-only command arguments. The cwd comes from the private sandbox temp directory.
pub(crate) fn text_args(model: &str, session: &str) -> Result<Vec<String>, CodexError> {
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
        "--strict-mcp-config",
        "--mcp-config",
        r#"{"mcpServers":{}}"#,
        "--tools",
        "",
        "--permission-prompts",
        "none",
        "--no-session-persistence",
        "--model",
        model,
        "--session-id",
        session,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect())
}

pub(super) fn initialize() -> String {
    serde_json::json!({"type":"control_request", "request_id":"init", "request":{"subtype":"initialize"}}).to_string()
}
pub(super) fn interrupt() -> String {
    serde_json::json!({"type":"control_request", "request_id":"interrupt", "request":{"subtype":"interrupt"}}).to_string()
}
pub(super) fn user(text: &str, session: &str) -> String {
    serde_json::json!({"type":"user", "message":{"role":"user", "content":text}, "parent_tool_use_id":null, "session_id":session}).to_string()
}

#[derive(Debug, PartialEq)]
pub(super) enum Message {
    Init,
    ControlResponse { request_id: String, ok: bool },
    Text(String),
    Usage(ContextUse),
    Result(String),
    Failure(&'static str),
    Ignore,
}

pub(super) struct Decoder {
    initialized: bool,
    failed: bool,
    model: String,
    cwd: PathBuf,
    session: String,
    input_tokens: Option<u64>,
    content_seen: bool,
}

impl Decoder {
    pub(super) fn new(model: &str, cwd: PathBuf, session: &str) -> Self {
        Self {
            initialized: false,
            failed: false,
            model: model.to_owned(),
            cwd,
            session: session.to_owned(),
            input_tokens: None,
            content_seen: false,
        }
    }

    pub(super) fn start_turn(&mut self) {
        self.input_tokens = None;
        self.content_seen = false;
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
        if value
            .get("parent_tool_use_id")
            .is_some_and(|id| !id.is_null())
        {
            return Err(CodexError::Unsafe(
                "Claude emitted a tool-associated message",
            ));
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
            return Err(CodexError::Unsafe("Claude emitted a tool or hook event"));
        }
        if kind == "control_request" {
            return Err(CodexError::Unsafe("Claude requested a control operation"));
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
                || !empty("tools")
                || !empty("mcp_servers")
                || !empty("plugins")
                || !optional_empty("agents")
            {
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
        match kind {
            "stream_event" => {
                self.content_seen = true;
                let event = &value["event"];
                if event["type"] == "message_start" {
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
                if block.is_some_and(|kind| {
                    matches!(
                        kind,
                        "tool_use" | "server_tool_use" | "mcp_tool_use" | "tool_result"
                    ) || kind.ends_with("_tool_result")
                }) || delta == Some("input_json_delta")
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
                let content = value["message"]["content"]
                    .as_array()
                    .ok_or(CodexError::Protocol("invalid Claude assistant message"))?;
                if content.iter().any(|block| {
                    block["type"].as_str().is_some_and(|kind| {
                        matches!(
                            kind,
                            "tool_use" | "server_tool_use" | "mcp_tool_use" | "tool_result"
                        ) || kind.ends_with("_tool_result")
                    })
                }) {
                    return Err(CodexError::Unsafe("Claude attempted tool use"));
                }
                Ok(Message::Ignore)
            }
            "result" => {
                let is_error = value["is_error"]
                    .as_bool()
                    .ok_or(CodexError::Protocol("invalid Claude result"))?;
                if is_error {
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
    fn init() -> String {
        serde_json::json!({"type":"system","subtype":"init","model":"model-a","cwd":std::env::temp_dir(),"session_id":"01234567-89ab-cdef-0123-456789abcdef","tools":[],"mcp_servers":[],"plugins":[],"agents":[]}).to_string()
    }

    #[test]
    fn text_arguments_are_fixed_and_forbid_tools() {
        let args = text_args("model-a", "01234567-89ab-cdef-0123-456789abcdef").unwrap();
        for flag in [
            "--safe-mode",
            "--strict-mcp-config",
            "--no-session-persistence",
            "--include-partial-messages",
        ] {
            assert!(args.iter().any(|arg| arg == flag));
        }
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
        assert!(text_args("--bad", "01234567-89ab-cdef-0123-456789abcdef").is_err());
        assert!(text_args("model-a", "../bad").is_err());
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
}
