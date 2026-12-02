# S4 "1 เธรด" in a Hermes Agent style theme

Status: proposed (2026-12-02). The owner asked for it: "อยากได้ theme แบบ hermes agent". If the owner approves it from the screenshots, this file **replaces section 1 (Tokens) of [`spec.md`](spec.md)**. Everything else in the spec stays the same: layout, components, states, Thai copy, keys, focus, scrolling, the S3 mapping, and motion.

- Mockup: [`v3-hermes/index.html`](v3-hermes/index.html), with the same `?state=…&err=…&scrolled=1` as `v2-thread`.
- Screenshots: `docs/screenshots/s4-hermes-*.png`. Side by side with the approved light theme: `s4-hermes-compare.png`.
- Source of the look: the public Hermes Agent site, https://hermes-agent.nousresearch.com/, opened on 2026-12-02. Values read from its CSS: page background `#19192f`, brand blue `#0000f2`, off-white text `#f2f2f2`, Oswald Light for headlines, condensed uppercase labels, corners of about 2px, and a blue frame around the page. The Hermes desktop app was not checked (its preview video did not load), so this follows the website's look.

## What we take and what we leave

| Taken | Changed for us |
|---|---|
| Deep navy background, off-white text | the same family of values, each measured for AA |
| Electric blue as the brand color | your message block (`#1414c8`) and Stop (`#2b2bf2`); a little lighter than `#0000f2` so white text on it is easier to read |
| Primary button: off-white with blue ink | our Send |
| Big, thin, condensed headline type | Oswald for Latin and Noto Sans Thai at 70 to 75% width for Thai, so Thai text matches the voice |
| Square corners | 2px on everything (spec had 14/10/8/4) |

**Not taken:**
- their logo, name, and classical engraving artwork (their brand assets, and R-23);
- the glitch / chromatic aberration effect (motion stays at none);
- the Aeonik Fono font (a commercial trial, not OFL);
- the blue frame around the window (the owner removed it after trying the app);
- all-caps tracking on Thai (Thai has no capitals; only the Latin word "Codex" in labels is set condensed).

## Tokens (replace spec section 1)

### Color
| Token | Value | Used for |
|---|---|---|
| `--bg` | `#19192f` | window background |
| `--surface` | `#22223d` | text box, error box, jump button |
| `--ink` | `#f2f2f2` | text, Send fill, focus ring |
| `--ink-2` | `#a9a9c8` | secondary text, hints, placeholders, disabled Send icon |
| `--edge` | `#6c6c9a` | text box border, outlined buttons |
| `--blue` | `#2b2bf2` | Stop fill; Stop hover `#4545ff` |
| `--you` | `#1414c8` | your message block (white text), the ink on Send, Stop active |
| `--err` | `#ff8f80` | error box border and error icon |
| header rule | `#2e2e52` | 1px line under the header (decorative) |

### Type
| Role | Font | Size / weight / width |
|---|---|---|
| App name "agent-workspace" | Oswald | 22px / 300 |
| Empty and starting title | Oswald (Latin) + Noto Sans Thai (Thai) | 44px / 300 / 70% width (34px under 560px) |
| Header status, label "ถึง Codex", error action button | Oswald + Noto Sans Thai | 13–14px / 500 / 75% width, letter-spacing .04–.06em |
| Body: messages, answer, text box, hints | Noto Sans Thai | 15.5px / 1.75 / 400, normal width |
| Error title | Noto Sans Thai | 15.5px / 600 |

### Thai with Oswald
At the same weight and width, Thai in Noto Sans Thai looks smaller and lighter than Oswald. In "ถึง Codex" the word "ถึง" read as a size smaller than "Codex" (owner feedback after S4). The two rows above that mix the fonts therefore get their own Thai face in `tokens.css`. Both use the same font file, apply to Thai letters only (`unicode-range: U+0E00-0E7F`), and set `size-adjust: 108%`.

