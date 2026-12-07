# P5 · Claude binary verification cache

Status: review. Owner: Optimize. Reviewers: Tester and Security.

`runtime::auth_status`, `runtime::spawn_text`, and `runtime::login` previously hashed the pinned 263 MiB Claude binary (`SHA-256`) and ran `/usr/bin/codesign --verify --strict` on every call (`login` hashed it twice in sequence). Opening the model picker (`claude_status`) and picking a Claude model (`new_claude_chat` → `claude_status` + `spawn_text`) ran full verification three times per click sequence.

This change caches only successful full binary verifications in memory for the current app run, keyed by `(canonical_path, expected_sha)` and bound to the file's full identity (`dev`, `ino`, `size`, `mtime`, `mtime_nsec`, `ctime`, `ctime_nsec`, `uid`, `gid`, `mode & 0o7777 == 0o500`, `nlink == 1`) plus `signature_checked`. Every call still validates the private directory chain (`runtime_dir`), opens the binary with `O_NOFOLLOW | O_NONBLOCK`, checks identity and permissions on the open descriptor and canonical path, and re-checks both right before `sandbox-exec` spawn. Any mismatch or verification error invalidates the entry and fails closed. Login status is never cached and still queries the sandboxed CLI (`claude auth status --json`) on every call. `publish_file` invalidates any cached entry for the installed binary, and `install` keeps full uncached verification.

## Numbers

Five fresh-process runs per revision on the same Mac using an APFS copy-on-write clone (`cp -c`) of the pinned Anthropic Claude CLI `0.3.309` (263 MiB, `BINARY_SHA`) inside a private temporary data directory with an empty temporary account (`bench`). Zero model prompts were sent and no owner account or credential files were touched.

Each process ran two menu→model sequences (`auth_status` for menu open, then `auth_status` + `spawn_text` for picking `claude-haiku-5-5`, dropping the spawned process immediately): sequence 1 is cold (empty cache), sequence 2 is warm (cache populated in the same process). Measurements used `--config 'profile.dev.package.sha2.opt-level="s"'` to match `[profile.release]` (`opt-level = "s"` in `Cargo.toml`) for `SHA-256` throughput.

| Step (median of 5 runs) | Main (`b2447d5`) | This branch | Change |
|---|---:|---:|---:|
| Cold: open menu (`auth_status`) | 621.9 ms | 666.7 ms | +7.2% (1 full verify) |
| Cold: pick model (`auth_status` + `spawn_text`) | 1,096.9 ms | 126.1 ms | -88.5% |
| **Cold total (menu → model ready)** | **1,726.8 ms** | **804.1 ms** | **-53.4%** |
| Warm: open menu (`auth_status`) | 600.0 ms | 122.3 ms | -79.6% |
| Warm: pick model (`auth_status` + `spawn_text`) | 1,080.6 ms | 133.6 ms | -87.6% |
| **Warm total (menu → model ready)** | **1,693.1 ms** | **255.8 ms** | **-84.9%** |
| `spawn_text` alone (warm) | 477.4 ms | 0.8 ms | -99.8% |

Single-call breakdown on main (`sha2` at `opt-level = "s"`): `open_verified` (`SHA-256`) median 363.9 ms; `verify_signature` (`codesign`) median 112.9 ms (first OS-cold `codesign` ~515 ms); sandboxed `claude auth status --json` ~125–145 ms. In unoptimized debug builds (`opt-level = 0`), baseline `SHA-256` alone takes 2,604 ms median (cold total 8,614 ms, warm total 8,825 ms).

Raw samples in ms (run 1–5):
- Main cold total: `3308.9 / 1726.8 / 1691.3 / 1674.4 / 2047.4` (menu: `2212.0 / 604.1 / 621.9 / 589.2 / 665.8`; pick status: `618.4 / 642.8 / 589.9 / 609.4 / 824.6`; spawn: `478.5 / 479.9 / 479.5 / 475.8 / 557.0`).
- Main warm total: `1715.4 / 1693.1 / 1668.0 / 1656.5 / 1909.9` (menu: `634.7 / 588.7 / 600.0 / 587.7 / 680.5`; pick status: `603.2 / 608.2 / 590.6 / 592.7 / 654.0`; spawn: `477.4 / 496.2 / 477.3 / 476.1 / 575.4`).
- Branch cold total: `2375.9 / 762.0 / 804.1 / 817.3 / 792.2` (menu: `2250.3 / 647.8 / 666.7 / 690.2 / 666.1`; pick status: `124.7 / 113.2 / 136.3 / 126.3 / 125.0`; spawn: `0.9 / 0.9 / 1.1 / 0.9 / 1.1`).
- Branch warm total: `236.2 / 257.9 / 247.3 / 255.8 / 258.3` (menu: `112.2 / 122.3 / 123.6 / 122.1 / 122.8`; pick status: `123.2 / 134.8 / 122.9 / 132.8 / 134.7`; spawn: `0.8 / 0.8 / 0.8 / 0.8 / 0.7`).

## Verification

- `binary_cache_reuses_successful_verification_and_rechecks_on_change`: asserts hash and signature run once on cold, zero times on warm hit, and re-run after `chmod` (`ctime` change), atomic reinstall (`ino` change), and fail on tampered bytes even with mode restored to `0500`.
- `binary_cache_never_caches_failures_and_enforces_signature_requirement`: asserts signature failure is never cached, and an entry cached with `signature_checked = false` never satisfies a signature-required call.
- `binary_cache_rejects_unsafe_permissions_links_and_pre_spawn_swap`: asserts hardlink (`nlink != 1`), writable mode, post-prepare file replacement before spawn, and writable parent directory (`runtime/`) all fail closed.
- `auth_status_still_queries_cli_every_time_when_binary_is_cached`: asserts `auth_status_with` observes signed-out → signed-in → signed-out transitions while the binary verification cache is warm.
- `runtime::` (33 passed, 1 ignored) and `engine::claude::` (27 passed, 1 ignored) pass on macOS; full Rust, Web, and WebKit E2E verified on CI.

2026-12-07 · Measured baseline and branch cold/warm on the pinned Claude CLI, implemented binary verification cache, submitted for review.
