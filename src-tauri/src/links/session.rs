//! S34 PR 3: the commands of the Links page, and the last good run, kept in memory only (gone on quit).

use super::{Card, Item, Run, Source, Stores, gather, parse, prompt};
use crate::chat::{Chats, ErrorPayload};
use crate::memory;
use crate::notes::Notes;
use serde::Serialize;
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::State;

/// Fewer items than this, and a run is not started (the screen's button is off too)
const FEWEST: usize = 4;

/// The last good run; one per app. One run at a time is [`Chats::links_start`]'s.
#[derive(Default)]
pub struct Links(Mutex<Option<Last>>);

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
}

/// The last good run, as far as it still holds
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub at: u64,
    /// How many items that run read; `items` gets fewer as they change
    pub read: usize,
    pub items: Vec<Item>,
    pub cards: Vec<Card>,
    pub over: usize,
    pub other_engine: usize,
}

fn refused(kind: &'static str, message: &str) -> ErrorPayload {
    ErrorPayload { kind, message: message.into(), turn: None, chat: None, path: None, why: None, note: None }
}

/// The same item as it was read: pinning it is not a change
fn same(then: &Source, now: &Source) -> bool {
    match (then, now) {
        (Source::Memory { scope, note }, Source::Memory { scope: s, note: n }) => scope == s && note.id == n.id && memory::Note { pinned: n.pinned, ..note.clone() } == *n,
        _ => then == now,
    }
}

/// An item that changed, was deleted or is no longer shared is gone from the result, and so is its card
fn shown(from: &Stores, engine: &str, now: &Run, last: Last) -> Shown {
    let mut all = None;
    let read = last.run.items.len();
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
    Shown { at: last.at, read, items, cards, over: last.run.left.over, other_engine: last.run.left.other_engine }
}

impl Links {
    fn last(&self) -> MutexGuard<'_, Option<Last>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn view(&self, from: &Stores, engine: &str) -> View {
        let now = gather(from, engine, false);
        let last = self.last().clone();
        let result = last.map(|last| shown(from, engine, &now, last));
        View { engine: now.engine, items: now.items, over: now.left.over, other_engine: now.left.other_engine, result }
    }

    /// One run: `ask` sends the prompt and blocks. A run that fails keeps the result before it.
    pub fn run(&self, from: &Stores, engine: &str, ask: impl FnOnce(&str) -> Result<String, ErrorPayload>) -> Result<View, ErrorPayload> {
        let run = gather(from, engine, false);
        if run.items.len() < FEWEST {
            return Err(refused("links_few", "There is not enough to compare"));
        }
        let reply = ask(&prompt(&run.items))?;
        let cards = parse(&reply, &run, from.app_data, from.bots).map_err(|_| refused("links_failed", "The reply could not be used"))?;
        *self.last() = Some(Last { at: memory::now_ms(), run, cards });
        Ok(self.view(from, engine))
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
