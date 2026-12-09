#!/bin/sh
# The one launcher behind every fake `codex` in the tests (src/testkit). A fake's `codex` is a symlink to this file
# and its settings are in the `launch.env` file next to the symlink: nothing is written to an executable at test time, so no
# test can hit "Text file busy" (ETXTBSY: another thread's fork still holds a just-written script open for writing).
dir=$(dirname "$0")
. "$dir/launch.env"
exec python3 "$FAKE_PY" "$@"
