# S15 PR 4b-2: Claude text chats, screen spec

> **First version (Lead, 2026-12-06): less than this spec.** Switching engine in a chat (§5) and the "Claude restarted" line come later (branch `feat/s15-claude-look-later`). The sign-in card (§2) is only in a new chat, with a fourth state when Claude can't keep the login on this Mac; there's nothing to paste. Until then a closed Claude chat says to start a new chat (New chat button), idle is **60 minutes**, and Claude chats aren't saved after the app quits. The words are in `copy/strings.ts`.

Engineering Lead, 2026-12-06. These rules are fixed:
- v1 is Claude **text chats only**: no folder, no tools, no permission cards.
- Replies **stream**. There is no context data, so a Claude chat has **no context ring** and shows no context number.
- If the Claude process ends, its context is gone, and the chat must say so. (Round 3, the Lead: the chat goes on in place; see §3.)
  - **Stop** keeps the context. If Stop isn't confirmed within **5 s**, the process is ended and the context is gone.
- A chat idle for **15 minutes** is closed. At most **3** Claude chats run at once.
- The model picker (S14) has a **"Codex" group and a "Claude" group** in the same list. There's no new control.
- Brand colours stay on the header icon and name, and on the S14 slider thumb. Everything else uses `--accent` and the app fonts.

The owner decided, round 2 (2026-12-06, through the Lead):
1. **Login: a "Sign in with browser" button.** Claude's config lives in the **app's own `CLAUDE_CONFIG_DIR`, one per account**, not in `~/.claude`. The owner signs in once, in the app. Rust runs the pinned CLI's `auth login`. This part needs Security review.
2. **The chat list shows an engine icon on every row**, for Codex and Claude alike. It must not make the row taller, and it must have an accessible name. It's our own simple shape, not a company logo.
3. **A chat can switch engine back and forth.** In a chat that has messages, the owner can pick the other engine's model. The next message goes to that engine, with the chat's history sent as text for context.

The Lead decided, round 3 (2026-12-06): **a closed Claude chat goes on in the same chat.** The app keeps its own transcript, so the next message starts Claude again with the history, the same way a switch does. Only "3 already open" still blocks a send.

**Mock:** `mock/claude.html?s=<state>`, built on the real `tokens.css` and `app.css`.
- `mock/claude.css` adds a few rules, using tokens only.
- Model names, titles and text are samples.

| State (`?s=`) | 1200 px | 420 px |
|---|---|---|
| Picker, signed in, new chat (`menu-in`) | `shots/menu-in-1200.png` | `shots/menu-in-420.png` |
| Picker, not signed in (`menu-out`) | `shots/menu-out-1200.png` | `shots/menu-out-420.png` |
| Picker, downloading (`menu-dl`) | `shots/menu-dl-1200.png` | `shots/menu-dl-420.png` |
| Picker, download failed (`menu-dlfail`) | `shots/menu-dlfail-1200.png` | `shots/menu-dlfail-420.png` |
| Picker in a Codex chat with messages (`menu-chat`) | `shots/menu-chat-1200.png` | `shots/menu-chat-420.png` |
| Picked Claude, before sending: first-time note (`switch-pick`) | `shots/switch-pick-1200.png` | `shots/switch-pick-420.png` |
| After the switch: line + who answered (`switched`) | `shots/switched-1200.png` | `shots/switched-420.png` |
| Codex folder chat: Claude not available (`menu-folder`) | `shots/menu-folder-1200.png` | `shots/menu-folder-420.png` |
| Sign in from a Codex chat (`signin-chat`) | `shots/signin-chat-1200.png` | `shots/signin-chat-420.png` |
| Sign in from a new chat (`signin-a`), waiting (`signin-wait`) | `shots/signin-a-1200.png`, `shots/signin-wait-1200.png` | `shots/signin-a-420.png`, `shots/signin-wait-420.png` |
| Context lost, with the first-time usage note (`lost`) | `shots/lost-1200.png` | `shots/lost-420.png` |
| After the next message: the restart line (`restarted`) | `shots/restarted-1200.png` | `shots/restarted-420.png` |
| Stop not confirmed (`stopfail`) | `shots/stopfail-1200.png` | `shots/stopfail-420.png` |
| 3 open (`full`) | `shots/full-1200.png` | `shots/full-420.png` |
| Closed after 15 min (`idle`) | `shots/idle-1200.png` | `shots/idle-420.png` |
| Chat list with engine icons (`list`) | `shots/list-1200.png` | `shots/list-420.png` (the drawer) |

## 1. The picker's Claude group

