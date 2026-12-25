//! S34 Links: what one run reads, and what its reply may become (`docs/stories/S34-links.md`). This layer runs no engine
//! and keeps nothing on disk. The changes it offers are written by [`crate::memory::swap`].

use crate::bots::{Bot, Bots};
use crate::memory::swap::Step;
use crate::memory::{self, Memory, MemoryError, Prov, Scope};
use crate::vault::Vault;
use crate::vault::access::{self, Access, DEFAULT_AGENT, Entries, NoteRef};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub mod session;
#[cfg(test)]
mod tests;

/// One thing the run read, under its short ref. The screen gets this; the engine gets [`prompt`] only, which has no ids.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    /// `i1`, `i2`, …
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(flatten)]
    pub source: Source,
    /// Which agents (`default` or a bot id) may read it now. A card's items must share one.
    #[serde(skip)]
    pub readers: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Source {
    /// The whole record, so a later change can check nobody touched it. Its `by` says which store, and the outside tag.
    Memory { scope: Scope, note: memory::Note },
    Note {
        id: String,
        folder: String,
        title: String,
        /// The first [`NOTE_HEAD`] characters, as sent
        text: String,
        /// Characters in the whole note
        chars: usize,
        /// The whole file's revision when it was read
        rev: String,
        /// What `access.json` said about it then: a change is refused if that differs
        #[serde(skip)]
        entries: Entries,
    },
}

/// Everything one run read
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    /// `codex` or `claude`
    pub engine: String,
    pub items: Vec<Item>,
    pub left: LeftOut,
}

/// What the run did not read
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftOut {
    /// Items over the limit: "Read {items} of {items + over}"
    pub over: usize,
    /// Memories of bots that use the other engine
    pub other_engine: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Related,
    Duplicate,
    Conflict,
    Stale,
    Idea,
}

/// A link of the reply that passed every check
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub kind: Kind,
    /// Known, different refs: 2, or 2 to 5 for an idea. A stale card's first is the old memory.
    pub refs: Vec<String>,
    pub why: String,
    /// Suggested memory text. Never set for two notes.
    pub draft: Option<String>,
    /// An unchanged draft is saved with the "from file or web" tag
    pub tagged: bool,
}

/// Why a whole reply was refused ("Codex didn't finish."). A bad link is dropped alone and is not an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyError {
    /// Over [`REPLY_BYTES`]
    TooLarge,
    /// Not one JSON object of the agreed shape
    Shape,
}

/// The reply, at most
pub const REPLY_BYTES: usize = 64 * 1024;
/// Items one run reads, at most
pub const MAX_ITEMS: usize = 200;
/// Their titles and texts, at most, counted as sent (JSON escaped)
pub const TEXT_BYTES: usize = 48 * 1024;
/// Characters of a note that are sent
pub const NOTE_HEAD: usize = 1000;
/// Cards one run shows, at most
pub const MAX_CARDS: usize = 30;
/// A card's `why`, in characters
pub const WHY_CHARS: usize = 200;
/// The chat id note access is asked with, and the one saved on a suggested memory
pub const CHAT_ID: &str = "links";

/// Where a run reads from
pub struct Stores<'a> {
    pub owner: &'a Memory,
    pub model: Option<&'a Memory>,
    pub vault: Option<&'a Vault>,
    pub bots: &'a Bots,
    pub app_data: &'a Path,
}

fn engine_of(bot: &Bot) -> &str {
    bot.engine.as_deref().unwrap_or("codex")
}

/// How note access is asked for one agent
fn asking<'a>(agent: &'a str, engine: &'a str) -> access::Bot<'a> {
    access::Bot { agent, engine, chat: CHAT_ID }
}

/// The items so far, up to the limits
#[derive(Default)]
struct Pile {
    items: Vec<Item>,
    bytes: usize,
    over: usize,
    /// No limit: only to tell what is still there
    all: bool,
}

