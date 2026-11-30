verdict: PASS
mode: plan
pass_sha: d63afb5

# 023 — plan review, round 1, re-check

Scope: F1–F6 of `023-log-rev-r1-plan.md`; the orchestrator's wording edits (b3ed992) and the plan's
_Plan fix_ PF1–PF6 + KL12–KL15 (d63afb5). Plan mode: no tests, probes or `make` targets. Full gate
not run, by policy. Three read-only source spot checks (see Commands run): the old text of DF11 sites
and the `Effect` enum (PF2's closed match), and 022's `LAUNCH_DEADLINE` (PF4's `min(d, …)`).

## Finding by finding

| r1 finding                  | result  | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 join baseline            | fixed   | PF1: `SsidRead::{Read(Option<Ssid>), NotRead}`; a failed read (`timeout` / `task_failed` / `in_flight`) is not a reading and keeps verdict + baseline; `NotRead` clears the baseline, so an authorization change can't be a join; join = trusted(x) ∧ baseline `Some(prev)` ∧ `prev ≠ x` ∧ flag; `WAKE_GRACE` 10 s ignores `Read(None)` / `Lost`, with a read due at the grace's end. Each r1 shape has a row (PF1 shape table → T16, T41); KL14, KL15 state the trade-offs. Walked each table row against the six r1 shapes plus "list emptied then refilled on A" and "flag turned on while on A": no join from either. |
| F2 clamp deny-list          | fixed   | PF2 `kept_while_trusted`: exhaustive `match` with no `_`; `Effect` really has exactly `Attempt`, `CancelAttempt`, `RememberCancel` (`crates/core/src/reconnect/mod.rs:446-463`), so a new variant fails to compile. Notices / prompt read the clamped state (T42). T12 now asserts effects ⊆ {`CancelAttempt`, `RememberCancel`}.                                                                                                                                                                                                                                                                                         |
| F3 privacy by grep          | fixed   | PF3: `Ssid` field and `as_str` private to `ocui_core::trust` (compiler-enforced); text leaves only via `status_text`, `row_text`, `toml_string` (closed); T43 `compile_fail` doctest; KL12 states the rendered-`String` limit.                                                                                                                                                                                                                                                                                                                                                                                            |
| F4 launch `WaitingTrust`    | fixed   | PF4: `trust = Some(false)` from `new` for an empty list (022 path unchanged); `LAUNCH_TRUST_WAIT` 5 s, const-asserted > `WIFI_READ_TIMEOUT` 2 s (T44); deadline `min(d, now + 5 s)` with 022's `d` = `LAUNCH_DEADLINE` 60 s (`launch.rs:35`), so the 2 s start read can't hit it; boundary rows d − 1 ms / d in T10; KL13 + T41 for a failed start read.                                                                                                                                                                                                                                                                  |
| F5 test gaps                | fixed   | T40 (`CurrentSsid` 4 outcomes + dup / full), T36 rewritten as a parity table over link × click / prompt / Quit × view with `Connecting` → `Disconnect` and both skip reasons asserted, T6 rows for missing / unknown v2 keys and a wrong-typed flag.                                                                                                                                                                                                                                                                                                                                                                      |
| F6 normal (DF2, DF11, DF14) | fixed   | PF6 gives exact text; spot-checked old text of DF11 a (`reconnect.rs:88-92`), e (`launch.rs:9`), g (`settings_worker.rs:48`), h (`app_settings.rs:18`): match the source verbatim. DF11 e's table rows are given as "the PF4 table in the same form", acceptable since PF4 fully specifies them.                                                                                                                                                                                                                                                                                                                          |
| F6 wording (b3ed992)        | applied | task doc §2, AC7, §9b, §13 now name both plist keys and the entitlement; plan DF8, DF9, KL8, KL11, D10 line as given.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |

## Checklist (re-check)

| item           | result                                                                               |
| -------------- | ------------------------------------------------------------------------------------ |
| 1 guards       | pass — G4 (PF2) and G6 (PF3) by construction, default branch = the compiler          |
| 2 kinds        | pass — `SsidRead` (2), failed-read kinds (3), PF1 rows, launch rows, codec key kinds |
| 3 locks        | N/A — no lock; one `settings-worker` queue                                           |
| 4 test rows    | pass                                                                                 |
| 5 known limits | pass — KL1–KL15                                                                      |
| 6 siblings     | pass — controller `ReadCurrentSsid` named in KL8                                     |
| 7 doc fixes    | pass — DF1–DF14 exact; DF13 is the orchestrator's (see note)                         |
| 8 outbound     | N/A — only 009's existing `Disconnect`                                               |
| 9 stale text   | pass                                                                                 |

## Non-blocking notes

- orchestrator action (not a finding): DF13 is not yet applied to the task doc — AC5 still reads "or with no SSID, nothing is treated as trusted and the Settings note shows" and §8 has KL1–2 only. Apply DF13 as written (AC5 new text; append plan Known limits 3–15 verbatim to §8) before the build review, or the normal review will read AC5 as unmet.
- accept: T43's `compile_fail` doctest compiles as an outside crate, so it shows `as_str` is not public outside `ocui-core`; module privacy inside the crate holds by construction (a private `fn`), not by the test. Consider `pub(crate)` for `status_text` / `row_text` / `toml_string` (all callers are in `ocui-core`), which narrows KL12 to the view `String`s.
- accept: after a failed start read the report carries `NotDetermined`, so with Location really `Denied` the Settings note waits for the next successful read; KL13 covers the trust side only — consider a line in KL13.
- accept (KL15): a CoreWLAN read stuck for good keeps every later read `in_flight`, so the hold stays until restart; convenience feature (KL1), stated.

## Commands run

| command                                                                                                                    | exit |
| -------------------------------------------------------------------------------------------------------------------------- | ---- |
| `git pull --ff-only`                                                                                                       | 0    |
| `git log --oneline -4` / `git show --stat`                                                                                 | 0    |
| `git diff ad49582 b3ed992 -- <task doc>`                                                                                   | 0    |
| `sed -n` on `reconnect.rs:88-92`, `app_settings.rs:18`, `launch.rs:9`, `settings_worker.rs:48`, `reconnect/mod.rs:440-470` | 0    |
| `grep LAUNCH_DEADLINE crates/core/src/launch.rs`; 022 task doc grep                                                        | 0    |
