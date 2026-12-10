# S17 PR 6: Claude folder chats, the screens (UX/UI mock)

Story: `docs/stories/S17-claude-folders.md`. Status: **mock, waiting for the owner**. Sample data only.
Shots: `shots/{1200,420}-{notice,write,write-long,edit,agents,in-use,case,saved}.png`, drawn on the real built page with a fake Tauri (`mock/draw.e2e.ts.txt`, `mock/s17.css`).

## What changes, and what stays

- **Reused as is:** the S10 card (`AskCard.tsx`): shield title, `dl` rows, the `.ask-raw` box, the Decline / Allow once / Allow for this chat buttons in this order, Decline focused first, Esc declines. The folder chip and its red `.folder-err` line. ManageChat's ⋯ menu and Delete confirm.
- **New look (only `mock/s17.css`, tokens only):**
  1. The `.ask-raw pre` stops at 12 lines and scrolls up and down, so a long write never pushes the buttons off screen. **Nothing is cut at the right edge** (Lead round 1, Security "shorten, never hide"): `white-space: pre-wrap; overflow-wrap: anywhere`, one block `span` per line (no `\n` inside the spans), and a hanging indent (`padding-left: 4ch; text-indent: -4ch`) so a wrapped part sits indented under the text and never looks like a new line or a new `-`/`+` line. Both Write and Edit, both widths.
  2. `.part`: a small label above each block ("Content · 7 lines", "Old text", "New text"). Between Old and New there is a thin rule.
  3. `.ask-cut`: the "…" line under shortened content, in full ink (not grey), above a dashed rule. It is never folded or hidden behind a toggle.
- **Lock goes away:** with a folder, Claude is no longer locked in the model menu. `lock.folder` and `claude.state.folder` are removed (no other place uses them).

## The card for Claude (Security note 1)

Everything in the card comes from the same `input` the judge checked: `file_path`, and `content` (Write) or `old_string`, `new_string`, `replace_all` (Edit). There is no "Claude says" line: Claude sends no reason, and its words never go in the card.

| | Write | Edit |
|---|---|---|
| Title | Write a file in demo-app | Edit a file in demo-app |
| Rows | File: path from the folder | File: path from the folder |
| Box | "Content · N lines" (+ ", N KB" when shortened), then the text as it is | "Old text" with `- ` on each line, rule, "New text" with `+ ` on each line. With `replace_all`: "Old text · every place it appears" |
| Not color only | — | the `- ` / `+ ` signs and the two labels carry the meaning; color is extra |

**Shortening (Dev picks the cap, suggested 200 lines or 16 KB, whichever comes first, per block):** show the start, then `… N more lines (N KB) not shown. Claude will write them too. Decline if you need to see them first.` The count is of what is left out, so the owner knows the size. Edit blocks follow the same rule.

**Files that ask every time** (`AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.override.md`, `.envrc`, `.vscode/tasks.json`, `.github/workflows/**`, `.husky/**`): no "Allow for this chat" button (removed, not greyed), and the note says why.

## Copy (the app is English; Thai is for the owner to read)

