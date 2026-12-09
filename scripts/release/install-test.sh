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
#   048   the cask file passes scripts/release/cask-source-check.rb (`brew ruby`), before any brew
#         command loads it
#   AC 4  installed: the app is in /Applications; no file or directory in it carries
#         com.apple.quarantine (`find -xattrname`)
#   048   the cask installed the Helper (task 048 AC 2; the runner's sudo needs no password, so the
#         postflight's install.sh runs): `brew install` printed `OpenConnect UI: Helper
#         installed.` and not the fallback line; the Helper's plist exists, launchd has
#         system/<id>.helper, and `agent --ping-helper` prints `helper <CFBundleShortVersionString>`,
#         all before the app is opened
#   048   the app's bundled install.sh under sudo over the cask-installed Helper exits 0 and the
#         Helper answers (idempotent); `brew reinstall --cask` (the old cask's uninstall, then the
#         postflight: Homebrew's upgrade order) prints the success line and the Helper answers
#   setup pf rules are loaded into com.apple/250.<id>; a kill-switch state file, a settings file,
#         a log file and a Keychain item (service <id>, account ci-probe) are planted; the Agent is
#         launched and seen running
#   AC 7  after `brew uninstall --cask openconnect-ui`: the app, the Helper binary, its plist, the
#         openconnect copy and the kill-switch state file are gone; launchd has no
#         system/<id>.helper; the pf anchor has no rules; no Agent process; the settings file, the
#         log file and the Keychain item remain
#   AC 7  after reinstalling and `brew uninstall --zap --cask openconnect-ui`: the settings
#         directory, the log directory and the Keychain item are gone
#   048   fallback (task 048 AC 4, §13 error path): with a file planted at /Library/Logs/<id>,
#         helper-install.sh fails (exit 1) before it writes any Helper file, so `brew install` still exits 0,
#         prints the fallback line and not the success line, and installs no Helper; the planted
#         file and the app are then removed
#   048.01 prints the Homebrew version and HOMEBREW_TEMP; plants a stale marker at
#         $HOMEBREW_TEMP/ocui-helper-installed before the first install and before the fallback
#         install; after each brew install / reinstall checks that no marker exists at that path
#         or in $HOMEBREW_TEMP/cask-openconnect-ui-*/. Which of the two is the cask's {{temp}}
#         depends on Homebrew: a Homebrew without Cask#temp (before 7.0.10) uses HOMEBREW_TEMP
#         itself ("shared", printed); a later one a fresh $HOMEBREW_TEMP/cask-openconnect-ui-*
#         dir per operation ("per-op"), where the planted file is not the marker, so it is
#         removed after each check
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
OK_LINE="OpenConnect UI: Helper installed."
FALLBACK_LINE="OpenConnect UI: Helper not installed; the app will ask for your administrator password at next launch."
BREW_LOG=$(mktemp) || exit 1
# Runs brew with its output both printed and kept in $BREW_LOG; returns brew's status.
brew_logged() {
	brew "$@" >"$BREW_LOG" 2>&1
	local rc=$?
	cat "$BREW_LOG"
	return $rc
}
said() { grep -Fq -- "$1" "$BREW_LOG"; }
not_said() { ! grep -Fq -- "$1" "$BREW_LOG"; }
job_loaded() { sudo launchctl print "system/$id.helper" >/dev/null 2>&1; }
app_version() { /usr/bin/plutil -extract CFBundleShortVersionString raw -o - "$APP/Contents/Info.plist"; }
helper_answers() {
	local want got
	want="helper $(app_version)" || return 1
	got=$("$AGENT" --ping-helper) || return 1
	[ "$got" = "$want" ] || { echo "install-test: ping: '$got', want '$want'" >&2; return 1; }
}

# Task 048 G1: the cask's Ruby source is held to the closed list of calls before brew loads it
# (the dry run's cask is local-cask.mjs's copy, with its url line replaced).
check "cask source check" brew ruby "${BASH_SOURCE[0]%/*}/cask-source-check.rb" "$cask"

# Task 048.01: where the cask's {{temp}} marker lands on this runner's Homebrew.
BREW_TMP=$(brew ruby -e 'print HOMEBREW_TEMP') || { echo "install-test: HOMEBREW_TEMP: FAILED" >&2; exit 1; }
TEMP_MODE=$(brew ruby -e 'require "cask/cask"; print(Cask::Cask.method_defined?(:temp) ? "per-op" : "shared")') ||
	{ echo "install-test: temp mode: FAILED" >&2; exit 1; }
