# P3: Time spent installing Linux dependencies

Status: in-progress · Owner: Optimize

Measure apt update, package download and installation on hosted Ubuntu 24.04. Preserve the two development packages, signed Ubuntu security updates, Rust checks and tests. Compare the existing sources with the runner's Ubuntu sources and package indexes; discard the change if the evidence does not support it.

## Log

- 2026-12-02 — In the recorded 388-second run, 369 s elapsed before dpkg started unpacking. In the 37-second run this interval was 23 s. Existing quiet logs combine index refresh and archive downloads. Started a paired hosted-runner experiment.
