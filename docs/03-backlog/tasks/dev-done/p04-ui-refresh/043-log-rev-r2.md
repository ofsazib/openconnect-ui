# 043 — review r2

verdict: PASS (scoped)
mode: scoped
pass_sha: f9aa171

run: quick. The full gate was not run, by policy. The review is scoped to r1 F1–F4 and the lines changed since 3401213 (`git diff 3401213 f9aa171`). Quick runs no tests; test evidence is the implementer's r2 _Commands run_ at dbdf9cc (fmt, clippy `-D warnings`, check, nextest `ocui-core popover` + `agent` reconnect_flow/helper_setup_flow/menu_flow, `make security`, all exit 0), plus the orchestrator's final-runs pass at f9aa171 (green, 107 passed, `make security` 0). The red run of `mixed_scale` against the r1 `place` is logged (exit 100).

## Not run

| what                    | why             |
| ----------------------- | --------------- |
| preflight, test-related | run level quick |

## Not reviewed

- The merge of origin/dev in f9aa171 (task 023.01: `trusted_flow.rs`, `support/{fake_helper,wifi}.rs`, `general.md`): already reviewed under that task; it passed the pre-review merge check.
- Everything in r1 outside F1–F4.

## Re-check

| finding | result                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1      | Fixed. `place` now ranks every monitor. Order: holds the converted centre, then the converted height is in `BAR_H` 20..=44, then the top-edge distance, then the centre distance; the first monitor wins a tie. Permanent test `mixed_scale_layouts_place_on_the_icon_display` covers layouts A–G (E, F and B also in external-first order) and the r1 probe verbatim. It asserts the icon's own display and y = its top + 24 + `ICON_GAP`. The T9 row names it. Known limit for `BAR_H` is in task doc §8:103 and Fix Round 2. |
| F2      | Fixed. `reconnect_flow.rs` `popover_cancel_sign_in_row_and_switch_cancel` covers both the row and the switch (switch target = the row's id). Each gives `SignInCancelled`, a kill of the child, no `Connect` and the status `Disconnected`. `helper_setup_flow.rs` `popover_install_row_runs_install`: the `Install Helper…` row runs the install argv once. The T17 row names both.                                                                                                                                            |
| F3      | Applied as written (043-log-plan.md T26 row).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| F4      | Applied as written: ADR 0017 lines 8 and 12, `cli.rs:38-39`, `lib.rs:1-3`.                                                                                                                                                                                                                                                                                                                                                                                                                                                      |

## Probes (F1 siblings, beyond the test's A–G)

I ran each through `ocui_core::popover::place` from a temporary example, now deleted.

| shape                                                                                            | result               |
| ------------------------------------------------------------------------------------------------ | -------------------- |
| H: icon on the 2× laptop, 1× external below, listed first                                        | on the laptop        |
| J: 1× main, 2× below; icon on the 2×                                                             | on the 2×            |
| J': same layout, icon on the 1× main, 2× listed first                                            | on the 1×            |
| K: notch laptop (37 pt bar, 74 px), icon on it, 1× external 1280 wide to its right, listed first | on the laptop (y 41) |
| K': notch laptop listed first; icon on the 1× external                                           | on the external      |
| L: auto-hidden bar on the laptop (icon y −24 pt), 1× below listed first                          | on the laptop (y 4)  |
| M: two 2× side by side; icon on the right one                                                    | on the right one     |
| N: 1× below the laptop, offset x 600; icon at its right end                                      | on the external      |

All pass.

## Notes (non-blocking)

- accept: `BAR_H` bounds are unverified on real hardware (task doc §8 Known limit; the arithmetic for the 37 pt notch bar holds, probe K).

## Commands run

| command                                                                                                          | exit |
| ---------------------------------------------------------------------------------------------------------------- | ---- |
| `git pull --ff-only`                                                                                             | 0    |
| `git diff 3401213 HEAD` (code, tests, docs, plan rows)                                                           | 0    |
| `cargo run -q -p ocui-core --example probe_043r2` (temporary probe, deleted)                                     | 0    |
| `node scripts/claims-scan.mjs` (102 lines; changed product lines: ADR 0017:8, popover `BAR_H` doc → Known limit) | 0    |
