verdict: FAIL
mode: plan
pass_sha: e3d5962

# 010 plan review, round 1

Read: task doc, `010-log-plan.md` (e3d5962), the spec's §F5, register rows FR-RECON-002/004 and gaps 4–6,
`general.md` → _Claims and guards_. Plan mode: no source, tests, `make` or probes; full gate not run, by policy.
Reuse check (4.0) N/A: plan mode.

## Rulings

| #   | ruling                                                                                                                                                                          |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R1  | accept as built                                                                                                                                                                 |
| R2  | accept as built. Note: `gave up after 0 attempts` (give-at-once reason in the drop itself) reads oddly; optional: at n = 0 show `Error: <text>` with no suffix (then a T13 row) |
| R3  | accept as built (closed table; D3 below should put the texts in the task doc itself, not point to a log)                                                                        |
| R4  | accept as built                                                                                                                                                                 |
| R5  | accept as built (Known limit 4)                                                                                                                                                 |
| R6  | accept as built; every `wall − x` uses `saturating_sub` (the future-`at` and wall-set-back rows in T5/T9 must cover it)                                                         |
| R7  | **not accepted as written**: see F1                                                                                                                                             |
| R8  | accept as built; see F4 for the Waiting→Attempting race                                                                                                                         |
| R9  | accept as built                                                                                                                                                                 |
| R10 | accept, subject to F2 (what the keeper does on a connect the policy makes)                                                                                                      |

## Findings (most severe first)

### F1 — Resume can't tell an unexpected `Exited` from a never-connected or user-caused one (item 2, kinds; item 5)

- Where: plan R7, transition-table row 2 (`first`, `Exited{p, r, at}`, `known`, age < 600), T9, T19.
- What's wrong: the resume rule classifies the first `Exited` only by reason and age. AC7 names two
  `Exited` kinds that must not start the policy: from a user-started connect that never reached
  `Connected` (Helper `Starting{failed}` → `Exited`) and after a user Disconnect (the T18 race). On
  Agent start both look the same as an `Exited` from `Running`, so the plan resumes them: a first
  connect to an unreachable gateway, then an Agent restart within 10 min → the policy reconnects a
  Profile that never connected; a wrong password at first connect → `Error: authentication failed —
gave up after 0 attempts` in place of 009's error-only row. The plan's kind list and Known limits list neither.
- Fixed looks like: either (a) the wire carries it: the Helper machine knows which transition made
  `Exited` (`Running` vs `Starting{failed}`), so `Exited` gains e.g. `was_connected: bool` alongside
  `at` (IPC v2 unreleased), and row 2 requires it to be true; the user-Disconnect race stays a stated known limit; or (b) a ruling plus Known
  limit 9 written where the claim is (task doc §8 and AC8), naming both kinds. Either way: R7 lists
  the kinds with what each gives, T9/T19 gain a row per kind, and §2 / AC8 say what happens.
- Class: a classification rule missing input kinds the task doc names.

| shape (first state on Agent start, age < 600)                            | plan result                                            |
| ------------------------------------------------------------------------ | ------------------------------------------------------ |
| `Exited{Exited{code}}` from `Running`                                    | resumes (correct)                                      |
| `Exited{Exited{code}}` from `Starting{failed}` (never connected)         | resumes (AC7 says no policy)                           |
| `Exited{AuthFailed}` from `Starting{failed}` (user's wrong password)     | `GaveUp(AuthFailed, 0)` text, not 009's error-only row |
| `Exited` after a user Disconnect that raced the drop, then Agent restart | resumes against the user's Disconnect                  |
| `Exited{CookieRejected}` from a never-connected user connect             | immediate password attempt                             |
| `Exited` after Quit-with-disconnect raced the drop                       | resumes                                                |

### F2 — Sibling unstated: the cookie keeper's reaction to a connect the policy makes (item 6)

- Where: R10 ("An attempt doesn't send the keeper's `UserConnect`"), _Siblings_ table.
- What's wrong: register gap 4 says the cookie is captured (`--printcookie`) and kept until rejected
  or the user disconnects; the keeper is the writer of that Keychain item. The plan skips the keeper's
  `UserConnect` for attempts but never says what `UserConnect` does in the keeper, or whether a
  password reconnect still captures and stores the fresh cookie. If the keeper needs `UserConnect` to
  arm capture, or to clear its user-disconnected state, every reconnect after a cookie rejection stays
  password-only and FR-RECON-002's "cookie first" quietly stops working after the first rejection.
- Fixed looks like: a _Siblings_ row for the keeper's `UserConnect` / capture path saying what it does
  and why an attempt does or doesn't send it, plus a test row (T16 extension: after the password
  reconnect reaches `Connected` with a printed cookie, the store holds the new cookie, and the next drop's
  attempt 1 is `Secret::Cookie`).

| sibling shape                                                             | in plan?                             |
| ------------------------------------------------------------------------- | ------------------------------------ |
| keeper `UserConnect` on a user Connect                                    | named only as "not sent by attempts" |
| keeper cookie capture after a policy-made `Connected`                     | missing                              |
| keeper `UserDisconnect` deletes cookie (user Disconnect during `Waiting`) | listed (row 2)                       |
| keeper `Rejected` delete vs the password attempt                          | listed (R10)                         |
| keeper state after Agent restart + resume                                 | missing                              |

### F3 — Outbound-order claim not asserted by its named test (item 4 / item 8)

- Where: _Outbound order_ says "a read or encode failure → zero writes (T25: an encode/read failure
  opens no socket)"; T25's row asserts only the outcome mapping and the drop guard.
- Fixed looks like: T25's assertion column gains "Keychain read error (each kind) → the fake Helper sees
  0 connections"; or T3b gains it. The claim must name a row that asserts it.

