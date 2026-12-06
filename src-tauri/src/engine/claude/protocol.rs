//! Claude's stream-json boundary. This module is not connected to a process yet.
use crate::codex::CodexError;
use serde_json::Value;

#[derive(Debug, PartialEq)]
pub(super) enum Message {
    Init,
    Text(String),
    Result { text: String, is_error: bool },
    Ignore,
}

#[derive(Default)]
pub(super) struct Decoder {
    initialized: bool,
}

impl Decoder {
    pub(super) fn read(&mut self, line: &str) -> Result<Message, CodexError> {
        if line.len() > 1_048_576 {
            return Err(CodexError::Protocol("Claude message too large"));
        }
        let value: Value =
            serde_json::from_str(line).map_err(|_| CodexError::Protocol("invalid Claude JSON"))?;
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .ok_or(CodexError::Protocol("missing Claude message type"))?;
        if kind == "control_request" {
            return Err(CodexError::Unsafe(
                "Claude requested a tool or control operation",
            ));
        }
        if kind == "system" && value.get("subtype").and_then(Value::as_str) == Some("init") {
            if self.initialized
                || value
                    .get("tools")
                    .and_then(Value::as_array)
                    .is_none_or(|v| !v.is_empty())
                || value
                    .get("mcp_servers")
                    .and_then(Value::as_array)
                    .is_none_or(|v| !v.is_empty())
            {
                return Err(CodexError::Unsafe("Claude tools or MCP are not disabled"));
            }
            self.initialized = true;
            return Ok(Message::Init);
        }
        if kind == "control_response" {
            return Ok(Message::Ignore);
        }
        if !self.initialized {
            return Err(CodexError::Protocol("Claude message before init"));
        }
        match kind {
            "stream_event" => {
                let event = &value["event"];
                if event["type"] == "content_block_start"
                    && event["content_block"]["type"] == "tool_use"
                {
                    return Err(CodexError::Unsafe("Claude attempted tool use"));
                }
                if event["type"] == "content_block_delta" && event["delta"]["type"] == "text_delta"
                {
                    let text = event["delta"]["text"]
                        .as_str()
                        .ok_or(CodexError::Protocol("invalid Claude text"))?;
                    Ok(Message::Text(text.to_owned()))
                } else {
                    Ok(Message::Ignore)
                }
            }
            "result" => {
                let is_error = value["is_error"]
                    .as_bool()
                    .ok_or(CodexError::Protocol("invalid Claude result"))?;
                let text = value["result"]
                    .as_str()
                    .ok_or(CodexError::Protocol("invalid Claude result"))?;
                Ok(Message::Result {
                    text: text.to_owned(),
                    is_error,
                })
            }
            _ => Ok(Message::Ignore),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_tools_and_mcp_before_emitting_stream() {
        let mut d = Decoder::default();
        assert!(d.read(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"hi"}}}"#).is_err());
        for init in [
            r#"{"type":"system","subtype":"init","tools":["Bash"],"mcp_servers":[]}"#,
            r#"{"type":"system","subtype":"init","tools":[],"mcp_servers":[{"name":"server"}]}"#,
            r#"{"type":"system","subtype":"init","tools":[]}"#,
        ] {
            assert!(Decoder::default().read(init).is_err());
        }
        assert_eq!(
            d.read(r#"{"type":"system","subtype":"init","tools":[],"mcp_servers":[]}"#)
                .unwrap(),
            Message::Init
        );
        assert_eq!(d.read(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"hi"}}}"#).unwrap(), Message::Text("hi".into()));
    }

    #[test]
    fn rejects_control_requests_and_invalid_result() {
        let mut d = Decoder::default();
        d.read(r#"{"type":"system","subtype":"init","tools":[],"mcp_servers":[]}"#)
            .unwrap();
        assert!(
            d.read(r#"{"type":"control_request","request":{"subtype":"can_use_tool"}}"#)
                .is_err()
        );
        assert!(d.read(r#"{"type":"result","is_error":false}"#).is_err());
        assert_eq!(
            d.read(r#"{"type":"result","is_error":false,"result":"ok"}"#)
                .unwrap(),
            Message::Result {
                text: "ok".into(),
                is_error: false
            }
        );
    }
}
