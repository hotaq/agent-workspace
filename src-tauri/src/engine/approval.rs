//! S15 PR 1d: what an engine asks the owner (a folder chat's approvals), as the app's own types. The engine reads its
//! wire format into [`Request`] and [`Change`] and writes the owner's [`Answer`] back; the approvals and the path filter
//! ([`crate::workspace`]) never see a JSON-RPC message.
//!
//! Every type keeps what the wire gave **as it gave it** (an optional path stays optional, an odd `kind` stays
//! [`Kind::Other`]): the policy that decides what is allowed is the filter's and the approvals', and it must see exactly
//! what it saw before, so a request that was refused is still refused (fail closed).

use crate::workspace::{Access, Grant};
use std::sync::Arc;

/// One path a permission request asks for, unchecked: only `fileSystem.entries` of type `path` with access `read` or
/// `write` become one (globs, special entries, the legacy lists and network are not asked for at all)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathAsk {
    pub path: String,
    pub access: Access,
}

/// What a file change does
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Add,
    Delete,
    Update,
    /// A kind the app does not know, or none: a patch with it is refused
    Other,
}

/// Where an update moves its file to
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MovePath {
    /// No move (none given, or null)
    Absent,
    To(String),
    /// Given, but not a path: a patch with it is refused
    Invalid,
}

/// One file of a patch, as the engine showed it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// `None`: the engine gave no path
    pub path: Option<String>,
    pub kind: Kind,
    pub move_path: MovePath,
    /// The diff text, if it gave one
    pub diff: Option<String>,
}

/// A request of a folder chat's turn that the owner may answer
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// A scoped permission request: exact files, each read or write
    Permissions { reason: Option<String>, entries: Vec<PathAsk> },
    /// An apply_patch approval; the changes are those of the file-change item with this id
    Patch { reason: Option<String>, item_id: Option<String> },
    /// One MCP tool call, with its raw arguments as text
    Tool { server: Option<String>, tool: Option<String>, arguments: String },
    /// Anything else: answered with a no
    Other,
}

/// The app's answer to a [`Request`]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Allow a patch or a tool call
    Yes,
    /// Decline; for a permission request, the empty grant
    No,
    /// Allow exactly these files for this turn
    Grant(Vec<Grant>),
}

/// Answers one request, now or later and from any thread
#[derive(Clone)]
pub struct Responder(Arc<dyn Fn(Answer) + Send + Sync>);

impl Responder {
    pub fn new(send: impl Fn(Answer) + Send + Sync + 'static) -> Self {
        Self(Arc::new(send))
    }

    pub fn answer(&self, answer: Answer) {
        (self.0)(answer);
    }
}
