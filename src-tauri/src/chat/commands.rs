//! The Tauri commands the screen calls (`chat_*`, `models_list`, `memory_suggestion_*`) and the event emitters they use.

use super::*;
use crate::bots::Rule;

pub(super) enum ChatCommand {
    Rename(String),
    Archive,
    Unarchive,
    Delete { archived: bool },
}

impl ChatCommand {
    pub(super) fn archived(&self) -> bool {
        matches!(self, Self::Unarchive | Self::Delete { archived: true })
    }

    pub(super) fn rpc(&self, thread: &str) -> (&'static str, Value) {
        let key = json!({ "threadId": thread });
        match self {
            Self::Rename(name) => ("thread/name/set", json!({ "threadId": thread, "name": name })),
            Self::Archive => ("thread/archive", key),
            Self::Unarchive => ("thread/unarchive", key),
            Self::Delete { .. } => ("thread/delete", key),
        }
    }
}

#[tauri::command]
pub async fn memory_suggestion_save(state: State<'_, Arc<Chats>>, chat: String, suggestion_id: String, text: Option<String>) -> Result<Note, ErrorPayload> {
    let chats = chats(&state);
    work(move || chats.save_suggestion(&chat, &suggestion_id, text.as_deref())).await
}

#[tauri::command]
pub fn memory_suggestion_dismiss(state: State<'_, Arc<Chats>>, chat: String, suggestion_id: String) -> Result<(), ErrorPayload> {
    chats(&state).dismiss_suggestion(&chat, &suggestion_id)
}

/// S36: a change of the rules in settings, off the main thread
async fn rules_work<T: Send + 'static>(state: State<'_, Arc<Chats>>, f: impl FnOnce(&crate::bots::Bots) -> Result<T, crate::bots::BotsError> + Send + 'static) -> Result<T, ErrorPayload> {
    let bots = chats(&state).bots().ok_or_else(crate::bots::unavailable)?;
    work(move || f(&bots).map_err(|e| crate::bots::payload(&e))).await
}

/// S36: shows `bots/rules.json` in Finder, for a file that can't be read. Nothing from the page goes in, no path goes back,
/// and nothing is opened; the page has no opener permission for this.
#[tauri::command]
pub async fn rule_reveal(state: State<'_, Arc<Chats>>) -> Result<(), ErrorPayload> {
    rules_work(state, |b| tauri_plugin_opener::reveal_item_in_dir(b.rules_shown()).map_err(|_| crate::bots::BotsError::Rule("rule_not_shown", "Finder could not show the rules file"))).await
}

/// S36: the rules of `bot` (`default` too), oldest first
#[tauri::command]
pub async fn rule_list(state: State<'_, Arc<Chats>>, bot: String) -> Result<Vec<Rule>, ErrorPayload> {
    rules_work(state, move |b| b.rules(&bot)).await
}

/// S36: a rule typed in settings. `at`: its place, for Undo of a delete (a new id: none is used twice)
#[tauri::command]
pub async fn rule_create(state: State<'_, Arc<Chats>>, bot: String, text: String, at: Option<usize>) -> Result<Rule, ErrorPayload> {
    rules_work(state, move |b| b.new_rule(&bot, &text, at.unwrap_or(usize::MAX))).await
}

#[tauri::command]
pub async fn rule_update(state: State<'_, Arc<Chats>>, bot: String, id: String, text: String) -> Result<(), ErrorPayload> {
    rules_work(state, move |b| b.edit_rule(&bot, &id, &text)).await
}

#[tauri::command]
pub async fn rule_delete(state: State<'_, Arc<Chats>>, bot: String, id: String) -> Result<(), ErrorPayload> {
    rules_work(state, move |b| b.delete_rule(&bot, &id)).await
}

/// S36: Save on a rule card (`text`: the owner's edit); "Don't add" is `memory_suggestion_dismiss`
#[tauri::command]
pub async fn rule_card_accept(state: State<'_, Arc<Chats>>, chat: String, suggestion_id: String, text: Option<String>) -> Result<Rule, ErrorPayload> {
    let chats = chats(&state);
    work(move || chats.accept_rule(&chat, &suggestion_id, text.as_deref(), false)).await
}

/// S36: Replace on a card that names an old rule; "Keep both" is `rule_card_accept`, "Keep old" `memory_suggestion_dismiss`
#[tauri::command]
pub async fn rule_card_replace(state: State<'_, Arc<Chats>>, chat: String, suggestion_id: String, text: Option<String>) -> Result<Rule, ErrorPayload> {
    let chats = chats(&state);
    work(move || chats.accept_rule(&chat, &suggestion_id, text.as_deref(), true)).await
}