### F4 — [wording] Known limit 5 misses the Waiting→Attempting race with a user Connect (items 5, 6)

- Where: `010-log-plan.md` Known limits item 5 and D2.
- What's wrong: R8 enables other Profiles while `Waiting`. A user Connect of Profile B can reach the
  driver after the timer already fired and the attempt wrote its frame; `CancelAttempt` then is too late
  and B's Connect gets 009's `AlreadyConnected` error. Same effect as the stated Cancel case, not listed.
- Replacement (plan Known limits 5, carried by D2): old `5. \`Cancel reconnect\` while an attempt's frame is already written leaves that Tunnel running: it is not torn down; if it connects, the menu shows it connected (the user can Disconnect).`→ new`5. \`Cancel reconnect\`, or a user Connect of another Profile, that reaches the Reconnect policy driver after an attempt's frame is written leaves that attempt's Tunnel running: it is not torn down; if it connects, the menu shows it connected (the user can Disconnect), and the other Profile's Connect gets 009's \`AlreadyConnected\` error.`

### F5 — [wording] No doc fix for task doc §2 resume line, which the plan changes (item 7)

- Where: task doc §2 "Resume on Agent start: … the policy resumes (cookie first)." Plan R7 resumes
  `CookieRejected` with the password and gives up at once on `AuthFailed`/`CertUntrusted`/`CertMismatch`.
- Add D10: `docs/03-backlog/tasks/p01-mvp/010-reconnect-policy-with-backoff-session-cookie-first-and-give-up.md` §2, old
  `Profile within the 10-minute budget, the policy resumes (cookie first).` → new
  `Profile within the 10-minute budget, the policy resumes with the live-drop reason table: a network exit waits 2 s and tries the cookie first, \`CookieRejected\` tries the password at once, \`AuthFailed\`/\`CertUntrusted\`/\`CertMismatch\` give up at once.`
  (Adjust to F1's outcome.)

### F6 — [wording] D3 points the task doc at a log; D5 has no exact text (item 7)

- D3 new text → `the give-up text after GaveUp: \`Error: <text> — gave up after <n> attempts\` (\`1 attempt\` singular), <text> one of \`reconnect failed\`, \`reconnect timed out\`, \`authentication failed\`, \`server certificate not trusted\`, \`server fingerprint mismatch\`, \`no saved password\`, \`Keychain locked\`, \`Keychain access denied\``.
- D5 (`crates/core/src/ui_model/mod.rs` status table) new rows, inserted after the `Starting` row:
  `| reconnect Waiting (any link state) | Reconnecting to <name> (attempt <n>) in <s> s… |`,
  `| reconnect Attempting (any link state) | Reconnecting to <name> (attempt <n>)… |`; after the notice row:
  `| reconnect GaveUp | Error: <text> — gave up after <n> attempts |`; item rule line: `While the Reconnect policy is Waiting or Attempting, the reconnecting Profile's item reads \`Cancel reconnect <name>\` (unchecked; click → CancelReconnect); other Profiles are enabled while Waiting, disabled while Attempting.`

### F7 — [wording] Transition-table resume row omits `dropped_at`

- Where: `010-log-plan.md` table row 2, `start(r)` (why `resume`).
- Replacement: old `` `start(r)` (why `resume`) `` → new `` `start(r)` (why `resume`), `dropped_at = min(at, wall)` ``; and in `start(r)` old `` `budget_hint = now + (600 − age)` `` → new `` `budget_hint = now + (600 − age)`, `age = wall.saturating_sub(at)` ``.

## Checklist

| item                            | result                                                                                                                                                                                                                                                                                                                                         |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model / refusal shapes | pass: G1–G4 each have invariant, threat line, allow-list, default branch, test; by construction (`match`, types, id equality, atomic). Note: G2's "no `_` arm" needs `Attempting + Exited{p, r}` to be one arm with an inner exhaustive `match r` (the table's final `(s, _)` arm would otherwise swallow a new variant). §8b N/A per task doc |
| 2 Kinds                         | FAIL: F1                                                                                                                                                                                                                                                                                                                                       |
| 3 Locks                         | N/A: no lock; one owning task, an atomic cancel flag                                                                                                                                                                                                                                                                                           |
| 4 AC → test rows                | FAIL (minor): F3; otherwise every AC, §8, §9b, §13 line, §4c OS state has a row                                                                                                                                                                                                                                                                |
| 5 Known limits                  | FAIL: F1 (unlisted resume kinds), F4                                                                                                                                                                                                                                                                                                           |
| 6 Siblings                      | FAIL: F2, F4                                                                                                                                                                                                                                                                                                                                   |
| 7 Doc fixes                     | FAIL [wording]: F5, F6                                                                                                                                                                                                                                                                                                                         |
| 8 Outbound order                | pass except F3 (frame encoded before the socket; cancel check before the socket; each reply named)                                                                                                                                                                                                                                             |
| 9 Stale text                    | pass                                                                                                                                                                                                                                                                                                                                           |

Self-review rows marked pass that fail: 2 (F1), 4 (F3), 5 (F1/F4), 6 (F2), 7 (F5/F6).

## Notes (non-blocking)

- accept: the controller forwards `UiMsg::State` to the driver before `model.on_state`, so 009's `Error: openconnect exited` can show for one frame before `UiMsg::Reconnect` arrives; harmless flicker.
- accept: R2 n = 0 text (see Rulings).

## Commands run

| command                | exit |
| ---------------------- | ---- |
| `git fetch origin`     | 0    |
| `git log --oneline -3` | 0    |
| `git status --short`   | 0    |
