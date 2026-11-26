# 021 — development plan

Task: [Desktop] Open at login from Settings · branch `task/021-open-at-login-from-settings` ·
run: quick · not security_sensitive · plan review: yes.

## Decisions for plan review

| #  | Question | Built | Why | Rows |
| -- | -------- | ----- | --- | ---- |
| D1 | `objc2-service-management` 0.3.2 exposes `SMAppService` only as `unsafe fn` (`mainAppService`, `registerAndReturnError`, `unregisterAndReturnError`, `status`, `openSystemSettingsLoginItems`); the workspace sets `unsafe_code = "forbid"`, which no inner `allow` can lift | Workspace `[workspace.lints.rust] unsafe_code` goes `forbid` → `deny`. Every crate root that has no FFI gets `#![forbid(unsafe_code)]` so nothing changes for it: `crates/core/src/lib.rs` and `crates/test-support/src/lib.rs` (already there), `crates/helper/src/lib.rs`, `crates/helper/src/main.rs`, `crates/agent/src/main.rs`, `crates/test-support/src/bin/fake-openconnect.rs` (added). In `crates/agent/src/lib.rs` (deny) the only `#[allow(unsafe_code, reason = …)]` items are the five calls in `platform/login_item.rs`, each an `unsafe {}` block of one call with a `// SAFETY:` comment. Rejected: `smappservice-rs` / `servicemanagement-rs` (small third-party wrappers, `unsafe` inside them anyway, a new supply-chain owner); `objc2::msg_send!` (also `unsafe`, untyped); AppleScript `System Events` login items (not `SMAppService`, needs Automation consent). The PR description flags the `unsafe` (app.md _`unsafe`_). | §10 names the crate; smallest `unsafe` surface; the `forbid` stays where it holds today | T29, T30, T31 |
| D2 | "Toggled quickly twice → calls serialized; the final status wins" | Two layers. (a) The model keeps at most one register/unregister in flight per window; a click while one runs sets `wanted` (the last click wins); when the result comes, a `wanted` that differs from the read-back sends the next call. (b) All calls run on one dedicated thread fed by one `mpsc` channel, so two calls can never overlap even across windows. While a call runs the checkbox shows the user's intent; after the last result it shows the read-back status. A failed call drops `wanted` (no retry loop). | bounded (≤1 queued intent), serialized by construction | T10, T20, T22 |
| D3 | Same worker as Settings' store/Keychain jobs or its own? | Its own thread `login-item-worker` (`runtime::login_item_worker`), so a slow `register()` never holds a Profile Save and a Keychain prompt never holds the checkbox. | independence, simple FIFO | T19, T23 |
| D4 | A result of a call sent by an earlier window reaching a newly opened one | Each window's login-item model takes a fresh `WindowEpoch` (`WindowEpoch::next()`, a process-wide `AtomicU64`); each request carries it and the worker echoes it; the model applies a result only when `epoch` equals its own **and** `job` equals its in-flight job; anything else is ignored. | explicit, no ordering argument needed | T11, T25 |
| D5 | `register()` of a registered item returns `kSMErrorAlreadyRegistered` (12); `unregister()` of an unregistered one `kSMErrorJobNotFound` (6) | The worker counts exactly these two pairs (Register+12, Unregister+6) as done; every other error is shown. The status is read back after every call, so the checkbox is right either way. | the user asked for the state macOS already has | T3 |
| D6 | Where the `General` section sits | `Panel::top("settings_general")` drawn first: heading `General`, the checkbox, the note, the button, the inline error — above the banner, the Profile list and the editor (so first in Tab order). | §2 "above the Profile list" | T15, T16 |
| D7 | A raw `SMAppServiceStatus` outside 0..=3 (a future macOS value) | Parsed in core (`LoginItemStatus::from_raw`) to `Err(UnknownStatus(n))`: checkbox unchecked and disabled, inline `Open at login status not recognised (code n)`. | default branch refuses | T1, T4 |
| D8 | `Open Login Items…` thread | Runs on the same login-item worker (an XPC call to System Settings); it sends no result; the status is not re-read after it (Known limit 2). | §4c threads | T8, T26 |

## Architecture & Design

### Modules and types

**OS-neutral core** (`crates/core`, no OS crate, `#![forbid(unsafe_code)]`):

