#!/usr/bin/env bash
# G5 on the release Helper (task 030.02): `make helper-imports` (a `make check` step) and
# `make bundle` (after its cargo build, before packaging/bundle.sh joins the slices).
#
# usage: bash scripts/helper-imports.sh              cargo build --release --locked -p helper for
#                                                    aarch64-apple-darwin and x86_64-apple-darwin,
#                                                    then the check
#        bash scripts/helper-imports.sh --no-build   the check only, of the slices of
#                                                    packaging/lib.sh release_triples (both when
#                                                    RELEASE_ARCH is unset or empty, else only its
#                                                    triple: make bundle built those; task 034.04)
# The check: crates/test-support's `helper-imports` on target/<triple>/release/helper of each
# checked triple (the build form: aarch64-apple-darwin and x86_64-apple-darwin); every slice must pass the closed import, library,
# segment and section lists of crates/test-support/src/helper_imports.rs for a shipped build and
# hold no kernel-entry instruction (svc, syscall, ...) in __TEXT,__text or __TEXT,__stubs.
# Exit: 0 every checked slice passes; 1 a violation, a missing slice or a failed build; 2 usage or
# a RELEASE_ARCH outside lib.sh release_archs with --no-build (before cargo runs).
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1

usage() {
	echo "usage: bash scripts/helper-imports.sh [--no-build]" >&2
	exit 2
}

case $# in
0)
	cargo build --release --locked -p helper --target aarch64-apple-darwin --target x86_64-apple-darwin || exit 1
	triples="aarch64-apple-darwin x86_64-apple-darwin"
	;;
1)
	[ "$1" = --no-build ] || usage
	triples=$(bash packaging/release-triples.sh) || exit 2
	;;
*) usage ;;
esac

slices=()
for t in $triples; do slices+=("target/$t/release/helper"); done
cargo run --locked -q -p ocui-test-support --bin helper-imports -- "${slices[@]}" || exit 1
