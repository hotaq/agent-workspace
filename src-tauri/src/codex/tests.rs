use super::*;
use crate::testkit::Fake;

const SHORT: Duration = crate::testkit::SHORT;

fn usage(last: Value, window: Value) -> Value {
    json!({ "method": "thread/tokenUsage/updated", "params": { "threadId": "t", "turnId": "u", "tokenUsage": {
        "last": last, "total": { "totalTokens": 999_999 }, "modelContextWindow": window } } })
}

#[test]
fn context_use_is_the_last_call_over_the_window_and_never_guesses() {
    // `last.totalTokens`, not the running `total` (probe: 12,968 then 12,987, while total went 12,968 → 25,955)
    let read = ContextUse::read(&usage(json!({ "totalTokens": 12_987 }), json!(475_000)));
    assert_eq!(read, Some(ContextUse { used: 12_987, window: Some(475_000) }));
    // no window, a zero, a negative or a fraction: the number of tokens stays, the window is absent (the screen hides it)
    for window in [json!(null), json!(0), json!(-5), json!(1.5), json!("475000")] {
        assert_eq!(ContextUse::read(&usage(json!({ "totalTokens": 7 }), window)), Some(ContextUse { used: 7, window: None }));
    }
    let mut no_window_key = usage(json!({ "totalTokens": 7 }), json!(1));
    no_window_key["params"]["tokenUsage"].as_object_mut().unwrap().remove("modelContextWindow");
    assert_eq!(ContextUse::read(&no_window_key), Some(ContextUse { used: 7, window: None }));
    // `last.totalTokens` is not a count: nothing
    for last in [json!({}), json!({ "totalTokens": -1 }), json!({ "totalTokens": "12" }), json!({ "totalTokens": null }), json!(null)] {
        assert_eq!(ContextUse::read(&usage(last, json!(475_000))), None);
    }
    assert_eq!(ContextUse::read(&json!({ "method": "thread/tokenUsage/updated" })), None);
}

#[test]
fn answers_and_declines_every_approval() {
    let fake = Fake::new("ok");
    // the command approval was declined and the unknown request got an error, not an answer
    assert_eq!(fake.ask(SHORT).unwrap(), "It is 12:00. command=decline other=error");
    fake.assert_none_running();
}

/// Lead #75: a per-turn Stop pauses (and resumes) only a folder process, never a text-only hub other chats share
#[test]
fn only_a_folder_process_is_paused_on_stop() {
    let dir = std::env::temp_dir();
    let hub = Proc::spawn_with("/bin/cat", &dir, vec![], None, proc::Abort::default()).unwrap();
    assert!(hub.pause_and_term().is_empty());
    assert_eq!(hub.signals.load(SeqCst), 0, "a text-only process is never paused");
    let folder = Proc::spawn_with("/bin/cat", &dir, vec![], Some((&dir, &[])), proc::Abort::default()).unwrap();
    folder.pause_and_term();
    assert_eq!(folder.signals.load(SeqCst), 2, "paused and resumed");
    assert!(folder.alive() && hub.alive());
}

/// Security 2b: experimental API fields are asked for only by the folder process (`workspace`), never here
#[test]
fn text_only_chats_do_not_ask_for_the_experimental_api() {
    assert_eq!(initialize_params().get("capabilities"), None);
}

#[test]
fn not_installed() {
    assert_eq!(ask("/nonexistent/codex", "hi", SHORT), Err(CodexError::NotInstalled));
}

#[test]
fn the_process_discarded_after_mcp_discovery_never_reads_the_account() {
    let fake = Fake::new("probe_no_account");
    fake.ask(SHORT).unwrap();
    assert_eq!(fake.start_count(), 2);
    fake.assert_none_running();
}

#[test]
fn not_signed_in() {
    let fake = Fake::new("not_signed_in");
    assert_eq!(fake.ask(SHORT), Err(CodexError::NotSignedIn));
    fake.assert_none_running();
}

#[test]
fn wrong_version_says_which() {
    let fake = Fake::new("old_version");
    let err = fake.ask(SHORT).unwrap_err();
    assert_eq!(err, CodexError::WrongVersion { found: "0.150.0".into() });
    assert!(err.to_string().contains("Codex 0.150.0 is installed") && err.to_string().contains("0.169.0"));
    fake.assert_none_running();
}

#[test]
fn process_died() {
    let fake = Fake::new("die");
    assert_eq!(fake.ask(SHORT), Err(CodexError::ProcessDied));
    fake.assert_none_running();
}

#[test]
fn timeout_stops_the_process() {
    let fake = Fake::new("hang");
    let started = Instant::now();
    assert_eq!(fake.ask(Duration::from_secs(2)), Err(CodexError::Timeout));
    assert!(started.elapsed() < Duration::from_secs(5));
    fake.assert_none_running();
}

/// Text from Codex never reaches an error (it could hold tokens or paths): only codes
fn assert_no_secret(err: &CodexError) {
    for shown in [err.to_string(), format!("{err:?}")] {
        assert!(!shown.contains("SECRET") && !shown.contains("token") && !shown.contains("auth.json"), "{shown}");
    }
}

#[test]
fn failed_turn_gives_only_the_error_code() {
    let fake = Fake::new("fail");
    let err = fake.ask(SHORT).unwrap_err();
    assert_eq!(err, CodexError::TurnFailed { reason: "usageLimitExceeded".into() });
    assert_no_secret(&err);
    fake.assert_none_running();
}

#[test]
fn rpc_error_gives_only_the_code() {
    let fake = Fake::new("secret_rpc");
    let err = fake.ask(SHORT).unwrap_err();
    assert_eq!(err, CodexError::Rpc { method: "thread/start", code: -32603 });
    assert_no_secret(&err);
    fake.assert_none_running();
}

#[test]
fn hooks_left_on_stops_before_the_thread() {
    let fake = Fake::new("hooks_on");
    assert!(matches!(fake.ask(SHORT), Err(CodexError::Unsafe(_))));
    fake.assert_none_running();
}

#[test]
fn badly_shaped_config_stops() {
    let fake = Fake::new("bad_config");
    assert_eq!(fake.ask(SHORT), Err(CodexError::Protocol("mcp_servers is not a table")));
    fake.assert_none_running();
}

#[test]
fn a_codex_that_stops_reading_cannot_block_the_caller() {
    let fake = Fake::new("noread");
    let started = Instant::now();
    // a full-size message is bigger than the pipe buffer, so writing it blocks until Codex is killed
    assert_eq!(fake.ask_text(&"x".repeat(MAX_TEXT_BYTES), Duration::from_secs(2)), Err(CodexError::Timeout));
    assert!(started.elapsed() < Duration::from_secs(5));
    fake.assert_none_running();
}