impl Pile {
    /// Once one item does not fit, every later one is left out, so what is left out is always the end of the order
    fn add(&mut self, source: Source, readers: BTreeSet<String>) {
        let sent = |text: &str| json!(text).to_string().len();
        let size = match &source {
            Source::Memory { note, .. } => sent(&note.text),
            Source::Note { title, text, .. } => sent(title) + sent(text),
        };
        if !self.all && (self.over > 0 || self.items.len() >= MAX_ITEMS || self.bytes + size > TEXT_BYTES) {
            self.over += 1;
            return;
        }
        self.bytes += size;
        self.items.push(Item { reference: format!("i{}", self.items.len() + 1), source, readers });
    }
}

/// What a run on `engine` reads. Call it right before the send: `bots.json` and `access.json` are read here. All chats
/// memory comes first, then bot memory, then notes, newest first. Work-folder memory is never read.
pub fn collect(from: &Stores, engine: &str) -> Run {
    gather(from, engine, false)
}

fn gather(from: &Stores, engine: &str, all: bool) -> Run {
    // an unreadable bots.json: only All chats memory, no bot memory and no note
    let (bots, known) = match from.bots.list() {
        Ok(bots) => (bots, true),
        Err(_) => (vec![], false),
    };
    let live = || bots.iter().filter(|b| !b.deleting);
    let mut agents = BTreeSet::from([DEFAULT_AGENT.to_owned()]);
    agents.extend(live().filter(|b| engine_of(b) == engine).map(|b| b.id.clone()));
    let memories = |scope: &Scope| -> Vec<memory::Note> {
        [Some(from.owner), from.model].into_iter().flatten().flat_map(|m| m.list(scope).map(|n| n.notes).unwrap_or_default()).collect()
    };

    let (mut pile, mut other_engine) = (Pile { all, ..Pile::default() }, 0);
    for note in memories(&Scope::All) {
        pile.add(Source::Memory { scope: Scope::All, note }, agents.clone());
    }
    for bot in live() {
        let scope = Scope::Bot(bot.id.clone());
        if engine_of(bot) != engine {
            other_engine += memories(&scope).len();
            continue;
        }
        for note in memories(&scope) {
            pile.add(Source::Memory { scope: scope.clone(), note }, BTreeSet::from([bot.id.clone()]));
        }
    }

    // an unreadable access.json: no note
    if known && let Some(vault) = from.vault && let Ok(access) = Access::load(from.app_data) {
        let mut seen: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for agent in &agents {
            for summary in vault.list(&access, &asking(agent, engine)) {
                seen.entry(summary.id).or_default().insert(agent.clone());
            }
        }
        let mut seen: Vec<_> = seen.into_iter().collect();
        seen.sort_by_cached_key(|(id, _)| Reverse(vault.changed(id)));
        for (id, readers) in seen {
            if pile.over > 0 {
                pile.over += 1; // past the limit: not even read
                continue;
            }
            let Some(agent) = readers.first() else { continue };
            // `get` scans the text read now for secrets
            let Ok(note) = vault.get(&access, &asking(agent, engine), &id) else { continue };
            let text: String = note.body.chars().take(NOTE_HEAD).collect();
            let chars = note.body.chars().count();
            let s = note.summary;
            let entries = access.entries(&s.id);
            pile.add(Source::Note { id: s.id, folder: s.folder, title: s.title, text, chars, rev: s.rev, entries }, readers);
        }
    }
    // the whole message has a limit of its own, over text and wrapping: the last items give way
    while !all && prompt(&pile.items).len() > crate::codex::MAX_TEXT_BYTES {
        pile.items.pop();
        pile.over += 1;
    }
    Run { engine: engine.to_owned(), items: pile.items, left: LeftOut { over: pile.over, other_engine } }
}

