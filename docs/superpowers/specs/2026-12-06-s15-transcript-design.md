# S15 transcript storage — draft

The Rust store will retain each chat's user and assistant messages so the app can restore history and prepare bounded context when switching engines. UI integration and Claude engine changes are out of scope.

Use a separate private transcript per validated chat identifier under app data. Reuse the chat index's file safety practices: private directory and files, no symlink following, owner and link-count checks, bounded reads, directory locking, atomic writes, and refusal to overwrite malformed data. Preserve the engine and model associated with assistant messages and identify engine changes. Chat deletion must also remove the transcript; failure semantics and recovery across index and transcript must be designed and tested before implementation.

Context construction must include only user and assistant text, never raw errors, tool records or paths from metadata. It must drop oldest complete messages first to fit a fixed byte ceiling and include a truncation notice when any message is dropped. Tests must cover Unicode boundaries, a single oversized message, and an empty or corrupt transcript.

Remaining: define the persistence interface and deletion failure semantics; implement and test safe storage, concurrent access, limits, context construction and deletion; run macOS and CI checks; obtain Tester and Security review. No product implementation is included in this draft.
