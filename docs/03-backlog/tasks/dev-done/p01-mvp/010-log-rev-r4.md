verdict: PASS (scoped)
mode: scoped
pass_sha: fa11cb2

# 010 review, round 4 (scoped: r3 F1)

I did not run the full gate, by policy. The review is scoped to the diff via the new and changed tests. This is `run: quick`, so 4.2 `test-related` was skipped by the spawn rule. Diff reviewed: `git diff a334759..fa11cb2` (fix 379e845, logs, task doc Known limits 12 and 13).

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## 4.1 New and changed tests

| run | result |
| --- | --- |
| `cargo fmt --all --check` | 0 |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | 0 |
| agent + core `binary(reconnect_flow) \| test(reconnect::) \| binary(settings_flow) \| binary(menu_flow)` | 63 passed (T8b, T27 4×16, T20m) |
| `make security` | all scanners passed |
| `node scripts/claims-scan.mjs` | 137 lines, all under `docs/03-backlog/` |

Plan check (Fix Round 4): built as planned.
- Core `Input::ProfileGone(id)` goes to `stop(Why::ProfileGone, false)`. From `Waiting` that gives `Idle` with no effects. From `Attempting` it gives `Idle` plus `CancelAttempt`. It writes no marker and leaves `user_stopped` unchanged. Any other state or id does nothing.
- The driver feeds `ProfileGone` only when the new list lacks `policy_profile(policy.state())`. Any other list change still skips the policy step.
- The module-doc table gained two rows, and they match the code.

Check b (fix round): r3 F1's `needs permanent test` probe is now T20m row "deleted while waiting". It asserts the view is `None`, no `Reconnecting` or `gave up` text appears, and 0 Connect frames are sent over 10 minutes, which is what the probe asserted. Every row of the r3 sibling table has a T20m row or a T8b/T27 row: waiting delete, attempting delete, rename, server edit, other-Profile delete, delete after GaveUp. All of them ran green.

Class sweep (imp log): finding → class ("driver state keyed by a Profile id, changed by Settings at run time") → siblings checked (`Waiting`/`Attempting.profile_id`, `run_drop`/`cancelled`, `last`, `deps.profiles`) → tests. Present.

## Findings

None.

## Probes (new; temporary copy of the reconnect_flow harness, deleted)

| probe | result |
| --- | --- |
| delete while waiting, then a late `Connected` + `Exited{was_connected: true}` for the deleted Profile | no restart (unknown Profile), view `None`, 0 Connect over 10 min (pass) |
| the same delete delivered twice (second `Profiles` without the Profile) | no-op, view `None`, 0 Connect (pass) |
| delete during the immediate password attempt after `CookieRejected` | view `None`, 2 Connect (the cookie attempt and the password attempt already sent), none after over 10 min (pass) |
| delete another Profile while waiting | still waiting, Connect of the own Profile (T20m, pass) |
| delete after `GaveUp` | give-up kept, 0 Connect (T20m, pass) |
| rename while waiting | status shows the new name (T20m, pass) |

## Not reviewed (scoped)

Everything outside r3 F1 and its siblings: the r3 marker fix (passed in r3), the merge resolution, and the rest of the task.

## Notes (non-blocking)

- N1 accept: a `ProfileGone` attempt whose frame is already written leaves that Tunnel running. This is the same in-flight behaviour as Known limit 5.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git diff a334759..HEAD`, `git show 379e845` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc <010 doc>` | 1 (reuse: no) |
| `make x CMD="cargo fmt --all --check"` | 0 |
| `make x CMD="cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"` | 0 |
| `make x CMD="cargo nextest run -p agent -p ocui-core --all-features --locked -E '<filter above>'"` | 0 (63 passed) |
| `make x CMD="cargo nextest run -p agent --test zz_probe_010r4 ..."` (temporary probe; first run failed on the probe's own missing `pump_exited`, fixed) | 0 |
| `make security` | 0 |
| `node scripts/claims-scan.mjs` | 0 |
