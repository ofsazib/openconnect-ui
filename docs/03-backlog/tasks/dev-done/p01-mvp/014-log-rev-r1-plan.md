# 014 — review round 1 (plan)

verdict: FAIL
mode: plan
pass_sha: 8c87417bd8a852728d09d853076b4fcb2d0614a5

Scope: the plan in `014-log-plan.md` at 8c87417 (unchanged at HEAD aa29b6b), the task doc, spec §F5,
tech spec §3, app.md _Privileged helper and IPC_ and _Rust baseline_, general.md _Claims and
guards_, architecture.md, threat-model.md, ADR 0001/0005/0006 and the ADR README. I ran no build, test or
probe (plan mode). I grepped one line in `crates/core/src/tunnel.rs:260` to confirm
today's reply to `Connect` during `Stopping` (`AlreadyConnected`), because F1 depends on it.
Full gate not run, by policy (plan mode, run: quick).

## Checklist

| item                              | result                                                                                                                               |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| 1 Threat model and refusal shapes | FAIL: G3 is fail-open against its own invariant (F2). G1a–G1d and G2 hold                                                            |
| 2 Kinds per classification rule   | FAIL: `PathSample` / `Debounce` kinds are not a closed list. The policy is missing the `State(Suspended)`-after-`Wake` kind (F1, F2) |
| 3 Locks and lock order            | N/A: no lock. The Helper actor and the Agent driver are single-owner. `SystemSink` is an unbounded sender                            |
| 4 AC → test rows                  | pass, except one unnamed test (F4) and the missing F1 row                                                                            |
| 5 Known limits                    | FAIL for the F1 path: KL6 covers only a missed `DidWake`. Nothing states this deterministic stuck path                               |
| 6 Siblings                        | FAIL: the wake `Connect` that reaches a Helper still in `Stopping{Hup}` (sibling of the wake run) is not listed (F1)                 |
| 7 Doc fixes                       | FAIL [wording]: sites missing or mislabelled (F3)                                                                                    |
| 8 Outbound order                  | FAIL for the wake `Connect` sent before the Helper finished the suspend (F1). Suspend and Kick are otherwise fine                    |
| 9 Known traps / stale text        | pass                                                                                                                                 |

The plan's self-review marked items 2, 5, 6 and 7 `pass`. F1, F2 and F3 show that each of them fails.

## Decisions

