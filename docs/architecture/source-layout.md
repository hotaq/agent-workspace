# Source layout: feature folders and Rust modules

Status: proposed · 2026-12-06 · Scope: layout and migration plan, no behavior change.

## Goals and boundaries

Group code by what it does, keep a test beside the code it exercises, and make the app's composition explicit. A folder is not a reason to create a new abstraction or dependency. This plan is based on main `874dee8`; re-inventory after the S14 screen PR merges because it will add and change files. Names below are proposed destinations, not claims that the move is complete.

```text
web/src/
  app/                          # bootstrap and cross-feature composition
  features/
    chat/ chats/ folder/ memory/ model-picker/
  lib/                          # shared contracts and helpers, not feature internals
  ui/                           # shared primitives: icons, Brand, Copy, markdown, focus
  styles/                       # tokens.css, app.css, fonts/
  copy/                         # strings and their tests
src-tauri/src/
  lib.rs main.rs                # app setup and entry
  codex/                        # mod, launch, protocol, threads
  chat/                         # mod, commands/lifecycle as seams emerge
  workspace/                    # mod, folder, approvals
  memory/                       # mod, suggest
  engine/                       # S15 Engine trait and adapters, when implemented
  testkit/                      # shared fakes, test only
```

`app/` is the composition root and may import feature public interfaces. Features must not directly import another feature's implementation: use `ui/` for generic controls and `lib/` for a genuinely shared contract or helper, or compose at `app/`. `ui/` and `lib/` must not import a feature. `copy/` and `styles/` are shared. Tests may use shared test-only helpers in `lib/test/`; they must not drag a feature's production internals into another feature. No new aliases or barrel files are required just to move files.

This is a **target**, not a rule that the first move already satisfies. Today `App.tsx` composes folder, memory suggestions and context; `Chats.tsx` composes the chat pane and Memory; `chat.ts` and `folder.ts` refer to each other's types, shared `Copy`/markdown depend on `chat.ts`, and `McpChip.tsx` imports the shared `Api` from it. The proposed S14 model picker also needs that contract. Place the two composition files in `app/`. The move-only PR preserves the existing dependency edges; it does not extract interfaces or pretend the cross-feature rule is already enforced. Inventory these exceptions in that PR; make any contract extraction separately, with its own review and tests. `Api` and the shared `PIECE` event constant are the first candidates for `lib/`; verify all consumers and the complete transitive dependencies before moving them. Do not bypass the rule by putting an entire feature into `lib/`.

## Web: current → target

Paths below are relative to `web/src/`. Tests and helpers retain their assertions, seeds and parallel split. Renames are descriptive; a `git mv` is a move, not a guarantee that Git permanently records file history.

