# 014 — development plan

run: quick · round 1 · mode: build · plan review: yes · security_sensitive: true

Task: [014-suspend-on-sleep-resume-on-wake-and-react-to-network-changes.md](014-suspend-on-sleep-resume-on-wake-and-react-to-network-changes.md)
(FR-RECON-003). Read: the task doc, `general.md`, `app.md`, the FR row, the merged code of 006–011
and 021 that the change touches (`core::tunnel`, `core::ipc`, `core::reconnect`, `core::ui_model`,
`helper::tunnel`, `helper::platform::process`, `agent::runtime::{reconnect, cookies, helper_client}`,
`agent::ui::{controller, tray}`, `agent::platform`), ADR 0001 and 0006.

## Decisions taken in this plan (for plan review)

| # | decision | why | where it is written |
| --- | --- | --- | --- |
| D1 | `Busy` is a Tunnel refusal: `Refused { error: Busy }` (new `TunnelError::Busy`), the connection stays open | §2 says "replies `Busy`"; every state refusal is a `Refused` (app.md _Privileged helper and IPC_) | Doc fixes R1, R2 |
| D2 | The policy gets one more input, `Sleep` (besides §2's `Wake`, `NetworkChanged`, `NetworkLost`, `NetworkBack`), and two more states, `Suspended { profile_id }` and `Offline { profile_id, attempt }` | a Wake that arrives before the Helper's `Suspended` state, and a Helper restarted during sleep (§4c OS states), both need the Agent to remember the Profile to resume; "no attempt while offline" needs a state with no deadline | Doc fix R3 |
| D3 | Menu: policy `Offline` shows icon `Reconnecting` and status `Waiting for network — <name>`; policy `Suspended` and Tunnel `Suspended` show icon `Disconnected` and `Paused for sleep — <name>` | §4c names only the sleep line; the no-network pause needs a line that doesn't count down to an attempt that won't happen | Doc fix R4 |
| D4 | `unsafe` in one more module, `crates/agent/src/platform/power.rs` (ADR 0007): objc2-foundation 0.3.2 declares `addObserverForName:object:queue:usingBlock:` and `removeObserver:` `unsafe fn`, and objc2-app-kit's notification names are extern statics | §4c requires `NSWorkspace` notifications through objc2; there is no safe binding (same shape as ADR 0006) | Step 12, Doc fixes R5–R7 |
| D5 | `Disconnect` while the Helper is `Suspended` → `Idle`, reply `Disconnected { how: Clean }`, no signal (no child) | "A user Disconnect during sleep handling → the user action wins"; otherwise the menu would read "Paused for sleep" after a user Disconnect | Known limit 4, Doc fix R3 |
| D6 | The Agent also sends `Kick` on a debounced `NetworkBack` while the Tunnel is `Connected` | §4c OS state "network lost and back" with a Connected Tunnel; same Helper command, same rate limit | Doc fix R3 |

## Architecture & Design

### Modules and types

| layer | module | change | thread |
| --- | --- | --- | --- |
| core (OS-neutral) | `ipc::message` | `Request::Suspend {}`, `Request::Kick {}` (empty struct variants, `EmptyBody` with `deny_unknown_fields`); `Kind::{Suspend, Kick}`; `KNOWN_REQUESTS` 6 → 8; `Reply::Suspended { how: SuspendHow }`, `Reply::Kicked {}` | — |
| core | `ipc::tunnel` | `TunnelState::Suspended { profile_id, at: u64 }` (Debug prints both, no IP); `enum SuspendHow { Hangup, Terminated, Killed }`; `TunnelError::Busy` | — |
| core | `ipc::session` | `ServerSession`: `Ready` + `Suspend`/`Kick` → `Step::Tunnel(TunnelCommand::{Suspend, Kick})`; `AwaitHello` + either → `OutOfOrder`; `Subscribed` + either → `Malformed` (existing arms widened, no `_`) | — |
| core | `tunnel` (Helper machine) | `Stage::Hup`; `SIGHUP_WAIT = 5 s`; `Input::Suspend { ticket }`, `Input::Kick { ticket, now: Instant }`; `Effect::Kick { ticket }`; `Phase::Suspended { profile_id, at }`; `Starting` and `Stopping` gain `suspenders: Vec<Ticket>`; `Machine.last_kick: Option<Instant>`; `KICK_INTERVAL = 2 s` | Helper Tunnel actor task |
| core | `reconnect` (policy) | inputs `Sleep`, `Wake`, `NetworkChanged`, `NetworkLost`, `NetworkBack`; states `Suspended { profile_id }`, `Offline { profile_id, attempt }`; fields `offline_since: Option<u64>`; views `ReconnectView::{Suspended, Offline}`; `Why::{Sleep, Wake, NetworkChanged, NetworkLost, NetworkBack, Suspended}` | Agent driver task |
| core | new `netwatch` | `InterfaceName` (1..=15 ASCII alphanumerics, parsed), `Primary { interface, router: Option<IpAddr> }`, `PathSample(Option<Primary>)` with `PathSample::parse(interface: Option<&str>, router: Option<&str>)`; tunnel interfaces (`utun`, `ppp`, `ipsec` prefixes, closed list) parse to `Ignored`; `Debounce` (fixed 2 s window: `sample(s, now) -> Option<NetEvent>`, `deadline()`, `poll(now) -> Option<NetEvent>`); `NetEvent { Changed, Lost, Back }`; `DEBOUNCE = 2 s` | Agent driver task |
| core | `ui_model` | rows for Tunnel `Suspended`, policy `Suspended`, policy `Offline`; `Offline` counts as reconnecting (Cancel reconnect item, like `Waiting`); `Suspended` link counts as not up (Profiles enabled, like `Idle`) | main thread |
| Helper | `platform::process` | `RunningChild::signal(Stage::Hup)` → SIGHUP; new `RunningChild::reconnect() -> Signalled` → SIGUSR2; both reach only `self.child` and only while unreaped (no pid parameter exists) | Helper runtime |
| Helper | `tunnel` actor | `TeardownTimers.sighup_wait`; `TunnelCommand::{Suspend, Kick}` → `Input::{Suspend, Kick{now: Instant::now()}}`; `Effect::Kick{ticket}` → `child.reconnect()`: `Sent` → `Kicked`, `NoChild` → `Refused{NotConnected}` | Helper actor task |
| Helper | `server::connection` | `log_reply` arms for `Suspended{how}`, `Kicked` (kinds only) | Helper runtime |
| Agent | new `runtime::system` | `SystemEvent { WillSleep, DidWake, Path(PathSample) }`; `SystemSink` (wraps the driver's unbounded sender; `send` never waits); `trait SystemMonitor { fn start(&self, sink: SystemSink) -> Result<Box<dyn MonitorGuard>, MonitorError> }`; `trait MonitorGuard` (drop stops it) | — |
| Agent | `runtime::reconnect` driver | `DriverMsg::{WillSleep, DidWake, Path(PathSample)}`; tracks the last `TunnelState`; owns a `Debounce`; the timer is `min(policy.deadline(), debounce.deadline())`; spawns `suspend_task` / `kick_task`; `DriverDeps.suspend_wait` (10 s in the app) | Agent runtime (tokio) |
| Agent | `ui::controller` | `ControllerDeps.monitors: Vec<Box<dyn SystemMonitor>>`, `suspend_wait`; `Controller::new` starts each monitor with a `SystemSink`; guards dropped first in `shutdown` | main thread |
| Agent | new `platform::power` (`unsafe`, ADR 0007) | `MacPowerMonitor`: observers on `NSWorkspace.sharedWorkspace.notificationCenter` for `NSWorkspaceWillSleepNotification` / `NSWorkspaceDidWakeNotification`, queue `nil` (the block runs on the posting thread, the main thread); the block only calls `SystemSink::send`; the guard calls `removeObserver:` | main thread (block) |
| Agent | new `platform::network` (forbids `unsafe`) | `MacNetworkMonitor`: thread `network-monitor` with an `SCDynamicStore` (`system-configuration` 0.8, safe API) watching `State:/Network/Global/IPv4` and `State:/Network/Global/IPv6`; on start and on each callback reads `PrimaryInterface` and `Router` (IPv4, else IPv6) → `PathSample::parse` → `SystemSink::send`; the guard calls `CFRunLoop::stop` and joins the thread | `network-monitor` thread |
| test-support | `fake-openconnect` | modes `hup` (catch SIGHUP: record `HUP`, exit 0 after 100 ms), `ignore-hup` (record `HUP`, keep running), `usr2` (catch SIGUSR2: record `USR2`, keep running) | fake child |

### Helper machine — transitions added (closed; every pair not listed keeps today's behaviour)

| phase | input | next | effects |
| --- | --- | --- | --- |
| `Running{p}` (with or without link) | `Suspend{t}` | `Stopping{p, Hup, waiters: [], suspenders: [t]}` | `Signal(Hup)`, `SetTimer(Hup)` |
| `Starting{..}` | `Suspend{t}` | same, `t` added to `suspenders` | — |
| `Starting`, `StartFinished(Started)`, no waiters, not shutdown, suspenders ≠ [] | | `Stopping{p, Hup, [], suspenders}` | `Reply(connector, Connecting)`, `Signal(Hup)`, `SetTimer(Hup)` |
| `Starting`, `StartFinished(Started)` with waiters or shutdown, suspenders ≠ [] | | today's `Int` path | `Refused{NotConnected}` to each suspender first |
| `Starting`, start failed / stdin-failed child exited | | today's path | `Refused{NotConnected}` to each suspender |
| `Stopping{.., suspenders ≠ [], waiters = []}` | `Suspend{t}` | `t` added to `suspenders` | — |
| `Stopping{.., waiters ≠ [] or shutdown-only teardown}` (a Disconnect or Shutdown teardown) | `Suspend{t}` | unchanged | `Refused{NotConnected}` to `t` |
| `Stopping{p, Hup, [], suspenders}` | `Disconnect{t}` | `Stopping{p, Int, [t], []}` | `Refused{NotConnected}` to each suspender, `Signal(Int)`, `SetTimer(Int)` (the user action wins: the logoff signal is sent) |
| `Stopping{p, Term or Kill, [], suspenders}` | `Disconnect{t}` | `t` added to `waiters`, suspenders refused `NotConnected` | — |
| `Stopping{p, Hup}` | `Deadline(Hup)` | `Stopping{p, Term}` | `Signal(Term)`, `SetTimer(Term)` |
| `Stopping{p, stage, [], suspenders ≠ []}` | `ChildExited{at}` | `Suspended{p, at}` | `CancelTimer`, `Reply(s, Suspended{how: Hup→Hangup, Term→Terminated, Kill→Killed})` per suspender, `ShutdownDone` if shutdown |
| `Idle`, `Exited`, `Suspended` | `Suspend{t}` | unchanged | `Refused{NotConnected}` |
| `Running{link: Some}` | `Kick{t, now}`, `last_kick` none or `now − last_kick ≥ 2 s` | unchanged, `last_kick = now` | `Kick{t}` |
| `Running{link: Some}` | `Kick{t, now}`, `now − last_kick < 2 s` | unchanged | `Refused{Busy}` |
| every other phase (`Idle`, `Exited`, `Suspended`, `Starting`, `Running{link: None}`, `Stopping`) | `Kick{t}` | unchanged | `Refused{NotConnected}` |
| `Suspended` | `Connect` | `Starting` | `Start` (as from `Idle`) |
| `Suspended` | `Disconnect{t}` | `Idle` | `Reply(t, Disconnected{Clean})` (D5) |
| `Suspended` | `Status` | unchanged (not read-once, unlike `Exited`) | `Status{Suspended}` |
| `Suspended` | `Shutdown` | unchanged | `ShutdownDone` |
| `Suspended` | `Signal`, `Deadline`, `StartFinished`, `ChildExited` | unchanged (`Signal` counted ignored) | — |

Wire state: `Phase::Suspended` → `TunnelState::Suspended { profile_id, at }`; `Stopping` with any
goal → `Disconnecting`. The `Kick` reply is the one reply the actor (not the machine) decides,
from the send result (Guard 1 "a reaped child (no signal sent)").

### Policy — transitions added (closed; `p` known and not `user_stopped` where it starts a run)

| state | input | next | effects |
| --- | --- | --- | --- |
| `Waiting{p}`, `Offline{p}` | `Sleep` | `Suspended{p}` | — |
| `Attempting{p, id}` | `Sleep` | `Suspended{p}` | `CancelAttempt(id)` |
| `Idle`, `GaveUp` with the last state `Connected{p}` / `Connecting{p}`, `p` known, not `user_stopped` | `Sleep` | `Suspended{p}` | — |
| `Idle`, `Waiting`, `Attempting{id}`, `Offline`, `GaveUp` | `State(Suspended{p, at})`, not `first`, `p` known, not `user_stopped` | `Suspended{p}` | `CancelAttempt(id)` from `Attempting` |
| any | `State(Suspended{p, at})`, `first` (the Agent started after the suspend), `p` known, not `user_stopped`, `(p, at)` ≠ `cancelled` | `wake_run(p)` | `Attempt` |
| `Suspended{p}` | `Wake` | `wake_run(p)` | `Attempt` (online) / — (offline) |
| `Waiting{p}` | `Wake` | `wake_run(p)` | `Attempt` / — |
| `Suspended{p}` | `State(Connecting / Connected)` | `Idle` | — |
| `Suspended` | `State(Idle / Exited / Disconnecting / Suspended)` | unchanged (Helper restarted during sleep keeps `Suspended`) | — |
| `Suspended`, `Offline` | `UserConnect`, `UserDisconnect`, `Quit` | `Idle` | — |
| `Suspended` | `Cancel` | `Idle` (no marker) | — |
| `Offline` | `Cancel` | `Idle`, `cancelled` = the run's drop if any | `RememberCancel(drop)` if any |
| `Suspended{p}`, `Offline{p}` | `ProfileGone(p)` | `Idle` | — |
| `Offline` | `State(Connecting / Connected / Disconnecting)` | `Idle` | — |
| `Waiting{p, n}` | `NetworkChanged` | `Attempting{p, n, CookieFirst}` | `Attempt` |
| any | `NetworkLost` | `offline_since = wall` (if none); `Waiting{p, n}` → `Offline{p, n}` | — |
| any | `NetworkBack` | `offline_since = None`; with a run: `dropped_at += wall − max(offline_since, dropped_at)` (capped at `wall`), budget hint recomputed; `Offline{p, n}` → `Attempting{p, n, CookieFirst}` | `Attempt` from `Offline` |
| `fail` / `start` while `offline_since` is set | | `Offline{p, n}` in place of `Waiting{p, n}` | — |

`wake_run(p)`: `failures = 0`, `dropped_at = wall`, budget hint `now + 600 s`, `run_drop = None`;
online → `Attempting{p, 1, CookieFirst}`; offline → `Offline{p, 1}`. Budget age everywhere is
`end − dropped_at` with `end = min(max(offline_since, dropped_at), wall)` while offline, else
`wall` (saturating). `Offline` and `Suspended` have no deadline (no `Tick` effect).
`Suspended` is never `fail`: no transition into `Suspended` adds a failure.

### Agent driver (one tokio task; its messages never wait)

| message | driver action |
| --- | --- |
| `WillSleep` | policy `Sleep`; if the last Tunnel state is `Connected` / `Connecting` → spawn `suspend_task`: `timeout(suspend_wait, command(Suspend {}))`; logs `suspend_done{how}` / `suspend_refused{error}` (info) or `suspend_reply_timeout` / `suspend_failed{kind}` (warn); the driver loop goes on at once |
| `DidWake` | policy `Wake` |
| `Path(sample)` | `debounce.sample(sample, now)`; an emitted event goes through the table below |
| timer | policy `Tick` when its deadline passed; `debounce.poll(now)` |
| `NetEvent::Changed` | policy `NetworkChanged`; last state `Connected` → spawn `kick_task` (`command(Kick {})`; logs `kick_done` / `kick_busy` / `kick_refused` / `kick_failed`) |
| `NetEvent::Lost` | policy `NetworkLost` |
| `NetEvent::Back` | policy `NetworkBack`; last state `Connected` → `kick_task` (D6) |

Main thread: the `NSWorkspace` block runs on the main thread and calls `SystemSink::send`
(an `UnboundedSender::send`: no lock held across a wait, no I/O); the wait for the `Suspend`
reply runs in `suspend_task` on the runtime, bounded by `suspend_wait` (10 s).

### IPC messages (protocol v2, unreleased; `PROTOCOL_VERSION` stays 2)

| request | reply (closed) |
| --- | --- |
| `{"type":"Suspend"}` | `{"type":"Suspended","how":"Hangup"\|"Terminated"\|"Killed"}`, `{"type":"Refused","error":"NotConnected"}` |
| `{"type":"Kick"}` | `{"type":"Kicked"}`, `{"type":"Refused","error":"NotConnected"}`, `{"type":"Refused","error":"Busy"}` |
| `Status` / `StateChanged` | gain `{"kind":"Suspended","profile_id":"…","at":N}` |

## Guards

| guard | mechanism | invariant | threat line | closed allow-list | default branch (refuses) and its test |
| --- | --- | --- | --- | --- | --- |
| G1a — the new commands' shape | by construction: `Kind::from_name` + `EmptyBody` with `deny_unknown_fields`; `Request::{Suspend {}, Kick {}}` hold no field | a `Suspend` / `Kick` frame carries no data | protects against a same-UID peer naming a pid, a signal or a target; doesn't protect against a peer of the allowed UID sending the bare commands (by design) | `{"type":"Suspend"}`, `{"type":"Kick"}` (no other key) | any other key → `Malformed` (serde); test `suspend_and_kick_refuse_every_extra_field` uses a key defined in the test (`"x_test_only_014"`) besides `pid`, `signal`, `target`, `type` twice |
| G1b — the states the commands run in | by construction: the machine's flat `match` (no `_` arm; the Kick arm lists `Running{link: Some}` only) | `Suspend` signals only in `Starting`/`Running`; `Kick` only in `Running` with an address | protects against signalling outside the allowed transitions; doesn't protect against openconnect's own reaction to SIGHUP/SIGUSR2 | Suspend: `Running`, `Starting`, `Stopping` of a suspend; Kick: `Running{link: Some}` outside the 2 s window | every other phase → `Refused{NotConnected}`; test `suspend_and_kick_state_matrix` (every phase × both commands) |
| G1c — signal target | by construction: `RunningChild::{signal, reconnect}` take no pid; the pid is `child.id()`, `None` once reaped | signals reach only the Helper's own unreaped child | protects against signalling another process or a reused pid; doesn't protect against openconnect's own children (vpnc-script) — they're not signalled at all | `RunningChild` held by the actor | reaped → `Signalled::NoChild`, no `kill` call; test `reaped_child_gets_no_signal` parametrized over the 5 signals (`Int`, `Term`, `Kill`, `Hup`, reconnect) |
| G1d — Kick rate | parsed check on the machine's monotonic `Instant` | at most one SIGUSR2 per 2 s | protects against a flood of SIGUSR2 from a same-UID peer; doesn't protect against Suspend floods (Suspend while suspending joins, it never re-signals) | first Kick; a Kick at `last + 2 s` or later | `now − last < 2 s` → `Refused{Busy}`; test `kick_rate_limit_boundaries` (0, 1.999 s → Busy, 2.000 s → Kicked) |
| G2 — cookie lifetime | by construction: the cookie keeper deletes only on `UserDisconnect` and `Rejected` (closed `KeeperCore` table); no `KeeperMsg` exists for `Suspend` / `Suspended` | `Suspend` never deletes the stored Session cookie; a user Disconnect still does | protects against losing the cookie across sleep; doesn't protect against the gateway expiring it (Known limit 2) | `keeper_msg` table unchanged: `Suspended` → `None` | test `suspended_state_maps_to_no_keeper_msg` + flow test `suspend_keeps_cookie_user_disconnect_deletes_it` |
| G3 — network sample parse | parsed check: `InterfaceName::parse` (1..=15 ASCII alphanumerics), `IpAddr::from_str` | only a validated interface name reaches the debounce; tunnel interfaces never trigger a `Kick` | protects against a feedback loop (openconnect's own utun change → Kick → reconnect → change) and odd dynamic-store values; doesn't protect against a physical-interface change that leaves `PrimaryInterface` and `Router` equal (Known limit 7) | names matching the parse that don't start with `utun`, `ppp`, `ipsec` | invalid name → `PathSample::Invalid` (dropped, debug log); tunnel prefix → `Ignored`; test `path_sample_parse_table` incl. a name defined in the test (`"x;rm"`, 16 chars, empty, non-ASCII) |

## Test Table

All `planned` (plan-review stop: no tests written). Files: C = `crates/core/src/…`, H = `crates/helper/…`, A = `crates/agent/…`.

| source | test | red / green assertion | status |
| --- | --- | --- | --- |
| AC1 Suspend → SIGHUP → `Hangup` | H `src/tunnel/tests.rs::suspend_with_hup_exiting_child_is_hangup` (fake `hup`, FAST timers) | red: no `Suspend` arm / reply ≠; green: fake records exactly `HUP`, reply `Suspended{Hangup}`, Status `Suspended{p, at}` | planned |
| AC1 fallback `Terminated` | H `tunnel/tests.rs::suspend_ignoring_hup_falls_back_to_terminated` (fake `ignore-hup`, FAST) | green: records `HUP`,`TERM`, reply `Suspended{Terminated}`, state `Suspended` | planned |
| AC1 fallback `Killed` | H `tunnel/tests.rs::suspend_ignoring_hup_and_term_is_killed` (fake `ignore-hup` + `ignore-int-term`) | green: records `HUP`,`TERM`, reply `Suspended{Killed}`, `teardown_killed` warning | planned |
| AC1 timer values | C `tunnel.rs::suspend_timeline_uses_hup_then_term_then_kill` | `SetTimer(Hup)` then on `Deadline(Hup)` `Signal(Term)`+`SetTimer(Term)`, `Deadline(Term)` → `Signal(Kill)`; `SIGHUP_WAIT == 5 s`, `TeardownTimers::PRODUCTION.sighup_wait == 5 s` | planned |
| AC1 through the socket | H `tests/tunnel_e2e.rs::suspend_through_the_socket_hangs_up` (real Helper, fake `hup`+`output` to reach `Connected`) | reply `Suspended{Hangup}`; `Status` twice → `Suspended` both times (not read-once) | planned |
| AC1 agent sends Suspend | A `tests/sleep_wake_flow.rs::will_sleep_with_connected_tunnel_sends_suspend` | fake Helper records one `Suspend` frame, raw body `{"type":"Suspend"}` | planned |
| AC2 cookie kept / deleted (Guard 2) | A `tests/sleep_wake_flow.rs::suspend_keeps_cookie_user_disconnect_deletes_it`; A `runtime/cookies.rs::suspended_state_maps_to_no_keeper_msg` | after `Suspend` + `StateChanged{Suspended}`: `store.get_cookie(p)` is `Some(CK1)`; after a menu Disconnect: `NotFound` | planned |
| AC3 wake → immediate cookie attempt | A `tests/sleep_wake_flow.rs::did_wake_while_suspended_connects_at_once_with_the_cookie`; C `reconnect/tests.rs::wake_in_suspended_attempts_now` | fake clock not advanced; one `Connect` with `Secret::Cookie(CK1)`; policy `Attempting{p, 1, CookieFirst}` at `now` | planned |
| AC3 CookieRejected → password | C `reconnect/tests.rs::wake_run_cookie_rejected_falls_back_to_password` | `Exited{CookieRejected}` → `Attempting{p, 1, Password}` | planned |
| AC4 debounced change → Kick → SIGUSR2 | A `sleep_wake_flow.rs::network_change_while_connected_sends_one_kick`; H `tunnel/tests.rs::kick_sends_sigusr2_to_the_child` (fake `usr2`); H `tests/tunnel_e2e.rs::kick_through_the_socket_signals_the_child` | one `Kick` frame; fake records `USR2`; reply `Kicked` | planned |
| AC5 change while Waiting → attempt now, once per change | C `reconnect/tests.rs::network_changed_in_waiting_attempts_now_once`; A `sleep_wake_flow.rs::network_change_while_waiting_attempts_now` | `Attempting{p, n}` at `now < until`; a second `NetworkChanged` while `Attempting` → no effect | planned |
| AC6 no network → no attempt, budget paused, back → attempt | C `reconnect/tests.rs::offline_pauses_budget_and_attempts_on_back`; C `reconnect/tests.rs::offline_budget_boundaries` | `Offline` has `deadline() == None`; 12 min later `NetworkBack` → `Attempting` (not `GaveUp`); budget age 599 s → no give-up, 600 s → `GaveUp(BudgetExceeded)` with offline time excluded | planned |
| AC7 Suspended not a failure; no give-up for time asleep | C `reconnect/tests.rs::suspended_never_counts_a_failure` (from `Attempting{n=3}`, `State(Suspended)` → `Suspended`, `failures` unchanged); C `reconnect/tests.rs::wake_after_long_sleep_starts_fresh_budget` (wall + 3 h → `Attempting{1}`) | `attempt` 1 after wake; no `GaveUp` | planned |
| AC8 not connected → `NotConnected` | C `tunnel.rs::suspend_and_kick_state_matrix`; H `tests/tunnel_e2e.rs::suspend_and_kick_while_idle_are_refused` | each non-allowed phase → `Refused{NotConnected}`; nothing spawned, no signal | planned |
| AC8 extra field → `Malformed` | C `ipc/message.rs::suspend_and_kick_refuse_every_extra_field`; H `tests/hostile.rs::suspend_and_kick_hostile_shapes` | `Malformed`, connection closed, Helper keeps serving | planned |
| AC8 before Hello → `OutOfOrder` | C `ipc/session.rs::suspend_and_kick_before_hello_are_out_of_order`; H `tests/hostile.rs::suspend_and_kick_hostile_shapes` | `Error{OutOfOrder}`, closed | planned |
| AC9 signals only to own child (G1c) | H `platform/process.rs::reaped_child_gets_no_signal` (parametrized over `Int, Term, Kill, Hup` and `reconnect()`); H `tunnel/tests.rs::kick_after_reap_sends_nothing` | `NoChild`; reply `Refused{NotConnected}`; fake shows no `USR2` | planned |
| §8 sleep during Connecting | C `tunnel.rs::suspend_while_starting_hangs_up_after_start`; C `reconnect/tests.rs::sleep_while_attempting_suspends_without_failure`; A `sleep_wake_flow.rs::sleep_during_connecting_then_wake_attempts_1` | `Signal(Hup)` after `Started`; `CancelAttempt`, `Suspended{p}`; on wake `Connect` attempt 1 | planned |
| §8 wake, network 20 s later | C `reconnect/tests.rs::wake_offline_waits_for_network_back` | `Wake` with `offline_since` → `Offline{p,1}`, no `Attempt`; `NetworkBack` → `Attempt` | planned |
| §8 two changes within 2 s → one Kick | C `netwatch.rs::debounce_merges_within_window_boundaries` (1.999 s merged, 2.000 s new window); A `sleep_wake_flow.rs::two_changes_within_two_seconds_send_one_kick` | one event / one `Kick` frame; at 2.000 s two | planned |
| §8 Kick while openconnect reconnecting | N/A — openconnect's own reaction (it restarts its reconnect); the Helper side is the same `Running{link}` + `Kick` row as AC4 | — | N/A — external program behaviour, no Helper state differs |
| §8 will-sleep reply not in 10 s | A `sleep_wake_flow.rs::suspend_reply_timeout_logs_a_warning_and_wake_still_resumes` (fake Helper holds the reply; `suspend_wait` 200 ms in the test) | `suspend_reply_timeout` warning with no other field than the event; `DidWake` handled while the reply is still held (one `Connect` frame) | planned |
| §8 user Disconnect during sleep handling | C `tunnel.rs::disconnect_joining_a_suspend_wins`; C `tunnel.rs::disconnect_while_suspended_goes_idle`; C `reconnect/tests.rs::user_disconnect_in_suspended_blocks_resume`; H `tests/tunnel_e2e.rs::concurrent_suspend_and_disconnect_end_idle` | suspenders get `NotConnected`, `Signal(Int)`; state `Idle`; policy `Idle` and `Wake` → no effect | planned |
| §8 KL1 Agent not running at sleep | N/A — nothing runs to test; Known limit 1 | — | N/A — no process to observe |
| §8 KL2 cookie rejected after long sleep | covered by AC3 `wake_run_cookie_rejected_falls_back_to_password` | — | planned |
| §8 KL3 Mac sleeps before SIGHUP teardown ends | N/A — OS timing; the Agent side is the timeout row above | — | N/A — not reproducible without real sleep |
| §8b G1 extra fields `pid`, `signal` | as AC8 extra field | includes `{"type":"Suspend","pid":1}`, `{"type":"Kick","signal":"KILL"}` | planned |
| §8b G1 Kick during `Suspended`/`Idle`, Suspend during `Idle` | `suspend_and_kick_state_matrix`; `suspend_and_kick_while_idle_are_refused` | `NotConnected` | planned |
| §8b G1 reaped child | AC9 rows | no signal | planned |
| §8b G1 100 Kicks in a second | C `tunnel.rs::kick_rate_limit_boundaries`; H `tunnel/tests.rs::hundred_kicks_in_a_second_signal_once` (paused tokio time, 100 calls 10 ms apart); H `tests/tunnel_e2e.rs::kick_flood_over_four_connections` (Barrier-gated; asserts `USR2` records == `Kicked` count, `Kicked` ≥ 1, `Busy` ≥ 1, sum 100) | 1 `Kicked`, 99 `Busy`, one `USR2` | planned |
| §8b G1 Agent-side debounce of the flood | as §8 two changes | — | planned |
| §8b G1 "through the full app" | H `tests/hostile.rs::suspend_and_kick_hostile_shapes`, `tunnel_e2e.rs::wrong_peer_sends_nothing_for_each_new_command` (+`Suspend`, `Kick`), `oversize_new_commands_are_refused` (+`Suspend`, `Kick`), `v1_client_cannot_connect` style for v1 `Hello` then `Kick` | `PeerRejected` before read; oversize error; `UnsupportedVersion` | planned |
| §8b G2 both sides | AC2 rows | — | planned |
| §9b 006 command set + teardown fallback | C `ipc/message.rs::decode_request_classifies_each_shape` (+2 ok rows, `KNOWN_REQUESTS.len() == 8`), `requests_and_replies_have_their_documented_wire_shape` (+`Suspended`, `Kicked`, `Refused{Busy}`), proptest round trip over the new variants | exact bytes | planned |
| §9b 006 single owner / own child rows | `reaped_child_gets_no_signal` (param), `concurrent_suspend_and_disconnect_end_idle` | — | planned |
| §9b 007 transition table rows | C `tunnel.rs` new rows above; `ipc/tunnel.rs::state_debug_redacts` (+`Suspended`), serde shape of `Suspended` | — | planned |
| §9b 010 policy inputs, delay table unchanged | C `reconnect/tests.rs` rows above; existing `delays_table` test untouched and green | — | planned |
| §9b 008 cookie rule | AC2 rows | — | planned |
| §9b 009 view row | C `ui_model/reconnect_tests.rs::paused_for_sleep_rows` (Tunnel `Suspended` known / unknown Profile; policy `Suspended`); `::offline_row_and_cancel_item`; `::suspended_link_enables_profiles` | icon `Disconnected`, text `Paused for sleep — Work` / `Paused for sleep — unknown Profile`; `Offline`: icon `Reconnecting`, `Waiting for network — Work`, item `Cancel reconnect Work` | planned |
| §13 fake exits on SIGHUP / ignores it | AC1 rows | — | planned |
| §13 Suspend → cookie kept, Disconnect → deleted | AC2 rows | — | planned |
| §13 fake power source will-sleep connected / idle | A `sleep_wake_flow.rs::will_sleep_with_connected_tunnel_sends_suspend`, `::will_sleep_while_idle_sends_nothing` (QUIET window: no frame) | — | planned |
| §13 did-wake with `Suspended` | AC3 row | — | planned |
| §13 network-changed while Connected, two within 2 s, SIGUSR2 | AC4 + §8 rows | — | planned |
| §13 network-changed while `Waiting` | AC5 row | — | planned |
| §13 network lost 12 min (injected clock) then back | AC6 row | — | planned |
| §13 each Guard 1 shape; signals only to own child | §8b rows | — | planned |
| §13 policy rows in `ocui-core`; platform behind trait fakes | every C row; A rows use `FakeMonitor: SystemMonitor` | — | planned |
| §13 UI thread: will-sleep handler doesn't block | A `sleep_wake_flow.rs::will_sleep_returns_while_the_suspend_reply_is_held` (fake Helper holds the `Suspend` reply; the `FakeMonitor` emits from the test thread and returns; then `controller.handle(Tick)` returns; only then the hold is released) | both calls return before release | planned |
| OS event: real NSWorkspace observer | A `tests/power_observer.rs` (harness = false, main thread): posts `NSWorkspaceWillSleepNotification` / `…DidWakeNotification` by name on `NSWorkspace.notificationCenter` | sink gets `WillSleep`, `DidWake` in order; after the guard drops, a post delivers nothing | planned |
| OS event: real dynamic store | A `platform/network.rs` `#[cfg(target_os="macos")]` `monitor_sends_an_initial_sample` | one `Path(_)` within `WAIT`; guard drop joins the thread | planned |
| Invariant: Helper command set (malformed, oversize, unknown version, wrong peer) | §8b "full app" row | — | planned |
| Invariant: no personal data in logs | H `tests/hostile.rs::helper_logs_carry_only_ids_and_codes` (+ Suspend/Kick); A `sleep_wake_flow.rs::sleep_and_network_logs_carry_kinds_only` (no IP, no interface name, no router, no cookie in captured logs) | — | planned |
| Invariant: secrets | wake attempt reuses 010's `attempt_task` (cookie only on stdin via `Connect`); A `sleep_wake_flow.rs::sleep_and_network_logs_carry_kinds_only` asserts `CK1` absent | — | planned |
| Desktop: core without the OS | `netwatch`, `reconnect`, `tunnel`, `ui_model` rows are in `ocui-core` | — | planned |
| Concurrency (two real overlapping requests) | `concurrent_suspend_and_disconnect_end_idle`, `kick_flood_over_four_connections` (Barrier) | — | planned |
| Boundaries | `kick_rate_limit_boundaries`, `debounce_merges_within_window_boundaries`, `offline_budget_boundaries`, `path_sample_parse_table` (15 / 16 chars) | — | planned |
| External failure (Helper unreachable on Suspend / Kick) | A `runtime/reconnect_tests.rs::suspend_and_kick_failures_are_logged_and_change_nothing` (no socket) | `suspend_failed` / `kick_failed` warning; policy state unchanged | planned |
| Claims | claims list after build | — | planned |

## Threat & Probe Matrix (test first)

| probe | expected | test |
| --- | --- | --- |
| `Suspend` with `pid`, `signal`, `target`, duplicate `type`, unknown key | `Malformed`, close | `suspend_and_kick_refuse_every_extra_field` |
| `Kick` / `Suspend` before `Hello`, after `Subscribe` | `OutOfOrder` / `Malformed`, close | session + hostile rows |
| wrong peer, oversize, v1 Hello | `PeerRejected` / size error / `UnsupportedVersion`, nothing signalled | hostile / e2e rows |
| state matrix: {`Idle`, `Starting`, `Running` no link, `Running` link, `Stopping` (Disconnect), `Stopping` (Suspend), `Exited`, `Suspended`} × {`Suspend`, `Kick`, `Disconnect`, `Connect`, `Status`, `Shutdown`} | per the machine table | `suspend_and_kick_state_matrix` |
| Kick after reap, before the exit is fed (drain grace) | `NotConnected`, no `kill` | `kick_after_reap_sends_nothing` |
| Suspend + Disconnect overlapping on two connections | Disconnect wins: state `Idle`, Suspend `NotConnected`, cookie deleted, no resume on wake | `concurrent_suspend_and_disconnect_end_idle`, `user_disconnect_in_suspended_blocks_resume` |
| Kick flood | one SIGUSR2 per 2 s | `hundred_kicks_in_a_second_signal_once`, `kick_flood_over_four_connections` |
| Wake before the `Suspended` state reaches the Agent | policy already `Suspended` from `Sleep` → resumes | C `reconnect/tests.rs::wake_before_suspended_state_still_resumes` |
| Helper restarted during sleep (`Idle` on wake) | policy stays `Suspended` through `State(Idle)`, `Wake` → attempt 1 | C `reconnect/tests.rs::helper_restart_during_sleep_resumes_on_wake` |
| Agent started while the Helper is `Suspended` | `first` → attempt now | C `reconnect/tests.rs::first_state_suspended_resumes_now` |
| utun change after a Kick (feedback loop) | `Ignored`, no `Kick` | `path_sample_parse_table`, A `sleep_wake_flow.rs::tunnel_interface_change_sends_no_kick` |
| `NetworkChanged` with the Tunnel `Connecting` / `Idle` | no `Kick` | A `sleep_wake_flow.rs::network_change_without_connected_tunnel_sends_no_kick` |
| Sleep with the policy `GaveUp`, `Idle` and Tunnel `Idle` | nothing sent, policy unchanged | C `reconnect/tests.rs::sleep_in_idle_without_tunnel_changes_nothing` |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| Helper `Disconnect` teardown (006) | ends the child, writes the phase | yes: joins / wins over a suspend | `disconnect_joining_a_suspend_wins` |
| Helper `Shutdown` (SIGTERM to the Helper) | ends the child | yes: during a suspend → `ShutdownDone`, suspenders answered | C `tunnel.rs::shutdown_during_suspend_finishes` |
| child exits on its own (007 `Exited`) | phase change | yes: during a suspend the exit ends the suspend (`Suspended{how: stage}`) | `suspend_with_hup_exiting_child_is_hangup` |
| `Status` read-once of `Exited` | phase change on read | yes: `Suspended` is not read-once | `suspend_through_the_socket_hangs_up` |
| cookie keeper deletes (008: `UserDisconnect`, `Rejected`) | cookie row | yes: no new writer | Guard 2 rows |
| Settings worker stale-cookie delete (011, `settings_worker.rs` `StaleItem::Cookie`) | cookie row | unchanged: runs only on a Profile edit/delete, never on sleep/wake | N/A — not touched by this task |
| `Disconnect and Quit` (009) | `UserDisconnect` → cookie delete, policy `Quit` | yes: `Quit` in `Suspended` → `Idle` | C `reconnect/tests.rs::quit_in_suspended_goes_idle` |
| Settings: Profile deleted (011 `ProfileGone`) | policy state | yes | C `reconnect/tests.rs::profile_gone_in_suspended_and_offline` |
| `Cancel reconnect` marker (010) | marker file | yes: `Offline` writes the run's drop; wake runs have none | C `reconnect/tests.rs::cancel_in_offline_and_suspended`; Known limit 10 |
| subscription reader `step_of` (009) | maps replies | yes: `Suspended`, `Kicked` on the stream → `Down` (closed table gains two names) | A `runtime/helper_client_tests.rs::stream_step_table_covers_suspend_and_kick_replies` (new, table over every `Reply` name) |
| `outcome_of_reply` (010 attempt) | maps `Refused{Busy}` | `Busy` → `Failed(Unreachable)` by the existing `_` row; a `Connect` never gets `Busy` | A `runtime/reconnect_tests.rs::refused_busy_is_unreachable` (new) |
| `connect_task` / `disconnect_task` replies (009) | `Disconnected{Clean}` from `Suspended` | yes: existing `DisconnectDone` path | `disconnect_while_suspended_goes_idle` |
| UI model active/fresh tables (009) | `Suspended` as a fresh state | `Suspended` isn't fresh for a Connect click; a Disconnect click's fresh `Idle` comes from D5 | C `ui_model/tests.rs::suspended_is_not_fresh_for_connect` |
| Helper `log_reply` | log lines | yes | `helper_logs_carry_only_ids_and_codes` |
| login item (021), Settings window | — | N/A — no Tunnel or policy state | — |

## Outbound order

| call | stored values re-parsed first | provider errors → outcome | deadline |
| --- | --- | --- | --- |
| `Suspend` (Agent → Helper) | none carried (empty command) | `Suspended{how}` → info; `Refused{NotConnected}` → info; `ClientError::*` → `suspend_failed{kind}` warn; any other reply → `suspend_failed{kind: bad_reply}`; no retry | `suspend_wait` (10 s) around the whole call; checked before nothing else |
| `Kick` | none carried | `Kicked` → info; `Refused{Busy}` → debug; `Refused{NotConnected}` → info; errors → `kick_failed` warn; no retry | `COMMAND_DEADLINE` (30 s) |
| wake `Connect` | 010's `attempt_task` unchanged: secret read, whole frame encoded, cancel flag checked before the socket opens | 010's outcome table | 010's |

## Known limits

1. The Agent not running at sleep: nothing suspends; openconnect's own timeout handles the wake (task §8).
2. The gateway decides whether the session survives a long sleep; a rejected cookie costs one attempt (task §8, 008 KL1).
3. The Mac may sleep before a slow SIGHUP teardown finishes: `NSWorkspaceWillSleepNotification` doesn't delay sleep; routes are restored by openconnect on exit after wake (task §8).
4. Disconnect while the Helper is already `Suspended` (D5): openconnect has ended with SIGHUP, so the gateway session is not logged off; it expires on the gateway; the stored cookie is deleted by the user Disconnect (008).
5. A reconnect `Connect` already written to the socket when will-sleep arrives can start a Tunnel after the `Suspend` was refused (`NotConnected`); the cancel flag stops an attempt only before its socket opens. On wake the policy sees `Connecting`/`Connected` and goes `Idle`.
6. If the Agent misses `DidWake` (no notification), the policy stays `Suspended` (`Paused for sleep — <name>`) until the user connects, or a `Connecting`/`Connected` state arrives; Profile items stay enabled.
7. The network monitor watches only `State:/Network/Global/IPv4` and `…/IPv6` and compares `PrimaryInterface` + `Router`; a change that keeps both equal (e.g. a new DHCP address on the same router) is not a `NetworkChanged`. A primary interface named `utun*`, `ppp*` or `ipsec*` is ignored (no feedback loop with the Tunnel's own interface).
8. An attempt already running when the network is lost finishes; its failure counts once.
9. The Kick rate limit runs on the Helper's monotonic clock (one SIGUSR2 per 2 s per Helper process, not per connection); a Helper restart resets it.
10. Runs started by a wake have no cancelled-drop marker: `Cancel reconnect` during them stops the run for this Agent process only.
11. While the Quit alert (`NSAlert runModal`) is open, the main thread's run loop is in modal mode; whether `NSWorkspace` delivers the sleep notification then is not verified.
12. The `network-monitor` thread and the power observer stop at `Controller::shutdown`; a process killed with SIGKILL leaves nothing to stop (the OS reclaims both).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| R1 `docs/03-backlog/tasks/p01-mvp/014-…md` §2 `Kick {}` bullet | "replies `Busy` to the rest" (§8b) | "replies `Refused { error: Busy }` to the rest" (orchestrator edits the task doc) |
| R2 `docs/01-technical-specs/07-coding-standards/app.md:113` | "(`AlreadyConnected`, `NotConnected`, `OpenconnectUnavailable`, `SpawnFailed`) gets `Refused`" | "(`AlreadyConnected`, `NotConnected`, `OpenconnectUnavailable`, `SpawnFailed`, `Busy`) gets `Refused`" |
| R2b `app.md:115` | "teardown is SIGINT → 10 s → SIGTERM → 5 s → SIGKILL to that child only." | "teardown is SIGINT → 10 s → SIGTERM → 5 s → SIGKILL to that child only; `Suspend` sends SIGHUP → 5 s → SIGTERM → 5 s → SIGKILL, and `Kick` one SIGUSR2 (at most one per 2 s), to that child only (task 014)." |
| R3 task doc §2 policy bullet | "010's policy gains the inputs `Wake`, `NetworkChanged`, `NetworkLost`, `NetworkBack`" | "…gains the inputs `Sleep`, `Wake`, `NetworkChanged`, `NetworkLost`, `NetworkBack` and the states `Suspended`, `Offline`; the Agent also sends `Kick` on `NetworkBack` while `Connected`; `Disconnect` while `Suspended` → `Idle`" (orchestrator) |
| R4 task doc §4c Menus | "status line `Paused for sleep — <name>`; no new windows." | "status lines `Paused for sleep — <name>` (Tunnel or policy `Suspended`) and `Waiting for network — <name>` (policy `Offline`); no new windows." (orchestrator) |
| R4b task doc §8 Known limits | 1–3 | add Known limits 4–12 of this plan (orchestrator) |
| R5 new `docs/01-technical-specs/01-architecture/decisions/0007-unsafe-for-nsworkspace-sleep-wake.md` | — | ADR 0007: `unsafe` also in `crates/agent/src/platform/power.rs` (one-call blocks with `// SAFETY:`); revisit when objc2-foundation ships a safe observer API |
| R6 `app.md` Rust baseline `unsafe` bullet | "the Agent library allows it only in `platform/login_item.rs` for the SMAppService calls (ADR 0006): … (other than `platform` and `login_item`) forbid it" | "the Agent library allows it only in `platform/login_item.rs` for the SMAppService calls (ADR 0006) and `platform/power.rs` for the NSWorkspace sleep/wake observer (ADR 0007): … (other than `platform`, `login_item` and `power`) forbid it" |
| R6b `docs/01-technical-specs/01-architecture/decisions/0006-unsafe-for-smappservice.md` Consequences | "now reads "no `unsafe` outside `platform/login_item.rs`"" | add a line: "ADR 0007 adds `platform/power.rs`." |
| R7 `crates/agent/src/platform/mod.rs:1-2` | "Every submodule forbids `unsafe` except `login_item` (ADR 0006)." | "Every submodule forbids `unsafe` except `login_item` (ADR 0006) and `power` (ADR 0007)." + `compile_error!` list gains `MacPowerMonitor, MacNetworkMonitor` |
| R7b `crates/agent/Cargo.toml` lints comment, `objc2-service-management` comment "the only unsafe calls in the workspace (ADR 0006)" | as quoted | name `platform/power.rs` (ADR 0007) too; `objc2-foundation` features gain `NSNotification`, `NSOperation`, `block2`; deps gain `block2`, `system-configuration` with a reason comment |
| R7c `crates/agent/src/platform/login_item.rs:3` | "The only module of the workspace that allows `unsafe` (ADR 0006)" | "One of the two modules of the workspace that allow `unsafe` (ADR 0006; the other is `power`, ADR 0007)" |
| R8 `README.md:4` | "answers `Ping`, `Connect`, `Disconnect`, `Status` and `Subscribe`" | "answers `Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe`, `Suspend` and `Kick`" |
| R9 `crates/helper/src/lib.rs:3-4` | "(`Hello`, then `Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe`)" | "(`Hello`, then `Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe`, `Suspend`, `Kick`)" |
| R10 `crates/core/src/ipc/mod.rs:6-7` | "`Ping`, `Connect`, `Disconnect`, `Status` and `Subscribe` (closed list, [`KNOWN_REQUESTS`])" | "`Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe`, `Suspend` and `Kick` (closed list, [`KNOWN_REQUESTS`])" |
| R11 `crates/core/src/ipc/session.rs:50-55` ServerSession transitions | "`Ready` + `Connect` / `Disconnect` / `Status` → [`Step::Tunnel`]" | "`Ready` + `Connect` / `Disconnect` / `Status` / `Suspend` / `Kick` → [`Step::Tunnel`]" |
| R12 `crates/core/src/tunnel.rs:1-23` module docs | phases list without suspend; "the machine decides every reply" | add `Stopping` of a suspend (SIGHUP → `SIGHUP_WAIT` → SIGTERM → SIGKILL) → `Suspended`; `Kick`; "decides every reply except `Kick`'s, which the actor sends from the signal result" |
| R13 `crates/helper/src/tunnel/mod.rs:1-8` | "Signals go only to the child it holds (`RunningChild::signal`)." | "Signals go only to the child it holds (`RunningChild::signal`, `RunningChild::reconnect`)." |
| R14 `crates/helper/src/platform/process.rs:14-15, 183` | "[`RunningChild::signal`] reaches only this child"; "(`Int` → SIGINT, `Term` → SIGTERM, `Kill` → SIGKILL)" | add `Hup` → SIGHUP and `reconnect` → SIGUSR2 |
| R15 `crates/core/src/reconnect/mod.rs:1-55` | states and table | add the states, inputs and rows of this plan's policy table |
| R16 `crates/agent/src/runtime/reconnect.rs:1-50` | driver docs | add the system messages, debounce, `suspend_task` / `kick_task` tables |
| R17 `crates/core/src/ui_model/mod.rs:9-23` table | rows | add reconnect `Suspended`, reconnect `Offline`, link `Suspended` rows |
| R18 `crates/test-support/src/bin/fake-openconnect.rs:3-11` | modes list | add `hup`, `ignore-hup`, `usr2` |
| R19 `crates/agent/src/runtime/helper_client.rs:16` | "any other reply (`Error` with another code, `Hello`, `Pong`, `Connecting`, `Disconnected`, `Status`, `Refused`)" | "… `Status`, `Refused`, `Suspended`, `Kicked`)" |
| R20 `crates/agent/src/runtime/cookies.rs:6-9` | unchanged text; add "`Suspended` maps to `None`: a suspend never deletes the cookie (task 014)" | — |

## Step-by-Step Instructions

1. **Fake openconnect** (`crates/test-support/src/bin/fake-openconnect.rs`): catch SIGHUP when `hup` / `ignore-hup` (record `HUP\n`; `hup` exits 0 after 100 ms), SIGUSR2 when `usr2` (record `USR2\n`); docs (R18).
2. **core `ipc`**: `tunnel.rs` (`Suspended` state + Debug, `SuspendHow`, `TunnelError::Busy`); `message.rs` (requests, `Kind`, `KNOWN_REQUESTS`, replies); `session.rs` (arms); docs R10, R11. Tests: message/session/tunnel rows (red first).
3. **core `tunnel`**: `Stage::Hup`, `SIGHUP_WAIT`, `KICK_INTERVAL`, inputs/effects/phase/fields per the table; docs R12. Tests: `suspend_and_kick_state_matrix` (table-driven over phases × commands), timeline, boundaries, Disconnect join, Shutdown during suspend.
4. **Helper**: `process.rs` (`Hup`, `reconnect()`); `tunnel/mod.rs` (`sighup_wait`, commands, `Effect::Kick`); `connection.rs` `log_reply`; docs R9, R13, R14. Tests: `tunnel/tests.rs` (FAST timers incl. `sighup_wait`), `process.rs` param test, `tests/tunnel_e2e.rs`, `tests/hostile.rs`.
5. **core `netwatch`** (new, `lib.rs` `pub mod netwatch;`): types + `Debounce`; tests: parse table, debounce windows (Lost/Back/Changed/none, baseline from the first sample).
6. **core `reconnect`**: states, inputs, `offline_since`, `wake_run`, age function; docs R15. Tests in `reconnect/tests.rs` per the Test Table.
7. **core `ui_model`**: rows and enabling; docs R17; tests in `ui_model/reconnect_tests.rs` / `tests.rs`.
8. **Agent `runtime::system`** (new): `SystemEvent`, `SystemSink`, `SystemMonitor`, `MonitorGuard`, `MonitorError`.
9. **Agent driver** (`runtime/reconnect.rs`): `DriverMsg::{WillSleep, DidWake, Path}`, last state, `Debounce`, timer min, `suspend_task`, `kick_task`, `DriverDeps.suspend_wait`; docs R16, R19, R20; unit tests in `reconnect_tests.rs`.
10. **Controller** (`ui/controller.rs`): `ControllerDeps.{monitors, suspend_wait}`; start monitors in `new`, drop guards first in `shutdown`; update every `ControllerDeps` literal in `crates/agent/tests/*.rs` (sibling: `menu_flow`, `reconnect_flow`, `settings_flow`, others found by `grep -rn "ControllerDeps {"`) with `monitors: Vec::new()`, `suspend_wait: Duration::from_secs(10)`.
11. **Agent integration tests** `crates/agent/tests/sleep_wake_flow.rs` (`#![forbid(unsafe_code)]`, `FakeMonitor` holding the sink; fake Helper answers `Suspend`/`Kick` from its script, can hold a reply); extend `support/fake_helper.rs` `kind()` with `Suspend`, `Kick`.
12. **Platform**: `platform/power.rs` (`MacPowerMonitor`; each `unsafe` a one-call block with `#[allow(unsafe_code, reason = "… (ADR 0007)")]`, `// SAFETY:` and the `nosemgrep` line as in `login_item.rs`); `platform/network.rs` (`#[forbid(unsafe_code)]`, `MacNetworkMonitor`, thread `network-monitor`); `platform/mod.rs` declarations and exports (R7); `tray::run` passes `vec![Box::new(MacPowerMonitor), Box::new(MacNetworkMonitor)]` and `SUSPEND_WAIT` (10 s); `Cargo.toml` (workspace: `block2 = "0.6.2"`, `system-configuration = "0.8.0"`; agent: features/deps, R7b); `tests/power_observer.rs` (`harness = false`, `[[test]]` entry); ADR 0007 (R5), app.md (R2, R2b, R6), ADR 0006 (R6b), `login_item.rs` (R7c), README (R8).
13. **Runs (quick)**: `make tools-up`; one `make x CMD="cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core -p helper -p agent -p ocui-test-support -E '<filter of the new and changed tests>'"`; `make security` (and `make security-db` once if missing); then `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | _Guards_ G1a–G1d, G2, G3: each has an invariant, threat line, closed allow-list and a default refusal (`Malformed` / `Refused{NotConnected}` / `Refused{Busy}` / `NoChild` / `Invalid`) with its test; §8b shapes each map to a Test Table row |
| 2 Kinds | pass | closed lists: requests (8 names, `KNOWN_REQUESTS`), replies (`Suspended`, `Kicked`), `SuspendHow` (3), `TunnelError` (+`Busy`), `Stage` (+`Hup`), policy inputs/states (tables), `NetEvent` (3), `SystemEvent` (3), tunnel-interface prefixes (3: `utun`, `ppp`, `ipsec`); unlisted request → `UnknownCommand`; unlisted key → `Malformed`; unlisted phase × command → `NotConnected`; searched `grep -rn "Teardown::\|TunnelState::Disconnecting\|KNOWN_REQUESTS" crates` for every exhaustive match (sites: `core/tunnel.rs`, `core/reconnect/mod.rs`, `core/ui_model/mod.rs`, `agent/runtime/{reconnect,cookies,helper_client}.rs`, `helper/server/connection.rs`) |
| 3 Locks | N/A — no lock | the Helper actor and the Agent driver are single-owner tasks; the only new shared state is the unbounded `SystemSink` sender |
| 4 Tests | pass | every AC (9), §8 case (6 + 3 known limits), §8b shape, §9b item (5) and §13 line (10) has a row; N/A rows carry a reason |
| 5 Known limits | pass | 12 entries; KL4–12 are new and listed for the task doc §8 (R4b); the unverified constant `SIGHUP_WAIT` behaviour of real openconnect and modal-loop delivery (KL11) are written |
| 6 Siblings | pass | searched `grep -rn "KeeperMsg::UserDisconnect\|delete_cookie" crates/agent/src` (hits: `cookies.rs`, `controller.rs:454`, `settings_worker.rs`, the store adapters `keychain.rs` / `lazy_store.rs`), `grep -rn "Input::Disconnect\|Input::Shutdown" crates/core/src/tunnel.rs`, `grep -rln "ControllerDeps {" crates` (`ui/tray.rs`, `tests/{menu_flow,reconnect_flow,settings_flow}.rs`), `grep -rn "fn step_of\|fn outcome_of_reply\|fn log_reply" crates`; each hit is a _Siblings_ row |
| 7 Doc fixes | pass | searched `grep -rn "Status\` and \`Subscribe\|Status, Subscribe\|fixed command set\|SIGINT → 10 s\|forbids \`unsafe\`\|only unsafe\|only module of the workspace" docs crates README.md`; each live hit is R2–R20; `requirements.md` NFR-SEC-003 and `threat-model.md` say "fixed command set" generically and stay true |
| 8 Outbound order | pass | _Outbound order_: Suspend/Kick carry no stored value; each reply/error has an outcome; wake `Connect` reuses 010's order |
| 9 Stale text | pass | no open decision (D1–D6 are decided and flagged for review); round 1; Rust idioms only; no contract commit (this project has no API contract) |
