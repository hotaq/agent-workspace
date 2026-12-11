//! Decisions for crash-safe transcript deletion recovery.

#[derive(Debug, PartialEq, Eq)]
pub enum Engine { Codex, Claude }
#[derive(Debug, PartialEq, Eq)]
pub enum State { Pending, SourceDeleted }
#[derive(Debug, PartialEq, Eq)]
pub enum Source { Present, Absent, Unknown }
#[derive(Debug, PartialEq, Eq)]
pub enum Action { Restore, KeepHidden, ConfirmDeleted, Remove }

pub fn recover(engine: Engine, state: State, source: Source) -> Action {
    match (engine, state, source) {
        (_, State::SourceDeleted, _) => Action::Remove,
        (Engine::Claude, State::Pending, _) | (Engine::Codex, State::Pending, Source::Absent) => Action::ConfirmDeleted,
        (Engine::Codex, State::Pending, Source::Present) => Action::Restore,
        (Engine::Codex, State::Pending, Source::Unknown) => Action::KeepHidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codex_source_present_restores_chat() {
        assert_eq!(recover(Engine::Codex, State::Pending, Source::Present), Action::Restore);
    }
    #[test]
    fn codex_source_unknown_keeps_chat_hidden() {
        assert_eq!(recover(Engine::Codex, State::Pending, Source::Unknown), Action::KeepHidden);
    }
    #[test]
    fn codex_source_absent_must_be_marked_deleted_before_removal() {
        assert_eq!(recover(Engine::Codex, State::Pending, Source::Absent), Action::ConfirmDeleted);
    }
    #[test]
    fn claude_pending_must_be_marked_deleted_before_removal() {
        assert_eq!(recover(Engine::Claude, State::Pending, Source::Unknown), Action::ConfirmDeleted);
    }
    #[test]
    fn only_confirmed_deletion_can_remove_transcript() {
        assert_eq!(recover(Engine::Codex, State::SourceDeleted, Source::Unknown), Action::Remove);
    }
}
