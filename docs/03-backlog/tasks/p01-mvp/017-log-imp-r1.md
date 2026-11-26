# 017 — implementation log, round 1

run: quick · mode: build · code commit 3c9a691 (+ comment-only fix in the log commit)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `bash scripts/check-x86.sh` (whole workspace, x86_64-apple-darwin) | 0 | 3c9a691 − uncommitted (same code) |
| `cargo build --release --locked --workspace --target aarch64-apple-darwin --target x86_64-apple-darwin` | 0 | same |
| `bash packaging/bundle.sh` → `check-bundle: ok`; `lipo -archs` agent / helper: `x86_64 arm64`; `vtool -show-build`: `minos 13.0` ×2 each | 0 | same |
| `cargo nextest run -p agent --all-features --test bundle_check` (5 tests) | 0 | same |
| same with `packaging/check-bundle.sh` from HEAD~ (red check) | 100 (`check_bundle_refuses_each_missing_item` FAIL) | same |
| `cargo nextest run -p agent --all-features --test perf_check` (17 tests), twice | 0, 0 | same |
| `cargo nextest run -p agent --all-features -E 'binary(build_config) \| test(perf_selftest) \| test(cli::tests) \| test(tray::tests)'` (13 tests) | 0 | same |
| `cargo fmt --all`; `cargo clippy --workspace --all-targets --all-features -- -D warnings`; same with `--no-default-features` | 0 | same |
| `make perf` (release universal bundle; 30 s + 60 s) | 2 (`make: *** [perf] Error 1`) | 3c9a691 |
| report: `RSS peak 66.8 MB, mean 60.7 MB` · `CPU mean 0.00 %, max 0.00 %` · `perf: FAIL (RSS over budget)` | — | 3c9a691 |
| F2 control, attempt 1 (`PERF_SETTLE_SECS=5`, `PERF_WINDOW_SECS=3`): `make x CMD="cargo nextest run -p agent --all-features --locked --test perf_check -E 'test(perf_idle_debug_agent_cpu_within_budget)'"` ×5 in a row | pass ×5 | 3c9a691 |
| same settings, the script on `target/debug/agent` ×5: parsed CPU mean | 0.00, 0.00, 0.00, 0.00, 0.00 | 3c9a691 |
| manual: busy debug Agent (`OCUI_PERF_SELFTEST_BUSY=1`, 2 s / 3 s) | 1, `CPU mean 65.47 %`, `RSS and CPU over budget` | pre-commit |
| `node scripts/merge-recheck.mjs --pre-review` | 0, `merge-dev` | 3c9a691 |
| `node scripts/claims-scan.mjs` | 0 | 3c9a691 |

Files edited: `rust-toolchain.toml`, `.cargo/config.toml` (new), `Makefile`, `packaging/bundle.sh`, `packaging/check-bundle.sh`, `scripts/check-x86.sh` (new), `scripts/app-perf.sh` (new), `crates/agent/{Cargo.toml,src/cli.rs,src/lib.rs,src/main.rs,src/ui/tray.rs,src/perf_selftest.rs (new)}`, `crates/agent/tests/{bundle_check.rs,perf_check.rs (new),build_config.rs (new)}`, `Cargo.lock` (agent dev-deps `serde_json`, `toml`), `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, tech spec §8.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| final runs on a clean tree (`make x` lint + types + tests, `make security`) | `merge-recheck --pre-review` → `merge-dev` (origin/dev moved: core/helper/agent OTP work, `README.md`, `app.md`, `ui/tray.rs`); left to the _Final runs_ spawn on the merged HEAD |
| F2 control attempt 2 (`PERF_SETTLE_SECS=15`) | not needed: attempt 1 passed 5/5 |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| make child env (000.01.01) | `make` run from a test inherits the parent's `MAKEFLAGS` | every `Command::new("make")` added: `perf_check::make`, `build_config` | both remove `MAKEFLAGS`, `MFLAGS`, `MAKELEVEL` |
| parsed checks of tool output | `lipo`, `vtool`, `launchctl`, `ps`, `rustup` output read by exact field / line | each in `check-bundle.sh`, `app-perf.sh`, `check-x86.sh` | each has a refusal table with a test-defined unknown value (rows G1–G11) |
| bash 3.2 (macOS `/bin/bash`) | scripts run under bash 3.2 | `app-perf.sh`, `check-x86.sh`, `check-bundle.sh` additions (no `wait -n`, no `mapfile`; empty arrays guarded) | tests run them with `/bin/bash` 3.2.57 |
| timing slack (fix during build) | a stub's exit seen late under parallel test load | the quit wait (`+10 s` → `+30 s`), the exits-at-once case (settle 1 → 3 s) | `perf_check` ×2 green with 17 tests in parallel |

## Notes

| item | note |
| --- | --- |
| NFR-PERF-001 miss | the release universal bundle's idle Agent peaks at **66.8 MB RSS** (mean 60.7 MB), over the 30 MB budget; CPU mean 0.00 %. Per §8 Known limit 3 this needs a Bug task (orchestrator, `create-task`) |
| F2 control | kept (5/5 at settle 5 s, CPU means all 0.00); no Known limit 8 |
| deviation | quit wait after the report is `quit_after + 30 s` (plan: `+10 s`): a stub that quit on time was seen as hung under parallel test load; README / app.md don't state the number |
| plan wording | D1 unit row says "`now - 1 ms` → false": wrong; the test asserts a deadline 1 ms in the past is due (true), 1 ms in the future is not |
| check-bundle | `Contents/MacOS/agent` / `helper` that `lipo` can't read fail with `is not a Mach-O` (plan G-row said "always checked"; this is the mechanism); a non-MACOS `LC_BUILD_VERSION` fails with `platform is '<p>', not MACOS` |
| claims list | `.cargo/config.toml:1` → `cargo_config_pins_macos_13` + real bundle `minos 13.0`; `README.md:109-110` → `check_bundle_refuses_wrong_archs_and_minos`, `x86_step_fails_on_arm64_only_code`; `README.md:121` "always measures 30 s + 60 s" → `make_perf_clears_the_test_knobs`; `README.md:129` → `typecheck_runs_the_x86_step`; `crates/agent/Cargo.toml:12` narrowed to "built without it" (`perf_selftest_is_off_in_the_product`); `app.md:140` → `bundle_check` tables; `app.md:171` → `perf_quit_after_values`, `agent_quits_after_perf_quit_after_secs`; plan/review log lines: plan text, no code claim |
| merge | origin/dev moved and touches `ui/tray.rs`, `README.md`, `app.md` (conflict likely in `tray.rs` `TrayOptions` / `about_to_wait` and README make-target list) |