MARKER="$BREW_TMP/ocui-helper-installed"
echo "install-test: $(brew --version | head -n 1), HOMEBREW_TEMP $BREW_TMP, {{temp}} $TEMP_MODE"
plant_marker() { printf 'stale\n' >"$MARKER"; }
# True when no marker is left at $MARKER (shared mode) or in a per-operation temp dir.
marker_gone() {
	local p left=0
	shopt -s nullglob
	for p in "$MARKER" "$BREW_TMP"/cask-openconnect-ui-*/ocui-helper-installed; do
		if [ "$p" = "$MARKER" ] && [ "$TEMP_MODE" = per-op ]; then
			continue
		fi
		if [ -e "$p" ] || [ -L "$p" ]; then
			echo "install-test: left: $p" >&2
			left=1
		fi
	done
	shopt -u nullglob
	[ "$TEMP_MODE" = shared ] || rm -f "$MARKER"
	[ $left -eq 0 ]
}

# Local tap ofsazib/tap holding the rendered cask.
step "local tap" brew tap-new --no-git ofsazib/tap
tap_dir=$(brew --repository ofsazib/tap) || exit 1
step "local tap" mkdir -p "$tap_dir/Casks"
step "local tap" cp "$cask" "$tap_dir/Casks/openconnect-ui.rb"

# AC 4: install (task 048.01: over a stale marker).
step "plant a leftover marker" plant_marker
step "brew install" brew_logged install --cask ofsazib/tap/openconnect-ui
check "no marker after install" marker_gone
check "app in /Applications" test -d "$APP"
check "no quarantine attribute" no_quarantine

# Task 048: the cask's postflight installed the Helper (before the app is opened).
check "cask printed the Helper installed line" said "$OK_LINE"
check "cask printed no fallback line" not_said "$FALLBACK_LINE"
check "Helper installed by the cask" test -e "/Library/LaunchDaemons/$id.helper.plist"
check "Helper job loaded" job_loaded
check "Helper answers at the app's version" helper_answers

# Task 048: the Agent's install path over the cask-installed Helper, then Homebrew's upgrade order.
step "Helper install" sudo /bin/bash "$APP/Contents/Resources/helper/install.sh" "$(id -u)"
check "Helper installed" test -e "/Library/LaunchDaemons/$id.helper.plist"
check "Helper answers after the app's install.sh" helper_answers
step "brew reinstall" brew_logged reinstall --cask ofsazib/tap/openconnect-ui
check "no marker after reinstall" marker_gone
check "reinstall printed the Helper installed line" said "$OK_LINE"
check "reinstall printed no fallback line" not_said "$FALLBACK_LINE"
check "Helper answers after the reinstall" helper_answers

# Setup: pf rules, state and user data, running Agent.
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
check "no marker after the second install" marker_gone
step "brew uninstall --zap" brew uninstall --zap --cask openconnect-ui
check "settings removed" test ! -e "$SETTINGS"
check "logs removed" test ! -e "$LOGS"
check "Keychain item removed" sh -c "! security find-generic-password -s '$id' -a ci-probe >/dev/null 2>&1"

# Task 048 fallback: install.sh fails (a file where helper-install.sh needs /Library/Logs/<id>).
step "plant a file at the log directory" sudo sh -c "rm -rf '/Library/Logs/$id' && touch '/Library/Logs/$id'"
step "plant a leftover marker (fallback)" plant_marker
step "brew install (fallback)" brew_logged install --cask ofsazib/tap/openconnect-ui
check "no marker after the fallback install" marker_gone
check "cask printed the fallback line" said "$FALLBACK_LINE"
check "cask printed no Helper installed line" not_said "$OK_LINE"
check "no Helper after the fallback" test ! -e "/Library/LaunchDaemons/$id.helper.plist"
check "no Helper job after the fallback" job_gone
step "remove the planted file" sudo rm -f "/Library/Logs/$id"
step "brew uninstall (fallback)" brew uninstall --zap --cask openconnect-ui
check "app removed after the fallback" test ! -e "$APP"
rm -f "$BREW_LOG"
echo "install-test: all checks passed"