- `crates/core/src/login_item.rs` (new; `pub mod login_item;` in `lib.rs`, not `cfg(unix)`):
  - `pub enum LoginItemStatus { Enabled, NotRegistered, RequiresApproval, NotFound }` (closed,
    `SMAppService.Status`); `pub fn from_raw(raw: isize) -> Result<Self, UnknownStatus>`:
    `0 → NotRegistered`, `1 → Enabled`, `2 → RequiresApproval`, `3 → NotFound`, every other
    value `→ Err(UnknownStatus(raw))`. `pub const fn is_on(self) -> bool`: `Enabled |
    RequiresApproval → true`, `NotRegistered | NotFound → false`.
  - `pub struct UnknownStatus(pub isize)`.
  - `pub enum LoginItemError { AlreadyRegistered, JobNotFound, LaunchDeniedByUser,
    InvalidSignature, Other(isize) }`; `pub const fn from_code(code: isize) -> Self`: `12, 6, 11,
    3` → the named four; every other code → `Other(code)`.
  - `pub trait LoginItem: Send + Sync { fn status(&self) -> isize; fn register(&self) ->
    Result<(), LoginItemError>; fn unregister(&self) -> Result<(), LoginItemError>; fn
    open_login_items(&self); }` — the port; the Agent's `platform/` implements it, tests fake it.
  - `pub enum LoginItemJob { Read, Register, Unregister, OpenLoginItems }`.
  - `pub struct WindowEpoch(u64)` + `pub fn next() -> Self` (`static NEXT: AtomicU64`,
    `fetch_add(1, Relaxed)`).
  - `pub struct LoginItemRequest { pub epoch: WindowEpoch, pub job: LoginItemJob }`.
  - `pub struct LoginItemResult { pub epoch, pub job, pub call: Result<(), LoginItemError>,
    pub status: Result<LoginItemStatus, UnknownStatus> }`.
  - `pub fn run(item: &dyn LoginItem, req: LoginItemRequest) -> Option<LoginItemResult>` (the
    worker's rules, no thread): `Read` → `status`; `Register` → `register()` (`AlreadyRegistered`
    → `Ok`) then `status`; `Unregister` → `unregister()` (`JobNotFound` → `Ok`) then `status`;
    `OpenLoginItems` → `open_login_items()`, `None`.
- `crates/core/src/settings_model/general.rs` (new): `pub struct LoginItemModel { epoch, read:
  Read, in_flight: Option<LoginItemJob>, wanted: Option<bool>, error: Option<LoginItemError> }`
  with `enum Read { Reading, Known(LoginItemStatus), Unknown(UnknownStatus) }`.
  - `new() -> (Self, LoginItemRequest /* Read */)`, `in_flight = Some(Read)`.
  - `on_set(on) -> Option<LoginItemRequest>` — allow-list of states that send a call: `read ==
    Known(Enabled | NotRegistered | RequiresApproval)`, `in_flight == None`, `on != is_on` →
    `Register`/`Unregister`, `error = None`. `in_flight == Some(Register | Unregister)` and a
    toggleable status → `wanted = Some(on)`, nothing sent. Every other state (`Reading`,
    `NotFound`, `Unknown`, `in_flight == Some(Read)`) → `None`, nothing changes.
  - `on_open_login_items() -> Option<LoginItemRequest>`: only `Known(RequiresApproval)`.
  - `on_result(r) -> Option<LoginItemRequest>`: applied only when `r.epoch == self.epoch &&
    Some(r.job) == self.in_flight`; otherwise ignored (returns `None`, nothing changes). Applied:
    `in_flight = None`, `read` from `r.status`; `Err(e)` → `error = Some(e)`, `wanted = None`;
    `Ok` → `error = None`, then `wanted.take()` that differs from the new `is_on` on a toggleable
    status → the next call (as `on_set`).
  - `view() -> GeneralView` (table below).
- `crates/core/src/settings_model/text.rs`: `OPEN_AT_LOGIN = "Open at login"`, `GENERAL =
  "General"`, `NEEDS_APPROVAL = "Needs approval in System Settings → Login Items"`,
  `INSTALLED_ONLY = "Available in the installed app only"`, `OPEN_LOGIN_ITEMS = "Open Login
  Items…"`, `pub fn login_item_error_text(LoginItemError) -> String` (closed table:
  `LaunchDeniedByUser → "Open at login was not changed: denied in System Settings → Login
  Items"`; `InvalidSignature → "Open at login was not changed: the app's code signature is not
  valid"`; `AlreadyRegistered → "… (error 12)"`, `JobNotFound → "… (error 6)"`, `Other(n) →
  "Open at login was not changed (error n)"`), `pub fn unknown_status_text(UnknownStatus) ->
  String` = `"Open at login status not recognised (code n)"`.
