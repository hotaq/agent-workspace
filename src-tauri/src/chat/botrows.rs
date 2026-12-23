//! S33 PR 6a: what the bot sidebar asks for. A chat's bot is always read from `assign.json` here, never taken from the
//! screen. Names and shapes are written down for PR 6b in the PR that added this file.

use super::*;
use crate::bots::{Bot, Bots, BotsError, Folder, FolderEdit, Layout, DEFAULT_ID};
use crate::engine::claude::admin::McpAdmin;
use crate::notes::Notes;
use tauri::Manager;

/// Chats of one `bot_chats` page
const PAGE: usize = 30;

/// One chat of a bot: the chat list's row, a folder chat's folder, and whether a reply came since it was last on screen
#[derive(Serialize, Clone, Debug)]
pub struct BotChat {
    #[serde(flatten)]
    pub info: ChatInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub unread: bool,
}

/// One row of the sidebar: the bot, its newest chat, and how many chats and unread chats it has
#[derive(Serialize, Clone, Debug)]
pub struct BotRow {
    #[serde(flatten)]
    pub bot: Bot,
    /// S35: the bot's own folder, once it is made
    #[serde(rename = "ownFolder", skip_serializing_if = "Option::is_none")]
    pub own_folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<BotChat>,
    pub chats: usize,
    pub unread: usize,
}

/// `bot_list`
#[derive(Serialize, Clone, Debug)]
pub struct BotList {
    /// Default first, then the owner's in the order they were made
    pub bots: Vec<BotRow>,
    pub pins: Vec<String>,
    /// The sidebar's folders in the order they were made; only bots listed here are named in them
    pub folders: Vec<Folder>,
    /// `assign.json`: whose chat is whose is not known (no row has chats; the screen shows All chats). `bots.json`: only
    /// Default is listed, with its own chats, and the bot chats are hidden.
    #[serde(rename = "unsafe", skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// How many chats (not archived) are in no row: their bot isn't in the list, or `bots.json` is refused (I37)
    pub hidden: usize,
    /// Other refused files (`mcp.json`, `layout.json`, `seen.json`): the rows are right, the screen says which file
    pub broken: Vec<&'static str>,
    /// Some chats could not be listed, so a count or a newest chat may be short
    pub partial: bool,
}

/// `bot_chats`
#[derive(Serialize, Clone, Debug)]
pub struct BotChats {
    pub chats: Vec<BotChat>,
    /// The `cursor` of the next page; `null` on the last
    pub next: Option<String>,
    /// All chats of this bot in this list (with `archived`, the number of its archived chats)
    pub total: usize,
    pub partial: bool,
}

fn file_name(e: &BotsError) -> String {
    crate::bots::payload(e).path.unwrap_or_else(|| "bots".into())
}

fn store(chats: &Chats) -> Result<Arc<Bots>, ErrorPayload> {
    chats.bots().ok_or_else(crate::bots::unavailable)
}

impl Chats {
    /// Every chat the app lists (text and folder, of every bot), newest first. `true`: some could not be listed.
    // ponytail: walks every page on each call; keep a cache here if a long history makes the sidebar slow
    fn every_chat(self: &Arc<Self>, since: u64, archived: bool) -> (Vec<BotChat>, bool) {
        let row = |info| BotChat { info, folder: None, unread: false };
        let until = Instant::now() + FOLDER_LIST_BUDGET;
        let (mut all, mut partial, mut cursor) = (Vec::new(), false, None::<String>);
        loop {
            match self.list_filtered(cursor.as_deref(), since, archived) {
                Ok(page) => {
                    all.extend(page.chats.into_iter().map(row));
                    match page.next {
                        Some(next) if Some(&next) != cursor.as_ref() && Instant::now() < until => cursor = Some(next),
                        next => {
                            partial |= next.is_some();
                            break;
                        }
                    }
                }
                Err(_) => {
                    // Codex cannot be asked: Claude's saved chats are read from disk all the same
                    partial = true;
                    if cursor.is_none() {
                        all.extend(self.claude_list_rows(archived).into_iter().map(row));
                    }
                    break;
                }
            }
        }
        match self.folder_list_filtered(since, FOLDER_LIST_BUDGET, archived) {
            Ok(list) => {
                partial |= list.partial;
                all.extend(list.chats.into_iter().map(|c| BotChat { info: c.info, folder: Some(c.folder), unread: false }));
            }
            Err(e) if e.kind == "unsafe" => {} // no folder chats on this system
            Err(_) => partial = true,
        }
        all.sort_by_key(|c| std::cmp::Reverse(c.info.updated_at));
        (all, partial)
    }

