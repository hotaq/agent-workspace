//! The chats the screen lists and opens: new chats, folder chats, rename/archive/delete, saved chats.

use super::*;

impl Chats {
    pub(super) fn new_chat(&self, since: u64) -> Result<NewChat, ErrorPayload> {
        let told = self.memory_writes(); // before the notes are read: a write after it is seen by the next first message
        let hub = self.hub(since).map_err(|e| ErrorPayload::from(&e))?;
        let conv = hub.new_chat_in(Arc::default(), DEFAULT_TIMEOUT, &self.notes(None)).map_err(|e| ErrorPayload::from(&e))?;
        let chat = conv.thread_id().to_owned();
        let turn = conv.turns().clone();
        let entry = Entry::new(&chat, Some((conv, since)), turn);
        entry.told.store(told, Ordering::SeqCst);
        self.inherit_pick(&entry);
        self.chats.lock().unwrap().insert(chat.clone(), entry);
        Ok(NewChat { chat, folder: None, folder_skipped: None, own_folder: false })
    }

    /// Starts a folder process with `start`, so a close that comes meanwhile stops it: after a close since `since`
    /// it fails with `Closed`, and the chat it opened is closed.
    pub(super) fn start_folder<T>(
        &self,
        since: u64,
        start: impl FnOnce(&Workspace, &StartHandle) -> Result<(crate::workspace::FolderChat, T), CodexError>,
    ) -> Result<(Arc<dyn Session>, T), CodexError> {
        let ws = self.workspace()?;
        let handle = Arc::new(StartHandle::default());
        {
            let mut starts = self.folder_starts.lock().unwrap();
            if self.epoch() != since {
                return Err(CodexError::Closed);
            }
            starts.retain(|s| s.strong_count() > 0);
            starts.push(Arc::downgrade(&handle));
        }
        let (chat, more) = start(&ws, &handle).map_err(|e| if handle.cancelled() { CodexError::Closed } else { e })?;
        if self.epoch() != since {
            chat.conversation.close(); // closed while it started
            return Err(CodexError::Closed);
        }
        Ok((chat.conversation as Arc<dyn Session>, more))
    }

