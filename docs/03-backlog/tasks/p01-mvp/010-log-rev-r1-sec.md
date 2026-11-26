verdict: PASS
mode: security
pass_sha: 9dfb3e1be34207d5d0361a2d44ed86413e858d0b

# 010 — review round 1, security pass

Full gate not run, by policy; scoped to the diff. Run level `quick`: no preflight, baseline or test-related; 4.0 reuse check, 4.1 and 4.2 skipped in security mode (the normal review runs them).
Checks h, i and k only, on the guards (G1–G4), the secret path (Keychain → `Secret` → zeroized `Connect` frame) and the new log lines. Checks a–g were not reviewed here.

## Findings

None blocking.

## Probes (new; temporary files, deleted)

| probe                                                                                                                                          | result                                                                                                                                                                |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| G1 core: live `Exited{true}` after `UserDisconnect`                                                                                            | Idle, 0 effects                                                                                                                                                       |
| G1: after `Quit`                                                                                                                               | Idle                                                                                                                                                                  |
| G1: unknown id / `was_connected: false` / age 600 / `at: 0`                                                                                    | Idle each                                                                                                                                                             |
| G1: age 599 (boundary)                                                                                                                         | Waiting                                                                                                                                                               |
| G1: first state, `at: u64::MAX` (future)                                                                                                       | Waiting, age saturates to 0 (no underflow)                                                                                                                            |
| G1: first state, never-connected `AuthFailed`                                                                                                  | Idle                                                                                                                                                                  |
| G1: `UserDisconnect` → `Disconnecting` → `Idle` → `Exited{true}`                                                                               | Idle (`user_stopped` holds)                                                                                                                                           |
| G1: `UserDisconnect` then `Connecting{q}` (another connect) then `Exited{q, true}`                                                             | Waiting (by design: `Connecting` clears `user_stopped`)                                                                                                               |
| G3: an earlier attempt's outcome × Sent / AlreadyConnected / NoPassword / KeychainLocked / KeychainDenied / Failed(TaskEnded) during attempt 2 | each ignored; `Attempting{2, sent: false}` unchanged                                                                                                                  |
| G4 flow: Quit while attempt gated on the Keychain (controller alive)                                                                           | 0 `Connect` frames                                                                                                                                                    |
| G4 flow: Cancel during gated cookie attempt (cookie stored)                                                                                    | 0 frames                                                                                                                                                              |
| G4 flow: `Connecting{other}` during gated attempt (policy → Idle, no `CancelAttempt` per plan table)                                           | 1 frame sent (a real Helper refuses it `AlreadyConnected`); see note N1                                                                                               |
| Keychain `NotFound` / `Locked` / `AccessDenied` on attempt (planted name, user, server)                                                        | gives up with the right text, 0 frames, no planted value in logs                                                                                                      |
| Keychain `Other(-25300)`                                                                                                                       | counted failure, attempt 2, 0 frames, the status code not logged                                                                                                      |
| Resume with `Exited{CookieRejected, true}` and a stored cookie                                                                                 | attempt 1 is `Secret::Password`; `AuthFailed` → GaveUp; logs carry no password, cookie, user, server or name; transition lines have only event/from/to/attempt/reason |
| `make security`                                                                                                                                | pass (gitleaks, audit, deny, osv, semgrep)                                                                                                                            |

## Notes (non-blocking)

- N1 — accept: `Attempting` + another Tunnel's `Connecting`/`Connected`/`Disconnecting`/`Exited{q}` goes to `Idle` without `CancelAttempt` (plan table rows, effects "—"), so a still-reading attempt sends its `Connect` later. The Helper holds one Tunnel and refuses it `AlreadyConnected`; the secret is the attempt's own Profile's. Only another same-uid Helper client can cause it. Not a G4 bypass (G4 covers after `CancelAttempt`). Could later emit `CancelAttempt` on those rows; no task needed now.
- N2 — accept: task doc front-matter comment "no new guard, secret store or outbound call" — the plan adds four convention guards (G1–G4) and a new caller of the existing `Connect` path; it adds no secret store or new command. Wording only; the security classification still holds.

## Commands run

| command                                                                                                                                                                   | exit       |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| `git fetch origin`                                                                                                                                                        | 0          |
| `git diff origin/dev...HEAD` (stat, files)                                                                                                                                | 0          |
| `make x CMD="cargo test -p ocui-core --test zz_probe_010_sec -- --nocapture"` (temp probe)                                                                                | 0          |
| `make x CMD="cargo test -p agent --test zz_probe_010_sec probe_ -- --nocapture --test-threads=1"` (temp probe; resume probe first failed on missing pump in probe, fixed) | 101 then 0 |
| `make security`                                                                                                                                                           | 0          |
| `node scripts/claims-scan.mjs`                                                                                                                                            | 0          |