- `crates/core/src/settings_model/mod.rs`: `SettingsState` gains `login: LoginItemModel`;
  `SettingsMsg` gains `SetOpenAtLogin(bool)`, `OpenLoginItems`, `LoginItemDone(LoginItemResult)`;
  `SettingsEffect` gains `LoginItem(LoginItemRequest)`; `SettingsView` gains `general:
  GeneralView { checked, enabled, note: Option<&'static str>, open_login_items: bool, error:
  Option<String> }`; `SettingsState::new` returns `[Run(Load), LoginItem(Read)]`; the three
  filters place the new variants (exhaustive `match`):

  | message | busy | read-only | prompt open |
  | --- | --- | --- | --- |
  | `SetOpenAtLogin(_)`, `OpenLoginItems` | pass | pass | ignored |
  | `LoginItemDone(_)` | pass | pass | pass |

  Status → view (closed, exhaustive over `Read` × `in_flight`):

  | state | checked | enabled | note | button | error |
  | --- | --- | --- | --- | --- | --- |
  | `Reading` (`in_flight == Read`) | false | false | — | false | — |
  | `Known(Enabled)` | true | true | — | false | last error |
  | `Known(NotRegistered)` | false | true | — | false | last error |
  | `Known(RequiresApproval)` | true | true | `NEEDS_APPROVAL` | true | last error |
  | `Known(NotFound)` | false | false | `INSTALLED_ONLY` | false | last error |
  | `Unknown(n)` | false | false | — | false | `unknown_status_text(n)` |
  | `in_flight == Register/Unregister` | `wanted` else the call's direction | true | per status | per status | — |

**Agent** (`crates/agent`):

- `src/platform/login_item.rs` (new, macOS): `pub struct MacLoginItem;` (`Default`), `impl
  LoginItem`: each method first `debug_assert_off_main("login item")`, then one `unsafe {}`
  `SMAppService::mainAppService()` + the call; `status()` → `.0` (NSInteger); errors →
  `LoginItemError::from_code(err.code())`. `platform/mod.rs`: `mod login_item; pub use
  login_item::MacLoginItem;` and the `compile_error!` list gains `MacLoginItem`; `lib.rs`: `pub
  use platform::MacLoginItem`.
- `src/runtime/login_item_worker.rs` (new): `pub const LOGIN_ITEM_THREAD = "login-item-worker"`;
  `LoginItemWorker::spawn(item: Arc<dyn LoginItem>, sink: Arc<dyn UiSink>) -> io::Result<Self>`
  (thread loop `for req in rx { if let Some(r) = login_item::run(..) { log; sink.send(
  UiMsg::LoginItemDone(r)) } }`), `send(req) -> bool`, `finish(self)`. Log line
  `event = "login_item"`, `job`, `status` kind, `error` code — no path, no user.