| Key (suggested) | English (in the app) | ไทย (ให้เจ้าของอ่าน) |
|---|---|---|
| `folder.emptyFolderClaude(name)` | Claude reads files in {name} and asks before every write. It can’t run commands or use files outside the folder. | Claude อ่านไฟล์ใน {name} และถามก่อนเขียนทุกครั้ง รันคำสั่งไม่ได้ และใช้ไฟล์นอกโฟลเดอร์ไม่ได้ |
| `folder.menuLabel(provider)` | {provider} works in | {provider} ทำงานใน |
| `ask.writeIn(folder)` | Write a file in {folder} | เขียนไฟล์ใน {folder} |
| `ask.editIn(folder)` | Edit a file in {folder} | แก้ไฟล์ใน {folder} |
| `ask.content(lines, size?)` | Content · {n} lines[, {size}] | เนื้อหา · {n} บรรทัด[, {ขนาด}] |
| `ask.oldText` / `ask.oldTextAll` | Old text / Old text · every place it appears | ข้อความเดิม / ข้อความเดิม · ทุกที่ที่เจอ |
| `ask.newText` | New text | ข้อความใหม่ |
| `ask.cut(lines, size)` | … {n} more lines ({size}) not shown. Claude will write them too. Decline if you need to see them first. | … อีก {n} บรรทัด ({ขนาด}) ไม่ได้แสดง Claude จะเขียนส่วนนี้ด้วย ถ้าต้องดูก่อนให้กดปฏิเสธ |
| `ask.noteAlways.agents(name)` | Esc declines. Claude asks for {name} every time: other agents read it as instructions. | Esc = ปฏิเสธ Claude ถามเรื่อง {name} ทุกครั้ง เพราะเอเจนต์อื่นอ่านไฟล์นี้เป็นคำสั่ง |
| `ask.noteAlways.runs(name)` | Esc declines. Claude asks for {name} every time: it can run on its own. | Esc = ปฏิเสธ Claude ถามเรื่อง {name} ทุกครั้ง เพราะไฟล์นี้รันเองได้ |
| `ask.placeholder(provider)` | Reply to decline and tell {provider} why | พิมพ์ตอบเพื่อปฏิเสธและบอก {provider} ว่าทำไม |
| `folder.why.in_use(other)` | A {other} chat is using this folder. Choose another folder, or delete that chat first. | แชต {other} ใช้โฟลเดอร์นี้อยู่ เลือกโฟลเดอร์อื่น หรือลบแชตนั้นก่อน |
| `folder.why.case_sensitive` | This disk treats capital and small letters as different names, so Claude can’t work there. Choose a folder on your Mac’s main disk. | ดิสก์นี้ถือว่าตัวพิมพ์ใหญ่กับเล็กเป็นคนละชื่อ Claude จึงทำงานที่นี่ไม่ได้ เลือกโฟลเดอร์ในดิสก์หลักของ Mac |
| `manage.keepFiles(name)` (Delete confirm, folder chats only) | Files in {name} stay as they are. | ไฟล์ใน {name} ยังอยู่เหมือนเดิม |

Unchanged: Decline / Allow once / Allow for this chat, `ask.note` for other files, `folder.refused(name, path, why)` (the refusal keeps the S10 form: name, path, then why), `manage.permanent`, `manage.archiveInstead`, the step lines.

Refusals show under the chip in the S10 red line (`role="alert"`). The chip stays on the old folder, as Codex does today (a refused pick leaves the chat as it was), and the line ends with `folder.still(name)`: "This chat still uses {name}." / "แชตนี้ยังใช้ {name} อยู่" so the two names never confuse (Lead round 1). It is a shared string: Codex refusals get the same last sentence. `in_use` works both ways ({other} = Codex or Claude).

## Saved Claude folder chats

The list row is the S15 one (Claude mark, title, ⋯). Archive and Delete come from the same ⋯ menu, no new buttons. The Delete confirm adds "Files in demo-app stay as they are." between the two existing sentences, so it is clear Delete removes the chat (and its session file), not the work.

## Drawer at ≤ 560 px (Lead round 1)

Words of the chat showed through the 56 px strip beside the drawer. `--scrim` in `tokens.css` goes from `.55` to `.8`; the strip stays (a tap there closes the drawer). This touches every narrow drawer, not only Claude chats.

## Checks for the PR (Playwright, 1200 and 420)

- Write, Edit, Edit with every place, shortened Write, an ask-every-time file: title, rows, labels, signs, cut line, and 2 or 3 buttons.
- The cut line is visible without scrolling the card box (it sits under the scroll area).
- No horizontal scroll in the card box or the page at 420; a line wider than the card wraps with the indent; the buttons stay on screen with a 1,400-line write.
- Both refusals under the chip; Claude not locked in the model menu with a folder.
