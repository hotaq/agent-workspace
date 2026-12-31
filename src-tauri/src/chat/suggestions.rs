//! Notes a chat proposes (S11 Codex, S26 PR 2 Claude) and rules (S36): offering a card, saving it, dismissing it.

use super::*;
use crate::bots::Rule;

impl Chats {
    /// The turn's answer as shown and the notes it proposes. A complete block that ends any part is hidden, as live
    /// and in history (Engineering Lead's ruling, #93); only the last part's notes are offered (Tester #93).
    pub(super) fn split_answer(parts: Vec<String>) -> (Vec<String>, Vec<String>) {
        let last = parts.len().saturating_sub(1);
        let mut notes = vec![];
        let parts = parts
            .into_iter()
            .enumerate()
            .map(|(i, part)| {
                let (shown, proposed) = crate::memory::suggest::split(&part);
                if i == last {
                    notes = proposed;
                }
                shown
            })
            .collect();
        (parts, notes)
    }

    /// Opens `notes` in `entry`, each under a new one-use id, and emits each through `emit`, all under the chat's
    /// suggestions lock: none if an expiry came since the turn began (`since`, from [`Entry::expiries`]), and an
    /// expiry never falls between a note being opened and its event. Without a store none is offered.
    pub(super) fn offer(&self, entry: &Entry, since: u64, chat: &str, turn: u64, notes: Vec<String>, model: bool, mut emit: impl FnMut(SuggestionPayload)) {
        if self.memory.is_none() || notes.is_empty() {
            return;
        }
        // a card of the model's tool saves for all chats, in any chat; the old suggestion saves into the chat's own scope
        let folder = if model { None } else { entry.folder_path().map(crate::memory::folder_name) };
        let mut open = entry.suggestions.lock().unwrap();
        if open.expiries != since {
            return; // stopped, released, archived, deleted or closed while it ran
        }
        for text in notes.into_iter().take(crate::memory::suggest::MAX_PER_TURN) {
            let Some(id) = crate::workspace::approvals::nonce() else { continue }; // no random bits from the system: no card
            open.list.push(Suggested { id: id.clone(), text: text.clone(), model, rule: false, replaces: None });
            emit(SuggestionPayload { chat: chat.to_owned(), turn, suggestion_id: id, text, folder: folder.clone(), model, rule: false, replaces: None, outside: None });
        }
        expire_oldest(&mut open.list, false);
    }

    /// S36: the card of the turn's `rule_add`, under the same expiry rule as [`Chats::offer`]
    pub(super) fn offer_rule(&self, entry: &Entry, since: u64, chat: &str, turn: u64, rule: Option<crate::memory::tools::Asked>, mut emit: impl FnMut(SuggestionPayload)) {
        let Some((text, replaces, outside)) = rule else { return };
        let mut open = entry.suggestions.lock().unwrap();
        let Some(id) = (open.expiries == since).then(crate::workspace::approvals::nonce).flatten() else { return };
        open.list.push(Suggested { id: id.clone(), text: text.clone(), model: false, rule: true, replaces: replaces.clone() });
        emit(SuggestionPayload { chat: chat.to_owned(), turn, suggestion_id: id, text, folder: None, model: false, rule: true, replaces, outside: Some(outside) });
        expire_oldest(&mut open.list, true);
    }

    /// S36: whose rules `chat` changes, from its own record
    fn rule_bot(&self, chat: &str) -> Result<String, ErrorPayload> {
        match self.bot_of(chat) {
            crate::bots::Who::Default => Ok(crate::bots::DEFAULT_ID.to_owned()),
            crate::bots::Who::Bot(id) => Ok(id),
            crate::bots::Who::NoBot => Err(crate::bots::payload(&crate::bots::BotsError::NotFound)),
        }
    }

