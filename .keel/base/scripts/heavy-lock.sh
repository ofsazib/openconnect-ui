#!/usr/bin/env bash
# One heavy test run at a time per clone and component, skipped while memory is free: parallel
# worktrees running full suites at once can exhaust the host's memory, so the others wait. Each
# component has its own lock, so one component's run never waits on another's.
#
# usage: scripts/heavy-lock.sh run --app <component> <label> -- <command…>
#
# <component> is a component name from .claude/project.json (read by scripts/lib/worktree.mjs;
# needs node). The targets that take the lock are a closed list in each component's standards doc.
# Host-side: git, node, ps, uname, sed, awk and coreutils (and macOS `memory_pressure`), no Docker.
#
# The lock is the directory `<physical git common dir>/<slug>-heavy-<component>.lock`, taken with
# an atomic directory create (`atomic_mkdir`: mkdir(2) through node, not the system `mkdir`). One lock per clone and component: its main checkout and every linked worktree
# share it; another clone on the same host has its own. The lock holds `holder`, one line
# `pid worktree label epoch` (this script's PID, `git rev-parse --show-toplevel`, the label,
# `date +%s` when taken), moved in whole from `holder.<pid>`.
#
# Memory skip: each pass of the wait loop, before `mkdir`, reads the host's free memory (free_pct
# below). A reading at or above HEAVY_LOCK_FREE_PCT (a whole number 0-100, default 30) runs the
# command without the lock (`memory free <n>% ≥ <threshold>%, running without the lock`): no lock
# directory, HEAVY_LOCK_HELD empty. Below it, or an unreadable reading → the lock path (wait, take,
# release). A waiter reads again after each sleep, so free memory while waiting ends the wait
# unlocked. HEAVY_LOCK_FREE_PCT=0 runs unlocked without reading; 100 always locks without reading
# (for runs that must never overlap).
# The reading (free_pct), a closed list:
#   HEAVY_LOCK_FREE_PCT_OVERRIDE  non-empty → its value (test hook)
#   uname -s = Darwin             `memory_pressure`'s `System-wide memory free percentage: <n>%`
#   uname -s = Linux              `MemAvailable * 100 / MemTotal` (floored) of /proc/meminfo, or
#                                 of HEAVY_LOCK_MEMINFO when set (test hook)
#   any other uname               none
# The result must be a whole number of 1-3 digits and at most 100, else it is unreadable.
#
# The command runs in the foreground and the lock (when taken) is released when it ends: its exit
# status is passed through; on SIGINT, SIGTERM or SIGHUP the script exits 130, 143 or 129. Bash
# runs a signal's trap only after the foreground command ends, so a signal to this script alone (not
# its process group) releases the lock when the command ends. Release removes the lock only while
# `holder` is still this run's own line, or missing. The command gets HEAVY_LOCK_HELD=<lock path>
# when the lock is held, HEAVY_LOCK_HELD= (empty) when it runs without it.
#
# Waiting: one deadline, now + HEAVY_LOCK_WAIT seconds (default 3600), computed once and checked
# before each sleep. Past it: `heavy-run lock deadline passed (held by …)` and exit 75; the command
# never ran (an agent reports this as `partial`, not a test failure). While waiting it prints
# `waiting for heavy-run lock held by <worktree> (<label>, <age>)` on the first pass and then once
# each HEAVY_LOCK_SAY seconds (default 60), and polls each HEAVY_LOCK_POLL seconds (default 2).
# All its own lines go to stderr, prefixed `heavy-lock: `.
#
# Holder states, a closed list (holder_state below):
#   live              the PID is running, not a zombie, and started no later than epoch + 2 s
#   dead              no such process; a zombie; or the PID's process started more than 2 s after
#                     the epoch (PID reused); or no holder file in a lock directory 10 s old or
#                     older (its taker died before writing it)
#   starting          no holder file, lock directory younger than 10 s
#   unreadable        anything else (a holder line that doesn't parse): never removed
# Where `ps -o stat= -o etime=` reports nothing for this shell itself, a parsed holder is always
# `live`: no lock is reclaimed there.
# A dead holder's lock is reclaimed (with a printed line) under a second mkdir guard,
# `<lock>.reclaim`, and only when `holder` still holds the line judged dead.
#
# Refused with exit 2 (nothing taken, nothing run, memory not read): a subcommand other than
# `run`; no `--app <component>` right after `run`; a component that .claude/project.json doesn't
# list; no `--`; no command; a label outside [A-Za-z0-9._:=+-]{1,64}; a HEAVY_LOCK_WAIT or
# HEAVY_LOCK_SAY that is not a whole number; a HEAVY_LOCK_POLL that is not a positive decimal; a
# HEAVY_LOCK_FREE_PCT that is not a whole number 0-100; a cwd outside git; no readable
# .claude/project.json.
#
# Known limits: work started outside the locked targets doesn't take the lock. The free % is a
# system-wide snapshot taken once per pass: two runs that both read free memory both run, and it
# does not see the Docker VM's memory limit. A holder killed with SIGKILL leaves its command
# running; the next waiter reclaims the lock anyway. Not reentrant: a command run under a held
# lock that calls this script again for the same component waits until its deadline, then exits 75.
set -u