    /// The chats with their owner as `assign` says it and their unread mark
    fn owned_chats(self: &Arc<Self>, since: u64, archived: bool, assign: &std::collections::BTreeMap<String, String>, seen: &std::collections::BTreeMap<String, u64>) -> (Vec<BotChat>, bool) {
        let (mut all, partial) = self.every_chat(since, archived);
        for c in &mut all {
            c.info.bot = assign.get(&c.info.chat).cloned();
            // no record of the chat on screen: not unread (every older chat would be, after the update)
            c.unread = seen.get(&c.info.chat).is_some_and(|at| c.info.updated_at.saturating_mul(1000) > i64::try_from(*at).unwrap_or(i64::MAX));
        }
        (all, partial)
    }

    pub(super) fn bot_rows(self: &Arc<Self>, since: u64) -> Result<BotList, ErrorPayload> {
        let bots = store(self)?;
        let (made, assign) = (bots.list(), bots.assignments());
        // whose chat is whose matters most: `assign.json` is the one named when both are refused
        let refused = assign.as_ref().err().or(made.as_ref().err()).map(file_name);
        let mut broken = vec![];
        if refused.is_none() && bots.check().is_err() {
            broken.push("mcp.json");
        }
        let Layout { pins, mut folders } = bots.layout().unwrap_or_else(|_| {
            broken.push("layout.json");
            Default::default()
        });
        let seen = bots.seen().unwrap_or_else(|_| {
            broken.push("seen.json");
            Default::default()
        });
        let mut homes = bots.homes().unwrap_or_default(); // refused: none shown; a new chat says why
        let mut rows: Vec<BotRow> = std::iter::once(Bot::default_bot())
            .chain(made.unwrap_or_default())
            .map(|bot| BotRow { own_folder: homes.remove(&bot.id), bot, latest: None, chats: 0, unread: 0 })
            .collect();
        let (mut hidden, mut partial) = (0, false);
        if let Ok(assign) = assign {
            let (all, short) = self.owned_chats(since, false, &assign, &seen);
            partial = short;
            for chat in all {
                let owner = chat.info.bot.as_deref().unwrap_or(DEFAULT_ID);
                let Some(row) = rows.iter_mut().find(|r| r.bot.id == owner) else {
                    hidden += 1;
                    continue;
                };
                row.chats += 1;
                row.unread += usize::from(chat.unread);
                row.latest.get_or_insert(chat); // newest first
            }
        }
        let listed = |id: &String| rows.iter().any(|r| r.bot.id == *id);
        let pins = pins.into_iter().filter(|p| listed(p)).collect();
        folders.iter_mut().for_each(|f| f.bots.retain(|b| listed(b)));
        Ok(BotList { bots: rows, pins, folders, refused, hidden, broken, partial })
    }

    /// One page of the chats of `bot`. A chat whose owner is not known is never listed as Default's.
    pub(super) fn bot_page(self: &Arc<Self>, since: u64, bot: &str, archived: bool, cursor: Option<&str>) -> Result<BotChats, ErrorPayload> {
        let bots = store(self)?;
        let refuse = |e: BotsError| crate::bots::payload(&e);
        let assign = bots.assignments().map_err(refuse)?;
        if bot != DEFAULT_ID && !bots.list().map_err(refuse)?.iter().any(|b| b.id == bot) {
            return Err(refuse(BotsError::NotFound));
        }
        let from = cursor.map_or(Ok(0), str::parse::<usize>).map_err(|_| refuse(BotsError::BadValue))?;
        let (mut all, partial) = self.owned_chats(since, archived, &assign, &bots.seen().unwrap_or_default());
        all.retain(|c| c.info.bot.as_deref().unwrap_or(DEFAULT_ID) == bot);
        let total = all.len();
        let chats: Vec<BotChat> = all.into_iter().skip(from).take(PAGE).collect();
        let next = (from.saturating_add(chats.len()) < total).then(|| (from + chats.len()).to_string());
        Ok(BotChats { chats, next, total, partial })
    }

