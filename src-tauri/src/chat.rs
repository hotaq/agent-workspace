//! Tauri commands for one chat with Codex (the S4 screen calls these), and the events they send.
//!
//! - `chat_start`: starts Codex and opens a thread (closes an earlier chat, or cancels an earlier start, first)
//! - `chat_send { text }`: one turn; resolves with the full answer, and on the way emits
//!   `chat://piece` ([`PiecePayload`]), then `chat://done` ([`DonePayload`]) or `chat://error` ([`ErrorPayload`])
//! - `chat_stop`: ends the running turn (its `chat_send` fails with kind `stopped`); the chat goes on
//! - `chat_close`: stops the Codex process, also one still starting (that `chat_start` fails with kind `closed`)
//!
//! Every command error is an [`ErrorPayload`]. A `busy` error is only returned, not emitted, because the
//! turn that is running keeps sending its own events.

use crate::codex::{CodexError, Conversation, DEFAULT_TIMEOUT, StartHandle};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Runtime, State};

pub const PIECE: &str = "chat://piece";
pub const DONE: &str = "chat://done";
pub const ERROR: &str = "chat://error";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PiecePayload {
    /// Changes when Codex starts another message in the same turn
    pub item: String,
    pub text: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DonePayload {
    pub text: String,
}

/// `kind` is stable (see [`CodexError::kind`], plus `not_started`); `message` is for people and never holds Codex text.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ErrorPayload {
    pub kind: &'static str,
    pub message: String,
}

impl From<&CodexError> for ErrorPayload {
    fn from(e: &CodexError) -> Self {
        Self { kind: e.kind(), message: e.to_string() }
    }
}

fn not_started() -> ErrorPayload {
    ErrorPayload { kind: "not_started", message: "start a chat first".into() }
}

fn worker_failed() -> ErrorPayload {
    ErrorPayload { kind: "internal", message: "the chat worker stopped unexpectedly".into() }
}

/// The app's one chat (several at once is out of scope).
pub struct Chat {
    program: String,
    current: Mutex<Slot>,
}

/// The chat is set to `Starting` before Codex is started, so `chat_close`, app exit or a newer
/// `chat_start` can always find the process and stop it, even mid-start.
enum Slot {
    Empty,
    Starting(Arc<StartHandle>),
    Ready(Arc<Conversation>),
}

impl Slot {
    /// Stops whatever the slot held: closes a chat, or cancels a start (killing its process).
    fn end(self) {
        match self {
            Slot::Ready(chat) => chat.close(),
            Slot::Starting(start) => start.cancel(),
            Slot::Empty => {}
        }
    }
}

impl Chat {
    /// `program` is the Codex executable ("codex" in the app; a fake in tests)
    pub fn new(program: &str) -> Self {
        Self { program: program.into(), current: Mutex::new(Slot::Empty) }
    }

    fn current(&self) -> Result<Arc<Conversation>, ErrorPayload> {
        match &*self.current.lock().unwrap() {
            Slot::Ready(chat) => Ok(chat.clone()),
            _ => Err(not_started()),
        }
    }

    /// Stops the Codex process, if any, also one still starting (called when the app exits too).
    pub fn close(&self) {
        let mut slot = self.current.lock().unwrap();
        std::mem::replace(&mut *slot, Slot::Empty).end();
    }
}

#[tauri::command]
pub async fn chat_start(chat: State<'_, Chat>) -> Result<(), ErrorPayload> {
    let handle = Arc::new(StartHandle::default());
    {
        // one chat: an earlier one (or an earlier start) is fully stopped before the new start is published
        let mut slot = chat.current.lock().unwrap();
        std::mem::replace(&mut *slot, Slot::Empty).end();
        *slot = Slot::Starting(handle.clone());
    }
    let (program, start) = (chat.program.clone(), handle.clone());
    let started = tauri::async_runtime::spawn_blocking(move || Conversation::start_cancellable(&program, DEFAULT_TIMEOUT, &start)).await;
    let mut slot = chat.current.lock().unwrap();
    let ours = matches!(&*slot, Slot::Starting(h) if Arc::ptr_eq(h, &handle));
    match started {
        Ok(Ok(started)) if ours => {
            *slot = Slot::Ready(Arc::new(started));
            Ok(())
        }
        Ok(Ok(started)) => {
            drop(slot);
            started.close(); // closed or replaced while it started
            Err(ErrorPayload::from(&CodexError::Closed))
        }
        failed => {
            if ours {
                *slot = Slot::Empty;
            }
            Err(match failed {
                Ok(Err(e)) => ErrorPayload::from(&e),
                _ => worker_failed(),
            })
        }
    }
}

