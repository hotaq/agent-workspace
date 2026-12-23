//! S14: the model and thinking pick of a chat, and the one list of models Codex answered.

use super::*;

/// S14: how long `model/list` and `thread/read` may take
/// The most archived chats whose pick is kept for when they are opened again
pub(super) const PARKED_PICKS: usize = 256;
pub(super) const MODELS_TIMEOUT: Duration = Duration::from_secs(10);

/// `models_list`: the models Codex lists (S14), each with its efforts, in Codex's order
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ModelList {
    pub models: Vec<ModelInfo>,
}

/// `chat_model`: a chat's pick and what its thread runs on (S14). `pick` is what its next message sends (the saved
/// pick while the latest list has it, else the list's default); none without a list or a saved pick. `in_use` is
/// `model` and `reasoningEffort` of `thread/read`; none when Codex has none or the chat is not open.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatModel {
    pub pick: Option<Pick>,
    pub in_use: Option<InUse>,
    /// S33: the chat's bot names a model and the chat does not use it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot: Option<BotModel>,
}

/// The model the bot names, and why another is in use: `engine`, `no_list`, `unavailable` or `chosen`
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct BotModel {
    pub wanted: String,
    pub why: &'static str,
}

pub(super) fn bad_model() -> ErrorPayload {
    ErrorPayload { kind: "bad_model", message: "that model or thinking effort is not in the list Codex gave".into(), turn: None, chat: None, path: None, why: None, note: None }
}

impl Chats {
    /// The latest list that answered; none before one did and after one failed
    pub(super) fn latest_models(&self) -> Option<Arc<Vec<ModelInfo>>> {
        self.models.lock().unwrap().clone()
    }

    /// Asks Codex for the list. A failure empties the latest list: from then on nothing that was not in a list is sent.
    ///
    /// `ticket` is [`Chats::next_models_ticket`], taken when the command came in (not when its worker ran), and `since` is
    /// [`Chats::epoch`] then: an answer after a close since then is not kept, whatever its number (Tester, #105)
    pub(super) fn refresh_models(&self, ticket: u64, since: u64) -> Result<Arc<Vec<ModelInfo>>, CodexError> {
        let list = self.hub(since).and_then(|hub| hub.models(MODELS_TIMEOUT));
        self.finish_models(ticket, since, list.map(Arc::new))
    }

    /// The end of an ask: the check that no close came since `since` and the keeping of the answer are one step under the
    /// lock [`Chats::close`] counts its close under, so a close is either before the check (the answer is not kept and
    /// the ask is `Closed`, not an old list as a success) or after the keeping (and any ask after the close has a higher ticket, so it replaces it). (Tester, #108)
    pub(super) fn finish_models(&self, ticket: u64, since: u64, list: Result<Arc<Vec<ModelInfo>>, CodexError>) -> Result<Arc<Vec<ModelInfo>>, CodexError> {
        let _slot = self.hub.lock().unwrap(); // `close` counts under this lock
        if self.epoch() != since {
            return Err(CodexError::Closed);
        }
        self.keep_models(ticket, list.as_ref().ok().cloned());
        list
    }

