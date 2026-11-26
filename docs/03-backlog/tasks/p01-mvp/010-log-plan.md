# 010 — development plan

Task: [Desktop] Reconnect policy with backoff, Session cookie first and give-up · branch
`task/010-reconnect-policy-with-backoff-session-cookie-first-and-give-up` · run: quick · not
security_sensitive, not data_loss · plan review requested. Round-1 plan review fixes (F1, F2, F3, F5; F4, F6, F7 applied by the
orchestrator in 06e37ef) are folded in below.

## Rulings (open points the task doc leaves; plan review rules them)

The _Built_ column is what the build does unless the plan review rules otherwise.

| # | Question | Built | Rows |
| --- | --- | --- | --- |
| R1 | Where the policy runs (§4c Threads) | As §4c says: a pure `ocui_core::reconnect::Policy` value owned by one tokio task, the **Reconnect policy driver** (`agent::runtime::reconnect`, the `runtime/` slot `architecture.md` names). Its delays are async timers (`Clock::sleep_until`); its view reaches the main thread as `UiMsg::Reconnect` through the `UiSink` (the event-loop proxy). The main thread only sends it `DriverMsg`s over an unbounded tokio channel (never awaits it). | T20, T29 |
| R2 | Attempt numbering and the count in the give-up text | `attempt` shown = failed attempts so far + 1. A `CookieRejected` attempt is not counted: the immediate password attempt keeps the same number. `gave up after <n> attempts` = counted attempts that ended (failures, plus 1 when a give-at-once reason ended an attempt); `1 attempt` singular. A give-at-once reason in the drop itself gives `n = 0`. | T1, T3, T4, T13 |
| R3 | Give-up reason texts (closed table) | `TooManyFailures` → `reconnect failed`; `BudgetExceeded` → `reconnect timed out`; `AuthFailed` → `authentication failed`; `CertUntrusted` → `server certificate not trusted`; `CertMismatch` → `server fingerprint mismatch` (the last three through 009's `reason_text`); `NoPassword` → `no saved password`; `KeychainLocked` → `Keychain locked`; `KeychainDenied` → `Keychain access denied`. Status: `Error: <text> — gave up after <n> attempts`, icon `Error`. | T13 |
| R4 | Which attempt failures count, which give up at once | Closed table under _Policy transition table_: give up at once on `AuthFailed`, `CertUntrusted`, `CertMismatch` (from the stream), `NoPassword`, `KeychainLocked`, `KeychainDenied` (from the attempt); every other attempt end counts as one failure: `Exited{code_or_signal}`, `CookieRejected` on a password attempt, Helper unreachable / closed / timed out / bad reply, `Refused{OpenconnectUnavailable}`, `Refused{SpawnFailed}`, Keychain `Other`/`InvalidInput`/`InvalidCookie`, a panicked attempt task, and `Idle` after the Helper accepted the attempt. | T4, T10, T25 |
| R5 | Jitter source and resolution | `Factor` in permille, 800..=1200 by construction (`Factor::new` refuses other values; `Factor::from_random(u32)` = `800 + r·401 / 2³²`, so `0` → 800 and `u32::MAX` → 1200). Delay = base seconds × permille, in ms (exact integers). The app's `RandomSource` is `StdRandom`: std `RandomState` (per-process random keys) hashing a counter; no new crate. Uniform over the 401 permille steps (Known limit 4). | T1, T2, T26 |
| R6 | Budget wake-up | The budget is checked on wall time only (`wall.saturating_sub(dropped_at) ≥ 600`; every `wall − x` in this plan is a `saturating_sub`, so an `at` in the future or a wall clock set back gives age 0, never an underflow). The driver's timer is `deadline()` = `min(until, budget_hint)`, `budget_hint` = monotonic `now + (600 − age)` set when a wait starts; at the hint, wall time decides (a wall clock set back re-arms the hint from the wall remainder). A long sleep ends the budget at the first timer after wake (≤ 60 s × 1.2 later; 014 refines). | T5, T9 |
| R7 (changed by F1) | Which `Exited` starts the policy (live and on Agent start) | F1 option (a): `TunnelState::Exited` gains `was_connected: bool`, set by the Helper machine: `true` only for `Running{link: Some(_)}` → `Exited` (openconnect had printed its address), `false` for `Running{link: None}` → `Exited` (it ended before connecting, e.g. a wrong password) and `Starting{failed}` → `Exited`. Both trigger rows require `was_connected`, a known Profile and `wall.saturating_sub(at) < 600`. Closed list, first state on Agent start (age < 600, known Profile) → outcome: (1) `was_connected: true`, `Exited{code_or_signal}` → `Waiting` attempt 1, cookie first; (2) `true`, `CookieRejected` → an immediate password attempt; (3) `true`, `AuthFailed` / `CertUntrusted` / `CertMismatch` → `GaveUp(reason, 0)`; (4) `was_connected: false`, any of the five reasons (a user connect that never reached `Connected`) → no policy, 009's `Error: <reason>` only; (5) age ≥ 600 (any kind) → no policy, error only; (6) unknown Profile (any kind) → no policy, error only; (7) `true` after a user Disconnect or `Disconnect and Quit` that raced the drop, then an Agent restart → resumes (the Helper can't tell; Known limit 9). The live trigger (not the first state) uses the same list; there `user_stopped` (set by the user's Disconnect / Quit in this Agent run) also blocks it, so kind 7 can't happen live. | T8, T9, T19 |
| R8 | `Cancel reconnect` item and the other items while the policy runs | The reconnecting Profile's item reads `Cancel reconnect <name>`, unchecked, enabled unless a Quit waits or a click is pending; click → `CancelReconnect` (no Connect, no Disconnect, nothing deleted). While `Waiting` the other Profile items follow 009's rule (a Connect of another Profile cancels the policy); while `Attempting` they are disabled. | T13, T17 |
| R9 | Status precedence | Rows in order: `Starting`; reconnect `Waiting` / `Attempting` (even while the link is `Down`); `Down`; 009's rows; reconnect `GaveUp` sits after a notice and before 009's `Error: <reason>` row. | T13 |
| R10 | What an attempt does with the cookie | `Auth::CookieFirst` → `next_auth` (008) in `spawn_blocking`: `Cookie(c)` → `Secret::Cookie(c)`, else the password through `CredentialStore::get`. `Auth::Password` (only right after a `CookieRejected`) reads the password and never calls `get_cookie`, so the keeper's async delete of the rejected cookie can't race it. An attempt doesn't send the keeper's `UserConnect` (no user action; see _Siblings_ for why the keeper still stores the cookie a policy-made connect prints). | T3b, T16 |

## Architecture & Design

### Modules and types

**OS-neutral core — `crates/core/src/reconnect/`** (new; `pub mod reconnect;` in `lib.rs`; no OS
crate, no runtime, no clock: every step takes `now: Instant`, `wall: u64` and a
`&mut dyn RandomSource`).

- `mod.rs` — constants `DELAYS_SECS: [u64; 6] = [2, 4, 8, 16, 32, 60]` (index `min(failures, 5)`),
  `MAX_FAILURES: u32 = 8`, `BUDGET_SECS: u64 = 600`.
- `Factor(u16)` (permille): `new(u16) -> Option<Self>` (800..=1200 only), `from_random(u32)`,
  `permille()`, `apply(base_secs) -> Duration`.
- `trait RandomSource: Send { fn factor(&mut self) -> Factor; }`.
- `enum Auth { CookieFirst, Password }`.
- `struct AttemptId(u64)` — only `Policy` makes one (each one more than the last).
- `enum GiveUpReason` (closed): `TooManyFailures`, `BudgetExceeded`, `AuthFailed`,
  `CertUntrusted`, `CertMismatch`, `NoPassword`, `KeychainLocked`, `KeychainDenied`; `kind()`
  for logs, `text()` (R3).
- `enum AttemptOutcome` (closed): `Sent`, `AlreadyConnected`, `NoPassword`, `KeychainLocked`,
  `KeychainDenied`, `Failed(FailKind)`; `FailKind` (closed): `Unreachable`, `KeychainError`,
  `OpenconnectUnavailable`, `SpawnFailed`, `TaskEnded`.
- `enum State` (closed, the task's four): `Idle`, `Waiting { profile_id, attempt, until }`,
  `Attempting { profile_id, attempt, auth, id, sent }`, `GaveUp { reason, attempts }`.
- `enum Input<'a>` (closed): `State { state: &'a TunnelState, known: bool, first: bool }`,
  `UserConnect`, `UserDisconnect`, `Quit`, `Cancel`, `Tick`, `Outcome { id, outcome }`.
- `enum Effect` (closed): `Attempt { id, profile_id, auth }`, `CancelAttempt(AttemptId)`.
- `enum ReconnectView` (what the menu needs): `Waiting { profile_id, attempt, until }`,
  `Attempting { profile_id, attempt }`, `GaveUp { reason, attempts }`.
- `struct Policy { state, failures, dropped_at: u64, budget_hint: Option<Instant>, last:
  Option<TunnelState>, user_stopped: bool, next_id: u64 }`;
  `step(&mut self, Input, now, wall, &mut dyn RandomSource) -> Vec<Effect>`, `state()`,
  `view() -> Option<ReconnectView>`, `deadline() -> Option<Instant>` (`Waiting` only:
  `min(until, budget_hint)`).
- Logging: each change of `State` logs one `tracing::info!(event = "reconnect_transition", from,
  to, attempt, reason)` — `from`/`to` are state kinds, `reason` a `Why` kind (closed: `drop`,
  `resume`, `timer`, `budget`, `connected`, `already_connected`, `cookie_rejected`, `failed`,
  `give_up`, `user_connect`, `user_disconnect`, `quit`, `cancel`, `other_tunnel`). No Profile id,
  name, username, server or secret field.
- `tests.rs` — the core tests (T1–T11, T27).

**Policy transition table** (closed; the module docs carry it; every pair not listed changes
nothing and returns no effect). Before the table: a `State` input equal to the last one received
(`last`) is a re-sent state and is ignored in every state; every `State` input then sets `last`.
`user_stopped` is set by `UserDisconnect` / `Quit` and cleared by `UserConnect` and by a
`Connecting` state.

| state | input | next | effects |
| --- | --- | --- | --- |
| `Idle`, `GaveUp` | not `first`, `Exited{p, r, at, was_connected: true}`, `known`, not `user_stopped`, `wall.saturating_sub(at) < 600` | `start(r)` (why `drop`), `dropped_at = min(at, wall)` | per `start` |
| `Idle`, `GaveUp` | `first`, `Exited{p, r, at, was_connected: true}`, `known`, `wall.saturating_sub(at) < 600` | `start(r)` (why `resume`), `dropped_at = min(at, wall)` | per `start` |
| `GaveUp` | `Connecting`, `Connected`, `UserConnect`, `UserDisconnect`, `Quit` | `Idle` | — |
| `Waiting{p, n, until}` | `Tick`, `wall − dropped_at ≥ 600` | `GaveUp(BudgetExceeded, n − 1)` | — |
| `Waiting{p, n, until}` | `Tick`, `now ≥ until` | `Attempting{p, n, CookieFirst, new id}` | `Attempt` |
| `Waiting` | `Connecting{*}`, `Connected{*}`, `Disconnecting` | `Idle` (`connected` / `other_tunnel`) | — |
| `Waiting` | `UserConnect`, `UserDisconnect`, `Quit`, `Cancel` | `Idle` | — |
| `Attempting{.., id}` | `Outcome{id, Sent}` | same, `sent = true` | — |
| `Attempting{.., id}` | `Outcome{id, AlreadyConnected}` | `Idle` | — |
| `Attempting{p, n, .., id}` | `Outcome{id, NoPassword / KeychainLocked / KeychainDenied}` | `GaveUp(that, n)` | — |
| `Attempting{.., id}` | `Outcome{id, Failed(_)}` | `fail` | per `fail` |
| `Attempting{p, ..}` | `Connected{*}` | `Idle` (`connected`) | — |
| `Attempting{p, ..}` | `Connecting{q ≠ p}`, `Disconnecting`, `Exited{q ≠ p}` | `Idle` (`other_tunnel`) | — |
| `Attempting{.., sent: true}` | `Idle` | `fail` | per `fail` |
| `Attempting{p, n, auth, ..}` | `Exited{p, r}` (one arm; inner exhaustive `match r`, no `_`) | `r` = `CookieRejected` with `CookieFirst` → `Attempting{p, n, Password, new id}`; `CookieRejected` with `Password` → `fail`; `AuthFailed` / `CertUntrusted` / `CertMismatch` → `GaveUp(r, n)`; `Exited{..}` → `fail` | `Attempt` (first case); per `fail` |
| `Attempting{.., id}` | `UserConnect`, `UserDisconnect`, `Quit`, `Cancel` | `Idle` | `CancelAttempt(id)` |

`start(r)`: `Exited{..}` → `Waiting{p, 1, now + Factor·2 s}`; `CookieRejected` →
`Attempting{p, 1, Password, new id}` + `Attempt`; `AuthFailed`/`CertUntrusted`/`CertMismatch` →
`GaveUp(r, 0)`. `failures = 0`; `budget_hint = now + (600 − age)`, `age = wall.saturating_sub(at)`.
`fail`: `failures += 1`; `failures ≥ 8` → `GaveUp(TooManyFailures, failures)`; else
`wall.saturating_sub(dropped_at) ≥ 600` → `GaveUp(BudgetExceeded, failures)`; else
`Waiting{p, failures + 1, now + Factor·DELAYS[min(failures, 5)]}`.
`Waiting` + `Tick` with `budget_hint ≤ now < until` and the wall budget not spent → stays, with
`budget_hint = now + (600 − age)` (R6). The `match` over `(state, input)` has no wildcard arm
except the final `(s, _) => (s, no effects)` documented as "every other pair"; every arm that
reads an `ExitReason` or an `AttemptOutcome` binds the whole value in one arm and classifies it
with an inner `match` without a `_` arm (G2), so the final arm can't swallow a new variant.

**Wire — `crates/core/src/ipc/tunnel.rs`**: `TunnelState::Exited` gains `at: u64` (Unix seconds,
when the Helper reaped the child) and `was_connected: bool` (R7); `Debug` prints both. Field order
`profile_id, reason, at, was_connected`; both required (`deny_unknown_fields`, no `default`). IPC v2 is unreleased: no version bump.
**Helper machine — `crates/core/src/tunnel.rs`**: `Input::ChildExited(ExitKind)` becomes
`Input::ChildExited { kind: ExitKind, at: u64 }`; `Phase::Exited` carries `at` and
`was_connected`; both `→ Exited` transitions copy `at`; `Running{link}` sets `was_connected =
link.is_some()`, `Starting{failed}` sets `false`. **Helper actor —
`crates/helper/src/tunnel/mod.rs`**: `finish_exit` feeds `at: now_unix_secs()`.

**View model — `crates/core/src/ui_model/`**: `UiModel` gains `reconnect: Option<ReconnectView>`
and `on_reconnect(Option<ReconnectView>)`; the status table gains R9's rows; `view()` applies R8;
`on_click` on the reconnecting Profile's item returns the new `Effect::CancelReconnect`;
`next_deadline` adds, while `Waiting`, the next whole-second step of `until − now` and `until`
itself. Text: `Reconnecting to <name> (attempt <n>) in <s> s…` with `s` = remaining time rounded
up to whole seconds; `Reconnecting to <name> (attempt <n>)…`. `IconKind::Reconnecting` while
`Waiting`/`Attempting`.

**Agent — `crates/agent/src/runtime/reconnect.rs`** (new):

- `trait Clock: Send + Sync + 'static { fn now(&self) -> Instant; fn wall(&self) -> u64; fn
  sleep_until(&self, at: Instant) -> impl Future<Output = ()> + Send; }`; `SystemClock`
  (`tokio::time::sleep_until`, `SystemTime`).
- `StdRandom` (`RandomSource`, R5).
- `enum DriverMsg` (closed): `State { state, first }`, `UserConnect`, `UserDisconnect`, `Quit`,
  `Cancel`, `Outcome { id, outcome }` (the last from attempt tasks only).
- `async fn reconnect_driver(deps: DriverDeps, rx, tx)`: `loop { select! { msg = rx.recv() =>
  step(input), () = clock.sleep_until(d), if let Some(d) = policy.deadline() => step(Tick) } }`;
  after each step it runs the effects (`Attempt` → spawn `attempt_task` with a fresh
  `Arc<AtomicBool>` cancel flag kept in a one-slot map; `CancelAttempt(id)` → set that flag) and,
  when `view()` changed, sends `UiMsg::Reconnect(view)`. `known` = the id is in its Profiles.
  Ends when `rx` closes or the runtime shuts down.
- `async fn attempt_task(...)`: reads the secret (R10) in `spawn_blocking`; maps a password read
  error (`NotFound` → `NoPassword`, `Locked` → `KeychainLocked`, `AccessDenied` →
  `KeychainDenied`, others and a failed blocking task → `Failed(KeychainError)`); builds and
  encodes the whole `Connect { profile, secret }` frame; checks the cancel flag (set → no socket
  opened, no outcome counted: the policy already left `Attempting`); `command_frame`; maps the
  reply (`Connecting` → `Sent`; `Refused{AlreadyConnected}` → `AlreadyConnected`;
  `Refused{OpenconnectUnavailable}` / `Refused{SpawnFailed}` → `Failed(that)`; every other reply
  or `ClientError` → `Failed(Unreachable)`). Its outcome goes through an `AttemptResult` drop
  guard (like 009's `ClickResult`): unsent on drop → `Failed(TaskEnded)`. Logs:
  `reconnect_attempt_auth {attempt, auth: cookie|password}`, `reconnect_attempt_outcome {attempt,
  outcome kind}`.

**Agent — controller (`crates/agent/src/ui/controller.rs`)**: `ControllerDeps` becomes
`ControllerDeps<C: Clock>` and gains `clock: C` and `random: Box<dyn RandomSource>`; `new`
spawns the driver. `handle`: `UiMsg::State` → `DriverMsg::State { first }` (first =
no state handled yet since start) before `model.on_state`; `UiMsg::Reconnect(v)` →
`model.on_reconnect(v)`; effects `Connect` → also `DriverMsg::UserConnect`, `Disconnect` → also
`DriverMsg::UserDisconnect`, `CancelReconnect` → `DriverMsg::Cancel`; entering the Quit wait or
`Exit` → `DriverMsg::Quit`. `UiMsg` gains `Reconnect(Option<ReconnectView>)`. `tray.rs` passes
`SystemClock` and `StdRandom`.

### Threads

| piece | thread |
| --- | --- |
| `Policy`, `reconnect_driver`, its timer | tokio runtime worker (one task) |
| `attempt_task` socket I/O | tokio worker; Keychain reads in `spawn_blocking` |
| `UiModel`, controller, `DriverMsg` sends | main thread (unbounded `send`, never awaits) |
| cookie keeper | its own thread (unchanged) |

### IPC messages used

`Connect { profile, secret: Password | Cookie }` (008/009, unchanged), the `Subscribe` stream's
`StateChanged` (now with `Exited.at`). No new command.

## Guards

Not security guards (no new boundary); the rule-5 shape still applies to each closed rule.

| guard | mechanism | invariant | threat line | allow-list (passes) | default branch / test |
| --- | --- | --- | --- | --- | --- |
| G1 trigger | by construction: the `(Idle/GaveUp, State)` rows above; final arm no-op | the policy starts only on the two trigger rows | protects against reconnecting after a user Disconnect / Quit in this Agent run, a never-connected user connect (`was_connected: false`), an unknown Profile, an old drop (age ≥ 600), a re-sent state; not against the Disconnect race across an Agent restart (Known limit 9) or a Helper that reports a wrong `was_connected` (out of scope) | `Exited{was_connected: true}` of a known id, age < 600, without `user_stopped` (live) / as the first state (resume): R7 kinds 1–3 | every other state sequence → `Idle`, no effect: T8 table + a state built in the test that no row names (`Disconnecting` → `Exited`) |
| G2 give-up classes | exhaustive `match` over `ExitReason` and `AttemptOutcome`, no `_` arm (adding a variant fails to compile): `Attempting + Exited{p, r}` and `Attempting + Outcome{id, o}` are each one outer arm with an inner `match r` / `match o` | R4's table | a new reason silently retrying or silently giving up | R4 lists | compile-time; T4/T10 rows per variant |
| G3 stale outcome | `AttemptId` equality; `Outcome` handled only in `Attempting` with the same id | an old attempt's outcome never moves a newer state | a late reply counting twice or reviving a cancelled run | `Outcome{id}` with the current id | other id / other state → ignored: T10 (id from an earlier attempt, and an id the test makes by running a second policy) |
| G4 cancelled attempt | `Arc<AtomicBool>` checked after the frame is built, before the socket opens | after `CancelAttempt`, the attempt opens no socket unless it already had | a Connect sent after Cancel / user Connect | flag unset | flag set → return, zero frames: T17b (gated Keychain, real overlap) |

## Test Table

`T` = new test; paths under `crates/`. Time is injected in every test (no sleep).

Status: round 1 build, `pass` at d06e592 (filtered quick runs; see `010-log-imp-r1.md` _Commands run_). T13b: the reconnect rows live in their own test file (`core/src/ui_model/reconnect_tests.rs`); 009's table tests are unchanged and pass.

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| AC1, §13-1, FR-RECON-002/004 | T1 `core/src/reconnect/tests.rs` `delays_with_fixed_factor_then_eighth_failure_gives_up` | factor 1000: drop at t0 → `Waiting{1, t0+2000ms}`; `Tick` at until−1 ms → no effect; at until → `[Attempt{CookieFirst}]`; each `Outcome Failed(Unreachable)` → waits exactly 2,4,8,16,32,60,60,60 s (table); the 8th failure → `GaveUp(TooManyFailures, 8)`, no `Attempt` | pass |
| §13-2, §8 jitter | T2 `factor_bounds_and_delays_at_bounds` | `Factor::new(799/1201)` → `None`, `new(800/1200)` → `Some`; `from_random(0)` = 800, `from_random(u32::MAX)` = 1200; with 800 / 1200 the 8 delays are 1.6…48 s / 2.4…72 s exactly; proptest: every `from_random(r)` in 800..=1200 | pass |
| AC2, §13-3 (core) | T3 `cookie_rejected_retries_password_now_without_counting` | attempt 1 is `CookieFirst`; `Exited{p, CookieRejected}` → same step `[Attempt{Password}]`, state `Attempting{attempt: 1}`, `failures` 0, no `Waiting`; then a network failure → `Waiting{2, +4 s}` (not 2 s); `CookieRejected` on the password attempt counts as a failure | pass |
| AC2, §13-3 (agent) | T3b `agent/src/runtime/reconnect.rs` `attempt_secret_follows_next_auth` | memory store with a cookie → the frame decodes to `Secret::Cookie(c)`; without → `Secret::Password`; `Auth::Password` with a cookie stored → `Password` and `get_cookie` not called (counting store) | pass |
| AC4, §13-4 | T4 `give_at_once_reasons_end_without_connect` | table: `AuthFailed`, `CertUntrusted`, `CertMismatch` (as drop reason → `attempts 0`; on attempt 3 → `attempts 3`) and outcomes `NoPassword`, `KeychainLocked`, `KeychainDenied` → `GaveUp(that)`, effects `[]`; 20 later `Tick`s at +1 h → still no effect | pass |
| AC3, §13-5, §8 budget | T5 `budget_ends_wait_without_last_attempt` | drop at wall W; at wall W+599 `Tick` (before until) → still `Waiting`; `Tick` at W+600 → `GaveUp(BudgetExceeded, n−1)`, no `Attempt`; `deadline()` = `min(until, hint)`; a failure reported at W+600 → `GaveUp(BudgetExceeded)` not `Waiting`; wall set back 1 h at the hint → stays `Waiting`, attempts at monotonic `until`; wall set back to before `dropped_at` (age saturates to 0) → no underflow, stays `Waiting`; a drop whose `at` is 30 s in the future → `dropped_at = wall`, budget counts from `wall` | pass |
| §8 clock jumps | T6 `delays_use_monotonic_time_budget_uses_wall` | wall +3600 between `Tick`s with `now` < until → `GaveUp(BudgetExceeded)` (long sleep); wall −3600 → no early or late attempt (attempt exactly at monotonic until) | pass |
| AC5, §13-6 | T7 `connected_resets_to_idle` | `Connected{p}` and `Connected{q}` in `Waiting` and `Attempting` → `Idle`, `failures` reset (next drop starts at 2 s again) | pass |
| AC6, §13-7 (core) | T8a `user_actions_stop_policy` | each of `UserConnect`, `UserDisconnect`, `Quit`, `Cancel` × {`Waiting`, `Attempting`} → `Idle`; `Attempting` adds `[CancelAttempt(id)]`; later `Tick`s and the old `Outcome` → no effect | pass |
| AC7, §13-8 (core), G1 | T8 `no_trigger_table` | live (not first) `Exited`: after `UserDisconnect` (race order, `was_connected: true`), after `Quit`, `was_connected: false` × each of the 5 reasons (never connected), unknown id, re-sent equal `Exited`, age 600 / 900, `Disconnecting→Exited` (test-built sequence) → `Idle`, `[]`; control: `Connected→Exited{true}` known → `Waiting` | pass |
| AC8, §13-9 (core), R7 kinds 1–6 | T9 `resume_on_first_state` (one row per R7 kind) | `first` `Exited{was_connected: true}` known at wall−300: kind 1 `Exited{code}` → `Waiting{1}` cookie first; kind 2 `CookieRejected` → `[Attempt{Password}]`; kind 3 `AuthFailed`, `CertUntrusted`, `CertMismatch` → `GaveUp(that, 0)`, `[]`; kind 4 `was_connected: false` × 5 reasons → `Idle`, `[]`; kind 5 age 600 / 900 → `Idle` (599 → resumes); kind 6 unknown → `Idle`; `at` 30 s in the future → resumes with `dropped_at = wall`; wall set back below `at` → age 0, resumes; `first = false` without a trigger → `Idle` | pass |
| R7 kind 7 | — | N/A — Known limit 9 (the Helper's `Exited` carries no record of a raced user Disconnect; resume can't tell) | N/A — limit 9 |
| §8 AlreadyConnected, unreachable, G3 | T10 `attempt_outcome_table` | `AlreadyConnected` → `Idle`; each `Failed(kind)` → failures +1, `Waiting{n+1}`; `Sent` → stays, `sent` true; then `Idle` state → fail; `Idle` before `Sent` → stays; outcome with an earlier id → ignored; `Connecting{q}` during `Attempting{p}` → `Idle` | pass |
| AC10, §13-11 (core) | T11 `transitions_log_attempt_and_reason_only` | `capture_logs()` over a run to `GaveUp`: every `reconnect_transition` line has exactly `event, from, to, attempt, reason`; the Profile id string is absent | pass |
| state matrix | T27 `transition_matrix` | every (state × input kind) pair of the closed table, incl. the unlisted ones → asserted next state kind and effects (one table) | pass |
| §9b 007, §2 `Exited.at`, R7 | T12a `core/src/ipc/tunnel.rs` + `message.rs` | `Exited` JSON has `"at":1700000000,"was_connected":true`; round trip; missing `at`, missing `was_connected`, `at:"x"`, `was_connected:1` refused; `Debug` prints both, never the pin; existing proptest strategies carry both | pass |
| §9b 007, R7 | T12b `core/src/tunnel.rs` | `ChildExited{kind, at: 42}` from `Running{link: Some}` → `Exited{.., at: 42, was_connected: true}`; from `Running{link: None}` (incl. after an `AuthFailed` signal) and `Starting{failed}` → `was_connected: false`; existing 007 machine tests pass with both fields | pass |
| §9b 007 | T12c `helper/src/tunnel/tests.rs`, `helper/tests/subscribe_e2e.rs` | the actor's `Exited.at` is within `[before, after]` wall seconds around the kill; existing e2e pass | pass |
| AC9, §13-10 (unit) | T13 `core/src/ui_model/tests.rs` `reconnect_rows_and_items` | `Waiting{3, now+14 s}` → `(Reconnecting, "Reconnecting to Work (attempt 3) in 14 s…")`; at +13.001 s remaining → `in 14 s`, 13.000 → `in 13 s`; `Attempting{3}` → `Reconnecting to Work (attempt 3)…`; `GaveUp` × 8 reasons → R3 texts, `after 1 attempt` / `after 8 attempts`, icon `Error`; items: `Cancel reconnect Work` enabled unchecked; others enabled in `Waiting`, disabled in `Attempting`; click → `[CancelReconnect]`, no `Connect`/`Disconnect`; while `Down` the reconnect row wins; a notice wins over `GaveUp` | pass |
| AC9 countdown | T14 `reconnect_countdown_deadlines` | `next_deadline` in `Waiting{until=now+14 s}` steps 1 s apart and ends at `until`; status changes once per step | pass |
| §9b 009 | T13b `view_table_every_state`, `menu_spec_0_1_3_profiles_each_state` | gain the reconnect rows; existing rows unchanged | pass |
| AC1, AC9, §13-10 | T15 `agent/tests/reconnect_flow.rs` `drops_show_reconnect_texts_then_give_up` | fake Helper + `FakeClock` + factor 1000: `Connected` → `Exited` → status `Reconnecting to Work (attempt 1) in 2 s…`, icon dashed; advance 2 s → one `Connect` frame; script each attempt's `Exited{code}` → attempt 2 … 8; status after the 8th: `Error: reconnect failed — gave up after 8 attempts`; exactly 8 `Connect` frames | pass |
| AC2, §13-3 (flow), F2 | T16 `cookie_first_then_password_without_delay` | stored cookie → frame 1 `Secret::Cookie`; publish `Exited{CookieRejected}` → frame 2 `Secret::Password` without advancing the clock; then the fake publishes `Connecting`, `CookieIssued{p, c2}`, `Connected` (the password reconnect connected and printed a cookie) → after the keeper drains, the store's `get_cookie(p)` = `c2`; a new drop (`Exited{was_connected: true}`) → advance 2 s → frame 3 is `Secret::Cookie(c2)` | pass |
| AC6, §13-7 (flow) | T17 `cancel_and_user_actions_send_no_attempt` | `Cancel reconnect Work` click while `Waiting`, advance 3 min → 0 frames; Connect of another Profile while `Waiting` → exactly one frame, the user's (`Secret::Password`, that Profile) | pass |
| AC6, concurrency, G4 | T17b `cancel_during_gated_attempt_sends_nothing` | store `get_cookie` gated; attempt starts and waits on the gate; Cancel click; gate opens → 0 `Connect` frames, status `Error: openconnect exited` (009's row) | pass |
| AC7, §13-8 (flow), race | T18 `exit_after_user_disconnect_does_not_reconnect` | `Connected` → user Disconnect click → fake publishes `Exited` (the race order) → advance 5 min → 0 `Connect` frames | pass |
| AC8, §13-9 (flow), R7 | T19 `resume_on_start_per_kind` (one case per R7 kind 1–6, each a fresh fake Helper and controller) | kind 1 initial `Exited{Exited{code}, was_connected: true, at: wall−300}` → `Reconnecting to Work (attempt 1) in 2 s…`, one `Secret::Cookie`/`Password` frame after 2 s; kind 2 `CookieRejected` → one `Secret::Password` frame with no clock advance; kind 3 `AuthFailed` → `Error: authentication failed — gave up after 0 attempts`, 0 frames after 5 min; kind 4 `was_connected: false`, `Exited{code}` → `Error: openconnect exited`, 0 frames after 5 min; kind 5 `at: wall−900` → `Error: openconnect exited`, 0 frames; kind 6 unknown id → no reconnect text, 0 frames | pass |
| F2 keeper after restart | T19b `resumed_reconnect_stores_new_cookie` | kind 1 resume with a fresh controller (fresh keeper, nothing marked): the attempt connects and the fake issues `CookieIssued{p, c3}` → store holds `c3` | pass |
| §13-12, UI thread | T20 `stalled_attempt_does_not_block_controller` | `get_cookie` gated: `handle(Menu)`, `handle(Tick)` and `view()` return within 1 s while the attempt waits; then gate opens | pass |
| AC6 Quit | T21 `quit_while_waiting_sends_no_attempt` | `Quit` while `Waiting` → `Control::Exit(0)`; after `shutdown`, advancing the clock gives 0 frames | pass |
| AC10, §13-11 (flow), invariants | T22 `reconnect_logs_carry_no_secret_or_personal_data` | `capture_logs()` across T15 + T16 flows: no planted password, cookie, username, server or Profile name; attempt-auth lines have `attempt` + `auth` only | pass |
| §8 Helper unreachable | T23 `unreachable_helper_counts_as_failure` | `Script::Close` for the attempt → status `… (attempt 2) in 4 s…` | pass |
| §8 AlreadyConnected | T24 `already_connected_resets_policy` | reply `Refused{AlreadyConnected}` → `UiMsg::Reconnect(None)`; status from the stream | pass |
| R4, Outbound order (F3) | T25 `agent/src/runtime/reconnect.rs` `attempt_outcome_table` | each `CredentialError` and reply/`ClientError` → R4 outcome; for each password-read error kind (`NotFound`, `Locked`, `AccessDenied`, `InvalidInput`, `InvalidCookie`, `Other`) and a panicked blocking read, a test `UnixListener` on the attempt's socket path counts **0 accepted connections** after the task returns; with the cancel flag set before the task runs, also 0 connections; an `AttemptResult` dropped unsent (also in a panicking task) → one `Failed(TaskEnded)` | pass |
| R5 | T26 `std_random_in_bounds_and_varies` | 1000 draws: all in 800..=1200 (by `Factor`), at least 2 distinct values | pass |
| §8 Known limits 1–3 | — | N/A — documented limits (Known limits 1–3), no behaviour to assert beyond T19 / T16 | N/A — limits |
| §8b | — | N/A — not security_sensitive or data_loss (task doc §8b) | N/A — §8b N/A |
| §4c OS states: Agent quits while `Waiting` | T21 + T19 | nothing retries after shutdown; restart resumes | pass |
| §4c OS states: sleep while `Waiting` | T6 | wall jump ends the budget at the next timer | pass |
| §9b 008 | existing `credentials` + `cookies.rs` tests | `next_auth` unchanged; `keeper_msg` matches `Exited{.., CookieRejected, ..}` with `at` | pass |
| invariants: VPN credentials only in the Keychain | T3b, T22 | secrets travel only as `Secret::{Password, Cookie}` in the frame; no secret in logs | pass |
| invariants: Helper command set, Local IPC | T12a | only `Exited` gains fields; malformed (missing / wrong-type `at` or `was_connected`) refused | pass |
| roles / deny-by-default | — | N/A — single-user menu app, no roles; no new entry point (the driver takes only typed `DriverMsg`s from the controller) | N/A — no roles |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| Cancel click while the attempt waits on the Keychain | no frame | T17b |
| User Connect of another Profile while `Waiting` | one frame, the user's | T17 |
| `Exited` arrives after the user's Disconnect click | no policy | T18, T8 |
| Resubscription re-sends the last `Exited` while `Waiting` / `Attempting` | ignored (no double count) | T8, T10 |
| Attempt reply arrives after the stream already reported its `Exited` | stale id ignored | T10 |
| Stream reports `Exited` of the attempt before the `Sent` reply | counted once | T10 |
| Wall clock jumps ± 1 h | delays monotonic, budget wall | T5, T6 |
| Two `Cancel` clicks | second is a no-op | T27 |
| Panicking attempt task | one `Failed(TaskEnded)` | T25 |
| Planted secrets/names in logs | absent | T11, T22 |
| Every (state, input) pair | per table | T27 |
| First state on start is a never-connected or old `Exited` | no policy | T9, T19 |
| Password reconnect prints a new cookie | stored; the next drop tries it first | T16 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `connect_task` (009 user Connect) | sends `Connect` | yes: its effect also sends `UserConnect` to the driver, which cancels the policy | T17 |
| `disconnect_task` + keeper `UserDisconnect` | ends the Tunnel | yes: `UserDisconnect` stops the policy and sets `user_stopped` | T8, T18 |
| `on_quit_answer` / `Exit` | ends the app | yes: `Quit` to the driver; runtime shutdown drops it | T21 |
| keeper `UserConnect` (008: unmarks the Profile; nothing else — capture needs no arming: the Helper always runs password connects with `--printcookie` and the subscription forwards every `CookieIssued` as `Issued`) | decides whether a printed cookie is stored | yes: an attempt doesn't send it, and needn't: the policy only starts for a Profile with no user Disconnect since its last user Connect in this Agent run (`user_stopped` blocks it), so the Profile is unmarked and `Issued` is stored; the only marking path, `UserDisconnect`, also stops the policy | T16 |
| keeper cookie capture after a policy-made `Connected` | stores the fresh cookie | yes: `Issued` → `set_cookie` (unmarked, above); the next drop's attempt 1 reads it through `next_auth` | T16 |
| keeper state after Agent restart + resume | a fresh keeper marks nothing | yes: a resumed attempt's printed cookie is stored | T19b |
| keeper `Rejected` (008 cookie delete) | changes the cookie the next attempt reads | yes: the post-rejection attempt is `Auth::Password` (R10), never reads the cookie | T3b, T16 |
| `subscribe_loop` backoff (Helper link) | another backoff | separate concern (Helper socket), unchanged; its `HelperDown` doesn't touch the policy | Known limit 6 |
| `UiModel.last_error` (009) | the error status | yes: R9 precedence | T13 |
| Helper machine `→ Exited` (two transitions) | sets `Exited` | both stamp `at`; `was_connected` from `Running.link` / `false` for `Starting{failed}` | T12b |
| `keeper_msg` pattern on `Exited` | reads `Exited` | gains `..` | §9b 008 row |
| 014 network/wake triggers | feed the policy | not built (out of scope) | Known limit 2 |

## Outbound order

The attempt's one external write is the `Connect` frame to the Helper. The Profile comes from the
Agent's parsed list (already validated by 001); the secret is read and validated by its type
(`Password` / `SessionCookie`); the whole frame is encoded (`encode_zeroizing`) **before** the
socket opens; a Keychain read failure (each kind) or a panicked read → zero connections to the Helper
(T25 asserts 0 accepted connections on a test listener). The cancel flag is checked after encoding and before the socket opens (T17b; T25: flag set → 0 connections). Each reply
and `ClientError` has a named outcome (R4, T25). No job waits.

## Known limits

1. With the Agent not running, nothing reconnects (gap 6); resume covers restarts within 10 min
   (task doc §8).
2. The policy can't tell a gateway outage from a local one; 014 adds network-change hints (§8).
3. A stale cookie always costs one rejected attempt before the password is used (§8).
4. Jitter is uniform over 401 permille steps (0.8, 0.801, …, 1.2), not a continuous range;
   `StdRandom` is a hash of a counter under per-process random keys, not a cryptographic source.
5. `Cancel reconnect`, or a user Connect of another Profile, that reaches the Reconnect policy
   driver after an attempt's frame is written leaves that attempt's Tunnel running: it is not torn
   down; if it connects, the menu shows it connected (the user can Disconnect), and the other
   Profile's Connect gets 009's `AlreadyConnected` error.
6. An `Attempting` whose `Connecting` and `Exited` are both lost to a `Lagged` resubscription
   with an `Exited` equal to the last one (same reason, same second) stays `Attempting` until
   the next state change; the Helper link's own outage handling is 009's.
7. A long sleep ends the budget at the first timer after wake (up to 72 s later), not at wake;
   014 refines.
8. After a Helper restart while `Waiting`, the state is `Idle` and the policy keeps retrying
   until its limits (the Tunnel is gone either way).

9. A user Disconnect or `Disconnect and Quit` that races a drop (openconnect exits on its own
   just before the Disconnect reaches the Helper) leaves `Exited{was_connected: true}`; if the
   Agent then restarts within 10 minutes it resumes the policy against that Disconnect (the
   Helper's state carries no record of it). Within one Agent run the race is handled
   (`user_stopped`).

Items 4–9 are new: Doc fixes D2 adds them to the task doc §8.

## Doc fixes

Task-doc rows are for the orchestrator (the implementer doesn't edit the task doc).

| file:line | old | new |
| --- | --- | --- |
| D1 `docs/03-backlog/tasks/p01-mvp/010-reconnect-policy-with-backoff-session-cookie-first-and-give-up.md` §4c Platform code | `the Agent runtime gives it a clock and timers.` | `the Agent's Reconnect policy driver (a tokio task) gives it a clock, a random source and timers.` |
| D2 same file, §8 Known limits | (list 1–3) | append this plan's Known limits 4–9 verbatim |
| D3 same file, §6 AC9 | `the give-up text after GaveUp` | `the give-up text after GaveUp: \`Error: <text> — gave up after <n> attempts\` (\`1 attempt\` singular), <text> one of \`reconnect failed\`, \`reconnect timed out\`, \`authentication failed\`, \`server certificate not trusted\`, \`server fingerprint mismatch\`, \`no saved password\`, \`Keychain locked\`, \`Keychain access denied\`` |
| D4 `crates/core/src/ui_model/view.rs:14` | `A dashed ring (driven by task 010; no state of task 009 gives it).` | `A dashed ring: the Reconnect policy is waiting or attempting (task 010).` |
| D5 `crates/core/src/ui_model/mod.rs:10-20` status table | 009 rows only | after the `Starting` row add `\| reconnect Waiting (any link state) \| Reconnecting to <name> (attempt <n>) in <s> s… \|` and `\| reconnect Attempting (any link state) \| Reconnecting to <name> (attempt <n>)… \|`; after the notice row add `\| reconnect GaveUp \| Error: <text> — gave up after <n> attempts \|`; item rule line: `While the Reconnect policy is Waiting or Attempting, the reconnecting Profile's item reads \`Cancel reconnect <name>\` (unchecked; click → CancelReconnect); other Profiles are enabled while Waiting, disabled while Attempting.` |
| D6 `crates/core/src/lib.rs:3-8` | `…and the Helper's Tunnel state machine ([`tunnel`]), and the menu-bar view model ([`ui_model`]).` | `…the Helper's Tunnel state machine ([`tunnel`]), the Reconnect policy ([`reconnect`]) and the menu-bar view model ([`ui_model`]).` |
| D7 `crates/core/Cargo.toml:3` description | `…the openconnect argument builder and output parser` | `…the openconnect argument builder and output parser, and the Reconnect policy` |
| D8 `crates/core/src/tunnel.rs:6-7` module docs | `` `Running` → `Exited` when openconnect ends without a `Disconnect` `` | `` `Running` → `Exited` (with the Unix time the actor read when it reaped the child, and `was_connected` = whether openconnect had reported its address) when openconnect ends without a `Disconnect` `` |
| D10 `docs/03-backlog/tasks/p01-mvp/010-reconnect-policy-with-backoff-session-cookie-first-and-give-up.md` §2 line 45–46 | `- Resume on Agent start: if the first \`Subscribe\` state is an unexpected \`Exited\` for a known Profile within the 10-minute budget, the policy resumes (cookie first).` | `- Resume on Agent start: if the first \`Subscribe\` state is an \`Exited\` with \`was_connected: true\` for a known Profile within the 10-minute budget, the policy resumes with the live-drop reason table: a network exit waits 2 s and tries the cookie first, \`CookieRejected\` tries the password at once, \`AuthFailed\`/\`CertUntrusted\`/\`CertMismatch\` give up at once. An \`Exited\` with \`was_connected: false\` (a connect that never reached \`Connected\`), older than 10 minutes or for an unknown Profile shows the error only.` |
| D11 same file, §2 line 47–48 | `- 007's \`Exited\` state gains \`at\` (a timestamp) so the Agent can apply the budget on resume (IPC v2 is unreleased; no version bump).` | `- 007's \`Exited\` state gains \`at\` (a timestamp) so the Agent can apply the budget on resume, and \`was_connected\` (true only when openconnect had reported its address) so it can tell a drop from a failed connect (IPC v2 is unreleased; no version bump).` |
| D12 same file, §6 AC8 line 96–97 | `- On Agent start, an unexpected \`Exited\` within the last 10 minutes for a known Profile resumes the policy; older, or for an unknown Profile, shows the error only (FR-RECON-002).` | `- On Agent start, an \`Exited\` with \`was_connected: true\` within the last 10 minutes for a known Profile resumes the policy; one with \`was_connected: false\`, older, or for an unknown Profile shows the error only (FR-RECON-002).` |
| D13 same file, §9b line 133 | `- 007's \`Exited\` state gains \`at\`; 007's state-machine and stream tests still pass with it.` | `- 007's \`Exited\` state gains \`at\` and \`was_connected\`; 007's state-machine and stream tests still pass with them.` |
| D9 `crates/agent/src/ui/controller.rs:1-2` | `owns the workers (the tokio runtime with the Helper subscription, and the cookie keeper).` | `owns the workers (the tokio runtime with the Helper subscription and the Reconnect policy driver, and the cookie keeper).` |

## Step-by-Step Instructions

1. Wire: `ipc/tunnel.rs` `Exited { profile_id, reason, at, was_connected }` + `Debug`; fix every constructor
   and pattern (`grep -rn 'Exited {' crates`, `ChildExited`): `tunnel.rs` (+ `Input::ChildExited
   { kind, at }`), `helper/src/tunnel/mod.rs`, `message.rs` tests and proptest, `cookies.rs`,
   `ui_model`, agent/helper tests. Write T12a–c red first.
2. `core/src/reconnect/{mod.rs,tests.rs}`: types, `Factor`, `Policy::step` per the table; T1–T11,
   T27 red → green.
3. `ui_model`: `ReconnectView` input, `Effect::CancelReconnect`, rows, items, deadlines; T13,
   T14, T13b.
4. `agent/src/runtime/reconnect.rs`: `Clock`, `SystemClock`, `StdRandom`, `DriverMsg`,
   `reconnect_driver`, `attempt_task`, `AttemptResult`; T3b, T25, T26.
5. Controller + `UiMsg::Reconnect` + `tray.rs` deps; `menu_flow.rs` harness gains the new deps.
6. `agent/tests/reconnect_flow.rs` with `FakeClock` (watch-channel offset) reusing
   `support/fake_helper.rs`; T15–T24.
7. Docs D4–D9; module docs carry the closed tables.
8. Quick-run checks (lint, types, the changed tests by path/name filter, probes,
   `make security`); round log.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G4 each with threat line, allow-list, default branch and test; §8b N/A per task doc |
| 2 Kinds | pass (F1 fixed) | R7 lists the 7 `Exited` kinds on start with an outcome each and the live rule; T8/T9/T19 rows per kind; closed lists: `State`, `Input`, `Effect`, `GiveUpReason`, `AttemptOutcome`/`FailKind`, `Why`, `DriverMsg`, R3 texts, R4 classes; unlisted (state, input) → no change (T27); every `ExitReason` variant (`AuthFailed`, `CertUntrusted`, `CertMismatch`, `CookieRejected`, `Exited`) and every `CredentialError` (`NotFound`, `Locked`, `AccessDenied`, `InvalidInput`, `InvalidCookie`, `Other`) and `TunnelError` (`AlreadyConnected`, `NotConnected`, `OpenconnectUnavailable`, `SpawnFailed`) is placed — searched `grep -n 'pub enum' crates/core/src/ipc/tunnel.rs crates/core/src/credentials/mod.rs` |
| 3 Locks | N/A — no lock; the policy is owned by one task, the cancel flag is an atomic | — |
| 4 Tests | pass (F3 fixed) | the _Outbound order_ zero-writes claim is asserted by T25 (0 accepted connections per read-error kind and with the cancel flag); every AC (10), §13 line (12), §8 item (5 + limits), §9b item (3) and §4c OS state has a row above |
| 5 Known limits | pass | 9 items, 4–9 new and in D2 for task doc §8; kind 7 of R7 is limit 9 |
| 6 Siblings | pass (F2 fixed) | `grep -n 'KeeperMsg::UserConnect\|marked' crates/agent/src/runtime/cookies.rs crates/agent/src/runtime/connect.rs` → `UserConnect` only unmarks; `grep -n printcookie crates/core/src/openconnect/args.rs` → every password run prints the cookie: keeper rows added (T16, T19b); `grep -rn 'Request::Connect\|KeeperMsg::\|ChildExited\|Exited {' crates` → connect_task, disconnect/keeper, quit, keeper_msg, Helper machine/actor, ui_model, tests: each a row |
| 7 Doc fixes | pass | `grep -rn -i 'reconnect' README.md docs/01-technical-specs crates` (only app.md:121 Helper-link backoff, unaffected; view.rs:14 → D4); `grep -rn 'no state of task 009'` → D4; `grep -n 'Exited' app.md README.md` → none; lib.rs / Cargo.toml / tunnel.rs / controller.rs module docs → D6–D9; `grep -n 'resumes\|gains .at.' 010-reconnect-…md` → §2 lines 45–48, AC8 line 96, §9b line 133 → D10–D13 |
| 8 Outbound order | pass | frame encoded before the socket; cancel check before the socket; every reply named (T25, T17b) |
| 9 Stale text | pass | no open decisions outside _Rulings_ (each has a Built value); round 1; Rust test idioms only |
