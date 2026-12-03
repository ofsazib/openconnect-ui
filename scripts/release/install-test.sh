#!/usr/bin/env bash
# The release workflow's install test (task 034 AC 4, AC 7), on a clean GitHub macOS runner only:
# it installs into /Applications, runs sudo (passwordless on the runner) and changes the login
# keychain, so it refuses to run unless CI=true and GITHUB_ACTIONS=true (exit 2).
#
# usage: bash scripts/release/install-test.sh <cask file> <bundle id>
# The cask file is the one the `cask` job rendered (real release URLs) or, in a dry run, its
# scripts/release/local-cask.mjs copy (file:// URLs of the run's zips); it is put in a local tap
# named ofsazib/tap (`brew tap-new --no-git`), so `brew install --cask ofsazib/tap/openconnect-ui`
# runs before the real tap changes. Checks, in order (each prints `install-test: <check>: ok`; the
# first failure prints `install-test: <check>: FAILED` and exits 1):
#   AC 4  installed: the app is in /Applications; no file or directory in it carries
#         com.apple.quarantine (`find -xattrname`)
#   setup the Helper is installed by the app's bundled install.sh under sudo; pf rules are loaded
#         into com.apple/250.<id>; a kill-switch state file, a settings file, a log file and a
#         Keychain item (service <id>, account ci-probe) are planted; the Agent is launched and
#         seen running
#   AC 7  after `brew uninstall --cask openconnect-ui`: the app, the Helper binary, its plist, the
#         openconnect copy and the kill-switch state file are gone; launchd has no
#         system/<id>.helper; the pf anchor has no rules; no Agent process; the settings file, the
#         log file and the Keychain item remain
#   AC 7  after reinstalling and `brew uninstall --zap --cask openconnect-ui`: the settings
#         directory, the log directory and the Keychain item are gone
# Exit: 0 every check passed; 1 a check failed; 2 usage or not in GitHub Actions.
set -uo pipefail

if [ "${CI:-}" != true ] || [ "${GITHUB_ACTIONS:-}" != true ]; then
	echo "install-test: runs only in GitHub Actions (CI=true, GITHUB_ACTIONS=true): it installs into /Applications and uses sudo" >&2
	exit 2
fi
[ $# -eq 2 ] || { echo "usage: bash scripts/release/install-test.sh <cask file> <bundle id>" >&2; exit 2; }
cask=$1 id=$2
[ -f "$cask" ] || { echo "install-test: $cask is not a file" >&2; exit 2; }
printf '%s\n' "$id" | grep -Eq '^[a-z0-9]+(\.[a-z0-9-]+)+$' || { echo "install-test: '$id' is not a bundle id" >&2; exit 2; }

APP="/Applications/OpenConnect UI.app"
AGENT="$APP/Contents/MacOS/agent"
ANCHOR="com.apple/250.$id"
SETTINGS="$HOME/Library/Application Support/$id"
LOGS="$HOME/Library/Logs/$id"
HELPER_PATHS=(
	"/Library/PrivilegedHelperTools/$id.helper"
	"/Library/PrivilegedHelperTools/$id"
	"/Library/LaunchDaemons/$id.helper.plist"
	"/Library/Application Support/$id/killswitch.toml"
)

check() {
	local name=$1
	shift
	if "$@"; then
		echo "install-test: $name: ok"
	else
		echo "install-test: $name: FAILED" >&2
		exit 1
	fi
}
step() {
	local name=$1
	shift
	"$@" || { echo "install-test: $name: FAILED" >&2; exit 1; }
}

no_quarantine() { [ -z "$(find "$APP" -xattrname com.apple.quarantine -print -quit 2>/dev/null)" ]; }
agent_running() { pgrep -f "$AGENT" >/dev/null 2>&1; }
wait_agent() {
	local i
	for i in $(seq 1 60); do
		agent_running && return 0
		sleep 0.5
	done
	return 1
}
helper_gone() {
	local p
	for p in "${HELPER_PATHS[@]}"; do
		if [ -e "$p" ] || [ -L "$p" ]; then
			echo "install-test: left: $p" >&2
			return 1
		fi
	done
}
job_gone() { ! sudo launchctl print "system/$id.helper" >/dev/null 2>&1; }
anchor_empty() { [ -z "$(sudo pfctl -a "$ANCHOR" -s rules 2>/dev/null)" ]; }
anchor_loaded() { [ -n "$(sudo pfctl -a "$ANCHOR" -s rules 2>/dev/null)" ]; }
keychain_item() { security find-generic-password -s "$id" -a ci-probe >/dev/null 2>&1; }

# Local tap ofsazib/tap holding the rendered cask.
step "local tap" brew tap-new --no-git ofsazib/tap
tap_dir=$(brew --repository ofsazib/tap) || exit 1
step "local tap" mkdir -p "$tap_dir/Casks"
step "local tap" cp "$cask" "$tap_dir/Casks/openconnect-ui.rb"

# AC 4: install.
step "brew install" brew install --cask ofsazib/tap/openconnect-ui
check "app in /Applications" test -d "$APP"
check "no quarantine attribute" no_quarantine

# Setup: Helper, pf rules, state and user data, running Agent.
step "Helper install" sudo /bin/bash "$APP/Contents/Resources/helper/install.sh" "$(id -u)"
check "Helper installed" test -e "/Library/LaunchDaemons/$id.helper.plist"
step "pf rules" sh -c "printf 'block drop out quick inet proto tcp to 192.0.2.1\n' | sudo pfctl -a '$ANCHOR' -f - 2>/dev/null"
check "pf rules loaded" anchor_loaded
step "kill-switch state" sudo sh -c "mkdir -p '/Library/Application Support/$id' && printf 'active = false\n' > '/Library/Application Support/$id/killswitch.toml'"
step "settings" mkdir -p "$SETTINGS" "$LOGS"
step "settings" sh -c "printf '# ci\n' > '$SETTINGS/profiles.toml' && printf 'ci\n' > '$LOGS/agent.log.ci'"
step "Keychain item" security add-generic-password -U -s "$id" -a ci-probe -w ci-probe-placeholder
check "Keychain item planted" keychain_item
step "launch the Agent" open "$APP"
check "Agent running" wait_agent

# AC 7: uninstall.
step "brew uninstall" brew uninstall --cask openconnect-ui
check "app removed" test ! -e "$APP"
check "no Helper file" helper_gone
check "no Helper job" job_gone
check "no pf rules" anchor_empty
check "no Agent" sh -c "! pgrep -f '$AGENT' >/dev/null 2>&1"
check "settings kept" test -f "$SETTINGS/profiles.toml"
check "logs kept" test -f "$LOGS/agent.log.ci"
check "Keychain item kept" keychain_item

# AC 7: zap.
step "brew reinstall" brew install --cask ofsazib/tap/openconnect-ui
step "brew uninstall --zap" brew uninstall --zap --cask openconnect-ui
check "settings removed" test ! -e "$SETTINGS"
check "logs removed" test ! -e "$LOGS"
check "Keychain item removed" sh -c "! security find-generic-password -s '$id' -a ci-probe >/dev/null 2>&1"
echo "install-test: all checks passed"
