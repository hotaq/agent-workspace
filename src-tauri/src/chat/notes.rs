//! S18 L2: the owner's notes in a chat. A chat asks the vault for the block its bot may have ([`Chats::note_source`]); the
//! engine adds it to the thread before the message (Codex: `thread/inject_items`), and the chat remembers which notes it
//! has been sent, so a note comes again only when it changed. Nothing here lists, reads or writes notes for the screen:
//! [`Vault::context`] supplies notes, [`Vault::first_hidden`] rechecks visibility before a switch.

use super::*;
use crate::codex::{NotesBlock, NotesSource};
use crate::vault::access::{Access, Bot};
use crate::vault::Vault;

/// The agent the chats belong to. L5 adds agents; until then every chat is this one.
pub(super) const AGENT: &str = crate::vault::access::DEFAULT_AGENT;

/// Where a chat finds the vault and the rules. `Notes` (L3) implements it, so the app has one vault.
pub trait NoteSource: Send + Sync {
    fn vault(&self) -> Arc<Vault>;
    /// The rules as they are now
    fn access(&self) -> Access;
    /// The owner's own title of a note (`None`: no such note, or no way to say)
    fn title(&self, _id: &str) -> Option<String> {
        None
    }
}

/// Use the same quoting rules for both kinds of reference text. The turn renderer
/// supplies the final newline, so a trailing empty line also needs a prefix.
pub(super) fn quote_message(text: &str) -> String {
    let mut quoted = crate::vault::context::quote(text, true);
    if quoted.is_empty() || quoted.ends_with('\n') { quoted.push_str("> "); }
    quoted
}

impl Chats {
    /// [`Chats`] that give each chat the notes its bot may see (S18 L2)
    pub fn with_notes(mut self, notes: Arc<dyn NoteSource>) -> Self {
        self.notes_from = Some(notes);
        self
    }

    /// What a turn's notes block is read from, right before the engine sends the turn. The bot is made here, from the
    /// chat's own record (its engine and id), never from the screen or the model. `None` without a vault.
    pub(super) fn note_source(self: &Arc<Self>, chat: &str, engine: EngineId, query: &str) -> Option<NotesSource> {
        let notes = self.notes_from.clone()?;
        let (me, chat, query) = (self.clone(), chat.to_owned(), query.to_owned());
        Some(Arc::new(move || {
            let (vault, access) = (notes.vault(), notes.access());
            let bot = Bot { agent: AGENT, engine: engine.as_str(), chat: &chat };
            let built = vault.context(&access, &bot, &query, &[], &me.memo.seen(&chat));
            if built.text.is_empty() {
                return None;
            }
            let text = built.text.clone();
            let (me, chat) = (me.clone(), chat.clone());
            let ids = built.sent.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
            if engine == EngineId::Codex {
                // An unsaved pane can have acquired a replacement thread during resume.
                let thread = me.entry(&chat)?.thread.lock().unwrap().clone();
                me.index.remember_notes(&thread, &ids).ok()?;
            }
            Some(NotesBlock { text, ids, taken: Box::new(move || me.memo.commit(&chat, &built)) })
        }))
    }

    /// The command rechecks this after reserving the turn. Memory is just
    /// a revision cache for avoiding repeat sends, not proof of visibility.
    pub(super) fn check_handoff_notes(&self, chat: &str, row: &crate::store::Entry, engine: EngineId) -> Result<(), ErrorPayload> {
        let sent = row.note_ids().ok_or_else(unknown_history)?;
        if sent.is_empty() { return Ok(()); }
        let notes = self.notes_from.as_ref().ok_or_else(unknown_history)?;
        let bot = Bot { agent: AGENT, engine: engine.as_str(), chat };
        if let Some(id) = notes.vault().first_hidden(&notes.access(), &bot, &sent) {
            let title = notes.title(&id).unwrap_or_else(|| "a note that was deleted".to_owned());
            return Err(ErrorPayload { note: Some(title), ..claude::error("engine_not_allowed", "Claude may not see a note this chat used") });
        }
        Ok(())
    }

    /// Forgets what a deleted chat was sent
    pub(super) fn forget_notes(&self, chat: &str) {
        self.memo.forget(chat);
    }
}

pub(super) fn unknown_history() -> ErrorPayload {
    claude::error("note_history_unknown", "Cannot verify which notes this chat received")
}
