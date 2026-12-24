//! S18 L3: the owner's side of the notes. The Tauri commands behind the Notes page, on top of [`crate::vault`].
//!
//! - `note_list { refresh? }` → [`Listing`]; `note_get { id }` → [`NoteFull`]; `note_create { folder, title, tags, body }` →
//!   `Summary`; `note_update { id, baseRev, title, tags, body }` → `Summary`; `note_delete { id }` → `Summary`;
//!   `note_restore { id }` (the undo of the last delete) → `Summary`; `note_search { query }` → `[Hit]`;
//!   `note_backlinks { id }` → `Backlinks`; `note_share { id, shared }` → [`NoteItem`]
//! - `access_get` → [`AccessView`]; `access_set { agent, kind, target, level }` → [`AccessView`] (`level` is `always`,
//!   `relevant` or `never`; `never` removes the rule); `access_preview { agent }` → [`Preview`]
//! - Errors are `{ kind, message }`: `note_secret_detected`, `note_invalid`, `note_too_big`, `note_duplicate_title`,
//!   `note_not_found`, `note_unreadable`, `note_conflict`, `note_unsafe`, `note_io`, `access_unsafe`, `notes_unavailable`.
//!
//! Who sees what stays in `vault::access` (B1/B2): nothing here decides it. These commands are the owner's own view, so
//! they never go through a bot's `visible()`; what they show about the bots is read from the same rules
//! ([`Access::rule_level`]). A new note has no rule and is not shared, so no bot sees it (the owner's decision); sharing
//! it makes the category's rules reach it. Deleting a note drops every rule, share and label that named it.
//!
//! The bots are Default and the owner's own (S33 N1, `bots.json`): a new one has no rule, so it sees no note, and nothing is
//! copied from Default. Nothing here is sent to a model: that is L2, which reads [`Notes::vault`] and [`Notes::access`] so the
//! app holds one vault.

pub mod change;

use crate::chat::{ErrorPayload, NoteSource};
use crate::vault::access::{Access, DEFAULT_AGENT, Kind, Level, Mode, NoteRef, Rule};
use crate::vault::{Backlinks, Hit, Note, Summary, Vault, VaultError};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

const MAX_RULES: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotesError {
    Vault(VaultError),
    /// `access.json` is not exactly what the app writes: nobody sees anything and the file is left as it is
    AccessUnsafe,
    /// The agent, kind, folder or level is not one this build has
    Invalid,
    Unavailable,
}

impl From<VaultError> for NotesError {
    fn from(e: VaultError) -> Self {
        Self::Vault(e)
    }
}

impl NotesError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Vault(VaultError::Unsafe) => "note_unsafe",
            Self::Vault(VaultError::SecretDetected(_)) => "note_secret_detected",
            Self::Vault(VaultError::Invalid(_)) | Self::Invalid => "note_invalid",
            Self::Vault(VaultError::TooBig) => "note_too_big",
            Self::Vault(VaultError::DuplicateTitle) => "note_duplicate_title",
            Self::Vault(VaultError::NotFound) => "note_not_found",
            Self::Vault(VaultError::Conflict) => "note_conflict",
            Self::Vault(VaultError::Io) => "note_io",
            Self::Vault(VaultError::Truncated) => "note_truncated",
            Self::Vault(VaultError::Indexing) => "note_indexing",
            Self::Vault(VaultError::Unreadable) => "note_unreadable",
            Self::AccessUnsafe => "access_unsafe",
            Self::Unavailable => "notes_unavailable",
        }
    }

    /// The field of the note that was refused, if one was
    pub fn field(&self) -> Option<&'static str> {
        match self {
            Self::Vault(VaultError::SecretDetected(f) | VaultError::Invalid(f)) => Some(f.name()),
            _ => None,
        }
    }

    fn message(&self) -> String {
        match self {
            Self::Vault(e) => e.to_string(),
            Self::AccessUnsafe => "the file that says who sees which note is not one the app wrote, so it was left as it is and no bot sees any note".into(),
            Self::Invalid => "that bot, category or level is not one the app has".into(),
            Self::Unavailable => "the notes are not available".into(),
        }
    }
}

