# 036 — review, round 1 (plan re-check)

verdict: FAIL
mode: plan
pass_sha: 64e181d

Re-check of findings 1–8 of `036-log-rev-r1-plan.md` against the plan's _Plan fix_ (`69076b3`), the
task-doc edits (`c741c47`), new Known limits 9–11 and `Effect::CloseUserPrompts`. No build, tests
or probes (plan mode, run: quick). 4.0 reuse check: N/A (plan mode). To check claims, I read
`frozen_by`, `start_click`, `on_connect_done`, `on_disconnect_done` in
`crates/core/src/ui_model/mod.rs`, and `COMMAND_DEADLINE` in `crates/agent/src/runtime/helper_client.rs`.

## Earlier findings

| #                                      | result                                                                                                |
| -------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| 1 disconnect `Busy` with a prompt open | fixed (F1 table, T-D1a..i). New gap: finding 1 below                                                  |
| 2 Agent reachability                   | fixed (F2 closed table with a default branch, KL10, T-A1, T-A7..T-A12)                                |
| 3 socket removal at quit               | fixed (`BoundSocket` `(dev, ino)`, both quit paths, T-S25..T-S28)                                     |
| 4 test rows                            | fixed (T-C8 with `already`, IDs defined). Leftovers: findings 2, 3                                    |
| 5 deadline only on `Hello`             | fixed (per-frame 5 s read deadline, `ReadTimeout`, T-S23a..e)                                         |
| 6 S3                                   | fixed (decided, T-SB3)                                                                                |
| 7 `ln_command`                         | fixed (closed character allow-list, default `None`, T-V1)                                             |
| 8 wording                              | fixed (rows copied; exact README, IPC-bullet and ADR text; the three task-doc edits are in `c741c47`) |
| note sudo                              | KL11 + T-H4: accepted                                                                                 |

## Findings (most severe first)

### 1. F1 rows 3, 5, 7: a `Busy` from `start_cli_disconnect` has undefined partial effects

- Where: plan _Plan fix_ F1, the sentence under the table ("any other `frozen_by` reason reaching
  it → `Refused{Busy}`").
- What's wrong: `frozen_by` checks `ClickPending` before `PromptOpen`
  (`ui_model/mod.rs:558-575`). `pending` is set at the click and still holds `Started(p)` after
  `Sent` until a fresh state arrives (`on_connect_done`). A Reconnect view or a prompt can coexist
  with that window. Row 3 or 5 then matches and builds `CancelReconnect(p)` / `CloseUserPrompts(p)` /
  `CancelSignIn(c)`, and then `start_cli_disconnect` refuses `Busy`. The plan does not say whether those
  effects are still emitted. A `Refused` reply that cancelled the policy or closed a prompt anyway
  breaks "refused → nothing changed", and `ocui` would print `busy` for a stop that half happened.
  T-D1i asserts only the reply.
- Fixed: F1 states that the Disconnect click is decided first (the `frozen_by` check), and a refusal
  returns `Refused{Busy}` with an empty effect list, the Reconnect view, prompt, sign-in and trust
  flow unchanged. Alternatively, it states the partial outcome as its own reply, not `Refused`. Add
  test T-D1j: `Attempting{p}` + pending `Started(p)` + Tunnel `Connecting{p}` + OTP dialog or
  prompt → `Busy`, effects `[]`, model unchanged. Also extend T-D1i's assertion the same way.
- Class: a refusal from a first-match table must be atomic.

| shape                                                                     | plan                                                                              |
| ------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| row 3, view `Attempting{p}`, pending `Started(p)`, Tunnel `Connecting{p}` | `Busy`; `CancelReconnect` emitted? not stated                                     |
| row 3, view `Waiting{p}`, pending `Disconnect(a)` of an old Tunnel        | not stated                                                                        |
| row 5, prompt open for `p`, pending `Connect(q)`                          | not stated                                                                        |
| row 7, Tunnel active, pending `Started(a)`                                | `Busy` (row 6 is skipped only if a prompt row matched); effects empty? not stated |
| row 6, pending, nothing else                                              | `Busy`, no effects (T-D5)                                                         |

### 2. [wording] T-SC1's closed key set lacks the new keys `already` and `what`

The F4 protocol change adds `Connected{…, already}` and `Stopping{what}` / `Disconnected{what}`. As
written, T-SC1 would fail, or someone would widen it silently.
`036-log-plan.md:122`, old: ``the set of all object keys ⊆ {`type`,`version`,`profiles`,`id`,`name`,`host`,`default`,`helper`,`profile`,`Name`,`profile_id`,`ip`,`reason`,`refusal`,`error`}``
→ new: ``the set of all object keys ⊆ {`type`,`version`,`profiles`,`id`,`name`,`host`,`default`,`helper`,`profile`,`Name`,`profile_id`,`ip`,`already`,`what`,`reason`,`refusal`,`error`}``

### 3. [wording] Stale Test-table rows contradict F1

- `036-log-plan.md:146`, old: `T-D5 prompt open → \`Busy\``→ new:`T-D5 a command in flight, no prompt → \`Busy\` (F1 row 6)`
- `036-log-plan.md:125`, old: the whole assertion cell starting `view \`Waiting{work}\`, Tunnel \`Idle\` → \`CancelReconnect(work)\`, reply \`Disconnected\``→ new:`superseded by T-D1a..T-D1j (_Plan fix_ F1)`

### 4. [wording] Known limit 9's bound is wrong

`pending` lasts from the click through `connect_task`'s Keychain read: under A2, macOS can show a
Keychain access dialog after each ad-hoc update, and that dialog has no deadline. It then lasts
through the Helper session (5 s `HANDSHAKE_DEADLINE` + 30 s `COMMAND_DEADLINE`) and, after `Sent`,
until a fresh state. So "at most 30 s" does not hold.
`036-log-plan.md:227`, old: `(at most the 30 s \`COMMAND_DEADLINE\`)`→ new:`(until that command's task ends and the Helper's next state arrives: a Keychain access dialog macOS shows has no deadline; the Helper session then has its 5 s handshake and 30 s \`COMMAND_DEADLINE\`)`.
The task-doc §8 copy of item 9 takes the same text.

## Self-review re-check

| item           | plan | reviewer                                                                                                                                             |
| -------------- | ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Guards       | pass | fail: finding 1 (refusal atomicity)                                                                                                                  |
| 2 Kinds        | pass | pass (F1, F2, F3, F7 closed with defaults)                                                                                                           |
| 3 Locks        | N/A  | N/A holds                                                                                                                                            |
| 4 Tests        | pass | fail: findings 1, 2, 3                                                                                                                               |
| 5 Known limits | pass | pass except KL9's text (finding 4)                                                                                                                   |
| 6 Siblings     | pass | pass (quit paths, second Agent, S3; `CloseUserPrompts` reuses `AskQuit`, `otp.on_quit`, `TrustInput::UserDisconnect`, which exists in `trust_model`) |
| 7 Doc fixes    | pass | pass                                                                                                                                                 |
| 8 Outbound     | N/A  | N/A holds                                                                                                                                            |
| 9 Stale text   | pass | fail: finding 3                                                                                                                                      |

## Commands run

| command                                                                                                                                                                                                  | exit |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`, `git log --oneline -6`, `git status --short`, `git diff 947a5d9..HEAD --stat` / diff of the task doc and plan                                                                        | 0    |
| `grep` / `sed` on `crates/core/src/ui_model/mod.rs` (frozen_by, start_click, on_connect_done), `crates/agent/src/runtime/helper_client.rs` (deadlines), `crates/core/src` (`TrustInput::UserDisconnect`) | 0    |
