# 045 — implementer round 2 (fix, small)

run: quick · risk: normal · review log: `045-log-rev-r1.md` (F1, F2)

## Commands run

| command                                                                                                                                                                                                                                                                                                                                                                                                                 | exit                                             | SHA                   |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------ | --------------------- |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core theme:: settings_model:: popover:: ui_model:: && cargo nextest run -p agent --lib ui:: && cargo nextest run -p agent --test build_config bundled_fonts_have_notices && cargo nextest run -p agent --test settings_flow --test menu_flow"` (283 + 122 + 1 + 62) | 0                                                | 51ad48af (clean tree) |
| `make security`                                                                                                                                                                                                                                                                                                                                                                                                         | 0                                                | 51ad48af              |
| `node scripts/merge-recheck.mjs --pre-review`                                                                                                                                                                                                                                                                                                                                                                           | `continue`                                       | 51ad48af              |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                                                                                                                                                                                          | 0 (107 lines, all task docs/logs and spec A5)    | 51ad48af              |
| red check: `app_glyphs_come_from_icon_family` with the old `on_hover_text` (temporary, reverted)                                                                                                                                                                                                                                                                                                                        | 100: `No glyph for "⌘" (U+2318) in Proportional` | 4d4a1384 − fix        |

| files edited                                                                          |
| ------------------------------------------------------------------------------------- |
| `crates/agent/src/ui/popover_view.rs` (`quit_tip`, module docs, tests)                |
| `crates/agent/src/ui/tray.rs` (`dialog_theme_msg`, test)                              |
| `crates/agent/src/ui/settings_view.rs` (tests)                                        |
| `crates/agent/src/ui/render_tests.rs` (`DrawnText::elided`)                           |
| `docs/03-backlog/tasks/p04-ui-refresh/045-log-plan.md` (Test table rows, Fix Round 2) |

## Not run

| what                    | why             |
| ----------------------- | --------------- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class                                              | siblings checked                                                                                                                    | fixed / tested                                                                              |
| ------- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| F1      | a text with `★`/`⌘` laid out outside `text_galley` | Quit tooltip, footer `⌘,`, hotkey hint on the active row, `★` in the active and idle Default rows, Settings row tooltip (user text) | Quit tooltip fixed; all five app-glyph shapes in `app_glyphs_come_from_icon_family` (table) |
| F2      | a test weaker than its Test table row              | the six rows the review names (a–f); the other AC3/AC1/AC2/AC4 rows asserted their rows (review table)                              | a–d tests strengthened, e `dialog_theme_msg_table`, f row renamed                           |

## Notes

| item        | note                                                                                                                                                     |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Test table  | rows §8 long names, AC5 other windows, §13 line 3, siblings prompt/OTP/trust updated; status of the F2 rows: pass at 51ad48af                            |
| tab order   | the header's order is Connect then `Edit` from the left; Shift+Tab from `Name` gives `Edit`, then Connect (asserted)                                     |
| claims list | no code, docstring or ADR line listed; the new docstrings (`quit_tip`, `dialog_theme_msg`, the tests) state closed lists (`★`/`⌘`; three dialog windows) |
