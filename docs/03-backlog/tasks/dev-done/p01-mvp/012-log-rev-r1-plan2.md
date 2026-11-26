# 012 — review r1 (plan re-check)

verdict: PASS
mode: plan
pass_sha: 12b6899

Scope: re-check of r1-plan F1–F5 against the plan's _Plan fix_ section and the changed rows
(`git diff f1fe749 12b6899 -- 012-log-plan.md`), F6 against the orchestrator's 3710cd9, and a
ruling on the two _Plan fix → Doc fixes_ task-doc rows. Not re-reviewed: plan parts the fix
didn't touch (D1–D3, D5–D12, D14–D15, G2–G7, Outbound order, Known limits 1–7), already ruled in
`012-log-rev-r1-plan.md`. 4.0–4.2: not applicable (plan mode, run: quick).

## Findings re-checked

| finding | result            | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ------- | ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| F1      | fixed             | D4 + `begin_prompt_connect`: the dialog connect records the pending click only, never `attempt`; `PromptState` owns its own AuthFailed. T24 asserts `[]` after a dialog connect's AuthFailed; T43 asserts Remember as left (off, item stored), exactly one more `password_prompt_opened`, one `Show`, no new `has_password`, and close-then-AuthFailed stays hidden. Menu trigger 2 + 010 give-up can't both fire (010 starts only on `was_connected: true`; a `Connected` clears `attempt`) — stated. |
| F2      | fixed             | Transitions: `Editing` + `Connecting{*}`/`Connected{*}`/`Disconnecting` → `Hidden` + `Close` (`password_prompt_closed{tunnel_busy}`); `Editing` + `Idle`/`Exited{*}`/HelperDown and `Hidden` + any → unchanged. _Siblings_ gains a row per route that sends `Connect` (menu, dialog, Reconnect driver, 014's future re-check, another Helper client) and the keeper (sends none). T08 extended to phase × every `TunnelState`; new flow T59.                                                           |
| F3      | fixed             | D13: Return and Escape consumed (`consume_key`) before any widget runs; Return → one `Connect`, Escape → one `Cancel` for each focus target (field, checkbox, `Connect`, `Cancel`, nothing); Space keeps the widget's activation; `Connecting` → no message. T33 has a row for each focus target × key.                                                                                                                                                                                                |
| F4      | fixed             | T04b generates `Connected{P1}`/`Connected{P2}` in every phase and asserts every `Store` has pre-state `Connecting(that Profile)` with Remember on and the sent password and username; T04 adds the `Editing` reopened, `Editing(P2)` after a switch and `Hidden` rows.                                                                                                                                                                                                                                 |
| F5      | fixed             | Closed field table for six events (ids, closed `cause`/`reason`/`outcome`/`error` tags); T48 asserts `alice`, `Work`, `vpn.example.com` absent and exact field sets.                                                                                                                                                                                                                                                                                                                                   |
| F6      | applied correctly | 3710cd9 diff of the task doc: lines 31, 43, 55, 60, 92 match the r1 text word for word; §8 note texts and Known limits 2–7 added verbatim.                                                                                                                                                                                                                                                                                                                                                             |

## Rulings on the _Plan fix → Doc fixes_ task-doc rows

| row        | ruling                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ---------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 54–55 (F3) | accept verbatim                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 60 (F2)    | replace the new text with: `while the dialog's own connect is in flight, a trigger other than its own AuthFailed is ignored (logged); while the dialog waits for input, a Tunnel state of Connecting, Connected or Disconnecting from another route closes it, nothing sent or stored; closing the dialog during its connect means that connect's AuthFailed does not reopen it.` (reason: `Disconnecting` is not a Tunnel that "starts") |

## Non-blocking notes

- accept, [wording] for the orchestrator: task doc §8 Known limits 2 and 4 cite plan ids the task doc doesn't define. Line with `(the window's close button still closes it, D7)` → `(the window's close button still closes it)`; line with `Trigger 3 takes the Profile from the current \`Exited{p, AuthFailed}\` state (D3);`→`Trigger 3 takes the Profile from the current \`Exited{p, AuthFailed}\` state;`.
- accept: D13 should use `consume_key` with the modifiers it means. A modified Return (e.g. Shift+Return) not consumed falls through to the focused widget, giving at most one message, so it's harmless. The normal review checks it against T33.

## Commands run

| command                                                                                       | exit |
| --------------------------------------------------------------------------------------------- | ---- |
| `git status --short`                                                                          | 0    |
| `git log --oneline -5`                                                                        | 0    |
| `git show 3710cd9 -- <task doc>`                                                              | 0    |
| `git diff --word-diff=plain f1fe749 12b6899 -- docs/03-backlog/tasks/p01-mvp/012-log-plan.md` | 0    |