/// The items as the engine gets them: refs, titles and text. No ids, paths, folder names or bot names; a bot is `b1`, `b2`, …
pub fn prompt(items: &[Item]) -> String {
    let mut bots: Vec<&str> = vec![];
    let list: Vec<Value> = items
        .iter()
        .map(|item| match &item.source {
            Source::Memory { scope, note } => {
                let mut v = json!({ "ref": item.reference, "kind": "memory", "text": note.text });
                if let Scope::Bot(id) = scope {
                    let at = bots.iter().position(|b| b == id).unwrap_or_else(|| {
                        bots.push(id);
                        bots.len() - 1
                    });
                    v["bot"] = json!(format!("b{}", at + 1));
                }
                if note.by.as_ref().is_some_and(|by| by.outside) {
                    v["fromFileOrWeb"] = json!(true);
                }
                v
            }
            Source::Note { title, text, .. } => json!({ "ref": item.reference, "kind": "note", "title": title, "text": text }),
        })
        .collect();
    Value::Array(list).to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    #[serde(rename = "type")]
    kind: Kind,
    refs: Vec<String>,
    why: String,
    #[serde(default)]
    draft: Option<String>,
}

/// The reply of the engine, which is untrusted data: `{"links":[{"type","refs","why","draft"}]}`. The reply names what a
/// card shows and nothing else; scope, store, tag and buttons are decided here.
pub fn parse(reply: &str, run: &Run) -> Result<Vec<Card>, ReplyError> {
    if reply.len() > REPLY_BYTES {
        return Err(ReplyError::TooLarge);
    }
    let reply: Value = serde_json::from_str(reply).map_err(|_| ReplyError::Shape)?;
    let links = reply.as_object().filter(|o| o.len() == 1).and_then(|o| o.get("links")?.as_array()).ok_or(ReplyError::Shape)?;
    let mut seen = BTreeSet::new();
    Ok(links
        .iter()
        .filter(|link| link.is_object())
        .filter_map(|link| card(Link::deserialize(link).ok()?, run))
        .filter(|card| {
            let mut refs = card.refs.clone();
            refs.sort();
            seen.insert((card.kind, refs))
        })
        .take(MAX_CARDS)
        .collect())
}

/// One link as a card, or `None` when anything about it is wrong
fn card(link: Link, run: &Run) -> Option<Card> {
    let Link { kind, refs, why, draft } = link;
    let most = if kind == Kind::Idea { 5 } else { 2 };
    if !(2..=most).contains(&refs.len()) || refs.iter().collect::<BTreeSet<_>>().len() != refs.len() {
        return None;
    }
    let items = refs.iter().map(|r| item(run, r)).collect::<Option<Vec<_>>>()?;
    if kind == Kind::Stale && !matches!(items[0].source, Source::Memory { .. }) {
        return None;
    }
    // some agent must be able to read all of them: two bots' memories are never on one card
    if !items[0].readers.iter().any(|a| items.iter().all(|i| i.readers.contains(a))) {
        return None;
    }
    let why = memory::clean(&why).ok().filter(|w| w.chars().count() <= WHY_CHARS)?;
    let draft = match draft {
        Some(d) if !d.trim().is_empty() => Some(memory::clean(&d).ok()?),
        _ => None,
    };
    // no suggested text for two notes, and none for a link that offers no change
    let draft = draft.filter(|_| kind != Kind::Related && !two_notes(kind, &items));
    let tagged = run.items.iter().any(|i| match &i.source {
        Source::Memory { note, .. } => note.by.as_ref().is_some_and(|by| by.outside),
        Source::Note { .. } => true,
    });
    Some(Card { kind, refs, why, draft, tagged })
}

/// A card that changes notes: what it does is [`crate::notes::change`]'s, never a memory's
fn two_notes(kind: Kind, items: &[&Item]) -> bool {
    kind != Kind::Idea && items.iter().all(|i| matches!(i.source, Source::Note { .. }))
}

fn of_notes(run: &Run, card: &Card) -> bool {
    two_notes(card.kind, &card.refs.iter().filter_map(|r| item(run, r)).collect::<Vec<_>>())
}

fn item<'a>(run: &'a Run, reference: &str) -> Option<&'a Item> {
    run.items.iter().find(|i| i.reference == reference)
}

