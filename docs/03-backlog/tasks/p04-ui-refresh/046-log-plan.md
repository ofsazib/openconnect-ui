# 046 — development plan

task: 046 · branch: task/046-dock-icon-while-window-open-and-window-stays-after-add-profile · round 1 · run: quick · risk: normal · plan review: yes

## Architecture & Design

### Modules and types

| Piece | Where | Layer | Thread |
| --- | --- | --- | --- |
| `DockWindow` (closed list: `Settings`, `PasswordPrompt`, `CodeDialog`, `Trust`, `Uninstall`; no popover variant), `OpenWindows` (a set over `DockWindow`, built by `OpenWindows::of([bool; 5])` in `DockWindow::ALL` order) | new `crates/core/src/dock/mod.rs` | core (OS-neutral) | any (pure) |
| `Policy` (`Accessory`, `Regular`), `desired(open, show_in_dock) -> Policy` (`Regular` iff `show_in_dock && !open.is_empty()`) | `dock/mod.rs` | core | pure |
| `DockPresence` port: `trait DockPresence { fn set(&self, policy: Policy) -> bool; }` (`false`: the OS refused) | `dock/mod.rs` | core | caller's |
| `DockDriver<P: DockPresence>`: `applied: Policy` (starts `Accessory`: the launch policy of `platform::event_loop`), `sync(open, show_in_dock)` calls `P::set` only when `desired` differs from `applied`, then moves `applied` to `desired` (a `false` from the port logs `dock_policy_failed` with the policy name and is not retried until `desired` changes again, so no per-iteration retry loop), `applied()`, `reopen_target() -> ActivateTarget` (`Regular` → `Settings`, `Accessory` → `Menu`) | `dock/mod.rs` | core | caller's (the tray: main) |
| `DockMenuItem` (closed list `Open`, `Quit`; `ALL`; `title()`: `Open OpenConnect UI`, `Quit OpenConnect UI`) | `dock/mod.rs` | core | pure |
| `QuitKind` (`User`, `System`) and `quit_kind(reason: Option<u32>) -> QuitKind` over the `kAEQuitReason` (`'why?'`) parameter of a `kAEQuitApplication` event | `dock/mod.rs` | core | pure |
| `AppSettings.show_in_dock: bool` (default `true`), `show_in_dock()`, `with_show_in_dock(on)`; manual `Default` (no longer derived) | `crates/core/src/settings/mod.rs` | core | any |
| `settings.toml` schema 4: key `show_in_dock` (bool), `V3_KEYS` (the six v3 keys); v1/v2/v3 files read with `show_in_dock = true` | `crates/core/src/settings/codec.rs` | core | worker |
| `AppJob::SetShowInDock { seq, on }` | `crates/core/src/settings_model/launch.rs` | core | worker |
| `DockSection` (`snapshot`, `in_flight`; `on_set`, `on_snapshot`, `view() -> DockView { checked, enabled, error }`), `SettingsMsg::SetShowInDock(bool)`, `SettingsView.dock: DockView` | new `crates/core/src/settings_model/dock.rs` + `mod.rs` | core | main (model) |
| `SettingsEffect::FocusWindow` (after `Saved` and `Duplicated`, unless the same effects close the window); `SettingsView.reveal: Option<(ProfileId, u64)>` (the Profile to scroll into view once per `u64`); `Saved`/`Duplicated` set the tab to `Profiles` | `settings_model/mod.rs` | core | main |
| `MacDockPresence { mtm: MainThreadMarker }` → `NSApplication::setActivationPolicy` (returns its bool); `!Send` through the marker | `crates/agent/src/platform/macos.rs` (forbids unsafe; `setActivationPolicy` is a safe fn in objc2-app-kit 0.3.2) | platform | main only (by construction) |
| `platform/dock.rs` (allows unsafe, new ADR 0018): `install(mtm, sink) -> DockGuard` adds `applicationDockMenu:` (returns the menu of `DockMenuItem::ALL`, items targeting a `define_class!` object that sends `dock_menu_msg(item)`) and `applicationShouldTerminateAfterLastWindowClosed:` (returns NO) to the class of `NSApp.delegate` with `class_addMethod`, and registers an `NSAppleEventManager` handler for `'aevt'/'quit'` that reads `'why?'` with `paramDescriptorForKeyword:` → `quit_kind` → `User`: sends `UiMsg::Menu("quit")`; `System`: `NSApplication::terminate(None)` (today's AppKit handling). Drop removes the quit handler. | `crates/agent/src/platform/dock.rs` | platform | main only (marker) |
| Reopen handler (`platform/reopen.rs`) sends `UiMsg::Reopen` instead of `Activate(Menu)` | `reopen.rs`, `ui/tray.rs::reopen_forwarded`, `runtime/mod.rs::UiMsg` | agent | main |
| `UiMsg::Reopen` (new variant); the tray replaces it with `Activate(dock.reopen_target())` before `dispatch` | `runtime/mod.rs`, `ui/tray.rs::user_event` | agent | main |
| `dock_menu_msg(DockMenuItem) -> UiMsg` (`Open` → `Activate(Settings)`, `Quit` → `Menu("quit")`, the popover's Quit path) | `ui/tray.rs` | agent | pure |
| `WindowCommand` (`Close`, `Quit`) and `window_command(key_without_modifiers: &Key, mods) -> Option<WindowCommand>`: exactly ⌘ + `q` → `Quit`, exactly ⌘ + `w` → `Close` (case-insensitive character, so the keyboard layout's Q/W); every other key or modifier set → `None` (egui gets it) | `crates/agent/src/keys.rs` | agent | pure |
| `TrayApp.dock: Option<DockDriver<MacDockPresence>>` built in `resumed` with the marker; `about_to_wait` (after the `Tick` dispatch, while the controller exists) calls `dock.sync(OpenWindows::of([settings, prompt, otp, trust, uninstall].is_some()), controller.show_in_dock())` — one call per event-loop iteration | `ui/tray.rs` | agent | main |
| Window events of the five Agent windows: a pressed, non-repeat key with `window_command` → `Close` dispatches that window's existing close message (`SettingsMsg::CloseRequested`, `PromptMsg::CloseRequested`, `OtpMsg::CloseRequested`, `TrustMsg::CloseRequested`, `ConfirmMsg::Cancel`), `Quit` dispatches `UiMsg::Menu("quit")`; the Settings window's recorder arm stays first (while recording, keys go to the recorder) | `ui/tray.rs::window_event` | agent | main |
| `Controller::show_in_dock()` = `self.app.settings.show_in_dock()`; `SettingsEffect::FocusWindow` → `window_wish = WindowWish::Show` (the tray focuses the open window) | `ui/controller.rs` | agent | main |
| General row: `Toggle` "Show in Dock while a window is open" (after `Connect on launch`), its inline error, then the note "Closing this window keeps OpenConnect UI running in the menu bar."; the Profile list scrolls the `reveal` row into view once per `u64` (`reveal_due(last, reveal, row)`; last done kept in egui temp memory) | `ui/settings_view.rs` | agent | main |
| Worker: `AppJob::SetShowInDock` → `save(base.with_show_in_dock(on))` | `runtime/settings_worker.rs` | agent | settings-worker |

### Root cause of "window disappears after Add profile"

`SettingsState` never sends `CloseWindow` on `Saved` (only `CloseRequested` and `After::Close`; checked `mod.rs:1561`, `:1939`, controller `:1801`, `:2079`), so the window is not dropped by the model. The likely cause is the Agent losing the active state while it is an accessory app (a Keychain write or another app coming forward): its window goes behind other apps and the app has no Dock icon and no ⌘-Tab entry to bring it back. The fix closes both sides: a `FocusWindow` after `Saved` / `Duplicated` brings the window forward again, and the `Regular` policy while it is open gives it a Dock icon and a ⌘-Tab entry. Not reproduced headless (lessons: menu-bar UI is tested from a Finder launch) → Known limit 1 and QA.

### IPC

None (no Helper or control-socket message changes). `UiMsg::Reopen` is a main-thread message only.

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list | Default branch |
| --- | --- | --- | --- | --- | --- |
| G1 quit-event bypass | `quit_kind` matches the parsed `u32` of `'why?'` exactly (an enum-like `match` on four constants) | A `'quit'` Apple event ends the Agent without the Quit question only for a system quit | Protects the Quit question (Tunnel up) from the Dock's own Quit, `osascript`, Activity Monitor's Quit; does not protect against Force Quit / SIGKILL | `Some('quia')`, `Some('shut')`, `Some('rest')`, `Some('rlgo')` → `System` (AERegistry.h:229, 235, 248, 268, 613) | `None` and every other code → `User` (the Quit path, which asks while a Tunnel is up); test with a code defined in the test (`u32::from_be_bytes(*b"zzzz")`) |
| G2 window shortcut | `window_command` matches winit's parsed `Key::Character` and the exact `ModifiersState` | ⌘Q / ⌘W in an Agent window act only as Quit / Close | Protects text input from being taken by other combinations; not a security guard | (⌘ only, `q`/`Q`) → `Quit`; (⌘ only, `w`/`W`) → `Close` | any other key or modifier set → `None` (egui gets the key); test with ⌘⇧Q, ⌃Q, ⌥⌘Q, `q`, ⌘E, `Key::Named(Escape)` |
| G3 `settings.toml` key | existing closed `SettingsKey` enum, by construction; `show_in_dock` only `as_bool()` | an unknown or ill-typed key refuses the whole file | unchanged codec boundary (task 022) | the 7 keys of `SETTINGS_KEYS` (v3 file: `V3_KEYS`, v2: `V2_KEYS`, v1: `V1_KEYS`) | unknown key → `UnknownKey`; non-bool `show_in_dock` → `WrongType{ShowInDock}`; a v1–v3 file holding `show_in_dock` → `UnknownKey` |
| G4 delegate method add | `class_addMethod`'s return | the Agent never replaces a delegate method winit implements | a winit upgrade that adds `applicationDockMenu:` or `applicationShouldTerminateAfterLastWindowClosed:` | the two selectors, added only when the class has none | `class_addMethod` returns NO → logged `dock_method_exists` with the selector name, nothing replaced (Known limit 5) |

## Test Table

| source | test | status |
| --- | --- | --- |
| AC1, §13-1 state table | T1 `dock::tests::policy_table`: a table of (open before, event, show_in_dock) → expected `set` calls on `FakeDock`: open first (∅→{S}) → `[Regular]`; second open ({S}→{S,P}) → `[]` (already Regular); close one of two → `[]`; close last ({S}→∅) → `[Accessory]`; toggle off with {S} → `[Accessory]`; toggle on with {S} → `[Regular]`; toggle with ∅ → `[]`; reopen at 0/1/2 windows → `reopen_target` `Menu`/`Settings`/`Settings`, no `set` | planned |
| OS state launch / killed with window open | T2 `dock::tests::starts_accessory`: `DockDriver::new(fake).applied() == Accessory`; `sync(∅, true)` → no call | planned |
| AC3 show off | T3 `dock::tests::show_off_never_regular`: all 32 subsets of `DockWindow::ALL` with `show_in_dock = false` → no call, `applied == Accessory` | planned |
| §13 concurrency, §8 rapid | T4 `dock::tests::two_close_in_one_iteration`: `sync({S,P})`, `sync(∅)` → calls `[Regular, Accessory]` (one Accessory); T5 `dock::tests::rapid_open_close_follows_final_count`: `sync({S})`, `sync({S})` → `[Regular]`; `sync(∅)`, `sync(∅)` → one `Accessory` | planned |
| port refusal | T41 `dock::tests::refused_set_logs_once_and_moves_on`: fake returns `false` → one `dock_policy_failed policy=regular` line, the next `sync` with the same open set makes no call; a later change calls again | planned |
| §8 prompt with Settings closed | T6 `dock::tests::each_window_counts`: for each `DockWindow` alone → `[Regular]`, then ∅ → `[Accessory]` | planned |
| AC3 reopen | T7 `dock::tests::reopen_target_follows_applied`: Regular → `ActivateTarget::Settings`; Accessory → `Menu` | planned |
| §13 main thread (fake asserts thread) | T8 `dock::tests::fake_records_thread`: `FakeDock` records `thread::current().id()` per call; every call equals the test thread's id; T38 `platform::macos::tests::dock_presence_is_not_send` (compile-time auto-trait ambiguity check: compiles only while `MacDockPresence: !Send`) | planned |
| popover not counted | T9 `dock::tests::open_windows_of`: `OpenWindows::of` maps each index to `DockWindow::ALL[i]`; `DockWindow::ALL.len() == 5` with an exhaustive `match` (a new variant fails to compile) | planned |
| §13 Dock menu items labelled | T10 `dock::tests::dock_menu_titles`: `DockMenuItem::ALL == [Open, Quit]`, titles exactly `Open OpenConnect UI`, `Quit OpenConnect UI` | planned |
| G1 | T11 `dock::tests::quit_kind_table`: `None` → User; `quia`, `shut`, `rest`, `rlgo` → System; `logo`, `rrst`, `rsdn`, test-defined `zzzz`, `0` → User | planned |
| AC6 missing key | T12 `settings::codec_tests::show_in_dock_missing_is_true`: v4 file without the key, v3, v2, v1 files → `show_in_dock() == true`; empty file → true | planned |
| AC6 wrong type | T13 `codec_tests::show_in_dock_wrong_type_refused`: `"yes"`, `1`, `[]`, `{}` (inline table), `1.0` → `WrongType{ShowInDock}`; error `Display` holds no value text | planned |
| G3 later key | T14 `codec_tests::show_in_dock_in_older_file_refused`: v3, v2, v1 files holding `show_in_dock = true` → `UnknownKey{Some("show_in_dock")}`; schema 5 → `UnsupportedSchemaVersion` | planned |
| round trip | T15 proptest `encode_decode_round_trip` gains `dock in any::<bool>()`; exact-text table rows gain `show_in_dock = <bool>` and `schema_version = 4` | planned |
| defaults and builders | T16 `settings::tests::show_in_dock_defaults_and_builders`: `default()`, `new()` → true; each builder (`with_default`, `with_connect_on_launch`, `without_default`, `with_trusted`, `with_disconnect_on_trusted`, `with_hotkey`) keeps `false` | planned |
| AC6 default used, log without personal data | T17 `tests/app_settings_worker.rs::show_in_dock_wrong_type_uses_default_and_logs_no_value`: file `show_in_dock = "Alice's Mac"` → `load_error == WrongType{ShowInDock}`, `start_snapshot` settings `show_in_dock() == true`, captured `app_settings_load_failed` line contains `show_in_dock` and not `Alice` | planned |
| worker write | T18 `tests/app_settings_worker.rs::set_show_in_dock_writes`: `SetShowInDock{on:false}` → file has `show_in_dock = false`, snapshot answers the seq; read-only store → `AppJobError::ReadOnly`, file bytes unchanged | planned |
| §9b 021 schema siblings | T19 `tests/app_settings_worker.rs::other_jobs_keep_show_in_dock` (table over `SetDefault`, `SetConnectOnLaunch`, `AddTrusted`, `RemoveTrusted`, `SetDisconnectOnTrusted`, `SetHotkey`, `after_job` default clean-up) → stored `show_in_dock` stays `false` | planned |
| toggle model | T20 `settings_model::dock_tests::dock_section_table`: no snapshot → disabled; writable → enabled, checked = stored; read-only → disabled, error `settings_unreadable`; `on_set(same)` → None; `on_set(other)` → `SetShowInDock`; second `on_set` while in flight → None; answering snapshot clears in flight; snapshot with `error` → inline `settings_not_saved` | planned |
| toggle filters | T21 `settings_model::dock_tests::set_show_in_dock_filters`: passes busy and read-only state filters like `SetConnectOnLaunch` (the window's table) | planned |
| AC4 save new | T22 `settings_model::tests::save_new_keeps_window_selects_and_focuses`: `Add` → `Save` → `Saved{id}`: `selected == Existing(id)`, tab `Profiles` (a `Tab(General)` sent while busy is undone), effects contain `FocusWindow`, no `CloseWindow`, `reveal == Some((id, n+1))` | planned |
| AC4 edit | T23 `…::save_edit_focuses_and_reveals`: same for an existing Profile; selection unchanged | planned |
| AC4 duplicate | T24 `…::duplicate_selects_copy_and_focuses` | planned |
| AC5 failed save | T25 `…::refused_save_keeps_form_and_selection`: `SaveRefused(Invalid{server})` → error on the field, `selected == New`, no `FocusWindow`, no `CloseWindow`, `reveal` and tab unchanged | planned |
| save then close | T26 `…::save_from_unsaved_prompt_then_close`: `CloseRequested` → `Answer(Save)` → `Saved` → effects `[CloseWindow]` only | planned |
| scroll into view | T27 `settings_view::tests::reveal_due_table`: (None, (A,1), A) → true; (Some(1), (A,1), A) → false; (Some(1), (A,2), A) → true; (None, (A,1), B) → false; reveal None → false. T28 `settings_view::tests::saved_row_scrolled_into_view` (kittest): 40 Profiles, `reveal = (last, 1)` → after the frames the last row's rect lies inside the list's visible rect | planned |
| §4c General switch | T29 `settings_view::tests::show_in_dock_toggle`: labelled `Show in Dock while a window is open`, role `CheckBox` (the window's `Toggle`; see Doc fixes row 15), toggled = checked; click → `SetShowInDock(!checked)`; disabled when `enabled = false`; the note text is present | planned |
| AC4 through the controller | T30 `tests/settings_flow.rs::add_save_keeps_window_and_selects`: `Add` → fill → `Save` → after `SettingsDone`: `take_window_wish() == Show`, `settings()` is `Some`, `settings_view().selected == Existing(new)` | planned |
| AC5 through the controller | T31 `tests/settings_flow.rs::refused_save_keeps_window`: empty server → `SettingsDone(SaveRefused)` → wish `None` (not `Close`), `settings()` `Some`, selection `New` | planned |
| AC2, §13-2 | T32 `tests/menu_flow.rs::closing_last_window_keeps_agent_and_tunnel`: Tunnel `Connected`, Settings open, `CloseRequested` → `Control::Continue`, wish `Close`, fake Helper got no `Disconnect`, menu view still lists the connected Profile and its Disconnect row; a following `Menu("settings")` reopens (wish `Show`) | planned |
| toggle applies immediately | T33 `tests/settings_flow.rs::show_in_dock_follows_snapshot`: `show_in_dock()` true at start; `SetShowInDock(false)` → after `AppSettingsDone` → false | planned |
| Dock menu actions | T34 `ui::tray::tests::dock_menu_msgs`: `Open` → `UiMsg::Activate(Settings)`, `Quit` → `UiMsg::Menu("quit")` | planned |
| reopen | T35 `ui::tray::tests::reopen_forwards_reopen` (replaces T-F1a): one `UiMsg::Reopen`; `reopen_msg(Regular) == Activate(Settings)`, `reopen_msg(Accessory) == Activate(Menu)` | planned |
| ⌘Q / ⌘W, G2 | T36 `keys::tests::window_command_table` (G2 rows) and `ui::tray::tests::settings_key_route`: recording + ⌘Q → recorder; not recording + ⌘Q → `Quit`; ⌘W → `Close` | planned |
| G1 action | T37 `ui::tray::tests::quit_event_action`: `User` → `UiMsg::Menu("quit")`, `System` → `QuitAction::Terminate` | planned |
| ⌘Q uses the Quit path | T39 `tests/menu_flow.rs::window_quit_asks_while_connected`: `UiMsg::Menu("quit")` with a Tunnel up → `ask_quit` called once (the message `window_command` → `Quit` dispatches) | planned |
| P3 double quit | T40 `tests/menu_flow.rs::second_quit_while_quitting_does_nothing`: Tunnel up, desktop answers `DisconnectAndQuit`, a second `Menu("quit")` before the end → `ask_quit` count stays 1, no second Disconnect | planned |
| §13 Dock reopen focuses Settings (AppKit) | Q1 human QA (§11): Finder launch, open Settings, click the Dock icon → Settings in front | N/A — AppKit Dock behaviour; human QA from a Finder launch (lessons: menubar-launch-attribution); logic covered by T7, T35 |
| §13 Dock menu present (AppKit) | Q2 human QA: right-click the Dock icon → `Open OpenConnect UI`, `Quit OpenConnect UI`; VoiceOver reads both | N/A — AppKit menu; titles T10, actions T34 |
| §9b 043 popover while Regular | Q3 human QA: Settings open (Dock icon shown) → menu-bar click opens the popover, Connect/Disconnect work | N/A — AppKit status item; model unchanged (existing popover tests) |
| system Dock Quit | Q4 human QA: Tunnel up, Dock → system `Quit` → the Quit question appears | N/A — Apple event delivery; classification T11, action T37 |
| §13 Secrets / IPC | — | N/A — no secret, Keychain call or IPC message touched |
| §8b | — | N/A — not security_sensitive or data_loss (task doc) |
| §9b 043.03 centring | — | N/A — window attributes unchanged |
| §9b 029.01 Quit/uninstall | T6 (uninstall window counts), T39, T40 | planned |
| §9b 045 | — | N/A — 045 not merged (no doc in dev-done) |

## Threat & Probe Matrix

| # | Probe | Expected | Test |
| --- | --- | --- | --- |
| P1 | Popover opened while Regular | popover is not counted; policy unchanged | T9 (no variant) |
| P2 | Two windows close in one iteration | one `Accessory` | T4 |
| P3 | Dock Quit while the Quit question is modal | queued `Menu("quit")` is ignored while quitting | T40 |
| P4 | ⌘Q while the shortcut recorder records | goes to the recorder (Reserved refusal) | T36 |
| P5 | Show in Dock off with Settings open | `Accessory` at the snapshot | T1, T33 |
| P6 | `settings.toml` unreadable | toggle disabled, Dock behaviour default on | T17, T20 |
| P7 | A window fails to open | its field stays `None`; not counted (sync reads the fields) | by construction; T6 |
| P8 | `about_to_wait` after `finish` | no `sync` once the controller is gone | step 9 guard (`if let Some(controller)`) |
| P9 | Reopen while quitting | `on_activate` returns no effect (existing) | existing `on_activate_table` |
| P10 | `'quit'` with a logout reason | terminate as today | T11, T37 |
| P11 | Dock `Open` with Settings open | focuses the one window | T34 + existing T40 `settings_click_opens_one_window` |
| P12 | `osascript -e 'quit app …'` with a Tunnel up | the Quit question (no bypass) | T11 (`None` → User) |
| P13 | Failed save | no focus, no close, selection kept | T25, T31 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `platform::event_loop` (`ActivationPolicy::Accessory` at launch) | sets the policy | yes: driver starts at `Accessory` | T2 |
| `EguiWindow::focus` / `activate_app` | activates the app (not the policy) | unchanged | — |
| `MacDesktop::ask_quit`, `mismatch_alert`, `choose_xml_file` (modal `NSAlert` / `NSOpenPanel`) | show windows outside the five | not counted | Known limit 3 |
| The five window fields' writers (`apply_*_wish` Show/Close, `draw_*` view gone, open failures, `finish`) | change the open-window set | yes: `sync` reads the fields once per iteration | T1–T6 |
| Popover window | a window | excluded by construction | T9 |
| `settings.toml` writers: worker `apply` (6 jobs), `after_job` clean-up, `encode` | rewrite `show_in_dock` | yes: builders use `..self` | T16, T19 |
| `UiMsg::Activate` senders: control socket, `--settings` start, reopen handler | bring a window or the popover | reopen moves to `UiMsg::Reopen`; others unchanged | T35 |
| AppKit `terminate:` callers (system quit) | end the Agent | logout/restart/shutdown keep it | T11, T37 |

## Outbound order

N/A — no outbound call or job; the settings write is the existing local `settings.toml` worker.

## Known limits

1. The vanish after Add profile is not reproduced headless; the fix is the focus after save plus the Dock presence (QA §11 confirms).
2. While `Regular`, the menu bar shows the app name with no menu items (task 024 turned the default menu off so the recorder sees ⌘Q); ⌘Q / ⌘W work only through the five Agent windows' key handling, not in the popover.
3. Modal `NSAlert` / `NSOpenPanel` don't count as windows (the Quit question from the popover shows no Dock icon).
4. macOS may animate the Dock icon briefly after a switch (task §8).
5. The Dock menu and the last-window answer are methods added at run time to winit 0.30.13's delegate class; if winit implements either selector, the add is refused and logged (`dock_method_exists`) and winit's method stays.
6. A reopen can't tell the Dock from a Finder double-click: while `Regular` both bring Settings forward.
7. `show_in_dock` applies when the worker's snapshot arrives (after the write); a failed write leaves the stored value in force with the inline error.
8. A refused `settings.toml` (wrong-typed `show_in_dock` included) uses every key's default and makes the file read-only (the task 022 codec rule), not only `show_in_dock`'s default.
9. A build before this one reads a schema-4 file as `UnsupportedSchemaVersion` (read-only defaults).
10. The General toggle is an AccessKit `CheckBox` with a toggled state like the window's other toggles, not `Switch` (Doc fixes row 15; ruling asked).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| 1 `docs/01-technical-specs/07-coding-standards/app.md:88` | `` `LSUIElement = true` in Info.plist (no Dock icon) or the accessory activation policy; `` | `` `LSUIElement = true` in Info.plist (no Dock icon at launch) and the accessory activation policy, switched to regular (Dock icon, ⌘-Tab) while one of the five Agent windows (Settings, password prompt, code dialog, trust, uninstall) is open and Show in Dock is on (task 046, `ocui_core::dock`); `` |
| 2 `app.md:89` | `a LaunchServices reopen of the running app (double-click, open -a) opens its popover through a kAEReopenApplication handler);` | `a LaunchServices reopen of the running app (double-click, open -a, the Dock) opens its popover, or the Settings window while the Dock icon shows (task 046), through a kAEReopenApplication handler; the Dock menu (Open OpenConnect UI, Quit OpenConnect UI) and a kAEQuitApplication handler (platform/dock.rs, ADR 0018) send Quit through the popover's Quit path except for a logout, restart or shutdown);` |
| 3 `app.md:34` (layout, platform list) | `reopen.rs: the kAEReopenApplication handler, ADR 0016, task 037),` | `reopen.rs: the kAEReopenApplication handler, ADR 0016, task 037; dock.rs: the Dock menu, the last-window answer and the kAEQuitApplication handler, ADR 0018, task 046),` |
| 4 `app.md:33` (core list) | `… and the Helper's self-removal decision, record and fixed paths (self_removal, task 029.01)` | `… and the Helper's self-removal decision, record and fixed paths (self_removal, task 029.01) and the Dock presence rule (dock, task 046)` |
| 5 `README.md:67` | `# the menu-bar app: a tray item with "Quit" (no Dock icon)` | `# the menu-bar app: a tray item with "Quit" (a Dock icon only while a window is open)` |
| 6 `crates/agent/src/platform/macos.rs:182-187` | `… The Agent shows no menu bar (accessory app), so this menu is shown nowhere.` | `… While no Agent window is open the Agent is an accessory app; while one is, it is regular (task 046) and its menu bar shows the app name with no menu.` |
| 7 `crates/agent/src/platform/reopen.rs:7-8` | ``method calls [`crate::ui::tray::reopen_forwarded`], which sends `UiMsg::Activate(Menu)` and returns.`` | ``method calls [`crate::ui::tray::reopen_forwarded`], which sends `UiMsg::Reopen` and returns (the tray turns it into `Activate(Menu)`, or `Activate(Settings)` while the Dock icon shows; task 046).`` |
| 8 `crates/agent/src/ui/tray.rs:576` | ``The reopen handler's body (task 037): sends one `UiMsg::Activate(Menu)` to `sink` and`` | ``The reopen handler's body (task 037, task 046): sends one `UiMsg::Reopen` to `sink` and`` |
| 9 `crates/agent/src/runtime/mod.rs:173-174` | ``(task 037; sent by `control::serve`, the reopen handler and, with `--settings`, by `ui::tray::run` at start).`` | ``(task 037; sent by `control::serve`, the Dock menu's `Open` (task 046), the tray for a `Reopen` and, with `--settings`, by `ui::tray::run` at start).`` |
| 10 `docs/01-technical-specs/01-architecture/decisions/0016-unsafe-for-the-reopen-apple-event.md:16` | `- A reopen of the running app opens its menu.` | `- A reopen of the running app opens its menu (task 046: the handler sends UiMsg::Reopen; the Settings window while the Dock icon shows, ADR 0018).` |
| 11 `crates/core/src/settings/mod.rs:1-12` | ``(`schema_version = 3`, the five keys after it; v1 and v2 files are migrated in memory)`` | ``(`schema_version = 4`, the six keys after it, `show_in_dock` included (task 046); v1, v2 and v3 files are migrated in memory)`` |
| 12 `crates/core/src/settings/codec.rs:1-24` | `` `schema_version` (integer 1, 2 or 3) … either is read as version 3 … `schema_version = 3` `` | `` `schema_version` (integer 1 to 4), … `show_in_dock` (bool, task 046); a version 3 file only the first six (`V3_KEYS`); each is read as version 4 with `show_in_dock = true` … `schema_version = 4`, …, `show_in_dock` (always) `` |
| 13 `crates/agent/src/app_settings.rs:18-21` | `` `disconnect_on_trusted` and `hotkey_set` (never a Wi-Fi name) `` | `` `disconnect_on_trusted`, `hotkey_set` and `show_in_dock` (never a Wi-Fi name) `` |
| 14 `crates/agent/src/runtime/settings_worker.rs:51-57` | ``Task 024: `SetHotkey` saves the …`` | append ``Task 046: `SetShowInDock` saves the flag.`` |
| 15 task doc §4c Accessibility (orchestrator) | `the switch has role switch + state` | `the switch is the window's Toggle: an AccessKit check box labelled with its text, toggled state = on (like the General section's other toggles)` |
| 16 task doc §2 first bullet (orchestrator) | `Regular (Dock icon, app menu, ⌘-Tab)` | `Regular (Dock icon, ⌘-Tab; the menu bar shows the app name without menu items, Known limit 2)` |
| 17 task doc §4c Stored data (orchestrator) | `migration none needed` | `schema_version 4; v1–v3 files read as v4 with show_in_dock = true, in memory, written as v4 at the next save` |
| 18 `crates/agent/src/ui/settings_view.rs:31-47` (module docs) | `` `Connect on launch` toggle, its … note and its inline error (task 022) `` / the toggles list | add `` the `Show in Dock while a window is open` toggle, its inline error and the note `Closing this window keeps OpenConnect UI running in the menu bar.` (task 046) `` and add it to the Toggle closed list |
| 19 `crates/core/src/settings_model/mod.rs:11-12` (filter table) | `` `SetConnectOnLaunch(_)`, `` | `` `SetConnectOnLaunch(_)`, `SetShowInDock(_)`, `` (both rows) |
| 20 `crates/agent/src/lib.rs:20-23`, `crates/agent/src/platform/mod.rs:1-3` | ``except `login_item`, `power`, `ifstats` (ADR 0009), `wifi` (ADR 0010), `reopen` (ADR 0016) and `xpc` (ADR 0012)`` | add `` `dock` (ADR 0018) `` to both lists; `compile_error!` list adds `MacDockPresence, install_dock` |
| 21 new `docs/01-technical-specs/01-architecture/decisions/0018-unsafe-for-the-dock-menu-and-quit-event.md` | — | 1–3 sentence ADR: `platform/dock.rs` adds `applicationDockMenu:` and `applicationShouldTerminateAfterLastWindowClosed:` to winit's delegate class with `class_addMethod` and handles `'aevt'/'quit'`; rejected: replacing the delegate (winit downcasts it), a winit fork; revisit when winit exposes a Dock menu |
| 22 register NFR-ARCH-001 `agent (user, menu bar, no Dock icon)` (orchestrator; I don't edit the register) | `no Dock icon` | `no Dock icon unless a window is open (FR-MENU-003)` |

## Step-by-Step Instructions

1. `crates/core/src/dock/mod.rs` (+ `tests.rs`), `pub mod dock;` in `crates/core/src/lib.rs`: types of _Architecture_; T1–T11 first (red), then code.
2. `crates/core/src/settings/{mod.rs,codec.rs,codec_tests.rs}`: `show_in_dock` field, manual `Default`, builder, `SettingsKey::ShowInDock`, `SETTINGS_KEYS` [7], `V3_KEYS`, `SCHEMA_VERSION = 4`, decode (`v4_key`, v3 branch), encode line after `disconnect_on_trusted`; T12–T16; update existing exact-text tests to v4.
3. `crates/core/src/settings_model/launch.rs`: `AppJob::SetShowInDock` (+ `seq()`); `settings_model/dock.rs` (+ `dock_tests.rs`) `DockSection`; `mod.rs`: `SettingsMsg::SetShowInDock`, filter arms (6 sites with `SetConnectOnLaunch`), `SettingsView.dock`, snapshot fan-out, `SettingsEffect::FocusWindow`, `reveal` counter, tab to `Profiles` in `on_saved` and `Duplicated`; T20–T26.
4. `crates/agent/src/runtime/settings_worker.rs`: `SetShowInDock` arm; `crates/agent/src/app_settings.rs` log field; T17–T19 in `tests/app_settings_worker.rs`.
5. `crates/agent/src/ui/controller.rs`: `show_in_dock()`, `FocusWindow` → `WindowWish::Show`; T30, T31, T33 (`tests/settings_flow.rs`), T32, T39, T40 (`tests/menu_flow.rs`).
6. `crates/agent/src/ui/settings_view.rs`: General toggle + note, `reveal_due`, `scroll_to_me(Some(Align::Center))` on the due row; T27–T29.
7. `crates/agent/src/keys.rs`: `WindowCommand`, `window_command`; T36.
8. `crates/agent/src/platform/macos.rs`: `MacDockPresence` (+ `impl DockPresence`), T38; `platform/dock.rs` (allow unsafe, each `unsafe` one call with a SAFETY comment): `install(mtm, Arc<dyn UiSink>) -> DockGuard`; `Cargo.toml` objc2-app-kit features `NSMenu`, `NSMenuItem` and `NSRunningApplication` (`setActivationPolicy` and `NSApplicationActivationPolicy` are behind it), objc2-foundation `NSAppleEventDescriptor`; exports in `platform/mod.rs`.
9. `crates/agent/src/runtime/mod.rs`: `UiMsg::Reopen`; `crates/agent/src/ui/tray.rs`: `reopen_forwarded` → `Reopen`, `reopen_msg`, `dock_menu_msg`, `quit_event_action`, `settings_key_route`; `TrayApp.dock` and `dock_guard` built in `resumed`; `user_event` maps `Reopen`; `about_to_wait` syncs (only while `self.controller.is_some()`); key handling in the five window arms; T34–T37.
10. Docs: Doc fixes rows 1–14, 18–21.
11. Self-review, claims scan, class sweep; `make test` writing run; round log.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G4 each have invariant, threat line, closed allow-list and the refusing default with a test-defined construct (G1 `zzzz`, G2 ⌘E / Escape, G3 v3 file with the new key, G4 logged refusal). |
| 2 Kinds | pass | Closed lists: `DockWindow` (5; popover unlisted → not counted, T9), `Policy` (2), `DockMenuItem` (2), `QuitKind` (System = 4 codes, everything else User), `WindowCommand` (2, else None), `SettingsKey` (7). Kinds the task names (Settings, prompts) are listed; the trust and uninstall windows from `grep -n "_window: Option" crates/agent/src/ui/tray.rs` (5 fields) are listed too. |
| 3 Locks | N/A | No lock; all dock state lives on the main thread (`TrayApp`). |
| 4 Tests | pass | Every AC (1–6), §13 line (8), §8 case (4), §9b item (5) has a row above; AppKit-only lines are human QA rows Q1–Q4 with their logic tests. |
| 5 Known limits | pass | 10 limits listed; each uncovered window kind (modal alerts), selector conflict and unreproduced cause is there; task doc §8 updates asked through Doc fixes rows 15–17 (orchestrator owns the doc). |
| 6 Siblings | pass | `git grep -n "ActivationPolicy\|setActivationPolicy"` → only `platform/macos.rs:190`; `grep -n "_window = \|_window: Option"` in tray.rs → the five fields + popover; `git grep -n "UiMsg::Activate"` → control.rs, tray.rs (reopen, `--settings`, self-test); `git grep -n "with_disconnect_on_trusted\|without_default\|with_hotkey"` → worker and codec only. Each is a Siblings row. |
| 7 Doc fixes | pass | Searches: `git grep -n -i -E "no dock\|dock icon\|accessory\|LSUIElement\|kAEReopen\|opens its popover"`, `git grep -n -E "schema_version = 3\|version 3\|as v3"`, `grep -n "SetConnectOnLaunch" settings_model/mod.rs`, `grep -n "allows unsafe\|except .login_item" crates/agent/src`. Hits → rows 1–22; the interface spec v1:29-30 "No Dock icon" is superseded by its own A6 change row (no edit). |
| 8 Outbound order | N/A | No outbound call or job. |
| 9 Stale text | pass | No open decision except the explicit ruling asks (rows 15–17, Known limit 10); no other round numbers; Rust idioms only; no contract (project has none). |