/// S36: Undo on the chat line of an added rule: it goes only while it still reads `text`. After a replace, `old` is the
/// text of the rule that comes back.
#[tauri::command]
pub async fn rule_undo(state: State<'_, Arc<Chats>>, chat: String, id: String, text: String, old: Option<String>) -> Result<(), ErrorPayload> {
    let chats = chats(&state);
    work(move || chats.undo_rule(&chat, &id, &text, old.as_deref())).await
}

/// Runs blocking work on a worker thread
pub(super) async fn work<T: Send + 'static>(f: impl FnOnce() -> Result<T, ErrorPayload> + Send + 'static) -> Result<T, ErrorPayload> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| worker_failed())?
}

pub(super) fn chats(state: &State<'_, Arc<Chats>>) -> Arc<Chats> {
    state.inner().clone()
}

/// Emits a card that closed without an answer (`chat://approval-closed`)
pub(super) fn closed_emitter<R: Runtime>(app: &AppHandle<R>) -> impl Fn(ClosedPayload) + Send + Sync + 'static {
    let app = app.clone();
    move |payload| drop(app.emit(APPROVAL_CLOSED, payload))
}

/// A new chat. S33 B1: `bot` is the one place a caller names a bot. Rust checks it is `default` or in `bots.json` (an
/// unknown id is refused, never turned into Default) before the chat is made, and writes `assign.json` before the id
/// reaches the screen, so the chat cannot send before it is tied. `default`, or no `bot`, writes nothing (G1). A chat
/// made to `replace` one is its bot's (I14). `no_folder`: the owner chose no folder, so the bot's own is not used.
#[tauri::command]
pub async fn chat_new<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, folder: Option<String>, last: Option<bool>, engine: Option<String>, model: Option<String>, retry_sign_in: Option<bool>, replace: Option<String>, bot: Option<String>, no_folder: Option<bool>, own_folder: Option<bool>) -> Result<NewChat, ErrorPayload> {
    let bot = match replace.clone() {
        Some(old) => {
            let c = chats(&state);
            // L1: strict read. A refused `assign.json` is `bot_unsafe`, never "Default", so the new chat keeps no wrong owner
            let owner = work(move || match c.bots() {
                Some(b) => b.assignments().map(|mut all| all.remove(&old)).map_err(|e| crate::bots::payload(&e)),
                None => Ok(None),
            })
            .await?;
            replaced_bot(owner, bot)?
        }
        None => bot,
    };
    let Some(bot) = bot.filter(|b| b != crate::bots::DEFAULT_ID) else {
        if own_folder == Some(true) {
            return default_chat(app, state, engine, model, retry_sign_in, replace).await;
        }
        return chat_made(app, state, folder, last, engine, model, retry_sign_in, replace, None).await;
    };
    let chats = chats(&state);
    let (c, id) = (chats.clone(), bot.clone());
    let own = work(move || {
        let bots = c.bots().ok_or_else(crate::bots::unavailable)?;
        bots.check_new(&id).and_then(|()| bots.find(&id)).map_err(|e| crate::bots::payload(&e))
    })
    .await?;
    // S33: the bot's defaults, only for what the owner did not choose; a replaced chat keeps the choice that replaces it
    let fresh = replace.is_none();
    let engine = engine.or_else(|| own.engine.clone().filter(|_| fresh));
    let claude = engine.as_deref() == Some("claude");
    // its model and thinking level belong to its engine (Codex when it names none)
    let same = fresh && claude == (own.engine.as_deref() == Some("claude"));
    let own_model = own.model.clone().filter(|m| same && (!claude || crate::engine::claude::protocol::MODELS.contains(&m.as_str())));
    let own_effort = own.effort.clone().filter(|_| same && model.is_none()); // a model the owner names drops the bot's level
    // a Claude chat must name its model: Sonnet when neither the owner nor the bot does
    let model = model.or_else(|| own_model.clone()).or_else(|| (claude && fresh).then(|| crate::engine::claude::protocol::DEFAULT_MODEL.to_owned()));
    // F1: the owner's folder, else the bot's project folder, else (S35) the bot's own, made now (same guard; refused or held
    // elsewhere: none, and why). A bot chat never takes `last`, which is the newest folder of any chat
    // (`own_folder`: the empty chat that is replaced by another engine's had the bot's own, and asks for it again)
    let wants = (fresh || own_folder == Some(true)) && folder.is_none() && no_folder != Some(true);
    let mut theirs = own.folder.clone().filter(|_| wants);
    let project = theirs.is_some();
    let mut skipped = None;
    if wants && !project {
        let (c, id) = (chats.clone(), bot.clone());
        match work(move || c.bots().ok_or_else(crate::bots::unavailable)?.home_folder(&id)).await {
            Ok(home) => theirs = home,
            Err(why) if why.kind == "bot_folder" => skipped = Some(why),
            Err(e) => return Err(e),
        }
    }
    let from_bot = theirs.is_some();
    let made = chat_made(app.clone(), state.clone(), folder.or(theirs), None, engine.clone(), model.clone(), retry_sign_in, replace.clone(), Some(bot.clone())).await;
    let mut made = match made {
        Err(why) if from_bot && matches!(why.kind, "folder_refused" | "folder_in_use") => {
            // the screen has words for a project folder's own refusal; for the bot's own folder the reason is one of five
            let why = if project { why } else { own_reason(why) };
            NewChat { folder_skipped: Some(why), ..chat_made(app, state, None, None, engine, model.clone(), retry_sign_in, replace, None).await? }
        }
        made => made?,
    };
    made.folder_skipped = made.folder_skipped.or(skipped);
    let (c, id, of) = (chats.clone(), made.chat.clone(), bot.clone());
    let bound = work(move || {
        let bots = c.bots().ok_or_else(crate::bots::unavailable)?;
        bots.bind(&id, &of).map_err(|e| crate::bots::payload(&e))?;
        Ok(bots.homes().ok().and_then(|mut all| all.remove(&of)))
    })
    .await;
    match bound {
        // S35: the screen is told when the folder is the bot's own
        Ok(home) => made.own_folder = made.folder.is_some() && made.folder == home,
        Err(e) => {
            // never a chat left as Default: the new chat is let go, and its id is never returned. When its index row cannot be removed
            // (I4), that is said: the chat stays in the list and the owner can delete it. It has no bot then (a plain chat), except
            // when `assign.json` was written and `mcp.json` was not: that one is the bot's chat with no server (I27).
            let id = made.chat;
            let gone = work(move || Ok(chats.discard_new(&id))).await.unwrap_or(false);
            return Err(if gone { e } else { crate::bots::payload_chat_left() });
        }
    }
    // S33: the new chat was told its notes before its bot was known: it is told again, with the bot's own memories, before its first message
    chats.told_again(&made.chat);
    chats.bot_pick(&made.chat, own_model.filter(|m| model.as_ref() == Some(m)).as_deref(), own_effort.as_deref());
    Ok(made)
}