/// The same item as it was read: pinning it is not a change
fn same(then: &Source, now: &Source) -> bool {
    match (then, now) {
        (Source::Memory { scope, note }, Source::Memory { scope: s, note: n }) => scope == s && note.id == n.id && memory::Note { pinned: n.pinned, ..note.clone() } == *n,
        _ => then == now,
    }
}

/// May a suggested text be saved in `scope` with one click? The model read every item, so the text may hold any of them:
/// each must still be there as it was read (a deleted text must not come back, a moved note has another rule), and
/// everyone who would read the new memory, on either engine, must already read them all. Asked again at the click.
pub fn may_add(run: &Run, scope: &Scope, from: &Stores) -> bool {
    let now = gather(from, &run.engine, true);
    run.items.iter().all(|item| now.items.iter().any(|n| same(&item.source, &n.source))) && readers_ok(run, scope, from)
}

fn readers_ok(run: &Run, scope: &Scope, from: &Stores) -> bool {
    let Ok(bots) = from.bots.list() else { return false };
    let readers: Vec<&str> = match scope {
        Scope::All => std::iter::once(DEFAULT_AGENT).chain(bots.iter().map(|b| b.id.as_str())).collect(),
        Scope::Bot(id) if bots.iter().any(|b| &b.id == id && !b.deleting) => vec![id],
        _ => return false,
    };
    let access = Access::load(from.app_data);
    run.items.iter().all(|item| match &item.source {
        Source::Memory { scope: of, .. } => *of == Scope::All || of == scope,
        Source::Note { id, folder, .. } => access.as_ref().is_ok_and(|access| {
            let note = NoteRef { id, folder };
            // a note with an engine limit, or one a narrowed chat does not have, offers no click
            !access.engines.contains_key(id) && access.chat_narrow.values().all(|ids| ids.contains(id)) && readers.iter().all(|a| access.rule_level(a, &note).is_some())
        }),
    })
}

/// Where an idea's one-click "Add memory" writes: the bot whose memory is on the card, else All chats
pub fn add_scope(run: &Run, card: &Card) -> Scope {
    memories(run, card).iter().find(|m| matches!(m.1, Scope::Bot(_))).map_or(Scope::All, |m| m.1.clone())
}

/// What a card's buttons may do, by ref. A click is checked against this again.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offers {
    /// "Keep this one" under these; on two notes it opens the confirm view
    pub keep: Vec<String>,
    /// "Delete memory" under these
    pub delete: Vec<String>,
    /// "Edit…"
    pub edit: bool,
    /// "Add memory" in one click; only the view can tell ([`may_add`])
    pub add: bool,
    /// "Open memory" under this one, which the card may not change
    pub open: Option<String>,
    pub note: Option<Reason>,
    /// The "Keep this one" and "Delete memory" that ask first: they would delete a memory not from a file or web and
    /// leave one that is, or delete a memory that a note beside it does not replace for everyone ([`loses`])
    pub confirm: Vec<String>,
    /// Why that "Delete memory" asks, for a memory beside a note
    pub loses: Option<Loses>,
}

/// Who reads the card's one memory and not the note beside it. Both empty: `bots.json` or `access.json` can't be read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Loses {
    /// Names of the bots the note is not shared with
    pub bots: Vec<String>,
    /// The note has an engine limit, or a narrowed chat does not have it
    pub limited: bool,
}