| Role | Token | Oswald | Thai |
|---|---|---|---|
| Titles | `--font-display` ("Noto Sans Thai Title") | 300 / 70% | 350 / 75% |
| Labels | `--font-label` ("Noto Sans Thai Label") | 500 / 75% | 650 / 87.5% |

The face's `font-weight` and `font-stretch` ranges clamp the values the CSS asks for, so the label and title tokens stay as they are. Chrome and WebKit (WKWebView) render this the same. Before and after: `docs/screenshots/s4-label-fonts-*.png`, made from `label-fonts.html`.

### Radius and frame
- 2px on your message, text box, buttons, error box, jump button, and inline code.
- The stream mark is a 9px square instead of a circle, to match.
- No window frame. The owner asked to remove the 4px blue frame after trying the app ("ไม่เอาอันที่เป็นเส้นฟ้า ๆ ได้ไหม"). `--frame-width` is `0`; the border rule on the root element stays, so setting the width to 4px brings the frame back. The window now ends at the native title bar, with the 1px header rule and the navy background. Before and after: `docs/screenshots/s4-no-frame-*.png`.

### Fonts (OFL, bundled)
| File | Size | License | Upstream |
|---|---|---|---|
| `fonts/NotoSansThai-wdth-wght.ttf` (variable: width 62.5–100, weight 100–900) | 218,652 B | `fonts/OFL-notosansthai.txt` | https://github.com/notofonts/thai (via google/fonts) |
| `fonts/Oswald-wght.ttf` (variable: weight 200–700) | 172,088 B | `fonts/OFL-oswald.txt` | https://github.com/googlefonts/OswaldFont (via google/fonts) |

That is 390,740 B together, replacing IBM Plex Sans Thai Looped (249,840 B), so about +141 KB before WOFF2. Measure the real app size change in the S4 PR. Stack: `"Oswald", "Noto Sans Thai", sans-serif` for display, `"Noto Sans Thai", system-ui, sans-serif` for text.

## Contrast (WCAG AA, measured with `contrast-check.py`)

| Pair | Ratio | Needed |
|---|---|---|
| ink on bg / on surface | 15.36 / 13.75 | 4.5 |
| ink-2 on bg / on surface | 7.53 / 6.74 | 4.5 |
| white on your block `#1414c8` | 10.69 | 4.5 |
| blue `#1414c8` icon on Send (`#f2f2f2`) | 9.55 | 3 |
| white on Stop `#2b2bf2` | 7.69 | 3 |
| error `#ff8f80` on surface / on bg | 6.96 / 7.77 | 4.5 |
| text box border on bg / on surface | 3.48 / 3.11 | 3 |
| focus ring ink on bg / on surface | 15.36 / 13.75 | 3 |

Decorative, not controls: your message block against the background (1.61). The block is also identified by its position and its white text, and screen readers hear the "คุณ:" prefix.

## antislop check (changes from the round 2 gate only)

- **R-30, cloning a product:** the owner asked for this look by name. We take the palette, the type voice and the square corners, but no logo, name or artwork.
- **R-06, typeface:** condensed type is the requested brand voice. Thai gets a real condensed width rather than a squeezed Latin font, and body text stays at normal width for reading.
- **R-21, dark default:** the reference brand is dark, and the owner asked for it.
- **Accent:** one brand blue: your message, Stop, and Send's ink. The R-29 palette is navy and off-white plus blue, with error red for status.
- **R-25:** every text pair passes; the lowest is 6.74.
- **R-02:** no U+2014 in this file or the mockup.
- Everything else in the round 2 Delivery Gate (`README.md`) is unchanged and still PASS, because layout, controls, states and copy are identical. The mockup was checked by code reading and headless renders of every state, not in the app.
- Fixed on this branch too: the jump button was always visible in `v2-thread`, because `display: flex` overrode `hidden`. Both mockups now use `.jump-wrap[hidden] { display: none; }`. Dev: the same rule applies in the app.
