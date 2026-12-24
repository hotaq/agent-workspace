//! S18 L1: who may read which note. `<app data>/access.json` (0600) is the only source of rights: nothing in a note
//! file (its `tags`, an `id` line, a folder name it claims) can grant anything (Security B2). No rule means no bot
//! sees the note (deny by default), and [`Access::visible`] is the one place that decides (B1).

use super::{VaultError, nfc, write_atomic};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::path::Path;

/// The file and its rules are small; anything bigger is refused, not read
const MAX_FILE: u64 = 1 << 20;
const MAX_RULES: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// `target` is a note id the app issued
    Note,
    /// `target` is a folder: the notes in it and under it
    Folder,
    /// `target` is a label the owner set in `labels` (never a `tags:` line)
    Label,
    /// Parsed, grants nothing yet: the S11 import (L3) turns a work folder into `note` rules
    WorkFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Read,
}

/// How much of a note a bot gets (S18 L3). Both levels mean the bot may see the note ([`Access::visible`]); "never" is
/// no rule at all. Declared in order, so the larger one wins when two rules reach the same note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// The title and a short preview go in (the context builder cuts an excerpt); the bot opens the note when it needs the
    /// rest, through the app's own check
    #[default]
    Relevant,
    /// The whole text goes into every new chat, counted against the cap
    Always,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// `agent:<id>`
    pub subject: String,
    pub kind: Kind,
    pub target: String,
    pub mode: Mode,
    /// A rule without one gives the smaller level, so an old file never sends more than before
    #[serde(default)]
    pub level: Level,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Access {
    pub version: u32,
    #[serde(default)]
    pub rules: Vec<Rule>,
    /// note id -> labels, set by the owner in the app
    #[serde(default)]
    pub labels: HashMap<String, Vec<String>>,
    /// note id -> engines that may be sent it: a ceiling for every bot (B11). A note with no entry has no ceiling.
    #[serde(default)]
    pub engines: HashMap<String, Vec<String>>,
    /// chat -> the only note ids that chat may use: narrows, never adds
    #[serde(default)]
    pub chat_narrow: HashMap<String, Vec<String>>,
    /// Notes the owner has chosen to share (S18 L3). A `folder` or `label` rule reaches a note only if its id is here, so
    /// a new note, or a file dropped into the folder, is seen by no bot until the owner shares it. A `note` rule needs
    /// no entry: it names the note itself.
    #[serde(default)]
    pub shared: BTreeSet<String>,
}

/// What `access.json` says about one note: what a change of the note takes away and its Undo puts back (S34)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entries {
    /// The rules that name the note, by subject
    pub rules: Vec<Rule>,
    pub shared: bool,
    pub labels: Option<Vec<String>>,
    /// An empty list is a ceiling too (no engine), not the same as none
    pub engines: Option<Vec<String>>,
    /// The narrowed chats that have the note
    pub chats: BTreeSet<String>,
}

/// The bot asking. It comes from the chat's record in Rust, never from the UI or the model (B2). It always names the
/// chat, so the chat's narrowing can never be skipped (a path that has no chat has no bot); an empty chat sees nothing.
#[derive(Debug, Clone, Copy)]
pub struct Bot<'a> {
    pub agent: &'a str,
    pub engine: &'a str,
    pub chat: &'a str,
}

/// A note as the rules see it: the app's id and its folder (NFC, `a/b`, empty at the top)
#[derive(Debug, Clone, Copy)]
pub struct NoteRef<'a> {
    pub id: &'a str,
    pub folder: &'a str,
}

/// The id of the Default bot in a rule's subject (`agent:default`); a bot the owner made uses its own id (S33 N1). The
/// Notes screen writes it and the chats ask with it: one constant, so they cannot drift apart.
pub const DEFAULT_AGENT: &str = "default";

impl Default for Access {
    /// Nothing is visible to any bot
    fn default() -> Self {
        Self { version: 1, rules: vec![], labels: HashMap::new(), engines: HashMap::new(), chat_narrow: HashMap::new(), shared: BTreeSet::new() }
    }
}

impl Access {
    pub fn entries(&self, id: &str) -> Entries {
        let mut rules: Vec<Rule> = self.rules.iter().filter(|r| r.kind == Kind::Note && r.target == id).cloned().collect();
        rules.sort_by(|a, b| (&a.subject, a.level).cmp(&(&b.subject, b.level)));
        Entries {
            rules,
            shared: self.shared.contains(id),
            labels: self.labels.get(id).cloned(),
            engines: self.engines.get(id).cloned(),
            chats: self.chat_narrow.iter().filter(|(_, ids)| ids.iter().any(|i| i == id)).map(|(chat, _)| chat.clone()).collect(),
        }
    }

