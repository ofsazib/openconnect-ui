# 043 — implementation log, round 2

run: quick · mode: fix · size: small · review: `043-log-rev-r1.md` (F1, F2)

## Commands run

| command                                                                                                                                                                                                                                                                                                                              | exit       | SHA                             |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------- | ------------------------------- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --all-features && cargo nextest run -p ocui-core popover && cargo nextest run -p agent --test reconnect_flow --test helper_setup_flow --test menu_flow"` (12 + 107 tests pass) | 0          | dbdf9cc                         |
| `make security`                                                                                                                                                                                                                                                                                                                      | 0          | dbdf9cc                         |
| red: `cargo nextest run -p ocui-core mixed_scale` against the round 1 `place` (restored from HEAD, then reverted)                                                                                                                                                                                                                    | 100 (FAIL) | 3401213-era `mod.rs` + new test |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                                                                                                       | 0          | dbdf9cc                         |

Files edited: `crates/core/src/popover/{mod,tests}.rs`, `crates/agent/tests/{reconnect_flow,helper_setup_flow}.rs`, `043-log-plan.md` (T9, T17 rows; `## Fix Round 2`).

## Not run

| what                    | why             |
| ----------------------- | --------------- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class                                            | siblings checked                                                                                                                                                                                                  | fixed / tested                                                                                                                                                                                 |
| ------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1      | first match over a mixed-scale coordinate system | `place` callers (`apply_popover` Open, `refresh_popover`); `monitors_of`, `tray_click_of`, `apply_menu_wish` rect conversion (no scale reading of their own); the "between monitors" and "no monitor" cases of T9 | ranked choice in `place`; `mixed_scale_layouts_place_on_the_icon_display` loops over layouts A–G in both monitor orders plus the review's probe; `placement_clamped_at_each_edge` still passes |
| F2      | pass row wider than its test                     | T13, T16, T26 rows (review: asserted / worded)                                                                                                                                                                    | `popover_cancel_sign_in_row_and_switch_cancel` (row and switch), `popover_install_row_runs_install`                                                                                            |

## Notes

| item                 | note                                                                                                                                                                                                                                                                                                             |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| claims list          | `popover/mod.rs` `place` rule 2 and `BAR_H` doc: closed ranking order, tested by the layout table; `BAR_H` "unverified bounds" is a known limit written at the constant and in the plan's Fix Round 2; the other listed lines are round 1's (cleared in `043-log-imp-r1.md`) or the orchestrator's wording edits |
| for the orchestrator | task doc §8 could gain: "- Known limit: with displays of different scales the popover's display is chosen by the tray item's height read with each display's scale (`BAR_H` 20–44 points, unverified on a notch menu bar)." (the implementer does not edit the task doc)                                         |
