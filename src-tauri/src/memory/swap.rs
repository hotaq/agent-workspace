//! S34: a change of several memories, in one or both stores, checked and written under both stores' locks, so nothing
//! can happen between the check and the write. The same call takes it back: [`swap`] returns the reverse change.
//! This is the only code that holds both locks, always the owner's first.

use super::{Memory, MemoryError, Note, PINS_PER_SCOPE, Prov, SCOPE_BYTES, Scope, clean, note_bytes, tools};

/// One record. Its store is the model's when it has a source (`by`), else the owner's.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub scope: Scope,
    /// What must be there now, every field. `None`: the id of `after` must not be there.
    pub before: Option<Note>,
    /// What to leave. `None`: removed. Equal to `before`: only checked.
    pub after: Option<Note>,
    /// Where in the scope a new or returning record goes (the end when past it)
    pub at: usize,
}

/// Why nothing was written
#[derive(Debug, Clone, PartialEq)]
pub enum ChangeError {
    /// A record is not as expected: somebody changed it since
    Changed,
    /// The store refused it (full, a cap, a file it cannot use)
    Memory(MemoryError),
}

impl From<MemoryError> for ChangeError {
    fn from(e: MemoryError) -> Self {
        Self::Memory(e)
    }
}

struct File<'a> {
    store: &'a Memory,
    scope: Scope,
    old: Vec<Note>,
    new: Vec<Note>,
}

impl File<'_> {
    fn removes(&self) -> bool {
        self.old.iter().any(|o| !self.new.iter().any(|n| n.id == o.id))
    }

    fn adds(&self) -> bool {
        self.new.iter().any(|n| !self.old.contains(n))
    }
}

