# 009 — development plan

Task: [Desktop] Tray menu with Connection state, per-Profile connect and reattach · branch
`task/009-tray-menu-with-connection-state-per-profile-connect-and-reattach` · run: quick ·
security_sensitive.

## Rulings (plan review r1: R5 → F1 fix, R8 → F2 fix, the rest accepted)

The task doc left these open; plan review r1 (`009-log-rev-r1-plan.md`) ruled them. The
_Built_ column is what the build does.

| # | Question | Built | Rows it touches |
| --- | --- | --- | --- |
| R1 | Icon for `Helper not running` | `Error` (ring with slash) | T1, T11 |
| R2 | Icon for `Disconnecting…` (not one of the five named) | `Disconnected` (outline ring), static | T1 |
| R3 | Reason texts other than `authentication failed` | `CertUntrusted` → `server certificate not trusted`; `CertMismatch` → `server fingerprint mismatch`; `CookieRejected` → `session cookie rejected`; `Exited{..}` → `openconnect exited` | T2 |
| R4 | Notice texts the doc doesn't name | Keychain `Other`/`InvalidInput`/`InvalidCookie` → `Keychain error`; `Refused{OpenconnectUnavailable}` → `Error: openconnect unavailable`; `Refused{SpawnFailed}` → `Error: openconnect could not start` | T12, T30, T40 |
| R5 (changed by F1) | What the menu shows before the first Helper answer | The tray item is created on the first link message (first `StateChanged`, or `HelperDown`), or by a main-thread deadline at start + 5 s (`TRAY_DEADLINE`) if neither has come, rendering the `Starting` view: icon `Disconnected`, status `Starting…`, every Profile item disabled, `Settings…` disabled, `View logs` and `Quit` enabled (Quit → `[Exit(0)]`). Separately, each subscription attempt must deliver its first `StateChanged` within `FIRST_EVENT_DEADLINE = 5 s` of the connect (connect + `Hello` + ack + `Subscribe` + first event), else it counts as a failed attempt (`HelperDown`, backoff). | T33, T43, T46, T47 |
| R6 | How "Disconnect still works" for an unknown active Profile | An extra enabled item `Disconnect` (id `disconnect`) after the Profile items, only while the active Profile id matches no Profile | T3, T14, T41 |
| R7 | `Connecting` for an unknown Profile id | `Connecting (unknown Profile)…`; `Connected` unknown is exactly `Connected (unknown Profile)` (no IP, no uptime, as §2 writes it) | T1, T14 |
| R8 (changed by F2) | Tray mode needs a socket override so `tray_quit` never talks to an installed Helper | **Debug builds only**: `--socket` is accepted without `--ping-helper` and sets the tray's socket. In release builds, a parsed check refuses it (F9): `cli::check_socket_flag(cli: &Cli, release: bool) -> Result<(), clap::Error>` returns a clap `MissingRequiredArgument` error (exit 2) when `release && cli.socket.is_some() && !cli.ping_helper`; `main` calls it with `!cfg!(debug_assertions)` right after `Cli::parse`, before logging starts and before any socket is opened, and exits through `err.exit()`. Both builds compile the check; the debug suite tests both values of `release`. The tray in release uses only `SocketPath::production()`. | T43, T44 |
| R9 | IPC `Status` (4c) | Not sent: the `Subscribe` stream's first event is the current state (§2 Reattach). Doc fix row D1 | — |

## Architecture & Design

### Modules and types

**OS-neutral core — `crates/core/src/ui_model/`** (new; `pub mod ui_model;` in `lib.rs`, no OS
crate, no runtime; time is passed in as `std::time::Instant` and Unix seconds):

- `mod.rs` — `UiModel`, the one state value; message handlers; docs with the closed tables.
- `view.rs` — `View { icon: IconKind, frame: AnimFrame, status: String, items: Vec<ItemSpec> }`,
  `ItemSpec { id: MenuId, label: String, enabled: bool, checked: bool }` plus
  `ItemSpec::Separator`; `IconKind` (closed: `Disconnected`, `Connecting`, `Connected`,
  `Reconnecting`, `Error`); `fn view(&UiModel, now: Instant) -> View`.
- `action.rs` — `MenuId` (closed: `Status`, `NoProfiles`, `Profile(ProfileId)`, `Disconnect`,
  `Settings`, `ViewLogs`, `Quit`) with `as_str()` (`status`, `no_profiles`, `profile:<uuid>`,
  `disconnect`, `settings`, `view_logs`, `quit`) and `MenuId::parse(&str) -> Option<MenuId>`
  (exact match of that closed list; `profile:` + `ProfileId::parse`; every other string → `None`).
- `text.rs` — `reason_text(&ExitReason) -> &'static str` (R3 table, by variant only),
  `Notice` (closed: `NoSavedPassword(ProfileId)`, `KeychainLocked`, `KeychainDenied`,
  `KeychainError`, `OpenconnectUnavailable`, `SpawnFailed`) with `text(name)`,
  `uptime_text(Duration) -> String` (`up Xm` below 1 h, `up Xh Ym` from 1 h), `anchor(now:
  Instant, wall_now: u64, since: u64) -> Instant`.

`UiModel` fields: `profiles: Vec<ProfileEntry>` (sorted by `ProfileName::key()`, then id),
`link: Link` (`Starting` | `Down` | `Up(TunnelState)`), `last_active: Option<ProfileId>`,
`last_error: Option<ExitReason>`, `notice: Option<Notice>`, `pending: Option<Pending>`
(`Connect(ProfileId)` | `Disconnect`), `anchor: Option<(ProfileId, u64, Instant)>`,
`anim_start: Option<Instant>`, `quitting: Option<Instant>` (deadline), `started_at: Instant`,
`profiles_unreadable: bool` (F7).

`Link::Starting` view (F1): icon `Disconnected`, status `Starting…`, every Profile item disabled
(no checkmark), `Settings…` disabled, `View logs` and `Quit` enabled; `Quit` → `[Exit(0)]` (no
Tunnel is known; a Tunnel that is in fact up keeps running in the Helper, as with `Quit and Keep
VPN Running`). `tray_due(now) -> bool` = `link != Starting || now >= started_at + TRAY_DEADLINE`
(5 s); the tray creates the item the first time it is `true`.

Handlers (each returns `Vec<Effect>`; `Effect` closed: `Connect(ProfileId)`,
`Disconnect(ProfileId)`, `OpenLogs`, `AskQuit`, `Exit(u8)`, `WarnQuitTimeout`):