#[test]
fn odd_mcp_name_stops_with_a_clear_error() {
    let fake = Fake::new("dotted_mcp");
    assert!(matches!(fake.ask(SHORT), Err(CodexError::Unsafe(_))));
    fake.assert_none_running();
}

#[test]
fn no_mcp_servers_means_one_start() {
    let fake = Fake::new("no_mcp");
    assert!(fake.ask(SHORT).is_ok());
    let starts = fake.started().len();
    assert_eq!(starts, 1);
    fake.assert_none_running();
}

fn start(fake: &Fake) -> Arc<Conversation> {
    Arc::new(Conversation::start(&fake.program(), SHORT).unwrap())
}

/// Runs a slow turn on another thread; returns once its first piece arrived
fn slow_turn(chat: &Arc<Conversation>) -> std::thread::JoinHandle<Result<String, CodexError>> {
    let (first, got_first) = mpsc::channel();
    let chat = chat.clone();
    let turn = std::thread::spawn(move || chat.send("slow please", SHORT, |_| { let _ = first.send(()); }));
    got_first.recv_timeout(SHORT).expect("a first piece");
    turn
}

// ---- steer (S7): the cases from docs/stories/S7-queue-steer.md "Logic notes", on the fake app-server ----

/// A slow turn labelled `label`, on another thread; returns once its first piece arrived
fn slow_turn_as(chat: &Arc<Conversation>, label: u64) -> std::thread::JoinHandle<Result<Vec<String>, CodexError>> {
    let (first, got_first) = mpsc::channel();
    let chat = chat.clone();
    let turn = std::thread::spawn(move || chat.send_turn(label, "slow please", SHORT, |_| { let _ = first.send(()); }));
    got_first.recv_timeout(SHORT).expect("a first piece");
    turn
}

