//! S34 Links: what one run reads, and what its reply may become (`docs/stories/S34-links.md`). This layer runs no engine
//! and keeps nothing on disk. The changes it offers are written by [`crate::memory::swap`].

use crate::memory::{self, Scope};
use serde::Serialize;
use std::collections::BTreeSet;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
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
    /// Where an idea's one-click "Add memory" writes; `None`: "Edit…" only
    pub add: Option<Scope>,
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
