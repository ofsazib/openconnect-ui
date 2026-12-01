#!/usr/bin/env bash
# `make perf`: the idle budget of the Agent (NFR-PERF-001). Launches the Agent (no Tunnel, no
# window), waits PERF_SETTLE_SECS (default 30; no sample is taken then), then samples
# `ps -o rss=,%cpu=` once a second PERF_WINDOW_SECS times (default 60), prints a report and lets
# the Agent quit through Quit (`--perf-quit-after-secs`, settle + window + 5).
# Whether the Agent is still running comes only from `wait` on it, with a timer (`/bin/sleep`, then
# USR1) ending each wait: the settle, and the second after each sample. An exit seen there, or seen
# later but before Quit is due (`SECONDS - launch < quit-after - 1`, or a lost status 127), is
# "the agent exited during the measurement" (exit 2), whether or not bash has reaped the Agent yet.
# Known limit: the early check reads SECONDS when `wait` returns, so an exit at the window's last
# instant reads as Quit if the script itself then runs 4 s or more late.
#
# usage: bash scripts/app-perf.sh --session-check
#        bash scripts/app-perf.sh <agent binary> [agent args...]
# Budget: peak RSS < 30 MB (30720 KiB) and mean CPU <= 0.5 % (integer hundredths, no rounding).
# PERF_SETTLE_SECS / PERF_WINDOW_SECS: whole numbers 1..600, for tests; `make perf` clears both.
# A logged-in GUI session is needed: `launchctl managername` must print exactly `Aqua`.
# Exit: 0 within the budget; 1 over it; 2 usage or setup error (no GUI session, a bad setting,
# the agent missing, exiting before Quit was due, not quitting, quitting with a non-zero
# status, or ps output other than one line of two numbers).
set -uo pipefail

die() {
	echo "perf: $1" >&2
	exit 2
}
usage() { die "usage: bash scripts/app-perf.sh --session-check | <agent binary> [agent args...]"; }

