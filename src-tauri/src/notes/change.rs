//! S34 Links, "Changing notes" and "Undo never overwrites": the only way a card removes or rewrites a note. [`Notes::view`]
//! says what would happen, [`Notes::apply`] does it only if that is still true, [`Notes::undo`] takes it back. The screen
//! sends a ref of the run, a text and a choice; ids, access and files are decided here. The commands are
//! [`crate::links::session`]'s.

use super::Notes;
use crate::links::{Card, Kind, Run, Source};
use crate::vault::access::{Access, DEFAULT_AGENT, Entries, Level, NoteRef};
use crate::vault::aside::{Aside, Now, Writer};
use crate::vault::{Vault, VaultError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What the owner asks for; `keep` and `kept` are refs of the card
#[derive(Clone, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Ask {
    /// "Keep this one…": the other note goes, this one is not touched
    Keep { keep: String },
    /// A saved "Edit…": `text` becomes the kept note's text. `keep_access`: `None` takes the preselected choice.
    Edit { kept: String, text: String, keep_access: Option<bool> },
}

/// A bot on one engine that may read a note
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reader {
    pub agent: String,
    pub name: String,
    pub engine: String,
    /// How much it gets of the note in question
    pub level: Option<Level>,
}

/// One note of the confirm view, with its whole text as it is on disk now
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub id: String,
    pub title: String,
    pub folder: String,
    pub tags: Vec<String>,
    /// The header has more lines than title and tags
    pub more: bool,
    pub text: String,
    pub seen_by: Vec<Reader>,
}

/// The confirm view
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub gone: Shown,
    pub kept: Shown,
    /// Notes with a `[[link]]` to the one that goes; `None`: cannot count
    pub links: Option<usize>,
    /// Who can read the removed text now and cannot after
    pub lost: Vec<Reader>,
    /// Who reads the kept note after
    pub after: Vec<Reader>,
    /// Who would newly read the other note's text ("Edit…" that keeps the access)
    pub gained: Vec<Reader>,
    /// The kept note is set to "Not shared"
    pub unshare: bool,
    /// The kept note's new text ("Edit…")
    pub text: Option<String>,
}

/// What "Edit…" starts from
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    /// The ref of the kept note
    pub kept: String,
    /// The kept note has a reader the other has not: "Not shared" is preselected
    pub widens: bool,
    /// The note that stays; its text is what the field starts with
    pub into: Shown,
    /// The note that goes
    pub from: Shown,
    /// Who would newly read the other's text if the new text keeps the access
    pub gained: Vec<Reader>,
}

/// Why nothing (or, for an Undo, nothing more) was written
#[derive(Debug, Clone, PartialEq)]
pub enum ChangeError {
    /// The card does not offer this
    NotAllowed,
    /// A note has an unsaved edit on the Notes page
    Unsaved,
    /// A note is not as it was read, or as the change left it
    Changed,
    /// Who reads the notes differs from what was shown: show this view instead
    Again(Box<View>),
    /// Another program saved a note at that moment: both files are kept
    BothKept,
    /// A note with the removed id exists (Undo)
    IdTaken,
    /// Another note took the removed title (Undo)
    TitleTaken,
    /// `access.json` or `bots.json` cannot be read or saved
    Access,
    Vault(VaultError),
}

impl From<VaultError> for ChangeError {
    fn from(e: VaultError) -> Self {
        match e {
            VaultError::Conflict | VaultError::NotFound => Self::Changed,
            e => Self::Vault(e),
        }
    }
}

/// One change of notes, for its Undo. Only in memory. No `Debug` or `Serialize`: it holds note texts.
pub struct NoteStep {
    gone: String,
    gone_dirs: Vec<String>,
    gone_bytes: Vec<u8>,
    gone_title: String,
    gone_was: Entries,
    /// Notes that had the removed title before the change
    same_title: BTreeSet<String>,
    kept: String,
    kept_dirs: Vec<String>,
    kept_folder: String,
    /// The old file, if the change rewrote it
    kept_bytes: Option<Vec<u8>>,
    rev_before: String,
    rev_after: String,
    kept_was: Entries,
    kept_left: Entries,
    /// Undo steps that are done
    done: u8,
    /// Undo tried to make the removed note's file and was told it failed
    tried: bool,
}

