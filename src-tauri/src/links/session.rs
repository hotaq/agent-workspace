//! S34 PR 3 and 4: the commands of the Links page, the last good run, and the changes that can still be undone, all kept
//! in memory only (gone on quit).

use super::{Card, Item, Kind, Loses, Offers, Run, Source, Stores, add_scope, delete, gather, keep, loses, may_add, offers, parse, prompt, readers_ok, same, save};
use crate::chat::{Chats, ErrorPayload};
use crate::memory::swap::{ChangeError, Step, swap};
use crate::memory::{self, Scope};
use crate::notes::Notes;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::State;

/// Fewer items than this, and a run is not started (the screen's button is off too)
const FEWEST: usize = 4;

/// One per app. One run at a time is [`Chats::links_start`]'s.
#[derive(Default)]
pub struct Links {
    held: Mutex<Held>,
    /// Its own lock: leaving the page never waits for a write
    undo: Mutex<Undo>,
}

#[derive(Default)]
struct Held {
    last: Option<Last>,
}

#[derive(Default)]
struct Undo {
    /// The newest last. A new run keeps them; leaving the page drops them.
    done: Vec<Done>,
    /// How often the page was left
    left: u64,
}

/// One change made from a card, and what takes it back
struct Done {
    back: Vec<Step>,
    card: Card,
    place: usize,
    /// The run the card belongs to
    at: u64,
    line: Line,
}

/// What a button of a card asks for. The screen names the card and says no more than this; scope, store, tag and pin
/// come from what Rust holds.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Act {
    /// `confirmed`: the owner said yes to what [`Offers::confirm`] asks
    Keep {
        item: String,
        #[serde(default)]
        confirmed: bool,
    },
    Delete {
        item: String,
        #[serde(default)]
        confirmed: bool,
        /// The [`Offers::loses`] the owner said yes to
        #[serde(default)]
        loses: Option<Loses>,
    },
    Add,
    /// `bot`: who reads it; none: All chats
    Save { bot: Option<String>, text: String },
}

/// The line that offers Undo
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub did: Did,
    pub stale: bool,
    /// The memory deleted, or the one added or saved
    pub text: String,
    /// A pinned memory went and nothing is pinned in its place
    pub pin_left: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Did {
    Deleted,
    Added,
    /// One memory rewritten
    Edited,
    /// Two made into one
    Merged,
}

#[derive(Clone)]
struct Last {
    at: u64,
    run: Run,
    cards: Vec<Card>,
}

/// What `links_view` and `links_run` answer
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub engine: String,
    /// What a run would read now, with `over` and `other_engine`
    pub items: Vec<Item>,
    pub over: usize,
    pub other_engine: usize,
    pub result: Option<Shown>,
    /// The last change, while it can be undone
    pub undo: Option<Line>,
}

/// The last good run, as far as it still holds
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub at: u64,
    /// How many items that run read; `items` gets fewer as they change
    pub read: usize,
    pub items: Vec<Item>,
    pub cards: Vec<ShownCard>,
    /// Suggestions (not related links) that are no longer among `cards`: an item of theirs changed or was deleted
    pub gone: Vec<Gone>,
    pub over: usize,
    pub other_engine: usize,
}

/// A suggestion that no longer holds, by what names it and no text: the screen takes off the ones it dismissed
#[derive(Debug, PartialEq, Serialize)]
pub struct Gone {
    pub kind: Kind,
    pub refs: Vec<String>,
}

/// A card and what its buttons may do now
#[derive(Debug, Serialize)]
pub struct ShownCard {
    #[serde(flatten)]
    pub card: Card,
    #[serde(flatten)]
    pub offers: Offers,
}

fn refused(kind: &'static str, message: &str) -> ErrorPayload {
    ErrorPayload { kind, message: message.into(), turn: None, chat: None, path: None, why: None, note: None }
}

