verdict: PASS
mode: plan
pass_sha: 6819df9e36a2d45a93ec97045e67f0794c046206

# 020 — plan review, round 1, re-check

Scope: findings 1–7 of `020-log-rev-r1-plan.md`: wording 3, 4, 6, 7 (orchestrator, 5ef5868),
normal 1, 2, 5 (implementer, 6819df9, plan `## Plan fix`), and whatever those lines changed.
I read `git diff b7581e5 6819df9` of `020-log-plan.md`, plus the merged task docs 009, 010 and 021
(Quit and menu enablement, auto-connect siblings) and the workspace `Cargo.toml` / core
`[features]` (resolver, feature precedent). Not re-reviewed: plan parts the fixes didn't touch
(ruled on in round 1). 4.0–4.2: N/A in plan mode; full gate not run, by policy.

## Findings re-checked

| finding | result | evidence |
| --- | --- | --- |
| 1 Quit during sign-in | fixed | `KillCell` (register after launch; `close()` kills now, or kills at register if the child comes later); `Effect::Exit` and `Controller::shutdown()` close the cell before they return; G6 with threat line and limit; T44 a/b/c (kill count 1 before runtime shutdown, zero frames), T44c late register; N/A row for the Tunnel-only quit kinds holds (009: Profile items are enabled only when idle, so no sign-in starts beside a Tunnel; both kinds still end in `Effect::Exit`); Known limit 15 (SIGKILL / crash); app.md and controller doc rows widened |
| 2 T27 vs G5 | fixed | T27, T27b in `tests/sso_flow.rs` with a counting fake `ControllerDeps.launcher`, `launch` count 0; new T27c (014 wake) and T27d (014 network change); 015 click N/A (no click handler); G5's test column now matches |
| 3 [wording] Doc fixes | applied | rows for §2 step 2 / step 4, §8b Guard 2, AC1, AC5, §2 Settings, §2 Reconnect, controller docs; text matches round 1 |
| 4 [wording] Known limits | applied | items 12–15; the §8 row says 4–15 with `(Dn)` removed |
| 5 routing default | fixed | exhaustive `match connect_kind(Auth, Protocol)` (`Password` / `Sso` / `Refused`); `Sso` that fails `try_from` and `Refused` both give `Failed`, `sso_refused`, no Keychain read, no frame; T35 row via `with_auth_unchecked`, T35a over all 14 pairs; `test-builders` follows the `test-counters` precedent (resolver 3 keeps dev-dependency features out of the binaries); Doc fixes rows for core `Cargo.toml` and app.md _Tests_ |
| 6 [wording] MFA N/A row | applied | Test table row present |
| 7 [wording] 018 OTP sibling | applied | Siblings row present |

Checks against the changed lines: item 3 (Locks): one new lock, `KillCell`'s `Mutex`, held only
for a flag + `Option` swap and a non-blocking kill, no other lock taken while held, writers named
(`sso_task` register, main-thread close): pass. Item 8: a refused route makes zero external
writes: pass. Item 9: no stale text: pass.

## Non-blocking notes

- accept, flag (process lifetime): a narrow window remains between `launch`'s spawn returning on
  the blocking pool and `sso_task`'s `register`. A Quit in that window counts on runtime shutdown
  dropping the blocking task's `SignInChild` output (whose `Drop` kills it). The normal review should
  check the exit path drops the runtime with no timeout shorter than `launch`, or the build can
  pass the `KillCell` into `launch` and register under its lock right after the spawn (refusing to
  spawn once `closed`).
- accept: the refused route (F5, unreachable through parse) reuses `Failed`, which posts the
  `Helper not running` text (D10); misleading but unreachable with a parsed Profile.
- defer to 022 (connect on launch per Profile): a launch-time auto-connect of an SSO Profile must
  not start a browser without a click; 022 should route SSO Profiles the way G5 does.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git log --oneline -5` | 0 |
| `git show --stat 5ef5868 6819df9` | 0 |
| `git diff b7581e5 6819df9 -- <task doc> <plan>` | 0 |
