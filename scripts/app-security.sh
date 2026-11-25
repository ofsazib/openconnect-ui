#!/usr/bin/env bash
# The app's security gate (`make security`) and its database fetch (`make security-db`).
#
# usage: bash scripts/app-security.sh run     offline: gitleaks (every commit + working tree),
#                                             cargo audit, cargo deny check, osv-scanner
#                                             (Cargo.lock), semgrep (p/owasp-top-ten + p/rust)
#        bash scripts/app-security.sh fetch   network: the RustSec advisory database (for cargo
#                                             audit and cargo deny), the osv-scanner offline
#                                             database, the two semgrep rule packs, and every
#                                             crate in Cargo.lock (cargo fetch, all targets)
# The databases live in .security-db/ inside this checkout (git-ignored); crates go to cargo's
# own download cache. `run` fetches no database (cargo deny --offline, cargo audit --no-fetch,
# osv-scanner --offline-vulnerabilities, semgrep from the local rule files). `run` runs every
# scanner, then exits 1 when any failed, naming each; a missing database exits 1 naming
# `make security-db`.
set -uo pipefail

DB=.security-db
ADVISORY="$DB/advisory-db"
SEMGREP_DIR="$DB/semgrep"
export OSV_SCANNER_LOCAL_DB_CACHE_DIRECTORY="$PWD/$DB/osv"
export SEMGREP_SETTINGS_FILE="$PWD/$SEMGREP_DIR/settings.yml"
export SEMGREP_LOG_FILE="$PWD/$SEMGREP_DIR/semgrep.log"
export SEMGREP_VERSION_CACHE_PATH="$PWD/$SEMGREP_DIR/version-cache"
export SEMGREP_ENABLE_VERSION_CHECK=0
export SEMGREP_SEND_METRICS=off

fetch() {
	mkdir -p "$DB" "$SEMGREP_DIR" "$OSV_SCANNER_LOCAL_DB_CACHE_DIRECTORY"
	if [ -d "$ADVISORY/.git" ]; then
		git -C "$ADVISORY" pull --ff-only --quiet || return 1
	else
		git clone --quiet --depth 1 https://github.com/rustsec/advisory-db.git "$ADVISORY" || return 1
	fi
	cargo deny --locked fetch db || return 1
	cargo fetch --locked || return 1
	osv-scanner scan source --lockfile Cargo.lock --offline-vulnerabilities --download-offline-databases >/dev/null
	[ $? -le 1 ] || return 1
	for pack in owasp-top-ten rust; do
		curl --fail --silent --show-error --location "https://semgrep.dev/c/p/$pack" -o "$SEMGREP_DIR/$pack.yml" || return 1
	done
	echo "security-db: fetched into $DB/"
}

run() {
	for need in "$ADVISORY/.git" "$SEMGREP_DIR/owasp-top-ten.yml" "$SEMGREP_DIR/rust.yml" "$OSV_SCANNER_LOCAL_DB_CACHE_DIRECTORY"; do
		[ -e "$need" ] || { echo "security: $need is missing: run make security-db first (network)" >&2; return 1; }
	done
	local failed=()
	gitleaks git --no-banner --redact --verbose --exit-code 1 . || failed+=("gitleaks (commits)")
	gitleaks dir --no-banner --redact --verbose --exit-code 1 . || failed+=("gitleaks (working tree)")
	cargo audit --db "$ADVISORY" --no-fetch --deny warnings || failed+=("cargo audit")
	cargo deny --locked --offline check || failed+=("cargo deny")
	osv-scanner scan source --lockfile Cargo.lock --offline-vulnerabilities || failed+=("osv-scanner")
	semgrep scan --metrics=off --disable-version-check --error --quiet \
		--config "$SEMGREP_DIR/owasp-top-ten.yml" --config "$SEMGREP_DIR/rust.yml" . || failed+=("semgrep")
	if [ ${#failed[@]} -gt 0 ]; then
		printf 'security: failed: %s\n' "${failed[@]}" >&2
		return 1
	fi
	echo "security: all scanners passed"
}

case "${1:-}" in
run) run ;;
fetch) fetch ;;
*) echo "usage: bash scripts/app-security.sh run|fetch" >&2; exit 2 ;;
esac
