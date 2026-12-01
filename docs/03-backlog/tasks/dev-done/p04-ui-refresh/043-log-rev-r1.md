# 043 — review r1

verdict: FAIL
mode: normal
pass_sha: 3401213

run: quick. Full gate not run, by policy; scoped to the diff via the implementer's evidence (quick: the reviewer runs no tests).

## Not run

| what                    | why             |
| ----------------------- | --------------- |
| preflight, test-related | run level quick |

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

New tests and 4.2: not run (quick). Evidence read from `043-log-imp-r1.md` _Commands run_: fmt, clippy `-D warnings`, check and the nextest filters for every T-table test exit 0 at 0465e3e (last code commit; HEAD 3401213 changes only the log). `make security` exit 0 at 0465e3e (implementer) and at 3401213 (security reviewer, `043-log-rev-r1-sec.md`). `make bundle` exit 0 (T2). Each T-table test name exists in the tree (grep, 24 names).

## Findings

### F1 — Placement puts the popover on the wrong display when a 1× monitor sits below or beside a 2× main display

- `crates/core/src/popover/mod.rs:445-455` (`place`, rule 2). tray-icon gives the icon rect as logical × the status item window's own `backingScaleFactor` (`tray-icon-0.26.1/src/platform_impl/macos/mod.rs:539-550`). `place` takes the **first** monitor whose logical rect holds `icon / that monitor's scale`. An icon on a 1× display's menu bar, divided by 2, often lands inside the 2× display listed first. Then the popover opens on the other display, mid-screen, not under the icon. That breaks AC 3 ("opens the popover under the icon") and §8 "Multiple displays".
- Reproduced with a temporary probe (`crates/core/examples/probe_043.rs`, deleted), calling `ocui_core::popover::place` with winit's macOS monitor coordinates (`winit-0.30.13/src/platform_impl/macos/monitor.rs:234-249`: logical × own scale).
- Fixed looks like this: when more than one monitor "holds" the icon in its own scale, pick the one whose menu-bar band holds it. That is the icon's logical top within `[area.y, area.y + MENU_BAR_H]`, or the nearest top edge. Add the layouts in the table below to T9. Each must land on the icon's own display.
- Class: a coordinate system that mixes scales, resolved by first match. Sibling table (icon on the named display; `w` 320, `h` 300):

| shape                                                                                                                          | result                                               |
| ------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------- |
| A: laptop 2× main (0,0,1440×900); external 1× **below** at (0,900,1920×1080); icon on the external's bar at logical (1800,900) | placed (745.5, 466) on the laptop: **wrong display** |
| B: laptop 2× main; external 1× **right**, 1280 wide; icon at logical (2600,0)                                                  | placed (1112, 16) on the laptop: **wrong display**   |
| C: laptop 2× main; external 1× right, 1920 wide; icon at logical (3200,0)                                                      | correct                                              |
| D: laptop 2× main; external 1× above; icon on the external at logical (1800,−1080)                                             | correct                                              |
| E: icon on the laptop's bar (logical 1300), external 1× right                                                                  | correct                                              |
| F: layout A with the external listed first                                                                                     | correct (order-dependent)                            |
| G: three displays (1× main, 2× middle, 1× right); icon on the 2×                                                               | correct                                              |

- needs permanent test (probe body, as a T9 case):

```rust
let laptop = Monitor { rect: Rect { x: 0.0, y: 0.0, w: 2880.0, h: 1800.0 }, scale: 2.0 };
let below = Monitor { rect: Rect { x: 0.0, y: 900.0, w: 1920.0, h: 1080.0 }, scale: 1.0 };
let p = place(Some(Rect { x: 1800.0, y: 900.0, w: 22.0, h: 24.0 }), 320.0, 300.0, &[laptop, below]);
assert!(p.y >= 900.0, "{p:?}"); // today: Placement { x: 745.5, y: 466.0, h: 300.0 }
```

### F2 — T17 does not test the `Cancel sign-in` and `Install Helper…` rows its Test-table row claims

- `crates/agent/tests/menu_flow.rs:1882` `popover_rows_send_their_menu_click`. Plan T17 says it covers each row "while connected with the kill switch on, a pending sign-in, the helper missing and idle", with the effects "(Disconnect, `KillSwitchOff`, `CancelSignIn`, install, open Settings, View logs, Quit question)". The test covers Disconnect, `KillSwitchOff`, View logs, Settings, Quit and connect. No scenario has a pending sign-in or a missing Helper, so the `CancelSignIn` and `HelperAction` action rows (AC 6's closed list, and switch row 4) are never clicked through the popover. Found by reading the assertions against the plan row (check a2).
- Fixed looks like this: add a pending sign-in (the `Cancel sign-in` row and the switch, whose target is `CancelSignIn`, each give the cancel effect) and a missing Helper (`Install Helper…` gives the install effect) to T17. If not, the T17 row must say why they are out.
- Class: a "pass" row that claims more scenarios than its test runs. Siblings checked:

| shape                                                                      | result                                       |
| -------------------------------------------------------------------------- | -------------------------------------------- |
| T17 rows: Disconnect / Kill switch / View logs / Settings / Quit / connect | asserted                                     |
| T17 rows: `Cancel sign-in`, `Install Helper…`                              | not asserted                                 |
| T13 "pending click, quitting, prompt open"                                 | asserted (`card_tests.rs:230, 251, 270-277`) |
| T16 "all 14 ids"                                                           | asserted (`every_item_view`)                 |
| T26 `ScaleFactorChanged`                                                   | not asserted (F3)                            |

### F3 — [wording] T26's Test-table row says `ScaleFactorChanged` → `DisplayChanged` is asserted; the test cannot build that event

- `docs/03-backlog/tasks/p04-ui-refresh/043-log-plan.md:270`. `tray.rs` `window_events_map_to_popover_inputs` asserts only `Focused(false)` and four `None` events. Its own comment says `ScaleFactorChanged` is not built (winit's `InnerSizeWriter` has no public constructor). The code arm (`tray.rs` `popover_event_input`) is right.
- Replace, at 043-log-plan.md:270, old: "window events: `Focused(false)` → `FocusLost`, `ScaleFactorChanged` → `DisplayChanged`, `Focused(true)`, `Moved`, `RedrawRequested` → `None`." → new: "window events: `Focused(false)` → `FocusLost`; `Focused(true)`, `Moved`, `RedrawRequested`, `CloseRequested` → `None`. `ScaleFactorChanged` → `DisplayChanged` is not asserted: winit 0.30's `InnerSizeWriter` has no public constructor; the one-line arm is checked by review and the core state row (open × `DisplayChanged` → Close)."

### F4 — [wording] Four doc lines in the diff's area are false or stale

- `docs/01-technical-specs/01-architecture/decisions/0017-menu-bar-popover-instead-of-muda-menu.md:8` (new on this branch, 9cde515). muda 0.21 also has icon items, submenus and predefined items (`muda-0.21.2/src/items/{icon,submenu,predefined}.rs`). Old: "a native `muda` menu can draw only text items, check marks and separators." → new: "a native `muda` menu draws only menu items (text, check marks, icons, submenus and separators), not a card with switches or coloured status dots."
- Same file, line 12. No `UiCommand` type exists. Old: "sends the same `UiCommand` messages" → new: "sends the same `UiMsg::Menu` messages".
- `crates/agent/src/cli.rs:38-39` (the `--settings` help text). Old: "in the running Agent when one holds the lock (instead of its menu)" → new: "in the running Agent when one holds the lock (instead of its popover)".
- `crates/agent/src/lib.rs:1`. Old: "the menu shows the" → new: "the menu-bar popover shows the".

## Probes (new or differing from the impl log)

| probe                                                                  | result                                                                                                     |
| ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `place` multi-display layouts A–G (F1 table)                           | A, B wrong display                                                                                         |
| tray-icon rect units (source)                                          | logical × status-window backing scale, top-left via `CGDisplayPixelsHigh(main)`: matches `place`'s premise |
| winit macOS monitor position/size units (source)                       | logical × own scale; `set_outer_position` takes logical: matches                                           |
| tray-icon icon height cap (source, icon.rs doc claim "shown at 22 pt") | `MAX_ICON_HEIGHT = 22.0`: claim holds                                                                      |
| popover window desync: `Open` output with no controller                | state goes Open with no window (only during shutdown): note                                                |
| G3 fence siblings                                                      | covered by the parallel security pass (`043-log-rev-r1-sec.md`, probes a–q, no bypass); not repeated       |
| `★`/`⌘` sources outside rows (`DEFAULT_MARK` uses)                     | only Profile item labels (`ui_model/mod.rs:1673`), drawn through `text_galley`: holds                      |

## Notes (non-blocking)

- accept: `general.md:6,18,107` and `architecture.md:5,12` still say "tray-icon + muda". The plan says keel generates these stack strings; muda stays in the dependency graph.
- accept: `apply_popover(Open)` with no controller leaves the state `Open` with no window. This can happen only after `finish` takes the controller.
- accept: T27's red runs are manual (plan Known limit 8). The fence lists are pinned by `manifest.rs`, a parsed-TOML check (guard).

## Commands run

| command                                                                                | exit          |
| -------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`                                                                     | 0             |
| `git diff origin/dev...HEAD` (stat, per path)                                          | 0             |
| `grep`/`sed` over the task doc, plan, impl log, requirements rows, AGENT-RULES, app.md | 0             |
| `grep`/`sed` over tray-icon 0.26.1, winit 0.30.13, muda 0.21.2 sources                 | 0             |
| `cargo run -q -p ocui-core --example probe_043` (temporary probe, deleted)             | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc <043 task doc>`             | 1 (reuse: no) |
| `node scripts/claims-scan.mjs` (90 lines)                                              | 0             |