/// The screen has words for a project folder's own refusal; for a bot's own folder the reason is one of five, or (I104)
/// a refusal for a name, which keeps its own
fn own_reason(why: ErrorPayload) -> ErrorPayload {
    match (why.kind, why.why) {
        (_, Some("private_name" | "pattern_name")) => why,
        ("folder_in_use", _) => crate::bots::no_home("in_use", None),
        ("folder_refused", _) => crate::bots::no_home("make", None),
        _ => why,
    }
}

/// S35: Default's first send. Its own folder is made now and the chat works in it; else there is no chat, the reason
/// comes back and the message stays in the box.
async fn default_chat<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, engine: Option<String>, model: Option<String>, retry_sign_in: Option<bool>, replace: Option<String>) -> Result<NewChat, ErrorPayload> {
    let c = chats(&state);
    let home = work(move || c.bots().ok_or_else(crate::bots::unavailable)?.home_folder(crate::bots::DEFAULT_ID)).await?;
    let Some(home) = home else { return Err(crate::bots::no_home("make", None)) };
    let made = chat_made(app, state, Some(home), None, engine, model, retry_sign_in, replace, None).await;
    made.map(|made| NewChat { own_folder: true, ..made }).map_err(own_reason)
}

/// `default_folder`'s answer: the folder once it is made, and why this engine will not get it
#[derive(serde::Serialize)]
pub struct DefaultFolder {
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped: Option<ErrorPayload>,
}

/// S35: what a Default chat with no message yet may say about its own folder; `null`: Default has none here. Asking makes
/// and starts nothing.
#[tauri::command]
pub async fn default_folder(state: State<'_, Arc<Chats>>, engine: Option<String>) -> Result<Option<DefaultFolder>, ErrorPayload> {
    let chats = chats(&state);
    let engine = if engine.as_deref() == Some("claude") { EngineId::Claude } else { EngineId::Codex };
    work(move || {
        let Some(bots) = chats.bots().filter(|_| chats.workspace().is_ok()) else { return Ok(None) };
        Ok(bots.default_home().map(|home| match home {
            Err(why) => DefaultFolder { path: None, skipped: Some(why) },
            Ok(path) => {
                let held = path.as_deref().is_some_and(|p| chats.folder_provider(Path::new(p)).ok().flatten().is_some_and(|by| by != engine));
                DefaultFolder { skipped: held.then(|| crate::bots::no_home("in_use", None)), path }
            }
        }))
    })
    .await
}

