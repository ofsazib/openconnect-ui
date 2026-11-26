# 013 — development plan

run: quick · round 1 · mode build · plan review: yes · security_sensitive: true

Task: Server fingerprint pinning on first connect, with a loud mismatch warning (FR-CERT-001).
Branch: `task/013-server-fingerprint-pinning-on-first-connect-with-a-loud-mismatch-warning`.

## Rulings taken (for the plan reviewer to confirm)

| # | Point | Ruling | Why | Doc fix row |
| --- | --- | --- | --- | --- |
| R1 | §8b Guard 3 / §13 "a banner line spoofing the mismatch text **before** the TLS check" | Guard 3 is a **TLS latch** in 007's `Parser`: once a stream has carried openconnect's TLS-passed line `Connected to HTTPS on <host> with ciphersuite …`, that stream yields no `CertUntrusted` / `CertMismatch` (and no hint) for the rest of the run. The §13 test feeds the spoofed banner line **after** the TLS-passed line (where a server's text can appear) and asserts it is ignored; a second row asserts the real mismatch line (no TLS-passed line before it) still yields `CertMismatch`. | Server-controlled text (an auth-form banner) exists only after the TLS handshake passed; before it, every line is openconnect's own. A rule that drops lines "before the TLS check" would drop the real mismatch line, which is printed before any TLS-passed line. | D1, D2 |
| R2 | §2 / §4c details "sheet" with `Trust New Key` "disabled until the second confirmation" | The details view is the trust window (egui) in its `Replace` mode: both pins, a checkbox `Replace the pinned key for <name>` (unchecked on open) and `Trust New Key`, disabled until the checkbox is ticked; `Cancel` is the default (Return and Escape). The checkbox is the second confirmation. The mismatch alert itself is the `NSAlert` (`.critical`). | Matches both §2 ("needs a second confirmation (Replace the pinned key for <name>?)") and §4c ("disabled until the second confirmation"), keeps the rule in the OS-neutral state model, and needs no custom AppKit target/action class. | D3 |
| R3 | Probe while a Tunnel runs; a second probe; a `Connect` during a probe | `ProbeFingerprint` in `Starting`/`Running`/`Stopping` → `Refused{AlreadyConnected}`; any `ProbeFingerprint` or `Connect` while a probe runs → `Refused{Busy}` (new `TunnelError::Busy`); `Disconnect` during a probe → `Refused{NotConnected}`; `Status` during a probe → `Idle {}` (a probe is not a Tunnel; it publishes nothing). | §8b names `Busy` for the concurrent probes; one slot owner (§9b). | D4 |
| R4 | `ProbeFailed { reason }` reasons | Closed list `ProbeFailure`: `Network` (openconnect, or its output, ended without printing a usable presented pin: no route, DNS, TLS refused, a `CertUntrusted` line only, or the never-matching pin itself), `Timeout` (the 20 s deadline), `Shutdown` (the Helper stopped during the probe). `verify()` and spawn refusals reuse `Refused{OpenconnectUnavailable}` / `Refused{SpawnFailed}` like `Connect`. | §4c names `network`; the AC names the 20 s deadline. | — |
| R5 | `CertMismatch` / `CertUntrusted` exits by stored-pin state | Closed table in _Architecture_ → `trust_model` (stored pin → the loud alert; no stored pin → the first-use trust dialog with the presented pin). | §2 names both cases; one table, no default that trusts. | — |
| R6 | A reconnect (010) of a Profile with no stored pin (cleared while connected, or connected by an Agent built before 013) | The attempt sends nothing and the Reconnect policy gives up with the new `GiveUpReason::NoFingerprint` (`no server fingerprint stored`). | "pass `--servercert` from then on" (§1); otherwise a reconnect would connect on the system CA check only. | D5 |
| R7 | 012's dialog connect | 012 is not merged (status Ready). This task routes the one Agent connect entry point (`Controller::connect`) through the probe; 012 must call it (or `trust_model::route`) before it reads a password. §8's 012 row is `N/A — 012 not merged`, written as a Known limit and handed to 012. | depends_on is [010, 011] only. | D6 |

## Architecture & Design

### core (`ocui-core`, OS-neutral, no thread)

1. **`openconnect::args`** — `AuthInput::None` (probe only) and `pub const PROBE_PIN: &str =
   "pin-sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="` (43 × `A` then `=`).
   `AuthInput::ALL` becomes 3 variants. `build(profile, AuthInput::None)` emits, in the module's
   order: `--protocol=`, `--user=`, `[--authgroup=]`, **no stdin flag, no `--printcookie`**,
   `--non-inter`, `--servercert=<PROBE_PIN>` (always, **in place of** the Profile's own pin, so the
   probe can never pass the TLS check), `[--reconnect-timeout=]`, `--script=`, `--`, URL. The module
   docs' closed token list gains the `None` row. `OutputMode::of(None) = Plain`.
2. **`openconnect::parser`** — the TLS latch (R1, Guard 3): `const TLS_PASSED: &str = "Connected to
   HTTPS on "`; `Parser` gains `tls_passed: bool`. A line starting with `TLS_PASSED` (exact prefix,
   any stream, any mode) sets it, yields no signal and is not counted (like the hint). While it is
   set, `stderr_shape` skips the hint, the `--servercert` suggestion and the mismatch shape (they
   yield `None` and are counted); `AuthFailed`, `CookieRejected`, `Connected`, the cookie line are
   unchanged. The latch is per `Parser` (per stream), never reset in a run. 007's shape table is
   unchanged.
3. **`ipc`** (protocol stays v2, unreleased):
   - `Request::ProbeFingerprint { profile: ProfileWire }` — decoded through a new
     `ProbeBody { profile }` with `deny_unknown_fields`; `KNOWN_REQUESTS` gains `"ProbeFingerprint"`
     (7 names); `Kind::ProbeFingerprint`. No secret field exists, so none can be sent.
   - `Reply::Fingerprint { pin: Fingerprint }` (pin decoded through 001's rule) and
     `Reply::ProbeFailed { reason: ProbeFailure }`; `ProbeFailure { Network, Timeout, Shutdown }` in
     `ipc/tunnel.rs` with `kind()`.
   - `TunnelError::Busy` (`"a fingerprint probe is running"`).
   - `TunnelCommand::Probe { profile: Profile }`; `ServerSession`: `Ready` + `ProbeFingerprint` →
     `Step::Tunnel(Probe)`, `Ready`; `AwaitHello` + it → `OutOfOrder`, close; `Subscribed` + it →
     `Malformed`, close (the existing rows, with the new variant listed in the exhaustive arms).
4. **`tunnel::Machine`** — one slot for the Tunnel and the probe (R3):
   - `Phase::Probing { connector: Ticket, shutdown: bool }`; `Input::Probe { ticket }`,
     `Input::ProbeFinished(ProbeEnd)`; `ProbeEnd { Pin(Fingerprint), Failed(ProbeFailure),
     Unavailable(UnavailableReason), SpawnFailed }`; `Effect::StartProbe`, `Effect::StopProbe`.
   - `pub const PROBE_DEADLINE: Duration = 20 s`.
   - Transition rows added (every other pair keeps its existing row; `ProbeFinished` outside
     `Probing` is ignored like a stale `StartFinished`):

     | phase | input | next | effects |
     | --- | --- | --- | --- |
     | `Idle`, `Exited` | `Probe{t}` | `Probing{t}` | `StartProbe` |
     | `Starting`, `Running`, `Stopping` | `Probe{t}` | same | `Refused{AlreadyConnected}` to `t` |
     | `Probing` | `Probe{t}` / `Connect{t}` | same | `Refused{Busy}` to `t` |
     | `Probing` | `Disconnect{t}` | same | `Refused{NotConnected}` to `t` |
     | `Probing` | `Status{t}` | same | `Status{Idle}` to `t` |
     | `Probing` | `Shutdown` | `Probing{shutdown: true}` | `StopProbe` |
     | `Probing{c, false}` | `ProbeFinished(e)` | `Idle` | reply to `c`: `Pin(p)` → `Fingerprint{p}`; `Failed(r)` → `ProbeFailed{r}`; `Unavailable(r)` → `Refused{OpenconnectUnavailable{r}}`; `SpawnFailed` → `Refused{SpawnFailed}` |
     | `Probing{c, true}` | `ProbeFinished(_)` | `Idle` | `ProbeFailed{Shutdown}` to `c`, `ShutdownDone` |
     | `Probing` | `Signal`, `Deadline`, `StartFinished`, `ChildExited` | same | none (`Signal` counted in `ignored_signals`) |

   - Wire state of `Probing` = `Idle {}` (an `Idle` → `Probing` step publishes nothing; `Exited` →
     `Probing` publishes `Idle`, as `Exited` → `Starting` publishes `Connecting`).
5. **`trust_model`** (new module; the flow state machine, no OS, no clock):
   - `route(profile: &Profile) -> Route { Connect, Probe }` — `Probe` exactly when
     `server_fingerprint()` is `None`.
   - `TrustModel { state: TrustState, last_exit: Option<(ProfileId, u64)> }`; `TrustState { Idle,
     Asking { id, name, host, pin }, Details { id, name, host, stored, presented, confirmed },
     Storing { id, pin } }`.
   - Inputs and effects (closed; `TrustEffect { StorePin { id, server: ServerUrl, expected:
     Option<Fingerprint>, pin }, Connect(ProfileId), Alert { id, name }, Notice(Notice) }`):

     | state | input | next | effects |
     | --- | --- | --- | --- |
     | `Idle` | `on_probe_pin(profile, pin)`, profile still has no pin, `pin ≠ PROBE_PIN` | `Asking` | — |
     | `Idle` | `on_probe_pin` with `pin = PROBE_PIN` | `Idle` | `Notice(FingerprintUnavailable)` |
     | `Idle` | `on_probe_pin` for a Profile that now has a pin, or is gone | `Idle` | — |
     | `Idle` | `on_state(Exited{p, CertMismatch{P} or CertUntrusted{P}, at})`, `(p, at)` ≠ `last_exit`, `p` known, stored `S`, `P ≠ S`, `P ≠ PROBE_PIN` | `Idle` (the alert is modal) | `Alert{p, name}` |
     | `Idle` | same, no stored pin | `Asking{p, P}` | — |
     | `Idle` | same with `P = S`, or `P = PROBE_PIN`, or `p` unknown | `Idle` | — |
     | any | `on_state` of any other state or reason | same | — (`last_exit` set for every `Exited`) |
     | not `Idle` | `on_probe_pin`, `on_state(Exited{Cert…})` | same | — (one flow at a time; logged `trust_request_dropped`) |
     | `Idle` | `on_alert(Cancel)` | `Idle` | — |
     | `Idle` | `on_alert(ShowDetails)` for the alerted `p` | `Details{stored S, presented P, confirmed false}` | — |
     | `Asking` | `Trust` | `Storing{p, pin}` | `StorePin{p, server, expected: None, pin}` |
     | `Asking`, `Details` | `Cancel`, `CloseRequested` | `Idle` | — |
     | `Details` | `SetConfirmed(b)` | `Details{confirmed: b}` | — |
     | `Details{confirmed: true}` | `TrustNewKey` | `Storing{p, P}` | `StorePin{p, server, expected: Some(S), pin: P}` |
     | `Storing{p, pin}` | `on_pin_result(Pinned{p, pin})` | `Idle` | `Connect(p)` |
     | `Storing{p}` | `on_pin_result(PinRefused{p, _})` | `Idle` | `Notice(PinNotSaved)` |
     | any | `on_quit()` | `Idle` | — |
     | every other (state, input) pair, incl. `TrustNewKey` unconfirmed, `Trust` in `Details`, `SetConfirmed` in `Asking`, a pin result for another id or pin | same | — |

     The `match` has no default that emits: the last row is the only `_` arm and it returns no
     effect. `busy()` = state ≠ `Idle`. `view()` → `Option<TrustView>`.
   - `TrustView` (closed): `mode: FirstUse | Replace`; `title` (`Trust this server?` /
     `Server identity changed`); `text` = `<name> · <host>`; FirstUse: `pin`, buttons `Trust and
     Connect` and `Cancel` (default); Replace: `stored`, `presented`, checkbox `Replace the pinned
     key for <name>`, buttons `Trust New Key` (enabled = `confirmed`) and `Cancel` (default).
     `Storing` has no view (the window closes when the user chose).
   - `TrustMsg { Trust, TrustNewKey, SetConfirmed(bool), Cancel, CloseRequested }`;
     `MismatchChoice { Cancel, ShowDetails }`.
6. **`profile::ServerUrl::host()`** — the authority of the normalized URL (`host[:port]`), for the
   dialog text.
7. **`ui_model`** — `ConnectOutcome::AwaitingTrust` (ends the pending click, no notice);
   `Notice::FingerprintUnavailable` (`Error: could not read the server fingerprint`) and
   `Notice::PinNotSaved` (`Error: the server fingerprint could not be saved`), both `is_error`;
   `UiModel::set_trust_busy(bool)` (Profile items and `Disconnect` frozen while `true`; `Settings…`,
   `View logs`, `Quit` stay enabled); `UiModel::set_notice(Notice)`.
8. **`settings_model`** — `Job::Pin { id, server: ServerUrl, expected: Option<Fingerprint>, pin:
   Fingerprint }`; `Outcome::Pinned { id, pin }`, `Outcome::PinRefused { id, why: PinRefusal }`,
   `PinRefusal { Gone, Changed, Store(StoreError) }`. `SettingsState::on_result`: these two never
   change `busy` (they are not the window's jobs); `Pinned` refreshes the list and, when `id` is the
   selected Profile, sets the form's and the baseline's fingerprint to `pin` (read-only field, so the
   dirty flag is unchanged and a later Save keeps the pin).
9. **`reconnect`** — `AttemptOutcome::NoFingerprint` → `GaveUp(NoFingerprint, n)`;
   `GiveUpReason::NoFingerprint` (`no server fingerprint stored`).

### helper (root; tokio)

- `tunnel/probe.rs` — `run(cfg, profile, cancel: oneshot::Receiver<()>) -> ProbeEnd`, a tokio
  task: `verify` in `spawn_blocking` (refusal → `Unavailable`) → `args::build(fields,
  AuthInput::None)` → `process::spawn(&verified, argv, OutputMode::of(AuthInput::None))` (error →
  `SpawnFailed`) → **drop stdin unwritten** (openconnect reads EOF) → `select!` over the signal
  channel, the child's exit, `sleep(cfg.probe_deadline)` and `cancel`:
  first `CertMismatch{pin}` → `Pin(pin)` (or `Failed(Network)` when `pin == PROBE_PIN`); every other
  signal ignored; channel end, or child exit then [`DRAIN_GRACE`] without a mismatch →
  `Failed(Network)`; deadline → `Failed(Timeout)`; cancel → `Failed(Shutdown)`. Then SIGKILL the
  child if unreaped and await its reap (it holds no Tunnel: openconnect never passed TLS). The
  task never holds a `Secret` (the command has none) and never calls `write_secret`.
- `tunnel/mod.rs` — `TunnelConfig.probe_deadline` (`PROBE_DEADLINE`; `pub(crate)
  with_probe_deadline` for tests); `on_command` parks `TunnelCommand::Probe`'s Profile;
  `Effect::StartProbe` spawns `probe::run` and keeps `(JoinHandle, cancel Sender)`; a new `select!`
  arm feeds `Input::ProbeFinished(end)`; `Effect::StopProbe` sends the cancel.
- `server/connection.rs` — `log_reply` arms: `Fingerprint` → `info!(event = "fingerprint_sent",
  peer_uid)` (no pin); `ProbeFailed` → `warn!(event = "probe_failed", reason = kind)`.

### agent

- `runtime/probe.rs` — `probe_task(socket, profile, result: ClickResult)`: encodes
  `ProbeFingerprint { profile }` before the socket opens, sends it with
  `helper_client::command_frame_within(socket, frame, PROBE_COMMAND_DEADLINE)`
  (`PROBE_COMMAND_DEADLINE = 35 s` ≥ handshake 5 s + `VERSION_DEADLINE` 5 s + `PROBE_DEADLINE` 20 s +
  `DRAIN_GRACE` 1 s), sends `UiMsg::ProbeDone(click, ProbeOutcome)`. No Keychain call. Outcomes
  (closed table, `_` → `Failed`):

  | reply | outcome |
  | --- | --- |
  | `Fingerprint{pin}`, `pin ≠ PROBE_PIN` | `Pin(id, pin)` |
  | `Fingerprint{PROBE_PIN}`, `ProbeFailed{Network}`, `ProbeFailed{Timeout}` | `Ended(Notice(FingerprintUnavailable))` |
  | `Refused{AlreadyConnected}` | `Ended(AlreadyConnected)` |
  | `Refused{OpenconnectUnavailable}` / `Refused{SpawnFailed}` | `Ended(Notice(OpenconnectUnavailable / SpawnFailed))` |
  | `ProbeFailed{Shutdown}`, `Refused{Busy}`, any other reply, any `ClientError` | `Ended(Failed)` |

- `runtime/connect.rs` — `ResultKind::Probe`: an unsent `ClickResult` sends
  `ProbeDone(click, Ended(Failed))`.
- `runtime/settings_worker.rs` — `Job::Pin` (on the `settings-worker` thread, the one writer of
  `profiles.toml`): the retry list is not run; `repo.list()` → Profile `id` missing → `Gone`; its
  `server_url ≠ server` or its pin ≠ `expected` → `Changed`; else 001 `update(id, input with
  server_fingerprint = pin)` → `Pinned{id, pin}` / `Store(e)`. Log: `pin_stored` / `pin_refused`
  with the id and kind.
- `runtime/reconnect.rs` — `attempt_task`: a Profile with no pin → `AttemptOutcome::NoFingerprint`
  before any Keychain read or socket (R6).
- `ui/controller.rs` — owns `TrustModel`:
  - `connect(id, click)`: `route(profile)` → `Connect` → `connect_task` (unchanged) | `Probe` →
    `probe_task`.
  - `UiMsg::ProbeDone(click, Pin(id, pin))` → `model.on_connect_outcome(click, AwaitingTrust)`,
    `trust.on_probe_pin(..)`; `Ended(o)` → `model.on_connect_outcome(click, o)`.
  - `UiMsg::State(s)` → `trust.on_state(&s, profiles)` after the model; `Alert{id, name}` →
    `desktop.mismatch_alert(&name)` (modal, main thread) → `trust.on_alert(choice)`.
  - `UiMsg::Trust(msg)` (from the trust window) → `trust.on_msg`.
  - `StorePin` → `worker.send(Job::Pin{..})`; `on_settings_done`: `Pinned` / `PinRefused` →
    `trust.on_pin_result` (after the menu's Profiles are refreshed); `Connect(id)` →
    `model.on_click(MenuId::Profile(id), now)` → the normal `Effect::Connect` path (so the
    Reconnect policy driver gets `UserConnect` and the connect reads the saved Profile, now with
    its pin → `--servercert=<pin>` at the Helper); a click the view refuses does nothing.
  - `Notice(n)` → `model.set_notice(n)`; after every trust step `model.set_trust_busy(trust.busy())`
    and the trust window wish (`Show` when `view()` is `Some`, `Close` when it turns `None`).
  - `Effect::Exit` → `trust.on_quit()`, close wish: nothing stored.
- `ui/controller.rs` `Desktop` trait gains `fn mismatch_alert(&self, name: &str) -> MismatchChoice`.
- `platform/macos.rs` — `MacDesktop::mismatch_alert`: `NSAlert` with `NSAlertStyle::Critical`,
  message `Server identity changed`, informative `The server of <name> presented a different key
  from the one pinned for this Profile. Someone may be intercepting the connection. Nothing was
  connected.`, buttons in order `Cancel` (first: default, Return; AppKit gives `Cancel` Escape) and
  `Show Details…`; second → `ShowDetails`, every other response → `Cancel`.
- `ui/trust_view.rs` — `draw(ui, &TrustView, confirmed) -> Vec<TrustMsg>`: first consumes
  `Key::Enter` and `Key::Escape` (`input_mut(|i| i.consume_key(..))`) → `Cancel`, so a focused
  `Trust…` button is pressed only by a click or Space; pin(s) in `TextEdit::singleline(&mut
  pin_str)` over a `&str` (read-only, selectable), monospace, each with a label (`Server
  fingerprint`, `Pinned key`, `Presented key`) linked through `labelled_by`; checkbox and buttons
  labelled; `Trust New Key` built with `add_enabled(confirmed, ..)`.
- `ui/tray.rs` — `trust_window: Option<EguiWindow>` (one instance), opened/focused/closed from the
  controller's trust wish; `window_event` routes by `WindowId` to the Settings or the trust window;
  the trust window's close button → `TrustMsg::CloseRequested`; attributes: title from the view,
  about 520×260, not resizable.

### Threads

| Work | Thread |
| --- | --- |
| `ProbeFingerprint` socket I/O | Agent tokio runtime (`agent-runtime`); `connect_stream` asserts off-main in debug |
| `Job::Pin` store write | `settings-worker` (`StoreRepo` asserts off-main in debug) |
| Trust window, mismatch `NSAlert`, `TrustModel`, `UiModel` | main thread |
| Probe child, its drains, the deadline | Helper tokio runtime (probe task + `process` drains) |

### IPC messages (added)

`→ {"type":"ProbeFingerprint","profile":{…001 keys…}}`; `← {"type":"Fingerprint","pin":"pin-sha256:…"}`;
`← {"type":"ProbeFailed","reason":"Network"|"Timeout"|"Shutdown"}`; `← {"type":"Refused","error":"Busy"}`.

## Guards

| Guard | Mechanism | Invariant | Threat line (protects / does not) | Closed allow-list | Default branch that refuses + its test |
| --- | --- | --- | --- | --- | --- |
| G1 probe command (§8b Guard 1) | By construction: `ProbeBody { profile }` with `deny_unknown_fields` (serde's parser); `ProfileWire` = 001's one validation path; `TunnelCommand::Probe` and `probe::run` have no `Secret`; `AuthInput::None` emits no stdin flag. Slot: `Machine::transition` `match`. | The probe runs openconnect with 001-validated fields, the never-matching pin, no secret flag and an empty stdin, and only when no Tunnel or other probe holds the slot. | Protects: the probe as a way to pass a secret, extra args or a second concurrent openconnect. Does not: a malicious gateway's TLS behaviour (the probe only reads what openconnect prints). | `ProbeFingerprint { profile }` with 001-valid fields, in `Idle` / `Exited`. | Decode: any other key → `Malformed` (`RequestSeed`'s `deny_unknown_fields` body); test T06 uses a key defined in the test (`x_test_only_7f`). Machine: every other phase refuses (`AlreadyConnected` / `Busy`), T10. |
| G2 trusting a key (§8b Guard 2) | By construction: `TrustEffect::StorePin` is built in exactly two arms of `TrustModel`'s `match` (Asking+`Trust`, Details{confirmed}+`TrustNewKey`); the trailing `_` arm returns no effect. Pins are `Fingerprint` values (001 type; `Reply` decode validates). Keys: the view consumes Return/Escape → `Cancel`. `Job::Pin` compare-and-set on (`server_url`, expected pin). | A pin is stored only after a deliberate `Trust and Connect`, or `Trust New Key` with the checkbox ticked, for the server it was presented by and over the pin the user saw; a mismatch is never stored or connected otherwise. | Protects: a pin stored by a keypress, by a one-click alert, by a race with Settings or a deleted/edited Profile, or by an automatic reconnect. Does not: the user's own judgment on first use (Known limit 1). | The two rows above. | `_` arm → no effect: T15 runs every (state × input) pair and asserts `StorePin` only in the two rows; inputs out of order (`TrustNewKey` unconfirmed, `Trust` in `Details`) → nothing. `Job::Pin` refusals T49. |
| G3 spoofed output (§8b Guard 3) | `Parser` reads typed state (`tls_passed` bool set by an exact prefix) before matching the cert shapes; no regex. Probe side: only `CertMismatch` yields a pin. | After a stream carried `Connected to HTTPS on `, that stream yields no `CertUntrusted` / `CertMismatch`. | Protects: server text after the TLS check (auth-form banner on stderr in password runs) posing as openconnect's mismatch line. Does not: cookie runs, where openconnect prints the TLS-passed line on stdout and the cert lines on stderr (no server text is printed on stderr in a cookie run; unverified, Known limit 5); a real key change inside one run after the TLS check (Known limit 6). | Cert shapes pass only while `tls_passed` is `false`. | The latch check comes first in `stderr_shape`; T04 feeds a test-defined spoof pin after the TLS line in both modes. |
| Helper command set (invariant) | Existing frame/version/peer checks apply to the new command. | Malformed, oversize, unknown version, wrong peer → refused, nothing spawned. | — | — | T34. |

## Test Table

Status `planned` for every row (plan-review stop: no test written yet).

| # | source | test (file :: name) | red → green assertion | status |
| --- | --- | --- | --- | --- |
| T01 | AC2, §9b 005, §13 "Core: argv rows" | `core/src/openconnect/args.rs` :: `every_field_combination_matches_the_token_list` (extended) | red: `AuthInput::None` missing / count 112. green: 168 cases; `None` rows: no `--passwd-on-stdin`/`--cookie-on-stdin`/`--printcookie`, exactly one `--servercert=` and it is `PROBE_PIN` also when the Profile has a pin, closed-list check passes | planned |
| T02 | AC2, invariant Secrets | `args.rs` :: `planted_password_never_in_argv` (extended) + `probe_argv_has_no_stdin_flag` | `None` → stdin-flag list `[]`; no planted value | planned |
| T03 | §10 | `args.rs` :: `probe_pin_shape` | `PROBE_PIN` = `pin-sha256:` + 43 × `A` + `=`; `Fingerprint::try_from` accepts it; `OutputMode::of(None) == Plain` | planned |
| T04 | §8b G3, §13 "banner spoof" | `core/src/openconnect/parser.rs` :: `tls_latch_table` | rows (both modes, stderr): `[TLS, spoof mismatch(test pin)]` → `[None, None]`, unrecognized +1; `[mismatch]` → `CertMismatch`; `[mismatch, TLS]` → `[CertMismatch, None]`; `[TLS, hint, --servercert pin]` → no `CertUntrusted`; `[TLS, Login failed]` → `AuthFailed`; TLS on stdout parser doesn't latch the stderr parser; near-misses `Connected to HTTP on `, ` Connected to HTTPS on ` don't latch | planned |
| T05 | §8 "both lines → mismatch wins" | `helper/src/tunnel/tests.rs` :: `probe_mismatch_wins_over_untrusted` | fake stderr: hint, `--servercert P1`, mismatch `P2` → `Fingerprint{P2}`; hint + suggestion only → `ProbeFailed{Network}` | planned |
| T06 | AC7, §8b G1 shapes, invariant Validate | `core/src/ipc/message.rs` :: `probe_request_shapes` | ok: `{"type":"ProbeFingerprint","profile":{…}}`; `Malformed`: + `secret`, + `args`, + `x_test_only_7f`, no `profile`, `protocol:"ssh"`, `server_url:"-s x"`, duplicate `profile`, `type` not first, trailing data; `UnknownCommand`: `probeFingerprint`, `ProbeFingerprintV2`; `KNOWN_REQUESTS.len() == 7` | planned |
| T07 | invariant Validate, G2 "pin failing 001 never shown" | `message.rs` :: `probe_reply_round_trip` + proptest strategy rows | `Fingerprint{pin}` and `ProbeFailed{each}` round-trip; `Fingerprint{"pin-sha256:abc"}`, extra field, unknown reason → `Malformed` | planned |
| T08 | invariant Helper command set | `core/src/ipc/session.rs` :: `probe_in_each_session_state` | `Ready` → `Step::Tunnel(Probe)`; `AwaitHello` → `OutOfOrder`, close; `Subscribed` → `Malformed`, close | planned |
| T09 | R3/R4 wire names | `core/src/ipc/tunnel.rs` :: `busy_and_probe_failure_wire_names` | JSON `"Busy"`, `"Network"`, `"Timeout"`, `"Shutdown"`; `kind()` labels | planned |
| T10 | AC7, §9b 006 single owner | `core/src/tunnel.rs` :: `probe_transition_table` | every row of the _Architecture_ table: next phase, exact effects, `Publish` only `Exited`→`Probing` (`Idle`) | planned |
| T11 | §8b G1 one slot | `tunnel.rs` :: `proptest_one_child_at_a_time` | random input sequences: `Start` never while `Probing`, `StartProbe` only from `Idle`/`Exited`, never two outstanding | planned |
| T12 | AC1, AC4 | `core/src/trust_model/tests.rs` :: `route_by_stored_pin` | no pin → `Probe`; pin → `Connect` | planned |
| T13 | AC3 dialog content | `trust_model/tests.rs` :: `probe_pin_opens_first_use_view` | view: title `Trust this server?`, text `Work · vpn.example.com:8443`, exact pin, buttons `Trust and Connect`/`Cancel`, default `Cancel`; `PROBE_PIN` → `Notice(FingerprintUnavailable)`, no view; Profile with a pin now / gone → no view | planned |
| T14 | AC3 | `trust_model/tests.rs` :: `asking_answers` | `Trust` → `StorePin{expected None}`; `Cancel`/`CloseRequested` → `Idle`, no effect | planned |
| T15 | §8b G2 (default refuses) | `trust_model/tests.rs` :: `store_pin_only_from_two_rows` | all (state × input) pairs: `StorePin` exactly in Asking+`Trust` and Details{confirmed}+`TrustNewKey` | planned |
| T16 | AC5, §2 CertUntrusted row, §8 key change between probe and connect | `trust_model/tests.rs` :: `exit_reason_table` | each R5 row incl. `was_connected` true/false, `P = S`, `PROBE_PIN`, unknown id, same `(p, at)` twice → one `Alert`, non-`Idle` flow → dropped | planned |
| T17 | AC5 | `trust_model/tests.rs` :: `alert_answers` | `Cancel` → nothing; `ShowDetails` → Replace view with stored/presented, unchecked, `Trust New Key` disabled | planned |
| T18 | AC5 two-step | `trust_model/tests.rs` :: `details_need_the_checkbox` | unconfirmed `TrustNewKey` → nothing; `SetConfirmed(true)` + `TrustNewKey` → `StorePin{expected Some(S), pin P}`; `SetConfirmed(false)` disables again | planned |
| T19 | AC3 continue the connect | `trust_model/tests.rs` :: `pin_result` | `Pinned{p, pin}` → `Connect(p)`; each `PinRefused` → `Notice(PinNotSaved)`; result for another id/pin → ignored | planned |
| T20 | §4c OS states (quit) | `trust_model/tests.rs` :: `quit_drops_the_flow` | every state + `on_quit` → `Idle`, no effect | planned |
| T21 | §13 UI states | `core/src/ui_model/tests.rs` :: `awaiting_trust_and_trust_busy` | `AwaitingTrust` ends the click, no notice; `set_trust_busy(true)` → Profile items disabled, Settings/View logs/Quit enabled; notice texts + error icon | planned |
| T22 | R6 | `core/src/reconnect/tests.rs` :: `no_fingerprint_gives_up` | `Outcome{NoFingerprint}` → `GaveUp(NoFingerprint, n)`; text `no server fingerprint stored` | planned |
| T23 | sibling Settings form | `core/src/settings_model/tests.rs` :: `pin_results_keep_busy_and_update_the_form` | `busy` unchanged; selected form + baseline fingerprint = pin, not dirty; other id → list only; `PinRefused` → list only | planned |
| T24 | §9b 001 update, G2 CAS | `agent/tests/settings_worker.rs` :: `pin_job_rows` | `Pinned`; `Gone`; `Changed` (server edited; pin set meanwhile; expected `S` but `S'` stored); `Store(ReadOnly)` with `UnavailableRepo`; file holds the pin only on `Pinned` | planned |
| T25 | AC1, §13 line 1 | `helper/src/tunnel/tests.rs` :: `probe_spawns_with_dummy_pin_and_empty_stdin` | record argv == `args::build(fields, None)`; has `--servercert=PROBE_PIN`; none of the 3 secret flags; record stdin `b""`; env == tunnel env; reply `Fingerprint{pin}` | planned |
| T26 | AC6, §13 "20 s injected" | `tunnel/tests.rs` :: `probe_deadline_both_sides` + `probe_deadline_is_20s` | deadline 300 ms, silent fake → `ProbeFailed{Timeout}`, child reaped; deadline 5 s, output at once → `Fingerprint`; `PROBE_DEADLINE == 20 s` | planned |
| T27 | R4 rows | `tunnel/tests.rs` :: `probe_failure_rows` | exit 1 silent → `Network`; `PROBE_PIN` printed → `Network`; verify refused → `Refused{OpenconnectUnavailable}` nothing spawned | planned |
| T28 | AC7, §8b G1 "probe during Running" | `tunnel/tests.rs` :: `probe_while_running_is_already_connected` | `Refused{AlreadyConnected}`; `fake.spawned().len()` unchanged | planned |
| T29 | §8b G1 "ten concurrent probes", checklist Concurrency | `tunnel/tests.rs` :: `ten_concurrent_probes_one_runs` | first probe gated (`output-gate`) and seen spawned, then 9 overlapping calls → 9 × `Busy`, 1 spawn; gate opened → first `Fingerprint`; plus a barrier variant (10 at once) → exactly 1 `Fingerprint` + 9 `Busy`, 1 spawn | planned |
| T30 | R3 | `tunnel/tests.rs` :: `connect_disconnect_status_during_probe` | `Connect` → `Busy`, no spawn; `Disconnect` → `NotConnected`; `Status` → `Idle`; after the probe: `Connect` → `Connecting` | planned |
| T31 | §4c OS states (Helper stops) | `tunnel/tests.rs` :: `shutdown_during_probe` | reply `ProbeFailed{Shutdown}`; child not alive; shutdown completes | planned |
| T32 | G3 through the Helper, §13 banner line | `tunnel/tests.rs` :: `banner_spoof_after_tls_line_is_ignored` | password connect; stderr `Connected to HTTPS on …`, spoof mismatch, exit 1 → `Exited{Exited{Code(1)}}`; control: mismatch without TLS line → `Exited{CertMismatch}` | planned |
| T33 | §13 "each Guard 1 shape … nothing spawned", invariant Helper command set | `helper/tests/hostile.rs` :: `probe_hostile_shapes` + `other_uid_probe_is_peer_rejected` | each T06 shape over the real binary → `Error{Malformed}` + close; oversize → `FrameTooLarge`; `Hello{1}` → `UnsupportedVersion`; before `Hello` → `OutOfOrder`; other uid → `PeerRejected`; no fake record | planned |
| T34 | AC1 end to end, no pin in logs | `helper/tests/tunnel_e2e.rs` :: `probe_through_the_binary` | `Fingerprint{pin}`; Helper log has `fingerprint_sent`, not the pin text | planned |
| T35 | AC1 Agent side, AC2 | `agent/src/runtime/probe.rs` tests :: `probe_outcome_table` | each reply row → outcome; frame keys exactly `type`, `profile`; recording store log empty | planned |
| T36 | Agent deadline | `probe.rs` :: `probe_deadline_constant` + `stalled_helper_times_out` | `PROBE_COMMAND_DEADLINE ≥ 5 + 5 + 20 + 1 s`; held fake + short deadline → `Failed` | planned |
| T37 | click result once | `connect.rs` :: `click_result_sent_exactly_once` (rows added) | `Probe` drop → `ProbeDone(c, Ended(Failed))` | planned |
| T38 | AC1, AC3, §13 "Trust and Connect … next Connect argv" | `agent/tests/trust_flow.rs` :: `first_connect_probes_then_trust_connects_with_pin` | click → fake gets `ProbeFingerprint`, no `Connect`, no Keychain `get`; reply pin → trust view (name, host, pin), items frozen; `Trust` → repo pin; one `Connect` whose `profile.server_fingerprint == pin` and `args::build` of it has `--servercert=<pin>` | planned |
| T39 | AC3 Cancel | `trust_flow.rs` :: `cancel_stores_nothing_and_sends_no_connect` | `Cancel` (and `CloseRequested`) → repo unchanged, no `Connect`, items enabled | planned |
| T40 | AC4, §13 "stored pin" | `trust_flow.rs` :: `stored_pin_connects_without_probe` | no `ProbeFingerprint` frame; `Connect` profile carries the pin | planned |
| T41 | AC5, §13 mismatch (user connect and 010 give-up) | `trust_flow.rs` :: `mismatch_alert_then_two_step_trust` | user connect then `Exited{CertMismatch{P}}`, and `Exited{was_connected: true, CertMismatch}` (driver GaveUp): `mismatch_alert` called once with the name; `Cancel` → repo unchanged, no `Connect`, no attempt frame; `ShowDetails` → Replace view; unconfirmed → nothing; confirmed → repo pin `P`, one `Connect` with `P`; re-sent `Exited` → no second alert | planned |
| T42 | §2 CertUntrusted row | `trust_flow.rs` :: `untrusted_without_pin_opens_trust_dialog` | dialog with that pin; `Trust` → stored | planned |
| T43 | AC6 menu error | `trust_flow.rs` :: `probe_failure_shows_menu_error` | fake `ProbeFailed{Timeout}` / `{Network}` → status `Error: could not read the server fingerprint`, error icon, no trust view | planned |
| T44 | AC8, §13 Settings Clear | `agent/tests/settings_flow.rs` :: `clearing_the_pin_makes_the_next_connect_probe` | Settings `ClearFingerprint` + `Save` → click → `ProbeFingerprint` | planned |
| T45 | §8 two Profiles same server | `trust_flow.rs` :: `two_profiles_same_server_pin_separately` | trust A → B's pin still `None`; B click → `ProbeFingerprint` | planned |
| T46 | §8 key change between probe and connect | `trust_flow.rs` :: `key_change_after_trust_is_the_loud_alert` | after trust + connect, `Exited{CertMismatch{P2}}` → `mismatch_alert`, no first-use view | planned |
| T47 | §4c OS states (Agent quits with a dialog open) | `trust_flow.rs` :: `quit_with_dialog_open_stores_nothing` | `Exit`; repo unchanged; window wish `Close` | planned |
| T48 | G2 races | `trust_flow.rs` :: `profile_changed_under_the_dialog` | Profile deleted / server edited in Settings while asking → `Trust` → notice `PinNotSaved`, no `Connect` | planned |
| T49 | sibling Settings form | `settings_flow.rs` :: `trust_under_a_dirty_form_keeps_the_pin` | dirty edit of the same Profile, trust stores pin, Save → repo still has pin | planned |
| T50 | R6 | `agent/tests/reconnect_flow.rs` :: `reconnect_without_pin_gives_up` | no `Connect` frame, no Keychain read, view `GaveUp(NoFingerprint)` | planned |
| T51 | §13 UI thread | `agent/tests/off_main_thread.rs` (table rows) | probe socket open and `StoreRepo::update` from `Job::Pin` panic on the main thread in debug | planned |
| T52 | §4c keys, §13 accessibility | `agent/src/ui/trust_view.rs` tests :: `keys_and_labels` | headless egui: Enter → `[Cancel]`; Escape → `[Cancel]`; Tab to `Trust and Connect` + Space → `[Trust]`; Tab + Enter → `[Cancel]`; AccessKit nodes with names `Trust and Connect`, `Cancel`, `Server fingerprint`; pin field text = pin and not editable; Replace: `Trust New Key` disabled until checkbox, checkbox labelled `Replace the pinned key for Work` | planned |
| T53 | invariant No personal data in logs | `trust_flow.rs` :: `trust_logs_carry_ids_only` + T34 | captured Agent logs hold the Profile id and kinds; not the name, host or pin | planned |
| T54 | `NSAlert` critical adapter | — | `N/A — platform/ adapter (app.md: excluded from coverage, checked by reading); the controller's use is T41 through the Desktop fake; QA §11` | N/A |
| T55 | §9b 012 dialog connect, §8 012 row | — | `N/A — 012 not merged (status Ready); Known limit 7` | N/A |
| T56 | checklist Roles / Deny by default | T33 | the one peer role: allowed uid served, other uid `PeerRejected` | planned |
| T57 | checklist Boundaries | T26 (deadline both sides), T29 (1 runs / 2nd refused), T06 (frame at the limit via existing `frame_of_exactly_max_len_is_served` unchanged) | — | planned |
| T58 | checklist External failure | T26, T27, T31, T35, T36, T43, T48 | clean error, no partial state (repo unchanged; slot freed: T30) | planned |
| T59 | checklist OS events (sleep/wake, network change, second instance) | — | `N/A — not touched by this task (014 owns sleep/wake and network change); network drop during the probe is T27 (Network)` | N/A |
| T60 | Claims | impl log _Notes_ | each claims-scan line cleared | planned |

### §13 line → rows

| §13 line | rows |
| --- | --- |
| Profile without a pin, fake prints mismatch → argv dummy, no secret flags, empty stdin, reply pin | T25, T34, T01 |
| Each Guard 1 shape refused, nothing spawned (or one spawn) | T06, T33, T28, T29 |
| Trust dialog: Return and Escape cancel; Trust stores and next `Connect` has `--servercert` | T52, T14, T38 |
| Stored pin → no probe and `--servercert` | T40, T12, T01 |
| `CertMismatch` with a stored pin (user connect and 010 give-up) → alert, nothing stored, no `Connect`; only the two-step trust stores | T16–T18, T41, T15 |
| No mismatch line in 20 s (injected time) → `ProbeFailed` | T26, T43 |
| Banner spoofing the mismatch text → ignored | T04, T32 (R1) |
| Settings `Clear` → next connect probes | T44 |
| Core: argv rows and the flow state machine in `ocui-core`; dialogs through platform trait fakes | T01–T04, T10–T22, T41 |
| UI thread: probe and store on workers (debug check); labels present, pin selectable | T51, T52 |

## Threat & Probe Matrix

Tested first (in this order) because a reviewer probes them:

| # | Probe | Expected | Row |
| --- | --- | --- | --- |
| P1 | 10 probes at once from 10 connections (barrier) | 1 `Fingerprint`, 9 `Busy`, 1 spawn | T29 |
| P2 | `Connect` racing a probe; probe racing a `Connect` start | the loser `Busy` / `AlreadyConnected`; 1 spawn | T29, T30, T28 |
| P3 | Probe frame with `secret` / `args` / unknown key / bad protocol / `-s x` | `Malformed`, no spawn | T06, T33 |
| P4 | Return / Escape / Tab+Enter on the trust window; Return on the alert | `Cancel`, nothing stored | T52, T17 |
| P5 | `Trust New Key` without the checkbox; `Trust` sent while in `Details` | nothing | T15, T18 |
| P6 | Spoofed mismatch line after `Connected to HTTPS on` (password run) | not a `CertMismatch` exit | T04, T32 |
| P7 | Profile deleted / server edited / pin changed between dialog and store | `PinRefused`, notice, no `Connect` | T24, T48 |
| P8 | Re-sent `Exited{CertMismatch}` (resubscribe) | one alert | T16, T41 |
| P9 | `Exited{CertMismatch}` then 010 retries | no attempt (`GaveUp`), no `Connect` | T41 |
| P10 | Helper shutdown mid-probe; Agent quit mid-dialog | child reaped, `Shutdown` reply; nothing stored | T31, T47 |
| P11 | Probe reply carrying `PROBE_PIN` or a pin failing 001 | no dialog (`Network` / `Malformed`) | T07, T13, T27 |
| P12 | Planted password near the probe path | not in argv, stdin, frame or logs | T02, T25, T35, T53 |

State matrix (security_sensitive): command × Tunnel phase × peer:

| command \ phase | Idle | Exited | Starting | Running | Stopping | Probing |
| --- | --- | --- | --- | --- | --- | --- |
| `ProbeFingerprint` | runs (T25) | runs (T10) | `AlreadyConnected` (T10) | `AlreadyConnected` (T28) | `AlreadyConnected` (T10) | `Busy` (T29) |
| `Connect` | existing | existing | existing | existing | existing | `Busy` (T30) |
| `Disconnect` / `Status` | existing | existing | existing | existing | existing | `NotConnected` / `Idle` (T30) |
| any, other uid | `PeerRejected` (T33) | ← | ← | ← | ← | ← |

## Siblings

Searches: `grep -rn "server_fingerprint" crates/*/src`, `grep -rn "fn connect\|connect_task\|attempt_task\|Request::Connect" crates/agent/src`, `grep -rn "CertMismatch\|CertUntrusted" crates/*/src`.

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| Settings Save (form carries the read-only fingerprint) | writes `server_fingerprint` | yes: `Pinned` updates form + baseline | T23, T49 |
| Settings `Clear` | writes `None` | yes | T44 |
| 001 `duplicate` | copies the pin to the copy (same server) | unchanged: a copy of the same server keeps its key | Known limit 8 |
| External edit of `profiles.toml` | any pin value | 001's validation on load; a changed pin → mismatch alert | T41 (QA §11) |
| `Job::Pin` (new) | writes `server_fingerprint` | CAS on server and expected pin | T24, T48 |
| User connect (`Controller::connect`) | starts openconnect | routed through `route` | T38, T40 |
| Reconnect `attempt_task` (010) | starts openconnect | no pin → `NoFingerprint`, nothing sent | T50, T22 |
| 012 dialog connect | starts openconnect | not merged | Known limit 7 |
| `Disconnect and Quit` / `Disconnect` | no connect | N/A | — |
| `UiModel.last_error`, Reconnect policy, `TrustModel` (consumers of `Exited{Cert…}`) | react to the same state | all three get every `State`; policy already gives up | T41 |
| Helper `Connect` path (`start.rs`) | the slot | refused while `Probing` | T30 |

## Outbound order

- Probe: the Profile sent is the saved, already 001-validated `Profile`; the frame is encoded before
  the socket opens (an encode error → `Failed`, zero writes). Refusals have named outcomes (T35).
- `Job::Pin`: the stored Profile is re-read from the repo and compared (server, expected pin) before
  the one write; refusals (`Gone`, `Changed`, `Store(e)`) write nothing (T24).
- Continue-connect: built from the store's list after `Pinned` (the saved Profile), through the
  existing `connect_task` (frame before socket).
- No job waits or requeues. The Helper probe deadline is armed at spawn; the Agent's 35 s covers it.

## Known limits

1. First-use trust is the user's judgment (TOFU); the dialog can't prove the key is the real one.
2. The probe costs one extra TLS handshake per Profile, only until a pin is stored.
3. The probe relies on openconnect 9.x printing the presented pin on a `--servercert` mismatch
   (007's table); 016 checks it against ocserv.
4. Guard 3 relies on openconnect 9.21 printing `Connected to HTTPS on <host> with ciphersuite …`
   on stderr in a `--printcookie` run (task 008's finding: all progress on stderr); unverified
   against a real gateway — 016.
5. Cookie runs: the TLS-passed line goes to stdout and cert lines to stderr (two pipes, no order),
   so the latch does not cover them; openconnect prints no server text on stderr in a cookie run
   (unverified — 016).
6. A server key change inside one openconnect run after its TLS check (openconnect's own
   reconnect) is not reported as `CertMismatch` (the latch); the run ends `Exited`, 010 retries,
   and the fresh run's mismatch shows the alert.
7. 012's dialog connect is not merged; 012 must route through `Controller::connect` / `route`
   before reading a password.
8. `Duplicate` copies the pin (same server URL); editing the copy's server keeps the old pin until
   the user clears it (the next connect then shows the mismatch alert, never a silent accept).
9. A mismatch alert is shown once per `(Profile, exit time)` per Agent run; after an Agent restart
   the same `Exited` (first state) alerts again.
10. While the trust window or the alert flow is open, Profile items are frozen (one flow at a
    time); a second trust request in that time is dropped (logged) and the user connects again.

## Doc fixes

Searches: `grep -rn "Ping\`, \`Connect\`" docs README.md crates/*/src`, `grep -rn "AlreadyConnected\`, \`NotConnected\`" docs`, `grep -rn "closed list, \[\`KNOWN_REQUESTS\`\]" crates`, `grep -rn "AuthInput" crates/core/src/openconnect`, `grep -rn "Only \`Running\` takes them" crates/core/src`, `grep -rn "before the TLS" docs/03-backlog/tasks/p01-mvp/013-*.md`.

| id | file:line | old | new |
| --- | --- | --- | --- |
| D1 | `docs/03-backlog/tasks/p01-mvp/013-server-fingerprint-pinning-on-first-connect-with-a-loud-mismatch-warning.md` §8b Guard 3 | `007 only accepts it in the probe context where openconnect itself prints it; tested with a banner line arriving before the TLS-check line.` | `007's parser accepts the cert lines on a stream only until openconnect's TLS-passed line (\`Connected to HTTPS on …\`) appears on it; tested with a banner line arriving after the TLS-passed line.` |
| D2 | same file §13 | `Given a banner line spoofing the mismatch text before the TLS check, then it is ignored.` | `Given a banner line spoofing the mismatch text after the TLS-passed line, then it is ignored.` |
| D3 | same file §4c | `details sheet with \`Trust New Key\` disabled until the second confirmation.` | `details window (egui) with \`Trust New Key\` disabled until the checkbox \`Replace the pinned key for <name>\` (the second confirmation) is ticked; Return and Escape choose \`Cancel\`.` |
| D4 | same file §8b Guard 1 | `ten concurrent probes (one runs, others \`Busy\`).` | `ten concurrent probes (one runs, others \`Busy\`); a \`Connect\` during a probe → \`Busy\`.` |
| D5 | same file §8 Known limits (append) | — | the plan's Known limits 4–10 |
| D6 | same file §9b | `007's \`CertMismatch\`/\`CertUntrusted\` signals are consumed; its table unchanged.` | `007's \`CertMismatch\`/\`CertUntrusted\` signals are consumed; its table unchanged; its parser gains the TLS latch (Guard 3). 010's Reconnect policy gains \`GiveUpReason::NoFingerprint\`.` |
| D7 | `docs/01-technical-specs/07-coding-standards/app.md:109` | `(\`AlreadyConnected\`, \`NotConnected\`, \`OpenconnectUnavailable\`, \`SpawnFailed\`)` | `(\`AlreadyConnected\`, \`NotConnected\`, \`OpenconnectUnavailable\`, \`SpawnFailed\`, \`Busy\`)` and, after the teardown sentence: `\`ProbeFingerprint\` (task 013) runs openconnect with no secret flag, the never-matching \`--servercert\` and an empty stdin, holds the Tunnel slot until it ends (20 s deadline), then SIGKILLs its child.` |
| D8 | `README.md:4` | `answers \`Ping\`, \`Connect\`, \`Disconnect\`, \`Status\` and \`Subscribe\`` | `answers \`Ping\`, \`Connect\`, \`Disconnect\`, \`Status\`, \`Subscribe\` and \`ProbeFingerprint\`` |
| D9 | `crates/core/src/ipc/mod.rs:6-7` | `the commands after it are \`Ping\`, \`Connect\`, \`Disconnect\`, \`Status\` and \`Subscribe\` (closed list, [\`KNOWN_REQUESTS\`])` | `… \`Status\`, \`Subscribe\` and \`ProbeFingerprint\` (closed list, …)` |
| D10 | `crates/helper/src/lib.rs:3-6` | `(\`Hello\`, then \`Ping\`, \`Connect\`, \`Disconnect\`, \`Status\`, \`Subscribe\`) … and for \`Connect\` with the argv of …` | adds `ProbeFingerprint`, and `for \`Connect\` and \`ProbeFingerprint\` with the argv of …` |
| D11 | `crates/core/src/openconnect/args.rs:1-16` | the token list's stdin alternatives `--passwd-on-stdin --printcookie \| --cookie-on-stdin`; `[--servercert=<pin-sha256:…>]` | adds `\| (none, AuthInput::None)` and `--servercert=<Profile pin>, or PROBE_PIN with AuthInput::None` |
| D12 | `crates/core/src/openconnect/parser.rs:1-38` | module docs (no latch) | adds the TLS-latch paragraph (Guard 3) |
| D13 | `crates/core/src/tunnel.rs:1-22` | `Phases: \`Idle\` → \`Starting\` …`; `Only \`Running\` takes them` | adds `Probing` (wire `Idle`) and its rows; signals in `Probing` are ignored |
| D14 | `crates/core/src/ipc/session.rs:51-56` | `\`Ready\` + \`Connect\` / \`Disconnect\` / \`Status\` → [\`Step::Tunnel\`]` | adds `/ \`ProbeFingerprint\`` |
| D15 | `crates/agent/src/runtime/reconnect.rs:28-45` and `crates/core/src/reconnect/mod.rs` `start`/table | outcome table | adds `NoFingerprint` row (no Keychain read, no socket) and `GaveUp(NoFingerprint)` |
| D16 | `crates/core/src/ui_model/mod.rs:27-30` | `Profile items: all disabled while \`Starting\`, \`Down\`, a click is pending, or a Quit waits;` | `… a click is pending, a Quit waits, or the trust flow is open (task 013);` |
| D17 | `crates/agent/src/runtime/settings_worker.rs:1-26` | job list | adds `Pin` (CAS, no retry list) |
| D18 | `crates/agent/src/ui/controller.rs:1-17`, `crates/agent/src/ui/tray.rs:1-12` | module docs | add the trust flow and the trust window |
| D19 | `docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md:24` | `(e.g. \`Ping\`, …)` | none — "e.g." list, still true |

## Step-by-Step Instructions

Test first in each step (red → green), then the code.

1. **core args** (`crates/core/src/openconnect/args.rs`): T01–T03 red; add `AuthInput::None`,
   `PROBE_PIN`, `ALL` of 3, `build` arm; `parser.rs` `OutputMode::of` arm; D11.
2. **core parser latch** (`parser.rs`): T04 red; `TLS_PASSED`, `tls_passed`, check first in
   `stderr_shape` path; D12.
3. **core ipc** (`ipc/message.rs`, `ipc/tunnel.rs`, `ipc/session.rs`, `ipc/mod.rs`): T06–T09
   red; `ProbeBody`, `Kind`, `KNOWN_REQUESTS`, `Reply` variants, `ProbeFailure`,
   `TunnelError::Busy`, `TunnelCommand::Probe`, session rows; extend the existing reply/request
   proptest strategies; D9, D14.
4. **core tunnel machine** (`tunnel.rs`): T10–T11 red; `Phase::Probing`, inputs, effects,
   `PROBE_DEADLINE`; D13.
5. **core profile host** (`profile/server_url.rs`): `host()` with a table test (port, path, IPv6).
6. **core trust_model** (`trust_model/mod.rs`, `view.rs`, `tests.rs`; `lib.rs` export): T12–T20.
7. **core ui_model / settings_model / reconnect**: T21–T23, T22; D15, D16.
8. **helper probe** (`tunnel/probe.rs`, `tunnel/mod.rs`, `server/connection.rs`, `lib.rs`):
   T25–T32 red (tunnel tests with `FakeDir`, `TunnelConfig::with_probe_deadline`); then T33
   (`tests/hostile.rs`), T34 (`tests/tunnel_e2e.rs`); D10.
9. **agent runtime** (`runtime/probe.rs`, `helper_client.rs` `command_frame_within`,
   `connect.rs` `ResultKind::Probe`, `mod.rs` `UiMsg::ProbeDone`/`UiMsg::Trust`,
   `settings_worker.rs` `Job::Pin`, `reconnect.rs` `NoFingerprint`): T35–T37, T24, T50; D17.
10. **agent controller + Desktop** (`ui/controller.rs`, `tests/support/*` fake desktop gains
    `mismatch_alert` script + call log): T38–T49, T53; D18.
11. **agent UI** (`ui/trust_view.rs`, `ui/tray.rs` trust window, `platform/macos.rs`
    `mismatch_alert`): T52; T51 rows in `tests/off_main_thread.rs`.
12. **docs**: D7, D8 (task-doc rows D1–D6 are for the orchestrator).
13. Final runs per `run: quick`: lint + format + types on touched files and the tests of the
    changed files through `make x CMD=…`, `make security`, then `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | _Guards_ table: G1–G3 + command-set row each with threat line, allow-list, default branch and test; refusals named (`Malformed`, `AlreadyConnected`, `Busy`, `NotConnected`, no effect) |
| 2 Kinds | pass | closed lists: `AuthInput` (3), `ProbeFailure` (3, R4), `ProbeEnd` (4), Agent probe outcome table with `_` → `Failed`, `TrustState` (4), `TrustMsg` (5), `MismatchChoice` (2), `PinRefusal` (3), R5 exit table incl. `CertUntrusted` with a pin and `P = S` (task doc names both cert kinds; searched `grep -rn "CertUntrusted\|CertMismatch" crates/*/src` — consumers: tunnel, ui_model text, reconnect, parser, ipc) |
| 3 Locks | N/A — no locks added | the one-slot rule is the Helper actor's single `Machine` (existing single-owner); the store's one writer is the `settings-worker` thread (existing writers: Settings Save/Delete/Duplicate/Forget, now `Pin`) |
| 4 Tests | pass | every AC (1–8), §8 rows (both lines, key change, two Profiles, 012 → N/A), §8b G1–G3 shapes, §9b rows (005 T01, 006 T10/T33, 007 T04/T32, 009/012 T38/T55, 001 T24), §13 lines (mapping table), checklist lines T56–T60 |
| 5 Known limits | pass | 10 limits; unverified constants (openconnect strings 3–5), uncovered sibling (012, duplicate), uncovered shape (cookie-run spoof, in-run key change); D5 copies them to §8 |
| 6 Siblings | pass | searches listed under _Siblings_: `server_fingerprint` writers (Settings Save, Clear, duplicate, external edit, `Job::Pin`), connect paths (`Controller::connect`, `attempt_task`, 012), `Exited{Cert…}` consumers; uncovered ones are Known limits 7, 8 |
| 7 Doc fixes | pass | searches listed under _Doc fixes_; hits: app.md:109, README.md:4, ipc/mod.rs:6, helper lib.rs:3, args.rs docs, parser.rs docs, tunnel.rs docs, session.rs docs, reconnect docs, ui_model docs, settings_worker docs, controller/tray docs, task doc §4c/§8/§8b/§9b/§13; tech spec §3 "e.g." stays true (D19) |
| 8 Outbound order | pass | _Outbound order_: frame encoded before socket; `Job::Pin` re-reads and compares before its one write; no job waits |
| 9 Stale text | pass | no open decision (rulings R1–R7 are taken, listed for confirmation); round 1; Rust idioms only; no contract commit (no API contract in this project) |
