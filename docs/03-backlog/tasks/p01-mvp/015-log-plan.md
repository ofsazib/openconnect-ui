# 015 — development plan

run: quick · round 1 · mode: build · plan review: yes · security_sensitive: false

Task: [015-notifications-for-connected-connection-lost-reconnected-and-failed.md](015-notifications-for-connected-connection-lost-reconnected-and-failed.md)
(FR-NOTIF-001, FR-RECON-004 notify part). Read: the task doc, `general.md`, `app.md`, the two FR
rows, spec §F5/§F7 (technical spec lines 64, 67; Architecture line 29), ADR 0001, 0006, 0007, and
the merged code the change touches: `core::{reconnect, ui_model::text, ipc::tunnel, profile::text}`,
`agent::runtime::{mod, reconnect, system}`, `agent::ui::{controller, tray}`, `agent::platform::{mod,
power, macos}`, the four `ControllerDeps` test harnesses. Bindings checked in the
`objc2-user-notifications` 0.3.2 source: `currentNotificationCenter`,
`requestAuthorizationWithOptions:completionHandler:`, `addNotificationRequest:withCompletionHandler:`,
`UNMutableNotificationContent::new` / `setTitle` / `setBody` / `setThreadIdentifier` and
`UNNotificationRequest::requestWithIdentifier_content_trigger` are all safe `fn`s (no `unsafe`
needed); `NSBundle::mainBundle().bundleIdentifier()` is safe in objc2-foundation 0.3.2.

## Decisions taken in this plan (for plan review)

