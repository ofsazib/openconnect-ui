# 014 — review round 1 (plan re-check)

verdict: FAIL
mode: plan
pass_sha: 678f125 (plan fix 84bb2bd; wording 4cfc92d)

Scope (re-check):

- F1 and F2 against the plan's `## Plan fix` section and the policy / G3 / Table P / Table D / Known limit / Doc fix lines it changed;
- F3 and F4 as applied in 4cfc92d;
- notes (a)–(d).

Not re-reviewed: G1a–G1d, G2, the Helper machine table, the IPC tables, and Test Table rows that F1–F4 didn't touch.

I ran no build, test or probe. One read-only check of a third-party source was needed to verify the plan's note (a) claim: the objc2-foundation 0.3.2 sources in `~/.cargo/registry`.

Full gate not run, by policy (plan mode, run: quick).

## Earlier findings

| finding                                 | result                                                                                                                                                                                                                                                                                                      |
| --------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 late `State(Suspended)` after `Wake` | The original path is fixed: `asleep`, `Resuming`, and `AlreadyConnected` in a wake run is not a failure (T-F1a, T-F1b, T-F1e). The fix opened a sibling: G1 below                                                                                                                                           |
| F2 G3 deny-list; kinds open             | Fixed. G3 is an allow-list (`en` + 1..=3 digits) whose default branch is `Ignored` / `Invalid`. Table P covers all 16 v4 × v6 pairs, disjointly (checked). Table D is closed with no `_` arm. A first `NoPrimary` emits `Lost`. KL7 states the blind spots. T-F2a–d name the shapes from the earlier review |
| F3 [wording]                            | Applied: task §2 / §4c / §8b, architecture.md:23/26/65, R6b dropped, `adr_refs`. R3/R4/R4b remain for the build to apply. R4b's range is stale (G3 below)                                                                                                                                                   |
| F4 [wording]                            | Applied (`unknown_version_then_new_commands_start_nothing`)                                                                                                                                                                                                                                                 |
| note (a)                                | Not fixed. It rests on a false API claim: G2 below                                                                                                                                                                                                                                                          |
| note (b)                                | Fixed (`run_auth`, T-F1g)                                                                                                                                                                                                                                                                                   |
| note (c)                                | Fixed (KL4)                                                                                                                                                                                                                                                                                                 |
| note (d)                                | Fixed (R5)                                                                                                                                                                                                                                                                                                  |

## Findings (most severe first)

### G1 — A user's `Cancel reconnect` during `Resuming` (or during `Suspended`) is undone by the late `State(Suspended)`

Same class as r1 F1: a late Helper state overrides a newer event, here a user action instead of an OS event.

- Where: `014-log-plan.md` policy table.
  - Rows `Resuming | … Cancel (no marker) … | Idle` and `Suspended | Cancel | Idle (no marker)`.
  - The row `every state | State(Suspended{p, at}) while not asleep … (p, at) ≠ cancelled | wake_run(p)`.
  - The row `Idle, … | State(Suspended) while asleep | Suspended{p}`.
- **Path 1 (awake):**
  1. Wake while the Helper is `Disconnecting` → `Resuming{p}`. The menu shows the Attempting view with `Cancel reconnect`.
  2. The user clicks it → `Idle`, with no marker (KL10: wake runs have none). `user_stopped` is not set.
  3. The Helper finishes the teardown → `State(Suspended{p, at})` arrives, not asleep. `(p, at) ≠ cancelled` holds because `cancelled` is empty, so `wake_run(p)` starts and a `Connect` is sent. The user's Cancel is ignored.
- **Path 2 (asleep):** `Cancel` in `Suspended` before the Mac sleeps → `Idle`, then the late `State(Suspended)` while asleep → `Suspended{p}` again → `Wake` → resume.
- **Possible path 3 (redelivery):** if a `State(Suspended{p, at})` is delivered again (e.g. the current state first on a resubscribe) while the Helper is still `Suspended` (a wake run that sent no `Connect`: offline, no password, attempt_task error), the same row restarts the run. That resets `failures` and the budget and overrides `GaveUp`.
- What "fixed" looks like:
  - The policy remembers the suspend it handled or the user cancelled. For example, `suspend_seen: Option<(ProfileId, u64)>`, set by `Cancel` / `UserDisconnect` in `Suspended` / `Resuming` / a wake run, and by every `wake_run` started from a `State(Suspended{p, at})`.
  - A `State(Suspended{p, at})` that matches it, or that arrives after a user `Cancel` with no `at` yet known, gets no effect.
  - The marker clears when the Tunnel leaves `Suspended` (`Connecting` / `Idle` / `Exited`).
  - Add rows to T-F1d and new tests:
    - `cancel_in_resuming_then_late_suspended_stays_idle`: `Resuming` + `Cancel`, then `State(Suspended)` → `Idle`, no `Attempt`.
    - `cancel_in_suspended_then_late_suspended_stays_idle`: asleep, then `Wake` → no effect.
    - `duplicate_suspended_state_starts_one_run`: the same `(p, at)` twice while not asleep → one `Attempt`.
    - An Agent flow test: menu `Cancel reconnect` during a held suspend → no `Connect` frame.

