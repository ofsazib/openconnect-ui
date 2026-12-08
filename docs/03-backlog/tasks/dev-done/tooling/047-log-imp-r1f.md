# 047 — implementer round 1f (xpc_e2e log race; Settings screenshots after 045.03; F1 run)

run: quick · risk: normal · mode: build · resume: 800bdb84, then 71cd8c01 (dev 045.03 merged in 0508da70) · plan: `047-log-plan.md` (addendum _xpc_e2e log race_)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy -p helper --all-targets --all-features --locked -- -D warnings && cargo nextest run -p helper --all-features --locked -E 'binary(xpc_e2e)'"` | 0 (13/13) | 800bdb84 + uncommitted (`xpc_e2e.rs` only; = d56a5ab4's file) |
| `OCUI_WRITE_SCREENSHOTS=1 make x CMD="… write_readme_screenshots … && … screenshot_data_is_the_demo_profile_only"` | 0 (1/1 each); `settings-{dark,light}.png` changed (045.03 layout), `popover-*.png` byte-identical | 71cd8c01 + uncommitted |
| README / user-guide Settings text vs code (`Profiles tab`, `General → Command-line tool`, `Uninstall OpenConnect UI…`, `Open at login`, `Needs approval`, `Installed, version`, `Not installed`) | all present (`crates/core/src/{settings_model,helper_setup,uninstall,login_item}`; the Profiles tab in the rendered PNG) | 71cd8c01 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 `continue` | d56a5ab4 |
| `gh workflow run check.yml --ref task/047-open-source-readiness` → run 47901890407 (headSha d56a5ab4dd386c5bd04a132d62b6e13528a58425 = pushed HEAD); `gh run watch --exit-status`; `gh run view --json jobs`; `gh run view --log` | run `success`: `app` success (every step); `coverage` success: `2425 tests run: 2425 passed (9 slow), 4 skipped`, `Finished report saved to lcov.info`, `coverage-merge-check` passed with no `coverage:` line (no unreadable profile); upload step `success`: Codecov CLI found `lcov.info`, then "Upload queued for processing failed: {"message":"Token required - not valid tokenless upload"}" (warning only, `fail_ci_if_error: false`) | d56a5ab4 |

Files edited: `crates/helper/tests/xpc_e2e.rs`, `docs/assets/settings-{dark,light}.png`, `docs/03-backlog/tasks/tooling/047-log-plan.md` (Test row, addendum, F1 / AC 5 / §8 / §13 statuses).

## Not run

| what | why |
| --- | --- |
| final writing run (`make test`), preflight, test-related, `make check` locally | run level quick; the dispatched `app` job ran `make check` green at d56a5ab4 |
| an accepted Codecov upload | needs the human repo setting Global Upload Token = Not required (Known limit 8, QA) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| `commands_over_xpc` read the Helper log once, before the refusal line | positive assertion on the Helper log read once after a probe ends | every `.stderr()` read in `crates/helper/tests/*.rs` (table in the plan addendum): `forked_child_is_not_served` (fixed 500 ms sleep before a positive count) — fixed; the rest wait already, assert only negatives, read after the Helper exited, or use the log only in a failure message | both use the shared `LaunchdJob::wait_stderr(…, WAIT)`; `xpc_e2e` 13/13 locally, whole suite green on the runner |

## Notes

| line | cleared by |
| --- | --- |
| `xpc_e2e.rs` comments: the Helper logs the refusal / the parent's `pong` after the probe can end | run 47893025850 log (no `envelope_refused` when read); the wait makes the assertion independent of that order |
| Known limit 8 seen live | the run's upload step: Codecov refused the tokenless upload, the job stayed green (G1 `fail_ci_if_error: false`) |
| For the orchestrator | F1 gate met: run 47901890407, both jobs green, merge check passed, upload step success with a warning. Remaining human item: set Codecov Global Upload Token = Not required so `dev` / `main` uploads land |
