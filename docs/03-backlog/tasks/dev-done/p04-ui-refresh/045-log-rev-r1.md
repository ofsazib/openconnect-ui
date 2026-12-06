# 045 — review r1 (build)

verdict: FAIL
mode: normal
pass_sha: e304b73890c963d7e6090012c102c26a90488f86

run: quick · risk: normal · round 1 · base origin/dev (0 commits behind). The full gate was not run, by policy. At run level quick, test-related is not run either. The review covers the task's new and changed tests, lint and types, probes and `make security`. No targeted security pass (look only).

## 4.0 Reuse check (app)

```
reuse: no
reason: HEAD changes crates/agent/tests/settings_flow.rs since the report's head, not only the task's own log files (condition 3)
retried:
```

## New-test and 4.2 results

| run                                                                                                   | result                       |
| ----------------------------------------------------------------------------------------------------- | ---------------------------- |
| fmt check + clippy `-p ocui-core -p agent --all-targets --all-features -D warnings`                   | pass                         |
| `ocui-core theme:: settings_model:: popover:: ui_model::`                                             | 283/283 pass                 |
| `agent --lib ui::` (includes render_tests, settings_view, popover_view, theme, tray, the 4 fit tests) | 120/120 pass                 |
| `agent --test build_config bundled_fonts_have_notices`                                                | 1/1 pass                     |
| `agent --test settings_flow` (the final-runs fix)                                                     | 25/25 pass                   |
| `make security`                                                                                       | pass ("all scanners passed") |
| 4.2 test-related                                                                                      | not run: run level quick     |

## Findings (most severe first)

### F1 — The Quit tooltip draws `⌘` with a font that has no glyph for it (tofu box in the product)

- `crates/agent/src/ui/popover_view.rs:425`: `power_button(..).on_hover_text(format!("{} {}", row.label, shortcut))` lays out `Quit ⌘Q` in the Proportional family. U+2318 is in none of its fonts: inter-regular, Ubuntu-Light, egui-icons. The release build draws a tofu box in the tooltip. Under egui_kittest's default `MissingGlyphPolicy::Panic`, hovering Quit panics: `No glyph for "⌘" (U+2318) in Proportional`. The rest of the popover avoids this by drawing `⌘` and `★` through `text_galley`, which uses the icon family (task 042). This tooltip is new in this diff, and no test hovers Quit.
- Reproduced with probe p06 (below). It panics at epaint `fonts.rs:806`.
- Fixed looks like: the tooltip lays `⌘` out in `ICON_FAMILY`, for example `on_hover_ui` with the `text_galley` job. Or the tooltip says `Quit` only, with the shortcut drawn through `text_galley`. A test hovers Quit, the frame draws without a panic, and the `⌘` section is in the icon family.
- Class: a text containing `⌘`/`★` laid out outside `text_galley`.

| shape                                                                                  | result                                        |
| -------------------------------------------------------------------------------------- | --------------------------------------------- |
| Quit tooltip `Quit ⌘Q` (on_hover_text)                                                 | FAIL: panic in the test / tofu in the product |
| footer `Settings…` shortcut `⌘,` (text_galley)                                         | ok                                            |
| popover Profile row shortcut / `★` in `★ Work`, `Disconnect ★ Work` (text_galley)      | ok                                            |
| Settings `Toggle VPN shortcut` field (core uses words, no symbols)                     | ok                                            |
| Settings Profile row tooltip `name\nserver` (user text, egui fallback chain as before) | ok (no app glyphs)                            |

needs permanent test. Probe (integration test in `crates/agent/tests/`, public API):

```rust
let list = vec![mk(0, "Work", "vpn.example.com")];
let (m, t) = menu(&list, None);              // UiModel idle over `list`
let pm = PopoverModel::of(&m.view(t));
let mut h = pop_h(pm, Appearance::Dark);     // Harness, theme::install, popover_view::draw
h.get_by_label("Quit").hover();
h.run(); h.run();                            // panics today: no glyph for U+2318 in Proportional
```

### F2 — Some Test table rows marked `pass` name tests that do not assert the row, or that do not exist

