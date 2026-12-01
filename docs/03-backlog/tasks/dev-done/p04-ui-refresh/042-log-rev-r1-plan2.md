# 042 — plan review, round 1, re-check

verdict: FAIL
mode: plan
pass_sha: dbf4f71

Scope: F1–F4 (plan fix 88a9aa6, `## Plan fix`), F5–F6 (task doc, 390f3af), and the proposed §8 Known limit (5).
Read: `git diff e92614c..dbf4f71` of the task doc and the plan; the plan's Architecture, Guards, Test
Table, Threat & Probe Matrix, Siblings, Known limits, D6 table, Doc fixes, Plan fix and Self-review.
Not re-reviewed: the plan sections the fix didn't touch (they passed in r1).

The only finding is `[wording]`, so the orchestrator applies it as a "PASS with edits" (ORCHESTRATION.md step 2).

## Re-check of r1 findings

| finding | result                                                                                                                                                                                                                                                                                                                 |
| ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1      | fixed: `apply_within_one_frame` uses one `Harness::step()`; new pure fns `settings_event_msg` and `redraws` (which `dispatch` now calls) with row `appearance_event_reaches_dispatch_and_redraws`; the three remaining `tray.rs` call lines are Known limit 6, with §8 text proposed                                   |
| F2      | fixed: four Siblings rows (font writers, style writers, style readers incl. `EguiWindow::paint`, egui-winit `system_theme`); `install` = `add_font` + `style_mut_of`; the glyph tests run after `install` in both appearances. One plan inconsistency, F7                                                              |
| F3      | fixed: closed D6 table (21 rows) with the search used; `tray.rs:898` included; D4 changes no existing test; the `tab_order` question answered, plus new `tab_order_in_keychain`; a rule for a test found during the build (impl-log row, any other assertion change is a blocker)                                      |
| F4      | fixed: `prompt_drawn_in_every_section` is a table over Trusted, History, General (+ confirm); guard 2's allow-list is split per kind and fully tested in `change_secret_allow_list` (status, fields, choice, Remember); D8 reachable through AccessKit `SetValue` with no `char_limit`, so the first F6 variant stands |
| F5      | applied in 390f3af: §8 items (1)–(4) exactly as given; the plan's Known limit 2 parenthetical is gone                                                                                                                                                                                                                  |
| F6      | applied in 390f3af: AC 2 and §13 line 7 exactly as given                                                                                                                                                                                                                                                               |

Nothing the change broke: Guards, Test Table, Probe Matrix, Siblings and the D6 table agree with the Architecture (`change_password` / `change_totp` replace the single `change` everywhere; no stale `view.change`, "through egui-winit" or "orchestrator: add" text is left).

## Findings

### F7 — [wording] The Test Table row for `apply_within_one_frame` lacks the `system_theme` assertion that its Siblings row claims

- `042-log-plan.md:229` (Siblings, egui-winit row) says the test "also feeds `system_theme = Some(Light)` with `apply(Dark)` and asserts `dark_mode`". The Test Table row at `042-log-plan.md:180` doesn't say so, and the build follows the Test Table.
- Replace in `042-log-plan.md:180`, old: `→ \`ctx.global_style().visuals.panel_fill == DARK.window_bg\` and \`dark_mode\`; \`apply(Dark) == false\``new:`→ \`ctx.global_style().visuals.panel_fill == DARK.window_bg\` and \`dark_mode\`; with raw input \`system_theme = Some(Light)\` on that step, \`dark_mode\` still true (explicit preference wins); \`apply(Dark) == false\``

| shape                        | result                         |
| ---------------------------- | ------------------------------ |
| explicit Dark + system Light | in Siblings, not in Test Table |
| explicit Light + system Dark | not claimed; optional          |
| same appearance again        | in Test Table                  |
| first frame after install    | in Test Table                  |
| one pass, not `run()`        | in Test Table                  |

## Ruling: proposed task-doc §8 Known limit (5)

Accepted. The orchestrator applies it in `docs/03-backlog/tasks/p04-ui-refresh/042-restyle-the-settings-window-with-a-sidebar-and-system-theme.md`, §8 Known limits line:

- old (end of line): `(4) with no Profiles, Duplicate and Delete are not drawn (both disabled today).`
- new: `(4) with no Profiles, Duplicate and Delete are not drawn (both disabled today); (5) the tray.rs lines that turn a Settings-window ThemeChanged into UiMsg::Appearance, call theme::apply before each frame and call theme::install when the window opens are glue checked by QA note 1; each side of them has a test.`

## Notes (non-blocking)

- accept: under the D6 rule, an existing test that fails only through a listed setup kind may be added during the build as an impl-log row. The normal review checks each such row against that rule.
- accept: guard 2's TOTP allow-list doesn't need `Remember password` on. `change_secret_allow_list` asserts it in both directions.

## Commands run

| command                                | exit |
| -------------------------------------- | ---- |
| `git fetch origin`                     | 0    |
| `git pull --ff-only`                   | 0    |
| `git log --oneline -5`                 | 0    |
| `git diff e92614c..HEAD --stat`        | 0    |
| `git diff e92614c..HEAD -- <task doc>` | 0    |