| shape                                                                                       | result in the plan                                         |
| ------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| `Resuming` + `Cancel`, then `State(Suspended)`                                              | `wake_run`: `Connect` sent (user action lost)              |
| `Suspended` (asleep) + `Cancel`, then `State(Suspended)`, then `Wake`                       | re-parked, then resumed                                    |
| `GaveUp` from a wake run with the Helper still `Suspended`, `State(Suspended{p, at})` again | run restarted with a fresh budget                          |
| `Offline{p,1}` from a wake run, `State(Suspended{p, at})` again                             | run restarted (budget reset)                               |
| `Resuming` + `UserDisconnect`, then late state                                              | held (`user_stopped`; the Helper's Disconnect ends `Idle`) |

### G2 — Note (a)'s fix relies on an API that is `unsafe`: the power-observer test can't post the notifications under `#![forbid(unsafe_code)]`

- Where: the `## Plan fix` row "note (a)" and the Test Table row "OS event: real NSWorkspace observer". They say the names are built with `NSString::from_str` and posted with the safe `postNotificationName_object`, that the test root keeps `#![forbid(unsafe_code)]`, and that nothing test-only is exported.
- How I checked: in objc2-foundation 0.3.2, `src/generated/NSNotification.rs:163`, `NSNotificationCenter::postNotificationName_object` is `pub unsafe fn`, as is `postNotificationName_object_userInfo` (`:176`). The only safe post, `postNotification(&NSNotification)` (`:155`), needs an `NSNotification`. Every constructor of one is `unsafe` (`notificationWithName_object` `:94`, `initWithName_object_userInfo` `:65`). So the planned test can't compile, and the plan's own rule leaves no way to write it.
- Class: a guard (the app.md rule that `tests/*.rs` roots forbid `unsafe`) meets a plan claim that wasn't checked against the dependency.
- What "fixed" looks like (pick one and write it in the plan and in ADR 0007's R5 text):
  - Move the test into `platform/power.rs` as `#[cfg(test)] mod tests`, inside the module ADR 0007 allows. The block runs on the posting thread with queue `nil`, so no main thread is needed and the test runs on the normal harness. Each `unsafe` gets a one-call block with `// SAFETY:`. Drop `tests/power_observer.rs` and its `[[test]]` entry.
  - Or keep `tests/power_observer.rs` and export from `power.rs` a `#[doc(hidden)] pub fn post_for_test(event)`. That contradicts "nothing test-only exported" and adds an `unsafe` call to production code, so it's not recommended.

| shape                                                          | result                             |
| -------------------------------------------------------------- | ---------------------------------- |
| `postNotificationName_object`                                  | `unsafe fn`                        |
| `postNotificationName_object_userInfo`                         | `unsafe fn`                        |
| `postNotification` + `notificationWithName_object`             | constructor `unsafe`               |
| `postNotification` + `initWithName_object_userInfo`            | `unsafe`                           |
| `NSDistributedNotificationCenter::postNotificationName_object` | `unsafe fn` (and the wrong centre) |

### G3 — [wording] R4b and the self-review disagree on the Known-limit range

- `014-log-plan.md`, Doc fixes row R4b: "add Known limits 4–12 of this plan (orchestrator)" → "add Known limits 4–13 of this plan (orchestrator)". KL13 (`Resuming` bounded by the budget) was added by the plan fix. The self-review item 5 already says 4–13.

## Non-blocking notes

- accept: Rust `Instant` / tokio time on macOS doesn't advance during sleep. A debounce window or `Resuming` budget hint opened before sleep resumes after wake. The budget uses wall time (`dropped_at = wall`), so there's no give-up from sleep. Worth a comment in `netwatch` at build time.
- The plan fix's Self-review marked items 2 and 4 `pass`. G1 (a kind of `State(Suspended)`: duplicate or after a Cancel) and G2 (an unbuildable test row) show that both fail.

## Commands run

| command                                                                                                             | exit |
| ------------------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`; `git status -sb`; `git log --oneline -6`                                                        | 0    |
| `git show --stat 4cfc92d 84bb2bd`                                                                                   | 0    |
| `git diff 8c87417 4cfc92d -- docs/01-technical-specs <task doc>`                                                    | 0    |
| `grep -n "pub \(unsafe \)\?fn " objc2-foundation-0.3.2/src/generated/NSNotification.rs` (read-only, crate registry) | 0    |