/// Does every step of `change`, or none of it, and returns the change that undoes it
pub fn swap(owner: &Memory, model: &Memory, change: &[Step]) -> Result<Vec<Step>, ChangeError> {
    if owner.model || !model.model {
        return Err(MemoryError::BadArguments.into());
    }
    let _owner = owner.hold(&Scope::All)?;
    let _model = model.hold(&Scope::All)?;

    // both stores' files of every scope named: the pin cap counts the two together
    let mut files: Vec<File> = vec![];
    for step in change {
        if !files.iter().any(|f| f.scope == step.scope) {
            for store in [owner, model] {
                let old = store.read(&step.scope)?;
                files.push(File { store, scope: step.scope.clone(), new: old.clone(), old });
            }
        }
    }

    let mut back = vec![];
    for step in change {
        let Some(record) = step.after.as_ref().or(step.before.as_ref()) else { return Err(MemoryError::BadArguments.into()) };
        let file = files.iter_mut().find(|f| f.scope == step.scope && f.store.model == record.by.is_some()).ok_or(MemoryError::BadArguments)?;
        let found = file.new.iter().position(|n| n.id == record.id);
        if found.map(|i| &file.new[i]) != step.before.as_ref() {
            return Err(ChangeError::Changed);
        }
        let mut at = found.unwrap_or(step.at);
        if step.after != step.before {
            file.store.bot_ok(&step.scope)?;
            if let Some(after) = &step.after {
                // never a record the next read would refuse
                let source_ok = after.by.as_ref().is_none_or(|by| Prov::engine_ok(&by.engine) && Prov::chat_ok(&by.chat_id));
                if clean(&after.text)? != after.text || !Note::id_ok(&after.id) || !source_ok {
                    return Err(MemoryError::BadArguments.into());
                }
            }
            match (found, &step.after) {
                (Some(i), Some(after)) => file.new[i] = after.clone(),
                (Some(i), None) => {
                    file.new.remove(i);
                }
                (None, Some(after)) => {
                    at = step.at.min(file.new.len());
                    file.new.insert(at, after.clone());
                }
                (None, None) => {}
            }
        }
        back.push(Step { scope: step.scope.clone(), before: step.after.clone(), after: step.before.clone(), at });
    }
    back.reverse(); // records go back to their places in the opposite order

    // caps: refused only for what this change makes bigger
    for f in &files {
        let tagged = |n: &[Note]| n.iter().filter(|n| n.by.as_ref().is_some_and(|b| b.outside)).count();
        if note_bytes(&f.new) > SCOPE_BYTES {
            return Err(MemoryError::ScopeFull.into());
        }
        if f.store.model
            && ((f.new.len() > tools::MODEL_PER_SCOPE && f.new.len() > f.old.len()) || (tagged(&f.new) > tools::TAGGED_PER_SCOPE && tagged(&f.new) > tagged(&f.old)))
        {
            return Err(MemoryError::ModelFull.into());
        }
        let pins = |new: bool| files.iter().filter(|o| o.scope == f.scope).flat_map(|o| if new { &o.new } else { &o.old }).filter(|n| n.pinned).count();
        if pins(true) > PINS_PER_SCOPE && pins(true) > pins(false) {
            return Err(MemoryError::PinLimit.into());
        }
    }

    // two files cannot be written as one: what is new goes first and what is removed last, so a crash leaves a double,
    // never a loss
    files.retain(|f| f.old != f.new);
    files.sort_by_key(|f| (f.removes(), !f.adds()));
    for (i, f) in files.iter().enumerate() {
        if let Err(e) = f.store.write(&f.scope, &f.new) {
            // never half done: what this call already wrote is put back, the newest first
            for done in files[..i].iter().rev() {
                let _ = done.store.write(&done.scope, &done.old);
            }
            return Err(e.into());
        }
    }
    Ok(back)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    struct Lab {
        dir: std::path::PathBuf,
        owner: Arc<Memory>,
        model: Arc<Memory>,
    }

    impl Lab {
        fn new() -> Self {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!("s34-swap-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self { owner: Arc::new(Memory::at(&dir)), model: Arc::new(Memory::model_at(&dir)), dir }
        }

        fn all(&self) -> (Vec<Note>, Vec<Note>) {
            (self.owner.list(&Scope::All).unwrap().notes, self.model.list(&Scope::All).unwrap().notes)
        }

        /// A pinned owner memory and a pinned, tagged model memory
        fn pair(&self) -> (Note, Note) {
            let a = self.owner.add(&Scope::All, "tests run with pnpm").unwrap();
            let b = self.model.add_model(&Scope::All, "run tests with npm", "claude", "chat-1", true).unwrap();
            (self.owner.set_pinned(&Scope::All, &a.id, true, 0).unwrap(), self.model.set_pinned(&Scope::All, &b.id, true, 1).unwrap())
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn step(before: Option<&Note>, after: Option<&Note>) -> Step {
        Step { scope: Scope::All, before: before.cloned(), after: after.cloned(), at: usize::MAX }
    }

    #[test]
    fn undo_gives_back_every_value_and_its_place() {
        let lab = Lab::new();
        let (a, b) = lab.pair();
        let c = lab.model.add_model(&Scope::All, "another one", "codex", "chat-2", false).unwrap();
        let before = lab.all();
        let back = swap(&lab.owner, &lab.model, &[step(Some(&a), Some(&a)), step(Some(&b), None)]).unwrap();
        assert_eq!(lab.all(), (vec![a.clone()], vec![c]));
        swap(&lab.owner, &lab.model, &back).unwrap();
        // the model memory is back with its id, text, date, source, outside tag, pin and place
        assert_eq!(lab.all(), before);
    }

    #[test]
    fn a_changed_source_or_a_later_edit_writes_nothing() {
        let lab = Lab::new();
        let (a, b) = lab.pair();
        let merge = [step(Some(&a), Some(&a)), step(Some(&b), None)];
        lab.owner.edit(&Scope::All, &a.id, "tests run with bun").unwrap();
        let now = lab.all();
        assert_eq!(swap(&lab.owner, &lab.model, &merge), Err(ChangeError::Changed));
        assert_eq!(lab.all(), now);

        let a = now.0[0].clone();
        let back = swap(&lab.owner, &lab.model, &[step(Some(&a), Some(&a)), step(Some(&b), None)]).unwrap();
        lab.owner.edit(&Scope::All, &a.id, "tests run with deno").unwrap();
        let now = lab.all();
        assert_eq!(swap(&lab.owner, &lab.model, &back), Err(ChangeError::Changed));
        assert_eq!(lab.all(), now);
    }

    #[test]
    fn a_change_that_fails_at_the_second_file_is_not_half_done() {
        let lab = Lab::new();
        let (a, b) = lab.pair();
        let mut kept = a.clone();
        kept.pinned = false;
        let before = lab.all();
        lab.model.fail_write.store(true, Ordering::Relaxed);
        assert!(matches!(swap(&lab.owner, &lab.model, &[step(Some(&a), Some(&kept)), step(Some(&b), None)]), Err(ChangeError::Memory(_))));
        assert_eq!(lab.all(), before);
    }

    #[test]
    fn caps_refuse_the_whole_change() {
        let lab = Lab::new();
        let (a, b) = lab.pair();
        let back = swap(&lab.owner, &lab.model, &[step(Some(&a), None), step(Some(&b), None)]).unwrap();
        for i in 0..PINS_PER_SCOPE {
            let n = lab.owner.add(&Scope::All, &format!("pinned {i}")).unwrap();
            lab.owner.set_pinned(&Scope::All, &n.id, true, 0).unwrap();
        }
        let now = lab.all();
        assert_eq!(swap(&lab.owner, &lab.model, &back), Err(ChangeError::Memory(MemoryError::PinLimit)));
        assert_eq!(lab.all(), now);
        for i in 0..tools::MODEL_PER_SCOPE {
            lab.model.add_model(&Scope::All, &format!("model {i}"), "codex", "c", false).unwrap();
        }
        let more = Note { id: "0123456789abcdef".into(), pinned: false, ..b };
        assert_eq!(swap(&lab.owner, &lab.model, &[step(None, Some(&more))]), Err(ChangeError::Memory(MemoryError::ModelFull)));
    }

    /// What the next read would refuse is never written
    #[test]
    fn a_record_the_store_could_not_read_back_is_refused() {
        let lab = Lab::new();
        let (a, b) = lab.pair();
        let before = lab.all();
        let new = Note { id: "0123456789abcdef".into(), pinned: false, ..b.clone() };
        let by = |f: fn(&mut Prov)| {
            let mut note = new.clone();
            f(note.by.as_mut().unwrap());
            note
        };
        let bad = [
            step(None, Some(&Note { id: "not-an-id".into(), ..new.clone() })),
            step(None, Some(&by(|p| p.engine = "Codex".into()))),
            step(None, Some(&by(|p| p.chat_id = "two words".into()))),
            step(Some(&a), Some(&Note { text: "  spaced  ".into(), ..a.clone() })),
        ];
        for one in bad {
            assert_eq!(swap(&lab.owner, &lab.model, &[one]), Err(ChangeError::Memory(MemoryError::BadArguments)));
        }
        assert_eq!(lab.all(), before);
        // over 8 KiB of text in a scope, and over 10 tagged memories
        let many = |by: Option<Prov>, count: usize, text: &str| -> Vec<Step> {
            (0..count).map(|i| step(None, Some(&Note { id: format!("{i:016x}"), text: format!("{i} {text}"), updated_at: 1, by: by.clone(), pinned: false }))).collect()
        };
        assert_eq!(swap(&lab.owner, &lab.model, &many(None, 40, "word ".repeat(60).trim())), Err(ChangeError::Memory(MemoryError::ScopeFull)));
        assert_eq!(swap(&lab.owner, &lab.model, &many(b.by.clone(), tools::TAGGED_PER_SCOPE, "tagged")), Err(ChangeError::Memory(MemoryError::ModelFull)));
        assert_eq!(lab.all(), before);
    }

    /// A step that would move a record to another id or store finds nothing that equals `before`
    #[test]
    fn a_record_never_changes_its_id_or_store() {
        let lab = Lab::new();
        let (a, b) = lab.pair();
        let before = lab.all();
        for after in [Note { id: "0123456789abcdef".into(), ..a.clone() }, Note { id: b.id.clone(), ..a.clone() }, Note { by: b.by.clone(), ..a.clone() }] {
            assert_eq!(swap(&lab.owner, &lab.model, &[step(Some(&a), Some(&after))]), Err(ChangeError::Changed));
        }
        assert_eq!(lab.all(), before);
    }

    /// What is new is written before what is removed: a stop in between leaves a double, never a loss
    #[test]
    fn what_is_new_is_written_first() {
        let lab = Lab::new();
        let (a, b) = lab.pair();
        let new = Note { id: "0123456789abcdef".into(), text: "use pnpm".into(), pinned: false, ..b };
        lab.owner.fail_write.store(true, Ordering::Relaxed);
        let written = lab.model.changes();
        assert!(swap(&lab.owner, &lab.model, &[step(Some(&a), None), step(None, Some(&new))]).is_err());
        assert_eq!(lab.model.changes(), written + 2, "written, then put back");
        // the removal came second: the model store was written and put back, the owner's memory never left
        assert_eq!(lab.all(), (vec![a], vec![lab.model.list(&Scope::All).unwrap().notes[0].clone()]));
    }

    #[test]
    fn the_owners_lock_is_taken_before_the_models() {
        let lab = Lab::new();
        let (a, _) = lab.pair();
        let held = lab.owner.hold(&Scope::All).unwrap();
        let (owner, model) = (lab.owner.clone(), lab.model.clone());
        let check = std::thread::spawn(move || swap(&owner, &model, &[step(Some(&a), Some(&a))]));
        std::thread::sleep(std::time::Duration::from_millis(100));
        // the change waits for the owner's lock and holds nothing of the model store meanwhile
        assert!(!check.is_finished() && lab.model.lock.try_lock().is_ok());
        drop(held);
        assert!(check.join().unwrap().is_ok());
    }
}
