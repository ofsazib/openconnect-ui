# 043 — review r1 (plan)

verdict: FAIL
mode: plan
pass_sha: 28e18aa169ca3c1c1df067ea51a77c013f01d6cf

Plan review of `043-log-plan.md` at 28e18aa. Nothing was built and nothing was run: no tests, no `make`, no probes, no 4.0 reuse check (plan mode). The full gate was not run, by policy.
Read: the task doc, the plan, ADR 0017, spec A3 and the §F1 rows (NFR-UX-001, FR-MENU-001, FR-MENU-002), and `general.md` (_Desktop_, _app_, _Claims and guards_). I also read tray-icon 0.26.1 `src/lib.rs` and `platform_impl/macos/mod.rs` to check the G3 threat claim, and grepped the README and the spec docs for the doc-fix sites.

## Checklist

| item                            | result                                                                                                                                                                                  |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model / refusal shapes | FAIL: G3's threat line is false and its default branch does not refuse (F2). G1, G2 and G4 are fine. §8b is N/A (not security_sensitive).                                               |
| 2 Kinds                         | pass: these lists are closed and complete: `MenuId` mapping, `PopoverInput` and `PopoverOutput`, switch rows, `Dot`, `EmptyKind`, keys, tray events, window events and placement cases. |
| 3 Locks                         | N/A: main thread only, no lock                                                                                                                                                          |
| 4 AC → test rows                | FAIL: F1 (AC 7, the §13 display-change line and the sleep tap wiring have no red→green row)                                                                                             |
| 5 Known limits                  | FAIL as written: limits 1–3 and 4–6 are not placed in the task doc §8 with exact text (F3).                                                                                             |
| 6 Siblings                      | FAIL: `TrayIcon::new` / `TrayIcon::with_id` with `TrayIconAttributes.menu` is missing (F2).                                                                                             |
| 7 Doc fixes                     | FAIL: missing sites and a row with no text (F3, F4)                                                                                                                                     |
| 8 Outbound order                | N/A: no outbound call or job                                                                                                                                                            |
| 9 Stale text                    | pass                                                                                                                                                                                    |

Self-review corrections: items 4, 6 and 7 are marked `pass` in the plan, but F1, F2, F3 and F4 show they fail.

## Findings (most severe first)

### F1 — AC 7, the §13 display-change line and the sleep path have no test for the new wiring (check 4)

- Plan T24 (AC 7) cites only the existing controller `take_menu_wish` tests and the T6 state rows. Neither tests the line this task changes: `apply_menu_wish` used to call `show_menu` and now has to feed `PopoverInput::Activate`. T24 has no red path, so a build that forgets the change still passes.
- §13 "when … a display change happens, then it closes". Known limit 2 says the main mechanism is the 500 ms poll (`monitors_of(..) != win.monitors` → `DisplayChanged`), and no row tests it. T26 covers `ScaleFactorChanged` only.
- Sleep/wake: T25 tests `SystemSink::with_ui` alone. Nothing tests that `controller.start_monitors` passes the tap, or that a `UiMsg::Power` reaching the tray closes an open popover (one `popover_input_of` table plus T6 does not join the two). `general.md` → _Desktop_ → OS events wants a test where the task touches sleep/wake.
- Fixed when the plan adds rows like these:
  - `tray.rs :: menu_wish_feeds_activate`: a pure `popover_input_of_wish` (or the equivalent), red against today's `show_menu` path.
  - `tray.rs :: monitor_list_change_is_display_changed`: a pure `display_input(shown, now) -> Option<PopoverInput>` over equal, added, removed, moved and rescaled lists.
  - A controller-level test: a fake power event under `start_monitors` gives `UiMsg::Power` on the UI sink.
- Class: an AC or §13 line mapped only to unchanged tests or to one half of a chain.

| shape                                                   | result          |
| ------------------------------------------------------- | --------------- |
| AC 7: the Activate wish feeds the popover               | no row tests it |
| display change: the poll finds a different monitor list | no row tests it |
| display change: ScaleFactorChanged                      | T26 covers it   |
| sleep: the controller passes the tap                    | no row tests it |
| sleep: Power → SleepWake mapping                        | T25 covers it   |

### F2 — G3 tray-menu fence: the threat line is false and a sibling is missing (checks 1 and 6)