    /// `bots.json` is refused: the chat list and the folder list leave bot chats out, so a search cannot show them
    fn bots_refused(&self) -> bool {
        self.bots().is_some_and(|b| b.list().is_err())
    }

    /// `chat_list` as the screen gets it
    pub(super) fn screen_list(&self, cursor: Option<&str>, since: u64, archived: bool) -> Result<ChatPage, ErrorPayload> {
        let mut page = self.list_filtered(cursor, since, archived)?;
        if self.bots_refused() {
            page.chats.retain(|c| c.bot.is_none());
        }
        Ok(page)
    }

    /// `chat_folders` as the screen gets it
    pub(super) fn screen_folders(self: &Arc<Self>, since: u64, archived: bool) -> Result<FolderList, ErrorPayload> {
        let mut list = self.folder_list_filtered(since, FOLDER_LIST_BUDGET, archived)?;
        if self.bots_refused() {
            list.chats.retain(|c| c.info.bot.is_none());
        }
        Ok(list)
    }

    /// S33: the chat's bot names a model and `used` is not it. `why`: `engine` (the chat is on another engine),
    /// `no_list` (no model list yet, so it is not sent), `unavailable` (the engine does not list the bot's model), `chosen` (another was picked for this chat)
    pub(super) fn bot_model(&self, chat: &str, claude: bool, used: Option<&str>) -> Option<BotModel> {
        let crate::bots::Who::Bot(id) = self.bot_of(chat) else { return None };
        let bot = self.bots()?.find(&id).ok()?;
        let (wanted, used) = (bot.model?, used?);
        if wanted == used {
            return None;
        }
        // whether the engine lists the bot's model: not known for Codex before a list answered (and after one failed)
        let listed = || match claude {
            true => Some(crate::engine::claude::protocol::MODELS.contains(&wanted.as_str())),
            false => self.latest_models().map(|list| list.iter().any(|m| m.id == wanted)),
        };
        let why = if claude != (bot.engine.as_deref() == Some("claude")) {
            "engine"
        } else {
            match listed() {
                None => "no_list",
                Some(false) => "unavailable",
                Some(true) => "chosen",
            }
        };
        Some(BotModel { wanted, why })
    }
}

/// I14: the bot a chat made to replace one belongs to: the old chat's own. A caller that names another is refused.
pub(super) fn replaced_bot(owner: Option<String>, named: Option<String>) -> Result<Option<String>, ErrorPayload> {
    match named {
        Some(named) if named != owner.as_deref().unwrap_or(DEFAULT_ID) => Err(crate::bots::mismatch()),
        _ => Ok(owner),
    }
}

#[tauri::command]
pub async fn bot_list(state: State<'_, Arc<Chats>>) -> Result<BotList, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || chats.bot_rows(since)).await
}

#[tauri::command]
pub async fn bot_chats(state: State<'_, Arc<Chats>>, bot: String, archived: Option<bool>, cursor: Option<String>) -> Result<BotChats, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    work(move || chats.bot_page(since, &bot, archived == Some(true), cursor.as_deref())).await
}

/// The New bot page. A command of the app: the owner's screen calls it, and no tool of a model does.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn bot_create(state: State<'_, Arc<Chats>>, name: String, role: Option<String>, color: u8, instructions: Option<String>, engine: Option<String>, model: Option<String>, effort: Option<String>) -> Result<Bot, ErrorPayload> {
    let chats = chats(&state);
    let some = |v: Option<String>| v.filter(|v| !v.is_empty());
    let bot = Bot { name, role: role.unwrap_or_default(), color, instructions: instructions.unwrap_or_default(), engine: some(engine), model: some(model), effort: some(effort), ..Bot::default_bot() };
    work(move || store(&chats)?.create(bot).map_err(|(e, field)| ErrorPayload { why: field, ..crate::bots::payload(&e) })).await
}

