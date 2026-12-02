# 044 — implementer round 1

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo nextest run -p agent --all-features --locked --test perf_check -E 'test(=perf_needs_a_gui_session)'"` (repro, alone) | 0 (13.72 s) | 5a3fde4 |
| same, `--test release_check -E 'test(=check_release_item_15)'` | 0 (45.96 s) | 5a3fde4 |
| same, `--test release_check -E 'test(=check_release_refuses_a_release_helper_without_a_matching_team_id)'` | 0 (30.37 s) | 5a3fde4 |
| `make x CMD="cargo nextest run -p helper ... --test install_script -E 'test(=socket_dir_shapes_on_install_and_uninstall)'"` | 0 (43.47 s) | 5a3fde4 |
| same, `--test openconnect_bundle -E 'test(=bundle_openconnect_dylib_cap)'` | 0 (62.82 s) | 5a3fde4 |
| `make x CMD="cargo nextest list -p agent -p helper --all-features --locked -E '<filter>'"` × 5 (each override filter) | 0, exactly 1 test each | d3d6b04 + uncommitted (pre-commit, same content) |
| red probe: `slow-timeout = "60s"` planted, `cargo nextest run -p ocui-test-support -E 'test(slow_overrides)'` | 100 (`slow_overrides_are_the_five_bounded_ones` FAIL), reverted | d3d6b04 + uncommitted |
| hang probe: `loop { sleep }` in `perf_needs_a_gui_session`, `cargo nextest run -p agent --test perf_check -E 'test(=perf_needs_a_gui_session)'` | 100, `TIMEOUT [ 300.014s]`, reverted | d3d6b04 + uncommitted |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-test-support --all-targets --all-features --locked -- -D warnings && cargo check -p ocui-test-support --all-targets --all-features --locked && cargo nextest run -p ocui-test-support --all-features --locked"` | 0 (29 passed) | d3d6b04 |
| `make security-db` | 0 | d3d6b04 |
| `make security` | 0 | d3d6b04 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | d3d6b04 |
| `node scripts/claims-scan.mjs` | 0 (15 lines) | d3d6b04 |

Files edited: `.config/nextest.toml`, `crates/test-support/src/budget.rs`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/03-backlog/tasks/tooling/044-log-plan.md`.

## Not run

| what | why |
| --- | --- |
| `make check` × 3 (AC 1, §13 line 1, the full-gate repro) | run: quick never runs `check`; human-run (§11 `/run-full-gate` × 3) |
| the five tests under the overrides in one parallel run | quick: no whole-suite or multi-crate test run; each passed alone at 5a3fde4, the override changes only the kill budget and (socket_dir) thread reservation |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| a test's cost exceeds the global kill budget under load | per-test budget override | `grep -n "overrides" .config/nextest.toml`: `binary(tray_quit)` (no slow-timeout, kept); other near-limit tests (`release_chain_runs_in_order`, split by 034 to stay under 120 s) not measured as offenders | the five overridden; guard loops over every override with a `slow-timeout` (table of 11 refused shapes); others → plan Known limits |

## Notes

| line | cleared by |
| --- | --- |
| `.config/nextest.toml:17-19` five tests, 14–63 s alone, 60 s × 5 = 300 s, finite | repro rows above; `slow_overrides_are_the_five_bounded_ones` (60s / 5 asserted per override); hang probe TIMEOUT 300.014 s |
| `.config/nextest.toml:19` "no other test's budget changes" | `per_test_matches_nextest_config` (global 30 s × 4); `slow_overrides_are_the_five_bounded_ones` (filter set == the five, each `binary_id & test(=)`, `nextest list` → 1 test each) |
| `.config/nextest.toml:20-21` "checks these five are the only overrides with a slow-timeout, each finite" | `slow_overrides` + both tests |
| `.config/nextest.toml` per-test comments (what each runs, alone time) | plan _Architecture & Design_ table (read of each test + repro times) |
| `.config/nextest.toml` socket_dir "4 worker threads of its own" | `install_script.rs:919` `for _ in 0..4` |
| `budget.rs` `PER_TEST` doc "none of them uses these bounds" | `grep -n "test_support\|PER_TEST\|TEST_WAIT"` over the four test files: only `plant_socket_file` (no bound) |
| `budget.rs` `slow_overrides` doc closed list of refused shapes | `slow_overrides_refuse_an_unbounded_or_unlisted_shape` |
| `app.md:46` overrides summary | `.config/nextest.toml` content; `slow_overrides_are_the_five_bounded_ones` |
| plan / task-doc lines in claims scan | not added by this diff except plan; plan rows cleared by the Test table |
| for orchestrator | AC 1 is human-run (three `/run-full-gate`); budget 300 s ≈ 5× the slowest alone time — a slower host may need more (task §8 Known limit) |
| cost cuts | none: each test's time is the script runs its rows assert; fewer runs would change assertions (Out of Scope) |
