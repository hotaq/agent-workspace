//! One conversation with Codex: start, send, steer, resume, history and what the thread uses.

use super::*;

/// One thread (a chat) in an app-server. One turn at a time per thread; [`Conversation::stop`] and
/// [`Conversation::close`] may be called from other threads while a turn runs.
///
/// [`Conversation::start`] makes a private app-server for this one thread (a temp folder, nothing saved), which
/// dropping the conversation stops. [`Hub`] makes conversations that share one app-server (S8): their turns run at
/// the same time, each reading only its own thread's events.
pub struct Conversation {
    /// This thread's events, routed here by the process's reader thread
    pub(super) lane: std::sync::Mutex<Lane>,
    // field order = drop order: the process stops (if this was its last user) before its folder is removed
    pub(super) proc: Arc<Proc>,
    pub(super) thread_id: String,
    /// The chat's turn (shared by every conversation of a hub's chat)
    pub(super) turns: Arc<Turns>,
    /// This conversation may run turns while `turns.open` is this
    pub(super) serial: u64,
    /// A [`Hub`]'s chat: its process is shared, so ending this chat never stops the process (see [`cut_off`])
    pub(super) shared: bool,
    /// The generation of this chat's lane, to take its route away (see [`cut_off`])
    pub(super) lane_gen: u64,
    pub(super) _dir: Option<WorkDir>,
}

/// How much of the model's context a thread uses (S13), from Codex's `thread/tokenUsage/updated`
/// (probed on Codex 0.169.0, see PR #97). `used` is `tokenUsage.last.totalTokens`: the tokens of
/// the latest model call, which is the context the next call starts from. `tokenUsage.total` is a running sum over
/// every call of the thread and says nothing about the window. `window` is `modelContextWindow` of the same
/// notification (`config/read` has none in 0.169.0); `None` when Codex sends no positive number: the screen then
/// shows nothing, and this never guesses a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ContextUse {
    pub used: u64,
    pub window: Option<u64>,
}

impl ContextUse {
    /// The numbers of one `thread/tokenUsage/updated` notification; `None` for any other message, or when
    /// `last.totalTokens` is not a count. [`Conversation::run_full`] passes on only this turn's messages (the lane
    /// drops another turn's by its `turnId`), so a report is always the running turn's own.
    pub(crate) fn read(msg: &Value) -> Option<Self> {
        if msg["method"] != "thread/tokenUsage/updated" {
            return None;
        }
        let usage = &msg["params"]["tokenUsage"];
        let used = usage["last"]["totalTokens"].as_u64()?;
        let window = usage["modelContextWindow"].as_u64().filter(|w| *w > 0);
        Some(Self { used, window })
    }
}

impl Conversation {
    /// Starts Codex with the safe settings (see the module docs) and opens one thread.
    pub fn start(program: &str, timeout: Duration) -> Result<Self, CodexError> {
        Self::start_cancellable(program, timeout, &StartHandle::default())
    }

    /// [`Conversation::start`] that another thread can cancel with [`StartHandle::cancel`]: the process it
    /// started is killed and reaped at once, and this returns [`CodexError::Closed`].
    pub fn start_cancellable(program: &str, timeout: Duration, handle: &StartHandle) -> Result<Self, CodexError> {
        Self::start_watched(program, timeout, handle).map_err(|e| if handle.cancelled() { CodexError::Closed } else { e })
    }

    pub(super) fn start_watched(program: &str, timeout: Duration, handle: &StartHandle) -> Result<Self, CodexError> {
        let deadline = Instant::now() + timeout;
        let dir = WorkDir::new()?;
        let proc = Arc::new(Proc::open(program, &dir.0, deadline, handle)?);
        proc.check_account(deadline)?; // standalone callers receive startup errors directly
        let mut chat = Self::new_thread(&proc, &dir.0, true, deadline, Arc::default(), "", None)?;
        chat._dir = Some(dir);
        Ok(chat)
    }

