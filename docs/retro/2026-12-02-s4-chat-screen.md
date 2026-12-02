# Retro: S4 chat screen (2026-12-02)

## What happened
- Design took three rounds: A/B/C metaphor directions were rejected by the owner; round 2 grounded in 7 real chat apps; the owner chose "1 thread", then asked for a Hermes-style theme on top.
- Code merged as PR #13 after Tester failed one head (late piece from an old turn mixed into the new one, plus 2 retry bugs) and Security passed twice.
- Numbers: app 3,452,672 B (+6.09%), JS 232.61 kB (72.98 kB gzip), fonts 120,260 B (WOFF2 subset); memory while answering about 280 MB across app, WebContent, GPU and Codex; first piece on screen 11.61 s; web tests 61, Rust 42.

## What went well
- Writing the screen state machine into the story before the UI code: reviewers checked edges against it, and only one logic bug got through.
- Keeping tokens in one place let the owner switch to the Hermes theme mid-story without a rewrite.
- Reviewers kept reusing one real Codex run; no extra quota spent.

## What to improve
- First design round guessed a style. Next time a screen starts with a short research table of real apps and one question to the owner about apps they like.
- The turn-number gap belonged to S3's event design. Any event stream needs an id that ties it to its request from the start.
- First piece on screen (11.61 s) is slower than the Rust-only number (7.71 s). Worth an Optimize look, together with WebContent memory while answering (132 MB) and CI apt time.
- Repo screenshots now about 7 MB; decide a size rule before it grows.
