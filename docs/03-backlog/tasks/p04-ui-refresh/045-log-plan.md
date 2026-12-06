# 045 — plan: visual refresh of the Settings window and the menu-bar popover

run: quick · risk: normal (front matter `medium`, run as `normal`) · round 1 · mode build ·
plan review: yes

Design reference: the three artboards of the canvas (Main — Profiles 1120×720, Main — General
1120×720, Popover 380×600), read locally; the hex values below are copied from them.

## Clarifications requested

The plan is complete under the **default** of each row; the orchestrator (or the plan review)
may rule otherwise, and the build follows the ruling. Each row is a place where the canvas or
§2 conflicts with the spec's "look only: no action, shortcut or accessibility label is lost"
(A3, A5) or with §3 / §4c.

| # | question | default this plan builds | why |
| --- | --- | --- | --- |
| Q1 | Font: bundle Inter (OFL-1.1) or keep egui's default face? | Bundle Inter 4.1 Regular + SemiBold, subset with fontTools to Basic Latin, Latin-1 and the punctuation the windows draw, name table kept (`--name-IDs='*'`, so the licence travels in the file); ADR 0019 (OFL-1.1 font asset in the Agent; ADR 0004 is for the egui crate only); a `## Fonts` section in `packaging/third-party-header.md` (the head of `Contents/Resources/THIRD-PARTY.md`). If the download is refused in the build sandbox → egui's default face, §8 Known limit, logged | OFL-1.1 allows bundling with software (condition 2); egui has no synthetic bold, and the canvas needs 600/700 weights; ADR 0004 rejected loading the macOS system font at run time, and §4c says "Platform code: none new" |
| Q2 | Detail pane "Edit": a read-only summary with an edit mode, or the editor itself restyled? | The editor stays the detail pane, restyled as the canvas's grouped rows (label left, value/field right); `Edit` moves keyboard focus to the `Name` field and scrolls it into view. No new UI state, no new message | §3 "any new action" is out of scope; an edit mode would be a new state crossing the unsaved-changes prompt, Add, Duplicate and Import |
| Q3 | Detail pane Connect/Disconnect: what does it send? | The selected saved Profile's menu-item click (`UiMsg::Menu(MenuId::Profile(id))`), the same command as its popover row; label `Disconnect` while that item is checked, else `Connect`; enabled = that item's `enabled`; not drawn for a draft or a Profile without a menu item | §4c "new controls are restyled existing ones" |
| Q4 | Popover card: the canvas button replaces 043's title switch (`CheckBox` labelled with the title)? | Yes: the switch is drawn as the canvas's full-width button: AccessKit `Button`, label `Disconnect` while `switch.on`, else `Connect`; description = the title; a click is still `PopoverAction::Toggle(target)` (popover stays open); disabled with the switch. The title stays visible text in the card's first line | the canvas; the action, its target and its enabled rule are unchanged |
| Q5 | Popover "Kill switch switch row": there is no popover kill-switch control today | The row exists only while today's `Turn Off Kill Switch` item exists: left `Kill switch` with the secondary line `On`, right the item as a button with its own label (`Turn Off Kill Switch`). No new kill-switch toggle | a toggle that turns the kill switch on would be a new action (§3) |
| Q6 | Canvas wording vs today's labels (`Trusted networks` vs `Trusted`, `Open OpenConnect UI` vs `Settings…`, `Add profile` vs `Add Profile`, `Connect / disconnect shortcut` vs `Toggle VPN shortcut`, `Install` vs `Copy`, `Uninstall…` vs `Uninstall OpenConnect UI…`) | Visible text and AccessKit label keep today's wording; the canvas's wording is listed in Known limits | A3/A5: no accessibility label is lost, and visible text equal to the label keeps label-in-name |
| Q7 | Uptime format: canvas `01:24:07` | Today's `up 1h 23m` (minute steps, `ui_model::uptime_text`), in the monospace face | seconds need a redraw every second; the uptime refresh is once a minute (task 043 T8) |
| Q8 | "Snapshot tests": image snapshots? | Structural render tests: the frame's shapes (every text galley's font size, family and colour, and the filled rectangle under it) are read from `egui_kittest`'s output and asserted; no PNG snapshots | image snapshots need the `snapshot` + `wgpu` features of egui_kittest and differ by GPU; the structural test asserts the AC's values exactly |
| Q9 | Reconnect policy card value (the policy is global, a Profile has only `reconnect_timeout_secs`) | Value `Automatic`; secondary line `openconnect timeout <n> s` when the Profile sets one, else `openconnect default timeout` | spec §5: the Agent always retries with backoff; the timeout is the one per-Profile setting |

## Architecture & Design

**Core (OS-neutral, `crates/core`, unit-tested on any OS):**

