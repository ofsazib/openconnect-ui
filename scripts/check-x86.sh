#!/usr/bin/env bash
# `make typecheck`'s Intel step: cargo check of the workspace (every target, every feature) for
# x86_64-apple-darwin, so code that compiles on arm64 but not on x86_64 fails the gate. Build-only:
# tests run on the host only.
#
# usage: bash scripts/check-x86.sh [--manifest-path <Cargo.toml>]
#   (--manifest-path: tests point it at a planted crate; make passes no argument)
# The target check passes only when `rustup target list --installed` exits 0 and prints a line
# exactly `x86_64-apple-darwin`; anything else (missing line, another name, rustup failing or
# absent) prints what to run and exits 2 before cargo runs.
# Exit: cargo's status; 2 usage or the target not installed.
set -uo pipefail

TARGET=x86_64-apple-darwin
usage() {
	echo "usage: bash scripts/check-x86.sh [--manifest-path <Cargo.toml>]" >&2
	exit 2
}

manifest=()
case $# in
0) ;;
2) [ "$1" = --manifest-path ] && [ -n "$2" ] || usage
	manifest=(--manifest-path "$2") ;;
*) usage ;;
esac

installed=$(rustup target list --installed 2>/dev/null)
status=$?
found=0
if [ "$status" -eq 0 ]; then
	while IFS= read -r line; do
		[ "$line" = "$TARGET" ] && found=1
	done <<<"$installed"
fi
if [ "$found" -ne 1 ]; then
	echo "check-x86: the $TARGET target is not installed: run make host-tools (rustup toolchain install reads rust-toolchain.toml)" >&2
	exit 2
fi

cargo check --workspace --all-targets --all-features --locked --target "$TARGET" ${manifest[@]+"${manifest[@]}"}