    /// S36: Accept (`text`: none) or Edit → Save of rule card `id`, with the same checks again. `replace`: the rule the card
    /// names goes in the same write; without it the new one is added beside it. The card stays after a refusal. The lock is
    /// held while it writes, so a Stop, a delete or a second press cannot come in between.
    pub(super) fn accept_rule(&self, chat: &str, id: &str, text: Option<&str>, replace: bool) -> Result<Rule, ErrorPayload> {
        let bots = self.bots().ok_or_else(crate::bots::unavailable)?;
        let entry = self.entry(chat).ok_or_else(suggestion_gone)?;
        let mut open = entry.suggestions.lock().unwrap();
        let at = open.list.iter().position(|s| s.id == id && s.rule && (!replace || s.replaces.is_some())).ok_or_else(suggestion_gone)?;
        let (bot, card) = (self.rule_bot(chat)?, &open.list[at]);
        let text = text.unwrap_or(&card.text);
        let rule = match card.replaces.as_ref().filter(|_| replace) {
            Some(old) => bots.replace_rule(&bot, old, text),
            None => bots.new_rule(&bot, text, usize::MAX),
        }
        .map_err(|e| crate::bots::payload(&e))?;
        open.list.remove(at);
        Ok(rule)
    }

    /// S36: the chat line's Undo of a rule it added, or of a replace (`old`)
    pub(super) fn undo_rule(&self, chat: &str, id: &str, text: &str, old: Option<&str>) -> Result<(), ErrorPayload> {
        let bots = self.bots().ok_or_else(crate::bots::unavailable)?;
        bots.undo_rule(&self.rule_bot(chat)?, id, text, old).map_err(|e| crate::bots::payload(&e))
    }

    /// Accept (`text`: none) or Edit → Save note of open suggestion `id` in `chat`, into the chat's own scope
    pub(super) fn save_suggestion(&self, chat: &str, id: &str, text: Option<&str>) -> Result<Note, ErrorPayload> {
        let memory = self.memory().ok_or_else(crate::memory::unavailable)?;
        let entry = self.entry(chat).ok_or_else(suggestion_gone)?;
        // held while it saves: the same id saved twice at once saves once
        let mut open = entry.suggestions.lock().unwrap();
        let at = open.list.iter().position(|s| s.id == id && !s.rule).ok_or_else(suggestion_gone)?;
        // (b) the scope lock: from the chat's own record; a folder chat's folder must still pass rule 3
        let scope = match entry.folder_path() {
            None => Scope::All,
            Some(path) => {
                let refused = |why| ErrorPayload::from(&CodexError::FolderRefused(why));
                let real = self.workspace().map_err(|e| ErrorPayload::from(&e))?.guard().folder(path).map_err(refused)?;
                if real != path {
                    return Err(refused(crate::workspace::folder::FolderRefusal::CannotCheck)); // moved or replaced since the chat began
                }
                Scope::Folder(real)
            }
        };
        // (c) M2 + M3 again, on the text as it will be saved. A card the model's tool raised saves the text Thoth kept (never one from the screen)
        // as the model's memory, and nothing else: the screen has no Edit on it, so a `text` for it is refused and the card stays (Security I2)
        let kept = open.list[at].model.then(|| entry.memory_chat()).flatten();
        let note = match (kept, text) {
            (Some(tools), None) => tools.accept(&open.list[at].text),
            (Some(_), Some(_)) => return Err(suggestion_not_editable()),
            (None, _) => memory.add(&scope, text.unwrap_or(&open.list[at].text)),
        }
        .map_err(|e| crate::memory::payload(&e))?;
        open.list.remove(at);
        Ok(note)
    }

    pub(super) fn dismiss_suggestion(&self, chat: &str, id: &str) -> Result<(), ErrorPayload> {
        let entry = self.entry(chat).ok_or_else(suggestion_gone)?;
        let mut open = entry.suggestions.lock().unwrap();
        let at = open.list.iter().position(|s| s.id == id).ok_or_else(suggestion_gone)?;
        if open.list.remove(at).model
            && let Some(tools) = entry.memory_chat()
        {
            tools.card_done();
        }
        Ok(())
    }
}

/// The oldest cards of one kind past the limit expire: rule cards and memory cards are counted apart (S36)
fn expire_oldest(open: &mut Vec<Suggested>, rule: bool) {
    let mut extra = open.iter().filter(|s| s.rule == rule).count().saturating_sub(MAX_OPEN_SUGGESTIONS);
    open.retain(|s| {
        let expired = s.rule == rule && extra > 0;
        extra -= usize::from(expired);
        !expired
    });
}
