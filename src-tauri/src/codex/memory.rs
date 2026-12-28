//! S28 PR 3 and 3b: the three memory tools in a Codex text chat (PR 3, the hub) and in a Codex folder chat (PR 3b, one process per chat) (`dynamicTools`, `item/tool/call`). Everything the model may do here is
//! decided in Rust, in this file: which thread, which turn, which tool, which call (Security G1-G7 in docs/probes/S28-memory-tools.md).
//!
//! Off unless the app was built with [`crate::memory::tools::ENABLED`]: no [`MemoryLink`] is made then, so none of this runs.

use super::*;
use crate::memory::tools::{Chat, Rules, Tools, names};
use crate::memory::Memory;
use crate::{engine::EngineId, store::ChatIndex};
use std::collections::HashSet;

/// Longest `callId` we accept, in bytes (Codex's are about 40)
const CALL_ID_BYTES: usize = 128;
/// Most call ids a chat remembers (G7); a chat past it gets no more answers (fail closed), a chat makes far fewer calls than that
const MAX_CALLS: usize = 4096;

/// What a Codex chat's memory tools are made of: both stores and the chat index (where "this chat is tainted" is kept)
#[derive(Clone)]
pub(crate) struct MemoryLink {
    pub owner: Arc<Memory>,
    pub model: Arc<Memory>,
    pub index: Arc<ChatIndex>,
    /// S36: the rules' store, for `rule_add`
    pub rules: Option<Arc<crate::bots::Bots>>,
}

impl MemoryLink {
    /// Do the chats of this link have `rule_add`?
    pub(crate) fn rules_on(&self) -> bool {
        self.rules.as_ref().is_some_and(|b| b.rules_on())
    }

    /// The index of the memories, for a new chat's instructions (the owner's section, then the lower-trust one); `folder`: a folder chat's
    pub(crate) fn index_text(&self, folder: Option<&Path>, who: crate::bots::Who) -> String {
        Tools { owner: &self.owner, model: &self.model, folder, engine: "codex", chat_id: "", who }.index().text
    }

    /// The tools of the chat whose thread is `thread` (in `folder` for a folder chat). `tainted`: what its record says; a new chat has none (`None`)
    pub(crate) fn host(&self, thread: &str, folder: Option<&Path>, tainted: Option<bool>, who: Arc<crate::bots::WhoCell>) -> Arc<MemoryHost> {
        let (index, native) = (Arc::clone(&self.index), thread.to_owned());
        let rules = self.rules.clone().map(|bots| Rules { bots, index: Arc::clone(&self.index) });
        let chat = Chat::new(Arc::clone(&self.owner), Arc::clone(&self.model), folder.map(Path::to_owned), "codex", thread, tainted, who, Box::new(move || index.set_tainted(EngineId::Codex, &native).is_ok()))
            .with_rules(rules);
        Arc::new(MemoryHost { chat: Arc::new(chat), calls: Mutex::default(), rows: Mutex::default() })
    }

    /// What the chat's record says about `thread` when it is opened again: whether it has held outside content, or none for a record that
    /// says nothing (a chat from before the tools, or one whose record is gone or unreadable). Only a chat this build started with the
    /// tools has a flag, so only that one gets its tools again (fail closed: no flag, no tools and no saves)
    pub(crate) fn recorded(&self, thread: &str) -> Option<bool> {
        self.index.get(thread).ok().flatten().and_then(|row| row.tainted_flag())
    }
}

/// One chat's memory tools and the call ids it has seen
pub(crate) struct MemoryHost {
    chat: Arc<Chat>,
    calls: Mutex<HashSet<String>>,
    /// The rows of answered calls the screen has not been given yet ([`MemoryHost::take_rows`])
    rows: Mutex<Vec<Value>>,
}

impl MemoryHost {
    pub(crate) fn chat(&self) -> &Arc<Chat> {
        &self.chat
    }

