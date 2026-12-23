//! S34: one Codex run ([`crate::engine::once`]): an app-server of its own, an ephemeral thread in an empty private
//! folder, one turn. Codex still *offers* a few tool names to some models; `docs/probes/s34-links-codex-probe.py`
//! shows that nothing it offers can act. A call of one still costs a second model request, so that drops the answer
//! too, like any other sign of a tool.

use super::*;
use crate::engine::once::{Reply, RunHandle};
use crate::codex::models::Pick;

/// Turned off on top of [`FEATURES_OFF`] (the probe reads both lists)
const RUN_FEATURES_OFF: [&str; 1] = ["goals"];
const RUN_SETTINGS: [&str; 1] = ["tools.experimental_request_user_input.enabled=false"];
/// The lane of the notifications of every thread that has none of its own: a run has one thread, so any other id
/// there is a thread the model started
pub(super) const STRAYS: &str = "*";
/// The only items a run may show
const ITEMS: [&str; 3] = ["userMessage", "reasoning", "agentMessage"];

fn run_args(user_mcp: &[String]) -> Vec<String> {
    let mut args = safe_args(user_mcp);
    for feature in RUN_FEATURES_OFF {
        args.extend(["--disable".into(), feature.into()]);
    }
    for setting in RUN_SETTINGS {
        args.extend(["-c".into(), setting.into()]);
    }
    args
}

/// Sends `text` to Codex once, under `instructions`, for a reply that fits `schema`. `pick`: the model; none keeps
/// Codex's own. `handle` cancels it. Never retried here.
pub fn ask_once(program: &str, instructions: &str, text: &str, pick: Option<&Pick>, schema: &Value, timeout: Duration, handle: &RunHandle) -> Result<Reply, CodexError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(CodexError::TextTooLong);
    }
    let dir = WorkDir::new()?;
    let outcome = run(program, &dir.0, instructions, text, pick, schema, Instant::now() + timeout, handle);
    // a Cancel ends the process: whatever that broke is the Cancel, and an answer that came with it is dropped
    if handle.cancelled() { Err(CodexError::Stopped) } else { outcome }
}

#[allow(clippy::too_many_arguments)]
fn run(program: &str, cwd: &Path, instructions: &str, text: &str, pick: Option<&Pick>, schema: &Value, deadline: Instant, handle: &RunHandle) -> Result<Reply, CodexError> {
    // the process ends when `proc` is dropped, on every way out of here
    let proc = Proc::open_args(program, cwd, deadline, &handle.codex, &initialize_params(), run_args)?;
    let read = proc.request("config/read", config_read_params(cwd), deadline)?;
    let off = read["config"]["features"].as_object().is_some_and(|f| RUN_FEATURES_OFF.iter().all(|name| feature_off(f, name)));
    if !off {
        return Err(CodexError::Unsafe("a Codex feature could not be turned off for this run"));
    }
    proc.check_account(deadline)?;
    let strays = proc.lane(STRAYS)?;
    let mut params = thread_start_params(cwd, true, "", false);
    params["developerInstructions"] = instructions.into(); // its own, not the chat preamble
    let started = proc.request("thread/start", params, deadline).map_err(|e| proc.open_error(e, deadline))?;
    check_effective(&started, cwd)?;
    let thread = started["thread"]["id"].as_str().ok_or(CodexError::Protocol("thread/start without thread.id"))?;
    let mut lane = proc.lane(thread)?;
    let mut params = turn_start_params(thread, text, pick);
    params["outputSchema"] = schema.clone();
    proc.request("turn/start", params, deadline)?;

    let (mut answer, mut usage) = (None, None);
    loop {
        if handle.cancelled() {
            return Err(CodexError::Stopped);
        }
        let msg = match lane.next(deadline.min(Instant::now() + TICK)) {
            Err(CodexError::Timeout) if Instant::now() < deadline => None,
            other => Some(other?),
        };
        // our own thread's first notification comes before its lane, so it lands there too
        if strays.lines.try_iter().any(|m| m["params"]["threadId"].as_str().or_else(|| m["params"]["thread"]["id"].as_str()) != Some(thread)) {
            return Err(CodexError::Unsafe("Codex started another thread"));
        }
        let Some(msg) = msg else { continue };
        if msg.get("id").is_some() {
            return Err(CodexError::Unsafe("Codex asked for something")); // the drop ends the process, so no answer is needed
        }
        let params = &msg["params"];
        match msg["method"].as_str() {
            Some("item/started" | "item/completed") => {
                let item = &params["item"];
                if !item["type"].as_str().is_some_and(|kind| ITEMS.contains(&kind)) {
                    return Err(CodexError::Unsafe("Codex used a tool"));
                }
                if msg["method"] == "item/completed" && item["type"] == "agentMessage" {
                    let text = item["text"].as_str().ok_or(CodexError::Protocol("an answer without text"))?;
                    if answer.replace(text.to_owned()).is_some() {
                        return Err(CodexError::Unsafe("Codex answered twice"));
                    }
                }
            }
            // one report per model request
            Some("thread/tokenUsage/updated") => {
                let input = params["tokenUsage"]["last"]["inputTokens"].as_u64().ok_or(CodexError::Protocol("token usage without a count"))?;
                if usage.replace(input).is_some() {
                    return Err(CodexError::Unsafe("Codex called the model more than once"));
                }
            }
            Some("turn/completed") => {
                let turn = &params["turn"];
                if turn["status"] != "completed" {
                    let reason = code_word(&turn["error"]["codexErrorInfo"]).or_else(|| code_word(&turn["status"]));
                    return Err(CodexError::TurnFailed { reason: reason.unwrap_or_else(|| "unknown".into()) });
                }
                break;
            }
            _ => {}
        }
    }
    let input_tokens = usage.ok_or(CodexError::Unsafe("Codex did not say how often it called the model"))?;
    let text = answer.ok_or(CodexError::Protocol("the turn finished without an answer"))?;
    if text.len() > MAX_TEXT_BYTES {
        return Err(CodexError::Protocol("the answer is too long"));
    }
    Ok(Reply { text, input_tokens })
}