/// An item that changed, was deleted or is no longer shared is gone from the result, and so is its card
fn current(from: &Stores, engine: &str, now: &Run, last: Last) -> (Vec<Item>, Vec<Card>) {
    let mut all = None;
    let items: Vec<Item> = last
        .run
        .items
        .into_iter()
        .filter_map(|item| {
            let find = |run: &Run| run.items.iter().find(|n| same(&item.source, &n.source)).cloned();
            // pushed past today's limit is not gone: then everything is read, once
            let found = find(now).or_else(|| (now.left.over > 0).then(|| find(all.get_or_insert_with(|| gather(from, engine, true)))).flatten())?;
            // as it is now, under the ref its card knows
            Some(Item { reference: item.reference, ..found })
        })
        .collect();
    let cards = last
        .cards
        .into_iter()
        .filter(|card| {
            let found: Option<Vec<&Item>> = card.refs.iter().map(|r| items.iter().find(|i| &i.reference == r)).collect();
            // as in `parse`: some agent can still read all of them
            found.is_some_and(|found| found[0].readers.iter().any(|a| found.iter().all(|i| i.readers.contains(a))))
        })
        .collect();
    (items, cards)
}

fn shown(from: &Stores, engine: &str, now: &Run, last: Last) -> Shown {
    let (at, ran) = (last.at, last.run.clone());
    let had = last.cards.iter().filter(|c| c.kind != Kind::Related).map(|c| Gone { kind: c.kind, refs: c.refs.clone() });
    let mut gone: Vec<Gone> = had.collect();
    let (items, cards) = current(from, engine, now, last);
    gone.retain(|g| !cards.iter().any(|c| c.kind == g.kind && c.refs == g.refs));
    let run = Run { items, ..ran.clone() };
    let cards = cards
        .into_iter()
        .map(|card| {
            let mut offers = offers(&run, &card);
            // every item is still as the run read it, and whoever would read the new memory reads them all
            if !offers.delete.is_empty()
                && let Some(loses) = loses(&run, &card, from)
            {
                offers.confirm = offers.delete.clone();
                offers.loses = Some(loses);
            }
            offers.add = card.kind == Kind::Idea && card.draft.is_some() && run.items.len() == ran.items.len() && readers_ok(&ran, &add_scope(&run, &card), from);
            ShownCard { card, offers }
        })
        .collect();
    Shown { at, read: ran.items.len(), items: run.items, cards, gone, over: ran.left.over, other_engine: ran.left.other_engine }
}

/// The card or the items it was built on are not what the screen showed. The message is the ref of the item to name,
/// empty when it can't be told: the words are the screen's.
fn changed() -> ErrorPayload {
    refused("links_changed", "")
}

/// Which item of a card that no longer holds was edited, and which deleted
fn lost(from: &Stores, run: &Run, items: &[Item], card: &Card) -> ErrorPayload {
    let lost: Vec<&Item> = card.refs.iter().filter(|r| !items.iter().any(|i| &&i.reference == r)).filter_map(|r| run.items.iter().find(|i| &i.reference == r)).collect();
    let [item] = lost.as_slice() else { return changed() };
    let there = match &item.source {
        // a store that can't be read now doesn't say "deleted"
        Source::Memory { scope, note } => [Some(from.owner), from.model].into_iter().flatten().any(|m| m.list(scope).map_or(true, |l| l.notes.iter().any(|n| n.id == note.id))),
        Source::Note { id, .. } => from.vault.is_some_and(|v| v.owner_summary(id).is_ok()),
    };
    refused(if there { "links_changed" } else { "links_deleted" }, &item.reference)
}

/// Why `back` can't be written: what it expects was edited or deleted, or what it brings back is there already
fn blocked(from: &Stores, back: &[Step]) -> &'static str {
    let mut why = "edited";
    for step in back {
        let Some(id) = step.before.as_ref().or(step.after.as_ref()).map(|n| &n.id) else { continue };
        let now = [Some(from.owner), from.model].into_iter().flatten().find_map(|m| m.list(&step.scope).ok()?.notes.into_iter().find(|n| &n.id == id));
        match (&step.before, now) {
            (None, Some(_)) => return "back",
            (Some(_), None) => why = "deleted",
            _ => {}
        }
    }
    why
}

