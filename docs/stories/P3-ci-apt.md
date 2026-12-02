# P3: Time spent installing Linux dependencies

Status: done · Owner: Optimize · PR: #18

The Rust job prefers the Ubuntu archive already present in the GitHub runner's mirror list. It keeps the runner's other mirrors for failover. It reads the Ubuntu source file when it includes noble-security and skips translation indexes. The job installs libwebkit2gtk-4.1-dev through APT. The locked Tauri build uses no libxdo crate; Rust checked and all 42 tests passed on a runner with libxdo-dev absent.

## Numbers

Hosted ubuntu-24.04 runners, fresh VM per job. Each row is a single observation. Times are elapsed seconds from the shell's time output. Downloads are APT's decimal MB.

| Run / variant | Index download | Update | Package download | Install, including download | Total |
|---|---:|---:|---:|---:|---:|
| [Baseline](https://github.com/hotaq/agent-workspace/actions/runs/46894614568/job/143507531121) | 13.9 MB | 7.5 | 56.9 MB in 2 s | 16.4 | 24.0 |
| [Ubuntu indexes, same two packages](https://github.com/hotaq/agent-workspace/actions/runs/46894614568/job/143507531899) | 10.1 MB | 4.2 | 56.9 MB in 3 s | 22.1 | 26.3 |
| [Baseline repeat](https://github.com/hotaq/agent-workspace/actions/runs/46895156848/job/143509434677) | 13.4 MB | 7.1 | 56.6 MB in 4 s | 17.5 | 24.6 |
| [Runner's Azure mirror, WebKit only](https://github.com/hotaq/agent-workspace/actions/runs/46895156848/job/143509434750) | 10.1 MB | 4.0 | 56.8 MB in 114 s | 132.1 | 136.1 |
| [Ubuntu archive, WebKit only](https://github.com/hotaq/agent-workspace/actions/runs/46895156848/job/143509434856) | 27.2 MB | 5.2 | 56.8 MB in 4 s | 20.9 | 26.1 |

The first pair ran simultaneously on runner image 20261122.23.1. Limiting index traffic saved 3.8 MB and 3.3 s in update; the complete install varied. The two WebKit-only jobs also used 20261122.23.1, started 3 s apart and installed the same WebKit version. Downloading the same 56.8 MB cost 110 s more via Azure. The baseline repeat got a different runner image. The direct-archive experiment used a different source URI and downloaded more index data. The final workflow keeps the original mirror-list URI and changes only the priority of the existing archive entry.

At 76d1ea4 the system installed 157 new packages. Removing the unused development package and its library reduced this to 155 on the same image. The archive size difference was about 91 kB. The package change alone cannot explain multi-minute outliers.

## Method and limits

Compare separate update and install times, APT's Fetched lines, package versions and runner image in the linked jobs. Check both required CI jobs. The historical S3 range was 37–388 s; the unmodified configuration on [PR #16](https://github.com/hotaq/agent-workspace/actions/runs/46892453553/job/143499870617) took 751 s for APT. Its quiet log has no download/update split. Hosted runners can sit in different regions. These samples establish where one slow run spent its time and do not estimate a percentile or guarantee a maximum.

The experiment jobs were removed. Ubuntu signing keys, package hash verification, the security suite, Rust checks/tests, CI permissions and cache policy stay as configured. There is no package archive cache between jobs.

## Log

- 2026-12-02 — Compared the current configuration, index filtering, package removal and an alternate official mirror on hosted runners. Submitted the mirror preference and smaller install for review.
- 2026-12-02: reviews passed; merged by Engineering Lead (#18) → done
