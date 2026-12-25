//! S34 "Write nothing if anything changed": a note's file is moved aside, compared, and only then removed or replaced.
//! Everything here runs while the vault's write lock is held, by one [`Writer`]. No name is ever taken from another file.

use super::*;

/// The start of a name this file gives: `.links-aside-<note id>-<nonce>`. Hidden, so never read as a note.
const PREFIX: &str = ".links-aside-";

/// Renames within one folder, only if nothing has the new name
pub(super) fn rename_new(dir: &OwnedFd, from: &str, to: &str) -> io::Result<()> {
    let (from, to, fd) = (cstr(from)?, cstr(to)?, dir.as_raw_fd());
    // SAFETY: two NUL-terminated names and a descriptor we own
    #[cfg(target_vendor = "apple")]
    let done = unsafe { libc::renameatx_np(fd, from.as_ptr(), fd, to.as_ptr(), libc::RENAME_EXCL) };
    // SAFETY: as above
    #[cfg(not(target_vendor = "apple"))]
    let done = unsafe { libc::renameat2(fd, from.as_ptr(), fd, to.as_ptr(), libc::RENAME_NOREPLACE) };
    if done == 0 { Ok(()) } else { Err(last()) }
}

fn sync(dir: &OwnedFd) {
    if let Ok(d) = dir.try_clone() {
        let _ = File::from(d).sync_all();
    }
}

/// A note as it is on disk now. No `Debug`: it holds the text.
pub(crate) struct Now {
    pub dirs: Vec<String>,
    pub folder: String,
    pub title: String,
    pub tags: Vec<String>,
    /// The header has more than the title and the tags ([`more_header`])
    pub more: bool,
    pub body: String,
    pub rev: String,
    pub bytes: Vec<u8>,
    /// When the file last changed
    pub changed: (i64, i64),
}

/// A note's file while it is aside
pub(crate) struct Aside {
    id: String,
    name: String,
    dir: OwnedFd,
    entry: Arc<Entry>,
    /// Of the file as it is aside; `None` if it cannot be read
    rev: Option<String>,
}

impl Aside {
    /// Whether what was moved aside is revision `rev`
    pub fn is(&self, rev: &str) -> bool {
        self.rev.as_deref() == Some(rev)
    }
}

/// The vault's write lock, for a change of more than one file
pub(crate) struct Writer<'a> {
    vault: &'a Vault,
    index: std::sync::MutexGuard<'a, Index>,
    _lock: OwnedFd,
}

impl Vault {
    pub(crate) fn writer(&self) -> Result<Writer<'_>, VaultError> {
        let (index, _lock) = self.hold()?;
        Ok(Writer { vault: self, index, _lock })
    }
}

