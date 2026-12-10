//! S15 PR 1d: what an engine asks the owner (a folder chat's approvals), as the app's own types. The engine reads its
//! wire format into [`Request`] and [`Change`] and writes the owner's [`Answer`] back; the approvals and the path filter
//! ([`crate::workspace`]) never see a JSON-RPC message.
//!
//! Every type keeps what the wire gave **as it gave it** (an optional path stays optional, an odd `kind` stays
//! [`Kind::Other`]): the policy that decides what is allowed is the filter's and the approvals', and it must see exactly
//! what it saw before, so a request that was refused is still refused (fail closed).

use crate::workspace::{Access, Grant};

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

/// What a Claude Write or Edit will put in its file, exactly as the judge checked it (`old` is none for a Write)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub old: Option<String>,
    pub new: String,
    /// An Edit that replaces every place the old text appears
    pub all: bool,
}

/// A request of a folder chat's turn that the owner may answer
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// A scoped permission request: exact files, each read or write
    Permissions { reason: Option<String>, entries: Vec<PathAsk>, shown: Option<Shown> },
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

/// Answers one request, once. It cannot be copied and `answer` takes it, so a request is answered at most once; one that
/// is dropped with no answer (a handler that ignored it, a card that was never closed) is answered [`Answer::No`], so
/// Codex is never left waiting and nothing is ever allowed by silence (fail closed).
pub struct Responder(Option<Box<dyn FnOnce(Answer) + Send>>);

impl Responder {
    pub fn new(send: impl FnOnce(Answer) + Send + 'static) -> Self {
        Self(Some(Box::new(send)))
    }

    pub fn answer(mut self, answer: Answer) {
        if let Some(send) = self.0.take() {
            send(answer);
        }
    }
}

impl Drop for Responder {
    fn drop(&mut self) {
        if let Some(send) = self.0.take() {
            send(Answer::No);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn responder() -> (Responder, Arc<Mutex<Vec<Answer>>>) {
        let sent: Arc<Mutex<Vec<Answer>>> = Arc::default();
        let log = sent.clone();
        (Responder::new(move |a| log.lock().unwrap().push(a)), sent)
    }

    #[test]
    fn a_request_is_answered_once_with_the_answer_given() {
        let (r, sent) = responder();
        r.answer(Answer::Yes);
        assert_eq!(*sent.lock().unwrap(), [Answer::Yes], "answering consumes it: no second answer, not even from its drop");
    }

    #[test]
    fn a_request_dropped_unanswered_is_answered_no() {
        let (r, sent) = responder();
        drop(r);
        assert_eq!(*sent.lock().unwrap(), [Answer::No]);
        // also when it travels inside an event that nobody handles
        let (r, sent) = responder();
        let held = Some(r);
        drop(held);
        assert_eq!(*sent.lock().unwrap(), [Answer::No]);
    }
}