/// A card's note as the run read it
struct Read<'a> {
    reference: &'a str,
    id: &'a str,
    folder: &'a str,
    rev: &'a str,
    entries: &'a Entries,
}

/// The two notes of a card that offers a change of notes
fn pair<'a>(run: &'a Run, card: &'a Card) -> Result<[Read<'a>; 2], ChangeError> {
    let read: Vec<Read> = card
        .refs
        .iter()
        .filter_map(|r| match &run.items.iter().find(|i| &i.reference == r)?.source {
            Source::Note { id, folder, rev, entries, .. } => Some(Read { reference: r, id, folder, rev, entries }),
            Source::Memory { .. } => None,
        })
        .collect();
    let offered = matches!(card.kind, Kind::Duplicate | Kind::Conflict) && card.refs.len() == 2;
    match <[Read; 2]>::try_from(read) {
        Ok([a, b]) if offered && a.id != b.id => Ok([a, b]),
        _ => Err(ChangeError::NotAllowed),
    }
}

/// The note, if it and what is said about it are what the run read
fn still(w: &Writer, access: &Access, read: &Read) -> Result<Now, ChangeError> {
    let now = w.read(read.id)?;
    if now.rev != read.rev || now.folder != read.folder || access.entries(read.id) != *read.entries {
        return Err(ChangeError::Changed);
    }
    Ok(now)
}

/// The level each of `who` gets of a note, by its engine limit and the rules (a chat's narrowing names no bot)
fn readers(access: &Access, who: &[Reader], id: &str, folder: &str) -> BTreeMap<usize, Level> {
    let limit = access.engines.get(id);
    who.iter()
        .enumerate()
        .filter(|(_, r)| limit.is_none_or(|l| l.contains(&r.engine)))
        .filter_map(|(at, r)| Some((at, access.rule_level(&r.agent, &NoteRef { id, folder })?)))
        .collect()
}

fn named(who: &[Reader], at: impl Iterator<Item = (usize, Level)>) -> Vec<Reader> {
    at.map(|(i, level)| Reader { level: Some(level), ..who[i].clone() }).collect()
}

/// Who gets more of `after` than it has of `had`
fn gained(who: &[Reader], had: &BTreeMap<usize, Level>, after: &BTreeMap<usize, Level>) -> Vec<Reader> {
    named(who, after.iter().filter(|(at, level)| had.get(at) < Some(*level)).map(|(&at, &level)| (at, level)))
}

/// What is said about the note "Edit…" keeps
fn combined(kept: &Entries, gone: &Entries, unshare: bool) -> Entries {
    let mut entries = kept.clone();
    entries.engines = both(&entries.engines, &gone.engines);
    // a narrowed chat keeps the combined note only if it had both
    entries.chats.retain(|c| gone.chats.contains(c));
    if unshare {
        entries.rules.clear();
        entries.shared = false;
    }
    entries
}

fn shown(who: &[Reader], access: &Access, read: &Read, now: &Now) -> Shown {
    Shown {
        id: read.id.to_owned(),
        title: now.title.clone(),
        folder: now.folder.clone(),
        tags: now.tags.clone(),
        more: now.more,
        text: now.body.clone(),
        seen_by: named(who, readers(access, who, read.id, &now.folder).into_iter()),
    }
}

/// Which note "Edit…" keeps: the one fewer bots see, else the one changed last
fn keeper(who: &[Reader], access: &Access, pair: &[Read; 2], now: &[Now; 2]) -> usize {
    let bots = |i: usize| readers(access, who, pair[i].id, &now[i].folder).keys().map(|&at| who[at].agent.as_str()).collect::<BTreeSet<_>>().len();
    match bots(0).cmp(&bots(1)) {
        std::cmp::Ordering::Less => 0,
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Equal => usize::from(now[1].changed > now[0].changed),
    }
}

/// Whether someone reads `kept` at a level they do not have for `other`
fn widens(who: &[Reader], access: &Access, kept: (&str, &str), other: (&str, &str)) -> bool {
    let theirs = readers(access, who, other.0, other.1);
    readers(access, who, kept.0, kept.1).iter().any(|(at, level)| theirs.get(at) < Some(level))
}

/// Both engine limits: what both allow. An empty list stays a list.
fn both(a: &Option<Vec<String>>, b: &Option<Vec<String>>) -> Option<Vec<String>> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.iter().filter(|e| b.contains(e)).cloned().collect()),
        (a, b) => a.clone().or_else(|| b.clone()),
    }
}

