//! S34: the engine side of a Links run, for the Links commands: which engine a run uses, and the run itself
//! ([`crate::engine::once`]), one at a time. The screen's commands are [`crate::links::session`].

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
        CodexError::TurnFailed { .. } | CodexError::Rpc { .. } | CodexError::ProcessDied => claude::error("links_stopped", "The engine stopped before it answered"),
        // Thoth dropped the run: no cause to name, and no engine text
        CodexError::Protocol(_) | CodexError::Unsafe(_) => claude::error("links_error", "The run failed, so nothing was kept"),
        e => ErrorPayload::from(&e),
    }
}

/// The one run going on; the slot is free again when this is dropped
pub(crate) struct LinksRun {
    chats: Arc<Chats>,
    pub(crate) handle: Arc<RunHandle>,
}

impl Drop for LinksRun {
    fn drop(&mut self) {
        *self.chats.links_run.lock().unwrap() = None;
    }
}

impl Chats {
    /// Takes the slot for one run. `since`: [`Chats::epoch`] when the run was asked for; after a close none starts.
    pub(crate) fn links_start(self: &Arc<Self>, since: u64) -> Result<LinksRun, ErrorPayload> {
        let mut slot = self.links_run.lock().unwrap();
        if self.epoch() != since {
            return Err(claude::error("links_cancelled", "The run was cancelled"));
        }
        if slot.is_some() {
            return Err(claude::error("links_busy", "Another run has not ended yet"));
        }
        let handle = Arc::new(RunHandle::default());
        *slot = Some(handle.clone());
        Ok(LinksRun { chats: self.clone(), handle })
    }

    /// Ends the run going on, if any
    pub(crate) fn links_cancel(&self) {
        if let Some(handle) = &*self.links_run.lock().unwrap() {
            handle.cancel();
        }
    }

    /// The engine of a run: a new Default chat's. Default has no engine of its own, so it is Codex.
    pub(crate) fn links_engine(&self) -> EngineId {
        EngineId::Codex
    }

    /// Sends `prompt` once, with the model a new Default chat would use. Blocks until the answer or [`TIMEOUT`];
    /// `handle` cancels it from another thread.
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
                let model = crate::engine::claude::protocol::DEFAULT_MODEL;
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
        assert_eq!(ask("once_tool", false).unwrap_err().kind, "links_error");
        assert_eq!(ask("once_ok", true).unwrap_err().kind, "links_cancelled");
    }

    #[test]
    fn s34_one_run_at_a_time_and_closing_the_app_ends_it() {
        let fake = Fake::new("once_hang");
        let data = std::env::temp_dir().join(format!("aw-links-close-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let chats = Arc::new(Chats::new(&fake.program(), data.join("chats")));
        let since = chats.epoch();
        let run = chats.links_start(since).unwrap();
        assert_eq!(chats.links_start(since).err().unwrap().kind, "links_busy");
        let running = {
            let chats = chats.clone();
            std::thread::spawn(move || chats.links_ask("[]", &run.handle))
        };
        fake.wait_started();
        let closed = std::time::Instant::now();
        chats.close();
        assert_eq!(running.join().unwrap().unwrap_err().kind, "links_cancelled");
        assert!(closed.elapsed() < Duration::from_secs(5), "closing does not wait for the time limit");
        fake.assert_none_running();
        // asked for before the close: it never starts; a new one may
        assert_eq!(chats.links_start(since).err().unwrap().kind, "links_cancelled");
        chats.links_start(chats.epoch()).unwrap();
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn s34_a_page_load_ends_the_run() {
        let fake = Fake::new("once_hang");
        let data = std::env::temp_dir().join(format!("aw-links-reload-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let chats = Arc::new(Chats::new(&fake.program(), data.join("chats")));
        let run = chats.links_start(chats.epoch()).unwrap();
        let running = {
            let chats = chats.clone();
            std::thread::spawn(move || chats.links_ask("[]", &run.handle))
        };
        fake.wait_started();
        chats.page_loaded();
        assert_eq!(running.join().unwrap().unwrap_err().kind, "links_cancelled");
        chats.close();
        fake.assert_none_running();
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn s34_a_cause_the_owner_can_act_on_keeps_its_own_kind() {
        assert_eq!(failed(CodexError::Timeout, false).kind, "links_timeout");
        assert_eq!(failed(CodexError::Protocol("x"), false).kind, "links_error");
        assert_eq!(failed(CodexError::ProcessDied, false).kind, "links_stopped");
        assert_eq!(failed(CodexError::TurnFailed { reason: "usageLimitExceeded".into() }, false).kind, "links_stopped");
        assert_eq!(failed(CodexError::NotSignedIn, false).kind, "not_signed_in");
        assert_eq!(failed(CodexError::Stopped, true).kind, "links_cancelled");
    }
}
