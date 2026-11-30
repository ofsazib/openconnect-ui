#!/usr/bin/env bash
# `make helper-install` / `make helper-uninstall`: installs the Helper as a root LaunchDaemon on a
# development Mac (run under sudo), or removes it. `make` builds the Helper first, as the invoking
# user; this script never builds.
#
# usage: helper-install.sh install   --bundle-id <id> --helper-bin <absolute file> [--prefix <dir>] [--dry-run] [--test-version-wait <5..120>]
#        helper-install.sh uninstall --bundle-id <id> [--prefix <dir>] [--dry-run]
#
# Paths (one function, paths(), of the validated --prefix and --bundle-id):
#   <prefix>/Library/PrivilegedHelperTools/<id>.helper        the Helper, root:wheel 0755
#   <prefix>/Library/PrivilegedHelperTools/<id>.openconnect   Homebrew's openconnect (copy), root:wheel 0755
#   <prefix>/Library/PrivilegedHelperTools/<id>.vpnc-script   Homebrew's vpnc-script (copy), root:wheel 0755
#   <prefix>/Library/PrivilegedHelperTools/<id>.vpnc-wrapper  packaging/vpnc-wrapper.sh (copy, task 025), root:wheel 0755
#   <prefix>/Library/LaunchDaemons/<id>.helper.plist          the job, root:wheel 0644
#   <prefix>/Library/Logs/<id>/helper.log                     the job's stdout and stderr (dir 0755)
#   <prefix>/var/run/<id>/                                    a 030-era socket directory: install and uninstall remove it (remove_sock_dir's closed list; task 030.02)
#   <prefix>/Library/Application Support/<id>/killswitch.toml the kill switch's state file (task 032; the Helper writes it, dir 0700)
# Uninstall, after the job is booted out (task 032): <prefix>/sbin/pfctl -a com.apple/250.<id> -F rules
# (skipped with a warning when that pfctl is missing); <prefix>/sbin/pfctl -X <token> only when the
# state file holds exactly one `token = "<1-20 digits>"` line and one `boot_id = "<uuid>"` line
# whose uuid equals `<prefix>/usr/sbin/sysctl -n kern.bootsessionuuid`, both lower-cased and each
# a well-formed 8-4-4-4-12 hex UUID (else `stale_token` on stderr, nothing released); then the state file is removed, and its directory when empty.
# ACLs: every extended ACL entry (an inherited one too) is removed with `chmod -N` from each file
# install writes (the Helper, the openconnect and vpnc-script copies, the vpnc-wrapper, the plist:
# on the .new file, before the move) and from
# the directories it sets the mode of (the log dir, and a missing PrivilegedHelperTools,
# LaunchDaemons or Logs dir it creates; not the dirs `mkdir -p` makes above those, which exist on
# macOS). A parent directory that already exists is left as it is; the Helper's verify() refuses
# a pinned copy whose parent carries an ACL.
# The job label is <id>.helper; its ProgramArguments are exactly the Helper path, --allowed-uid
# and the installing user's uid (SUDO_UID under sudo; the caller's own uid when not root); its
# MachServices holds exactly <id>.helper → true, the Helper's XPC Mach service (task 030.01).
#
# openconnect source (install): `command -v openconnect` must print exactly
# <prefix>/opt/homebrew/bin/openconnect or <prefix>/usr/local/bin/openconnect (no other PATH hit
# is used; <prefix> is empty without --prefix); its realpath must be a regular executable file
# under <brew>/Cellar/openconnect/, and <brew>/etc/vpnc/vpnc-script's realpath a regular file under
# <brew>/. Both are copied into a private temp dir; the copy runs `--version` there (empty
# environment plus PATH=/usr/bin:/bin, 5 s limit or --test-version-wait's) and must exit 0 with the first line
# `OpenConnect version v9.N` (N = 1-4 digits, then the end of the line or a non-digit; the line
# must end within the first 4096 bytes unless the whole output is at most 4096 bytes). The
# installed copies are those checked bytes.
#
# vpnc-wrapper source (install, task 025): vpnc-wrapper.sh in this script's own directory
# (packaging/); it must be a regular file and not a symlink. It is copied into the same private
# temp dir and installed from there.
#
# --prefix <dir>  installs under <dir> instead of / (tests; with a stub launchctl on PATH).
# --dry-run       prints each changing command as "+ <command>" and runs none of them; the
#                 read-only `launchctl print` still runs.
# --test-version-wait <s> install, tests only: the --version limit in seconds, 5..120 (no leading zero), instead of 5; refused without --prefix.
#
# Exit: 0 done; 2 refused input (checked before any change or launchctl call: unknown option or
# subcommand, a repeated or missing option, a bad --bundle-id, --prefix, --helper-bin or --test-version-wait, --test-version-wait without --prefix, a run as
# root without a valid SUDO_UID (install), a run as another user without --prefix or --dry-run;
# install: openconnect not on PATH, not one of the two Homebrew paths, not resolving to a regular
# executable under <brew>/Cellar/openconnect/, a --version that fails, takes over the limit or isn't
# v9.x, a vpnc-script missing or not a regular file under <brew>/, a vpnc-wrapper.sh beside this
# script that is missing, a symlink or not a regular file; under --dry-run too);
# 1 a failed step (a path in the way, bootout or bootstrap failure, uninstall leaving a path).
# chown runs only when the effective uid (`id -u`) is 0.
set -euo pipefail
umask 022

