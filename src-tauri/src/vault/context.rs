//! S18 L2: what a bot is told of the notes. One pipeline: the notes the bot may see (and only those) → search (BM25 on
//! words, trigrams for Thai) → a few seeds and the notes they link to → a short excerpt of each, secrets removed →
//! packed in a byte budget → remembered per chat, so a note is sent again only when it changed.
//!
//! - **B1:** the notes come from [`Vault::visible`] and nowhere else in this file. The word counts, the folder list and the
//!   links are all taken from that list, so a note the bot may not see changes no score and shows in no number. A test
//!   reads this file and fails if it reaches the index any other way or names an `owner_` method.
//! - **B4:** each chosen file is read again now (the index can be old), scanned again, and the whole text is redacted
//!   before it is cut to an excerpt, so a cut cannot leave half a secret.
//! - **Not here:** embeddings, a new dependency, anything that writes.

use super::*;
use crate::store::transcript_context::redact;

/// An excerpt of one note (bytes)
const EXCERPT: usize = 600;
/// Notes seeded by the search; the notes they link to come after, at half the score
const SEEDS: usize = 5;
const MAX_NOTES: usize = 12;
/// What one turn may add, and what a chat may have been sent in all (bytes)
pub const TURN_BYTES: usize = 3 * 1024;
pub const SESSION_BYTES: usize = 12 * 1024;
/// Terms kept per note (title and tags first), and per question
const MAX_TERMS: usize = 512;
const MAX_QUERY: usize = 64;
/// How much of a note's text is indexed (characters)
const INDEXED_CHARS: usize = 32 * 1024;
use crate::codex::{NOTES_CLOSE as CLOSE, NOTES_OPEN as OPEN};
/// How many chats have their sent notes remembered
const MAX_CHATS: usize = 256;

fn hash(token: &str) -> u64 {
    token.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Thai and the scripts written without spaces: searched by three-letter pieces
fn unspaced(c: char) -> bool {
    matches!(c, '\u{e00}'..='\u{e7f}' | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}')
}

/// Words (two characters or more, lower case) and, for Thai and the like, every three characters in a row (a run of two is
/// kept whole). No dictionary, so it works on any text and costs almost nothing.
fn tokens(text: &str) -> Vec<String> {
    let mut out = vec![];
    let (mut word, mut run): (String, Vec<char>) = (String::new(), vec![]);
    let flush_word = |word: &mut String, out: &mut Vec<String>| {
        if word.chars().count() >= 2 {
            out.push(std::mem::take(word));
        } else {
            word.clear();
        }
    };
    let flush_run = |run: &mut Vec<char>, out: &mut Vec<String>| {
        match run.len() {
            0 | 1 => {}
            2 => out.push(run.iter().collect()),
            _ => out.extend(run.windows(3).map(|w| w.iter().collect::<String>())),
        }
        run.clear();
    };
    for c in text.chars().flat_map(char::to_lowercase) {
        if unspaced(c) {
            flush_word(&mut word, &mut out);
            run.push(c);
        } else if c.is_alphanumeric() {
            flush_run(&mut run, &mut out);
            word.push(c);
        } else {
            flush_word(&mut word, &mut out);
            flush_run(&mut run, &mut out);
        }
    }
    flush_word(&mut word, &mut out);
    flush_run(&mut run, &mut out);
    out
}

/// A note's terms and counts (a title counts three times, a tag twice), sorted by term, and how many words it has
pub(super) fn terms(title: &str, tags: &[String], body: &str) -> (Vec<(u64, u16)>, u32) {
    let mut counts: HashMap<u64, u16> = HashMap::new();
    let mut words = 0u32;
    let mut add = |text: &str, weight: u16| {
        for t in tokens(text) {
            words = words.saturating_add(1);
            let h = hash(&t);
            if counts.len() < MAX_TERMS || counts.contains_key(&h) {
                let c = counts.entry(h).or_default();
                *c = c.saturating_add(weight);
            }
        }
    };
    add(title, 3);
    for t in tags {
        add(t, 2);
    }
    let end = body.char_indices().nth(INDEXED_CHARS).map_or(body.len(), |(i, _)| i);
    add(&body[..end], 1);
    let mut v: Vec<(u64, u16)> = counts.into_iter().collect();
    v.sort_unstable();
    (v, words)
}

/// BM25 over `docs` (the notes the bot may see, nothing else), best first, ties by id
fn rank(docs: &[&Arc<Entry>], query: &[u64]) -> Vec<(usize, f64)> {
    let n = docs.len() as f64;
    let avg = (docs.iter().map(|e| f64::from(e.words)).sum::<f64>() / n.max(1.0)).max(1.0);
    let (k1, b) = (1.2, 0.75);
    let idf: Vec<f64> = query
        .iter()
        .map(|q| {
            let df = docs.iter().filter(|e| e.terms.binary_search_by_key(q, |t| t.0).is_ok()).count() as f64;
            (1.0 + (n - df + 0.5) / (df + 0.5)).ln()
        })
        .collect();
    let mut out: Vec<(usize, f64)> = docs
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let score: f64 = query
                .iter()
                .zip(&idf)
                .filter_map(|(q, idf)| {
                    let tf = f64::from(e.terms.binary_search_by_key(q, |t| t.0).ok().map(|j| e.terms[j].1)?);
                    Some(idf * tf * (k1 + 1.0) / (tf + k1 * (1.0 - b + b * f64::from(e.words) / avg)))
                })
                .sum();
            (score > 0.0).then_some((i, score))
        })
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(docs[a.0].summary.id.cmp(&docs[b.0].summary.id)));
    out
}

