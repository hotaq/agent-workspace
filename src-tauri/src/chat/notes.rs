//! S18 L2: the owner's notes in a chat. A chat asks the vault for the block its bot may have ([`Chats::note_source`]); the
//! engine adds it to the thread before the message (Codex: `thread/inject_items`), and the chat remembers which notes it
//! has been sent, so a note comes again only when it changed. Nothing here lists, reads or writes notes for the screen:
//! the only vault call is [`Vault::context`], which sees only what `Access::visible` allows (B1).

use super::*;
use crate::codex::{NotesBlock, NotesSource};
use crate::vault::access::{Access, Bot};
use crate::vault::Vault;

/// The agent the chats belong to. L5 adds agents; until then every chat is this one.
pub(super) const AGENT: &str = "Default";

/// Where a chat finds the vault and the rules. `Notes` (L3) implements it, so the app has one vault.
pub trait NoteSource: Send + Sync {
    fn vault(&self) -> Arc<Vault>;
    /// The rules as they are now
    fn access(&self) -> Access;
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
            Some(NotesBlock { text, taken: Box::new(move || me.memo.commit(&chat, &built)) })
        }))
    }

    /// Forgets what a deleted chat was sent
    pub(super) fn forget_notes(&self, chat: &str) {
        self.memo.forget(chat);
    }
}
