//! Selection checks shared by both kinds of chat.

/// A requested pair must occur in the current Codex model list.
pub(crate) fn supports(model: &str, effort: &str, models: &[(String, Vec<String>)]) -> bool {
    models.iter().any(|(name, efforts)| name == model && efforts.iter().any(|value| value == effort))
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