| #                                                       | verdict          | condition                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1 `Refused{Busy}`                                      | accept           | Matches app.md's `Refused` rule. Doc sites are in F3                                                                                                                                                                                                                                                                                                                         |
| D2 policy `Sleep` input, `Suspended` / `Offline` states | accept the shape | The transitions have the F1 defect                                                                                                                                                                                                                                                                                                                                           |
| D3 `Waiting for network — <name>` line                  | accept           | Also needs the task §2 Menu bullet (F3)                                                                                                                                                                                                                                                                                                                                      |
| D4 `unsafe` in `platform/power.rs`, ADR 0007            | accept           | objc2-foundation's observer API is `unsafe fn`, and IOKit power callbacks would be unsafe FFI too. Conditions: don't edit ADR 0006 (F3); ADR 0007 lists IOKit `IORegisterForSystemPower` as a rejected alternative (it can delay sleep, NSWorkspace can't); `tests/power_observer.rs` keeps `#![forbid(unsafe_code)]` (build the names with `NSString::from_str`, see notes) |
| D5 `Disconnect` while `Suspended` → `Idle`, no logoff   | accept           | KL4 states it. The text belongs in the §2 `Suspend` bullet, not the policy bullet (F3)                                                                                                                                                                                                                                                                                       |
| D6 `Kick` on `NetworkBack` while `Connected`            | accept           | Same command, same rate limit                                                                                                                                                                                                                                                                                                                                                |

## Findings (most severe first)

### F1 — A `State(Suspended)` that arrives after `Wake` parks the policy in `Suspended` for good, and the wake attempt can hit a Helper that is still suspending

- Where: plan policy table rows 81 and 83/84 (`014-log-plan.md:81`, `:83`), probe row `:215`, Known limit 3 (`:254`).
- What's wrong: KL3 (and task §8 KL3) says the Mac may sleep before the SIGHUP teardown ends. On
  wake the Helper is still `Stopping{Hup}`. The sequence is:
  1. `Sleep` → policy `Suspended{p}`.
  2. `Wake` → `wake_run` → `Attempting{p,1}`. The `Connect` reaches a Helper in `Stopping` and gets
     `Refused{AlreadyConnected}` (today's arm, `core/tunnel.rs:260`), which counts as a failure.
  3. The teardown ends → `State(Suspended)`, not `first` → row 81 → `Suspended{p}` (with
     `CancelAttempt` from `Attempting`).
  4. No second `Wake` comes. The menu stays at "Paused for sleep" until the user acts.

  A short sleep (lid closed and reopened within 5 s) gives the same result. The probe
  `wake_before_suspended_state_still_resumes` checks only step 2, so it passes on this defect.

- Class: the policy treats a late Helper state as newer than an OS event that came after it (event ordering across two sources).
- What "fixed" looks like:
  - The policy records whether a `Wake` has arrived since the last `Sleep` (e.g. `awake: bool`, or the wake wall time).
  - Row 81 applies only while asleep. A `State(Suspended)` after a `Wake` → `wake_run(p)` (attempt now).
  - `wake_run` doesn't send `Connect` while the last Tunnel state is `Disconnecting` (a suspend in flight). It waits for `Suspended`/`Idle`/`Exited`.
  - A `Connect` refused `AlreadyConnected` in a wake run is not a failure.
  - Add Test Table rows with red/green assertions and a probe-matrix row.

| shape                                                                                                | result in the plan                                                                                 |
| ---------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Wake, then `State(Disconnecting)`, then `State(Suspended)`                                           | stuck in `Suspended` (row 81)                                                                      |
| Wake while `Attempting{1}` gets `AlreadyConnected`                                                   | failure counted, then stuck                                                                        |
| Short sleep (< `SIGHUP_WAIT`) with the fake `ignore-hup`                                             | `Suspended` arrives after `Wake`, stuck                                                            |
| `State(Suspended)` with no `Sleep` seen (missed will-sleep, or another same-UID peer sent `Suspend`) | `Suspended{p}` until a `Wake` that may never come. Not stated (KL6 covers only a missed `DidWake`) |
| Wake, then the Helper restarts mid-teardown (`Idle`)                                                 | handled (row 86 / wake run)                                                                        |

### F2 — G3's feedback-loop guard is a deny-list, and the `PathSample` / `Debounce` kinds are not a closed list

- Where: `014-log-plan.md:33` (netwatch), `:136` (G3), KL7 `:258`.
- What's wrong:
  - **Fail-open guard.** G3 states the invariant "tunnel interfaces never trigger a `Kick`", but the mechanism rejects only the
    prefixes `utun`, `ppp`, `ipsec`. Every other valid name passes, including other tunnel or virtual interfaces
    (`tun*`/`tap*` from tuntaposx, `gif*`, `stf*`, `feth*`). general.md _Guards_ rule 5 and
    _Claims_ require the invariant to be by construction or reworded to the closed list it covers.
  - **Types disagree.** `PathSample(Option<Primary>)` (`:33`) doesn't match the `PathSample::Invalid` and `Ignored`
    variants that G3 uses (`:136`).
  - **No outcome table for the `Debounce`.** Missing outcomes:
    - what `Ignored` and `Invalid` do to the baseline;
    - what a first sample of `None` emits. If the Agent starts offline, `offline_since` is never set, so `Wake` attempts at once, against AC6;
    - what `A→B→A` and `A→None→A` within one window emit;
    - how a missing or unparseable `Router` is handled;
    - IPv4 and IPv6 primaries that disagree (one is `utun`, the other is `en0`);
    - a change on IPv6 only.
- Class: a classification rule without a closed kinds list (checklist item 2), and a deny-list guard (rule 5).
- What "fixed" looks like:
  - Give G3 a closed allow-list with what each kind yields: physical kinds pass, everything else → `Ignored`. Or reword the invariant to "a primary interface named `utun*`, `ppp*` or `ipsec*` never triggers a `Kick`" and add the others to KL7.
  - Make the `PathSample` enum match its kinds.
  - Add a `Debounce` table: (baseline, samples in window) → event, with an unlisted kind → no event.
  - Add rows to `path_sample_parse_table` and `debounce_merges_within_window_boundaries` for each kind above.

| shape                                    | result in the plan                         |
| ---------------------------------------- | ------------------------------------------ |
| primary `tap0` / `gif0` / `feth0`        | passes as physical: `Changed` → `Kick`     |
| first sample `None` at start             | unstated (no `Lost` → AC6 broken at start) |
| `en0` → `en1` → `en0` within 2 s         | unstated                                   |
| `Router` value unparseable               | unstated                                   |
| IPv4 primary `utun3`, IPv6 primary `en0` | unstated                                   |

### F3 — [wording] Doc fixes: missing sites, a wrong site label, and an ADR edit the ADR rules forbid

Exact replacements:

- **R1 has the wrong site.** The text "replies `Busy` to the rest" is in task §8b (Guard 1), not in §2. The R1 row
  should read: task doc §8b Guard 1: "replies `Busy` to the rest" → "replies `Refused { error: Busy }` to the rest".
- **Task §2 `Kick {}` bullet:**
  "reply `Kicked`. Otherwise → `NotConnected`." →
  "reply `Kicked`; a second `Kick` within 2 s of the last SIGUSR2 → `Refused { error: Busy }`. Otherwise → `NotConnected`."
- **Task §4c Processes and IPC:**
  "replies `Suspended { how }`, `Kicked`;" →
  "replies `Suspended { how }`, `Kicked`, `Refused { error: Busy }`;"
- **Task §2 Menu bullet (D3):**
  "- Menu (009): `Suspended` shows the disconnected icon and status `Paused for sleep — <name>`." →
  "- Menu (009): `Suspended` (Tunnel or policy) shows the disconnected icon and status `Paused for sleep — <name>`; policy `Offline` shows the reconnecting icon and status `Waiting for network — <name>`."
- **D5 placement.** Drop "; `Disconnect` while `Suspended` → `Idle`" from R3. Instead, after "While `Idle`/`Exited` → `NotConnected`." in the §2 `Suspend {}`
  bullet, add: "While `Suspended`: `Disconnect` → `Idle`, reply `Disconnected { how: Clean }`, no signal (Known limit 4)."
- **`docs/01-technical-specs/01-architecture/architecture.md:23`:**
  "(Idle → Starting → Running → Stopping → Exited/Idle), pure" →
  "(Idle → Starting → Running → Stopping → Exited/Idle/Suspended; Suspended → Starting or Idle), pure"
- **`architecture.md:26`:**
  "ports/ traits: Notifier, NetworkEvents, PowerEvents, TunnelRunner, Clock" →
  "ports/ traits: Notifier, TunnelRunner, Clock (sleep/wake and network change: the Agent's `runtime::system::SystemMonitor`, task 014)"
- **`architecture.md:65-66`:**
  "network change and sleep/wake arrive through `NetworkEvents` / `PowerEvents` and feed the Reconnect policy as messages." →
  "network change and sleep/wake arrive through the Agent's `runtime::system::SystemMonitor` port (adapters `platform::power`, `platform::network`) and feed the Reconnect policy driver as `SystemEvent` messages (task 014)."
- **R6b breaks the ADR rules.** `decisions/README.md` _Rules_ says a record is never rewritten, and ADR 0006 didn't edit
  ADR 0005 (its consequence lives in 0006). Drop R6b. Add to ADR 0007's Consequences:
  "ADR 0006's "`unsafe` is allowed in `crates/agent/src/platform/login_item.rs` only" now reads "in `platform/login_item.rs` and `platform/power.rs` only"; its decision is otherwise unchanged."
- **Task front matter (the task must honour 0006 and 0007):** `adr_refs: [0001]` → `adr_refs: [0001, 0006, 0007]`.

### F4 — [wording] The unknown-version row names no test

- Where: `014-log-plan.md:175`: "`v1_client_cannot_connect` style for v1 `Hello` then `Kick`".
- Fix: change it to "H `tests/tunnel_e2e.rs::unknown_version_then_new_commands_start_nothing` (v1 `Hello`, then `Suspend` / `Kick`: `Error{UnsupportedVersion}`, closed, fake records nothing)".

## Non-blocking notes

- accept: KL3 / FR-RECON-003. NSWorkspace will-sleep doesn't delay sleep, so "disconnect cleanly before sleep" is best effort. The task chose this. ADR 0007 should name `IORegisterForSystemPower` + `IOAllowPowerChange` as the rejected alternative and give a revisit trigger (QA sees VPN routes left after wake).
- accept (guard): `tests/power_observer.rs` must keep `#![forbid(unsafe_code)]`. The notification names are extern statics (unsafe to read), so build them with `NSString::from_str("NSWorkspaceWillSleepNotification")` / `"NSWorkspaceDidWakeNotification"` or post through a safe fn in `power.rs`. The plan should say which.
- defer (this task's build): `Waiting{p,n}` + `NetworkChanged` and `Offline` + `NetworkBack` reset the stage to `CookieFirst`. After a `CookieRejected` the run should keep `Password` and not retry a cookie the keeper may not have deleted yet. Keep the run's current stage, or assert the cookie is gone.
- accept: D5 / `Stopping{Hup}` + `Disconnect` → SIGINT. Whether real openconnect logs off after SIGHUP has already started its detach isn't verified (fake only). Add it to KL4.

## Commands run

| command                                                                           | exit |
| --------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                | 0    |
| `git diff origin/dev...HEAD --stat`                                               | 0    |
| `git ls-files crates/core/src crates/agent/src/runtime crates/agent/src/platform` | 0    |
| `git grep -n "Refused\|AlreadyConnected" -- crates/core/src/tunnel.rs`            | 0    |
| `git grep -ln "Notifier\|notify" -- crates`                                       | 0    |
| `git show --stat aa29b6b`; `git diff 8c87417 HEAD -- 014-log-plan.md`             | 0    |