refuse() {
	echo "helper-install: $*" >&2
	exit 2
}

fail() {
	echo "helper-install: $*" >&2
	exit 1
}

# An absolute path: not "/", no trailing "/", every component non-empty and not "." or "..",
# only A-Z a-z 0-9 . _ - and "/", at most 900 bytes.
valid_abs_path() {
	local p=$1 part
	[[ $p == /* ]] || return 1
	[ "$p" != / ] || return 1
	[[ $p != */ ]] || return 1
	[ "${#p}" -le 900 ] || return 1
	[[ $p =~ ^[A-Za-z0-9._/-]+$ ]] || return 1
	local -a parts
	IFS=/ read -r -a parts <<<"${p#/}"
	for part in "${parts[@]}"; do
		case $part in "" | . | ..) return 1 ;; esac
	done
	return 0
}

# A reverse-DNS id: at least two dot-separated components, each [a-z0-9][a-z0-9-]*; ≤ 200 bytes.
valid_bundle_id() {
	local id=$1
	[ "${#id}" -le 200 ] || return 1
	[[ $id =~ ^[a-z0-9][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)+$ ]]
}

# A uid the Helper can be given: 1..4294967294 in decimal, no leading zero (0 is root and
# 4294967295 is (uid_t)-1, which chown ignores).
valid_uid() {
	local u=$1
	[[ $u =~ ^[1-9][0-9]{0,9}$ ]] || return 1
	[ "$u" -le 4294967294 ]
}

[ $# -ge 1 ] || refuse "missing subcommand: install or uninstall"
CMD=$1
shift
case $CMD in
install | uninstall) ;;
*) refuse "unknown subcommand: $CMD (install or uninstall)" ;;
esac

