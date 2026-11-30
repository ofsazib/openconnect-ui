# 023 — development plan

Task: [Desktop] Trusted networks by Wi-Fi name · branch `task/023-trusted-networks-by-wi-fi-name`
· run: quick · not security_sensitive (the diff adds `unsafe`: flag it in the PR description,
app.md _Rust baseline_) · plan review: yes.

Merged base: 008–022, 025, 026, 028, 033 on `dev` (origin/dev e91f344). The trusted hold plugs
into 010's policy (`ocui_core::reconnect::Policy`), 014's driver rows (`runtime::reconnect`),
022's `settings.toml` and `LaunchRule`, and 009's menu `Disconnect` path.

## Decisions for plan review

| # | Question | Built |
| --- | --- | --- |
| D1 | Where does the "trusted → hold" live? | In the Reconnect policy, at one choke point: `Policy::step` clamps every step while its `trusted` flag is set (state forced to `Idle`, `Attempt` effects dropped). The flag is set by a new `Input::TrustedNetwork { on }` that the driver feeds. So 010's drop runs, 014's `wake_run`, `Resuming`, `NetworkChanged`/`NetworkBack` attempts all stop by construction, not row by row. The launch rule (022) gets its own `on_trust` input. |
| D2 | When is the SSID read, and who orders it against network events? | The Reconnect policy driver owns a pure `ocui_core::trust::TrustWatch` and a `WifiInfo` port. Reads run in `spawn_blocking` with a 2 s timeout (`WIFI_READ_TIMEOUT`), awaited by the driver (never the main thread). Triggers (closed): driver start; the trust window's close (opened by a CoreWLAN SSID event, a Location-authorization event or `DidWake`; 2 s, 014's `DEBOUNCE`, not extended by later events); each debounced `NetEvent::Changed` / `Back`, read **before** the policy gets the network input; the list going from empty to non-empty. `NetEvent::Lost` sets "no SSID" without an OS call. |
| D3 | What is "joining a trusted network" (for `disconnect_on_trusted`)? | A reading that is trusted and whose SSID differs from the previous reading's SSID (none → A, A → B). The first reading after start is never a join; a settings change (adding the current SSID) is never a join; an authorization change is never a join. Disconnect = join ∧ `disconnect_on_trusted`. |
| D4 | What is "a normal user Disconnect"? | The menu's own `Disconnect` item: `UiModel::on_trusted_disconnect(now)` = `on_click(MenuId::Disconnect, now)`, so the controller runs `Effect::Disconnect` → `UserDisconnect` to the driver and the cookie keeper (cookie deleted, 008) → `disconnect_task`. Disabled item (click pending, Quit waiting, prompt open) or no active Tunnel → no effect, logged `trusted_disconnect_skipped` with `reason` `no_tunnel` / `not_enabled`. |
| D5 | Which Location states show the Settings note? | Closed: `Denied`, `Restricted`, `Unknown` (a raw value outside the four known) → note + `Open Privacy Settings…`, list greyed. `NotDetermined` → no note (the app isn't in the Privacy list until it asks; `+` and `Add current network` must stay usable because they are what asks). `Authorized` → no note. The AC lists "denied, restricted, revoked"; "with no SSID" is read as "nothing is trusted" only (the note's text names Location access, which no-SSID isn't about) — see Doc fixes DF13. |
| D6 | Where is the status line `On trusted network — <ssid>` in 009's closed table? | A new row for `Idle` / `Exited` / `Suspended` while `trusted` is set and the reconnect view is none, ranked after the "with a notice" row (a user action's notice still shows) and before `GaveUp` and the last exit reason; for `Suspended` before "`Suspended` otherwise". Icon `Disconnected`. |
| D7 | Is the policy's `GaveUp` left on a trusted verdict? | Yes: `TrustedNetwork { on: true }` from `GaveUp` → `Idle` (so the status shows the trusted row). From `Attempting` → `Idle` with `CancelAttempt(id)`. |
| D8 | Wake resume and a stale verdict. | The verdict survives sleep; `Wake` is fed at once (014 unchanged) and opens the trust window, so a fresh reading lands ≈2 s later. Moving between networks while asleep is decided on the pre-sleep verdict: Known limit 3. Holding `Wake` for a reading would not help (Wi-Fi re-associates seconds after wake; an immediate read returns no SSID). |
| D9 | Location usage text keys. | `bundle.sh` writes `NSLocationUsageDescription` (the task's key) **and** `NSLocationWhenInUseUsageDescription` with the same text: `requestWhenInUseAuthorization` reads the latter on macOS 11+; `check-bundle.sh` checks both (type string, exact text). Known limit 10 (unverified constant). |
| D10 | Hardened runtime and Location. | `packaging/agent.entitlements` gets `com.apple.security.personal-information.location` = true with its comment (app.md _Security_: each entitlement says why): a hardened-runtime app without it gets no Location data in a signed build. Outside §2's literal list but needed for the §11 QA on a release build; tested by a plutil read. Plan review: accept or drop. |
| D11 | `unsafe`. | CoreWLAN / CoreLocation calls and the two delegate classes (`define_class!` with `unsafe impl` of `CWEventDelegate` and `CLLocationManagerDelegate`) need `unsafe` in objc2-core-wlan / objc2-core-location 0.3.2. New ADR 0009 allows it in `crates/agent/src/platform/wifi.rs` only (one-call blocks, `// SAFETY:` each), like ADR 0006/0007. |
| D12 | Who reads the Location authorization? | `WifiInfo::read(want_ssid)` on the worker: the authorization through `CLLocationManager::authorizationStatus` (class method; deprecated since macOS 11, used because the instance method needs a manager on its creation thread, and the delegate's manager lives on the main thread; `#[allow(deprecated, reason)]`), the SSID through `CWWiFiClient::sharedWiFiClient().interface()?.ssid()` only when `want_ssid` (list non-empty) and the authorization is `Authorized`. So with an empty list no SSID is read. Neither call prompts. |
| D13 | `module name` | §2's `ocui_core::trust`. Its module docs say it is the Trusted network rule, not the Server fingerprint flow (`trust_model`). |

## Architecture & Design

### Core (`crates/core`, OS-neutral, `forbid(unsafe_code)`)

- **`ocui_core::trust`** (new, `trust/mod.rs`, tests `trust/tests.rs`):
  - `MAX_SSID_BYTES = 32`, `MAX_TRUSTED = 50`.
  - `Ssid(String)`: `Ssid::parse(&str) -> Result<Ssid, SsidError>` — refuses `Empty` (0 bytes), `TooLong` (> 32 bytes UTF-8), `ControlChar` (any `char::is_control()`, Unicode Cc). `as_str()`. `Clone, PartialEq, Eq`. **No `Display`**; `Debug` prints `Ssid(<redacted>)`.
  - `SsidError` (closed): `Empty`, `TooLong`, `ControlChar`, `Duplicate`, `TooMany`; `text()` = the Settings field error (texts in Section "Texts").
  - `TrustedList(Vec<Ssid>)`: `new(Vec<Ssid>) -> Result<Self, SsidError>` (`Duplicate` on exact byte equality, `TooMany` at 51), `with(Ssid) -> Result<Self, SsidError>`, `without(&Ssid) -> Self`, `contains`, `iter`, `len`, `is_empty`; `Default` = empty; `Debug` = `TrustedList(<n> networks)`.
  - `LocationAuth` (closed): `NotDetermined`, `Restricted`, `Denied`, `Authorized`, `Unknown`; `from_raw(i32)` = 0 → `NotDetermined`, 1 → `Restricted`, 2 → `Denied`, 3 (`AuthorizedAlways`), 4 (`AuthorizedWhenInUse`) → `Authorized`, **every other value → `Unknown`**; `is_authorized()` only for `Authorized`; `needs_note()` for `Denied`, `Restricted`, `Unknown`; `kind()` for logs.
  - `WifiReading { auth: LocationAuth, ssid: Option<Ssid> }` (platform builds `ssid` with `Ssid::parse(raw).ok()`).
  - Ports: `trait WifiInfo: Send + Sync { fn read(&self, want_ssid: bool) -> WifiReading; }` (blocking; called on a worker only). `trait LocationAccess { fn request(&self); fn open_settings(&self) -> bool; }` (main thread).
  - `pub fn on_trusted(current_ssid: Option<&Ssid>, settings: &AppSettings, authorized: bool) -> bool` = `authorized && current_ssid.is_some_and(|s| settings.trusted().contains(s))`.
  - `TrustWatch` (pure, takes `now`): fields `list`, `disconnect_flag`, `last: Option<WifiReading>`, `verdict: Option<(Option<Ssid>, LocationAuth)>`, `window: Option<Instant>`. Methods: `new(&AppSettings)`, `want_ssid()`, `on_reading(WifiReading) -> Option<TrustReport>`, `on_lost() -> Option<TrustReport>` (a reading with `ssid: None`, last auth), `on_settings(&AppSettings) -> (Option<TrustReport>, bool /* read now */)`, `on_changed(now)` (opens the window when none), `deadline()`, `poll(now) -> bool` (window closed → read due). Report rule (closed): the first reading always reports; later a report only when `(trusted ssid, auth)` changed or `disconnect` is set. `TrustReport { trusted: Option<Ssid>, auth: LocationAuth, disconnect: bool }`, `on()`; `disconnect = joined ∧ flag` (D3).
- **`ocui_core::settings`** (022): `SCHEMA_VERSION = 2`; `SETTINGS_KEYS` adds `TrustedSsids`, `DisconnectOnTrusted` (closed list of 5); `V1_KEYS` = the first 3. `AppSettings { default: Option<DefaultChoice>, trusted: TrustedList, disconnect_on_trusted: bool }` — **loses `Copy`** (keeps `Clone, PartialEq, Eq, Debug, Default`). New: `trusted()`, `disconnect_on_trusted()`, `with_trusted(TrustedList)`, `with_disconnect_on_trusted(bool)`, `without_default()` (clears the Default Profile, keeps the trust fields); `with_default` / `with_connect_on_launch` keep the trust fields.
  - codec: `schema_version` 1 or 2. v1: keys ⊆ `V1_KEYS` (a v2 key in a v1 file → `UnknownKey`), migrated in memory to v2 with an empty list and `false`. v2: `trusted_ssids` = array of strings (another type, or a non-string element → `WrongType{TrustedSsids}`), each `Ssid::parse`d, then `TrustedList::new` → `SettingsLoadError::InvalidTrustedSsid { index: usize, error: SsidError }` (holds no value); `disconnect_on_trusted` bool. Other versions → `UnsupportedSchemaVersion`. `encode` writes `schema_version = 2`, `default_profile` (when set), `connect_on_launch`, `trusted_ssids = [...]` (each string through `toml::Value::String(..).to_string()`, so `"` `\` and non-ASCII are escaped by toml) and `disconnect_on_trusted`. The migrated file is written at the next save (lazy).
  - store: `get()` returns a clone; read-only → `AppSettings::default()`.
- **`ocui_core::launch`** (022): `LaunchRule::new(&AppSettings, …)`; new state `WaitingTrust { profile, deadline }`, field `trust: Option<bool>` (set by `on_trust(bool)` in any state); `on_policy(false)`: `trust = Some(true)` → `Skip(Trusted)`, `Some(false)` → `Connect`, `None` → `WaitingTrust`; `on_trust` in `WaitingTrust`: true → `Skip(Trusted)`, false → `Connect`; tick at deadline in `WaitingTrust` → `Skip(TrustLate)`. Skip tags `trusted_network`, `trust_late`.
- **`ocui_core::reconnect`** (010/014): `Input::TrustedNetwork { on: bool }`; field `trusted`; `Why::Trusted` (`trusted_network`). Rows: `on: true` → `stop(Why::Trusted, clears_gave_up = true)` (CancelAttempt from `Attempting`; `GaveUp` → `Idle`); `on: false` → flag cleared, state unchanged. Clamp in `step` after `apply`: while `trusted`, a state other than `Idle` → `Idle` (logged reason `trusted_network`), every `Effect::Attempt` removed (no task spawned, so no cancel needed); `RememberCancel` kept. `cancelled`, `user_stopped` and 014's flags follow their own rows.
- **`ocui_core::notify`** (015): `Input::TrustedNetwork { .. }` joins the "changes nothing" arm of `Watch::step` (exhaustive match). Table R gives nothing on a clamped step (after = `Idle`): no notice is added (§9b).
- **`ocui_core::ui_model`** (009): `trusted: Option<Ssid>` via `set_trusted`; status row D6 (`text::trusted_status(&Ssid)` = `On trusted network — <ssid>`); `on_trusted_disconnect(now)` (D4).
- **`ocui_core::settings_model`** (011/022): new `trusted.rs` — `TrustedSection` (holds the last `AppSnapshot`'s list and flag, `auth: Option<LocationAuth>`, `input: String`, `selected: Option<usize>`, `in_flight: Option<AppSeq>`, `error: Option<&'static str>`). `AppJob` gains `AddTrusted { seq, ssid }`, `RemoveTrusted { seq, ssid }`, `SetDisconnectOnTrusted { seq, on }`; `AppJobError` gains `Duplicate`, `ListFull`. `SettingsMsg` gains `Trusted(TrustedMsg)` (`Edit(String)`, `Add`, `AddCurrent`, `Select(usize)`, `Remove`, `SetDisconnect(bool)`, `OpenPrivacy`), `Location(LocationAuth)`, `CurrentSsid(CurrentSsid)` (`Ok(Ssid)` / `Err(NotAuthorized | NoSsid | Failed)`). `SettingsEffect` gains `RequestLocation`, `ReadCurrentSsid`, `OpenPrivacySettings`. `TrustedView` (rows, selected, controls enabled, greyed, note, error, checkbox).
  - Section table (closed; first match): `settings.toml` read-only or a job in flight → every control disabled (022's error shown); `auth.needs_note()` → note + `Open Privacy Settings…`, rows greyed, `+`/field/`Add current network`/`Remove` disabled, checkbox enabled; otherwise all enabled, `+` disabled at 50 rows (tooltip `At most 50 trusted networks`), `Remove` only with a selection.
  - `Add`: `Ssid::parse(input)` and `list.with(ssid)` → field error on refusal (no job); else `AppJob::AddTrusted`, plus `RequestLocation` when the stored list is empty and `auth` is `NotDetermined` or not yet known. `AddCurrent`: `RequestLocation` when `auth` is `NotDetermined` / not yet known, then `ReadCurrentSsid`. `CurrentSsid(Ok(s))` → same checks as `Add` → `AddTrusted`; `Err` → inline error. **The only two sources of `RequestLocation`** (closed).
- **`ocui_core::settings_model::text` / `ui_model::text`**: texts below.

### Agent (`crates/agent`)

- `platform/wifi.rs` (new, macOS, **allows `unsafe`**, ADR 0009):
  - `MacWifiInfo` (`WifiInfo`): D12. Never logs the SSID.
  - `MacWifiMonitor` (`SystemMonitor`, name `wifi`): `start(sink)` on the main thread (`MainThreadMarker`): a `CLLocationManager` with a delegate class (`locationManagerDidChangeAuthorization:` → `SystemEvent::WifiChanged`), and `CWWiFiClient::sharedWiFiClient()` with a delegate class (`ssidDidChangeForWiFiInterfaceWithName:` → `SystemEvent::WifiChanged`) and `startMonitoringEventWithType_error(CWEventType::SSIDDidChange)`. Guard drop: `stopMonitoringAllEventsAndReturnError`, delegates cleared. Each callback only calls `SystemSink::send` (no lock, no I/O). CoreWLAN calls its delegate on its own queue; CoreLocation on the main run loop.
  - `MacLocationAccess` (`LocationAccess`, main thread): `request()` → lazily created `CLLocationManager` kept alive, `requestWhenInUseAuthorization()`; `open_settings()` → NSWorkspace `openURL` of `x-apple.systempreferences:com.apple.preference.security?Privacy_LocationServices` (through `platform::macos`).
- `runtime/system.rs`: `SystemEvent::WifiChanged` → `DriverMsg::WifiChanged`.
- `runtime/reconnect.rs` (driver): `DriverDeps` gains `wifi: Arc<dyn WifiInfo>`, `trust_settings: AppSettings` (start-up); `DriverMsg` gains `WifiChanged`, `TrustSettings(Box<AppSettings>)`. One read in flight (an `Arc<AtomicBool>`): a read asked while one is stuck counts as failed. Driver rows (closed):

  | message / time | driver action |
  | --- | --- |
  | start (after the marker load, before the first message) | read (`want_ssid`) → `on_reading` |
  | `WifiChanged` | `TrustWatch::on_changed(now)` |
  | `DidWake` | `on_changed(now)`, then policy `Wake` (as today) |
  | timer, `TrustWatch::poll` due | read → `on_reading` |
  | `NetEvent::Changed` / `Back` | read → `on_reading` → its policy input **first**, then the network input |
  | `NetEvent::Lost` | `on_lost` → its policy input first, then `NetworkLost` |
  | `TrustSettings(s)` | `on_settings(s)`; read when it says so (list empty → non-empty) |
  | read timeout (2 s) / join error / one in flight | reading `{ auth: last or NotDetermined, ssid: None }`, `wifi_read_failed` warn with `kind` |
  | a report | `UiMsg::TrustedNetwork(report)` before the turn's `UiMsg::Reconnect`; policy `TrustedNetwork { on }` when `on` changed |

  Timer = the earliest of the policy deadline, the net debounce and the trust window. Log `trusted_network` (info) with `trusted: bool`, `auth: kind`, `disconnect: bool` — never the SSID.
- `runtime/mod.rs`: `UiMsg::TrustedNetwork(TrustReport)`, `UiMsg::CurrentSsid(CurrentSsid)`.
- `ui/controller.rs`: `ControllerDeps` gains `wifi: Arc<dyn WifiInfo>`, `location: Box<dyn LocationAccess>`. On `TrustedNetwork(r)`: `model.set_trusted(r.trusted)`, `launch.on_trust(r.on())` → decision (connect path unchanged), Settings `Location(r.auth)`, then `r.disconnect` → `model.on_trusted_disconnect(now)` (D4), logged `trusted_disconnect` (Profile id) or `trusted_disconnect_skipped`. On `AppSettingsDone`: `drive(TrustSettings)` when the list or flag changed. Settings effects: `RequestLocation` → `location.request()`; `ReadCurrentSsid` → `spawn_blocking(wifi.read(true))` with the 2 s timeout on the runtime → `UiMsg::CurrentSsid`; `OpenPrivacySettings` → `location.open_settings()`. The current report's `auth` is given to a Settings window it opens.
- `runtime/settings_worker.rs` (`AppCore`): new jobs re-validate against the stored list (`Duplicate`, `ListFull`); `RemoveTrusted` of an absent SSID writes nothing, no error. **`sanitized()` and `after_job` use `without_default()`** in place of `AppSettings::default()` (else they would wipe the list). `app_settings_saved` / `app_settings_loaded` log `trusted_count` and `disconnect_on_trusted`, never an SSID.
- `ui/settings_view.rs`: `Trusted networks` section after the General section's Connect on launch, above the banner and the Profile list: heading; rows (selectable labels, AccessKit `Trusted network <n>`); text field labelled `Network name` + `+` labelled `Add trusted network`; `Add current network`; `Remove` labelled `Remove trusted network`; checkbox `Disconnect when I join a trusted network`; the note as a label + `Open Privacy Settings…`; the inline error as the field's AccessKit description. Greyed rows = `add_enabled(false)`.
- `ui/tray.rs`: `MacWifiMonitor` in `monitors`, `MacWifiInfo`, `MacLocationAccess` in the deps.

### Threads

| piece | thread |
| --- | --- |
| `TrustWatch`, policy, reads awaited | the driver (tokio task on `agent-runtime`) |
| `WifiInfo::read` | tokio blocking pool (`spawn_blocking_traced`) |
| CoreLocation delegate | main run loop → `SystemSink::send` |
| CoreWLAN delegate | CoreWLAN's queue → `SystemSink::send` |
| `LocationAccess::request` / `open_settings`, monitor start | main thread (controller) |
| `settings.toml` writes | `settings-worker` thread |

### IPC

None new; the Disconnect is 009's `Disconnect` command.

### Texts (closed)

`Trusted networks`; `Network name`; `Add current network`; `Remove`; `Disconnect when I join a trusted network`; `Needs Location access to see Wi-Fi names`; `Open Privacy Settings…`; errors: `Enter a network name` (Empty), `A network name is at most 32 bytes` (TooLong), `A network name can't contain control characters` (ControlChar), `This network is already in the list` (Duplicate), `At most 50 trusted networks` (TooMany / ListFull), `Not connected to a Wi-Fi network` (NoSsid, Failed), `Allow Location access to add the current network` (NotAuthorized); menu: `On trusted network — <ssid>`.

## Guards

| guard | mechanism | invariant | threat line | closed allow-list | default branch / test |
| --- | --- | --- | --- | --- | --- |
| G1 `Ssid` | by construction (private field, `parse` only) | every `Ssid` is 1–32 bytes UTF-8 with no Unicode Cc char | a malformed file or typed name reaching the list; not: look-alike Unicode (Known limit 6) | strings passing the three checks | anything else is an `Err`; T1 table incl. a string built in the test (`"\u{85}x"`, NEL, Cc) |
| G2 `TrustedList` | by construction | ≤ 50, unique by bytes | a 51st / duplicate entry from the file, the window or the worker | lists passing both checks | `Err(TooMany)` / `Err(Duplicate)`; T2 |
| G3 `LocationAuth::from_raw` + `on_trusted` | exhaustive `match` with `_ => Unknown`; `on_trusted` true only for `Authorized ∧ Some ∧ listed` | not authorized or no SSID → not trusted | a new CLAuthorizationStatus value read as authorized | raw 3, 4 → `Authorized` | `_ => Unknown` (line in `trust/mod.rs`); T4 with raw `-1`, `5`, `99`, `i32::MAX` |
| G4 policy clamp | one choke point in `Policy::step` | while `trusted`: state `Idle` after every step, no `Attempt` effect | any 010/014 row starting a connect on a trusted network; not: a Connect already sent (Known limit 4) | `Idle` | proptest T12 over every `Input` variant (exhaustive `match` in the generator: a new variant fails to compile) |
| G5 codec keys | parsed `DeTable` walk (022) | v1 ⊆ 3 keys, v2 ⊆ 5 keys | an unknown or v2-only key in a v1 file | `SETTINGS_KEYS`, `V1_KEYS` | `UnknownKey`; T6 with a key named in the test |
| G6 SSID privacy | by construction: `Ssid` has no `Display`, `Debug` redacts; log fields are counts / bools / kinds | no SSID in logs, errors, notices | an SSID in a log line, error or notice | the menu status line and the Settings view (the only `as_str()` callers outside `trust`/codec: checked by `grep` in self-review) | T17 `capture_logs()` + notifier fake |
| G7 Location request | closed effect list | `request()` runs only from `SettingsEffect::RequestLocation`, made only by `Add` (first) and `AddCurrent` | a prompt at launch | the two sources | T3 with a counting fake; launch path never emits it |

## Test Table

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| T1 AC1, §13-1 invalid SSID | `trust::tests::ssid_parse_table` | `""`→Empty; 32-byte ASCII ok, 33→TooLong; 8×`😀` (32 B) ok, 31 ASCII + `é` (33 B) → TooLong; `"a\u{7}"`, `"\n"`, `"\u{85}x"` → ControlChar; `"Café"` ok | planned |
| T2 AC1 duplicate, 51 entries | `trust::tests::list_caps` | 50 distinct ok, 51st → TooMany; `"Home","Home"` → Duplicate; `"Home","home"` ok | planned |
| T3 AC2, §13-2 permission | `settings_model::trusted_tests::request_sources` + `tests/trusted_flow.rs::permission_only_on_add` | start + launch + 10 s of ticks → `requests == 0`; first `+` → 1; second `+` → 1; `Add current network` with NotDetermined → 2; with Authorized → no new request | planned |
| T4 G3 | `trust::tests::auth_from_raw` | 0,1,2 → their kinds; 3,4 → Authorized; -1,5,99,`i32::MAX` → Unknown, `is_authorized` false | planned |
| T5 §13-3 rule table | `trust::tests::on_trusted_table` | rows (auth ∈ 5) × (ssid none/listed/unlisted): true only Authorized+listed | planned |
| T6 AC1 migration | `settings::codec_tests::v1_migrates_to_v2` | v1 text → `AppSettings` with empty list, false; `encode` → `schema_version = 2` + 5 keys; decode(encode) == same; v1 with `trusted_ssids` → `UnknownKey`; `schema_version = 3` → Unsupported; `trusted_ssids = "x"` / `[1]` → WrongType; `["", "a"]` → `InvalidTrustedSsid{0, Empty}`; 51 entries → `{50, TooMany}`; duplicate → `{1, Duplicate}`; 33 bytes → TooLong; `"a\u0007"` → ControlChar; error `Display` has no SSID | planned |
| T7 round trip | `settings::codec_tests::proptest_round_trip` | any valid list (strings with `"`, `\`, `]`, `#`, emoji, CJK) + flags: decode(encode(s)) == s | planned |
| T8 §8 emoji / case | `trust::tests::exact_match` | `"家😀"` listed matches `"家😀"`; `"Home"` ≠ `"home"`; NFC `"é"` ≠ NFD `"e\u{301}"` (Known limit 6) | planned |
| T9 §8 same SSID twice | `trust::tests::same_name_is_trusted` | two readings with the same SSID (different "networks") both trusted | planned |
| T10 AC3 launch | `launch_tests::trust_rows` | WaitingPolicy+verdict false with trust Some(true) → Skip(Trusted); Some(false) → Connect; None → WaitingTrust then on_trust(true) → Skip(Trusted) / false → Connect; deadline → Skip(TrustLate); `on_trust` before `new` state retained | planned |
| T11 AC3 policy rows | `reconnect::trusted_tests::rows` | `Waiting`/`Attempting`/`Suspended`/`Resuming`/`Offline`/`GaveUp` + `TrustedNetwork{on:true}` → `Idle` (Attempting: `[CancelAttempt(id)]`); `on:false` changes no state | planned |
| T12 G4 clamp | `reconnect::trusted_tests::proptest_clamp` | after `TrustedNetwork{on:true}`, random sequences of every input kind: state always `Idle`, no `Attempt` effect; after `on:false` a drop starts a run again | planned |
| T13 AC3 wake resume | `reconnect::trusted_tests::wake_does_not_resume` + `tests/trusted_flow.rs::wake_resume_held` | Suspended{p} + Wake while trusted → Idle, no Attempt; flow: fake Helper gets no `Connect` after `DidWake`; status `On trusted network — HomeNet` | planned |
| T14 AC3 drop + status | `tests/trusted_flow.rs::drop_on_trusted_no_reconnect` | `Exited{was_connected}` while trusted → no `Connect` within the 2 s × factor window (fake clock advanced past it), view None, status text exact | planned |
| T15 AC3 manual connect, §13-4 | `tests/trusted_flow.rs::manual_connect_works` | trusted; menu click Profile → fake Helper gets `Connect`; Tunnel `Connected` stays (no Disconnect) | planned |
| T16 AC4, §13-3 disconnect table | `trust::tests::watch_join_table` + `tests/trusted_flow.rs::disconnect_on_join` | none→A(listed) with flag on → `disconnect`; flag off → no; A→A no; first reading A → no; add current A to list → no; A→B both listed → yes; flow: Connected + flag on + SSID event → debounce → fake Helper gets `Disconnect`, keeper deletes the cookie (fake store `delete_cookie` count 1); flag off → no `Disconnect` | planned |
| T17 AC6, §13-5 privacy | `tests/trusted_flow.rs::ssid_never_logged` + `trust::tests::debug_redacts` | `capture_logs()` over start, read, join+disconnect, add/remove jobs, read failure: no `PlantedHomeNet-7f3a`; fake notifier's notices don't contain it; `Debug` of `Ssid`, `TrustedList`, `AppSettings`, `TrustReport`, `UiMsg::TrustedNetwork`, `SettingsLoadError::InvalidTrustedSsid` has no SSID; menu status has it (positive control) | planned |
| T18 AC5 not authorized | `tests/trusted_flow.rs::not_authorized_not_trusted` | auth Denied / Restricted / Unknown with SSID listed → no hold (drop reconnects: `Connect` sent), Settings view `note == Some(..)`, rows greyed, list unchanged in `settings.toml` | planned |
| T19 AC5 revoked while running | `tests/trusted_flow.rs::revoked_while_running` | trusted → fake auth flips to Denied + `WifiChanged` → after 2 s: report untrusted, status leaves trusted row, Settings note shows, file list unchanged | planned |
| T20 §4c no SSID | `trust::tests::on_trusted_table` row + `trusted_flow.rs::no_ssid_not_trusted` | Authorized + `ssid: None` (Wi-Fi off / Ethernet) → not trusted, drop reconnects | planned |
| T21 §4c joining while Waiting | `runtime::reconnect_tests::trusted_stops_waiting` | policy Waiting; `WifiChanged` + 2 s → view None; no `Attempt` at the old deadline | planned |
| T22 §8 debounce | `runtime::reconnect_tests::trust_debounce` | `WifiChanged` at t, t+0.5 s, t+1.9 s → exactly one read, at t+2 s; none before | planned |
| T23 NetEvent ordering | `runtime::reconnect_tests::trust_read_before_network_input` | policy Waiting; path change to a trusted Wi-Fi → `NetEvent::Changed` turn: `TrustedNetwork{on:true}` stepped before `NetworkChanged`; no `Attempt` | planned |
| T24 §13-7 thread | `runtime::reconnect_tests::read_on_worker` + `runtime::system` test | the fake records the thread name: not the driver's caller thread and a blocking-pool thread; `SystemSink::send(WifiChanged)` queues `DriverMsg::WifiChanged` | planned |
| T25 UI thread stalled read | `tests/trusted_flow.rs::stalled_read_keeps_ui` | fake read blocks on a gate: controller handles a menu click and a Tick at once; after 2 s the driver logs `wifi_read_failed kind=timeout`, reading untrusted; a second read while stuck → failed without a new call | planned |
| T26 AC7, §13-6 Info.plist | `tests/bundle_check.rs` new rows | complete fixture passes; `NSLocationUsageDescription` absent / other text / `-bool` → `check-bundle: NSLocationUsageDescription is not …`; same three for `NSLocationWhenInUseUsageDescription` | planned |
| T27 D10 entitlement | `tests/bundle_check.rs::agent_entitlements_location` | `plutil -extract com.apple.security.personal-information.location raw packaging/agent.entitlements` = `true` | planned |
| T28 §9b 022 sibling | `tests/app_settings_worker.rs::dangling_default_keeps_trusted` | list [A] + Default deleted → file keeps `trusted_ssids = ["A"]`, flag; `SetDefault`/`SetConnectOnLaunch` keep them | planned |
| T29 worker jobs | `tests/app_settings_worker.rs::trusted_jobs` | AddTrusted ok / Duplicate / ListFull at 50 (file unchanged on refusal); Remove absent → no write (mtime/bytes same); SetDisconnectOnTrusted; read-only → ReadOnly | planned |
| T30 Settings section table | `settings_model::trusted_tests::section_table` | each row of the section table (read-only, in flight, Denied/Restricted/Unknown, NotDetermined, Authorized, 50 rows, selection) → exact `TrustedView` | planned |
| T31 Settings field errors | `settings_model::trusted_tests::add_refusals` | Empty / 33 B / control / duplicate / 51st → exact error text, no job | planned |
| T32 accessibility | `ui::settings_view::tests::trusted_section_labels` | kittest finds each label of the section, the note text, the error as description; greyed rows not interactive | planned |
| T33 §9b 010/014 tables | T11–T13, T21–T23 | rows added to the policy and driver tables | planned |
| T34 §9b 015 | `notify::tests::trusted_input_no_event` | `TrustedNetwork` input and a clamped drop give no event | planned |
| T35 status table | `ui_model::trusted_tests::status_rows` | Idle/Exited/Suspended + trusted + no view → exact `On trusted network — 家😀`, icon Disconnected; with a notice → notice; Connected + trusted → `<name> · <ip> · …` | planned |
| T36 D4 disconnect skipped | `ui_model::trusted_tests::disconnect_path` | Connected → `[Disconnect(p, click)]`; Idle → none; click pending → none; prompt open → none | planned |
| T37 `make security` | `make security` | exit 0 | planned |
| T38 §13-7 core tested | all `trust`, `launch`, `reconnect`, `settings` tests run in `ocui-core` (no OS) | — | planned |

§8b: N/A — not security_sensitive or data_loss (task doc). Concurrency (general checklist): the two overlapping writers of the settings file are the window's in-flight job and the worker's clean-up; they run in order on the one `settings-worker` queue (by construction) — T28/T29. Roles: N/A — single-user app, no roles.

## Threat & Probe Matrix

| # | probe | expected | test |
| --- | --- | --- | --- |
| P1 | path change and SSID change in one turn | trust input before the network input | T23 |
| P2 | `FirstStateTaken` before the first trust report | by construction the driver sends its start report before taking any message; `WaitingTrust` covers the rest | T10 |
| P3 | `TrustedNetwork{on}` while `Attempting{sent: true}` | `Idle`, `CancelAttempt`; the sent Connect proceeds (Known limit 4) | T11 |
| P4 | drop on a trusted network after a manual connect | no reconnect, no `Lost` notice | T14, T34 |
| P5 | join while a click is pending / prompt open / Quit waits | no Disconnect, `trusted_disconnect_skipped` | T36 |
| P6 | read-only `settings.toml` | list empty in memory, trust off, controls disabled | T30, T18 |
| P7 | dangling-default clean-up | trust fields kept | T28 |
| P8 | SSID with `"` `\` `]` newline-like | toml escaping round-trips; Cc refused | T7, T6 |
| P9 | unknown CLAuthorizationStatus | not authorized, note shows | T4 |
| P10 | stalled CoreWLAN | driver times out, UI responsive, one read in flight | T25 |
| P11 | boundary 32/33 bytes multibyte, 50/51 entries | exact | T1, T2, T6 |
| P12 | v1 with v2 key, v3, wrong types | refused, store read-only | T6 |
| P13 | GaveUp{AuthFailed} then trusted | `Idle`; no password prompt source 3 | T11 |
| P14 | `trusted → untrusted` | no auto-connect (Out of Scope), policy stays Idle | T12 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| 010 drop `start(r)` | starts a connect | clamp | T12, T14 |
| 014 `wake_run`, `Resuming → Attempting`, `Offline + NetworkBack`, `Waiting + NetworkChanged`, `Waiting + Tick` | start a connect | clamp | T12, T13, T21, T23 |
| 022 launch connect | starts a connect | `LaunchRule::on_trust` | T10 |
| menu Connect, password prompt Connect (012), trust-pin continue (013), SSO sign-in (020) | user connects | allowed (manual) | T15 |
| writers of `settings.toml`: `AppCore::run` (4 + 3 jobs), `AppCore::after_job` clean-up, `SettingsStore::save` | rewrite the file | trust fields carried (`without_default`) | T28, T29 |
| Disconnect sources: menu, Quit, OTP cancel (018), trusted join | end a Tunnel | trusted join uses the menu path | T16, T36 |
| 015 notices from policy steps | user-visible text | no new event | T34 |
| `UiModel::on_launch_connect` (policy quiet check) | gate | unchanged; trust gated earlier | T10 |

## Outbound order

N/A — no outbound network call or job; the only outbound command is 009's existing `Disconnect`.

## Known limits

1. SSID spoofing (task KL1): a look-alike network stops auto-connect there.
2. Location permission needed on macOS 14+ (task KL2).
3. (new) The trust verdict survives sleep: a wake resume is decided on the pre-sleep verdict; the reading ≈2 s after wake applies from then on (moving between networks while asleep).
4. (new) A Connect the policy already sent before a trusted verdict lands is not undone; the Tunnel is ended only when the join rule (D3) and `disconnect_on_trusted` say so.
5. (new) The first reading after start is never a join: launching with a Tunnel up on a trusted network doesn't disconnect.
6. (new) SSIDs match by exact bytes: no Unicode normalization (NFC ≠ NFD), case-sensitive.
7. (new) After granting Location from `Add current network`, the user presses it again (the first read ran before the answer).
8. (new) A stuck CoreWLAN read keeps one blocking-pool thread; at most one read is in flight.
9. (new) The trusted Disconnect is skipped while the menu's `Disconnect` is disabled (click pending, Quit waiting, password prompt open).
10. (new) Unverified constants: the Info.plist keys (D9) and the entitlement (D10) are checked by `check-bundle.sh` / plutil, but their effect only by §11 QA on a signed build; the CLAuthorizationStatus raw values 0–4 come from the SDK header.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| DF1 `crates/core/src/settings/mod.rs:1-9` | "holding the Default Profile and whether the app connects it on launch … (`schema_version = 1` and the two keys of [`SETTINGS_KEYS`] after it) … No field holds a secret or personal data: an id and a bool." | "…, the Default Profile, Connect on launch and the Trusted networks (task 023) … (`schema_version = 2`, the four keys after it; a v1 file is migrated in memory) … No field holds a secret. `trusted_ssids` holds personal data (Wi-Fi names): it is stored only in this file (mode 0600) and never logged (`Ssid` has no `Display`; its `Debug` redacts)." |
| DF2 `crates/core/src/settings/codec.rs:1-14` | the v1 module docs | the v1/v2 key lists, the migration and `InvalidTrustedSsid` |
| DF3 `crates/core/src/lib.rs:15-16` | "the app settings file ([`settings`]: the Default Profile and Connect on launch; its store on Unix) and the connect-on-launch rule ([`launch`])" | "… Connect on launch and the Trusted networks …), the connect-on-launch rule ([`launch`]) and the Trusted network rule ([`trust`])" |
| DF4 `docs/01-technical-specs/01-architecture/architecture.md:19` | "settings.toml codec and store (Default Profile, Connect on launch)" | "… (Default Profile, Connect on launch, Trusted networks)" + new line `trust         the Trusted network rule and the Wi-Fi / Location ports, pure` |
| DF5 `architecture.md:53-54` | "the app settings (the Default Profile id and Connect on launch, task 022); versioned serde; written atomically; no secrets." | "… Connect on launch, task 022; the trusted Wi-Fi names and `disconnect_on_trusted`, task 023); versioned serde (v1 → v2 migration); written atomically, mode 0600; no secrets; the Wi-Fi names are personal data and are never logged." |
| DF6 `docs/01-technical-specs/07-coding-standards/app.md:189` | "`platform/login_item.rs` … (ADR 0006) and `platform/power.rs` for the NSWorkspace sleep/wake observer (ADR 0007): … (other than `platform`, `login_item` and `power`) forbid it" | "…, `platform/power.rs` … (ADR 0007) and `platform/wifi.rs` for the CoreWLAN and CoreLocation calls and delegates (ADR 0009): … (other than `platform`, `login_item`, `power` and `wifi`) forbid it" |
| DF7 `app.md` _Packaging and release_ sentence "`check-bundle.sh` checks, for `Contents/MacOS/agent`, …" | — | add "and that `NSLocationUsageDescription` and `NSLocationWhenInUseUsageDescription` are the strings `OpenConnect UI reads the Wi-Fi network name to recognise your trusted networks.` (task 023)" |
| DF8 `packaging/check-bundle.sh:5-14` | the Items list | add the two Info.plist key items |
| DF9 `packaging/agent.entitlements:3-4` | "None are needed yet" | the location entitlement with its why-comment |
| DF10 `crates/agent/Cargo.toml:78-84`, `crates/agent/src/platform/mod.rs:1-2`, `crates/agent/src/lib.rs:8-9` | "login_item and power" | "login_item, power and wifi (ADR 0009)"; lib.rs lists `MacWifiMonitor` |
| DF11 module docs: `runtime/reconnect.rs` (014 table), `runtime/system.rs` (event list), `ui/controller.rs` (task 023 paragraph), `ui_model/mod.rs` (status table), `launch.rs` (table), `reconnect/mod.rs` (tables), `notify/mod.rs` (unchanged: "every other input changes nothing" holds), `settings_worker.rs` (job list), `app_settings.rs` (`log_outcome` "the two values") , `settings_model/mod.rs`, `ui/settings_view.rs` (section paragraph) | the 022/014 texts | each gains the task 023 rows above |
| DF12 `docs/01-technical-specs/05-security/threat-model.md:31` | "`profiles.toml`, `settings.toml` (and later, …)" | add "the Wi-Fi SSID from CoreWLAN and the Location authorization (task 023)" |
| DF13 task doc §6 AC5, §8 (orchestrator: the implementer doesn't edit the task doc) | "or with no SSID, nothing is treated as trusted and the Settings note shows" | "with no SSID nothing is treated as trusted; without Location authorization (denied, restricted, revoked) the Settings note shows" + §8 Known limits 3–10 above |
| DF14 new `docs/01-technical-specs/01-architecture/decisions/0009-unsafe-for-corewlan-and-corelocation.md` | — | D11 (status accepted, context, decision, rejected: polling the SSID, `SCDynamicStore` AirPort key (SSID redacted on 14+), consequences: ADR 0006/0007's module list now includes `wifi.rs`) |

## Step-by-Step Instructions

1. `Cargo.toml`: `objc2-core-wlan = { version = "0.3.2", default-features = false }`, `objc2-core-location = { version = "0.3.2", default-features = false }` with reason comments; agent macOS deps with the features used (`CWWiFiClient`, `CWInterface`, `CWEventDelegate`, `CoreWLANTypes`, `CLLocationManager`, `CLLocationManagerDelegate`, `objc2-foundation`); `cargo deny` licence check through `make security`.
2. Core `trust/mod.rs` + `trust/tests.rs` (T1, T2, T4, T5, T8, T9, T16 watch, T17 Debug) — red first.
3. Core `settings`: struct, builders, codec v2, `codec_tests.rs` (T6, T7), store `get` clone; fix every `AppSettings` call site for the lost `Copy` (`grep -rn "AppSettings\|\.settings\b" crates`).
4. Core `launch` (T10), `reconnect` (`trusted_tests.rs`: T11–T13), `notify` (T34), `ui_model` (`trusted_tests.rs`: T35, T36), `settings_model/trusted.rs` + `trusted_tests.rs` (T3 unit, T30, T31), texts.
5. Agent runtime: `system.rs` event, `reconnect.rs` driver rows + `reconnect_tests.rs` (T21–T24), `mod.rs` UiMsgs, `settings_worker.rs` jobs + `without_default` (T28, T29 in `tests/app_settings_worker.rs`), `app_settings.rs` log fields.
6. Controller wiring + `tests/support/wifi.rs` (fake `WifiInfo` with a settable reading, a gate and a thread-name record; fake `LocationAccess` counting `request`/`open_settings`); add the two deps to the 8 test files that build `ControllerDeps`; `tests/trusted_flow.rs` (T3, T13–T20, T25).
7. `ui/settings_view.rs` section + kittest (T32).
8. `platform/wifi.rs` (ADR 0009), `platform/mod.rs`, `lib.rs`, `tray.rs` wiring; `platform::macos` URL open.
9. Packaging: `bundle.sh` two keys, `check-bundle.sh` checks, `agent.entitlements`; `tests/support/packaging.rs` fixture keys; `tests/bundle_check.rs` rows (T26, T27).
10. Docs DF1–DF12, DF14.
11. Runs (quick): `make tools-up`; `make x CMD="cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core -E '<changed modules>' && cargo nextest run -p agent -E '<changed tests>'"`; `make security`; `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G7 each with threat line, allow-list, default branch and test; §8b N/A (task doc) |
| 2 Kinds | pass | closed lists: `SsidError` (5), `LocationAuth` (5, `_ => Unknown`), `CurrentSsid` errors (3), driver triggers (D2 table), Settings section rows, `RequestLocation` sources (2), join rule (D3), skip tags (+2). Searched the task doc for named kinds: "denied, restricted, revoked" → `Denied`/`Restricted` (revoked = `Denied` after `Authorized`, T19); "Wi-Fi off / Ethernet only" → T20 |
| 3 Locks | N/A — no lock | the one writer of `settings.toml` is the `settings-worker` queue (022) |
| 4 Tests | pass | every AC (7), §8 (3 edge + KL), §9b (4), §13 (7 lines) maps to T-rows; new paths (stalled read, skipped disconnect, without_default) T25, T36, T28 |
| 5 Known limits | pass | 10 listed; new ones (3–10) go to the task doc §8 via DF13 |
| 6 Siblings | pass | `grep -rn "Effect::Attempt\|wake_run\|fn start\b\|on_launch_connect\|Effect::Connect" crates/core/src crates/agent/src` → policy rows, launch, menu/prompt/trust/SSO connects; `grep -rn "AppSettings::default()\|repo.save\|SettingsStore::save" crates/agent/src crates/core/src` → `AppCore::sanitized`, `after_job`, store `get` (fixed by `without_default`, T28); `grep -rn "Effect::Disconnect" crates` → menu, Quit, OTP cancel |
| 7 Doc fixes | pass | searched `grep -rn "settings.toml" docs README.md`, `grep -rn "login_item and power\|login_item\` (ADR 0006) and" .`, `grep -rn "schema_version = 1" crates/core/src/settings`, `grep -n "None are needed" packaging`, `grep -rn "an id and a bool" crates` → DF1–DF12; task doc wording → DF13 |
| 8 Outbound order | N/A — no outbound call or job | the only command is 009's existing `Disconnect` |
| 9 Stale text | pass | no "open decision" (D1–D13 carry the choice built); no round numbers; Rust test idioms only |
