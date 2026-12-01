# 043 — development plan

run: quick · round 1 · mode: build · plan review: yes

## Architecture & Design

The `muda` menu is replaced by a borderless egui window (the popover, ADR 0017) on the Agent's
own winit loop, plus the C1 logo in the tray and the app bundle. Hexagonal layout kept: core
holds the popover's item model, its open/close state machine, its placement and size rules (all
pure, OS-neutral, unit-tested); the Agent's `ui/` draws it with egui and feeds it winit and
tray-icon events; `platform/` gains two thin window methods and nothing else. No new `unsafe`,
no new IPC message, no new stored data.

### Core (`ocui-core`, OS-neutral, no egui, no winit)

- **`ui_model::view`**
  - `View` gains `card: Card` and `empty: Option<EmptyKind>` (built only in `UiModel::view`).
  - `enum EmptyKind { NoProfiles, Unreadable }` (closed): `Some` exactly when the `NoProfiles`
    item is in `items` (today's `NO_PROFILES` / `PROFILES_UNREADABLE` choice, by the model's
    `unreadable` flag, not by label text).
  - `struct Card { title: &'static str, fields: Vec<(CardField, String)>, switch: Switch,
marked: Option<(ProfileId, Dot)> }`.
  - `title`: closed table over `View::icon` (exhaustive match, no wildcard): `Disconnected` →
    `Disconnected`, `Connecting` → `Connecting`, `Connected` → `Connected`, `Reconnecting` →
    `Reconnecting`, `Error` → `Error`. The status line (`View::status`, today's wording,
    unchanged) is shown under it.
  - `enum CardField { Profile, Ip, Uptime }`; `fields` = `[(Profile, <name>), (Ip, <ip>),
(Uptime, uptime_text(up))]` only for the `Connected` row with a listed Profile (the three
    parts of today's `<name> · <ip> · up 1h 23m`, built by the same code so
    `fields` joined with `" · "` equals `status`); empty for every other status-table row.
  - `struct Switch { on: bool, enabled: bool, target: Option<MenuId> }`, closed table, first
    matching row (computed in `UiModel::card`):

    | #   | condition                                                          | on    | target         | enabled               |
    | --- | ------------------------------------------------------------------ | ----- | -------------- | --------------------- |
    | 1   | a `Profile(p)` item is checked (active: `Disconnect <name>`)       | true  | `Profile(p)`   | that item's `enabled` |
    | 2   | the `Disconnect` item is present (active Profile not listed)       | true  | `Disconnect`   | that item's `enabled` |
    | 3   | the Reconnect policy's Profile `r` has its `Cancel reconnect` item | true  | `Profile(r)`   | that item's `enabled` |
    | 4   | the `Cancel sign-in` item is present                               | true  | `CancelSignIn` | that item's `enabled` |
    | 5   | the Default Profile `d` resolves to a listed Profile               | false | `Profile(d)`   | that item's `enabled` |
    | 6   | otherwise                                                          | false | `None`         | false                 |

    So the switch is a second way to click one existing item: it sends that item's `MenuId`,
    and `UiModel::on_click` re-checks it against the current view (a disabled or absent item
    does nothing, existing rule).

  - `enum Dot { Off, Busy, Up }`; `marked`: the active Profile → `Up` while `Connected`, `Busy`
    while `Connecting` / `AwaitingOtp` / `Disconnecting`; else the Reconnect policy's Profile
    (`Waiting`, `Offline`, `Attempting`) → `Busy`; else `None`. Every other row's dot is `Off`.
  - `same_structure` also ignores `card` (like `status`); doc updated.