impl From<NotesError> for ErrorPayload {
    fn from(e: NotesError) -> Self {
        ErrorPayload { kind: e.kind(), message: e.message(), turn: None, chat: None, path: None, why: e.field(), note: None }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BotInfo {
    pub agent: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Seen {
    pub agent: String,
    pub level: Level,
}

/// A note's line for the owner: what is on disk, and who gets it
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteItem {
    #[serde(flatten)]
    pub summary: Summary,
    /// The owner has chosen to share it: the rules of its category reach it
    pub shared: bool,
    /// Its title, tags or text look like a secret: no bot is given it, whatever the rules say (B4)
    pub flagged: bool,
    /// The bots that get it, and how much
    pub seen_by: Vec<Seen>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteFull {
    #[serde(flatten)]
    pub item: NoteItem,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub notes: Vec<NoteItem>,
    pub bots: Vec<BotInfo>,
    /// Bytes of all notes, and the most the vault holds (B5)
    pub bytes: u64,
    pub limit: u64,
    /// The last index stopped at a cap or the depth limit: some notes on disk are not listed and nothing is written
    pub truncated: bool,
    /// The last index could not see into something (a link, a folder or file that would not open): notes may be missing
    pub unread: bool,
    /// Some notes are links, which are never opened (I85)
    pub linked: bool,
    /// `access.json` was refused (see [`NotesError::AccessUnsafe`])
    pub access_unsafe: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleView {
    pub agent: String,
    pub kind: Kind,
    pub target: String,
    pub level: Level,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessView {
    pub bots: Vec<BotInfo>,
    /// The `folder` and `note` rules the screen sets; a rule of another kind is not shown
    pub rules: Vec<RuleView>,
    pub access_unsafe: bool,
}

/// What `access_set` may set; `never` is no rule
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Setting {
    Always,
    Relevant,
    Never,
}

/// The two kinds of rule the screen sets
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SetKind {
    Folder,
    Note,
}

/// What one bot is given, from the rules (the exact text sent is L2's)
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub always: Vec<Summary>,
    pub relevant: Vec<Summary>,
    /// Bytes of the `always` notes as stored (the text sent is a little less: no header lines)
    pub always_bytes: u64,
    /// Bytes of the titles of the `relevant` notes (each is sent with a short preview too, cut by the context builder)
    pub titles_bytes: u64,
}

/// [`Notes`] as the chats see it ([`NoteSource`]): a vault that is open, and the rules as they are now
struct Source {
    notes: Arc<Notes>,
    vault: Arc<Vault>,
}

impl NoteSource for Source {
    fn vault(&self) -> Arc<Vault> {
        self.vault.clone()
    }
    fn access(&self) -> Access {
        self.notes.access()
    }
    fn refused(&self) -> bool {
        self.notes.access_unsafe
    }
    fn title(&self, id: &str) -> Option<String> {
        self.vault.owner_summary(id).ok().map(|s| s.title)
    }
}

pub struct Notes {
    data: std::path::PathBuf,
    vault: Option<Arc<Vault>>,
    access: Mutex<Access>,
    /// `access.json` was refused when it was read: nothing is written over it
    access_unsafe: bool,
}

impl Notes {
    /// The notes in `<data>/notes` and `<data>/access.json`. A vault that cannot be opened leaves the commands answering
    /// `notes_unavailable`; an `access.json` that is refused leaves nobody seeing anything.
    pub fn at(data: &Path) -> Self {
        Self::with(data, Vault::open(data, None).ok().map(Arc::new))
    }

    /// [`Notes::at`] that reads the folder on its own thread (the app's start does not wait for a big vault): until it
    /// has, the page and the chats answer `note_indexing` / see no note.
    pub fn in_background(data: &Path) -> Self {
        Self::with(data, Vault::open_background(data, None).ok())
    }

    fn with(data: &Path, vault: Option<Arc<Vault>>) -> Self {
        let (access, access_unsafe) = match Access::load(data) {
            Ok(a) => (a, false),
            Err(_) => (Access::default(), true),
        };
        let notes = Self { data: data.to_owned(), vault, access: Mutex::new(access), access_unsafe };
        notes.bring_back_aside();
        notes
    }

    /// Default, then every bot of `bots.json` that is not being deleted, by its id (S33 B2). A refused `bots.json` leaves
    /// Default alone: no bot's rule can be shown or set until the file is fixed (G2).
    fn bots(&self) -> Vec<BotInfo> {
        let own = crate::bots::Bots::at(&self.data).list().unwrap_or_default();
        let default = BotInfo { agent: DEFAULT_AGENT.into(), label: "Default".into() };
        std::iter::once(default).chain(own.into_iter().filter(|b| !b.deleting).map(|b| BotInfo { agent: b.id, label: b.name })).collect()
    }

    /// The app's data folder
    pub(crate) fn data(&self) -> &Path {
        &self.data
    }

    /// The vault, for the context builder (L2): one vault in the app
    pub fn vault(&self) -> Option<Arc<Vault>> {
        self.vault.clone()
    }

    /// What chats read their notes from (L2): this vault and these rules, so the page and the chats never disagree. `None`
    /// when the vault could not be opened: then no chat gets a note.
    pub fn source(self: &Arc<Self>) -> Option<Arc<dyn NoteSource>> {
        let vault = self.vault.clone()?;
        Some(Arc::new(Source { notes: self.clone(), vault }))
    }

    /// The rules as they are now
    pub fn access(&self) -> Access {
        self.access.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn v(&self) -> Result<&Vault, NotesError> {
        self.vault.as_deref().ok_or(NotesError::Unavailable)
    }

    fn item(access: &Access, bots: &[BotInfo], secret: &HashSet<String>, s: Summary) -> NoteItem {
        let flagged = secret.contains(&s.id);
        let note = NoteRef { id: &s.id, folder: &s.folder };
        let seen_by = if flagged {
            vec![]
        } else {
            bots.iter().filter_map(|b| access.rule_level(&b.agent, &note).map(|level| Seen { agent: b.agent.clone(), level })).collect()
        };
        NoteItem { shared: access.shared.contains(&s.id), flagged, seen_by, summary: s }
    }

    pub fn list(&self, refresh: bool) -> Result<Listing, NotesError> {
        let v = self.v()?;
        if !v.ready() {
            return Err(VaultError::Indexing.into());
        }
        if refresh {
            v.reindex()?;
        }
        let (access, secret, bots) = (self.access(), v.secret_ids(), self.bots());
        let notes: Vec<NoteItem> = v.owner_list().into_iter().map(|s| Self::item(&access, &bots, &secret, s)).collect();
        let bytes = notes.iter().map(|n| n.summary.size).sum();
        Ok(Listing { notes, bots, bytes, limit: crate::vault::VAULT_BYTES, truncated: v.truncated(), unread: v.unread(), linked: v.linked(), access_unsafe: self.access_unsafe })
    }

    pub fn get(&self, id: &str) -> Result<NoteFull, NotesError> {
        let v = self.v()?;
        let Note { summary, body } = v.owner_get(id)?;
        Ok(NoteFull { item: Self::item(&self.access(), &self.bots(), &v.secret_ids(), summary), body })
    }

    /// A new note: shared with nobody, in any category
    pub fn create(&self, folder: &str, title: &str, tags: &[String], body: &str) -> Result<Summary, NotesError> {
        Ok(self.v()?.create(folder, title, tags, body)?)
    }

    pub fn update(&self, id: &str, base_rev: &str, title: &str, tags: &[String], body: &str) -> Result<Summary, NotesError> {
        Ok(self.v()?.update(id, base_rev, title, tags, body)?)
    }

    /// Removes the note, then every rule, share, label and chat narrowing that named it. Its engine ceiling stays: a chat
    /// that was sent the text must still not move to an engine that may not have it ([`Vault::first_hidden`]). If
    /// `access.json` cannot be written the note is still gone (a rule for an id nobody has grants nothing).
    pub fn delete(&self, id: &str) -> Result<Summary, NotesError> {
        let note = self.v()?.delete(id)?;
        if !self.access_unsafe {
            let mut access = self.access.lock().unwrap_or_else(|e| e.into_inner());
            let mut next = access.clone();
            next.rules.retain(|r| !(r.kind == Kind::Note && r.target == id));
            next.shared.remove(id);
            next.labels.remove(id);
            for ids in next.chat_narrow.values_mut() {
                ids.retain(|i| i != id);
            }
            if next != *access && next.save(&self.data).is_ok() {
                *access = next;
            }
        }
        Ok(note)
    }

    /// The Undo of [`Notes::delete`] (`Vault::restore`): a new id, so no rule or share of the old one comes back. The engine
    /// ceiling does, and is saved for the new id before the file is back: no copy without it can be there, and a failed
    /// save leaves the Undo to press again. With a refused `access.json` the note comes back under its old id instead: the
    /// delete wrote nothing there, so what the file says of that id is still all of it, and nothing is read or written.
    pub fn restore(&self, id: &str) -> Result<Summary, NotesError> {
        let v = self.v()?;
        // the same answer `delete` went by: set at the start, whatever the file is like now
        if self.access_unsafe {
            return Ok(v.restore_as_before(id)?);
        }
        if let Some(new) = v.restore_id(id) {
            let mut access = self.access.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ceiling) = access.engines.get(id).cloned() {
                let mut next = access.clone();
                next.engines.insert(new, ceiling);
                self.put(&mut access, next)?;
            }
        }
        Ok(v.restore(id)?)
    }

    pub fn search(&self, query: &str) -> Result<Vec<Hit>, NotesError> {
        Ok(self.v()?.owner_search(query))
    }

    pub fn backlinks(&self, id: &str) -> Result<Backlinks, NotesError> {
        Ok(self.v()?.owner_backlinks(id)?)
    }

    /// Writes `next` and, only if that worked, makes it the rules in memory (the file and the memory never differ)
    fn put(&self, access: &mut Access, next: Access) -> Result<(), NotesError> {
        if self.access_unsafe {
            return Err(NotesError::AccessUnsafe);
        }
        next.save(&self.data)?;
        *access = next;
        Ok(())
    }

    /// S33 DS2: removes the rules whose subject is exactly bot `agent`. An `access.json` that is refused, now or when it was
    /// read, is left as it is and nothing is removed.
    pub(crate) fn forget_bot(&self, agent: &str) -> Result<(), NotesError> {
        let mut access = self.access.lock().unwrap_or_else(|e| e.into_inner());
        if self.access_unsafe || Access::load(&self.data).is_err() {
            return Err(NotesError::AccessUnsafe);
        }
        let subject = format!("agent:{agent}");
        let mut next = access.clone();
        next.rules.retain(|r| r.subject != subject);
        if next != *access {
            self.put(&mut access, next)?;
        }
        Ok(())
    }

    /// Shares a note (the rules of its category reach it) or stops sharing it
    pub fn share(&self, id: &str, shared: bool) -> Result<NoteItem, NotesError> {
        let v = self.v()?;
        let summary = v.owner_summary(id)?;
        let mut access = self.access.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = access.clone();
        let changed = if shared { next.shared.insert(id.to_owned()) } else { next.shared.remove(id) };
        if changed {
            if next.shared.len() > MAX_RULES {
                return Err(VaultError::TooBig.into());
            }
            self.put(&mut access, next)?;
        }
        Ok(Self::item(&access, &self.bots(), &v.secret_ids(), summary))
    }

    pub fn access_get(&self) -> AccessView {
        let (access, bots) = (self.access(), self.bots());
        let rules = access
            .rules
            .iter()
            .filter(|r| matches!(r.kind, Kind::Folder | Kind::Note))
            .filter_map(|r| {
                let agent = r.subject.strip_prefix("agent:")?;
                bots.iter().any(|b| b.agent == agent).then(|| RuleView { agent: agent.into(), kind: r.kind, target: r.target.clone(), level: r.level })
            })
            .collect();
        AccessView { bots, rules, access_unsafe: self.access_unsafe }
    }

    /// Sets what `agent` gets of a category (`folder`, which must hold a note now) or of one note. `never` removes the
    /// rule. A category rule reaches the notes in it that are shared, and no others.
    pub fn access_set(&self, agent: &str, kind: SetKind, target: &str, level: Setting) -> Result<AccessView, NotesError> {
        let v = self.v()?;
        if !self.bots().iter().any(|b| b.agent == agent) {
            return Err(NotesError::Invalid);
        }
        let (kind, target) = match kind {
            SetKind::Note => {
                v.owner_summary(target)?;
                (Kind::Note, target.to_owned())
            }
            SetKind::Folder => {
                let folder = crate::vault::nfc(target).trim_matches('/').to_owned();
                if folder.is_empty() || !v.owner_list().iter().any(|s| s.folder == folder || s.folder.strip_prefix(&folder).is_some_and(|r| r.starts_with('/'))) {
                    return Err(NotesError::Invalid);
                }
                (Kind::Folder, folder)
            }
        };
        let subject = format!("agent:{agent}");
        {
            let mut access = self.access.lock().unwrap_or_else(|e| e.into_inner());
            let mut next = access.clone();
            next.rules.retain(|r| !(r.subject == subject && r.kind == kind && r.target == target));
            let level = match level {
                Setting::Always => Some(Level::Always),
                Setting::Relevant => Some(Level::Relevant),
                Setting::Never => None,
            };
            if let Some(level) = level {
                if next.rules.len() >= MAX_RULES {
                    return Err(VaultError::TooBig.into());
                }
                next.rules.push(Rule { subject, kind, target, mode: Mode::Read, level });
            }
            if next != *access {
                self.put(&mut access, next)?;
            }
        }
        Ok(self.access_get())
    }

    /// What `agent` is given, by the rules: the notes at each level
    pub fn access_preview(&self, agent: &str) -> Result<Preview, NotesError> {
        let v = self.v()?;
        if !self.bots().iter().any(|b| b.agent == agent) {
            return Err(NotesError::Invalid);
        }
        let (access, secret) = (self.access(), v.secret_ids());
        let (mut always, mut relevant) = (vec![], vec![]);
        for s in v.owner_list() {
            if secret.contains(&s.id) {
                continue;
            }
            match access.rule_level(agent, &NoteRef { id: &s.id, folder: &s.folder }) {
                Some(Level::Always) => always.push(s),
                Some(Level::Relevant) => relevant.push(s),
                None => {}
            }
        }
        let (always_bytes, titles_bytes) = (always.iter().map(|s| s.size).sum(), relevant.iter().map(|s| s.title.len() as u64).sum());
        Ok(Preview { always, relevant, always_bytes, titles_bytes })
    }
}

// ---- Tauri commands ----

/// `work` on the notes, off the async runtime (it reads and writes files)
async fn on_notes<T: Send + 'static>(notes: Arc<Notes>, work: impl FnOnce(&Notes) -> Result<T, NotesError> + Send + 'static) -> Result<T, ErrorPayload> {
    tauri::async_runtime::spawn_blocking(move || work(&notes))
        .await
        .map_err(|_| ErrorPayload::from(NotesError::Unavailable))?
        .map_err(ErrorPayload::from)
}

type State<'a> = tauri::State<'a, Arc<Notes>>;

#[tauri::command]
pub async fn note_list(state: State<'_>, refresh: Option<bool>) -> Result<Listing, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.list(refresh.unwrap_or(false))).await
}

#[tauri::command]
pub async fn note_get(state: State<'_>, id: String) -> Result<NoteFull, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.get(&id)).await
}

#[tauri::command]
pub async fn note_create(state: State<'_>, folder: String, title: String, tags: Vec<String>, body: String) -> Result<Summary, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.create(&folder, &title, &tags, &body)).await
}

/// The undo of a delete, by the deleted note's id alone: the screen sends no text (see [`Notes::restore`])
#[tauri::command]
pub async fn note_restore(state: State<'_>, id: String) -> Result<Summary, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.restore(&id)).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn note_update(state: State<'_>, id: String, base_rev: String, title: String, tags: Vec<String>, body: String) -> Result<Summary, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.update(&id, &base_rev, &title, &tags, &body)).await
}

#[tauri::command]
pub async fn note_delete(state: State<'_>, id: String) -> Result<Summary, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.delete(&id)).await
}

#[tauri::command]
pub async fn note_search(state: State<'_>, query: String) -> Result<Vec<Hit>, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.search(&query)).await
}

#[tauri::command]
pub async fn note_backlinks(state: State<'_>, id: String) -> Result<Backlinks, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.backlinks(&id)).await
}

#[tauri::command]
pub async fn note_share(state: State<'_>, id: String, shared: bool) -> Result<NoteItem, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.share(&id, shared)).await
}

#[tauri::command]
pub async fn access_get(state: State<'_>) -> Result<AccessView, ErrorPayload> {
    on_notes(state.inner().clone(), |n| Ok(n.access_get())).await
}

#[tauri::command]
pub async fn access_set(state: State<'_>, agent: String, kind: SetKind, target: String, level: Setting) -> Result<AccessView, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.access_set(&agent, kind, &target, level)).await
}

#[tauri::command]
pub async fn access_preview(state: State<'_>, agent: String) -> Result<Preview, ErrorPayload> {
    on_notes(state.inner().clone(), move |n| n.access_preview(&agent)).await
}

#[cfg(test)]
mod tests;
