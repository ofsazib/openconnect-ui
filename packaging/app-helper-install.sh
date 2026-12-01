#!/bin/bash
# The app's bundled `Contents/Resources/helper/install.sh <uid>` (task 029): the Agent runs it as
# root through the macOS administrator prompt (`do shell script "/bin/bash '<this file>' '<uid>'"
# … with administrator privileges`). It takes exactly one argument, the uid the Helper allows,
# and execs the bundled helper-install.sh beside it with every other value taken from the app
# that holds it: the bundle id (CFBundleIdentifier of <app>/Contents/Info.plist, read with
# /usr/bin/plutil), the Helper (<app>/Contents/MacOS/helper) and the openconnect tree
# (<app>/Contents/Helpers/openconnect), and --app-path <app> (task 029.01: recorded in
# installed-by.toml for the Helper's self-check; not passed when a path component of <app> is
# AppTranslocation, a translocated copy). helper-install.sh checks each value (exit 2 when refused).
# Exit 2 when the argument count is not 1 or the script is not in <app>/Contents/Resources/helper.
set -euo pipefail
[ $# -eq 1 ] || { echo "install-helper: usage: install.sh <uid>" >&2; exit 2; }
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
APP=${HERE%/Contents/Resources/helper}
[ "$APP" != "$HERE" ] && [ -n "$APP" ] || { echo "install-helper: not inside an app's Contents/Resources/helper" >&2; exit 2; }
ID=$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$APP/Contents/Info.plist")
RECORD=(--app-path "$APP")
case /$APP/ in */AppTranslocation/*) RECORD=() ;; esac
exec /bin/bash "$HERE/helper-install.sh" install --bundle-id "$ID" \
	--helper-bin "$APP/Contents/MacOS/helper" \
	--openconnect-dir "$APP/Contents/Helpers/openconnect" \
	--allowed-uid "$1" ${RECORD[@]+"${RECORD[@]}"}