- **New module `ocui_core::popover`** (`crates/core/src/popover/mod.rs`, tests in
  `popover/tests.rs`):
  - `PopoverModel::of(view: &View) -> PopoverModel` — the popover's items from the menu's
    items by this closed table, an exhaustive `match` over `MenuId` with no wildcard arm (a new
    `MenuId` does not compile until placed):

    | `ItemSpec`                                      | popover                                                                                                                                  |
    | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
    | `Separator`                                     | dropped (sections replace it)                                                                                                            |
    | `Status`                                        | the card (title, status line, fields, switch)                                                                                            |
    | `Traffic`                                       | dropped (task Out of Scope: no live throughput)                                                                                          |
    | `HelperAction`, `CancelSignIn`, `KillSwitchOff` | action row (button, label and `enabled` as the item)                                                                                     |
    | `HelperNote`, `Note`, `HotkeyNote`              | note (text, not focusable)                                                                                                               |
    | `NoProfiles`                                    | `EmptyKind::NoProfiles` → action row `Add Profile…` (`ADD_PROFILE`) sending `Settings`; `Unreadable` → note `Profiles could not be read` |
    | `Profile(id)`                                   | Profile row: label, `enabled`, dot (`card.marked` or `Off`), shortcut = `hint`'s `Shortcut::label()` when `hint` names this id           |
    | `Disconnect`                                    | Profile-section row `Disconnect`                                                                                                         |
    | `Settings`, `ViewLogs`, `Quit`                  | footer rows; shortcuts `⌘,` (Settings) and `⌘Q` (Quit)                                                                                   |

  - `struct Row { id: MenuId, label: String, enabled: bool, shortcut: Option<String> }`,
    `struct ProfileRow { row: Row, dot: Dot }`, `PopoverModel { title, icon: IconKind, status,
fields, switch, actions: Vec<Row>, notes: Vec<String>, profiles: Vec<ProfileRow>, footer:
Vec<Row> }`.
  - Layout constants (egui points): `WIDTH = 320.0`, `PAD = 12.0`, `CARD_H = 64.0`,
    `FIELD_H = 18.0`, `ROW_H = 26.0`, `NOTE_H = 20.0`, `GAP = 8.0`, `MAX_PROFILE_ROWS = 8`.
    `PopoverModel::height()` = `2·PAD + CARD_H + fields·FIELD_H + actions·ROW_H + notes·NOTE_H

* min(profiles, 8)·ROW_H + 3·ROW_H + 3·GAP`(one`ROW_H`for the empty row counts in
 `actions`). Rows past the 8th scroll inside a list of height `8·ROW_H`.
  - State machine `PopoverState { Closed { focus_closed_at: Option<Instant> }, Open }` with
    `on(&mut self, input: PopoverInput, now: Instant) -> PopoverOutput`. `PopoverInput` (closed):
    `TrayClick`, `Activate`, `Escape`, `FocusLost`, `Chosen`, `SleepWake`, `DisplayChanged`,
    `WindowFailed`. `PopoverOutput` (closed): `Open`, `Close`, `Focus`, `Nothing`. Table (an
    exhaustive `match` on `(state, input)`, no wildcard):

    | state       | input                                                                          | next                | output                                                          |
    | ----------- | ------------------------------------------------------------------------------ | ------------------- | --------------------------------------------------------------- |
    | `Closed{t}` | `TrayClick`, `t` = `Some(at)` and `now < at + REOPEN_GRACE`                    | `Closed{None}`      | `Nothing` (the click that took focus away is the closing click) |
    | `Closed{_}` | `TrayClick` otherwise                                                          | `Open`              | `Open`                                                          |
    | `Closed{_}` | `Activate`                                                                     | `Open`              | `Open`                                                          |
    | `Closed{t}` | `Escape`, `FocusLost`, `Chosen`, `SleepWake`, `DisplayChanged`, `WindowFailed` | `Closed{t}`         | `Nothing`                                                       |
    | `Open`      | `TrayClick`, `Escape`, `Chosen`, `SleepWake`, `DisplayChanged`, `WindowFailed` | `Closed{None}`      | `Close`                                                         |
    | `Open`      | `FocusLost`                                                                    | `Closed{Some(now)}` | `Close`                                                         |
    | `Open`      | `Activate`                                                                     | `Open`              | `Focus`                                                         |

    `REOPEN_GRACE = 300 ms` (unverified constant, Known limits).

  - Keys: `enum PopKey { Escape, Comma, Q }`, `key_command(key, command: bool) ->
Option<KeyCommand>`, `KeyCommand { Close, Choose(MenuId) }`, closed table: `(Escape, _)` →
    `Close`; `(Comma, true)` → `Choose(Settings)`; `(Q, true)` → `Choose(Quit)`; every other
    pair → `None`. Arrow keys, Tab, Space and Enter are egui's own focus and click keys (egui
    0.37 `Memory` moves focus on `ArrowUp` / `ArrowDown`).
  - Placement: `struct Monitor { x, y, w, h, scale: f64 }` (physical pixels as winit reports
    them, per-monitor scale), `struct PhysRect { x, y, w, h: f64 }` (tray-icon's rect),
    `place(icon: Option<PhysRect>, w: f64, h: f64, monitors: &[Monitor]) -> Placement { x, y,
h: f64 }` (logical points, top-left origin, the coordinates winit's `LogicalPosition` takes
    on macOS). Rules, in order:
    1. Each monitor's logical rect = its physical rect / its own scale.
    2. The icon's logical rect = its physical rect / the scale of the first monitor whose
       logical rect holds the icon's centre so converted; that monitor is the target. None
       holds it → the target is the monitor nearest to the converted centre (by distance to
       its rect), with its scale. No monitor → no clamp (rule 4 without bounds).
    3. No icon rect (an `Activate` before any click and `TrayIcon::rect()` = `None`) → the
       target is the first monitor; the anchor is its top-right corner minus `MARGIN = 8`
       horizontally, and `MENU_BAR_H = 24` down.
    4. `x = icon centre − w/2`, `y = icon bottom + 4`; `h = min(h, target height − 2·MARGIN)`;
       `x` clamped to `[left + MARGIN, right − w − MARGIN]` (to `left + MARGIN` when `w` is
       wider than the target), `y` clamped to `[top, bottom − h − MARGIN]`.

- **`theme::Palette`** gains `ok: Rgb` (the `Up` dot): `LIGHT` `0x24 0x8A 0x3D`, `DARK`
  `0x30 0xD1 0x58`; `Busy` uses `warn`, `Off` uses `secondary_text`, the card's `Error` title
  uses `error`.

### Agent (`crates/agent`)

- **`ui/popover_view.rs`** (new, egui only): `pub fn draw(ui, &PopoverModel) ->
Vec<PopoverAction>`, `PopoverAction { Choose(MenuId), Toggle(MenuId), Close }` (closed).
  Layout: card group (title row = `theme::Toggle` labelled with the title, `on` = `switch.on`,
  disabled unless `switch.enabled`; a flip gives `Toggle(target)`; the status line under it;
  the fields as `Profile` / `IP` / `Uptime` label rows), actions and notes, the Profile list in
  a `ScrollArea::vertical().max_height(8·ROW_H)` (each row a button with its label, a dot
  painted on its left, the shortcut right-aligned as its own label), the empty row, the
  footer. A row click gives `Choose(id)`. Keys read from `ui.input` through
  `popover::key_command`: `Close` → `PopoverAction::Close`, `Choose(id)` → `Choose(id)`. The
  first frame requests focus on the first enabled focusable widget (the switch when enabled,
  else the first enabled row), so the keyboard works at once and the focus ring shows.
- **`ui/tray.rs`**
  - The tray is built with no menu (`TrayIconBuilder::new().with_icon_templated(..)
.with_tooltip(..).build()`); `build_menu`, `muda_text`, `Shown.status/traffic` and the
    `MenuEvent` handler are removed; the icon is still re-set only when `(icon, frame)` changes.
  - `run` installs `TrayIconEvent::set_event_handler`: `tray_click_of(&TrayIconEvent) ->
Option<PhysRect>` — `Click { button: Left | Right, button_state: Down, rect, .. }` → the
    rect; every other event (up, middle, enter, move, leave, double-click) → `None` — sent as
    `UserEvent::TrayClick(PhysRect)` through the proxy.
  - `UserEvent::Menu(String)` stays (the self-test and `--perf-quit-after-secs` Quit path).
  - `TrayApp` gains `popover: PopoverState`, `popover_window: Option<PopoverWin { window:
EguiWindow, shown: PopoverModel, monitors: Vec<Monitor>, focused_once: bool }>`,
    `last_icon_rect: Option<PhysRect>`.
  - `fn popover_input(&mut self, event_loop, input)` runs `PopoverState::on` and applies its
    output: `Open` → compute `PopoverModel::of(&controller.view(now))`, `place(...)` with
    `monitors_of(event_loop.available_monitors())`, open `EguiWindow` with
    `popover_window_attributes(pos, size)` (title `OpenConnect UI`, no decorations, not
    resizable, `AlwaysOnTop`), `theme::install`; open failure → log
    `popover_window_failed` and feed `WindowFailed`. `Close` → drop the window. `Focus` →
    `focus()`. `Nothing` → nothing.
  - Sources of inputs: `UserEvent::TrayClick(r)` → store `r`, `TrayClick`; the controller's
    menu wish (`Effect::ShowMenu`, Activate from 037 and the reopen handler) → `Activate`,
    taken only once the tray exists (existing rule) with `tray.rect()` as the icon rect;
    popover window events via `popover_event_input(&WindowEvent)`: `Focused(false)` →
    `FocusLost`, `ScaleFactorChanged` → `DisplayChanged`, every other → `None` (fed to egui);
    `UiMsg::Power(_)` via `popover_input_of(&UiMsg)` → `SleepWake` (every other `UiMsg` →
    `None`); in `about_to_wait` while open: `monitors_of(..) != win.monitors` →
    `DisplayChanged`, and the loop's next wake is at most `DISPLAY_POLL = 500 ms` away.
  - `draw_popover`: `theme::apply(appearance)`, `window.frame(|ui| actions =
popover_view::draw(ui, &model))`, focus once after the first frame; then per action:
    `Choose(id)` → `Chosen` (the window closes first, so a `Quit` question or the Settings
    window is not under an always-on-top popover) then `dispatch(UiMsg::Menu(id.to_string()))`;
    `Toggle(id)` → `dispatch(UiMsg::Menu(id.to_string()))`, popover stays open; `Close` →
    `Escape`.
  - Live card: after each `dispatch` and each `about_to_wait`, a new `PopoverModel::of(view)`
    that differs from `win.shown` → `request_inner_size` when `height()` changed, and redraw.
  - AccessKit events and `ThemeChanged` of the popover window are routed by window id like the
    other windows; `finish` drops the popover window.
- **`runtime/system.rs`**: `SystemSink` gains an optional UI tap: `SystemSink::new(driver)`
  (unchanged) and `with_ui(self, Arc<dyn UiSink>)`; `send(WillSleep | DidWake)` also sends
  `UiMsg::Power(PowerEvent::WillSleep | DidWake)` to the tap; `Path` and `WifiChanged` go to
  the driver only. `Debug` written by hand (the tap has no `Debug`).
  `runtime/mod.rs`: `UiMsg::Power(PowerEvent)`, `enum PowerEvent { WillSleep, DidWake }`.
  `ui/controller.rs`: `start_monitors` passes the controller's UI sink as the tap;
  `UiMsg::Power(_)` → no effect in the controller.
- **`platform/egui_window.rs`**: `set_outer_position(LogicalPosition<f64>)` and
  `request_inner_size(LogicalSize<f64>)` (one winit call each).
- **`ui/icon.rs`**: the C1 glyph drawn in code on a 44 px canvas (tray-icon shows an image
  taller than 22 px at 22 pt, so 44 px is a 2× image; the glyph fills the middle 36 px = the
  18 pt artwork of `packaging/logo/menubar-*.svg`, 2 px per SVG unit, 4 px margin). Shapes from
  the SVGs, anti-aliased by signed distance (alpha = coverage, RGB 0):
  - arc: centre (9, 9), r 6, from (12.6, 4.2) the long way round (286.8°) to (14.6, 11),
    stroke 1.7, round caps; dashed variant `2 2` along the arc from its start.
  - `Disconnected`: solid arc + centre ring r 1.6 stroke 1.3.
  - `Connecting` A: dashed arc + centre disc r 1.8; B: the dashes shifted by 2 units (the
    animation step).
  - `Connected`: solid arc + tether (9, 9)–(15, 7.6) stroke 1.4 + centre disc r 2 + end disc
    (15.2, 7.5) r 1.6.
  - `Reconnecting`: the `Connected` glyph with the dashed arc.
  - `Error`: the `Disconnected` glyph + a slash (3, 15)–(15, 3), stroke 1.5, round caps.
- **`keys.rs`**: `accelerator_of` and its test part are removed (no menu accelerator);
  `code_of` / `accel_mods` stay for `global-hotkey` (the `keyboard-types` types are imported
  through `tray_icon::menu::accelerator`, a re-export; no menu type is used).
- **Lint fence** (`clippy.toml`, copied into `crates/helper/clippy.toml`):
  `disallowed-types` `tray_icon::menu::Menu`, `tray_icon::menu::Submenu`;
  `disallowed-methods` `tray_icon::TrayIconBuilder::with_menu`,
  `tray_icon::TrayIcon::set_menu`, `tray_icon::TrayIcon::show_menu`,
  `tray_icon::menu::ContextMenu::show_context_menu_for_nsview`.
- **Packaging**: new `packaging/app-icon.sh <out.icns>` (the `sips` + `iconutil` step moved
  out of `bundle.sh`, source fixed to `packaging/logo/app-icon-1024.png`, work dir a
  `mktemp -d` removed on exit); `bundle.sh` calls it; `packaging/icon-1024.png` deleted.
- **Dev-dependency**: `png` (0.18, already in `Cargo.lock` through tray-icon/muda; MIT or
  Apache-2.0) in `[workspace.dependencies]` and the Agent's `[dev-dependencies]`, to decode the
  committed menu-bar PNGs and the icns round trip in tests.

### Threads and IPC

Every piece above runs on the main thread (winit loop, tray-icon and egui callbacks, the
`NSWorkspace` observer block that calls `SystemSink::send`; the proxy send does not wait).
No new IPC message; the control socket (036) and Activate (037) are unchanged; popover actions
are the existing `UiMsg::Menu(<MenuId>)` messages (the task doc's "UiCommand").

## Guards

| guard                     | mechanism                                                                  | invariant                                                                                 | threat line                                                                                                                                                                                                                                                                | closed allow-list                                                                                                                                                                                         | default branch                                                  |
| ------------------------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| G1 popover click → effect | existing `UiModel::on_click` re-check (unchanged)                          | a popover row or the switch acts only as the click of an item enabled in the current view | protects against a stale frame (row disabled since it was drawn) acting; not against a user who clicks an enabled row                                                                                                                                                      | items of `View::items` with `enabled = true`                                                                                                                                                              | absent or disabled id → no effect (test T15 with a stale model) |
| G2 popover item mapping   | by construction: exhaustive `match` on `MenuId`, no wildcard               | each menu item has exactly one popover place                                              | protects against a new `MenuId` silently missing from the popover; not against a wrong placement choice (reviewed in the table)                                                                                                                                            | the 14 `MenuId` arms of the mapping table                                                                                                                                                                 | a `MenuId` variant with no arm does not compile                 |
| G3 tray menu fence        | clippy `disallowed-types` / `disallowed-methods` (compiler-resolved paths) | no `muda` menu reaches the tray                                                           | protects against re-attaching a native menu; tray-icon 0.26.1 takes a menu only through `with_menu` / `set_menu`, shows one only through `show_menu`, and muda 0.21 implements `ContextMenu` only for `Menu` and `Submenu`; not against a menu built through another crate | `TrayIconBuilder::{new, with_icon_templated, with_tooltip, build}`, `TrayIcon::{set_icon_templated, rect}`, `TrayIconEvent::set_event_handler`, `Icon::from_rgba`, `menu::accelerator::{Code, Modifiers}` | the six listed paths fail `make lint`; red run logged (T27)     |
| G4 key table              | exhaustive `match` on `(PopKey, bool)`                                     | only `Esc`, `⌘,`, `⌘Q` act                                                                | not a security guard                                                                                                                                                                                                                                                       | the three rows                                                                                                                                                                                            | every other pair → `None` (T10 loops over all 6 pairs)          |

## Test Table

`status` is `planned` for every row until the build round.

| id  | source                                     | test (file :: name)                                                                                                            | red → green assertion                                                                                                                                                                                                                                                                                                                                                           | status                 |
| --- | ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| T1  | AC 1, §13 line 2                           | `crates/agent/tests/app_icon.rs` :: `app_icon_script_builds_icns_from_c1_logo`                                                 | red: `packaging/app-icon.sh` missing, `packaging/icon-1024.png` present. green: script exit 0 into a temp `.icns`; `iconutil -c iconset` round trip gives the 10 `icon_*.png` files at 16…1024 px; its `icon_512x512@2x.png` decoded (png) has the size of `packaging/logo/app-icon-1024.png` and each RGBA channel within 2 of it on average; `packaging/icon-1024.png` absent | planned                |
| T2  | AC 1, §13 line 2                           | `make bundle` (runs `check-bundle.sh`)                                                                                         | exit 0; `Contents/Resources/AppIcon.icns` exists                                                                                                                                                                                                                                                                                                                                | planned                |
| T3  | AC 2, §13 line 1                           | `ui/icon.rs` :: `every_kind_and_frame_is_a_44px_template`                                                                      | red: 22 px. green: for 5 kinds × 2 frames: 44×44, RGB 0 in every pixel, some alpha 255, some 0                                                                                                                                                                                                                                                                                  | planned                |
| T4  | AC 2, §13 line 1                           | `ui/icon.rs` :: `drawn_glyphs_match_the_c1_assets`                                                                             | red: current rings. green: for disconnected, connecting A, connected: the 36 px centre (alpha ≥ 128 mask) vs `packaging/logo/menubar/StatusBar-<state>Template@2x.png` IoU ≥ 0.80, and higher than its IoU with each of the other two assets                                                                                                                                    | planned                |
| T5  | AC 2, §13 line 1                           | `ui/icon.rs` :: `five_kinds_pairwise_distinct_and_derived`                                                                     | the 6 images (5 kinds, connecting A and B) pairwise unequal; reconnecting ⊇ connected's tether pixels and ⊉ its solid arc; error = disconnected's set pixels plus the slash pixels at (6, 30)…(30, 6)                                                                                                                                                                           | planned                |
| T6  | AC 3, §13 state pairs                      | `popover/tests.rs` :: `state_table_every_pair`                                                                                 | loops over 2 states × 8 inputs: next state and output as the table; (closed, click) → Open; (open, click) → Close; (open, Esc) → Close; (open, focus loss) → Close; (open, Activate) → Focus, stays Open; (closed, Activate) → Open                                                                                                                                             | planned                |
| T7  | AC 3, probe P1                             | `popover/tests.rs` :: `click_right_after_focus_loss_close_stays_closed`                                                        | focus-loss close at t; click at t + 299 ms → `Nothing`, Closed; next click → Open; click at t + 300 ms → Open (both sides of the boundary)                                                                                                                                                                                                                                      | planned                |
| T8  | AC 3                                       | `popover/tests.rs` :: `click_opens_under_the_icon`                                                                             | icon (1000, 0, 44, 48) phys on a 2× monitor (0, 0, 3024, 1964): logical icon (500, 0, 22, 24), x = 511 − 160 = 351, y = 24 + 4 = 28                                                                                                                                                                                                                                             | planned                |
| T9  | AC 8, §13 edge line                        | `popover/tests.rs` :: `placement_clamped_at_each_edge`                                                                         | parametrized: icon at the left edge, right edge, bottom edge, over the top (auto-hidden bar: y < 0), on a second monitor right of the first, on a 1× monitor left of a 2× one, between monitors (nearest), no monitor, no icon rect (Activate): x ∈ [left + 8, right − w − 8], y ∈ [top, bottom − h − 8], h ≤ height − 16; popover wider than the screen → x = left + 8         | planned                |
| T10 | AC 6 (⌘, ⌘Q), G4                           | `popover/tests.rs` :: `key_table_closed`                                                                                       | all 6 `(PopKey, bool)` pairs: `(Escape, _)` → Close, `(Comma, true)` → Choose(Settings), `(Q, true)` → Choose(Quit), `(Comma, false)`, `(Q, false)` → None                                                                                                                                                                                                                      | planned                |
| T11 | AC 4, §13 card line, §13 error line        | `ui_model/card_tests.rs` :: `card_per_connection_state`                                                                        | parametrized over disconnected, connecting, connected, reconnecting (waiting, attempting, offline), error (helper down, exit reason, gave up, kill switch on): `title` as the table, `view.status` equals today's text (literal strings), `fields` empty except connected                                                                                                       | planned                |
| T12 | AC 4, §13 card line                        | `ui_model/card_tests.rs` :: `connected_fields_are_the_status_parts`                                                            | connected `Work`, ip `10.0.0.2`, 83 min: fields `[Profile "Work", Ip "10.0.0.2", Uptime "up 1h 23m"]`, joined by `" · "` = `status`; unknown Profile → fields empty, status `Connected (unknown Profile)`                                                                                                                                                                       | planned                |
| T13 | AC 5, card switch                          | `ui_model/card_tests.rs` :: `switch_table_rows`                                                                                | each of rows 1–6 hit; for each, `target`'s item exists in `items` with `enabled` = `switch.enabled` (loop over a state matrix incl. pending click, quitting, prompt open)                                                                                                                                                                                                       | planned                |
| T14 | AC 5                                       | `ui_model/card_tests.rs` :: `switch_click_disconnects_and_connects`                                                            | connected: `on_click(switch.target)` → `[Disconnect …]` effect; disconnected with default `d`: → `[Connect d …]` effect                                                                                                                                                                                                                                                         | planned                |
| T15 | G1, probe P4                               | `ui_model/card_tests.rs` :: `stale_popover_click_does_nothing`                                                                 | model built while idle; state goes connecting (other rows disabled); click on the stale model's other Profile row id → no effect, state unchanged                                                                                                                                                                                                                               | planned                |
| T16 | AC 6, §13 item line                        | `popover/tests.rs` :: `item_mapping_closed_table`                                                                              | one view per `MenuId` placement (all 14 ids reached across views): each lands in its table place; `Traffic` and `Separator` absent; footer = `[Settings… ⌘,, View logs, Quit ⌘Q]`; the Default Profile row has the hotkey's label as shortcut                                                                                                                                   | planned                |
| T17 | AC 6, §13 item line                        | `crates/agent/tests/menu_flow.rs` :: `popover_rows_send_their_menu_click`                                                      | for each row `PopoverModel::of(view)` gives while connected with the kill switch on, a pending sign-in, the helper missing and idle: `UiMsg::Menu(row.id.to_string())` into the controller gives the effect the menu click gives today (Disconnect, `KillSwitchOff`, `CancelSignIn`, install, open Settings, View logs, Quit question)                                          | planned                |
| T18 | §8 no Profiles, §13 empty line             | `popover/tests.rs` :: `no_profiles_add_profile_row_opens_settings` + `menu_flow.rs` :: `add_profile_row_opens_settings`        | `NoProfiles` → action row `Add Profile…` id `Settings` enabled; controller: its click → Settings window wish `Show`; `Unreadable` → note `Profiles could not be read`, no row                                                                                                                                                                                                   | planned                |
| T19 | §8 > 8 Profiles, §13 12 Profiles           | `popover/tests.rs` :: `height_caps_at_eight_profile_rows` + `ui/popover_view.rs` :: `twelve_profiles_scroll_inside_max_height` | height(7) < height(8) = height(12); kittest at `WIDTH × height()`: list rect height ≤ 8·ROW_H, row 12 outside the visible rect at first, inside after 11 ArrowDown presses from row 1; footer `Quit` rect inside the window                                                                                                                                                     | planned                |
| T20 | §13 a11y                                   | `ui/popover_view.rs` :: `rows_keep_labels_and_switch_exposes_state`                                                            | AccessKit: a `Button` per row with today's label (`★ Work`, `Disconnect ★ Work`, `Settings…`, `View logs`, `Quit`, `Turn Off Kill Switch`); the switch a `CheckBox` labelled `Connected` with toggled true, `Disconnected` with toggled false; a disabled row not clickable                                                                                                     | planned                |
| T21 | §4c arrow keys, §13 keyboard reach         | `ui/popover_view.rs` :: `arrow_keys_move_between_rows`                                                                         | first frame focuses the switch (or first enabled row); ArrowDown moves focus to the next row label, ArrowUp back; Space on a focused row → `Choose(id)`                                                                                                                                                                                                                         | planned                |
| T22 | AC 3 Esc, AC 6 ⌘, ⌘Q                       | `ui/popover_view.rs` :: `keys_give_actions`                                                                                    | Esc → `[Close]`; ⌘, → `[Choose(Settings)]`; ⌘Q → `[Choose(Quit)]`; `,` alone → `[]`                                                                                                                                                                                                                                                                                             | planned                |
| T23 | AC 5                                       | `ui/popover_view.rs` :: `switch_flip_gives_toggle_of_target`                                                                   | click on the switch → `[Toggle(Profile(p))]` while connected; disabled switch → `[]`                                                                                                                                                                                                                                                                                            | planned                |
| T24 | AC 7 (Activate), §13 state pairs           | existing `menu_flow.rs` (line 808) and `control_flow.rs` (808–864) `take_menu_wish` tests + `tray.rs` T6 rows                  | Activate(Menu) → menu wish once (unchanged); the state rows (closed, Activate) → Open, (open, Activate) → Focus                                                                                                                                                                                                                                                                 | planned                |
| T25 | §4c sleep/wake, §13 sleep line             | `runtime/system.rs` :: `sink_taps_sleep_and_wake_to_ui` + `tray.rs` :: `power_messages_close_the_popover`                      | `SystemSink::with_ui` send WillSleep / DidWake → driver gets `DriverMsg::WillSleep / DidWake` and the UI sink gets `UiMsg::Power(..)`; `Path`, `WifiChanged` → UI sink gets nothing; `popover_input_of(Power(_))` → `SleepWake`; `Tick`, `Menu`, `State` → `None`                                                                                                               | planned                |
| T26 | §4c display change, §13 display line       | `tray.rs` :: `window_events_map_to_popover_inputs` + T6                                                                        | `Focused(false)` → `FocusLost`, `ScaleFactorChanged` → `DisplayChanged`, `Focused(true)`, `Moved`, `RedrawRequested` → `None`; (open, DisplayChanged) → Close                                                                                                                                                                                                                   | planned                |
| T27 | AC 9, G3                                   | `make lint` with the fence + red run                                                                                           | red (logged, not committed): a scratch `TrayIconBuilder::new().with_menu(..)` in `tray.rs` fails `make lint` with `disallowed_methods`; green: `make lint` clean; `tray.rs` has no `with_menu`                                                                                                                                                                                  | planned                |
| T28 | §8 opened while connecting                 | `popover/tests.rs` :: `model_follows_view_changes`                                                                             | `of(view)` connecting ≠ `of(view)` connected (title, fields, switch) — the tray redraws on that difference                                                                                                                                                                                                                                                                      | planned                |
| T29 | §4c click source                           | `tray.rs` :: `only_left_or_right_down_is_a_click`                                                                              | `Click` Left/Right Down → `Some(rect)`; Left Up, Middle Down, `Enter`, `Move`, `Leave`, `DoubleClick` → `None`                                                                                                                                                                                                                                                                  | planned                |
| T30 | popover window                             | `tray.rs` :: `popover_window_attributes_match_the_task`                                                                        | title `OpenConnect UI`, decorations false, not resizable, `AlwaysOnTop`, position and size as given                                                                                                                                                                                                                                                                             | planned                |
| T31 | §9b 024                                    | existing `hotkey_tests.rs`, `keys.rs` tests (minus the accelerator part), `tests/hotkey_flow.rs`                               | pass unchanged                                                                                                                                                                                                                                                                                                                                                                  | planned                |
| T32 | §9b 037                                    | existing `tray.rs` :: `reopen_forwards_activate_menu`, `cli_tests.rs` :: `on_activate_table`                                   | pass unchanged                                                                                                                                                                                                                                                                                                                                                                  | planned                |
| T33 | §9b 042                                    | existing `theme` tests in core and agent                                                                                       | pass; `Palette.ok` covered by the palette test loop                                                                                                                                                                                                                                                                                                                             | planned                |
| T34 | dots                                       | `ui_model/card_tests.rs` :: `marked_profile_dot_per_state`                                                                     | connected → `Up`; connecting, awaiting code, disconnecting → `Busy`; reconnect waiting / offline / attempting → reconnecting Profile `Busy`; idle → `None`                                                                                                                                                                                                                      | planned                |
| —   | §13 Concurrency                            | N/A — UI thread only: every popover input, the tray handler and the power tap run on the main thread; no shared state          |                                                                                                                                                                                                                                                                                                                                                                                 | N/A                    |
| —   | §13 Secrets                                | N/A — no secret-holding type is added or read; the card shows the Profile name and IP as the status line did                   |                                                                                                                                                                                                                                                                                                                                                                                 | N/A                    |
| —   | §13 Desktop IPC                            | N/A — no IPC message added or changed                                                                                          |                                                                                                                                                                                                                                                                                                                                                                                 | N/A                    |
| —   | §8 multiple displays, menu bar auto-hidden | T9 (second monitor, mixed scale, icon above the top)                                                                           |                                                                                                                                                                                                                                                                                                                                                                                 | planned                |
| —   | §8 known limits (no arrow, no material)    | Known limits below; nothing to test                                                                                            |                                                                                                                                                                                                                                                                                                                                                                                 | N/A — documented limit |
| —   | §8b                                        | N/A — not security_sensitive or data_loss                                                                                      |                                                                                                                                                                                                                                                                                                                                                                                 | N/A                    |

## Threat & Probe Matrix

| #   | probe                                                                       | expected                                                                                                                   | test                                                                               |
| --- | --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| P1  | popover open, click on the tray icon: focus loss arrives before the click   | stays closed                                                                                                               | T7                                                                                 |
| P2  | `Focused(false)` of a dropped popover window arrives after a new one opened | routed by window id; ignored                                                                                               | build check: window-event routing by id (`tray.rs` filter, like the other windows) |
| P3  | Activate before the tray exists                                             | wish kept until the tray exists (existing rule), then Open                                                                 | T24                                                                                |
| P4  | row disabled between draw and click                                         | no effect                                                                                                                  | T15                                                                                |
| P5  | Quit chosen in the popover                                                  | popover closes, then the Quit question (NSAlert) is asked; ⌘Q never reaches `NSApp terminate` (`with_default_menu(false)`) | T6 (`Chosen` → Close) + T17 (Quit → `AskQuit`)                                     |
| P6  | display removed while open                                                  | Close; next open placed on a remaining monitor                                                                             | T9 + T26                                                                           |
| P7  | 12 Profiles                                                                 | footer visible, list scrolls                                                                                               | T19                                                                                |
| P8  | sleep/wake while closed                                                     | nothing                                                                                                                    | T6 row `Closed` × `SleepWake`                                                      |
| P9  | hotkey press while open                                                     | effect as today; popover stays open and redraws                                                                            | T28                                                                                |
| P10 | popover window open fails (GPU not ready)                                   | `WindowFailed` → Closed; next click retries                                                                                | T6 rows                                                                            |
| P11 | quitting (Quit wait)                                                        | rows disabled; switch disabled (row 1–5 copy `enabled`)                                                                    | T13                                                                                |
| P12 | Tick with nothing changed                                                   | no redraw, no extra wake beyond `DISPLAY_POLL` while open                                                                  | T28 (unequal only on change)                                                       |

## Siblings

| sibling                                                                     | same effect                      | covered?                                  | test row or known limit                   |
| --------------------------------------------------------------------------- | -------------------------------- | ----------------------------------------- | ----------------------------------------- |
| `apply_menu_wish` (`Effect::ShowMenu` from Activate and the reopen handler) | opened the native menu           | yes: feeds `Activate`                     | T24, T6                                   |
| `MenuEvent` handler                                                         | delivered menu clicks            | removed; popover dispatches `UiMsg::Menu` | T17                                       |
| self-test Quit and `--perf-quit-after-secs` (`UserEvent::Menu(quit)`)       | menu-click Quit                  | unchanged                                 | existing `launch_flow` / `quit_due` tests |
| hotkey (`UiMsg::HotkeyPressed`)                                             | clicks a Profile item            | unchanged; popover redraws                | T31, T28                                  |
| `render` (tray creation, icon update)                                       | menu rebuild on structure change | menu part removed, icon part kept         | T3–T5                                     |
| control socket `Connect` / `Disconnect` (036)                               | same model clicks                | unchanged                                 | existing `control_flow` tests             |
| power observer (`MacPowerMonitor`)                                          | sends sleep/wake to the driver   | driver path unchanged, tap added          | T25                                       |

## Outbound order

N/A — no outbound call or job: the popover sends existing in-process `UiMsg` values.

## Known limits

1. `REOPEN_GRACE = 300 ms` is unverified against AppKit's event order (QA: second click
   closes; written in the task doc's §8).
2. A display change is found by polling the monitor list every 500 ms while the popover is open
   (winit 0.30 sends no display-change event; an `NSApplicationDidChangeScreenParameters`
   observer would need new `unsafe`), plus `ScaleFactorChanged`; a change and its close can be
   up to 500 ms apart.
3. Placement clamps to the monitor's full bounds, not `visibleFrame` (winit gives no visible
   frame): a popover can overlap the Dock.
4. The card's switch connects the Default Profile only; with no Default Profile it is disabled
   while disconnected (the Profile rows connect).
5. The `Traffic` line is not in the popover (task Out of Scope); the History tab shows it.
6. `card.fields` are filled only for `Connected` with a listed Profile; every other state shows
   today's status line (which holds the Profile name where today's does).