    /// `thread/start` in `cwd` with the safe settings; the effective settings Codex reports are checked.
    /// `notes`: the owner's saved notes for this chat (S11, [`crate::memory::section`]; empty for none)
    /// S28: `memory`: the chat has the three memory tools (declared with the thread), and is told their index in place of `notes` and the suggestion line
    pub(super) fn new_thread(proc: &Arc<Proc>, cwd: &Path, ephemeral: bool, deadline: Instant, turns: Arc<Turns>, notes: &str, memory: Option<&MemoryLink>) -> Result<Self, CodexError> {
        let index = memory.map(|m| m.index_text(None, turns.who_cell().get()));
        let (bot, rules_unread) = turns.who_cell().instructions();
        let told = crate::memory::after_bot(&bot, index.as_deref().unwrap_or(notes)); // S33
        let mut params = thread_start_params(cwd, ephemeral, &told, memory.is_some());
        if memory.is_some_and(|m| m.rules_on()) {
            params["dynamicTools"] = crate::memory::tools::dynamic_tools(true).into(); // S36
        }
        let started = proc.request("thread/start", params, deadline).map_err(|e| proc.open_error(e, deadline))?;
        check_effective(&started, cwd)?;
        let thread_id = started["thread"]["id"].as_str().ok_or(CodexError::Protocol("thread/start without thread.id"))?.to_owned();
        turns.set_thread_model(&started);
        turns.set_rules_unread(rules_unread); // S36
        // a new chat has no record yet: its own index says whether it starts tainted
        let host = memory.map(|m| m.host(&thread_id, None, None, turns.who_cell()));
        turns.set_memory(host.clone());
        let lane = proc.lane_with(&thread_id, host)?;
        Ok(Self::on(proc, thread_id, lane, !ephemeral, turns))
    }

