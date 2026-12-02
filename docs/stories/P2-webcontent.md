# P2: WebContent footprint while streaming

Status: done · Owner: Optimize · Base: ce3d472

S4 measured 33 MB idle and 132 MB at line 257 of one real reply. Its delta trace was not recorded. A controlled replay through the actual Tauri release screen shows that footprint increases during a reply. Text length alone does not predict it.

## Numbers

WebContent physical footprint in decimal MB, one fresh process per column. The first two columns use identical input, send cadence, probes and binary. Only the experimental rendering mode differs. Rows are sample points while the turn is still open.

| Lines received | Current renderer, 8 pieces/line | Trial: blocks of 32 lines | Current, 1 piece/line | Current, shorter text, 8 pieces/line |
|---:|---:|---:|---:|---:|
| 0, waiting | 36.9 | 36.6 | 37.0 | 37.2 |
| 32 | 320.2 | 331.7 | 275.4 | 316.7 |
| 128 | 376.5 | 389.7 | 358.3 | 368.7 |
| 257 | 376.3 | 389.7 | 240.5 | 360.7 |
| 513 | 398.8 | 374.1 | 289.4 | 364.8 |

At 257 lines the rendering trial **increased** footprint by 13.4 MB in the matched run. At 513 lines it saved 24.7 MB, but lifetime peak rose from 470 MB to 490 MB. Earlier baseline runs reached 966 and 975 MB at 513 lines, and an earlier block-rendering trial reached 513 MB. Single-text-node-per-line trials also varied (462 and 933 MB). These experiments do not establish a reliable benefit from rewriting paragraphs. The shipped turn view already memoizes finished turns.

At fixed text and approximate line rate, emitting whole lines instead of eight pieces reduced the 513-line sample from 398.8 to 289.4 MB. Sending eight much smaller pieces still reached 364.8 MB. That implicates update frequency as well as text size. This diagnostic changed fixture input only. Buffering production pieces would need its own test of first-piece, stop, and partial-answer behaviour. The live renderer and event contract are unchanged.

## Method

- Use the S4 release frontend, 800 × 600 window, the ordinary chat commands and the repository's fake Codex process. Start a new app and WebContent process per trial. Send one message through the input and button after the screen is ready. No real model turns.
- Extend the fake's turn response locally to send 513 copies of the following line, replacing 0001 with a four-digit line number and ending each with LF. Each line has 64 Unicode code points or 110 UTF-8 bytes.

  `0001 The pear tree grows in the garden. ต้นแพร์ในสวนมีผลสีเขียว`

- Emit 8-code-point deltas and sleep 3 ms after each. For the whole-line control emit the line on the first iteration and retain all eight sleeps. For short text, emit one ASCII x per delta except LF for the eighth. Keep one item and turn ID throughout. At 0, 32, 128, 257 and 513 lines, pause 350 ms and run `footprint --noCategories -f bytes -p PID`. Identify the one new WebContent PID against a prelaunch snapshot. Use phys_footprint, excluding the GPU, Rust and Codex processes.
- The trial put each completed group of 32 lines in a block span. Current and trial both matched the original textContent, innerText, paragraph height and distance from the bottom (0 px) at all four nonempty checkpoints in the paired run. Earlier exploratory runs used fewer verification probes. macOS memory reclamation and window occlusion were uncontrolled. The replay stresses a much higher delta rate than many real answers.

## Log

- 2026-12-02 — Measured response length and event-frequency controls. Discarded both experimental renderers after the paired measurements.
- 2026-12-02: reviews passed; merged by Engineering Lead (#17) → done