/// The bot settings page (S33 PR 8): makes a bot (no `bot`) or replaces every field of bot `bot`. Refusals name the field.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn bot_save<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, bot: Option<String>, name: String, role: Option<String>, color: u8, instructions: Option<String>, engine: Option<String>, model: Option<String>, effort: Option<String>, folder: Option<String>, mcp: Option<Vec<String>>) -> Result<Bot, ErrorPayload> {
    let chats = chats(&state);
    let servers = app.try_state::<Arc<McpAdmin>>().map(|s| s.inner().clone());
    let some = |v: Option<String>| v.filter(|v| !v.is_empty());
    let new = Bot { name, role: role.unwrap_or_default(), color, instructions: instructions.unwrap_or_default(), engine: some(engine), model: some(model), effort: some(effort), folder: some(folder), mcp: mcp.unwrap_or_default(), ..Bot::default_bot() };
    work(move || chats.bot_save(bot.as_deref(), new, servers.as_deref())).await
}

/// Deletes bot `bot` and all its chats (S33 DL1 to DL6); the screen asks the owner to type its name first
#[tauri::command]
pub async fn bot_delete<R: Runtime>(app: AppHandle<R>, state: State<'_, Arc<Chats>>, bot: String) -> Result<BotDeleted, ErrorPayload> {
    let chats = chats(&state);
    let since = chats.epoch();
    let notes = app.try_state::<Arc<Notes>>().map(|s| s.inner().clone());
    work(move || chats.bot_delete(&bot, since, notes.as_deref())).await
}

impl Chats {
    fn bot_save(&self, id: Option<&str>, mut bot: Bot, servers: Option<&McpAdmin>) -> Result<Bot, ErrorPayload> {
        let bots = store(self)?;
        let refused = |(e, field): (BotsError, Option<&'static str>)| ErrorPayload { why: field, ..crate::bots::payload(&e) };
        crate::bots::owners(&mut bot).map_err(refused)?; // the text first: a path that looks like a key is never looked up
        // F1: the folder passes the guard when it is saved (and again at every new chat), and is kept as the real path
        if let Some(folder) = &bot.folder {
            let real = self.workspace().map_err(|e| ErrorPayload::from(&e))?.guard().folder(Path::new(folder)).map_err(|e| ErrorPayload::from(&CodexError::FolderRefused(e)))?;
            bot.folder = Some(real.to_str().ok_or_else(|| refused((BotsError::BadValue, Some("folder"))))?.to_owned());
        }
        // P1: MCP names are of the owner's list, which cannot change between this look and the write
        let names = bot.mcp.clone();
        let write = |listed: &[String]| {
            if names.iter().any(|n| !listed.contains(n)) {
                return Err(refused((BotsError::BadValue, Some("mcp"))));
            }
            match id {
                Some(id) => bots.save(id, bot),
                None => bots.create(bot),
            }
            .map_err(refused)
        };
        let saved = match servers.filter(|_| !names.is_empty()) {
            Some(servers) => servers.holding(write),
            None => write(&[]),
        }?;
        // I13: the bot's empty chats are told its instructions as they are now
        for chat in bots.chats_of(&saved.id).unwrap_or_default() {
            self.told_again(&self.key_of(&chat));
        }
        Ok(saved)
    }
}

#[tauri::command]
pub async fn bot_pin(state: State<'_, Arc<Chats>>, bot: String, pinned: bool) -> Result<Vec<String>, ErrorPayload> {
    let chats = chats(&state);
    work(move || store(&chats)?.pin(&bot, pinned).map_err(|e| crate::bots::payload(&e))).await
}

#[tauri::command]
pub async fn bot_folder(state: State<'_, Arc<Chats>>, edit: FolderEdit) -> Result<Vec<Folder>, ErrorPayload> {
    let chats = chats(&state);
    work(move || store(&chats)?.folder(edit).map_err(|e| crate::bots::payload(&e))).await
}

/// The screen has `chat` open now: what is in it is read
#[tauri::command]
pub async fn bot_seen(state: State<'_, Arc<Chats>>, chat: String) -> Result<(), ErrorPayload> {
    let chats = chats(&state);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    work(move || store(&chats)?.see(&chat, now).map_err(|e| crate::bots::payload(&e))).await
}
