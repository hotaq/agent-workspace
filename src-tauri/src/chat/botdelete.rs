//! S33 PR 8b: `bot_delete` (DL1 to DL6, DS2). A bot is marked first, then its live sessions close, its chats are deleted
//! one by one by the same path one chat is (`manage`), then its memory, its note rules and its entries, and the record last.
//! A failure or a crash at any step leaves the mark: the bot has no rights, and the same command finishes the delete.

use super::*;
use crate::bots::{BotsError, DEFAULT_ID};
use crate::notes::Notes;
use std::collections::BTreeSet;

/// How long a stopped turn gets to end, and again after its session is closed under it
const QUIET: Duration = Duration::from_millis(if cfg!(test) { 1_000 } else { 5_000 });

/// A chat with no row and not open: `true` for an id Thoth made for Claude (version 4; Codex 0.169.0 makes version 7).
/// Codex is not asked about such a chat. It was never sent to, with one exception (I71): a chat that changed engine,
/// whose first delete removed the row and then answered `not_listed`; the screen says at that answer that a part may be
/// left in Codex.
fn made_for_claude(id: &str) -> bool {
    id.as_bytes().get(14) == Some(&b'4')
}

/// What `bot_delete` did: `deleted`, or the bot stays "deleting" with `chats_left` chats that could not be deleted and the
/// kinds of why (DL4)
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BotDeleted {
    pub deleted: bool,
    pub chats_left: usize,
    pub why: Vec<&'static str>,
}

impl Chats {
    /// Test hook: fails after step `step` (see [`Chats::bot_delete`]), as a quit there would leave it
    fn fault(&self, _step: usize) -> Result<(), ErrorPayload> {
        #[cfg(test)]
        if self.fail_at.compare_exchange(_step, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            return Err(ErrorPayload::from(&CodexError::Unsafe("test fault")));
        }
        Ok(())
    }

    /// Why nothing may be sent in `chat`: its bot is being deleted (DL3)
    pub(super) fn refused_deleting(&self, chat: &str) -> Option<ErrorPayload> {
        self.bots.as_ref().filter(|b| b.deleting_chat(chat)).map(|_| crate::bots::payload(&BotsError::Deleting).in_chat(chat))
    }

    /// Deletes bot `id` with all its chats. `notes` is the app's rules (none only where the app has no notes).
    pub(crate) fn bot_delete(&self, id: &str, since: u64, notes: Option<&Notes>) -> Result<BotDeleted, ErrorPayload> {
        let bots = self.bots().ok_or_else(crate::bots::unavailable)?;
        let of = |e: BotsError| crate::bots::payload(&e);
        if id == DEFAULT_ID {
            return Err(of(BotsError::BadValue));
        }
        let _one = self.bot_deletes.lock().unwrap_or_else(|e| e.into_inner());
        bots.check().map_err(of)?; // a refused file: nothing is marked or removed
        bots.mark_deleting(id).map_err(of)?;
        self.fault(1)?;
        let chats = bots.chats_of(id).map_err(of)?;
        let keys: BTreeSet<String> = chats.iter().map(|c| self.key_of(c)).collect();
        // I42: every session closes first, also of a chat that then cannot be deleted
        let busy: BTreeSet<&String> = keys.iter().filter(|key| !self.quiet(key)).collect();
        self.fault(2)?;
        let (mut left, mut why) = (0, BTreeSet::new());
        for key in &keys {
            self.told_again(key); // I13: one that stays is told again, as a chat with no bot
            let done = if busy.contains(key) { Err(CodexError::Busy) } else { self.delete_bot_chat(key, since) };
            match done {
                Ok(()) => self.fault(3)?,
                Err(e) => {
                    left += 1;
                    why.insert(e.kind());
                }
            }
        }
        if left > 0 {
            return Ok(BotDeleted { deleted: false, chats_left: left, why: why.into_iter().collect() });
        }
        for store in [&self.memory, &self.model_memory].into_iter().flatten() {
            store.forget_bot(id).map_err(|e| crate::memory::payload(&e))?;
        }
        self.fault(4)?;
        if let Some(notes) = notes {
            notes.forget_bot(id)?;
        }
        self.fault(5)?;
        bots.forget_entries(id, &chats).map_err(of)?;
        self.fault(6)?;
        bots.remove(id).map_err(of)?;
        Ok(BotDeleted { deleted: true, chats_left: 0, why: vec![] })
    }

