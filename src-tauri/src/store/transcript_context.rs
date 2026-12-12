//! Bounded, plain-text context assembled exclusively from stored chat messages.

use crate::memory::{ends_open, looks_secret};

/// One stored message, after [`for_store`]: longer text is cut (head and tail) to this
pub const MESSAGE_BYTES: usize = 64 * 1024;
/// One chat's transcript file: the storage refuses to grow it past this (8 MiB, half the chat index's 16 MiB limit)
pub const TRANSCRIPT_BYTES: usize = 8 * 1024 * 1024;

/// The least that stays of a cut message (its `User: ` label and a few words)
const MIN_KEPT: usize = 64;

const MASK: &str = "[redacted]";

/// How many bytes of messages that are too big for the room left [`context`] may still redact, to see whether a private
/// key block in them makes them small enough (redacting costs about 22 ms a MiB)
const SHRINK_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        let mut assigned = false; // after `name=value` the rest of the line may be a passphrase (`password=a b c`)
        for token in line.split_inclusive(char::is_whitespace) {
            let word = token.trim_end();
            if assigned { if redacted.ends_with(MASK) { redacted.push_str(&token[word.len()..]); } else { redacted.push_str(MASK); redacted.push_str(&token[word.len()..]); } }
            else if looks_secret(word) { assigned = word.contains(['=', ':']); redacted.push_str(MASK); redacted.push_str(&token[word.len()..]); } else { redacted.push_str(token); }
        }
        while redacted.contains("[redacted] [redacted]") { redacted = redacted.replace("[redacted] [redacted]", MASK); } // one mask for a run of words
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
    if text.len() <= MESSAGE_BYTES { return text; }
    cut_safe(&text, MESSAGE_BYTES).or_else(|| cut_safe(&text, MESSAGE_BYTES / 2)).unwrap_or_else(|| MASK.to_owned())
}

/// [`cut`], then [`redact`] again: a cut can make a secret out of what was not one (`xsk-…` cut after the `x` is a
/// key). `None` when it still does not fit `limit` (redacting can add a few bytes).
pub(crate) fn cut_safe(text: &str, limit: usize) -> Option<String> {
    cut_safe_with(text, limit, "")
}

fn cut_safe_with(text: &str, limit: usize, prefix: &str) -> Option<String> {
    let short = redact(&cut(text, limit, prefix)?);
    (short.len() <= limit).then_some(short)
}

/// Keeps the head and tail of `text` in at most `limit` bytes (on char boundaries), with a marker.
/// `text` itself when it already fits. `None` when less than [`MIN_KEPT`] bytes of the text would stay: a bare marker helps nobody.
fn cut(text: &str, limit: usize, prefix: &str) -> Option<String> {
    if text.len() <= limit { return Some(text.to_owned()); }
    let marker = |n: usize| format!("\n{prefix}[{n} bytes cut]\n{prefix}");
    let room = limit.checked_sub(marker(text.len()).len()).filter(|&room| room >= MIN_KEPT)?;
    let (mut head, mut tail) = (room / 2, room - room / 2);
    while !text.is_char_boundary(head) { head -= 1; }
    while !text.is_char_boundary(text.len() - tail) { tail -= 1; }
    Some(format!("{}{}{}", &text[..head], marker(text.len() - head - tail), &text[text.len() - tail..]))
}

/// `text` with its first line that has text masked: the value of a secret name that the message before it left open
/// (`password:` and then the next message `hunter2`)
pub fn mask_first_line(text: &str) -> String {
    let start = text.len() - text.trim_start().len();
    if start >= text.len() { return text.to_owned(); }
    let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
    format!("{}{MASK}{}", &text[..start], &text[end..])
}

pub fn context(messages: &[Message], max_bytes: usize) -> Result<String, ()> {
    context_with(messages, max_bytes, None)
}

