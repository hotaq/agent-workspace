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
    /// The owner's own title of a note (`None`: no such note, or no way to say)
    fn title(&self, _id: &str) -> Option<String> {
        None
    }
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

    /// S18 L4 (B11, I10): the title of a note this chat was already sent that `engine` may not see now, so the chat cannot move
    /// to it (the other engine would be handed a summary of it). "May not see" is the whole rule: the engine ceiling, the
    /// folder and label rules, the chat's narrowing and `secret`. The chat is known by each id the screen or the record has
    /// for it; the first note by id decides when there are several. `None`: nothing stands in the way (also without a vault).
    pub(super) fn note_blocking(&self, chats: &[&str], engine: EngineId) -> Option<String> {
        let notes = self.notes_from.as_ref()?;
        let access = notes.access();
        let seen: Vec<_> = chats.iter().map(|c| self.memo.seen(c)).collect();
        let sent: std::collections::BTreeSet<String> = seen.iter().flat_map(|s| s.sent.keys().cloned()).collect();
        let refuses = |id: &String| access.engines.iter().any(|(k, e)| k == id && !e.iter().any(|x| x == engine.as_str()));
        let hidden = |ids: &std::collections::BTreeSet<String>| {
            let bot = Bot { agent: AGENT, engine: engine.as_str(), chat: chats.first().copied().unwrap_or("") };
            // the chat's narrowing is by the id the screen knows, the first one
            notes.vault().first_hidden(&access, &bot, ids)
        };
        // fail closed: when the memo cannot say what this chat was sent (after a restart, or past MAX_CHATS), a note that
        // `engine` may not see could be among it, so any such note stands in the way (the first by id, to be stable)
        let id = hidden(&sent).or_else(|| {
            let known = seen.iter().any(|s| s.complete);
            (!known).then(|| access.engines.keys().filter(|id| refuses(id)).min().cloned()).flatten()
        })?;
        // the owner's own screen names it; a note that is gone is still a reason (the engine list outlived it)
        Some(notes.title(&id).unwrap_or_else(|| "a note that was deleted".to_owned()))
    }

    /// Forgets what a deleted chat was sent
    pub(super) fn forget_notes(&self, chat: &str) {
        self.memo.forget(chat);
    }
}
