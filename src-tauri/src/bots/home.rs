//! S35 PR 1: a bot's own folder, `<home>/Thoth/Bots/<name>`, and which bot it is (`bots/homes.json`: bot id to full
//! path, written and read as the other bot stores, under the same lock). The folder is recorded once and never worked
//! out from the name again. The app makes it a level at a time and follows no link; `mkdir` alone says what is taken.

use super::*;
use crate::chat::ErrorPayload;
use crate::workspace::fold;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use unicode_normalization::char::is_combining_mark;

const HOMES_BYTES: u64 = 64 * 1024;
/// Names tried (`Bot`, `Bot 2`, ...) before the app gives up
const TRIES: u32 = 50;
/// A folder name takes 255 bytes; this leaves room for the number
const NAME_BYTES: usize = 200;

/// Why a chat has no folder of its bot's own: one fixed `why`, never an error's own text
pub(crate) fn no_home(why: &'static str, path: Option<String>) -> ErrorPayload {
    let message = match why {
        "parent" => "~/Thoth/Bots must be a normal folder you own, not a link or file",
        "replaced" => "the bot's folder is now a link or a file",
        "in_use" => "another assistant already has chats in the bot's folder",
        "record" => "Thoth couldn't read its list of bot folders",
        _ => "Thoth couldn't make the bot's folder in ~/Thoth/Bots",
    };
    ErrorPayload { kind: "bot_folder", message: message.into(), turn: None, chat: None, path, why: Some(why), note: None }
}

fn folded(path: &Path) -> String {
    fold(&path.to_string_lossy())
}

/// I84, S35: only a Default chat has the owner's MCP servers (at its start, in their list and for a tool call), outside
/// the bots' folders or in the one folder `homes.json` records as Default's own
pub(crate) fn owners_servers(bots: Option<&Bots>, who: &Who, folder: &Path) -> bool {
    let own = || bots.and_then(|b| b.homes().ok()).is_some_and(|h| h.get(DEFAULT_ID).is_some_and(|own| Path::new(own) == folder));
    *who == Who::Default && (!in_bot_folders(folder) || own())
}

/// `folder` is a `Thoth/Bots` folder or is in one (names folded, as macOS takes them). Such a folder is never taken
/// as the last used one, and no chat in it gets the owner's MCP servers but Default's in its own ([`owners_servers`]).
pub(crate) fn in_bot_folders(folder: &Path) -> bool {
    let names: Vec<_> = folder.components().map(|c| folded(c.as_os_str().as_ref())).collect();
    names.windows(2).any(|w| w[0] == "thoth" && w[1] == "bots")
}

/// The bot's name as a folder name: letters, marks (Thai vowels and tones), digits, spaces, `-` and `_`. No dot, and
/// nothing that cannot be seen.
pub(super) fn folder_name(name: &str) -> String {
    // letters and marks by Unicode's count that show as nothing
    let unseen = |c| matches!(c, '\u{34F}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FFA0}' | '\u{E0000}'..='\u{E0FFF}');
    let mut out = String::new();
    for c in name.chars().filter(|&c| !unseen(c) && (c.is_alphanumeric() || is_combining_mark(c) || matches!(c, ' ' | '-' | '_'))) {
        if out.len() + c.len_utf8() > NAME_BYTES {
            break;
        }
        out.push(c);
    }
    match out.trim() {
        "" => "Bot".into(),
        kept => kept.into(),
    }
}

fn mkdir(path: impl AsRef<Path>) -> std::io::Result<()> {
    std::fs::DirBuilder::new().mode(0o700).create(path)
}

/// A real folder (no link) of this user's that no one else can write in
fn mine(path: impl AsRef<Path>) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.uid() == crate::codex::user_id() && m.permissions().mode() & 0o022 == 0)
}

/// `path` as the disk spells it: `None` when it leads anywhere but the same folded name (a link), or is not there
fn as_on_disk(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok().filter(|real| folded(real) == folded(path))
}

/// Each path is one level under `parent` (in any spelling macOS takes for it) and belongs to one bot
fn homes_from(doc: &Map<String, Value>, parent: &Path) -> Option<BTreeMap<String, String>> {
    keys(doc, &["version", "homes"], &[])?;
    let homes = doc["homes"].as_object().filter(|h| h.len() <= MAX_BOTS + 1)?;
    let under = fold(parent.to_str()?);
    let mut taken = HashSet::new();
    homes
        .iter()
        .map(|(bot, path)| {
            let path = path.as_str()?;
            let (dir, name) = path.rsplit_once('/')?;
            ((hex_id(bot) || bot == DEFAULT_ID) && fold(dir) == under && !matches!(name, "" | "." | "..") && taken.insert(fold(path))).then(|| (bot.clone(), path.to_owned()))
        })
        .collect()
}

/// `folded`, and without the data volume's own spelling of a path (`canonicalize` keeps it)
fn compared(path: &Path) -> PathBuf {
    let path = PathBuf::from(folded(path));
    path.strip_prefix("/system/volumes/data").map(|rest| Path::new("/").join(rest)).unwrap_or(path)
}

impl Bots {
    /// Bot folders are made under `home` as `Thoth/Bots/<name>`; without it (a debug build with no root) none is made
    pub fn with_home(mut self, home: Option<PathBuf>) -> Self {
        self.home = home.filter(|h| h.is_absolute()).and_then(|h| std::fs::canonicalize(h).ok());
        self
    }