- `theme/mod.rs` (extends task 042's module):
  - `Palette` gains the canvas roles: `window_bg`, `sidebar_bg`, `group_bg`, `field_bg`,
    `popover_bg`, `button_bg`, `nav_selected_bg`, `row_selected_bg`, `row_selected_border`,
    `separator`, `row_separator`, `field_border`, `text`, `secondary_text`, `label_text`
    (12 pt caps), `nav_text`, `strong_text` (selected nav), `accent`, `accent_text`,
    `toggle_off`, `knob`, `ok`, `ok_text` (In Keychain), `warn`, `error`, `danger_bg`,
    `danger_text`, `danger_border`, `dot_off`, and a `Tint { bg, border }` per card state
    (`tint_ok`, `tint_busy`, `tint_error`). Kept field names stay (callers compile).
  - `DARK` = the canvas values: window `#111418`, sidebar `#0D1013`, group `#151A20`, field
    `#0D1013`, popover `#14181D`, button `#191E25`, nav selected `#1C2230`, row selected
    `#1A2130` / border `#2F4A8A`, separator `#23272E`, row separator `#1F232A`, field border
    `#2A2F37`, text `#E6E8EB`, secondary `#8B93A1`, label `#7D8693`, nav `#B4BBC6`, strong
    `#FFFFFF`, accent `#2563EB` (canvas `#2B6CFF` gives 4.48:1 under white 15 pt text, below
    4.5; Known limit 2), accent text `#FFFFFF`, toggle off `#3A414B`, knob `#FFFFFF`, ok
    `#3DDC84`, ok text `#9FD8B4`, warn `#FFD60A`, error `#FF6B6B`, danger bg `#2A1215`, danger
    text `#FF8A8A`, danger border `#3A2226`, dot off `#4B525C`, tint ok `#10261B`/`#1D4A33`;
    tint busy and tint error derived the same way (dark hue at the tint-ok lightness).
  - `LIGHT` derived: same roles; starting values window `#F6F7F9`, sidebar `#ECEEF1`, group
    and field `#FFFFFF`, popover `#F9FAFB`, separator `#D9DDE3`, text `#16191D`, secondary
    `#5B6370`, label `#5F6773`, accent `#1F5FE0`, ok `#1A7F45`, warn `#8A6100`, error `#C4261D`;
    each light value is final only when `text_pairs_meet_contrast` passes (it is the arbiter;
    a changed value is logged in the round log's Notes).
  - `contrast(a, b) -> f64` and `luminance(c)` move from the test file into the module (pub,
    WCAG 2.x formula), so tests and the render check share one copy.
  - `TextRole` (closed enum: `Text`, `Secondary`, `Label`, `Nav`, `Strong`, `Ok`, `OkText`,
    `Warn`, `Error`, `DangerText`, `AccentText`) and `Surface` (closed enum: `Window`,
    `Sidebar`, `Group`, `Field`, `Popover`, `Button`, `NavSelected`, `RowSelected`, `Accent`,
    `DangerBg`, `TintOk`, `TintBusy`, `TintError`); `Palette::text(role)`,
    `Palette::surface(s)`; `TEXT_PAIRS: &[(TextRole, Surface)]` = every pair the views draw
    (closed table; the render test below checks the views draw no other).
  - `TypeScale` + `TYPE`: `caption 12.0` (section caps, badges), `secondary 13.0`, `small 14.0`
    (state line, card line, small buttons), `body 15.0`, `subtitle 16.0` (app name, popover
    state), `value 20.0` (card values, popover Profile name), `title 22.0` (list title),
    `display 24.0` (detail and General titles); `TypeScale::ALL` lists the eight.
  - `METRICS` updated to the canvas: `corner_radius 9` (buttons, fields), `card_radius 12`,
    `row_radius 10`, `group_margin 16`, `row_pad_x 18`, `row_pad_y 14`, `row_spacing 8`,
    `sidebar_width 240`, `list_width 340`, `toggle_width 46`, `toggle_height 28`,
    `knob 22`, `control_h 40`, `big_button_h 44`, `dot 10`.
  - `card_tint(IconKind) -> Option<CardTint>` (closed table: `Connected` → ok, `Connecting` and
    `Reconnecting` → busy, `Error` → error, `Disconnected` → none = group colours) and
    `dot_role(Dot) -> DotRole` (`Off`, `Busy`, `Up`).
- `settings_model`:
  - `Row` gains `server: String` (the saved server, for the list's second line).
  - `SettingsMsg::Search(String)` and `SettingsView::search: String`; `SettingsView::rows` holds
    the rows whose name or server contains the query, case-insensitive (`str::to_lowercase`
    on both; an empty query keeps every row); `SettingsView::total: usize` = all Profiles (the
    `n profiles` line and the sidebar count). The query is capped at 64 characters by the
    field's `char_limit` and by `on` (a longer `Search` is cut at 64 chars). It changes no
    selection, no form and no prompt.
  - `live.rs`: `LiveCard` built from the menu's `ui_model::View` (`LiveCard::of(&View)`):
    `title`, `icon`, `status`, `fields` (Profile, IP, uptime as today), `marked`, and
    `connect_button(selected: Option<ProfileId>) -> Option<ConnectButton { label, enabled,
    target }>` (Q3: the Profile item's `checked` → `Disconnect`, else `Connect`; `None` with
    no selection or no menu item for it). `Debug` holds names and the IP like `Card`
    (rendered, never logged; same rule as `ui_model::Card`).
  - `text.rs`: `STARTUP`, `SHORTCUT_AND_TOOLS` (12 pt caps section labels), the three static
    hints under the General switches (`Start OpenConnect UI in the menu bar when you log in`,
    `The Dock icon goes away when you close the window`, and `Connects the Default Profile
    when the app starts` (the canvas's `Connect the last used Profile…` reworded to the app's
    rule, task 022)), `SEARCH_PROFILES` (`Search profiles`), `NO_MATCH` (`No
    Profiles match`), `profiles_count(n)` (`1 profile` / `n profiles`), `UPTIME`,
    `RECONNECT_POLICY`, `AUTOMATIC`, `timeout_line(Option<u16>)`, `EDIT` (`Edit`),
    `NOT_CONNECTED` (`Not connected`).
- `popover`: `WIDTH 380`, `PAD 14`, `CARD_H` (card with title row, status line and button),
  `FIELDS_H` (extra for the connected name + IP lines), `LABEL_H` (the `PROFILES` caption),
  `ROW_H 48`, `FOOTER_H 68`; `height()` = margins + card + action rows + notes + label + list
  + footer; `PopoverModel` keeps its fields; the `footer` stays three rows (drawn in one line).

**Agent egui layer (`crates/agent/src/ui`, UI thread only, no OS call):**

- `theme.rs`: `install` adds Inter Regular as the first `Proportional` font and a named family
  `ocui-strong` (Inter SemiBold, then the proportional chain), keeps the icon family, and sets
  each style's `text_styles` from `TYPE` (egui `Small` 13, `Body` 15, `Button` 15, `Heading`
  22, `Monospace` 13, plus named styles `caption`, `small`, `subtitle`, `value`, `title`,
  `display`, `mono-value` 20); `set_visuals` maps the new roles; `Toggle` becomes the canvas
  switch (46×28 track, 22 knob, accent / toggle-off), AccessKit `Role::Switch` with `toggled`,
  an optional hint line (`Toggle::hint`); new helpers `card()`, `section_label()`,
  `grouped_rows()` / `row()` (label left, value right, row separators), `status_dot()`,
  `primary_button()`, `danger_button()`, `secondary_button()`, `dashed_button()`,
  `power_icon_button()` (painted, AccessKit label given by the caller), `app_mark()`
  (painted rounded square + shield). Each helper draws only `Palette` roles.
- `settings_view.rs`: three columns (sidebar 240, list 340, detail); sidebar = app mark,
  `OpenConnect UI` + version (`env!("CARGO_PKG_VERSION")`), the four section buttons (40 h,
  radius 9, selected fill; visible name + count on the right; AccessKit label the name only,
  count as its description), spacer, live card (dot + `<title> · <Profile>` + uptime mono);
  Profiles list = title `Profiles` + `n profiles`, search field (40 h, AccessKit label `Search
  profiles`), rows (dot, ★ when Default, name 15 strong, server 13 mono, badge = card title
  for the marked Profile), then a pinned footer: `Duplicate`, `Delete`, `Import…` (small
  secondary buttons) and `Add Profile` (44 h dashed, plus icon); detail = title 24, state line
  14, `Edit` + Connect/Disconnect, two summary cards (Uptime, Reconnect policy), the editor
  as grouped rows (Connection; Credentials with `In Keychain` in `ok_text`; ROUTING, DNS, KILL
  SWITCH section captions over their groups), then `Save`, `Revert`, `Make Default`, note.
  General = title `General` 24, STARTUP group (Open at login, Show in Dock, Connect on launch,
  each a switch row with its hint, today's notes and errors under it, `Open Login Items…`),
  SHORTCUT AND TOOLS group (the recorder row, the `Command-line tool` row with the command in
  mono and `Copy`), footer line (`DOCK_NOTE` left, `Uninstall OpenConnect UI…` right as a
  danger-outline button when set up). Trusted and History take the title, caption and group
  helpers. `draw_window` gains `live: &LiveCard` and returns a `SettingsFrame { msgs,
  uninstall: bool, menu: Option<MenuId> }` (the Connect/Disconnect click).
- `popover_view.rs`: card (tinted by `card_tint`, dot + title + uptime, Profile name 20, IP mono
  13 or the status line, the Connect/Disconnect button: Q4), `PROFILES` caption, rows 48 h with
  dot (off dots drawn), name, shortcut or badge, the Kill switch row (Q5), notes, footer row:
  `Settings…` (grow; shortcut `⌘,` on its right), `View logs` (secondary), Quit power icon
  (AccessKit label `Quit`, hover text `Quit ⌘Q`).
- `prompt_view.rs`, `otp_view.rs`, `trust_view.rs`, `uninstall_view.rs`: no layout change;
  they take the type scale and palette through `theme::install` + `theme::apply` (prompt, OTP
  and trust windows don't call them today); SIZE raised where the 15 pt text needs it
  (each checked by a fit test).
- `tray.rs`: `draw_settings` builds `LiveCard::of(&controller.view(now))` and dispatches the
  frame's `menu` click as `UiMsg::Menu(id.to_string())` (the popover's path); a
  `refresh_settings` (like `refresh_popover`) redraws the Settings window when the drawn
  `LiveCard` differs from the current one (minute uptime step, state change); the prompt, OTP
  and trust windows call `theme::install` at open and `theme::apply` each frame, and their
  `ThemeChanged` events go through `settings_event_msg` like the Settings and popover windows.
  Settings `SIZE` `[1120, 720]`, `MIN_SIZE` `[940, 560]` (240 + 340 + 360 detail).

**Threads:** all drawing on the main thread as today; no new I/O, IPC or OS call; the
appearance switch stays 042's (`theme::apply` before each frame). **IPC:** none.

## Guards

No guard is added or changed: the task adds no check that refuses input (look only). The one
secret rule it touches is held by construction: the view model carries no secret value
(`SecretRow::InKeychain` is a unit variant, the password and TOTP buffers are `PasswordBuffer`
behind `Secret::Edit`/`Secret::Show`, unchanged), so no restyled row can render one; tests T13–T14
prove it on the rendered frame. The search query is local text bounded at 64 characters
(T11). `N/A — no guard`.

## Test Table

`status` is `planned` until the build; `pass` is set in the round log's SHA.

| source | test (file::name) | red → green assertion | status |
| --- | --- | --- | --- |
| AC1 type scale (tokens) | `core theme::tests::type_scale_minimums` | red: `TYPE` missing; green: every `TypeScale::ALL` value ≥ 12.0, `body == 15.0`, `secondary == 13.0`, `caption == 12.0`, `title` and `display` in 22.0..=24.0 | planned |
| AC1 type scale (installed styles) | `agent ui::theme::tests::install_sets_type_scale` | after `install`, both theme styles: `Body` 15, `Button` 15, `Small` 13, `Heading` 22, `Monospace` 13, named `caption` 12 … `display` 24; no style < 12 | planned |
| AC1, §13 line 2 render: Profiles, General, popover × dark, light | `agent ui::render_tests::frame_text_scale` (new `#[cfg(test)]` module `ui/render_tests.rs`) | for each of the 6 frames: every `Shape::Text` section's `font_id.size` ≥ 12.0; at least one section at 15.0 (body); the detail and General titles at 24.0, the list title at 22.0; red before the restyle (egui default 12.5 body / 9 small) | planned |
| AC2 contrast (tokens) | `core theme::tests::text_pairs_meet_contrast` | for `LIGHT` and `DARK`, each `TEXT_PAIRS` pair: `contrast ≥ 4.5`; red with the canvas accent `#2B6CFF` (4.48) | planned |
| AC2 contrast (render) | `agent ui::render_tests::frame_text_contrast` | for the 6 frames: each text galley's colour vs the topmost filled rect painted before it that contains the galley's centre (alpha blended over the one below; the frame's panel fill when none): ratio ≥ 4.5, or ≥ 3.0 when the section's size ≥ 24.0; each (text colour, background) is a `TEXT_PAIRS` pair of the palette in use | planned |
| AC2 dark-first, both sets | `core theme::tests::palette_follows_appearance` (kept, extended) | `palette(Dark) == &DARK`, `palette(Light) == &LIGHT`, `LIGHT != DARK`; `DARK.window_bg == Rgb(0x11,0x14,0x18)` (canvas) | planned |
| AC3 sidebar | `agent settings_view::tests::sidebar_mark_counts_and_card` | the frame shows `OpenConnect UI`, the version text, four buttons labelled `Profiles`, `Trusted`, `History`, `General` (in that order, x < 240), Profiles description `3` with 3 Profiles, Trusted description `2` with 2 networks; the live card shows `Connected · Work` and `up 1h 23m` for a connected model, `Disconnected` alone for an idle one | planned |
| AC3 list: dots, pinned Add | `agent settings_view::tests::list_rows_dots_and_pinned_add` | 3 Profiles, Work connected: Work's row draws a circle of `ok` colour, the others `dot_off`; the row shows its server in the monospace family; `Add Profile`'s rect bottom is within 12 pt of the list column's bottom at 720 h and at `MIN_SIZE` height, with 30 Profiles (list scrolls, button stays) | planned |
| AC3 detail: cards, In Keychain | `agent settings_view::tests::detail_cards_and_keychain_rows` | selected connected Profile: title text at 24.0, `Uptime` card with `up 1h 23m`, `Reconnect policy` card with `Automatic` and `openconnect timeout 300 s`; not connected: `Not connected`, uptime card value `—`; no `Received / sent` text (§3) | planned |
| AC3 Edit button | `agent settings_view::tests::edit_focuses_name` | click `Edit` → focused node label `Name`; no `SettingsMsg` sent | planned |
| AC3 Connect/Disconnect (core) | `core settings_model::live_tests::connect_button_table` | table: (selected checked Profile → `Disconnect`, enabled), (other Profile → `Connect`, item enabled), (item disabled → enabled false), (draft / no item / none → `None`) | planned |
| AC3 Connect/Disconnect (view) | `agent settings_view::tests::connect_button_sends_profile_click` | click → `SettingsFrame.menu == Some(MenuId::Profile(id))`, `msgs` empty; disabled → `None` | planned |
| AC3 search (core) | `core settings_model::tests::search_filters_rows` | query `wo` → rows `[Work]` (name), `vpn.home` → `[Home]` (server), `WORK` → `[Work]`, `` → all, 65-char query stored as 64 chars; selection, form and prompt unchanged after each `Search` | planned |
| AC3, §13 line 3 no secret rendered | `agent settings_view::tests::stored_secrets_render_in_keychain_only` | a Profile with stored password and TOTP: exactly two `In Keychain` texts in `ok_text`; after `Change`, typing `hunter2-SECRET-045` into the masked field and `Cancel`: no galley in the frame contains `hunter2`; the Debug of `SettingsState` and of `SettingsView`'s `password_row` / `totp_row` contain no `hunter2` | planned |
| §13 line 3 view model Debug | `core settings_model::tests::debug_has_no_secret` (extends the existing redaction test) | `format!("{state:?}")` after typing the secret: no `hunter2`; `LiveCard` Debug has no secret field (it has none by type) | planned |
| AC4 popover parts | `agent popover_view::tests::card_rows_killswitch_footer` | connected model: the card fill is `tint_ok`; texts `Connected`, `Work`, the IP in mono, `up 1h 23m`; caption `PROFILES`; each Profile row has a dot (`ok` for Work, `dot_off` for others); with the kill switch active the row `Kill switch` and the button `Turn Off Kill Switch`; footer: `Settings…`, `View logs`, a button labelled `Quit` with no visible text | planned |
| AC4 same commands, one per moved control | `agent popover_view::tests::moved_controls_send_same_commands` | card button (on) → `Toggle(Profile(work))`, (off) → `Toggle(Profile(default))`; Kill switch row button → `Choose(KillSwitchOff)`; `Settings…` → `Choose(Settings)`; `View logs` → `Choose(ViewLogs)`; Quit icon → `Choose(Quit)`; a Profile row → `Choose(Profile(id))`; existing 043 tests stay green | planned |
| AC5, §13 line 5 appearance switch | `agent ui::render_tests::appearance_switch_repaints_without_reopen` | one harness per view (Settings, popover): `apply(Dark)`, run → panel fill `DARK.window_bg` and a text colour `DARK.text`; `apply(Light)`, step (same harness, same context) → `LIGHT.window_bg`, `LIGHT.text`; plus the kept 042 `apply_within_one_frame` | planned |
| AC5 other windows | `agent tray::tests::prompt_windows_theme_events_route` | `ThemeChanged` on the prompt, OTP and trust windows maps to `UiMsg::Appearance` (shared `settings_event_msg`), which `redraws` | planned |
| AC6, §13 line 4 labels present | `agent settings_view::tests::labels_from_042_present` | a closed list of today's labels (042 + 021 + 022 + 024 + 029.01 + 036 + 046 + 025 + 026 + 032 + 023 + 027 + import): each found by `query_by_label` in its section, with today's role (Button, Switch for the seven toggles, TextInput, ComboBox) | planned |
| AC6 popover labels | `agent popover_view::tests::labels_from_043_present` | 043's closed list: each Profile row label, `Disconnect` (row while present), `Turn Off Kill Switch`, `Cancel sign-in`, Helper action label, `Add Profile…` (empty), `Settings…`, `View logs`, `Quit`; ⌘, ⌘Q and Esc keys keep their actions (043 T22 kept) | planned |
| AC6 shortcuts | `popover_view::tests::keys_give_actions` (kept), `settings_view::tests::return_saves_escape_cancels` (kept), `sidebar_keyboard_reach` (kept) | unchanged assertions pass | planned |
| §4c switches role + state | `agent ui::theme::tests::toggle_is_a_switch_row` (updated) | role `Role::Switch` (was `CheckBox`), `toggled` True/False, click and Space flip, disabled doesn't; track 46×28 | planned |
| §4c icon-only Quit labelled | in `card_rows_killswitch_footer` | the Quit node: role Button, label `Quit`, no text galley inside its rect | planned |
| §4c keyboard reach | `popover_view::tests::arrow_keys_move_between_rows` (updated: first focus = card button), `settings_view::tests::tab_order` (updated: `Edit`, Connect before `Name`) | focus order asserted label by label | planned |
| §8 long names / hosts | `agent settings_view::tests::long_name_and_host_truncate` + kept `long_name_truncated_with_hover` | 120-char name and 200-char server: row and title galleys end in `…`, each fits its column width; hover shows the full value; the row's AccessKit label is the full name (or `<name> • connected`) | planned |
| §8 no Profiles | `settings_view::tests::empty_state_shows_add` (updated) | empty list: `EMPTY_STATE` text and `Add Profile` + `Import…` buttons; no detail cards | planned |
| §8 reconnecting / error colours | `core theme::tests::state_colours_differ_in_lightness` + `popover_view::tests::card_tint_per_state` | per palette: `ok`, `warn`, `error`, `dot_off` pairwise `contrast ≥ 1.2` (lightness differs, not only hue); tints `tint_ok`, `tint_busy`, `tint_error`, `group_bg` pairwise distinct and `contrast ≥ 1.05`; render: Connecting/Reconnecting → `tint_busy`, Error → `tint_error`, Disconnected → `group_bg`, Busy dot `warn` | planned |
| §8 small screens | `settings_view::tests::min_size_nothing_overlaps` (updated) + `tray::tests` attributes (updated) | at `MIN_SIZE` 940×560: sidebar, list and detail rects don't overlap, detail width ≥ 360, the editor's last button reachable by scrolling; attributes `inner_size` 1120×720, `min_inner_size` 940×560 | planned |
| §8 font fallback (Known limit) | `agent ui::theme::tests::inter_installed` | after `install`: `has_glyph(Proportional 15, 'A')`, the `ocui-strong` family resolves; the first proportional font is `inter-regular`; icon family still outside text chains (042 test kept) | planned |
| §8b | N/A — not security_sensitive or data_loss; look only (task doc) | — | N/A — look only |
| §9b 042 theme / settings_model | kept 042 tests (`apply_within_one_frame`, `icons_have_glyphs`, `sheet_rethemes_and_stays`, `prompt_drawn_in_every_section`) | unchanged assertions pass | planned |
| §9b 043 placement / closing | core `popover::tests` (kept; constants via `WIDTH`, `height()`), `twelve_profiles_scroll_inside_max_height`, `footer_visible_in_clamped_window` (updated to new `ROW_H`) | list ≤ 8 rows, footer inside a clamped window | planned |
| §9b 043.03 centring | `tray::tests` centring tests (kept, use `SIZE`) | pass with 1120×720 | planned |
| §9b 021 / 022 / 046 General rows | `general_section_labels`, `general_clicks_send_messages`, `show_in_dock_toggle`, `launch_controls_follow_view` (kept) | messages unchanged; the three switches in the STARTUP group order Open at login, Show in Dock, Connect on launch | planned |
| §9b 029.01 Uninstall row | `general_has_the_uninstall_button` (kept) | present only with `Some(enabled)`, disabled while an op runs, click returns `uninstall: true` | planned |
| §13 line 6 empty / long / colours | rows §8 above | — | planned |
| §13 line 7 state pairs / races / IPC | N/A — look only: no new state pair, thread or IPC; drawing adds no I/O on the UI thread (the Settings window reads `controller.view(now)`, already computed for the popover) | — | N/A — look only |
| ADR 0019 + THIRD-PARTY | `agent tests/build_config.rs::bundled_fonts_have_notices` | each `crates/agent/assets/*.ttf` has a row in `packaging/third-party-header.md`'s `## Fonts` table (parsed as a Markdown table: file, name, licence), licence `OFL-1.1` for `inter-*.ttf`, `MIT` for `icons.ttf`; a `.ttf` with no row fails (unknown file defined in the test's temp copy) | planned |

## Threat & Probe Matrix

Tested first (reviewer probes):

| probe | expected | test |
| --- | --- | --- |
| A stored secret reaches a galley through a restyled row | never: no secret in the view | T `stored_secrets_render_in_keychain_only` |
| Search hides the selected Profile while the form is dirty | selection, form and prompt unchanged; detail still shows it | `search_filters_rows` |
| Search with 10 000 pasted characters | stored as 64 chars, no slowdown | `search_filters_rows` (65-char case) + `char_limit` |
| Connect/Disconnect for a draft or unsaved new Profile | not drawn | `connect_button_table` |
| Connect click while the Profile item is disabled (sign-in running) | button disabled, nothing sent | `connect_button_sends_profile_click` |
| Popover card button double role (switch vs Disconnect row) | card button → `Toggle(target)` keeps popover open; row → `Choose` closes | `moved_controls_send_same_commands` |
| Appearance flip while the import sheet / a prompt is open | repaints, sheet stays (042) | `sheet_rethemes_and_stays` (kept) |
| Text colour drawn on an unlisted background (hover fill, selected row, tint) | fails `frame_text_contrast` | render test over hovered/selected rows too (a frame with the selected row and the first popover row focused) |
| 12 pt floor broken by egui's `.small()` default (9 pt) | fails `frame_text_scale` | render test |
| Long name pushes the Connect button off the detail pane at MIN_SIZE | buttons stay inside the pane | `long_name_and_host_truncate` (asserts button rect inside pane) |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `prompt_view` (password prompt) | must take tokens + type scale | yes: install/apply added | `prompt_windows_theme_events_route`, fit test `prompt_fits_at_body_size` |
| `otp_view` (code dialog) | same | yes | same + `otp_fits_at_body_size` |
| `trust_view` (Server fingerprint trust) | same; fingerprint in mono | yes | same + `trust_fits_at_body_size` |
| `uninstall_view` | already installs the theme; type scale arrives with `install` | yes | kept tests + `uninstall_fits_at_body_size` |
| Settings `helper_row` (top panel) | restyled with tokens (row strip over the three columns) | yes | `helper_row_states_and_labels` (kept) |
| History grid, Trusted section | title, caption, group helpers | yes | `history_tab_draws_table`, `trusted_section_labels` (kept) + render tests include none of them (Known limit 5) |
| Import sheet, confirm modals | take type scale via install | yes | `import_sheet_controls_labelled` (kept) |
| `theme::Toggle` callers (7 toggles) | role changes to Switch | yes | `toggles_flip_settings` (updated to `Role::Switch`), `kill_switch_toggles_are_labelled` |
| Tray icon glyphs (`ui/icon.rs`) | template images, not themed | N/A — not egui text | — |

Searches run: `grep -rn "theme::install\|theme::apply" crates/agent/src` (settings, uninstall,
popover only), `grep -rn "Role::CheckBox\|check box" crates/agent/src/ui`, `grep -rn
"EguiWindow::open" crates/agent/src/ui/tray.rs` (5 windows + popover).

## Outbound order

N/A — no outbound call or job; the Connect/Disconnect click reuses the menu-item path.

## Known limits

1. Font: Inter is bundled as a subset (Basic Latin, Latin-1, General Punctuation, `·`, `—`,
   `…`, arrows); a glyph outside it falls back to egui's default chain. If the asset can't be
   fetched in the build, egui's default face is kept (§8).
2. Accent darkened from the canvas `#2B6CFF` to `#2563EB` (white 15 pt text 4.48:1 → 5.17:1).
3. Canvas items not built: the traffic card (§3); the in-sidebar window buttons (needs a
   transparent title bar: platform code, §4c none new) — the standard title bar stays; the
   `Connect` hint on idle popover rows; HH:MM:SS uptime (Q7); the canvas wording of six labels
   (Q6).
4. Contrast is checked on the six rendered frames and the `TEXT_PAIRS` table; text over an
   image or a gradient doesn't exist in these views.
5. The render tests cover the Profiles, General and popover frames (dark and light); Trusted,
   History, the prompts and the sheets are covered by the token table and their own tests, not
   by a render walk.

The task doc's §8 already names Known limit 1; limits 2–5 go in §8 by the orchestrator (the
implementer never edits the task doc; listed under Doc fixes).

## Doc fixes

Searches: `grep -rn "check box\|CheckBox" crates/agent/src/ui`, `grep -rn "780\|640.0, 420\|•
connected\|7-glyph\|WIDTH: f32 = 320" crates docs/01-technical-specs`, `grep -n "theme" docs/01-technical-specs/07-coding-standards/app.md`, `grep -rn "Trusted networks" docs/03-backlog/tasks/p04-ui-refresh/045-*.md`.

| file:line | old | new |
| --- | --- | --- |
| `crates/agent/src/ui/settings_view.rs:11-48` (module docs) | sidebar "each an icon and its name"; Profiles "`+`, `Duplicate`, `Delete`, `Import…`, the rows … then the editor: the Profile header (name, protocol, server…)"; "each is an AccessKit check box labelled with its visible text" | the three-column layout as built (sidebar mark, counts, live card; list title, search, rows with dot and server, pinned `Duplicate`/`Delete`/`Import…`/`Add Profile`; detail title, state line, `Edit`, Connect/Disconnect, two cards, grouped rows); "each is an AccessKit switch (`Role::Switch`) labelled with its visible text" |
| `crates/agent/src/ui/settings_view.rs:104` | `ACTIVE_MARK` doc "`• connected`" (visible text) | the AccessKit suffix of the active row; the visible mark is the dot and badge |
| `crates/agent/src/ui/theme.rs:1-10, 174-175` | "`CheckBox` labelled with the visible text" | "`Switch` labelled with the visible text"; module docs add fonts, type scale and helpers |
| `crates/agent/src/ui/theme.rs:20` | "a 7-glyph subset" | unchanged count unless a glyph is added (none planned: Quit is painted) |
| `crates/agent/src/ui/popover_view.rs:5-12` | "the card (the title as a switch, …) … footer (`Settings…` ⌘,, `View logs`, `Quit` ⌘Q) … the switch is a `CheckBox` labelled with the title" | card (dot, title, uptime, Profile, IP or status, the Connect/Disconnect button: AccessKit Button labelled `Connect`/`Disconnect`, description the title), `PROFILES`, rows with dots, the Kill switch row, one footer line (`Settings…` ⌘,, `View logs`, Quit icon labelled `Quit`) |
| `crates/core/src/popover/mod.rs:43-58` | `WIDTH 320`, `PAD 12`, `CARD_H 64`, `ROW_H 26`, … | the new constants and `height()` doc |
| `crates/core/src/theme/mod.rs:1-5` | "the sizes the Settings window draws with ([`METRICS`])" | adds `TYPE`, `TEXT_PAIRS`, `contrast`, card tints |
| `crates/agent/src/ui/tray.rs:505` | "about 780×520" | "about 1120×720" |
| `docs/01-technical-specs/07-coding-standards/app.md:31,33` | core: "the window theme's appearance and palettes (theme, task 042)"; agent: "theme.rs: … toggle and icon font, task 042), assets/ (icons.ttf and its notice, task 042)" | "… palettes, type scale and contrast pairs (theme, tasks 042, 045)"; "theme.rs: … toggle, icon font, Inter font, type scale and row/card helpers (tasks 042, 045)), assets/ (icons.ttf, Inter subset and their notices, tasks 042, 045)" |
| `docs/01-technical-specs/01-architecture/decisions/0019-bundle-inter-font.md` (new) | — | ADR: Inter (OFL-1.1) bundled as a subset in the Agent binary; ADR 0004's system-font rejection still holds; revisit if the licence changes |
| `packaging/third-party-header.md` (before `## Written offer`) | — | `## Fonts` table: `inter-regular.ttf`, `inter-semibold.ttf` (Inter 4.1, OFL-1.1, rsms/inter release URL), `icons.ttf` (emoji-icon-font subset, MIT), egui's default fonts (OFL-1.1, Ubuntu-font-1.0, ADR 0004) |
| task doc §8 (orchestrator) | Known limits: font fallback only | add Known limits 2–5 above |
| task doc §2 / AC4 (orchestrator, if Q4–Q6 defaults stand) | "Kill switch switch row", "Open OpenConnect UI" | "Kill switch row (while active: `Turn Off Kill Switch`)", "`Settings…`" |

## Step-by-Step Instructions

1. **Core theme** (`crates/core/src/theme/mod.rs`, `tests.rs`): write `type_scale_minimums`,
   `text_pairs_meet_contrast`, `state_colours_differ_in_lightness`, extended
   `palette_follows_appearance` (red); add `TypeScale`/`TYPE`, `TextRole`, `Surface`,
   `TEXT_PAIRS`, new `Palette` fields + `text()`/`surface()`, `CardTint`/`card_tint`,
   `contrast`/`luminance`, new `METRICS`; tune light values until green. Checkpoint.
2. **Core settings model**: `Row.server`; `SettingsMsg::Search`, `search`, `total`, filter in
   `view()`; `live.rs` (`LiveCard`, `ConnectButton`) with `live_tests.rs`; text constants.
   Tests `search_filters_rows`, `connect_button_table`, `debug_has_no_secret` first. Checkpoint.
3. **Core popover constants**: new constants, `height()`; update `popover::tests` expectations
   that hard-code numbers. Checkpoint.
4. **Font asset**: fetch Inter 4.1 (`https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip`),
   record its SHA-256; `python3 -m fontTools.subset Inter-Regular.ttf --unicodes=0020-007E,00A0-00FF,2010-2027,2030-205E,2190-2193 --name-IDs='*' --no-hinting --output-file=crates/agent/assets/inter-regular.ttf`
   (same for SemiBold → `inter-semibold.ttf`); `crates/agent/assets/inter.txt` (source, SHA-256,
   command) and `Inter-OFL.txt`; ADR 0019; `## Fonts` in `packaging/third-party-header.md`;
   `bundled_fonts_have_notices` in `crates/agent/tests/build_config.rs`. Fallback: Q1.
5. **Agent theme** (`ui/theme.rs`): tests `install_sets_type_scale`, `inter_installed`,
   updated `toggle_is_a_switch_row` (red); then fonts, text styles, visuals, `Toggle` (Switch
   role, canvas size, hint), helpers. Checkpoint.
6. **Render test module** (`ui/render_tests.rs`, `#[cfg(test)] mod render_tests;` in
   `ui/mod.rs`): shape walker (texts, filled rects, alpha blend), `frame_text_scale`,
   `frame_text_contrast`, `appearance_switch_repaints_without_reopen`, over the Settings
   Profiles and General frames and the popover, dark and light.
7. **Popover view**: tests `card_rows_killswitch_footer`, `moved_controls_send_same_commands`,
   `labels_from_043_present`, `card_tint_per_state` (red); restyle; update 043 tests that
   assert the `CheckBox` switch to the Q4 button. Checkpoint.
8. **Settings view**: tests `sidebar_mark_counts_and_card`, `list_rows_dots_and_pinned_add`,
   `detail_cards_and_keychain_rows`, `edit_focuses_name`, `connect_button_sends_profile_click`,
   `stored_secrets_render_in_keychain_only`, `labels_from_042_present`,
   `long_name_and_host_truncate` (red); restyle sidebar, list, detail, General, Trusted,
   History; `draw_window` → `SettingsFrame`; update `tab_order`, `min_size_nothing_overlaps`,
   `active_row_marked`, `toggles_flip_settings`, `empty_state_shows_add`. Checkpoint.
9. **Tray wiring** (`ui/tray.rs`): `LiveCard` into `draw_settings`, `menu` dispatch,
   `refresh_settings`, install/apply + `ThemeChanged` routing for prompt, OTP, trust windows;
   `SIZE`/`MIN_SIZE` and attribute test; fit tests for the four small windows (raise `SIZE`
   only where they fail). Checkpoint.
10. **Docs**: every Doc fixes row above (not the task doc).
11. **Final runs (quick)**: `make x CMD="cargo fmt --check && cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core theme:: settings_model:: popover:: && cargo nextest run -p agent ui:: --test build_config"`, `make security` (after `make security-db` if missing), `node scripts/claims-scan.mjs`; round log.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | N/A — no guard added or changed | §Guards; `grep -rn "refuse\|deny" ` over the planned files: none planned |
| 2 Kinds | pass | closed lists: `TextRole` (11), `Surface` (13), `TypeScale::ALL` (8), `card_tint` over `IconKind` (5, exhaustive match), `Dot` (3), `ConnectButton` labels (2), popover card button labels (2); the kinds the task names (reconnecting, error) map to `tint_busy` / `tint_error` |
| 3 Locks | N/A — no lock | no shared state added; UI thread only |
| 4 Tests | pass | every AC (6), §8 (5), §8b (N/A), §9b (6), §13 (7) and §4c accessibility line has a row with red/green values; siblings have rows |
| 5 Known limits | pass | 5 limits listed; the uncovered render scope (Trusted, History, prompts) is limit 5; the canvas items not built are limit 3; each goes to §8 through the Doc fixes row |
| 6 Siblings | pass | `grep -rn "theme::install\|theme::apply" crates/agent/src` → settings (812), uninstall (853), popover (1198) only: prompt, OTP, trust are siblings rows; `grep -rn "EguiWindow::open"` → 6 windows, all listed; `grep -rn "Toggle::new" crates/agent/src/ui` → 7 toggles, row `theme::Toggle callers` |
| 7 Doc fixes | pass | searches listed above the Doc fixes table; hits: settings_view module docs (11-48, 104), theme.rs (1-10, 174), popover_view (5-12), popover/mod.rs (43-58), theme/mod.rs (1-5), tray.rs (505), app.md (31, 33); new ADR and third-party header; task doc rows for the orchestrator |
| 8 Outbound order | N/A — no outbound call or job | — |
| 9 Stale text | pass | no round number other than r1; the open points are the Clarifications table with a default each, not open decisions; Rust test idioms only |
