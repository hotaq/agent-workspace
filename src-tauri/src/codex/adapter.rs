//! Codex as an engine ([`crate::engine`]): [`Hub`] is the [`Engine`], [`Conversation`] a [`Session`]. Every method is a
//! call of the method of the same name; nothing here adds a check, a lock or a request.

use super::*;
use crate::engine::{Capabilities, Engine, EngineId, Event, Session};
use crate::workspace::Activity;
use std::cell::RefCell;

/// Folder chats run on macOS only: their sandbox is Seatbelt, and elsewhere `Workspace::new` refuses them
pub(crate) const FOLDER_CHATS: bool = cfg!(target_os = "macos");

impl Engine for Hub {
    fn id(&self) -> EngineId {
        EngineId::Codex
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities { streaming: true, steer: EngineId::Codex.steer(), interrupt: true, usage: true, resume: true, history: true, models: true, folders: FOLDER_CHATS }
    }

    fn alive(&self) -> bool {
        Hub::alive(self)
    }

    fn close(&self) {
        Hub::close(self)
    }

    fn new_chat_in(&self, turns: Arc<Turns>, timeout: Duration, notes: &str) -> Result<Arc<dyn Session>, CodexError> {
        Hub::new_chat_in(self, turns, timeout, notes).map(|c| Arc::new(c) as Arc<dyn Session>)
    }

    fn open_chat(&self, id: &str, timeout: Duration) -> Result<(Arc<dyn Session>, Vec<HistoryTurn>), CodexError> {
        Hub::open_chat(self, id, timeout).map(|(c, turns)| (Arc::new(c) as Arc<dyn Session>, turns))
    }

    fn open_chat_in(&self, id: &str, turns: Arc<Turns>, timeout: Duration) -> Result<(Arc<dyn Session>, Vec<HistoryTurn>), CodexError> {
        Hub::open_chat_in(self, id, turns, timeout).map(|(c, turns)| (Arc::new(c) as Arc<dyn Session>, turns))
    }

    fn models(&self, timeout: Duration) -> Result<Vec<models::ModelInfo>, CodexError> {
        Hub::models(self, timeout)
    }

    fn list(&self, cursor: Option<&str>, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        Hub::list(self, cursor, timeout)
    }

    fn archived(&self, cursor: Option<&str>, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        Hub::archived(self, cursor, timeout)
    }

    fn list_filtered(&self, folder: &Path, cursor: Option<&str>, archived: bool, timeout: Duration) -> Result<(Vec<ChatInfo>, Option<String>), CodexError> {
        Hub::list_filtered(self, folder, cursor, archived, timeout)
    }

    fn request(&self, method: &'static str, params: Value) -> Result<Value, CodexError> {
        Hub::request(self, method, params)
    }

    fn forget(&self, id: &str) {
        Hub::forget(self, id)
    }

    fn history(&self, id: &str, deadline: Instant) -> Result<Vec<HistoryTurn>, CodexError> {
        Hub::history(self, id, deadline)
    }

    fn owns(&self, id: &str, deadline: Instant) -> Result<bool, CodexError> {
        Hub::owns(self, id, deadline)
    }

    fn lists(&self, folder: &Path, id: &str, archived: bool, deadline: Instant) -> Result<bool, CodexError> {
        Hub::lists(self, folder, id, archived, deadline)
    }

    fn check_account(&self, deadline: Instant) -> Result<(), CodexError> {
        self.proc.check_account(deadline)
    }
}

impl Session for Conversation {
    fn check_account(&self, deadline: Instant) -> Result<(), CodexError> {
        self.proc.check_account(deadline)
    }

    fn signed_out(&self) -> bool {
        self.proc.signed_out()
    }

    fn thread_id(&self) -> &str {
        Conversation::thread_id(self)
    }

    fn turns(&self) -> &Arc<Turns> {
        Conversation::turns(self)
    }

    fn running(&self) -> bool {
        Conversation::running(self)
    }

    fn alive(&self) -> bool {
        Conversation::alive(self)
    }

    fn run_dyn(&self, turn: &TurnGuard, text: &str, on_event: &mut dyn FnMut(Event)) -> Result<Vec<String>, CodexError> {
        // the three callbacks of the turn all report to the one `on_event`; they run one after the other on this thread
        let events = RefCell::new(on_event);
        Conversation::run_full(
            self,
            turn,
            text,
            |piece| (events.borrow_mut())(Event::Text(piece)),
            |msg| {
                let mut report = events.borrow_mut();
                // in this order: the item of a file change, what the turn did, the context it used (as the chat read them)
                let item = &msg["params"]["item"];
                if item["type"] == "fileChange"
                    && let Some(id) = item["id"].as_str()
                {
                    report(Event::FileChange { id: id.to_owned(), changes: changes_of(&item["changes"]) });
                }
                if msg["method"] == "item/completed" && item["type"] == "contextCompaction" {
                    report(Event::Compacted { pre: None });
                }
                if let Some(activity) = Activity::read(msg) {
                    report(Event::Activity(activity));
                }
                if let Some(usage) = ContextUse::read(msg) {
                    report(Event::Usage(usage));
                }
            },
            |msg, this_turn| {
                let (request, responder) = server_request(msg, self.replier());
                (events.borrow_mut())(Event::Request { request, responder, this_turn })
            },
        )
    }

    fn compact_dyn(&self, turn: &TurnGuard, on_event: &mut dyn FnMut(Event)) -> Result<(), CodexError> {
        Conversation::compact(self, turn, |msg| {
            if msg["method"] == "item/completed" && msg["params"]["item"]["type"] == "contextCompaction" {
                on_event(Event::Compacted { pre: None });
            }
            if let Some(usage) = ContextUse::read(msg) {
                on_event(Event::Usage(usage));
            }
        })
    }

    fn send_turn_dyn(&self, label: u64, text: &str, timeout: Duration, on_piece: &mut dyn FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        Conversation::send_turn(self, label, text, timeout, on_piece)
    }

    fn steer(&self, turn_label: u64, text: &str, timeout: Duration) -> Result<Steered, CodexError> {
        Conversation::steer(self, turn_label, text, timeout)
    }

    fn stop(&self) {
        Conversation::stop(self)
    }

    fn close(&self) {
        Conversation::close(self)
    }

    fn release(&self) -> bool {
        Conversation::release(self)
    }

    fn in_use(&self, timeout: Duration) -> Option<models::InUse> {
        Conversation::in_use(self, timeout)
    }

    fn mcp_servers(&self, timeout: Duration) -> Result<Vec<McpServer>, CodexError> {
        Conversation::mcp_servers(self, timeout)
    }

    fn request(&self, method: &'static str, params: Value) -> Result<Value, CodexError> {
        Conversation::request(self, method, params)
    }

    #[cfg(test)]
    fn process_id(&self) -> u32 {
        Conversation::process_id(self)
    }

    #[cfg(test)]
    fn command_groups(&self) -> Vec<libc::pid_t> {
        Conversation::command_groups(self)
    }
}
