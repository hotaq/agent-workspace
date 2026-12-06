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
    fn recovery_keeps_history_when_source_exists_or_is_unknown() {
        assert_eq!(recover(Engine::Codex, State::Pending, Source::Present), Action::Restore);
        assert_eq!(recover(Engine::Codex, State::Pending, Source::Unknown), Action::KeepHidden);
        assert_eq!(recover(Engine::Codex, State::Pending, Source::Absent), Action::ConfirmDeleted);
        assert_eq!(recover(Engine::Claude, State::Pending, Source::Unknown), Action::ConfirmDeleted);
        assert_eq!(recover(Engine::Codex, State::SourceDeleted, Source::Unknown), Action::Remove);
    }
}
