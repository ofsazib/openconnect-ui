# 047 — implementer round 1e (coverage profile merge; screenshots; F1 run)

run: quick · risk: normal · mode: build · resume: 1f4e2948 (dev merged in b743f289) · plan: `047-log-plan.md` (addendum _coverage profile merge_)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| cargo-llvm-cov 0.9.2 source (`src/main.rs` `LLVM_PROFILE_FILE`, `src/report.rs` `merge_profraw`, `--failure-mode`) | — | — |
| `llvm-profdata merge -sparse -failure-mode=all` over 2619 leftover `.profraw` of the main checkout (2026-12-02 run) | 0, no warning | — |
| `llvm-profdata merge` over copies of a real `.profraw` cut at 8 / 40 / 100 / 1000 / half / size − 8 bytes, a zero-filled copy, an all-zero-but-header copy, an empty file | cut copies: "file header is corrupt"; zero-filled: "unrecognized … encoding format"; zero body: "raw profile version mismatch"; empty: no warning; default mode: stops at the first ("no profile can be merged"); `all` with only bad inputs: exit 1 | — |
| SIGKILL-during-exit loop (400 runs of an instrumented 3000-function program) | 0 corrupt files (kill window not hit) | — |
| `make x CMD="node --test scripts/tests/app-test.test.mjs scripts/tests/coverage-merge-check.test.mjs"` | 0 (23/23) | fa508701 (= tree) |
| real tools: `cargo llvm-cov clean --workspace && cargo llvm-cov nextest -p ocui-test-support --all-features --locked --no-report`; then `cargo llvm-cov report --locked --failure-mode all --ignore-filename-regex … --lcov` with 1 and 2 planted 40-byte profiles; `node scripts/coverage-merge-check.mjs` | nextest 0 (29/29); 1 planted: report 0, lcov 13 `SF:`, check 0 naming the file; 2 planted: report 0, check 1 | fa508701 (= tree) |
| `make x CMD="cargo fmt --all --check && cargo clippy -p helper --all-targets --all-features --locked -- -D warnings && cargo nextest run -p helper --all-features --locked -E 'binary(killswitch_e2e) \| binary(lifecycle) \| binary(hostile) \| binary(otp_e2e) \| binary(round_trip) \| binary(subscribe_e2e) \| binary(self_removal_e2e) \| binary(tunnel_e2e)'"` | 0 (72/72, 11 s) | fa508701 (= tree) |
| `OCUI_WRITE_SCREENSHOTS=1 make x CMD="… write_readme_screenshots … && … screenshot_data_is_the_demo_profile_only"` | 0 (1/1 each); the 4 PNGs byte-identical (the demo popover is Disconnected; 045.02's card details show only when connected, failed or reconnecting) | 1f4e2948 |
| README / user-guide popover text vs code (`Install the Helper to connect`, `Helper install failed (exit`, `View logs`, `Quit`, `ROW_DISCONNECT`, `card_switch`) | all present in `crates/core/src/ui_model/` | 1f4e2948 |
| `make x CMD="node --test scripts/tests/oss-files.test.mjs scripts/tests/readme.test.mjs scripts/tests/third-party-notices.test.mjs scripts/tests/release-workflow.test.mjs"` | 0 (420/420) | fa508701 (= tree) |
| `node scripts/claims-scan.mjs` | 0 | fa508701 (= tree) |
| `node scripts/merge-recheck.mjs --pre-review` | 0 `continue` | fa508701 (= tree) |
| `gh workflow run check.yml --ref task/047-open-source-readiness` → run 47893025850 (headSha fa508701f957bc2dd8763c4d9e0bee92fe4ca918 = pushed HEAD); `gh run watch --exit-status`; `gh run view --json jobs`; `--log-failed` | 1: `app` success (every step); `coverage` failure at `unit and integration tests under cargo llvm-cov (lcov; no 80 % gate)`: `2403 tests run: 2402 passed (13 slow), 1 failed`: `helper::xpc_e2e commands_over_xpc`, panic `crates/helper/tests/xpc_e2e.rs:482` (the Helper log, read right after the oversize row's probe ended, ends at that row's `hello_accepted`, no `envelope_refused` yet); report, merge check and upload not reached | fa508701 |

Files edited: `scripts/app-test.sh`, `scripts/coverage-merge-check.mjs` (new), `scripts/tests/app-test.test.mjs`, `scripts/tests/coverage-merge-check.test.mjs` (new), `crates/helper/tests/common/mod.rs`, `CONTRIBUTING.md`, `docs/03-backlog/tasks/tooling/047-log-plan.md` (4 Test rows, addendum).

## Not run

| what | why |
| --- | --- |
| F1 gate green; merge check and Codecov upload on the runner | run 47893025850: new failure outside this task's scope (`helper::xpc_e2e commands_over_xpc`, file untouched by 047, not KF-020/KF-021, not a `Conn` user) failed the test step first; stopped per the spawn rule |
| binary of pid 72527 (run 47879740155) | not recoverable: nextest logs no child pids, the run keeps no `.profraw`, the module signature is build-specific |
| final writing run (`make test`), preflight, test-related, `make check` | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| partial `.profraw` fails the whole merge | child made to exit, then killed during its at-exit profile write | every `.kill()` / SIGKILL / SIGTERM / `bootout` site in `crates/*/tests` and `crates/test-support/src`: only `helper/tests/common/mod.rs` `Conn::drop` closes stdin and kills at once; `single_instance` `Kids`, `tray_quit`, `perf_check`, `profiles_startup`, `killswitch_e2e`, launchd `bootout` kill a running process or after a timeout | `Conn::drop` waits ≤ 5 s; 8 binaries, 72 tests |
| merge failure mode | coverage merges in the repo | `app-test.sh --lcov` (CI job): `--failure-mode all` + check; `app-test.sh` default (`make check`): kept `any` (the local gate stays strict) | 10 `check:` rows + CLI rows; 6 `--lcov` outcome rows |

## Notes

| line | cleared by |
| --- | --- |
| `coverage-merge-check.mjs:2-8` skips an unreadable `.profraw` with a `warning:` line; passes only for ≤ 1 partial-profile reason and a well-formed lcov | real-tool smoke (1 / 2 planted); `check:` rows; `UNREADABLE_REASONS` / `MAX_UNREADABLE` row |
| `app-test.sh:9-15` header | `app-test.test.mjs` call-order row |
| `CONTRIBUTING.md` _Coverage in CI_ added sentence | same rows |
| `common/mod.rs` `Conn::drop` docstring | helper rows above; mechanism per the plan addendum (likeliest source, not proven for pid 72527) |
| For the orchestrator (blocked) | Run 47893025850, job `coverage`, step `unit and integration tests under cargo llvm-cov (lcov; no 80 % gate)`: `helper::xpc_e2e commands_over_xpc` (`crates/helper/tests/xpc_e2e.rs:482`, `assert!(log.contains("envelope_refused") && …)`) reads `j.job.stderr()` once right after the last (oversize) probe returns; the Helper logs `envelope_refused` after closing that connection, so under load the line is not there yet. A test race in a file this task doesn't touch; the likely fix is to wait for the line (as `common::Helper::stderr_with` does) before asserting. Needs a scope decision; after it, re-dispatch to prove the merge check (Step 6b) |
