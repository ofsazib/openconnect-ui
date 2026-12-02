# 044 — review round 1 (normal)

Transcribed by the orchestrator: the reviewer (Sonnet, `mode: normal`, run quick, risk low) returned
its report without writing this file. Its words are kept below; the orchestrator's own check is marked.

verdict: PASS
pass_sha: 647ed7e

## Checked

- Diff: `.config/nextest.toml` (five per-test overrides, each `slow-timeout` 60s × 5, finite),
  `crates/test-support/src/budget.rs` (parsed `slow_overrides` check), one line in the app.md layout table.
- `budget` unit tests: 8/8 pass, including `slow_overrides_are_the_five_bounded_ones` and
  `slow_overrides_refuse_an_unbounded_or_unlisted_shape` (11 bad shapes: string shorthand, missing / 0 /
  string `terminate-after`, `1m` period, 0s period, missing period, extra key, unlisted filter, widened
  filter, missing filter).
- `PER_TEST` and `per_test_matches_nextest_config` still hold for the default profile.
- `tray_quit` override (043.01) kept, no `slow-timeout`; a test asserts it.
- nextest loads the config; `check_release_item_15` and `bundle_openconnect_dylib_cap` filters resolve
  to exactly one test each.
- Orchestrator check (the reviewer did not list them): `cargo nextest list -E` on the other three
  filters prints exactly `agent::perf_check perf_needs_a_gui_session`,
  `agent::release_check check_release_refuses_a_release_helper_without_a_matching_team_id`,
  `helper::install_script socket_dir_shapes_on_install_and_uninstall`.
- The guard is a parsed TOML check, not a regex over source; it fails closed.

## Not run

- AC 1 / §13 line 1 (three `make check` runs): run level quick; a human `/run-full-gate` ×3 item (§11),
  recorded in the PR.

## Notes (non-blocking)

- N1: `let _ = (secs, times);` in `slow_overrides` is dead code (values are validated, then unused).
