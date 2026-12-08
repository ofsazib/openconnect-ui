# 047 — implementer round 1d (scope change KF-020, KF-021; F1 run)

run: quick · risk: normal · mode: build · resume: 5ba2bde0 · plan: `047-log-plan.md` (addendum _scope change (KF-020, KF-021)_)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `gh run view 47815655500 --log-failed`, `--log` (root-cause reading; image `macos-26-arm64` 20261130.0538.1) | 0 | 5ba2bde0 |
| `make -n bundle` (host GNU Make 3.81), before the fix | 0: the cargo line holds `$(for t in …)` unexpanded, no `--target` (same as the runner) | 5ba2bde0 |
| `make -n bundle` with `RELEASE_ARCH` unset / `arm64` / `x86_64` / `bogus` / `"arm64 x86_64"`, on the command line and in the env | 0: `--target aarch64-apple-darwin --target x86_64-apple-darwin` / aarch64 only / x86_64 only / both / aarch64 | 5ba2bde0 + uncommitted |
| `make bundle RELEASE_ARCH=bogus`; `make bundle RELEASE_ARCH="arm64 x86_64"` | 2 both, `release_archs: RELEASE_ARCH=… is not arm64 or x86_64`, before cargo | 5ba2bde0 + uncommitted |
| `PERF_SETTLE_SECS=5 PERF_WINDOW_SECS=3 bash scripts/app-perf.sh target/debug/agent …`; then settle 5 and 15 with window 10 | 1: CPU mean 1.07 % (settle 5); 0.45 % (settle 5, window 10); 0.00 % (settle 15) | 5ba2bde0 |
| library-validation probe in a temp dir (cc program + dylib, ad-hoc, runtime) | runtime-signed: 134 (dyld "different Team IDs"); control without runtime: 0 | — |
| `codesign -d --verbose=2 <app> 2>&1 \| flags_of` under `pipefail`, 300 runs: Calculator.app; small ad-hoc app under 14 CPU burners (6×300) | old `flags_of`: Calculator 300/300 `PIPESTATUS 141 0`; small app 1/1800 failed. New: Calculator 300/300 `0 0` | 5ba2bde0 + uncommitted |
| slow-writer pipeline (`echo CD; sleep 0.3; echo …`) `\| flags_of`, old vs new lib.sh | old 141, new 0 | 5ba2bde0 + uncommitted |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent -p helper --all-targets --all-features --locked -- -D warnings"` | 0 | f8b01918 (= tree) |
| `make x CMD="cargo nextest run --workspace --all-features --locked -E 'binary_id(agent::release_check) \| binary_id(agent::build_config) \| (binary_id(agent::perf_check) & test(=perf_idle_debug_agent_cpu_within_budget)) \| binary_id(helper::round_trip) \| binary_id(helper::agent_e2e) \| (binary_id(helper::openconnect_bundle) & test(=runtime_signed_copy_needs_library_validation_off))'"` | 0 (60/60) | f8b01918 (= tree) |
| `make x CMD="node --test scripts/tests/release-targets.test.mjs"`; `cargo nextest run -p ocui-test-support -E 'test(=make_runs_the_shipped_build_check_in_check_and_bundle)'` | 0 (27/27; 1/1) | f8b01918 (= tree) |
| `make x CMD="node --test scripts/tests/oss-files.test.mjs scripts/tests/readme.test.mjs"` | 0 (77/77) | f8b01918 (= tree) |
| `node scripts/claims-scan.mjs` | 0 | f8b01918 (= tree) |
| `node scripts/merge-recheck.mjs --pre-review` | 0 `merge-dev`: origin/dev d44fa93a (045.02) changed `crates/agent/src/ui/{controller,popover_view,tray}.rs`, `crates/agent/tests/{helper_setup_flow,reconnect_flow,settings_flow,trust_flow}.rs`, `crates/core/src/{popover,traffic}/{mod,tests}.rs`, `crates/core/src/ui_model/{action,card_detail_tests,card_tests,hotkey_tests,mod,reconnect_tests,tests,text,view}.rs`; `known-failures.md`, `app.md` | f8b01918 |
| `gh workflow run check.yml --ref task/047-open-source-readiness` → run 47879740155 (headSha f8b01918a4bc9b03df50abc0c359bcb77d476abd = pushed HEAD); `gh run watch --exit-status`; `gh run view --json jobs`; `--log-failed` | 1: `app` success (every step); `coverage` failure at `unit and integration tests under cargo llvm-cov (lcov; no 80 % gate)` after `2374 tests run: 2374 passed (9 slow), 4 skipped`: `llvm-profdata merge`: `target/llvm-cov-target/openconnect-ui-72527-11244550959392678836_2.profraw: invalid instrumentation profile data (file header is corrupt)`, `error: no profile can be merged`; upload step `skipped` | f8b01918 |

Files edited: `Makefile`, `packaging/lib.sh`, `crates/agent/tests/{build_config,perf_check,release_check}.rs`, `crates/helper/tests/{agent_e2e,round_trip,openconnect_bundle}.rs`, `CONTRIBUTING.md`, `docs/03-backlog/known-failures.md` (KF-020, KF-021 closed), `docs/03-backlog/tasks/tooling/047-log-plan.md` (5 Test rows, F1 row status, addendum).