7. Opening the popover creates its window and wgpu device on each open (as the other egui
   windows do); first-frame latency is not measured.
8. The lint fence (G3) covers the tray-icon 0.26.1 / muda 0.21 menu paths listed; a menu built
   through another crate is not covered.
9. No arrow pointer and no translucent material (ADR 0017).

## Doc fixes

| file:line                                                                                 | old                                                                                                                                                                                                            | new                                                                                                                                                                                                                                     |
| ----------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `docs/01-technical-specs/07-coding-standards/app.md:9-10`                                 | "`tray-icon` + `muda` for the menu-bar item and its menus,"                                                                                                                                                    | "`tray-icon` for the menu-bar item (its `muda` dependency is not used for menus since task 043: a tray click opens the egui popover, ADR 0017),"                                                                                        |
| `docs/01-technical-specs/07-coding-standards/app.md:30`                                   | "state machines (incl. the menu, Settings, …"                                                                                                                                                                  | "state machines (incl. the menu and its popover model `popover`, task 043, Settings, …"                                                                                                                                                 |
| `docs/01-technical-specs/07-coding-standards/app.md:32`                                   | "ui/ (tray, menus, windows; theme.rs: the Settings window's egui theme, toggle and icon font, task 042)"                                                                                                       | "ui/ (tray, the popover window (popover_view.rs, task 043), windows; theme.rs: the egui theme of the Settings window and the popover, toggle and icon font, task 042)"                                                                  |
| `docs/01-technical-specs/07-coding-standards/app.md:34`                                   | "key tables for winit, muda and global-hotkey"                                                                                                                                                                 | "key tables for winit and global-hotkey"                                                                                                                                                                                                |
| `docs/01-technical-specs/07-coding-standards/app.md:40`                                   | "entitlements (incl. openconnect.entitlements), icon-1024.png"                                                                                                                                                 | "entitlements (incl. openconnect.entitlements), app-icon.sh, logo/ (the C1 app icon and menu-bar artwork, task 043)"                                                                                                                    |
| `docs/01-technical-specs/07-coding-standards/app.md:87`                                   | "opens its menu through a kAEReopenApplication handler"                                                                                                                                                        | "opens its popover through a kAEReopenApplication handler"                                                                                                                                                                              |
| `docs/01-technical-specs/07-coding-standards/app.md:46` (`clippy.toml` line)              | "task 030's security-framework pid and path bans"                                                                                                                                                              | "task 030's security-framework pid and path bans; task 043's tray-menu fence"                                                                                                                                                           |
| `docs/01-technical-specs/01-architecture/architecture.md:32`                              | "ui/ tray + muda menu, egui windows, rendered from one state value"                                                                                                                                            | "ui/ tray + egui popover (ADR 0017), egui windows, rendered from one state value"                                                                                                                                                       |
| `docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md:9` | "Menu bar: `tray-icon` + `muda`."                                                                                                                                                                              | "Menu bar: `tray-icon` with an egui popover window (ADR 0017)."                                                                                                                                                                         |
| `crates/core/src/ui_model/view.rs:9-17` (IconKind docs)                                   | "An outline ring." / "An outline ring alternating with a dot ring every 500 ms." / "A filled ring." / "A dashed ring: …" / "A ring with a slash."                                                              | "The C1 glyph: open ring with a hollow centre." / "Dashed ring and a centre dot; the dashes step every 500 ms." / "Solid ring, tether and dots." / "The connected glyph with a dashed ring: …" / "The disconnected glyph with a slash." |
| `crates/core/src/ui_model/action.rs:1`                                                    | "The ids of the menu items, as `muda` sends them back."                                                                                                                                                        | "The ids of the menu items, as the popover sends them back (`UiMsg::Menu`)."                                                                                                                                                            |
| `crates/core/src/ui_model/mod.rs:427`                                                     | "Open the tray menu, as a click on the menu-bar item does"                                                                                                                                                     | "Open the popover, as a click on the menu-bar item does"                                                                                                                                                                                |
| `crates/core/src/control/mod.rs:234`                                                      | "The tray menu opens."                                                                                                                                                                                         | "The menu-bar popover opens."                                                                                                                                                                                                           |
| `crates/agent/src/ui/controller.rs:1619`                                                  | "the tray opens its menu"                                                                                                                                                                                      | "the tray opens its popover"                                                                                                                                                                                                            |
| `crates/agent/src/ui/tray.rs:1-28` (module docs)                                          | "a status-only change sets the status item's text, any other change replaces the menu, an icon change replaces the icon." … "The menu item the view's `hint` names gets the shortcut as its muda accelerator." | rewritten: tray item without menu, the popover (state table in `ocui_core::popover`), the hint shown as the Default Profile row's shortcut text                                                                                         |
| `crates/agent/src/ui/tray.rs:549,623`                                                     | "Opens the tray menu when …" / "opens the menu"                                                                                                                                                                | "Opens the popover when …" / "opens the popover"                                                                                                                                                                                        |
| `crates/agent/src/ui/mod.rs:1-3`                                                          | "the tray rendered from them, …"                                                                                                                                                                               | adds "the popover's egui view (task 043)"                                                                                                                                                                                               |
| `crates/agent/src/keys.rs:2`                                                              | "that muda's menu accelerator and `global-hotkey` take"                                                                                                                                                        | "that `global-hotkey` takes"                                                                                                                                                                                                            |
| `crates/agent/src/ui/icon.rs:1-8`                                                         | the ring shapes on 22 px                                                                                                                                                                                       | the C1 shapes on 44 px (as Architecture)                                                                                                                                                                                                |
| `packaging/bundle.sh:11`                                                                  | "from packaging/icon-1024.png (sips + iconutil)"                                                                                                                                                               | "from packaging/logo/app-icon-1024.png (packaging/app-icon.sh: sips + iconutil)"                                                                                                                                                        |
| task doc §8                                                                               | —                                                                                                                                                                                                              | Known limits 1–3, plus limits 4 and 6 and the Traffic line, appended by the orchestrator (plan review r1 F3, done)                                                                                                                      |
| README.md:49-50                                                                           | launching it again (double-click, `open -n`) opens the running app's menu and exits;                                                                                                                           | launching it again (double-click, `open -n`) opens the running app's menu-bar popover and exits;                                                                                                                                        |
| README.md:56                                                                              | the menu reads `Install the Helper to connect`                                                                                                                                                                 | the menu-bar popover reads `Install the Helper to connect`                                                                                                                                                                              |
| README.md:67                                                                              | shows `Helper install failed (exit <n>)` in the menu.                                                                                                                                                          | shows `Helper install failed (exit <n>)` in the menu-bar popover.                                                                                                                                                                       |
| docs/01-technical-specs/07-coding-standards/app.md:75-76                                  | the tray icon and its menus are created and touched only there                                                                                                                                                 | the tray icon and the popover window are created and touched only there                                                                                                                                                                 |