BUNDLE_ID=
HELPER_BIN=
PREFIX=
HAVE_ID=0
HAVE_BIN=0
HAVE_PREFIX=0
HAVE_WAIT=0
VERSION_WAIT=5
DRY=0
while [ $# -gt 0 ]; do
	opt=$1
	case $opt in
	--bundle-id | --prefix | --helper-bin)
		if [ "$opt" = --helper-bin ] && [ "$CMD" != install ]; then
			refuse "unknown option for $CMD: $opt"
		fi
		[ $# -ge 2 ] || refuse "missing value for $opt"
		case $opt in
		--bundle-id)
			[ $HAVE_ID = 0 ] || refuse "repeated option: $opt"
			BUNDLE_ID=$2
			HAVE_ID=1
			;;
		--prefix)
			[ $HAVE_PREFIX = 0 ] || refuse "repeated option: $opt"
			PREFIX=$2
			HAVE_PREFIX=1
			;;
		--helper-bin)
			[ $HAVE_BIN = 0 ] || refuse "repeated option: $opt"
			HELPER_BIN=$2
			HAVE_BIN=1
			;;
		esac
		shift 2
		;;
	--test-version-wait)
		[ "$CMD" = install ] || refuse "unknown option for $CMD: $opt"
		[ $# -ge 2 ] || refuse "missing value for $opt"
		[ $HAVE_WAIT = 0 ] || refuse "repeated option: $opt"
		[[ $2 =~ ^[1-9][0-9]{0,2}$ ]] && [ "$2" -ge 5 ] && [ "$2" -le 120 ] ||
			refuse "invalid --test-version-wait: $2 (5..120 seconds)"
		VERSION_WAIT=$2
		HAVE_WAIT=1
		shift 2
		;;
	--dry-run)
		[ $DRY = 0 ] || refuse "repeated option: $opt"
		DRY=1
		shift
		;;
	*) refuse "unknown option: $opt" ;;
	esac
done

[ $HAVE_ID = 1 ] || refuse "missing option: --bundle-id"
valid_bundle_id "$BUNDLE_ID" || refuse "invalid --bundle-id: $BUNDLE_ID"
if [ $HAVE_PREFIX = 1 ]; then
	valid_abs_path "$PREFIX" || refuse "invalid --prefix: $PREFIX (absolute, not /, no . or .. components, A-Z a-z 0-9 . _ -)"
	if [ -L "$PREFIX" ] || [ ! -d "$PREFIX" ]; then
		refuse "invalid --prefix: $PREFIX is not an existing directory (or is a symlink)"
	fi
fi
if [ $HAVE_WAIT = 1 ] && [ $HAVE_PREFIX = 0 ]; then
	refuse "--test-version-wait needs --prefix (tests only)"
fi
if [ "$CMD" = install ]; then
	[ $HAVE_BIN = 1 ] || refuse "missing option: --helper-bin"
	valid_abs_path "$HELPER_BIN" || refuse "invalid --helper-bin: $HELPER_BIN (absolute, no . or .. components, A-Z a-z 0-9 . _ -)"
	if [ -L "$HELPER_BIN" ] || [ ! -f "$HELPER_BIN" ] || [ ! -x "$HELPER_BIN" ]; then
		refuse "invalid --helper-bin: $HELPER_BIN is not an executable regular file (or is a symlink)"
	fi
fi

EUID_NOW=$(id -u)
[[ $EUID_NOW =~ ^[0-9]+$ ]] || refuse "cannot read the effective uid"
IS_ROOT=0
[ "$EUID_NOW" != 0 ] || IS_ROOT=1
if [ $IS_ROOT = 1 ]; then
	if [ "$CMD" = install ]; then
		[ -n "${SUDO_UID+set}" ] || refuse "run as root without SUDO_UID: cannot tell whose uid to allow (use sudo, or make helper-install)"
		valid_uid "$SUDO_UID" || refuse "invalid SUDO_UID: $SUDO_UID (1..4294967294)"
		ALLOWED_UID=$SUDO_UID
	fi
else
	if [ $HAVE_PREFIX = 0 ] && [ $DRY = 0 ]; then
		refuse "run it with sudo (make helper-install / make helper-uninstall), or pass --prefix or --dry-run"
	fi
	ALLOWED_UID=$EUID_NOW
fi

