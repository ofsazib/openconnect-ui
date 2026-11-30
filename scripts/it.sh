#!/usr/bin/env bash
# `make it` (task 016, ADR 0003): the ocserv integration test. Human-run, never part of check.
#
# usage: bash scripts/it.sh --openconnect <absolute path> [--docker-timeout <secs 1..60>]
#   --openconnect     the pinned openconnect copy `make helper-install` made (the Makefile passes
#                     /Library/PrivilegedHelperTools/<bundle id>/openconnect/bin/openconnect, task 031)
#   --docker-timeout  the `docker info` deadline, default 5 s (tests shorten it): one or two of
#                     the digits 0123456789, read in base 10, 1..60
#
# Steps (in order):
#   1. prerequisites, each stopping with exit 2 and its fix before any container starts:
#      docker on PATH; `docker info` within the deadline; the pinned openconnect executable; the
#      Agent not running (`pgrep -x agent` finds nothing); crates/it formatted, clippy-clean and
#      its unit tests green (a failure here exits 1); the Helper answering Ping with Status Idle
#      (`it-preflight`: 0 Idle, 3 not reachable, 4 not Idle, any other status refused); `sudo -v`.
#   2. from the first granted `sudo -v` on, every exit but a SIGKILL runs `sudo -k` (ends sudo's
#      timestamp, also one the terminal held before the run); cleanup on EXIT (and SIGINT → exit
#      130, SIGTERM → exit 143) does that first; then, when the run-profiles
#      file names any Profile, `it-preflight --disconnect-own` tears down a Tunnel this run started
#      (a failure is reported and cleanup goes on); then every container labelled ocui-it=1, and
#      no other, is removed (the ids come only from `docker ps -aq --filter label=ocui-it=1`).
#   3. cleanup once (a previous run's leftover containers); 4. docker build;
#   5. docker run on 127.0.0.1:<random port>, a failed run retried on a new port, at most 5 tries;
#   6. `sudo -v` again, then the scenarios (crates/it/tests/scenarios.rs) one at a time.
# Exit: 0 every scenario passed; 1 a build, lint, unit test, image build, docker run (5 tries),
# the second sudo -v or a scenario failed; 2 usage or a prerequisite; 130 / 143 interrupted.
# Known limit: a SIGTERM sent to this script alone (not its process group) runs the cleanup only
# after the foreground cargo test ends.
set -uo pipefail

LABEL=ocui-it=1
IMAGE=ocui-it-ocserv:local
IT=(--locked --manifest-path crates/it/Cargo.toml --target-dir target/it)
usage() {
	echo "usage: bash scripts/it.sh --openconnect <absolute path> [--docker-timeout <secs 1..60>]" >&2
	exit 2
}
fail() {
	echo "make it: $1" >&2
	exit "${2:-2}"
}

openconnect=
docker_timeout=5
while [ $# -gt 0 ]; do
	case "$1" in
	--openconnect)
		[ $# -ge 2 ] || usage
		openconnect=$2
		shift 2
		;;
	--docker-timeout)
		[ $# -ge 2 ] || usage
		docker_timeout=$2
		shift 2
		;;
	*) usage ;;
	esac
