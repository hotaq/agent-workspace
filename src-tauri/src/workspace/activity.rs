//! What a folder turn did, as plain text.

use super::*;

// ---- activity ----

/// The method of the message Thoth makes for the row of a memory call in a Codex chat (a message of its own, never one of Codex's)
pub const MEMORY_ROW: &str = "thoth/memoryRow";

/// Longest text of one activity field we pass on (bytes); longer text ends with "…"
pub const MAX_ACTIVITY_TEXT: usize = 64 * 1024;

/// One thing a folder chat's turn did, for the screen: plain text only (escape sequences and control characters
/// removed, long text cut)
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Activity {
    /// Codex's item id (the turn id for a diff)
    pub item: String,
    /// `command`, `fileChange`, `webSearch`, `mcpToolCall` or `diff`
    pub kind: &'static str,
    /// `started`, `output` (a piece of command output), `completed` or `updated` (the turn's diff)
    pub phase: &'static str,
    /// Codex's status (`inProgress`, `completed`, `failed`, `declined`), when it gives one
    pub status: Option<String>,
    pub detail: Value,
}

/// A character outside the emoji blocks that still takes U+FE0F: ©, ®, ‼, ™, ℹ, arrows, 〰, 〽, ㊗, ㊙
fn emoji_base(c: char) -> bool {
    matches!(c, '\u{A9}' | '\u{AE}' | '\u{203C}' | '\u{2049}' | '\u{2122}' | '\u{2139}' | '\u{2194}'..='\u{21AA}' | '\u{3030}' | '\u{303D}' | '\u{3297}' | '\u{3299}')
}

/// An emoji or pictograph (what a zero-width joiner may join): the emoji blocks, and the symbols ❤ ♂ ♀ ⚕ that come in sequences
fn emoji(c: char) -> bool {
    matches!(c, '\u{1F000}'..='\u{1FAFF}' | '\u{2600}'..='\u{27BF}' | '\u{2300}'..='\u{23FF}' | '\u{2B00}'..='\u{2BFF}')
}

/// `text` without terminal escape sequences (CSI, OSC and other ESC sequences), control characters other than
/// newline and tab, bidirectional controls or invisible format characters (zero-width, tag block), cut at [`MAX_ACTIVITY_TEXT`]
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(MAX_ACTIVITY_TEXT));
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    // CSI: parameters and intermediates, then one final byte @..~
                    while let Some(&n) = chars.peek() {
                        chars.next();
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | '_' | '^') => {
                    // OSC / DCS / APC / PM: up to BEL or ST (ESC \)
                    while let Some(n) = chars.next() {
                        if n == '\u{7}' || (n == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\u{9b}' => {
                for n in chars.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            '\n' | '\t' => out.push(c),
            // bidirectional overrides, embeddings, isolates and marks: they can make text read in another order
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}' => {}
            // a zero-width joiner stays only between two emoji (👩‍❤️‍👨, 🏃‍♂️): an emoji on each side, a variation selector allowed before it
            '\u{200D}' => {
                if out.chars().rev().find(|&p| p != '\u{FE0F}').is_some_and(emoji) && chars.peek().is_some_and(|&n| emoji(n)) {
                    out.push(c);
                }
            }
            // a variation selector stays only as emoji presentation (U+FE0F) right after a character that has one (❤️, ™️, 1️⃣): the other
            // fifteen, and the supplement U+E0100..E01EF, carry a hidden byte each ("emoji smuggling")
            '\u{FE0F}' => {
                if out.chars().next_back().is_some_and(|p| emoji(p) || emoji_base(p) || (matches!(p, '0'..='9' | '#' | '*') && chars.peek() == Some(&'\u{20E3}'))) {
                    out.push(c);
                }
            }
            // invisible format characters (Unicode Cf and look-alikes): zero-width space/joiners, word joiner and invisible operators, the
            // byte-order mark, soft hyphen, combining grapheme joiner, Mongolian vowel separator, Hangul fillers, interlinear marks, the
            // tag block (U+E0000..E007F, "ASCII smuggling": text a reader cannot see but a model reads), the variation selectors above, and the
            // unassigned characters Unicode shows nothing for (the rest of U+E0000..E0FFF, U+FFF0..FFF8).
            // The visible Cf signs (Arabic number signs, Kaithi number signs) stay
            '\u{00AD}' | '\u{034F}' | '\u{070F}' | '\u{115F}' | '\u{1160}' | '\u{180E}' | '\u{200B}'..='\u{200C}' | '\u{2060}'..='\u{206F}'
            | '\u{2800}' | '\u{3164}' | '\u{FE00}'..='\u{FE0E}' | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}' | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}'
            // invisible combining marks (Mn, not Cf): the Mongolian free variation selectors and the Khmer inherent vowels. Any two invisible
            // characters can carry a hidden bit each (Security I4)
            | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180D}' | '\u{180F}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
        if out.len() >= MAX_ACTIVITY_TEXT {
            let mut cut = MAX_ACTIVITY_TEXT;
            while !out.is_char_boundary(cut) {
                cut -= 1;
            }
            out.truncate(cut);
            out.push('…');
            break;
        }
    }
    out
}

/// [`plain`] of the end of `text`, and whether it was cut: a long command output keeps its last
/// [`MAX_ACTIVITY_TEXT`] (from a line start when one is near). The flag says so, not a mark in the text, as an output
/// may start with "…" itself (Tester #76: the end of an output is what you read)
pub fn plain_tail(text: &str) -> (String, bool) {
    if text.len() <= MAX_ACTIVITY_TEXT {
        return (plain(text), false);
    }
    let mut at = text.len() - MAX_ACTIVITY_TEXT + 1;
    while !text.is_char_boundary(at) {
        at += 1;
    }
    let tail = &text[at..];
    let tail = tail.find('\n').filter(|&n| n < 4096).map_or(tail, |n| &tail[n + 1..]);
    (plain(tail), true)
}

