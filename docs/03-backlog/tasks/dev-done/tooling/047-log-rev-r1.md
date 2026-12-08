# 047 — review round 1

verdict: PASS
mode: normal
pass_sha: 0982c632c736d08881507310d7a9d63aa04bd398

run: quick · risk: normal · round 1 · base origin/dev. Full gate not run, by policy; scoped to the diff. test-related not run (run: quick, spawn rule).

## 4.0 reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## New tests (4.1)

| set | result |
| --- | --- |
| node: oss-files, readme, third-party-notices, app-test, coverage-merge-check, release-workflow | 443/443 pass |
| node: release-targets (Makefile `bundle` touched) | 27/27 pass |
| `cargo fmt --check`, `cargo clippy -p agent -p helper --all-targets --all-features -D warnings` | 0 |
| nextest: screenshots + render_tests, build_config perf_selftest, release_check flags_of, perf_idle (39.5 s), openconnect_bundle runtime_signed (refusal half ran: this host enforces LV), round_trip / agent_e2e version, whole xpc_e2e binary | 24/24 pass |
| `workflow-lint.mjs .github/workflows`; `third-party-notices.mjs --check`; actionlint; lychee --offline (7 files); `make security` | `3 files ok`; 0; 0; 0 errors; `all scanners passed` |
| AC 6 removed-README-lines check | 3 missing = the E1 walking-skeleton lines only |
| AC 7 email / host greps over added files | emails only `x@host.tld` (test fixture, impl log); hosts: github, shields, codecov, brew.sh, rustup.rs, contributor-covenant, conventionalcommits, infradead |
| F1 gate | run 47901890407 at d56a5ab4: success, `app` and `coverage` success; HEAD differs from d56a5ab4 only in 4 task-log docs |

4.2: not run (run: quick).

## Findings

None blocking.

## Coverage merge-check tolerance (orchestrator question)

Judgement: it does not hide real failures. Test failures exit before the report (`cargo llvm-cov nextest … --no-report || exit $?`); `make check` keeps `--failure-mode any`; the tolerance drops at most one truncated profile's coverage and fails on a second, on any other per-file reason, on a merge with no readable profile (report exit 1) and on an empty or unended lcov. Real llvm-profdata 1.100 output (stderr to a file) is exactly `warning: <file>.profraw: invalid instrumentation profile data (file header is corrupt)`, no colour; under `-failure-mode=all` every per-input failure goes through that one warning shape.

| probe (`check(stderr, lcov)`) | result |
| --- | --- |
| one partial | ok, named |
| two partial | refused |
| same file reported twice | refused (counted 2) |
| version mismatch reason | refused |
| no warnings, valid lcov | ok |
| `SF:` with no `end_of_record` | refused |
| CRLF line / indented / ANSI-coloured / `error:`-prefixed warnings (x2) | ok, ignored (not parsed) — see note N1 |
| real llvm-profdata: good + 40-byte + 1000-byte cut copies, `-failure-mode=all` | exit 0, two `warning: … (file header is corrupt)` lines in the parsed shape |

## Probes (new)

| probe | result |
| --- | --- |
| G1: job `if: false` | refused `jobs.coverage.if` |
| G1: step `env: CODECOV_TOKEN` on upload | refused `steps[3].env` |
| G1: step `continue-on-error` on upload | refused |
| G1: job `strategy.matrix` | refused |
| G1: check.yml renamed check.yaml | refused (codecov not allowed outside check.yml) |
| G1: coverage job copied to other.yml | refused |
| G1: unchanged | `3 files ok` |
| `make -n bundle RELEASE_ARCH=` "" / arm64 / x86_64 / bogus / "arm64 x86_64"; env `RELEASE_ARCH=arm64` | both / aarch64 / x86_64 / both / aarch64 / aarch64 (bogus and the pair are refused by `release-triples.sh` on the recipe's line 2 in a real run; release-targets 27/27) |
| sibling early-exit readers of a line-by-line writer under pipefail (`codesign … \|`) | only `dmg.sh:29` → `flags_of` (fixed); lib.sh:174/178 read a `printf` of a small string (no SIGPIPE risk) |
| `crates/it/Cargo.lock` diff | only agent, ocui-core 0.1.3→0.1.4, pin-project-lite 0.2.19, serde_json 1.0.157 |
| Settings screenshot (light) | demo Profile `Example VPN` / `vpn.example.com` / `demo` only |

## Notes (non-blocking)

- N1 accept: `coverage-merge-check.mjs` ignores a stderr line about a `.profraw` that does not parse as `warning: <file>.profraw: <reason>` (indented, coloured, `error:`). Real output was probed to be the parsed shape, so this is theoretical; a tighter form would refuse any unparsed line containing `.profraw`. Flag: a CI check's default branch.
- N2 accept: `runtime_signed_copy_needs_library_validation_off` skips its refusal half on hosts whose dyld doesn't enforce LV (GitHub runners), per the human-approved KF-021 scope; the probe's control run must pass, and locally the half runs. Flag: a guard test gated by a probe.
- N3 accept: `perf_idle_debug_agent_cpu_within_budget` now takes ~40 s (30 s settle = `make perf`'s default; budget unchanged).

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin`; `git pull` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc …` | 1 (reuse: no) |
| `make x CMD="node --test scripts/tests/{oss-files,readme,third-party-notices,app-test,coverage-merge-check,release-workflow}.test.mjs"` | 0 |
| `node scripts/release/workflow-lint.mjs .github/workflows` | 0 |
| `node scripts/third-party-notices.mjs --check` | 0 |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent -p helper … && cargo nextest run -p agent -p helper … (24 tests)"` | 0 |
| `make x CMD="cargo nextest run -p helper … --no-capture -E 'test(runtime_signed_copy_needs_library_validation_off)'"` | 0 |
| `node --test scripts/tests/release-targets.test.mjs`; `make -n bundle` × 6 | 0 |
| `actionlint .github/workflows/*.yml`; `lychee --offline …` | 0; 0 |
| node probes of `coverage-merge-check.mjs` `check()`; real `llvm-profdata merge -failure-mode=all` | 0 |
| workflow-lint G1 probes on temp copies (7) | as tabled |
| `node scripts/claims-scan.mjs` | 0 (223 lines; new claims checked against code/probes) |
| `make security` | 0 |
| `gh run view 47901890407 --json …` | 0 |