async fn chat_made<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, folder: Option<String>, last: Option<bool>, engine: Option<String>, model: Option<String>, retry_sign_in: Option<bool>, replace: Option<String>, bot: Option<String>) -> Result<NewChat, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || {
        // S16: an empty Claude chat goes back to Codex, or to another Claude model (a text chat in the same pane)
        if let Some(old) = replace.as_deref() {
            // S17: the empty chat becomes a Claude chat in a folder (the folder is checked and the old chat let go there)
            // S35: also an empty Codex folder chat whose bot's folder Claude cannot have: a Claude chat without one
            if last.is_none() && engine.as_deref() == Some("claude") && (folder.is_some() || chats.is_folder_chat(old)) {
                return chats.replace_empty_with_claude(old, folder.as_deref().map(Path::new), since, model.as_deref(), closed_emitter(&app));
            }
            if folder.is_some() || last == Some(true) || engine.as_deref().is_some_and(|e| e != "codex" && e != "claude") {
                return Err(claude::error("claude_text_only", "Only a text chat can replace an empty Claude chat"));
            }
            return chats.replace_empty_claude(old, since, engine.as_deref() == Some("claude"), model.as_deref());
        }
        match engine.as_deref() {
            Some("claude") => {
                if last == Some(true) {
                    return Err(claude::error("claude_text_only", "Claude does not take the last folder"));
                }
                return match folder {
                    Some(folder) => chats.new_claude_folder_chat(&PathBuf::from(folder), since, model.as_deref(), closed_emitter(&app)),
                    None => chats.new_claude_chat(since, model.as_deref()),
                };
            }
            None | Some("codex") => {}
            _ => return Err(claude::error("bad_model", "Unknown chat engine")),
        }
        // `last`: the folder of the newest folder chat, if it still passes rule 3; else a text-only chat (S10 default)
        let folder = folder.map(PathBuf::from).or_else(|| last.unwrap_or(false).then(|| chats.last_folder()).flatten());
        match folder {
            Some(folder) => {
                // I84: known before the first process starts. No id is no chat's: Default, or `NoBot` while a bot file is refused
                let who = bot.map_or_else(|| chats.bot_of(""), crate::bots::Who::Bot);
                chats.new_folder_chat(&folder, &who, since, closed_emitter(&app))
            }
            None => {
                if retry_sign_in == Some(true) { chats.retry_sign_in(since); }
                chats.new_chat(since)
            }
        }
    })
    .await
}

/// S18 L4: the open text chat `chat` goes on in Claude `model` from its next message. See [`Chats::switch_to_claude`].
#[tauri::command]
pub async fn chat_engine_switch<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, chat: String, engine: String, model: Option<String>) -> Result<Switched, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    if engine != "claude" {
        return Err(claude::error("bad_model", "A chat can only move to Claude"));
    }
    let done = work(move || chats.switch_to_claude(&chat, since, model.as_deref())).await?;
    if done.changed {
        drop(app.emit(ENGINE, &done));
    }
    Ok(done)
}

/// S18 L4 PR 3: what Claude was handed when `chat` moved to it (the owner's "Show what it got")
#[tauri::command]
pub async fn chat_handoff(state: State<'_, Arc<Chats>>, chat: String) -> Result<Handoff, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || chats.handoff_of(&chat, since)).await
}

/// What the model menu shows for `chat` before the owner taps (see [`SwitchOptions`])
#[tauri::command]
pub async fn chat_engine_options(state: State<'_, Arc<Chats>>, chat: String) -> Result<SwitchOptions, ErrorPayload> {
    let chats = chats(&state);
    work(move || Ok(chats.switch_options(&chat))).await
}

/// Resolves the startup sign-in check for this exact live session without opening or resuming a chat.
#[tauri::command]
pub async fn chat_check_account(state: State<'_, Arc<Chats>>, chat: String) -> Result<(), ErrorPayload> {
    let session = chats(&state).entry(&chat).and_then(|entry| entry.live()).ok_or_else(not_open)?;
    work(move || session.check_account(Instant::now() + DEFAULT_TIMEOUT).map_err(|e| ErrorPayload::from(&e))).await
}

#[tauri::command]
pub async fn chat_folders(state: State<'_, Arc<Chats>>, archived: Option<bool>) -> Result<FolderList, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || chats.screen_folders(since, archived == Some(true))).await
}