done
case "$openconnect" in /*) ;; *) usage ;; esac
# The digits named one by one: a bracket range would follow the caller's locale (review r1 F1).
case "$docker_timeout" in '' | *[!0123456789]*) usage ;; esac
[ "${#docker_timeout}" -le 2 ] || usage
docker_timeout=$((10#$docker_timeout))
{ [ "$docker_timeout" -ge 1 ] && [ "$docker_timeout" -le 60 ]; } || usage

cd "$(dirname "$0")/.." || exit 2

# 1a–1b: Docker
command -v docker >/dev/null 2>&1 || fail "docker is not on PATH: install Docker Desktop and start it"
docker info >/dev/null 2>&1 &
probe=$!
for ((i = 0; i < docker_timeout * 10; i++)); do
	kill -0 "$probe" 2>/dev/null || break
	sleep 0.1
done
if kill -0 "$probe" 2>/dev/null; then
	kill -KILL "$probe" 2>/dev/null
	wait "$probe" 2>/dev/null
	fail "docker info did not answer within ${docker_timeout} s: start Docker Desktop"
fi
wait "$probe" || fail "docker info failed: start Docker Desktop"

# 1c: the pinned openconnect
[ -f "$openconnect" ] && [ -x "$openconnect" ] ||
	fail "the pinned openconnect $openconnect is missing: run make helper-install"

# 1d: the Agent (its cookie keeper would store the test cookies in the Keychain)
pgrep -x agent >/dev/null
pg=$?
case $pg in
1) ;;
0) fail "the Agent is running: quit OpenConnect UI (the Agent) first" ;;
*) fail "pgrep exited $pg: cannot tell whether the Agent is running" ;;
esac

# 1e: crates/it builds clean (exit 1 on failure)
cargo fmt --manifest-path crates/it/Cargo.toml --check || fail "crates/it is not formatted (cargo fmt --manifest-path crates/it/Cargo.toml)" 1
cargo clippy "${IT[@]}" --all-targets -- -D warnings || fail "clippy failed on crates/it" 1
cargo test "${IT[@]}" --lib --test preflight_cli || fail "the crates/it unit tests failed" 1

# 1f: the Helper answers and is Idle
cargo run -q "${IT[@]}" --bin it-preflight
status=$?
case $status in
0) ;;
3) fail "the Helper is not installed or not answering: run make helper-install" ;;
4) fail "the Helper is not Idle (state printed above): disconnect that Tunnel in OpenConnect UI, quit it, run make it again" ;;
*) fail "Helper preflight failed (exit $status)" ;;
esac

# 1g: sudo for the kill step
sudo -v || fail "sudo is needed for the kill step (sudo -v failed)"
trap 'sudo -k' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# 2: cleanup
state=$(mktemp -d "${TMPDIR:-/tmp}/ocui-it.XXXXXX") || fail "cannot make a temp directory" 1
profiles=$state/run-profiles
: >"$profiles"
remove_containers() {
	local ids
	ids=$(docker ps -aq --filter "label=$LABEL")
	# shellcheck disable=SC2086 # one id per word
	[ -z "$ids" ] || docker rm -f $ids >/dev/null
}
cleanup() {
	local code=$? dstatus
	trap - EXIT INT TERM
	sudo -k
	if [ -s "$profiles" ]; then
		cargo run -q "${IT[@]}" --bin it-preflight -- --disconnect-own "$profiles"
		dstatus=$?
		if [ "$dstatus" -ne 0 ]; then
			echo "make it: it-preflight --disconnect-own exited $dstatus: a test Tunnel may still be up;" \
				"start OpenConnect UI and Disconnect, or run make helper-install" >&2
		fi
		: >"$profiles"
	fi
	remove_containers
	rm -f -- "$profiles"
	rmdir -- "$state" 2>/dev/null
	exit "$code"
}
trap cleanup EXIT

# 3–5: leftovers, image, container
remove_containers
docker build -t "$IMAGE" tests/it/ocserv || fail "docker build failed" 1
container=
for _ in 1 2 3 4 5; do
	port=$((20000 + RANDOM % 40000))
	if container=$(docker run -d --label "$LABEL" --cap-add NET_ADMIN --device /dev/net/tun \
		-p "127.0.0.1:$port:443/tcp" "$IMAGE"); then
		break
	fi
	container=
	remove_containers
done
[ -n "$container" ] || fail "docker run failed on 5 ports" 1

# 6: the scenarios
sudo -v || fail "sudo -v failed before the scenarios (the kill step needs it)" 1
OCUI_IT_PORT=$port OCUI_IT_CONTAINER=$container OCUI_IT_KILL=$PWD/tests/it/kill-openconnect.sh \
	OCUI_IT_RUN_PROFILES=$profiles \
	cargo test "${IT[@]}" --test scenarios -- --test-threads=1 || exit 1
exit 0
