//! S34 PR 3: the commands of the Links page, and the last good run, kept in memory only (gone on quit).

use super::{Card, Item, Run, Stores, gather, parse, prompt};
use crate::chat::{Chats, ErrorPayload};
use crate::engine::once::RunHandle;
use crate::notes::Notes;
use serde::Serialize;
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::State;

/// Fewer items than this, and a run is not started (the screen's button is off too)
const FEWEST: usize = 4;

/// One per app
#[derive(Default)]
pub struct Links(Mutex<Now>);

#[derive(Default)]
struct Now {
    /// Set while a run reads: how to stop it
    stop: Option<Box<dyn Fn() + Send>>,
    last: Option<Last>,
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
}

/// The last good run, as far as it still holds
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    pub at: u64,
    pub items: Vec<Item>,
    pub cards: Vec<Card>,
    pub over: usize,
    pub other_engine: usize,
}

/// Marks no run as going on when dropped, however the run ended
struct Free<'a>(&'a Links);

impl Drop for Free<'_> {
    fn drop(&mut self) {
        self.0.now().stop = None;
    }
}

fn refused(kind: &'static str, message: &str) -> ErrorPayload {
    ErrorPayload { kind, message: message.into(), turn: None, chat: None, path: None, why: None, note: None }
}

/// An item that changed, was deleted or is no longer shared is gone from the result, and so is its card
fn shown(from: &Stores, engine: &str, now: &Run, last: Last) -> Shown {
    let mut all = None;
    let items: Vec<Item> = last
        .run
        .items
        .into_iter()
        .filter_map(|item| {
            let readers = |run: &Run| run.items.iter().find(|n| n.source == item.source).map(|n| n.readers.clone());
            // pushed past today's limit is not gone: then everything is read, once
            let readers = readers(now).or_else(|| (now.left.over > 0).then(|| readers(all.get_or_insert_with(|| gather(from, engine, true)))).flatten())?;
            Some(Item { readers, ..item })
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
    Shown { at: last.at, items, cards, over: last.run.left.over, other_engine: last.run.left.other_engine }
}

impl Links {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn view(&self, from: &Stores, engine: &str) -> View {
        let now = gather(from, engine, false);
        let last = self.now().last.clone();
        let result = last.map(|last| shown(from, engine, &now, last));
        View { engine: now.engine, items: now.items, over: now.left.over, other_engine: now.left.other_engine, result }
    }

    /// One run, only one at a time. `ask` sends the prompt and blocks; `stop` ends it from another thread. A run that
    /// fails keeps the result before it.
    pub fn run(&self, from: &Stores, engine: &str, stop: impl Fn() + Send + 'static, ask: impl FnOnce(&str) -> Result<String, ErrorPayload>) -> Result<View, ErrorPayload> {
        {
            let mut now = self.now();
            if now.stop.is_some() {
                return Err(refused("links_busy", "Another run has not ended yet"));
            }
            now.stop = Some(Box::new(stop));
        }
        let _free = Free(self);
        let run = gather(from, engine, false);
        if run.items.len() < FEWEST {
            return Err(refused("links_failed", "There is not enough to compare"));
        }
        let reply = ask(&prompt(&run.items))?;
        let cards = parse(&reply, &run, from.app_data, from.bots).map_err(|_| refused("links_failed", "The reply could not be used"))?;
        self.now().last = Some(Last { at: crate::memory::now_ms(), run, cards });
        Ok(self.view(from, engine))
    }

    /// Ends the run going on, if any
    pub fn cancel(&self) {
        if let Some(stop) = &self.now().stop {
            stop();
        }
    }
}

/// Runs `f` with the app's stores on a worker thread
async fn with_stores<T: Send + 'static>(chats: Arc<Chats>, notes: Arc<Notes>, f: impl FnOnce(&Chats, &Stores) -> Result<T, ErrorPayload> + Send + 'static) -> Result<T, ErrorPayload> {
    let work = tauri::async_runtime::spawn_blocking(move || {
        let (Some(owner), Some(bots)) = (chats.memory(), chats.bots()) else { return Err(refused("memory_unavailable", "memory is not available")) };
        let (model, vault) = (chats.model_memory(), notes.vault());
        f(&chats, &Stores { owner: &owner, model: model.as_deref(), vault: vault.as_deref(), bots: &bots, app_data: notes.data() })
    });
    work.await.map_err(|_| refused("links_failed", "The run stopped"))?
}

#[tauri::command]
pub async fn links_view(chats: State<'_, Arc<Chats>>, notes: State<'_, Arc<Notes>>, links: State<'_, Arc<Links>>) -> Result<View, ErrorPayload> {
    let links = links.inner().clone();
    with_stores(chats.inner().clone(), notes.inner().clone(), move |chats, from| Ok(links.view(from, chats.links_engine().as_str()))).await
}

#[tauri::command]
pub async fn links_run(chats: State<'_, Arc<Chats>>, notes: State<'_, Arc<Notes>>, links: State<'_, Arc<Links>>) -> Result<View, ErrorPayload> {
    let links = links.inner().clone();
    with_stores(chats.inner().clone(), notes.inner().clone(), move |chats, from| {
        let handle = Arc::new(RunHandle::default());
        let stop = handle.clone();
        links.run(from, chats.links_engine().as_str(), move || stop.cancel(), |prompt| Ok(chats.links_ask(prompt, &handle)?.text))
    })
    .await
}

#[tauri::command]
pub fn links_cancel(links: State<'_, Arc<Links>>) {
    links.cancel();
}