/// "Choose folder…" (S10, owner: tauri-plugin-dialog from Rust only): the native folder dialog, then rule 3 on the
/// pick before the screen gets it. `None`: cancelled. A refused folder fails `folder_refused` with its `why` and path.
#[tauri::command]
pub async fn chat_choose_folder<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>) -> Result<Option<String>, ErrorPayload> {
    use tauri_plugin_dialog::DialogExt;
    let chats = chats(&state);
    work(move || {
        let picked = app.dialog().file().blocking_pick_folder();
        // a pick that is not a local path (not on macOS) can't be checked
        let path = picked.map(|p| p.into_path().map_err(|_| ErrorPayload::from(&CodexError::FolderRefused(crate::workspace::folder::FolderRefusal::CannotCheck)))).transpose()?;
        chats.chosen_folder(path)
    })
    .await
}

/// The owner's answer to one card of folder chat `chat`'s turn `turn`, taken once
#[tauri::command]
pub fn chat_approve(state: State<'_, Arc<Chats>>, chat: String, turn: u64, nonce: String, decision: Decision) -> Result<Approved, ErrorPayload> {
    let chats = chats(&state);
    let entry = chats.entry(&chat).ok_or_else(not_open)?;
    let (Some(approvals), Some(ws)) = (entry.approvals(), chats.workspace.as_ref()) else { return Err(not_waiting()) };
    // what was really granted after the filter ran again (`granted` is null for a decline)
    approvals.answer_granted(&nonce, turn, decision, ws.guard()).map(|granted| Approved { granted }).ok_or_else(not_waiting)
}

#[tauri::command]
pub async fn chat_list(state: State<'_, Arc<Chats>>, cursor: Option<String>, archived: Option<bool>) -> Result<ChatPage, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || chats.screen_list(cursor.as_deref(), since, archived == Some(true))).await
}

pub(super) async fn manage(state: State<'_, Arc<Chats>>, chat: String, action: ChatCommand) -> Result<(), ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || chats.manage(&chat, since, action).map_err(|e| ErrorPayload::from(&e).in_chat(&chat))).await
}

#[tauri::command]
pub async fn chat_rename(state: State<'_, Arc<Chats>>, chat: String, name: String) -> Result<String, ErrorPayload> {
    let name = name.trim();
    if !crate::store::valid_title(name) {
        return Err(ErrorPayload::from(&CodexError::BadTitle).in_chat(&chat));
    }
    manage(state, chat, ChatCommand::Rename(name.to_owned())).await?;
    Ok(name.to_owned())
}

#[tauri::command]
pub async fn chat_archive(state: State<'_, Arc<Chats>>, chat: String) -> Result<(), ErrorPayload> {
    manage(state, chat, ChatCommand::Archive).await
}

#[tauri::command]
pub async fn chat_unarchive(state: State<'_, Arc<Chats>>, chat: String) -> Result<(), ErrorPayload> {
    manage(state, chat, ChatCommand::Unarchive).await
}

#[tauri::command]
pub async fn chat_delete(state: State<'_, Arc<Chats>>, chat: String, archived: Option<bool>) -> Result<(), ErrorPayload> {
    manage(state, chat, ChatCommand::Delete { archived: archived == Some(true) }).await
}

#[tauri::command]
pub async fn chat_open<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, chat: String, retry_sign_in: Option<bool>) -> Result<Opened, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || {
        if chats.is_folder_chat(&chat) { return chats.open_folder_with(&chat, since, retry_sign_in == Some(true), closed_emitter(&app)); }
        if retry_sign_in == Some(true) && !chats.is_claude_chat(&chat) {
            chats.retry_sign_in(since);
            // Codex never persisted an empty thread. Reuse the send path's stand-in and stable pane ID.
            if let Some(entry) = chats.entry(&chat) && !entry.turn.saved() {
                chats.conversation(&entry, since).map_err(|e| ErrorPayload::from(&e).in_chat(&chat))?;
            }
        }
        chats.open_with(&chat, since, closed_emitter(&app))
    }).await
}

/// S36: once a start: the chat was told nothing of its bot's rules, as `rules.json` can't be read
fn say_rules_unread<R: Runtime>(app: &AppHandle<R>, chat: &str, turns: &Turns) {
    if turns.take_rules_unread() {
        drop(app.emit(RULES_UNREAD, serde_json::json!({ "chat": chat })));
    }
}