/// Nothing said about a note but its engine limit
fn closed(entries: &Entries) -> Entries {
    Entries { engines: entries.engines.clone(), ..Entries::default() }
}

/// A change that was worked out and not written
struct Plan {
    view: View,
    next: Access,
    gone: Now,
    kept: Now,
    /// The kept note's new file ("Edit…")
    file: Option<Vec<u8>>,
}

fn plan(w: &Writer, access: &Access, who: &[Reader], run: &Run, card: &Card, ask: &Ask) -> Result<Plan, ChangeError> {
    let pair = pair(run, card)?;
    let now = [still(w, access, &pair[0])?, still(w, access, &pair[1])?];
    let k = match ask {
        Ask::Keep { keep } => pair.iter().position(|p| p.reference == keep).ok_or(ChangeError::NotAllowed)?,
        Ask::Edit { kept, .. } => {
            if card.kind != Kind::Duplicate {
                return Err(ChangeError::NotAllowed);
            }
            let k = keeper(who, access, &pair, &now);
            if pair[k].reference != kept {
                return Err(ChangeError::Changed);
            }
            k
        }
    };
    let (kept_read, gone_read) = (&pair[k], &pair[1 - k]);
    let [a, b] = now;
    let (kept, gone) = if k == 0 { (a, b) } else { (b, a) };
    let mut next = access.clone();
    let (mut file, mut unshare, mut text) = (None, false, None);
    if let Ask::Edit { text: new, keep_access, .. } = ask {
        unshare = !keep_access.unwrap_or_else(|| !widens(who, access, (kept_read.id, &kept.folder), (gone_read.id, &gone.folder)));
        file = Some(w.rewritten(kept_read.id, gone_read.id, &kept.title, &kept.tags, new)?);
        text = Some(new.clone());
        next.set_entries(kept_read.id, &combined(kept_read.entries, gone_read.entries, unshare));
    }
    next.set_entries(gone_read.id, &closed(gone_read.entries));

    let had = readers(access, who, gone_read.id, &gone.folder);
    let after = readers(&next, who, kept_read.id, &kept.folder);
    let seen = named(who, after.iter().map(|(&at, &level)| (at, level)));
    let lost = named(who, had.iter().filter(|(at, _)| !after.contains_key(at)).map(|(&at, &level)| (at, level)));
    let gained = if file.is_none() { vec![] } else { gained(who, &had, &after) };
    let view = View { gone: shown(who, access, gone_read, &gone), kept: shown(who, access, kept_read, &kept), links: w.link_count(gone_read.id), lost, after: seen, gained, unshare, text };
    Ok(Plan { view, next, gone, kept, file })
}

impl Notes {
    /// Default on both engines, then every bot that is not being deleted on its own
    fn who(&self) -> Result<Vec<Reader>, ChangeError> {
        let bots = crate::bots::Bots::at(&self.data).list().map_err(|_| ChangeError::Access)?;
        let default = |engine: &str| Reader { agent: DEFAULT_AGENT.into(), name: "Default".into(), engine: engine.into(), level: None };
        let own = bots.into_iter().filter(|b| !b.deleting).map(|b| Reader { agent: b.id, name: b.name, engine: b.engine.unwrap_or_else(|| "codex".into()), level: None });
        Ok([default("codex"), default("claude")].into_iter().chain(own).collect())
    }

    /// The vault read again, the access rules locked (before the vault: the order [`Notes::share`] takes them in)
    fn for_change(&self) -> Result<(&Vault, std::sync::MutexGuard<'_, Access>), ChangeError> {
        let v = self.vault.as_deref().ok_or(ChangeError::Vault(VaultError::Unsafe))?;
        if !v.ready() {
            return Err(ChangeError::Vault(VaultError::Indexing));
        }
        v.refresh();
        let access = self.access.lock().unwrap_or_else(|e| e.into_inner());
        if self.access_unsafe || Access::load(&self.data).is_err() {
            return Err(ChangeError::Access);
        }
        Ok((v, access))
    }

