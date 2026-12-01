# 042 — development plan

run: quick · round 1 · mode: build · plan review: yes

## Architecture & Design

Look-only change of the Settings window, plus three small state-model additions (the sidebar's
sections, the secret rows' `In Keychain` / `Change` state, the Profile header and empty state)
and one Agent-wide value (the last Appearance received). Hexagonal layout kept: core holds the
state and the palettes, the Agent's `ui/` draws, `platform/` maps the OS appearance.

### Core (`ocui-core`, OS-neutral, no egui)

- **New module `ocui_core::theme`** (`crates/core/src/theme/mod.rs`, tests in `theme/tests.rs`):
  - `enum Appearance { Light, Dark }` (closed, `#[default] Light`: the value winit reports when the
    appearance can't be read).
  - `struct ThemeState { current: Appearance }`: `new(a)`, `current()`,
    `receive(a) -> bool` (`true` = re-theme: `a` differs from `current`, which becomes `a`;
    `false` = same appearance again, no-op).
  - `struct Rgb(u8, u8, u8)` and `struct Palette { window_bg, sidebar_bg, group_bg, separator,
    text, secondary_text, accent, accent_text, toggle_off, field_bg, error, warn }`; consts
    `LIGHT`, `DARK`; `const fn palette(Appearance) -> &'static Palette` (exhaustive match).
  - `struct Metrics { corner_radius, group_margin, row_spacing, sidebar_width, list_width,
    toggle_width, toggle_height }`, const `METRICS`.
- **`settings_model::history::SettingsTab`** gains `Trusted` and `General` (closed list, order
  Profiles, Trusted, History, General); the name `SettingsTab` is kept (it is the sidebar's
  selection now; docstring says so). `HistoryTab::on_tab` unchanged: only `History` asks for a
  `Load`. `text::SECTIONS: [(SettingsTab, &str); 4]` = the sidebar items in order.
- **Secret rows.** `FormBuffers` gains `change_password: bool`, `change_totp: bool` (so every
  `FormBuffers` replacement — Select, Add, Duplicate, open — resets them by construction). New
  `FormBuffers::clear_password()` / `clear_totp()` clear the buffer **and** its flag; every
  existing `form.password.clear()` / `form.totp.clear()` site in `settings_model/mod.rs`
  (lines 1247, 1248, 1487, 1632, 1633, 1748, 1749, 1999, 2042, 2043 today) calls them instead.
  New messages (closed): `SettingsMsg::ChangeSecret(SecretKind)`,
  `SettingsMsg::CancelChange(SecretKind)`; `enum SecretKind { Password, Totp }`.
  - `ChangeSecret(k)`: sets the flag only while `password_rows()` (fields enabled, choice
    `Password`) and `k`'s status is `Stored`; else ignored.
  - `CancelChange(k)`: while the flag is set, `clear_<k>()`; else ignored.
  - View: `password_hint` / `totp_hint` are removed; new `password_row: SecretRow`,
    `totp_row: SecretRow`, `enum SecretRow { InKeychain, Field { cancel: bool } }`:
    `InKeychain` ⇔ status `Stored` and flag off; `Field { cancel: true }` ⇔ flag on;
    `Field { cancel: false }` for `NotStored` / `Unknown`. `change: bool` (the `Change` buttons'
    enabled flag) = `password_rows()`.
  - `text::STORED_HINT` and `text::TOTP_STORED_HINT` are removed (no masked placeholder of any
    length is drawn any more); new `text::IN_KEYCHAIN = "In Keychain"`, `text::CHANGE = "Change"`,
    `text::CANCEL = "Cancel"`, AccessKit labels `CHANGE_PASSWORD = "Change password"`,
    `CHANGE_TOTP = "Change TOTP secret"`, `CANCEL_PASSWORD = "Cancel password change"`,
    `CANCEL_TOTP = "Cancel TOTP secret change"`.
- **Header and empty state.** `SettingsView.header: Option<HeaderView { name: String, server:
  String, protocol: Protocol }>` from the form buffers while a Profile (or the new draft) is
  selected, else `None`. `SettingsView.empty: bool` = no rows and no selection.
  `text::EMPTY_STATE = "Add a Profile to get started"`.
- **Filters** (exhaustive matches in `settings_model/mod.rs`): `ChangeSecret(_)` and
  `CancelChange(_)` are placed in the `false` arm of `busy_passes`, `read_only_passes`,
  `prompt_passes`, `sheet_passes`, `confirm_passes`, and in the `true` arm of `ends_recording`
  (user input). The module-doc filter table is unchanged in content (they are "every other
  message").

### Agent (`crates/agent`)

- **`ui/theme.rs`** (new; egui only, no OS call; inherits `lib.rs`'s `forbid(unsafe_code)`):
  - `install(ctx)`: registers the icon font as `FontFamily::Name("ocui-icons")` (not in the
    text fallback chain, so no text glyph changes) and `set_style_of(Theme::Light|Dark, …)` with
    the visuals built from `palette(a)` and `METRICS` (panel/window fill, field background,
    selection = accent, corner radii, spacing, `error_fg_color`, `warn_fg_color`).
  - `apply(ctx, Appearance) -> bool`: sets `ctx.set_theme(ThemePreference::Light|Dark)` only
    when the context's preference differs; returns whether it wrote. Called **before**
    `ctx.run_ui` so the whole next frame uses it (egui copies the style into the root `Ui` at
    frame start).
  - `Toggle` widget (`impl Widget`): one row, label left, switch right, `Sense::click`,
    keyboard-focusable (Space/Enter click it through egui), `mark_changed()` on click; AccessKit
    `WidgetInfo::selected(Role::CheckBox, enabled, on, label)` so the label is the visible text
    and the on/off state is the node's `toggled`.
  - `group(ui, title: Option<&str>, add)`: inset rounded frame (`group_bg`, `separator` stroke,
    `corner_radius`, `group_margin`).
  - `enum Icon { Profiles, Trusted, History, General, Keychain }` (closed) → one code point each
    in the icon font (U+1F464, U+1F6E1, U+1F553, U+2699, U+1F511); `icon(Icon) -> RichText`.
- **Icon font asset**: `crates/agent/assets/icons.ttf`, a 5-glyph subset of
  `emoji-icon-font.ttf` from `epaint_default_fonts` 0.37.0 (MIT, the font egui's own
  `egui-icons.ttf` subsets), made with `python3 -m fontTools.subset … --unicodes=1F464,1F6E1,1F553,2699,1F511
  --no-hinting --desubroutinize`; `crates/agent/assets/icons.txt` (source, command, licence) and
  `crates/agent/assets/emoji-icon-font-mit-license.txt` beside it; `include_bytes!` in
  `theme.rs`. No new crate.
- **`ui/settings_view.rs`** `draw`:
  - `Panel::left("settings_sidebar")` (width `METRICS.sidebar_width`): the four items from
    `text::SECTIONS`, each `Button::selectable` with icon + name, AccessKit label set to the
    name only (`Profiles`, `Trusted`, `History`, `General`); a click on another item sends
    `Tab(t)`. Arrow keys move focus between items (egui's own directional focus), Tab reaches
    them.
  - Content by section (closed list):
    - Profiles: banner; list pane (`+`, Duplicate, Delete, `Import…`, rows with `.truncate()` and
      the full name on hover) — or, when `view.empty`, the empty state: `Add a Profile to get
      started`, `+` (AccessKit `Add Profile`, `view.add`, its tooltip) and `Import…`; editor:
      header (name strong, server, `protocol_label`; each `.truncate()` + full text on hover),
      then groups: Connection (Name, Server, Protocol, Authentication, Username, Auth group,
      Reconnect timeout, Server fingerprint + Clear), Credentials (password rows; hidden for
      SSO as today), Routing, DNS, Kill switch; footer Save / Revert / Make Default and the note.
    - Trusted: group titled `Trusted networks` (rows, Network name + `+`, Add current network,
      Remove, error, `Disconnect when I join a trusted network` toggle); the Location note and
      `Open Privacy Settings…`. No collapsing header any more.
    - History: unchanged content (Clear History, note, grid).
    - General: group (Open at login toggle, note, `Open Login Items…`, error; Connect on launch
      toggle, note, error; the shortcut recorder); group (Command-line tool row). The `General`
      heading is replaced by the sidebar item of the same text.
  - Toggles (closed list of the window's booleans): Open at login, Connect on launch,
    Disconnect when I join a trusted network, Remember password, Kill switch, Allow local
    network. The import preview's per-row checkboxes stay checkboxes (row selection in a
    table, not a setting; D10).
  - Secret rows: `SecretRow::InKeychain` → label `Password` / `TOTP secret`, the `🔑 In Keychain`
    label (no text field, no bullets) and `Change` (AccessKit `Change password` /
    `Change TOTP secret`, enabled = `view.change`); `Field { cancel }` → today's masked
    `SecretText` field (unchanged code path, undo cleared each frame) and, when `cancel`,
    `Cancel` (AccessKit `Cancel password change` / `Cancel TOTP secret change`).
  - Modals (`prompt`, `import_sheet`, `clear_confirm`) are drawn in **every** section (today the
    History tab returned before `prompt`, so a dirty close from History drew no prompt; D5).
- **`ui/tray.rs`**: `SIZE` / `MIN_SIZE` change (D1). At settings window open:
  `theme::install(w.egui_ctx())` and `controller.on_appearance(w.appearance())`. In the settings
  window's event match, before `window.on_event(&other)`:
  `let a = egui_window::appearance_change(&other);` then after it, `if let Some(a) = a`
  dispatch `UiMsg::Appearance(a)`. `draw_settings` calls
  `theme::apply(window.egui_ctx(), controller.appearance())` before `window.frame(…)`.
- **`platform/egui_window.rs`**: `EguiWindow::egui_ctx(&self) -> &egui::Context`,
  `EguiWindow::appearance(&self) -> Appearance` (winit `Window::theme()`, which on macOS reads
  the window's `effectiveAppearance`, falling back to `NSApp.effectiveAppearance`; `None` →
  `Light`), and `pub fn appearance_change(&WindowEvent) -> Option<Appearance>`
  (`ThemeChanged(Dark|Light)` → `Some`, every other event → `None`). winit observes
  `effectiveAppearance` by KVO and sends `ThemeChanged`; no new `unsafe`, no new objc2 call.
- **`runtime::UiMsg::Appearance(Appearance)`** and **`Controller`**: field
  `theme: ThemeState`; `on_appearance(a) -> bool` (= `ThemeState::receive`), `appearance()`;
  `handle(UiMsg::Appearance(a))` calls it and returns `Control::Continue`. It never touches
  the Settings state, so a sheet, prompt or confirm stays open by construction. `dispatch`
  already requests a Settings redraw for every non-`Tick` message, so the change is drawn on
  the next frame.
- **Threads**: all of it on the main (UI) thread; no worker, no IPC, no stored data.

## Guards

| guard | mechanism | invariant | threat line | allow-list |
| --- | --- | --- | --- | --- |
| Settings message filters gain `ChangeSecret(_)` / `CancelChange(_)` | by construction: exhaustive `match` in the five `*_passes` fns and `ends_recording`; a variant not placed fails to compile | a secret row changes only while the editor is editable with no job, prompt, sheet or confirm | protects against a `Change` click racing a Save / prompt / sheet; not against a renderer that never draws the row (review) | pass lists unchanged; both new variants are in each filter's refusing arm (default refuses) |
| `ChangeSecret` acts only on a stored secret | parsed state check in `on_change_secret` (`password_rows()` && status `Stored`) | `Field { cancel: true }` exists only over a `Stored` secret | protects against a Cancel button over a never-stored secret; not a security boundary | `(Stored, editable, Password choice)`; every other combination → ignored |
| `theme::apply` writes only on a difference | parsed check of `ctx.options().theme_preference` | the same appearance again writes nothing | performance/no-op only, no security role | `Light`↔`Dark` change writes; same → `false` |

No `unsafe`, no IPC, no secret-store change: `security_sensitive: false` stands.

## Test Table

| source | test | status |
| --- | --- | --- |
| AC 1, §13 line 1 | core `settings_model::tests::sidebar_sections_select` (table over the 4 tabs: `update(Tab(t))` → `view().history.tab == t`; only `History` yields `SettingsEffect::History(Load)`; `text::SECTIONS` labels == `["Profiles","Trusted","History","General"]`); agent `settings_view::tests::sidebar_lists_four_sections` (sidebar Button nodes in x < `sidebar_width`, labels in order exactly the 4; click each → `Tab(t)` sent and its marker control present: Profiles `Add Profile`, Trusted `Network name`, History `Clear History`, General `Open at login`; the other three markers absent). Red: today only 2 tabs | planned |
| AC 1, §4c a11y keyboard | `settings_view::tests::sidebar_keyboard_reach`: focus `Profiles`, ArrowDown ×3 → focused labels `Trusted`, `History`, `General`; Space on `General` → `Tab(General)` sent | planned |
| AC 2 (every control present and works) | existing `settings_view::tests` (`every_control_labelled`, `general_clicks_send_messages`, `cli_tool_row_copies_the_command`, `trusted_section_labels`, `import_sheet_clicks_send_messages`, `history_tab_draws_table`, `helper_row_states_and_labels`, …) with navigation-only setup changes (D6); plus new `controls_per_section` table: each named control (Name … Open Privacy Settings…, Add Profile, Delete, Import…, Clear History, Copy, Open Login Items…, Add/Remove trusted network) found in its section | planned |
| AC 2 existing settings tests | `crates/agent/tests/settings_flow.rs` (all), `trusted_flow.rs`, `history_worker.rs` UI parts, `reconnect_flow.rs` history line — unchanged assertions | planned |
| AC 3, §13 line 4 | `settings_view::tests::toggles_flip_settings`: table of the 6 toggles (label, section setup, expected message): role `CheckBox`, `toggled` == view value; click → `SetOpenAtLogin(!v)`, `SetConnectOnLaunch(!v)`, `Trusted(SetDisconnect(!v))`, `SetRemember(!v)`, `SetKillSwitch(!v)`, `SetAllowLan(!v)`; focus + Space → same message; disabled toggle → no message | planned |
| AC 3 (rendered as switch) | `theme::tests::toggle_is_a_switch_row`: a `Toggle` in a harness allocates width ≥ `METRICS.toggle_width` + label, AccessKit label == text, toggled True/False both sides; enabled=false → `is_disabled()` | planned |
| AC 4, §13 line 5 | core `settings_model::tests::secret_row_in_keychain_change_cancel` (table over `SecretKind`): `Stored` → `InKeychain`; `ChangeSecret` → `Field{cancel:true}` and the buffer empty; type `"x"`; `CancelChange` → `InKeychain`, buffer empty, `is_dirty()` false; `NotStored`/`Unknown` → `Field{cancel:false}` and `ChangeSecret` ignored; agent `settings_view::tests::in_keychain_change_cancel` (both kinds): `In Keychain` label present, no `PasswordInput` node for the field and no node label/value containing `•`; click `Change password` → `PasswordInput` `Password` with empty value; click `Cancel password change` → `In Keychain` again | planned |
| AC 4 flag reset class | core `secret_change_resets_where_buffer_clears`: table over Revert, Select other, Add, Duplicate, `SetAuth(Sso)`, `SetRemember(false)` (password), Save result, Save refused, Forget result → flag off | planned |
| Guard row 1 | core `change_messages_refused_by_filters`: states busy, read-only, prompt open, sheet open, confirm open × both messages → `view()` and `is_dirty()` unchanged; recording + `ChangeSecret` → recording ended | planned |
| AC 5, §13 line 2 | core `theme::tests::appearance_pairs`: `(Light→Dark, true)`, `(Dark→Light, true)`, `(Light→Light, false)`, `(Dark→Dark, false)`, `current()` == new; `palette_follows_appearance` (`palette(Light) == &LIGHT`, `palette(Dark) == &DARK`, text/background contrast ≥ 4.5 for `window_bg`, `sidebar_bg`, `group_bg` in both) | planned |
| AC 5 within one frame | agent `theme::tests::apply_within_one_frame`: harness, `install`, `apply(Light)`, run → `panel_fill == LIGHT.window_bg`; `apply(Dark) == true`, **one** `run()` → `panel_fill == DARK.window_bg`, `dark_mode`; `apply(Dark) == false` | planned |
| AC 5 platform message | `platform::egui_window::tests::appearance_change_maps_theme_events`: `ThemeChanged(Dark)` → `Some(Dark)`, `ThemeChanged(Light)` → `Some(Light)`, `Focused(true)` → `None` | planned |
| AC 5 controller | `settings_flow.rs::appearance_change_reaches_controller`: `handle(UiMsg::Appearance(Dark))` → `appearance() == Dark`, `Control::Continue`; same again → unchanged | planned |
| §13 line 3, §8 line 1 | `settings_flow.rs::appearance_change_keeps_sheet_prompt_confirm`: import sheet open → `Appearance(Dark)` → `settings_view().sheet.is_some()`; dirty + Select other (prompt) → prompt still `Some`; History confirm open → `history.confirm.is_some()`; agent `settings_view::tests::sheet_rethemes_and_stays`: sheet open, `apply(Dark)`, run → `Import Profiles` still found and `ctx.theme() == Dark` | planned |
| §13 line 6, §8 line 3 | core `empty_state_only_without_profiles` (no rows, no selection → `empty`; after `Add` → not; with rows → not); agent `empty_state_shows_add`: label `Add a Profile to get started`, `Add Profile` click → `Add` sent, `Import…` present; read-only with no rows → `+` disabled | planned |
| §13 line 7, §8 line 2 | agent `long_name_truncated_with_hover`: header with a 200-char typed name (unsaved: saved names cap at 64, D8) and a 200-char server → header label rect width ≤ content width; hover → tooltip with the full text; list row of a 64-char saved name ≤ `list_width`, hover shows it full (extends existing `long_name_truncated`) | planned |
| §8 line 4 | agent `min_size_nothing_overlaps`: per section at `MIN_SIZE`, leaf interactive nodes (Button, TextInput, PasswordInput, CheckBox, ComboBox, RadioButton) pairwise disjoint rects and inside the window width | planned |
| §8 line 5 Known limit | N/A — no vibrancy: Known limits | N/A — known limit, no behaviour |
| §4c header | core `header_follows_form` (selected → name/server/protocol; typed name updates; none selected → `None`) | planned |
| D5 modals | agent `prompt_drawn_in_every_section`: dirty form, `Tab(General)`, `CloseRequested` → prompt text found | planned |
| §2 icon font | agent `theme::tests::icons_have_glyphs`: each `Icon` code point has a glyph in `ocui-icons` after `install` | planned |
| AC 6 a11y labels | existing `every_control_labelled`, `tab_order`, `general_tab_order`, `*_is_labelled`, `fixed_texts_have_glyphs` (+ new texts) | planned |
| AC 7 no new unsafe | by construction: `ui/theme.rs`, `ui/settings_view.rs` under `lib.rs` `forbid(unsafe_code)`, core `forbid`; `platform/egui_window.rs` changes add no `unsafe` (its module forbids it, app.md) — `make check` clippy/compile | planned |
| §9b stalled workers | existing `stalled_worker_keeps_sheet_responsive`, `stalled_store_and_keychain_keep_frames` | planned |
| §9b secret_text | existing `secret_text` tests, unchanged file | planned |
| §13 Error path | N/A — no new error path | N/A — no new error path |
| §13 Concurrency | N/A — UI thread only, no worker | N/A — UI thread only |
| §13 Secrets | N/A — no new secret-holding type; the `In Keychain` row reads only the status | N/A — no new secret type |
| §13 Desktop | rows above (core fake appearance, stalled-worker tests, a11y tests); IPC N/A | planned |
| §8b | N/A — not security_sensitive or data_loss | N/A — task doc |

## Threat & Probe Matrix

| probe | expectation | test |
| --- | --- | --- |
| appearance change while import sheet / prompt / confirm open | modal stays, re-themed | `appearance_change_keeps_sheet_prompt_confirm`, `sheet_rethemes_and_stays` |
| ThemeChanged arriving twice with the same value | no write, no extra state change | `appearance_pairs`, `apply_within_one_frame` |
| `Change` while busy / read-only / prompt / sheet / confirm | ignored | `change_messages_refused_by_filters` |
| `Change` then Profile switch / Revert / SSO / Save | flag reset, `In Keychain` again, buffer empty | `secret_change_resets_where_buffer_clears` |
| stored password: any node showing bullets or length | none | `in_keychain_change_cancel` |
| `Change` over `Unknown` status | ignored (field already shown) | `secret_row_in_keychain_change_cancel` |
| dirty close from a non-Profiles section | prompt drawn | `prompt_drawn_in_every_section` |
| tab switch while prompt / sheet open | refused (unchanged filter) | existing filter tests |
| min window size | no overlap | `min_size_nothing_overlaps` |
| keyboard-only use of sidebar and toggles | reachable, toggles flip | `sidebar_keyboard_reach`, `toggles_flip_settings` |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| password prompt / OTP / trust windows (`EguiWindow`) | egui theme | not themed by this task (Settings only, §4c); they keep egui's default visuals, which follow `ThemeChanged` through egui-winit | Known limit 2 |
| menu-bar menu | appearance | task 043 | out of scope |
| writers of `form.password` / `form.totp` clears (10 sites) | reset of the Change flag | yes: all go through `clear_password` / `clear_totp`; `FormBuffers` replacements reset by construction | `secret_change_resets_where_buffer_clears` |
| `SettingsTab` readers (`HistoryTab::on_tab`, `update` ClearClicked check, `reconnect_flow.rs`) | section state | yes | `sidebar_sections_select`, existing history tests |

## Outbound order

N/A — no outbound call or job.

## Known limits

1. No vibrancy or translucent material: egui draws flat fills (task doc §8).
2. Only the Settings window is themed; the password prompt, OTP and trust windows keep egui's default look (still following `ThemeChanged` through egui-winit). Task doc §8 gets this line.
3. Toggles are AccessKit `CheckBox` nodes (VoiceOver reads "checkbox, checked/unchecked"), so today's a11y tests and labels hold; not `Switch` (D3). Task doc §8 gets this line.
4. The appearance is read at Settings window open and on each `ThemeChanged` of that window; with no window open nothing is read.
5. `THIRD-PARTY.md` lists the bundled openconnect only; the icon font's MIT notice ships in the repo beside the font (as for every Rust crate's licence).

## Decisions for plan review

| id | decision | why |
| --- | --- | --- |
| D1 | `SIZE` 640×420 → 780×520, `MIN_SIZE` 520×320 → 640×420 | sidebar (150) + list (170) leave 200 px for the editor at 520 — rows overlap; 640 leaves 320 |
| D2 | icon font = 5-glyph subset of egui's own bundled-crate `emoji-icon-font.ttf` (MIT) made with fontTools, not Tabler/Phosphor | no download, no new crate, same licence and tool egui uses for `egui-icons.ttf` |
| D3 | toggles keep `Role::CheckBox` | keeps today's AccessKit roles and tests; exposes on/off as `toggled` |
| D4 | empty state draws `+` and `Import…` only; Duplicate / Delete are not drawn there | both are disabled with no Profile today; empty-state wording per §2 |
| D5 | prompt, sheet and confirm modals drawn in every section | a dirty close from a non-Profiles section must show its prompt |
| D6 | existing view tests get navigation-only setup changes: `Tab(General)` / `Tab(Trusted)` before General/Trusted assertions (replacing the collapsing-header click), `ChangeSecret` before assertions on a `Stored` password/TOTP field; `tab_order` gains the `Cancel …` buttons; `settings_window_attributes_match_the_task` gets D1's sizes; core hint tests (`tests.rs:565-580`, `totp_tests.rs:269`) assert `SecretRow` in place of the removed hints | AC 4 removes the stored-secret field and placeholder; AC 1 moves sections |
| D7 | keep the name `SettingsTab` | it already is the window's section state (§9b) |
| D8 | the 200-char case is a typed, unsaved name (header) and server; saved names cap at 64 (`MAX_NAME_CHARS`) | §13 line 7 can't be a saved Profile |
| D9 | the Helper row stays a top panel across all sections | it shows on every tab today |
| D10 | import preview's per-row checkboxes stay checkboxes | table row selection, not a boolean setting |

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `crates/agent/src/ui/settings_view.rs:11-33,52-54` (module docs) | "The window has two tabs (task 027), drawn first as a tab bar …"; Trusted "under a collapsing header (closed at first)"; "the `Kill switch` checkbox …"; Helper row "drawn above the tab bar on both tabs" | sidebar (task 042) with the 4 sections and what each draws; Trusted in its own section; toggles (closed list of 6); Helper row "drawn above the sidebar and section on every section"; secret rows `In Keychain` / `Change` / `Cancel` |
| `crates/agent/src/ui/settings_view.rs:72-74` | `SIZE = [640.0, 420.0]`, `MIN_SIZE = [520.0, 320.0]` | `[780.0, 520.0]`, `[640.0, 420.0]` (D1) |
| `crates/agent/src/ui/tray.rs:151` | "about 640×420" | "about 780×520" |
| `crates/core/src/settings_model/history.rs:1-3` | "The window has two tabs, `Profiles` and `History`" | "The window's sidebar has four sections, `Profiles`, `Trusted`, `History`, `General` ([`SettingsTab`], task 042)" |
| `crates/core/src/settings_model/history.rs:31-38` | `/// The window's tabs (closed list).` + 2 variants | "The sidebar's sections (closed list; task 042 added `Trusted`, `General`)" + 4 variants |
| `crates/core/src/settings_model/mod.rs:648,654` | password / TOTP placeholder field docs (`••••••` while one is stored) | removed with the fields; `password_row` / `totp_row` docs |
| `crates/core/src/settings_model/mod.rs:695` | "The tab bar and the History tab (task 027)." | "The sidebar's section and the History section (tasks 027, 042)." |
| `crates/core/src/settings_model/text.rs:19-25` | `STORED_HINT`, `TOTP_STORED_HINT` | removed; `IN_KEYCHAIN`, `CHANGE`, `CANCEL`, the 4 labels, `EMPTY_STATE`, `SECTIONS` |
| `crates/core/src/settings_model/general.rs:1,9,47,49`, `launch.rs:2,148,150,228`, `trusted.rs:10,36,93,95`, `mod.rs:475,477,503`, `text.rs:293,301,304,334,343,373`, `form.rs:235,282` | "checkbox" (for the 6 booleans) | "toggle" |
| `crates/core/src/settings_model/form.rs:235` | "the `Remember password` checkbox, the password typed and" | "… toggle, the password typed, the two `Change` flags and" |
| `docs/01-technical-specs/07-coding-standards/app.md:34` (core layout) | "… the global hotkey's shortcut type, toggle rule and debounce, and the single-instance claim loop (instance, task 037)" | "…, the single-instance claim loop (instance, task 037) and the window theme's appearance and palettes (theme, task 042)" |
| `docs/01-technical-specs/07-coding-standards/app.md:36` (agent layout) | "ui/ (tray, menus, windows)" | "ui/ (tray, menus, windows, theme.rs: the egui theme, toggle and icon font, task 042), assets/ (icons.ttf and its notice)" |
| `crates/core/Cargo.toml:3` description | "… and the global hotkey's shortcut type and toggle rule" | "…, the global hotkey's shortcut type and toggle rule and the window theme's palettes" |
| task doc §8 | — | orchestrator: add Known limits 2 and 3 (implementer may not edit the task doc) |
| task doc §13 line 7 | "a 200-character Profile name" | orchestrator: "a 200-character typed (unsaved) Profile name and server; a 64-character saved name in the list" (D8) |

## Step-by-Step Instructions

1. Core `theme`: `crates/core/src/theme/mod.rs` + `tests.rs`, `pub mod theme;` in `lib.rs`; tests first (`appearance_pairs`, `palette_follows_appearance`, `default_appearance_is_light`).
2. Core `SettingsTab` + `text::SECTIONS`; test `sidebar_sections_select`.
3. Core secret rows: `SecretKind`, `SecretRow`, messages, `FormBuffers` flags + `clear_password`/`clear_totp`, replace the 10 clear sites, filters, view fields; remove hints; tests `secret_row_in_keychain_change_cancel`, `secret_change_resets_where_buffer_clears`, `change_messages_refused_by_filters`; adapt `tests.rs:565-580`, `totp_tests.rs:269`.
4. Core `header` + `empty`; tests `header_follows_form`, `empty_state_only_without_profiles`.
5. Agent `assets/icons.ttf` (+ `icons.txt`, licence) via fontTools; `ui/theme.rs` (`install`, `apply`, `Toggle`, `group`, `Icon`); tests `apply_within_one_frame`, `toggle_is_a_switch_row`, `icons_have_glyphs`.
6. `platform/egui_window.rs`: `egui_ctx`, `appearance`, `appearance_change` + test.
7. `UiMsg::Appearance`, `Controller::{on_appearance, appearance}`; `tray.rs` wiring and sizes; `settings_flow.rs` tests.
8. `settings_view.rs` restyle per Architecture; new view tests; D6 adaptations of existing tests.
9. Doc fixes table; claims scan; class sweep; `make test` writing run (after plan approval, in build).

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | 3 guard rows, each with mechanism, allow-list and the refusing default (exhaustive match false-arm; ignored message; no write) |
| 2 Kinds | pass | closed lists: `Appearance` (2), `SettingsTab` (4), `SecretKind` (2), `SecretRow` (2 shapes), `Icon` (5), toggles (6 named; import preview excluded, D10), sections' content lists; `grep -n "Checkbox::" crates/agent/src/ui/settings_view.rs` (non-test part) → 7 sites: 6 `Checkbox::new` booleans (lines 297, 315, 462, 773, 784, 952) + the import preview `Checkbox::without_text` (1059) |
| 3 Locks | N/A — no lock; UI thread only |
| 4 Tests | pass | every AC (7), §8 (5), §9b (3), §13 (11) line has a Test table row |
| 5 Known limits | pass | 5 limits; 2 and 3 go to §8 via the orchestrator (Doc fixes) |
| 6 Siblings | pass | `grep -rn "password.clear()\|totp.clear()" crates/core/src/settings_model/mod.rs` → 10 sites, all rerouted; `grep -rn "SettingsTab::" crates/` → history.rs, settings_view.rs, reconnect_flow.rs:3050; `grep -rn "EguiWindow::open" crates/agent/src` → 4 windows, 3 not themed (Known limit 2) |
| 7 Doc fixes | pass | searches: `grep -rni "two tabs\|tab bar\|collapsing header" crates/ docs/00-requirements docs/01-technical-specs` (settings_view.rs, history.rs, mod.rs:695); `grep -rn "STORED_HINT\|••••" crates/` (text.rs, mod.rs, totp_tests.rs, settings_view.rs:2043); `grep -rn "640" crates/agent docs/01-technical-specs` (settings_view.rs:72, tray.rs:151, tray.rs:898); `grep -rn "checkbox" crates/core/src/settings_model/*.rs` (rows above; import.rs rows stay: preview checkboxes); app.md layout lines 34, 36 |
| 8 Outbound order | N/A — no outbound call or job |
| 9 Stale text | pass | no open decision left unmarked: D1–D10 are stated choices for the reviewer; round 1 only |