- Class: a test weaker than its Test table row (check a2). The behaviour holds in every case below (probes p01, p07, p08). The tests do not prove it, so a regression would go unnoticed.
- (a) §8 long names, `settings_view.rs:5123` `long_name_and_host_truncate`. The tooltip check `texts_of(&h).any(|t| t.text.contains(&server))` holds before the hover. `drawn_texts` reads `galley.job.text`, which holds the full string even when the galley is elided. Probe p01: the predicate is true before hover, and the real tooltip `name\nserver` is absent before hover and present after. The row's `…` that the row claims is never asserted. Fix: assert `galley.elided` (or that the galley width is ≤ the column) for the row name, the server and the title. Assert the `"{name}\n{server}"` text is absent before the hover and present after.
- (b) AC6 popover, `popover_view.rs:1024` `labels_from_043_present`. The plan row lists `Cancel sign-in` (a sign-in running) and the Helper action label (Helper missing). Neither is asserted. Probe p07: both are present with role Button. Add both cases.
- (c) §4c keyboard reach. The row says `settings_view::tests::tab_order` was updated so that `Edit` and Connect come before `Name`. The test is unchanged: its order starts at Name. Probe p08: Shift+Tab from `Name` reaches `Edit`, then `Connect`. Assert it.
- (d) §8 small screens. The row says `min_size_nothing_overlaps` checks "detail width ≥ 360, the editor's last button reachable by scrolling". Neither is asserted: the test body is unchanged apart from `Role::Switch`.
- (e) AC5 other windows. The row names `tray::tests::prompt_windows_theme_events_route`, which does not exist. The impl log replaced it with `settings_live_card_change_redraws`, which covers the Settings live card, not dialogs, and with `dialog_theme_event`, which has no test ("routing read-checked"). Fix: split the window-id match out of `dialog_theme_event` (`tray.rs:1250`) into a pure function and table-test it (prompt, OTP and trust windows → `Appearance`; another window or event → none). Or ask the orchestrator to record it as a §8 Known limit.
- (f) §13 line 3. The row names `core settings_model::tests::debug_has_no_secret`, which does not exist. The same assertion is in `reconnect_timeout_in_view_and_no_secret`. Correct the test name in the Test table or the round log.

| row                                                                                                                                                                    | result                                  |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| §8 long names (tooltip, `…`)                                                                                                                                           | vacuous / missing                       |
| AC6 popover labels (`Cancel sign-in`, Helper action)                                                                                                                   | missing                                 |
| §4c tab order (`Edit`, Connect)                                                                                                                                        | missing                                 |
| §8 small screens (detail ≥ 360, scroll reach)                                                                                                                          | missing                                 |
| AC5 dialogs' `ThemeChanged` routing                                                                                                                                    | no test                                 |
| §13 line 3 Debug test name                                                                                                                                             | named test absent (assertion elsewhere) |
| AC3 `stored_secrets_render_in_keychain_only`, `connect_button_sends_profile_click`, `edit_focuses_name`, AC1/AC2 render tests, AC4 `moved_controls_send_same_commands` | assert their rows (ok)                  |

## Probes (new; none in the impl log)