    /// Makes `entries` all that is said about `id`. A chat that is no longer narrowed stays so.
    pub fn set_entries(&mut self, id: &str, entries: &Entries) {
        self.rules.retain(|r| !(r.kind == Kind::Note && r.target == id));
        self.rules.extend(entries.rules.iter().cloned());
        if entries.shared {
            self.shared.insert(id.to_owned());
        } else {
            self.shared.remove(id);
        }
        for (map, value) in [(&mut self.labels, &entries.labels), (&mut self.engines, &entries.engines)] {
            match value {
                Some(v) => map.insert(id.to_owned(), v.clone()),
                None => map.remove(id),
            };
        }
        for (chat, ids) in &mut self.chat_narrow {
            let (has, had) = (ids.iter().any(|i| i == id), entries.chats.contains(chat));
            if has && !had {
                ids.retain(|i| i != id);
            } else if had && !has {
                ids.push(id.to_owned());
            }
        }
    }

    /// The one decision: may `bot` see `note` at all? It is [`Access::level`] being something.
    pub fn visible(&self, bot: &Bot, note: &NoteRef) -> bool {
        self.level(bot, note).is_some()
    }

    /// What `bot` gets of `note`, or `None`. Order: the note's engine ceiling, the chat's narrowing, then the rules for
    /// this agent ([`Access::rule_level`]). No rule: no.
    pub fn level(&self, bot: &Bot, note: &NoteRef) -> Option<Level> {
        if self.engines.get(note.id).is_some_and(|e| !e.iter().any(|x| x == bot.engine)) {
            return None;
        }
        if bot.chat.is_empty() {
            return None;
        }
        if let Some(ids) = self.chat_narrow.get(bot.chat)
            && !ids.iter().any(|i| i == note.id)
        {
            return None;
        }
        self.rule_level(bot.agent, note)
    }

    /// The rules alone, for one agent (the owner's settings screen shows this without an engine or a chat). The larger
    /// level wins when several rules reach the note.
    pub fn rule_level(&self, agent: &str, note: &NoteRef) -> Option<Level> {
        let subject = format!("agent:{agent}");
        let shared = self.shared.contains(note.id);
        self.rules
            .iter()
            .filter(|r| {
                r.subject == subject
                    && r.mode == Mode::Read
                    && match r.kind {
                        Kind::Note => r.target == note.id,
                        Kind::Folder => shared && in_folder(note.folder, &r.target),
                        Kind::Label => shared && self.labels.get(note.id).is_some_and(|l| l.contains(&r.target)),
                        Kind::WorkFolder => false,
                    }
            })
            .map(|r| r.level)
            .max()
    }

    /// `access.json` in `app_data`. A missing file is the default (nobody sees anything). A file that is not exactly
    /// what [`Access::save`] writes (a link, another owner, group or other bits, over 1 MiB, unknown fields, another
    /// version) is refused, and the caller must treat that as "nobody sees anything".
    pub fn load(app_data: &Path) -> Result<Self, VaultError> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
        let file = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(app_data.join("access.json")) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(VaultError::Unsafe),
        };
        let meta = file.metadata().map_err(|_| VaultError::Unsafe)?;
        if !meta.is_file() || meta.uid() != crate::codex::user_id() || meta.nlink() != 1 || meta.permissions().mode() & 0o077 != 0 || meta.len() > MAX_FILE {
            return Err(VaultError::Unsafe);
        }
        let mut text = String::new();
        file.take(MAX_FILE + 1).read_to_string(&mut text).map_err(|_| VaultError::Unsafe)?;
        let access: Self = serde_json::from_str(&text).map_err(|_| VaultError::Unsafe)?;
        let ok = access.version == 1 && access.rules.len() <= MAX_RULES && access.shared.len() <= MAX_RULES && access.rules.iter().all(|r| r.subject.starts_with("agent:") && r.subject.len() > 6);
        if ok { Ok(access) } else { Err(VaultError::Unsafe) }
    }

    /// Writes `access.json` (0600) by temp file, fsync and rename
    pub fn save(&self, app_data: &Path) -> Result<(), VaultError> {
        let text = serde_json::to_vec_pretty(self).map_err(|_| VaultError::Io)?;
        write_atomic(app_data, "access.json", &text).map_err(|_| VaultError::Io)
    }
}

/// `folder` is `target` or lies under it. A rule with no folder name (`""`, `/`) matches nothing, so a typo is not "everything".
fn in_folder(folder: &str, target: &str) -> bool {
    let target = nfc(target);
    let target = target.trim_matches('/');
    !target.is_empty() && (folder == target || folder.strip_prefix(target).is_some_and(|rest| rest.starts_with('/')))
}
