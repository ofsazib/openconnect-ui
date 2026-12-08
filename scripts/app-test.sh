#!/usr/bin/env bash
# The app's test runs, called by `make test` / `make test-related` through
# scripts/write-test-evidence.mjs (which reads the JUnit report this copies to .test-evidence-raw.xml).
#
# usage: bash scripts/app-test.sh                       whole suite: nextest under cargo llvm-cov
#                                                       (80 % lines; platform/ and main.rs not counted),
#                                                       then doctests, then the node script tests
#        bash scripts/app-test.sh --related <filterset>   nextest on the selected crates (no coverage)
#        bash scripts/app-test.sh --lcov <path>           whole suite: nextest under cargo llvm-cov with the
#                                                       same arguments minus the 80 % gate (--no-report),
#                                                       then `cargo llvm-cov report --failure-mode all`
#                                                       writes lcov to <path> and
#                                                       scripts/coverage-merge-check.mjs checks its stderr
#                                                       and <path> (at most one partial profile skipped);
#                                                       no doctests, no node tests, no JUnit copy (the CI
#                                                       coverage job, task 047)
# TEST_THREADS (from scripts/check-workers.sh): the nextest thread count; empty keeps its default.
# Without cargo-nextest the whole-suite run falls back to cargo test under llvm-cov, with a
# warning, and writes no JUnit report (so no evidence report). Exit: the first non-zero status.
set -uo pipefail

RAW=.test-evidence-raw.xml
threads=()
[ -z "${TEST_THREADS:-}" ] || threads=(--test-threads "$TEST_THREADS")

first_fail() {
	for s in "$@"; do [ "$s" -eq 0 ] || return "$s"; done
	return 0
}

if [ "${1:-}" = --related ]; then
	[ $# -eq 2 ] || { echo "usage: bash scripts/app-test.sh [--related <filterset> | --lcov <path>]" >&2; exit 2; }
	cargo nextest run --workspace --all-features --locked -E "$2" ${threads[@]+"${threads[@]}"}
	status=$?
	cp target/nextest/default/junit.xml "$RAW" 2>/dev/null || true
	exit "$status"
fi
USAGE="usage: bash scripts/app-test.sh [--related <filterset> | --lcov <path>]"
run=(--workspace --all-features --locked)
ignore=(--ignore-filename-regex '(/platform/|/main\.rs$)')
base=("${run[@]}" "${ignore[@]}")
if [ "${1:-}" = --lcov ]; then
	[ $# -eq 2 ] && [ -n "$2" ] || { echo "$USAGE" >&2; exit 2; }
	# --no-report keeps old profiles (it implies --no-clean), so the clean a plain run does comes first.
	cargo llvm-cov clean --workspace || exit $?
	cargo llvm-cov nextest "${run[@]}" --no-report ${threads[@]+"${threads[@]}"} || exit $?
	report_log=$(mktemp) || exit 1
	cargo llvm-cov report --locked --failure-mode all "${ignore[@]}" --lcov --output-path "$2" 2>"$report_log"
	report=$?
	cat "$report_log" >&2
	[ "$report" -eq 0 ] || { rm -f "$report_log"; exit "$report"; }
	node scripts/coverage-merge-check.mjs "$report_log" "$2"
	merged=$?
	rm -f "$report_log"
	exit "$merged"
fi
[ $# -eq 0 ] || { echo "$USAGE" >&2; exit 2; }

coverage=("${base[@]}" --fail-under-lines 80)
if command -v cargo-nextest >/dev/null 2>&1; then
	bash scripts/check-tools.sh cargo-nextest || exit 1
	cargo llvm-cov nextest "${coverage[@]}" ${threads[@]+"${threads[@]}"}
	tests=$?
	cp target/llvm-cov-target/nextest/default/junit.xml "$RAW" 2>/dev/null || cp target/nextest/default/junit.xml "$RAW" 2>/dev/null || true
else
	bash scripts/check-tools.sh cargo-nextest 2>&1 | sed 's/^/warning: /' >&2
	echo "warning: running cargo test instead; no evidence report is written" >&2
	cargo llvm-cov "${coverage[@]}"
	tests=$?
fi
cargo test --doc --workspace --all-features --locked
docs=$?
node --test 'scripts/tests/*.test.mjs'
scripts=$?
first_fail "$tests" "$docs" "$scripts"