- The plan's G3 threat line says "tray-icon 0.26.1 takes a menu only through `with_menu` / `set_menu`". That is false. `tray-icon-0.26.1/src/lib.rs:184` has `pub menu: Option<Box<dyn menu::ContextMenu>>` on `TrayIconAttributes`, which `TrayIcon::new(attrs)` (line 486) and `TrayIcon::with_id(id, attrs)` (line 500) take. Neither is in the fence or in _Siblings_.
- The fence lists six banned paths. Anything not on that list passes, so the "closed allow-list" column is not what the mechanism enforces (`general.md` → _Guards_ rule 5).
- What actually holds the guard is the ban on the `Menu` and `Submenu` types: per the plan, these are muda 0.21's only `ContextMenu` implementors, so no menu value can be built without naming one.
- Fixed when:
  - The threat line and invariant are restated on that type ban (the method bans become defence in depth).
  - _Siblings_ lists `TrayIcon::new`, `TrayIcon::with_id` and `TrayIconAttributes { menu, .. }` as covered by the type ban.
  - T27's red run adds `TrayIcon::new(TrayIconAttributes { menu: Some(Box::new(Menu::new())), ..Default::default() })` and shows it fails `make lint`.
- Class: a deny-list fence whose stated coverage is wider than its list.

| shape                                               | result                                                                 |
| --------------------------------------------------- | ---------------------------------------------------------------------- |
| `TrayIconBuilder::with_menu`                        | listed                                                                 |
| `TrayIcon::set_menu` / `show_menu`                  | listed                                                                 |
| `TrayIcon::new(TrayIconAttributes{menu: Some(..)})` | not listed (only the type ban catches it, and no test shows that)      |
| `TrayIcon::with_id(id, attrs{menu})`                | not listed                                                             |
| `ContextMenu::ns_menu()` + objc `setMenu`           | not listed (needs `unsafe`; covered by Known limit 8 only if restated) |

### F3 — [wording] Task doc §8 Known-limit row has no text, and the deviations are not recorded (check 7)

- In the plan's Doc fixes table, the last row ("task doc §8 | — | add Known limits 1–3") has no exact text. Limits 4 and 6 (the switch connects only the Default Profile; the card fields only while connected) narrow AC 5 and AC 4 as written, so they belong in the task doc too.
- Exact text for the orchestrator to append under `docs/03-backlog/tasks/p04-ui-refresh/043-menu-bar-popover-with-a-status-card-in-place-of-the-native-menu.md` §8. Add these after the line "- Known limits: no arrow pointer and no translucent material (ADR 0017).":
  - "- Known limit: a tray click within 300 ms of a focus-loss close is taken as the closing click (`REOPEN_GRACE`); the constant is not verified against AppKit's event order (QA: the second click closes)."
  - "- Known limit: a display change is found by polling the monitor list every 500 ms while the popover is open (plus `ScaleFactorChanged`), so the close can come up to 500 ms after the change."
  - "- Known limit: placement is clamped to the monitor's full bounds, not its visible frame, so the popover can overlap the Dock."
  - "- Known limit: while disconnected, the card switch connects the Default Profile only; with no Default Profile it is disabled (the Profile rows connect)."
  - "- Known limit: the card's Profile / IP / Uptime fields are shown only while connected to a listed Profile; every other state shows today's status line, which names the Profile where today's does."
  - "- Known limit: the Traffic line is not in the popover (Out of Scope); History shows it."

### F4 — [wording] Doc-fix sites missing from the Doc fixes table (check 7)

- `README.md:49-50`: "launching it again (double-click, `open -n`) opens the running app's\nmenu and exits;" → "launching it again (double-click, `open -n`) opens the running app's\nmenu-bar popover and exits;"
- `README.md:56`: "the menu reads `Install the Helper to connect`" → "the menu-bar popover reads `Install the Helper to connect`"
- `README.md:67`: "shows `Helper install failed (exit <n>)` in the menu." → "shows `Helper install failed (exit <n>)` in the menu-bar popover."
- `docs/01-technical-specs/07-coding-standards/app.md:75-76`: "the tray\n icon and its menus are created and touched only there" → "the tray\n icon and the popover window are created and touched only there"

## Non-blocking notes

- accept: `keys.rs` imports `Code`/`Modifiers` through `tray_icon::menu::accelerator`. AC 9 holds because these are not menu types. Importing them through `global_hotkey::hotkey` would take every `tray_icon::menu` path out of the Agent; the implementer's choice.
- accept: T2 `make bundle` in a quick run. It is the only check of AC 1's `check-bundle.sh` line.
- accept (the reviewer agrees with the implementer's flag): the Traffic line is omitted per §3 Out of Scope. Keel-generated stack strings that mention muda stay unchanged.
- defer (build review): `PopoverModel::height()` does not say whether the `Disconnect` row is counted in `profiles` or in `actions`. When `h` is clamped below the content height, only the Profile list scrolls, so on a short screen the footer could be cut. Check at build.

## Commands run

| command                                                                           | exit |
| --------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                | 0    |
| `git rev-parse HEAD` / `git log -1 -- 043-log-plan.md` / `git status --short`     | 0    |
| `grep` over README.md, docs/01-technical-specs, crates, packaging (doc-fix sites) | 0    |
| `grep`/`sed` over `~/.cargo/registry/.../tray-icon-0.26.1/src` (G3 claim)         | 0    |
