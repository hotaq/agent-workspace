//! Bounded, plain-text context assembled exclusively from stored chat messages.

#[derive(Debug, PartialEq, Eq)]
pub enum Role { User, Assistant }

pub struct Message {
    pub role: Role,
    pub text: String,
}

pub fn context(messages: &[Message], max_bytes: usize) -> Result<String, ()> {
    const NOTICE: &str = "[Earlier messages truncated]\n";
    let render = |m: &Message| format!("{}: {}\n", match m.role { Role::User => "User", Role::Assistant => "Assistant" }, m.text);
    let mut selected = Vec::new();
    let mut size = 0;
    for m in messages.iter().rev() {
        let item = render(m);
        if size + item.len() > max_bytes { break; }
        size += item.len();
        selected.push(item);
    }
    let truncated = selected.len() < messages.len();
    if truncated {
        if NOTICE.len() > max_bytes { return Err(()); }
        while size + NOTICE.len() > max_bytes {
            size -= selected.pop().ok_or(())?.len();
        }
    }
    let mut result = String::new();
    if truncated { result.push_str(NOTICE); }
    for item in selected.iter().rev() { result.push_str(item); }
    Ok(result)
}

pub fn history_budget(window_tokens: Option<usize>) -> usize {
    (window_tokens.unwrap_or(32_000) / 2).saturating_mul(2).min(1 << 20)
}

pub fn unseen(messages: &[Message], live_cursor: Option<usize>, max_bytes: usize) -> Result<String, ()> {
    let start = live_cursor.unwrap_or(0);
    context(messages.get(start..).ok_or(())?, max_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_newest_complete_messages_and_marks_truncation() {
        let messages = [Message { role: Role::User, text: "old ".repeat(40) }, Message { role: Role::Assistant, text: "ใหม่ /tmp/a".into() }];
        let full = context(&messages, 1024).unwrap();
        assert!(full.contains("old") && full.contains("ใหม่ /tmp/a"));
        let limited = context(&messages, full.len() - 1).unwrap();
        assert!(!limited.contains("old"));
        assert!(limited.contains("ใหม่ /tmp/a"));
        assert!(limited.contains("truncated"));
        assert!(limited.len() < full.len());
    }

    #[test]
    fn live_session_gets_only_unseen_messages_and_dead_session_gets_all() {
        let messages = [Message { role: Role::User, text: "first".into() }, Message { role: Role::Assistant, text: "second".into() }];
        let live = unseen(&messages, Some(1), 1024).unwrap();
        assert!(!live.contains("first") && live.contains("second"));
        assert!(unseen(&messages, None, 1024).unwrap().contains("first"));
        assert!(unseen(&messages, Some(3), 1024).is_err());
    }

    #[test]
    fn budget_reserves_half_and_caps_size() {
        assert_eq!(history_budget(None), 32_000);
        assert_eq!(history_budget(Some(200_000)), 200_000);
        assert_eq!(history_budget(Some(1)), 0);
        assert_eq!(history_budget(Some(32_001)), 32_000);
        assert_eq!(history_budget(Some(1 << 20)), 1 << 20);
        assert_eq!(history_budget(Some(2_000_000)), 1 << 20);
        assert_eq!(history_budget(Some(usize::MAX)), 1 << 20);
    }
}