    fn bots_folder(&self) -> Option<PathBuf> {
        self.home.as_ref().map(|h| h.join("Thoth").join("Bots"))
    }

    /// Whether `folder` is never the "last used folder": a bot folder, one inside, or one above
    pub(crate) fn never_last(&self, folder: &Path) -> bool {
        in_bot_folders(folder) || self.bots_folder().is_some_and(|b| b.ancestors().any(|a| folded(a) == folded(folder)))
    }

    /// The real `Thoth/Bots`, and where its own link leads
    fn bot_folders_as_compared(&self) -> Vec<PathBuf> {
        let Some(bots) = self.bots_folder() else { return Vec::new() };
        let real = std::fs::canonicalize(&bots).ok();
        std::iter::once(bots).chain(real).map(|b| compared(&b)).collect()
    }

    /// Whether `path` is the real `Thoth/Bots` or in it
    pub(crate) fn in_real_bot_folders(&self, path: &Path) -> bool {
        let path = compared(path);
        self.bot_folders_as_compared().iter().any(|b| path.starts_with(b))
    }

    /// Also a folder above it: what can be read or written there reaches the bots' folders
    pub(crate) fn reaches_bot_folders(&self, path: &Path) -> bool {
        let path = compared(path);
        self.bot_folders_as_compared().iter().any(|b| b.starts_with(&path) || path.starts_with(b))
    }

    /// `homes.json`, checked at each read; a missing file is empty
    pub(crate) fn homes(&self) -> Result<BTreeMap<String, String>, BotsError> {
        let Some(parent) = self.bots_folder() else { return Ok(BTreeMap::new()) };
        let Some(doc) = self.read("homes.json", HOMES_BYTES)? else { return Ok(BTreeMap::new()) };
        homes_from(&doc, &parent).ok_or_else(|| Self::unsafe_at(&self.dir.join("homes.json")))
    }

    fn write_homes(&self, homes: &BTreeMap<String, String>) -> Result<(), BotsError> {
        self.write("homes.json", &json!({ "version": VERSION, "homes": homes }), HOMES_BYTES)
    }

    /// The entry of a bot being deleted (its folder and files stay). The lock is held by the caller. A refused file is
    /// left as it is (G2): it must not keep the bot from being deleted.
    pub(super) fn forget_home(&self, bot: &str) -> Result<(), BotsError> {
        if let Ok(mut homes) = self.homes()
            && homes.remove(bot).is_some()
        {
            self.write_homes(&homes)?;
        }
        Ok(())
    }

    /// `None`: this app makes no folders. Else Default's own, once made. Asking makes nothing.
    pub(crate) fn default_home(&self) -> Option<Result<Option<String>, ErrorPayload>> {
        self.bots_folder()?;
        Some(self.homes().map(|mut all| all.remove(DEFAULT_ID)).map_err(|_| no_home("record", None)))
    }

    /// The bot's (or Default's) own folder, made if it is not there. `None`: this app makes none. An error of kind `bot_folder` says why
    /// this chat has no folder; any other means there is no such bot.
    pub(crate) fn home_folder(&self, bot: &str) -> Result<Option<String>, ErrorPayload> {
        let Some(parent) = self.bots_folder() else { return Ok(None) };
        // one hold from the choice of the name to the record, also against another copy of the app
        let _l = self.hold().map_err(|_| no_home("record", None))?;
        let name = if bot == DEFAULT_ID { "Default".into() } else { self.find(bot).map_err(|e| payload(&e))?.name };
        let mut homes = self.homes().map_err(|_| no_home("record", None))?;
        for level in [parent.parent().unwrap_or(&parent), &parent] {
            let _ = mkdir(level); // there already, or refused just below
            if !mine(level) {
                return Err(no_home("parent", None));
            }
        }
        // both levels are real folders now: what is recorded and compared from here on is their spelling on disk
        let parent = as_on_disk(&parent).ok_or_else(|| no_home("parent", None))?;
        if let Some(own) = homes.remove(bot) {
            let _ = mkdir(&own); // gone: made again, empty
            let real = mine(&own).then(|| as_on_disk(Path::new(&own))).flatten().and_then(|real| real.into_os_string().into_string().ok());
            let Some(real) = real else { return Err(no_home("replaced", Some(own))) };
            if real != own {
                homes.insert(bot.to_owned(), real.clone());
                self.write_homes(&homes).map_err(|_| no_home("record", None))?;
            }
            return Ok(Some(real));
        }
        // another bot's folder that is gone is made again first, so that `mkdir` below says its name is taken
        for other in homes.values() {
            let _ = mkdir(other);
        }
        let base = folder_name(&name);
        for n in 1..=TRIES {
            let path = parent.join(if n == 1 { base.clone() } else { format!("{base} {n}") });
            match mkdir(&path) {
                Ok(()) => {
                    let text = path.to_str().map(str::to_owned);
                    let recorded = text.as_ref().is_some_and(|text| {
                        homes.insert(bot.to_owned(), text.clone());
                        self.write_homes(&homes).is_ok()
                    });
                    if !recorded {
                        let _ = std::fs::remove_dir(&path); // just made and empty
                        break;
                    }
                    return Ok(text);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => break,
            }
        }
        Err(no_home("make", None))
    }
}
