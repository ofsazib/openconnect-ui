# 042 — process fixes, round 1

Reviewed HEAD: 192821c (042-log-rev-r1.md, 042-log-rev-r1-sec.md). Applied 2026-12-01 14:13 by the orchestrator.

## F2 [process] (5) — missing `make security` row for 042-log-imp-r1.md _Commands run_

The impl log is append-only, so the row lives here:

| command                                                      | exit | SHA     |
| ------------------------------------------------------------ | ---- | ------- |
| `make security` (reviewer r1 run; code as merged at f2b5b00) | 0    | 192821c |

Evidence: 042-log-rev-r1.md _Commands run_ (`make security-db` 0, then `make security` 0, "security: all scanners passed"); the security reviewer's `make security` on 192821c also exit 0 (042-log-rev-r1-sec.md).

## Claims list for the applied wording edits (F1, F3)

`node scripts/claims-scan.mjs` flags these new lines:

| line                                                                                                                                  | cleared by                                                                                                                                                        |
| ------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| task doc AC 2 (line 72), "…the empty state with no Profile, the theme installed in the view-test harness"                             | 042-log-rev-r1.md F1 sibling table: every changed existing test diffed against origin/dev; the two added kinds are `read_only_nodes_disabled` and `harness_sized` |
| 042-log-plan.md D6 intro, "D4 changes none, except `read_only_nodes_disabled`"                                                        | same F1 sibling table (only `read_only_nodes_disabled` is a D4 change)                                                                                            |
| 042-log-plan.md D6 rows `harness_sized`, `import_sheet_controls_labelled`, `read_only_nodes_disabled`, `add_fill_save_refreshes_menu` | same F1 sibling table + impl log Notes deviations 1–3                                                                                                             |

F3 changes only Rust comments in `crates/agent/src/ui/settings_view.rs` (no code): `cargo fmt --all -- --check` exit 0.
