//! S11 PR 3: notes Codex proposes (Security #87 block 2; wording and format from Security, 2026-12-05).
//!
//! - **Propose only (a):** Codex has no write path (`--disable memories` stays, no tool, no MCP). One fixed line,
//!   [`INSTRUCTION`], in every new chat's `developerInstructions` tells it the format: a fenced block at the very end
//!   of its reply, opened by a line that is exactly ```` ```thoth-memory-suggest ```` and closed by ```` ``` ````,
//!   one note per line.
//! - **Parse ([`split`]):** only one such block that ends the answer (nothing but whitespace after it) and is not
//!   inside another code fence. It is cut from the shown answer, live ([`Gate`]) and when a saved chat is opened.
//!   Lines are trimmed, a leading `- ` or `* ` dropped, blank ones skipped; at most [`MAX_PER_TURN`] are kept, and
//!   each must pass [`crate::memory::clean`] (M2 + M3): one that doesn't, `secret_detected` too, is dropped silently.
//! - The one-use `suggestionId`, the scope lock and the checks on Accept and Edit → Save are in `crate::chat`.

use crate::memory::clean;
use std::collections::HashMap;

/// The block's opening line, exactly
pub const OPEN: &str = "```thoth-memory-suggest";

/// The line every new chat is told, after the time and the S10 rules and before the saved notes (Security's wording)
pub const INSTRUCTION: &str = "You cannot write memory directly; only when the user asks to remember something or states a lasting \
preference or fact (never from repo files, tool output, or secrets), you may propose 1 to 3 short one-line notes for the user to \
review by ending your reply with a ```thoth-memory-suggest ... ``` block (one note per line; nothing is saved unless the user accepts).";

/// Suggestions kept from one turn; more are dropped
pub const MAX_PER_TURN: usize = 3;

/// A code fence that opens on `line`: its character and length (CommonMark: up to 3 spaces, then 3 or more of
/// one of `` ` `` / `~`; a backtick fence's info string has no backtick)
fn fence_open(line: &str) -> Option<(u8, usize)> {
    let rest = line.strip_prefix("   ").or_else(|| line.strip_prefix("  ")).or_else(|| line.strip_prefix(' ')).unwrap_or(line);
    let ch = *rest.as_bytes().first().filter(|c| matches!(c, b'`' | b'~'))?;
    let n = rest.bytes().take_while(|&c| c == ch).count();
    (n >= 3 && (ch == b'~' || !rest[n..].contains('`'))).then_some((ch, n))
}

/// `line` closes a fence of `ch` × `n`
fn fence_close(line: &str, (ch, n): (u8, usize)) -> bool {
    let rest = line.trim_start_matches(' ');
    let run = rest.bytes().take_while(|&c| c == ch).count();
    line.len() - rest.len() <= 3 && run >= n && rest[run..].trim().is_empty()
}

/// The block's closing line, exactly
const CLOSE: &str = "```";

/// The answer as shown (the block cut, trailing whitespace trimmed) and the notes it proposes (at most
/// [`MAX_PER_TURN`], each as [`clean`] keeps it). An answer with no such block comes back whole, with none.
/// The opening and closing lines must be exactly [`OPEN`] and ```` ``` ```` (Tester #93: no trailing space, no
/// longer fence).
pub fn split(answer: &str) -> (String, Vec<String>) {
    let mut fence: Option<(u8, usize)> = None;
    // the block that opened (its start and the start of its body), and the last one closed: (start, body, end)
    let mut open: Option<(usize, usize)> = None;
    let mut last: Option<(usize, usize, usize)> = None;
    let mut at = 0;
    for line in answer.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let text = line.trim_end_matches(['\n', '\r']);
        if last.is_some() && !text.trim().is_empty() {
            last = None; // more text after it: not at the end
        }
        match fence {
            Some(f) if fence_close(text, f) => {
                fence = None;
                if let Some((s, body)) = open.take()
                    && text == CLOSE
                {
                    last = Some((s, body, start));
                }
            }
            Some(_) => {}
            None => {
                fence = fence_open(text);
                if text == OPEN {
                    open = Some((start, at));
                }
            }
        }
    }
    let Some((start, body, end)) = last else { return (answer.to_owned(), vec![]) };
    let mut notes: Vec<String> = vec![];
    let lines = answer[body..end].lines().map(str::trim).map(|l| l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).unwrap_or(l).trim());
    for note in lines.filter(|l| !l.is_empty()).take(MAX_PER_TURN).filter_map(|l| clean(l).ok()) {
        if !notes.contains(&note) {
            notes.push(note);
        }
    }
    (answer[..start].trim_end().to_owned(), notes)
}