    /// The cards of folder chat `chat`, emitting `chat://approval-closed` through `emit`
    pub(super) fn approvals_for(&self, chat: &str, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Arc<Approvals> {
        let key = chat.to_owned();
        Approvals::new(chat, self.card_timeout, move |nonce, turn, why| emit(ClosedPayload { chat: key.clone(), turn, nonce: nonce.to_owned(), reason: why.as_str() }))
    }

    /// The cards of Claude folder chat `chat`: as [`Chats::approvals_for`], and an edit of an instruction file (`AGENTS.md`,
    /// `CLAUDE.md`) is asked every time, never remembered by "Allow for this chat"
    pub(super) fn claude_approvals_for(&self, chat: &str, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Arc<Approvals> {
        let key = chat.to_owned();
        Approvals::new_asking_for_instructions(chat, self.card_timeout, move |nonce, turn, why| emit(ClosedPayload { chat: key.clone(), turn, nonce: nonce.to_owned(), reason: why.as_str() }))
    }

    /// A new folder chat of `who` in `folder` (rule 3 first)
    pub(super) fn new_folder_chat(&self, folder: &Path, who: &crate::bots::Who, since: u64, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Result<NewChat, ErrorPayload> {
        // S17: a folder a Claude chat holds is not given to Codex (one provider per real folder); the check, the start
        // and the keep are one step under the creation lock Claude's new folder chat takes too
        let _creating = self.folder_create.lock().unwrap_or_else(|e| e.into_inner());
        let told = self.memory_writes(); // S32: before the notes are read
        if let Ok(ws) = self.workspace()
            && let Ok(real) = ws.guard().folder(folder)
            && self.folder_provider(&real).map_err(|e| ErrorPayload::from(&e))?.is_some_and(|p| p != EngineId::Codex)
        {
            return Err(claude::error("folder_in_use", "Another assistant already has chats in this folder"));
        }
        let turns: Arc<Turns> = Arc::default();
        self.serve(&turns, who);
        let (conv, real) = self
            .start_folder(since, |ws, handle| ws.new_chat_in(folder, turns, DEFAULT_TIMEOUT, handle, |real| self.notes_for(Some(real), who)).map(|c| {
                let real = c.folder.clone();
                (c, real)
            }))
            .map_err(|e| ErrorPayload::from(&e))?;
        let chat = conv.thread_id().to_owned();
        let turn = conv.turns().clone();
        let approvals = self.approvals_for(&chat, emit);
        let entry = Arc::new(Entry {
            engine: EngineId::Codex,
            thread: Mutex::new(chat.clone()),
            conv: Mutex::new(Some((conv.clone(), since))),
            claude: None,
            claude_loaded: std::sync::atomic::AtomicBool::new(false),
            turn,
            turns: AtomicU64::new(0),
            folder: Some((real.clone(), approvals)),
            claude_cards: None,
            suggestions: Mutex::default(),
            pick: Mutex::default(),
            told: AtomicU64::new(told),
            level: Mutex::default(),
        });
        self.inherit_pick(&entry);
        #[cfg(test)]
        if let Some(gap) = self.before_keep.lock().unwrap().take() {
            gap();
        }
        let mut map = self.chats.lock().unwrap();
        if self.epoch() != since {
            drop(map);
            conv.close(); // a close came after it started: it never saw this chat (Tester/Security #75)
            return Err(ErrorPayload::from(&CodexError::Closed));
        }
        map.insert(chat.clone(), entry);
        Ok(NewChat { chat, folder: Some(real.to_string_lossy().into_owned()), folder_skipped: None, own_folder: false })
    }

    #[cfg(test)]
    /// The app's saved folder chats that are not archived, newest first, with paging allowed for `budget` in all
    pub(super) fn folder_list_within(self: &Arc<Self>, since: u64, budget: Duration) -> Result<FolderList, ErrorPayload> {
        self.folder_list_filtered(since, budget, false)
    }

    /// Codex's saved folder chats and Claude's (S17), newest first. Claude's are read from disk, so they are listed
    /// even when Codex cannot be asked (the list is then partial).
    pub(super) fn folder_list_filtered(self: &Arc<Self>, since: u64, budget: Duration, archived: bool) -> Result<FolderList, ErrorPayload> {
        let claude = self.claude_folder_rows(archived);
        let mut list = match self.codex_folder_list(since, budget, archived) {
            Ok(list) => list,
            Err(_) if !claude.is_empty() => FolderList { chats: vec![], partial: true },
            Err(e) => return Err(e),
        };
        self.under_screen_ids(list.chats.iter_mut().map(|c| &mut c.info));
        if !claude.is_empty() {
            list.chats.extend(claude);
            list.chats.sort_by_key(|c| std::cmp::Reverse(c.info.updated_at));
        }
        self.mark_bots(list.chats.iter_mut().map(|c| &mut c.info));
        Ok(list)
    }

    fn codex_folder_list(self: &Arc<Self>, since: u64, budget: Duration, archived: bool) -> Result<FolderList, ErrorPayload> {
        let until = Instant::now() + budget;
        let err = |e: CodexError| ErrorPayload::from(&e);
        let ws = self.workspace().map_err(err)?;
        let recorded = ws.record().owned().map_err(err)?;
        if recorded.is_empty() {
            return Ok(FolderList { chats: vec![], partial: false });
        }
        let mut partial = false;
        // the hub's start counts in the budget too (S10 PR 4): one still starting past it makes the list partial, and
        // goes on starting for the others (Try again finds it ready)
        let (tx, started) = std::sync::mpsc::channel();
        let me = self.clone();
        std::thread::spawn(move || drop(tx.send(me.hub(since))));
        let Ok(hub) = started.recv_timeout(until.saturating_duration_since(Instant::now())) else {
            return Ok(FolderList { chats: vec![], partial: true });
        };
        let hub = hub.map_err(err)?;
        let mut by_folder: Vec<(PathBuf, Vec<String>)> = vec![];
        for (thread, folder) in recorded {
            match by_folder.iter_mut().find(|(f, _)| *f == folder) {
                Some((_, ids)) => ids.push(thread),
                None => by_folder.push((folder, vec![thread])),
            }
        }
        let mut out = vec![];
        for (folder, mut ids) in by_folder {
            if ws.guard().folder(&folder).ok().as_ref() != Some(&folder) {
                continue; // moved, replaced by a link, or refused now
            }
            let mut cursor: Option<String> = None;
            loop {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    partial = true; // out of time with chats of this folder still to look for
                    break;
                }
                let (page, next) = match hub.list_filtered(&folder, cursor.as_deref(), archived, left.min(DEFAULT_TIMEOUT)) {
                    Ok(page) => page,
                    // the time ran out while a page was on its way: what was found stays (Tester #76)
                    Err(CodexError::Timeout) => {
                        partial = true;
                        break;
                    }
                    Err(e) => return Err(err(e)),
                };
                for info in page {
                    if let Some(at) = ids.iter().position(|id| *id == info.chat) {
                        ids.swap_remove(at);
                        out.push(FolderChatInfo { info, folder: folder.to_string_lossy().into_owned() });
                    }
                }
                match next {
                    Some(next) if !ids.is_empty() && Some(&next) != cursor.as_ref() => cursor = Some(next),
                    _ => break, // every recorded chat found, or the list ended (the rest were never saved)
                }
            }
        }
        out.sort_by_key(|c| std::cmp::Reverse(c.info.updated_at));
        Ok(FolderList { chats: out, partial })
    }

    /// Opens a recorded folder chat (rule 3 again, a new folder process, its settings checked).
    /// When `retry_sign_in` is true, a signed-out folder process is retired and replaced.
    pub(super) fn open_folder_with(&self, chat: &str, since: u64, retry_sign_in: bool, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Result<Opened, ErrorPayload> {
        self.reclaim(chat)?;
        let in_chat = |e: CodexError| {
            let mut p = ErrorPayload::from(&e).in_chat(chat);
            if matches!(e, CodexError::FolderRefused(_)) {
                // its folder was moved, replaced by a link or refused now: the screen names it with the reason (Tester #76)
                p.path = self.workspace.as_ref().and_then(|ws| ws.record().folder_of(&self.thread_of(chat).unwrap_or_else(|| chat.to_owned())).ok().flatten()).map(|f| f.to_string_lossy().into_owned());
            }
            p
        };
        let loaded = |entry: &Entry| Opened {
            chat: chat.to_owned(),
            loaded: true,
            turns: vec![],
            last_turn: entry.turns.load(Ordering::SeqCst),
            folder: entry.folder.as_ref().map(|(f, _)| f.to_string_lossy().into_owned()),
            engine: None,
            model: None,
            earlier: vec![],
        };
        let lock = self.open_lock(chat);
        let _one = lock.lock().unwrap();
        let known = self.entry(chat);
        if let Some(entry) = &known
            && let Some(conv) = entry.live_since(since).map_err(in_chat)?
        {
            if !(retry_sign_in && conv.signed_out()) {
                return Ok(loaded(entry));
            }
            if let Some((old, _)) = entry.conv.lock().unwrap().take() {
                old.close();
            }
        }
        let turn = known.as_ref().map_or_else(Arc::default, |e| e.turn.clone());
        // S33 I3: a thread that stands in for an unsaved chat is told what that chat's own bot may see, never Default's
        let who = self.bot_of(chat);
        self.serve(&turn, &who);
        let thread = self.thread_of(chat).unwrap_or_else(|| chat.to_owned());
        let unsaved_folder = known.as_ref().filter(|e| !e.turn.saved()).and_then(|e| e.folder.as_ref().map(|(f, _)| f.clone()));
        let (conv, (folder, turns, new_thread)) = self
            .start_folder(since, |ws, handle| {
                match ws.open_chat(&thread, turn.clone(), DEFAULT_TIMEOUT, handle) {
                    Err(CodexError::Missing) if unsaved_folder.is_some() => {
                        let folder = unsaved_folder.as_deref().expect("folder");
                        ws.new_chat_in(folder, turn.clone(), DEFAULT_TIMEOUT, handle, |real| self.notes_for(Some(real), &who)).and_then(|c| {
                            let real = c.folder.clone();
                            let new_id = c.conversation.thread_id().to_owned();
                            if let Err(e) = self.carry_bot(chat, &new_id) {
                                c.conversation.close();
                                let _ = ws.record().remove(&new_id);
                                return Err(e);
                            }
                            let _ = ws.record().remove(&thread);
                            Ok((c, (real, vec![], Some(new_id))))
                        })
                    }
                    other => other.map(|(c, history)| {
                        let folder = c.folder.clone();
                        (c, (folder, history, None))
                    }),
                }
            })
            .map_err(in_chat)?;
        let mut map = self.chats.lock().unwrap();
        if self.epoch() != since {
            drop(map);
            conv.close(); // a close came after it started: it never saw this chat (Tester/Security #75)
            return Err(in_chat(CodexError::Closed));
        }
        let shown = folder.to_string_lossy().into_owned();
        let last_turn = match map.get(chat) {
            Some(entry) => {
                if let Some(new_id) = new_thread {
                    *entry.thread.lock().unwrap() = new_id;
                }
                *entry.conv.lock().unwrap() = Some((conv, since));
                entry.turns.load(Ordering::SeqCst)
            }
            None => {
                let approvals = self.approvals_for(chat, emit);
                let entry = Entry { engine: EngineId::Codex, thread: Mutex::new(new_thread.unwrap_or_else(|| thread.clone())), conv: Mutex::new(Some((conv, since))), claude: None, claude_loaded: std::sync::atomic::AtomicBool::new(false), turn, turns: AtomicU64::new(0), folder: Some((folder, approvals)), claude_cards: None, suggestions: Mutex::default(), pick: Mutex::default(), told: AtomicU64::new(0), level: Mutex::default() };
                self.restore_pick(&thread, &entry);
                map.insert(chat.to_owned(), Arc::new(entry));
                0
            }
        };
        Ok(Opened { chat: chat.to_owned(), loaded: false, turns, last_turn, folder: Some(shown), engine: None, model: None, earlier: vec![] })
    }

    /// The folder picked in the dialog, if it passes rule 3: its real path (`None`: nothing picked)
    pub(super) fn chosen_folder(&self, picked: Option<PathBuf>) -> Result<Option<String>, ErrorPayload> {
        let Some(path) = picked else { return Ok(None) };
        let ws = self.workspace().map_err(|e| ErrorPayload::from(&e))?;
        match ws.guard().folder(&path) {
            Ok(real) => Ok(Some(real.to_string_lossy().into_owned())),
            Err(why) => {
                let mut e = ErrorPayload::from(&CodexError::FolderRefused(why));
                e.path = Some(path.to_string_lossy().into_owned());
                Err(e)
            }
        }
    }

    /// The folder of the newest recorded folder chat whose folder still passes rule 3 as it is (not moved, not a link)
    pub(super) fn last_folder(&self) -> Option<PathBuf> {
        let ws = self.workspace.as_ref()?;
        let mut tried: Vec<PathBuf> = vec![];
        for (_, folder) in ws.record().chats().ok()? {
            // S35: never a bot's own folder, by where it is: also after its bot is deleted
            if tried.contains(&folder) || self.bots.as_ref().map_or_else(|| crate::bots::in_bot_folders(&folder), |b| b.never_last(&folder)) {
                continue;
            }
            if ws.guard().folder(&folder).ok().as_ref() == Some(&folder) {
                return Some(folder);
            }
            tried.push(folder);
        }
        None
    }

    /// True when `chat` is one of the app's recorded folder chats
    pub(super) fn is_folder_chat(&self, chat: &str) -> bool {
        self.entry(chat).is_some_and(|e| e.folder.is_some())
            || self.workspace.as_ref().is_some_and(|ws| {
                let thread = self.thread_of(chat).unwrap_or_else(|| chat.to_owned());
                codex::valid_id(&thread) && ws.record().location(&thread).ok().flatten().is_some()
            })
    }

    pub(super) fn manage(&self, chat: &str, since: u64, action: ChatCommand) -> Result<(), CodexError> {
        // S33 I25: a deleted chat's `mcp.json` entry goes with it (its names, read before the chat is gone)
        let deleted = matches!(action, ChatCommand::Delete { .. }).then(|| {
            let key = self.key_of(chat);
            [chat.to_owned(), self.thread_of(&key).unwrap_or_else(|| key.clone()), key]
        });
        let result = self.manage_one(chat, since, action);
        // `NotListed` and `RecordUpdate`: the chat is gone from the app all the same
        if let (Some(names), Some(bots), Ok(()) | Err(CodexError::NotListed | CodexError::RecordUpdate)) = (&deleted, &self.bots, &result) {
            let _ = bots.drop_chat_mcp(names); // only names are left behind when this cannot be written
        }
        result
    }

    fn manage_one(&self, chat: &str, since: u64, action: ChatCommand) -> Result<(), CodexError> {
        if !codex::valid_id(chat) {
            return Err(CodexError::BadId);
        }
        let key = self.key_of(chat);
        let indexed = self.index.get(&key).ok().flatten();
        // S18 L4: a Codex-home chat that changed engine is managed by its home thread, whichever session is open now
        let home = indexed.as_ref().filter(|r| r.engine == EngineId::Codex && !r.later.is_empty()).map(|r| r.native.clone());
        let thread = home.clone().unwrap_or_else(|| self.thread_of(&key).unwrap_or_else(|| key.clone()));
        let lock = self.open_lock(&self.lock_thread(&key, &thread));
        let _one = lock.lock().unwrap();
        if self.epoch() != since {
            return Err(CodexError::Closed);
        }
        let entry = self.entry(&key);
        // S18 L4: the engine a chat began in owns it (list, archive, rename, delete), whichever engine it is in now
        let home_claude = match &indexed {
            Some(row) => row.engine == EngineId::Claude,
            None => entry.as_ref().is_some_and(|e| e.engine == EngineId::Claude),
        };
        if home_claude {
            return self.manage_claude(&key, entry, indexed.filter(|e| e.engine == EngineId::Claude), action, since);
        }
        let change = entry.as_ref().map(|e| e.turn.change()).transpose()?;
        let apart = entry.as_ref().is_some_and(|e| *e.thread.lock().unwrap() != thread);
        if apart && home.is_none() {
            return Err(CodexError::Busy); // a stand-in changed while this was waiting
        }
        let live = entry.as_ref().filter(|_| !apart).map(|e| e.live_since(since)).transpose()?.flatten(); // not the open session's
        let record = self.workspace.as_ref().map(|ws| ws.record());
        let known_folder = entry.as_ref().is_some_and(|e| e.folder.is_some());
        let location = if entry.is_some() && !known_folder {
            Ok(None) // a broken folder record cannot block an app-owned text chat
        } else {
            record.map(|r| r.location(&thread)).transpose().map(Option::flatten)
        };
        let hub = (!matches!(&location, Ok(Some(_))) || live.is_none()).then(|| self.hub(since)).transpose()?;
        let mut home_gone = false;
        let location = match location {
            Ok(Some(location)) => Some(location),
            other => {
                let folder_error = || other.err().unwrap_or(CodexError::NotOurs);
                let Some(hub) = hub.as_ref().filter(|_| !known_folder) else { return Err(folder_error()) };
                let deadline = Instant::now() + DEFAULT_TIMEOUT;
                let ours = if action.archived() {
                    hub.lists(&codex::app_folder(&self.folder)?, &thread, true, deadline)?
                } else if matches!(action, ChatCommand::Delete { .. }) {
                    // A delete cannot be taken back, and Codex deletes an archived chat as readily as an active one
                    // (and `thread/read` reads both): only its list of the app folder's active chats says this one
                    // is active and ours. Not asked, not answered or not listed is "not ours", and nothing is sent.
                    match hub.lists(&codex::app_folder(&self.folder)?, &thread, false, deadline) {
                        Ok(true) => true,
                        // S18 L4: our own row with later sessions, and the thread is in neither list: it was deleted already.
                        // That step is done; the later sessions and the row still go, so a retry carries on.
                        Ok(false) if indexed.as_ref().is_some_and(|r| !r.later.is_empty()) => {
                            // gone from both lists: done. Archived outside the app, or not answered: the row stays (it is the
                            // only way left to delete its sessions) and the command can be repeated.
                            home_gone = !hub.lists(&codex::app_folder(&self.folder)?, &thread, true, deadline)?;
                            home_gone
                        }
                        Ok(false) => {
                            self.index.drop_stale(&thread); // Codex says it is not an active chat of the app: not believed again
                            false
                        }
                        Err(_) => false,
                    }
                } else {
                    hub.owns(&thread, deadline)?
                };
                if !ours { return Err(folder_error()); }
                None
            }
        };
        let request = |method, params| match (&live, &hub) {
            (Some(conv), _) => conv.request(method, params),
            (None, Some(hub)) => hub.request(method, params),
            (None, None) => Err(CodexError::Closed),
        };
        if let Some((folder, _)) = &location {
            let read = request("thread/read", json!({ "threadId": thread }))?;
            if read["thread"]["id"].as_str() != Some(thread.as_str())
                || read["thread"]["cwd"].as_str().map(Path::new) != Some(folder.as_path())
            {
                return Err(CodexError::NotOurs);
            }
        }
        let text_chat = location.is_none(); // not a folder chat: its place in the index follows Codex's answer
        // S18 L4: the later sessions go before the home one, so a failure leaves the chat as it was and a retry finishes it
        // (each step is safe to repeat; after the home is gone the chat would be "not ours" and they would stay for good)
        let mut unlisted = false;
        if text_chat && matches!(action, ChatCommand::Delete { .. }) && let Some(row) = &indexed {
            if let Some(session) = entry.as_ref().and_then(|e| e.claude.as_ref()) {
                session.close(); // a session of this chat that is open must not be running while its file goes
            }
            unlisted = self.delete_later_sessions(row, since)?;
        }
        let attempted = std::cell::Cell::new(false);
        let mutate = || {
            let (method, params) = action.rpc(&thread);
            attempted.set(true);
            if home_gone {
                return Ok(());
            }
            request(method, params).map(drop)
        };
        let mut result = match (record, location, &action) {
            (Some(record), Some(_), ChatCommand::Archive) => record.change_after(&thread, Some(true), mutate),
            (Some(record), Some(_), ChatCommand::Unarchive) => record.change_after(&thread, Some(false), mutate),
            (Some(record), Some(_), ChatCommand::Delete { .. }) => record.change_after(&thread, None, mutate),
            _ => mutate(),
        };
        if text_chat && result.is_ok() {
            // the index follows what Codex now says. If it cannot be updated, its entry is not believed again until an
            // update of it works (it would answer "ours" and "active" from before this change)
            let updated = match &action {
                ChatCommand::Archive => self.index.set_archived(&thread, true),
                ChatCommand::Unarchive => self.index.set_archived(&thread, false),
                ChatCommand::Delete { .. } => self.index.remove(&thread),
                ChatCommand::Rename(_) => Ok(()),
            };
            if updated.is_err() {
                self.index.distrust(&thread);
            }
        } else if text_chat && matches!(&result, Err(CodexError::Rpc { .. } | CodexError::Missing)) && let Some(hub) = &hub {
            // Codex refused: the chat may not be what the index believed (archived or moved outside the app). Codex's
            // own list says, and the chat is `NotOurs` if it is not there.
            if let Ok(false) = hub.lists(&codex::app_folder(&self.folder)?, &thread, action.archived(), Instant::now() + DEFAULT_TIMEOUT) {
                self.index.drop_stale(&thread); // (not a row with later sessions)
                result = Err(CodexError::NotOurs);
            }
        }
        if attempted.get() && matches!(action, ChatCommand::Archive | ChatCommand::Delete { .. }) {
            let removed = result.is_ok() || result == Err(CodexError::RecordUpdate);
            if removed {
                if let Some(change) = &change { change.retire(); }
                if let Some(hub) = &hub { hub.forget(&thread); }
                let gone = self.chats.lock().unwrap().remove(&key);
                if let Some(claude) = gone.as_ref().and_then(|g| g.claude.as_ref()) {
                    claude.close(); // S18 L4: a Codex chat that changed engine may be in a Claude session
                }
                match action {
                    ChatCommand::Archive if home.is_none() && thread != key => drop(self.stood.lock().unwrap().insert(key.clone(), thread.clone())),
                    ChatCommand::Delete { .. } => drop(self.stood.lock().unwrap().remove(&key)),
                    _ => {}
                }
                match (&action, &gone) {
                    // under Codex's own thread id: the screen's id may be one of a chat that a new thread stands in for
                    (ChatCommand::Archive, Some(gone)) => self.park_pick(&thread, gone),
                    (ChatCommand::Delete { .. }, _) => drop(self.parked_picks.lock().unwrap().remove(&thread)),
                    _ => {}
                }
                // S18 L0b: a deleted chat's transcript goes with it (under the thread id it was kept by, and the
                // screen's id if that was another)
                if matches!(action, ChatCommand::Delete { .. }) {
                    self.forget_transcript(&thread);
                    if key != thread { self.forget_transcript(&key); }
                }
            }
            // Codex can unload the thread before reporting an archive/delete error. Keep an unsuccessful chat's
            // entry, but drop its stale conversation so the next open/send resumes it.
            if let Some(entry) = &entry {
                entry.expire_suggestions();
                if let Some(approvals) = entry.approvals() {
                    approvals.close_all(Closed::Released);
                    approvals.forget();
                }
                if let Some((conv, _)) = entry.conv.lock().unwrap().take() {
                    conv.close();
                }
            }
        }
        // everything of ours is gone, but a Codex thread of it was in neither list: say so, not "done"
        if result.is_ok() && (home_gone || unlisted) { return Err(CodexError::NotListed); }
        result
    }

    /// The thread whose lock orders the commands of `key`: the home thread of a chat that changed engine (S18 L4), either engine,
    /// else `thread`
    pub(super) fn lock_thread(&self, key: &str, thread: &str) -> String {
        match self.index.get(key).ok().flatten() {
            Some(row) if !row.later.is_empty() => row.native,
            _ => thread.to_owned(),
        }
    }

    /// The Codex thread a saved chat is in now: its own id, unless it began in another engine and changed back (S18 L4)
    fn codex_native(&self, key: &str) -> String {
        match self.index.get(key).ok().flatten() {
            Some(row) if row.active().0 == EngineId::Codex => row.active().1.to_owned(),
            _ => key.to_owned(),
        }
    }

    /// S33: tells each listed chat its bot (`assign.json`). Reads nothing when there is no `bots/` folder; a refused file marks none
    /// (the list is not where rights are decided: `Bots::who` is).
    fn mark_bots<'a>(&self, infos: impl Iterator<Item = &'a mut ChatInfo>) {
        let Some(bots) = &self.bots else { return };
        let assigned = bots.assigned();
        if assigned.is_empty() {
            return;
        }
        for info in infos {
            info.bot = assigned.get(&info.chat).cloned();
        }
    }

    /// A chat that stands in for another (see `Entry`) shows under the id the screen knows: in the chat list and the folder list
    fn under_screen_ids<'a>(&self, infos: impl Iterator<Item = &'a mut ChatInfo>) {
        let mut stand_ins: HashMap<String, String> = self.stood.lock().unwrap().iter().map(|(key, thread)| (thread.clone(), key.clone())).collect();
        stand_ins.extend(self.chats.lock().unwrap().iter().filter_map(|(key, e)| {
            let thread = e.thread.lock().unwrap().clone();
            (thread != *key).then(|| (thread, key.clone()))
        }));
        for info in infos {
            if let Some(key) = stand_ins.get(&info.chat) {
                info.chat = key.clone();
            }
        }
    }

    #[cfg(test)]
    pub(super) fn list(&self, cursor: Option<&str>, since: u64) -> Result<ChatPage, ErrorPayload> {
        self.list_filtered(cursor, since, false)
    }

    pub(super) fn list_filtered(&self, cursor: Option<&str>, since: u64, archived: bool) -> Result<ChatPage, ErrorPayload> {
        let hub = self.hub(since).map_err(|e| ErrorPayload::from(&e))?;
        let (mut list, next) = if archived {
            hub.archived(cursor, DEFAULT_TIMEOUT)
        } else {
            hub.list(cursor, DEFAULT_TIMEOUT)
        }.map_err(|e| ErrorPayload::from(&e))?;
        // S18 L4: a thread that is a later session of a chat that began in another engine is that chat, not one of its own
        if let Ok(rows) = self.index.all() {
            let later: HashSet<&str> = rows.iter().flat_map(|e| e.later.iter()).filter(|s| s.engine == EngineId::Codex).map(|s| s.native.as_str()).collect();
            list.retain(|c| !later.contains(c.chat.as_str()));
            for c in &mut list {
                c.now = rows.iter().find(|e| e.chat == c.chat && !e.later.is_empty()).map(|e| e.active().0);
            }
        }
        self.under_screen_ids(list.iter_mut());
        if cursor.is_none() {
            let mut more = self.claude_list_rows(archived);
            if !archived {
                more.extend(self.unlisted_homes(&*hub, &list));
            }
            if !more.is_empty() {
                list.extend(more);
                list.sort_by_key(|c| std::cmp::Reverse(c.updated_at));
            }
        }
        self.mark_bots(list.iter_mut());
        Ok(ChatPage { chats: list, next })
    }

    /// S18 L4 (#187): a chat that began in Codex and changed engine, and whose home thread is in neither of Codex's lists of
    /// the app any more (deleted outside the app, moved to another folder or account, or Codex is signed in as another one).
    /// Its sessions and its row were the app's own and stay on disk, and the chat would be nowhere on the screen to delete.
    /// So it is listed, from the session it is in now, and a delete of it ends it as ever (`manage`, which says the home thread
    /// was not listed). Only listed: nothing is deleted, no thread is asked for anything, and a list that does not answer shows
    /// nothing (the chat is not said to be gone). `listed` is the first page of the Codex list: a chat on it is not asked about;
    /// with none asked about no list is read, else each of the two lists is read once.
    pub(super) fn unlisted_homes(&self, hub: &dyn Engine, listed: &[ChatInfo]) -> Vec<ChatInfo> {
        let Ok(rows) = self.index.all() else { return Vec::new() };
        let asked: Vec<&crate::store::Entry> = rows
            .iter()
            .filter(|r| r.engine == EngineId::Codex && r.folder.is_none() && !r.later.is_empty() && !listed.iter().any(|c| c.chat == r.chat))
            .collect();
        if asked.is_empty() {
            return Vec::new(); // the usual case: no list is asked for
        }
        let Ok(folder) = codex::app_folder(&self.folder) else { return Vec::new() };
        let deadline = Instant::now() + DEFAULT_TIMEOUT;
        // each of Codex's two lists is read once, whatever the number of chats asked about (a list that fails says nothing)
        let walk = |archived: bool| -> Result<HashMap<String, ChatInfo>, CodexError> {
            let (mut all, mut cursor) = (HashMap::new(), None::<String>);
            loop {
                let left = deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
                let (page, next) = hub.list_filtered(&folder, cursor.as_deref(), archived, left)?;
                all.extend(page.into_iter().map(|c| (c.chat.clone(), c)));
                match next {
                    Some(next) if Some(&next) != cursor.as_ref() => cursor = Some(next),
                    _ => return Ok(all),
                }
            }
        };
        // I20/I23: stop before the second list when the first fails — the result is empty either way
        let Ok(active) = walk(false) else { return Vec::new() };
        let Ok(archived) = walk(true) else { return Vec::new() };
        let mut out = Vec::new();
        for row in asked.into_iter().filter(|r| !active.contains_key(&r.chat) && !archived.contains_key(&r.chat)) {
            let (engine, native) = row.active();
            let summary = match engine {
                EngineId::Claude => self.claude_text_summary(native),
                EngineId::Codex => active.get(native).cloned(),
            };
            // a session that cannot be read is still listed, with no title: the chat must stay deletable
            let mut info = summary.unwrap_or(ChatInfo { chat: String::new(), title: String::new(), created_at: 0, updated_at: 0, engine: EngineId::Codex, now: None, bot: None });
            info.chat.clone_from(&row.chat);
            info.engine = EngineId::Codex;
            info.now = Some(engine);
            out.push(info);
        }
        out
    }

    /// Opens a saved chat. One thread is opened by one command at a time (also through the id of a chat it stands
    /// in for); a second one waits and then finds it open.
    #[cfg(test)]
    pub(super) fn open(&self, chat: &str, since: u64) -> Result<Opened, ErrorPayload> {
        self.open_with(chat, since, |_| {})
    }

    /// [`Chats::open`]; `emit` tells the screen when a saved Claude folder chat's card closes
    pub(super) fn open_with(&self, chat: &str, since: u64, emit: impl Fn(ClosedPayload) + Send + Sync + 'static) -> Result<Opened, ErrorPayload> {
        self.reclaim(chat)?;
        let key = self.key_of(chat);
        if self.is_claude_chat(&key) {
            return self.open_claude(&key, since, emit);
        }
        let loaded = |entry: &Entry| Opened { chat: key.clone(), loaded: true, turns: vec![], last_turn: entry.turns.load(Ordering::SeqCst), folder: None, engine: None, model: None, earlier: vec![] };
        let open_in = |entry: &Entry| entry.live_since(since).map_err(|e| ErrorPayload::from(&e).in_chat(&key)).map(|c| c.is_some());
        let thread = self.thread_of(&key).unwrap_or_else(|| self.codex_native(&key));
        // one lock for the chat, the same a delete takes (`manage`): its home thread, whichever session is open now
        let lock = self.open_lock(&self.lock_thread(&key, &thread));
        let _one = lock.lock().unwrap();
        if let Some(entry) = self.entry(&key)
            && open_in(&entry)?
        {
            return Ok(loaded(&entry)); // opened while this waited
        }
        let hub = self.hub(since).map_err(|e| ErrorPayload::from(&e))?;
        let known = self.entry(&key).map(|e| e.turn.clone());
        let opened = match known {
            Some(turn) => hub.open_chat_in(&thread, turn, DEFAULT_TIMEOUT),
            None => hub.open_chat(&thread, DEFAULT_TIMEOUT), // in the list: saved
        };
        let (conv, turns) = opened.map_err(|e| ErrorPayload::from(&e).in_chat(&key))?;
        let mut map = self.chats.lock().unwrap();
        let last_turn = match map.get(&key) {
            Some(entry) => {
                *entry.conv.lock().unwrap() = Some((conv, since));
                entry.turns.load(Ordering::SeqCst)
            }
            None => {
                let turn = conv.turns().clone();
                let entry = Entry::new(&thread, Some((conv, since)), turn);
                self.restore_pick(&thread, &entry);
                map.insert(key.clone(), entry);
                0
            }
        };
        Ok(Opened { chat: key, loaded: false, turns, last_turn, folder: None, engine: None, model: None, earlier: vec![] })
    }
}