    /// The two full texts for "Edit…" (a duplicate only)
    pub fn edit_start(&self, run: &Run, card: &Card) -> Result<Start, ChangeError> {
        let pair = pair(run, card)?;
        if card.kind != Kind::Duplicate {
            return Err(ChangeError::NotAllowed);
        }
        let who = self.who()?;
        let (v, access) = self.for_change()?;
        let w = v.writer()?;
        let now = [still(&w, &access, &pair[0])?, still(&w, &access, &pair[1])?];
        let k = keeper(&who, &access, &pair, &now);
        let (into, from) = (&pair[k], &pair[1 - k]);
        let widens = widens(&who, &access, (into.id, &now[k].folder), (from.id, &now[1 - k].folder));
        let mut next = access.clone();
        next.set_entries(into.id, &combined(into.entries, from.entries, false));
        let gained = gained(&who, &readers(&access, &who, from.id, &now[1 - k].folder), &readers(&next, &who, into.id, &now[k].folder));
        Ok(Start { kept: into.reference.to_owned(), widens, into: shown(&who, &access, into, &now[k]), from: shown(&who, &access, from, &now[1 - k]), gained })
    }

    /// What `ask` would do. Writes nothing.
    pub fn view(&self, run: &Run, card: &Card, ask: &Ask) -> Result<View, ChangeError> {
        let who = self.who()?;
        let (v, access) = self.for_change()?;
        let w = v.writer()?;
        Ok(plan(&w, &access, &who, run, card, ask)?.view)
    }

    /// Does `ask`, if it still does what `shown` says. `unsaved`: the notes open with an unsaved edit on the Notes page.
    pub fn apply(&self, run: &Run, card: &Card, ask: &Ask, shown: &View, unsaved: &[String]) -> Result<NoteStep, ChangeError> {
        if pair(run, card)?.iter().any(|p| unsaved.iter().any(|u| u == p.id)) {
            return Err(ChangeError::Unsaved);
        }
        let who = self.who()?;
        let (v, mut access) = self.for_change()?;
        let mut w = v.writer()?;
        let Plan { view, next, gone, kept, file } = plan(&w, &access, &who, run, card, ask)?;
        if view != *shown {
            return Err(ChangeError::Again(Box::new(view)));
        }
        let (gone_id, kept_id) = (view.gone.id.clone(), view.kept.id.clone());
        let mut same_title = w.titled(&gone.title);
        same_title.remove(&gone_id);
        let (gone_was, kept_was, kept_left) = (access.entries(&gone_id), access.entries(&kept_id), next.entries(&kept_id));
        // narrowed first: a stop half way never widens
        let before = access.clone();
        if next != *access {
            next.save(&self.data).map_err(|_| ChangeError::Access)?;
            *access = next;
        }
        let mut aside: Vec<Aside> = vec![];
        // moved aside and compared before anything is removed or written
        let written = (|| {
            aside.push(w.set_aside(&gone_id)?);
            if file.is_some() {
                aside.push(w.set_aside(&kept_id)?);
            }
            if !aside.iter().zip([&gone.rev, &kept.rev]).all(|(a, rev)| a.is(rev)) {
                return Err(VaultError::Conflict);
            }
            match &file {
                Some(file) => w.create(&kept_id, &kept.dirs, file),
                None => Ok(kept.rev.clone()),
            }
        })();
        let rev_after = match written {
            Ok(rev) => rev,
            Err(e) => {
                let mut all = true;
                for a in &aside {
                    all &= w.put_back(a);
                }
                // the old access only for the old files: a name that is taken may hold the new text
                if all {
                    if before.save(&self.data).is_ok() {
                        *access = before;
                    }
                    return Err(e.into());
                }
                self.recover(&mut w, &mut access);
                drop(w);
                v.refresh();
                return Err(ChangeError::BothKept);
            }
        };
        for a in aside {
            w.discard(a);
        }
        Ok(NoteStep {
            gone: gone_id,
            gone_dirs: gone.dirs,
            gone_bytes: gone.bytes,
            gone_title: gone.title,
            gone_was,
            same_title,
            kept: kept_id,
            kept_dirs: kept.dirs,
            kept_folder: kept.folder,
            kept_bytes: file.is_some().then_some(kept.bytes),
            rev_before: kept.rev,
            rev_after,
            kept_was,
            kept_left,
            done: 0,
            tried: false,
        })
    }