GRACE=10
SLACK=2

say() { echo "heavy-lock: $*" >&2; }
refuse() {
	say "$1"
	exit 2
}
usage() { refuse "usage: heavy-lock.sh run --app <component> <label> -- <command…>${1:+ ($1)}"; }

is_whole() {
	local LC_ALL=C
	[[ "$1" =~ ^[0-9]{1,9}$ ]]
}
valid_app() {
	local LC_ALL=C
	[[ "$1" =~ ^[a-z0-9][a-z0-9_-]{0,31}$ ]]
}
valid_label() {
	local LC_ALL=C
	[[ "$1" =~ ^[A-Za-z0-9._:=+-]{1,64}$ ]]
}

[ "${1:-}" = run ] || usage "the only subcommand is run"
[ "${2:-}" = --app ] || usage "--app <component> must follow run"
APP=${3:-}
valid_app "$APP" || usage "--app takes a component name from .claude/project.json (got '$APP')"
[ $# -ge 4 ] || usage "no label"
label=$4
valid_label "$label" || usage "the label must match [A-Za-z0-9._:=+-]{1,64}"
[ "${5:-}" = -- ] || usage "no -- after the label"
shift 5
[ $# -ge 1 ] || usage "no command after --"

WAIT=${HEAVY_LOCK_WAIT:-3600}
SAY=${HEAVY_LOCK_SAY:-60}
POLL=${HEAVY_LOCK_POLL:-2}
FREE=${HEAVY_LOCK_FREE_PCT:-30}
is_whole "$WAIT" || refuse "HEAVY_LOCK_WAIT must be a whole number of seconds (got '$WAIT')"
is_whole "$SAY" || refuse "HEAVY_LOCK_SAY must be a whole number of seconds (got '$SAY')"
[[ "$POLL" =~ ^[0-9]{1,6}(\.[0-9]{1,3})?$ ]] && [[ ! "$POLL" =~ ^0+(\.0*)?$ ]] ||
	refuse "HEAVY_LOCK_POLL must be a positive number of seconds (got '$POLL')"
{ [[ "$FREE" =~ ^[0-9]{1,3}$ ]] && [ $((10#$FREE)) -le 100 ]; } ||
	refuse "HEAVY_LOCK_FREE_PCT must be a whole number 0-100 (got '$FREE')"
WAIT=$((10#$WAIT))
SAY=$((10#$SAY))
FREE=$((10#$FREE))

common=$(git rev-parse --git-common-dir 2>/dev/null) || refuse "not inside a git checkout"
common=$(cd "$common" && pwd -P) || refuse "the git common dir $common can't be entered"
worktree=$(git rev-parse --show-toplevel 2>/dev/null) || worktree=$(pwd -P)
# The slug and the component names, from this checkout's .claude/project.json.
command -v node >/dev/null 2>&1 || refuse "node is not on the PATH, so .claude/project.json can't be read"
apps=$(node "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)/lib/worktree.mjs" apps "$worktree") ||
	refuse "$worktree/.claude/project.json can't be read (above)"
SLUG="" known=0 listed=""
while IFS=$'\t' read -r kind value; do
	case "$kind" in
	slug) SLUG=$value ;;
	app)
		listed+="$value "
		[ "$value" != "$APP" ] || known=1
		;;
	esac
done <<<"$apps"
[ -n "$SLUG" ] || refuse "$worktree/.claude/project.json has no project slug"
[ "$known" = 1 ] || usage "--app takes a component name from .claude/project.json: ${listed}(got '$APP')"
LOCK="$common/$SLUG-heavy-$APP.lock"
GUARD="$LOCK.reclaim"

mtime() { stat -c %Y "$1" 2>/dev/null || stat -f %m "$1" 2>/dev/null; }

# Atomic create-or-fail of directory $1. Not the system `mkdir`: uutils coreutils' (the default on
# Ubuntu 26.04) lets two racing calls on one path both succeed. Node's mkdirSync is mkdir(2) itself.
atomic_mkdir() { node -e 'try { require("fs").mkdirSync(process.argv[1]); } catch { process.exit(1); }' "$1" 2>/dev/null; }

# "45s", "3m 5s" or "2h 10m".
age() {
	local s=$1
	[ "$s" -ge 0 ] 2>/dev/null || s=0
	if [ "$s" -ge 3600 ]; then echo "$((s / 3600))h $((s % 3600 / 60))m"
	elif [ "$s" -ge 60 ]; then echo "$((s / 60))m $((s % 60))s"
	else echo "${s}s"; fi
}

# `ps` fields for a PID: "<stat> <elapsed>", empty when there is no such process.
ps_info() { ps -o stat= -o etime= -p "$1" 2>/dev/null | head -n 1 | sed 's/^ *//'; }

# Seconds from ps's `[[dd-]hh:]mm:ss`; empty when it doesn't parse.
etime_seconds() {
	local e=$1 d=0 h=0 m s a b c
	case "$e" in *-*) d=${e%%-*} e=${e#*-} ;; esac
	IFS=: read -r a b c <<<"$e"
	if [ -n "${c:-}" ]; then h=$a m=$b s=$c; else m=${a:-} s=${b:-}; fi
	[[ "$d$h$m$s" =~ ^[0-9]+$ ]] || return 0
	echo $((10#$d * 86400 + 10#$h * 3600 + 10#$m * 60 + 10#$s))
}

# Parses a holder line into H_PID, H_WT, H_LABEL, H_EPOCH; fails when it doesn't parse.
parse_holder() {
	local line=$1 rest
	case "$line" in *$'\n'*) return 1 ;; esac
	H_PID=${line%% *}
	rest=${line#* }
	H_EPOCH=${rest##* }
	rest=${rest% *}
	H_LABEL=${rest##* }
	H_WT=${rest% *}
	[[ "$H_PID" =~ ^[0-9]{1,9}$ && "$H_EPOCH" =~ ^[0-9]{1,12}$ ]] || return 1
	[ "$H_WT" != "$rest" ] && [ -n "$H_WT" ] && [ -n "$H_LABEL" ]
}

# Is PID $1 a running process (not a zombie)? Used for the reclaim guard. Without a working
# `ps -o`, always yes.
pid_running() {
	local info
	[ "$PS_OK" = 1 ] || return 0
	info=$(ps_info "$1")
	[ -n "$info" ] && [ "${info:0:1}" != Z ]
}

# `ps` must report this shell's own stat and elapsed time; where it doesn't (a `ps` without
# `-o`, e.g. Git Bash's), no holder is ever judged dead: the waiter waits for the release or the
# deadline.
PS_OK=0
case "$(ps_info $$)" in [A-Za-z]*" "[0-9]*) PS_OK=1 ;; esac

# Sets STATE (live | dead | starting | unreadable), REASON, DESC and LINE for the current lock.
holder_state() {
	local now info stat secs started dir_t
	now=$(date +%s)
	LINE=$(cat "$LOCK/holder" 2>/dev/null) || LINE=""
	if [ -z "$LINE" ] && [ ! -f "$LOCK/holder" ]; then
		dir_t=$(mtime "$LOCK") || dir_t=""
		DESC="a lock with no holder file yet ($LOCK)"
		if [ -z "$dir_t" ]; then
			STATE=starting REASON="the lock was just released"
		elif [ $((now - dir_t)) -ge $GRACE ]; then
			STATE=dead REASON="no holder file after ${GRACE}s"
		else
			STATE=starting REASON=""
		fi
		return
	fi
	if ! parse_holder "$LINE"; then
		STATE=unreadable REASON=""
		DESC="an unreadable holder file $LOCK/holder (remove $LOCK by hand if no heavy run is going)"
		return
	fi
	DESC="$H_WT ($H_LABEL, $(age $((now - H_EPOCH))))"
	if [ "$PS_OK" != 1 ]; then
		STATE=live REASON=""
		DESC="$DESC (ps -o stat=,etime= doesn't work here: the holder can't be checked)"
		return
	fi
	info=$(ps_info "$H_PID")
	if [ -z "$info" ]; then
		STATE=dead REASON="pid $H_PID is not running"
		return
	fi
	stat=${info%% *}
	if [ "${stat:0:1}" = Z ]; then
		STATE=dead REASON="pid $H_PID is a zombie"
		return
	fi
	secs=$(etime_seconds "$(echo "${info#* }" | tr -d ' ')")
	if [ -n "$secs" ]; then
		started=$((now - secs))
		if [ "$started" -gt $((H_EPOCH + SLACK)) ]; then
			STATE=dead REASON="pid $H_PID was reused (its process started after the lock was taken)"
			return
		fi
	fi
	STATE=live REASON=""
}

# The host's free-memory percentage (the closed list in the header), or fail: unreadable.
free_pct() {
	local v
	if [ -n "${HEAVY_LOCK_FREE_PCT_OVERRIDE:-}" ]; then
		v=$HEAVY_LOCK_FREE_PCT_OVERRIDE
	else
		case "$(uname -s 2>/dev/null)" in
		Darwin) v=$(memory_pressure 2>/dev/null | sed -n 's/^System-wide memory free percentage: \([0-9]*\)%$/\1/p' | head -n 1) ;;
		Linux) v=$(awk '/^MemTotal:/ { t = $2 } /^MemAvailable:/ { a = $2; seen = 1 }
			END { if (seen && t > 0) printf "%d", int(a * 100 / t) }' "${HEAVY_LOCK_MEMINFO:-/proc/meminfo}" 2>/dev/null) ;;
		*) v="" ;;
		esac
	fi
	[[ "$v" =~ ^[0-9]{1,3}$ ]] && [ $((10#$v)) -le 100 ] || return 1
	echo $((10#$v))
}

# Succeeds (SKIP_LINE set) when this run goes without the lock; fails (take the lock) otherwise:
# below the threshold, unreadable, or HEAVY_LOCK_FREE_PCT=100.
may_skip() {
	local n
	if [ "$FREE" = 0 ]; then
		SKIP_LINE="HEAVY_LOCK_FREE_PCT=0, running without the lock"
		return 0
	fi
	[ "$FREE" != 100 ] || return 1
	n=$(free_pct) || return 1
	[ "$n" -ge "$FREE" ] || return 1
	SKIP_LINE="memory free ${n}% ≥ ${FREE}%, running without the lock"
}

IN_GUARD=0
OWNED=0
MINE=""

leave_guard() {
	if [ "$IN_GUARD" = 1 ]; then
		rm -rf "$GUARD"
		IN_GUARD=0
	fi
}

release() {
	local cur
	leave_guard
	if [ "$OWNED" = 1 ]; then
		cur=$(cat "$LOCK/holder" 2>/dev/null) || cur=""
		if [ "$cur" = "$MINE" ] || { [ -z "$cur" ] && [ ! -e "$LOCK/holder" ]; }; then
			rm -rf "$LOCK"
		fi
		OWNED=0
	fi
}

on_signal() {
	release
	exit "$1"
}

trap release EXIT
trap 'on_signal 130' INT
trap 'on_signal 143' TERM
trap 'on_signal 129' HUP

# Removes the lock judged dead ($LINE, $REASON), under the reclaim guard. Succeeds only when it
# removed it; otherwise (another waiter holds the guard, or the holder changed) the caller goes
# on to the deadline check and the sleep.
reclaim() {
	local seen=$LINE why=$REASON who=$DESC gp gt
	if ! atomic_mkdir "$GUARD"; then
		gp=$(cat "$GUARD/pid" 2>/dev/null) || gp=""
		if [[ "$gp" =~ ^[0-9]+$ ]]; then
			# Re-read before removing: the reclaimer read above may have left and another taken a
			# fresh guard meanwhile; removing that one would let two reclaimers in at once.
			if ! pid_running "$gp" && [ "$(cat "$GUARD/pid" 2>/dev/null)" = "$gp" ]; then rm -rf "$GUARD"; fi
		else
			gt=$(mtime "$GUARD") || gt=""
			if [ -n "$gt" ] && [ $(($(date +%s) - gt)) -ge $GRACE ]; then rm -rf "$GUARD"; fi
		fi
		return 1
	fi
	IN_GUARD=1
	echo $$ >"$GUARD/pid"
	holder_state
	if [ "$STATE" = dead ] && [ "$LINE" = "$seen" ]; then
		rm -rf "$LOCK"
		say "reclaimed the heavy-run lock from $who: $why"
		leave_guard
		return 0
	fi
	leave_guard
	return 1
}

deadline=$(($(date +%s) + WAIT))
said=""
while :; do
	if may_skip; then
		say "$SKIP_LINE"
		break
	fi
	if atomic_mkdir "$LOCK"; then
		OWNED=1
		MINE="$$ $worktree $label $(date +%s)"
		printf '%s\n' "$MINE" >"$LOCK/holder.$$" && mv -f "$LOCK/holder.$$" "$LOCK/holder" ||
			{ say "can't write $LOCK/holder"; exit 2; }
		break
	fi
	holder_state
	if [ "$STATE" = dead ]; then
		reclaim && continue
		holder_state
	fi
	now=$(date +%s)
	if [ "$now" -ge "$deadline" ]; then
		say "heavy-run lock deadline passed (held by $DESC); waited ${WAIT}s (HEAVY_LOCK_WAIT); '$label' did not run"
		exit 75
	fi
	if [ -z "$said" ] || [ $((now - said)) -ge "$SAY" ]; then
		say "waiting for heavy-run lock held by $DESC"
		said=$now
	fi
	sleep "$POLL"
done

if [ "$OWNED" = 1 ]; then export HEAVY_LOCK_HELD="$LOCK"; else export HEAVY_LOCK_HELD=""; fi
"$@"
status=$?
release
exit "$status"
