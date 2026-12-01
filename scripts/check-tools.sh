#!/usr/bin/env bash
# Checks that each named host tool is installed at its pinned version (tools.versions).
#
# usage: bash scripts/check-tools.sh <tool>...
#
# Tools (closed table below): rust, cargo-nextest, cargo-llvm-cov, cargo-audit, cargo-deny, bacon,
# gitleaks, osv-scanner, semgrep, node. The version is the first `N.N.N` token (an optional
# leading `v`) on the first line of the tool's version command. Exact match, except node, which
# must be at least NODE_MIN.
# Exit: 0 all present at their version; 1 a tool missing or at another version, printing
# `<tool> <version> is needed: <install command>` (and the version found); 2 an unknown tool name
# or no argument.
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
# shellcheck source=/dev/null
source "$ROOT/tools.versions"

# tool → version command | wanted version | install command
spec() {
	case "$1" in
	rust) echo "rustc --version|$RUST_VERSION|rustup toolchain install (reads rust-toolchain.toml; needs rustup from https://rustup.rs)" ;;
	cargo-nextest) echo "cargo nextest --version|$CARGO_NEXTEST_VERSION|cargo install --locked cargo-nextest@$CARGO_NEXTEST_VERSION" ;;
	cargo-llvm-cov) echo "cargo llvm-cov --version|$CARGO_LLVM_COV_VERSION|cargo install --locked cargo-llvm-cov@$CARGO_LLVM_COV_VERSION" ;;
	cargo-audit) echo "cargo audit --version|$CARGO_AUDIT_VERSION|cargo install --locked cargo-audit@$CARGO_AUDIT_VERSION" ;;
	cargo-deny) echo "cargo deny --version|$CARGO_DENY_VERSION|cargo install --locked cargo-deny@$CARGO_DENY_VERSION" ;;
	bacon) echo "bacon --version|$BACON_VERSION|cargo install --locked bacon@$BACON_VERSION" ;;
	gitleaks) echo "gitleaks version|$GITLEAKS_VERSION|brew install gitleaks (or the v$GITLEAKS_VERSION release from https://github.com/gitleaks/gitleaks/releases)" ;;
	osv-scanner) echo "osv-scanner --version|$OSV_SCANNER_VERSION|brew install osv-scanner (or the v$OSV_SCANNER_VERSION release from https://github.com/google/osv-scanner/releases)" ;;
	semgrep) echo "semgrep --version|$SEMGREP_VERSION|pipx install semgrep==$SEMGREP_VERSION" ;;
	node) echo "node --version|$NODE_MIN|brew install node (Node $NODE_MIN or later)" ;;
	*) return 1 ;;
	esac
}

[ $# -gt 0 ] || {
	echo "usage: bash scripts/check-tools.sh <tool>..." >&2
	exit 2
}
for tool in "$@"; do
	spec "$tool" >/dev/null || {
		echo "check-tools: unknown tool '$tool'" >&2
		exit 2
	}
done

status=0
for tool in "$@"; do
	IFS='|' read -r cmd want install <<<"$(spec "$tool")"
	read -r -a argv <<<"$cmd"
	if ! command -v "${argv[0]}" >/dev/null 2>&1; then
		echo "$tool $want is needed: $install (not installed)" >&2
		status=1
		continue
	fi
	first=$("${argv[@]}" 2>/dev/null | head -n 1 || true)
	found=""
	for word in $first; do
		word=${word#v}
		if [[ $word =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
			found=$word
			break
		fi
	done
	if [ "$tool" = node ]; then
		if [ -z "$found" ] || [ "${found%%.*}" -lt "$want" ]; then
			echo "$tool $want or later is needed: $install (found: ${found:-none})" >&2
			status=1
		fi
	elif [ "$found" != "$want" ]; then
		echo "$tool $want is needed: $install (found: ${found:-none})" >&2
		status=1
	fi
done
exit "$status"
