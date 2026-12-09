# 047 — implementer round 1c (KF-019 close-out, screenshots, F1 run)

run: quick · risk: normal · mode: build · resume: d9c0411d · plan: `047-log-plan.md` (review passed: `047-log-rev-r1-plan2.md`)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `OCUI_WRITE_SCREENSHOTS=1 make x CMD="cargo nextest run -p agent --all-features --lib --run-ignored only -E 'test(write_readme_screenshots)' && cargo nextest run -p agent --all-features --lib -E 'test(screenshot_data_is_the_demo_profile_only)'"` | 0 (1/1 each; `popover-{dark,light}.png` changed, `settings-*.png` byte-identical) | d9c0411d + uncommitted |
| `make security` (`.security-db` present) | 0: `advisories ok, bans ok, licenses ok, sources ok` for both locks; no `yanked`; osv-scanner `No issues found`; gitleaks, semgrep pass | d9c0411d + uncommitted (= lock content of 9aaa3cef) |
| `make x CMD="node --test scripts/tests/readme.test.mjs scripts/tests/third-party-notices.test.mjs scripts/tests/oss-files.test.mjs"` | 0 (86/86) | d9c0411d + uncommitted (= 9aaa3cef) |
| `node scripts/claims-scan.mjs` | 0 | d9c0411d + uncommitted |
| `node scripts/merge-recheck.mjs --pre-review` | 0 `continue` | d9c0411d + uncommitted |
| `gh workflow run check.yml --ref task/047-open-source-readiness` → run 47815655500 (headSha 9aaa3ceffbefae9f75ee9a5ccb25b6bbda0f9d22 = pushed HEAD); `gh run watch --exit-status`; `gh run view --json jobs`; `gh run view --log-failed` | 1: `make host-tools` passes (KF-017/018 fixed); `app` failure at `make check (includes security)`, `coverage` failure at `unit and integration tests under cargo llvm-cov (lcov; no 80 % gate)`; upload step `skipped` | 9aaa3cef |

Files edited: `README.md` (Usage popover line), `docs/assets/popover-{dark,light}.png`, `docs/03-backlog/known-failures.md` (KF-019 closed; KF-020, KF-021 added), `docs/03-backlog/tasks/tooling/047-log-plan.md` (Test row KF-019; statuses).

## Not run

| what | why |
| --- | --- |
| F1 gate green (`app`, `coverage`, Codecov upload) | run 47815655500: both jobs fail on tests outside the diff (KF-020, KF-021); the upload step never ran |
| `gh workflow run check.yml --ref dev` (confirmation on `dev`) | KF-020 is deterministic from source on `origin/dev` (literal `"0.1.0"` vs workspace 0.1.4); KF-021's files (`crates/agent/tests/{build_config,perf_check,release_check}.rs`, `crates/helper/tests/openconnect_bundle.rs`, `Makefile`, `packaging/`) are untouched by `git diff origin/dev...HEAD`; a ~35 min dev run left to the orchestrator if wanted |
| preflight, test-related, `make check` | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| KF-019 yanked crate | yanked / vulnerable version in a lock file | `Cargo.lock`, `crates/it/Cargo.lock`, `crates/test-support/tests/fixtures/g5-shapes/Cargo.lock` | both real locks at 0.2.19 (a0e278ad); `make security` exit 0 |
| stale popover text after 045.01/045.04 | README / user-guide text describing the popover | README Usage; user guide lines naming `Install the Helper to connect`, `Helper install failed (exit <n>)`, `View logs`, `Quit` (each found in `crates/core/src/ui_model/{text,mod}.rs`, `helper_setup/mod.rs`) | README line narrowed to the card switch (`popover_view.rs` module docs) and rows (`ROW_DISCONNECT`, `ui_model/mod.rs` active row); user guide unchanged |

## Notes

| line | cleared by |
| --- | --- |
| `README.md:62-64` card Connect/Disconnect; click a row to connect; the connected row shows Disconnect | `popover_view.rs` `card_switch` (visible text `Disconnect` when on, else `Connect`); `ui_model/mod.rs` profile rows (`MenuId::Profile`, trailing `text::ROW_DISCONNECT` when active) |
| `known-failures.md` KF-019 closed | `make security` row above |
| `known-failures.md` KF-020, KF-021 | run 47815655500 log (`--log-failed`), panic lines quoted in the rows |
| For the orchestrator | F1 gate blocked outside scope: run 47815655500, `app` step `make check (includes security)` and `coverage` step `unit and integration tests under cargo llvm-cov (lcov; no 80 % gate)` fail on KF-020 (2 tests with a deterministic `0.1.0` literal) and KF-021 (runner-environment tests). Both need tracking tasks or a scope decision before the gate can pass |