    /// The conversation of `thread_id` on `proc`; it becomes the one of `turns` that may run turns
    pub(crate) fn on(proc: &Arc<Proc>, thread_id: String, lane: Lane, shared: bool, turns: Arc<Turns>) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let serial = SERIAL.fetch_add(1, SeqCst) + 1;
        turns.state.lock().unwrap().open = serial;
        Self { lane_gen: lane.generation, shared, lane: std::sync::Mutex::new(lane), proc: proc.clone(), thread_id, turns, serial, _dir: None }
    }

    /// Keeps `dir` (the process's private folder) until this conversation is dropped (S10 folder chats)
    pub(crate) fn with_dir(mut self, dir: WorkDir) -> Self {
        self._dir = Some(dir);
        self
    }

    /// Codex's id of this thread
    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    /// The process id of this conversation's app-server (S10 tests look for its commands)
    #[cfg(test)]
    pub(crate) fn process_id(&self) -> u32 {
        self.proc.pid()
    }

    /// The command groups Stop would end now (S10 tests)
    #[cfg(test)]
    pub(crate) fn command_groups(&self) -> Vec<libc::pid_t> {
        self.proc.command_groups()
    }

    /// One metadata request on this conversation's app-server.
    pub(crate) fn request(&self, method: &'static str, params: Value) -> Result<Value, CodexError> {
        self.proc.request(method, params, Instant::now() + Duration::from_secs(10))
    }

    /// S14: the model and effort this thread really runs on (`thread/read`, metadata only). `None` when Codex has none
    /// to tell (a chat before its first turn, or one that is not saved yet) or the request fails: the screen shows
    /// nothing then, never a guess.
    pub fn in_use(&self, timeout: Duration) -> Option<crate::codex::models::InUse> {
        let deadline = Instant::now() + timeout;
        let result = self.proc.request("thread/read", json!({ "threadId": self.thread_id, "includeTurns": false }), deadline).ok()?;
        crate::codex::models::InUse::read(&result)
    }

    /// The MCP servers this chat's Codex can use: names and status only (S10 rule 5: no URLs, tools or errors reach
    /// the screen). A server the owner turned off isn't in the chat, so it isn't listed.
    pub fn mcp_servers(&self, timeout: Duration) -> Result<Vec<McpServer>, CodexError> {
        let deadline = Instant::now() + timeout;
        let mut servers = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MCP_PAGES {
            let page = self.proc.request("mcpServerStatus/list", mcp_list_params(&self.thread_id, cursor.as_deref()), deadline)?;
            servers.extend(page["data"].as_array().into_iter().flatten().filter_map(McpServer::read));
            cursor = page["nextCursor"].as_str().filter(|c| !c.is_empty()).map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(servers)
    }

    /// The chat's turn
    pub fn turns(&self) -> &Arc<Turns> {
        &self.turns
    }

    /// True while a turn has begun and not ended
    pub fn running(&self) -> bool {
        self.turns.state.lock().unwrap().running != 0
    }

    /// False once this conversation was closed or its process has gone
    pub fn alive(&self) -> bool {
        self.turns.state.lock().unwrap().open == self.serial && self.proc.alive()
    }

    /// Sends one message in this thread; `on_piece` gets the answer as it streams in, and the full answer
    /// (the turn's last agent message) is returned at the end.
    pub fn send(&self, text: &str, timeout: Duration, on_piece: impl FnMut(&Piece)) -> Result<String, CodexError> {
        self.send_turn(0, text, timeout, on_piece).map(|mut parts| parts.pop().unwrap_or_default())
    }

    /// [`Conversation::send`] that returns every agent message of the turn, in order (a steer starts a new one).
    /// `label` is the caller's number for this turn; [`Conversation::steer`] returns it.
    pub fn send_turn(&self, label: u64, text: &str, timeout: Duration, on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        if !self.alive() {
            return Err(CodexError::Closed);
        }
        let turn = self.turns.begin(label, timeout)?;
        self.run(&turn, text, on_piece)
    }

    /// Runs the turn that has begun (`turn`, from this chat's [`Turns::begin`]): starting → running → idle.
    pub fn run(&self, turn: &TurnGuard, text: &str, on_piece: impl FnMut(&Piece)) -> Result<Vec<String>, CodexError> {
        self.run_with(turn, text, on_piece, |_| {})
    }

    /// [`Conversation::run`] that also passes the turn's activity on (S10 folder chats): `item/started` and
    /// `item/completed` of commands, file changes, web searches and MCP tool calls, command output deltas and
    /// `turn/diff/updated`, each as Codex sent it (`crate::workspace::Activity` reads them). Every request is declined.
    pub fn run_with(&self, turn: &TurnGuard, text: &str, on_piece: impl FnMut(&Piece), on_activity: impl FnMut(&Value)) -> Result<Vec<String>, CodexError> {
        self.run_full(turn, text, on_piece, on_activity, |req, _| self.decline_request(req))
    }

    /// [`Conversation::run_with`] where `on_request` gets each forwarded server request (S10 approvals, see
    /// `forwarded`) and whether it is this turn's; it must answer every one, now or later ([`Conversation::replier`]).
    pub fn run_full(
        &self,
        turn: &TurnGuard,
        text: &str,
        mut on_piece: impl FnMut(&Piece),
        on_activity: impl FnMut(&Value),
        mut on_request: impl FnMut(&Value, bool),
    ) -> Result<Vec<String>, CodexError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        // S28: a call of a memory tool is answered here, in Rust (G1-G7); every other request goes on as before
        let on_activity = std::cell::RefCell::new(on_activity);
        let mut on_request = |req: &Value, this_turn: bool| {
            if !self.memory_call(req, this_turn, &mut |row| (on_activity.borrow_mut())(row)) {
                on_request(req, this_turn);
            }
        };
        if let Some(host) = self.turns.memory() {
            host.chat().new_turn(); // the three saves a turn start again
        }
        self.drive(turn, |lane, until| {
            // read now, after any resume and outside the lock (the source takes the chat's own locks)
            let source = self.turns.state.lock().unwrap().pick.clone();
            let pick = source.and_then(|read| read());
            // S18 L2: the notes block goes into the thread first, as a developer item. A Codex that refuses it still runs
            // the turn, just without the notes, and the chat does not count them as sent. Once Codex has taken it, the
            // thread holds it whatever becomes of the turn, so the chat counts it as sent then.
            let source = self.turns.state.lock().unwrap().notes.clone(); // the lock is let go before the block is built
            let notes = source.and_then(|read| read());
            if let Some(n) = notes {
                // S28: a note is outside content for the chat; marked before it goes out (its id is in the record already)
                if let Some(host) = self.turns.memory() {
                    host.chat().outside_content();
                }
                if self.proc.request_until("thread/inject_items", inject_items_params(&self.thread_id, &n.text), until).is_ok() {
                    (n.taken)();
                }
            }
            let started = self.proc.request_until("turn/start", turn_start_params(&self.thread_id, text, pick.as_ref()), until)?;
            let turn_id = started["turn"]["id"].as_str().ok_or(CodexError::Protocol("turn/start without turn.id"))?.to_owned();
            let mut t = self.turns.state.lock().unwrap();
            t.id = Some(turn_id.clone());
            t.saved = true; // Codex saves a thread from its first turn on
            if t.stop_asked {
                self.interrupt(&turn_id); // stop came while turn/start was on its way
            }
            drop(t);
            self.turns.changed.notify_all(); // a steer may be waiting for the id
            let mut shown = |client_id: &str, after: usize| {
                let mut state = self.turns.state.lock().unwrap();
                state.shown.insert(client_id.to_owned(), after);
                if let Some(text) = state.steering.remove(client_id) {
                    self.turns.who_cell().keep_typed(client_id, &text); // S36
                }
                drop(state);
                self.turns.changed.notify_all();
            };
            lane.answer(&turn_id, until, &mut on_piece, &mut shown, &mut |msg| (on_activity.borrow_mut())(msg), &mut on_request)
        })
    }

    /// S19: asks Codex to compact this chat's context (`thread/compact/start`) as the turn `turn` and waits until that
    /// turn ends; `on_msg` gets each message of that turn. Refused with [`CodexError::Rpc`] when Codex
    /// will not (a turn is running there, or the chat is empty); [`CodexError::Busy`] comes from [`Turns::begin`] when
    /// a turn of this chat runs. Codex 0.169.0's events for this request are read from its schema and source, not seen
    /// on a real run (docs/probes/S19-compaction.md): a Codex that never ends the turn ends it here by the deadline, one that starts none ends it
    /// with [`CodexError::CompactionNotStarted`] after `COMPACT_START_WAIT`, and the shared process is left running.
    pub fn compact(&self, turn: &TurnGuard, mut on_msg: impl FnMut(&Value)) -> Result<(), CodexError> {
        self.drive(turn, |lane, until| {
            self.proc.request_until("thread/compact/start", json!({ "threadId": self.thread_id }), until)?;
            let mut known = |id: &str| {
                let mut t = self.turns.state.lock().unwrap();
                t.id = Some(id.to_owned());
                if t.stop_asked {
                    self.interrupt(id); // a Stop that came while the request was on its way
                }
                drop(t);
                self.turns.changed.notify_all();
            };
            lane.compaction(until, &mut known, &mut on_msg, &mut |req, _| self.decline_request(req))
        })
    }

    /// The turn that has begun (`turn`), through the checks, the route and the end every turn shares: `work` sends it
    /// to Codex and reads the lane until Codex says it ended. An end that Codex did not confirm is handled here.
    fn drive<R>(&self, turn: &TurnGuard, work: impl FnOnce(&mut Lane, &dyn Fn() -> Option<Instant>) -> Result<R, CodexError>) -> Result<R, CodexError> {
        debug_assert!(Arc::ptr_eq(&turn.turns, &self.turns));
        self.proc.check_account_until(|| {
            let state = self.turns.state.lock().unwrap();
            if state.open != self.serial { return Err(CodexError::Closed); }
            if state.stop_asked { return Err(CodexError::NotSent); }
            state.deadline.ok_or(CodexError::Timeout)
        })?;
        let mut lane = self.lane.lock().map_err(|_| CodexError::Closed)?;
        // starting → running, or never sent: the one check, under the lock a Stop and a release take
        {
            let mut t = self.turns.state.lock().unwrap();
            if t.running != turn.number || t.ending || t.deadline.is_none_or(|d| Instant::now() >= d) {
                t.ending = true;
                return Err(CodexError::Timeout); // the deadline passed while the chat was being opened: nothing sent
            }
            if t.stop_asked {
                return Err(CodexError::NotSent); // stopped before anything went to Codex
            }
            if t.open != self.serial || !self.proc.alive() {
                return Err(CodexError::Closed);
            }
            t.sent = true;
            t.route = Some((self.proc.clone(), self.thread_id.clone()));
        }
        // whatever an earlier turn left in the lane is not this turn's: its requests are declined (Security #75)
        while let Ok(old) = lane.lines.try_recv() {
            if old.get("id").is_some() && old.get("method").is_some() {
                self.decline_request(&old);
            }
        }
        let until = || self.turns.until();
        let result = work(&mut lane, &until);
        let (turn_id, stop_asked, owner_closed) = {
            let t = self.turns.state.lock().unwrap();
            (t.id.clone(), t.stop_asked, t.open != self.serial)
        };
        // Is the turn known to be over? If not, Codex may still be working on it.
        let over = match (&result, &turn_id) {
            (Ok(_) | Err(CodexError::Stopped | CodexError::TurnFailed { .. } | CodexError::Rpc { .. } | CodexError::CompactionNotStarted), _) => true,
            (Err(CodexError::Protocol(_)), Some(_)) => true, // the turn finished, without an answer
            // the turn's own timeout (no Stop): interrupt it and give Codex a moment to confirm
            (Err(CodexError::Timeout), Some(turn_id)) if !stop_asked => {
                self.interrupt(turn_id);
                lane.ended(turn_id, Instant::now() + STOP_GRACE, &mut |req, _| self.decline_request(req))
            }
            _ => false, // no turn id yet, a Stop that was not confirmed in time, or the process failed
        };
        if over {
            return match result {
                Err(_) if owner_closed => Err(CodexError::Closed),
                other => other,
            };
        }
        if !self.shared {
            self.close();
            return match result {
                Err(_) if owner_closed || stop_asked => Err(CodexError::Closed), // S4: a Stop not confirmed in 1 s closes
                other => other,
            };
        }
        // A hub's turn that never confirmed its end: the process is shared, so one turn cannot be ended on its own.
        // It is taken as hung and stopped: every chat, this one too, sees "Codex dies", and the hub starts again on
        // the next use.
        self.turns.state.lock().unwrap().open = 0;
        self.proc.kill();
        self.turns.changed.notify_all();
        Err(if owner_closed { CodexError::Closed } else { CodexError::ProcessDied })
    }


    /// Ends the running turn soon (its `send` returns [`CodexError::Stopped`] once Codex confirms it, or
    /// [`CodexError::NotSent`] at once when `turn/start` has not gone out yet); the conversation stays usable. If Codex does not confirm:
    /// - a private conversation closes its process after 1 s (that `send` returns [`CodexError::Closed`]);
    /// - a [`Hub`]'s chat keeps waiting (it is stopping: no new turn starts in it) until [`STOP_WAIT`] after the
    ///   Stop, also past the turn's own timeout; then the shared process is stopped and its `send` returns
    ///   [`CodexError::ProcessDied`], as every running chat's does. It is never reported stopped before Codex says so.
    ///
    /// Does nothing when no turn has begun.
    pub fn stop(&self) {
        let (wait, later_only) = if self.shared { (STOP_WAIT, true) } else { (STOP_GRACE, false) };
        let _ = self.turns.stop(None, wait, later_only);
    }

    /// Stop for a hub's chat, for its turn `label` (`None`: whichever runs): also while it has no conversation yet
    /// (it is being opened for this turn), and before the turn has begun (see [`Turns`])
    /// Returns the label of the turn it stopped now, if any (see `Turns::stop`).
    pub fn stop_chat(turns: &Turns, label: Option<u64>) -> Option<u64> {
        turns.stop(label, STOP_WAIT, true)
    }

    /// Ends this conversation now, even in the middle of a turn (that `send` returns [`CodexError::Closed`]):
    /// a private one stops its process; a [`Hub`]'s chat is cut off on its own ([`cut_off`]).
    pub fn close(&self) {
        {
            let mut t = self.turns.state.lock().unwrap();
            if t.open == self.serial {
                t.open = 0;
            }
        }
        cut_off(&self.proc, self.shared, &self.thread_id, self.lane_gen);
        self.turns.changed.notify_all();
    }

    /// Release (a hub's chat): idle → released, decided under the turn's lock: nothing when a turn has begun (also
    /// one still opening the chat). The route goes and Codex is told, both before the lock is let go, so a later
    /// begin and its resume come after the `thread/unsubscribe`. Returns whether it was released.
    pub fn release(&self) -> bool {
        let mut t = self.turns.state.lock().unwrap();
        if t.running != 0 || t.changing {
            return false;
        }
        if t.open == self.serial {
            t.open = 0;
        }
        cut_off(&self.proc, self.shared, &self.thread_id, self.lane_gen);
        drop(t);
        self.turns.changed.notify_all();
        true
    }

    /// Adds `text` to the running turn (Codex `turn/steer`) and returns that turn's label once Codex shows it in
    /// the turn. The turn goes on and its `send` still decides how it ends; a steer never ends it.
    /// Errors: [`CodexError::NotRunning`] when no turn runs, or the turn ended before the steer reached it (also
    /// when Codex accepted it but never showed it); [`CodexError::Stopping`] after [`Conversation::stop`];
    /// [`CodexError::Timeout`] when Codex did not answer in time (it may still add the steer later).
    pub fn steer(&self, turn_label: u64, text: &str, timeout: Duration) -> Result<Steered, CodexError> {
        let client_id = steer_client_id(); // comes back as the clientId of the turn's new userMessage item
        let steered = self.steer_as(&client_id, turn_label, text, timeout);
        if steered.is_err() {
            // S36: a refused or timed-out message goes back to the owner: it was not sent, even if Codex shows it later
            let mut turn = self.turns.state.lock().unwrap();
            turn.steering.remove(&client_id);
            self.turns.who_cell().drop_typed(&client_id);
        }
        steered
    }

    fn steer_as(&self, client_id: &str, turn_label: u64, text: &str, timeout: Duration) -> Result<Steered, CodexError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(CodexError::TextTooLong);
        }
        let deadline = Instant::now() + timeout;
        let id_deadline = (Instant::now() + STEER_ID_WAIT).min(deadline);
        let mut turn = self.turns.state.lock().unwrap();
        let number = turn.running;
        let turn_id = loop {
            if turn.open != self.serial {
                return Err(CodexError::Closed);
            }
            // the caller names the turn it means: a steer never joins a later turn (a worker that started late)
            if number == 0 || turn.running != number || turn.label != turn_label {
                return Err(CodexError::NotRunning);
            }
            if turn.stop_asked {
                return Err(CodexError::Stopping);
            }
            if let Some(id) = &turn.id {
                break id.clone();
            }
            // turn/start is still on its way: Codex needs the turn id to take a steer
            let left = id_deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
            turn = self.turns.changed.wait_timeout(turn, left).unwrap().0;
        };
        let label = turn.label;
        let id = self.proc.next_id();
        let msg = json!({ "id": id, "method": "turn/steer", "params": turn_steer_params(&self.thread_id, &turn_id, text, client_id) });
        let Some(reply) = self.proc.register(id) else { return Err(CodexError::ProcessDied) };
        if self.proc.send(&msg).is_err() {
            self.proc.unregister(id);
            return Err(CodexError::ProcessDied);
        }
        turn.steering.insert(client_id.to_owned(), text.to_owned()); // before the lock lets `shown` run
        drop(turn);
        let reply = match reply.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(reply) => reply,
            Err(RecvTimeoutError::Timeout) => {
                self.proc.unregister(id);
                return Err(CodexError::Timeout);
            }
            // the reader thread ended: the process is gone
            Err(RecvTimeoutError::Disconnected) => {
                return Err(if self.turns.state.lock().unwrap().open != self.serial { CodexError::Closed } else { CodexError::ProcessDied });
            }
        };
        if let Some(err) = reply.get("error") {
            // -32600 is how 0.169.0 says "no active turn" or "another turn is active": the steer missed this turn.
            // The message text is never read (it can change, and it is Codex text).
            return Err(match err["code"].as_i64() {
                Some(-32600) => CodexError::NotRunning,
                code => CodexError::Rpc { method: "turn/steer", code: code.unwrap_or(0) },
            });
        }
        if reply["result"]["turnId"] != turn_id.as_str() {
            return Err(CodexError::Protocol("turn/steer answered for another turn"));
        }
        let mut turn = self.turns.state.lock().unwrap();
        loop {
            if let Some(&after) = turn.shown.get(client_id) {
                return Ok(Steered { turn: label, after });
            }
            if turn.open != self.serial {
                return Err(CodexError::Closed);
            }
            if turn.running != number {
                return Err(CodexError::NotRunning); // ended before Codex showed the steer: it was not used
            }
            let left = deadline.checked_duration_since(Instant::now()).ok_or(CodexError::Timeout)?;
            turn = self.turns.changed.wait_timeout(turn, left).unwrap().0;
        }
    }

    pub(super) fn interrupt(&self, turn_id: &str) {
        interrupt_on(&self.proc, &self.thread_id, turn_id);
    }

    /// S28: answers `req` when it is an `item/tool/call` (true): the reply of [`MemoryHost::answer`], or a JSON-RPC error for a chat with no memory
    /// tools and for any call that fails G1-G3 or G7 (the model sees only "dynamic tool request failed"). False for any other request.
    fn memory_call(&self, req: &Value, this_turn: bool, on_activity: &mut dyn FnMut(&Value)) -> bool {
        if req["method"] != "item/tool/call" {
            return false;
        }
        let host = self.turns.memory();
        let result = host.as_ref().and_then(|host| host.answer(&self.turns, &self.thread_id, this_turn && self.alive(), &req["params"]));
        // the chat line goes to the screen first, then the result goes back to the model (Security 1f)
        for row in host.iter().flat_map(|host| host.take_rows()) {
            on_activity(&row);
        }
        match result {
            Some(result) => drop(self.proc.send(&json!({ "id": req["id"], "result": result }))),
            None => self.decline_request(req),
        }
        true
    }

    /// Answers a server request with no (see [`decline`])
    pub fn decline_request(&self, req: &Value) {
        let reply = match decline(req["method"].as_str().unwrap_or("")) {
            Ok(result) => json!({ "id": req["id"], "result": result }),
            Err(why) => json!({ "id": req["id"], "error": { "code": -32000, "message": why } }),
        };
        let _ = self.proc.send(&reply);
    }

    /// Answers server requests of this conversation's process later, from any thread (S10 approvals)
    pub fn replier(&self) -> Replier {
        Replier(Answerer::Proc(self.proc.clone()))
    }
}
