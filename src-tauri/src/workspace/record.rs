//! Which folder chats are the app's (rule 2): the folder chats of the app's chat index ([`crate::store`]).

use super::*;
use crate::engine::EngineId;
use crate::store::{ChatIndex, Entry};

/// The app's folder chats: `(thread id, real folder path)`, kept in the chat index (`<app data>/chat-index/chats.json`:
/// a private folder, 0700, and a private file, 0600). This record, never `thread/list`, decides which folder chats are
/// the app's. A file that is not exactly what the app writes is refused, and never overwritten. The S10 record
/// (`folder-chats/record.json`) is read once into the index when there is none yet, and never changed.
pub struct FolderRecord {
    index: Arc<ChatIndex>,
}

impl FolderRecord {
    pub fn at(app_data: &Path) -> Self {
        Self { index: Arc::new(ChatIndex::at(app_data)) }
    }

    /// The chat index this record is a view of (the app's text chats are in it too)
    pub fn index(&self) -> Arc<ChatIndex> {
        self.index.clone()
    }

    /// The folder chats, oldest first
    fn folder_chats(&self) -> Result<Vec<(Entry, PathBuf)>, CodexError> {
        // a Claude folder chat (S17) is not a Codex folder chat: no Codex list, open or remove ever sees it
        Ok(self.index.all()?.into_iter().filter(|e| e.engine == EngineId::Codex).filter_map(|e| e.folder.clone().map(|f| (e, f))).collect())
    }

    /// Every recorded folder chat, newest first
    pub fn chats(&self) -> Result<Vec<(String, PathBuf)>, CodexError> {
        Ok(self.folder_chats()?.into_iter().rev().filter(|(e, _)| !e.archived).map(|(e, f)| (e.chat, f)).collect())
    }

    /// The ownership record can lag Codex after a lost reply or failed write.
    /// The active and archived lists take status from Codex.
    pub(crate) fn owned(&self) -> Result<Vec<(String, PathBuf)>, CodexError> {
        Ok(self.folder_chats()?.into_iter().rev().map(|(e, f)| (e.chat, f)).collect())
    }

    /// The recorded folder of `thread`
    pub fn folder_of(&self, thread: &str) -> Result<Option<PathBuf>, CodexError> {
        Ok(self.location(thread)?.filter(|(_, archived)| !archived).map(|(folder, _)| folder))
    }

    pub(crate) fn location(&self, thread: &str) -> Result<Option<(PathBuf, bool)>, CodexError> {
        Ok(self.folder_chats()?.into_iter().find(|(e, _)| e.chat == thread).map(|(e, f)| (f, e.archived)))
    }

    /// Whether one more folder chat in `folder` fits (checked before its process starts): [`CodexError::IndexFull`] if not
    pub fn check_room(&self, folder: &Path) -> Result<(), CodexError> {
        self.index.check_room(folder)
    }

    pub fn add(&self, thread: &str, folder: &Path) -> Result<(), CodexError> {
        self.index.put(Entry::codex_folder(thread, folder))
    }

    /// [`FolderRecord::add`] for a chat with the memory tools (S28): its row says whether it has held outside content
    pub(super) fn add_with_memory(&self, thread: &str, folder: &Path, tainted: bool) -> Result<(), CodexError> {
        self.index.put(Entry::codex_folder(thread, folder).tracked().with_tainted(tainted))
    }

    pub fn remove(&self, thread: &str) -> Result<(), CodexError> {
        self.index.remove_folder(thread)
    }

    /// Prepare the private replacement before asking Codex. Failed RPCs leave
    /// the original record in place. The final rename publishes the change.
    pub(crate) fn change_after(&self, thread: &str, archived: Option<bool>, change: impl FnOnce() -> Result<(), CodexError>) -> Result<(), CodexError> {
        self.index.change_folder_after(thread, archived, change)
    }
}
