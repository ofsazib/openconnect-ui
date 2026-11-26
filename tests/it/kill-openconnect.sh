#!/usr/bin/env bash
# make it's kill step (task 016, plan R3/G5): SIGKILL to the openconnect the Helper started.
# SIGKILL, not pkill's default SIGTERM: on SIGTERM openconnect logs the session off, which would
# invalidate the Session cookie reconnect_with_cookie reuses.
#
# usage: bash tests/it/kill-openconnect.sh <pinned openconnect path>
# The path must be absolute and hold only A-Za-z0-9 / . _ - (the pinned path's charset, checked
# by crates/core/build.rs); anything else exits 2 before sudo runs. The pattern is anchored: it
# matches a process whose full argv starts with the path followed by a space or the end, with
# every `.` escaped. Runs `sudo -n` (no prompt): scripts/it.sh ran `sudo -v` before the
# scenarios. Exit: pkill's (0 a process was signalled, 1 none matched), or 2.
set -uo pipefail

[ $# -eq 1 ] || { echo "usage: bash tests/it/kill-openconnect.sh <pinned openconnect path>" >&2; exit 2; }
path=$1
case "$path" in
/*) ;;
*) echo "kill-openconnect: the path must be absolute" >&2; exit 2 ;;
esac
case "$path" in
*[!A-Za-z0-9/._-]*) echo "kill-openconnect: the path holds a byte outside A-Za-z0-9/._-" >&2; exit 2 ;;
esac
exec sudo -n pkill -KILL -f "^${path//./\\.}( |\$)"