paths() {
	LABEL=$BUNDLE_ID.helper
	HELPER_DIR=$PREFIX/Library/PrivilegedHelperTools
	DAEMON_DIR=$PREFIX/Library/LaunchDaemons
	LOGS_DIR=$PREFIX/Library/Logs
	BIN=$HELPER_DIR/$BUNDLE_ID.helper
	PLIST=$DAEMON_DIR/$BUNDLE_ID.helper.plist
	LOG_DIR=$LOGS_DIR/$BUNDLE_ID
	LOG=$LOG_DIR/helper.log
	SOCK_DIR=$PREFIX/var/run/$BUNDLE_ID
	OC_BIN=$HELPER_DIR/$BUNDLE_ID.openconnect
	OC_SCRIPT=$HELPER_DIR/$BUNDLE_ID.vpnc-script
	OC_WRAPPER=$HELPER_DIR/$BUNDLE_ID.vpnc-wrapper
	KS_DIR="$PREFIX/Library/Application Support/$BUNDLE_ID"
	KS_STATE=$KS_DIR/killswitch.toml
	PFCTL=$PREFIX/sbin/pfctl
	SYSCTL=$PREFIX/usr/sbin/sysctl
}
paths

# Runs a changing command, or prints it under --dry-run.
run() {
	if [ $DRY = 1 ]; then
		printf '+'
		printf ' %q' "$@"
		printf '\n'
	else
		"$@"
	fi
}

own_root_wheel() {
	if [ $IS_ROOT = 1 ]; then
		run chown root:wheel "$@"
	fi
}

# A parent directory: an existing real directory is left as is; absent → created 0755 root:wheel.
ensure_dir() {
	local d=$1
	if [ -L "$d" ] || { [ -e "$d" ] && [ ! -d "$d" ]; }; then
		fail "$d is not a directory (or is a symlink); nothing changed there"
	fi
	if [ ! -d "$d" ]; then
		run mkdir -p "$d"
		run chmod -N "$d"
		run chmod 0755 "$d"
		own_root_wheel "$d"
	fi
}

# A temp path next to a destination: refused when a real directory, else removed.
clear_tmp() {
	local p=$1
	if [ -d "$p" ] && [ ! -L "$p" ]; then
		fail "$p is a directory; left in place"
	fi
	run rm -f "$p"
}

# Moves src onto dest: a symlink at dest is unlinked first (never followed); a directory at dest
# is refused (src removed).
replace() {
	local src=$1 dest=$2
	if [ -L "$dest" ]; then
		run rm -f "$dest"
	elif [ -d "$dest" ]; then
		run rm -f "$src"
		fail "$dest is a directory; left in place"
	fi
	run mv -f "$src" "$dest"
}

# A staged openconnect, vpnc-script or vpnc-wrapper onto its pinned path: root:wheel 0755, no ACL
# entry.
install_pinned() {
	local src=$1 dest=$2
	clear_tmp "$dest.new"
	run cp "$src" "$dest.new"
	run chmod -N "$dest.new"
	run chmod 0755 "$dest.new"
	own_root_wheel "$dest.new"
	replace "$dest.new" "$dest"
}

is_loaded() {
	launchctl print "system/$LABEL" >/dev/null 2>&1
}

# Boots the job out when it is loaded and waits (20 × 0.25 s) until launchd no longer lists it.
unload() {
	is_loaded || return 0
	run launchctl bootout "system/$LABEL" || fail "launchctl bootout system/$LABEL failed"
	[ $DRY = 0 ] || return 0
	local i
	for i in $(seq 1 20); do
		is_loaded || return 0
		sleep 0.25
	done
	fail "job $LABEL is still loaded after bootout"
}