| Current | Target |
|---|---|
| `main.tsx` | `app/main.tsx` |
| `App.tsx`, `App.test.tsx` | `app/ChatPane.tsx`, `app/ChatPane.test.tsx` |
| `Chats.tsx`, `Chats.test.tsx` | `app/Chats.tsx`, `app/Chats.test.tsx` |
| `titlebar.ts`, `titlebar.test.tsx` | `app/titlebar.ts`, `app/titlebar.test.tsx` |
| `chat.ts` | `features/chat/chat.ts` initially; extract shared API/types into `lib/` only in a later reviewed change |
| `ContextRing.tsx`, `ContextRing.test.tsx` | `features/chat/ContextRing.tsx`, `features/chat/ContextRing.test.tsx` |
| `ManageChat.tsx` | `features/chats/ManageChat.tsx` |
| `search.ts`, `search.test.tsx` | `features/chats/search.ts`, `features/chats/search.test.tsx` |
| `FolderChip.tsx`, `McpChip.tsx`, `AskCard.tsx`, `Steps.tsx` | `features/folder/` with the same names |
| `folder.ts` | `features/folder/folder.ts` initially; split genuinely shared contracts only in a later change |
| `folder.test.tsx` | `app/folder-integration.test.tsx` (it exercises `ChatPane` and `Chats`) |
| `MemoryPage.tsx`, `MemoryPage.test.tsx` | `features/memory/MemoryPage.tsx`, `features/memory/MemoryPage.test.tsx` |
| `SuggestCard.tsx`, `SuggestCard.test.tsx` | `features/memory/SuggestCard.tsx`, `features/memory/SuggestCard.test.tsx` |
| S14 picker files (PR #107, not on this base): `ModelPicker.tsx`, `Thinking.tsx`, `modelpick.ts`, `Thinking.test.tsx`, `modelpick.test.tsx` | `features/model-picker/`, tests beside their modules; confirm actual filenames after S14 merges |
| `Brand.tsx`, `Copy.tsx`, `icons.tsx`, `focus.ts` | `ui/` with the same names |
| `markdown.tsx`, `markdown.test.tsx` | `ui/markdown.tsx`, `ui/markdown.test.tsx` |
| `copy.ts`, `copy.test.tsx` | `copy/strings.ts`, `copy/strings.test.tsx` (distinct from `ui/Copy.tsx` on case-insensitive filesystems) |
| `tokens.css`, `app.css`, `fonts/*` | `styles/tokens.css`, `styles/app.css`, `styles/fonts/*` |
| `chats.test.kit.tsx` | `lib/test/chat-harness.tsx` |
| `s8schedule.ts`, `s8schedule.test.tsx` | `lib/test/chat-schedule.ts`, `lib/test/chat-schedule.test.tsx` |
| `chats.s8seeded.test.tsx` | `app/chat-lifecycle-seeded.test.tsx` |
| `chats.s9seeded-a.test.tsx`, `chats.s9seeded-b.test.tsx` | `app/chat-search-seeded-a.test.tsx`, `app/chat-search-seeded-b.test.tsx` |
| `chats.s9seeded.test.kit.tsx` | `lib/test/chat-search-seeded-kit.tsx` |

`lib/test/` helpers currently import the app composition and are explicitly **test-only**, not a production shared library; avoid importing them from shipped code. A test named after its owning module stays alongside it. Cross-feature integration tests stay under `app/`, where the composition is exercised. Keep the seeded test shards and coverage unchanged.

## Rust: done in S15 PR 1a

The Rust split is done (S15 PR 1a; no behavior change, same 292 test names; the five modules that moved changed only their path prefix). Result, under `src-tauri/src/`:

```text
codex/      mod.rs (errors, constants, ask) · turns · conversation · proc · protocol · threads · launch · models · tests · hub_tests
chat/       mod.rs (Chats, Entry, run/send/close) · payload · commands · library · pick · suggestions · tests
workspace/  mod.rs (Workspace) · config · guard · activity · groups · record · folder · approvals · tests
memory/     mod.rs · suggest
store/      mod.rs (S15 PR 2: `ChatIndex`, the app's own index of its chats: engine + native session id; `workspace/record.rs` is a view of its folder chats) · tests
testkit/    mod.rs
engine/     mod.rs (S15 PR 1b: `Engine`, `Session`, `Capabilities`; Codex implements them in `codex/adapter.rs`), approval.rs (S15 PR 1d: typed `Request`, `Answer`, `Responder`; Codex's request JSON is read and answered in `codex/protocol.rs` only)
```

Rules the split followed: items moved with their `impl`; a private item that another file of the same folder uses became `pub(super)` (its reach is the same: the parent module and its children); crate-level paths of public items did not change (`pub use child::*`, so `chat::chat_send` and `codex::Hub` are still those paths and `generate_handler!` is unchanged); `use crate::models` became `crate::codex::models`, `crate::folder`/`approvals` became `crate::workspace::...`, `crate::suggest` became `crate::memory::suggest`, `codex_launch` became `codex::launch`. No check, lock order, path or approval rule was edited.

The original plan text, kept for the record:

## Rust: current → target (original plan)

Paths are relative to `src-tauri/src/`. The module split is a planned seam, not an instruction to break a large file into arbitrary chunks. Existing `pub`/`pub(crate)` visibility, feature gates, security checks and tests must still work; move tests with the module under test, with cross-module test helpers in `testkit/`.

| Current | Target / responsibility |
|---|---|
| `lib.rs`, `main.rs` | stay at root: registration/setup and executable entry |
| `codex.rs` | `codex/mod.rs` for the public interface; move process/protocol details to `codex/protocol.rs`, thread/hub lifecycle to `codex/threads.rs` where separable |
| `codex_launch.rs` | `codex/launch.rs`; retain platform gates and executable resolution behavior |
| `chat.rs` | `chat/mod.rs`, with command and lifecycle modules only where a stable seam preserves ordering and locking |
| `workspace.rs` | `workspace/mod.rs`; extract folder process, record and policy details only at meaningful seams |
| `folder.rs`, `approvals.rs` | `workspace/folder.rs`, `workspace/approvals.rs`; preserve every path, scope and approval check |
| `memory.rs`, `suggest.rs` | `memory/mod.rs`, `memory/suggest.rs`; preserve store validation, locking and atomic writes |
| `testkit.rs` | `testkit/mod.rs`, with fakes split by engine only when needed |
| `models.rs` (in open S14 Rust PR #105, not this base) | `codex/models.rs` as a proposed destination; verify consumers and owner after #105 merges |
| S15 Engine trait / adapters | new `engine/` when S15 PR 1 actually implements them; no empty placeholder now |

`codex/`, `chat/`, and `workspace/` contain security-sensitive lifecycle and process state; changes to visibility, lock ordering, path checks or approvals are **not** mechanical renames. Preserve schema lookup paths and `include_str!`/fixture paths. If `chat.rs` becomes `chat/commands.rs`, re-export Tauri command handlers from `chat/mod.rs` (for example `pub use`) so `tauri::generate_handler!` retains the same callable paths. Update every affected `crate::folder::` / `crate::approvals::` reference when those modules move, without broadening visibility or changing checks. The existing source-inspection test `tests/app.test.ts` directly reads `src-tauri/src/chat.rs`; update it only when the Rust file actually moves, without weakening assertions. Security review applies to any changes in these areas.

## Naming and import rules

- Name files for their responsibility, not an S8/S9 story number. Keep TS components `PascalCase.tsx`; helpers `camelCase.ts`; web tests `<module>.test.tsx` while the current Vitest include requires that extension; name test-only fixtures/harnesses clearly.
- Use relative imports until an alias is justified. App composes feature interfaces; features never reach across into another feature, and `ui/`/`lib/` do not depend on features. Record existing violations as migration work, not silent exceptions forever.
- Keep UI text in `copy/`; keep CSS tokens, app styles and font URLs together. Preserve CSS cascade order, lazy boundaries and asset loading.
- Co-locate module tests; put multi-feature integration tests at the composition root. Preserve both seeded shards and the deterministic seeds.

## Sequence and verification

1. **After Dev 2's S14 screen PR merges**, re-inventory its actual files and create a separate web-only move PR on the then-current main. Use `git mv`; no product logic or visual changes. Update relative imports, `web/index.html` entry, test fixture paths and CSS font URLs as needed. For traceability, put the `App.tsx` → `ChatPane.tsx` rename in a separate commit after the move, and update current code comments that refer to its old name; leave historical design documents intact unless they claim to describe the current tree. Keep the same test cases and checks, including making the `markdown.test.tsx` source scan recursive: its current top-level-only `readdirSync("web/src")` would otherwise silently miss moved source. Before moving, inventory `readFileSync`, `readdirSync` and `import.meta.url` across `web/src` and `tests`; update `tests/app.test.ts` font path, hardcoded CSS reads in ContextRing/Chats/SuggestCard tests, relative CSS/source reads in App/markdown tests, and the `copy.test.tsx` path to `web/index.html`. Confirm recursive security scans inspect a nonempty, representative source set (and still reject unsafe HTML); do not weaken scans or assertions. Preserve test discovery: `vite.config.ts` currently includes `web/src/**/*.test.tsx`, not `.test.ts`; S14 PR #107 uses `.test.tsx` for both picker tests. Keep that extension under the current include, or separately change the include and verify the discovered test count if `.test.ts` is adopted later. The root `tests/` and `e2e/` directories are not being moved.
2. Run typecheck, Vitest, and WebKit e2e through CI; compare bundle sizes from CI before/after and require no increase, investigate any difference instead of assuming moves are free. Verify font loading, CSS order, lazy chunks and no behavior/visual change. Do not start this PR before S14 UI merges.
3. Once S14 Rust #105 has merged, fold meaningful Rust module splits into **S15 PR 1** (Engine trait / Codex adapter), with separate Security review. Check full existing Rust tests and CI, all Tauri command registration and handler count/paths, no change to sandbox/approval/config invariants, and test references such as `tests/app.test.ts`. Do not mix Rust refactoring into the web move.

Every implementation PR uses a fresh branch from current main. Document actual exceptions and CI numbers in the PR; do not add dependencies or change behavior for a directory layout.