    /// DL5, DL6: stops chat `key`'s turn and closes its sessions. `false`: it is still answering, and is not deleted.
    fn quiet(&self, key: &str) -> bool {
        let Some(entry) = self.entry(key) else { return true };
        let ended = || {
            let until = Instant::now() + QUIET;
            while entry.turn.is_busy() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            !entry.turn.is_busy()
        };
        self.stop(&entry, None);
        let stopped = ended();
        if let Some(claude) = &entry.claude {
            claude.close(); // its process group with it, MCP programs too
        }
        let stopped = stopped || ended();
        if let Some(approvals) = entry.approvals() {
            approvals.close_all(Closed::Released);
            approvals.forget();
        }
        if let Some((conv, _)) = entry.conv.lock().unwrap().take() {
            conv.close();
        }
        stopped
    }

    /// One chat of a bot being deleted. `Ok`: the app has nothing of it left. A Codex thread that may still exist keeps
    /// what the app knows of it and fails the delete, with or without a row in the index (DL4).
    fn delete_bot_chat(&self, key: &str, since: u64) -> Result<(), CodexError> {
        if !codex::valid_id(key) {
            return Err(CodexError::BadId);
        }
        let first = self.thread_of(key).unwrap_or_else(|| key.to_owned());
        let lock = self.open_lock(&self.lock_thread(key, &first));
        let held = lock.lock().unwrap();
        let entry = self.entry(key);
        let row = match self.index.get(key)? {
            Some(row) => Some(row),
            None => self.index.get(&first)?, // a stand-in's row is under its thread
        };
        // the thread `manage` acts on: a Codex chat that changed engine is its home thread
        let thread = row.as_ref().filter(|r| r.engine == EngineId::Codex && !r.later.is_empty()).map_or(first, |r| r.native.clone());
        let claude = match &row {
            Some(row) => row.engine == EngineId::Claude,
            None => entry.as_ref().map_or_else(|| made_for_claude(key), |e| e.engine == EngineId::Claude),
        };
        let location = match &self.workspace {
            Some(ws) if !claude => ws.record().location(&thread)?,
            _ => None,
        };
        // Which way it is deleted: `Some(archived)` by `manage`, `None` there is only our own memory of it to drop
        let archived = if claude {
            row.as_ref().map(|r| r.archived) // no row: nothing left to delete here (I70, I71: see DL4)
        } else {
            // also with no row: the index is a cache, and a thread it lost is still in Codex
            let hub = self.hub(since)?;
            let folder = match &location {
                Some((folder, _)) => folder.clone(),
                None => codex::app_folder(&self.folder)?,
            };
            let listed = |archived| hub.lists(&folder, &thread, archived, Instant::now() + DEFAULT_TIMEOUT);
            let read = || hub.request("thread/read", json!({ "threadId": thread }));
            if let Some((_, archived)) = &location {
                match read() {
                    Ok(_) => Some(*archived),
                    // -32600 is Codex's error for any bad request: gone only when neither list of its folder has it
                    Err(e @ CodexError::Rpc { code: -32600, .. }) => {
                        if listed(false)? || listed(true)? {
                            return Err(e);
                        }
                        None
                    }
                    Err(e) => return Err(e),
                }
            } else if listed(false)? {
                Some(false)
            } else if listed(true)? {
                Some(true)
            } else if row.as_ref().is_some_and(|r| !r.later.is_empty()) {
                Some(false) // `manage` deletes its later sessions and says `NotListed`
            } else if entry.as_ref().is_some_and(|e| !e.turn.saved()) {
                None // never saved: Codex wrote nothing
            } else {
                match read() {
                    Err(CodexError::Rpc { code: -32600, .. }) => None,
                    Err(e) => return Err(e),
                    Ok(_) => return Err(CodexError::NotListed), // there, but not where the app's chats are
                }
            }
        };
        if let Some(archived) = archived {
            drop(held); // `manage` takes it
            return self.manage(key, since, ChatCommand::Delete { archived });
        }
        // a chat never sent to is claimed, as `change` refuses it; one a send just reached is busy
        let change = entry
            .as_ref()
            .map(|e| if e.turn.saved() { e.turn.change() } else { e.turn.claim_unsaved().map_err(|_| CodexError::Busy) })
            .transpose()?;
        self.index.remove(&thread)?;
        self.index.remove(key)?;
        if let Some(change) = &change {
            change.retire();
        }
        self.chats.lock().unwrap().remove(key);
        self.stood.lock().unwrap().remove(key);
        self.parked_picks.lock().unwrap().remove(&thread);
        self.forget_transcript(&thread);
        self.forget_transcript(key);
        Ok(())
    }
}