#[tauri::command]
pub async fn chat_send<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, chat: String, text: String) -> Result<Answer, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    let entry = chats.entry(&chat).ok_or_else(|| not_open().in_chat(&chat))?;
    chats.refresh_empty(); // S32: before this chat's first message, so it is told the notes as they are now
    chats.serve(&entry.turn, &chats.bot_of(&chat)); // S33: the bot the memory tools of this message serve (from the chat's own record)
    let turn = entry.turns.fetch_add(1, Ordering::SeqCst) + 1;
    // reserved here, before the worker: a Stop that comes after this finds the turn (one before it is kept by number)
    let reserved = Chats::reserve(&entry, turn, &text);
    // S33 DL3: after the turn is reserved, so a delete that marked the bot either is seen here or finds this turn
    if let Some(refused) = chats.refused_deleting(&chat) {
        return Err(refused);
    }
    // S11: a Stop or release from here on drops this turn's suggestions. Taken here, before the turn starts (not when it ends):
    // a count read late would hide a Stop that came during the turn, and its cards would be offered (Security I29)
    let expiries = entry.expiries();
    // S14: the pick this message goes with is the one saved now, when the command came in (a pick made while the chat
    // is opened again, or while the turn waits, is for the next message); it is checked against the latest list again
    // when `turn/start` goes out
    let chosen = entry.pick.lock().unwrap().clone();
    work(move || {
        if entry.engine == EngineId::Claude {
            say_rules_unread(&app, &chat, &entry.turn); // S36: the chat started with its session
            let answer = chats.send_claude(&chat, &entry, since, turn, reserved, expiries, &text, &app);
            say_rules_unread(&app, &chat, &entry.turn); // S36: the CLI compacted it during this turn
            return answer;
        }
        let mut gate = crate::memory::suggest::Gate::default(); // S11: the suggestion block never shows while it streams
        let model = chosen.as_ref().map(|p| p.model.clone());
        let result = reserved.and_then(|guard| {
            // S14: this turn's model and effort: the chat's pick if the latest list still has it (else the list's default),
            // none without a pick or a list. Read when `turn/start` goes out, after the chat was opened again (resumed),
            // so a list that failed meanwhile sends nothing.
            let picker = chats.clone();
            let of = Arc::downgrade(&entry); // S33: a bot's level still waiting for its model
            guard.set_pick(Arc::new(move || of.upgrade().and_then(|e| picker.bot_level(&e)).or_else(|| picker.pick_for(chosen.as_ref()))));
            // S18 L2: the notes this chat's bot may have go in with the turn (nothing without a vault)
            if let Some(source) = chats.note_source(&chat, EngineId::Codex, &text) {
                guard.set_notes(source);
            }
            chats.run_folder(
                &entry,
                since,
                &guard,
                turn,
                &text,
                |p| {
                    // S28: a chat with the memory tools has no suggestion block (the tools replace it), so nothing is cut
                    let text = if entry.turn.memory().is_some() { p.text.clone() } else { gate.pass(&p.item, &p.text) };
                    if !text.is_empty() {
                        drop(app.emit(PIECE, PiecePayload { chat: chat.clone(), turn, item: p.item.clone(), text }));
                    }
                },
                |activity| drop(app.emit(ACTIVITY, ActivityPayload { chat: chat.clone(), turn, activity })),
                // S13: tied to this turn when Codex reports it (the lane takes only the running turn's own reports);
                // nothing is kept for a later request to pick up, and a send that never ran a turn reports nothing
                |c| drop(app.emit(CONTEXT, ContextPayload { chat: chat.clone(), turn, used: c.used, window: c.window })),
                || drop(app.emit(COMPACTED, CompactedPayload { chat: chat.clone(), turn })),
                |card| drop(app.emit(APPROVAL, card)),
                || drop(app.emit(FOLDER_RESTARTED, serde_json::json!({ "chat": chat }))),
                // S36: here, not earlier: the thread this message goes on may be one that only now stood in
                || say_rules_unread(&app, &chat, &entry.turn),
            )
        });
        let tools = entry.memory_chat();
        let result = result.map(|parts| {
            // S28: the cards the memory tools raised, else the old suggestion block cut from what is shown
            // S36: the rule is taken here too: before DONE, after which the next turn may clear it, and only with an answer,
            // so a send refused as busy takes nothing from the running turn
            let (parts, notes, rule) = match &tools {
                Some(tools) => (parts, tools.take_proposals(), tools.take_rule()),
                None => {
                    let (parts, notes) = Chats::split_answer(parts);
                    (parts, notes, None)
                }
            };
            (Answer::new(turn, parts), notes, rule)
        });
        match result {
            Ok((ref a, ref notes, ref rule)) => {
                drop(app.emit(DONE, DonePayload { chat: chat.clone(), turn, text: a.text.clone(), parts: a.parts.clone() }));
                // S18 L0b: kept after the screen has its answer (a few ms, more in a long chat), under the chat's current
                // thread (after a restart the screen's id is the thread's)
                let thread = entry.thread.lock().unwrap().clone();
                chats.record_turn(&chats.transcript_key(&chat, &thread), EngineId::Codex, model.as_deref(), &text, &a.text);
                chats.offer(&entry, expiries, &chat, turn, notes.clone(), tools.is_some(), |s| drop(app.emit(SUGGESTION, s)));
                chats.offer_rule(&entry, expiries, &chat, turn, rule.clone(), |s| drop(app.emit(SUGGESTION, s)));
            }
            Err(CodexError::Busy) => {}
            Err(ref e) => {
                // no answer replaces the live text: what the gate still held comes out first (Tester #93)
                for (item, text) in gate.rest() {
                    drop(app.emit(PIECE, PiecePayload { chat: chat.clone(), turn, item, text }));
                }
                drop(app.emit(ERROR, ErrorPayload::from(e).in_turn(turn).in_chat(&chat)));
            }
        }
        result.map(|(a, ..)| a).map_err(|e| ErrorPayload::from(&e).in_turn(turn).in_chat(&chat))
    })
    .await
    .map_err(|e| if e.kind == "internal" { e.in_turn(turn) } else { e })
}