do_install() {
	ensure_dir "$HELPER_DIR"
	ensure_dir "$DAEMON_DIR"
	ensure_dir "$LOGS_DIR"
	if [ -L "$LOG_DIR" ] || { [ -e "$LOG_DIR" ] && [ ! -d "$LOG_DIR" ]; }; then
		fail "$LOG_DIR is not a directory (or is a symlink); nothing changed there"
	fi
	[ -d "$LOG_DIR" ] || run mkdir "$LOG_DIR"
	run chmod -N "$LOG_DIR"
	run chmod 0755 "$LOG_DIR"
	own_root_wheel "$LOG_DIR"

	unload
	# Task 030.02: the Helper has no socket; a 030-era install left /var/run/<id>/ (its old
	# Helper is booted out above). A shape remove_sock_dir leaves is reported and install goes on.
	remove_sock_dir

	install_pinned "$STAGE/openconnect" "$OC_BIN"
	install_pinned "$STAGE/vpnc-script" "$OC_SCRIPT"
	install_pinned "$STAGE/vpnc-wrapper" "$OC_WRAPPER"

	clear_tmp "$BIN.new"
	run cp "$HELPER_BIN" "$BIN.new"
	run chmod -N "$BIN.new"
	run chmod 0755 "$BIN.new"
	own_root_wheel "$BIN.new"
	replace "$BIN.new" "$BIN"

	local new=$PLIST.new
	clear_tmp "$new"
	run plutil -create xml1 "$new"
	run plutil -insert Label -string "$LABEL" "$new"
	run plutil -insert ProgramArguments -array "$new"
	run plutil -insert ProgramArguments -string "$BIN" -append "$new"
	run plutil -insert ProgramArguments -string --allowed-uid -append "$new"
	run plutil -insert ProgramArguments -string "$ALLOWED_UID" -append "$new"
	run plutil -insert MachServices -json "{\"$LABEL\":true}" "$new"
	run plutil -insert RunAtLoad -bool true "$new"
	run plutil -insert KeepAlive -bool true "$new"
	run plutil -insert StandardOutPath -string "$LOG" "$new"
	run plutil -insert StandardErrorPath -string "$LOG" "$new"
	if [ $DRY = 1 ]; then
		run plutil -lint "$new"
	elif ! plutil -lint "$new" >/dev/null; then
		rm -f "$new"
		fail "the plist failed plutil -lint"
	fi
	run chmod -N "$new"
	run chmod 0644 "$new"
	own_root_wheel "$new"
	replace "$new" "$PLIST"

	run launchctl bootstrap system "$PLIST" || fail "launchctl bootstrap failed; the files are installed, rerun to retry"
	echo "helper-install: installed $LABEL (allowed uid $ALLOWED_UID)"
}

LEFT=0

# BIN, OC_BIN, OC_SCRIPT, OC_WRAPPER or PLIST: a file or symlink is unlinked (a symlink's target is untouched); anything else is
# left in place.
remove_file() {
	local p=$1
	if [ -L "$p" ] || [ -f "$p" ]; then
		run rm -f "$p"
	elif [ -e "$p" ]; then
		echo "helper-install: left in place: $p is not a file" >&2
		LEFT=1
	fi
}