| #   | decision | why | where it is written |
| --- | --- | --- | --- |
| D1  | The rule runs in the Reconnect policy driver (tokio task), once per policy step, from the `Input` the driver fed the policy and the policy state before and after the step. A notice goes to the main thread as `UiMsg::Notice(Notice)` through the event-loop proxy (`UiSink`); the authorization gate and the `Notifier` run in the controller on the main thread. | §4c Threads: "the rule runs in the runtime; posting goes through the main thread proxy". The driver sees each Tunnel state, `UserConnect` / `UserDisconnect` / `Quit` and each policy transition synchronously and in order; the main thread only sees the Reconnect view after the state, so a rule there would have to re-pair two async streams. | Architecture; Step 6 |
| D2  | "Who caused it": a `UserConnect` arms the rule; the next `Connecting{p}` that arrives while the policy is not in a run binds the user connect to `p`. No new `DriverMsg` (the controller already sends `UserConnect` for the menu Connect and the password prompt's Connect). | Only a user connect produces `Connecting{p}` while the policy is `Idle` / `GaveUp` (every policy attempt starts from `Attempting`); arming also keeps the first state since start (Agent launched with a Tunnel already up) silent. | Table W |
| D3  | A run started by a wake (014's `wake_run`, policy `Suspended` → `Attempting`) that reaches `Connected` posts `Reconnected to <name>`; the sleep pause itself posts nothing. | §2: "the policy reaches `Connected` again → `Reconnected`"; "nothing for `Paused for sleep`". A wake run that gives up posts `Couldn't connect` by the same rule. | Table R row R3; T17 |
| D4  | No `UNUserNotificationCenterDelegate`: a click on a notice gets macOS's default action (it activates the Agent); the menu does not open by itself. | A delegate needs an objc2 `define_class!` with `unsafe impl` (a third `unsafe` module and a new ADR) for a best-effort item §2 itself scopes to "activates the app"; `platform/notifications.rs` stays `forbid(unsafe_code)`. | Known limits 3, 4; Doc fix R1 |
| D5  | User Connects that end before a Tunnel starts (`ConnectOutcome::Notice(_)`, `NoPassword`, `AlreadyConnected`, `Failed`) post no notice. The user-connect failure source is the Tunnel's `Exited{p, r, was_connected: false}` after the user's `Connecting{p}`, text `ui_model::reason_text(&r)`. | Those outcomes reach only the main thread (never the driver) and are shown in the menu's status line at the moment of the click; `NoPassword` opens the password prompt (012). | Known limit 6; Doc fix R2 |
| D6  | The `Notifier` port and the pure rule, text table and gate live in `ocui_core::notify`; the macOS adapter is `agent::platform::notifications::MacNotifier`. | app.md _Thin platform module_ and architecture.md `ports/ traits: Notifier`. | Architecture |
| D7  | Bodies: `Connected` and `Reconnected` carry the assigned IP; `lost` and `Couldn't connect` have an empty body. | §2 names `<ip>` in the body only for `Connected`; §8 names the new IP for a reconnect to a different IP. | Table T |
| D8  | No bundle id (`NSBundle::mainBundle().bundleIdentifier()` is `None`) → `MacNotifier` answers `Unavailable` at once and never calls `UNUserNotificationCenter` (which raises an Objective-C exception outside a bundle). | §4c OS states; Known limit 1. | Table G; T10 |
| D9  | A notice whose Profile is not in the driver's Profile list (deleted, unknown) is not posted: one `notice_skipped` debug line with the kind and the Profile id. | The name is the only text that identifies the Profile; "unknown Profile" banners would carry no information. | Table R note; T19 |

## Architecture & Design

### Modules and types

| layer | module | change | thread |
| --- | --- | --- | --- |
| core (OS-neutral) | `notify` (new, `notify/mod.rs` + `notify/tests.rs`) | `enum Event { Connected{profile_id, ip}, Lost{profile_id}, Reconnected{profile_id, ip}, Failed{profile_id, kind: &'static str, text: &'static str} }` (ids, an `IpAddr` and closed-table texts only); `struct Watch { armed: bool, user: Option<ProfileId> }` with `Watch::step(&mut self, input: &Input<'_>, before: &State, after: &State) -> Option<Event>` (tables R and W); `struct Notice { profile_id, kind: NoticeKind, title: String, body: String }` (private fields; getters `identifier()` = `profile_id.to_string()`, `thread_id()` = the same, `title()`, `body()`, `kind()`), built only by `Notice::render(&Event, &ProfileName)` (table T); `Debug` by hand: kind and Profile id only; `enum NoticeKind { Connected, Lost, Reconnected, Failed }` with `kind()` strings; `enum AuthAnswer { Granted, Denied, Unavailable, Error }`; `struct Gate` (table G) with `on_notice(Notice) -> Vec<GateEffect>`, `on_answer(AuthAnswer) -> Vec<GateEffect>`; `enum GateEffect { RequestAuth, Post(Notice), LogOff(AuthAnswer) }`; `trait Notifier { fn request_authorization(&self, answer: Box<dyn FnOnce(AuthAnswer) + Send>); fn post(&self, notice: &Notice); }` | pure; used on the runtime (Watch) and the main thread (Gate) |
| core | `reconnect` | `#[cfg(test)] pub(crate) const fn AttemptId::for_test(n: u64)` so `notify::tests` can build `State::Attempting` rows | — |
| core | `lib.rs` | `pub mod notify;`, crate docs list it | — |
| agent | `runtime::mod` | `UiMsg::Notice(Notice)`, `UiMsg::NoticeAuth(AuthAnswer)` (both `Debug` without name or IP) | — |
| agent | `runtime::reconnect` | the driver owns one `Watch`; for each `Input` it clones `policy.state()` (before), steps the policy, runs the effects, then `watch.step(&input, &before, policy.state())`; an `Event` is rendered with the Profile's name from `deps.profiles` and sent as `UiMsg::Notice` (before the view message of the same driver turn); a missing name → `notice_skipped` (debug); a sent notice → `notice_emitted` (info, kind + Profile id) | runtime (`agent-runtime` threads) |
| agent | `ui::controller` | `ControllerDeps.notifier: Box<dyn Notifier>`; the controller owns `Gate` + the notifier; `UiMsg::Notice(n)` → `gate.on_notice(n)`; `UiMsg::NoticeAuth(a)` → `gate.on_answer(a)`; effects: `RequestAuth` → `notifier.request_authorization(Box::new(move \|a\| { let _ = sink.send(UiMsg::NoticeAuth(a)); }))`, `Post(n)` → `notifier.post(&n)` + `notice_posted` (debug, kind + Profile id), `LogOff(a)` → one `notifications_off` info line with `reason = denied \| unavailable \| error` | main thread |
| agent | `platform::notifications` (new, `#[forbid(unsafe_code)]`) | `MacNotifier { center: Option<Retained<UNUserNotificationCenter>> }`: `new()` reads `NSBundle::mainBundle().bundleIdentifier()`; `None` → `center: None`; else `currentNotificationCenter()`. `request_authorization`: `center: None` → `answer(Unavailable)` at once; else `requestAuthorizationWithOptions_completionHandler(Alert \| Sound, block)`; the block (called once by macOS on a queue of its own) maps `granted` → `Granted`, `!granted` with a null error pointer → `Denied`, non-null → `Error` (the pointer is only null-checked, never read) and calls `answer` (held in a `Mutex<Option<_>>`, taken once). `post`: `center: None` → nothing; else `addNotificationRequest_withCompletionHandler(&request_for(notice), Some(&block))`, the block logs `notice_post_failed` (info, kind + Profile id) on a non-null error. `fn request_for(&Notice) -> Retained<UNNotificationRequest>`: `UNMutableNotificationContent::new()`, `setTitle`, `setBody`, `setThreadIdentifier(identifier)`, `requestWithIdentifier_content_trigger(identifier, content, None)` (trigger `None` = deliver now; same identifier replaces the shown one). | main thread for `new` / `post` / `request_authorization`; the completion blocks on macOS's queue (they capture only `Send + Sync` values: the `Mutex`, an `Arc<dyn UiSink>` inside `answer`, the kind and id) |
| agent | `platform::mod`, `lib.rs` | declare `notifications` with `#[forbid(unsafe_code)]`, `pub use notifications::MacNotifier`; docs and the `compile_error!` list name it | — |
| agent | `ui::tray::run` | `notifier: Box::new(MacNotifier::new())` in `ControllerDeps` | main thread |
| deps | root `Cargo.toml`, `crates/agent/Cargo.toml` | `objc2-user-notifications = { version = "0.3.2", default-features = false }`; agent macOS deps take it with features `["std", "block2", "UNUserNotificationCenter", "UNNotificationRequest", "UNNotificationContent", "UNNotificationTrigger"]`; `objc2-foundation` features + `"NSBundle"`; `block2` is already an agent dependency. Licence `Zlib OR Apache-2.0 OR MIT` (allowed). | — |

IPC messages: none new (no Agent ⇄ Helper change). New in-process messages: `UiMsg::Notice`,
`UiMsg::NoticeAuth` (driver / macOS queue → main thread).

### Table R — the rule (`Watch::step`; first matching row; every pair not listed → `None`)

`run(s)` = `s` is `Waiting`, `Attempting`, `Suspended`, `Resuming` or `Offline`; `run_profile(s)` is
that state's `profile_id`. `before` / `after` are the policy states around the step.

| row | input | before | after | other | event |
| --- | --- | --- | --- | --- | --- |
| R1 | `State(Exited{p, was_connected: true})` | not `run` | `run` | — | `Lost{p}` |
| R2 | any | — | `GaveUp{reason}` | `before ≠ after`; `p` = `run_profile(before)`, else the input state's Profile; no `p` → `None` | `Failed{p, reason.kind(), reason.text()}` |
| R3 | `State(Connected{p, ip})` | `run`, `run_profile(before) = p` | not `run` | — | `Reconnected{p, ip}` |
| R4 | `State(Connected{p, ip})` | not `run` | — | `user = Some(p)` | `Connected{p, ip}` |
| R5 | `State(Exited{p, r, was_connected: false})` | not `run` | not `GaveUp` | `user = Some(p)` | `Failed{p, r.kind(), reason_text(&r)}` |

The "nothing for" list maps to no row: a user Disconnect (`UserDisconnect` / `Quit` inputs, then
`Disconnecting` / `Idle` states: no row has them); `Paused for sleep` (`Sleep`, `State(Suspended)`:
no row); each retry attempt (`Tick` → `Attempting`, `Outcome`, `Exited{was_connected: false}` with
`run(before)`: R5 needs `not run`); `Connecting` (no row). Name lookup (D9) happens in the driver
after the rule.

### Table W — the rule's memory (applied after table R, same step; closed)

| input | change |
| --- | --- |
| `UserConnect` | `armed = true`, `user = None` |
| `State(Connecting{p})`, `armed`, not `run(before)` | `user = Some(p)`, `armed = false` |
| `State(Connecting{q})`, `user = Some(p)`, `q ≠ p` | `user = None` |
| `State(Connected \| Exited \| Idle \| Disconnecting \| Suspended)` | `user = None` |
| `UserDisconnect`, `Quit` | `armed = false`, `user = None` |
| every other input | unchanged |

### Table T — the text (`Notice::render`; closed; `<name>` = `ProfileName::as_str()`, 1–64 chars, no control characters; `<ip>` = `IpAddr` `Display`)

| event | kind | title | body |
| --- | --- | --- | --- |
| `Connected{p, ip}` | `connected` | `Connected to <name>` | `<ip>` |
| `Lost{p}` | `lost` | `Connection to <name> lost — reconnecting` | empty |
| `Reconnected{p, ip}` | `reconnected` | `Reconnected to <name>` | `<ip>` |
| `Failed{p, _, text}` | `failed` | `Couldn't connect to <name>: <text>` | empty |

`<text>` comes only from `GiveUpReason::text()` (R2; the table the menu's give-up status line uses)
or `ui_model::reason_text()` (R5; 009's exit-reason table). Identifier and thread id = `p`.

### Table G — the authorization gate (`Gate`; exhaustive `match` on (state, input), no `_` arm)

| state | input | next | effects |
| --- | --- | --- | --- |
| `Unasked` | `Notice(n)` | `Asking{n}` | `RequestAuth` |
| `Asking{_}` | `Notice(n)` | `Asking{n}` (the newer notice replaces the queued one) | — |
| `Asking{n}` | `Answer(Granted)` | `Granted` | `Post(n)` |
| `Asking{_}` | `Answer(a)`, `a` ∈ {`Denied`, `Unavailable`, `Error`} | `Off(a)` | `LogOff(a)` |
| `Granted` | `Notice(n)` | `Granted` | `Post(n)` |
| `Off(_)` | `Notice(_)` | unchanged | — |
| `Unasked`, `Granted`, `Off(_)` | `Answer(_)` | unchanged | — |

`RequestAuth` happens once per Agent run (only `Unasked` emits it, and no row returns to `Unasked`).

## Guards

| guard | mechanism | invariant | threat line | closed allow-list | default branch |
| --- | --- | --- | --- | --- | --- |
| Gn1 notice text | by construction: `Event` holds only `ProfileId`, `IpAddr` and `&'static str` from two closed tables; `Notice` fields are private and `Notice::render` (taking `&ProfileName`) is its only constructor | a notice's title and body contain only the fixed table text, the Profile name, an IP and a reason text | protects against a username, server URL, password, Session cookie, pin or Helper event string reaching Notification Center; does not cover what the user typed as the Profile name | the four rows of table T | an `Event` variant not in table T does not compile (exhaustive `match`, no `_`); T11 |
| Gn2 post gate | by construction: exhaustive `match` over (`GateState`, input), no `_` arm | after a `Denied` / `Unavailable` / `Error` answer no `Post` effect is produced again in this run | protects against posting (and log spam) after the user said no or without a bundle; does not cover the permission being revoked in System Settings later (Known limit 5) | `Post` only from `Asking{n}` + `Granted` and from `Granted` + `Notice` | every other (state, input) pair → no `Post` (rows "unchanged"); T8 walks every pair; general.md _Guards_ rule 5's test-defined construct is N/A — the inputs are closed enums, so no outside construct can reach the match |

## Test Table

Red = what the assertion sees before the change; green = what it asserts after. Core tests in
`crates/core/src/notify/tests.rs`; agent tests in `crates/agent/tests/{reconnect_flow,menu_flow}.rs`
with a shared `tests/support/notifier.rs` (`RecordingNotifier` with modes `Grant`, `Deny`,
`Unavailable`, `Hold`; records each `post` as `(identifier, thread_id, title, body, std::thread::ThreadId)`
and counts `request_authorization` calls; `Grant` / `Deny` / `Unavailable` call `answer` at once,
`Hold` stores it for the test to call later).

| source | test | red / green | status |
| --- | --- | --- | --- |
| AC1, §13 line 1 | T1 `notify::tests::rule_table` — one row per R1–R5 and per "nothing for" case: user Disconnect from `Connected` / `Waiting` / `Attempting`; `Sleep` from `Idle` (last `Connected`), `Waiting`, `Attempting`; `State(Suspended)` asleep and awake; retry: `Tick` → `Attempting`, `Outcome(Failed)`, `Exited{was_connected: false}` and `Idle` in `Attempting`; `Connecting` with and without a user connect; first state `Connected` at start | red: `notify` does not exist (compile error); green: each row's `Watch::step` result equals its expected `Option<Event>` exactly | planned |
| AC2, §13 line 2 | T2 `notify::tests::bad_network_episode_two_notices` — real `Policy` + `Watch`: user Connect → `Connecting` → `Connected` (1 notice: `Connected`), drop `Exited{was_connected: true}`, 5 failed attempts (`Tick`, `Outcome(Sent)`, `Connecting`, `Exited{was_connected: false}`), 6th attempt `Connected` | red: compile error; green: the events after the drop are exactly `[Lost{P1}, Reconnected{P1, ip}]` | planned |
| AC2 (through the app) | T3 `reconnect_flow::episode_posts_lost_then_reconnected` — fake Helper and fake clock, `RecordingNotifier(Grant)`: Connected, drop, 5 refused attempts (`Exited` while connecting), recovery | red: `ControllerDeps` has no `notifier` (compile error); green: posts are exactly 2: titles `Connection to Work lost — reconnecting`, `Reconnected to Work`, both identifier and thread id `P1`, body of the second the fake's IP | planned |
| AC3, §13 line 3, FR-RECON-004 | T4 `notify::tests::give_up_per_reason_kind` — for each of the 8 `GiveUpReason` kinds, `before` = `Attempting{P1}` (and `Idle` + `Exited{AuthFailed / CertUntrusted / CertMismatch, was_connected: true}` for the three that give up at once) → `GaveUp{reason}` | red: compile error; green: exactly one `Failed` per kind, rendered title `Couldn't connect to Work: <reason.text()>`; a re-sent state while `GaveUp` (`before = after`) → `None` | planned |
| AC3 (through the app) | T5 `reconnect_flow::give_up_posts_one_couldnt_connect` — 8 failed attempts to `TooManyFailures`, then 3 more `Tick`s and a re-sent `Exited` | red: compile error; green: posts after the drop are exactly `[lost, Couldn't connect to Work: reconnect failed]` | planned |
| §8 user connect fails before `Connected` | T6 `notify::tests::user_connect_fails_per_exit_reason` (5 `ExitReason` kinds) + `menu_flow::user_connect_auth_failure_posts_one_notice` (click Connect, fake Helper sends `Connecting` then `Exited{AuthFailed, was_connected: false}`) | red: compile error; green: core — exactly one `Failed` with `reason_text(&r)`, no `Lost`; app — posts exactly `[Couldn't connect to Work: authentication failed]` and the password prompt is open (012) | planned |
| §8 give-up `AuthFailed`, §9b 012 | T7 `reconnect_flow::give_up_auth_failed_posts_once_and_prompts` — drop, attempt answered `Exited{AuthFailed}` | red: compile error; green: exactly one `Couldn't connect to Work: authentication failed` post and `prompt_view()` is `Some` | planned |
| AC4, §13 line 4 | T8a `notify::tests::notices_of_one_profile_share_identifier` (Lost and Reconnected of P1: same `identifier()` and `thread_id()` = `P1`; P2's differ) + T8b `platform::notifications::tests::request_carries_profile_id` (`request_for(&notice)`: `identifier()` and `content().threadIdentifier()` = P1, title and body equal the notice's) | red: compile error; green: the equalities | planned |
| AC5, §13 line 5 | T9 `menu_flow::denied_logs_once_and_posts_nothing` — `RecordingNotifier(Deny)`, three user Connect → `Connected` → Disconnect cycles (three notices) + `notify::tests::gate_table` (every (state, input) pair of table G) | red: compile error; green: `request_authorization` count 1, posts 0, captured logs contain exactly one `event="notifications_off"` line, at INFO, with `reason="denied"`; gate table rows as listed | planned |
| §4c OS state without bundle, KL1 | T10 `platform::notifications::tests::no_bundle_answers_unavailable` — `MacNotifier::new()` in the unbundled test binary; `request_authorization` | red: compile error; green: `center` is `None`, the answer is `Unavailable` before the call returns, `post` returns without a call (no exception) | planned |
| AC6, §13 line 6 | T11 `notify::tests::planted_values_never_in_text` — Profile with username `PLANTED-user-015`, server `planted-015.example.com`, `CertMismatch` / `CertUntrusted` pin `PLANTED-pin` (`pin-sha256:` form), every R row rendered; + `reconnect_flow` T3 with stored password `PLANTED-pw-010` and cookie `PLANTED-ck1-010` | red: compile error; green: no title or body contains any planted string (cookie and password: the flow's stored values never appear in any post) | planned |
| AC6 (IP shown) | T12 `notify::tests::connected_shows_ip` — v4 `10.1.2.3` and v6 `fd00::5` | green: title `Connected to Work`, body exactly the IP | planned |
| §8 different IP | T12b `notify::tests::reconnected_shows_new_ip` | green: Connected with `10.0.0.1`, drop, Reconnected with `10.0.0.2` → body `10.0.0.2` | planned |
| §13 line 7 (UI thread) | T13a `menu_flow::post_runs_on_the_handling_thread` — the notice arrives as `UiMsg::Notice` on the sink channel and `RecordingNotifier` records the `ThreadId` of `post` | red: compile error; green: the post's thread id equals the thread that called `Controller::handle`, and the driver has no `Notifier` (`DriverDeps` has no such field — by construction) | planned |
| §13 line 7 (async auth) | T13b `menu_flow::held_authorization_never_blocks` — `RecordingNotifier(Hold)`: two notices handled, then a menu click handled, then the held answer `Granted` delivered | green: each `handle` returns; posts 0 while held; after the answer exactly one post, the second (latest) notice | planned |
| logs / Debug (No personal data in logs) | T14 `notify::tests::notice_debug_has_no_name_or_ip` + the T3 run's captured logs | green: `format!("{notice:?}")` has no `Work` and no IP; `notice_emitted` / `notice_posted` lines carry `kind` and `profile_id` only (no `Work`, no IP, no planted value) | planned |
| §8 Profile deleted while shown | T15 `reconnect_flow::profile_deleted_during_run_posts_nothing_more` — Lost posted, Settings result without P1 | green: posts stay exactly `[lost]`; the `Notifier` trait has no remove call (by construction) | planned |
| "nothing for" user Disconnect | T16 `menu_flow::user_disconnect_posts_nothing` | green: after the Connected post, Disconnect → `Disconnecting` → `Idle`: posts still 1 | planned |
| "nothing for" sleep; D3 | T17 `reconnect_flow::sleep_posts_nothing_wake_posts_reconnected` — Connected, will-sleep, `Suspended`, did-wake, `Connected` | green: no post between will-sleep and the wake run's `Connected`; then exactly `[Reconnected to Work]` | planned |
| first state since start | T18 (row of T1) + `reconnect_flow` start with `Connected` | green: no post | planned |
| D9 unknown Profile | T19 `reconnect_flow::unknown_profile_posts_nothing` — user Connect binds P1, Settings removes P1, `Connected{P1}` | green: posts 0; one `notice_skipped` debug line with `kind="connected"` | planned |
| Boundaries | T20 `notify::tests::name_length_bounds` — names of 1 and 64 chars | green: the full name appears in each title | planned |
| Stale `armed` (probe P7) | T21 row of T1: `UserConnect`, no `Connecting`, then a drop run's `Connecting{P1}` while `Attempting` | green: no bind; the run's `Connected` → `Reconnected` only | planned |
| §9b 009 reason table shared | T6 (the expected text is `reason_text(&r)` itself) | green: equality with the shared function | planned |
| §9b 010 / 014 tests unchanged | existing `core::reconnect` and `agent` `reconnect_flow` / `reconnect_tests` tests rerun (only the harness gets the `notifier` field) | green: pass unchanged | planned |
| Roles | N/A — single-user desktop app; no roles or permissions | — | N/A — no roles |
| Concurrency | N/A — the gate and the notifier run on the main thread only and the rule in the one driver task; the only overlap (an authorization answer still pending while notices arrive) is T13b, made deterministic by `Hold` | — | N/A — single-owner state; T13b covers the pending answer |
| External failure | `post` completion error → `notice_post_failed` (info); authorization error → `Error` → `Off` (gate table row) | gate row covered by T9's table; the post completion runs only in a bundled app | N/A for the post error — needs the bundled app (KL1, KL10); QA §11 |
| Hostile shapes §8b | N/A — not security_sensitive or data_loss; Gn1 by construction + T11 | — | N/A — §8b N/A |
| Local IPC | N/A — no new Agent ⇄ Helper message | — | N/A — no IPC change |
| OS events | sleep / wake: T17 | — | planned |
| Secrets (argv/env/logs) | T11, T14 | — | planned |

## Threat & Probe Matrix (test first)

| # | probe | expected | test |
| --- | --- | --- | --- |
| P1 | a notice per retry attempt | none between `lost` and `reconnected` / `Couldn't connect` | T2, T3, T5 |
| P2 | user Disconnect read as a drop | no notice (`user_stopped` keeps the policy `Idle`; R1 needs a run) | T1, T16 |
| P3 | sleep pause read as a drop | no notice (`Sleep` / `Suspended` match no row) | T1, T17 |
| P4 | give-up notified twice (re-sent states, extra `Tick`s while `GaveUp`) | one (`before ≠ after`) | T4, T5 |
| P5 | user connect failure also posts `lost` | no (`was_connected: false` never starts the policy; R1 needs `was_connected: true`) | T6 |
| P6 | connect through the password prompt after a give-up | `Connected to <name>` (the prompt's Connect sends `UserConnect`) | T1 row |
| P7 | `armed` left over after a click refused before a Tunnel (D5) | the next policy-run `Connecting` does not bind (`not run(before)` required) | T21 |
| P8 | another Profile's `Connected` during a run | no `Reconnected` (R3 needs `run_profile(before) = p`) | T1 row |
| P9 | authorization answer after Quit / with the loop gone | `sink.send` returns `false`, dropped; no panic | T13b (answer after more messages); read check of the callback |
| P10 | a planted secret or personal datum in text, `Debug` or logs | none | T11, T14 |
| P11 | `currentNotificationCenter` called without a bundle (exception → abort) | never called: `center: None` | T10 |
| P12 | two notices of one Profile pile up | same identifier → replaced | T8a, T8b |
| P13 | the main thread waits on authorization | never: `request_authorization` returns at once, the answer is a later `UiMsg` | T13b |
| P14 | notices while `Asking` lost or posted twice | only the latest is posted, once | T13b, T9 gate table |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `UiModel::on_reconnect` / `on_state` (menu status line, 009/010/014) | reads the same states and policy views | unchanged; the driver still sends the view after the notices of the same turn | existing `ui_model` tests; T3 |
| `PromptState` / `UiModel` prompt source 3 (012, `GaveUp(AuthFailed)`) | reacts to the same give-up | independent of the notice | T7 |
| `CookieKeeper` (`UserDisconnect` deletes the cookie) | reacts to the same user actions | untouched | existing tests |
| `connect_task` outcomes (`ConnectOutcome`) | a user Connect's end before a Tunnel | not a notice source (D5) | Known limit 6 |
| Other writers of Notification Center | `grep -rn "UNUserNotification\|NSUserNotification" crates` → none | — | — |
| Other `UiSink` writers (`subscribe_loop`, connect tasks, workers, driver) | send `UiMsg` | only the driver sends `Notice`; only the authorization callback sends `NoticeAuth` | T13a, T13b |
| `ControllerDeps` constructors (`grep -rln "ControllerDeps {" crates`): `ui/tray.rs`, `tests/{menu_flow,reconnect_flow,settings_flow,password_prompt_flow}.rs` | must pass a notifier | all five updated (`settings_flow`, `password_prompt_flow`: `RecordingNotifier(Grant)`, no assertions changed) | existing tests |

## Outbound order

N/A — no outbound network call and no job: posting is a local OS call with values built in memory
from the event (no stored value is read).

## Known limits

1. (task §8) macOS notifications need the bundled app (`make bundle`); `cargo run` / `make dev`
   builds post nothing (no bundle id → `Unavailable`, one info line).
2. (task §8) Notices are only posted while the Agent runs.
3. Clicking a notice activates the Agent (macOS's default action) but does not open the menu: that
   needs a `UNUserNotificationCenterDelegate` (D4). Revisit trigger: QA asks for the menu to open.
4. While the Agent is the active app (Settings or password prompt window focused), macOS puts a
   notice in Notification Center without a banner (no `willPresentNotification:` delegate, D4).
   Same trigger.
5. Notifications turned off in System Settings while the Agent runs: the gate stays `Granted`;
   macOS refuses each post, and each refusal logs one `notice_post_failed` info line.
6. User Connects that end before a Tunnel starts (Keychain locked / denied / error, openconnect
   unavailable, spawn failed, `AlreadyConnected`, Helper unreachable; `NoPassword` opens the
   prompt) post no notice; the menu's status line shows them (D5).
7. A lost update (`Lagged`) that hides the user's `Connecting` state loses that connect's
   `Connected` / `Couldn't connect` notice (table W never binds).
8. While the permission question is open only the latest notice is kept; older ones are dropped
   (table G).
9. A Profile missing from the driver's list when its notice is due posts nothing (D9).
10. `MacNotifier`'s authorization and post paths run only in a bundled app, so no automated test
    runs them (T10 covers the no-bundle path, T8b the request it builds); QA §11 covers them.

## Doc fixes

| # | file:line | old | new |
| --- | --- | --- | --- |
| R1 | `docs/03-backlog/tasks/p01-mvp/015-notifications-for-connected-connection-lost-reconnected-and-failed.md:41` | `- Clicking a notice opens the menu-bar menu (best effort: activates the app; the menu is the UI).` | `- Clicking a notice activates the Agent (macOS's default action; no notification delegate); the menu does not open by itself (Known limit 3).` |
| R2 | same file `:93` (after Known limit 2) | `  2. Notices are only posted while the Agent runs.` | the same line, then Known limits 3–10 of this plan as items `3.`–`10.` |
| R3 | same file §2 `:33` | `  - the policy gives up, or a user connect fails → ...` | `  - the policy gives up, or a user connect's Tunnel ends before \`Connected\` → ... (a Connect refused before a Tunnel starts: Known limit 6)` |
| R4 | `docs/01-technical-specs/01-architecture/architecture.md:27` | `ports/        traits: Notifier, TunnelRunner, Clock (…)` | `ports/        traits: Notifier (\`ocui_core::notify::Notifier\`, task 015), TunnelRunner, Clock (…)` |
| R5 | `docs/01-technical-specs/07-coding-standards/app.md:63` | `` `trait Notifier` `` | `` `ocui_core::notify::Notifier` `` |
| R6 | `crates/core/src/lib.rs:1-13` (crate docs) | `…the Reconnect policy ([`reconnect`]), the menu-bar view model…` | add `, the notification rule, texts and authorization gate ([`notify`])` after the Reconnect policy |
| R7 | `crates/core/Cargo.toml:3` (description) | `…the Reconnect policy, and the Profile import parsers` | `…the Reconnect policy, the notification rule, and the Profile import parsers` |
| R8 | `crates/agent/src/lib.rs:1-12` | `…monitors ([`MacPowerMonitor`], …; [`MacNetworkMonitor`]; task 014).` | add `, and its notification adapter ([`MacNotifier`], task 015)`; the `unsafe` sentence unchanged (the new module forbids it) |
| R9 | `crates/agent/src/platform/mod.rs:1-2`, `:40-42` | module docs; `compile_error!` list | docs unchanged in meaning (still "except `login_item` and `power`"); the list gains `MacNotifier` |
| R10 | `crates/agent/src/runtime/reconnect.rs:1-70` (module docs) | — | a `Notices (task 015)` paragraph: tables R and W by reference to `ocui_core::notify`, the `UiMsg::Notice` send, `notice_emitted` / `notice_skipped` |
| R11 | `crates/agent/src/ui/controller.rs:1-34` (module docs) | — | a task 015 paragraph: the gate, the `Notifier`, `notifications_off` |
| R12 | `crates/agent/src/runtime/mod.rs:22-60` (`UiMsg`) | — | the two new variants documented |
| R13 | `crates/agent/Cargo.toml` (macOS deps) | — | the `objc2-user-notifications` line with a `# platform::notifications (task 015)` comment; `objc2-foundation` comment gains `NSBundle` |

## Step-by-Step Instructions

1. Root `Cargo.toml`: add `objc2-user-notifications = { version = "0.3.2", default-features = false }`
   to `[workspace.dependencies]`; `crates/agent/Cargo.toml`: macOS dep with the features above,
   `objc2-foundation` + `"NSBundle"` (R13). `cargo` updates `Cargo.lock`.
2. `crates/core/src/reconnect/mod.rs`: `#[cfg(test)] pub(crate) const fn AttemptId::for_test`.
3. Write `crates/core/src/notify/tests.rs` first: T1, T2, T4, T6 (core), T8a, T9 (gate table),
   T11, T12, T12b, T14, T20, T21 (red: module missing).
4. `crates/core/src/notify/mod.rs`: module docs with tables R, W, T, G; `Event`, `Watch`,
   `NoticeKind`, `Notice` (manual `Debug`), `AuthAnswer`, `Gate`, `GateEffect`, `Notifier`.
   `crates/core/src/lib.rs`: `pub mod notify;` + R6; `crates/core/Cargo.toml` R7. Green.
5. `crates/agent/src/runtime/mod.rs`: `UiMsg::Notice`, `UiMsg::NoticeAuth` (R12).
6. `crates/agent/src/runtime/reconnect.rs`: `Watch` in `reconnect_driver`; per input: `before`,
   `step`, `run_effects`, `watch.step`, render with the name from `d.deps.profiles`, send
   `UiMsg::Notice` (a `false` send ends the driver like the view send); logs; R10.
7. `crates/agent/tests/support/notifier.rs`: `RecordingNotifier`.
8. Tests first: `reconnect_flow.rs` T3, T5, T7, T15, T17, T18, T19; `menu_flow.rs` T6 (app), T9,
   T13a, T13b, T16; add `notifier` to the four harnesses (red: compile error).
9. `crates/agent/src/ui/controller.rs`: `ControllerDeps.notifier`, `Gate`, the two `UiMsg` arms,
   `run_gate(effects)`; R11. Green.
10. `crates/agent/src/platform/notifications.rs` (`#[forbid(unsafe_code)]`): `MacNotifier`,
    `request_for`, completion blocks; `#[cfg(test)]` T8b, T10. `platform/mod.rs` declaration and
    `pub use`, R9; `lib.rs` re-export + R8.
11. `crates/agent/src/ui/tray.rs`: `notifier: Box::new(MacNotifier::new())`.
12. R4, R5 doc edits. R1–R3 are for the orchestrator (task doc is not edited by the implementer).
13. Quick-run evidence: lint + format + type check on touched files and the tests of the changed
    files through `make x CMD="..."`; `make security`; claims scan.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | Gn1 and Gn2 each have mechanism (by construction), invariant, threat line, allow-list and default branch; §8b is N/A in the task doc (not security_sensitive), Gn1 still tested by T11 |
| 2 Kinds | pass | closed lists: table R (5 rows, `None` otherwise), table W (6 rows, "every other input unchanged"), table T (4 kinds), `AuthAnswer` (4), `GateEffect` (3), table G (every (state, input) pair, no `_`), `GiveUpReason` (8, all in T4), `ExitReason` (5, all in T6), policy states (7: `run` = 5 of them, `Idle` / `GaveUp` not); kinds the task names (connected, lost, reconnected, failed; nothing for Disconnect, sleep, retry, Connecting) each map to rows; checked with `grep -n "pub enum" crates/core/src/reconnect/mod.rs crates/core/src/ipc/tunnel.rs` |
| 3 Locks | N/A — no lock | the `Watch` is owned by the driver task, the `Gate` by the controller; the only `Mutex` holds the one-shot authorization answer inside `MacNotifier` |
| 4 Tests | pass | every AC (6), §8 case (4 + 2 limits), §9b item (3), §13 line (7) and each new path (gate rows, no bundle, unknown Profile, stale `armed`, wake run) has a row; N/A rows carry a reason |
| 5 Known limits | pass | 10 entries; KL3–10 go to the task doc §8 through R2 |
| 6 Siblings | pass | searched `grep -rn "UNUserNotification\|NSUserNotification" crates` (none), `grep -rln "ControllerDeps {" crates` (5 sites), `grep -rn "DriverMsg::UserConnect" crates/agent/src` (controller `run` Connect and `prompt_connect`: both arm), `grep -rn "sink.send(UiMsg::" crates/agent/src` (the new variants have one sender each) |
| 7 Doc fixes | pass | searched `grep -rn -i "notif" docs/01-technical-specs README.md crates --include=*.rs --include=*.md --include=*.toml` (architecture.md:5 and :27, app.md:61-63, threat-model.md:31 "notifications actions" — no action is added, so unchanged; no README hit; the `crates` hits are `Condvar::notify_all` and 014's NSWorkspace text), `grep -n "Clicking a notice\|user connect fails\|Known limits" <task doc>` (lines 33, 41, 90-93), the module docs of the files changed (R6–R13) |
| 8 Outbound order | N/A — no outbound call or job | posting is a local OS call from in-memory values |
| 9 Stale text | pass | no open decision (D1–D9 are for plan review); round 1; Rust idioms only; this project has no API contract |