/// What a chat has already been sent: note id → the `rev` it had then
#[derive(Clone, Default, Debug)]
pub struct Seen {
    pub sent: HashMap<String, String>,
    pub bytes: usize,
    /// Every turn of the chat went through this memo (a chat made in this run), so `sent` is all it was ever sent. A chat
    /// opened from the list, or one the memo let go (MAX_CHATS), is not: `sent` may miss notes.
    pub complete: bool,
}

/// A block to hand to a bot, and what to remember once it has really been handed over
#[derive(Debug, Default)]
pub struct Built {
    pub text: String,
    pub sent: Vec<(String, String)>,
    pub bytes: usize,
}

/// The notes each chat has been sent. Forgotten with the chat.
#[derive(Default)]
pub struct Memo {
    chats: Mutex<HashMap<String, Seen>>,
}

impl Memo {
    pub fn seen(&self, chat: &str) -> Seen {
        self.chats.lock().unwrap_or_else(|e| e.into_inner()).get(chat).cloned().unwrap_or_default()
    }

    /// A new chat of this run: from its first turn on, what it was sent is all here
    pub fn track(&self, chat: &str) {
        let mut chats = self.chats.lock().unwrap_or_else(|e| e.into_inner());
        Self::room(&mut chats, chat);
        chats.entry(chat.to_owned()).or_default().complete = true;
    }

    fn room(chats: &mut HashMap<String, Seen>, chat: &str) {
        if !chats.contains_key(chat) && chats.len() >= MAX_CHATS && let Some(k) = chats.keys().next().cloned() {
            chats.remove(&k);
        }
    }

    pub fn commit(&self, chat: &str, built: &Built) {
        let mut chats = self.chats.lock().unwrap_or_else(|e| e.into_inner());
        Self::room(&mut chats, chat);
        let seen = chats.entry(chat.to_owned()).or_default();
        for (id, rev) in &built.sent {
            seen.sent.insert(id.clone(), rev.clone());
        }
        seen.bytes += built.bytes;
    }

    pub fn forget(&self, chat: &str) {
        self.chats.lock().unwrap_or_else(|e| e.into_inner()).remove(chat);
    }
}

/// `text` made safe to show inside the block (M1): invisible and control characters dropped (a body keeps its line
/// breaks, a name becomes one line), every angle bracket, ASCII or look-alike, turned into `‹` or `›`, so nothing in a
/// note can write a tag; with `lines` each line starts with `> `, so none can start a heading or a code fence.
pub(crate) fn quote(text: &str, lines: bool) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut start = lines;
    for c in text.chars() {
        let c = match c {
            '\n' | '\r' if lines => '\n',
            '\n' | '\r' | '\t' => ' ',
            c if hidden(c) => continue,
            '<' | '＜' | '﹤' => '‹',
            '>' | '＞' | '﹥' => '›',
            c => c,
        };
        if start {
            out.push_str("> ");
            start = false;
        }
        out.push(c);
        start = lines && c == '\n';
    }
    out
}

