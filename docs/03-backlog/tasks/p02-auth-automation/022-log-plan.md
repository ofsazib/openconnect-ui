# 022 — development plan

Task: [Desktop] Default Profile and connect on launch · branch
`task/022-default-profile-and-connect-on-launch` · run: quick · not security_sensitive ·
plan review: yes.

Merged base: 001–011, 021, 033 are on `dev`; 012, 013, 014, 018, 019, 020 are not. The launch
connect is 009's user Connect (`Effect::Connect` → `connect_task`), so it gets each prompt
(012 password, 018 code, 020 SSO, 013 pin) when that task hooks `connect_task`; today it is
the stored-password connect.

## Decisions for plan review

| # | Question | Built |
| --- | --- | --- |
| D1 | What counts as "a policy resuming (010)"? | Ruled (plan review F1): the Reconnect policy is `Waiting` or `Attempting` right after it took the first `Subscribe` state. `Idle` and `GaveUp` (010's start row for a recent `AuthFailed` / `CertUntrusted` / `CertMismatch` drop: nothing resumes, no Tunnel runs) are not resuming, so the launch connect runs (the click path brings 012's password prompt and 013's pin dialog once merged). A drop the user cancelled (010's `cancelled` marker) leaves the policy `Idle`, so Connect on launch still connects the Default Profile at the next start: the user's explicit setting (review N2). The driver reports `UiMsg::FirstStateTaken { policy_active }`; no launch connect when `policy_active`. |
| D2 | Where does `★` go when the Default Profile's item reads `Disconnect <name>` / `Cancel reconnect <name>`? | The name is written `★ <name>` in each of the three label forms: `★ Work`, `Disconnect ★ Work`, `Cancel reconnect ★ Work`. So exactly one menu item carries `★` in every state. The status line is unchanged. |
| D3 | `connect_on_launch = true` with no `default_profile` in the file. | Accepted and read as off (the in-memory type can't hold "on without a default": `Option<DefaultChoice>`); written as `connect_on_launch = false` on the next save. Not refused: refusing would make the file read-only for a harmless state. |
| D4 | "Cleared on the next save" (dangling id). | After each Settings-worker job that wrote `profiles.toml` (`Saved`, `Duplicated`, `Deleted`, `Imported`) and after each app-settings job, the worker checks `default_profile` against the store's list (only while `profiles.toml` is writable); an id not in the list → `settings.toml` written with no `default_profile` and `connect_on_launch = false`. Deleting the Default Profile is the same rule. A `Load` (window open) is not a save: it changes nothing. With `settings.toml` read-only (load error) the reconcile writes nothing (`SettingsStore::save` → `ReadOnly` before any I/O); when its save fails (`Io` / `Encode`) the file keeps its old bytes. In both cases the Profile job still reports its own outcome (`Deleted` etc.), the `AppSnapshot` sent after it carries `read_only` or `answered: None` with `error: Some(AppJobError::{ReadOnly, Io(kind), Encode})` and the window's General section keeps showing that error; the id now dangles, so it is read as unset (no `★`, no launch connect) and is cleared at the first save after the file is fixed (task doc Known limit 6). |
| D5 | Making another Profile the default while `Connect on launch` is on. | `connect_on_launch` keeps its value; the text then names the new default. |
| D6 | Is `settings.toml` re-read after start? | Yes, on each Settings-window open (the `Load` job also re-reads `settings.toml`), so a read-only file recovers once fixed, like `profiles.toml`. The launch rule uses the start-up read only. |
| D7 | Menu `★` accessible label. | muda menu items take one text label; with "Platform code: none new" the menu `★` is read by VoiceOver as the glyph's own name. Known limit 3. The Settings row's `★` is its own egui label with AccessKit label `default`. |

## Architecture & Design

### Modules and types

OS-neutral core (`crates/core`):

- `ocui_core::settings` (new, Unix for the store like `profile::store`):
  - `mod.rs`: `FILE_NAME = "settings.toml"`, `TEMP_FILE_NAME = ".settings.toml.tmp"`,
    `MAX_FILE_BYTES = 65_536`, `SCHEMA_VERSION = 1`, `SETTINGS_KEYS` = closed list
    `schema_version`, `default_profile`, `connect_on_launch`.
    `AppSettings { default: Option<DefaultChoice> }`, `DefaultChoice { profile: ProfileId,
    connect_on_launch: bool }` (private fields, getters, `AppSettings::with_default(id)`,
    `with_connect_on_launch(bool)` → no-op when no default, `cleared()`, `resolved(&[ProfileId])
    -> Option<DefaultChoice>` (unknown id → `None`)). `Default` = no default.
  - `codec.rs`: `decode(&[u8]) -> Result<AppSettings, SettingsLoadError>` walks
    `toml::de::DeTable` (parsed structure, like 001's codec); `encode(&AppSettings) -> String`
    via a private serde struct with exactly the three keys (`default_profile` omitted when
    unset, `connect_on_launch` always written).
    `SettingsLoadError` (closed, `thiserror`, no value from the file, no path): `TooLarge`,
    `Io(ErrorKind)`, `NotRegularFile`, `NotUtf8`, `Syntax`, `MissingSchemaVersion`,
    `UnsupportedSchemaVersion`, `UnknownKey { key: Option<String> }` (001's `safe_key` rule),
    `WrongType { key: SettingsKey }`, `InvalidProfileId`.
    A missing file → defaults (the store). A file with no keys (empty or comments only) →
    defaults, as 001 reads an empty `profiles.toml`; a file with keys but no
    `schema_version` → `MissingSchemaVersion`.
  - `store.rs`: `SettingsStore { dir, state: Writable(AppSettings) | ReadOnly(SettingsLoadError) }`
    with `open(dir)`, `reload()`, `get() -> AppSettings` (defaults while read-only),
    `load_error()`, `save(AppSettings) -> Result<(), SettingsStoreError>` (`ReadOnly` before any
    I/O; temp file `O_EXCL` 0600 → fsync → rename → dir fsync; a failure before the rename keeps
    the old file and the old value; test-only fail stages like 001). Read: `symlink_metadata`
    must be a regular file (a symlink → `NotRegularFile`), `metadata.len() > 64 KiB` →
    `TooLarge`, read through the opened handle with `take(MAX + 1)`, the handle's `metadata()`
    re-checked as a regular file. `SettingsStoreError` (closed): `ReadOnly`, `Io(ErrorKind)`,
    `Encode`.
- `ocui_core::launch` (new): the launch rule, pure, no clock of its own.
  `LAUNCH_DEADLINE = 60 s`. `LaunchRule::new(&AppSettings, &[ProfileId], started_at) ->
  (LaunchRule, Option<Skip>)`; `on_first_state(&TunnelState, now) -> Option<Skip>`;
  `on_policy(policy_active: bool) -> Decision` (`Connect(ProfileId)` | `Skip(Skip)` |
  `Nothing`); `on_tick(now) -> Option<Skip>`; `deadline() -> Option<Instant>`.
  `Skip` (closed, each with a `tag()`): `Off`, `NoDefault`, `DefaultUnknown`, `TunnelRunning`,
  `PolicyResuming`, `HelperLate`, `SettingsChanged`, `NotIdle` (review N1: the controller's
  tag when `on_launch_connect` returns no effect, so every launch outcome logs exactly one
  `launch_connect` or `launch_connect_skipped` line). States: `WaitingFirst { profile,
  deadline }` → `WaitingPolicy { profile, deadline }` (the same start deadline) → `Done`.
  `deadline()` is `Some(started_at + 60 s)` in both waiting states, `None` in `Done`. Every input not in the table → no change,
  no decision (default branch).

  | state | input | next | decision |
  | --- | --- | --- | --- |
  | (new) | `connect_on_launch` off or no default | `Done` | `Skip(Off)` / `Skip(NoDefault)` |
  | (new) | default id not in the start list | `Done` | `Skip(DefaultUnknown)` |
  | (new) | default known, on | `WaitingFirst{p, started_at + 60 s}` | — |
  | `WaitingFirst` | first state at `now > deadline` | `Done` | `Skip(HelperLate)` |
  | `WaitingFirst` | first state `Connecting` / `Connected` / `Disconnecting` | `Done` | `Skip(TunnelRunning)` |
  | `WaitingFirst` | first state `Idle` / `Exited` at `now ≤ deadline` | `WaitingPolicy{p, deadline}` | — |
  | `WaitingFirst` | tick at `now ≥ deadline` | `Done` | `Skip(HelperLate)` |
  | `WaitingFirst` | `on_policy(_)` | `WaitingFirst` | `Nothing` |
  | `WaitingPolicy` | tick at `now ≥ deadline` | `Done` | `Skip(HelperLate)` |
  | `WaitingPolicy{p}` | `policy_active = true` | `Done` | `Skip(PolicyResuming)` |
  | `WaitingPolicy{p}` | `policy_active = false` | `Done` | `Connect(p)` |
  | `WaitingPolicy` | a first state (re-sent) | `WaitingPolicy` | `Nothing` |
  | `Done` | any | `Done` | `Nothing` |

  The controller ticks the rule with the handled message's `now` before it applies
  `FirstStateTaken`, so a verdict that arrives after the deadline finds `Done` (`Nothing`).

- `ocui_core::ui_model`: `UiModel::set_default(Option<ProfileId>)`; the view writes the default
  Profile's name `★ <name>` in its item label (D2; `text::DEFAULT_MARK = "★"`);
  `UiModel::on_launch_connect(p, now) -> Vec<Effect>`: returns `on_click(MenuId::Profile(p))`
  only when the link is `Up(Idle | Exited)`, no reconnect view is `Waiting` / `Attempting`, and
  the item is enabled; every other case → no effect. So the launch connect is the same
  `Pending::Connect` click (Guard 3 of 009) and the same `Effect::Connect`.
- `ocui_core::settings_model`:
  - new `launch.rs`: `DefaultSection` (window-side model): `default`, `connect_on_launch`,
    `read_only: Option<SettingsLoadError>`, `error: Option<AppJobError>`, `in_flight:
    Option<AppSeq>`. `AppSeq` from a process-wide counter (like `WindowEpoch`).
    `on_make_default(selected, profiles) -> Option<AppJob>`, `on_set(on, profiles) ->
    Option<AppJob>`, `on_snapshot(&AppSnapshot)` (clears `in_flight` only when the snapshot
    answers its own seq), `view(profiles) -> LaunchView { checked, enabled, text:
    Option<String> /* "Connects <name> when the app starts" */, error: Option<String> }`.
  - `AppJob` (closed): `SetDefault { seq, id }`, `SetConnectOnLaunch { seq, on }`.
    `AppSnapshot { settings: AppSettings, read_only: Option<SettingsLoadError>, answered:
    Option<(AppSeq, Result<(), AppJobError>)>, error: Option<AppJobError> }` (`error`: the
    failure of the last write the worker tried, an app job's or a reconcile's; `None` after a
    write that succeeded; the window shows it in the General section). `AppJobError` (closed):
    `ReadOnly`, `UnknownProfile`, `NoDefault`, `Io(ErrorKind)`, `Encode`.
  - `SettingsMsg` gains `MakeDefault`, `SetConnectOnLaunch(bool)`, `App(Box<AppSnapshot>)`;
    `SettingsEffect` gains `App(AppJob)`. Allow-lists (exhaustive matches, compile-checked):

    | message | busy | read-only | prompt | sheet |
    | --- | --- | --- | --- | --- |
    | `MakeDefault` | refused | refused | refused | refused |
    | `SetConnectOnLaunch(_)` | passes | passes | refused | refused |
    | `App(_)` | passes | passes | passes | passes |

  - `SettingsView` gains `make_default: bool` (enabled: `editable()`, an `Existing` selection,
    not the current resolved default, `settings.toml` writable, no app job in flight) and
    `launch: LaunchView`; `Row` gains `default: bool` (resolved: at most one row).

Agent (`crates/agent`):

- `src/app_settings.rs` (new): `open_at_startup() -> Result<SettingsStore, OpenError>` in
  `profiles::data_dir()` (same 0700 directory rule), `log_outcome` (`app_settings_loaded` /
  `app_settings_load_failed` with the error text, no path, no value).
- `runtime/settings_worker.rs`: `SettingsRepo` trait (`reload`, `get`, `read_only`, `save`)
  with `SettingsStoreRepo` (debug `off_main()` assert like `StoreRepo`) and
  `UnavailableSettingsRepo`. `AppCore` (no thread): `run(AppJob, &[Profile]) -> AppSnapshot`
  (`SetDefault` of an id not in the list → `UnknownProfile`; `SetConnectOnLaunch(true)`
  without a resolved default → `NoDefault`; `false` always allowed when writable), `reconcile(
  &JobResult) -> Option<AppSnapshot>` (D4), `reload() -> AppSnapshot` (on `Job::Load`, D6).
  The worker's channel carries `enum WorkerJob { Profiles(Job), App(AppJob) }`, so app jobs run
  in order with Profile jobs; `SettingsWorker::send_app(AppJob)`. `WorkerCore::run` keeps its
  signature (existing tests untouched). Results: `UiMsg::AppSettingsDone(Box<AppSnapshot>)`,
  sent after the job's `SettingsDone`.
- `runtime/reconnect.rs`: after the step of `DriverMsg::State { first: true }` the driver sends
  `UiMsg::FirstStateTaken { policy_active: matches!(policy.state(), State::Waiting { .. } | State::Attempting { .. }) }` (once per
  driver; a re-sent first state can't happen: `first` is set once by the controller).
- `runtime/mod.rs`: `UiMsg` gains `FirstStateTaken { policy_active: bool }` and
  `AppSettingsDone(Box<AppSnapshot>)`.
- `ui/controller.rs`: `ControllerDeps` gains `app_settings: AppSettings`,
  `app_settings_error: Option<SettingsLoadError>`, `settings_repo: Box<dyn SettingsRepo>`.
  `Controller` holds `app: AppSnapshot` and `launch: LaunchRule` (built in `new` with
  `deps.now`; a skip at build is logged). Flow: `UiMsg::State` (first) → `launch.on_first_state`
  before `drive`; `UiMsg::FirstStateTaken` → `launch.on_policy` → on `Connect(p)` the
  controller re-checks (p still listed, still the default with `connect_on_launch` in `app`;
  else `Skip(SettingsChanged)`) → `model.on_launch_connect(p, now)` → the existing `run()`
  (driver `UserConnect`, `connect_task`); an empty effect list → `Skip(NotIdle)` logged (N1).
  Every handled message first calls `launch.on_tick(now)` (F2).
  `next_deadline` = min(model's, `launch.deadline()`). `UiMsg::AppSettingsDone` → `app`,
  `model.set_default`, `SettingsMsg::App` to the open window. `open_settings` sends the window
  `SettingsMsg::App(app)` after `SettingsState::new`. `SettingsEffect::App(job)` →
  `worker.send_app`. Logs: `launch_connect` (`profile_id`), `launch_connect_skipped`
  (`reason` = `Skip::tag()`).
- `ui/tray.rs`: `TrayOptions` gains the start-up settings and repo; passes them through.
- `main.rs`: opens `settings.toml` at start-up after the Profile store (before the event loop,
  like 001), logs the outcome.
- `ui/settings_view.rs`: list row: a separate `★` label after the name for the default row,
  AccessKit label `default`; editor: `Make Default` button (AccessKit label = its text) →
  `MakeDefault`; General section: `Connect on launch` checkbox (`add_enabled(launch.enabled)`)
  → `SetConnectOnLaunch`, the `Connects <name> when the app starts` note, the inline error.

### Threads

| work | thread |
| --- | --- |
| `settings.toml` first read | main thread at start-up, before the event loop (001's rule for `profiles.toml`) |
| every later `settings.toml` read and write | `settings-worker` (debug assert `off_main` in `SettingsStoreRepo`) |
| launch rule, `★`, window model | main thread, pure (no I/O) |
| launch connect | `connect_task` on the tokio runtime (009) |
| policy verdict | the Reconnect policy driver task (010) |

### IPC messages

No Agent ⇄ Helper change. In-process messages only: `UiMsg::FirstStateTaken`,
`UiMsg::AppSettingsDone`, `SettingsMsg::{MakeDefault, SetConnectOnLaunch, App}`,
`SettingsEffect::App`, `WorkerJob::App`.

## Guards

| guard | mechanism | invariant | threat line | closed allow-list (passes) | default branch / test |
| --- | --- | --- | --- | --- | --- |
| G1 `settings.toml` decoder | parsed structure (`DeTable` walk), by construction typed output | only the three keys, the right TOML types, `schema_version = 1`, a canonical v4 id reach `AppSettings` | a hand-edited or corrupted file (not an attacker: the dir is the user's 0700); not a symlink swap after the check (Known limit 4) | `schema_version` (integer 1), `default_profile` (string, `ProfileId::parse`), `connect_on_launch` (bool) | any other key → `UnknownKey` (T3 with a key the test makes up, `zz_test_key`); any other type → `WrongType` |
| G2 launch rule | closed state table in `LaunchRule` | at most one `Connect` per Agent start, only from `WaitingPolicy` with `policy_active = false` | a second or unwanted connect at start | the one `Connect(p)` row | every other (state, input) → `Nothing` (T12 loops every input over `Done` and over each state) |
| G3 `UiModel::on_launch_connect` | `match` on the link state + the view's enabled flag | a launch connect never disconnects or cancels a reconnect | the 009 click path toggling a running Tunnel | link `Up(Idle)` / `Up(Exited)`, no `Waiting` / `Attempting` view, item enabled | every other link / view → no effect (T14 table) |
| G4 window allow-lists | exhaustive `match` (compiler) | new messages placed in each of the four filters | a click while busy / prompt / sheet | the table above | a new variant fails to compile |
| G5 worker `AppCore` | match on `AppJob` + list check | `default_profile` names a listed Profile; `connect_on_launch` on only with a default | a stale window sending an id deleted meanwhile | `SetDefault` of a listed id; `SetConnectOnLaunch(false)`; `SetConnectOnLaunch(true)` with a resolved default | `UnknownProfile` / `NoDefault` / `ReadOnly`, file unchanged (T18) |

## Test Table

Status: every row T1–T31 (with T11b, T19b, T21b–T21d) `pass` at its build commit (`022-log-imp-r1.md` → _Commands run_); T32, T34, T36 `N/A` as written; T33, T35 point to passing rows. The quick final runs on the merged HEAD are pending (origin/dev moved). "core" = `crates/core`, "agent" = `crates/agent`.

| # | source | test (file :: name) | red → green assertion |
| --- | --- | --- | --- |
| T1 | AC1 round trip, §13 l.1 | core `src/settings/codec_tests.rs` :: `round_trip_every_shape` + proptest `encode_decode_round_trip` | each of (no default), (default, off), (default, on) and proptest over `AppSettings`: `decode(encode(s)) == Ok(s)`; the exact text `schema_version = 1\ndefault_profile = "<id>"\nconnect_on_launch = true\n` |
| T2 | AC1 missing file, §13 l.1 | core `tests/app_settings_store.rs` :: `missing_file_is_defaults` | temp dir with no file → `get() == AppSettings::default()`, `load_error() == None`, no file created |
| T3 | AC1 unknown key, G1 | core `tests/app_settings_store.rs` :: `unknown_key_read_only_file_unchanged` | file with `zz_test_key = 1` → `load_error() == Some(UnknownKey{key: Some("zz_test_key")})`, `save(..) == Err(ReadOnly)`, file bytes equal before/after |
| T4 | AC1 bad type | same file :: `bad_type_read_only_file_unchanged` (table: `default_profile = 1`, `connect_on_launch = "yes"`, `schema_version = "1"`) | `WrongType{key}` per row, `save` → `ReadOnly`, bytes unchanged |
| T5 | AC1 unknown version | same :: `unknown_schema_version_read_only` (`0`, `2`, `99999999999999999999`) | `UnsupportedSchemaVersion`, bytes unchanged |
| T6 | §8b 64 KiB cap, §13 l.1 | same :: `cap_64_kib_both_sides` | a valid file padded with a comment to exactly 65 536 bytes loads; 65 537 → `TooLarge`, bytes unchanged |
| T7 | G1 other shapes | core `codec_tests.rs` :: `refused_shapes` (table: not UTF-8, syntax error, missing `schema_version`, non-v4 id, a symlink path, a directory) | each named `SettingsLoadError`; no error text contains a value from the file |
| T8 | D3 | core `codec_tests.rs` :: `on_without_default_reads_off` | `connect_on_launch = true` alone → `Ok(default)`; `encode` of it writes `connect_on_launch = false` |
| T9 | 001 pattern: atomic, 0600 | core `src/settings/store.rs` tests :: `save_is_atomic_mode_0600`, `interrupted_save_keeps_old_file` | mode `0o600`; each fail stage before rename → old bytes, old `get()`, no temp file |
| T10 | AC4 / §13 l.3 each case | core `src/launch_tests.rs` :: `launch_rule_table` (parametrized: on/off × default set/unset/unknown × first state Idle/Exited/Connecting/Connected/AwaitingOtp/Disconnecting/Suspended × policy active/idle) | exactly the table's decision per row; `Connect(p)` only for (on, known, Idle/Exited, policy idle) |
| T11 | AC6 / §13 l.5 (injected time) | core `launch_tests.rs` :: `helper_late_both_sides` | first state at `start + 60 s` → `WaitingPolicy`; at `start + 60 s + 1 ns` → `Skip(HelperLate)`; tick at `start + 59.999 s` → `None`, at `start + 60 s` → `Skip(HelperLate)`, then a first state → `Nothing` |
| T11b | F2: `WaitingPolicy` deadline | core `launch_tests.rs` :: `verdict_after_deadline_is_dropped` | first state `Idle` at `start + 10 s`, no verdict; `deadline() == Some(start + 60 s)`; tick at `start + 59.999 s` → `None`; tick at `start + 60 s` → `Skip(HelperLate)`; then `on_policy(false)` → `Nothing`; `on_policy(_)` in `WaitingFirst` → `Nothing`, state unchanged |
| T12 | G2 default branch | core `launch_tests.rs` :: `done_ignores_every_input` | from `Done` (each skip reason) every input → `Nothing`; a second `on_policy(false)` after a `Connect` → `Nothing` |
| T13 | AC5 / §13 l.4 | core `launch_tests.rs` :: `dangling_default_is_unset` | default id not in the list → `Skip(DefaultUnknown)`, never `Connect` |
| T14 | G3, AC4 "exactly one" | core `src/ui_model/default_tests.rs` :: `launch_connect_only_when_idle` (table: Starting, Down, Up(Idle), Up(Exited), Up(Connecting p), Up(Connected p), Up(Disconnecting), Up(AwaitingOtp p), reconnect Waiting, pending click, quitting) | `Effect::Connect(p, _)` and `pending() == Some(Connect(p))` only for Up(Idle)/Up(Exited); every other row → `[]`, pending unchanged |
| T15 | AC2 menu `★`, D2 | core `ui_model/default_tests.rs` :: `one_star_in_every_label_form` | labels `★ Work`, `Disconnect ★ Work`, `Cancel reconnect ★ Work`; count of items containing `★` == 1 for each state; `set_default(None)` and an unknown id → 0 |
| T16 | AC2 Settings `★` + Make Default | core `src/settings_model/default_tests.rs` :: `make_default_sets_one_star` | `MakeDefault` with Work selected → `[App(SetDefault{id: Work})]`; after the snapshot `rows.iter().filter(|r| r.default).count() == 1`; `make_default` false for the default row, for `New`, while busy, read-only, prompt, sheet, in flight |
| T17 | AC3 checkbox disabled, text | core `settings_model/default_tests.rs` :: `connect_on_launch_enabled_only_with_default` | no default → `launch.enabled == false`, `text == None`, `SetConnectOnLaunch(true)` → `[]`; default Work → enabled, `text == Some("Connects Work when the app starts")`, → `[App(SetConnectOnLaunch{on: true})]`; settings read-only → disabled + error text |
| T18 | G5, AC2 worker | agent `tests/app_settings_worker.rs` :: `set_default_and_refusals` | `SetDefault(listed)` writes `default_profile`; `SetDefault(unlisted)` → `UnknownProfile`, file unchanged; `SetConnectOnLaunch(true)` without default → `NoDefault`; read-only file → `ReadOnly`, bytes unchanged |
| T19 | AC3 delete clears both, §13 l.2 | agent `tests/app_settings_worker.rs` :: `delete_default_clears_both` | `Job::Delete(default)` then reconcile → file has no `default_profile`, `connect_on_launch = false`; `Delete(other)` → file unchanged |
| T19b | F4: delete with `settings.toml` read-only or failing | agent `tests/app_settings_worker.rs` :: `delete_default_settings_read_only` (rows: unknown-key file; a fake `SettingsRepo` whose `save` returns `Io(Other)`) | outcome `Deleted{id}`, Profile gone from `profiles.toml`; `settings.toml` bytes unchanged; snapshot `read_only == Some(UnknownKey{..})` (row 1) / `answered == None` with `error == Some(Io(Other))` (row 2); `UiModel` with that snapshot shows 0 `★` (id dangles) |
| T20 | AC5 cleared on save, §13 l.4 | agent `tests/app_settings_worker.rs` :: `dangling_cleared_on_next_save` | file default = unknown id; `Job::Load` → unchanged (D4); `Job::Save` of any Profile → cleared; profile store read-only → no settings write |
| T21 | AC4 through the app, §13 l.3 (fake Helper, injected start) | agent `tests/launch_flow.rs` :: `connects_once_after_first_state` | fake initial `Idle`, settings (Work, on) → exactly one `Connect` frame for Work (`wait_for("Connect", 1)`, then none more within `QUIET`); the frame's profile id is Work |
| T21b | F3: §13 l.3 off / no default / dangling through the fake Helper | `launch_flow.rs` :: `no_connect_when_off_or_no_default` (rows: default Work + off; the D3 file `connect_on_launch = true` with no `default_profile`; on with a dangling id) | 0 `Connect` frames within `QUIET` after `FirstStateTaken`; one `launch_connect_skipped` line with `reason` = `off` / `no_default` / `default_unknown` per row (`capture_logs`) |
| T21c | F1: `GaveUp` at start is not resuming | `launch_flow.rs` :: `connects_after_policy_gave_up_at_start` | fake initial `Exited{Work, AuthFailed, was_connected: true, at: wall}` → reconnect view `GaveUp`; exactly one `Connect` frame (the launch connect) within `QUIET` |
| T21d | N1: refused launch connect logs a tag | `launch_flow.rs` :: `launch_refused_logs_not_idle` | a user click on Home handled between the first state and `FirstStateTaken` (pending click) → only Home's `Connect` frame; one `launch_connect_skipped` line with `reason=not_idle` |
| T22 | AC4 tunnel running | `launch_flow.rs` :: `no_connect_when_tunnel_running` (initial `Connected(Work)`, `Connecting(Home)`, `AwaitingOtp(Work)`, `Disconnecting`) | 0 `Connect` frames within `QUIET` after `FirstStateTaken`; one `reason="tunnel_running"` line each |
| T23 | AC4 policy resuming | `launch_flow.rs` :: `no_connect_when_policy_resumes` | initial `Exited{Work, was_connected: true, at: wall}` → the driver's `Attempt`/`Waiting`; no launch `Connect`: the only `Connect` frames are the policy's (after its delay), counted 1 not 2 |
| T24 | AC6 / §13 l.5 | `launch_flow.rs` :: `helper_silent_60s_no_connect` | no socket until `now = start + 61 s` (handle `Tick` at that `now`), status `Helper not running`; then `FakeHelper::start_at` with `Idle` → 0 `Connect` frames |
| T25 | §8 two instances | `launch_flow.rs` :: `already_connected_reply_is_quiet` | fake scripted `Refused{AlreadyConnected}` → `pending() == None`, status not an error, 1 `Connect` frame only |
| T26 | settings changed before the verdict | `launch_flow.rs` :: `default_changed_before_verdict_skips` | `AppSettingsDone` with no default before `FirstStateTaken` → 0 `Connect` frames |
| T27 | §13 l.6 UI thread | agent `tests/app_settings_worker.rs` :: `app_job_runs_on_worker_and_ui_stays_responsive` | gated fake `SettingsRepo::save` records `thread::current().name() == Some("settings-worker")`; while gated, `Controller::handle(Tick)` returns |
| T28 | §4c accessibility, glyph | agent `ui/settings_view.rs` tests :: `star_label_default_and_controls_labelled` | kittest: a node with label `default` next to the default row; `Make Default` and `Connect on launch` nodes exist with those labels; `★` and the new texts render (no missing-glyph panic) |
| T29 | §4c checkbox / button UI states | `settings_view.rs` tests :: `launch_controls_follow_view` | `make_default = false` → button disabled; `launch.enabled = false` → checkbox disabled; click → `MakeDefault` / `SetConnectOnLaunch(true)` in `out` |
| T30 | log ids only | agent `tests/launch_flow.rs` :: `launch_logs_ids_and_tags` (`capture_logs`) | `launch_connect` line has `profile_id=<id>`; no line contains the Profile name or server |
| T31 | D1 driver verdict (F1 table) | agent `src/runtime/reconnect_tests.rs` :: `first_state_taken_reports_policy` | rows: `Idle` first → `policy_active: false`; `AwaitingOtp` first → `false`; recent `Exited{was_connected, Exited(code 1)}` (→ `Waiting`) → `true`; recent `Exited{CookieRejected}` (→ `Attempting`) → `true`; recent `Exited{AuthFailed}` (→ `GaveUp`) → `false`; the cancelled drop (marker = `(p, at)`) → `false`; one `FirstStateTaken` per driver |
| T32 | §8 SSO at launch | `launch_flow.rs` :: `sso_default_at_launch_starts_sign_in` (pinned SSO Work, default, on, `Idle` at start) | launcher entered once; status `Signing in to Work in your browser…`; 0 `Connect` frames; one `event="launch_connect"` line with Work's id |
| T32b | 013 at launch (Known limit 5) | `launch_flow.rs` :: `unpinned_default_at_launch_probes_first` (rows: password, SSO; unpinned Work; the fake answers the probe with a pin) | 1 `ProbeFingerprint` frame, 0 `Connect` frames, launcher not entered, `trust_view() == FirstUse{..}` |
| T33 | §13 l.6 core in ocui-core with temp dir | T2–T9 run in `ocui-core` on a `tempfile` dir | — |
| T34 | §8b hostile shapes | N/A — not security_sensitive / data_loss; the validation lines are T3–T7 | — |
| T35 | §9b 010 runs first | T23, T31 | — |
| T36 | Invariants: secrets | N/A — no secret is read, stored or logged by this diff; `settings.toml` holds an id and a bool (T1 exact text) | — |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| first state arrives, user clicks Home before `FirstStateTaken` | the click's pending freezes items; `on_launch_connect` finds the item disabled → no second connect | T14 (pending row), T21 |
| `FirstStateTaken` never comes (driver gone), or comes after 60 s | `WaitingPolicy` tick at deadline → `Skip(HelperLate)`, logged once; a later verdict → `Nothing` | T11b |
| Helper down then up within 60 s | first state still `first` (controller flag), rule runs | T21 variant: `start_at` at 5 s |
| Default Profile deleted while the window is open with a `MakeDefault` in flight for it | worker → `UnknownProfile`; window clears `in_flight` on its own seq | T18 |
| snapshot from a reconcile arrives while an app job is in flight | `in_flight` stays until its own seq | T16 |
| two app jobs queued | run in order on the worker channel | T18 |
| a 0-byte or comment-only `settings.toml` | defaults | T7 (rows `""` and `# c` → `Ok(default)`) |
| `settings.toml` is a symlink / dir / FIFO-like | `NotRegularFile`, read-only, never followed for write (rename replaces the link) | T7 |
| `profiles.toml` read-only at start, settings name a default | `DefaultUnknown` (list empty), no connect, no settings write | T13, T20 |
| Quit during the wait | `Exit` ends the controller (its runtime and driver stop) before any verdict; no connect | T21 variant `quit_before_verdict_no_connect` |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| 009 user click Connect | starts a connect | the launch connect is that path (`on_click` behind G3) | T14, T21 |
| 010 policy attempt | starts a connect at start | decided first (D1); launch skips only for `Waiting` / `Attempting` | T23, T21c, T31 |
| 024 hotkey (future) | toggles the default | reads the same `AppSettings` | Known limit 9 |
| Settings `Delete` (only Profile remover) | default disappears | reconcile (D4) | T19 |
| `Load` job / external edit of `profiles.toml` | default may dangle | read as unset; cleared at next save | T13, T20 |
| Import (`add_many`), Duplicate, Save update | write `profiles.toml`, ids kept | reconcile runs, no change when listed | T20 |
| a second Agent instance (task §8) | writes settings.toml | atomic rename, last write wins; no lock | Known limit 7 (F5 text) |

## Outbound order

N/A — no outbound call or job; the connect is 009's existing path.

## Known limits

1. A launch connect that needs a prompt shows it right after login; no "silent only" mode
   (task §8).
2. One Default Profile, not "per Profile" (task §8).
3. The menu's `★` has no separate accessible label (muda item text only, no platform code);
   VoiceOver reads the glyph's name. The Settings row's `★` is labelled `default`.
4. The `settings.toml` read checks `symlink_metadata` then the opened handle; a swap between
   the two is followed once (the directory is the user's own 0700 folder). Writes never follow
   a link (rename replaces it).
5. Prompts of 012/013/018/020 at launch: all four are on `dev`; the launch connect is the click path, so each shows as for a click (T21c 012, T32b 013, T32 020; 018 / 019 through the click path's own tests).
6. With `settings.toml` read-only or its write failing, deleting the Default Profile leaves
   `settings.toml` unchanged; the id is read as unset and cleared at the first save after the
   file is fixed (D4, T19b).
7. Two Agent instances both write `settings.toml`; each write is a whole-file rename, the last
   one wins.
8. `settings.toml` errors carry no line number (three keys; the key or kind is named). (Plan
   only.)
9. 023 (Trusted network skip) and 024 (hotkey) are not built; the launch rule has no Trusted
   network check yet. (Plan only.)

Numbers 1–7 match the task doc's §8 Known limits.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `docs/01-technical-specs/01-architecture/architecture.md:46` (after the `reconnect.toml` bullet) | — | `- settings.toml in the same directory — owned by the Agent; the app settings (the Default Profile id and Connect on launch, task 022); versioned serde; written atomically; no secrets.` |
| `docs/01-technical-specs/01-architecture/architecture.md:18` (core list) | — | `  settings/     settings.toml codec and store (Default Profile, Connect on launch)` and `  launch        the connect-on-launch rule, pure` |
| `docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md:28` | `` `profiles.toml` and the Reconnect policy's `reconnect.toml` (Application Support) `` | `` `profiles.toml`, the Reconnect policy's `reconnect.toml` and the app settings' `settings.toml` (Application Support) `` |
| `docs/01-technical-specs/05-security/threat-model.md:23` | `` Agent ⇄ `profiles.toml`. `` | `` Agent ⇄ `profiles.toml` and `settings.toml`. `` |
| `threat-model.md:29` | `` - `profiles.toml` (and later, imported AnyConnect XML / command lines). `` | `` - `profiles.toml`, `settings.toml` (and later, imported AnyConnect XML / command lines). `` |
| `threat-model.md:39` | `` `profiles.toml`, openconnect output `` | `` `profiles.toml`, `settings.toml`, openconnect output `` |
| `crates/core/src/lib.rs:1-13` (crate docs) | module list | add `the app settings file ([`settings`], Unix store)` and `the connect-on-launch rule ([`launch`])` |
| `crates/agent/src/profiles.rs:1-3` | `names the same directory for the Reconnect policy's cancelled-drop marker` | `… marker (reconnect.toml, task 010) and the app settings (settings.toml, task 022)` |
| `crates/agent/src/ui/controller.rs` module docs | — | a task 022 paragraph: the launch rule and its messages |
| `crates/agent/src/runtime/settings_worker.rs` module docs | job list | add `App` jobs and the reconcile rule (D4) |
| `crates/core/src/ui_model/mod.rs` module docs | label rules | add the `★ <name>` rule (D2) and `on_launch_connect` |
| `crates/core/src/settings_model/mod.rs` allow-list table | four rows | add the three new messages per the table above |
| task doc §2, §4c, §8 (orchestrator) | — | applied by the orchestrator from 022-log-rev-r1-plan.md F5 (Known limits 3–7) |

## Step-by-Step Instructions

1. core `src/settings/{mod,codec,store}.rs` + `codec_tests.rs`, `tests/app_settings_store.rs`
   (T1–T9), `lib.rs` `pub mod settings` (`#[cfg(unix)]` on the store).
2. core `src/launch.rs` + `launch_tests.rs` (T10–T13).
3. core `ui_model`: `set_default`, label rule, `on_launch_connect`, `text::DEFAULT_MARK`;
   `default_tests.rs` (T14, T15).
4. core `settings_model/launch.rs`, new messages/effect, allow-lists, view fields;
   `default_tests.rs` (T16, T17).
5. agent `runtime/settings_worker.rs`: `SettingsRepo`, `AppCore`, `WorkerJob`, `send_app`;
   `runtime/mod.rs` `UiMsg` variants; `tests/app_settings_worker.rs` (T18–T20, T27).
6. agent `runtime/reconnect.rs`: `FirstStateTaken` (T31).
7. agent `app_settings.rs`, `main.rs`, `ui/tray.rs`, `ui/controller.rs` wiring; update the four
   `ControllerDeps` literals (`menu_flow`, `reconnect_flow`, `settings_flow`, `tray`) with
   defaults; `tests/launch_flow.rs` (T21–T26, T30).
8. agent `ui/settings_view.rs`: `★` label, `Make Default`, checkbox; tests T28, T29.
9. Doc fixes rows; final runs (quick): lint + types on touched files, the changed tests,
   `make security`; claims scan.

## Plan fix

Review: `022-log-rev-r1-plan.md` (F1–F4 normal; F5, F6 applied by the orchestrator in de77ed6;
N1, N2 accepted).

| finding | what changed |
| --- | --- |
| F1 | D1 ruled: `policy_active` = `Waiting` / `Attempting` only; `GaveUp` at start connects. Driver bullet uses `matches!(…, Waiting | Attempting)`. T31 rows for `Waiting`, `Attempting`, `GaveUp`, cancelled drop; new T21c (one launch `Connect` after `GaveUp`). Siblings 010 row updated. |
| F2 | `WaitingPolicy { profile, deadline }` keeps the start deadline; rows `WaitingPolicy × tick ≥ deadline → Skip(HelperLate)`, `WaitingFirst × on_policy → Nothing`, `WaitingPolicy × re-sent first state → Nothing`; `deadline()` defined for both waiting states; the controller ticks the rule before each message. New T11b; probe row rewritten. |
| F3 | New T21b: off / D3 file / dangling id through the fake Helper, 0 `Connect` frames and the skip tag per row. |
| F4 | D4 states the read-only and failed-write cases; `AppSnapshot.error` added; Known limit 6 (= task doc §8 limit 6); new T19b. |
| N1 | `Skip::NotIdle` (tag `not_idle`) logged when `on_launch_connect` returns no effect; new T21d. |
| N2 | D1 has the cancelled-drop line; T31 row. |
| numbering | Plan Known limits 1–7 now match the task doc's §8 (F5); plan-only limits are 8 and 9. |

Doc fixes added by this round: none beyond F5's rows (the new behaviours — D1 ruling, `GaveUp`
connects, the 60 s verdict deadline, read-only reconcile — are already in the task doc §2 / §4c /
§8 as F5 wrote them: `grep -n "Waiting or Attempting\|within 60 s\|read-only or its write failing" docs/03-backlog/tasks/p02-auth-automation/022-default-profile-and-connect-on-launch.md`).

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G5 each have threat line, allow-list, default branch and test (T3/T7, T12 + T11b, T14, compile, T18) |
| 2 Kinds | pass | closed lists: `SETTINGS_KEYS` (3), `SettingsLoadError` (10), `SettingsStoreError` (3), `Skip` (8, with `NotIdle`), `AppJob` (2), `AppJobError` (5); `TunnelState` 5 variants placed (`grep -n "pub enum TunnelState" -A30 crates/core/src/ipc/tunnel.rs`: Idle, Connecting, Connected, Disconnecting, Exited); policy `State` 4 variants placed (`grep -n "pub enum State" -A20 crates/core/src/reconnect/mod.rs`: Idle, Waiting, Attempting, GaveUp → active only Waiting/Attempting); every `LaunchRule` state × input pair has a row or falls to `Nothing` |
| 3 Locks | N/A — no lock; ordering by the worker's single channel (`WorkerJob`) |
| 4 Tests | pass | AC1→T1–T7, AC2→T15/T16/T18, AC3→T17/T19/T19b, AC4→T10/T21/T21b/T21c/T22/T23, AC5→T13/T20/T21b, AC6→T11/T11b/T24; §13 l.3 each case through the fake Helper → T21–T23, T21b, T21c; §8 SSO→T32, 013→T32b, two instances→T25; N1→T21d |
| 5 Known limits | pass | 9 listed; 1–7 equal the task doc §8 (read side by side); 8, 9 plan-only |
| 6 Siblings | pass | `grep -rn "Effect::Connect\|Attempt {" crates/agent/src` → click path and driver attempts; `grep -rn "repo.delete" crates/agent/src/runtime/settings_worker.rs` → `Job::Delete` only remover; writers of `settings.toml`: `AppCore::run`, `AppCore::reconcile`, a hand edit (G1), a second instance (Known limit 7) |
| 7 Doc fixes | pass | `grep -rn "reconnect.toml\|profiles.toml" docs/01-technical-specs` → architecture.md:18,44,46, tech spec :28, threat-model :23,29,39 — each a row (F5 exact text); `grep -rni "default profile\|connect on launch" docs/01-technical-specs README.md` → no hits |
| 8 Outbound order | N/A — no outbound call |
| 9 Stale text | pass | `grep -n "Known limit 6\|Known limit 8" 022-log-plan.md` → references match the renumbered list; D1 no longer says `GaveUp` skips |
