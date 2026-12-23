//! S34: the engine side of a Links run, for the Links commands: which engine a run uses, and the run itself
//! ([`crate::engine::once`]). One run at a time and the screen's commands are the caller's.

use super::*;
use crate::engine::once::{LINKS_INSTRUCTIONS, Reply, RunHandle, links_schema};

/// The longest a run may take
const TIMEOUT: Duration = Duration::from_secs(120);

/// What the screen is told about a run that gave nothing. A cause the owner can act on (not installed, not signed in,
/// the wrong version, too much text) keeps the engine's own kind.
fn failed(e: CodexError, cancelled: bool) -> ErrorPayload {
    match e {
        _ if cancelled => claude::error("links_cancelled", "The run was cancelled"),
        CodexError::Timeout => claude::error("links_timeout", "The run took too long"),
        CodexError::TurnFailed { .. } | CodexError::Rpc { .. } | CodexError::Protocol(_) | CodexError::Unsafe(_) | CodexError::ProcessDied => {
            claude::error("links_failed", "The run failed, so nothing was kept")
        }
        e => ErrorPayload::from(&e),
    }
}

impl Chats {
    /// The engine of a run: a new Default chat's. Default has no engine of its own, so it is Codex.
    #[allow(dead_code)] // S34 PR 3 calls it
    pub(crate) fn links_engine(&self) -> EngineId {
        EngineId::Codex
    }

    /// Sends `prompt` once, with the model a new Default chat would use. Blocks until the answer or [`TIMEOUT`];
    /// `handle` cancels it from another thread.
    #[allow(dead_code)] // S34 PR 3 calls it
    pub(crate) fn links_ask(&self, prompt: &str, handle: &RunHandle) -> Result<Reply, ErrorPayload> {
        let answer = match self.links_engine() {
            EngineId::Codex => {
                let last = self.last_pick.lock().unwrap().clone();
                let pick = self.pick_for(last.as_ref());
                codex::ask_once(&self.program, LINKS_INSTRUCTIONS, prompt, pick.as_ref(), &links_schema(), TIMEOUT, handle)
            }
            #[cfg(target_os = "macos")]
            EngineId::Claude => {
                if self.claude_status() != ClaudeStatus::Ready {
                    return Err(claude::error("claude_not_ready", "Set up and sign in to Claude first"));
                }
                let model = crate::engine::claude::protocol::MODELS[1];
                self.claude_engine(self.epoch()).and_then(|engine| engine.ask_once(model, self.claude_start_effort(model).as_deref(), LINKS_INSTRUCTIONS, prompt, TIMEOUT, handle))
            }
            #[cfg(not(target_os = "macos"))]
            EngineId::Claude => Err(CodexError::Unsupported),
        };
        answer.map_err(|e| failed(e, handle.cancelled()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Fake;

    fn ask(mode: &str, cancel: bool) -> Result<Reply, ErrorPayload> {
        let fake = Fake::new(mode);
        let data = std::env::temp_dir().join(format!("aw-links-{mode}-{cancel}-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let chats = Chats::new(&fake.program(), data.join("chats"));
        let handle = RunHandle::default();
        if cancel {
            handle.cancel();
        }
        let answer = chats.links_ask("[]", &handle);
        chats.close();
        let _ = std::fs::remove_dir_all(data);
        answer
    }

    #[test]
    fn s34_a_run_from_the_app_gives_the_answer_or_says_why_not() {
        let reply = ask("once_ok", false).unwrap();
        assert_eq!(reply.input_tokens, 1234);
        assert_eq!(ask("once_tool", false).unwrap_err().kind, "links_failed");
        assert_eq!(ask("once_ok", true).unwrap_err().kind, "links_cancelled");
    }

    #[test]
    fn s34_a_cause_the_owner_can_act_on_keeps_its_own_kind() {
        assert_eq!(failed(CodexError::Timeout, false).kind, "links_timeout");
        assert_eq!(failed(CodexError::Protocol("x"), false).kind, "links_failed");
        assert_eq!(failed(CodexError::NotSignedIn, false).kind, "not_signed_in");
        assert_eq!(failed(CodexError::Stopped, true).kind, "links_cancelled");
    }
}
