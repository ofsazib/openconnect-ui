#!/usr/bin/env bash
# `make helper-install` / `make helper-uninstall`: installs the Helper as a root LaunchDaemon on a
# development Mac (run under sudo), or removes it. `make` builds the Helper first, as the invoking
# user; this script never builds.
#
# usage: helper-install.sh install   --bundle-id <id> --helper-bin <absolute file> --openconnect-dir <absolute dir> [--allowed-uid <uid>] [--app-path <absolute .app dir>] [--prefix <dir>] [--dry-run]
#        helper-install.sh uninstall --bundle-id <id> [--prefix <dir>] [--dry-run]
#
# Paths (one function, paths(), of the validated --prefix and --bundle-id):
#   <prefix>/Library/PrivilegedHelperTools/<id>.helper        the Helper, root:wheel 0755
#   <prefix>/Library/PrivilegedHelperTools/<id>/openconnect/  the openconnect copy and its manifest.sha256
#                                                             (task 031), written by the installed Helper's
#                                                             `--install-openconnect` (root:wheel; dirs and
#                                                             bin/ and etc/ scripts 0755, etc/gnutls-config,
#                                                             dylibs and manifest 0644)
#   <prefix>/Library/LaunchDaemons/<id>.helper.plist          the job, root:wheel 0644
#   <prefix>/Library/Logs/<id>/helper.log                     the job's stdout and stderr (dir 0755)
#   <prefix>/var/run/<id>/                                    a 030-era socket directory: install and uninstall remove it (remove_sock_dir's closed list; task 030.02)
#   <prefix>/Library/Application Support/<id>/killswitch.toml the kill switch's state file (task 032; the Helper writes it, dir 0700)
#   <prefix>/Library/Application Support/<id>/installed-by.toml the installing app's path and id (task 029.01; root:wheel 0644;
#                                                             only with --app-path; install without it removes a stale one;
#                                                             uninstall removes it and its .new)
# Legacy (before task 031), removed by install and uninstall when they are files or symlinks:
#   <prefix>/Library/PrivilegedHelperTools/<id>.openconnect, <id>.vpnc-script, <id>.vpnc-wrapper
# Uninstall, after the job is booted out (task 032): <prefix>/sbin/pfctl -a com.apple/250.<id> -F rules
# (skipped with a warning when that pfctl is missing); <prefix>/sbin/pfctl -X <token> only when the
# state file holds exactly one `token = "<1-20 digits>"` line and one `boot_id = "<uuid>"` line
# whose uuid equals `<prefix>/usr/sbin/sysctl -n kern.bootsessionuuid`, both lower-cased and each
# a well-formed 8-4-4-4-12 hex UUID (else `stale_token` on stderr, nothing released); then the state file is removed, and its directory when empty.
# Uninstall also removes the copy (task 031): <id>/ a symlink → unlinked (its target untouched);
# <id>/ a directory → its `openconnect`, `openconnect.new` and `openconnect.old` entries removed
# (a directory with rm -rf, which does not follow symlinks inside it; a symlink or file unlinked),
# then <id>/ itself when nothing else is left in it (else `left in place`, exit 1).
# ACLs: every extended ACL entry (an inherited one too) is removed with `chmod -N` from each file
# install writes (the Helper and the plist: on the .new file, before the move) and from
# the directories it sets the mode of (the log dir, and a missing PrivilegedHelperTools,
# LaunchDaemons or Logs dir it creates; not the dirs `mkdir -p` makes above those, which exist on
# macOS); the Helper's --install-openconnect clears them on the copy. A parent directory that
# already exists is left as it is; the Helper's copy check refuses a copy whose directories carry
# an ACL.
# The job label is <id>.helper; its ProgramArguments are exactly the Helper path, --allowed-uid
# and the installing user's uid: --allowed-uid <uid> when given (task 029: the app's bundled
# install.sh runs this script as root through the administrator prompt, where SUDO_UID is not
# set; as root it wins over SUDO_UID, as another user it must equal the caller's uid), else
# SUDO_UID under sudo, else the caller's own uid when not root; its
# MachServices holds exactly <id>.helper → true, the Helper's XPC Mach service (task 030.01).
#
# openconnect (install, task 031): --openconnect-dir is the bundled tree `make bundle-openconnect`
# wrote (target/release/openconnect-bundle) or an app's Contents/Helpers/openconnect: an absolute
# path to an existing directory, not a symlink. After the Helper is copied, the installed Helper
# runs `/usr/bin/env -i PATH=/usr/bin:/bin <Helper> --install-openconnect <dir>` (with --prefix:
# `--test-install-root <prefix>`, a debug Helper's flag that installs under <prefix> as the
# caller); it checks the tree and writes the copy (crates/helper platform/copy_install.rs). Its
# failure exits 1 before the job is bootstrapped.
#
# --prefix <dir>  installs under <dir> instead of / (tests; with a stub launchctl on PATH).
# --dry-run       prints each changing command as "+ <command>" and runs none of them; the
#                 read-only `launchctl print` still runs.
#
# --helper-bin and --openconnect-dir (task 029: the app's own paths, e.g. "OpenConnect UI.app")
# pass valid_src_path: absolute, not "/", at most 900 bytes, no byte 0x00-0x1f or 0x7f, no
# empty, "." or ".." component; spaces, quotes, "$", "\" and parentheses pass (each value is only
# ever expanded inside double quotes). --prefix keeps valid_abs_path.
#
# --app-path (install only, task 029.01): the installing app, recorded in installed-by.toml for
# the Helper's self-check. It passes valid_src_path, its last component ends in ".app" after at
# least one byte, no component is "AppTranslocation" (a translocated copy is not recorded), and it
# is an existing directory, not a symlink. The record is written (TOML basic strings: "\" and
# '"' escaped) after the old job is booted out and after the plist, before the bootstrap.
#
# Exit: 0 done; 2 refused input (checked before any change or launchctl call: unknown option or
# subcommand, a repeated or missing option, a bad --bundle-id, --prefix, --helper-bin,
# --openconnect-dir, --app-path (relative, a symlink, missing, not a directory) or --allowed-uid (not
# 1..4294967294, with uninstall, or, run as a user other than root, not the caller's uid), a run
# as root without --allowed-uid or a valid SUDO_UID (install), a run as another user without
# --prefix or --dry-run; under --dry-run too);
# 1 a failed step (a path in the way, `--install-openconnect` failing, bootout or bootstrap
# failure, uninstall leaving a path).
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