/// Quote message content separately from trusted role labels. Even a cut inside a line
/// must prefix the new tail so it cannot become a role label.
pub(crate) fn context_with(messages: &[Message], max_bytes: usize, quote: Option<fn(&str) -> String>) -> Result<String, ()> {
    let prefix = if quote.is_some() { "> " } else { "" };
    // A message that ends with `password:` and no value: the value is the first non-empty line of the next one that
    // has text. Only the end of the earlier message is looked at, raw: redacting it first would hide a name that is
    // still open behind a mask (`pwd=abc token:`).
    let open_before = |i: usize| (0..i).rev().find(|&j| !messages[j].text.trim().is_empty()).is_some_and(|j| ends_open(&messages[j].text));
    // redacts one message: only those that can be selected pay for it
    let render = |i: usize| {
        let mut text = redact(&messages[i].text);
        if open_before(i) { text = mask_first_line(&text); }
        if let Some(quote) = quote { text = quote(&text); }
        format!("{}: {text}\n", match messages[i].role { Role::User => "User", Role::Assistant => "Assistant" })
    };
    // what a message costs before it is redacted: its text and a label ("Assistant: ", newline)
    let raw_len = |i: usize| messages[i].text.len() + 12;
    if (0..messages.len()).map(raw_len).sum::<usize>() <= max_bytes {
        let all: String = (0..messages.len()).map(render).collect();
        if all.len() <= max_bytes { return Ok(all); }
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
    let mut shrink_room = SHRINK_BYTES;
    for (rank, index) in order.into_iter().enumerate() {
        let left = max_bytes - size;
        // A priority message (they come first in `order`) that is longer than the room left, less what the
        // priority messages after it keep (up to a quarter of the budget each), is cut (head and tail), never
        // dropped whole; so one huge message cannot crowd out the others.
        let rendered = if rank < priority.len() {
            let later: usize = priority[rank + 1..].iter().map(|&j| raw_len(j).min(max_bytes / 4)).sum();
            let cap = left.saturating_sub(later);
            let mut text = render(index);
            if text.len() > cap {
                // a cut that does not fit `cap` (a quarter-budget share) may still fit `left`: never drop the message for that
                if let Some(short) = cut_safe_with(&text, cap, prefix).or_else(|| cut_safe_with(&text, left, prefix)) { text = short; }
            }
            text
        } else if raw_len(index) <= left {
            render(index)
        } else if raw_len(index) <= shrink_room && messages[index].text.contains("-----") {
            // too big raw, but a private key block (`-----BEGIN … PRIVATE KEY-----`) redacts to a few bytes, so what is
            // left of it may fit: it is redacted to see, for up to [`SHRINK_BYTES`] of messages in all (about 10 ms)
            shrink_room -= raw_len(index);
            render(index)
        } else {
            continue; // too big for what is left: not redacted at all
        };
        if rendered.len() <= left {
            size += rendered.len();
            selected.push((index, rendered));
        }
    }
    selected.sort_unstable_by_key(|(index, _)| *index);
    let omitted = messages.len() - selected.len();
    let mut text = if omitted > 0 { notice(omitted) } else { String::new() };
    for (_, rendered) in selected { text.push_str(&rendered); }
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

    const SECRETS: [&str; 20] = [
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
        "PASSWORD=\"correct horse battery staple\" end",
        "password=correct horse battery",
        "see x.sk-AbCdEfGhIjKlMnOpQrStUv123 now",
        "x-sk-AbCdEfGhIjKlMnOpQrStUv123 now",
        "Authorization: Basic dXNlcjpwYXNzd29yZA==",
        "Cookie: sessionid=0123456789abcdef0123456789abcdef; theme=dark",
        "export PGPASSWORD=hunter2",
        "cat path/ghp_A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6 x",
        "u.ghp_A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6 x",
    ];

    #[test]
    fn redact_leaves_no_secret_and_keeps_plain_text() {
        for text in SECRETS {
            let out = redact(text);
            assert!(!looks_secret(&out), "{text:?} -> {out:?}");
            assert!(out.contains("[redacted]"), "{text:?}");
        }
        let plain = "แก้ไฟล์ ~/proj/src/main.rs แล้วรัน cargo test\nthe token count is high\nbasic auth is simple, cookie: chocolate chip\nx-ray-sk-ill\nhttps://example.com/blog/sk-learn-is-a-great-library-for-ml\nhttps://pypi.org/project/pypi-packaging-user-guide-for-everyone\nhttps://docs.google.com/document/d/1AbCDefGhIjKlMnOpQrStUvWxYz0123456789abcd/edit\nhttps://www.figma.com/file/AbCdEfGh1234567IjKlMn/Design-v2\nThe Authorization header Basic authentication\nmodels/hf_cache_dir_for_bert_base_uncased_v2 and ~/.cache/npm_cache_folder_for_project_build_2024\nCookie: session_preference=darkmode_enabled_v2\n";
        assert_eq!(redact(plain), plain);
        assert_eq!(redact("keep this\npassword: x\nand this"), "keep this\n[redacted]\nand this");
        assert!(!redact("password=correct horse battery").contains("horse"));
        let key = "sk-abcdefghijklmnopqrstuvwxyz0123";
        assert_eq!(redact(&format!("a {key} {key}  {key} z")), "a [redacted]  [redacted] z");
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
    fn several_long_priority_messages_all_keep_something() {
        let long = |role, tag: &str| msg(role, &format!("{tag} {} END", "y".repeat(50_000)));
        let messages = [long(Role::User, "FIRST"), msg(Role::Assistant, "mid"), long(Role::User, "LATEST"), long(Role::Assistant, "ANSWER")];
        let text = context(&messages, 64_000).unwrap();
        assert!(text.len() <= 64_000);
        for part in ["User: FIRST", "User: LATEST", "Assistant: ANSWER"] { assert!(text.contains(part), "{part}"); }
        // a newest message that alone almost fills the budget is cut, so it does not push the others out
        let messages = [msg(Role::User, "first question"), msg(Role::User, &"z".repeat(63_990)), msg(Role::Assistant, "the answer")];
        let text = context(&messages, 64_000).unwrap();
        assert!(text.contains("first question") && text.contains("the answer") && text.contains("bytes cut]"));
    }

    #[test]
    fn tiny_budgets_never_leave_a_bare_marker_or_a_pointless_notice() {
        let messages = [msg(Role::User, &"x".repeat(10_000))];
        for budget in 0..200 {
            let Ok(text) = context(&messages, budget) else { continue };
            assert!(text.len() <= budget);
            assert!(!text.contains("bytes cut") || text.contains("User: x"), "{budget}: {text:?}");
        }
        let text = context(&[msg(Role::User, &"x".repeat(10_000))], 500).unwrap();
        assert!(text.starts_with("User: x") && !text.contains("0 message omitted"));
    }

    #[test]
    fn a_cut_that_exposes_a_key_is_redacted_again() {
        let key = "sk-abcdefghijklmnopqrstuvwxyz0123";
        let mut hit = 0;
        for glue in ["a", "-", "_", "."] {
            let text = format!("{}{glue}{key} {}", "A ".repeat(200), "B".repeat(10));
            if looks_secret(&text) { continue; }
            for limit in 0..400 {
                if cut(&text, limit, "").is_some_and(|short| looks_secret(&short)) { hit += 1; }
                if let Some(short) = cut_safe(&text, limit) { assert!(!looks_secret(&short) && short.len() <= limit, "{glue} {limit}"); }
            }
        }
        assert!(hit > 0, "the test must hit a cut that exposes a key");
    }

    #[test]
    fn for_store_and_context_stay_in_the_limit_when_redacting_a_cut_grows_it() {
        // Security's edge ("h"x76 + "xpwd=1 " + "y"x26 at 81) no longer grows: the rest of the line is masked too, so the
        // growth case needs the token alone on its line
        let text = format!("{}xpwd=1\n{}", "h".repeat(76), "y".repeat(26));
        let grown = (0..200).filter(|&limit| cut(&text, limit, "").is_some_and(|raw| redact(&raw).len() > limit) && cut_safe(&text, limit).is_none()).count();
        assert!(grown > 0);
        let messages = [msg(Role::User, &text), msg(Role::Assistant, &"z".repeat(500))];
        for budget in 0..400 {
            if let Ok(out) = context(&messages, budget) { assert!(out.len() <= budget && !looks_secret(&out), "{budget}: {out:?}"); }
        }
        // for_store: over the limit and the cut grows: the half limit, then the mask
        for pad in [MESSAGE_BYTES - 1, MESSAGE_BYTES - 40, MESSAGE_BYTES - 90] {
            let big = format!("{}xpwd=1\n{}", "h".repeat(pad), "y".repeat(MESSAGE_BYTES));
            let stored = for_store(&big);
            assert!(stored.len() <= MESSAGE_BYTES && !looks_secret(&stored), "{pad}");
        }
    }

    #[test]
    fn a_second_redaction_that_grows_the_cut_never_goes_over_the_limit() {
        // `apwd=x` is clean, a tail starting at `pwd=x` (5 bytes) becomes `[redacted]` (10 bytes)
        let text = format!("{}apwd=x\n{}", "A ".repeat(200), "B\n".repeat(40));
        assert!(!looks_secret(&text));
        let (mut grew, mut kept) = (0, 0);
        for limit in 0..600 {
            let raw = cut(&text, limit, "");
            match cut_safe(&text, limit) {
                Some(short) => { kept += 1; assert!(short.len() <= limit && !looks_secret(&short), "{limit}"); }
                None => if raw.is_some_and(|r| redact(&r).len() > limit) { grew += 1; },
            }
        }
        assert!(grew > 0 && kept > 0, "the edge must be hit (grew {grew}, kept {kept})");
        let out = context(&[msg(Role::User, &text), msg(Role::Assistant, "ok")], 300).unwrap();
        assert!(out.len() <= 300 && !looks_secret(&out));
    }

    #[test]
    fn a_priority_message_that_misses_its_share_but_fits_the_room_is_kept() {
        // budget 200: room 180, the other two priority messages keep 50 each, so the share is 80 < 157 bytes
        let latest = "y".repeat(150);
        let messages = [msg(Role::User, &"x".repeat(5000)), msg(Role::Assistant, &"z".repeat(5000)), msg(Role::User, &latest)];
        let out = context(&messages, 200).unwrap();
        assert!(out.contains(&latest) && out.len() <= 200, "{out:?}");
        for budget in 180..1700 {
            if let Ok(out) = context(&messages, budget) { assert!(out.len() <= budget && out.contains("User: y"), "{budget}: {out:?}"); }
        }
    }

    #[test]
    fn a_secret_split_over_two_messages_is_masked() {
        let messages = [msg(Role::User, "my password:"), msg(Role::Assistant, "hunter2 is it\nsecond line stays"), msg(Role::User, "next")];
        let out = context(&messages, 10_000).unwrap();
        assert!(!out.contains("hunter2") && out.contains("second line stays") && out.contains("User: next"), "{out:?}");
        for next in ["\nhunter2", "hunter2\nmore", "\n\nhunter2 x"] {
            let messages = [msg(Role::User, "my password:"), msg(Role::Assistant, "  \n"), msg(Role::Assistant, next), msg(Role::User, "last")];
            let out = context(&messages, 10_000).unwrap();
            assert!(!out.contains("hunter2") && out.contains("User: last"), "{next:?}: {out:?}");
        }
        let plain = [msg(Role::User, "I forgot the password"), msg(Role::Assistant, "ok")];
        assert_eq!(context(&plain, 10_000).unwrap(), "User: I forgot the password\nAssistant: ok\n");
    }

    #[test]
    fn cut_respects_char_boundaries_and_tiny_limits() {
        let text = "ก".repeat(100);
        for limit in 0..text.len() {
            if let Some(short) = cut(&text, limit, "") { assert!(short.len() <= limit); }
        }
        assert!(cut(&text, 10, "").is_none());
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

    /// Security #125: `pwd=abc token:` is one mask after redaction, but the raw end of the message still shows an open name
    #[test]
    fn a_name_left_open_after_another_secret_masks_the_next_messages_value() {
        for (open, value) in [("pwd=abc token:", "hunter2"), ("password: abc\nand the secret:", "4921"), ("pwd=abc  \n token = ", "hunter2")] {
            let messages = [msg(Role::User, open), msg(Role::Assistant, ""), msg(Role::Assistant, &format!("{value}\nthen the rest")), msg(Role::User, "ok")];
            let text = context(&messages, 10_000).unwrap();
            assert!(!text.contains(value) && !text.contains("abc"), "{open:?}: {text}");
            assert!(text.contains("then the rest") && text.contains("User: ok"), "{text}");
        }
        // and a message that does not end open leaves the next one alone
        let plain = [msg(Role::User, "the token: is what we talked about in the password manager"), msg(Role::Assistant, "hunter2 is a film")];
        assert!(context(&plain, 10_000).unwrap().contains("hunter2 is a film"));
    }

    /// Tester #125: a private key block is too big raw but a few bytes redacted; it is not dropped for being big
    #[test]
    fn a_key_block_that_shrinks_after_redaction_is_kept_in_a_small_budget() {
        let block = format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----", "MIIEvQIBADANBgkqhkiG9w0BAQEFAASC".repeat(200));
        let messages = [msg(Role::User, "first"), msg(Role::Assistant, &block), msg(Role::User, "last question"), msg(Role::Assistant, "last answer")];
        let text = context(&messages, 1_000).unwrap();
        assert!(!text.contains("MIIE") && !text.contains("PRIVATE KEY"), "{text}");
        assert!(text.contains("User: first") && text.contains("User: last question") && text.contains("Assistant: last answer"));
        assert!(!text.contains("omitted"), "all four are in: {text}");
        // what shrinking may cost is bounded: many big blocks are not all redacted to look, and the budget holds
        let many: Vec<Message> = (0..200).map(|i| msg(if i % 2 == 0 { Role::User } else { Role::Assistant }, &block)).collect();
        let text = context(&many, 1_000).unwrap();
        assert!(text.len() <= 1_000 && !text.contains("MIIE"));
    }

    /// Tester #125: a full 8 MiB transcript builds a context in a few milliseconds (a few more in a debug build)
    #[test]
    fn a_full_transcript_builds_its_context_fast() {
        let messages: Vec<Message> = (0..130).map(|i| msg(if i % 2 == 0 { Role::User } else { Role::Assistant }, &format!("m{i} {}", "word ".repeat(12_000)))).collect();
        assert!(messages.iter().map(|m| m.text.len()).sum::<usize>() > 7 * 1024 * 1024);
        let started = std::time::Instant::now();
        let text = context(&messages, 64 * 1024).unwrap();
        let took = started.elapsed();
        eprintln!("8 MiB transcript -> {} B context in {took:?}", text.len());
        assert!(text.len() <= 64 * 1024 && text.contains("User: m0 "), "the first user message is kept");
        assert!(took < std::time::Duration::from_secs(1), "{took:?}");
    }
}