// a test's turn between reading the list of bots and writing
#[cfg(test)]
thread_local!(pub(super) static BETWEEN: std::cell::Cell<Option<Box<dyn FnOnce()>>> = std::cell::Cell::new(None));

/// What of `back` can still be written when a bot it names is deleted or being deleted. A new memory of that bot went
/// with it: nothing is left to take out or check there. `None`: an old memory was that bot's, it can't come back, and a
/// change is never half undone. While the list of bots can't be read, no step that names a bot is written.
///
/// The app takes a bot's memory files before its record. A bot with no record and memories still on disk is therefore a
/// list that can't be trusted (`bots.json` gone), not a deleted bot.
fn still(from: &Stores, back: &[Step]) -> Result<Option<Vec<Step>>, ErrorPayload> {
    if !back.iter().any(|s| matches!(s.scope, Scope::Bot(_))) {
        return Ok(Some(back.to_vec()));
    }
    let bots = from.bots.list().map_err(|_| memory::unavailable())?;
    let kept = |scope: &Scope| [Some(from.owner), from.model].into_iter().flatten().any(|m| m.list(scope).map_or(true, |n| !n.notes.is_empty()));
    if back.iter().any(|s| matches!(&s.scope, Scope::Bot(id) if !bots.iter().any(|b| &b.id == id) && kept(&s.scope))) {
        return Err(memory::unavailable());
    }
    let gone = |s: &Step| matches!(&s.scope, Scope::Bot(id) if !bots.iter().any(|b| &b.id == id && !b.deleting));
    if back.iter().any(|s| gone(s) && s.after.is_some() && s.after != s.before) {
        return Ok(None);
    }
    Ok(Some(back.iter().filter(|s| !gone(s)).cloned().collect()))
}

impl Links {
    /// Taken before `undo` where both are
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn done(&self) -> MutexGuard<'_, Undo> {
        self.undo.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Asked when a click comes in: a change made for a page that was left since then keeps no Undo
    pub fn leaves(&self) -> u64 {
        self.done().left
    }

    pub fn view(&self, from: &Stores, engine: &str) -> View {
        let now = gather(from, engine, false);
        let (last, undo) = {
            let held = self.held();
            (held.last.clone(), self.done().done.last().map(|d| d.line.clone()))
        };
        let result = last.map(|last| shown(from, engine, &now, last));
        View { engine: now.engine, items: now.items, over: now.left.over, other_engine: now.left.other_engine, result, undo }
    }

    /// One run: `ask` sends the prompt and blocks. A run that fails keeps the result before it.
    pub fn run(&self, from: &Stores, engine: &str, ask: impl FnOnce(&str) -> Result<String, ErrorPayload>) -> Result<View, ErrorPayload> {
        let run = gather(from, engine, false);
        if run.items.len() < FEWEST {
            return Err(refused("links_few", "There is not enough to compare"));
        }
        let reply = ask(&prompt(&run.items))?;
        let cards = parse(&reply, &run).map_err(|_| refused("links_failed", "The reply could not be used"))?;
        self.held().last = Some(Last { at: memory::now_ms(), run, cards });
        Ok(self.view(from, engine))
    }