Not changed (stack strings generated by keel, `muda` stays in the dependency graph through
tray-icon): `general.md:6,18,107`, `AGENTS.md`, `CLAUDE.md`, `architecture.md:5,12`. ADRs are
not edited.

## Step-by-Step Instructions

1. Core `ui_model`: add `Card`, `CardField`, `Switch`, `Dot`, `EmptyKind` to `view.rs`; add
   `UiModel::card(&self, now, &items)` and fill `View.card` / `View.empty` in `view()`; make
   `Connected`'s status use the same three strings as `fields`. Tests `card_tests.rs`
   (T11–T15, T34) first, red, then code.
2. Core `popover` module + `lib.rs` `pub mod popover;`: `PopoverModel::of`, `height`, state
   machine, `key_command`, `place`. Tests `popover/tests.rs` (T6–T10, T16, T18, T19 core part,
   T28) first.
3. Core `theme::Palette.ok` (+ palette test loop).
4. Agent `runtime`: `PowerEvent`, `UiMsg::Power`, `SystemSink::with_ui` (T25 first); controller
   `start_monitors` tap and `UiMsg::Power(_)` arm.
5. Agent `ui/icon.rs` C1 glyph (T3–T5 first; `png` dev-dependency).
6. Agent `ui/popover_view.rs` (T19–T23 first, kittest).
7. Agent `platform/egui_window.rs` two methods; `ui/tray.rs` popover wiring, remove the menu
   code, tray click handler (T26, T29, T30 first); `keys.rs` accelerator removal (T31).
