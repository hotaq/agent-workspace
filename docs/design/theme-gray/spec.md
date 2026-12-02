# Gray theme + capsule text box

Status: **owner chose it** (2026-12-02). Mock: `gray-mock.jpg` (static, from `mock.html` on the real `tokens.css` + `app.css` + `gray.css`).

## Why

The owner did not like the text box ("จุดพิมพ์") after S5 and sent a reference: a filled gray capsule, no border, round buttons inside, a spinner and a round white Stop while working. UX/UI drew the capsule in two tones (app navy, neutral gray). The owner picked **gray, for the whole app** ("ผมชอบขวานะ").

## What changes

1. **Colors and radius** in `web/src/tokens.css`: replace the matching values with `gray.css` (Dev copies them; no new file in the app). Remove `--blue` and `--you` (no blue left). Fonts, sizes and spacing stay.
2. **Text box** (`app.css`, `App.tsx`), below.
3. Nothing else: layout, states, Thai copy (except the placeholder), keys and S6 Markdown stay. S6 uses tokens only, so it turns gray by itself.

## Text box

| Part | Now | New |
|---|---|---|
| Box | 1px `--edge` border, 2px corners, hint line under it | filled `--surface`, **no border**, `--r-box` 28px, padding 8px, gap 6px |
| Placeholder (ready) | พิมพ์ข้อความ | **ถาม Codex** (starting and start error placeholders stay) |
| Send, off | outline square | 40px circle, `--soft` fill, `--ink-2` arrow |
| Send, on | off-white square | 40px circle, `--primary` (off-white), `--primary-ink` arrow |
| While working | blue square Stop | **spinner** circle (`--soft`, `aria-hidden`) + 40px **white** Stop circle (`--stop`, `--on-stop`) |
| Starting / start error (`.box.off`) | dashed border | transparent fill + 1px dashed `--edge` (still "you cannot type yet") |
| Focus | ring on the box | same ring, `outline-offset: 2px` (follows the capsule) |
| Hint line | always shown | **visible only for warnings**: "ข้อความยาวเกินไป…" and "Codex ยังตอบรอบก่อนอยู่…". The key hints ("Enter ส่ง…", "Esc หยุด…") move to the `sr` class: screen readers still get them through `aria-describedby="hint"`; sighted users get them from the button `title` ("ส่ง (Enter)", "หยุด (Esc)") |

No `+` and no microphone: the app has no attachments or voice yet.

### app.css changes

```css
.box { border: 0; border-radius: var(--r-box); background: var(--surface); padding: 8px; gap: 6px; }
.box.off { background: transparent; border: 1px dashed var(--edge); }
.box:focus-within { outline-offset: 2px; }
.box textarea { padding: 10px 6px 10px 14px; min-height: var(--round); }
.btn { width: var(--round); height: var(--round); border-radius: var(--r-round); }
.send:disabled { background: var(--soft); color: var(--ink-2); box-shadow: none; }
.spin { width: var(--round); height: var(--round); border-radius: var(--r-round); background: var(--soft); display: inline-grid; place-items: center; flex: none; }
.spin::after { content: ""; width: 16px; height: 16px; border-radius: 50%; border: 2px solid var(--ink-2); border-right-color: transparent; animation: spin 1s linear infinite; }
@keyframes spin { to { transform: rotate(1turn); } }
@media (prefers-reduced-motion: reduce) { .spin::after { animation: none; } }
```

Stop icon: `<rect x="5" y="5" width="8" height="8" rx="1.5">` (smaller, soft corners, like the reference).

### App.tsx changes

- While `working`: render `<span className="spin" aria-hidden="true" />` before the Stop button. The header status (`role="status"`) already announces "กำลังตอบ", so the spinner is decoration.
- Hint: `className={tooLong || busy ? "hint" : "hint sr"}`. Text stays the same.
- Placeholder for ready/working: "ถาม Codex".

### Motion

Hermes had motion "none". The spinner is the **one exception** (owner picked the picture with it); it stops under `prefers-reduced-motion`. No other animation.

## Contrast (`contrast-check.py`)

| Pair | Ratio | Need |
|---|---|---|
| `--ink` on `--bg` | 15.20 | 4.5 |
| `--ink` on `--surface` (box text, your block) | 12.45 | 4.5 |
| `--ink-2` on `--bg` (hints, intro) | 6.61 | 4.5 |
| `--ink-2` on `--surface` (placeholder, error text) | 5.42 | 4.5 |
| `--ink-2` arrow on `--soft` (Send off) | 4.41 | 3 (icon) |
| `--primary-ink` / `--on-stop` on `--ink` (Send, Stop) | 16.46 | 3 |
| `--edge` on `--bg` / `--surface` (outlines) | 4.09 / 3.35 | 3 |
| `--err` on `--bg` / `--surface` | 7.69 / 6.30 | 4.5 |
| `--surface` box on `--bg` | 1.22 | see note |

Note: the capsule edge is low contrast (the reference is the same). The box is found by its placeholder text "ถาม Codex" (5.42), its round button, and its fixed place at the bottom; when it has focus it gets the 2px `--ink` ring (15.20).

## Tests to update

- `App.test.tsx` line ~726 ("the hint under the box"): the hint is still the next sibling and still `aria-describedby`; expect class `hint sr` when there is no warning.
- New: working shows `.spin` with `aria-hidden="true"`; tooLong and busy show class `hint` (visible).
- Placeholder "ถาม Codex".

## Check after build

WKWebView (real app) shots at 800 and 420 px: empty, typed, working (with Stop), too long, starting (dashed), start error, focus ring; plus one long Markdown answer from S6 to see code blocks and tables in gray.

## Open (not blocking)

- Fonts stay Oswald for the app name and status labels. If the gray look should feel more like the reference, a later step can switch them to Noto Sans Thai. UX/UI will ask the owner after they see the built app.
- Order with S6: S6 is in progress on `feat/s6-markdown`. Doing this after S6 merges avoids conflicts in `tokens.css`/`app.css` (Engineering Lead decides).