    /// One click on the card `kind` + `refs` of the run made `at`. `since`: [`Links::leaves`] when it was clicked.
    #[allow(clippy::too_many_arguments)]
    pub fn change(&self, since: u64, from: &Stores, engine: &str, at: u64, kind: Kind, refs: &[String], act: Act) -> Result<View, ErrorPayload> {
        {
            // held to the end of the write: two clicks can't both use one card
            let mut held = self.held();
            let last = held.last.as_ref().filter(|l| l.at == at).ok_or_else(changed)?;
            let place = last.cards.iter().position(|c| c.kind == kind && c.refs == refs).ok_or_else(changed)?;
            let card = last.cards[place].clone();
            let (items, cards) = current(from, engine, &gather(from, engine, false), last.clone());
            if !cards.contains(&card) {
                return Err(lost(from, &last.run, &items, &card)); // a memory or a note of it was edited, deleted or unshared
            }
            let run = Run { items, ..last.run.clone() };
            let steps = match &act {
                Act::Keep { item, confirmed } => keep(&run, &card, item, *confirmed),
                Act::Delete { item, confirmed, loses: shown } => {
                    // worked out again at the click: a yes counts only for the question the owner was shown
                    let now = loses(&run, &card, from);
                    if now.is_some() && !(*confirmed && *shown == now) {
                        return Err(refused("links_confirm", "The owner must confirm this first"));
                    }
                    delete(&run, &card, item, *confirmed)
                }
                Act::Add => {
                    let scope = add_scope(&run, &card);
                    let Some(draft) = card.draft.as_deref().filter(|_| card.kind == Kind::Idea && may_add(&last.run, &scope, from)) else { return Err(changed()) };
                    save(&run, &card, &scope, draft)
                }
                Act::Save { bot, text } => save(&run, &card, &bot.clone().map_or(Scope::All, Scope::Bot), text),
            }
            .map_err(|e| memory::payload(&e))?;
            let model = from.model.ok_or_else(memory::unavailable)?;
            let back = swap(from.owner, model, &steps).map_err(|e| match e {
                ChangeError::Changed => changed(),
                ChangeError::Memory(e) => memory::payload(&e),
            })?;

            let gone = || steps.iter().filter(|s| s.after.is_none()).filter_map(|s| s.before.as_ref());
            let new = steps.iter().find(|s| s.before.is_none()).and_then(|s| s.after.as_ref());
            let (did, text) = match (&act, new) {
                (Act::Add, Some(new)) => (Did::Added, &new.text),
                (Act::Save { .. }, Some(new)) => ([Did::Added, Did::Edited, Did::Merged][gone().count().min(2)], &new.text),
                _ => (Did::Deleted, gone().next().map(|n| &n.text).ok_or_else(changed)?),
            };
            // the pin went on: to the new memory, or to the one kept
            let carried = match &act {
                Act::Keep { .. } => steps.iter().any(|s| s.after.as_ref().is_some_and(|n| n.pinned)),
                _ => new.is_some_and(|n| n.pinned),
            };
            let line = Line { did, stale: kind == Kind::Stale, text: text.clone(), pin_left: gone().any(|n| n.pinned) && !carried };
            if let Some(last) = held.last.as_mut() {
                last.cards.remove(place);
            }
            let mut undo = self.done();
            if undo.left == since {
                undo.done.push(Done { back, card, place, at, line });
            }
        }
        Ok(self.view(from, engine))
    }

    /// Takes back the newest change, or says why it can't: a memory of it was edited since, or its bot was deleted
    pub fn undo(&self, from: &Stores, engine: &str) -> Result<View, ErrorPayload> {
        {
            let mut held = self.held();
            let model = from.model.ok_or_else(memory::unavailable)?;
            let (step, since) = {
                let mut undo = self.done();
                (undo.done.pop(), undo.left)
            };
            if let Some(done) = step {
                let keep = |done| {
                    let mut undo = self.done();
                    if undo.left == since {
                        undo.done.push(done);
                    }
                };
                let mut tried = None;
                loop {
                    let back = match still(from, &done.back) {
                        Ok(Some(back)) => back,
                        // never to be undone: what was saved since stays
                        Ok(None) => return Err(refused("links_undo_changed", "bot")),
                        Err(e) => {
                            keep(done);
                            return Err(e);
                        }
                    };
                    #[cfg(test)]
                    if let Some(f) = BETWEEN.take() {
                        f();
                    }
                    match swap(from.owner, model, &back) {
                        Ok(_) => {
                            if let Some(last) = held.last.as_mut().filter(|l| l.at == done.at) {
                                let place = done.place.min(last.cards.len());
                                last.cards.insert(place, done.card);
                            }
                            break;
                        }
                        // a bot deleted between the two reads looks like an edit: ask once more which bots are there
                        Err(ChangeError::Changed) if tried.as_ref() != Some(&back) => {
                            tried = Some(back);
                            continue;
                        }
                        // never to be undone: the edit stays
                        Err(ChangeError::Changed) => return Err(refused("links_undo_changed", blocked(from, &back))),
                        Err(ChangeError::Memory(e)) => {
                            keep(done);
                            return Err(memory::payload(&e));
                        }
                    }
                }
            }
        }
        Ok(self.view(from, engine))
    }