    /// The rows of the calls answered since the last time, oldest first
    pub(super) fn take_rows(&self) -> Vec<Value> {
        std::mem::take(&mut self.rows.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// G5, from the reader thread: one item Codex reports for this thread. Anything that is not the chat's own talk or one of our three
    /// tools is outside content (an image, a sub-agent's result, a question to the owner, a command, a page, a goal tool, an item type we
    /// do not know): the chat is tainted, and written so before any later call is answered
    pub(super) fn watch(&self, item: &Value) {
        if !own_item(item, self.chat.has_rules()) {
            self.chat.outside_content();
        }
    }

    /// A line Codex sent that was too long to read: it may have been any item, so the chat is tainted (fail closed)
    pub(super) fn unread(&self) {
        self.chat.outside_content();
    }

    /// G1-G4 and G7: the reply to one `item/tool/call` of `thread`, or `None` for a JSON-RPC error (the model then sees only
    /// "dynamic tool request failed"). `ours`: the conversation is open and the call is for the turn it is reading. The call must be for the
    /// running turn of the chat, not stopped; the tool one of the chat's own, with no namespace; the call id new. The tool itself checks the
    /// arguments (`Tools::call`, G4) and answers a refusal with its fixed text (G6): `success: false`, never the model's own text.
    pub(super) fn answer(&self, turns: &Turns, thread: &str, ours: bool, p: &Value) -> Option<Value> {
        if !ours || p["threadId"] != thread {
            return None;
        }
        let running = {
            let t = turns.state.lock().unwrap();
            t.running != 0 && !t.stop_asked && !t.ending && t.id.is_some() && t.id.as_deref() == p["turnId"].as_str()
        };
        let tool = p["tool"].as_str().filter(|t| names(self.chat.has_rules()).contains(t));
        let call = p["callId"].as_str().filter(|c| !c.is_empty() && c.len() <= CALL_ID_BYTES);
        let (true, Some(tool), Some(call), true) = (running, tool, call, p["namespace"].is_null()) else { return None };
        {
            let mut seen = self.calls.lock().unwrap_or_else(|e| e.into_inner());
            if seen.len() >= MAX_CALLS || !seen.insert(call.to_owned()) {
                return None; // a call id seen before (or too many seen): never answered twice
            }
        }
        let done = self.chat.call(tool, &p["arguments"]);
        // S28: the chat line is made here from what Thoth kept, before the result goes back to the model (the caller sends the rows first)
        if let Some(row) = crate::workspace::Activity::memory(call, tool, &done) {
            let msg = json!({ "method": crate::workspace::MEMORY_ROW, "params": { "item": row.item, "status": row.status, "detail": row.detail } });
            self.rows.lock().unwrap_or_else(|e| e.into_inner()).push(msg);
        }
        Some(json!({ "contentItems": [{ "type": "inputText", "text": done.result.to_string() }], "success": !done.is_error }))
    }
}

/// An item the chat may have without being tainted: its own messages and thinking, and a call of one of our own tools
fn own_item(item: &Value, rules: bool) -> bool {
    match item["type"].as_str() {
        Some("userMessage" | "agentMessage" | "reasoning" | "plan" | "contextCompaction") => true,
        Some("dynamicToolCall") => item["tool"].as_str().is_some_and(|t| names(rules).contains(&t)) && item["namespace"].is_null(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_chats_own_items_and_our_three_tools_leave_it_clean() {
        for ok in [
            json!({ "type": "userMessage" }),
            json!({ "type": "agentMessage" }),
            json!({ "type": "reasoning" }),
            json!({ "type": "plan" }),
            json!({ "type": "contextCompaction" }),
            json!({ "type": "dynamicToolCall", "tool": "memory_save", "namespace": null }),
            json!({ "type": "dynamicToolCall", "tool": "memory_read", "namespace": null }),
            json!({ "type": "dynamicToolCall", "tool": "memory_search", "namespace": null }),
        ] {
            assert!(own_item(&ok, false), "{ok}");
        }
        for outside in [
            json!({ "type": "imageView" }),
            json!({ "type": "collabAgentToolCall" }),
            json!({ "type": "commandExecution" }),
            json!({ "type": "fileChange" }),
            json!({ "type": "webSearch" }),
            json!({ "type": "mcpToolCall" }),
            json!({ "type": "hookPrompt" }),
            json!({ "type": "imageGeneration" }),
            json!({ "type": "somethingNew" }),
            json!({ "type": "dynamicToolCall", "tool": "request_user_input", "namespace": null }),
            json!({ "type": "dynamicToolCall", "tool": "memory_save", "namespace": "x" }),
            json!({ "type": "dynamicToolCall", "tool": "memory_delete", "namespace": null }),
            json!({ "type": "dynamicToolCall" }),
            json!({}),
            json!("userMessage"),
        ] {
            assert!(!own_item(&outside, false), "{outside}");
        }
    }
}