# A source path from the app (task 029): absolute, not "/", no trailing "/", every component
# non-empty and not "." or "..", no byte 0x00-0x1f or 0x7f, at most 900 bytes.
valid_src_path() {
	local p=$1 part
	[[ $p == /* ]] || return 1
	[ "$p" != / ] || return 1
	[[ $p != */ ]] || return 1
	[ "$(LC_ALL=C && printf '%s' "${#p}")" -le 900 ] || return 1
	! [[ $p =~ [[:cntrl:]] ]] || return 1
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
OC_DIR=
HAVE_OC=0
ARG_UID=
HAVE_UID=0
APP_PATH=
HAVE_APP=0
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
	--openconnect-dir)
		[ "$CMD" = install ] || refuse "unknown option for $CMD: $opt"
		[ $# -ge 2 ] || refuse "missing value for $opt"
		[ $HAVE_OC = 0 ] || refuse "repeated option: $opt"
		OC_DIR=$2
		HAVE_OC=1
		shift 2
		;;
	--app-path)
		[ "$CMD" = install ] || refuse "unknown option for $CMD: $opt"
		[ $# -ge 2 ] || refuse "missing value for $opt"
		[ $HAVE_APP = 0 ] || refuse "repeated option: $opt"
		APP_PATH=$2
		HAVE_APP=1
		shift 2
		;;
	--allowed-uid)
		[ "$CMD" = install ] || refuse "unknown option for $CMD: $opt"
		[ $# -ge 2 ] || refuse "missing value for $opt"
		[ $HAVE_UID = 0 ] || refuse "repeated option: $opt"
		ARG_UID=$2
		HAVE_UID=1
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
if [ "$CMD" = install ]; then
	[ $HAVE_BIN = 1 ] || refuse "missing option: --helper-bin"
	valid_src_path "$HELPER_BIN" || refuse "invalid --helper-bin: $HELPER_BIN (absolute, no . or .. components, no control characters, at most 900 bytes)"
	if [ -L "$HELPER_BIN" ] || [ ! -f "$HELPER_BIN" ] || [ ! -x "$HELPER_BIN" ]; then
		refuse "invalid --helper-bin: $HELPER_BIN is not an executable regular file (or is a symlink)"
	fi
	[ $HAVE_OC = 1 ] || refuse "missing option: --openconnect-dir (make bundle-openconnect writes target/release/openconnect-bundle)"
	valid_src_path "$OC_DIR" || refuse "invalid --openconnect-dir: $OC_DIR (absolute, no . or .. components, no control characters, at most 900 bytes)"
	if [ -L "$OC_DIR" ] || [ ! -d "$OC_DIR" ]; then
		refuse "invalid --openconnect-dir: $OC_DIR is not an existing directory (or is a symlink): run make bundle-openconnect (it needs Homebrew openconnect on this Mac)"
	fi
	if [ $HAVE_APP = 1 ]; then
		valid_src_path "$APP_PATH" || refuse "invalid --app-path: $APP_PATH (absolute, no . or .. components, no control characters, at most 900 bytes)"
		app_name=${APP_PATH##*/}
		[[ $app_name == ?*.app ]] || refuse "invalid --app-path: $APP_PATH does not end in <name>.app"
		case /$APP_PATH/ in */AppTranslocation/*) refuse "invalid --app-path: $APP_PATH is a translocated copy" ;; esac
		if [ -L "$APP_PATH" ] || [ ! -d "$APP_PATH" ]; then
			refuse "invalid --app-path: $APP_PATH is not an existing directory (or is a symlink)"
		fi
	fi
fi

if [ $HAVE_UID = 1 ]; then
	valid_uid "$ARG_UID" || refuse "invalid --allowed-uid: $ARG_UID (1..4294967294)"
fi

EUID_NOW=$(id -u)
[[ $EUID_NOW =~ ^[0-9]+$ ]] || refuse "cannot read the effective uid"
IS_ROOT=0
[ "$EUID_NOW" != 0 ] || IS_ROOT=1
if [ $IS_ROOT = 1 ]; then
	if [ "$CMD" = install ] && [ $HAVE_UID = 1 ]; then
		ALLOWED_UID=$ARG_UID
	elif [ "$CMD" = install ]; then
		[ -n "${SUDO_UID+set}" ] || refuse "run as root without SUDO_UID: cannot tell whose uid to allow (use sudo, or make helper-install)"
		valid_uid "$SUDO_UID" || refuse "invalid SUDO_UID: $SUDO_UID (1..4294967294)"
		ALLOWED_UID=$SUDO_UID
	fi
else
	if [ $HAVE_PREFIX = 0 ] && [ $DRY = 0 ]; then
		refuse "run it with sudo (make helper-install / make helper-uninstall), or pass --prefix or --dry-run"
	fi
	if [ $HAVE_UID = 1 ] && [ "$ARG_UID" != "$EUID_NOW" ]; then
		refuse "invalid --allowed-uid: $ARG_UID is not your uid ($EUID_NOW); only root may allow another user"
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
	OC_ROOT=$HELPER_DIR/$BUNDLE_ID
	LEGACY_BIN=$HELPER_DIR/$BUNDLE_ID.openconnect
	LEGACY_SCRIPT=$HELPER_DIR/$BUNDLE_ID.vpnc-script
	LEGACY_WRAPPER=$HELPER_DIR/$BUNDLE_ID.vpnc-wrapper
	KS_DIR="$PREFIX/Library/Application Support/$BUNDLE_ID"
	KS_STATE=$KS_DIR/killswitch.toml
	INSTALLED_BY=$KS_DIR/installed-by.toml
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
	# Helper is booted out above). A shape remove_sock_dir leaves is reported and install goes on:
	# LEFT is reset, so a left socket directory does not fail the pre-031 copy check below.
	remove_sock_dir
	LEFT=0

	clear_tmp "$BIN.new"
	run cp "$HELPER_BIN" "$BIN.new"
	run chmod -N "$BIN.new"
	run chmod 0755 "$BIN.new"
	own_root_wheel "$BIN.new"
	replace "$BIN.new" "$BIN"

	local -a oc_args=(--install-openconnect "$OC_DIR")
	[ $HAVE_PREFIX = 0 ] || oc_args+=(--test-install-root "$PREFIX")
	run /usr/bin/env -i PATH=/usr/bin:/bin "$BIN" "${oc_args[@]}" ||
		fail "$BIN --install-openconnect failed; the job was not started"
	remove_file "$LEGACY_BIN"
	remove_file "$LEGACY_SCRIPT"
	remove_file "$LEGACY_WRAPPER"
	[ $LEFT = 0 ] || fail "a pre-031 openconnect copy is not a file; left in place"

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

	if [ $HAVE_APP = 1 ]; then
		write_installed_by
	else
		remove_file "$INSTALLED_BY"
		remove_file "$INSTALLED_BY.new"
		[ $LEFT = 0 ] || fail "$INSTALLED_BY is not a file; left in place"
	fi

	run launchctl bootstrap system "$PLIST" || fail "launchctl bootstrap failed; the files are installed, rerun to retry"
	echo "helper-install: installed $LABEL (allowed uid $ALLOWED_UID)"
}

# A TOML basic string of $1: "\" and '"' escaped (control bytes are refused by valid_src_path).
toml_string() {
	local s=$1
	s=${s//\\/\\\\}
	s=${s//\"/\\\"}
	printf '"%s"' "$s"
}

# installed-by.toml (task 029.01): the data dir (0700 root:wheel, created when missing), the
# record through .new (chmod -N, 0644, root:wheel), then moved over the old one.
write_installed_by() {
	if [ -L "$KS_DIR" ] || { [ -e "$KS_DIR" ] && [ ! -d "$KS_DIR" ]; }; then
		fail "$KS_DIR is not a directory (or is a symlink); nothing changed there"
	fi
	if [ ! -d "$KS_DIR" ]; then
		ensure_dir "$(dirname "$KS_DIR")"
		run mkdir "$KS_DIR"
		run chmod -N "$KS_DIR"
		run chmod 0700 "$KS_DIR"
		own_root_wheel "$KS_DIR"
	fi
	local new=$INSTALLED_BY.new body
	clear_tmp "$new"
	body="app_path = $(toml_string "$APP_PATH")
bundle_id = $(toml_string "$BUNDLE_ID")
"
	if [ $DRY = 1 ]; then
		run write-file "$new"
	else
		(umask 077 && printf '%s' "$body" >"$new") || fail "cannot write $new"
	fi
	run chmod -N "$new"
	run chmod 0644 "$new"
	own_root_wheel "$new"
	replace "$new" "$INSTALLED_BY"
}

# BIN, a legacy copy or PLIST: a file or symlink is unlinked (a symlink's target is untouched); anything else is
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
	# Task 029.01: the self-removal record goes with the Helper.
	remove_file "$INSTALLED_BY"
	remove_file "$INSTALLED_BY.new"
	if [ -d "$KS_DIR" ] && [ ! -L "$KS_DIR" ]; then
		shopt -s nullglob dotglob
		entries=("$KS_DIR"/*)
		shopt -u nullglob dotglob
		if [ ${#entries[@]} = 0 ] || { [ $DRY = 1 ] && [ ${#entries[@]} = 1 ] && [ "${entries[0]}" = "$KS_STATE" ]; }; then
			run rmdir "$KS_DIR"
		fi
	fi
}

# OC_ROOT (task 031): see the header.
remove_copy() {
	local d=$OC_ROOT name p entry
	local -a entries
	if [ -L "$d" ]; then
		run rm -f "$d"
		return 0
	fi
	[ -e "$d" ] || return 0
	if [ ! -d "$d" ]; then
		echo "helper-install: left in place: $d is not a directory" >&2
		LEFT=1
		return 0
	fi
	for name in openconnect openconnect.new openconnect.old; do
		p=$d/$name
		if [ -L "$p" ] || [ -f "$p" ]; then
			run rm -f "$p"
		elif [ -d "$p" ]; then
			run rm -rf "$p"
		elif [ -e "$p" ]; then
			run rm -f "$p"
		fi
	done
	shopt -s nullglob dotglob
	entries=("$d"/*)
	shopt -u nullglob dotglob
	if [ $DRY = 1 ]; then
		local -a rest=()
		for entry in ${entries[@]+"${entries[@]}"}; do
			case ${entry##*/} in openconnect | openconnect.new | openconnect.old) ;; *) rest+=("$entry") ;; esac
		done
		entries=(${rest[@]+"${rest[@]}"})
	fi
	if [ ${#entries[@]} = 0 ]; then
		run rmdir "$d"
	else
		echo "helper-install: left in place: $d holds more than the openconnect copy" >&2
		LEFT=1
	fi
}

do_uninstall() {
	unload
	release_kill_switch
	remove_file "$BIN"
	remove_copy
	remove_file "$LEGACY_BIN"
	remove_file "$LEGACY_SCRIPT"
	remove_file "$LEGACY_WRAPPER"
	remove_file "$PLIST"
	remove_sock_dir
	[ $LEFT = 0 ] || exit 1
	echo "helper-install: uninstalled $LABEL"
}

LEFT=0

"do_$CMD"