#[test]
fn a_steer_joins_the_running_turn_and_its_answer_is_a_new_part() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 7);
    let asked = Instant::now();
    // the caller's number of the running turn; one agent message (the ticks) came before it
    assert_eq!(chat.steer(7, "go left", SHORT), Ok(Steered { turn: 7, after: 1 }));
    assert!(asked.elapsed() < Duration::from_secs(2), "woken when shown, not at the deadline: {:?}", asked.elapsed());
    let parts = turn.join().unwrap().unwrap();
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!(parts[0].starts_with("tick"), "{parts:?}"); // the answer before the steer is kept
    assert_eq!(parts[1], "steered: go left");
    assert_eq!(chat.send("and now?", SHORT, |_| {}).unwrap(), "Turn 2. Before this you said: slow please"); // a normal turn after
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn two_steers_in_a_row_both_reach_the_turn() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    let other = { let chat = chat.clone(); std::thread::spawn(move || chat.steer(1, "one", SHORT).map(|s| s.turn)) };
    assert_eq!(chat.steer(1, "two", SHORT).map(|s| s.turn), Ok(1));
    assert_eq!(other.join().unwrap(), Ok(1));
    let parts = turn.join().unwrap().unwrap();
    assert!(parts[1] == "steered: one + two" || parts[1] == "steered: two + one", "{parts:?}");
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn send_keeps_returning_the_last_agent_message() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let (first, got_first) = mpsc::channel();
    let turn = { let chat = chat.clone(); std::thread::spawn(move || chat.send("slow please", SHORT, |_| { let _ = first.send(()); })) };
    got_first.recv_timeout(SHORT).unwrap();
    chat.steer(0, "go left", SHORT).unwrap(); // send() runs turn label 0
    assert_eq!(turn.join().unwrap().unwrap(), "steered: go left");
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn no_steer_without_a_running_turn() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    assert_eq!(chat.steer(1, "hello?", SHORT), Err(CodexError::NotRunning));
    chat.send("what time is it?", SHORT, |_| {}).unwrap();
    assert_eq!(chat.steer(1, "too late", SHORT), Err(CodexError::NotRunning)); // the turn is over
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_steer_after_stop_is_refused_and_stop_wins() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    chat.turns.state.lock().unwrap().stop_asked = true; // as if Stop was pressed and Codex has not ended the turn yet
    assert_eq!(chat.steer(1, "also this", SHORT), Err(CodexError::Stopping)); // never sent: the fake would accept it
    chat.turns.state.lock().unwrap().stop_asked = false;
    chat.stop();
    // stop was asked: refused at once (or the turn already ended), never sent as a steer
    assert!(matches!(chat.steer(1, "also this", SHORT), Err(CodexError::Stopping | CodexError::NotRunning)));
    assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn the_turn_ending_before_the_steer_arrives_is_not_running() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    assert_eq!(chat.steer(1, "ends first", SHORT), Err(CodexError::NotRunning)); // Codex: -32600 "no active turn"
    assert_eq!(turn.join().unwrap().unwrap().len(), 1);
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_reply_after_the_turn_ended_still_reaches_the_steer() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    // accepted, but only after the turn ended and with no item: Codex did not use it
    assert_eq!(chat.steer(1, "late reply", SHORT), Err(CodexError::NotRunning));
    turn.join().unwrap().unwrap();
    // the late reply did not land in the next turn's way
    assert_eq!(chat.send("and now?", SHORT, |_| {}).unwrap(), "Turn 2. Before this you said: slow please");
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn an_accepted_steer_that_never_shows_is_not_running() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    let asked = Instant::now();
    assert_eq!(chat.steer(1, "no echo", SHORT), Err(CodexError::NotRunning));
    assert!(asked.elapsed() < Duration::from_secs(2), "woken when the turn ended: {:?}", asked.elapsed());
    turn.join().unwrap().unwrap();
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_steer_meant_for_another_turn_is_not_running_and_never_sent() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    // the screen meant turn 1, but turn 2 runs now (the worker for the steer started late)
    let turn = slow_turn_as(&chat, 2);
    assert_eq!(chat.steer(1, "go left", SHORT), Err(CodexError::NotRunning)); // the fake would accept it
    assert_eq!(chat.steer(3, "go left", SHORT), Err(CodexError::NotRunning));
    chat.stop();
    assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped)); // only the ticks: no steer reached the turn
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_steer_waits_for_its_own_item_not_an_earlier_steers() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    assert_eq!(chat.steer(1, "go left", SHORT).map(|s| s.turn), Ok(1)); // shown: its clientId is in the turn
    // accepted but never shown: an earlier steer's item must not count for it
    assert_eq!(chat.steer(1, "no echo", SHORT), Err(CodexError::NotRunning));
    turn.join().unwrap().unwrap();
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_steer_returns_when_shown_while_the_turn_goes_on() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    let asked = Instant::now();
    assert_eq!(chat.steer(1, "take your time", SHORT).map(|s| s.turn), Ok(1));
    assert!(asked.elapsed() < Duration::from_secs(1), "the turn runs 2 s more: {:?}", asked.elapsed());
    assert_eq!(chat.turns.state.lock().unwrap().running, 1); // still running
    turn.join().unwrap().unwrap();
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_steer_reply_for_another_turn_is_a_protocol_error() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    assert!(matches!(chat.steer(1, "other turn", SHORT), Err(CodexError::Protocol(_))));
    chat.stop();
    assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_steer_with_no_reply_times_out_and_the_turn_goes_on() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    let asked = Instant::now();
    assert_eq!(chat.steer(1, "no reply", Duration::from_millis(300)), Err(CodexError::Timeout));
    assert!(asked.elapsed() < Duration::from_secs(1));
    assert!(chat.proc.replies.lock().unwrap().is_empty()); // a reply that comes later goes nowhere
    chat.stop(); // the turn was not touched by the steer
    assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
    assert!(chat.send("again", SHORT, |_| {}).is_ok());
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn another_codex_error_is_rpc_without_codex_text() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    let err = chat.steer(1, "odd error", SHORT).unwrap_err();
    assert_eq!(err, CodexError::Rpc { method: "turn/steer", code: -32603 });
    assert!(!err.to_string().contains("SECRET"));
    chat.stop();
    assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_steer_waits_for_the_turn_id() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = { let chat = chat.clone(); std::thread::spawn(move || chat.send_turn(3, "late id please", SHORT, |_| {})) };
    // the turn is running but turn/start answers only after 0.5 s
    fake.wait_until(|| chat.turns.state.lock().unwrap().running != 0);
    assert!(chat.turns.state.lock().unwrap().id.is_none());
    let asked = Instant::now();
    assert_eq!(chat.steer(3, "go left", SHORT).map(|s| s.turn), Ok(3));
    assert!(asked.elapsed() < Duration::from_millis(1500), "woken by the id, not at the 2 s limit: {:?}", asked.elapsed());
    assert_eq!(turn.join().unwrap().unwrap()[1], "steered: go left");
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_turn_id_that_never_comes_times_out_the_steer() {
    let fake = Fake::new("start_hang");
    let chat = start(&fake);
    let turn = { let chat = chat.clone(); std::thread::spawn(move || chat.send("hi", Duration::from_secs(4), |_| {})) };
    fake.wait_until(|| chat.turns.state.lock().unwrap().running != 0);
    let asked = Instant::now();
    assert_eq!(chat.steer(0, "go left", SHORT), Err(CodexError::Timeout));
    assert!(asked.elapsed() < STEER_ID_WAIT + Duration::from_millis(500), "{:?}", asked.elapsed());
    chat.close();
    assert_eq!(turn.join().unwrap(), Err(CodexError::Closed));
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn codex_dying_on_a_steer_ends_the_steer_and_the_turn() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    assert!(matches!(chat.steer(1, "die", SHORT), Err(CodexError::ProcessDied | CodexError::Closed)));
    assert!(matches!(turn.join().unwrap(), Err(CodexError::ProcessDied | CodexError::Closed)));
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn close_ends_a_waiting_steer_at_once() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    let steer = { let chat = chat.clone(); std::thread::spawn(move || chat.steer(1, "no reply", SHORT)) };
    std::thread::sleep(Duration::from_millis(100)); // the steer is waiting for its reply
    let asked = Instant::now();
    chat.close();
    assert_eq!(steer.join().unwrap(), Err(CodexError::Closed));
    assert!(asked.elapsed() < Duration::from_secs(1));
    assert_eq!(turn.join().unwrap(), Err(CodexError::Closed));
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_steer_longer_than_the_limit_is_refused_before_codex() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn_as(&chat, 1);
    assert_eq!(chat.steer(1, &"a".repeat(MAX_TEXT_BYTES + 1), SHORT), Err(CodexError::TextTooLong));
    chat.stop();
    assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn one_thread_many_turns_streamed() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let mut pieces = vec![];
    let first = chat.send("what time is it?", SHORT, |p| pieces.push(p.clone())).unwrap();
    assert_eq!(first, "It is 12:00. command=decline other=error");
    // the pieces of the final message add up to the full answer
    let streamed: String = pieces.iter().filter(|p| p.item == "m1").map(|p| p.text.as_str()).collect();
    assert_eq!(streamed.trim_end(), first);
    assert_eq!(pieces[0], Piece { item: "m0".into(), text: "Let me".into() });
    // the second turn is in the same thread: it knows the first message
    let second = chat.send("and now?", SHORT, |_| {}).unwrap();
    assert_eq!(second, "Turn 2. Before this you said: what time is it?");
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn no_turn_begins_while_a_stopped_turns_commands_are_being_ended() {
    let turns = Arc::new(Turns::default());
    turns.cleaning.fetch_add(1, SeqCst);
    assert_eq!(turns.begin(1, Duration::from_secs(1)).err(), Some(CodexError::Busy));
    turns.cleaning.fetch_sub(1, SeqCst);
    assert!(turns.begin(1, Duration::from_secs(1)).is_ok());
}

#[test]
fn stop_ends_the_turn_fast_and_the_chat_goes_on() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    chat.stop(); // nothing running: no effect
    let turn = slow_turn(&chat);
    let asked = Instant::now();
    chat.stop();
    assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
    assert!(asked.elapsed() < Duration::from_secs(1), "stop took {:?}", asked.elapsed());
    assert_eq!(chat.send("again", SHORT, |_| {}).unwrap(), "Turn 2. Before this you said: slow please");
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn one_turn_at_a_time() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn(&chat);
    assert_eq!(chat.send("me too", SHORT, |_| {}), Err(CodexError::Busy));
    chat.stop();
    assert_eq!(turn.join().unwrap(), Err(CodexError::Stopped));
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn close_stops_the_process_even_mid_turn() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let turn = slow_turn(&chat);
    let asked = Instant::now();
    chat.close();
    assert_eq!(turn.join().unwrap(), Err(CodexError::Closed));
    assert!(asked.elapsed() < Duration::from_secs(1));
    assert_eq!(chat.send("hello?", SHORT, |_| {}), Err(CodexError::Closed));
    fake.assert_no_process(); // gone at close, before the Conversation itself is dropped
    drop(chat);
    fake.assert_none_running();
}