- `src/runtime/mod.rs`: `UiMsg::LoginItemDone(LoginItemResult)`.
- `src/ui/controller.rs`: `ControllerDeps.login_item: Arc<dyn LoginItem>`; field
  `login_worker: Option<LoginItemWorker>` spawned in `new`; `handle(UiMsg::LoginItemDone(r))` →
  `settings_update(SettingsMsg::LoginItemDone(r))` (dropped when no window); `run_settings`
  sends `SettingsEffect::LoginItem(req)` to the worker (`login_item_worker_gone` logged when it
  can't); `shutdown` joins it after the Settings worker.
- `src/ui/tray.rs`: `run` passes `Arc::new(MacLoginItem)`.
- `src/ui/settings_view.rs`: `fn general(ui, &GeneralView, out)` in `Panel::top(
  "settings_general")` before the banner panel: heading, `Checkbox` (`add_enabled(g.enabled)`,
  `changed()` → `SetOpenAtLogin(new)`), note label, `Open Login Items…` button when
  `g.open_login_items` (→ `OpenLoginItems`), error label in `error_fg_color`.
- `Cargo.toml` (workspace): `objc2-service-management = { version = "0.3.2",
  default-features = false }`; agent macOS deps: `objc2-service-management = { workspace = true,
  features = ["std", "objc2", "objc2-foundation", "SMAppService"] }`, `objc2-foundation`
  features gain `"NSError"`. `Cargo.lock` updated.

### Threads

| piece | thread |
| --- | --- |
| `LoginItemModel`, view, filters | main (inside `SettingsState`) |
| `login_item::run`, `MacLoginItem` calls (status, register, unregister, open) | `login-item-worker` only; debug builds panic on the main thread |
| results | back to main as `UiMsg::LoginItemDone` through the event-loop proxy |

### IPC messages

None (no Helper command; `UiMsg::LoginItemDone` is an in-process channel message).

## Guards

| guard | mechanism | invariant | threat line | allow-list (passes) | default | test |
| --- | --- | --- | --- | --- | --- | --- |
| G1 raw status parse | `from_raw` exhaustive `match` with `_ → Err` | the UI shows only the four `SMAppService.Status` meanings | protects against a new/odd raw value being shown as a toggleable state; not against macOS lying | `0, 1, 2, 3` | `Err(UnknownStatus)` → disabled | T1 (values `-1, 4, isize::MAX, isize::MIN`) |
| G2 toggle gate (`on_set`) | `match` on `(read, in_flight)` | a call is sent only for a toggleable read-back with nothing in flight | protects against a register from `NotFound`/unread/unknown and two calls at once; not against macOS-side races with System Settings | `Known(Enabled\|NotRegistered\|RequiresApproval)` and `in_flight None` (send) or `Some(Register\|Unregister)` (queue) | ignored | T9, T10 |
| G3 result filter | typed equality on `WindowEpoch` and `LoginItemJob` | a window applies only the answer to its own in-flight call | protects against stale results of a closed window or a duplicate result; not against a worker that lies about the job | `epoch == own && Some(job) == in_flight` | ignored, state unchanged | T11 (a result with a `WindowEpoch::next()` made in the test), T25 |
| G4 message filters (extended) | exhaustive `match` on `SettingsMsg` (compile-time placement) | login-item messages follow the table above | a new variant can't slip through unplaced | the table above | ignored | T12 |
| G5 `Open Login Items…` gate | `match` on `read` | the button acts only when approval is pending | stray message from another state | `Known(RequiresApproval)` | ignored | T8 |

## Test Table

| source | test | status |
| --- | --- | --- |
| AC1, §13 line 2 | T5 `core settings_model::tests::check_registers_and_shows_read_back`: `SetOpenAtLogin(true)` from `NotRegistered` → exactly `[LoginItem(Register)]`; result `call Ok, status NotRegistered` → `view.general.checked == false` (read-back, not the click); result `Enabled` → `true`. Red: checkbox follows click. | planned |
| AC1, §13 line 2 | T6 `uncheck_unregisters_and_shows_read_back`: from `Enabled`, `SetOpenAtLogin(false)` → `[LoginItem(Unregister)]`; read-back `Enabled` → checked; `NotRegistered` → unchecked. | planned |
| AC2, §13 line 1 | T4 `general_view_per_status` table over `Reading`, the four statuses and `Unknown(7)`: exact `checked/enabled/note/open_login_items/error`. | planned |
| AC3 | T8 `open_login_items_only_when_approval_pending`: `OpenLoginItems` in `RequiresApproval` → `[LoginItem(OpenLoginItems)]`; in `Reading`, `Enabled`, `NotRegistered`, `NotFound`, `Unknown` → `[]`. T26 (agent `settings_flow`) → the fake's `open` count 1. | planned |
| AC4 | T9 `not_found_disables_toggle`: `NotFound` view disabled + `INSTALLED_ONLY`; `SetOpenAtLogin(true/false)` → `[]`; same for `Reading` and `Unknown`. T15 kittest: checkbox node `is_disabled()`. | planned |
| AC5, §13 line 3 | T7 `register_error_inline_and_reverts`: `SetOpenAtLogin(true)` then result `call Err(LaunchDeniedByUser), status NotRegistered` → unchecked, error text exact; table over `InvalidSignature`, `Other(5)`, `AlreadyRegistered`, `JobNotFound` texts; a later successful call clears it. | planned |
| AC6, §4c OS state "launched at login" | T27 (agent `settings_flow`) `start_opens_no_window`: after `Controller::new` and the first `State`, `take_window_wish() == None`, `settings().is_none()`, fake login item call count 0. Evidence beside it: `bundle_check.rs` `LSUIElement true` (existing). | planned |
| §8 removed in System Settings, §4c OS state | T24 `removed_in_system_settings_unchecked_on_next_open`: fake `Enabled` → open → checked; close; fake set `NotRegistered`; reopen → unchecked. | planned |
| §8 quick double toggle, §13 line 4 | T10 (model) `double_toggle_coalesces`: `Set(true)` → Register; `Set(false)` while in flight → `[]`, `checked == false` (intent); result `Enabled` → `[Unregister]`; result `NotRegistered` → unchecked. `Set(true), Set(false), Set(true)` → after `Enabled` no further call. Error drops `wanted`. T22 (agent, real overlap): fake `register` blocks on a `Gate`; `wait_entered`, then `Set(false)`; calls so far `[status, register]`; open gate; pump two `LoginItemDone`; calls `[status, register, status, unregister, status]`; `max_concurrent == 1`; view unchecked. T20 (worker): two requests queued while the first is gated: second call not started until the gate opens; `max_concurrent == 1`. | planned |
| §13 line 5 UI thread | T19 `login_item_worker` test: every fake call records `thread::current().name() == Some("login-item-worker")`. T28 `off_main_thread`: `MacLoginItem.status()` on the real main thread panics with `login item on the main thread` (debug). T23: with `register` gated, `controller.handle` returns and a Profile `Select` round-trips through the Settings worker. | planned |
| §13 line 5 Accessibility | T15 kittest `general_section_labels`: nodes labelled `Open at login` (CheckBox), `Open Login Items…` (Button) in `RequiresApproval`, note text present; T18 `every_control_labelled` list gains both. T16 `general_tab_order`: focus `Open at login`, Tab → `Open Login Items…`. T17 `fixed_texts_have_glyphs` gains the six new fixed texts and every error text. | planned |
| G1 | T1 `from_raw_closed_list` (0..=3 named; -1, 4, `isize::MAX`, `isize::MIN` → `Err`). | planned |
| error mapping | T2 `from_code_closed_list` (3, 6, 11, 12 named; 0, 2, 13, -1 → `Other`). | planned |
| worker rules, D5 | T3 `run_table` over (job × fake result): Read; Register Ok / AlreadyRegistered (→Ok) / JobNotFound (→Err) / Other; Unregister Ok / JobNotFound (→Ok) / AlreadyRegistered (→Err); OpenLoginItems → `None`, open called; exact call order. | planned |
| G3, D4 | T11 `stale_results_ignored`: result with another epoch, with job ≠ in-flight, with nothing in flight → `[]` and `view()` equal before/after. T25 (agent): register gated, close window, reopen, open gate → new window shows its own `Read` read-back. | planned |
| G4 | T12 `login_item_messages_filter_table`: busy / read-only / prompt open × the three new messages: effects as the table. | planned |
| §9b 011 `SettingsState` gains rows | T13 `new_reads_login_item`: `SettingsState::new` → `[Run(Load), LoginItem(Read)]`; the 011 helpers `jobs()`/`opened()` updated; 011 tests pass unchanged otherwise. | planned |
| §9b 017 universal bundle | N/A — the bundle build is unchanged; `objc2-service-management` is built for both macOS triples by the existing `make bundle`; QA §11 runs on it. | N/A — no code path differs per architecture |
| §8 Known limit 1 (bundled only) | T29 platform test `mac_status_is_a_known_raw_value`: off main thread, `MacLoginItem.status()` ∈ 0..=3 (read only; never register in tests). Real register/unregister: QA §11. | planned |
| D1 `unsafe` scope | T30: `make x CMD="cargo clippy --all-targets"` passes with `unsafe_code = "deny"`; T31 `forbid` present at each listed crate root — compiler-enforced (a stray `unsafe` there fails the build); evidence = clippy row. | planned |
| Invariant: no personal data in logs | T32 `login_item_worker` `log_line_carries_job_and_codes_only`: `capture_logs()` text has `event="login_item"`, `job=register`, `status=enabled` and no `/`. | planned |
| Invariants: deny by default / validate at boundary / secrets / Helper command set / Keychain | N/A — no new route, permission, external input parser beyond G1/G2 (OS return values), no secret, no Helper command, no credential. | N/A — not touched |
| Checklist: boundaries | T1 (raw 3 last allowed, 4 refused), T2. | planned |
| Checklist: external failure | T7 (error → clean inline error, state = read-back, no queued call left). | planned |
| Checklist: OS events | T24 (item removed while app runs). Sleep/wake, network, second instance: N/A — not touched. | planned |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| click on, click off while register runs | serialized, final read-back wins | T10, T22 |
| click on/off/on fast | at most one queued intent, no call storm | T10 |
| close the window while a call runs, reopen | new window ignores the old result, shows its own read | T25 |
| result arrives after the window closed | dropped by the controller (no state), no panic | T25 |
| register fails while an intent is queued | error shown, intent dropped, no retry | T10, T7 |
| toggle while the first status read runs | ignored (checkbox disabled) | T9 (`Reading`) |
| toggle in `NotFound` / unknown status | ignored | T9 |
| `Open Login Items…` in a non-approval state | ignored | T8 |
| prompt (unsaved changes) open + toggle | ignored | T12 |
| Profile job busy + toggle | passes (independent worker) | T12, T23 |
| raw status 4 / negative | disabled + code text | T1, T4 |
| main-thread call | debug panic before any OS call | T28 |
| Quit while a call is queued | `shutdown` joins the worker after the queued call | T22 ends with `shutdown()` returning after the gate opens; Known limit 6 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `SettingsEffect::CloseWindow` / `on_agent_quit` (drop the state) | drops `LoginItemModel` with a call in flight | yes: the result finds no state and is dropped | T25 |
| `Controller::shutdown` | ends the login worker | yes: joins after queued calls | Known limit 6 |
| `open_settings` (a new state) | starts a `Read` | yes | T13, T24 |
| Other `SMAppService` users (Helper install, P3) | different service (daemon) | N/A — `grep -rn "SMAppService" crates` finds none today | — |
| Task 022 (connect on launch) | reads launch context | N/A — not merged | — |

## Outbound order

N/A — no network call and no stored value; the OS calls are the only external writes, each
followed by a status read-back (T3).

## Known limits

1. Works only from the installed, bundled app (`make bundle`, moved to /Applications); an
   unsigned dev bundle may land in `requiresApproval` until P3 signing (task doc §8).
2. The status is read on window open and after each call only: approval granted in System
   Settings while the window stays open shows `Needs approval…` until the window is reopened.
3. A toggle queued while a call runs is dropped when the window closes before that call ends;
   the next open shows the read-back.
4. `NSError`s are mapped by code alone (the domain is not checked): codes 12 on register and 6 on
   unregister count as done whatever their domain; the read-back status still decides the
   checkbox.
5. Automated tests never call the real `register()` / `unregister()` (they would change the
   developer's login items); the platform test only reads `status`. Real toggling: QA §11.
6. Quit with a login-item call queued waits for it in `shutdown` (main thread, at exit).
7. A raw status outside 0..=3 disables the checkbox with its code.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `Cargo.toml:` `[workspace.lints.rust]` | `unsafe_code = "forbid"` | `# deny, not forbid: the Agent's platform/login_item.rs allows it for SMAppService (task 021); crates without FFI forbid it at their root.` + `unsafe_code = "deny"` |
| `docs/01-technical-specs/07-coding-standards/app.md:175` | `crates without FFI set #![forbid(unsafe_code)].` | `crates without FFI set #![forbid(unsafe_code)] (core, helper, test-support, the agent binary); the workspace lint is deny so the Agent library can allow it on the SMAppService calls in platform/login_item.rs (task 021), and nowhere else.` |
| `docs/01-technical-specs/01-architecture/architecture.md:17–25` (core list) | — | add `  login_item    the login-item port (LoginItem), SMAppService status and error kinds, the worker rules` |
| `docs/01-technical-specs/01-architecture/architecture.md:28` | `platform/     macOS adapters for the ports (security-framework, objc2, SystemConfiguration)` | `… (security-framework, objc2 incl. ServiceManagement, SystemConfiguration)` |
| `crates/core/src/lib.rs:1–10` | module list | add `the login-item port ([login_item])` |
| `crates/core/src/settings_model/mod.rs:1–26` | filter table, three rows | the new variants placed per the Guards G4 table; a paragraph on the General section |
| `crates/agent/src/lib.rs:1–4` | crate docs | add `its login-item adapter ([MacLoginItem])` |
| `crates/agent/src/platform/mod.rs:19` | `compile_error!` list | add `MacLoginItem` |
| `crates/agent/src/ui/controller.rs:8–11` | module docs | add the login-item worker sentence |
| `crates/agent/src/ui/settings_view.rs:1–9` | module docs | add the General section |
| `crates/agent/tests/off_main_thread.rs:1–3` | header | add `task 021 T28 adds the login-item adapter` |
| task doc §8 Known limits (orchestrator applies; the implementer doesn't edit it) | `1. Works only from …` | append Known limits 2–7 above |

## Step-by-Step Instructions

1. `Cargo.toml`: lint change; `objc2-service-management` in `[workspace.dependencies]`;
   `crates/agent/Cargo.toml` macOS deps; `objc2-foundation` feature `NSError`; `cargo fetch`.
   Crate-root `#![forbid(unsafe_code)]` in helper `lib.rs`/`main.rs`, agent `main.rs`,
   `fake-openconnect.rs`.
2. Tests first, core: `login_item.rs` T1–T3 (in-module `#[cfg(test)]` with a `RefCell`-free
   `Mutex` fake), then the module.
3. Tests first, core: `settings_model/tests.rs` T4–T13 (helpers `jobs`/`opened` take the
   `LoginItem(Read)` effect out of `new`); then `general.rs`, `text.rs`, `mod.rs` changes.
4. Agent: `tests/support/login_fake.rs` (`FakeLoginItem`: settable raw status, per-call results,
   optional `Gate` on register/unregister, call log with thread names, `max_concurrent`); tests
   `tests/login_item_worker.rs` T19, T20, T32; then `runtime/login_item_worker.rs` and
   `UiMsg::LoginItemDone`.
5. Agent: `settings_flow.rs` T22–T27 (harness passes the fake); `menu_flow.rs` `ControllerDeps`
   gains `login_item`; controller changes.
6. Agent: `settings_view.rs` T15–T18; then `general()` drawing.
7. Agent: `platform/login_item.rs` with T29; `off_main_thread.rs` T28; `tray.rs` wiring.
8. Docs per _Doc fixes_; `make x CMD="cargo fmt --check && cargo clippy --all-targets
   --all-features -- -D warnings && cargo nextest run -p ocui-core -p agent <filters>"`;
   `make security`; claims scan.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G5 each have invariant, threat line, allow-list, default (ignored / `Err`) and a test with a construct made in the test (T1 raw values, T11 fresh epoch). No §8b shapes (N/A in the task). |
| 2 Kinds | pass | Closed lists: `LoginItemStatus` (4, from `SMAppServiceStatus` consts 0–3 in `objc2-service-management-0.3.2/src/generated/SMAppService.rs`), `LoginItemError` (4 named from `SMErrors.rs` codes 3/6/11/12 + `Other`), `LoginItemJob` (4), the view table (6 rows + in-flight). Unlisted raw status → `UnknownStatus`; unlisted code → `Other`. |
| 3 Locks | N/A — no lock beyond the `mpsc` channel; the `AtomicU64` epoch counter has no ordering with other state. |
| 4 Tests | pass | Every AC (6), §8 item (2 + limit 1), §13 line (5), §9b item (2) and new path (stale result, error-drops-intent, filters, unsafe scope, log line) has a row above. |
| 5 Known limits | pass | 7 limits listed; Doc fixes row asks the orchestrator to add 2–7 to the task doc §8. |
| 6 Siblings | pass | `grep -rn "SMAppService" crates` → none; `grep -rn "SettingsState::new\|CloseWindow\|on_agent_quit" crates` → controller.rs, settings_view.rs tests, core tests: each a Siblings row or a T13 helper change; `grep -rln "ControllerDeps {"` → controller.rs, tray.rs, settings_flow.rs, menu_flow.rs: all updated in steps 5/7. |
| 7 Doc fixes | pass | Searches: `grep -rn -i "login item\|open at login\|SMAppService\|launch at login\|unsafe_code\|forbid(unsafe" docs README.md` → app.md:175, architecture.md:17 (rows above); requirements/spec/ADR hits describe the Helper's P3 install or the feature itself (unchanged). Module docs of each changed Rust file listed. |
| 8 Outbound order | N/A — no outbound network call or job. |
| 9 Stale text | pass | No open decision left (D1–D8 state what is built); no round numbers; Rust idioms only. |