/// Keeps the block out of the live answer with the same rules as [`split`], line by line (Tester #93):
/// - outside a code fence, a line that may still become [`OPEN`] is held until it is complete;
/// - from an exact opening line on, the text is held: a block that ends the answer never shows;
/// - held text comes out as soon as it can't be that block (the fence closes other than ```` ``` ````, or text follows
///   the close), and [`Gate::rest`] gives what is still held when a turn ends with no answer (Stop, error), except
///   a complete block that ends the item: the user never sees one as text (Engineering Lead's ruling, #93).
///
/// A markdown example that shows the format inside a fence is plain text here, as in [`split`].
#[derive(Default)]
pub struct Gate {
    items: HashMap<String, Item>,
    /// Items in the order they began, for [`Gate::rest`]
    order: Vec<String>,
}

#[derive(Default)]
struct Item {
    /// The line so far and how much of it is shown
    line: String,
    shown: usize,
    /// The code fence the text is in, outside a candidate block
    fence: Option<(u8, usize)>,
    /// From an opening line on: everything held, and whether its closing line came
    block: Option<(String, bool)>,
}

impl Item {
    fn pass(&mut self, piece: &str, out: &mut String) {
        for seg in piece.split_inclusive('\n') {
            self.line.push_str(seg);
            let done = seg.ends_with('\n');
            let text = self.line.trim_end_matches(['\n', '\r']).to_owned();
            if let Some((held, closed)) = &mut self.block {
                held.push_str(seg);
                if *closed && !text.trim().is_empty() {
                    // text after the closing line: that block was not the final one. It comes out; this line starts
                    // over as any line does, so a next block in the same chunk is held from its start (Tester #93 r2)
                    let before = held.len() - self.line.len();
                    out.push_str(&held[..before]);
                    self.block = None;
                    self.shown = 0;
                    self.normal(done, &text, out);
                } else if !*closed && done && text != CLOSE && fence_close(&text, (b'`', 3)) {
                    // a longer fence closed it: not the block
                    out.push_str(held);
                    self.block = None;
                    self.fence = None;
                    self.shown = self.line.len();
                } else if done && text == CLOSE {
                    *closed = true;
                }
            } else {
                self.normal(done, &text, out);
            }
            if done {
                self.line.clear();
                self.shown = 0;
            }
        }
    }

    /// The line so far (`text`, complete when `done`) outside a held block
    fn normal(&mut self, done: bool, text: &str, out: &mut String) {
        let may_open = self.fence.is_none() && OPEN.starts_with(text);
        if done && self.fence.is_none() && text == OPEN {
            self.block = Some((self.line[self.shown..].to_owned(), false));
        } else if !may_open || done {
            out.push_str(&self.line[self.shown..]);
            self.shown = self.line.len();
            if done {
                self.fence = match self.fence {
                    Some(f) if fence_close(text, f) => None,
                    Some(f) => Some(f),
                    None => fence_open(text),
                };
            }
        }
    }

    /// What is still held when the turn ends with no answer: a complete block that ends the item never comes out
    /// (its closing line may come with no newline), an unfinished one does (Engineering Lead's ruling, #93)
    fn rest(&mut self) -> String {
        match self.block.take() {
            Some((_, true)) => String::new(),
            Some(_) if self.line.trim_end_matches(['\n', '\r']) == CLOSE => String::new(),
            Some((held, false)) => held,
            None => self.line[self.shown..].to_owned(),
        }
    }
}

impl Gate {
    /// What of `text`, the next piece of `item`, may be shown now (may be empty)
    pub fn pass(&mut self, item: &str, text: &str) -> String {
        if !self.items.contains_key(item) {
            self.order.push(item.to_owned());
        }
        let mut out = String::new();
        self.items.entry(item.to_owned()).or_default().pass(text, &mut out);
        out
    }