#[tauri::command]
pub async fn chat_send<R: Runtime>(app: AppHandle<R>, chat: State<'_, Chat>, text: String) -> Result<String, ErrorPayload> {
    let conversation = chat.current()?;
    tauri::async_runtime::spawn_blocking(move || {
        let result = conversation.send(&text, DEFAULT_TIMEOUT, |p| {
            let _ = app.emit(PIECE, PiecePayload { item: p.item.clone(), text: p.text.clone() });
        });
        match &result {
            Ok(text) => drop(app.emit(DONE, DonePayload { text: text.clone() })),
            Err(CodexError::Busy) => {}
            Err(e) => drop(app.emit(ERROR, ErrorPayload::from(e))),
        }
        result.map_err(|e| ErrorPayload::from(&e))
    })
    .await
    .map_err(|_| worker_failed())?
}

#[tauri::command]
pub fn chat_stop(chat: State<'_, Chat>) -> Result<(), ErrorPayload> {
    chat.current()?.stop();
    Ok(())
}

#[tauri::command]
pub fn chat_close(chat: State<'_, Chat>) {
    chat.close();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Fake;
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};
    use tauri::{Listener, Manager};
    use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};

    type Events = Arc<Mutex<Vec<(&'static str, Value)>>>;

    fn invoke(webview: &tauri::WebviewWindow<MockRuntime>, cmd: &str, body: Value) -> Result<Value, Value> {
        let request = tauri::webview::InvokeRequest {
            cmd: cmd.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: tauri::ipc::InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.into(),
        };
        tauri::test::get_ipc_response(webview, request).map(|b| b.deserialize::<Value>().unwrap())
    }

    fn wait_for(events: &Events, what: impl Fn(&[(&'static str, Value)]) -> bool) {
        let until = Instant::now() + crate::testkit::SHORT;
        while !what(&events.lock().unwrap()) {
            assert!(Instant::now() < until, "timed out waiting for events: {:?}", events.lock().unwrap());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn commands_and_events_without_a_screen() {
        let fake = Fake::new("ok");
        let app = crate::app(mock_builder(), &fake.program()).build(mock_context(noop_assets())).unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        let events: Events = Default::default();
        for name in [PIECE, DONE, ERROR] {
            let events = events.clone();
            app.listen_any(name, move |e| events.lock().unwrap().push((name, serde_json::from_str(e.payload()).unwrap())));
        }

        let err = invoke(&webview, "chat_send", json!({ "text": "hi" })).unwrap_err();
        assert_eq!(err["kind"], "not_started");
        assert_eq!(invoke(&webview, "chat_start", json!({})), Ok(Value::Null));

        // one turn: pieces, then done with the full text, which is also the command's result
        let answer = invoke(&webview, "chat_send", json!({ "text": "what time is it?" })).unwrap();
        assert_eq!(answer, json!("It is 12:00. command=decline other=error"));
        wait_for(&events, |e| e.iter().any(|(n, _)| *n == DONE));
        let seen = std::mem::take(&mut *events.lock().unwrap());
        let streamed: String = seen.iter().filter(|(n, p)| *n == PIECE && p["item"] == "m1").map(|(_, p)| p["text"].as_str().unwrap()).collect();
        assert_eq!(streamed.trim_end(), answer.as_str().unwrap());
        assert_eq!(seen.last().unwrap(), &(DONE, json!({ "text": answer })));

        // a slow turn: a second send is busy (returned, not emitted); stop ends it with a `stopped` error event
        let slow = {
            let webview = webview.clone();
            std::thread::spawn(move || invoke(&webview, "chat_send", json!({ "text": "slow please" })))
        };
        wait_for(&events, |e| e.iter().any(|(n, _)| *n == PIECE));
        assert_eq!(invoke(&webview, "chat_send", json!({ "text": "me too" })).unwrap_err()["kind"], "busy");
        let asked = Instant::now();
        assert_eq!(invoke(&webview, "chat_stop", json!({})), Ok(Value::Null));
        assert_eq!(slow.join().unwrap().unwrap_err()["kind"], "stopped");
        assert!(asked.elapsed() < Duration::from_secs(1));
        wait_for(&events, |e| e.iter().any(|(n, _)| *n == ERROR));
        let errors: Vec<_> = events.lock().unwrap().iter().filter(|(n, _)| *n == ERROR).map(|(_, p)| p["kind"].clone()).collect();
        assert_eq!(errors, [json!("stopped")]);

        // the chat goes on after a stop, in the same thread
        let again = invoke(&webview, "chat_send", json!({ "text": "again" })).unwrap();
        assert_eq!(again, json!("Turn 3. Before this you said: slow please"));

        assert_eq!(invoke(&webview, "chat_close", json!({})), Ok(Value::Null));
        fake.assert_no_process();
        assert_eq!(invoke(&webview, "chat_send", json!({ "text": "x" })).unwrap_err()["kind"], "not_started");
        drop(webview);
        drop(app);
        fake.assert_none_running();
    }

    fn mock_app(fake: &Fake) -> (tauri::App<MockRuntime>, tauri::WebviewWindow<MockRuntime>) {
        let app = crate::app(mock_builder(), &fake.program()).build(mock_context(noop_assets())).unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
        (app, webview)
    }

    fn start_in_background(webview: &tauri::WebviewWindow<MockRuntime>) -> std::thread::JoinHandle<Result<Value, Value>> {
        let webview = webview.clone();
        std::thread::spawn(move || invoke(&webview, "chat_start", json!({})))
    }

    #[test]
    fn close_while_starting_stops_the_process_and_no_chat_comes_back() {
        let fake = Fake::new("slow_start");
        let (app, webview) = mock_app(&fake);
        let starting = start_in_background(&webview);
        fake.wait_started();
        assert_eq!(invoke(&webview, "chat_close", json!({})), Ok(Value::Null));
        assert_eq!(fake.running(), 0, "close returned with the starting process alive");
        assert_eq!(starting.join().unwrap().unwrap_err()["kind"], "closed");
        assert_eq!(fake.running(), 0);
        assert_eq!(invoke(&webview, "chat_send", json!({ "text": "hi" })).unwrap_err()["kind"], "not_started");
        // the app's exit path (`Chat::close`) does the same for a start that is still running
        let starting = start_in_background(&webview);
        fake.wait_until(|| fake.start_count() == 2);
        app.state::<Chat>().close();
        assert_eq!(fake.running(), 0);
        assert_eq!(starting.join().unwrap().unwrap_err()["kind"], "closed");
        drop(webview);
        drop(app);
        fake.assert_none_running();
    }

    #[test]
    fn close_during_the_restart_after_the_mcp_check_stops_it() {
        // the fake's config has one MCP server, so a start runs Codex twice: once to read the config, then with it off
        let fake = Fake::new("slow_start");
        let (app, webview) = mock_app(&fake);
        let starting = start_in_background(&webview);
        fake.wait_until(|| fake.start_count() == 2); // the second (restarted) process is up
        assert_eq!(invoke(&webview, "chat_close", json!({})), Ok(Value::Null));
        assert_eq!(fake.running(), 0, "close returned with the restarted process alive");
        assert_eq!(starting.join().unwrap().unwrap_err()["kind"], "closed");
        assert_eq!(fake.started().len(), 2, "a process was started after close");
        assert_eq!(fake.running(), 0);
        drop(webview);
        drop(app);
        fake.assert_none_running();
    }

    #[test]
    fn starts_at_the_same_time_leave_one_chat_and_one_process() {
        let fake = Fake::new("slow_start");
        let (app, webview) = mock_app(&fake);
        let first = start_in_background(&webview);
        fake.wait_started();
        let second = start_in_background(&webview);
        let mut kinds: Vec<_> = [first, second].map(|s| s.join().unwrap().map_or_else(|e| e["kind"].clone(), |_| json!("ok"))).into();
        kinds.sort_by_key(|k| k.to_string());
        assert_eq!(kinds, [json!("closed"), json!("ok")]);
        assert_eq!(fake.running(), 1);
        assert!(invoke(&webview, "chat_send", json!({ "text": "what time is it?" })).is_ok());
        assert_eq!(invoke(&webview, "chat_close", json!({})), Ok(Value::Null));
        assert_eq!(fake.running(), 0);
        drop(webview);
        drop(app);
        fake.assert_none_running();
    }

    #[test]
    fn error_payloads_are_stable_and_carry_no_codex_text() {
        let p = ErrorPayload::from(&CodexError::TurnFailed { reason: "usageLimitExceeded".into() });
        assert_eq!(serde_json::to_value(&p).unwrap(), json!({ "kind": "turn_failed", "message": "Codex could not answer (usageLimitExceeded)" }));
        assert_eq!(ErrorPayload::from(&CodexError::Busy).kind, "busy");
        assert_eq!(serde_json::to_value(PiecePayload { item: "m1".into(), text: "Hi".into() }).unwrap(), json!({ "item": "m1", "text": "Hi" }));
    }
}
