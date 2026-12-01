#!/usr/bin/env bash
# The app's security gate (`make security`) and its database fetch (`make security-db`).
#
# usage: bash scripts/app-security.sh run     offline: gitleaks (every commit + the working tree
#                                             as git lists it, see worktree),
#                                             cargo audit, cargo deny check, osv-scanner
#                                             (each over Cargo.lock and crates/it/Cargo.lock,
#                                             the make it client's own workspace, task 016),
#                                             semgrep (p/owasp-top-ten + p/rust)
#        bash scripts/app-security.sh fetch   network: the RustSec advisory database (for cargo
#                                             audit and cargo deny), the osv-scanner offline
#                                             database, the two semgrep rule packs, and every
#                                             crate in both lock files (cargo fetch, all targets)
#        bash scripts/app-security.sh worktree offline: gitleaks over a copy of the files
#                                             git ls-files --cached --others --exclude-standard
#                                             lists (tracked, and untracked not ignored)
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
	cargo fetch --locked --manifest-path crates/it/Cargo.toml || return 1
	osv-scanner scan source --lockfile Cargo.lock --offline-vulnerabilities --download-offline-databases >/dev/null
	[ $? -le 1 ] || return 1
	for pack in owasp-top-ten rust; do
		curl --fail --silent --show-error --location "https://semgrep.dev/c/p/$pack" -o "$SEMGREP_DIR/$pack.yml" || return 1
	done
	echo "security-db: fetched into $DB/"
}

# The working-tree secret scan. Its input is git's own list: the entries
# `git ls-files --cached --others --exclude-standard` names (tracked, and untracked not ignored by
# .gitignore, .git/info/exclude or the global excludes) that exist on disk are copied, through a
# NUL-separated pipe (no argv), into a private temp directory under $TMPDIR (mode 700); `gitleaks dir` then scans that copy
# with it as cwd, so reported paths stay repo-relative and the tracked .gitleaks.toml applies.
# Symlinks are copied as links and not followed; a directory entry (an untracked nested repository,
# a submodule) is copied empty. A failed copy exits 1 before gitleaks runs. The copy is removed
# when the subshell exits.
worktree() (
	tree=$(mktemp -d "${TMPDIR:-/tmp}/ocui-gitleaks.XXXXXX") || exit 1
	trap 'rm -rf "$tree"' EXIT
	git ls-files -z --cached --others --exclude-standard |
		while IFS= read -r -d '' f; do
			if [ -e "$f" ] || [ -L "$f" ]; then printf './%s\0' "$f"; fi
		done |
		tar --null --no-recursion -T - -cf - |
		tar -xf - -C "$tree" || exit 1
	cd "$tree" || exit 1
	gitleaks dir --no-banner --redact --verbose --exit-code 1 .
)

run() {
	for need in "$ADVISORY/.git" "$SEMGREP_DIR/owasp-top-ten.yml" "$SEMGREP_DIR/rust.yml" "$OSV_SCANNER_LOCAL_DB_CACHE_DIRECTORY"; do
		[ -e "$need" ] || { echo "security: $need is missing: run make security-db first (network)" >&2; return 1; }
	done
	local failed=()
	gitleaks git --no-banner --redact --verbose --exit-code 1 . || failed+=("gitleaks (commits)")
	worktree || failed+=("gitleaks (working tree)")
	cargo audit --db "$ADVISORY" --no-fetch --deny warnings || failed+=("cargo audit")
	cargo audit --db "$ADVISORY" --no-fetch --deny warnings --file crates/it/Cargo.lock || failed+=("cargo audit (crates/it)")
	cargo deny --locked --offline check || failed+=("cargo deny")
	cargo deny --manifest-path crates/it/Cargo.toml --locked --offline check || failed+=("cargo deny (crates/it)")
	# One config for both lock files (task 030.02): crates/it links the Agent library, so its lock
	# holds the same Linux-only crates the root osv-scanner.toml ignores.
	osv-scanner scan source --config osv-scanner.toml --lockfile Cargo.lock --lockfile crates/it/Cargo.lock --offline-vulnerabilities || failed+=("osv-scanner")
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
worktree) worktree ;;
*) echo "usage: bash scripts/app-security.sh run|fetch|worktree" >&2; exit 2 ;;
esac
