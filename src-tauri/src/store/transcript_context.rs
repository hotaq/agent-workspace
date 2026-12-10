//! Bounded, plain-text context assembled exclusively from stored chat messages.

use crate::memory::looks_secret;

/// One stored message, after [`for_store`]: longer text is cut (head and tail) to this
pub const MESSAGE_BYTES: usize = 64 * 1024;
/// One chat's transcript file: the storage refuses to grow it past this (8 MiB, half the chat index's 16 MiB limit)
pub const TRANSCRIPT_BYTES: usize = 8 * 1024 * 1024;

const MASK: &str = "[redacted]";

#[derive(Debug, PartialEq, Eq)]
pub enum Role { User, Assistant }

pub struct Message {
    pub role: Role,
    pub text: String,
}

/// `text` with what looks like a secret replaced by `[redacted]`, so `looks_secret` is false for the result.
/// Order: private key blocks, then single words, then the whole line, then (last resort) the whole text.
/// It runs on the whole message, before any cut, so a key is never left half cut.
pub fn redact(text: &str) -> String {
    if !looks_secret(text) {
        return text.to_owned();
    }
    let lower = text.to_ascii_lowercase();
    let mut without_blocks = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(start) = lower[at..].find("-----begin").map(|i| i + at) {
        let line_end = lower[start..].find('\n').map_or(lower.len(), |i| i + start);
        if !lower[start..line_end].contains("private key") {
            without_blocks.push_str(&text[at..line_end]);
            at = line_end;
            continue;
        }
        without_blocks.push_str(&text[at..start]);
        without_blocks.push_str(MASK);
        at = lower[line_end..].find("-----end").and_then(|i| lower[line_end + i + 8..].find("-----").map(|j| line_end + i + 8 + j + 5)).unwrap_or(lower.len());
    }
    without_blocks.push_str(&text[at..]);
    let mut out = String::with_capacity(without_blocks.len());
    for line in without_blocks.split_inclusive('\n') {
        if !looks_secret(line) {
            out.push_str(line);
            continue;
        }
        let mut redacted = String::with_capacity(line.len());
        for token in line.split_inclusive(char::is_whitespace) {
            let word = token.trim_end();
            if looks_secret(word) { redacted.push_str(MASK); redacted.push_str(&token[word.len()..]); } else { redacted.push_str(token); }
        }
        if looks_secret(&redacted) {
            redacted = format!("{MASK}{}", if line.ends_with('\n') { "\n" } else { "" });
        }
        out.push_str(&redacted);
    }
    if looks_secret(&out) { MASK.to_owned() } else { out }
}

/// What the storage writes for one message: [`redact`]ed first, then cut to [`MESSAGE_BYTES`]
pub fn for_store(text: &str) -> String {
    let text = redact(text);
    if text.len() <= MESSAGE_BYTES { text } else { cut(&text, MESSAGE_BYTES).unwrap_or_default() }
}

/// Keeps the head and tail of `text` in at most `limit` bytes (on char boundaries), with a marker.
fn cut(text: &str, limit: usize) -> Option<String> {
    let marker = |n: usize| format!("\n[{n} bytes cut]\n");
    let room = limit.checked_sub(marker(text.len()).len())?;
    let (mut head, mut tail) = (room / 2, room - room / 2);
    while !text.is_char_boundary(head) { head -= 1; }
    while !text.is_char_boundary(text.len() - tail) { tail -= 1; }
    Some(format!("{}{}{}", &text[..head], marker(text.len() - head - tail), &text[text.len() - tail..]))
}

pub fn context(messages: &[Message], max_bytes: usize) -> Result<String, ()> {
    let render = |m: &Message| format!("{}: {}\n", match m.role { Role::User => "User", Role::Assistant => "Assistant" }, redact(&m.text));
    let mut rendered: Vec<String> = messages.iter().map(render).collect();
    if rendered.iter().map(String::len).sum::<usize>() <= max_bytes {
        return Ok(rendered.concat());
    }
    let notice = |count| format!("[{count} message omitted]\n");
    let reserve = notice(messages.len()).len();
    if reserve > max_bytes { return Err(()); }
    let mut priority = Vec::new();
    for index in [messages.iter().rposition(|m| m.role == Role::User), messages.iter().rposition(|m| m.role == Role::Assistant), messages.iter().position(|m| m.role == Role::User)].into_iter().flatten() {
        if !priority.contains(&index) { priority.push(index); }
    }
    let order: Vec<usize> = priority.iter().copied().chain((0..messages.len()).rev().filter(|i| !priority.contains(i))).collect();
    let mut selected = Vec::new();
    let mut size = reserve;
    for index in order {
        let left = max_bytes - size;
        // A priority message longer than the room left is cut (head and tail), never dropped whole;
        // at most half the budget, so one huge message cannot crowd out the other two.
        if rendered[index].len() > left && priority.contains(&index) {
            if let Some(short) = cut(&rendered[index], left.min(max_bytes / 2)) { rendered[index] = short; }
        }
        if rendered[index].len() <= left {
            size += rendered[index].len();
            selected.push(index);
        }
    }
    selected.sort_unstable();
    let mut text = notice(messages.len() - selected.len());
    for index in selected { text.push_str(&rendered[index]); }
    Ok(text)
}

pub fn history_budget(configured: usize, window: Option<usize>, used: usize, prompt: usize, reserve: usize) -> usize {
    let cap = configured.clamp(1_000, 64_000).saturating_mul(4).min(65_536);
    let remaining = window.unwrap_or(128_000).saturating_sub(used).saturating_sub(prompt).saturating_sub(reserve);
    cap.min(remaining)
}