    /// The number of the next `model/list` ask: the later it came in, the higher
    pub(super) fn next_models_ticket(&self) -> u64 {
        self.models_ticket.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Keeps the answer of ask number `ticket` as the latest list (`None`: it failed), unless a newer ask's answer was
    /// kept already: an older ask that answers late, or fails late, never replaces it
    pub(super) fn keep_models(&self, ticket: u64, list: Option<Arc<Vec<ModelInfo>>>) {
        let mut applied = self.models_applied.lock().unwrap();
        if ticket > *applied {
            *applied = ticket;
            *self.models.lock().unwrap() = list;
        }
    }

    /// A new chat starts with the last pick, checked as a saved pick is: the list's own pair if it still has it, else the
    /// list's default (never checked against a list that did not come: no list, no pick carried over)
    pub(super) fn inherit_pick(&self, entry: &Entry) {
        let (list, last) = (self.latest_models(), self.last_pick.lock().unwrap().clone());
        *entry.pick.lock().unwrap() = models::sendable(list.as_deref().map(Vec::as_slice), last.as_ref());
    }

    /// S33: a new bot chat starts with the bot's own model and thinking level instead of the last pick, which stays as it
    /// is. Codex: checked against the list when a message goes ([`models::sendable`], which fills in a missing level); a
    /// level without a model waits for [`Chats::bot_level`]. Claude keeps its model, so only the level is set, and one its
    /// model does not take is left out.
    pub(super) fn bot_pick(&self, chat: &str, model: Option<&str>, effort: Option<&str>) {
        let Some(entry) = self.entry(chat) else { return };
        if let Some(claude) = &entry.claude {
            if let Some(level) = effort {
                let _ = claude.set_effort(level);
            }
        } else if let Some(model) = model {
            *entry.pick.lock().unwrap() = Some(Pick { model: model.to_owned(), effort: effort.map(str::to_owned) });
        } else {
            *entry.level.lock().unwrap() = effort.map(str::to_owned);
        }
    }

    /// S33: a Codex bot that names a thinking level and no model: the level goes onto the model the chat really uses (its
    /// pick, else the one `thread/start` named), as the chat's pick, once the list is there. A level that model does not take
    /// is dropped; without a list or a model it waits. `None` when there is nothing to put.
    pub(super) fn bot_level(&self, entry: &Entry) -> Option<Pick> {
        let level = entry.level.lock().unwrap().clone()?;
        let list = self.latest_models()?;
        let model = self.sendable_pick(entry).map(|p| p.model).or_else(|| entry.turn.thread_model())?;
        let mut waiting = entry.level.lock().unwrap();
        waiting.take()?; // gone: the owner picked meanwhile
        let pick = models::checked(&list, &model, Some(&level))?;
        *entry.pick.lock().unwrap() = Some(pick.clone());
        Some(pick)
    }

    /// An archived chat's pick, and a bot's level still waiting for its model (S33), wait here for the chat to be opened again
    pub(super) fn park_pick(&self, key: &str, entry: &Entry) {
        let waiting = (entry.pick.lock().unwrap().clone(), entry.level.lock().unwrap().clone());
        if waiting != (None, None) {
            let mut parked = self.parked_picks.lock().unwrap();
            if parked.len() < PARKED_PICKS {
                parked.insert(key.to_owned(), waiting);
            }
        }
    }

    /// A chat opened again takes back what it had when it was archived
    pub(super) fn restore_pick(&self, key: &str, entry: &Entry) {
        if let Some((pick, level)) = self.parked_picks.lock().unwrap().remove(key) {
            *entry.pick.lock().unwrap() = pick;
            *entry.level.lock().unwrap() = level;
        }
    }

    /// What `entry`'s next message sends ([`models::sendable`])
    pub(super) fn sendable_pick(&self, entry: &Entry) -> Option<Pick> {
        let saved = entry.pick.lock().unwrap().clone();
        self.pick_for(saved.as_ref())
    }

    /// What a message sent with the saved pick `saved` carries, checked against the latest list now
    pub(super) fn pick_for(&self, saved: Option<&Pick>) -> Option<Pick> {
        models::sendable(self.latest_models().as_deref().map(Vec::as_slice), saved)
    }

    /// Saves a pick for `entry` and as the last pick, made from the latest list's own words (`bad_model` when the list
    /// has no such pair or there is no list). A running turn keeps what it started with.
    pub(super) fn set_pick(&self, entry: &Entry, model: &str, effort: Option<&str>) -> Result<Pick, ErrorPayload> {
        let list = self.latest_models().ok_or_else(bad_model)?;
        let pick = models::checked(&list, model, effort).ok_or_else(bad_model)?;
        *entry.level.lock().unwrap() = None; // S33: the owner's own pick replaces a bot's level
        *entry.pick.lock().unwrap() = Some(pick.clone());
        *self.last_pick.lock().unwrap() = Some(pick.clone());
        Ok(pick)
    }
}