    /// The page was left: nothing can be undone any more
    pub fn leave(&self) {
        let mut undo = self.done();
        undo.done.clear();
        undo.left += 1;
    }
}

/// Runs `f` with the app's stores on a worker thread
async fn with_stores<T: Send + 'static>(chats: Arc<Chats>, notes: Arc<Notes>, f: impl FnOnce(&Chats, &Stores) -> Result<T, ErrorPayload> + Send + 'static) -> Result<T, ErrorPayload> {
    let work = tauri::async_runtime::spawn_blocking(move || {
        let (Some(owner), Some(bots)) = (chats.memory(), chats.bots()) else { return Err(refused("memory_unavailable", "memory is not available")) };
        let (model, vault) = (chats.model_memory(), notes.vault());
        f(&chats, &Stores { owner: &owner, model: model.as_deref(), vault: vault.as_deref(), bots: &bots, app_data: notes.data() })
    });
    work.await.map_err(|_| refused("links_error", "The run stopped"))?
}

#[tauri::command]
pub async fn links_view(chats: State<'_, Arc<Chats>>, notes: State<'_, Arc<Notes>>, links: State<'_, Arc<Links>>) -> Result<View, ErrorPayload> {
    let links = links.inner().clone();
    with_stores(chats.inner().clone(), notes.inner().clone(), move |chats, from| Ok(links.view(from, chats.links_engine().as_str()))).await
}

#[tauri::command]
pub async fn links_run(chats: State<'_, Arc<Chats>>, notes: State<'_, Arc<Notes>>, links: State<'_, Arc<Links>>) -> Result<View, ErrorPayload> {
    let (chats, links) = (chats.inner().clone(), links.inner().clone());
    let run = chats.links_start(chats.epoch())?; // at once, so that a Cancel or a close finds it
    with_stores(chats, notes.inner().clone(), move |chats, from| {
        links.run(from, chats.links_engine().as_str(), |prompt| Ok(chats.links_ask(prompt, &run.handle)?.text))
    })
    .await
}

#[tauri::command]
pub fn links_cancel(chats: State<'_, Arc<Chats>>) {
    chats.links_cancel();
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn links_change(chats: State<'_, Arc<Chats>>, notes: State<'_, Arc<Notes>>, links: State<'_, Arc<Links>>, at: u64, kind: Kind, refs: Vec<String>, act: Act) -> Result<View, ErrorPayload> {
    let links = links.inner().clone();
    let since = links.leaves(); // at once, as the click came in
    with_stores(chats.inner().clone(), notes.inner().clone(), move |chats, from| links.change(since, from, chats.links_engine().as_str(), at, kind, &refs, act)).await
}

#[tauri::command]
pub async fn links_undo(chats: State<'_, Arc<Chats>>, notes: State<'_, Arc<Notes>>, links: State<'_, Arc<Links>>) -> Result<View, ErrorPayload> {
    let links = links.inner().clone();
    with_stores(chats.inner().clone(), notes.inner().clone(), move |chats, from| links.undo(from, chats.links_engine().as_str())).await
}

#[tauri::command]
pub fn links_leave(links: State<'_, Arc<Links>>) {
    links.leave();
}