- `on_state(state, now, wall_now)` — sets `link = Up(state)`; `Connecting`/`Connected` set
  `last_active`, clear `last_error`; `Connected` re-anchors only when `(profile_id, since)`
  differs; `Disconnecting` clears `last_error`; `Exited` sets `last_error`; `Idle` keeps
  `last_error`; every state event clears `notice` (and changes `pending` only per _Fix Round 2_'s table); while `quitting`, `Idle`, `Exited`
  → `[Exit(0)]`.
- `on_helper_down()` — `link = Down`; ends only a `Started` pending click (_Fix Round 2_).
- `on_click(MenuId, now)` — re-checks the item against the **current** view: a disabled or absent
  item → `[]` (stale click, Guard 3). Enabled idle Profile → `pending = Connect(p)`, clear
  `last_error`/`notice`, `[Connect(p)]`. Enabled active Profile or `Disconnect` →
  `pending = Disconnect`, `[Disconnect(active id)]`. `ViewLogs` → `[OpenLogs]`. `Quit` → Tunnel
  `Connecting`/`Connected` → `[AskQuit]`, else `[Exit(0)]`. `Settings`, `Status`, `NoProfiles`
  → `[]` (disabled). While `quitting`, every click → `[]`.
- `on_quit_answer(QuitChoice, now)` — `DisconnectAndQuit`: Tunnel already not
  `Connecting`/`Connected`/`Disconnecting` → `[Exit(0)]`; else `quitting = now + 20 s`,
  `[Disconnect(active)]`. `KeepRunning` → `[Exit(0)]`. `Cancel` → `[]`.
- `on_connect_outcome(ClickId, ConnectOutcome)` — applied only when the id is the pending click's
  (_Fix Round 2_): `Sent` (→ `Started` unless the stream already reported the click's Tunnel),
  `AlreadyConnected` (clear `pending`, no notice), `Notice(n)` (clear `pending`, set `notice`),
  `Failed` (clear `pending`; link text decides). `on_disconnect_done(ClickId)` clears a pending
  `Disconnect` with that id.
- `on_tick(now)` — `quitting` deadline reached → `[WarnQuitTimeout, Exit(0)]`.
- `next_deadline(now) -> Option<Instant>` — min of: uptime refresh (`anchor + 60 s·(⌊elapsed/60 s⌋+1)`,
  only while `Connected` with a known or unknown Profile), animation flip (`anim_start + k·500 ms`,
  only while `Connecting`), quit deadline, and `started_at + TRAY_DEADLINE` while the tray item
  is not yet created.
- `set_profiles(Vec<ProfileEntry>, unreadable: bool)` — for 011; 009 calls it once at start.
  With `unreadable` and zero Profiles, the disabled placeholder item reads `Profiles could not be
  read` instead of `No Profiles — open Settings…` (same id `no_profiles`).

**Start-up Profile outcomes (F7), closed list** — `agent::profiles::menu_profiles(&Result<ProfileStore,
OpenError>) -> (Vec<Profile>, bool /* unreadable */)`, called by `main.rs` on the result of
`open_at_startup()` (which already logs the outcome):

| outcome | Profiles to the model | placeholder (when zero) |
| --- | --- | --- |
| `Ok(store)`, `load_error() == None` (file missing → zero; valid file → its list) | `store.list()` | `No Profiles — open Settings…` |
| `Ok(store)`, `load_error() == Some(_)` (every `LoadError`: `TooLarge`, `Io`, `NotRegularFile`, `NotUtf8`, `Syntax`, `MissingSchemaVersion`, `UnsupportedSchemaVersion`, a field refusal) | none | `Profiles could not be read` |
| `Err(OpenError::Home)` / `Err(OpenError::Dir(_))` | none | `Profiles could not be read` |

Any outcome the match does not name as the first row gives `unreadable = true` (the match is on
`Ok(store) if store.load_error().is_none()` → row 1; every other value → unreadable).

**Agent — `crates/agent/src/`:**

- `ui/controller.rs` (new) — `Controller`: owns `UiModel`, the full `Vec<Profile>`, a
  `tokio::runtime::Handle`, `SocketPath`, `Arc<dyn CredentialStore>`, `CookieKeeper`,
  `Box<dyn Desktop>`, `Arc<dyn UiSink>`, `Option<PathBuf>` log dir. `handle(UiMsg, now, wall_now)
  -> Control` (`Continue { render: bool }` | `Exit(u8)`) runs each `Effect`:
  `Connect` → `runtime::connect_task` spawned; `Disconnect` → keeper `UserDisconnect` then
  `runtime::disconnect_task` spawned; `OpenLogs` → `desktop.open_folder(dir)`; `AskQuit` →
  `desktop.ask_quit()` then `on_quit_answer`; `WarnQuitTimeout` → `warn!(event =
  "quit_wait_timeout")`. `UiMsg` closed: `Menu(String)`, `State(TunnelState)`, `HelperDown`,
  `ConnectOutcome(ProfileId, ConnectOutcome)`, `DisconnectDone`, `Tick`.
  `trait Desktop { fn ask_quit(&self) -> QuitChoice; fn open_folder(&self, dir: &Path) -> bool; }`;
  `trait UiSink: Send + Sync { fn send(&self, msg: UiMsg) -> bool; }`.
  `Controller::shutdown(self) -> Option<KeeperCore>` (F6): stops `subscribe_loop` (a
  `tokio::sync::watch` shutdown flag its `Sleeper` and reads select on), calls
  `CookieKeeper::finish()` (drops the sender, drains every queued message — including the
  `UserDisconnect` that `Disconnect and Quit` queued on the main thread before the command — and
  joins the thread), then `Runtime::shutdown_timeout(1 s)` on the runtime it owns. The tray calls
  it on every `Control::Exit(code)` (Quit, `Disconnect and Quit` after `Idle`/`Exited` or the 20 s
  timeout, `Quit and Keep VPN Running`, `--self-test-quit`) before `event_loop.exit()`.
- `ui/tray.rs` (changed) — winit `ApplicationHandler`: builds the runtime-backed `Controller`,
  creates the tray item on the first link message or at start + 5 s (R5/F1), renders `View` → `muda` menu and icon;
  only the status text changed → `MenuItem::set_text` on the status item; anything else → new
  `Menu` via `TrayIcon::set_menu`; icon `(kind, frame)` changed → `set_icon_with_as_template`.
  The item is created the first time `model.tray_due(now)` is `true` (F1).
  `about_to_wait` sets `ControlFlow::WaitUntil(next_deadline)` or `Wait`. `UserEvent` closed:
  `Menu(String)`, `Ui(UiMsg)`. `fn muda_text(&str) -> String` doubles `&` (muda strips single `&`
  on macOS). `--self-test-quit` unchanged in meaning.
- `ui/icon.rs` (changed) — `icon_rgba(IconKind, AnimFrame) -> (Vec<u8>, u32, u32)`, 22 px, black
  with alpha 0/255: outline ring (r 8.0..=9.5), dot ring (outline ring kept only in 8 of 16
  sectors), filled disc (r ≤ 9.5), dashed ring (12 sectors, every other kept), outline ring + slash
  (`|x−y| ≤ 1` inside r 9.5). `Connecting` frame A = outline, frame B = dot ring.
- `ui/state.rs` — removed (its `TrayModel` is replaced by `UiModel`; its tests move to T15/T16).
- `runtime/helper_client.rs` (changed) — keeps `ping`, `send`, `read_reply`, `read_exact`
  (frame code reused, §9b). Adds `connect_stream` (the one place that opens the socket; calls
  `platform::debug_assert_off_main("helper socket")` first), `open_session` (connect + `Hello` +
  ack within `HANDSHAKE_DEADLINE = 5 s`; ack ≠ `Hello{2}` → `BadReply`; used by `command`), `command(socket, &Request)
  -> Result<Reply, ClientError>` (session, one request, one reply, within `COMMAND_DEADLINE =
  30 s`), `backoff(attempt) -> Duration` (1, 2, 4, 8, 16, then 30 s), `subscribe_loop(socket,
  sink, keeper_tx, sleeper, first_event_deadline)` (production `FIRST_EVENT_DEADLINE = 5 s`;
  tests pass 100 ms). One attempt = connect + `Hello` + ack + `Subscribe` + the first
  `StateChanged`, all within `first_event_deadline` (one `tokio::time::timeout` around the whole
  sequence, so a silent peer, a missing `Subscribe` reply or a partial length prefix all end
  there, F1). After the first event, reads have no deadline (Known limit 10).

  Stream outcome table (closed, F3) — each row says what the UI gets and whether the loop
  reconnects. "Down" = `UiMsg::HelperDown`, sent once per outage (not again until a
  `StateChanged` has been delivered).

  | reply / condition | keeper | `UiMsg` sent | reconnect |
  | --- | --- | --- | --- |
  | `StateChanged{state}` | `keeper_msg(&reply)` if `Some` | `State(state)` | no |
  | `CookieIssued{..}` | `Issued` | none | no |
  | `Error{Lagged}` | — | none (the Helper runs; the next first event resyncs) | yes, after `backoff(attempt)` |
  | `Error{TooManySubscribers}` | — | none (the Helper runs; Known limit 11) | yes, after `backoff(attempt)` |
  | `Error{code}`, any other code | — | Down | yes, after backoff |
  | `Hello`, `Pong`, `Connecting`, `Disconnected`, `Status`, `Refused` on the stream | — | Down | yes, after backoff |
  | decode error (bad JSON, unknown `type`/`kind`, extra field, bad `ip`, zero length, oversize) | — | Down | yes, after backoff |
  | ack other than `Hello{2}` | — | Down | yes, after backoff |
  | EOF or read/write I/O error | — | Down | yes, after backoff |
  | connect failure (no socket, refused, I/O) | — | Down | yes, after backoff |
  | `first_event_deadline` passed | — | Down | yes, after backoff |

  Every row not listed above is impossible (`Reply` is closed); the `match` on `Reply` ends in
  the Down row for each variant not named. `attempt += 1` per reconnect; `attempt` resets to 0
  after a subscription delivered its first `StateChanged`. A dropped subscription always waits
  `backoff(attempt)` before the next attempt (a peer sending garbage gets at most one attempt per
  second). The loop ends when the sink refuses (`send` →
  `false`) or the sleeper returns `false`. `trait Sleeper: Send { async fn sleep(&mut self, d) ->
  bool }` (production: `tokio::time::sleep`, then `true` unless shut down).
- `runtime/connect.rs` (new) — `connect_task(socket, profile, store, keeper, sink)`: (1) `store.get`
  in `spawn_blocking`; `NotFound` → `Notice(NoSavedPassword(id))`, `Locked` → `KeychainLocked`,
  `AccessDenied` → `KeychainDenied`, other → `KeychainError` (R4), no frame written; (2) builds
  `Request::Connect { profile: ProfileWire::new(profile), secret: Secret::Password(pw.into()) }`
  and encodes it (`encode_zeroizing`) **before** opening the socket; (3) keeper `UserConnect`;
  (4) `command` → `Connecting{..}` → `Sent`; `Refused{AlreadyConnected}` → `AlreadyConnected`;
  `Refused{OpenconnectUnavailable}` / `Refused{SpawnFailed}` → notices; every other reply or
  `ClientError` → `Failed` (warn log with the kind). Request and frame drop (zeroize) when the task
  returns. `disconnect_task(socket, sink)`: `command(Disconnect{})` → `DisconnectDone` whatever
  the reply (the stream is the truth). `spawn_traced` wraps each spawn with
  `tracing::instrument::WithSubscriber::with_current_subscriber` (and `spawn_blocking` with the
  caller's dispatcher), so a test's `capture_logs()` sees worker lines.
- `runtime/lazy_store.rs` (new) — `LazyStore<F>`: a `CredentialStore` that calls its opener
  (`KeychainStore::login`) on the first store call and keeps the result; an opener error is that
  call's error and the next call retries. Each of its seven `CredentialStore` methods first calls
  `platform::debug_assert_off_main("keychain")` (F4), so the opener (`SecKeychainCopyDefault`) and
  every call are checked in debug builds even before the adapter's own check runs.
- `platform/macos.rs` — `MacDesktop { mtm: MainThreadMarker }` (`Desktop` impl: `NSAlert` with
  buttons added in the order `Disconnect and Quit` (first = default, Return), `Quit and Keep VPN
  Running`, `Cancel` (AppKit gives a button titled `Cancel` the Escape key); `runModal` →
  `NSAlertFirstButtonReturn` → `DisconnectAndQuit`, second → `KeepRunning`, every other value →
  `Cancel`. `open_folder`: `NSWorkspace::sharedWorkspace().openURL(&NSURL::fileURLWithPath(..))`).
  All methods used are safe in `objc2-app-kit 0.3.2` / `objc2-foundation 0.3.2` (checked: no
  `unsafe fn`), so `unsafe_code = "forbid"` stays. `debug_assert_off_main(what)`:
  `debug_assert!(MainThreadMarker::new().is_none(), "{what} on the main thread")`.
- `cli.rs` — `--socket`: `requires = "ping_helper"` only in release builds (R8/F2,
  `cfg_attr`); the doc comment says so. `main.rs` passes `cli.socket()` and the store to
  `tray::run`. `lib.rs` docs updated.
- `Cargo.toml` (agent, macOS deps): `objc2-app-kit = { version = "0.3.2", default-features =
  false, features = ["std", "NSAlert", "NSApplication", "NSButton", "NSControl", "NSResponder",
  "NSView", "NSWorkspace"] }`, `objc2-foundation = { version = "0.3.2", default-features = false,
  features = ["std", "NSString", "NSURL"] }` (exact feature list confirmed by `cargo check`;
  already in `Cargo.lock` through tray-icon/winit, MIT/Apache). Workspace entries added. One
  `[[test]] name = "off_main_thread" harness = false`.

**`--ping-helper` thread (F5):** `runtime::ping_cli` already runs `helper_client::ping` through
`run_off_main`, which `spawn`s it on a fresh multi-thread runtime and waits for the task: the
socket is opened on a runtime worker, never on `main`'s thread (existing test
`runtime::tests::ping_runs_on_a_runtime_worker_thread`). No change is needed; the debug
`connect_stream` check therefore does not trip `--ping-helper`, and `ping_helper_cli.rs`
(debug binary, unchanged) is the evidence (T48).

### Threads

| Piece | Thread |
| --- | --- |
| winit/AppKit loop, `Controller::handle`, `UiModel`, render, `NSAlert`, `NSWorkspace` | main |
| `subscribe_loop`, `connect_task`/`disconnect_task` socket I/O | tokio multi-thread runtime (2 workers), owned by `tray::run` |
| `CredentialStore::get` (password), `LazyStore` open | `spawn_blocking` |
| `--ping-helper` socket I/O | `run_off_main` runtime worker (F5) |
| `Controller::shutdown` (keeper join, runtime shutdown) | main, once, at exit |
| cookie set/delete | 008's `cookie-keeper` thread |

Results reach main only as `UserEvent::Ui(UiMsg)` through the `EventLoopProxy` (`UiSink` impl).
No `block_on` on main after start.

### IPC messages used

`Hello`, `Subscribe` (stream), `Connect { profile, secret: Password }`, `Disconnect {}` — all
existing v2 messages; no new message, no Helper change.

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list (passes) | Default branch |
| --- | --- | --- | --- | --- | --- |
| G1 Helper events into the UI | by construction: `decode_reply` (serde, `deny_unknown_fields`, typed `TunnelState`, `IpAddr`) + closed match in `subscribe_loop` | the menu changes only from a decoded `StateChanged`; reason text only from `reason_text` by variant | protects against a Helper or socket impersonator driving a wrong state or injecting text; does not authenticate the peer (Known limit 5) | `StateChanged{state}` → `State`; `CookieIssued` → keeper only | per the _Stream outcome table_: `Error{Lagged}` / `Error{TooManySubscribers}` → drop and resubscribe after backoff, no `UiMsg`; every other reply, decode/read error, timeout or connect failure → `HelperDown` (once per outage), drop, reconnect after backoff; never a `State` |
| G1b Active Profile match | by construction: match by `ProfileId` equality only | a Profile is active only when its id equals the state's id | a state for a deleted or foreign id never marks a Profile | id equality | no match → `unknown Profile` texts, R6 `Disconnect` item |
| G2 password path | by construction: `Password`/`WirePassword` (redacted `Debug`, no `Display`), `encode_zeroizing`, password only inside `Request::Connect` | the password reaches only the `Connect` frame | protects against leaks to logs, errors, other frames; does not cover the keeper thread (008 tests) | `Request::Connect.secret` | log fields are ids and kinds only (`profile_id`, `outcome`, `error`) |
| G3 connect fan-out | by construction: `pending` disables every Profile item; `on_click` re-checks the current view | one user click → at most one `Connect` until a state event or outcome | double click, click on a stale menu | an enabled item of the current view | disabled/absent item → `[]` |
| G6 socket override (F2, F9) | parsed check on the typed `Cli`: `check_socket_flag(cli, release)` (compiled in both builds, `main` passes `!cfg!(debug_assertions)`) | a release tray connects only to `SocketPath::production()` (root-owned `0755` directory) | protects against a caller (`open --args`, a LaunchAgent plist, a shell) pointing the password path (user Connect now, 010's reconnect later) at a socket it controls; does not cover debug builds (dev/test only) | release: `--socket` with `--ping-helper` (no secret path); debug: `--socket` alone | `release` and `--socket` without `--ping-helper` → clap `MissingRequiredArgument` error, exit 2, nothing connected; every other combination passes the check (the allow-list above) |
| G4 menu event ids | parsed: `MenuId::parse` exact closed list | only ids the model issued act | a stray or forged menu id | `status`, `no_profiles`, `profile:<uuid>`, `disconnect`, `settings`, `view_logs`, `quit` | `None` → ignored |
| G5 off-main debug check | `debug_assert!` on `MainThreadMarker` in `connect_stream` (socket), at the entry of each `LazyStore` method (Keychain, new), and the existing adapter check (`KeychainStore`, 004/008) | debug builds panic when the socket or Keychain is called on the main thread | blocking the UI thread; release builds carry no check | non-main threads | main thread → panic (debug) |

## Test Table

Status: round 1 build, `pass` at d2e9f04 (see `009-log-imp-r1.md` _Commands run_). `T` = new test; file paths under `crates/`.

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| AC1, §13-1, FR-MENU-001 | T1 `core/src/ui_model` `view_table_every_state` | table: `Starting`, `Down`, `Idle`, `Connecting` known/unknown, `Connected` known/unknown, `Disconnecting` with/without `last_active`, `Exited` × 5 reasons → exact `(IconKind, status)`; e.g. `Connected` known at 83 min → `(Connected, "Work · 10.0.0.1 · up 1h 23m")`; red: `view()` missing | pass |
| AC1, §8 AuthFailed, G1 | T2 `reason_text_table` | each `ExitReason` variant → R3 text; `AuthFailed` → `Error: authentication failed`; status never contains the pin string | pass |
| AC2, §13-2 | T3 `menu_spec_0_1_3_profiles_each_state` | for 0/1/3 Profiles × {Starting, Down, Idle, Connecting, Connected, Disconnecting, Exited, pending, unknown id}: exact `[ItemSpec]` (ids, labels, order, `checked`, `enabled`); Settings… disabled, View logs/Quit enabled in every row | pass |
| AC2 | T4 `profiles_sorted_by_name_key` | `["beta","Alpha","gamma"]` → `Alpha, beta, gamma` | pass |
| AC3, G3 (unit) | T5 `idle_click_connects_once_then_disables` | first click → `[Connect(p)]`; second click same/other Profile → `[]`; items disabled while pending | pass |
| AC4 (unit) | T6 `active_click_disconnects` | `Connected(p)` click `profile:p` → `[Disconnect(p)]`, label `Disconnect Work`, checked | pass |
| AC5, §13-6 | T7 `uptime_text_boundaries` | 0 s, 59 s → `up 0m`; 59 m 59 s → `up 59m`; 60 m → `up 1h 0m`; 83 m → `up 1h 23m`; 25 h → `up 25h 0m` | pass |
| AC5, §13-6 | T8 `uptime_refresh_at_most_once_a_minute` | injected `Instant`s: deadlines exactly 60 s apart; stepping 1 s for 2 h, status text changes 120 times, never twice within 60 s; `up 0m`/`up 59m`/`up 1h 0m` at t0/t0+59m/t0+60m | pass |
| §8 clock change | T9 `anchor_ignores_later_wall_clock_change` | `since` = wall−3600 → `up 1h 0m`; a later event with wall clock moved ±1 day but same `(id, since)` → uptime unchanged; `since` in the future → `up 0m` | pass |
| 4c animation | T10 `connecting_animation_only_while_connecting` | `next_deadline` has a 500 ms flip only in `Connecting`; frame A at 0–499 ms, B at 500–999 ms; `None` flip in every other state | pass |
| AC9 (unit), 4c Helper down | T11 `helper_down_status_and_disabled_items` | `Down` → `Helper not running`, icon per R1, every Profile item disabled | pass |
| §8 Keychain, R4 | T12 `notice_table_and_lifetime` | each `Notice` → exact text; shown only while `Idle`/`Exited`; cleared by next state event and next click | pass |
| §2 last error | T13 `last_error_sticky_until_connect` | `Exited(AuthFailed)` then `Idle` → still `Error: authentication failed`; `Connecting` clears it | pass |
| §8b G1 unknown id, §8 deleted Profile | T14 `unknown_profile_not_matched_by_name` | a Profile named the unknown UUID's text stays unchecked; status `Connected (unknown Profile)`; `disconnect` item enabled → `[Disconnect(unknown id)]` | pass |
| G4 | T15 `menu_id_parse_closed` | each allowed id round-trips; `TestOnlyItemXyz`, `""`, `Quit`, `quit `, `profile:`, `profile:not-a-uuid`, `profile:<uuid>x` → `None`; unknown valid uuid → click `[]` | pass |
| AC7 (unit), §13-9 | T16 `quit_matrix` | Quit in Idle/Exited/Down/Disconnecting → `[Exit(0)]`; Connecting/Connected → `[AskQuit]`; `DisconnectAndQuit` → `[Disconnect(p)]`, then `Idle` → `[Exit(0)]`; tick at +19.999 s → `[]`, +20 s → `[WarnQuitTimeout, Exit(0)]`; `KeepRunning` → `[Exit(0)]`; `Cancel` → `[]`; already `Idle` at answer → `[Exit(0)]`; clicks while quitting → `[]` | pass |
| §8 zero Profiles, F7 | T17 `zero_profiles_menu` | items: status, sep, `No Profiles — open Settings…` (disabled), sep, `Settings…` (disabled), `View logs`, `Quit`; with `unreadable` the placeholder reads `Profiles could not be read` (disabled, id `no_profiles`) | pass |
| §8 AlreadyConnected | T18 `already_connected_outcome_shows_no_error` | outcome `AlreadyConnected` → no notice, pending cleared, status from stream state | pass |
| G3 stale click | T19 `stale_click_on_disabled_item_ignored` | click `profile:q` while `Connected(p)` → `[]` | pass |
| FR-MENU-001 icons | T20 `agent/src/ui/icon.rs` `icon_kinds_are_distinct_templates` | 5 kinds × 2 frames: 22×22, RGBA black with alpha 0/255; centre (10,10)/(11,11) set only in `Connected` and `Error` (slash); pixel (7,7) (on the slash, inside the ring) set in `Error` and `Connected`, unset in `Disconnected`, `Reconnecting` and both `Connecting` frames; (6,14) (off the slash, inside the ring) set only in `Connected`; `Connecting` frames differ; dashed ≠ outline | pass |
| tray render | T21 `muda_text_escapes_ampersand` | `R&D` → `R&&D`; `a&&b` → `a&&&&b` | pass |
| AC9, §13-8 | T22 `runtime/helper_client` `backoff_sequence` | attempts 0..8 → 1,2,4,8,16,30,30,30,30 s | pass |
| AC9, §13-8 | T23 `subscribe_without_socket_retries_with_backoff` | no socket; recording sleeper stops after 7 → delays `[1,2,4,8,16,30,30]` s; sink got exactly `[HelperDown]` (once per outage) | pass |
| 4c Helper restart, §13-13, F3 | T24 `resubscribes_after_helper_restart` | fake Helper sends `Idle`, then EOF; second connection sends `Connected`; sink exactly `[State(Idle), HelperDown, State(Connected)]`; sleeper got `[1 s]` | pass |
| F3 Lagged / TooManySubscribers | T24b `lagged_and_too_many_subscribers_resubscribe_without_helper_down` | per row `Error{Lagged}` (after a first `Idle`), `Error{TooManySubscribers}` (as the first reply): sink exactly `[State(Idle), State(Connected)]` / `[State(Connected)]` — no `HelperDown`; a second `Subscribe` arrives; sleeper `[1 s]` | pass |
| §8b G1, §13-10, F3 | T25 `hostile_stream_frames_reconnect_without_ui_change` | per row, sent after a first `StateChanged(Idle)` (`{"type":"TestOnlyEventXyz"}`, `kind` `TestOnlyKind`, extra field, `ip` = `"10.0.0.1; x"`, `ip` = `"vpn.example"`, length 65537, length 0, non-JSON, `Pong`, `Status`, `Refused`, `Error{Malformed}`): sink exactly `[State(Idle), HelperDown, State(Connected)]` (the `Connected` is the second subscription's first event); nothing from the hostile frame; sleeper `[1 s]` | pass |
| §9b keeper | T26 `stream_forwards_keeper_msgs` | `CookieIssued` → keeper stores it (store fake); `StateChanged(Exited CookieRejected)` → cookie deleted and `State` delivered | pass |
| Local IPC unknown version, F3 | T27 `hello_ack_wrong_version_is_refused` | first connection acks `Hello{1}`; second acks `Hello{2}` and sends `Idle`: sink exactly `[HelperDown, State(Idle)]`, no `Subscribe` written on the first connection; sleeper `[1 s]` | pass |
| F1 silent subscription | T47 `silent_subscription_counts_as_failed_attempt` | `first_event_deadline` = 100 ms; per row (acks `Hello`, takes `Subscribe`, then silent; acks `Hello`, never reads `Subscribe`; acks `Hello`, then writes 2 of the 4 length bytes and stays silent): sink exactly `[HelperDown]` before the second connection, then `State(Idle)` from a conforming second connection; sleeper `[1 s]` | pass |
| AC3, §13-3 | T28 `agent/tests/menu_flow.rs` `idle_click_sends_one_connect_with_password` | fake Helper records exactly one `Connect` with `profile.id == p` and `Secret::Password == planted` | pass |
| AC3, §13-3 | T29 `no_saved_password_sends_nothing` | zero `Connect` frames; status `No saved password for Work` | pass |
| §8 Keychain | T30 `keychain_errors_show_notices` | store fake `Locked`/`AccessDenied`/`Other(-1)`/`InvalidInput` → `Keychain locked`/`Keychain access denied`/`Keychain error`/`Keychain error`; zero frames | pass |
| §8b G3, §13-4, concurrency | T31 `double_click_sends_one_connect` | store `get` held on a gate; two clicks while held (real overlap); gate opened; exactly one `Connect` frame | pass |
| AC4, §13-5 | T32 `active_click_sends_disconnect_and_deletes_cookie` | one `Disconnect {}` frame; planted cookie gone from the memory store (store signals on `delete_cookie`) | pass |
| AC8, §13-7, NFR-REL-001 | T33 `reattach_first_render_is_active_with_ip` | fake Helper `Connected{p, 10.1.2.3}` before start; the first `View` after the first link message: item `Disconnect Work` checked, status `Work · 10.1.2.3 · up …`; no render before it | pass |
| AC9, §13-8, 4c | T34 `helper_down_then_up_recovers` | no socket → `Helper not running`, items disabled; listener appears → status from its first event | pass |
| AC7, §13-9, F6 | T35 `quit_cases_exit_codes_and_frames` | planted cookie for `p` in the memory store in each row; fake `Desktop` answers: no Tunnel → `Exit(0)`, no frame, no alert, cookie **stays**; `DisconnectAndQuit` → one `Disconnect`, `Exit(0)` after `Idle`, and after `Exited`; Idle never → `Exit(0)` at +20 s with `quit_wait_timeout` warn; in those three rows, after `Controller::shutdown()` returns, the cookie is **gone**; `KeepRunning` → `Exit(0)`, no `Disconnect`, cookie **stays** after `shutdown()`; `Cancel` → `Continue`, no frame | pass |
| AC6, FR-LOG-001 | T36 `view_logs_opens_agent_log_dir` | fake `Desktop` got `agent_log_dir(home)`; no home → nothing opened, warn `view_logs_unavailable` | pass |
| AC11, §8b G2, §13-11 | T37 `no_secret_or_personal_data_in_logs_or_other_frames` | planted password / username / server / name; `capture_logs()` contains `connect_sent` (positive control) and none of them; planted password only in the `Connect` frame's bytes, not in `Hello`/`Subscribe`/`Disconnect` | pass |
| AC10, §13-12 | T38 `stalled_keychain_and_socket_do_not_block_controller` | store `get` and fake Helper `accept` held on gates; `handle(click)` and `handle(Tick)` return while gates closed (a watchdog thread fails the test after 5 s) | pass |
| §13-14 | T39 `disconnect_then_connect_stores_next_cookie` | user Disconnect, `CookieIssued` (dropped), user Connect, `CookieIssued` → stored value is the second; keeper `dropped() == 1` at shutdown | pass |
| outbound errors | T40 `connect_refusals_and_failures` | `Refused{OpenconnectUnavailable}`/`Refused{SpawnFailed}` → R4 notices; `Error{Malformed}` and Helper closing before reply → `Failed`, pending cleared, no notice | pass |
| §8 deleted Profile | T41 `unknown_profile_disconnect_works` | `Connected{unknown}` → click `disconnect` → one `Disconnect {}` frame, keeper `UserDisconnect(unknown)` (cookie for it deleted) | pass |
| AC10 debug check (socket), F4 | T42 `agent/tests/off_main_thread.rs` (harness = false) case `socket` | on the process's real main thread, `helper_client::ping` driven by `block_on` of a **current-thread** runtime (so the future runs on main) panics with `helper socket on the main thread` (debug, caught by `catch_unwind`); release prints a skip line | pass |
| AC10 debug check (Keychain), F4 | T42 same file, case `lazy_store` | on the real main thread, `LazyStore::get` (opener = a test closure counting calls) panics with `keychain on the main thread` and the opener count stays 0 (debug); release: skip line | pass |
| AC10 debug check (adapter), F4 | existing `agent/tests/keychain_main_thread.rs` (004 §13 line 8, 008 §13 line 9) | every `KeychainStore` call on the main thread panics (debug) — unchanged, rerun as evidence | pass |
| §9b tray Quit | T43 `agent/tests/tray_quit.rs` (changed) | `--self-test-quit --socket <tmp>/none.sock` → stdout `tray-ready\n`, exit 0 | pass |
| R8/F2/F9, G6 | T44 `cli.rs` `flag_combinations` (changed) + `socket_flag_check_by_build` (new, debug suite) | parse: `["agent","--socket","/tmp/a.sock"]` parses; `--socket a.sock` refused (exit 2). `check_socket_flag`: `release = true` + `--socket` alone → `Err` with `exit_code() == 2` and kind `MissingRequiredArgument`; `release = true` + `--ping-helper --socket` → `Ok`; `release = true` + no `--socket` → `Ok`; `release = false` + `--socket` alone → `Ok` | pass |
| F5, §9b ping | T48 `agent/tests/ping_helper_cli.rs` (unchanged) + existing `runtime::tests::ping_runs_on_a_runtime_worker_thread` | the debug `agent --ping-helper` binary still prints `helper <version>` / exits 1 as before, with the new `connect_stream` debug check in place (it runs on a runtime worker) | pass |
| F1 Starting view | T46 `core/src/ui_model` `starting_view_and_tray_deadline` + `menu_flow.rs` `silent_helper_tray_appears_at_5s_and_quit_exits` | unit: `Starting` → icon `Disconnected`, status `Starting…`, Profile items disabled, `View logs`/`Quit` enabled; `tray_due(start + 4.999 s) == false`, `tray_due(start + 5 s) == true`; `next_deadline` includes `start + 5 s`; any link message makes `tray_due` true at once; `Quit` → `[Exit(0)]`. Controller: a fake Helper that acks and stays silent, injected `now` = start + 5 s → `tray_due` and the `Starting…` view; click `quit` → `Control::Exit(0)` | pass |
| F7, §9b ProfileStore | T49 `agent/src/profiles.rs` `menu_profiles_outcomes` | through `open_store(base)` + `menu_profiles`: file missing → `([], false)`; valid file with 3 Profiles → 3, `false`; TOML syntax error → `([], true)`; field refusal (bad `server_url`) → `([], true)`; `schema_version = 99` → `([], true)`; file > 1 MiB → `([], true)`; `profiles.toml` a directory → `([], true)`; `Err(OpenError::Dir(NotADirectory))` → `([], true)`; `Err(OpenError::Home(HomeError))` → `([], true)` | pass |
| Keychain off main | T45 `runtime/lazy_store.rs` `opens_on_first_call_and_retries_after_error` | opener called 0 times at construction, once on first call; an opener error is returned and the next call opens again | pass |
| §8 Known limit 1 (two instances) | — | N/A — out of scope (P2 single-instance, 000.01 Known limit 9) | N/A — out of scope (P2) |
| §8 Known limit 2/3 | — | N/A — behaviour of 010/012 | N/A — 010/012 |
| Checklist: Roles | — | N/A — single-user desktop app, no roles | N/A — no roles |
| Checklist: Deny by default | T15, T25, T44 | default branches refuse | pass |
| Checklist: Validate at boundary | T25, T27, T15 | decode refusals, menu id parse | pass |
| Checklist: No personal data in logs | T37 | | pass |
| Checklist: No secrets in code | `make security` | N/A — quick run: `make security` is part of `check`, not run at quick | N/A — quick run |
| Checklist: Secure storage | T37 | nothing new stored; password only in `Connect` | pass |
| Checklist: Helper command set | — | N/A — no new or changed Helper command; client refusal of wrong version is T27 | N/A — no Helper command change |
| Checklist: VPN creds only in Keychain | T37 | no new secret-holding type (the worker holds `Password`/`WirePassword`, both redacted, 004/006 tests) | pass |
| Checklist Desktop: OS events | — | N/A — sleep/wake, network change (014), second instance (P2) not touched | N/A — not touched |
| Checklist Desktop: Local IPC | T25, T27 | malformed, oversize, unknown version refused client-side; wrong peer: Known limit 5 | pass |
| Checklist: Claims | claims list in round log | each claim line cleared | pass |
| QA (§11) real gateway, VoiceOver | — | N/A — human QA (§11) | N/A — human QA |
| `NSAlert`/`NSWorkspace` adapter | — | N/A — `platform/` is excluded from coverage and kept thin; behaviour tested through the `Desktop` fake (T35, T36); real dialog is §11 QA | N/A — platform adapter, QA |

## Threat & Probe Matrix

Probes tested first (build order: T25, T31, T37, T38, T16, T14, then the rest).

| Probe | Expected | Test |
| --- | --- | --- |
| Garbage / unknown variant on the stream | `HelperDown`, reconnect after backoff, no `State` from it | T25 |
| Helper acks and goes silent / partial frame | first-event deadline → `HelperDown`; tray still appears at 5 s | T47, T46 |
| Release tray given `--socket` (password path redirect) | exit 2 before connecting | T44 |
| Quit right after Disconnect and Quit | `UserDisconnect` drained before exit; cookie gone | T35 |
| Impersonator sends valid first event then garbage in a loop | ≤ 1 attempt per second (backoff not reset by garbage) | T25 (sleeper records `[1 s]` per drop) |
| `Connected` with a name-looking id | unknown Profile, not matched | T14 |
| Double click / click on stale menu | one `Connect` | T31, T19 |
| Click while a `Connect` is in flight and the stream sends `Connecting` first | pending cleared by the state, item becomes `Disconnect Work` | T5 / T28 |
| Password into logs / other frames | absent | T37 |
| Keychain prompt blocks | UI keeps rendering | T38 |
| Disconnect and Quit, Helper dies mid-wait | quits at 20 s with a warning | T35 |
| Tunnel drops while the Quit alert is open | answer `DisconnectAndQuit` with state already `Idle`/`Exited` → exit now | T16 |
| `Exited` then someone's `Status` turns it `Idle` | error stays until the next Connect | T13 |
| State matrix: link × Tunnel state × pending × notice × last_error × quitting | one row each in T1/T3/T12/T16 | T1, T3, T12, T16 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| Helper Tunnel actor (006/007) publishes state | the menu's Connection state | yes: the stream is the only state source | T24, T33 |
| Another client's `Status` turns `Exited` → `Idle` | clears the shown error | yes: `last_error` sticky | T13 |
| Another Agent / client `Connect` (race with ours) | `AlreadyConnected` | yes | T18, T40 |
| 008 keeper `Rejected` path (cookie delete) | deletes the stored cookie | yes: forwarded by `keeper_msg` | T26 |
| 011 Profile edit/delete (`delete_all_for_profile`) | Profile list, cookie items | partly: `set_profiles` exists, 011 calls it | Known limit 8 |
| 010 reconnect (Reconnecting state) | icon `Reconnecting` | no input in 009 | Known limit 4 |
| `--ping-helper` | opens the socket | yes: same `connect_stream`, on a `run_off_main` worker (F5) | T48 |
| 010 automatic reconnect (later) | writes `Connect` with a secret to the same socket | yes by construction: it uses the controller's socket, which a release build fixes to `SocketPath::production()` (G6) | T44 |
| `--socket` override (dev/test) | picks the socket the password goes to | debug builds only (G6) | T44 |

## Outbound order

- The only outbound write with a secret is the `Connect` frame. The Profile comes from the loaded
  `ProfileStore` (validated by 001 on load) and is wrapped as `ProfileWire`; the password comes
  from `CredentialStore::get` (004's rule on read). The whole `Request` is built and encoded
  (`encode_zeroizing`) **before** the socket is opened: a refusal at any step (no password,
  Keychain error, encode error) → zero frames written (T29, T30).
- Provider errors and their outcomes: `Connecting` → `Sent`; `Refused{AlreadyConnected}` → no
  error (T18, T40); `Refused{OpenconnectUnavailable}`, `Refused{SpawnFailed}` → notices (T40);
  `Refused{NotConnected}` (Disconnect) → `DisconnectDone` (T35); `Error{code}`, `ClientError::*`
  (NotRunning, Io, TimedOut, Closed, Refused, BadReply) → `Failed`, warn log with the kind (T40).
- Deadlines: handshake 5 s, command 30 s, quit wait 20 s; no job requeue.

## Known limits

1. Two Agent instances would both show the menu (single-instance is P2). (task §8)
2. Until 010, an unexpected exit is shown as an error and not retried. (task §8)
3. Until 012, a missing or wrong password can't be entered from the menu. (task §8)
4. The `Reconnecting` icon is drawn and tested but no input in 009 produces it; 010 adds it.
5. The Agent does not check the Helper's identity (peer uid or code signature); release builds
   use only the production socket in the root-owned `0755` directory, and Guard 1 bounds what any
   peer can make the menu show.
6. `HANDSHAKE_DEADLINE` (5 s) and `COMMAND_DEADLINE` (30 s) are chosen constants, not measured
   against a real gateway; a `Connect` whose Helper-side start takes longer reports `Failed`
   while the stream still shows the real state.
7. A structural menu change (enablement, labels) while the menu is open replaces the `NSMenu`;
   what AppKit does with an open menu then is not verified (status-only changes use `set_text`).
8. Profiles are read once at start; edits by another process are not seen until 011 calls
   `set_profiles`.
9. While the Quit alert is open (modal), Helper events queue and are applied after it closes.
10. After a subscription's first event, reads have no deadline: a Helper that keeps the socket
    open and sends nothing more leaves the menu showing its last state (010 adds a liveness check).
11. While the Helper already serves 4 subscribers, the Agent gets `TooManySubscribers`, keeps
    retrying with backoff and shows its last state (or `Starting…`), not `Helper not running`.

Items 4–9 are in the task doc's §8 (8d8b080); items 10–11 are rows D13–D14.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| D1 `docs/03-backlog/tasks/p01-mvp/009-…md` §4c "Processes and IPC" | `IPC v2 \`Subscribe\`, \`Connect\`, \`Disconnect\`, \`Status\` (006/007/008).` | `IPC v2 \`Subscribe\` (its first event is the current state), \`Connect\`, \`Disconnect\` (006/007/008).` (orchestrator edits; R9) |
| D2 same doc §2 status line | — | applied by the orchestrator in 8d8b080 (F8 text) |
| D3 same doc §8 Known limits 4–9 | — | applied in 8d8b080 (F8 text; limit 5 matches the debug-only F2 fix, no change) |
| D12 same doc §2 Reattach bullet (end) | `… (matched by profile id; an unknown id shows \`Connected (unknown Profile)\`).` | append: ` The tray item appears on the first Helper answer (first \`StateChanged\` or first failed attempt), or 5 s after start if neither has come, then showing status \`Starting…\` with every Profile item disabled and \`View logs\` and \`Quit\` enabled (Quit exits 0).` (orchestrator edits) |
| D13 same doc §8, after Known limit 9 | — | insert `  10. After a subscription's first event, reads have no deadline: a Helper that keeps the socket open and sends nothing more leaves the menu showing its last state (010 adds a liveness check).` (orchestrator edits) |
| D14 same doc §8, after D13 | — | insert `  11. While the Helper already serves 4 subscribers, the Agent gets \`TooManySubscribers\`, keeps retrying with backoff and shows its last state (or \`Starting…\`), not \`Helper not running\`.` (orchestrator edits) |
| D15 same doc §8 edge cases, after `- Zero Profiles → …` | — | insert `- \`profiles.toml\` missing → zero Profiles (\`No Profiles — open Settings…\`); a file that fails to load, or a Profile directory that can't be opened → zero Profiles and a disabled \`Profiles could not be read\` item in its place.` (orchestrator edits) |
| D16 same doc §4c "OS states" (old text wraps over two lines) | `Helper not running → status \`Helper not running\`, Profile items disabled, client retries;` | `Helper not running (no socket, refused, closed, a malformed or unexpected frame, or no first event within 5 s) → status \`Helper not running\`, Profile items disabled, client retries;` (orchestrator edits) |
| D4 `crates/agent/src/cli.rs:26` | `/// Helper socket path for --ping-helper (absolute, at most 103 bytes); default` | `/// Helper socket path (absolute, at most 103 bytes) for --ping-helper, and in debug builds for the menu-bar app too (release builds refuse it without --ping-helper); default` |
| D5 `crates/agent/src/main.rs:33` | `// Start-up, before the event loop: the outcome is logged; 009/011 use the store.` | `// Start-up, before the event loop: the outcome is logged; the menu lists its Profiles.` |
| D6 `crates/agent/src/ui/icon.rs:1` | `//! The menu-bar template icon, drawn in code: a black ring on a transparent background (macOS` | `//! The menu-bar template icons, drawn in code: one per IconKind (five), black on a transparent background (macOS` |
| D7 `crates/agent/src/ui/mod.rs:1` | `//! The menu-bar UI: one state model, the template icon, and the tray rendered from them.` | `//! The menu-bar UI: the controller over ocui_core::ui_model, the template icons, and the tray rendered from them.` |
| D8 `crates/agent/src/lib.rs:1-3` | crate doc without the menu | add `the menu (Connection state, per-Profile connect/disconnect, View logs, Quit) rendered from \`ocui_core::ui_model\`` |
| D9 `crates/core/src/lib.rs:3-8` | module list | add `the menu-bar view model ([\`ui_model\`])` |
| D10 `README.md:36-38` | dev run lines | add `cargo run -p agent -- --socket /tmp/ocui-test.sock   # the menu bar against that Helper (debug builds only)` |
| D11 `docs/01-technical-specs/07-coding-standards/app.md` layout `crates/core/` line | `domain types, state machines, config, IPC messages, parsers` | `domain types, state machines (incl. the menu view model), config, IPC messages, parsers` |

## Step-by-Step Instructions

1. `crates/core/src/ui_model/{mod.rs,view.rs,action.rs,text.rs}` + `pub mod ui_model;` in
   `crates/core/src/lib.rs`. Tests T1–T19 first (red), then the code.
2. `crates/agent/src/runtime/helper_client.rs`: `connect_stream`, `open_session`, `command`,
   `backoff`, `Sleeper`, `subscribe_loop`; unit tests T22–T27, T24b, T47 with an in-test
   `UnixListener` fake Helper; `first_event_deadline` parameter.
3. `crates/agent/src/runtime/connect.rs` (`connect_task`, `disconnect_task`, `spawn_traced`),
   `crates/agent/src/runtime/lazy_store.rs` (T45, off-main check per method); `runtime/mod.rs`
   declares them. `profiles::menu_profiles` (T49).
4. `crates/agent/src/platform/macos.rs`: `MacDesktop`, `debug_assert_off_main`; re-export in
   `platform/mod.rs` (and the `compile_error!` text lists them). Agent `Cargo.toml` + workspace
   deps for `objc2-app-kit`, `objc2-foundation`.
5. `crates/agent/src/ui/controller.rs` (`Controller`, `Desktop`, `UiSink`, `UiMsg`, `Control`,
   `QuitChoice`); delete `ui/state.rs`; `ui/icon.rs` (T20); `ui/tray.rs` render + timers +
   tray creation on `tray_due` (R5/F1, T46) + `muda_text` (T21); `Controller::shutdown` called on
   every `Control::Exit` (F6).
6. `crates/agent/tests/support/fake_helper.rs` (records raw frames per connection, scripted
   replies and stream events) and `crates/agent/tests/menu_flow.rs` T28–T41, T46 (controller part).
7. `crates/agent/tests/off_main_thread.rs` (T42, cases `socket` and `lazy_store`) + `[[test]]`
   entry; `tray_quit.rs` (T43); `cli.rs` (R8/F2/F9 `check_socket_flag`, T44); `main.rs` calls it with `!cfg!(debug_assertions)`; `main.rs` wiring (passes
   `menu_profiles(&open_at_startup())`).
8. Doc fixes D4–D11; D12–D16 listed in the round log for the orchestrator.
9. Quick final run: `make lint`, `make typecheck` on the workspace touched files, then
   `make x CMD="cargo nextest run -p ocui-core ui_model"` and `make x CMD="cargo nextest run -p agent"`
   (path/name filtered to the changed files), plus `keychain_main_thread`, `ping_helper_cli` (T48)
  , `node scripts/claims-scan.mjs`.

## Self-review

Rechecked after plan review r1 (F1–F8).

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G6 each have threat line, allow-list and default branch; G1's default branch now matches the _Stream outcome table_ (F3) and T24/T24b/T25/T27/T47 assert exact `UiMsg` sequences; G6 (F2, F9) is a parsed check compiled in both builds; the debug suite tests `release = true` and `false` (T44); §8b's three guards map to G1, G2, G3 (T25, T14, T37, T31) |
| 2 Kinds | pass | closed lists: `IconKind` (5), `MenuId` (7), `Notice` (6), `Effect` (6), `UiMsg` (6), `ConnectOutcome` (4), `Link` (3, `Starting` view stated, F1), stream outcomes (11 rows, every `Reply` variant and every failure condition, F3), Profile start-up outcomes (3 rows, every `LoadError`/`OpenError` → unreadable, F7), `ExitReason` → text (5), `QuitChoice` (3; any other modal response → `Cancel`). Searched `grep -n "pub enum" crates/core/src/ipc/{tunnel,message}.rs crates/core/src/ipc/mod.rs crates/core/src/credentials/mod.rs crates/core/src/profile/codec.rs crates/agent/src/profiles.rs`: `Reply` 9, `IpcError` 8, `ExitReason` 5, `TunnelState` 5, `TunnelError` 4, `CredentialError` 6, `LoadError`, `OpenError` 2 — all mapped |
| 3 Locks | N/A — no new lock; model mutated on main only; Keychain lock is 004's; keeper order (UserConnect / UserDisconnect queued before the command) by sequence |
| 4 Tests | pass | every AC (AC7 cookie half: T35 with F6; AC10 Keychain half: T42 `lazy_store` + `keychain_main_thread`, F4), §8 item, §8b guard, §9b item (ProfileStore: T49; ping: T48) and §13 line has a row; checklist lines have rows or `N/A — reason` |
| 5 Known limits | pass | 1–11 listed; 4–9 in the task doc (8d8b080), 10–11 via D13–D14 |
| 6 Siblings | pass | `grep -rn "TunnelState::\|keeper_msg\|delete_cookie\|ProfileStore\|SocketPath\|connect_stream" crates --include='*.rs' -l`: Helper tunnel actor, `core/tunnel.rs`, `runtime/cookies.rs`, `profiles.rs`, `cli.rs` (`--socket`), `runtime/mod.rs` (`ping_cli`), credentials adapter — each a _Siblings_ row, incl. 010 reconnect and the `--socket` override (F2) and `--ping-helper` thread (F5) |
| 7 Doc fixes | pass | searches: `grep -rnE "for --ping-helper\|009/011\|Task 009 wires\|template_icon_rgba\|black ring" crates README.md docs/01-technical-specs` → cli.rs:26 (D4, now debug-only wording), main.rs:33 (D5), icon.rs:1 (D6); `grep -n "Reattach\|Helper not running\|Zero Profiles" <task doc>` → §2 Reattach (D12), §4c OS states (D16), §8 Zero Profiles (D15); §8 limits 10–11 (D13–D14); `grep -rn "overrides it in development" docs/01-technical-specs` → app.md, still true (debug-only override) |
| 8 Outbound order | pass | request built and encoded before the socket opens; each reply and `ClientError` kind has an outcome and a row (T18, T29, T30, T35, T40); the socket itself is fixed in release (G6) |
| 9 Stale text | pass | rulings heading records the r1 outcome; no "open decision"; T42 file renamed to `off_main_thread.rs` everywhere (`grep -n socket_main_thread` → none) |

## Fix Round 2

Findings: `009-log-rev-r1.md` F1 (blocking). The security review (`009-log-rev-r1-sec.md`) passed with non-blocking notes; no action.

### Approach (approach: change)

**Pick: safe by construction.** The pending click (Guard 3) is ended only by the click's own result. Each click's effect carries a `ClickId` that only `UiModel` makes (private field, a counter). The worker sends that id back in its one result message, and a `ClickResult` value enforces the "exactly one" by construction: `send` consumes it, and `Drop` sends `Failed` / `DisconnectDone` when it was not sent (panic, cancellation). `on_state` and `on_helper_down` no longer clear a pending `Connect` or `Disconnect`. They can only (a) note that the stream reported the click's Tunnel (`seen`), or (b) end a `Started` click, which exists only after the click's own `Sent`. The model applies a result only when its id equals the pending id; every other id is ignored, and that is the default branch.

The one-line `self.pending = None` in `on_state` and `on_helper_down`, together with a `Sent` that kept the click pending "until the stream clears it", was the class: the guard was released by events that were not the click's result. That rule is gone. A new shape of event cannot release the guard, because the release code no longer reads events (only `Started` does, and only after its own `Sent`).

### Class: the in-flight click guard released by events that are not that click's result

| shape | pending before | expected | test |
| --- | --- | --- | --- |
| `StateChanged(Idle)` sent again | `Connect` | kept, second click `[]`, 1 read, 1 frame | T50 row 1, T53 `Idle` |
| `Error{Lagged}` → resubscribe → `Idle` | `Connect` | kept | T50 row 2, T53 `Lagged` |
| `Error{TooManySubscribers}` → resubscribe → `Idle` | `Connect` | kept | T50 row 2, T53 `TooMany` |
| `Error{Malformed}` → `HelperDown` → resubscribe → `Idle` | `Connect` | kept | T50 rows 3–4, T53 `Down` |
| plain double click | `Connect` | kept | T53 `Nothing`, T31 |
| `Exited` of the same Profile re-sent | `Connect` | kept (seen) | T50 row 5 |
| `Connecting` / `Connected` of another Profile | `Connect` | kept, not seen | T50 rows 6–7 |
| `Connecting` of the click's Profile, `Disconnecting` | `Connect` | kept (seen) | T50 rows 8–9 |
| an outcome with an id the model never issued (`ClickId(u64::MAX)`, test-made) | `Connect` | kept (default branch) | T50 row 10 |
| `DisconnectDone` carrying the Connect's own id | `Connect` | kept | T50 row 11 |
| a tick | `Connect` | kept | T50 row 12 |
| own `AlreadyConnected` / `Failed` / `Notice` | `Connect` | none | T50 rows 13–15 |
| own `Sent`, no state of the click's Tunnel yet (also after a re-sent `Idle` or another Profile's state) | `Connect` | `Started`, second click `[]` | T50 rows 16–18, T54 |
| own `Sent` / `Failed` again while `Started` | `Started` | kept | T50 rows 19–20 |
| own `Sent` after `Connecting`/`Connected`/`Exited` of the Profile or `Disconnecting` | `Connect` (seen) | none | T51 part 1 (4 rows) |
| `Started`, then any state (`Idle`, `Connecting` P1, `Connected` P2, `Exited` P1) or `HelperDown` | `Started` | none | T51 part 2 (5 rows), T54 |
| an earlier click's id after a new click | `Connect` | kept | T51 part 3 |
| **pending Disconnect (sibling):** `Connected` re-sent, `Disconnecting`, `Idle`, `HelperDown`, `HelperDown` → `Connected`, a `ConnectOutcome` with its id, a `DisconnectDone` with a never-issued id, a tick | `Disconnect` | kept, second click `[]`; own `DisconnectDone` ends it | T52 (8 rows), T55 |
| Quit path's `Disconnect` while a user Disconnect is pending | `Disconnect` | the Quit `DisconnectDone` (its own new id) does not end the user's click | T52 part 2 |
| worker ends without sending (panic, drop) | any | `Failed` / `DisconnectDone` with the click's id, exactly once | T56 (4 rows + planted panic) |
| controller spawns no task (no runtime; `id` not a known Profile) | `Connect` / `Disconnect` | the controller applies `Failed` / `DisconnectDone` itself | by code (`Controller::run`); not reachable in 009 (Known limit 16) |

Siblings checked (`grep -n "self.pending" crates/core/src/ui_model/mod.rs`): writers are `start_click` (`on_click`), `pending_on_state`, `on_helper_down` (`Started` only), `on_connect_outcome`, and `on_disconnect_done`. No other module writes it (`grep -rn pending crates/agent/src`: doc comments only). The other in-flight wait in the model, the Quit wait (`quitting`), is meant to end on `Idle`/`Exited` or its deadline: a re-sent `Idle` exits, which is the intended outcome of `Disconnect and Quit`. It is not a fan-out guard and was not changed.

### Guard row (replaces G3)

| Guard | Mechanism | Invariant | Threat line | Closed allow-list | Default branch |
| --- | --- | --- | --- | --- | --- |
| G3 connect fan-out | by construction: the pending click (a `Pending`, a `ClickId` and `seen`) disables every Profile item and `Disconnect`; only the module table in `ui_model/mod.rs` changes it; `ClickResult` sends each click's result exactly once | one click → at most one `Connect` (one Keychain read) or one `Disconnect`, until its own result; a `Connect` the Helper accepted also waits for the stream's next state | double click; a click while the stream re-sends a state, resubscribes or goes down; a stale menu. Does not cover a stale state delivered after the click's `Sent` (Known limit 14) | own result per the table; `on_click` acts only on an enabled item of the current view | an id other than the pending one → ignored (`on_connect_outcome` / `on_disconnect_done` early return; T50 row 10, T52 row 7 with `ClickId(u64::MAX)`); a disabled item → `[]` |

### Test Table rows (round 2)

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| r1 F1, §8b G3 (unit) | T50 `core/src/ui_model` `pending_connect_kept_until_its_own_result` | 20 rows (class table above): exact `pending()` after the row; when kept, `on_click` on P1 and P2 → `[]`; red: with `self.pending = None` back in `on_state`/`on_helper_down`, rows 1–12 fail | pass |
| r1 F1, G3 | T51 `sent_and_started_release_rows` | 4 seen-states then own `Sent` → `None`; `Started` + 5 enders → `None`; an earlier click's id does not end a later click | pass |
| r1 F1 sibling (Disconnect) | T52 `pending_disconnect_kept_until_its_own_done` | 8 rows keep `Pending::Disconnect` and refuse a second click; own `DisconnectDone` → `None`; the Quit path's id leaves the user's click pending | pass |
| r1 F1 probe (needs permanent test), §13-4 | T53 `menu_flow` `guard3_second_click_sends_nothing_whatever_the_stream_does` | for `Idle`, `Lagged`, `TooMany`, `Down`, `Nothing`: item disabled after the shape, second click, `(reads before the gate opens, Connect frames) == (1, 1)`; red: the mutation above fails at the `Idle` row (item enabled) | pass |
| G3 Sent window | T54 `click_after_sent_before_stream_sends_nothing` | after `Sent` with no state, item `(false, false, "Work")`, click → still 1 `Connect`; the stream's `Connecting` → `(true, true, "Disconnect Work")`; red: `Sent` ending the click → item enabled | pass |
| G3 Disconnect sibling (controller) | T55 `second_disconnect_click_while_first_in_flight_sends_nothing` | Disconnect held (`fake.hold()`), `Connected` re-sent → item `(false, true, "Disconnect Work")`; second click; 1 `Disconnect` frame; red: the mutation fails at the item check | pass |
| G3 exactly-one result | T56 `runtime/connect.rs` `click_result_sent_exactly_once` | `send` → its message once; drop → `ConnectOutcome(c, Failed)` / `DisconnectDone(c)` once; a planted panic in the holder's thread → `ConnectOutcome(c, Failed)` once | pass |
| T5, T6, T12, T13, T14, T16, T18 (changed) | same names | effects now carry a `ClickId`; T5: `Connecting` of the Profile keeps the click pending until its own `Sent`; T18: `Sent` without a state → `Started`; T12: a `Notice` after `Connected` of the Profile → shown status stays the `Connected` text | pass |

### Threat & Probe Matrix rows (changed)

| Probe | Expected | Test |
| --- | --- | --- |
| Click while a `Connect` is in flight and the stream sends `Connecting` first (replaces the round-1 row) | the click stays pending until its own outcome; then the item becomes `Disconnect Work` | T5, T51 |
| r1 F1 shapes while the Keychain read is held | 1 read, 1 frame | T53 |
| `Sent` before the stream's state | items stay disabled | T54 |

### Known limits (added)

14. After the Helper's `Connecting` reply, the click ends on the stream's next state. If that state is stale, the menu re-enables early, and a second click sends a second `Connect`, which the Helper refuses with `AlreadyConnected`: still one openconnect, but the password crosses the socket to the Helper a second time. A state is stale here when the Helper sent it before it took the Connect and it was delivered after the reply. The same happens when a stale `Exited` of the same Profile, or a stale `Disconnecting`, arrives before the reply.
15. A Disconnect click ends on its own `DisconnectDone`. If the stream still shows the Tunnel at that point, the item is enabled again. A second click then sends a second `Disconnect` (answered `NotConnected`) and a second `UserDisconnect` (a no-op cookie delete); no secret is involved.
16. The controller's "no task spawned" branch (no runtime; a `Connect` for an id not in its Profiles) ends the click itself. In 009 that branch is not reachable from a test, because the model and the controller take their Profiles from the same list and the runtime lives until `shutdown`. It becomes reachable when 011 adds `set_profiles`, and 011 tests it.

### Doc fixes (round 2; task-doc rows are for the orchestrator)

| file:line | old | new |
| --- | --- | --- |
| D17 `docs/03-backlog/tasks/p01-mvp/009-…md:162-163` (§8b Guard 3) | `Rapid double-click on a Profile → one \`Connect\` (the item disables on the first click until the state changes).` | `Rapid double-click on a Profile → one \`Connect\` (the Profile items disable on the first click until that click's own result arrives; a \`Connect\` the Helper accepted also waits for the stream's next state; a re-sent state, a resubscription or \`Helper not running\` does not re-enable them).` |
| D18 same doc §8, after Known limit 13 | — | insert Known limits 14, 15 and 16 above (text as written) |
| D19 `009-log-plan.md` Architecture `on_state` / `on_helper_down` / `on_connect_outcome` bullets | `every state event clears \`notice\` and \`pending\`` / `clears \`pending\`` / `\`Sent\` (keep \`pending\`; the stream clears it)` | applied in this commit: the bullets point to this section's table |

### Step-by-step (done in this round)

1. `crates/core/src/ui_model/mod.rs`: `Pending::Started`, `ClickId`, `InFlight`; `Effect::Connect(ProfileId, ClickId)`, `Effect::Disconnect(ProfileId, ClickId)`; `start_click`, `click_id`, `pending_on_state`; `on_connect_outcome(click, outcome)`, `on_disconnect_done(click)`; module-doc table.
2. `crates/agent/src/runtime/connect.rs`: `ClickResult` + `ResultKind` (`send` consumes; `Drop` sends when unsent); `connect_task(…, result)`, `disconnect_task(socket, result)`; T56.
3. `crates/agent/src/runtime/mod.rs`: `UiMsg::ConnectOutcome(ClickId, ConnectOutcome)`, `UiMsg::DisconnectDone(ClickId)`.
4. `crates/agent/src/ui/controller.rs`: pass ids through; apply `Failed` / `DisconnectDone` when no task was spawned.
5. Tests: T50–T52 (core), T53–T55 (`menu_flow.rs`, with a gate opened on drop so a failure cannot hang the shutdown), T56; existing tests adapted.

### Self-review (round 2)

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G3 row above: threat line, closed allow-list (the module table), default branch = id mismatch → ignored (T50 row 10, T52 row 7 with the test-made `ClickId(u64::MAX)`); disabled item → `[]` |
| 2 Kinds | pass | "a state of the click's Tunnel" is a closed `match` over `TunnelState` (no `_` arm: `Connecting`/`Connected`/`Exited` of `p`, `Disconnecting` → seen; `Idle` and another Profile's states → not seen); `on_connect_outcome` matches every `ConnectOutcome` variant; F1's 4 shapes + the plain double click are T53 rows |
| 3 Locks | N/A — no lock; the model lives on the main thread, and results arrive as `UiMsg`s |
| 4 Tests | pass | class table: each row names its test; F1 probe → T53 |
| 5 Known limits | pass | 14–16 above, D18 for the task doc |
| 6 Siblings | pass | `grep -n "self.pending" crates/core/src/ui_model/mod.rs` (5 writers, all in the table); `grep -rn pending crates/agent/src` (doc comments only); the Disconnect sibling → T52/T55; the Quit path's Disconnect → T52 part 2; the Quit wait is not a fan-out guard (above) |
| 7 Doc fixes | pass | `grep -rn "until the state changes\|clears it\|clears \`pending\`" docs crates`: task doc §8b line 163 (D17); this plan's Architecture bullets (D19); `ui_model/mod.rs` and `connect.rs` docs rewritten in the code commit |
| 8 Outbound order | pass | unchanged: the frame is still encoded before the socket opens; a click that sends nothing still sends no frame (T29, T30) |
| 9 Stale text | pass | the round-1 Threat matrix row "pending cleared by the state" is replaced above |

## Fix Round 3

Finding: `009-log-rev-r2.md` F1 (Guard 3 released by a stale or re-sent stream state; same class as r1 F1, escalated). Human decision: **option A** (`009-log-orch.md`, c8a8d71). Run: quick, size: full.

### Approach (human option A: the default branch refuses)

**Pick: safe by construction, with a closed list.** A click's own result is still the only thing that can end it (r2), and a `Sent` (Connect) or `DisconnectDone` (Disconnect) now ends it only together with a **fresh** state of the click's own Tunnel. The fresh list is closed and lives in one function, `ui_model::is_fresh(Pending, &TunnelState)`:

| click | fresh states | why none can be the start state |
| --- | --- | --- |
| Connect of `p` (`Connect(p)`, `Started(p)`) | `Connecting` of `p`, `Connected` of `p` | the view enables a Connect only while the state is `Idle` or `Exited` |
| Disconnect of `a` (`Disconnect(a)`, `Stopping(a)`) | `Idle`, `Exited` of `a` | the view enables a Disconnect only while the state is `Connecting`, `Connected` or `Disconnecting` |

Default branch: `is_fresh`'s last arm `_ => false` (`crates/core/src/ui_model/mod.rs`, `fn is_fresh`). Every pair not listed, including every state of an id the test makes up (`UNKNOWN`), is not fresh and leaves the click pending. Tested by T57 over every pending kind × 11 states (P1, P2, `UNKNOWN`).

So a re-sent state, a resubscription's first event equal to the start state, another Profile's state, `Idle`/`Exited` for a Connect and `Connecting`/`Connected`/`Disconnecting` for a Disconnect can never release the guard. A new state shape cannot either: it would have to be added to `is_fresh`.

**Reading of the brief.** These are recorded so the reviewer can check them:

- The brief says "a `Connecting(p)` seen during this click, then `Connected(p)`/`Exited(p)`". `Connected(p)` counts on its own because it can't be the start state, and the brief's stated cost ("until the next state") needs it: after a lost `Connecting`, a resubscription's `Connected(p)` must end the click. Otherwise the user could not disconnect from the menu. `Exited(p)` never counts on its own, but it ends nothing it shouldn't: after a `Connecting(p)` the click is already noted fresh.
- "The same rule for Disconnect": a `DisconnectDone` ends the click only with `Idle`/`Exited(a)`. Before that, `Pending::Stopping(a)` (new) keeps the items disabled. This also closes old Known limit 15 (second `Disconnect`).
- `HelperDown` ends only the post-result phases (`Started`, `Stopping`). It is applied after the click's own result, so the stream task sent it after that result. The resubscription opens after `HelperDown` (`helper_client.rs` sends `HelperDown`, then backs off and reconnects), so its first event is newer than the Helper's answer. Before the result, `HelperDown` keeps the click (r1 F1 shape, T50 row 3, T53 `Down`).
- The terminal own results `AlreadyConnected`, `Notice` and `Failed` end a Connect at once, as before. No stream state follows a `Notice` (nothing was sent, or the Helper refused). Waiting for one would freeze the menu. `Failed` after a written frame is Known limit 15 (new text).

### Class sweep: the in-flight click guard released by events that are not that click's result

| shape | pending before | expected | test |
| --- | --- | --- | --- |
| r2 F1 shape 1: `Exited(P1)` shown, click, `Lagged` → resubscribe `Exited(P1)` during the read, own `Sent` | `Connect` | `Started`, items disabled, 1 read, 1 `Connect` | T50 row "Lagged → resubscribe → Exited of P1, own Sent", T58 row 1 (the reviewer's probe) |
| same with `TooManySubscribers` | `Connect` | same | T58 row 2 |
| r2 F1 shape 2: `HelperDown` → resubscribe `Exited(P1)`, own `Sent` | `Connect` | same | T50 row "HelperDown → resubscribe → Exited of P1, own Sent", T58 rows 3, 7 |
| `Exited(P1)` re-sent during the read | `Connect` | same | T50 "Exited of P1 re-sent (retry…)", T58 row 4 |
| `Exited(P1)` re-sent after own `Sent` | `Started` | kept | T51 (stale list × 3 start states), T58 row 5 |
| `Lagged` after own `Sent` → resubscribe start state | `Started` | kept | T58 rows 6, 10 |
| r2 F1 shape 3: `Idle`, own `Sent`, stale `Idle` | `Started` | kept | T51, T58 row 8 |
| r2 F1 shape 5: `Idle`, `Lagged` → `Idle`, own `Sent` | `Connect` | `Started` | T50 "Idle re-sent, own Sent", T58 row 9 |
| r2 F1 shape 4: `Exited(P2)` shown, click P1, own `Sent`, stale `Exited(P2)` | `Started` | kept | T51 (`exited_p2`), T50 "Exited of P2 re-sent, own Sent", T58 row 11 |
| r2 F1 shape 6: plain double click; r1 F1 shapes | `Connect` | kept | T53 (unchanged) |
| sibling: `Disconnecting` before or after own `Sent` | `Connect` / `Started` | kept | T50 "Disconnecting, own Sent", T51 |
| sibling: another Profile's `Connecting`/`Connected` before or after own `Sent` | `Connect` / `Started` | kept | T50, T51 |
| sibling (default branch): a test-made id's `Connecting`/`Connected`/`Exited` | any | not fresh | T50 two rows, T51, T52, T57 |
| sibling: a `Sent` with a never-issued id after a fresh state | `Connect` | kept | T50 row "a Sent with a never-issued id…" |
| fresh side: `Connecting(P1)` or `Connected(P1)` with own `Sent`, either order; `Connecting(P1)`, `Exited(P1)` (fast failure), `Sent` | `Connect` / `Started` | none, Profile items follow the view | T50 last 5 rows, T51 enders, T54, T58 (each row ends with `Connecting` → `Disconnect Work`), T5 |
| `Started` + `HelperDown` | `Started` | none | T51 enders |
| Disconnect sibling: `Connected(P1)` re-sent, `Connecting(P1)`, `Disconnecting`, `Exited(P2)`, test-made `Exited`, `HelperDown`, `HelperDown` → `Connected`, a tick, a `ConnectOutcome` with its id, a never-issued id's done; before or after its own done | `Disconnect` / `Stopping` | kept | T52 (22 rows × 3 start states: `Connected`, `Connecting`, `Disconnecting`) |
| Disconnect fresh side: `Idle`/`Exited(P1)` with own done, either order; `Stopping` + `HelperDown` | `Disconnect` / `Stopping` | none | T52, T6, T55 |
| Disconnect end to end: own `DisconnectDone` while the stream still shows `Connected` | `Stopping` | item disabled, a click sends no second `Disconnect`; `Idle` → enabled | T55 (extended) |
| Quit path's `Disconnect` (own new id) | `Disconnect` | user click stays `Disconnect`, then `Stopping` on its own done | T52 part 2 |
| controller no-spawn branch | `Connect` / `Disconnect` | applies `Failed` / `DisconnectDone` itself, then the table | by code; Known limit 16 (new text) |

Siblings checked: `grep -n "self.pending\|Pending::" crates/core/src/ui_model/mod.rs` (writers: `start_click`, `pending_on_state`, `on_helper_down`, `on_connect_outcome`, `on_disconnect_done`, each a module-table row); `grep -rn "Pending\|pending()" crates/agent crates/core --include=*.rs` outside `ui_model`: none (the controller only forwards messages); `grep -rn "DisconnectDone\|ConnectOutcome" crates/agent/src` (`controller.rs` handle + no-spawn branch, `connect.rs` `ClickResult`): no other path changes the click. The Quit wait (`quitting`) is not a fan-out guard (round 2) and is unchanged.

### Guard row (replaces the round-2 G3)

| Guard | Mechanism | Invariant | Threat line | Closed allow-list | Default branch |
| --- | --- | --- | --- | --- | --- |
| G3 connect fan-out | by construction: the pending click (`Pending`, `ClickId`, `fresh`) disables every Profile item and `Disconnect`; only the module table in `ui_model/mod.rs` changes it; `ClickResult` sends each click's result exactly once; `is_fresh` is the closed list of states that can end a `Sent`/`DisconnectDone` | one click → at most one `Connect` (one Keychain read) or one `Disconnect`, until its own result and, after a `Sent`/`DisconnectDone`, a fresh state of its Tunnel (or `HelperDown` after the result) | double click; a click while the stream re-sends a state, resubscribes (`Lagged`, `TooManySubscribers`, `HelperDown`) or reports another Profile; a stale menu. Does not cover a `Failed` after a written frame (Known limit 15) | own result per the table; fresh states per `is_fresh`; `on_click` acts only on an enabled item of the current view | `is_fresh` `_ => false` (T57, test-made `UNKNOWN` id); a result id other than the pending one → ignored (T50, T52 with `ClickId(u64::MAX)`); a disabled item → `[]` |

### Test Table rows (round 3)

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| r2 F1, §8b G3 (unit) | T50 `core/src/ui_model` `pending_connect_kept_until_its_own_result` | 34 rows × 3 start states (`Idle`, `Exited` P1, `Exited` P2): exact `pending()`; when one is left, clicks on P1 and P2 → `[]`; red: mutation "every state fresh for a Connect" fails at "Idle re-sent, own Sent" | pass |
| r2 F1, G3 | T51 `sent_and_started_release_rows` | `Started` × 8 stale states (`Idle`, `Exited` P1/P2, `Connecting`/`Connected` P2, `Disconnecting`, test-made `Connecting`/`Exited`) × 3 start states → still `Started`, clicks `[]`; then each of `Connecting` P1, `Connected` P1, `HelperDown` → `None`; red: same mutation fails at "Idle from Idle" | pass |
| r2 F1 sibling (Disconnect) | T52 `pending_disconnect_kept_until_its_own_done` | 22 rows × 3 start states: exact `Disconnect`/`Stopping`/`None`; when one is left, a click → `[]`; Quit path's id; red: mutation "every state fresh for a Disconnect" fails at "own done, no state yet" | pass |
| G3 default branch (rule 5) | T57 `fresh_state_list_is_closed` | `is_fresh` for 4 pending kinds × 11 states (incl. test-made `UNKNOWN` id): `true` exactly for the closed list; red: both mutations fail here | pass |
| r2 F1 probe (needs permanent test) + siblings | T58 `menu_flow` `guard3_stale_state_around_sent_sends_one_connect` | 11 rows (start, during the read, after `Sent`): item `(false, false, "Work")` after the row, a second click, `(password reads, Connect frames) == (1, 1)`; then the stream's `Connecting` P1 → `(true, true, "Disconnect Work")`; red: the Connect mutation fails at row 1 (the reviewer's probe: item enabled) | pass |
| G3 Disconnect end to end | T55 (extended) | after own `DisconnectDone` with `Connected` still shown: `(false, true, "Disconnect Work")`, a click → still 1 `Disconnect`; `Idle` → `(true, false, "Work")`; red: the Disconnect mutation fails at the item check | pass |
| T6 (changed) | `active_click_disconnects` | own done → `Stopping(P1)`, click `[]`; `Idle` → `None`, item `(true, false, "Work")` | pass |
| T5, T53, T54, T56 (unchanged code paths) | same | rerun | pass |

### Threat & Probe Matrix rows (round 3)

| Probe | Expected | Test |
| --- | --- | --- |
| retry after a failure while the stream resubscribes (r2 F1 shape 1) | 1 read, 1 `Connect`, items disabled until `Connecting` P1 | T58 rows 1–3 |
| stale `Idle`/`Exited` after `Sent` | items disabled | T51, T58 |
| lost `Connecting` then `Connected` P1 by resubscription | click ends, item `Disconnect Work` | T51 ender `Connected` P1 |
| second `Disconnect` after `DisconnectDone` while the Tunnel is still shown | refused (items disabled) | T55, T52 |

### Known limits (round 3: replaces 14–16)

14. If a lost stream update (`Lagged`) hides every fresh state of a click, the Profile items stay disabled until the next fresh state or `Helper not running`; `Quit` stays enabled. For a Connect the Helper accepted, the fresh states are `Connecting`/`Connected` of its Profile. For a Disconnect whose command returned, they are `Idle` and `Exited` of its Tunnel.
15. A Connect click whose command fails after its frame was written (no reply within `COMMAND_DEADLINE`, or the connection closed without one) ends at once with `Failed`. If the Helper did start the Tunnel and the stream has not yet shown `Connecting`, a second click sends a second `Connect`. The Helper refuses it with `AlreadyConnected`. (Limit 6 names the timeout.)
16. The controller's "no task spawned" branch (no runtime; a `Connect` for an id not in its Profiles) applies the click's own result itself: `Failed` for a Connect, and `DisconnectDone` for a Disconnect, which then waits for `Idle`/`Exited` as limit 14 says. In 009 that branch is not reachable from a test, because the model and the controller take their Profiles from the same list and the runtime lives until `shutdown`. It becomes reachable when 011 adds `set_profiles`, and 011 tests it.

### Doc fixes (round 3; task-doc rows are for the orchestrator)

| file:line | old | new |
| --- | --- | --- |
| D20 `docs/03-backlog/tasks/p01-mvp/009-tray-menu-with-connection-state-per-profile-connect-and-reattach.md:165` (§8b Guard 3, replaces D17) | `- Guard 3, connect fan-out. Rapid double-click on a Profile → one \`Connect\` (the Profile items disable on the first click until that click's own result arrives; a \`Connect\` the Helper accepted also waits for the stream's next state; a re-sent state, a resubscription or \`Helper not running\` does not re-enable them).` | `- Guard 3, connect fan-out. Rapid double-click on a Profile → one \`Connect\`. The Profile items disable on the first click and re-enable only on that click's own result. \`AlreadyConnected\`, a notice or \`Failed\` re-enables them at once. The Helper's \`Connecting\` reply re-enables them only together with a \`Connecting\` or \`Connected\` state of that Profile. A Disconnect's reply re-enables them only together with an \`Idle\` or \`Exited\` state of its Tunnel. Neither of those states can be the state the click started from. After the reply, \`Helper not running\` also re-enables them. A re-sent or stale state, a resubscription's first state, another Profile's state, or \`Helper not running\` before the reply leaves them disabled (limits 14–15).` |
| D21 same doc:150 (§8 Known limit 14) | `  14. After the Helper's \`Connecting\` reply, the click ends on the stream's next state. If that state is stale, …arrives before the reply.` (whole line) | `  14. If a lost stream update (\`Lagged\`) hides every fresh state of a click, the Profile items stay disabled until the next fresh state or \`Helper not running\`; \`Quit\` stays enabled. For a Connect the Helper accepted, the fresh states are \`Connecting\`/\`Connected\` of its Profile. For a Disconnect whose command returned, they are \`Idle\` and \`Exited\` of its Tunnel.` |
| D22 same doc:151 (§8 Known limit 15) | `  15. A Disconnect click ends on its own \`DisconnectDone\`. … no secret is involved.` (whole line) | `  15. A Connect click whose command fails after its frame was written (no reply within \`COMMAND_DEADLINE\`, or the connection closed without one) ends at once with \`Failed\`. If the Helper did start the Tunnel and the stream has not yet shown \`Connecting\`, a second click sends a second \`Connect\`. The Helper refuses it with \`AlreadyConnected\`. (Limit 6 names the timeout.)` |
| D23 same doc:152 (§8 Known limit 16) | `  16. The controller's "no task spawned" branch … ends the click itself. In 009 …` (whole line) | `  16. The controller's "no task spawned" branch (no runtime; a \`Connect\` for an id not in its Profiles) applies the click's own result itself: \`Failed\` for a Connect, and \`DisconnectDone\` for a Disconnect, which then waits for \`Idle\`/\`Exited\` as limit 14 says. In 009 that branch is not reachable from a test, because the model and the controller take their Profiles from the same list and the runtime lives until \`shutdown\`. It becomes reachable when 011 adds \`set_profiles\`, and 011 tests it.` |
| D24 `009-log-plan.md` _Fix Round 2_ G3 row, class table and Known limits 14–16 | round-2 text | superseded by this section (no edit to the round-2 text; this section is the current one) |
| code docs | `ui_model/mod.rs` module docs, `Pending`, `InFlight`, `on_helper_down`, `on_disconnect_done`; `controller.rs` `connect`/`disconnect` ("ends the pending click" → "applies the click's `Failed` / `DisconnectDone` itself"); test docs T5, T54 | applied in the fix commit |

### Step-by-step (done in this round)

1. `crates/core/src/ui_model/mod.rs`: `Pending::Disconnect(ProfileId)`, new `Pending::Stopping(ProfileId)`; `InFlight.seen` → `fresh`; new `is_fresh`; `pending_on_state` uses it; `on_helper_down` ends `Started`/`Stopping`; `on_disconnect_done` → `Stopping` unless fresh; module docs.
2. `crates/core/src/ui_model/tests.rs`: T6 changed; T50–T52 rewritten as tables over the start states; T57 new.
3. `crates/agent/tests/menu_flow.rs`: T55 extended; T58 new (from the reviewer's probe), with the resubscription waiting for its own `Subscribe` stream before the next publish.
4. `crates/agent/src/ui/controller.rs`: two docstrings.

### Self-review (round 3)

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G3 row above: threat line, closed allow-list (`is_fresh` + module table), default branch `_ => false` tested by T57 with the test-made `UNKNOWN` id; id mismatch ignored (T50/T52 `ClickId(u64::MAX)`) |
| 2 Kinds | pass | `is_fresh` matches `(Pending, TunnelState)`: 4 × 5 kinds, 3 listed arms, rest `false`; T57 covers every pending kind × every state kind with 3 ids; every r2 F1 shape is a T50/T51/T58 row |
| 3 Locks | N/A — no lock; the model lives on the main thread |
| 4 Tests | pass | class table: each row names its test; r2 probe → T58 row 1 |
| 5 Known limits | pass | 14–16 replaced (D21–D23); the residual `Failed`-after-write path is limit 15, not hidden |
| 6 Siblings | pass | `grep -n "self.pending\|Pending::" crates/core/src/ui_model/mod.rs`; `grep -rn "Pending\|pending()" crates` outside `ui_model`: none; `grep -rn "DisconnectDone\|ConnectOutcome" crates/agent/src`: controller + `connect.rs` only |
| 7 Doc fixes | pass | `grep -n -i "disable\|double\|in flight" <task doc>`: line 165 (D20), limits 150–152 (D21–D23); line 68 "enabled only when idle (or the active one)" stays true (a necessary condition); `grep -rn "ends the pending click\|stream's state then ends\|until a state or outcome" crates`: controller ×2, T54, T5 → fixed |
| 8 Outbound order | pass | unchanged: a refused click sends no frame (T29, T30) |
| 9 Stale text | pass | round-2 G3 row and limits 14–16 are superseded here (D24); the module docs no longer say "any state" |
