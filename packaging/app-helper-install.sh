#!/bin/bash -p
# The app's bundled `Contents/Resources/helper/install.sh` (task 029). Two callers run it as root:
#   - the Agent, through the macOS administrator prompt
#     (`do shell script "/bin/bash '<this file>' '<uid>'" … with administrator privileges`), with
#     one argument, the uid the Helper allows;
#   - the Homebrew cask's `postflight_steps` (task 048), as `sudo -E -- <this file>` with no
#     argument: the uid is then SUDO_UID, which sudo sets to the real uid of the user running brew.
# Either way it execs the bundled helper-install.sh beside it with --allowed-uid <uid> and every
# other value taken from the app that holds it: the bundle id (CFBundleIdentifier of
# <app>/Contents/Info.plist, read with /usr/bin/plutil), the Helper (<app>/Contents/MacOS/helper)
# and the openconnect tree (<app>/Contents/Helpers/openconnect), and --app-path <app> (task
# 029.01: recorded in installed-by.toml for the Helper's self-check; not passed when a path
# component of <app> is AppTranslocation, a translocated copy). helper-install.sh checks each value
# (exit 2 when refused); its `valid_uid` check on --allowed-uid refuses 0 and anything that is not
# a decimal uid in 1..4294967294. helper-install.sh's own SUDO_UID branch (used when run as root
# without --allowed-uid) is never reached from here: the exec below runs it under `env -i`, which
# removes SUDO_UID, and this script always passes --allowed-uid itself.
# It runs no program found through the caller's PATH (task 034 fix round 2, as uninstall.sh): its
# first statement sets PATH to /usr/bin:/bin:/usr/sbin:/sbin, its own directory comes from
# BASH_SOURCE by parameter expansion (no dirname), and every other program it names is absolute.
# It execs helper-install.sh under `/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin` (task 048:
# `sudo -E` hands root the caller's environment; env -i drops all of it). Run as a program (the
# cask), the shebang's `-p` makes bash ignore BASH_ENV, SHELLOPTS and functions exported in the
# environment; run as `/bin/bash <script>` (the Agent, whose environment is PATH only) the shebang
# does not apply.
# Exit 2 when the argument count is not 0 or 1, when it is 0 and SUDO_UID is unset or empty, or
# when the script is not in <app>/Contents/Resources/helper.
PATH=/usr/bin:/bin:/usr/sbin:/sbin
set -euo pipefail
case $# in
1) ALLOWED_UID=$1 ;;
0)
	[ -n "${SUDO_UID:-}" ] || { echo "install-helper: no argument and no SUDO_UID" >&2; exit 2; }
	ALLOWED_UID=$SUDO_UID
	;;
*) echo "install-helper: usage: install.sh [<uid>]" >&2; exit 2 ;;
esac
SRC=${BASH_SOURCE[0]}
case $SRC in */*) DIR=${SRC%/*}; DIR=${DIR:-/} ;; *) DIR=. ;; esac
case $DIR in /*) ;; *) DIR=./$DIR ;; esac
HERE=$(cd -P -- "$DIR" && pwd -P)
APP=${HERE%/Contents/Resources/helper}
[ "$APP" != "$HERE" ] && [ -n "$APP" ] || { echo "install-helper: not inside an app's Contents/Resources/helper" >&2; exit 2; }
ID=$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$APP/Contents/Info.plist")
RECORD=(--app-path "$APP")
case /$APP/ in */AppTranslocation/*) RECORD=() ;; esac
exec /usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/bash "$HERE/helper-install.sh" install --bundle-id "$ID" \
	--helper-bin "$APP/Contents/MacOS/helper" \
	--openconnect-dir "$APP/Contents/Helpers/openconnect" \
	--allowed-uid "$ALLOWED_UID" ${RECORD[@]+"${RECORD[@]}"}