/// S19: Codex compacts chat `chat`'s context (`thread/compact/start`). Resolves once Codex ends the compaction; the
/// notice and the new context use go out as `chat://compacted` and `chat://context` (tagged with the latest turn).
/// Rejects `busy` while a turn runs, `rpc` when Codex refuses. A Claude chat (S25) gets the fixed `/compact` line from Rust, as a turn of its
/// own: `compact_empty` when it has no message yet, `unsupported` for a folder chat, `turn_failed` when it fails, `stopped`, `timeout`.
#[tauri::command]
pub async fn chat_compact<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, chat: String) -> Result<(), ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    let entry = chats.entry(&chat).ok_or_else(|| not_open().in_chat(&chat))?;
    let turn = entry.turns.load(Ordering::SeqCst);
    if let Some(refused) = chats.refused_deleting(&chat) {
        return Err(refused);
    }
    work(move || {
        if entry.engine == EngineId::Claude {
            let compacted = || {
                drop(app.emit(COMPACTED, CompactedPayload { chat: chat.clone(), turn }));
                entry.turn.compacted(); // S36
                say_rules_unread(&app, &chat, &entry.turn);
            };
            let context = |c: ContextUse| drop(app.emit(CONTEXT, ContextPayload { chat: chat.clone(), turn, used: c.used, window: c.window }));
            return chats.compact_claude(&chat, &entry, since, compacted, context);
        }
        chats
            .compact(
                &entry,
                since,
                |c| drop(app.emit(CONTEXT, ContextPayload { chat: chat.clone(), turn, used: c.used, window: c.window })),
                || drop(app.emit(COMPACTED, CompactedPayload { chat: chat.clone(), turn })),
            )
            .map_err(|e| ErrorPayload::from(&e).in_chat(&chat))
    })
    .await
}

/// What a message sent while a turn runs does in each engine (S24, [`SteerModes`]): the screen shows Enter-to-add only
/// for `midturn` and Tab-to-queue for `midturn` and `queue`. It holds no chat, no text and no account.
#[tauri::command]
pub fn chat_capabilities() -> SteerModes {
    SteerModes { codex: EngineId::Codex.steer(), claude: EngineId::Claude.steer() }
}

/// Adds `text` to `turn`, the `chat_send` turn the screen means, if it is the one running now in that chat (Codex
/// `turn/steer`); any other turn is `not_running`, so a steer that started late never joins the next turn. Resolves
/// once Codex shows it in the turn. Emits no event: the turn's own `chat_send` still decides how the turn ends.
#[tauri::command]
pub async fn chat_steer(state: State<'_, Arc<Chats>>, chat: String, text: String, turn: u64) -> Result<Steered, ErrorPayload> {
    let entry = chats(&state).entry(&chat).ok_or_else(not_open)?;
    if let Some(refused) = chats(&state).refused_deleting(&chat) {
        return Err(refused);
    }
    if entry.engine.steer() != Steer::Midturn { return Err(claude::error("claude_unsupported", "Claude cannot steer an active answer")); }
    // S19: turn 0 is a manual compaction's label (the screen numbers its messages from 1): a steer for it is refused as
    // busy, like a compaction during a turn, and never reaches Codex (Security I24)
    if turn == 0 { return Err(ErrorPayload::from(&CodexError::Busy)); }
    let Some(conv) = entry.live() else { return Err(ErrorPayload::from(&CodexError::NotRunning)) };
    let chats = chats(&state);
    work(move || chats.codex_folder_still(&entry).and_then(|()| conv.steer(turn, &text, STEER_TIMEOUT)).map(|s| Steered { turn: s.turn, after: s.after }).map_err(|e| ErrorPayload::from(&e))).await
}

