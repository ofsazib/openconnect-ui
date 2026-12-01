#!/usr/bin/env bash
# The TEST_WORKERS cap of .claude/PARALLEL.md → _The cap_, for the app's test targets.
#
# usage: bash scripts/check-workers.sh <TEST_WORKERS> <HOST_CORES> <parallel: 0|1>
#   <parallel> is 1 in a parallel worktree (.worktree.local exists), else 0.
# Prints the runner's thread count on stdout (nothing: keep the runner's default).
# Rules, in order (closed list):
#   bad arguments (not 3, or <parallel> not 0/1)  → exit 2, usage line
#   HOST_CORES not a whole number ≥ 1             → one warning line on stderr; the cap is not checked
#   TEST_WORKERS all zeros                         → serial: prints 1
#   TEST_WORKERS a whole number ≤ cap              → prints it
#   TEST_WORKERS a whole number > cap              → exit 1 "TEST_WORKERS=<n> is above this host's cap <m> (<cores> cores)"
#   TEST_WORKERS not a whole number, parallel = 0  → prints nothing (the runner's default)
#   TEST_WORKERS not a whole number, parallel = 1  → exit 1
# cap = cores − reserve (reserve 3 at ≥ 8 cores, 2 at 5–7, 0 at ≤ 4), at least 1.
set -euo pipefail

usage() {
	echo "usage: bash scripts/check-workers.sh <TEST_WORKERS> <HOST_CORES> <parallel: 0|1>" >&2
	exit 2
}

[ $# -eq 3 ] || usage
workers=$1 cores=$2 parallel=$3
[ "$parallel" = 0 ] || [ "$parallel" = 1 ] || usage

whole() { [[ $1 =~ ^[0-9]+$ ]]; }
# A whole number's value, capped at 999999999 so bash arithmetic never overflows.
value() {
	local digits
	digits=$(echo "$1" | sed 's/^0*//')
	[ -n "$digits" ] || digits=0
	if [ "${#digits}" -gt 9 ]; then echo 999999999; else echo "$digits"; fi
}

cap=""
if whole "$cores" && [ "$(value "$cores")" -ge 1 ]; then
	n=$(value "$cores")
	if [ "$n" -ge 8 ]; then reserve=3; elif [ "$n" -ge 5 ]; then reserve=2; else reserve=0; fi
	cap=$((n - reserve))
	[ "$cap" -ge 1 ] || cap=1
else
	echo "check-workers: HOST_CORES=$cores is not a whole number; the TEST_WORKERS cap is not checked" >&2
fi

if whole "$workers"; then
	w=$(value "$workers")
	if [ "$w" -eq 0 ]; then
		echo 1
	elif [ -z "$cap" ] || [ "$w" -le "$cap" ]; then
		echo "$w"
	else
		echo "TEST_WORKERS=$workers is above this host's cap $cap ($cores cores)" >&2
		exit 1
	fi
elif [ "$parallel" = 0 ]; then
	exit 0
else
	echo "TEST_WORKERS=$workers is not a whole number; a parallel worktree needs 0 or a count up to the cap" >&2
	exit 1
fi