/// A timeout where Codex may still be working on the turn closes the process, and the chat says so
fn timeout_closes(mode: &str) {
    let fake = Fake::new(mode);
    let chat = start(&fake);
    let asked = Instant::now();
    assert_eq!(chat.send("what time is it?", Duration::from_secs(1), |_| {}), Err(CodexError::Timeout));
    assert!(asked.elapsed() < Duration::from_secs(1) + STOP_GRACE + Duration::from_secs(1), "{:?}", asked.elapsed());
    fake.assert_no_process(); // closed by the timeout, not by the drop below
    assert_eq!(chat.send("again", SHORT, |_| {}), Err(CodexError::Closed)); // no second turn/start
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_timeout_before_the_turn_id_closes_the_chat() {
    timeout_closes("start_hang");
}

#[test]
fn a_timed_out_turn_that_never_confirms_the_stop_closes_the_chat() {
    timeout_closes("hang");
}

#[test]
fn a_timed_out_turn_that_confirms_the_stop_keeps_the_chat() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    assert_eq!(chat.send("slow please", Duration::from_millis(300), |_| {}), Err(CodexError::Timeout));
    assert_eq!(chat.send("again", SHORT, |_| {}).unwrap(), "Turn 2. Before this you said: slow please");
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_cancelled_start_kills_its_process_at_once() {
    let fake = Fake::new("slow_start");
    let handle = Arc::new(StartHandle::default());
    let starting = {
        let (program, handle) = (fake.program(), handle.clone());
        std::thread::spawn(move || Conversation::start_cancellable(&program, SHORT, &handle).map(|_| ()))
    };
    fake.wait_started();
    let asked = Instant::now();
    handle.cancel();
    fake.assert_no_process(); // killed and reaped by cancel itself
    assert_eq!(starting.join().unwrap(), Err(CodexError::Closed));
    assert!(asked.elapsed() < Duration::from_millis(500), "{:?}", asked.elapsed());
    fake.assert_none_running();
}

#[test]
fn a_start_cancelled_before_it_spawns_never_starts_a_process() {
    let fake = Fake::new("ok");
    let handle = StartHandle::default();
    handle.cancel();
    assert_eq!(Conversation::start_cancellable(&fake.program(), SHORT, &handle).map(|_| ()), Err(CodexError::Closed));
    assert!(fake.never_started());
}

/// Stop is asked, but Codex never ends the turn: the process is closed within the grace time, not at the timeout
fn stop_unanswered_closes(mode: &str) {
    let fake = Fake::new(mode);
    let chat = start(&fake);
    let turn = {
        let chat = chat.clone();
        std::thread::spawn(move || chat.send("what time is it?", SHORT, |_| {}))
    };
    std::thread::sleep(Duration::from_millis(300)); // the turn has started (and, in `hang`, has an id)
    let asked = Instant::now();
    chat.stop();
    assert_eq!(turn.join().unwrap(), Err(CodexError::Closed));
    assert!(asked.elapsed() < STOP_GRACE + Duration::from_millis(500), "{:?}", asked.elapsed());
    fake.assert_no_process();
    assert_eq!(chat.send("again", SHORT, |_| {}), Err(CodexError::Closed)); // not Busy
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn the_timer_of_a_stopped_turn_never_touches_the_next_turn() {
    let fake = Fake::new("ok");
    let chat = start(&fake);
    let a = slow_turn(&chat);
    chat.stop();
    chat.stop(); // a second stop of the same turn: no second timer
    assert_eq!(a.join().unwrap(), Err(CodexError::Stopped)); // turn A ended within its grace time
    let b = slow_turn(&chat); // turn B starts while A's timer still waits
    std::thread::sleep(STOP_GRACE + Duration::from_millis(300)); // A's timer has fired by now
    assert_eq!(fake.running(), 1, "A's timer killed the process running turn B");
    assert!(!b.is_finished(), "turn B was ended by A's timer");
    chat.stop(); // B gets its own stop and timer
    assert_eq!(b.join().unwrap(), Err(CodexError::Stopped));
    assert_eq!(chat.send("again", SHORT, |_| {}).unwrap(), "Turn 3. Before this you said: slow please");
    drop(chat);
    fake.assert_none_running();
}

#[test]
fn a_stop_codex_never_confirms_closes_the_chat() {
    stop_unanswered_closes("hang");
}

#[test]
fn a_stop_before_the_turn_id_that_never_comes_closes_the_chat() {
    stop_unanswered_closes("start_hang");
}

#[test]
fn deadline_wins_over_a_full_queue() {
    let (tx, rx) = mpsc::channel();
    for _ in 0..10 {
        tx.send(json!({ "method": "item/agentMessage/delta" })).unwrap();
    }
    let past = Instant::now() - Duration::from_millis(1);
    assert_eq!(recv(&rx, past), Err(CodexError::Timeout));
    assert!(recv(&rx, Instant::now() + SHORT).is_ok());
}

#[test]
fn a_codex_that_never_stops_talking_still_times_out() {
    let fake = Fake::new("chatty");
    let started = Instant::now();
    assert_eq!(fake.ask(Duration::from_secs(2)), Err(CodexError::Timeout));
    assert!(started.elapsed() < Duration::from_secs(5));
    fake.assert_none_running();
}

#[test]
fn too_long_text_is_refused_before_starting_codex() {
    assert_eq!(ask("/nonexistent/codex", &"x".repeat(MAX_TEXT_BYTES + 1), SHORT), Err(CodexError::TextTooLong));
}

#[test]
fn config_check() {
    let mut off: serde_json::Map<String, Value> = FEATURES_OFF.iter().map(|f| (f.to_string(), json!(false))).collect();
    off.insert("multi_agent_v2".into(), json!({ "enabled": false, "max_concurrent_threads_per_session": 1 }));
    let read = |mcp: Value| json!({ "config": { "features": off, "agents": { "enabled": false }, "mcp_servers": mcp } });
    assert_eq!(check_config(&read(json!({ "a": { "enabled": false } }))), Ok(vec![]));
    assert_eq!(check_config(&read(json!({ "b": {}, "a": { "enabled": true } }))), Ok(vec!["a".into(), "b".into()]));
    assert_eq!(check_config(&read(Value::Null)), Ok(vec![]));
    assert!(matches!(check_config(&read(json!({ "a": "x" }))), Err(CodexError::Protocol(_))));
    assert!(matches!(check_config(&json!({ "config": "x" })), Err(CodexError::Protocol(_))));
    assert!(matches!(check_config(&json!({ "config": { "mcp_servers": {} } })), Err(CodexError::Protocol(_))));
    let mut hooks_on = off.clone();
    hooks_on.insert("hooks".into(), json!(true));
    let read = json!({ "config": { "features": hooks_on, "agents": { "enabled": false } } });
    assert!(matches!(check_config(&read), Err(CodexError::Unsafe(_))));
    // each value on its own: wrong or missing stops the chat
    let bad = [
        ("view_image", Some(json!(true))), ("view_image", None), ("multi_agent", Some(json!(true))), ("multi_agent", None),
        ("multi_agent_v2", Some(json!({ "enabled": false, "max_concurrent_threads_per_session": 2 }))), ("multi_agent_v2", Some(json!({ "enabled": false }))),
        ("multi_agent_v2", Some(json!({ "enabled": true, "max_concurrent_threads_per_session": 1 }))),
        ("multi_agent_v2", Some(json!(false))), ("multi_agent_v2", None),
    ];
    for (key, value) in bad {
        let mut features = off.clone();
        match &value {
            Some(v) => features.insert(key.into(), v.clone()),
            None => features.remove(key),
        };
        let read = json!({ "config": { "features": features, "agents": { "enabled": false } } });
        assert!(matches!(check_config(&read), Err(CodexError::Unsafe(_))), "{key} {value:?}");
    }
    for agents in [json!({ "enabled": true }), json!({}), Value::Null] {
        let read = json!({ "config": { "features": off, "agents": agents } });
        assert!(matches!(check_config(&read), Err(CodexError::Unsafe(_))), "agents {agents}");
    }
}

#[test]
fn code_words() {
    assert_eq!(code_word(&json!("usageLimitExceeded")).as_deref(), Some("usageLimitExceeded"));
    assert_eq!(code_word(&json!({ "httpConnectionFailed": { "httpStatusCode": 500 } })).as_deref(), Some("httpConnectionFailed"));
    assert_eq!(code_word(&json!("token=abc")), None);
    assert_eq!(code_word(&json!("has space")), None);
    assert_eq!(code_word(&Value::Null), None);
}

#[test]
fn utc_dates() {
    assert_eq!(utc(0), "1970-01-01 00:00");
    assert_eq!(utc(951_782_400), "2000-02-29 00:00"); // leap day
    assert_eq!(utc(1_796_205_900), "2026-12-02 10:05");
    assert_eq!(utc(4_107_542_399), "2100-02-28 23:59"); // 2100 is not a leap year
}

#[test]
fn version_parsing() {
    assert_eq!(version_in("agent-workspace/0.169.0 (Mac OS 27.2.1; arm64) unknown"), "0.169.0");
    assert_eq!(version_in("no version"), "unknown");
    assert_eq!(version_in("x/0.1;token=abc"), "unknown");
}

#[test]
fn safe_args_turn_everything_off() {
    let args = safe_args(&["computer_use".into()]).join(" ");
    for part in [
        "--disable shell_tool", "--disable unified_exec", "--disable computer_use", "--disable plugins", "--disable apps",
        "--disable code_mode_host", "--disable shell_snapshot", "--disable hooks", "--disable view_image", "--disable multi_agent", "--disable multi_agent_v2",
        "-c agents.enabled=false", "-c features.multi_agent_v2.max_concurrent_threads_per_session=1",
        "-c sandbox_mode=\"read-only\"", "-c approval_policy=\"never\"", "-c notify=[]",
        "-c mcp_servers.computer_use.enabled=false",
    ] {
        assert!(args.contains(part), "missing {part}");
    }
}

#[test]
fn s33_p3_codex_has_no_mcp_option_every_server_of_its_config_is_turned_off() {
    let args = safe_args(&["notes".into(), "files".into()]).join(" ");
    for name in ["notes", "files"] {
        assert!(args.contains(&format!("-c mcp_servers.{name}.enabled=false")), "{args}");
    }
    assert!(!args.contains("enabled=true"));
}

// ---- requests match the generated schema (codex-schema/0.169.0) ----

fn schema(file: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("codex-schema").join(CODEX_VERSION).join(file);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Every key we send is in the schema, and every required key is sent.
fn assert_fits(value: &Value, schema: &Value) {
    let props = schema["properties"].as_object().unwrap();
    for key in value.as_object().unwrap().keys() {
        assert!(props.contains_key(key), "{key} is not in the schema");
    }
    for key in schema["required"].as_array().into_iter().flatten() {
        assert!(value.get(key.as_str().unwrap()).is_some(), "required {key} missing");
    }
}

/// All enum strings anywhere in a schema file
fn enums(schema: &Value) -> Vec<String> {
    let mut out = vec![];
    let mut stack = vec![schema];
    while let Some(v) = stack.pop() {
        match v {
            Value::Object(map) => {
                if let Some(Value::Array(values)) = map.get("enum") {
                    out.extend(values.iter().filter_map(|e| e.as_str().map(String::from)));
                }
                stack.extend(map.values());
            }
            Value::Array(items) => stack.extend(items),
            _ => {}
        }
    }
    out
}

fn methods(file: &str) -> Vec<String> {
    schema(file)["oneOf"].as_array().unwrap().iter().map(|v| v["properties"]["method"]["enum"][0].as_str().unwrap().into()).collect()
}

#[test]
fn requests_match_schema() {
    assert_fits(&initialize_params(), &schema("v1/InitializeParams.json"));
    assert_fits(&initialize_params()["clientInfo"], &schema("v1/InitializeParams.json")["definitions"]["ClientInfo"]);
    assert_fits(&thread_start_params(Path::new("/tmp/x"), false, "", false), &schema("v2/ThreadStartParams.json"));
    assert_fits(&thread_start_params(Path::new("/tmp/x"), false, "# notes", false), &schema("v2/ThreadStartParams.json"));
    assert_fits(&config_read_params(Path::new("/tmp/x")), &schema("v2/ConfigReadParams.json"));
    let turn = turn_start_params("t1", "hi", None);
    assert_fits(&turn, &schema("v2/TurnStartParams.json"));
    // S14: the pick adds exactly `model` and `effort`, both in the schema; none sends neither
    assert!(turn.get("model").is_none() && turn.get("effort").is_none());
    let picked = turn_start_params("t1", "hi", Some(&crate::codex::models::Pick { model: "m".into(), effort: Some("high".into()) }));
    assert_fits(&picked, &schema("v2/TurnStartParams.json"));
    assert_eq!((&picked["model"], &picked["effort"]), (&json!("m"), &json!("high")));
    let no_effort = turn_start_params("t1", "hi", Some(&crate::codex::models::Pick { model: "m".into(), effort: None }));
    assert_eq!((&no_effort["model"], no_effort.get("effort")), (&json!("m"), None));
    assert_fits(&json!({ "limit": 100, "cursor": "c" }), &schema("v2/ModelListParams.json"));
    assert_fits(&json!({ "threadId": "t1", "includeTurns": false }), &schema("v2/ThreadReadParams.json"));
    let text_input = &schema("v2/TurnStartParams.json")["definitions"]["UserInput"]["oneOf"][0];
    assert_fits(&turn["input"][0], text_input);
    let start = schema("v2/ThreadStartParams.json");
    assert!(enums(&start["definitions"]["SandboxMode"]).contains(&"read-only".into()));
    assert!(enums(&start["definitions"]["AskForApproval"]).contains(&"never".into()));
    assert_fits(&turn_interrupt_params("t1", "u1"), &schema("v2/TurnInterruptParams.json"));
    let steer = turn_steer_params("t1", "u1", "go left", "aw-steer-9");
    assert_fits(&steer, &schema("v2/TurnSteerParams.json"));
    assert_fits(&steer["input"][0], &schema("v2/TurnSteerParams.json")["definitions"]["UserInput"]["oneOf"][0]);
    // S8
    let list = thread_list_params(Path::new("/tmp/x"), Some("c1"), 100);
    assert_fits(&list, &schema("v2/ThreadListParams.json"));
    let list_schema = schema("v2/ThreadListParams.json");
    assert!(enums(&list_schema["definitions"]["ThreadSortKey"]).contains(&list["sortKey"].as_str().unwrap().into()));
    assert!(enums(&list_schema["definitions"]["SortDirection"]).contains(&list["sortDirection"].as_str().unwrap().into()));
    assert_fits(&thread_resume_params("01a23c62-33c1-7d61-99f5-20e3981d2012", Path::new("/tmp/x")), &schema("v2/ThreadResumeParams.json"));
    let turns = turns_list_params("t1", Some("c1"));
    assert_fits(&turns, &schema("v2/ThreadTurnsListParams.json"));
    assert!(enums(&schema("v2/ThreadTurnsListParams.json")["definitions"]["TurnItemsView"]).contains(&"full".into()));
    assert_fits(&json!({ "threadId": "t1" }), &schema("v2/ThreadUnsubscribeParams.json"));
    // S18 L2: the params are in the schema, and its item is a `message` ResponseItem with an `input_text` ContentItem
    let inject = inject_items_params("t1", "notes");
    assert_fits(&inject, &schema("v2/ThreadInjectItemsParams.json"));
    let shapes = schema("v2/ResponseItemMessage.json");
    assert_fits(&inject["items"][0], &shapes["message"]);
    assert_fits(&inject["items"][0]["content"][0], &shapes["input_text"]);
    assert_eq!(shapes["message"]["properties"]["type"]["enum"][0], inject["items"][0]["type"]);
    assert_eq!(shapes["input_text"]["properties"]["type"]["enum"][0], inject["items"][0]["content"][0]["type"]);
    // S10 PR 4: the MCP list, and each status McpServer::read names is one Codex has
    let mcp = schema("v2/ListMcpServerStatusParams.json");
    assert_fits(&mcp_list_params("t1", Some("c1")), &mcp);
    assert!(enums(&mcp["definitions"]["McpServerStatusDetail"]).contains(&"toolsAndAuthOnly".into()));
    let listed = schema("v2/ListMcpServerStatusResponse.json");
    let runtime = enums(&listed["definitions"]["McpServerConnectionStatus"]);
    for s in ["disabled", "connected", "authenticationRequired", "starting", "notStarted"] {
        assert!(runtime.contains(&s.into()), "{s}");
    }
    assert!(enums(&listed["definitions"]["McpAuthStatus"]).contains(&"notLoggedIn".into()));
    let resumed = schema("v2/ThreadResumeResponse.json");
    for key in ["approvalPolicy", "sandbox", "cwd", "thread"] {
        assert!(resumed["required"].as_array().unwrap().contains(&json!(key)), "{key}");
    }
    for key in ["data", "nextCursor"] {
        assert!(schema("v2/ThreadListResponse.json")["properties"].get(key).is_some());
        assert!(schema("v2/ThreadTurnsListResponse.json")["properties"].get(key).is_some());
    }
    for m in ["initialize", "account/read", "config/read", "thread/start", "turn/start", "turn/interrupt", "turn/steer", "thread/list", "thread/resume", "thread/turns/list", "thread/unsubscribe", "model/list", "thread/read"] {
        assert!(methods("ClientRequest.json").contains(&m.into()), "{m}");
    }
    // S14: every key `crate::codex::models` reads is in Codex's own schema
    let model = &schema("v2/ModelListResponse.json")["definitions"]["Model"]["properties"];
    for key in ["model", "id", "displayName", "description", "hidden", "isDefault", "defaultReasoningEffort", "supportedReasoningEfforts"] {
        assert!(model.get(key).is_some(), "Model.{key}");
    }
    assert!(schema("v2/ModelListResponse.json")["definitions"]["ReasoningEffortOption"]["properties"].get("reasoningEffort").is_some());
    assert!(schema("v2/ModelListResponse.json")["properties"].get("nextCursor").is_some());
    let thread = &schema("v2/ThreadReadResponse.json")["definitions"]["Thread"]["properties"];
    assert!(thread.get("model").is_some() && thread.get("reasoningEffort").is_some());
    assert!(methods("ClientNotification.json").contains(&"initialized".into()));
}

#[test]
fn declines_match_schema() {
    for (method, file, field) in [
        ("item/commandExecution/requestApproval", "CommandExecutionRequestApprovalResponse.json", "decision"),
        ("item/fileChange/requestApproval", "FileChangeRequestApprovalResponse.json", "decision"),
        ("applyPatchApproval", "ApplyPatchApprovalResponse.json", "decision"),
        ("execCommandApproval", "ExecCommandApprovalResponse.json", "decision"),
        ("mcpServer/elicitation/request", "McpServerElicitationRequestResponse.json", "action"),
    ] {
        let reply = decline(method).unwrap();
        let file = schema(file);
        // a plain enum string ("decline"), or a one-key object variant ({"denied": {...}}) with all its required fields
        let value = match &reply[field] {
            Value::String(v) => {
                assert!(enums(&file).contains(v), "{method}: {v}");
                v.clone()
            }
            Value::Object(obj) => {
                let (key, inner) = obj.iter().next().unwrap();
                let variant = file["definitions"].as_object().unwrap().values()
                    .flat_map(|d| d["oneOf"].as_array().into_iter().flatten())
                    .find(|v| v["required"] == json!([key])).unwrap_or_else(|| panic!("{method}: no {key} variant"));
                assert_fits(inner, &variant["properties"][key]);
                key.clone()
            }
            other => panic!("{method}: {other}"),
        };
        assert!(value.starts_with("de"), "{method} must be a refusal, got {value}");
        assert!(methods("ServerRequest.json").contains(&method.into()), "{method}");
    }
    // a scoped permission request (S10) gets nothing, for this turn only
    let nothing = decline("item/permissions/requestApproval").unwrap();
    assert_eq!(nothing, json!({ "permissions": {}, "scope": "turn" }));
    assert_fits(&nothing, &schema("PermissionsRequestApprovalResponse.json"));
    assert!(methods("ServerRequest.json").contains(&"item/permissions/requestApproval".into()));
    // every other server request (tool calls, user input, auth refresh...) gets a JSON-RPC error
    assert!(decline("item/tool/call").is_err() && decline("item/tool/requestUserInput").is_err());
}

#[test]
fn responses_we_read_are_in_schema() {
    assert!(schema("v1/InitializeResponse.json")["required"].as_array().unwrap().contains(&json!("userAgent")));
    let account = schema("v2/GetAccountResponse.json");
    assert!(account["properties"]["account"].is_object() && account["properties"]["requiresOpenaiAuth"].is_object());
    assert!(schema("v2/ThreadStartResponse.json")["definitions"]["Thread"]["required"].as_array().unwrap().contains(&json!("id")));
    let item = schema("v2/ItemCompletedNotification.json");
    let agent = item["definitions"]["ThreadItem"]["oneOf"].as_array().unwrap().iter()
        .find(|v| v["properties"]["type"]["enum"][0] == "agentMessage").unwrap();
    assert!(agent["required"].as_array().unwrap().contains(&json!("text")));
    let done = schema("v2/TurnCompletedNotification.json");
    assert!(enums(&done["definitions"]["TurnStatus"]).contains(&"completed".into()));
    assert!(enums(&done["definitions"]["TurnStatus"]).contains(&"interrupted".into()));
    let delta = schema("v2/AgentMessageDeltaNotification.json")["required"].clone();
    for field in ["delta", "itemId", "turnId"] {
        assert!(delta.as_array().unwrap().contains(&json!(field)), "{field}");
    }
    assert!(schema("v2/ItemCompletedNotification.json")["required"].as_array().unwrap().contains(&json!("turnId")));
    // S7: a steer is matched by the clientId of the userMessage item that item/started reports
    let started = schema("v2/ItemStartedNotification.json");
    assert!(started["required"].as_array().unwrap().contains(&json!("turnId")));
    let user = started["definitions"]["ThreadItem"]["oneOf"].as_array().unwrap().iter()
        .find(|o| o["properties"]["type"]["enum"][0] == "userMessage").unwrap().clone();
    assert!(user["properties"].get("clientId").is_some());
    assert!(schema("v2/TurnSteerResponse.json")["required"].as_array().unwrap().contains(&json!("turnId")));
    assert!(done["definitions"]["TurnError"]["required"].as_array().unwrap().contains(&json!("message")));
    // `mcp_servers` is not a typed field: Config allows extra keys, and 0.169.0 puts the servers there
    assert_eq!(schema("v2/ConfigReadResponse.json")["definitions"]["Config"]["additionalProperties"], json!(true));
}

// ---- S15 PR 1d: typed approvals (what Codex sends, and what it is answered with) ----

fn asked(msg: &Value) -> (crate::engine::approval::Request, crate::engine::approval::Responder, Arc<Mutex<Vec<(Value, Value)>>>) {
    let (reply, kept) = Replier::kept();
    let (request, responder) = server_request(msg, reply);
    (request, responder, kept)
}

#[test]
fn a_permission_request_keeps_only_path_entries_with_read_or_write_as_asked() {
    use crate::engine::approval::{Answer, PathAsk, Request};
    use crate::workspace::{Access, Grant};
    let msg = json!({ "id": 7, "method": "item/permissions/requestApproval", "params": { "reason": "need it", "permissions": {
        "network": { "enabled": true },
        "fileSystem": { "read": ["/etc"], "globScanMaxDepth": 3, "entries": [
            { "path": { "type": "path", "path": "/a/b.txt" }, "access": "write" },
            { "path": { "type": "path", "path": "/a/c.txt" }, "access": "read" },
            { "path": { "type": "path", "path": "/a/b.txt" }, "access": "write" },
            { "path": { "type": "glob_pattern", "pattern": "**" }, "access": "write" },
            { "path": { "type": "special", "value": { "kind": "root" } }, "access": "read" },
            { "path": { "type": "path", "path": "/a/d.txt" }, "access": "deny" },
            { "path": { "type": "path", "path": 5 }, "access": "read" },
            "junk",
        ] } } } });
    let (request, responder, kept) = asked(&msg);
    assert_eq!(
        request,
        Request::Permissions {
            reason: Some("need it".into()),
            // as asked: the same entry twice is two asks (the filter drops the second), anything else is not asked
            entries: vec![
                PathAsk { path: "/a/b.txt".into(), access: Access::Write },
                PathAsk { path: "/a/c.txt".into(), access: Access::Read },
                PathAsk { path: "/a/b.txt".into(), access: Access::Write },
            ],
            shown: None,
        }
    );
    assert!(kept.lock().unwrap().is_empty(), "nothing is sent before an answer");
    responder.answer(Answer::Grant(vec![Grant { path: "/a/b.txt".into(), access: Access::Write }]));
    let sent = kept.lock().unwrap().clone();
    assert_eq!(sent, [(json!(7), grant_answer(&[Grant { path: "/a/b.txt".into(), access: Access::Write }]))]);
    assert_eq!(sent[0].1["scope"], "turn");
    // a permission request is never answered yes: that is no grant
    for answer in [Answer::Yes, Answer::No, Answer::Grant(vec![])] {
        let (_, responder, kept) = asked(&msg);
        responder.answer(answer);
        assert_eq!(kept.lock().unwrap().clone(), [(json!(7), json!({ "permissions": {}, "scope": "turn" }))]);
    }
}

#[test]
fn a_patch_request_and_a_tool_prompt_are_answered_as_the_schema_wants() {
    use crate::engine::approval::{Answer, Request};
    use crate::workspace::{Access, Grant};
    let patch = json!({ "id": "p1", "method": "item/fileChange/requestApproval", "params": { "itemId": "it", "reason": "why" } });
    let tool = json!({ "id": 9, "method": "mcpServer/elicitation/request", "params": { "serverName": "demo", "mode": "form",
        "_meta": { "codex_approval_kind": "mcp_tool_call", "tool_name": "echo", "tool_params": { "b": 1, "a": [true] } } } });
    let (request, ..) = asked(&patch);
    assert_eq!(request, Request::Patch { reason: Some("why".into()), item_id: Some("it".into()) });
    let (request, ..) = asked(&tool);
    assert_eq!(request, Request::Tool { server: Some("demo".into()), tool: Some("echo".into()), arguments: json!({ "b": 1, "a": [true] }).to_string() });
    let grant = Answer::Grant(vec![Grant { path: "/x".into(), access: Access::Read }]);
    let sent = |msg: &Value, answer: Answer| {
        let (_, responder, kept) = asked(msg);
        responder.answer(answer);
        let got = kept.lock().unwrap().clone();
        assert_eq!(got.len(), 1, "one answer");
        got[0].clone()
    };
    assert_eq!(sent(&patch, Answer::Yes), (json!("p1"), json!({ "decision": "accept" })));
    assert_eq!(sent(&patch, Answer::No), (json!("p1"), json!({ "decision": "decline" })));
    assert_eq!(sent(&patch, grant.clone()), (json!("p1"), json!({ "decision": "decline" })), "a grant answers no other request");
    assert_eq!(sent(&tool, Answer::Yes), (json!(9), json!({ "action": "accept", "content": {} })));
    assert_eq!(sent(&tool, Answer::No), (json!(9), json!({ "action": "decline" })));
    assert_eq!(sent(&tool, grant), (json!(9), json!({ "action": "decline" })));
    // what the old code answered for every request it declined, now from the typed no
    for method in ["item/permissions/requestApproval", "item/fileChange/requestApproval", "mcpServer/elicitation/request"] {
        let msg = json!({ "id": 1, "method": method, "params": {} });
        assert_eq!(sent(&msg, Answer::No).1, decline(method).unwrap(), "{method}");
    }
    // a request that is none of the three is no card and no yes
    let other = json!({ "id": 2, "method": "item/tool/call", "params": {} });
    assert_eq!(asked(&other).0, Request::Other);
    assert_eq!(sent(&other, Answer::Yes), (json!(2), json!({ "decision": "decline" })));
}

#[test]
fn a_request_missing_what_it_needs_keeps_it_missing() {
    use crate::engine::approval::Request;
    let (request, ..) = asked(&json!({ "id": 1, "method": "mcpServer/elicitation/request", "params": { "serverName": 5, "_meta": {} } }));
    assert_eq!(request, Request::Tool { server: None, tool: None, arguments: "null".into() });
    let (request, ..) = asked(&json!({ "id": 1, "method": "item/fileChange/requestApproval", "params": { "itemId": 3, "reason": [] } }));
    assert_eq!(request, Request::Patch { reason: None, item_id: None });
    let (request, ..) = asked(&json!({ "id": 1, "method": "item/permissions/requestApproval", "params": {} }));
    assert_eq!(request, Request::Permissions { reason: None, entries: vec![], shown: None });
    let (request, ..) = asked(&json!({ "id": 1, "params": {} }));
    assert_eq!(request, Request::Other);
}

#[test]
fn file_changes_keep_what_codex_gave_as_it_gave_it() {
    use crate::engine::approval::{Change, Kind, MovePath};
    let changes = changes_of(&json!([
        { "path": "/a", "kind": { "type": "add" }, "diff": "+x" },
        { "path": "/b", "kind": { "type": "delete" } },
        { "path": "/c", "kind": { "type": "update", "move_path": "/d" }, "diff": "@@" },
        { "path": "/e", "kind": { "type": "update", "move_path": null } },
        { "path": "/f", "kind": { "type": "update", "move_path": 7 } },
        { "path": 3, "kind": { "type": "rename" }, "diff": 4 },
        { "kind": "add" },
        null,
    ]));
    let change = |path: Option<&str>, kind, move_path, diff: Option<&str>| Change { path: path.map(str::to_owned), kind, move_path, diff: diff.map(str::to_owned) };
    assert_eq!(
        changes,
        vec![
            change(Some("/a"), Kind::Add, MovePath::Absent, Some("+x")),
            change(Some("/b"), Kind::Delete, MovePath::Absent, None),
            change(Some("/c"), Kind::Update, MovePath::To("/d".into()), Some("@@")),
            change(Some("/e"), Kind::Update, MovePath::Absent, None),
            change(Some("/f"), Kind::Update, MovePath::Invalid, None),
            change(None, Kind::Other, MovePath::Absent, None),
            change(None, Kind::Other, MovePath::Absent, None),
            change(None, Kind::Other, MovePath::Absent, None),
        ]
    );
    for not_a_list in [json!(null), json!({}), json!("a"), json!(1)] {
        assert!(changes_of(&not_a_list).is_empty(), "{not_a_list}");
    }
}

#[test]
fn only_macos_says_folder_chats_work() {
    // the sandbox of a folder chat is Seatbelt: elsewhere `Workspace::new` refuses it, so the engine must not offer it
    assert_eq!(adapter::FOLDER_CHATS, cfg!(target_os = "macos"));
}

#[test]
fn a_request_nobody_answers_is_declined_on_the_wire_when_it_is_dropped() {
    for method in ["item/permissions/requestApproval", "item/fileChange/requestApproval", "mcpServer/elicitation/request", "item/tool/call"] {
        let msg = json!({ "id": 4, "method": method, "params": {} });
        let (_, responder, kept) = asked(&msg);
        assert!(kept.lock().unwrap().is_empty());
        drop(responder);
        let sent = kept.lock().unwrap().clone();
        assert_eq!(sent.len(), 1, "{method}: answered once");
        assert_eq!(sent[0].0, json!(4));
        assert_eq!(sent[0].1, decline(method).unwrap_or_else(|_| json!({ "decision": "decline" })), "{method}");
    }
}