impl Writer<'_> {
    pub fn read(&self, id: &str) -> Result<Now, VaultError> {
        let e = self.index.notes.get(id).ok_or_else(|| Vault::missing(&self.index, id))?;
        let why = |err: io::Error| if err.kind() == io::ErrorKind::NotFound { VaultError::NotFound } else { VaultError::Unreadable };
        let dir = dirs_at(&self.vault.root, &e.dirs, false).map_err(why)?;
        let mut file = file_at(dir.as_raw_fd(), &format!("{id}.md"), self.vault.limits.note).map_err(why)?;
        let stamp = file.metadata().map(|m| stamp_of(&m)).map_err(why)?;
        let mut bytes = vec![];
        (&mut file).take(self.vault.limits.note + 1).read_to_end(&mut bytes).map_err(why)?;
        let (p, rev, _) = Vault::parsed(&bytes)?;
        Ok(Now { dirs: e.dirs.clone(), folder: e.summary.folder.clone(), title: p.title, tags: p.tags, more: more_header(&bytes), body: p.body, rev, bytes, changed: (stamp.mtime, stamp.nsec) })
    }

    /// The file of note `id` with a new text, under the checks of a save from the Notes page. `gone` is the note that
    /// this change removes: its size is free again.
    pub fn rewritten(&self, id: &str, gone: &str, title: &str, tags: &[String], body: &str) -> Result<Vec<u8>, VaultError> {
        if !self.vault.ready() {
            return Err(VaultError::Indexing);
        }
        if self.index.truncated {
            return Err(VaultError::Truncated);
        }
        if body.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r')) {
            return Err(VaultError::Invalid(Field::Text));
        }
        if looks_secret(body) {
            return Err(VaultError::SecretDetected(Field::Text));
        }
        let text = compose(title, tags, body).into_bytes();
        let freed: u64 = [id, gone].iter().filter_map(|i| self.index.notes.get(*i)).map(|e| e.summary.size).sum();
        let size = text.len() as u64;
        if size > self.vault.limits.note || self.index.total.saturating_sub(freed) + size > self.vault.limits.total {
            return Err(VaultError::TooBig);
        }
        Ok(text)
    }

    /// Whether a file named for `id` is there, as far as the last read saw
    pub fn has(&self, id: &str) -> bool {
        self.index.notes.contains_key(id) || self.index.skipped.contains(id)
    }

    /// The notes whose title reads the same as `title`
    pub fn titled(&self, title: &str) -> std::collections::BTreeSet<String> {
        let key = fold(title);
        self.index.notes.values().filter(|e| fold(&e.summary.title) == key).map(|e| e.summary.id.clone()).collect()
    }

    /// How many other notes have a `[[link]]` to `id`; `None` when that cannot be told (two notes have the title, or the
    /// list lacks notes that are there)
    pub fn link_count(&self, id: &str) -> Option<usize> {
        let index = &*self.index;
        let key = fold(&index.notes.get(id)?.summary.title);
        if index.truncated || index.unopened || index.lacks || self.titled(&key).len() != 1 {
            return None;
        }
        Some(index.notes.values().filter(|e| e.summary.id != id && e.links.contains(&key)).count())
    }

    /// Moves the file of `id` aside. The caller compares it ([`Aside::is`]) and then discards it or puts it back.
    pub fn set_aside(&mut self, id: &str) -> Result<Aside, VaultError> {
        let entry = self.index.notes.get(id).cloned().ok_or(VaultError::Conflict)?;
        let dir = dirs_at(&self.vault.root, &entry.dirs, false).map_err(|_| VaultError::Conflict)?;
        let name = format!("{PREFIX}{id}-{}", crate::workspace::approvals::nonce().ok_or(VaultError::Io)?);
        #[cfg(test)]
        if let Some((_, bytes)) = self.vault.saved_before_aside.lock().unwrap_or_else(|e| e.into_inner()).take_if(|(of, _)| of == id) {
            put_at(&dir, &format!("{id}.md"), &bytes, true).map_err(|_| VaultError::Io)?;
        }
        rename_new(&dir, &format!("{id}.md"), &name).map_err(|e| if e.kind() == io::ErrorKind::NotFound { VaultError::Conflict } else { VaultError::Io })?;
        sync(&dir);
        // a reindex that runs now must start again
        self.index.epoch += 1;
        self.index.notes.remove(id);
        self.index.total = self.index.total.saturating_sub(entry.summary.size);
        let mut bytes = vec![];
        let read = file_at(dir.as_raw_fd(), &name, self.vault.limits.note).and_then(|f| f.take(self.vault.limits.note + 1).read_to_end(&mut bytes));
        let rev = read.ok().map(|_| rev_of(&bytes));
        Ok(Aside { id: id.to_owned(), name, dir, entry, rev })
    }

    /// The file under its own name again; `false` if another file has taken it (then it stays aside, for [`Writer::recover`])
    pub fn put_back(&mut self, aside: &Aside) -> bool {
        if rename_new(&aside.dir, &aside.name, &format!("{}.md", aside.id)).is_err() {
            return false;
        }
        sync(&aside.dir);
        self.index.epoch += 1;
        self.index.total += aside.entry.summary.size;
        self.index.notes.insert(aside.id.clone(), aside.entry.clone());
        true
    }

    /// Removes a file that is aside. If that fails it is brought back at the next start.
    pub fn discard(&mut self, aside: Aside) {
        if let Ok(name) = cstr(&aside.name) {
            // SAFETY: a NUL-terminated name and a descriptor we own
            unsafe { libc::unlinkat(aside.dir.as_raw_fd(), name.as_ptr(), 0) };
            sync(&aside.dir);
        }
    }

    /// Creates the file of `id` with `bytes`, only if there is none; gives its revision
    pub fn create(&mut self, id: &str, dirs: &[String], bytes: &[u8]) -> Result<String, VaultError> {
        if self.has(id) {
            return Err(VaultError::Conflict);
        }
        let parts: Vec<String> = dirs.iter().map(|d| nfc(d)).collect();
        let (dir, disk) = make_dirs(self.vault, &parts).map_err(|_| VaultError::Unsafe)?;
        let e = entry(id, disk, bytes).ok_or(VaultError::Io)?;
        put_at(&dir, &format!("{id}.md"), bytes, false).map_err(|e| if e.kind() == io::ErrorKind::AlreadyExists { VaultError::Conflict } else { VaultError::Io })?;
        #[cfg(test)]
        if self.vault.lost_sync.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(VaultError::Io);
        }
        let rev = e.summary.rev.clone();
        self.index.total += e.summary.size;
        self.index.epoch += 1;
        self.index.notes.insert(id.to_owned(), Arc::new(e));
        Ok(rev)
    }

    /// Brings back every file that was left aside (a stop in the middle of a change). It gets its old name, or a new id if
    /// a file has that name now. `narrow(old, new)` must first make the access file give `new` to nobody, with the engine
    /// limit of `old`; if it cannot, the file stays aside. Returns how many came back; the caller reads the folder again.
    pub fn recover(&mut self, mut narrow: impl FnMut(&str, &str) -> bool) -> usize {
        let (mut ids, mut left) = (HashSet::new(), vec![]);
        if !self.find(&self.vault.root, &mut vec![], &mut ids, &mut left) {
            return 0; // a folder that was not listed may hold a note with the same id
        }
        let mut back = 0;
        for (dirs, name, old) in left {
            let Ok(dir) = dirs_at(&self.vault.root, &dirs, false) else { continue };
            // a plain file of ours with one link, as any note
            if file_at(dir.as_raw_fd(), &name, self.vault.limits.note).is_err() {
                continue;
            }
            let new = if ids.contains(&old) {
                let Some(nonce) = crate::workspace::approvals::nonce() else { continue };
                format!("n_{nonce}")
            } else {
                old.clone()
            };
            if !narrow(&old, &new) || rename_new(&dir, &name, &format!("{new}.md")).is_err() {
                continue;
            }
            sync(&dir);
            self.index.epoch += 1;
            ids.insert(new);
            back += 1;
        }
        back
    }

    /// How many files are still aside: the next start tries them again
    pub fn waiting(&self) -> usize {
        let (mut ids, mut left) = (HashSet::new(), vec![]);
        self.find(&self.vault.root, &mut vec![], &mut ids, &mut left);
        left.len()
    }

    /// Every note id on disk, and every file left aside with its folder and id. Links are not followed.
    fn find(&self, dir: &OwnedFd, parts: &mut Vec<String>, ids: &mut HashSet<String>, left: &mut Vec<(Vec<String>, String, String)>) -> bool {
        let Ok((list, mut whole)) = self.vault.listed(dir) else { return false };
        for (name, kind) in list {
            let kind = if kind == libc::DT_UNKNOWN { kind_at(dir.as_raw_fd(), &name) } else { kind };
            if let Some(rest) = name.strip_prefix(PREFIX) {
                // `<id>-<32 hex>`, the whole name
                let set_aside = rest.split_once('-').filter(|(id, nonce)| is_id(id) && is_id(&format!("n_{nonce}")));
                if kind == libc::DT_REG && let Some((id, _)) = set_aside {
                    left.push((parts.clone(), name.clone(), id.to_owned()));
                }
            } else if name.starts_with('.') {
                continue;
            } else if kind == libc::DT_DIR && parts.len() < MAX_DEPTH {
                let Ok(sub) = dir_at(dir.as_raw_fd(), &name) else {
                    whole = false;
                    continue;
                };
                parts.push(name);
                whole &= self.find(&sub, parts, ids, left);
                parts.pop();
            } else if let Some(id) = name.strip_suffix(".md").filter(|id| is_id(id)) {
                ids.insert(id.to_owned());
            }
        }
        whole
    }
}