| probe                                                                                                                                                                           | result                                                                                                 |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| p01 64-char name + 200-char server at MIN_SIZE: row and title galleys elided                                                                                                    | elided = true (15 pt row, 24 pt title, 13 pt server); tooltip only after hover (F2a)                   |
| p02 contrast/size with hover and focus on Home row, Trusted, General, Edit, Disconnect, Add Profile, Duplicate, Save, Revert; Trusted, History and General tabs; dark and light | 0 failures (≥ 12 pt, ≥ 4.5:1)                                                                          |
| p03 popover idle / connecting / connected / kill switch active, hover on footer and rows, dark and light                                                                        | 0 failures                                                                                             |
| p04 Connecting: detail button / state line / uptime                                                                                                                             | `Disconnect` enabled / `Connecting to Work…` / none; other Profile `Connect` disabled, `Not connected` |
| p04 search `home` with Work selected                                                                                                                                            | rows [Home]; selection and header stay Work                                                            |
| p04 10 000-char paste into search                                                                                                                                               | stored 64 chars (`char_limit` and `on`)                                                                |
| p04 search case: `STRASSE`→Straße, `istanbul`→İstanbul                                                                                                                          | no match (to_lowercase, not casefold; note N2)                                                         |
| p05 popover card switch focused + Space / Enter                                                                                                                                 | `Toggle(Profile(work))` each                                                                           |
| p06 hover Quit                                                                                                                                                                  | panic: no glyph U+2318 (F1)                                                                            |
| p07 sign-in running: `Cancel sign-in` row; card switch                                                                                                                          | Button present; switch label `Connecting`, description `Disconnect`, target CancelSignIn (note N1)     |
| p07 Helper missing (Error card), dark and light                                                                                                                                 | `Install Helper…` Button; contrast 0 failures                                                          |
| p08 Shift+Tab from Name                                                                                                                                                         | `Edit`, `Connect`, then the list rows                                                                  |
| `packaging/third-party-header.md` vs bundle-openconnect.sh row counts                                                                                                           | `^\| [be]` = 0, `^\| lib/` = 0: unchanged                                                              |

## Checks

- §3 Out of Scope: untouched (no traffic card, no window life-cycle or Add-profile change).
- Invariants: no Helper command, IPC, argv, env or log change. The Keychain rule holds by construction (`SecretRow::InKeychain` is a unit variant) and is checked in the rendered frame. New input: the search text, capped at 64 by `char_limit` and `on`, and passed only by states that allow it (probe p04).
- Spec match: Profile, Connection state, Reconnect policy, Tunnel and `In Keychain` are used as the spec names them. A5 labels are kept as listed in Known limit 3.
- Coding standards and stack checks: no new `unwrap`, `expect`, `panic!` or `unsafe` outside tests. The one `#[allow]` has a reason. `make security` is clean.
- Docs: ADR 0019, app.md layout, `inter.txt` and THIRD-PARTY `## Fonts` match the code. claims-scan lists 93 lines: task docs and logs, and spec A5 (the spec itself). No code or ADR line is listed.

## Non-blocking notes

- N1 (accept, flag: a11y wording): while a sign-in or a reconnect runs, the card switch's visible text and description are `Disconnect`, but the action is `Cancel sign-in` / `Cancel reconnect`. It does stop the attempt, the title stays the state name, and it follows the domain's Q4 ruling. The words could be refined in a later task.
- N2 (accept): search matches with `to_lowercase`, as planned, not full case folding (`ß`/`SS`, `İ`/`i`).
- N3 (accept): the render contrast check skips faded (disabled) text, which WCAG 1.4.3 exempts.
- N4 (known, not this task): the dev-origin failure `agent::build_config perf_selftest_is_off_in_the_product` (GNU Make 3.81) was not run here.

## Commands run

| command                                                                                                                                                                                                                                                                                                                                                                           | exit                                |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- |
| `git fetch origin && git pull --ff-only`                                                                                                                                                                                                                                                                                                                                          | 0                                   |
| `node scripts/test-evidence.mjs check --app app --task-doc …/045-visual-refresh-of-settings-window-and-popover.md`                                                                                                                                                                                                                                                                | 1 (reuse: no)                       |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core theme:: settings_model:: popover:: ui_model:: && cargo nextest run -p agent --lib ui:: && cargo nextest run -p agent --test build_config bundled_fonts_have_notices && cargo nextest run -p agent --test settings_flow"` | 0                                   |
| `make x CMD="cargo nextest run -p agent --test rev045_probe --no-capture …"` (temporary probe file, deleted)                                                                                                                                                                                                                                                                      | 100 (p06 panics as F1; others pass) |
| `make security`                                                                                                                                                                                                                                                                                                                                                                   | 0                                   |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                                                                                                                                                    | 0 (93 lines)                        |
| `git rev-list --count HEAD..origin/dev`                                                                                                                                                                                                                                                                                                                                           | 0 (0)                               |