/// Would deleting the memory leave some reader of it without the note? Worked out from every bot on either engine, not
/// from [`Item::readers`] (the run's engine only), and asked again at the click: a bot or a category rule may change.
pub fn loses(run: &Run, card: &Card, from: &Stores) -> Option<Loses> {
    let [(_, scope, _)] = memories(run, card)[..] else { return None };
    let (id, folder) = card.refs.iter().find_map(|r| match &item(run, r)?.source {
        Source::Note { id, folder, .. } => Some((id, folder)),
        Source::Memory { .. } => None,
    })?;
    let (Ok(bots), Ok(access)) = (from.bots.list(), Access::load(from.app_data)) else { return Some(Loses::default()) };
    let default = Bot::default_bot();
    let note = NoteRef { id, folder };
    let bots: Vec<String> = std::iter::once(&default)
        .chain(bots.iter().filter(|b| !b.deleting))
        .filter(|b| match scope {
            Scope::Bot(own) => &b.id == own,
            _ => true,
        })
        .filter(|b| access.rule_level(&b.id, &note).is_none())
        .map(|b| b.name.clone())
        .collect();
    let limited = access.engines.contains_key(id) || !access.chat_narrow.values().all(|ids| ids.contains(id));
    (limited || !bots.is_empty()).then_some(Loses { bots, limited })
}

/// Why a card of an All chats memory and a bot's offers what it offers
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// A conflict: the bot reads both
    Reads,
    /// A duplicate: the bot still reads the All chats one
    Keeps,
    /// Stale, and only that bot has the newer one
    Newer,
    /// The All chats one is from a file or web and the bot's is not
    Tagged,
}

/// One click deletes only what everyone who read it can still do without: between an All chats memory and a bot's, only
/// the bot's, never the All chats one, and never the only one not from a file or web. They are never merged.
pub fn offers(run: &Run, card: &Card) -> Offers {
    let mut offers = Offers::default();
    let memories = memories(run, card);
    let tagged = |note: &memory::Note| note.by.as_ref().is_some_and(|by| by.outside);
    let refs = || memories.iter().map(|m| m.0.to_owned()).collect::<Vec<_>>();
    match card.kind {
        Kind::Related => return offers,
        Kind::Idea => {
            offers.edit = card.draft.is_some();
            return offers;
        }
        _ => {}
    }
    if of_notes(run, card) {
        offers.keep = card.refs.clone();
        offers.edit = card.kind == Kind::Duplicate;
        return offers;
    }
    let all = memories.iter().find(|m| *m.1 == Scope::All);
    let own = memories.iter().find(|m| matches!(m.1, Scope::Bot(_)));
    let old = card.refs.first();
    if let (Some(all), Some(own)) = (all, own) {
        offers.note = match card.kind {
            _ if tagged(all.2) && !tagged(own.2) => Some(Reason::Tagged),
            Kind::Conflict => Some(Reason::Reads),
            Kind::Duplicate => Some(Reason::Keeps),
            _ if old.is_some_and(|r| r == all.0) => Some(Reason::Newer),
            _ => None,
        };
        if !matches!(offers.note, Some(Reason::Tagged | Reason::Newer)) {
            offers.delete = vec![own.0.to_owned()];
            offers.edit = card.kind == Kind::Stale;
        }
        if matches!(offers.note, Some(Reason::Reads | Reason::Newer | Reason::Tagged)) {
            offers.open = Some(all.0.to_owned());
        }
    } else if card.kind == Kind::Stale || memories.len() == 1 {
        // the old one, or a memory beside a note
        offers.delete = refs().into_iter().filter(|r| card.kind != Kind::Stale || old == Some(r)).collect();
        offers.edit = true;
    } else if memories.len() == 2 {
        offers.keep = refs();
        offers.edit = card.kind == Kind::Duplicate;
    }
    // "Keep this one" deletes the other one; "Delete memory" deletes the one it is under
    let asks = |gone: &str, stays: &str| memories.iter().any(|m| m.0 == gone && !tagged(m.2)) && memories.iter().any(|m| m.0 == stays && tagged(m.2));
    let other = |of: &str| memories.iter().find(|m| m.0 != of).map_or("", |m| m.0);
    offers.confirm = offers.keep.iter().filter(|r| asks(other(r), r)).chain(offers.delete.iter().filter(|r| asks(r, other(r)))).cloned().collect();
    offers
}

/// The card's memory items: ref, scope and the record the run read
fn memories<'a>(run: &'a Run, card: &'a Card) -> Vec<(&'a str, &'a Scope, &'a memory::Note)> {
    card.refs
        .iter()
        .filter_map(|r| match &item(run, r)?.source {
            Source::Memory { scope, note } => Some((r.as_str(), scope, note)),
            Source::Note { .. } => None,
        })
        .collect()
}