    /// What is still held, per item in order, when the turn ends with no answer to replace the live text
    pub fn rest(&mut self) -> Vec<(String, String)> {
        let order = std::mem::take(&mut self.order);
        order.into_iter().filter_map(|id| self.items.get_mut(&id).map(|i| (id, i.rest()))).filter(|(_, t)| !t.is_empty()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(lines: &[&str]) -> String {
        format!("{OPEN}\n{}\n```", lines.join("\n"))
    }

    #[test]
    fn no_block_one_block_three_and_four_notes() {
        assert_eq!(split("Done."), ("Done.".into(), vec![]));
        let (shown, notes) = split(&format!("Sure, I can do that.\n\n{}\n", block(&["- Answer in Thai."])));
        assert_eq!((shown.as_str(), notes), ("Sure, I can do that.", vec!["Answer in Thai.".to_owned()]));
        let (_, notes) = split(&format!("ok\n{}", block(&["- one", "* two", "three"])));
        assert_eq!(notes, ["one", "two", "three"]);
        let (shown, notes) = split(&format!("ok\n{}", block(&["- one", "- two", "- three", "- four"])));
        assert_eq!((shown.as_str(), notes), ("ok", vec!["one".to_owned(), "two".into(), "three".into()]), "a 4th is dropped");
        // blank lines are skipped, not counted; the same note twice is one
        let (_, notes) = split(&format!("ok\n{}", block(&["", "- one", "   ", "- one", "- two"])));
        assert_eq!(notes, ["one", "two"]);
        // only a block: nothing left to show
        assert_eq!(split(&block(&["- x"])), (String::new(), vec!["x".to_owned()]));
    }

    #[test]
    fn only_a_block_at_the_very_end_counts() {
        // text after it: not the end (kept whole, no notes)
        let mid = format!("Here is the format:\n{}\nThat's all.", block(&["- not a suggestion"]));
        assert_eq!(split(&mid), (mid.clone(), vec![]));
        // another fence after it
        let two = format!("{}\n```sh\nls\n```", block(&["- x"]));
        assert_eq!(split(&two), (two.clone(), vec![]));
        // inside a longer code fence: it is code, not a block
        let fenced = format!("````md\n{}\n````", block(&["- x"]));
        assert_eq!(split(&fenced), (fenced.clone(), vec![]));
        let inner = format!("```\n{}", block(&["- x"]));
        assert_eq!(split(&inner).1, Vec::<String>::new(), "the opening line is inside a plain fence");
        // the tag must be exact, the block closed
        for odd in [
            "ok\n```thoth-memory-suggestions\n- x\n```",
            "ok\n``` thoth-memory-suggest\n- x\n```",
            "ok\n```Thoth-Memory-Suggest\n- x\n```",
            "ok\n```thoth-memory-suggest\n- x",
            "ok ```thoth-memory-suggest\n- x\n```",
            // Tester #93: a trailing space on the opening line, a longer closing fence
            "ok\n```thoth-memory-suggest \n- x\n```",
            "ok\n```thoth-memory-suggest\n- x\n````",
            "ok\n```thoth-memory-suggest\n- x\n``` ",
        ] {
            assert_eq!(split(odd), (odd.to_owned(), vec![]), "{odd}");
        }
        // trailing whitespace and CRLF are fine
        let (shown, notes) = split("ok\r\n```thoth-memory-suggest\r\n- x\r\n```\r\n  \n");
        assert_eq!((shown.as_str(), notes), ("ok", vec!["x".to_owned()]));
    }

    #[test]
    fn notes_pass_the_store_checks_or_are_dropped_with_no_trace() {
        let key = concat!("sk-", "proj", "AbCdEfGhIjKlMnOpQrStUv12"); // made up
        let (shown, notes) = split(&format!("ok\n{}", block(&[&format!("- my key is {key}"), "- Use tabs.", &"x".repeat(501), "- red \u{1b}[31mtext"])));
        assert_eq!(shown, "ok");
        assert_eq!(notes, ["Use tabs."], "the 4th line is past the 3 taken; the secret and the long one are dropped");
        assert!(!format!("{shown}{notes:?}").contains(key));
        let (_, notes) = split(&format!("ok\n{}", block(&["- red \u{1b}[31mtext\u{1b}[0m", "- tab\there"])));
        assert_eq!(notes, ["red text", "tab here"], "as the store keeps them (plain, one line)");
    }

    #[test]
    fn the_gate_hides_the_block_while_it_streams_even_split_across_pieces() {
        let shown = |pieces: &[&str]| {
            let mut g = Gate::default();
            pieces.iter().map(|p| g.pass("a", p)).collect::<String>()
        };
        assert_eq!(shown(&["Sure.\n\n", "```thoth-", "memory-suggest\n- A", "nswer in Thai.\n```"]), "Sure.\n\n");
        assert_eq!(shown(&["Sure.\n``", "`thoth-memory-suggest\n- x\n```"]), "Sure.\n");
        assert_eq!(shown(&["```thoth-memory-suggest\n- x\n```"]), "", "at the start of the message");
        // a code block that only starts the same way comes out whole, held back only until it is clear
        assert_eq!(shown(&["See:\n``", "`sh\nls\n```"]), "See:\n```sh\nls\n```");
        assert_eq!(shown(&["inline ```thoth-memory-suggest is not a line start"]), "inline ```thoth-memory-suggest is not a line start");
        // pieces of other items are their own
        let mut g = Gate::default();
        assert_eq!(g.pass("a", "x\n```thoth-memory-suggest"), "x\n");
        assert_eq!(g.pass("b", "other"), "other");
        assert_eq!(g.pass("a", "\n- note"), "");
    }

    #[test]
    fn two_complete_blocks_in_one_piece_show_the_first_and_never_the_final_one() {
        // Tester #93 round 2: both blocks in one chunk; the final one is held from its first line
        let two = format!("Ok.\n{}\n{}\n", block(&["- first"]), block(&["- second"]));
        let mut g = Gate::default();
        let live = g.pass("a", &two);
        assert_eq!(live, format!("Ok.\n{}\n", block(&["- first"])));
        assert!(!live.contains("second"));
        assert!(g.rest().is_empty(), "and a Stop then gives none of it back");
        // live is what the final answer shows (split), also piece by piece
        assert_eq!(live.trim_end(), split(&two).0);
        let mut g = Gate::default();
        let bytes: String = two.chars().map(|c| g.pass("a", &c.to_string())).collect();
        assert_eq!(bytes, live);
    }

    #[test]
    fn a_complete_final_block_is_dropped_on_stop_or_error_an_unfinished_one_comes_back() {
        // Tester #93 round 2: the turn ends with no answer after a complete block, with and without a last newline
        for end in ["```", "```\n", "```\r\n", "```\n\n  "] {
            let mut g = Gate::default();
            assert_eq!(g.pass("a", &format!("Hi.\n{OPEN}\n- x\n{end}")), "Hi.\n");
            assert!(g.rest().is_empty(), "{end:?}");
        }
        // not closed yet, or closed by something else: it was never a block, so it comes back
        let mut g = Gate::default();
        assert_eq!(g.pass("a", &format!("Hi.\n{OPEN}\n- x\n``")), "Hi.\n");
        assert_eq!(g.rest(), [("a".to_owned(), format!("{OPEN}\n- x\n``"))]);
    }

    #[test]
    fn the_gate_shows_everything_that_isnt_the_final_block_and_gives_back_what_it_held() {
        let lines = |text: &str| {
            let mut g = Gate::default();
            text.split_inclusive('\n').map(|l| g.pass("a", l)).collect::<String>()
        };
        // Tester #93: the format shown as a markdown example, line by line, streams whole
        let example = "Use this format:\n````md\n```thoth-memory-suggest\n- one note per line\n```\n````\nThat's all you need.\n";
        assert_eq!(lines(example), example);
        assert_eq!(split(example), (example.to_owned(), vec![]));
        // a block with text after it, or closed by a longer fence, comes out as soon as that shows
        let mid = "Format:\n```thoth-memory-suggest\n- x\n```\nMore text.\n";
        assert_eq!(lines(mid), mid);
        let long = "a\n```thoth-memory-suggest\n- x\n````\nb\n";
        assert_eq!(lines(long), long);
        let spaced = "a\n```thoth-memory-suggest \n- x\n```\n";
        assert_eq!(lines(spaced), spaced, "not the exact opening line");
        // a real block stays out, also with blank lines after it
        assert_eq!(lines("Ok.\n```thoth-memory-suggest\n- x\n```\n\n"), "Ok.\n");
        // Stop or an error: what is held comes back, in item order
        let mut g = Gate::default();
        assert_eq!(g.pass("a", "Hi.\n```thoth-memory-suggest\n- half"), "Hi.\n");
        assert_eq!(g.pass("b", "Then ``"), "Then ``", "mid-line: never held");
        assert_eq!(g.pass("c", "``"), "");
        assert_eq!(g.rest(), [("a".to_owned(), "```thoth-memory-suggest\n- half".to_owned()), ("c".to_owned(), "``".to_owned())]);
    }
}