    /// Takes `step` back: the removed note again ("Not shared"), then the kept note's old text, then the access of both.
    /// On an error the step remembers how far it got, and the next call goes on from there. `Changed`, `IdTaken`,
    /// `TitleTaken` and `BothKept` will not get better: drop the step. After any other error keep it.
    pub fn undo(&self, step: &mut NoteStep, unsaved: &[String]) -> Result<(), ChangeError> {
        if unsaved.iter().any(|u| *u == step.gone || *u == step.kept) {
            return Err(ChangeError::Unsaved);
        }
        if step.done >= 3 {
            return Ok(());
        }
        let who = self.who()?;
        // a rule of a bot that is gone by now is neither a change nor put back
        let alive = |e: &Entries| {
            let mut e = e.clone();
            e.rules.retain(|r| who.iter().any(|b| r.subject.strip_prefix("agent:") == Some(&b.agent)));
            e
        };
        let (v, mut access) = self.for_change()?;
        let mut w = v.writer()?;
        let now = w.read(&step.kept)?;
        let rev = if step.done < 2 { &step.rev_after } else { &step.rev_before };
        if now.rev != *rev || now.folder != step.kept_folder || alive(&access.entries(&step.kept)) != alive(&step.kept_left) {
            return Err(ChangeError::Changed);
        }
        if step.done == 0 {
            // an earlier press may have written this file and then been told that the save failed
            let made = step.tried && w.read(&step.gone).is_ok_and(|n| n.dirs == step.gone_dirs && n.bytes == step.gone_bytes);
            if !made && w.has(&step.gone) {
                return Err(ChangeError::IdTaken);
            }
            if w.titled(&step.gone_title).iter().any(|id| *id != step.gone && !step.same_title.contains(id)) {
                return Err(ChangeError::TitleTaken);
            }
            let mut next = access.clone();
            next.set_entries(&step.gone, &closed(&step.gone_was));
            if next != *access {
                next.save(&self.data).map_err(|_| ChangeError::Access)?;
                *access = next;
            }
            if !made {
                w.create(&step.gone, &step.gone_dirs, &step.gone_bytes).map_err(|e| {
                    step.tried |= e == VaultError::Io;
                    if e == VaultError::Conflict { ChangeError::IdTaken } else { e.into() }
                })?;
            }
            step.done = 1;
        } else if w.read(&step.gone)?.bytes != step.gone_bytes || access.entries(&step.gone) != closed(&step.gone_was) {
            return Err(ChangeError::Changed);
        }
        if step.done == 1 {
            if let Some(old) = &step.kept_bytes {
                let aside = w.set_aside(&step.kept)?;
                let written = if aside.is(&step.rev_after) { w.create(&step.kept, &step.kept_dirs, old) } else { Err(VaultError::Conflict) };
                if let Err(e) = written {
                    if w.put_back(&aside) {
                        return Err(e.into());
                    }
                    self.recover(&mut w, &mut access);
                    drop(w);
                    v.refresh();
                    return Err(ChangeError::BothKept);
                }
                w.discard(aside);
            }
            step.done = 2;
        }
        let mut next = access.clone();
        next.set_entries(&step.gone, &alive(&step.gone_was));
        next.set_entries(&step.kept, &alive(&step.kept_was));
        if next != *access {
            next.save(&self.data).map_err(|_| ChangeError::Access)?;
            *access = next;
        }
        step.done = 3;
        Ok(())
    }

    /// Files left aside come back with nothing but their engine limit: "Not shared"
    fn recover(&self, w: &mut Writer, access: &mut Access) -> usize {
        w.recover(|old, new| {
            let mut next = access.clone();
            next.set_entries(new, &closed(&access.entries(old)));
            if next == *access {
                return true;
            }
            let saved = next.save(&self.data).is_ok();
            if saved {
                *access = next;
            }
            saved
        })
    }

    /// At the start: what a stop in the middle of a change left aside. With an access file that cannot be read it stays
    /// aside (on disk, untouched) until a start that can read it.
    pub(super) fn bring_back_aside(&self) {
        let Some(v) = self.vault.as_deref() else { return };
        let back = {
            let mut access = self.access.lock().unwrap_or_else(|e| e.into_inner());
            if self.access_unsafe {
                return;
            }
            let Ok(mut w) = v.writer() else { return };
            self.recover(&mut w, &mut access)
        };
        if back > 0 {
            v.refresh();
        }
    }
}

#[cfg(test)]
mod tests;
