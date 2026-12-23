//! The Codex run against `tests/fake-codex.py` (modes `once_*`); the Claude one is tested in `claude/once`
use super::*;
use crate::codex::{CodexError, ask_once, models::Pick};
use crate::testkit::{Fake, SHORT};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn run(fake: &Fake, text: &str, timeout: Duration, handle: &RunHandle) -> Result<Reply, CodexError> {
    let pick = Pick { model: "model-a".into(), effort: Some("low".into()) };
    ask_once(&fake.program(), LINKS_INSTRUCTIONS, text, Some(&pick), &links_schema(), timeout, handle)
}

#[test]
fn s34_a_codex_run_sends_its_own_instructions_and_schema_and_leaves_nothing_behind() {
    let fake = Fake::new("once_ok");
    let reply = run(&fake, "[1]", SHORT, &RunHandle::default()).unwrap();
    assert_eq!(reply.input_tokens, 1234);
    let sent: Value = serde_json::from_str(&reply.text).unwrap();
    assert_eq!(sent, json!({"text": "[1]", "model": "model-a", "effort": "low", "schema": links_schema(), "instructions": LINKS_INSTRUCTIONS}));
    fake.assert_none_running();
}

#[test]
fn s34_a_codex_answer_that_came_with_any_sign_of_a_tool_is_dropped() {
    for mode in ["once_tool", "once_two_requests", "once_no_usage", "once_other_thread", "once_new_thread", "once_asks", "once_two_answers", "once_goals_on", "once_loose", "once_late_thread"] {
        let fake = Fake::new(mode);
        let reply = run(&fake, "[1]", SHORT, &RunHandle::default());
        assert!(matches!(reply, Err(CodexError::Unsafe(_))), "{mode}: {reply:?}");
        fake.assert_none_running();
    }
}

#[test]
fn s34_a_codex_turn_that_fails_or_says_nothing_is_an_error() {
    let fake = Fake::new("once_failed");
    assert!(matches!(run(&fake, "[1]", SHORT, &RunHandle::default()), Err(CodexError::TurnFailed { .. })));
    let fake = Fake::new("once_no_answer");
    assert!(matches!(run(&fake, "[1]", SHORT, &RunHandle::default()), Err(CodexError::Protocol(_))));
}

#[test]
fn s34_a_codex_run_needs_a_sign_in_and_drops_an_answer_over_the_limit() {
    let fake = Fake::new("once_signed_out");
    assert!(matches!(run(&fake, "[1]", SHORT, &RunHandle::default()), Err(CodexError::NotSignedIn)));
    fake.assert_none_running();
    // the fake answers with what it was sent and more, so the largest text gives an answer over the limit
    let fake = Fake::new("once_ok");
    let reply = run(&fake, &"a".repeat(crate::codex::MAX_TEXT_BYTES), SHORT, &RunHandle::default());
    assert!(matches!(reply, Err(CodexError::Protocol("the answer is too long"))), "{reply:?}");
    fake.assert_none_running();
}

#[test]
fn s34_a_claude_process_that_started_after_cancel_is_ended_at_once() {
    let handle = RunHandle::default();
    handle.cancel();
    let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = ended.clone();
    handle.on_cancel(move || seen.store(true, std::sync::atomic::Ordering::SeqCst));
    assert!(ended.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn s34_the_time_limit_ends_the_codex_process() {
    let fake = Fake::new("once_hang");
    let reply = run(&fake, "[1]", Duration::from_secs(3), &RunHandle::default());
    assert!(matches!(reply, Err(CodexError::Timeout)), "{reply:?}");
    fake.assert_none_running();
}

#[test]
fn s34_cancel_ends_the_codex_process() {
    let fake = Arc::new(Fake::new("once_hang"));
    let handle = Arc::new(RunHandle::default());
    let running = {
        let (fake, handle) = (fake.clone(), handle.clone());
        std::thread::spawn(move || run(&fake, "[1]", Duration::from_secs(60), &handle))
    };
    fake.wait_started();
    let cancelled = Instant::now();
    handle.cancel();
    let reply = running.join().unwrap();
    assert!(matches!(reply, Err(CodexError::Stopped)), "{reply:?}");
    assert!(cancelled.elapsed() < Duration::from_secs(5), "Cancel does not wait for the time limit");
    fake.assert_none_running();
}

#[test]
fn s34_a_cancelled_or_oversized_codex_run_starts_nothing() {
    let fake = Fake::new("once_ok");
    let handle = RunHandle::default();
    handle.cancel();
    assert!(matches!(run(&fake, "[1]", SHORT, &handle), Err(CodexError::Stopped)));
    let text = "a".repeat(crate::codex::MAX_TEXT_BYTES + 1);
    assert!(matches!(run(&fake, &text, SHORT, &RunHandle::default()), Err(CodexError::TextTooLong)));
    assert!(fake.never_started());
}
