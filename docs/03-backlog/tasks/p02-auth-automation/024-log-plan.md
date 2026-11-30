# 024 — development plan

Task: [Desktop] Global hotkey to toggle the Default Profile · branch
`task/024-global-hotkey-to-toggle-the-default-profile` · run: quick · not security_sensitive ·
plan review: yes. The diff adds no `unsafe` (the new `platform/hotkey.rs` forbids it).

Merged base: origin/dev bfc9f99 (008–023, 025–028, 032, 033). The hotkey plugs into 022's
`settings.toml` and Default Profile, 021's General section, 009's menu click path
(`UiModel::on_click`), 010's `Cancel reconnect` and 020's `Cancel sign-in`.

## Decisions for plan review

| #   | Question                                                                                                                  | Built                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --- | ------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | Which keys are "one non-modifier key"?                                                                                    | A closed list of 77 keys, `ocui_core::hotkey::Key` (W3C code names): `KeyA`–`KeyZ`, `Digit0`–`Digit9`, `F1`–`F20`, `Minus`, `Equal`, `BracketLeft`, `BracketRight`, `Backslash`, `Semicolon`, `Quote`, `Comma`, `Period`, `Slash`, `Backquote`, `Space`, `ArrowUp`, `ArrowDown`, `ArrowLeft`, `ArrowRight`, `Home`, `End`, `PageUp`, `PageDown`, `Delete`. Every other key (Tab, Enter, Backspace, keypad, media and volume keys, F21+, `IntlBackslash`, …) is refused with `This key can't be used in a shortcut`. Media keys are left out by construction: `global-hotkey` registers them through a `CGEventTap`, which needs the Accessibility permission (§2: "no Accessibility permission"). Doc fix DF1.                                                                                                                                                                                                                                                       |
| D2  | ⌘Q-like combinations (§11 QA: "Set ⌘Q-like combos → refused"; §2's shape rule accepts ⌘Q).                                | **Ruled in plan review r1: (a) and (b) accepted.** (a) A closed reserved list in `ocui_core::hotkey::RESERVED`, refused with `Used by macOS — choose another`: `cmd+KeyQ`, `cmd+KeyW`, `cmd+KeyH`, `alt+cmd+KeyH`, `cmd+KeyM`, `cmd+KeyA`, `cmd+KeyC`, `cmd+KeyV`, `cmd+KeyX`, `cmd+KeyZ`, `shift+cmd+KeyZ`, `cmd+Space`, `ctrl+Space`. Carbon `RegisterEventHotKey` accepts all of these, and an exclusive registration would take them from every app. (b) The Agent's event loop is built with winit's `with_default_menu(false)`. winit's default app menu has the key equivalents ⌘Q (`terminate:`), ⌘H and ⌥⌘H. AppKit runs them before the Settings window sees the key, so pressing ⌘Q while recording would quit the Agent without the Quit question. The Agent is an accessory app with no visible menu bar, so this menu shows nowhere. Without it, ⌘Q, ⌘H and ⌥⌘H do nothing in the Settings window; Quit stays in the tray menu. Doc fixes DF2 and DF3. |
| D3  | How does the recorder see a combination that is already registered (our own) or that egui would eat (⌘C → `Event::Copy`)? | While recording, the tray reads the Settings window's `WindowEvent::KeyboardInput` itself (physical key plus the modifiers tracked from `ModifiersChanged`) and does not pass it to egui. `crate::keys::record_input` turns it into a `RecordInput`. While recording, the controller unregisters the hotkey (wanted registration = none), so Carbon does not take the stored combination. A hotkey event already queued when recording starts is fed to the recorder as the stored shortcut (§8: "recorded, not executed").                                                                                                                                                                                                                                                                                                                                                                                                                               |
| D4  | When is "the registration call rejects" checked?                                                                          | When a shape passes, the recorder sends `SettingsEffect::TryHotkey(s)`. The controller runs `Hotkeys::probe(s)` on the main thread: it registers `s` and unregisters it at once, two Carbon calls with no I/O. `Err` → `Shortcut unavailable — choose another`, and recording goes on. `Ok` → `AppJob::SetHotkey(Some(s))`, then recording ends. The real registration follows the saved snapshot (D5).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| D5  | Who registers?                                                                                                            | One reconciler, `Controller::sync_hotkey`, runs at the end of every `Controller::handle`. The wanted registration is none while the Settings recorder is recording; otherwise it is `app.settings.hotkey()`. When the wanted value differs from the last one attempted, the controller unregisters the current registration, then registers the wanted one. A failure sets the status `Unavailable(s)`, logs `hotkey_register_failed`, and is not retried until the wanted value changes again: another snapshot, or recording starting or ending. The first `handle` call is the first `Tick` after the loop starts, so this is the registration at launch (Carbon needs the running main-thread event target). `Controller::shutdown` unregisters.                                                                                                                                                                                                                 |
| D6  | Toggle rule kinds (§2) and the closed order                                                                               | `ocui_core::hotkey::toggle` checks these rows in order, first match wins: 1 no resolved Default Profile → `NoDefault`; 2 a sign-in runs → `CancelSignIn`; 3 policy `Waiting`, `Offline` or `Attempting` of `p` → `CancelReconnect(p)`. `Offline` is included because the menu's `Cancel reconnect` item covers it (009/014). 4 link `Starting` or `Down` → `Nothing(HelperUnavailable)`; 5 Tunnel `Connecting`, `AwaitingOtp` or `Connected` of `a` → `Disconnect(a)` (any Profile, so a press always ends the running Tunnel); 6 `Disconnecting` → `Nothing(Disconnecting)`; 7 `Idle`, `Exited` or `Suspended` → `Connect(default)`. Policy `Suspended`, `GaveUp` or none → rows 4–7 decide, which is what a click on the Default Profile's item does. Inputs come from exhaustive matches over `TunnelState` and `ReconnectView` with no `_` arm, so a new variant fails to compile.                                                                               |
| D7  | How is each action run?                                                                                                   | `UiModel::on_hotkey(now)` maps the action to the menu click that the menu itself would get. `Connect(d)` → `on_click(Profile(d))`; `Disconnect(a)` → `on_click(Profile(a))` when `a` is listed, else `on_click(Disconnect)`; `CancelReconnect(p)` → `on_click(Profile(p))`, the `Cancel reconnect` item; `CancelSignIn` → `on_click(CancelSignIn)`. So the 009 user-attempt rules, the trust route (013), SSO (020), the cookie keeper and the driver's `User` step run unchanged. A disabled item gives no effect, logged `hotkey_skipped` with `reason` = `frozen_by()`'s kind, or `item_disabled`. 023 allows manual connects on a Trusted network, and this is the same path.                                                                                                                                                                                                                                                                                    |
| D8  | Debounce                                                                                                                  | `ocui_core::hotkey::Debounce`: a press is accepted when it comes 500 ms or more after the last accepted press. A refused press is dropped (logged `hotkey_debounced`, debug level) and does not move the window. It runs before the rule and before the recording check. Only `Pressed` events reach it; the platform drops `Released`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| D9  | "menu status note for 5 s"                                                                                                | A new disabled item `MenuId::HotkeyNote` (`hotkey_note`) with the label `No default Profile`, drawn after the status, traffic and save-note items while `now < shown_at + 5 s`. `next_deadline` includes that instant, so the menu is rebuilt without it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| D10 | Menu key-equivalent hint                                                                                                  | `View.hint: Option<(MenuId, Shortcut)>` = `(Profile(default), s)` while the Default Profile is listed and a shortcut is stored. The tray adds a muda `Accelerator` to that item only. `same_structure` compares `hint`. muda key equivalents work only while the menu is open, and the registered Carbon hotkey takes the combination before the menu does: Known limit 4.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| D11 | ADR                                                                                                                       | app.md asks for an ADR for each new library: ADR 0011, "`global-hotkey` (Carbon `RegisterEventHotKey`) for the toggle shortcut", 3 sentences. Rejected: `NSEvent` global monitors and `CGEventTap`, which need the Accessibility or Input Monitoring permission.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |

## Architecture & Design

### Core (`crates/core`, OS-neutral, `forbid(unsafe_code)`)

- `hotkey/mod.rs` — `Key` (closed, D1; `ALL: [Key; 77]`, `as_str()` W3C name, `words()`,
  `glyph()`); `Modifiers { ctrl, alt, shift, cmd }` (plain bools); `Shortcut` (private fields;
  only `Shortcut::new(mods, key) -> Result<_, ShapeError>` and `Shortcut::parse(&str)`):
  invariant ≥ 1 of ctrl/alt/cmd, not in `RESERVED`. `Display` = canonical
  `[ctrl+][alt+][shift+][cmd+]<Key>` (order ⌃⌥⇧⌘, macOS's). `words()` → `Control Option Shift
Command V` (only the set ones), `symbols()` → `⌃⌥⇧⌘V`. `ShapeError` (closed): `NoModifier`,
  `OnlyShift`, `Reserved`. `ParseError` (closed): `TooLong` (> 64 bytes), `UnknownKey`,
  `UnknownModifier`, `NotCanonical` (order or duplicate), `Shape(ShapeError)`. Neither holds input text.
  `RecordInput` (closed): `Combo { mods, key }`, `Unsupported`, `Escape`. `record(input) ->
Recorded` (closed): `Accept(Shortcut)`, `Refuse(Refusal)`, `Cancel`; `Refusal` = `NoModifier`,
  `OnlyShift`, `Reserved`, `UnsupportedKey`, `Unavailable`; `Refusal::text()`.
- `hotkey/rule.rs` — `TunnelPhase` (closed: `Unknown`, `Idle`, `Active(ProfileId)`,
  `Disconnecting`) with `TunnelPhase::of(&Link)`, an exhaustive match over `TunnelState`;
  `PolicyPhase` (closed: `Quiet`, `Pending(ProfileId)`) with `of(Option<ReconnectView>)`,
  exhaustive; `ToggleInput { default: Option<ProfileId>, tunnel, policy, signing_in: bool }`;
  `ToggleAction` (closed: `NoDefault`, `CancelSignIn`, `CancelReconnect(p)`, `Disconnect(a)`,
  `Connect(d)`, `Nothing(NothingReason)`); `NothingReason` = `HelperUnavailable`,
  `Disconnecting`; `toggle(ToggleInput) -> ToggleAction` (D6); `tag()` for logs.
- `hotkey/debounce.rs` — `Debounce { last: Option<Instant> }`, `DEBOUNCE = 500 ms`,
  `accept(now) -> bool` (D8).
- `hotkey/port.rs` — `trait Hotkeys` (main thread, not `Send`): `register(&mut self, Shortcut)
-> Result<(), HotkeyError>` (replaces any current one), `unregister(&mut self)`,
  `probe(&mut self, Shortcut) -> Result<(), HotkeyError>`. `HotkeyError` (closed):
  `Unavailable`, `ManagerFailed`. `HotkeyStatus` (closed): `None`, `Registered(Shortcut)`,
  `Unavailable(Shortcut)`.
- `settings` — `AppSettings.hotkey: Option<Shortcut>`, `hotkey()`, `with_hotkey(Option<_>)`;
  the existing builders keep it through `..self`. `SCHEMA_VERSION = 3`; `SettingsKey::ToggleHotkey`
  (`toggle_hotkey`); `SETTINGS_KEYS` has 6 keys; new `V2_KEYS` (the current 5). Codec: v1 ⊆
  `V1_KEYS`, v2 ⊆ `V2_KEYS`, v3 ⊆ `SETTINGS_KEYS`, and anything else → `UnknownKey`. A wrong type
  → `WrongType`; a refused string → `InvalidHotkey(ParseError)`. Version 1 and 2 files are read
  as v3 with no shortcut and written as v3 at the next save. `encode` writes `toggle_hotkey` only
  when it is set.
- `settings_model/launch.rs` — `AppJob::SetHotkey { seq, shortcut: Option<Shortcut> }`.
- `settings_model/hotkey.rs` — `HotkeySection`, which holds the snapshot, `recording`, the last
  tried shortcut, its own `in_flight: Option<AppSeq>`, the refusal and the `HotkeyStatus`.
  `HotkeyMsg` (closed): `Record`, `Key(RecordInput)`, `Tried(Shortcut, Result<(),
HotkeyError>)`, `Clear`, `Status(HotkeyStatus)`. `HotkeyView { label: "Toggle VPN shortcut",
field: String, accessible_value: String, recording, record_enabled, clear_enabled, message:
Option<String> }`. Record and Clear are enabled only with a writable snapshot and no own job
  in flight; Clear also needs a stored shortcut. `field`: recording → `Type shortcut…`, stored →
  `symbols()`, none → `Click to record`. `accessible_value`: `words()` or `None`. The status
  message `Shortcut unavailable — choose another` shows while the status is `Unavailable(s)` and
  `s` is the stored shortcut.
- `settings_model/mod.rs` — `SettingsMsg::Hotkey(HotkeyMsg)`, `SettingsEffect::TryHotkey(Shortcut)`,
  `SettingsState::hotkey_recording()`. Filter rows: `Hotkey(_)` passes busy and read-only (it
  touches no Profile). While a prompt, the import sheet or the History confirm is open, only
  `Hotkey(Status(_))` passes. `ends_recording(&msg)` is an exhaustive match: every message
  except `Hotkey(Key | Tried | Status)`, `Worker`, `Active`, `App`, `LoginItemDone`, `Location`,
  `CurrentSsid` and `History(Done)` cancels a running recording first.
- `ui_model` — `MenuId::HotkeyNote` (`hotkey_note`). `UiModel.hotkey: Option<Shortcut>` with
  `set_hotkey`. `hotkey_note: Option<Instant>` (shown until). `on_hotkey(now) -> Vec<Effect>`:
  builds `ToggleInput` from its own state (default resolved against `profiles`, `link`,
  `reconnect`, `signing_in`), then runs D7. `View.hint` (D10); `next_deadline` includes the
  note's end.

### Agent (`crates/agent`)

- `keys.rs` (OS-neutral, `forbid(unsafe_code)`) — `code_of(Key) -> Code` (keyboard-types
  `Code` re-exported by muda), an exhaustive match; `accelerator_of(Shortcut) -> Accelerator`
  (cmd → `META`); `winit_code(Key) -> winit::keyboard::KeyCode`, exhaustive;
  `record_input(PhysicalKey, ModifiersState) -> Option<RecordInput>`. Modifier keys (closed:
  Shift/Control/Alt/Super left and right, `Meta`, `CapsLock`, `Fn`, `FnLock`) → `None`, keep
  waiting. `Escape` → `Escape`. A code with `Key::ALL.find(winit_code(k) == code)` → `Combo`.
  `_` → `Unsupported`: the default branch refuses.
- `platform/hotkey.rs` (macOS, `#[forbid(unsafe_code)]`) — `MacHotkeys { mtm, manager:
Option<GlobalHotKeyManager>, current: Option<HotKey> }` implements `Hotkeys`. The manager is
  created at the first call, on the main thread. Errors: `AlreadyRegistered` and
  `FailedToRegister` → `Unavailable`; a manager that fails to start → `ManagerFailed`; any other
  variant of the crate's `#[non_exhaustive]` error → `Unavailable` (refuses). `install_handler(f:
impl Fn() + Send + Sync)` calls `GlobalHotKeyEvent::set_event_handler`; it calls `f` only when
  `is_press(state)`.
- `ui/controller.rs` — `ControllerDeps.hotkeys: Box<dyn Hotkeys>`. New fields: `hotkey_attempted:
Option<Option<Shortcut>>`, `hotkey_status`, `debounce`. `UiMsg::HotkeyPressed` → while the
  recorder records, `Hotkey(Key(Combo(stored)))` goes to Settings; else `debounce.accept(now)` →
  `model.on_hotkey(now)` → `run`. `SettingsEffect::TryHotkey(s)` → `hotkeys.probe(s)` → `Tried`.
  `sync_hotkey()` (D5) runs at the end of `handle`, and sends `Hotkey(Status(_))` to an open
  window on each change and when the window opens. `on_app_settings` and `new` call
  `model.set_hotkey`. `shutdown` → `hotkeys.unregister()`.
- `ui/tray.rs` — installs the hotkey handler next to the `MenuEvent` handler: the closure sends
  `UserEvent::Ui(UiMsg::HotkeyPressed)` through the proxy and does nothing else. It tracks
  `ModifiersChanged` per Settings window. On `KeyboardInput` (pressed, not repeat) while
  `controller.hotkey_recording()`: `keys::record_input` → `UiMsg::Settings(Hotkey(Key(_)))`, and
  the event is not passed to egui. `build_menu` adds `keys::accelerator_of` to `view.hint`'s
  item.
- `ui/settings_view.rs` — in the General section, after `Connect on launch`: label `Toggle VPN
shortcut`; a button showing `field`, `labelled_by` the label, with the AccessKit value =
  `accessible_value`; `Clear`; the message line. `Record` on click.
- `platform/macos.rs::event_loop` — `.with_default_menu(false)` (D2b).
- `runtime/settings_worker.rs` — `AppJob::SetHotkey` saves `sanitized(profiles).with_hotkey(s)`;
  read-only → `ReadOnly`.
- `app_settings::log_outcome` — adds `hotkey_set` (bool).

### Threads

| piece                                                                   | thread                                                                         |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| Carbon hotkey callback → `install_handler` closure → `proxy.send_event` | main (Carbon's application event target); the closure only sends, never blocks |
| `MacHotkeys` register / unregister / probe                              | main (from `Controller::handle`; the manager is created on the main thread)    |
| toggle rule, debounce, recorder model                                   | main, pure                                                                     |
| `SetHotkey` save                                                        | `settings-worker` (existing queue)                                             |
| connect / disconnect / cancel                                           | unchanged (009/010/020 tasks on the runtime)                                   |

### IPC

None new: the hotkey uses the existing `Connect` / `Disconnect` frames through 009's tasks.

### Texts (closed)

`Toggle VPN shortcut`, `Click to record`, `Type shortcut…`, `Clear`, `No default Profile`,
`Add ⌘, ⌥ or ⌃ to the shortcut` (NoModifier), `⇧ alone is not enough — add ⌘, ⌥ or ⌃`
(OnlyShift), `This key can't be used in a shortcut` (UnsupportedKey), `Used by macOS — choose
another` (Reserved), `Shortcut unavailable — choose another` (Unavailable, and a failed
registration).

## Guards

| guard                               | mechanism                                                                     | invariant                                                                  | threat line                                                                                                                                                                                                                   | closed allow-list                                                        | default branch / test                                                                                          |
| ----------------------------------- | ----------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| G1 `Shortcut`                       | by construction: private fields; `new` / `parse` only                         | every `Shortcut` has ≥ 1 of ⌃⌥⌘, a key in `Key::ALL`, is not in `RESERVED` | a shortcut with no real modifier (it would take a plain key from every app), a media key (it needs Accessibility), a reserved app shortcut. Not covered: combinations other apps use without registering them (Known limit 2) | `Key::ALL` × modifier sets with ⌃, ⌥ or ⌘, minus `RESERVED`              | `Err` for everything else; T1/T2 tables, with a string made in the test (`"ctrl+KeyÉ"`, `"ctrl+Fn"`)           |
| G2 `Shortcut::parse` canonical only | the parser walks `+` tokens against two closed lists                          | `parse(s)` is `Ok` only when `s == parse(s)?.to_string()`                  | a hand-edited `settings.toml` with an odd form, which would register a different key than the one shown                                                                                                                       | canonical strings ≤ 64 bytes                                             | `NotCanonical` / `UnknownKey` / `UnknownModifier` / `TooLong`; T3 plus a proptest over random strings          |
| G3 codec keys per version           | parsed `DeTable` walk (022/023)                                               | v1 ⊆ 3 keys, v2 ⊆ 5, v3 ⊆ 6                                                | a v3-only key in an older file                                                                                                                                                                                                | `V1_KEYS`, `V2_KEYS`, `SETTINGS_KEYS`                                    | `UnknownKey`; T5 with a key named in the test                                                                  |
| G4 `record_input`                   | exhaustive `winit_code` table + `_ => Unsupported`                            | only `Key::ALL` codes become `Combo`                                       | a key outside D1 reaching `Shortcut::new`                                                                                                                                                                                     | `Key::ALL` via `winit_code`; Escape; the modifier list                   | `_ => Unsupported` (line in `keys.rs`); T8 with `Enter`, `NumpadAdd`, `MediaPlayPause`, `F21`, `IntlBackslash` |
| G5 platform error map               | exhaustive over known variants; `_ => Unavailable`                            | only `Ok(())` counts as registered                                         | a new crate error read as success                                                                                                                                                                                             | `Ok(())`                                                                 | `_ => Unavailable`; read by review (platform is outside coverage, Known limit 3)                               |
| G6 hotkey effects                   | `on_hotkey` returns only what `on_click` returns for the four `MenuId`s in D7 | the hotkey can do nothing the menu could not do at that moment             | a press connecting while the items are frozen (pending click, prompt, trust flow, Quit wait)                                                                                                                                  | `on_click(Profile(_))`, `on_click(Disconnect)`, `on_click(CancelSignIn)` | a disabled item → `[]`; T11 rows for each `frozen_by` kind                                                     |

## Test Table

| source                                            | test                                                                                     | red → green assertion                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | status                                                                                |
| ------------------------------------------------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------- |
| T1 AC1, §13-1 accept/refuse                       | `hotkey::tests::record_table`                                                            | `Combo{ctrl,alt,cmd,KeyV}` → `Accept`, `to_string()=="ctrl+alt+cmd+KeyV"`. Single `cmd`, `alt` or `ctrl` + `KeyK` → Accept. `shift+cmd+KeyK` → Accept. No modifier → `Refuse(NoModifier)`. `shift` only → `Refuse(OnlyShift)`. `Unsupported` (with any mods) → `Refuse(UnsupportedKey)`. `Escape` → `Cancel`. Each `RESERVED` entry → `Refuse(Reserved)` (D2a). `Refusal::text()` equals the closed texts                                                                                                                                                                                                                | planned                                                                               |
| T2 §13-1 every key                                | `hotkey::tests::every_key_and_mod_set`                                                   | for each of the 77 keys × 16 modifier sets: `Shortcut::new` is `Ok` exactly when ctrl ∨ alt ∨ cmd and not reserved; `parse(to_string()) == Ok(same)`; `words()` / `symbols()` non-empty                                                                                                                                                                                                                                                                                                                                                                                                                                  | planned                                                                               |
| T3 §13-1 round trip (string)                      | `hotkey::tests::parse_table` + `proptest_parse_is_canonical`                             | `""`, `KeyV`, `shift+KeyV` (OnlyShift), `cmd+ctrl+KeyV` (NotCanonical), `ctrl+ctrl+KeyV` (NotCanonical), `ctrl+keyv` (UnknownKey), `ctrl+Enter` (UnknownKey), `ctrl+MediaPlayPause` (UnknownKey), `hyper+KeyV` (UnknownModifier), `ctrl+KeyV+` / `+KeyV`, a 65-byte string (TooLong), 64-byte limit row; proptest: any `String` → `Err`, or `Ok(s)` with `s.to_string()` == the input                                                                                                                                                                                                                                    | planned                                                                               |
| T4 §13-1 v2 → v3 migration                        | `settings::codec_tests::v2_migrates_to_v3`                                               | v2 text (5 keys) → settings with `hotkey()==None`, others kept; `encode` starts `schema_version = 3` and has no `toggle_hotkey` line; v1 → v3 likewise                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | planned                                                                               |
| T5 G3, §9b 022/023 rows                           | `settings::codec_tests::version_key_sets`                                                | v1 + `toggle_hotkey` → `UnknownKey{toggle_hotkey}`; v2 + `toggle_hotkey` → same; v3 + `extra` → UnknownKey; `schema_version = 4` → Unsupported (the old `= 3 → Unsupported` row becomes `= 4`); `toggle_hotkey = 1` → `WrongType{ToggleHotkey}`; `toggle_hotkey = "shift+KeyV"` → `InvalidHotkey(Shape(OnlyShift))`; error `Display` holds no value from the file                                                                                                                                                                                                                                                        | planned                                                                               |
| T6 §13-1 file round trip                          | `settings::codec_tests::hotkey_round_trip`                                               | `decode(encode(s))==s` for `s` with every `Key` (one modifier set each) plus all 14 valid modifier sets; the line is `toggle_hotkey = "ctrl+alt+cmd+KeyV"`                                                                                                                                                                                                                                                                                                                                                                                                                                                               | planned                                                                               |
| T7 §9b 022/023 builders keep it                   | `settings::tests::builders_keep_hotkey` + `settings_worker` `every_app_job_keeps_hotkey` | `with_default`, `with_connect_on_launch`, `without_default`, `with_trusted`, `with_disconnect_on_trusted` keep `hotkey()`; each `AppJob` kind (SetDefault, SetConnectOnLaunch, AddTrusted, RemoveTrusted, SetDisconnectOnTrusted) and the after-job default clean-up keep the stored shortcut in the saved file                                                                                                                                                                                                                                                                                                          | planned                                                                               |
| T8 G4                                             | `keys::tests::record_input_table`                                                        | for each `Key`: `format!("{:?}", winit_code(k)) == k.as_str()` and `record_input(Code(winit_code(k)), mods)` → `Combo{mods,k}`; `Escape` → `Escape`; each modifier key → `None`; `Enter`, `Tab`, `NumpadAdd`, `MediaPlayPause`, `F21`, `IntlBackslash`, `PhysicalKey::Unidentified` → `Unsupported`; ModifiersState `SUPER` → `cmd`, `ALT` → `alt`, `CONTROL` → `ctrl`, `SHIFT` → `shift`                                                                                                                                                                                                                                | planned                                                                               |
| T9 D10                                            | `keys::tests::code_and_accelerator`                                                      | for each `Key`: `code_of(k).to_string() == k.as_str()`; `accelerator_of(ctrl+alt+cmd+KeyV)` == `Accelerator::new(CONTROL                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | ALT                                                                                   | META, Code::KeyV)` | planned |
| T10 AC3, §13-3 rule table                         | `hotkey::rule_tests::toggle_table`                                                       | 9 link inputs (`Starting`, `Down`, `Idle`, `Exited`, `Suspended`, `Connecting(p)`, `AwaitingOtp(p)`, `Connected(p)`, `Disconnecting`) × 6 policy views (none, `Waiting`, `Offline`, `Attempting`, `Suspended`, `GaveUp`): 54 literal expected rows with default set and no sign-in; plus for all 54: default `None` → `NoDefault`; sign-in running (default set) → `CancelSignIn`                                                                                                                                                                                                                                        | planned                                                                               |
| T11 AC3 via the menu path, G6                     | `ui_model::hotkey_tests::on_hotkey_effects`                                              | Idle + default `d` → `[Connect(d, click)]` and `pending()==Connect(d)`; Connected `a≠d` → `[Disconnect(a, _)]`; Connected unknown id → `Disconnect` via `MenuId::Disconnect`; Waiting `p` → `[CancelReconnect(p)]`; signing in → `[CancelSignIn(click)]`; Disconnecting / Down / Starting → `[]`; each `frozen_by` kind (ClickPending, PromptOpen, TrustBusy, QuitWaiting) with Idle → `[]`                                                                                                                                                                                                                              | planned                                                                               |
| T12 AC5, §8-1 no default / deleted                | `ui_model::hotkey_tests::no_default_note`                                                | default `None` → `[]`, view has `hotkey_note` `No default Profile` (disabled) at `t`, `t+4.999 s`; absent at `t+5 s`; `next_deadline(t)` ≤ `t+5 s`; default id not listed (deleted) → same; Idle Tunnel → no Connect                                                                                                                                                                                                                                                                                                                                                                                                     | planned                                                                               |
| T13 AC4, §13-4 debounce                           | `hotkey::tests::debounce` + proptest                                                     | `[0,100,200]` ms → `[t,f,f]`; `[0,499,500]` → `[t,f,t]`; `[0,450,950]` → `[t,f,t]`; `[0,300,600,900]` → `[t,f,t,f]`; proptest: sorted press times → accepted ones pairwise ≥ 500 ms apart, and each refused press is < 500 ms after the last accepted one                                                                                                                                                                                                                                                                                                                                                                | planned                                                                               |
| T14 AC4 through the controller                    | `tests/hotkey_flow.rs::three_presses_in_one_second`                                      | no default; presses at 0, 200, 400 ms (handle's `now`) → one `hotkey_pressed` log line and two `hotkey_debounced`; a press at 600 ms → a second `hotkey_pressed`                                                                                                                                                                                                                                                                                                                                                                                                                                                         | planned                                                                               |
| T15 AC2, §13-2 launch                             | `tests/hotkey_flow.rs::registers_at_launch`                                              | settings with `s`; before any `handle` call `calls == []`; after the first `Tick` `calls == [Register(s)]`; a second Tick adds nothing                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | planned                                                                               |
| T16 AC2 change / clear                            | `tests/hotkey_flow.rs::reregisters_on_change_and_clear`                                  | `AppSettingsDone(s2)` → `[.., Unregister, Register(s2)]`; `AppSettingsDone(None)` → `[.., Unregister]`, no Register; the same snapshot again → no call                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | planned                                                                               |
| T17 AC2 failure message                           | `tests/hotkey_flow.rs::failed_registration_shows_unavailable`                            | fake fails `s` → `hotkey_register_failed` logged; open Settings → `settings_view().hotkey.message == Some("Shortcut unavailable — choose another")`; a new `AppSettingsDone(s2)` that succeeds clears it                                                                                                                                                                                                                                                                                                                                                                                                                 | planned                                                                               |
| T18 AC2 exit                                      | `tests/hotkey_flow.rs::shutdown_unregisters`                                             | `shutdown()` → the last call is `Unregister`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | planned                                                                               |
| T19 §13-1 recorder model                          | `settings_model::hotkey_tests::recorder`                                                 | `Record` → recording, `field=="Type shortcut…"`; valid `Key` → `[TryHotkey(s)]`; `Tried(s,Ok)` → `[App(SetHotkey{Some(s)})]`, recording false; `Tried(s,Err)` → message `Shortcut unavailable — choose another`, still recording, no App; `Tried(other,_)` → ignored; NoModifier / OnlyShift / Unsupported / Reserved → their texts, still recording, no effect; `Escape` → recording false, no effect, message cleared; `Key` while not recording → `[]`; `Clear` → `[App(SetHotkey{None})]`; Record and Clear disabled when read-only, without a snapshot, or with a job in flight; Clear disabled with nothing stored | planned                                                                               |
| T20 recording ends on other input                 | `settings_model::hotkey_tests::other_messages_end_recording`                             | while recording, each of `Select`, `Add`, `Save`, `SetConnectOnLaunch(true)`, `Trusted(Add)`, `Tab(History)`, `CloseRequested` → recording false; `Worker`, `App`, `Hotkey(Status)`, `Location` → still recording                                                                                                                                                                                                                                                                                                                                                                                                        | planned                                                                               |
| T21 §8-2 press while recording                    | `tests/hotkey_flow.rs::press_while_recording_is_recorded`                                | stored `s`, Idle Tunnel, default set; open Settings, `Record` → fake shows `Unregister`; `HotkeyPressed` → fake `Probe(s)`, then `SetHotkey(Some(s))` sent; the fake Helper got no `Connect` frame                                                                                                                                                                                                                                                                                                                                                                                                                       | planned                                                                               |
| T22 D4 probe → zero writes                        | `tests/hotkey_flow.rs::taken_shortcut_is_not_saved`                                      | fake refuses `s2`; record `s2` → message shown; `settings.toml` bytes unchanged; no `SetHotkey` job                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | planned                                                                               |
| T23 AC3 through the controller                    | `tests/hotkey_flow.rs::press_connects_then_disconnects`                                  | Idle + default `d` → `Connect` frame for `d`; after `Connected(d)` a press 600 ms later → `Disconnect` frame                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | planned                                                                               |
| T24 §2 Trusted network                            | `tests/hotkey_flow.rs::press_on_trusted_network_connects`                                | a `TrustedNetwork` report saying trusted, Idle → a press sends `Connect` for `d`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | planned                                                                               |
| T25 concurrency: press while a click is in flight | `tests/hotkey_flow.rs::press_while_connect_in_flight`                                    | the fake Helper holds replies; press 1 → `Connect` in flight; press 2 at +600 ms (debounce passes) → no second `Connect` frame (`wait_for("Connect",1)` then `frames()` count stays 1 after release), `hotkey_skipped reason=click_pending`                                                                                                                                                                                                                                                                                                                                                                              | planned                                                                               |
| T26 §13-5 core / forwarding                       | `platform::hotkey::tests::is_press` + `tray` handler test                                | `is_press(Pressed)==true`, `is_press(Released)==false`; the handler closure built by `tray::hotkey_forwarder(sink)` sends exactly one `UiMsg::HotkeyPressed` to a channel sink and returns; the rule lives in `ocui_core::hotkey`, and `crates/core` has no `global-hotkey` dependency (a `cargo metadata` check in `tests/build_config.rs`)                                                                                                                                                                                                                                                                             | planned                                                                               |
| T27 §13-6 accessibility                           | `settings_view::tests::hotkey_recorder_accessible`                                       | kittest: node with label `Toggle VPN shortcut`, role `Button`, value `Control Option Command V` for `ctrl+alt+cmd+KeyV`; it supports `Action::Focus`; `Clear` labelled; field text `⌃⌥⌘V`; empty → `Click to record`                                                                                                                                                                                                                                                                                                                                                                                                     | planned                                                                               |
| T28 D9/D10 menu                                   | `ui_model::hotkey_tests::menu_hint_and_ids`                                              | `MenuId::parse("hotkey_note")` round trip; `view.hint == Some((Profile(d), s))` with both set; `None` with no shortcut, or with a dangling default; `same_structure` false when only `hint` differs                                                                                                                                                                                                                                                                                                                                                                                                                      | planned                                                                               |
| T29 `log_outcome` / worker job                    | `settings_worker` `set_hotkey_job`                                                       | `SetHotkey(Some(s))` → saved file has the line, snapshot answers seq; read-only → `ReadOnly`, file unchanged; `SetHotkey(None)` → line gone; log has `hotkey_set` and no combination text in the `app_settings_loaded` line                                                                                                                                                                                                                                                                                                                                                                                              | planned                                                                               |
| T30 D2b | `tests/build_config.rs::event_loop_has_no_default_menu` | superseded by PF2: a `syn` 2 parse of `platform/macos.rs` finds one `with_default_menu(false)` in `event_loop`'s returned builder chain; red source strings fail | planned |
| §13-2 human QA                                    | §11 QA notes (human)                                                                     | press from another app connects; again disconnects; Clear → nothing                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | N/A — human-run on a desktop session; Carbon hotkeys need the real app's event target |
| `make security` (§9b)                             | `make security`                                                                          | cargo deny accepts `global-hotkey` 0.10 (MIT OR Apache-2.0) and its tree                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | planned                                                                               |

## Threat & Probe Matrix

| probe                                                                | expected                                                                                                                      | test                                                                         |
| -------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| P1 press while Quit waits                                            | `[]`, `hotkey_skipped reason=quit_waiting`                                                                                    | T11                                                                          |
| P2 press while password prompt / trust flow open                     | `[]` (prompt_open / trust_busy)                                                                                               | T11                                                                          |
| P3 press during SSO sign-in                                          | `CancelSignIn` of that click                                                                                                  | T10, T11                                                                     |
| P4 press while policy `Attempting` with Tunnel `Connecting` of `p`   | `CancelReconnect(p)` (row 3 before row 5)                                                                                     | T10                                                                          |
| P5 press while `AwaitingOtp` with the code dialog open               | `Disconnect(a)`                                                                                                               | T10, T11                                                                     |
| P6 Released events                                                   | dropped by the platform                                                                                                       | T26                                                                          |
| P7 snapshot arrives mid-recording                                    | recording continues; registration stays off until recording ends, then the new stored value is registered                     | T16 + T21 variant `snapshot_during_recording`                                |
| P8 window closed mid-recording                                       | state dropped → wanted = stored → re-registered                                                                               | `tests/hotkey_flow.rs::close_while_recording_reregisters`                    |
| P9 registration failed at launch, user records the same shortcut     | probe fails → message; on success the snapshot is unchanged (same value) but recording end changes the wanted value → retried | `tests/hotkey_flow.rs::retry_after_recording`                                |
| P10 hand-edited `toggle_hotkey` (non-canonical, media key, reserved) | `InvalidHotkey` → file read-only (022's path), nothing registered                                                             | T5, T3                                                                       |
| P11 `settings.toml` read-only                                        | Record / Clear disabled; nothing registered                                                                                   | T19, T15 variant                                                             |
| P12 Default Profile deleted while a shortcut is stored               | registration kept (no Unregister call), press → note                                                                          | T7 (worker), T12, `tests/hotkey_flow.rs::default_deleted_keeps_registration` |
| P13 press before the first Helper answer (`Starting`)                | `Nothing(HelperUnavailable)`, no effect                                                                                       | T10                                                                          |
| P14 ⌘Q while recording                                               | with D2b, reaches the recorder → `Reserved`                                                                                   | T1 + T30                                                                     |

## Siblings

| sibling                                                       | same effect                                            | covered?                                                       | test row or known limit |
| ------------------------------------------------------------- | ------------------------------------------------------ | -------------------------------------------------------------- | ----------------------- |
| 022 `SetDefault` / `SetConnectOnLaunch` jobs                  | write `settings.toml`                                  | yes, through `sanitized()` + `..self` builders                 | T7                      |
| 023 `AddTrusted` / `RemoveTrusted` / `SetDisconnectOnTrusted` | write `settings.toml`                                  | yes                                                            | T7                      |
| worker `after_job` default clean-up (`without_default`)       | writes `settings.toml`                                 | yes, keeps the shortcut (§8-1)                                 | T7, P12                 |
| 022 `LaunchRule` / launch connect                             | reads the Default Profile; connects through `on_click` | unchanged; the hotkey uses the same `on_click`                 | T11                     |
| 009 menu click, 012 prompt connect, 013 `Pinned` continuation | start a user Connect                                   | the hotkey is a menu click and keeps their pending-click rules | T25                     |
| 010/014 driver attempts                                       | connect without the user                               | the hotkey cancels them (row 3), never starts one              | T10                     |
| 023 trusted Disconnect                                        | `Disconnect` of the active Tunnel                      | independent; both go through the pending-click rule            | T25                     |
| `Controller::shutdown`, `Effect::Exit`, tray `exiting`        | end the app                                            | `shutdown` unregisters (all three end there)                   | T18                     |

## Outbound order

There is no network call and no job. The one external write is the OS registration. It is
probed before `settings.toml` is written (D4): a refused probe writes nothing to the file (T22).
The registration error outcomes (`Unavailable`, `ManagerFailed`) each show the message (T17).

## Known limits

1. macOS blocks global hotkeys while a secure text field has focus (system behaviour, §8).
2. Only combinations another app registered exclusively through Carbon are reported as taken.
   A shortcut another app reads by other means (an event tap, app menus), and system shortcuts
   outside `RESERVED`, are accepted; which of the two then receives the key is decided by macOS
   and is not tested.
3. `platform/hotkey.rs` has no real-OS test: Carbon registration needs the running app's
   main-thread event target. The module is outside the coverage gate and kept thin, and the §11
   QA covers it.
4. The menu's key-equivalent hint (muda accelerator) also works as a key equivalent while the
   menu is open. Whether the registered Carbon hotkey or the open menu's key equivalent receives
   the combination first is macOS behaviour and is not tested.
5. While recording the shortcut is not registered: pressing it in another app then
   does nothing until recording ends or the window closes. Recording does not end when the
   window loses focus.
6. A failed registration is not retried until the wanted value changes (a new snapshot, or
   recording starting or ending) or the app restarts.
7. A v3 `settings.toml` read by an older build is `UnsupportedSchemaVersion` (read-only there).
   Downgrades are not supported.
8. The key list (D1) and `RESERVED` (D2a) are closed: keys and app shortcuts outside them are
   refused or accepted as stated, not judged case by case. `RESERVED` is part of the
   `Shortcut` invariant (G1): a later build that adds an entry makes a `settings.toml` that
   holds it `InvalidHotkey`, so the file is read-only there (P10's path).
9. That ⌘Q, ⌘H and ⌥⌘H reach the recorder (no default app menu) is checked by the §11 QA only;
   the automated test checks the event-loop setting.
10. `Delete` in D1 is the forward-delete key (W3C `Delete`, Carbon 0x75; `words()` says
    `Forward Delete`, `symbols()` `⌦`). The key labelled delete on Mac keyboards is `Backspace`,
    which is refused.

## Doc fixes

| file:line                                                                                                             | old                                                                                                                                     | new                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| DF1 `docs/03-backlog/tasks/p02-auth-automation/024-global-hotkey-to-toggle-the-default-profile.md` §2 recorder bullet | `Accepted: one non-modifier key plus at least one of ⌘ ⌥ ⌃ (⇧ allowed as an extra);`                                                    | `Accepted: one key of the closed list in ocui_core::hotkey::Key (letters, digits, F1–F20, the 11 punctuation keys, Space, arrows, Home, End, Page Up, Page Down, Delete) plus at least one of ⌘ ⌥ ⌃ (⇧ allowed as an extra), not in ocui_core::hotkey::RESERVED;` and add `another key (This key can't be used in a shortcut), a reserved app shortcut (Used by macOS — choose another)` to the refused list (orchestrator; D1, D2) |
| DF2 same doc §11                                                                                                      | `Set ⌘Q-like combos → refused.`                                                                                                         | `Set ⌘Q, ⌘W, ⌘H or another RESERVED combination → refused; set ⇧A or plain A → refused.` (orchestrator; only if D2a is accepted)                                                                                                                                                                                                                                                                                                    |
| DF3 same doc §4c Menus / windows                                                                                      | (none)                                                                                                                                  | add: `The Agent's event loop has no default app menu (winit with_default_menu(false)), so ⌘Q, ⌘H and ⌥⌘H reach the recorder.` (orchestrator; D2b)                                                                                                                                                                                                                                                                                   |
| DF4 same doc §8 Known limits                                                                                          | `1. macOS blocks global hotkeys …`                                                                                                      | add Known limits 2–8 of this plan (orchestrator)                                                                                                                                                                                                                                                                                                                                                                                    |
| DF5 `docs/01-technical-specs/07-coding-standards/app.md` _Stack_                                                      | `… tokio for async work, tracing for logs, serde for config and messages.`                                                              | `… tokio for async work, tracing for logs, serde for config and messages, global-hotkey for the toggle shortcut (Carbon RegisterEventHotKey, no Accessibility permission; task 024, ADR 0011).`                                                                                                                                                                                                                                     |
| DF6 app.md _Layout_ `crates/core/` line                                                                               | `… the traffic counters and the session history`                                                                                        | `… the traffic counters, the session history and the global hotkey's shortcut type, toggle rule and debounce`                                                                                                                                                                                                                                                                                                                       |
| DF7 app.md _Layout_ `crates/agent/` line                                                                              | `platform/ (the only place with OS-specific code), runtime/ (…)`                                                                        | add `keys.rs (shortcut ↔ winit / muda key tables)`                                                                                                                                                                                                                                                                                                                                                                                  |
| DF8 `docs/01-technical-specs/01-architecture/decisions/0011-global-hotkey-crate.md`                                   | (new)                                                                                                                                   | ADR per D11                                                                                                                                                                                                                                                                                                                                                                                                                         |
| DF9 `crates/core/src/settings/mod.rs` module docs                                                                     | `(schema_version = 2, the four keys after it; a v1 file is migrated in memory)` and `SCHEMA_VERSION` doc `(it also reads 1, [V1_KEYS])` | `(schema_version = 3, the five keys after it; v1 and v2 files are migrated in memory)`, `(it also reads 1 [V1_KEYS] and 2 [V2_KEYS])`; add `toggle_hotkey` to the field list                                                                                                                                                                                                                                                        |
| DF10 `crates/core/src/settings/codec.rs` module docs                                                                  | `schema_version (integer 1 or 2)` … `read as version 2` … `Writing … schema_version = 2`                                                | `integer 1, 2 or 3` … v1/v2 read as v3 with no shortcut … `toggle_hotkey` (a canonical `Shortcut` string, `InvalidHotkey`) … `schema_version = 3`, `toggle_hotkey` only when set                                                                                                                                                                                                                                                    |
| DF11 `crates/core/src/ui_model/action.rs:9-11` `MenuId` docs                                                          | `` `status`, `traffic`, `note`, `cancel_sign_in`, … ``                                                                                  | add `hotkey_note` after `note`                                                                                                                                                                                                                                                                                                                                                                                                      |
| DF12 `crates/core/src/ui_model/mod.rs` module docs                                                                    | (no hotkey paragraph)                                                                                                                   | add the task 024 paragraph: `on_hotkey` (D6/D7), the `hotkey_note` item (D9), `View.hint` (D10)                                                                                                                                                                                                                                                                                                                                     |
| DF13 `crates/core/src/settings_model/mod.rs` filter table                                                             | rows without `Hotkey`                                                                                                                   | add `Hotkey(_)` to busy and read-only; `Hotkey(Status(_))` to the prompt, import and History-confirm rows; the `ends_recording` sentence                                                                                                                                                                                                                                                                                            |
| DF14 `crates/agent/src/runtime/settings_worker.rs` module docs (app jobs)                                             | `… SetDisconnectOnTrusted saves the flag.`                                                                                              | add `Task 024: SetHotkey saves the shortcut (or removes it).` and `the shortcut` to what the clean-up keeps                                                                                                                                                                                                                                                                                                                         |
| DF15 `crates/agent/src/ui/controller.rs` module docs                                                                  | (none)                                                                                                                                  | task 024 paragraph: `HotkeyPressed` path, `TryHotkey` probe, `sync_hotkey` (D5), `shutdown` unregisters                                                                                                                                                                                                                                                                                                                             |
| DF16 `crates/agent/src/ui/tray.rs` module docs                                                                        | (none)                                                                                                                                  | the hotkey handler (main thread, send only), the recording key capture (D3), the menu accelerator                                                                                                                                                                                                                                                                                                                                   |
| DF17 `crates/agent/src/platform/mod.rs` doc + `compile_error!` list                                                   | `… MacWifiMonitor, MacLocationAccess); add one for this OS`                                                                             | add `MacHotkeys, install_hotkey_handler`                                                                                                                                                                                                                                                                                                                                                                                            |
| DF18 `crates/agent/src/ui/settings_view.rs` module docs                                                               | General section sentence ending `(task 022)`                                                                                            | add `then the Toggle VPN shortcut recorder, Clear and its message (task 024)`                                                                                                                                                                                                                                                                                                                                                       |
| DF19 `crates/agent/src/app_settings.rs` `log_outcome` doc                                                             | `trusted_count and disconnect_on_trusted (never a Wi-Fi name)`                                                                          | `trusted_count, disconnect_on_trusted and hotkey_set (never a Wi-Fi name)`                                                                                                                                                                                                                                                                                                                                                          |
| DF20 task doc §2 toggle rule (orchestrator)                                                                           | the five-line unordered list under `ocui-core::hotkey`                                                                                  | the 7 ordered rows plus the disabled-item sentence: the exact final text is in _Plan fix_ → PF5 below (row 5 and the last sentence follow PF1)                                                                                                                                                                                                                                                                                  |

## Step-by-Step Instructions

1. Workspace `Cargo.toml`: `global-hotkey = { version = "0.10", default-features = false }`.
   `crates/agent/Cargo.toml` macOS deps: `global-hotkey.workspace = true`, with a comment.
   Run `make security` once (T-row).
2. Core `hotkey/` (mod, rule, debounce, port + `tests.rs`, `rule_tests.rs`): tests T1–T3,
   T10, T13 first (red), then the code.
3. `settings`: `AppSettings.hotkey`, codec v3, `V2_KEYS`, `InvalidHotkey`; T4–T7 (update the
   existing `schema_version = 3 → Unsupported` row to 4, and the encode rows to
   `schema_version = 3`).
4. `settings_model`: `AppJob::SetHotkey`, `hotkey.rs` `HotkeySection`, `SettingsMsg::Hotkey`,
   `SettingsEffect::TryHotkey`, the filters and `ends_recording`; T19, T20.
5. `ui_model`: `MenuId::HotkeyNote`, `set_hotkey`, `on_hotkey`, the note, `View.hint`,
   `same_structure`; T11, T12, T28.
6. Agent `keys.rs`; T8, T9.
7. `platform/hotkey.rs` + `platform/mod.rs` export; `is_press` test (T26).
   `platform/macos.rs` `.with_default_menu(false)` literal in `event_loop` (T30, PF2).
8. `runtime/settings_worker.rs` `SetHotkey`; `app_settings::log_outcome`; T29, T7 worker part.
9. `runtime/mod.rs` `UiMsg::HotkeyPressed`; controller (`hotkeys` dep, debounce, `sync_hotkey`,
   `TryHotkey`, `shutdown`); `tests/support/hotkeys.rs` `FakeHotkeys` (`Arc` log of `Register`,
   `Unregister`, `Probe`; a fail set). Add `hotkeys:` to the 9 existing `ControllerDeps` sites;
   new `tests/hotkey_flow.rs` T14–T18, T21–T25, P7–P9, P12.
10. `tray.rs`: handler install (`hotkey_forwarder`), key capture, accelerator; `TrayApp` holds
    the modifiers; `settings_view.rs` recorder; T26, T27.
11. ADR 0011, app.md DF5–DF7, every docstring row of _Doc fixes_; `node scripts/claims-scan.mjs`.
12. `make test` (writing run) on a clean tree; round log.

## Self-review

| item                  | result                                                                                                          | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| --------------------- | --------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Guards and refusals | pass                                                                                                            | G1–G6 each have an invariant, a threat line, an allow-list and a refusing default. §8b is N/A (not security_sensitive). Refusal texts are listed in _Texts_                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 2 Kinds               | pass                                                                                                            | Closed lists with what an unlisted kind gets: `Key` (D1: unlisted → `UnsupportedKey`), `RESERVED` (D2a), modifier keys in `record_input` (→ `None`; others `_ → Unsupported`), `TunnelPhase` / `PolicyPhase` (exhaustive over `TunnelState` / `ReconnectView`; `rg -n "enum TunnelState" crates/core/src` → `ipc` with 7 variants, `rg -n "enum ReconnectView"` → 5 variants, all placed in D6), `HotkeyError`, `HotkeyStatus`, `ToggleAction`, `Refusal`. §2's kinds (idle, exited, gave up, connecting, connected, awaiting a code, policy waiting/attempting, signing in, no default) are all in D6, plus `Suspended`, `Offline`, `Disconnecting`, `Starting` and `Down`, which §2 doesn't name |
| 3 Locks               | N/A — no lock added; everything runs on the main thread except the worker's save, which uses the existing queue |
| 4 Tests               | pass                                                                                                            | AC1 → T1–T6, T19; AC2 → T15–T18; AC3 → T10, T11, T23; AC4 → T13, T14; AC5 → T12; §8-1 → T12, P12; §8-2 → T21; §8 KL1 → Known limit 1 (system behaviour, no test); §9b → T5, T7, T11, `make security`; §13 lines 1–6 → T1–T6 / T15–T18 / T10 / T13–T14 / T26 / T27; human QA row N/A with its reason                                                                                                                                                                                                                                                                                                                                                                                                |
| 5 Known limits        | pass                                                                                                            | 8 entries; each unverified behaviour (Carbon's taken-detection, accelerator behaviour, no real-OS test) is listed; DF4 asks the orchestrator to copy them to §8                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 6 Siblings            | pass                                                                                                            | `rg -n "fn save\|repo.save\|without_default\|with_default" crates/agent/src/runtime/settings_worker.rs` → 5 AppJob arms + `after_job` (all rows above); `rg -n "on_click\(MenuId::Profile" crates` → launch connect, trust `Pinned` continuation (rows above); `rg -n "on_launch_connect\|begin_prompt_connect" crates` → 022, 012 rows                                                                                                                                                                                                                                                                                                                                                            |
| 7 Doc fixes           | pass                                                                                                            | searched `rg -n "schema_version = 2\|integer 1 or 2\|reads 1,\|four keys after it" crates docs/01-technical-specs` → settings/mod.rs, codec.rs (DF9, DF10); `rg -n "cancel_sign_in\`, \`kill_switch_off" crates`→ action.rs (DF11);`rg -n "compile_error" crates/agent/src/platform/mod.rs`→ DF17;`rg -n "Connect on launch" crates/agent/src/ui/settings_view.rs`→ DF18;`rg -n "disconnect_on_trusted\` (never" crates/agent/src`→ DF19; app.md _Stack_ / _Layout_ (DF5–DF7); task doc §2 / §11 / §4c / §8 (DF1–DF4). README has no`settings.toml` key list (`rg -n settings.toml README.md` → none)                                                                                              |
| 8 Outbound order      | pass                                                                                                            | no network call or job; the OS registration probe runs before the file write (T22)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 9 Stale text          | pass                                                                                                            | D2 ruled in plan review r1; no round numbers; Rust idioms only                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |

## Plan fix

Plan review r1 (`024-log-rev-r1-plan.md`): normal findings F1–F4 are fixed here. The
orchestrator applied the wording findings F5–F7 in 4283c42. Non-blocking notes N2–N4 are folded
in above: N2 extends Known limit 8, N3 adds Known limit 10 and `Forward Delete` in `words()`, and
N4 reads "while recording" in D3 and Known limit 5. Where a row below differs from a row above,
the row below wins.

### PF1 — F1: which menu states block which hotkey action (supersedes P5, the G6 allow-list wording, and D7's last sentence)

Checked on dev: `UiModel::frozen_by` has five kinds: `LinkDown`, `QuitWaiting`, `ClickPending`,
`PromptOpen` and `TrustBusy`. `PromptOpen` is set only from the **password** prompt
(`controller.rs` l.768/815: `set_prompt_open(self.prompt.profile())`). The one-time code dialog
(018) sets no `frozen_by` kind. The menu items' own rules (ui_model module docs) are:

- Profile Connect and Disconnect items: disabled by any `frozen_by` kind.
- `Cancel reconnect`: disabled only while a click is pending or a Quit waits.
- `Cancel sign-in`: disabled only while a Quit waits.

The hotkey runs the matching item's click (D7), so it follows the same rules. This is the
closed table. Each cell gives the effect, or `[]` with the `hotkey_skipped` reason:

| action (D6) | effect when nothing blocks it | blocked by (closed) → `[]` |
| --- | --- | --- |
| `Connect(d)` | `Connect(d, click)` | `LinkDown`, `QuitWaiting`, `ClickPending`, `PromptOpen`, `TrustBusy` |
| `Disconnect(a)` | `Disconnect(a, click)` | `QuitWaiting`, `ClickPending`, `PromptOpen`, `TrustBusy` (`LinkDown` can't hold: row 4 runs first) |
| `CancelReconnect(p)` | `CancelReconnect(p)` | `QuitWaiting`, `ClickPending`; also `item_disabled` when `p` is not a listed Profile (no item) |
| `CancelSignIn` | `CancelSignIn(click)` | `QuitWaiting` |

So:

- `AwaitingOtp(a)` with the code dialog open → `Disconnect(a, click)`, as §2 says. This is what
  a click on the menu's `Disconnect <name>` does while the dialog is open. The dialog then closes
  through 018's own `on_state` for `Disconnecting` / `Idle`.
- With the password prompt open (any Tunnel state) → `[]` (`prompt_open`).
- SSO sign-in → `CancelSignIn` (a click is pending, but that doesn't block `Cancel sign-in`).
- Policy `Attempting` with the trust flow open → `CancelReconnect(p)` (`TrustBusy` doesn't block
  `Cancel reconnect`).

New T11 rows (`ui_model::hotkey_tests::blocked_table`). This is a parametrized table over
action × blocking state, built through the model's own setters (`set_prompt_open`,
`set_trust_busy`, `on_quit_answer(DisconnectAndQuit)`, a real pending click from `on_click`):

| row | setup | expected |
| --- | --- | --- |
| T11a | `AwaitingOtp(a)`, code dialog open (controller test with `OtpRequested` → dialog shown) | `tests/hotkey_flow.rs::press_during_code_dialog_disconnects`: a `Disconnect` frame for `a` |
| T11b | `Connecting(a)` + password prompt open | `[]`, reason `prompt_open` |
| T11c | `Idle` + password prompt open | `[]`, `prompt_open` |
| T11d | `Idle` / `Connected(a)` each with `trust_busy` | `[]`, `trust_busy` |
| T11e | `Idle` / `Connected(a)` each with a pending click | `[]`, `click_pending` |
| T11f | `Idle` / `Connected(a)` / policy `Waiting(p)` / sign-in, each with a Quit waiting | `[]`, `quit_waiting` |
| T11g | policy `Attempting(p)` + `trust_busy` | `[CancelReconnect(p)]` |
| T11h | policy `Waiting(p)` + a pending click | `[]`, `click_pending` |
| T11i | sign-in running (pending click) | `[CancelSignIn(click)]` |
| T11j | policy `Waiting(p)` with `p` not listed | `[]`, `item_disabled` |

P5 now reads: `press while AwaitingOtp with the code dialog open | Disconnect(a) (the code dialog
freezes nothing) | T11a`. Known limit: none (the behaviour matches §2).

### PF2 — F2: T30 rebuilt (supersedes T30 and P14's test column)

- `platform/macos.rs::event_loop` writes `.with_default_menu(false)` as a literal; there is no
  `DEFAULT_MENU` const (step 7 changes to match).
- T30 `tests/build_config.rs::event_loop_has_no_default_menu`: the test parses
  `crates/agent/src/platform/macos.rs` with `syn` 2 (`features = ["full", "visit"]`; a new agent
  dev-dependency; `syn` 2.0.119 is already in `Cargo.lock`). In the body of the item `fn
  event_loop` it visits every `ExprMethodCall`. It asserts exactly one call named
  `with_default_menu`, with one argument that is `Expr::Lit(LitBool(false))`, and that this call
  is in the receiver chain of the `.build()` call the function returns. Red cases built in the
  test from source strings parsed the same way: the call missing → fail; `with_default_menu(true)`
  → fail; `with_default_menu(x)` (not a literal) → fail; the call in a dead `let _ = …` statement
  outside the returned chain → fail.
- P14: `⌘Q while recording | Reserved, the Agent keeps running | T1 (model) + T30 (setting) +
  §11 QA (AppKit routing, Known limit 9)`.
- DF2's new §11 text adds: `While recording, press ⌘Q → "Used by macOS — choose another", the
  Agent keeps running. The same for ⌘H and ⌥⌘H.`
- Known limit 9 is added above.

### PF3 — F3: the platform error map is pure and tested (supersedes G5's test column and step 7)

- `platform/hotkey.rs`: `fn map_error(e: &global_hotkey::Error, at: Call) -> HotkeyError`, where
  `Call` is a closed enum (`Start`, `Register`, `Unregister`). The rows:
  - `Start` + any error → `ManagerFailed`.
  - `Register` + `AlreadyRegistered(_)` or `FailedToRegister(_)` → `Unavailable`.
  - `Unregister` + any error → `UnregisterFailed` (a new `HotkeyError` kind).
  - Any other (`Register`, error) pair goes to the `_` arm → `Unavailable`: the default refuses.
    That covers `OsError`, `FailedToUnRegister`, `FailedToWatchMediaKeyEvent`,
    `HotKeyParseError` and later variants.
- `Hotkeys::unregister(&mut self) -> Result<(), HotkeyError>`. On `Err` the adapter logs
  `hotkey_unregister_failed` and still clears its slot. `register` / `probe` then try the new
  combination anyway, and their own result decides the status. `sync_hotkey` logs nothing more
  and moves on: there is nothing to retry, since the crate has dropped or kept the Carbon ref,
  and a second unregister of the same ref fails the same way. Known limit 11 (added here): `11.
  If macOS refuses an unregister, the old combination may stay registered until the Agent quits
  (logged hotkey_unregister_failed).` (DF4 copies it.)
- New test row T31 `platform::hotkey::tests::error_map` (macOS unit test, pure, no Carbon call):

| input | expected |
| --- | --- |
| `(Register, AlreadyRegistered(HotKey::new(Some(Modifiers::META), Code::KeyK)))` | `Unavailable` |
| `(Register, FailedToRegister(String::new()))` | `Unavailable` |
| `(Start, OsError(io::Error::other("")))` | `ManagerFailed` |
| `(Start, FailedToRegister(String::new()))` | `ManagerFailed` |
| `(Unregister, FailedToUnRegister(hk))` | `UnregisterFailed` |
| `(Register, OsError(io::Error::other("")))` | `Unavailable` (default arm) |
| `(Register, FailedToUnRegister(hk))` | `Unavailable` (default arm) |
| `(Register, FailedToWatchMediaKeyEvent)` | `Unavailable` (default arm) |
| `(Register, HotKeyParseError(HotKeyParseError::EmptyToken(String::new())))` | `Unavailable` (default arm) |

- T32 `tests/hotkey_flow.rs::unregister_failure_still_registers_new`: the fake fails
  `unregister` → `hotkey_unregister_failed` is logged. A new `AppSettingsDone(s2)` still calls
  `Register(s2)`, and the status is `Registered(s2)`.
- G5 now reads: mechanism `map_error`, exhaustive over the three `Call` kinds and the known
  variants, plus `_ => Unavailable`; test T31.

### PF4 — F4: Record / Clear / Tried refused in the model (adds to T19)

`HotkeySection::update` checks before it acts. These are the same rules the view's `*_enabled`
flags use, through one function, `HotkeySection::allowed(op) -> bool`, where `op` is one of
`Record`, `Clear` and `Save`. The view flags call the same function, so view and handler cannot
disagree.

- `Record` needs a snapshot, `settings.toml` writable, and no own job in flight.
- `Clear` needs the same, plus a stored shortcut.
- `Save` (applying `Tried(s, Ok)`) needs a snapshot, the file writable, no own job in flight,
  recording on, and `s` equal to the last tried shortcut.

A refused `Record` / `Clear` → `[]` with the state unchanged. A refused `Tried(s, Ok)` while
recording → `[]`. Recording ends, and the message is the section's read-only error. This is
022's `settings_unreadable` text (the only state that can refuse `Save` while recording: an own
job in flight implies recording is off, see the table).

T19 gains the rows (`settings_model::hotkey_tests::refused_in_model`, a parametrized table over
op × state):

| op | state | expected |
| --- | --- | --- |
| `Record` | no snapshot / read-only / job in flight | `[]`, `recording == false` |
| `Clear` | no snapshot / read-only / job in flight / nothing stored | `[]`, no `App(SetHotkey)` |
| `Tried(s, Ok)` | recording, then `App(snapshot read-only)` arrives, then `Tried(s, Ok)` | `[]`, recording false, message = the read-only text |
| `Tried(s, Ok)` | a job of its own in flight: reachable only when not recording, because `Clear` is not in `ends_recording`'s exceptions and ends the recording before its job is sent | covered by the `not recording` row below |
| `Tried(s, Ok)` | not recording | `[]` |
| each op | for each state above | view flag == `allowed(op)` (one assertion per pair) |

### PF5 — DF20: the exact final §2 text (task doc, orchestrator)

`docs/03-backlog/tasks/p02-auth-automation/024-global-hotkey-to-toggle-the-default-profile.md`
§2, replace the `ocui-core::hotkey` bullet and its five sub-bullets with:

```
- `ocui-core::hotkey`: the pure toggle rule (Tunnel state, policy state, default set) →
  action; rows are checked in this order, first match wins:
  1. no Default Profile → nothing; menu status note `No default Profile` for 5 s;
  2. signing in (020) → cancel sign-in;
  3. policy waiting, offline or attempting → cancel the policy (as `Cancel reconnect`);
  4. Helper link starting or down → nothing;
  5. connecting / awaiting a code / connected, of any Profile → user Disconnect of that Tunnel
     (also while the code dialog (018) is open);
  6. disconnecting → nothing;
  7. idle / exited / suspended (policy none, suspended or gave up) → user connect of the
     Default Profile (009's path).
  The action runs as the matching menu click, so it does nothing while that item is disabled:
  connect and disconnect while a click is pending, the password prompt (012) or the trust flow
  (013) is open, or Quit waits; cancel reconnect while a click is pending or Quit waits; cancel
  sign-in while Quit waits.
```

### Test Table (plan fix rows)

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| F1 | T11a–T11j (PF1) | as in PF1's table | planned |
| F2 | T30 (PF2) | `syn` visit: one `with_default_menu(false)` in the returned chain; four red source strings fail | planned |
| F3 | T31, T32 (PF3) | as in PF3's table | planned |
| F4 | T19 `refused_in_model` (PF4) | as in PF4's table | planned |
| N3 | T2 addition | `Key::Delete.words() == "Forward Delete"`, `glyph() == "⌦"` | planned |

### Doc fixes (plan fix rows)

| file:line | old | new |
| --- | --- | --- |
| DF4 (extends) | Known limits 2–8 | Known limits 2–11 of this plan (F5's text for 2 and 4, 9 from F2, 10 from N3, 11 from PF3) |
| DF2 (extends) | — | add the ⌘Q / ⌘H / ⌥⌘H while-recording QA line (PF2) |
| DF20 | the five-line list | PF5's exact text |
| DF21 `crates/core/src/ui_model/mod.rs` module docs (the DF12 paragraph) | — | state the PF1 blocking table in prose: which items each `frozen_by` kind disables for the hotkey, and that the code dialog freezes nothing |
| DF22 `crates/agent/Cargo.toml` `[dev-dependencies]` | — | `syn = { version = "2", default-features = false, features = ["full", "parsing", "visit"] }` with the comment `# tests/build_config.rs: parses platform/macos.rs (task 024 T30).` |

### Self-review (plan fix)

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G5 now has `map_error` with `_ => Unavailable` and T31's default-arm rows built from the crate's own variants. F4: Record / Clear / Save are refused in the handler by `allowed(op)`, which the view flags also use (T19 table). G6's allow-list is now PF1's table |
| 2 Kinds | pass | `rg -n "fn frozen_by" -A18 crates/core/src/ui_model/mod.rs` → 5 kinds, all in PF1's table. `rg -n "set_prompt_open" crates/agent/src` → password prompt only, so the code dialog freezes nothing (PF1). `HotkeyError` is now `Unavailable`, `ManagerFailed`, `UnregisterFailed`; `Call` is `Start`, `Register`, `Unregister` |
| 3 Locks | N/A — unchanged: no lock |
| 4 Tests | pass | F1 → T11a–j; F2 → T30 with red source strings; F3 → T31, T32; F4 → T19 rows; N3 → T2 row. AC / §8 / §9b / §13 rows from the first self-review are unchanged |
| 5 Known limits | pass | 9 (F2), 10 (N3), 11 (PF3) added and the Known limit 8 sentence (N2); DF4 now copies 2–11 |
| 6 Siblings | pass | unchanged writers; the new `unregister` result is only read by `sync_hotkey` and `shutdown` (`rg -n "unregister" ` over the plan's agent paths: controller, platform/hotkey, the test fake) |
| 7 Doc fixes | pass | DF20 exact text (PF5); DF21 for the ui_model docs (`rg -n "Task 022\|on_trusted_disconnect" crates/core/src/ui_model/mod.rs` → the paragraph DF12 extends); DF22 for the new dev-dependency; DF2/DF4 extended |
| 8 Outbound order | N/A — no network call or job; T22 unchanged |
| 9 Stale text | pass | D2 ruled (4283c42); step 7 and T30 now use PF2's literal and `syn` check; "while recording" used in D3 and Known limit 5 (N4) |
