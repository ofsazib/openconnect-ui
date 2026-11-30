verdict: FAIL
mode: plan
pass_sha: 7b7fe4dff1560ac14b185b33f3e73f8ec88af563

# 030 — plan review, round 1, re-check

Scope: F1–F4 (plan fix cd96cac, `## Plan fix`), F5–F6 (wording, 6b0162e), task doc §8 limits 4
and 9 (7b7fe4d). Read: the plan in full at 7b7fe4d and `git diff e049772 7b7fe4d` of the task doc.
Not reviewed again: rows outside the plan fix that round 1 passed.

## Re-check of round-1 findings

| finding                 | result                                                                                                                                                                                         |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 blocking pool        | design fixed (D3 semaphore, 4 permits, acquired in the 2 s timeout, moved into the closure; siblings rows; limit 4). T37 has a red path. T38 has none → R1 below                               |
| F2 G3 fail-open         | fixed: six-API closed list, G3 restated, T17 exact sets, limit 9 in plan and task §8. D4 text still says two APIs → W1                                                                         |
| F3 threat line / limits | fixed: G1 threat line names limits 4, 7, 8; task §8 has 7 and 8 verbatim                                                                                                                       |
| F4 untested behaviour   | fixed: T40 (real `--version` line through `helper_team_line`, `version_line_for` from the policy), T39, T1 `Subscribe`/`Connect` rows with the Tunnel call count 0. T39's cell is garbled → W1 |
| F5 open decisions       | fixed (l.45 per-call parse, l.56 file split, l.94 one temp-listener fixture, Self-review row 9)                                                                                                |
| F6 doc fixes            | fixed (check-release.sh, lib.sh, sign.sh, README exact text; task §2 bullet applied)                                                                                                           |

## Findings

### R1 — T38 cannot fail: it has no red path for the F1 (b) property

- Where: `030-log-plan.md:138` (T38).
- What: T38 hangs 4 checks and asserts the Tunnel's `spawn_blocking(verify)` still returns. On
  tokio's default runtime (512 blocking threads), it returns whether or not the semaphore exists,
  so the test passes with the fix removed. Checklist item 4 requires both a red and a green
  assertion; a test that can't go red is not evidence for "the pool the Tunnel shares always has
  threads left" (l.67-69).
- Fixed looks like: T38 runs on a runtime built with
  `tokio::runtime::Builder::new_multi_thread().max_blocking_threads(5)`, opens 6 connections whose
  fakes block, then `tunnel.call(Connect)` (stub verify) → `Refused{OpenconnectUnavailable}` within
  `WAIT`, fake call count == 4. Red: without the semaphore, 5 hung checks fill the 5 blocking
  threads and the Connect does not return within `WAIT`.
- Class: a concurrency or bound test that runs where the bound is never reached.

| shape                                              | red path in plan?              |
| -------------------------------------------------- | ------------------------------ |
| T37 permit count (5th never calls the verifier)    | yes                            |
| T38 Tunnel verify with 4 hung, default pool        | no                             |
| T38 probe verify (`probe.rs:32`, "same pool path") | no                             |
| T12 hung check does not block a 2nd peer           | yes (B served while A pending) |
| T2 timeout                                         | yes                            |

### W1 — [wording] Stale D4 text and three table cells broken by unescaped `|`

- `030-log-plan.md:21` (D4): old "`clippy.toml` `disallowed-methods` bans
  `GuestAttributes::set_pid` and `disallowed-types` bans `nix::sys::socket::sockopt::LocalPeerPid`
  workspace-wide." → new "`clippy.toml` bans the six APIs of G3 (`disallowed-methods`:
  `GuestAttributes::set_pid`, `GuestAttributes::set_other`, `tokio::net::unix::UCred::pid`,
  `SecStaticCode::from_path`, `SecCode::path`; `disallowed-types`: `sockopt::LocalPeerPid`)
  workspace-wide."; and in its "why" cell old "plus a lint on the two pid APIs" → new "plus a lint
  on the six pid and path APIs (G3)".
- `030-log-plan.md:40`: the closure's `||` split the row into extra cells. Replace the cell text
  from "`timeout(acquire_owned permit, then spawn_blocking(move" through "only `Ok(Ok(Ok(())))`
passes)." with "`timeout(acquire_owned permit, then spawn_blocking(move \|\| { let _permit =
  permit; verify }))`; only `Ok(Ok(Ok(())))`passes)." and delete the stray`| |` cell.
- `030-log-plan.md:44`: same; new cell text "`handle`: peer_cred → uid policy (unchanged, log gains
  `check="uid"`) → `check_signature(&settings.signature, \|\| platform::peer_audit_token(&stream))` →
  on `Err(f)`: log (D9), send `Error{PeerRejected}`, return → then the read loop (unchanged).
  Docstring updated."
- `030-log-plan.md:139` (T39): new assertion cell "`start_with(.., Enforced(TESTTEAM01), \|_\|
Err(anyhow!("x")))` → `Err` whose text is `cannot build the code requirement: x`; the socket
  path and its managed dir are not created (`sockets_under(tmp) == 0`)."
- `030-log-plan.md:207`: old "Items 3–8 are in the task doc §8 (orchestrator, commit 6b0162e); its
  limit 4 says "N": the Doc fixes row below names 4. Item 9 goes to §8 through the orchestrator
  (implementers don't edit the task doc)." → new "Items 3–9 are in the task doc §8 (orchestrator,
  commits 6b0162e and 7b7fe4d)."; and the two Doc fixes rows at l.228-229 marked "(applied in
  7b7fe4d)".

## Non-blocking notes

- accept (build-time check, guard): clippy 0.1.100 reports a `disallowed-*` path that does not
  resolve; confirm each of the six paths resolves in `crates/helper` (no `allow-invalid`), else a
  misspelled entry passes T17 and lints nothing.

## Commands run

| command                                              | exit |
| ---------------------------------------------------- | ---- |
| `git pull --ff-only`                                 | 0    |
| `git log --oneline -5`                               | 0    |
| `git diff e049772 HEAD --stat`                       | 0    |
| `git diff e049772 HEAD -- <task doc>`                | 0    |
| `git show HEAD:clippy.toml`                          | 0    |
| `git show 6b0162e --stat`, `git show 7b7fe4d --stat` | 0    |
