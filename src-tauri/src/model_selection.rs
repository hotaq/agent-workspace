//! Selection checks shared by both kinds of chat.

/// A requested pair must occur in the current Codex model list.
pub(crate) fn supports(model: &str, effort: &str, models: &[(String, Vec<String>)]) -> bool {
    models.iter().any(|(name, efforts)| name == model && efforts.iter().any(|value| value == effort))
}

#[derive(Default)]
pub(crate) struct Choices {
    chats: std::collections::HashMap<String, (String, String)>,
    last: Option<(String, String)>,
}
impl Choices {
    pub(crate) fn get(&self, chat: &str) -> Option<(&str, &str)> {
        self.chats.get(chat).map(|(model, effort)| (model.as_str(), effort.as_str()))
    }
    pub(crate) fn set(&mut self, chat: &str, model: &str, effort: &str, models: &[(String, Vec<String>)]) -> bool {
        if !supports(model, effort, models) { return false; }
        let choice = (model.to_owned(), effort.to_owned());
        self.chats.insert(chat.to_owned(), choice.clone());
        self.last = Some(choice);
        true
    }
    pub(crate) fn new_chat(&mut self, chat: &str) {
        if let Some(choice) = &self.last { self.chats.insert(chat.to_owned(), choice.clone()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_current_supported_model_and_effort_are_accepted() {
        let models = vec![("a".into(), vec!["low".into(), "high".into()])];
        assert!(supports("a", "high", &models));
        assert!(!supports("a", "ultra", &models));
        assert!(!supports("removed", "high", &models));
        assert!(!supports("", "", &models));
    }
}

#[cfg(test)]
mod choice_tests {
    use super::*;

    #[test]
    fn new_chat_inherits_last_choice_while_old_chat_stays_unset() {
        let mut choices = Choices::default();
        let models = vec![("a".into(), vec!["low".into()])];
        assert_eq!(choices.get("old"), None);
        assert!(choices.set("first", "a", "low", &models));
        choices.new_chat("new");
        assert_eq!(choices.get("new"), Some(("a", "low")));
        assert_eq!(choices.get("old"), None);
        assert!(!choices.set("first", "a", "high", &models));
        assert_eq!(choices.get("first"), Some(("a", "low")));
    }
}
