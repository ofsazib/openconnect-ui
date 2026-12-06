# 045 — review r1 (plan re-check)

verdict: FAIL
mode: plan
pass_sha: 8424461a27b84e341551c26779fb6f01247aab0f

Scope: F1, F4, F5 (plan fix 08635753, `## Plan fix`), F2, F3 (orchestrator wording 1bfc4b14,
§8 paste 8424461a), the Q4 domain ruling (option b), and anything those changes broke. Plan mode:
no code, tests, probes or `make`; full gate not run, by policy. Every finding below is `[wording]`.

## Re-check of earlier findings

| finding            | result                            | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ------------------ | --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 + Q4 ruling (b) | fixed                             | Q4 row: AccessKit `Switch`, label the 043 state title `Connected`/`Disconnected`, `toggled` = `switch.on`, description the visible `Connect`/`Disconnect`; action, enabled rule, first focus unchanged. `labels_from_043_present` lists 043 T20 exactly (`★ Work`, `Disconnect ★ Work`, `Settings…`, `View logs`, `Quit`, `Turn Off Kill Switch`) plus `Cancel sign-in`, the Helper action and `Add Profile…`, the card-switch table (connected / idle with Default / no Default, disabled), and "no node labelled bare `Connect`/`Disconnect`". `rows_keep_labels_and_switch_exposes_state` keeps the label and `toggled` asserts. Known limit 7 in the plan and task doc §8; AC6 not reworded; the popover_view.rs doc-fix row matches |
| F2                 | fixed                             | Step 11: `--lib ui::` and `--test build_config bundled_fonts_have_notices`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| F3                 | fixed except one site (F3b below) | task doc §2, AC1, AC3, §13 line 2 match the exact text; §8 Known limits (1)–(7) pasted word for word from the plan's Doc fixes row                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| F4                 | fixed                             | state line defined (`live::state_line`) and asserted in `detail_cards_and_keychain_rows`; Kill switch hint and recorder hint built and asserted; `SSO` badge, popover host, state-line `since`/`Tunnel` in Known limit 3; `View logs` is Known limit 4                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| F5                 | fixed                             | `## Fonts` carries Inter's copyright line, the full OFL-1.1 text and the MIT text; `bundled_fonts_have_notices` asserts the text byte-equal to `Inter-OFL.txt` / `emoji-icon-font-mit-license.txt` (exists in `crates/agent/assets/`) and fails a row without it (shape built in a temp copy); RFN check recorded in Step 4, re-checked at build                                                                                                                                                                                                                                                                                                                                                                                         |

## Findings

### F3b — [wording] Task doc §8 still says `Add profile`

- `docs/03-backlog/tasks/p04-ui-refresh/045-visual-refresh-of-settings-window-and-popover.md:67`.
  Q6 keeps today's `Add Profile`; §2 and AC3 were reworded, this §8 edge case was not (my F3 list
  missed it too).
- old: `- No Profiles: list shows an empty state with the Add profile button.`
  new: `- No Profiles: list shows an empty state with the Add Profile button.`

| shape                                           | result               |
| ----------------------------------------------- | -------------------- |
| §2 `"Add Profile" button`                       | fixed                |
| AC3 `pinned Add Profile`                        | fixed                |
| §8 empty state `Add profile`                    | stale                |
| Known limit 3 `Add profile` (as canvas wording) | correct as written   |
| plan Q6 row                                     | correct (names both) |

### F6 — [wording] Stale Known-limit number in the plan's Siblings table

- `docs/03-backlog/tasks/p04-ui-refresh/045-log-plan.md:233` (History grid / Trusted row): the
  render-walk limit is now Known limit 6 (5 is contrast). The plan's Self-review item 9 says this
  row reads "limit 6", but it doesn't.
- old: `render tests include none of them (Known limit 5)`
  new: `render tests include none of them (Known limit 6)`

| shape                         | result                                    |
| ----------------------------- | ----------------------------------------- |
| Siblings row History/Trusted  | says limit 5 (wrong)                      |
| Known limits list 1–7 in plan | consistent                                |
| task doc §8 (1)–(7)           | consistent with the plan                  |
| Plan fix rows                 | no limit numbers except 3, 4, 7 (correct) |
| Self-review item 5            | 3, 4, 7 correct                           |

### F7 — [wording] New UI hint `Works from any app` is an open-set claim

- Plan line 200 (§9b 021/022/046 row; F4 fix) builds the recorder hint `Works from any app`.
  `general.md` → _Claims_: no "any" over an open set unless the mechanism holds it by
  construction. A global hotkey can lose to another app that holds the same combination, so the
  text claims more than the mechanism holds. The claims scan would list it in the build round anyway.
- In the plan's row and `text.rs` constant: old `Works from any app` → new `Also works when another app is in front`.
  Add the canvas wording `Works from any app` to Known limit 3's wording list (plan line 250 and
  task doc §8 (3)): old `` `Install` and `Uninstall…` (today's labels kept: `` → new
  `` `Install`, `Uninstall…` and the hint `Works from any app` (today's labels kept, hint reworded to `Also works when another app is in front`: ``.

| shape                                                  | result                                  |
| ------------------------------------------------------ | --------------------------------------- |
| `Works from any app` (recorder hint)                   | open-set claim                          |
| `Block traffic if the Tunnel drops` (Kill switch hint) | holds: the kill switch's purpose (§F16) |
| `Start OpenConnect UI in the menu bar when you log in` | holds (021 behaviour)                   |
| `Connects the Default Profile when the app starts`     | holds (task 022 rule)                   |
| `The Dock icon goes away when you close the window`    | holds (046 behaviour)                   |

## Non-blocking notes

- accept: base `live::state_line` on `marked`'s `Dot` (Up → `Connected · <IP>`, Busy → card title,
  None → `Not connected`). That table is closed, and 043 never marks a Profile in Error (043 plan
  line 47), so Error showing `Not connected` in the detail pane is correct. Suggest adding
  `AwaitingOtp` and `Disconnecting` (also Busy) to the `detail_cards_and_keychain_rows` table when
  it is built.
- note: the Q1 row still says the name table makes "the licence travel in the file"; the full text
  is now in THIRD-PARTY (F5), so this is harmless.

## Commands run

| command                                                                                   | exit                   |
| ----------------------------------------------------------------------------------------- | ---------------------- |
| `git pull --ff-only`                                                                      | 0 (already up to date) |
| `git log --oneline -6`, `git diff c879eb8b HEAD --stat`                                   | 0                      |
| `git diff c879eb8b HEAD -- <task doc>`                                                    | 0                      |
| `sed`/`grep` over `045-log-plan.md`, the task doc, the 043 plan, `ls crates/agent/assets` | 0                      |
