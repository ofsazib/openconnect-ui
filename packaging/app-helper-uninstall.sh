#!/bin/bash
# The app's bundled `Contents/Resources/helper/uninstall.sh` (task 029): the Agent's Settings →
# Helper → Remove… runs it as root through the macOS administrator prompt. It takes no argument
# and execs the bundled helper-install.sh beside it with `uninstall --bundle-id <id>`, the id
# being CFBundleIdentifier of <app>/Contents/Info.plist (read with /usr/bin/plutil).
# Exit 2 when given any argument or when the script is not in <app>/Contents/Resources/helper.
set -euo pipefail
[ $# -eq 0 ] || { echo "uninstall-helper: usage: uninstall.sh (no arguments)" >&2; exit 2; }
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
APP=${HERE%/Contents/Resources/helper}
[ "$APP" != "$HERE" ] && [ -n "$APP" ] || { echo "uninstall-helper: not inside an app's Contents/Resources/helper" >&2; exit 2; }
ID=$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$APP/Contents/Info.plist")
exec /bin/bash "$HERE/helper-install.sh" uninstall --bundle-id "$ID"