# SOCK_DIR (a 030-era socket directory; install and uninstall): a symlink is unlinked; a
# directory holding at most helper.sock (a socket, file or symlink) loses that entry and is
# removed; anything else is left in place with a "left in place:" line (uninstall then exits 1,
# install goes on).
remove_sock_dir() {
	local d=$SOCK_DIR sock=$SOCK_DIR/helper.sock entry
	local -a entries
	if [ -L "$d" ]; then
		run rm -f "$d"
	elif [ -d "$d" ]; then
		shopt -s nullglob dotglob
		entries=("$d"/*)
		shopt -u nullglob dotglob
		for entry in ${entries[@]+"${entries[@]}"}; do
			if [ "$entry" != "$sock" ]; then
				echo "helper-install: left in place: $d holds more than helper.sock" >&2
				LEFT=1
				return 0
			fi
		done
		if [ -L "$sock" ] || [ -S "$sock" ] || [ -f "$sock" ]; then
			run rm -f "$sock"
		elif [ -e "$sock" ]; then
			echo "helper-install: left in place: $sock is not a socket or file" >&2
			LEFT=1
			return 0
		fi
		run rmdir "$d"
	elif [ -e "$d" ]; then
		echo "helper-install: left in place: $d is not a directory" >&2
		LEFT=1
	fi
}

# A boot id in the one form the Helper's `BootId::parse` stores: 8-4-4-4-12 hex digits (either case
# accepted) printed lower-case; empty for every other text. Both sides of the uninstall's boot
# comparison (the state file's `boot_id` and macOS's upper-case `kern.bootsessionuuid`) go through it.
canon_boot_id() {
	local hex='[0-9a-fA-F]'
	if [[ $1 =~ ^$hex{8}-$hex{4}-$hex{4}-$hex{4}-$hex{12}$ ]]; then
		printf '%s' "$1" | tr 'A-F' 'a-f'
	fi
}

# The kill switch (task 032), run only after unload (the Helper has exited, so it can't load the
# anchor again): flush the anchor, release a token taken in this boot, delete the state file and
# its directory when empty.
release_kill_switch() {
	local anchor="com.apple/250.$BUNDLE_ID" token="" boot="" tokens=0 boots=0 line now entry
	local -a entries
	if [ -x "$PFCTL" ]; then
		run "$PFCTL" -a "$anchor" -F rules || { echo "helper-install: pfctl -F rules failed" >&2; LEFT=1; }
	else
		echo "helper-install: $PFCTL missing; the pf anchor was not flushed" >&2
	fi
	if [ -f "$KS_STATE" ] && [ ! -L "$KS_STATE" ]; then
		while IFS= read -r line || [ -n "$line" ]; do
			if [[ $line =~ ^token\ =\ \"([0-9]{1,20})\"$ ]]; then
				token=${BASH_REMATCH[1]}
				tokens=$((tokens + 1))
			elif [[ $line =~ ^boot_id\ =\ \"(.*)\"$ ]]; then
				boot=$(canon_boot_id "${BASH_REMATCH[1]}")
				boots=$((boots + 1))
			fi
		done <"$KS_STATE"
		now=""
		if [ -x "$SYSCTL" ]; then
			now=$(canon_boot_id "$("$SYSCTL" -n kern.bootsessionuuid 2>/dev/null || true)")
		fi
		if [ $tokens = 1 ] && [ $boots = 1 ] && [ -n "$now" ] && [ "$now" = "$boot" ]; then
			run "$PFCTL" -X "$token" || echo "helper-install: pfctl -X failed" >&2
		else
			echo "helper-install: stale_token: the kill switch's pf token is not from this boot; not released" >&2
		fi
	fi
	remove_file "$KS_STATE"
	if [ -d "$KS_DIR" ] && [ ! -L "$KS_DIR" ]; then
		shopt -s nullglob dotglob
		entries=("$KS_DIR"/*)
		shopt -u nullglob dotglob
		if [ ${#entries[@]} = 0 ] || { [ $DRY = 1 ] && [ ${#entries[@]} = 1 ] && [ "${entries[0]}" = "$KS_STATE" ]; }; then
			run rmdir "$KS_DIR"
		fi
	fi
}

do_uninstall() {
	unload
	release_kill_switch
	remove_file "$BIN"
	remove_file "$OC_BIN"
	remove_file "$OC_SCRIPT"
	remove_file "$OC_WRAPPER"
	remove_file "$PLIST"
	remove_sock_dir
	[ $LEFT = 0 ] || exit 1
	echo "helper-install: uninstalled $LABEL"
}

STAGE=
cleanup_stage() {
	if [ -n "$STAGE" ]; then
		/bin/rm -rf "$STAGE"
	fi
}
trap cleanup_stage EXIT

# The first line of a --version output file passes the v9 rule (ocui_core::openconnect::version):
# within the first 4096 bytes, or the whole output when it is at most 4096 bytes.
version_ok() {
	local out=$1 size line re='^OpenConnect version v9\.[0-9]{1,4}([^0-9].*)?$'
	size=$(/usr/bin/wc -c <"$out")
	size=${size//[[:space:]]/}
	if ! line=$(/usr/bin/head -c 4096 "$out" | {
		IFS= read -r l
		rc=$?
		printf '%s' "$l"
		exit $rc
	}); then
		[ "$size" -le 4096 ] || return 1
	fi
	[[ $line =~ $re ]]
}

# Finds Homebrew's openconnect and vpnc-script (closed list above) and this checkout's
# vpnc-wrapper.sh, stages them in $STAGE and
# checks the staged openconnect's --version. Every refusal exits 2 before any change.
stage_openconnect() {
	local hit brew brew_real real script_src script_real pid i status
	hit=$(command -v openconnect || true)
	[ -n "$hit" ] || refuse "openconnect not found on PATH (brew install openconnect)"
	case $hit in
	"$PREFIX/opt/homebrew/bin/openconnect") brew=$PREFIX/opt/homebrew ;;
	"$PREFIX/usr/local/bin/openconnect") brew=$PREFIX/usr/local ;;
	*) refuse "openconnect at $hit is not a Homebrew install (/opt/homebrew or /usr/local)" ;;
	esac
	local not_cellar="openconnect at $hit does not resolve into $brew/Cellar/openconnect/ (a regular executable file)"
	brew_real=$(/bin/realpath "$brew" 2>/dev/null) || refuse "$not_cellar"
	real=$(/bin/realpath "$hit" 2>/dev/null) || refuse "$not_cellar"
	case $real in
	"$brew_real/Cellar/openconnect/"*) ;;
	*) refuse "$not_cellar" ;;
	esac
	if ! valid_abs_path "$real" || [ -L "$real" ] || [ ! -f "$real" ] || [ ! -x "$real" ]; then
		refuse "$not_cellar"
	fi
	script_src=$brew/etc/vpnc/vpnc-script
	local no_script="vpnc-script missing or not a regular file under $brew ($script_src)"
	script_real=$(/bin/realpath "$script_src" 2>/dev/null) || refuse "$no_script"
	case $script_real in
	"$brew_real/"*) ;;
	*) refuse "$no_script" ;;
	esac
	if ! valid_abs_path "$script_real" || [ -L "$script_real" ] || [ ! -f "$script_real" ]; then
		refuse "$no_script"
	fi

	local wrapper_src
	wrapper_src=$(/usr/bin/dirname "${BASH_SOURCE[0]}")/vpnc-wrapper.sh
	if [ -L "$wrapper_src" ] || [ ! -f "$wrapper_src" ]; then
		refuse "vpnc-wrapper missing, a symlink or not a regular file ($wrapper_src)"
	fi

	STAGE=$(/usr/bin/mktemp -d "${TMPDIR:-/tmp}/ocui-install.XXXXXX") || fail "cannot create a temp dir"
	/bin/cp "$real" "$STAGE/openconnect" || fail "cannot copy $real"
	/bin/cp "$script_real" "$STAGE/vpnc-script" || fail "cannot copy $script_real"
	/bin/cp "$wrapper_src" "$STAGE/vpnc-wrapper" || fail "cannot copy $wrapper_src"
	/usr/bin/env -i PATH=/usr/bin:/bin "$STAGE/openconnect" --version </dev/null >"$STAGE/version.out" 2>/dev/null &
	pid=$!
	for ((i = 0; i < VERSION_WAIT * 10; i++)); do
		kill -0 "$pid" 2>/dev/null || break
		/bin/sleep 0.1
	done
	if kill -0 "$pid" 2>/dev/null; then
		kill -9 "$pid" 2>/dev/null || true
		wait "$pid" 2>/dev/null || true
		refuse "openconnect --version did not finish within $VERSION_WAIT s ($hit)"
	fi
	status=0
	wait "$pid" || status=$?
	if [ "$status" != 0 ] || ! version_ok "$STAGE/version.out"; then
		refuse "openconnect at $hit is not v9.x (OpenConnect version v9.N required)"
	fi
}

if [ "$CMD" = install ]; then
	stage_openconnect
fi

"do_$CMD"