fn step(scope: &Scope, before: Option<&memory::Note>, after: Option<memory::Note>) -> Step {
    Step { scope: scope.clone(), before: before.cloned(), after, at: usize::MAX }
}

// The buttons, as changes for [`crate::memory::swap::swap`]. `card` and `run` are the ones Rust holds, never ones the
// screen sends back. Every memory on the card is in the change, so each must still be what the run read.

/// "Keep this one" on two memories of one scope: `keep` stays as it is, the other goes
pub fn keep(run: &Run, card: &Card, keep: &str, confirmed: bool) -> Result<Vec<Step>, MemoryError> {
    let offers = offers(run, card);
    if !offers.keep.iter().any(|r| r == keep) || (!confirmed && offers.confirm.iter().any(|r| r == keep)) {
        return Err(MemoryError::NotAllowed);
    }
    let both = memories(run, card);
    if both.is_empty() {
        return Err(MemoryError::NotAllowed);
    }
    let pinned = both.iter().any(|m| m.2.pinned);
    Ok(both
        .iter()
        .map(|&(reference, scope, note)| {
            let after = (reference == keep).then(|| {
                // the pin moves over, except to a tagged memory: pinning that one is asked first (S32)
                let tagged = note.by.as_ref().is_some_and(|by| by.outside);
                memory::Note { pinned: note.pinned || (pinned && !tagged), ..note.clone() }
            });
            step(scope, Some(note), after)
        })
        .collect())
}

/// "Delete memory"
pub fn delete(run: &Run, card: &Card, reference: &str, confirmed: bool) -> Result<Vec<Step>, MemoryError> {
    let offers = offers(run, card);
    if !offers.delete.iter().any(|r| r == reference) || (!confirmed && offers.confirm.iter().any(|r| r == reference)) {
        return Err(MemoryError::NotAllowed);
    }
    Ok(memories(run, card).iter().map(|&(r, scope, note)| step(scope, Some(note), (r != reference).then(|| note.clone()))).collect())
}

/// "Add memory", and Save of "Edit…": `text` as a memory in `scope`, in place of the card's old memory (stale), of both
/// (duplicate), or of nothing (idea). A draft left as it was is never the owner's and keeps the outside tag.
pub fn save(run: &Run, card: &Card, scope: &Scope, text: &str) -> Result<Vec<Step>, MemoryError> {
    if !offers(run, card).edit || of_notes(run, card) || matches!(scope, Scope::Folder(_)) {
        return Err(MemoryError::NotAllowed);
    }
    let memories = memories(run, card);
    let text = memory::clean(text)?;
    let replaced = |reference: &str| match card.kind {
        Kind::Idea => false,
        Kind::Stale => card.refs.first().is_some_and(|r| r == reference),
        _ => true,
    };
    let old = || memories.iter().filter(|m| replaced(m.0));
    let now = memory::now_ms();
    // words left as one of the old memories keep its source and date; the untouched draft is the model's
    let (by, updated_at) = match old().find(|m| m.2.text == text) {
        Some(m) => (m.2.by.clone(), m.2.updated_at),
        None => {
            let drafted = card.draft.as_deref() == Some(text.as_str());
            (drafted.then(|| Prov { engine: run.engine.clone(), chat_id: CHAT_ID.to_owned(), created_at: now, outside: card.tagged }), now)
        }
    };
    // a tagged memory is not pinned by itself
    let pinned = old().any(|m| m.2.pinned) && !by.as_ref().is_some_and(|by| by.outside);
    let mut change: Vec<Step> = memories.iter().map(|&(r, of, note)| step(of, Some(note), (!replaced(r)).then(|| note.clone()))).collect();
    change.push(step(scope, None, Some(memory::Note { id: Memory::new_id(&[]), text, updated_at, by, pinned })));
    Ok(change)
}
