# 013 — review, round 1, plan re-check

verdict: FAIL
mode: plan
pass_sha: 2f6b4dff45e9dae58a10f9bdacfb1108ac4969f5

Scope: r1-plan F1–F3 (implementer's `## Plan fix`, 2f6b4df) and F4–F6 (orchestrator wording,
2322f64), plus anything those changes broke. Not re-reviewed: the parts of the plan the fix didn't
touch (they passed in `013-log-rev-r1-plan.md`). Plan mode: no source, tests, `make` or probes; 4.0
and `test-related` N/A.

## Earlier findings

| finding | status | evidence |
| --- | --- | --- |
| F1 pin enforced per caller | fixed, with W1 | `PinnedProfile` (private field, one fallible constructor) is the parameter type of `connect_frame`, `connect_task`, `attempt_task`; route = the conversion; R6 falls out (driver `Err` → `NoFingerprint`, T50); Settings Save `FingerprintPlan { Keep, Clear }` writes the stored pin at run time (T62), Pin-then-Save order tested (T49 b); continue-connect re-checks by type; G4 row with threat line, allow-list and the `compile_fail` test; Known limit 13 for other Helper clients |
| F2 alert state | fixed | `TrustState::Alerting{id, name, host, stored, presented}`; `on_alert` acts only there, no-op elsewhere; `busy()` true, so a second `Exited{Cert…}` is dropped; T15/T16/T17 extended (incl. `ShowDetails` in `Idle` → nothing) |
| F3 `Busy` consumers | fixed | `connect_task` → `Notice(HelperBusy)` (T63), `attempt_task` → `Failed(Unreachable)` counted and retried (T64), probe → `Notice(HelperBusy)` (T35); D23/D24 |
| F4 architecture.md:23 | fixed | 2322f64 line reads `…; Idle/Exited → Probing → Idle for a fingerprint probe), pure` |
| F5 R6 §2 / §6 | fixed | task doc §2 and §6 lines present, exact text |
| F6 012 hand-off | fixed | 012 §9b line present after line 119 |
| note N1 T29 sockets | done | `tunnel_e2e.rs` :: `ten_probes_on_ten_connections`, 10 real connections + barrier; Known limit 12 |
| note N2 probe not cancellable | done | Known limit 11 |

## Findings

### W1 — [wording] G4's "`connect_frame` is the Agent's one builder of `Request::Connect`" is a claim over an open set the compiler does not hold; §8b has no Guard 4 (items 1, 7)

- Where: `docs/03-backlog/tasks/p01-mvp/013-log-plan.md:251` (G4) and the agent `runtime/connect.rs` bullet ("is the only Agent function that builds `Request::Connect` … without the compiler refusing it").
- What: `PinnedProfile` holds by construction for every caller of `connect_frame` / `connect_task` / `attempt_task`, but `Request::Connect` is a public core variant taking a plain `ProfileWire`; new Agent code can still build it directly and compile. "The only builder" is cleared by neither a test nor a limit (general.md _Claims_). No code change needed: the 3 existing sites (connect.rs, reconnect.rs via `connect_frame`) are what the plan routes; state the limit.
- Fix (exact text):
  - Plan, Known limits, append: `14. \`Request::Connect\` stays a public core variant over \`ProfileWire\`; \`connect_frame\` is the one Agent builder today (connect.rs and reconnect.rs call it), but a new direct construction of \`Request::Connect\` in the Agent would compile; the reviewer checks it by reading.` And the D26 row: old `also Known limits 11–13 of this plan` → new `also Known limits 11–14 of this plan`.
  - Plan line 251, G4 "Does not" cell: old `Does not: another same-uid client talking to the Helper (Known limit 13).` → new `Does not: another same-uid client talking to the Helper (Known limit 13); a new Agent call site that builds \`Request::Connect\` directly instead of through \`connect_frame\` (Known limit 14).`
  - Plan agent `runtime/connect.rs` bullet: old `so no Agent caller (user connect, reconnect, 012's dialog connect, a future one) can send a \`Connect\` for a pinless Profile without the compiler refusing it.` → new `so no caller of \`connect_frame\`, \`connect_task\` or \`attempt_task\` (user connect, reconnect, 012's dialog connect) can pass a pinless Profile without the compiler refusing it (Known limit 14).`
  - Task doc §8b, append after the Guard 3 bullet: `- Guard 4, no pinless connect. Threat model: a Tunnel started on the system CA check alone (a pinless Profile reaching \`Connect\`, or a stale Settings Save wiping a just-stored pin). Refused: \`connect_frame\`, \`connect_task\` and \`attempt_task\` take a \`PinnedProfile\` (a Profile with a stored pin, by construction); a reconnect without a pin gives up with \`NoFingerprint\`; Settings Save writes the stored pin unless \`Clear\` was pressed.`
- Class: absolute claim ("the only") over an open set.

| shape | held by |
| --- | --- |
| user connect, pinless | type (T12, T61) |
| reconnect, pinless | type + `NoFingerprint` (T50) |
| 012 dialog connect via `connect_task` | type |
| Pin-then-stale-Save | `FingerprintPlan::Keep` (T49 b, T62) |
| new Agent code building `Request::Connect` directly | not held (needs Known limit 14) |
| other same-uid Helper client | not held (Known limit 13) |

## Notes (non-blocking)

- accept: `FingerprintPlan::Keep` also keeps the pin when the user edits the server URL in Settings; the next connect then shows the loud mismatch alert (never a silent accept), same as Known limit 8 for a duplicate.

## Commands run

| command | exit |
| --- | --- |
| `git pull` | 0 |
| `git log --oneline -5` | 0 |
| `git diff 3007e2a..HEAD` (stat, docs, plan) | 0 |
| `git rev-parse HEAD` | 0 |
| `grep -n` over plan and task doc | 0 |