pub(super) fn text_of(v: &Value) -> Value {
    v.as_str().map_or(Value::Null, |s| json!(plain(s)))
}

impl Activity {
    /// The row of a memory tool call (S28), built from what Thoth kept, never from the model's words. `None` where nothing shows: the
    /// All-chats card is its own row, and a refused read or search shows nothing
    /// (S28: shown as "Saved to memory", a refusal, or one folded "Read N memories").
    pub fn memory(item: &str, tool: &str, done: &crate::memory::tools::Done) -> Option<Self> {
        let (status, detail) = match (tool, &done.saved) {
            (_, Some(saved)) => (
                "completed",
                json!({"tool": tool, "ref": saved.reference, "id": saved.id, "scope": match saved.scope { crate::memory::Scope::All => "all", crate::memory::Scope::Bot(_) => "bot", crate::memory::Scope::Folder(_) => "folder" }, "text": plain(&saved.text), "outside": saved.outside}),
            ),
            ("memory_save", None) if done.proposal.is_some() => return None, // the All-chats card is its own row
            ("rule_add", None) if !done.is_error => return None, // S36: the rule card is its own row
            ("memory_save" | "rule_add", None) => {
                let mut detail = json!({"tool": tool, "error": done.result["error"], "message": done.result["message"]});
                if let Some(rule) = &done.same_rule {
                    detail["text"] = json!(plain(rule)); // S36: `Already a rule "…"`
                }
                ("declined", detail)
            }
            _ if done.is_error => return None,
            (_, None) => {
                let count = done.result["results"].as_array().map_or(1, Vec::len);
                ("completed", json!({"tool": tool, "count": count}))
            }
        };
        Some(Self { item: item.to_owned(), kind: "memory", phase: "completed", status: Some(status.to_owned()), detail })
    }

    /// The activity in one notification [`Conversation::run_with`] passed on, or `None`
    pub fn read(msg: &Value) -> Option<Self> {
        let p = &msg["params"];
        let method = msg["method"].as_str()?;
        // S28: the row of a memory call, made by Thoth itself ([`MEMORY_ROW`]); Codex never sends this method, and the lane passes on only a short list of Codex's methods, so one with this name is dropped (pinned by `s30_a_thoth_row_sent_by_codex_is_dropped…`)
        if method == MEMORY_ROW {
            return Some(Self { item: p["item"].as_str()?.into(), kind: "memory", phase: "completed", status: p["status"].as_str().map(str::to_owned), detail: p["detail"].clone() });
        }
        if method == "item/commandExecution/outputDelta" {
            return Some(Self { item: p["itemId"].as_str()?.into(), kind: "command", phase: "output", status: None, detail: json!({ "delta": text_of(&p["delta"]) }) });
        }
        if method == "turn/diff/updated" {
            return Some(Self { item: p["turnId"].as_str()?.into(), kind: "diff", phase: "updated", status: None, detail: json!({ "diff": text_of(&p["diff"]) }) });
        }
        let phase = match method {
            "item/started" => "started",
            "item/completed" => "completed",
            _ => return None,
        };
        let it = &p["item"];
        let (kind, detail) = match it["type"].as_str()? {
            "commandExecution" => {
                // `outputCut`: `output` is only the end of it (the screen joins it to the pieces it streamed)
                let (output, cut) = it["aggregatedOutput"].as_str().map_or((Value::Null, false), |s| {
                    let (tail, cut) = plain_tail(s);
                    (json!(tail), cut)
                });
                ("command", json!({ "command": text_of(&it["command"]), "cwd": text_of(&it["cwd"]), "exitCode": it["exitCode"], "durationMs": it["durationMs"], "output": output, "outputCut": cut }))
            }
            "fileChange" => {
                let changes: Vec<Value> = it["changes"].as_array().into_iter().flatten()
                    .map(|c| json!({ "path": text_of(&c["path"]), "kind": c["kind"]["type"].as_str().map(plain), "diff": text_of(&c["diff"]) }))
                    .collect();
                ("fileChange", json!({ "changes": changes }))
            }
            "webSearch" => {
                // `results` comes only from a standalone search (Codex 0.169.0 schema: optional, often null); the
                // `action` says what was done: search, openPage or findInPage (with its URL)
                let results = it["results"].as_array().map(|all| {
                    all.iter().map(|r| json!({ "title": text_of(&r["title"]), "url": text_of(&r["url"]) })).collect::<Vec<Value>>()
                });
                let a = &it["action"];
                let action = if a.is_object() { json!({ "type": text_of(&a["type"]), "url": text_of(&a["url"]), "pattern": text_of(&a["pattern"]) }) } else { Value::Null };
                ("webSearch", json!({ "query": text_of(&it["query"]), "results": results, "action": action }))
            }
            "mcpToolCall" => {
                let result: Vec<Value> = it["result"]["content"].as_array().into_iter().flatten().filter(|c| c["type"] == "text").map(|c| text_of(&c["text"])).collect();
                let arguments = if it["arguments"].is_null() { Value::Null } else { json!(plain(&it["arguments"].to_string())) };
                ("mcpToolCall", json!({ "server": text_of(&it["server"]), "tool": text_of(&it["tool"]), "arguments": arguments, "result": result, "error": text_of(&it["error"]["message"]) }))
            }
            _ => return None,
        };
        Some(Self { item: it["id"].as_str()?.into(), kind, phase, status: it["status"].as_str().map(plain), detail })
    }
}
