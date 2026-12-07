# 045 — review r2 (scoped)

verdict: PASS (scoped)
mode: scoped
pass_sha: 0dcb45f3

run: quick · risk: normal · round 2 · base origin/dev. Scope: the round-1 findings F1 and F2 (a)–(f). The review read `git diff e304b738..HEAD` (code fix 4d4a1384..51ad48af), `045-log-imp-r2.md` and the plan's `## Fix Round 2`. The full gate was not run, by policy. test-related was not run (run level quick).

## Re-check of earlier findings

| finding                | result | evidence                                                                                                                                                                                                                                                                                                               |
| ---------------------- | ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 Quit tooltip `⌘`    | fixed  | `quit_tip` lays out `Quit ⌘Q` with `text_galley`, so `⌘` comes from the icon family. `app_glyphs_come_from_icon_family` hovers Quit under kittest's missing-glyph panic and passes. The impl log shows it red with the old `on_hover_text`.                                                                            |
| F1 sibling rows        | tested | All five app-glyph shapes are in the one table test: Quit tooltip, `Settings…` `⌘,`, the hotkey hint on the active row, `★` on the active row, `★` on the idle Default row. Each asserts the glyph is drawn and is in `ICON_FAMILY`. The Settings row tooltip shows user text only (no app glyph), so it needs no row. |
| F2a long names         | fixed  | `long_name_and_host_truncate` asserts `elided` for the row name (15 pt), the title (24 pt) and the server (13 pt). It asserts the exact `name\nserver` tooltip is absent before the hover and present after it.                                                                                                        |
| F2b AC6 popover labels | fixed  | `labels_from_043_present` adds `Cancel sign-in` (sign-in running) and `Install Helper…` (Helper missing), each a Button, and checks that no node is labelled a bare `Connect`/`Disconnect`.                                                                                                                            |
| F2c tab order          | fixed  | `tab_order`: Shift+Tab from `Name` reaches `Edit`, then `Connect`.                                                                                                                                                                                                                                                     |
| F2d small screens      | fixed  | `min_size_nothing_overlaps`: the detail pane is ≥ 360 wide and `Name` lies inside it. `Make Default` starts out of view and is in view after wheel scrolling.                                                                                                                                                          |
| F2e AC5 dialogs        | fixed  | The pure function `dialog_theme_msg` is now used by `dialog_theme_event`. `dialog_theme_msg_table` covers the prompt, OTP and trust windows in dark and light, two other events, the Settings id, an unknown id and a closed dialog's old id.                                                                          |
| F2f test name          | fixed  | The Test table row now names `reconnect_timeout_in_view_and_no_secret`.                                                                                                                                                                                                                                                |

Class sweep: the impl log and Fix Round 2 show finding → rule → siblings for F1 and F2.

## Results

| run                                                                    | result                                         |
| ---------------------------------------------------------------------- | ---------------------------------------------- |
| fmt check + clippy `-p agent --all-targets --all-features -D warnings` | pass                                           |
| `agent --lib ui::`                                                     | 122/122 pass (includes the five changed tests) |

## Not reviewed (scoped)

Anything outside F1 and F2 and the lines changed since e304b738. Not re-run: core tests, `settings_flow`, `make security` (the implementer ran them green at 51ad48af).

## Non-blocking notes

- N1 (accept): the Quit case's check that the `⌘` section is in the icon family would also pass on the `Settings…` shortcut's `⌘`. The Quit tooltip itself is proven by the `Quit` text, which is drawn only in the tooltip, and by kittest's missing-glyph panic.

## Commands run

| command                                                                                                                                              | exit |
| ---------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| `git pull --ff-only`                                                                                                                                 | 0    |
| `git diff e304b738..HEAD`                                                                                                                            | 0    |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p agent --lib ui::"` | 0    |