/// How long listing a chat's MCP servers may take (31 ms on the real Codex; it never waits for a server to start)
pub(super) const MCP_LIST_TIMEOUT: Duration = Duration::from_secs(5);

/// The MCP servers folder chat `chat`'s Codex can use, names and status only (S10 PR 4, rule 5). A text-only chat
/// has none the screen shows: `not_open`.
#[tauri::command]
pub async fn chat_mcp_servers(state: State<'_, Arc<Chats>>, chat: String) -> Result<Vec<codex::McpServer>, ErrorPayload> {
    let entry = chats(&state).entry(&chat).filter(|e| e.folder.is_some()).ok_or_else(not_open)?;
    let Some(conv) = entry.live() else { return Err(ErrorPayload::from(&CodexError::NotRunning)) };
    let chats = chats(&state);
    work(move || {
        // I89: a chat that started with none of the owner's servers lists none, and Codex is not asked
        if !chats.owners_servers(&entry, &chat) {
            return Ok(vec![]);
        }
        conv.mcp_servers(MCP_LIST_TIMEOUT).map_err(|e| ErrorPayload::from(&e))
    })
    .await
}

/// The models Codex lists (S14): asks Codex now and keeps the answer as the latest list
#[tauri::command]
pub async fn models_list(state: State<'_, Arc<Chats>>) -> Result<ModelList, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    let ticket = chats.next_models_ticket();
    work(move || chats.refresh_models(ticket, since).map(|list| ModelList { models: list.as_ref().clone() }).map_err(|e| ErrorPayload::from(&e))).await
}

/// S23: the Claude models with the Thinking levels each takes, in the shape of [`models_list`]. A fixed table of the app
/// (no Claude process, no sign-in needed, nothing is asked of the CLI); a model with no levels would show no slider.
#[tauri::command]
pub fn claude_models_list() -> ModelList {
    ModelList { models: claude::protocol_model_list() }
}

/// A chat's pick and what its thread runs on (S14)
#[tauri::command]
pub async fn chat_model(state: State<'_, Arc<Chats>>, chat: String) -> Result<ChatModel, ErrorPayload> {
    let chats = chats(&state);
    let entry = chats.entry(&chat).ok_or_else(|| not_open().in_chat(&chat))?;
    if entry.engine == EngineId::Claude {
        let mut model = chats.claude_chat_model(&entry).map_err(|e| e.in_chat(&chat))?;
        model.bot = chats.bot_model(&chat, true, model.in_use.as_ref().map(|u| u.model.as_str()));
        return Ok(model);
    }
    work(move || {
        let pick = chats.bot_level(&entry).or_else(|| chats.sendable_pick(&entry));
        let in_use = entry.live().and_then(|conv| conv.in_use(MODELS_TIMEOUT));
        let used = pick.as_ref().map(|p| p.model.as_str()).or(in_use.as_ref().map(|u| u.model.as_str()));
        let bot = chats.bot_model(&chat, false, used);
        Ok(ChatModel { pick, in_use, bot })
    })
    .await
}

/// Picks `model` and `effort` for chat `chat`'s next messages, and as the pick a new chat starts with (S14). Allowed
/// while a turn runs: it applies from the next one. Only a pair in the latest list is taken (`bad_model`). A Claude chat
/// (S23, S37) takes a model and one of its levels from the app's fixed table ([`Chats::set_claude_pick`]).
#[tauri::command]
pub fn chat_model_set(state: State<'_, Arc<Chats>>, chat: String, model: String, effort: Option<String>) -> Result<Pick, ErrorPayload> {
    let chats = chats(&state);
    let entry = chats.entry(&chat).ok_or_else(|| not_open().in_chat(&chat))?;
    if entry.engine == EngineId::Claude {
        return chats.set_claude_pick(&entry, &model, effort.as_deref()).map_err(|e| e.in_chat(&chat));
    }
    chats.set_pick(&entry, &model, effort.as_deref())
}

#[tauri::command]
pub fn chat_stop(state: State<'_, Arc<Chats>>, chat: String, turn: Option<u64>) -> Result<(), ErrorPayload> {
    let chats = chats(&state);
    let entry = chats.entry(&chat).ok_or_else(not_open)?;
    chats.stop(&entry, turn);
    Ok(())
}

/// The screen dropped this chat's turns (it keeps a few chats only): Codex need not keep it loaded. A chat that is
/// answering stays open.
#[tauri::command]
pub fn chat_release(state: State<'_, Arc<Chats>>, chat: String) {
    chats(&state).release(&chat);
}

#[tauri::command]
pub fn chat_close(state: State<'_, Arc<Chats>>) {
    state.close();
}