/// `text` cut to at most `max` bytes at a character boundary
fn cut(text: &str, max: usize) -> &str {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

impl Vault {
    /// The notes `bot` may see: the one door this file reads the index through (B1). Sorted by id.
    fn visible<'a>(index: &'a Index, access: &Access, bot: &Bot) -> Vec<&'a Arc<Entry>> {
        let mut all: Vec<&Arc<Entry>> = index.notes.values().filter(|e| Self::sees(access, bot, e)).collect();
        all.sort_by(|a, b| a.summary.id.cmp(&b.summary.id));
        all
    }

    /// The block for `query` (the owner's message): the `pinned` notes first (ones the owner always wants this bot to
    /// have; an id the bot may not see is ignored), then the best matches and what they link to, each as a short excerpt.
    /// A note already sent and unchanged is left out. At most [`TURN_BYTES`], and nothing past [`SESSION_BYTES`] in all.
    /// An empty `text` means there is nothing to send.
    pub fn context(&self, access: &Access, bot: &Bot, query: &str, pinned: &[String], seen: &Seen) -> Built {
        self.refresh_lately();
        if !self.ready() {
            return Built::default();
        }
        let room = TURN_BYTES.min(SESSION_BYTES.saturating_sub(seen.bytes));
        if room <= OPEN.len() + CLOSE.len() {
            return Built::default();
        }
        let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
        let docs = Self::visible(&index, access, bot);
        if docs.is_empty() {
            return Built::default();
        }
        let at: HashMap<&str, usize> = docs.iter().enumerate().map(|(i, e)| (e.summary.id.as_str(), i)).collect();
        let mut order: Vec<usize> = pinned.iter().filter_map(|id| at.get(id.as_str()).copied()).collect();
        let mut query_terms: Vec<u64> = tokens(query).iter().map(|t| hash(t)).collect();
        query_terms.sort_unstable();
        query_terms.dedup();
        query_terms.truncate(MAX_QUERY);
        let ranked = rank(&docs, &query_terms);
        let seeds: Vec<(usize, f64)> = ranked.into_iter().take(SEEDS).collect();
        // titles among the visible notes only: a title that two of them have is not followed, and a hidden twin is not counted
        let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, e) in docs.iter().enumerate() {
            by_title.entry(fold(&e.summary.title)).or_default().push(i);
        }
        let mut hops: Vec<(usize, f64)> = vec![];
        for &(i, score) in &seeds {
            for target in &docs[i].links {
                if let Some([j]) = by_title.get(target).map(Vec::as_slice) {
                    hops.push((*j, score * 0.5));
                }
            }
        }
        hops.sort_by(|a, b| b.1.total_cmp(&a.1).then(docs[a.0].summary.id.cmp(&docs[b.0].summary.id)));
        order.extend(seeds.iter().map(|s| s.0));
        order.extend(hops.iter().map(|h| h.0));
        let mut done = HashSet::new();
        order.retain(|i| done.insert(*i));
        order.truncate(MAX_NOTES);

        let mut built = Built::default();
        let mut text = String::from(OPEN);
        for i in order {
            let e = docs[i];
            // the file as it is now: the index may be older, and a changed file is scanned again
            let Ok((p, rev, _)) = self.read(e) else { continue };
            if seen.sent.get(&e.summary.id) == Some(&rev) {
                continue;
            }
            let bad = |s: &String| s.chars().any(hidden) || looks_secret(s);
            if bad(&p.title) || p.tags.iter().any(bad) || looks_secret(&p.body) {
                continue;
            }
            let body = redact(&p.body);
            let shown = cut(&body, EXCERPT);
            let mut section = format!("## {}", quote(&p.title, false));
            if !e.summary.folder.is_empty() {
                section.push_str(&format!(" ({})", quote(&e.summary.folder, false)));
            }
            section.push('\n');
            section.push_str(&quote(shown, true));
            if shown.len() < body.len() {
                section.push('…');
            }
            section.push('\n');
            if text.len() + section.len() + CLOSE.len() > room {
                continue;
            }
            text.push_str(&section);
            built.sent.push((e.summary.id.clone(), rev));
        }
        if built.sent.is_empty() {
            return Built::default();
        }
        text.push_str(CLOSE);
        built.bytes = text.len();
        built.text = text;
        built
    }
}

#[cfg(test)]
mod tests;
