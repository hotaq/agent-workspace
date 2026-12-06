//! Bounded, plain-text context assembled exclusively from stored chat messages.

#[derive(Debug, PartialEq, Eq)]
pub enum Role { User, Assistant }

pub struct Message {
    pub role: Role,
    pub text: String,
}

pub fn context(messages: &[Message], max_bytes: usize) -> Result<String, ()> {
    let render = |m: &Message| format!("{}: {}\n", match m.role { Role::User => "User", Role::Assistant => "Assistant" }, m.text);
    let rendered: Vec<String> = messages.iter().map(render).collect();
    if rendered.iter().map(String::len).sum::<usize>() <= max_bytes {
        return Ok(rendered.concat());
    }
    let notice = |count| format!("[{count} message omitted]\n");
    let reserve = notice(messages.len()).len();
    if reserve > max_bytes { return Err(()); }
    let mut order = Vec::new();
    for index in [messages.iter().rposition(|m| m.role == Role::User), messages.iter().rposition(|m| m.role == Role::Assistant), messages.iter().position(|m| m.role == Role::User)].into_iter().flatten().chain((0..messages.len()).rev()) {
        if !order.contains(&index) { order.push(index); }
    }
    let mut selected = Vec::new();
    let mut size = reserve;
    for index in order {
        if rendered[index].len() <= max_bytes - size {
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
