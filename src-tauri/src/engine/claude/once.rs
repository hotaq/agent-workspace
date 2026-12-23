//! S34: one Claude run ([`crate::engine::once`]): the text chat's sandboxed process with no saved session and no slash
//! commands, one message, ended with the run. The chat's init gate already holds the CLI to no tools, MCP servers,
//! plugins or agents, and its decoder fails on any tool use; on top of that a second model request drops the answer.

use super::process::{self, Transport};
use crate::codex::CodexError;
use crate::engine::once::{Reply, RunHandle};
use std::path::PathBuf;
use std::process::Child;
use std::time::{Duration, Instant};

/// Added to the text chat's arguments for a run
pub(crate) const FLAGS: [&str; 2] = ["--no-session-persistence", "--disable-slash-commands"];

impl super::ClaudeEngine {
    /// Sends `text` to Claude once, under `instructions`, with the engine's own sign-in. `handle` cancels the run.
    /// Never retried here.
    #[cfg(target_os = "macos")]
    pub(crate) fn ask_once(&self, model: &str, effort: Option<&str>, instructions: &str, text: &str, timeout: Duration, handle: &RunHandle) -> Result<Reply, CodexError> {
        let start = |session: &str| {
            let mut runtime = crate::runtime::spawn_once(&self.data, &self.account, model, session, effort, instructions)
                .map_err(|_| CodexError::Unsafe("Claude sandbox could not start"))?;
            let cwd = runtime.cwd().map_err(|_| CodexError::Unsafe("Claude working directory unavailable"))?;
            let child = runtime.take_child().map_err(|_| CodexError::Unsafe("Claude process unavailable"))?;
            Ok((child, cwd, runtime)) // the runtime keeps the process's temporary files until the run ends
        };
        ask_with(start, model, text, timeout, handle)
    }
}

/// [`ClaudeEngine::ask_once`](super::ClaudeEngine::ask_once) with the process started by `start` (the app's sandboxed CLI, or a fake one in tests)
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // the app's Claude runtime is macOS only
fn ask_with<T>(
    start: impl FnOnce(&str) -> Result<(Child, PathBuf, T), CodexError>,
    model: &str,
    text: &str,
    timeout: Duration,
    handle: &RunHandle,
) -> Result<Reply, CodexError> {
    if text.len() > crate::codex::MAX_TEXT_BYTES {
        return Err(CodexError::TextTooLong);
    }
    let deadline = Instant::now() + timeout;
    let outcome = (|| {
        let session = super::new_id()?;
        let (child, cwd, _keep) = start(&session)?;
        // dropped before `_keep`: the process group is ended first
        let mut transport = Transport::new(child, model, cwd, &session)?;
        let group = transport.group();
        handle.on_cancel(move || {
            process::signal(&group);
        });
        let left = deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
        let answer = transport.turn_with_hook(text, left, || Ok(()), |_| {})?;
        let input_tokens = match transport.requests() {
            (1, Some(tokens)) => tokens,
            (0 | 1, _) => return Err(CodexError::Unsafe("Claude did not say how often it called the model")),
            _ => return Err(CodexError::Unsafe("Claude called the model more than once")),
        };
        if answer.len() > crate::codex::MAX_TEXT_BYTES {
            return Err(CodexError::Protocol("the answer is too long"));
        }
        Ok(Reply { text: answer, input_tokens })
    })();
    // a Cancel ends the process: whatever that broke is the Cancel, and an answer that came with it is dropped
    if handle.cancelled() { Err(CodexError::Stopped) } else { outcome }
}

#[cfg(test)]
mod tests;