## Not run

| what | why |
| --- | --- |
| F1 gate green (`coverage` job, Codecov upload) | run 47879740155: new failure outside KF-020/KF-021, the lcov profile merge (corrupt `.profraw`); first reached in this run (in 47815655500 the test step failed before merging). Stopped per the spawn rule (`blocked`) |
| final writing run (`make test`) | `merge-dev` (origin/dev moved, 045.02); run level quick |
| preflight, test-related, `make check` | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| KF-020 version literal | test comparing a crate version with a literal | `grep -rn '0\.1\.0' crates --include='*.rs'`: `core/src/ipc/message.rs:726`, `core/src/helper_setup/tests.rs:233-248`, `agent/src/ui/settings_view.rs:4069-4082`, `agent/src/runtime/link.rs:335`, `perf_check.rs:851` are fixture values they build themselves, not the crate version | the 2 tests fixed |
| KF-021a shell `$(…)` in a recipe read by `make -n` | recipe text asserted through `make -n` | `grep -n '\$\$(' Makefile` (lines 24, 58, 64, 66, 87, 176-186: none read by a `make -n` test for their expansion); `helper_imports.rs` `make_runs_the_shipped_build_check_in_check_and_bundle` (checks only the line prefix) | `bundle` line fixed; table over `RELEASE_ARCH` (3 rows) + no `$` in the line |
| KF-021d early-exit reader under `pipefail` | pipeline reader exiting before a multi-write writer ends | every pipefail script (32) for `\| grep -q`, `\| head`, `\| awk … exit`, lib.sh functions fed by a command: only `dmg.sh:29` has a multi-write writer (`codesign` stderr, unbuffered); `check-release.sh:98`, `lib.sh:166-174` read `printf` of a variable (one write); `worktree-env.sh:336` (`cut` block-buffered, one write); `check-tools.sh:56` (`\|\| true`) | `flags_of` fixed; `flags_of_reads_the_whole_report` (5 rows) |
| KF-021c OS capability | test of an OS enforcement | the only library-validation refusal test (`grep -rn disable-library-validation crates/*/tests`) | gated on the probe; probe control asserted |
| KF-021b decaying `%cpu` | real-Agent CPU assertion after a short settle | `perf_fails_on_the_busy_agent` (asserts > 0.50 %, a short settle only helps it) | idle settle 30 s |

## Notes

| line | cleared by |
| --- | --- |
| `packaging/lib.sh` `flags_of` reads to the end; first CodeDirectory line with flags | `flags_of_reads_the_whole_report` rows "slow writer", "two CodeDirectory lines" |
| `build_config.rs` comment: `-n` prints a shell `$(…)` unexpanded under every GNU Make | GNU Make manual (`-n` prints recipes without running them); host 3.81 and runner output |
| `perf_check.rs` docstring: settle = `make perf`'s 30 s; observed values | `scripts/app-perf.sh` `knob PERF_SETTLE_SECS 30`; measurements in _Commands run_ |
| `openconnect_bundle.rs` comment / CONTRIBUTING: the runner does not enforce library validation; refusal half runs where the probe shows enforcement | run 47815655500 (`loaded without disable-library-validation`); run 47879740155 (test passes there); local probe 134 |
| `known-failures.md` KF-020, KF-021 closed | run 47879740155: `app` green; `coverage` 2374/2374 tests pass |
| §8 Known limits text (for the human to add) | "Known limits (scope change KF-021): on GitHub's macOS runners dyld does not enforce library validation, so `runtime_signed_copy_needs_library_validation_off` checks only the entitled copy there; its refusal half runs where a probe (a cc-built program and dylib) shows enforcement, as on a Mac with default security settings. The idle-CPU test waits `make perf`'s 30 s settle (about 40 s per run). `make -n bundle` prints the targets of `RELEASE_ARCH` filtered to `arm64` / `x86_64`; any other value prints both triples there, while a real `make bundle` refuses it before cargo." |
| For the orchestrator (blocked) | Run 47879740155, job `coverage`, step `unit and integration tests under cargo llvm-cov (lcov; no 80 % gate)`: all tests pass, then `cargo llvm-cov` fails merging profiles: one `.profraw` with a corrupt header (pid 72527, merge-pool suffix `_2`; a process ending mid-write, e.g. killed or exiting while another process of the same binary writes the same pool file). The `app` job's `make check` (same llvm-cov run with `--fail-under-lines 80`) merged fine in the same run, so it looks intermittent. Options: a rerun; or a fix in `scripts/app-test.sh --lcov` (e.g. tolerate an unreadable `.profraw` if cargo-llvm-cov has an option for that, or an `LLVM_PROFILE_FILE` pattern without the merge pool); needs a decision since it's outside KF-020/KF-021 |
| For the orchestrator (merge) | `merge-dev`: origin/dev d44fa93a (045.02, popover connection details) — expect a conflict on `known-failures.md` (dev reformatted the table and added its own KF-019 = our KF-019, same pin-project-lite issue); after the merge re-render the popover screenshots and recheck README / user-guide popover text, as in r1c |