The S14 menu stays as it is, with group headings (`.menu-label`) in this order:
1. "Model · from the next message"
2. **"Codex"** and its rows
3. **"Claude"** and its rows, or its one state row
4. The line, then Thinking

How the menu behaves:
- **Headings:** the group headings can't take focus, and the arrow keys skip them.
- **Thinking:** the Thinking slider follows the **checked** model, whichever group it's in. If a Claude model reports no efforts, hide Thinking (the S14 rule).
- **Button label:** the picker button still reads "{model} · {Effort}". The header status names the engine: "Claude · Ready".
- **Mid-chat:** in a chat that has messages, the other engine's rows are **plain picks** too (§5). The Codex folder-chat case is the only exception (below).

The Claude group shows **one** of these:

| Claude is | The group shows | On click |
|---|---|---|
| **Signed in** | one `.mi.two` `menuitemradio` row per Claude model, like Codex's rows (the name, then its description if the list gives one) | picks it (S14 rules; §5 if the chat has messages) |
| **Not signed in** (or not downloaded yet) | one `.mi.two` `menuitem`: "Sign in to use Claude…", small: "Uses your own Claude account" | closes the menu and shows the sign-in card in this chat (§2). If Claude isn't downloaded yet, the download starts first |
| **Downloading** | one disabled `.mi.two`: "Downloading Claude…", small: "Sign-in comes next. You can keep using Codex." | nothing (`disabled`, still read by the screen reader) |
| **Download failed** | one `.mi.two.bad` `menuitem`: "Couldn’t download Claude", small: "Check the connection, then click to try again" | starts the download again; the row becomes "Downloading Claude…" |
| **In a Codex folder chat** | one disabled `.mi.two`: "Not in folder chats yet", small: "Claude chats are text only for now. Start a chat without a folder to use Claude." | nothing. Claude has no folders in v1 |
| **Status unknown** (the check hasn't answered) | no Claude group | — |

Notes on these states:
- **No progress number.** The screen doesn't know the download's size or progress, so "Downloading…" with no percent is the honest wording. Don't add a bar.
- **SHA-256 check:** a failed check (PR 3) counts as **Download failed**, with the same words. Never show the raw error.
- **Already signed in:** after the download, an account that signed in before goes straight to the model rows.
- **Status check fails:** treat it as **Not signed in**. The sign-in card says more.

### Claude in the box and the header

- **Box order:** text · picker · buttons. **No ring**, because there's no context data. Don't keep a gap for it.
  - When the chat switches engine, the ring appears or goes with the engine of the **next** message.
- **Header status:** "{engine} · Starting / Ready / Working / Stopping", where the engine is that of the next message. A closed Claude chat reads "Claude · Ready": you can send, and the send starts Claude again.
- **Placeholder:** "Ask Claude" ("Ask Claude · Enter to add" while working), as Codex's.
- **Empty chat:** "Ask Claude anything" / "Claude replies with text only. It can’t run commands or read files on this Mac."
- **No folder row** while Claude is the engine.
- **Steer** shows only if Rust says the session supports it. The probe saw a queue, not a steer. Without steer, Enter while working queues the message (S7) and the Steer button isn't shown.

## 2. Signing in

Rust runs the pinned CLI's `auth login` with the account's own `CLAUDE_CONFIG_DIR`, which opens the browser. It reports done, failed or cancelled, and can be cancelled. The app keeps no key. **Security reviews this part.**

**The card:** it uses the app's `.err` card with no red icon and an `--edge` border (`.err.calm`), because signing in is a step, not a failure. It shows up in two places:
- **In a new chat** (`signin-a`): it takes the place of "Ask Claude anything".
  - The header reads "Claude · Not signed in" with the grey mark.
  - The box is disabled, with the placeholder "Sign in to Claude to send", and has no picker or Send.
- **In a chat that has messages** (`signin-chat`): it comes after the last reply.
  - The chat **stays on Codex** and the box stays usable.
  - A quiet **"Not now"** button removes the card.
  - The card isn't saved in the chat.

**Its states:**
- **Ready:** title "Sign in to Claude". Body: "Thoth uses your own Claude account. If you’re signed in to claude.ai in your browser, just click Authorize there. No password to type." In a chat with messages, the body adds: "Until then this chat stays on Codex." The button is **"Sign in with browser"** (`.act`).
- **Waiting:** the body says "Finish signing in in your browser. This page updates by itself." The button becomes "Waiting for the browser…" (`aria-disabled="true"`), with a quiet **"Cancel"** beside it.
- **Done:** the card goes away. The Claude model you clicked "Sign in" for becomes the pick (the first Claude model if the list has no default), and §5 applies. Focus goes to the text box.
- **Failed or cancelled:** the card goes back to Ready, with one line under the body in `--err`: "Sign-in didn’t finish. Try again." Never the CLI's own text.
- **Focus:** on the card's button when the card appears.

## 3. When Claude closes

All of these use fixed text from `copy/strings.ts`. **Never show the raw error.**
- Each one comes after the last reply, in the existing `.err` card: a red icon and line for an error, or no icon and an `--edge` line (`.err.calm`) when it isn't one.
- Everything already on screen stays.

| Case | Title | Body |
|---|---|---|
| **Context lost** (the Claude process ended for any reason other than the ones below) | Claude closed this chat | Your next message starts Claude again and sends this chat’s text, so you can keep going here. |
| **Stop not confirmed in 5 s** | Claude didn’t stop in time | Thoth closed it. The partial reply is kept. Your next message starts Claude again and sends this chat’s text. |
| **Closed after 15 min idle** (no icon, `role="status"`) | Closed after 15 minutes without use | Your next message starts Claude again and sends this chat’s text. |
| **3 already open** (a send that would start a 4th) | 3 Claude chats are already open | Claude runs up to 3 chats at a time. One frees up after 15 minutes without use. Your message is still in the box. |

None of the cards has a button.

**A closed chat (lost, Stop, idle) goes on in place:**
- The box, the picker and Send stay as they are, and the placeholder is "Ask Claude". You can also switch to Codex (§5).
- **The next message** starts Claude again and sends the chat's text first, the same way a switch does (§5, "What gets sent").
  - When it's sent, the card goes away. A quiet line goes in its place, just before your message: Claude icon · **"Claude restarted · history resent"** (the `.switch` line). The line is saved with the chat.
  - If that start fails, the matching card shows again, and your message goes back into the box.
- **The usage note** (§5b) is the same one, with the same "first time only" flag. Whichever comes first, a switch or a restart, shows it once (`lost`).
- **Stop, the normal case:** while Stop waits (up to 5 s), the chat shows the existing "Stopping…" phase. If Stop is confirmed, the usual "Stopped. The partial reply is kept." shows, and the same Claude goes on.
- **Idle close** happens in the background, and the card is there when you come back. The list shows no error mark, because nothing failed.
- **Reopening a closed chat from the list:** it opens with the same card, ready to type.

**3 open:**
- The message goes back into the box, unsent, and the chat stays usable.
- The card goes away the next time a send works.
- v1 has no button to close another chat (see the README).

**Screen reader:** the error cards are `role="alert"`. The idle card is `role="status"`, so coming back to a chat doesn't interrupt.

## 4. The engine icon in the chat list

Every chat row starts with a 16 px icon (`.ico`, `--ink-2`) showing the chat's **current** engine: the engine its next message goes to.
- The row keeps its 32 px height. The mock measures every row at 32 px, with and without the icon.
- **The shapes** are our own, drawn with the same 1.3–1.4 px stroke as the app's other icons:
  - **Codex** is code brackets: `<path d="M6 4.5 2.5 8 6 11.5M10 4.5 13.5 8 10 11.5"/>`, stroke 1.4, round caps.
  - **Claude** is a speech bubble: `<path d="M2.75 3.25h10.5v7H7.5l-3 2.5v-2.5H2.75z"/>`, stroke 1.3.
  - Neither is a company logo. Claude's real mark is a sunburst, and the bubble avoids imitating it.
- **Accessible name:** the svg has `role="img"` and `aria-label="Codex"` or `"Claude"`, so the row reads "Codex, Seed the demo table".
- **Order:** icon · title · end slot (Working / Done / Failed, unchanged). The icon stays visible on hover and on the open row.
- **Data:** the engine comes from the chat index (#117: chat id → engine). The index updates when a switch is sent (§5).
- **No icon** on the "New chat" row or on Archived.

## 5. Switching engine within a chat

**Picking:** in a chat with messages, picking the other engine's model is a normal pick, and the menu stays open (S14).
- Nothing changes in the chat until you send. Until then you can pick again, or pick back.
- The header status and placeholder follow the pick.

**(b) The usage note, the first time only:** after the **first switch ever** in this app, a `.hint` line shows under the box until the next send:
> Your next message also sends this chat’s text to Claude, so it uses more of your Claude usage.
- When switching to Codex, the line names Codex.
- It shows once per install: after that first send, it never shows again. There's no button.
- Screen readers hear it once (`aria-live="polite"`).

**(a) The switch line:** when the first message to the new engine is **sent**, a line goes in the chat just before your message:
- It reads: engine icon · "Switched to Claude · sample-claude-large" (`.switch`, `role="separator"`, text in `--ink-2` small, with a `--rule` line on both sides).
- It's part of the chat and is saved with it. Switching back adds "Switched to Codex · {model}".
- A pick that's never sent adds nothing.

**(c) Who answered:** in a chat that has used **both** engines, every reply starts with a small label: engine icon · "{engine} · {model}" (`.by`, `--ink-2` small).
- Your own messages have no label.
- A chat that used one engine only shows no labels, as today.
- The label is saved with each reply, so an old reply keeps its model after you switch.

**(d) When the other engine can't be used:**
- **Claude not signed in, downloading, or failed:** the Claude group shows its state row (§1). Signing in happens in this chat (§2), and then the switch is ready.
- **Codex folder chat:** Claude shows one disabled row, "Not in folder chats yet" (`menu-folder`).
- **A Claude chat switching to Codex:** always allowed. It's a text chat, so it has no folder.

**What gets sent (Rust's job, written here for completeness):**
- The new engine's first message carries the chat's text so far: your messages and the replies, as text, with no tool data.
- After that, the engine keeps its own context until the next switch.
- Switching back sends only the part that engine hasn't seen.

## Copy (add to `copy/strings.ts`, in English like the rest of the app)

- `"Codex"`, `"Claude"` (group headings, status prefix, icon names)
- `"Sign in to use Claude…"` / `"Uses your own Claude account"`
- `"Downloading Claude…"` / `"Sign-in comes next. You can keep using Codex."`
- `"Couldn’t download Claude"` / `"Check the connection, then click to try again"`
- `"Not in folder chats yet"` / `"Claude chats are text only for now. Start a chat without a folder to use Claude."`
- `"Ask Claude"`, `"Ask Claude anything"`, `"Claude replies with text only. It can’t run commands or read files on this Mac."`
- `"Sign in to Claude"`, `"Thoth uses your own Claude account. If you’re signed in to claude.ai in your browser, just click Authorize there. No password to type."`, `"Until then this chat stays on Codex."`, `"Sign in with browser"`, `"Not now"`, `"Finish signing in in your browser. This page updates by itself."`, `"Waiting for the browser…"`, `"Cancel"`, `"Sign-in didn’t finish. Try again."`, `"Sign in to Claude to send"`
- `(engine, model) => "Switched to ${engine} · ${model}"`, `(engine, model) => "${engine} · ${model}"`
- `(engine) => "Your next message also sends this chat’s text to ${engine}, so it uses more of your ${engine} usage."`
- The four cards in the §3 table, and `"Claude restarted · history resent"`

## Tests (for Dev)

- **Picker groups:**
  - Signed in: the headings "Codex" and "Claude" appear in that order, and Claude's rows are `menuitemradio`.
  - Not signed in: one "Sign in to use Claude…" row.
  - Downloading: one disabled row.
  - Download failed: a row that retries.
  - Codex folder chat: one disabled "Not in folder chats yet" row.
  - Status unknown: no Claude heading.
- **Switch:**
  - In a Codex chat with a message, a Claude row picks in place, and the chat doesn't change until you send.
  - Sending adds one "Switched to Claude · {model}" line before your message and labels every reply in the chat with its engine and model.
  - Picking back before sending adds nothing.
- **Claude box:** no `.ctx` element and no folder row. Steer is hidden unless the capability says otherwise.
- **Sign-in:**
  - The button starts the login once; a second click while waiting does nothing.
  - Cancel stops it.
  - In a chat with messages, the chat stays on Codex until sign-in is done, and "Not now" removes the card.
  - When sign-in is done, the card goes and focus is in the box.
  - A failure shows the fixed line.
- **When Claude closes:**
  - Each of the four cases shows its fixed title and body, never the raw error text. No card has a button.
  - In a lost, Stop-failed or idle chat, the box stays usable.
  - The next send starts Claude with the chat's text, replaces the card with one "Claude restarted · history resent" line before the message, and saves that line.
  - A failed restart shows the card again and puts the message back in the box.
  - The 3-open case puts the message back in the box.
- **Usage note:** one flag shared by switch and restart, so the note shows once in total.
- **Stop:** a confirmed Stop keeps the same Claude going. With no confirmation at 5 s, the "didn’t stop in time" card shows, and the box stays usable.
- **List icon:**
  - Every chat row has one engine icon with `aria-label` Codex or Claude.
  - Rows stay 32 px tall.
  - A switch that's been sent changes the icon.
