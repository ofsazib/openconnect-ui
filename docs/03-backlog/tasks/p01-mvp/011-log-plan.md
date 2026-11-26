# 011 — development plan

Task: [Desktop] Settings window to manage Profiles and saved passwords · branch
`task/011-settings-window-to-manage-profiles-and-saved-passwords` · run: quick ·
security_sensitive · plan review: yes.

## Decisions for plan review

The task doc leaves these open or they follow from the current code; the _Built_ column is what
the build does unless plan review rules otherwise.

| # | Question | Built | Why | Rows |
| --- | --- | --- | --- | --- |
| R1 | How egui shares the one winit loop (§10 asks the plan to say which) | `egui` + `egui-winit` (feature `accesskit`) + `egui-wgpu` / `wgpu` (Metal backend only) driven from `TrayApp`'s own `ApplicationHandler`; the window is made with `ActiveEventLoop::create_window` when `Settings…` is chosen and dropped on close. **Not `eframe`**: `eframe::create_native` needs an `EventLoop<eframe::UserEvent>` (not the Agent's `EventLoop<UserEvent>`), creates its window at `resumed` (not on demand) and ends the loop when its window closes. **Not `egui_glow`**: glutin context creation and `glow::Context::from_loader_function` are `unsafe`, and the workspace sets `unsafe_code = "forbid"` (the repo has no `unsafe` today). | one loop, no `unsafe`, window on demand | T54, T58 |
| R2 | wgpu's adapter/device requests are `async`; app.md forbids `block_on` on the main thread after start-up | `ui::poll_ready_once(fut)` polls the future once with `std::task::Waker::noop()`: `Ready(v)` → `Some(v)`; `Pending` → `None` → the window is not opened and `settings_window_failed` (reason `gpu_not_ready`) is logged. wgpu's native backends return futures that are ready on first poll (unverified constant: Known limit 9). No waiting, no `block_on`. | app.md _Never block the UI thread_ | T54 |
| R3 | `epaint_default_fonts` (pulled by egui's `default_fonts`) is `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0` (checked with `cargo tree -f '{p} {l}'` on a scratch resolve of the planned versions); OFL-1.1 and Ubuntu-font-1.0 are not on the deny.toml allow-list | New ADR `0004-egui-default-fonts-licence.md` (1–3 sentences) + a `deny.toml` `[[licenses.exceptions]]` entry for crate `epaint_default_fonts` only, allowing `OFL-1.1` and `Ubuntu-font-1.0`. Alternative if refused: no `default_fonts`; load a macOS system font file at window open (platform code, a fixed path) — tests then need the same file. | app.md _Licences_: "anything else needs an ADR" | T59 |
| R4 | "The field shows `••••••••` when a password is stored; the stored value is never read into the window" — the trait has no "is stored" call | New `CredentialStore::has_password(id, username) -> Result<bool, CredentialError>` with a default body over `get` (`Ok` → `true`, `NotFound` → `false`, `InvalidInput(_)` → `true` (an item exists), other errors → `Err`; the `Password` is dropped at once, zeroized). `KeychainStore` overrides it with an attribute-only search (`load_attributes(true)`, no `load_data`), so the Keychain adapter never loads the secret for it; `LazyStore` forwards it (with its main-thread check). The value never leaves the worker thread either way. | 004's adapter is the only platform code touched (§4c) | T39, T55, T56 |
| R5 | Where store and Keychain calls run | One std thread `settings-worker` (same shape as 008's `cookie-keeper`): owns the `ProfileStore` (moved from `main`) and an `Arc<dyn CredentialStore>`, takes `Job`s from an unbounded channel in order, sends each `JobResult` back as `UiMsg::SettingsDone` through the `UiSink`. Jobs run one at a time, so a Save and a Delete never overlap. | §4c Threads | T28–T38, T43 |
| R6 | Reconnect timeout is a text box; 001 takes an `i64` | Empty → `None`; `str::parse::<i64>` of the text as typed (no trim) → `ReconnectTimeout::try_from` (001's 10..=3600); text `parse` refuses → `FieldError(reconnect_timeout_secs, BadFormat)`. This text→number step is the one conversion the window adds; the range rule is 001's. Auth group: empty → `None`. | §8b Guard 1 "no rule of its own" | T03 |
| R7 | Password typed while `Remember password` is off | Never stored (`KeychainPlan` has no `Set` unless Remember is on); the buffer is cleared after every Save result and on Revert, Select, close. | §8b Guard 2 | T08, T30 |
| R8 | Order of writes on Save | Store first (001 `add`/`update`); a store refusal or error → zero Keychain calls. Then the Keychain plan, then `has_password` for the checkbox. | _Outbound order_ | T29 |
| R9 | §8 "the next Save retries the delete" | The worker keeps a closed-type retry set (`StaleItem::{Password(id, username), Cookie(id), AllOf(id)}`) of Keychain deletes that failed; every `Save`, `Delete` and `Forget` job first retries every entry (`NotFound` = done). In memory only (Known limit 4). | §8 | T32 |
| R10 | A failed move (`get(old)` or `set(new)` fails) | Nothing is deleted (the old item is the only copy); the cookie is still deleted; banner. Changing the username back makes it reachable again; Profile delete removes it (`delete_all_for_profile`). | keep data | T31, Known limit 5 |
| R11 | Default buttons and texts the doc doesn't fix | Unsaved prompt `Save changes to "<name>"?` — `Save` (default, Return) / `Discard` / `Cancel` (Escape); Delete confirm exactly `Delete "<name>"? Its saved password is removed too.` — `Delete` (default) / `Cancel`; Forget confirm `Forget the saved password for "<name>"? Its saved session is removed too.` — `Forget` (default) / `Cancel`. `+` button's AccessKit label `Add Profile`. Cap tooltip `At most 100 Profiles`. | §4c "default button on Return, Cancel on Escape" | T07, T10, T11, T50 |
| R12 | When `Settings…` is enabled | Always (every link state, a read-only store too); a click while a Quit waits does nothing (009's `quitting` early return). | FR-MENU-002 | T26 |
| R13 | Selection | On open: the first Profile of the sorted list (none when empty). After Save of a new Profile: it. After Duplicate: the copy. After Delete: none. | §2 | T01, T06, T07 |
| R14 | Edits while a job runs | Every edit control and every job-starting control is disabled while a job is in flight (`busy`); the reducer drops `Save`, `Select`, `Add`, `Duplicate`, `DeleteClicked`, `ForgetClicked` messages while busy. Frames keep rendering. | one job at a time | T02, T18, T43 |
| R15 | The window rendering host is reusable (013 and 012 need egui windows) | `platform/egui_window.rs`: `EguiWindow` (winit `Window` + `egui_winit::State` + wgpu surface/device/renderer), knows nothing about Settings. | 013 §9 "egui plumbing" | — |

## Architecture & Design

### Modules and types

**OS-neutral core — `crates/core/src/settings_model/` (new; `pub mod settings_model;` in
`lib.rs`).** No egui, no OS crate, no runtime.

- `mod.rs` — `SettingsState` (the window's one state value), the reducer, the view:
  - `SettingsState::new(profiles: Vec<Profile>, active: Option<ProfileId>) -> (Self, Vec<SettingsEffect>)`
    (returns `[Run(Job::Load)]`).
  - `update(&mut self, msg: SettingsMsg) -> Vec<SettingsEffect>`; `view(&self) -> SettingsView`;
    `buffers_mut(&mut self) -> Option<&mut FormBuffers>` (`None` while read-only, busy, no
    selection or a prompt is open: the renderer then draws the fields disabled from `view`).
  - `SettingsMsg` (closed): `Select(ProfileId)`, `Add`, `Duplicate`, `DeleteClicked`,
    `ForgetClicked`, `ClearFingerprint`, `SetRemember(bool)`, `SetProtocol(Protocol)`, `Save`,
    `Revert`, `CloseRequested`, `Answer(PromptChoice)`, `Worker(JobResult)`,
    `Active(Option<ProfileId>)`. Text edits happen in place in `FormBuffers` (dirty is computed
    by comparing with the baseline), so no message carries typed text.
  - `PromptChoice` (closed): `Save`, `Discard`, `Confirm`, `Cancel`.
  - `Prompt` (closed): `Unsaved { then: After }`, `ConfirmDelete(ProfileId)`,
    `ConfirmForget(ProfileId)`; `After` (closed): `Close`, `Select(ProfileId)`, `Add`.
  - `SettingsEffect` (closed): `Run(Job)`, `CloseWindow`.
  - `Job` (closed; `Debug` by hand, the password redacted): `Load`,
    `Status { id, username: Username }`,
    `Save { target: SaveTarget, input: ProfileInput, keychain: KeychainPlan }`,
    `Duplicate(ProfileId)`, `Delete(ProfileId)`, `Forget { id, username: Username }`.
    `SaveTarget`: `New` | `Existing(ProfileId)`.
  - `KeychainPlan` (closed): `Keep`, `Set(Password)`, `Remove`,
    `Move { old: Username, password: Option<Password> }`, `DropOld { old: Username }`; built only
    by `form::keychain_plan` (closed table below).
  - `JobResult` (`Clone`, `PartialEq`, `Eq`, no secret): `{ list: Vec<Profile>, read_only:
    Option<ReadOnlyCause>, outcome: Outcome }`. `ReadOnlyCause`: `Load(LoadError)` |
    `Unavailable`. `Outcome` (closed): `Loaded`, `Status { id, status: PasswordStatus }`,
    `Saved { id, status, keychain: KeychainOutcome }`, `SaveRefused(StoreError)`,
    `Duplicated(ProfileId)`, `DuplicateRefused(StoreError)`,
    `Deleted { id, keychain: Result<(), CredentialError> }`, `DeleteRefused(StoreError)`,
    `Forgot { id, result: Result<(), CredentialError> }`.
    `KeychainOutcome`: `Done` | `Failed { op: KeychainOp, error: CredentialError }`;
    `KeychainOp` (closed): `Set`, `Remove`, `Move`, `RemoveOld`, `RemoveCookie`.
  - `PasswordStatus` (closed): `Stored`, `NotStored`, `Unknown` (the probe failed).
  - `SettingsView`: rows `(id, name, active)` sorted like the menu (lowercased name, then id),
    `selected`, flags `add`, `duplicate`, `delete`, `fields`, `remember`, `password`, `forget`,
    `clear_fingerprint`, `save`, `revert` (bool each), tooltips `add_tooltip`,
    `duplicate_tooltip`, `delete_tooltip` (`Option<&'static str>`), `errors:
    Vec<(FormField, &'static str)>`, `banner: Option<String>`, `note: Option<&'static str>`,
    `prompt: Option<PromptView { text, buttons }>`, `password_hint: Option<&'static str>`
    (`••••••••` when `Stored`). `Debug` by hand: names redacted.
- `form.rs` — `FormBuffers { name, server, username, auth_group, reconnect_timeout: String,
  protocol: Protocol, fingerprint: Option<String>, remember: bool, password: PasswordBuffer }`
  (`Debug` by hand: every text redacted); `FormField` (closed): `Name`, `Server`, `Protocol`,
  `Username`, `AuthGroup`, `ReconnectTimeout`, `Password`; `validate(&FormBuffers) ->
  Result<(ProfileInput, Option<Password>), Vec<(FormField, &'static str)>>` runs each field
  through its 001 constructor on its own (`ProfileName`, `ServerUrl`, `Username`, `AuthGroup`,
  `ReconnectTimeout`; `Protocol` comes from the drop-down of `Protocol::ALL`) and, when Remember is
  on and the buffer is non-empty, `Password::parse` (004's rule), collecting **every** failing
  field (001's `ProfileFields::parse` stops at the first). `keychain_plan(...)` — closed table:

  | username changed | Remember now | typed | baseline stored | plan |
  | --- | --- | --- | --- | --- |
  | no | on | yes | any | `Set(p)` |
  | no | on | no | any | `Keep` |
  | no | off | — (cleared) | `Stored` | `Remove` |
  | no | off | — | `NotStored` / `Unknown` | `Keep` |
  | yes | on | yes | any | `Move { old, password: Some(p) }` |
  | yes | on | no | `Stored` | `Move { old, password: None }` |
  | yes | on | no | `NotStored` / `Unknown` | `DropOld { old }` |
  | yes | off | — | any | `DropOld { old }` |

  New Profiles have no old username: `Set(p)` when Remember on and typed, else `Keep`.
  `Set`/`Move{Some}` are the only plans holding a password, and both need Remember on.
- `password_buffer.rs` — `PasswordBuffer(SecretString)`: `as_str()`, `insert_text(&str,
  char_index) -> usize`, `delete_char_range(Range<usize>)`, `clear()`, `is_empty()`,
  `take() -> SecretString`; each edit builds the new `String` and drops the old `SecretString`
  (zeroized). `Debug` prints `PasswordBuffer([REDACTED])`. No `Clone`, `Display` or serde.
- `text.rs` — the fixed texts (closed tables, exhaustive `match` on 001's `Reason` and 004's
  `PasswordRule` inside core, so a new variant fails to compile):

  | field / reason | text |
  | --- | --- |
  | `Name` + `NotUnique` | `Another Profile has this name` |
  | any + `Empty` | `Required` (Server: `Enter a server`) |
  | any + `TooLong` | `Too long` (Name `At most 64 characters`, Username `At most 256 characters`, Auth group `At most 128 characters`, Server `Too long`) |
  | any + `ControlChar` | `Contains a control character` |
  | any + `Whitespace` | `Must not contain spaces` |
  | any + `LeadingDash` | `Must not start with "-"` |
  | any + `NotInList` | `Not an allowed value` |
  | `ReconnectTimeout` + `OutOfRange` | `Must be 10–3600 seconds` |
  | `ReconnectTimeout` + `BadFormat` | `Must be a whole number of seconds` |
  | other + `OutOfRange` / `BadFormat` | `Out of range` / `Bad format` |
  | `Scheme` | `Only https:// is allowed` |
  | `UserInfo` / `Query` / `Fragment` | `Must not contain "user@"` / `Must not contain "?"` / `Must not contain "#"` |
  | `EmptyHost` | `Enter a server` |
  | `BadHost` | `Not a valid host name or IP address` |
  | `UnclosedBracket` | `Missing "]"` |
  | `BadPort` | `Port must be 1–65535` |
  | `BadPath` | `The path holds a character that is not allowed` |
  | password `TooLong` / `LineBreak` / `Nul` / `InvalidUtf8` / `Empty` | `At most 1024 bytes` / `Must not contain a line break` / `Must not contain NUL` / `Not valid UTF-8` / `Required` |

  Banners (closed): read-only `Profiles are read-only: <LoadError Display>` (001's `LoadError`
  text names line and field, never a value) or `Profiles are read-only: the Profile folder could
  not be opened` (`Unavailable`); store refusals `Not saved: at most 100 Profiles`
  (`TooManyProfiles`), `Not saved: profiles.toml could not be written (<io kind>)` (`Io`),
  `Not saved: profiles.toml could not be written` (`Encode`), `Not saved: the Profile no longer
  exists` (`NotFound`); Keychain `<op text>: <error text>` with op texts `Password not saved`
  (`Set`), `Password not removed` (`Remove`), `Password not moved` (`Move`), `The old saved
  password could not be removed; it is retried on the next Save` (`RemoveOld`, no error
  suffix), `Saved session not removed` (`RemoveCookie`), `Password not forgotten` (Forget),
  `Profile deleted; its Keychain items could not be removed` (Delete) and error texts
  `the Keychain is locked` (`Locked`), `Keychain access denied` (`AccessDenied`), `Keychain
  error` (every other `CredentialError`). Note: `Changes apply on next connect`.
  New-Profile names: `New Profile`, then `New Profile 2`, `New Profile 3`, … the first whose
  `ProfileName::key` no listed Profile uses (bounded by `MAX_PROFILES + 1` tries).
- `tests.rs` — the reducer tests (T01–T25).

**`crates/core/src/ui_model/`** — `MenuId::Settings` enabled in every view;
`on_click(Settings)` → `[Effect::OpenSettings]` (new `Effect` variant); new
`UiModel::active_profile(&self) -> Option<ProfileId>` (the active id while busy, the same rule
the view uses).

**`crates/core/src/credentials/mod.rs`** — `CredentialStore::has_password` with the default
body (R4).

**Agent — `crates/agent/src/runtime/settings_worker.rs` (new).**

- `trait ProfileRepo: Send` — `reload`, `list`, `load_error`, `add`, `update`, `delete`,
  `duplicate` (001's signatures). Impls: `StoreRepo(ProfileStore)` (each method first calls
  `platform::debug_assert_off_main("profile store")`) and `UnavailableRepo` (every write →
  `StoreError::ReadOnly`, list empty, `read_only = Unavailable`).
- `WorkerCore { stale: BTreeSet<StaleItem> }` with `run(&mut self, job, &mut dyn ProfileRepo,
  &dyn CredentialStore) -> JobResult` — the rules, no thread (unit-tested). Order per job:
  - `Load`: `reload()` → list, read-only cause; for the list nothing else (statuses come per
    selection through `Status`).
  - `Status { id, username }`: `has_password`.
  - `Save`: retry `stale` → `add`/`update` (refusal → `SaveRefused`, no Keychain call) → plan:
    `Set`: `set(id, saved username)`; `Remove`: `delete(id, username)` (`NotFound` = done);
    `Move{Some(p)}`: `set(new)`, `delete(old)`, `delete_cookie`; `Move{None}`: `get(old)`,
    `set(new)`, `delete(old)`, `delete_cookie`; `DropOld`: `delete(old)`, `delete_cookie`
    (`NotFound` = done everywhere); a failed `get`/`set` stops the plan before any delete of
    `old` (R10) but still deletes the cookie; a failed `delete(old)` adds
    `StaleItem::Password(id, old)`; a failed `delete_cookie` adds `StaleItem::Cookie(id)` →
    `has_password(id, saved username)` → `Saved`.
  - `Duplicate(id)`: `duplicate(id)` only (no credential call).
  - `Delete(id)`: retry `stale` → `delete(id)` (refusal → `DeleteRefused`, no Keychain call) →
    `delete_all_for_profile(id)` (failure → `StaleItem::AllOf(id)`).
  - `Forget { id, username }`: retry `stale` → `delete(id, username)`, `delete_cookie(id)`.
  - Log lines (ids and kinds only): `settings_saved profile_id`, `settings_save_refused
    profile_id error=<StoreError Display>` (`FieldError` Display holds field + reason only),
    `settings_keychain_failed profile_id op error=<CredentialError Display>`,
    `settings_deleted profile_id`, `settings_forgot profile_id`.
- `SettingsWorker::spawn(repo: Box<dyn ProfileRepo>, creds: Arc<dyn CredentialStore>, sink:
  Arc<dyn UiSink>) -> io::Result<Self>` (thread `settings-worker`), `send(Job) -> bool`,
  `finish(self)` (drops the sender, joins: queued jobs run first, like the cookie keeper).

**Agent — `crates/agent/src/ui/settings_view.rs` (new).** `draw(ctx: &egui::Context, view:
&SettingsView, buffers: Option<&mut FormBuffers>) -> Vec<SettingsMsg>`: a `SidePanel` (list +
`+`/`Duplicate`/`Delete`, names `Label::truncate()`), a `CentralPanel` (each field: `ui.label`
then the widget `.labelled_by(label.id)`; errors under each field; the password `TextEdit` with
`.password(true)` over `SecretText<'_>(&mut PasswordBuffer)`, which implements
`egui::TextBuffer`; after it, `TextEditState::load` → `clear_undoer()` → `store` for the password
id), a top banner, `egui::Modal` for the prompt (default button gets focus: Return clicks it;
Escape → `Answer(Cancel)`); Return while a form field has focus and no prompt → `Save`.
`poll_ready_once` lives in `ui/mod.rs` (pure, tested).

**Agent — `crates/agent/src/platform/egui_window.rs` (new, thin; coverage-excluded like the rest
of `platform/`).** `EguiWindow::open(event_loop: &ActiveEventLoop, attrs: WindowAttributes,
proxy: EventLoopProxy<UserEvent>) -> Result<Self>`: creates the window hidden, the
`egui_winit::State` (+ `init_accesskit` with the proxy), the wgpu instance (Metal), surface from
`Arc<Window>`, adapter/device through `poll_ready_once` (R2), `egui_wgpu::Renderer`; `id()`,
`on_event(&WindowEvent) -> EventResponse`, `frame(|ctx| ...)` (run → tessellate → upload →
render pass → present → free textures; returns the repaint delay), `show()`, `focus()`
(`focus_window` + `platform::activate_app`). `platform/macos.rs` gains `activate_app()`
(`activateIgnoringOtherApps`, as `ask_quit` does).

**Agent — `crates/agent/src/ui/controller.rs`.** `ControllerDeps` gains `profile_repo:
Box<dyn ProfileRepo>`; `Controller::new` spawns the `SettingsWorker`. New fields `settings:
Option<SettingsState>`, `window: WindowWish` (`None` | `Show` | `Close`). `UiMsg` gains
`Settings(SettingsMsg)` (from the window) and `SettingsDone(JobResult)` (from the worker).
`Effect::OpenSettings` → state created if absent (its `Load` job sent), `window = Show` either
way (one instance: a second click only focuses). `SettingsDone(r)` → menu refresh first
(`self.profiles = r.list`, `model.set_profiles(entries, r.read_only.is_some())`), then the state
(if open). After every message the controller sends `Active(model.active_profile())` to the open
state when it changed. `SettingsEffect::Run(job)` → `worker.send(job)`; `CloseWindow` →
`settings = None`, `window = Close`. `Effect::Exit` drops `settings` with no prompt.
`take_window_wish()`, `settings_view()`, `settings_buffers()` for the tray. `shutdown` also
finishes the worker.

**Agent — `crates/agent/src/ui/tray.rs`.** `UserEvent` gains `AccessKit(accesskit_winit::Event)`
(+ `From`); its derive becomes `Debug` only (the accesskit event is not `Clone`/`Eq`; no code
compares `UserEvent`s). `TrayApp` gains `settings_window: Option<EguiWindow>`; after each
dispatch: `Show` → open (if `None`) or focus; `Close` → drop. `window_event` for that id →
`on_event`; `CloseRequested` → `UiMsg::Settings(CloseRequested)`; `RedrawRequested` → `frame`
with `settings_view::draw`, each returned message dispatched. `about_to_wait` folds egui's
repaint delay into the `ControlFlow` deadline. AccessKit action events → `on_event` of the window.

**`crates/agent/src/main.rs`.** Keeps the `open_at_startup()` result: `Ok(store)` →
`StoreRepo(store)`, `Err(_)` → `UnavailableRepo`, passed in `TrayOptions`.

### Threads

| Piece | Thread |
| --- | --- |
| winit loop, `TrayApp`, `Controller`, `SettingsState`, egui frame + wgpu present | main |
| `ProfileStore` I/O, every `CredentialStore` call of the window | `settings-worker` |
| Helper subscription / connect tasks | tokio runtime (unchanged) |
| cookie keeper | `cookie-keeper` (unchanged) |

### IPC messages

None new (Helper IPC unchanged). In-process: `UiMsg::Settings`, `UiMsg::SettingsDone`,
`UserEvent::AccessKit`.

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list | Default branch |
| --- | --- | --- | --- | --- | --- |
| G1 form → store (§8b 1) | By construction: `validate` builds the `ProfileInput` only from 001's constructors' accepted values and `Protocol::ALL`; the store re-parses (`ProfileFields::parse`). | Nothing reaches `add`/`update` that 001 refuses. | Protects against hostile text in any field; not against an external edit of `profiles.toml` (001 Known limit 1). | Values each 001 constructor accepts; protocol from `Protocol::ALL` only. | Any `Err` from a constructor → error under that field, no `Job` (`validate` returns `Err` when any field fails). Test T03 with a test-defined shape (`"zz-test-011-host\u{7}"`) not in 001's tables. |
| G2 password field (§8b 2) | By construction: `KeychainPlan::Set`/`Move{Some}` are built only in the `Remember on` rows of `keychain_plan`; the typed text lives only in `PasswordBuffer` (redacted `Debug`, zeroized on drop); `Password::parse` (004) refuses CR/LF/NUL/oversize. | `set` runs only for a Save with Remember on; the typed password is in no `Debug`, log or error. | Leak via `Debug`/logs/errors, storing without consent; not the egui undoer/IME transient copies (Known limit 3, undoer cleared per frame). | Plans `Keep`, `Set`, `Remove`, `Move`, `DropOld` (exhaustive `match` in the worker). | Any row not in the table's Remember-on rows yields a plan with no password; T08 asserts all 8 Remember-off combinations give no `Set`/`Move{Some}`; T30 on the worker. |
| G3 delete (§8b 3) | By construction: `Job::Delete(id)` → `delete_all_for_profile(id)` with that `id` only (004's `belongs_to` 37-byte prefix rule). | Delete never removes another Profile's items. | Two Profiles sharing a username; a username shaped like `<other uuid>:x` (004 already tests). | Accounts with prefix `"<id>:"`. | Every other account is skipped by `belongs_to`; T34 with two Profiles sharing a username. |
| G4 read-only | By construction: `buffers_mut()` returns `None` and every `SettingsView` flag is `false` while `read_only` is `Some`; the store refuses writes in `ReadOnly` (001). | No edit while the store is read-only. | A store that failed to load. | — | Messages that start jobs are dropped while read-only (T12). |

## Test Table

`status`: `planned` until the build runs them. Core tests in `crates/core/src/settings_model/tests.rs`
unless noted; agent unit tests in their module; `settings_flow` = `crates/agent/tests/settings_flow.rs`
(controller + real worker thread + fake repo + `MemoryCredentialStore`/recording fake + the
existing fake Helper); `settings_view` = kittest tests in `crates/agent/src/ui/settings_view.rs`.

| source | test | red / green assertions | status |
| --- | --- | --- | --- |
| AC1 FR-MENU-002, R12 | T26 `ui_model::tests::settings_item_enabled_and_opens` | `view().item(Settings) == Some((true,false,"Settings…"))` for `Starting`, `Down`, `Idle`, `Connected`, pending click; `on_click(Settings) == [OpenSettings]`; quitting → `[]`. Red today: item disabled, click `[]`. | planned |
| AC1 | T40 `settings_flow::settings_click_opens_one_window` | 1st `menu("settings")` → `take_window_wish() == Show`, one `Load` job ran; type in Name; 2nd click → `Show`, buffers keep the typed name, still one `Load`. | planned |
| AC2 | T01 `add_defaults_and_selects` | `Add` → selected `New`, name `New Profile`, protocol `Anyconnect`, no `Run`; with `new profile` listed → `New Profile 2`; with `New Profile` + `NEW PROFILE 2` → `New Profile 3`; no job until `Save`. | planned |
| AC3, §13-1 | T41 `settings_flow::add_fill_save_refreshes_menu` | `+`, fill, `Save` → repo `list()` holds the name; a `UiMsg::SettingsDone` passed through the sink; controller `view()` has a Profile item with that label. | planned |
| AC3, §13-1 | T02 `save_valid_new_emits_one_job` | `Save` → exactly `[Run(Save{New, input == expected ProfileInput, Keep})]`; second `Save` while busy → `[]`. | planned |
| AC3, §13-2, §8b G1 | T03 `refused_shapes_write_nothing` (table) | each 001 shape (`CONTROL_CHARS` in name/username/auth_group, `LEADING_DASH` in username/auth_group, `REFUSED_URLS` + `refused_long_urls()` in server, name 65 chars, username 257, auth group 129, timeout `9`, `3601`, `abc`, `1.5`, ` 30`, `-5`, test-defined `zz-test-011-host\u{7}`) → `Save` returns `[]`, `errors` == `[(field, table text)]`; boundaries name 64, username 256, auth group 128, timeout `10` and `3600` → a `Save` job. | planned |
| AC3 | T04 `every_failing_field_shown` | Name empty + Server empty → errors `[(Name,"Required"),(Server,"Enter a server")]`, no job. | planned |
| AC3 (store side) | T29 `worker::store_refusal_zero_keychain_calls` | for `Invalid`, `Io`, `ReadOnly`, `TooManyProfiles`, `NotFound`: result `SaveRefused(e)`, credential call log `[]`, repo list unchanged. | planned |
| §8 case-only name | T05 `name_not_unique_text` | `Worker(SaveRefused(Invalid(Name,NotUnique)))` → errors `[(Name,"Another Profile has this name")]`, still dirty. Plus T38b: real store with `Work` + update other to `WORK` → `SaveRefused(Invalid(name, NotUnique))`. | planned |
| AC4, §13-3 | T06 `duplicate_selects_copy` + T35 `worker::duplicate_no_credential_call` | `Duplicate` → `[Run(Duplicate(id))]`; worker: new id ≠ old, name `Work copy`, credential log `[]`; reducer selects the copy. | planned |
| AC5, §13-4 | T07 `delete_confirm_flow` | `DeleteClicked` → prompt text exactly `Delete "Work"? Its saved password is removed too.`, no job; `Cancel` → no prompt, no job; `Confirm` → `[Run(Delete(id))]`; active selected → `view.delete == false`, tooltip `Disconnect first`, `DeleteClicked` → `[]`. | planned |
| AC5, §13-4, §8b G3 | T34 `worker::delete_isolated_to_its_profile` | P1, P2 share username `shared`, each with password + cookie; `Delete(P1)` → log `[repo.delete(P1), delete_all_for_profile(P1)]`; P2 `get` and `get_cookie` `Ok`; P1 `NotFound` both. | planned |
| AC6, §13-5, §8b G2 | T08 `keychain_plan_table` | each row of the closed table → its plan; all 8 Remember-off combinations → no `Set`/`Move{Some}`. | planned |
| AC6, §13-5 | T28 `worker::set_then_status` / T30 `worker::remember_off_never_sets` | `Save + Set` → log `[add, set(new_id,u), has_password]`, `status Stored`; `Remove` → `[update, delete(id,u), has_password]` (no `delete_cookie`, no `set`); `Keep`/`DropOld` → no `set`. | planned |
| AC6 never shows value | T51 `settings_view::password_masked_undo_cleared` | after typing `PLANTED-pw-011` into Password: AccessKit node of Password has role `PasswordInput` and its value lacks the planted text; `TextEditState` undoer for that id has no undo point; with `Stored` the hint is `••••••••` and the buffer empty. | planned |
| §8b G2 password rule | T09 `password_rule_errors` | `a\rb`, `a\nb`, `a\0b`, 1025 × `a` → no job, `(Password, text)`; 1024 × `a` → `Set`. | planned |
| AC7, §13-5 | T10 `forget_flow` + T36 `worker::forget_calls` | `ForgetClicked` (Stored) → prompt; `Confirm` → `[Run(Forget{id,u})]` with no Save and dirty edits kept; worker log `[delete(id,u), delete_cookie(id)]`; `NotFound` → `Ok`; `Locked` → `Forgot{Err(Locked)}` → banner `Password not forgotten: the Keychain is locked`. | planned |
| AC8, §13-6 | T14 `username_change_plans` + T31 `worker::move_calls` | plans per table; worker `Move{None}` → `[update, get(u), set(v), delete(u), delete_cookie, has_password]`; `Move{Some}` → `[update, set(v), delete(u), delete_cookie, has_password]`; memory store: old account `NotFound`, new `Ok`. Failed `get` → no `delete(u)`, `delete_cookie` still called, banner `Password not moved: …`. | planned |
| §8 half-way move | T32 `worker::half_move_retried` + T25 `half_move_banner` | `delete(u)` → `Other(-1)` → `Failed{RemoveOld}`, banner `The old saved password could not be removed; it is retried on the next Save`; next `Save` (any Profile) first call `delete(id,u)`; `Ok`/`NotFound` → stale empty. | planned |
| AC9, §13-7 | T11 `unsaved_prompt_matrix` + T24 | dirty + `CloseRequested` → `Unsaved{Close}`; `Cancel` → no effect, buffers same; `Discard` → `[CloseWindow]`; `Save` valid → job, then `Saved` → `[CloseWindow]`; `Save` invalid → errors, no close; same for `Select(other)` (Discard → other's buffers) and `Add` with a dirty new draft; clean + close → `[CloseWindow]`. | planned |
| AC10, §13-8 | T12 `read_only_disables_everything` + T49 `settings_view::read_only_nodes_disabled` | `read_only = Load(UnknownKey{line 3, key Some("zz_marker_key")})` → every flag `false`, `buffers_mut() == None`, `Save`/`Add`/… → `[]`, banner == `Profiles are read-only: ` + LoadError Display; T38 real store: a file with `server_url = "http://MARKERHOST.example"` → banner contains `server_url`, not `markerhost` (case-insensitive); kittest: every Button/TextInput/CheckBox/ComboBox node `is_disabled()`. | planned |
| AC11, §13-10 | T15 `debug_redacts_typed_password` + T45 `settings_flow::no_password_in_logs` | `{state:?}`, `{state:#?}`, `{view:?}`, `{job:?}` lack `PLANTED-pw-011` and the planted username; `capture_logs()` over add + type + Save + Locked set + move + Forget lacks both. | planned |
| AC12 (debug check) | T57 `off_main_thread` (extended) | in debug, each `StoreRepo` method and `LazyStore::has_password` on the real main thread panics with `profile store on the main thread` / `keychain on the main thread`. | planned |
| §13-9 Keychain Locked | T13 `keychain_locked_on_save` + T33 `worker::locked_set` | worker: `set` → `Locked` → `Saved{status NotStored, keychain Failed{Set,Locked}}`, profile in repo; reducer: banner `Password not saved: the Keychain is locked`, `remember == false`, buffer empty. `AccessDenied` → `… Keychain access denied`. | planned |
| §13-11 UI thread | T43 `settings_flow::stalled_store_and_keychain_keep_frames` | repo gate held: `Save` sent, worker entered; 20 × (`handle(Tick)` + kittest `run()` of `draw`) all return; then the same with the credential gate held on `set`; gates opened → `SettingsDone` arrives. No sleeps. | planned |
| §13-12 a11y | T47 `settings_view::every_control_labelled` + T48 `tab_order` | walk the AccessKit tree: every node with role `Button`, `TextInput`, `PasswordInput`, `CheckBox`, `ComboBox` has a non-empty label; labels present: `Add Profile`, `Duplicate`, `Delete`, `Name`, `Server`, `Protocol`, `Username`, `Auth group`, `Reconnect timeout (seconds)`, `Server fingerprint`, `Clear`, `Remember password`, `Password`, `Forget password`, `Save`, `Revert`; Tab from Name visits `Server, Protocol, Username, Auth group, Reconnect timeout (seconds), Clear, Remember password, Password, Forget password, Save, Revert` in order. | planned |
| §4c Return/Escape | T50 `settings_view::return_saves_escape_cancels` | Name focused + Enter → messages contain `Save`; prompt open + Escape → `Answer(Cancel)`; prompt open + Enter → `Answer(Save)` / `Answer(Confirm)`. | planned |
| §13-13 OS state quit | T19 `agent_quit_discards` + T44 `settings_flow::quit_with_window_open` | dirty window, menu `quit` while idle → `Control::Exit(0)`, fake `ask_quit` count 0, repo `update` count 0. | planned |
| §4c store read-only while open | T12b `read_only_arrives_while_open` | open writable, then a `Worker` result with `read_only Some` → every flag `false`; `SaveRefused(ReadOnly)` → same. | planned |
| §8 100 Profiles | T16 `controls_states_table` | 99 Profiles → `add`, `duplicate` true; 100 → false, tooltips `At most 100 Profiles`; no selection → `duplicate`, `delete` false; clean → `save`, `revert` false; Remember off → `password` false; `NotStored` → `forget` false; `Unknown` → `forget` true. | planned |
| §8 stale menu click | T42 `settings_flow::deleted_profile_click_does_nothing` | delete P1 in Settings → menu has no P1 item; `menu("profile:P1")` → fake Helper receives no `Connect`, status line unchanged. | planned |
| §8 long names | T52 `settings_view::long_name_truncated` | 64-char name: list row rect width ≤ side panel width; Name field node value == full name. | planned |
| §2 active note | T17 `active_note` + T46 `settings_flow::active_profile_note_and_delete` | selected == active → note `Changes apply on next connect`; after Helper `Connected P1` → Settings view for P1 `delete == false`. | planned |
| R14 busy | T18 `busy_drops_job_messages` | while busy: `Select`, `Add`, `Duplicate`, `DeleteClicked`, `ForgetClicked`, `Save` → `[]`. | planned |
| §2 Revert / Clear | T22 `revert_restores_baseline`, T23 `clear_fingerprint_saves_none` | Revert → buffers == baseline, errors `[]`, password empty; Clear → dirty, `input.server_fingerprint == None`. | planned |
| text tables | T21 `field_texts_closed` | every `Reason` value × every `FormField` → non-empty text; spot rows of the table above exact. | planned |
| PasswordBuffer | T20 `password_buffer_edits` | insert at char index in `"aé"`, delete range, clear, take; `Debug` == `PasswordBuffer([REDACTED])`. | planned |
| R4 | T39 `credentials::has_password_default_table`, T55 `keychain_store::has_password_items` (throwaway keychain), T56 lazy forward | default: `Ok`→`true`, `NotFound`→`false`, `InvalidInput`→`true`, `Locked`→`Err(Locked)`; keychain: none `false`, after `set` `true`, other username `false`, cookie only `false`. | planned |
| R2 | T54 `ui::poll_ready_once_cases` | `ready(7)` → `Some(7)`; `pending()` → `None`. | planned |
| R5 | T37 `worker::unavailable_repo`, T38 `worker::real_store_read_only` | `UnavailableRepo`: every job → `read_only Unavailable`, refusals `ReadOnly`, credential log `[]`; real store with a bad file: file bytes unchanged after `Save`. | planned |
| §9b 009 menu | T26 (above) + updated `assert_fixed_tail`, `menu_id_parse_closed` | `Settings…` enabled in the fixed tail; `Settings` click → `[OpenSettings]`. | planned |
| §9b one loop / tray_quit | T58 `tray_quit` (existing) | still exits 0 with `tray-ready`. One loop by construction: `platform::event_loop()` is the only `EventLoop` builder; `EguiWindow::open` takes `&ActiveEventLoop`. | planned |
| §9b new crates | T59 `make security` | exit 0 with the new crates (R3 exception). | planned |
| §9b idle RSS (017) | N/A — 017 measures it; the window is dropped on close (`settings_window = None`), so no window, surface or device exists while idle. | | N/A — 017 owns the measurement |
| §11 QA VoiceOver | N/A — human QA run (§11); T47/T48 cover labels and order in tests. | | N/A — human QA |

## Threat & Probe Matrix

| # | Probe | Expected | Test |
| --- | --- | --- | --- |
| P1 | Type a password, turn Remember off, Save | no `set`; buffer cleared | T08, T30 |
| P2 | Password with CR / LF / NUL / 1025 bytes | field error, no job, store unchanged | T09 |
| P3 | Double Save (two clicks in one frame / while busy) | one job | T02, T18 |
| P4 | Store refuses (`Io`, `ReadOnly`, `NotUnique`) after the user typed a password | zero Keychain calls | T29 |
| P5 | Two Profiles share a username; delete one | other's items intact | T34 |
| P6 | Username change; delete(old) fails | banner; retried next Save; `NotFound` clears it | T32 |
| P7 | Username change; get(old) fails | old kept; cookie deleted; banner | T31 |
| P8 | Keychain `Locked` on set of a new Profile | Profile saved, checkbox off, banner | T13, T33 |
| P9 | Store becomes read-only while the window is open | all controls disabled, jobs dropped | T12b |
| P10 | Stalled store / Keychain | frames continue | T43 |
| P11 | Quit with dirty window | exit 0, no prompt, no save | T44 |
| P12 | Delete in Settings, then a stale menu click | nothing sent | T42 |
| P13 | Planted password in `Debug`/logs/AccessKit/undo | absent | T15, T45, T51 |
| P14 | Settings clicked twice | one window, state kept | T40 |
| P15 | 100 / 99 Profiles | `+`/Duplicate disabled / enabled | T16 |
| P16 | Unknown store/credential error kinds (`Other(n)`, `Encode`, `NotFound(id)`) | the closed banner texts, no value | T13, T29 |
| P17 | A field shape no 001 table lists (test-defined) | refused by the 001 constructor, field error | T03 |

State matrix (security_sensitive): entry points × states — `Save`/`Delete`/`Forget`/`Duplicate`
× {writable, read-only, busy, active Profile selected, no selection} — rows T07, T10, T12, T12b,
T16, T18 cover each cell (Delete × active: disabled; Forget × active: allowed, Known limit 8;
Save × active: allowed with the note).

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `profiles::open_at_startup` (main, before the loop) | reads `profiles.toml` | yes: the store it opens is the one moved to the worker; no other writer in the Agent | T38 |
| Connect task (`connect_task`, 009) | reads the Profile list and `get` password | yes: `self.profiles` replaced on every `SettingsDone` before a click is handled | T42 |
| Cookie keeper (008) `set_cookie` / `delete_cookie` | writes the Session cookie item | partly: Delete is disabled for the active Profile, so no cookie is issued for a deleted one; Forget / username change while connected | Known limit 8 |
| 013 (future) writes `server_fingerprint` | same store rows | N/A — 013 not merged; it must go through the worker | Doc fixes row for 013 (orchestrator) |
| External edit of `profiles.toml` | same file | no (001 Known limit 1); `Load` on open re-reads | Known limit 2 |
| Menu `UiModel::set_profiles` | menu Profile list | yes: called on every `SettingsDone` | T41, T42 |

## Outbound order

- Save: the whole form is validated (`validate`) before any job; the worker calls the store
  first, and a refusal returns before the first Keychain call (T29). Keychain errors each map
  to a closed banner (`Locked`, `AccessDenied`, other) and a `KeychainOp` (T13, T25, T31, T33).
- Delete: store delete first; refusal → no `delete_all_for_profile` (T34, T29-style row in T37).
- Forget: Keychain only, no store write.
- No jobs with deadlines (N/A for job waits).

## Known limits

1. egui windows look less native than AppKit (ADR 0002).
2. An external edit of `profiles.toml` while the window is open is overwritten on Save (001
   Known limit 1); opening the window re-reads the file.
3. egui keeps transient plaintext copies of typed text (input events, the TextEdit undoer before
   it is cleared each frame) that are freed without zeroizing; process memory only.
4. The retry set of failed Keychain deletes lives in the Agent process; after a quit the orphan
   item stays until the Profile is deleted (`delete_all_for_profile`).
5. A failed move (`get(old)`/`set(new)`) leaves the password under the old username; it is
   unused until the username is changed back or the Profile is deleted.
6. A directory-fsync failure after the rename (001 `AfterRename`) reports `Not saved` though
   the file was replaced; the Keychain steps are skipped and the next Save repeats them.
7. Delete is checked against the active Profile when confirmed; a Connect chosen from the menu
   in the moment before the worker runs can start a Tunnel for a Profile being deleted (the menu
   then shows 009's `Disconnect` item for the unknown Profile).
8. Forget or a username change while the Profile's Tunnel is up: a Session cookie the Helper
   issues later in that connection is stored again by the cookie keeper.
9. Unverified constant: wgpu's native adapter/device futures are ready on first poll; if not,
   the window does not open (`settings_window_failed`, reason `gpu_not_ready`).
10. A Keychain prompt during a job keeps the form disabled until it returns (frames continue).

These go into the task doc's §8 (orchestrator: Doc fixes row DF10).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| DF1 `crates/core/src/ui_model/action.rs:22` | `` /// `Settings…` (disabled until 011). `` | `` /// `Settings…`: opens the Settings window (task 011). `` |
| DF2 `crates/core/src/lib.rs:8` | `([`tunnel`]), and the menu-bar view model ([`ui_model`]).` | `([`tunnel`]), the menu-bar view model ([`ui_model`]) and the Settings window's view model ([`settings_model`]).` |
| DF3 `crates/agent/src/profiles.rs:4-5` | `Store and directory calls are synchronous file I/O: the Agent runs them once at start-up, before the event loop.` | `Store and directory calls are synchronous file I/O: the Agent opens the store at start-up, before the event loop; later reads and writes run on the `settings-worker` thread (task 011).` |
| DF4 `crates/agent/src/runtime/lazy_store.rs:10` | `Each of its seven methods` | `Each of its eight methods` |
| DF5 `crates/agent/src/lib.rs:1-4` | `…opens the logs and quits, rendered from `ocui_core::ui_model`)…` | add `and opens the Settings window (egui on the same loop, task 011)` |
| DF6 `crates/agent/src/ui/mod.rs:1-2` | `The menu-bar UI: the controller over `ocui_core::ui_model`, the template icons, and the tray rendered from them.` | `…, the tray rendered from them, and the Settings window's egui view.` |
| DF7 `docs/01-technical-specs/07-coding-standards/app.md:10` | `` `eframe`/`egui` for windows `` | `` `egui` for windows (`egui-winit` + `egui-wgpu` on the Agent's own winit loop; `eframe` owns its loop, so the Agent doesn't use it) `` |
| DF8 `docs/01-technical-specs/01-architecture/architecture.md:5,12` | `eframe/egui windows` | `egui windows` |
| DF9 `docs/01-technical-specs/07-coding-standards/app.md` _Layout_ `crates/core/` row | `state machines (incl. the menu view model)` | `state machines (incl. the menu and Settings view models)` |
| DF10 task doc §8 _Known limits_ (orchestrator) | items 1–2 | add Known limits 3–10 above |
| DF11 task doc §4c Accessibility (orchestrator) | `eframe's \`accesskit\` feature` | `egui-winit's \`accesskit\` feature` |
| DF12 `deny.toml` `[licenses]` | `exceptions = []` | one entry: `epaint_default_fonts` allows `OFL-1.1`, `Ubuntu-font-1.0` (R3) |
| DF13 new `docs/01-technical-specs/01-architecture/decisions/0004-egui-default-fonts-licence.md` | — | ADR (R3), and a 1-line amendment to ADR 0002: "Built with egui-winit + egui-wgpu on the Agent's loop (task 011): eframe owns its event loop." |
| DF14 `crates/core/src/credentials/mod.rs` trait docs | 7 methods | add `has_password` doc (R4) |
| DF15 `CLAUDE.md:19`, `AGENTS.md:11` (keel-generated; orchestrator) | `eframe/egui windows` | `egui windows` |

Searches: `grep -rn "eframe"` (repo, minus `.keel`, task logs), `grep -rn "disabled until 011"`,
`grep -rn "seven methods"`, `grep -rn "once at start-up"`, `grep -rn "Settings" crates
docs/01-technical-specs`.

## Step-by-Step Instructions

1. Workspace deps (`Cargo.toml`): `egui = { version = "0.37.0", default-features = false,
   features = ["default_fonts"] }`, `egui-winit = { version = "0.37.0", default-features =
   false, features = ["accesskit", "clipboard"] }`, `egui-wgpu = { version = "0.37.0",
   default-features = false }`, `wgpu = { version = "30", default-features = false, features =
   ["metal", "wgsl", "std"] }`, `accesskit_winit = "0.34"`; dev `egui_kittest = { version =
   "0.37.0", default-features = false }`. Agent takes them (macOS target for wgpu/egui-wgpu/
   egui-winit/accesskit_winit; `egui` and `egui_kittest` plain). `deny.toml` exception + ADR
   0004 (DF12, DF13). Run `make security` early.
2. Core: `credentials::CredentialStore::has_password` + T39.
3. Core: `settings_model/{mod,form,password_buffer,text,tests}.rs` — tests T01–T25 first (red),
   then the reducer.
4. Core: `ui_model` — `Effect::OpenSettings`, enabled item, `active_profile`; update existing
   tests; T26, T27.
5. Agent: `runtime/settings_worker.rs` (trait, repos, `WorkerCore`, thread) — T28–T38 first.
6. Agent: `platform/keychain.rs` `has_password` override + T55; `lazy_store.rs` forward + T56;
   `off_main_thread.rs` T57.
7. Agent: `ui/settings_view.rs` (`draw`, `SecretText`) + kittest T47–T52; `ui/mod.rs`
   `poll_ready_once` + T54.
8. Agent: `platform/egui_window.rs`, `platform/macos.rs::activate_app`.
9. Agent: controller + tray + main wiring; `tests/settings_flow.rs` T40–T46.
10. Doc fixes DF1–DF9, DF12–DF14.
11. Quick runs: clippy + fmt + nextest filtered to `settings`, `ui_model`, `credentials`,
    `keychain_store`, `lazy_store`, `off_main_thread`, `tray_quit`, `menu_flow` (existing tests
    of changed code); `make security`; claims scan.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G4 each with threat line, allow-list, default branch and test (T03 test-defined shape; T08 all Remember-off rows; T34; T12). §8b 1–3 mapped to G1–G3. |
| 2 Kinds | pass | Closed lists: `SettingsMsg`, `PromptChoice`, `Prompt`, `After`, `SettingsEffect`, `Job`, `KeychainPlan`, `Outcome`, `KeychainOp`, `PasswordStatus`, `ReadOnlyCause`, `StaleItem`, `FormField`; texts by exhaustive `match` on `Reason`/`PasswordRule` (in core, where `#[non_exhaustive]` doesn't force a wildcard); unlisted `CredentialError` → `Keychain error`; unlisted `StoreError` variants: `StoreError` is `#[non_exhaustive]` but matched inside core → exhaustive. |
| 3 Locks | N/A — no new lock; the worker serialises jobs on one thread; the Keychain adapter's process lock (004) is unchanged. | |
| 4 Tests | pass | every AC (12), §8 (6 cases), §8b (3), §9b (4), §13 (13 lines) has a row; human-only lines (VoiceOver QA, idle RSS) are `N/A` with reasons. |
| 5 Known limits | pass | 10 items, each tied to a probe or sibling row; DF10 carries them to §8. |
| 6 Siblings | pass | `grep -rn "ProfileStore::open\|open_at_startup\|\.add(&\|\.update(\|\.duplicate(" crates/agent` → only `profiles.rs` + `main.rs`; `grep -rn "set_cookie\|delete_cookie\|delete_all_for_profile" crates/agent/src` → `cookies.rs`, `keychain.rs`, `lazy_store.rs`; each a row above. |
| 7 Doc fixes | pass | searches listed under _Doc fixes_; 15 rows. |
| 8 Outbound order | pass | store before Keychain; refusal → zero Keychain calls (T29); every Keychain error kind → closed banner. |
| 9 Stale text | pass | no "open decision" left: R1–R15 each state what is built; no other language's test idioms. |
