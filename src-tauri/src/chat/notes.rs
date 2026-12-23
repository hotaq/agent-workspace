//! S18 L2: the owner's notes in a chat. A chat asks the vault for the block its bot may have ([`Chats::note_source`]); the
//! engine adds it to the thread before the message (Codex: `thread/inject_items`), and the chat remembers which notes it
//! has been sent, so a note comes again only when it changed. Nothing here lists, reads or writes notes for the screen:
//! [`Vault::context`] supplies notes, [`Vault::first_hidden`] rechecks visibility before a switch.
//! S33 N1: the rules are asked with the id of the chat's own bot ([`Chats::notes_agent`]).

use super::*;
use crate::bots::Who;
use crate::codex::{NotesBlock, NotesSource};
use crate::vault::access::{Access, Bot, DEFAULT_AGENT};
use crate::vault::Vault;

/// Where a chat finds the vault and the rules. `Notes` (L3) implements it, so the app has one vault.
pub trait NoteSource: Send + Sync {
    fn vault(&self) -> Arc<Vault>;
    /// The rules as they are now
    fn access(&self) -> Access;
    /// `access.json` was refused: [`NoteSource::access`] then gives no rules at all, not the owner's
    fn refused(&self) -> bool {
        false
    }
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

    /// S33 N1: the id `chat`'s note rules are asked with, from the chat's own record. Default keeps `default`, a bot uses its
    /// own id; `None` (no bot right: unknown or deleting bot, or a refused store) is no notes at all.
    fn notes_agent(&self, chat: &str) -> Option<String> {
        match self.bot_of(chat) {
            Who::Default => Some(DEFAULT_AGENT.to_owned()),
            Who::Bot(id) => Some(id),
            Who::NoBot => None,
        }
    }

    /// What a turn's notes block is read from, right before the engine sends the turn. The bot is made here, from the
    /// chat's own record (its engine and id), never from the screen or the model. `None` without a vault.
    pub(super) fn note_source(self: &Arc<Self>, chat: &str, engine: EngineId, query: &str) -> Option<NotesSource> {
        let notes = self.notes_from.clone()?;
        let (me, chat, query) = (self.clone(), chat.to_owned(), query.to_owned());
        Some(Arc::new(move || {
            // read now, not when the send came in: a bot marked for delete since then gives nothing
            let agent = me.notes_agent(&chat)?;
            let (vault, access) = (notes.vault(), notes.access());
            let bot = Bot { agent: &agent, engine: engine.as_str(), chat: &chat };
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
        // B11: a refused `access.json` cannot say what a note that is gone was limited to
        let hidden = match self.notes_agent(chat) {
            Some(agent) if !notes.refused() => notes.vault().first_hidden(&notes.access(), &Bot { agent: &agent, engine: engine.as_str(), chat }, &sent),
            _ => sent.first().cloned(), // no bot right, or no rules to read: every note it was sent is one it may not see
        };
        if let Some(id) = hidden {
            let refused = claude::error("engine_not_allowed", "Claude may not see a note this chat used");
            // its file may be there but it is not in the list: no name, and no permission the owner could give
            if notes.vault().unlisted(&id) {
                return Err(ErrorPayload { why: Some("note_unlisted"), ..refused });
            }
            let title = notes.title(&id).unwrap_or_else(|| "a note that was deleted".to_owned());
            return Err(ErrorPayload { note: Some(title), ..refused });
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
