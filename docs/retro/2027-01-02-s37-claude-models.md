# Retro: S37, Claude's new models (2027-01-02)

This retro covers [#400](https://github.com/hotaq/agent-workspace/pull/400), [#398](https://github.com/hotaq/agent-workspace/pull/398), [#399](https://github.com/hotaq/agent-workspace/pull/399) and [#401](https://github.com/hotaq/agent-workspace/pull/401). The story is `docs/stories/S37-claude-models.md`. [#397](https://github.com/hotaq/agent-workspace/pull/397), the rule card with a warning, was tried and merged with them; its story and retro are S36's.

## What shipped

- **Four models to pick from:** Fable 5.2, Opus 5.6, Sonnet 5.6 and Haiku 5.5. New chats and bots start on Sonnet 5.6. A chat on Opus 5.5 or Sonnet 5.5 stays on it.
- **Another Claude model in a started chat.** It applies from the next message, and the talk is kept.
- **A newer pinned Claude CLI,** 2.1.358. After the app update each Mac downloads it once, about 160 MB.
- **Cards that say what happened:** a download card instead of the sign-in card, a declined message, and a new model that did not start.

## Real runs

Tried in a debug build of the five PRs merged together, with 3 real calls: one each on Haiku 5.5, Opus 5.6 and Sonnet 5.6. All passed. Main after the merges has the same files as that build.

- A chat from the older CLI showed the download card, kept the typed text, and went on with no sign-in.
- That chat was switched from Haiku 5.5 to Opus 5.6 and still knew the word from its first message.
- A new chat on Sonnet 5.6 followed a saved rule in its first answer. S36's retro had this as not tried.

Not tried with a real reply: Fable 5.2, a declined message, a switch while a reply runs, and a new model that does not start. We did not record what the CLI said about limits or extra charges, so we do not know what Fable costs on the owner's plan.

## Decisions

- **Move the pinned CLI.** The first plan was to keep 2.1.309. The official model page asks for newer versions, and the probe showed smaller windows on the old one.
- **Restart with `--resume --model`** at the next message, the same path as a reopen or a crash.
- **No automatic switch to another model** after a declined message. The chat stays on the model that the owner picked.
- **A line under Fable** says that it may cost extra on some plans (the owner's choice).

## What went well

- One build of all five PRs gave one real-app try for all of them, inside the limit of 3 real calls.
- The probes ran against a stand-in API, so windows, output limits and resume were known before any real call.

## What slipped, and to do earlier next time

- **The CLI decision was made twice.** Next time: read the official minimum versions and billing notes before choosing how to support a new model.
- **The update itself was missed at first.** A saved chat with the new CLI missing showed the sign-in card. Next time: when a pinned version moves, walk through the first start after the update, with old chats.
- **Card words were decided twice,** by Lead and by UX/UI. Next time: UX/UI proposes the words first.
- **The header says "Claude · Ready" while the new CLI is missing.** Found in the real app, not by tests. It goes in the follow-up PR.

## Follow-ups

- One small PR: Cancel becomes Hide on the download card (the download goes on), the header above, a download card that blames the download when only the sign-in check failed, and a few missing tests.
- The chat shows no line when Claude reads a file in its own folder. This was so before S37.
- Old Claude versions stay on disk after an update.