[ $# -ge 1 ] || usage
[ "$1" != --session-check ] || [ $# -eq 1 ] || usage

# A whole number 1..600, or the default when unset.
knob() {
	local name=$1 default=$2 value
	if [ -z "${!name+set}" ]; then
		echo "$default"
		return
	fi
	value=${!name}
	if ! [[ $value =~ ^[0-9]{1,3}$ ]] || [ "$((10#$value))" -lt 1 ] || [ "$((10#$value))" -gt 600 ]; then
		die "$name=$value is not a whole number 1..600"
	fi
	echo "$((10#$value))"
}
settle=$(knob PERF_SETTLE_SECS 30) || exit 2
window=$(knob PERF_WINDOW_SECS 60) || exit 2

session=$(LC_ALL=C launchctl managername 2>/dev/null) || session="(launchctl failed)"
[ "$session" = Aqua ] || die "needs a logged-in GUI session (launchctl managername: '$session')"
[ "$1" != --session-check ] || exit 0

agent=$1
shift
[ -f "$agent" ] && [ -x "$agent" ] || die "$agent is not an executable"

quit_after=$((settle + window + 5))
"$agent" "$@" --perf-quit-after-secs "$quit_after" >/dev/null &
pid=$!
launched=$SECONDS
exited=0 timer=""
cleanup() {
	[ -z "$timer" ] || kill -TERM "$timer" 2>/dev/null
	[ "$exited" -eq 1 ] || kill -TERM "$pid" 2>/dev/null
}
trap cleanup EXIT
trap 'exit 2' INT TERM
usr1=$((128 + $(kill -l USR1)))
tick=0
trap 'tick=1' USR1

# Waits up to $1 seconds for the Agent. Returns 0 when it exited (status in $status), 1 when the
# timer ended the wait. Only `wait` decides: it reaps a zombie Agent and gives back the saved status
# of one bash already reaped; "running" needs both the timer's USR1 and wait's 128 + USR1.
wait_agent() {
	local rc
	tick=0
	(
		trap 'kill "$s" 2>/dev/null; exit 0' TERM
		/bin/sleep "$1" &
		s=$!
		wait "$s" && kill -USR1 $$
	) </dev/null >/dev/null 2>&1 &
	timer=$!
	wait "$pid"
	rc=$?
	kill -TERM "$timer" 2>/dev/null
	wait "$timer" 2>/dev/null
	timer=""
	if [ "$tick" -eq 1 ] && [ "$rc" -eq "$usr1" ]; then
		return 1
	fi
	status=$rc
	exited=1
	return 0
}

! wait_agent "$settle" || die "the agent exited during the measurement"

peak=0 rss_sum=0 cpu_sum=0 cpu_max=0
for ((i = 0; i < window; i++)); do
	line=$(LC_ALL=C ps -o rss=,%cpu= -p "$pid" 2>/dev/null)
	# The output as $(...) keeps it (trailing newlines and NUL bytes dropped by bash) may hold only
	# the characters 0-9, '.' and ' '; any other character (a second line, a tab, a CR, a sign) is
	# refused here, so the two-field split below sees all of it.
	case $line in
	*[!0123456789.\ ]*) die "cannot read ps output '$line'" ;;
	esac
	read -r -a fields <<<"$line"
	if [ "${#fields[@]}" -ne 2 ] || ! [[ ${fields[0]} =~ ^[0-9]{1,9}$ ]] ||
		! [[ ${fields[1]} =~ ^([0-9]{1,4})(\.([0-9]{1,2}))?$ ]]; then
		die "cannot read ps output '$line'"
	fi
	rss=$((10#${fields[0]}))
	frac=${BASH_REMATCH[3]:-0}
	[ "${#frac}" -eq 2 ] || frac="${frac}0"
	cpu=$((10#${BASH_REMATCH[1]} * 100 + 10#$frac))
	[ "$rss" -le "$peak" ] || peak=$rss
	[ "$cpu" -le "$cpu_max" ] || cpu_max=$cpu
	rss_sum=$((rss_sum + rss))
	cpu_sum=$((cpu_sum + cpu))
	! wait_agent 1 || die "the agent exited during the measurement"
done

mb() { awk -v k="$1" 'BEGIN { printf "%.1f", k / 1024 }'; }
pct() { awk -v h="$1" 'BEGIN { printf "%.2f", h / 100 }'; }
echo "perf: idle Agent, $window samples after a $settle s settle"
echo "perf: RSS peak $(mb "$peak") MB, mean $(mb "$((rss_sum / window))") MB (budget: peak < 30 MB)"
echo "perf: CPU mean $(awk -v s="$cpu_sum" -v n="$window" 'BEGIN { printf "%.2f", s / n / 100 }') %, max $(pct "$cpu_max") % (budget: mean <= 0.5 %)"
over=()
[ "$peak" -lt 30720 ] || over+=(RSS)
[ "$cpu_sum" -le $((50 * window)) ] || over+=(CPU)
case ${#over[@]} in
0) echo "perf: PASS" ;;
1) echo "perf: FAIL (${over[0]} over budget)" ;;
*) echo "perf: FAIL (RSS and CPU over budget)" ;;
esac

deadline=$((launched + quit_after + 30))
remaining=$((deadline - SECONDS))
if [ "$remaining" -le 0 ] || ! wait_agent "$remaining"; then
	kill -TERM "$pid" 2>/dev/null
	wait "$pid" 2>/dev/null
	exited=1
	die "the agent did not quit through Quit"
fi
# Quit cannot come before quit_after seconds; SECONDS counts whole seconds, so a real Quit reads at
# least quit_after - 1. An earlier exit, or a status bash lost (127), happened in the measurement.
if [ "$status" -eq 127 ] || [ $((SECONDS - launched)) -lt $((quit_after - 1)) ]; then
	die "the agent exited during the measurement"
fi
[ "$status" -eq 0 ] || die "the agent exited with status $status"
[ ${#over[@]} -eq 0 ] || exit 1
exit 0