8. `menu_flow.rs` T17, T18 controller part.
9. `clippy.toml` + `crates/helper/clippy.toml` fence; red run T27 (scratch edit, reverted).
10. `packaging/app-icon.sh`, `bundle.sh`, delete `packaging/icon-1024.png`;
    `tests/app_icon.rs` (T1).
11. Doc fixes table.
12. Runs (quick): `make x CMD="cargo fmt --all --check && cargo clippy --workspace
--all-targets --all-features -- -D warnings && cargo check --workspace --all-targets
--all-features && cargo nextest run -p ocui-core popover ui_model theme && cargo nextest run
-p agent icon popover tray keys system menu_flow control_flow hotkey app_icon"`, then
    `make security`, then `make bundle` (T2), claims scan.

## Self-review

| item                  | result                          | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| --------------------- | ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Guards and refusals | pass                            | G1–G4 each with threat line, allow-list, default branch and test (T15, compile, T27, T10); §8b N/A (not security_sensitive)                                                                                                                                                                                                                                                                                                                                     |
| 2 Kinds               | pass                            | closed lists: `MenuId` mapping (14 arms, exhaustive), `PopoverInput` (8), `PopoverOutput` (4), switch rows (6, last = otherwise), `Dot` (3), `EmptyKind` (2), `PopKey` × bool (6), tray events (`tray_click_of`: Left/Right Down → rect, all other variants → None), window events (2 mapped, rest None), `UiMsg` → popover (`Power` only). `grep -n "pub enum MenuId" -A40 crates/core/src/ui_model/action.rs` found 14 variants; all are in the mapping table |
| 3 Locks               | N/A — no lock: main thread only | —                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 4 Tests               | pass                            | each AC 1–9 → T1/T2, T3–T5, T6–T8, T11–T12, T13–T14, T16–T18, T24, T9, T27; §8 lines → T28, T18, T19, T9, limits; §9b → T31–T33; §13 lines → rows above incl. 3 N/A                                                                                                                                                                                                                                                                                             |
| 5 Known limits        | pass                            | 9 limits; 1–3 also to the task doc §8 through the orchestrator (Doc fixes last row)                                                                                                                                                                                                                                                                                                                                                                             |
| 6 Siblings            | pass                            | `grep -rn "show_menu\|MenuEvent\|UserEvent::Menu\|take_menu_wish\|ShowMenu" crates` → tray.rs (handler, apply_menu_wish, self-test, perf quit), controller.rs, cli.rs, tests (menu_flow, control_flow, cli_tests): each in _Siblings_; `grep -rn "SystemSink::new" crates` → controller, power/network tests, reconnect_tests: `new` unchanged                                                                                                                  |
| 7 Doc fixes           | pass                            | searches: `grep -rn -i "muda\|opens its menu\|open the tray menu\|tray menu\|show_menu\|outline ring\|filled ring\|dashed ring\|ring with a slash\|icon-1024"` over `crates packaging README.md docs/01-technical-specs docs/README.md Cargo.toml` (ADRs and done-task logs excluded): every hit is a row or in "Not changed"                                                                                                                                   |
| 8 Outbound order      | N/A — no outbound calls         | —                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 9 Stale text          | pass                            | no open decision; round 1; no contract commit (project has no API contract)                                                                                                                                                                                                                                                                                                                                                                                     |