pub fn unseen(messages: &[Message], live_cursor: Option<usize>, max_bytes: usize) -> Result<String, ()> {
    let start = live_cursor.unwrap_or(0);
    context(messages.get(start..).ok_or(())?, max_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn msg(role: Role, text: &str) -> Message { Message { role, text: text.into() } }

    #[test]
    fn priority_keeps_first_user_and_latest_user_and_assistant() {
        let messages = [msg(Role::User, "first question"), msg(Role::Assistant, &"older ".repeat(30)), msg(Role::User, "recent question"), msg(Role::Assistant, "recent answer")];
        let text = context(&messages, 110).unwrap();
        assert!(text.contains("first question") && text.contains("recent question") && text.contains("recent answer"));
        assert!(!text.contains("older older"));
        assert!(text.contains("1 message omitted"));
        assert!(text.len() <= 110);
    }

    #[test]
    fn oversize_latest_user_is_cut_head_and_tail_not_dropped() {
        let mut messages: Vec<Message> = (0..200).map(|i| msg(if i % 2 == 0 { Role::User } else { Role::Assistant }, &format!("m{i} {}", "x".repeat(800)))).collect();
        messages.push(msg(Role::User, &format!("HEAD {} TAIL", "ก".repeat(80_000 / 3))));
        messages.push(msg(Role::Assistant, "latest answer"));
        for budget in [64_000, 32_000, 4_096] {
            let text = context(&messages, budget).unwrap();
            assert!(text.len() <= budget, "{budget}: {}", text.len());
            assert!(text.contains("User: HEAD") && text.contains("TAIL\n") && text.contains("bytes cut]"), "{budget}");
            assert!(text.contains("Assistant: latest answer"), "{budget}");
            assert!(text.contains("User: m0 "), "{budget}");
        }
    }

    const SECRETS: [&str; 11] = [
        "use sk-abcdefghijklmnopqrstuvwxyz0123 now",
        "my password: hunter2 ok",
        "password:\nhunter2",
        "Authorization: Bearer abcdefghijklmnopqrstuvwxyz0123",
        "key AKIAIOSFODNN7EXAMPLE here",
        "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijk end",
        "see https://user:pw@example.com/x",
        "?key=AIzaSyA-abcdefghijklmnopqrstuvwxyz0123456 tail",
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\nabc123\n-----END RSA PRIVATE KEY-----\nafter",
        "-----BEGIN PRIVATE KEY-----\nno end marker and a body",
        "a, b;AKIAIOSFODNN7EXAMPLE,c",
    ];

    #[test]
    fn redact_leaves_no_secret_and_keeps_plain_text() {
        for text in SECRETS {
            let out = redact(text);
            assert!(!looks_secret(&out), "{text:?} -> {out:?}");
            assert!(out.contains("[redacted]"), "{text:?}");
        }
        let plain = "แก้ไฟล์ ~/proj/src/main.rs แล้วรัน cargo test\nthe token count is high\n";
        assert_eq!(redact(plain), plain);
        assert_eq!(redact("keep this\npassword: x\nand this"), "keep this\n[redacted]\nand this");
        assert!(redact("-----BEGIN PRIVATE KEY-----\nzz\n-----END PRIVATE KEY-----\nafter").ends_with("after"));
    }

    #[test]
    fn context_and_store_redact_before_they_cut() {
        // a key that would straddle the cut point must not survive as a fragment
        let key = "sk-abcdefghijklmnopqrstuvwxyz0123";
        let big = format!("{}{key}{}", "a ".repeat(40_000), " b".repeat(40_000));
        let messages = [msg(Role::User, &big), msg(Role::Assistant, "ok")];
        for budget in [4_096, 32_000, 64_000] {
            let text = context(&messages, budget).unwrap();
            assert!(!text.contains("sk-") && !text.contains("abcdefghij"), "{budget}");
        }
        let stored = for_store(&big);
        assert!(stored.len() <= MESSAGE_BYTES && !stored.contains("sk-") && stored.contains("bytes cut]"));
        assert_eq!(for_store("short answer"), "short answer");
        assert_eq!(TRANSCRIPT_BYTES, 8 * 1024 * 1024);
    }

    #[test]
    fn cut_respects_char_boundaries_and_tiny_limits() {
        let text = "ก".repeat(100);
        for limit in 0..text.len() {
            if let Some(short) = cut(&text, limit) { assert!(short.len() <= limit); }
        }
        assert!(cut(&text, 10).is_none());
    }

    #[test]
    fn live_session_gets_only_unseen_messages_and_dead_session_gets_all() {
        let messages = [msg(Role::User, "first"), msg(Role::Assistant, "second")];
        let live = unseen(&messages, Some(1), 1024).unwrap();
        assert!(!live.contains("first") && live.contains("second"));
        assert!(unseen(&messages, None, 1024).unwrap().contains("first"));
        assert!(unseen(&messages, Some(3), 1024).is_err());
    }

    #[test]
    fn budget_reserves_remaining_window_and_caps_preferences() {
        assert_eq!(history_budget(16_000, None, 0, 0, 0), 64_000);
        assert_eq!(history_budget(1_000, Some(10_000), 2_000, 1_000, 500), 4_000);
        assert_eq!(history_budget(64_000, Some(10_000), 2_000, 1_000, 500), 6_500);
        assert_eq!(history_budget(16_000, Some(2_000), 2_000, 1, 1), 0);
        assert_eq!(history_budget(999, None, 0, 0, 0), 4_000);
        assert_eq!(history_budget(usize::MAX, None, 0, 0, 0), 65_536);
    }
}
