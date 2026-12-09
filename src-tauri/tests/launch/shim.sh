#!/bin/sh
basedir=$(dirname "$0")
if [ -x "$basedir/node" ]; then
  exec "$basedir/node" "$basedir/codex.js" "$@"
fi
exec node "$basedir/codex.js" "$@"
