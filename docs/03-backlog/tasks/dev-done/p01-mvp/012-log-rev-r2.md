# 012 — review r2

verdict: PASS (scoped)
mode: scoped
pass_sha: 9f30080

run: quick. Full gate not run, by policy. Not run: preflight, test-related: run level quick (the
reviewer runs no tests at quick; the implementer's _Commands run_ rows are the evidence).

Scope: r1 F1, r1 N1, r1-sec N2 (fix commit ad7b2af; `012-log-plan.md` → _Fix Round 2_;
`012-log-imp-r2.md`). Diff read: `git show ad7b2af` (HEAD 9f30080 adds only task logs on top).

## 4.0 Reuse check (app)

- reuse: no (security_sensitive; no `.test-evidence.json`, as r1)
- reason: no report
- retried: (none)

## Test evidence

- Implementer at ad7b2af on a clean tree: clippy -D warnings, fmt check, nextest over the changed
  binaries and core prompt/ui_model tests, 204 passed, exit 0. `make security` exit 0. Mutation
  reds logged for `late_probe_after_reopen_ignored` and `start_state_before_connecting_ignored`.
- Not run by me (quick).

## Findings re-checked

| finding | result | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| r1 F1   | fixed  | `tray.rs` `apply_prompt_wish` `Err` arm → `Controller::prompt_window_failed()` → `PromptState::on_window_failed()` (close reason `window_failed`), `prompt_wish = None`, `set_prompt_open(None)`. `apply_window_wish`/`apply_prompt_wish` run from `dispatch` before `render`, so the menu that follows is unfrozen (`same_structure` compares the enabled flags, so the menu is rebuilt). Permanent tests: `password_prompt_flow::window_open_failure_unfreezes_menu` (triggers 1, 2, 3: hidden, wish `None`, both Profile items enabled, no new frames, no `set` after a later `Connected`), `password_prompt::tests::window_failed_closes` (hidden / Editing / Connecting). |
| r1 N1   | fixed  | `on_state` in `Connecting(p)`: arm `Idle \| Exited{..} if !seen → []` comes before the close arms. After `Connecting{p}` the old rows hold (own `AuthFailed` → `Show`, the rest → `Close`). Test `start_state_before_connecting_ignored` loops over `Idle` and `Exited{P1/P2}` × 5 reasons, before and after `seen`, plus `Store` still produced on its own `Connected`. Lagged hiding `Connecting{p}` stays Known limit 2 (close button still closes it).                                                                                                                                                                                                                     |
| sec N2  | fixed  | `reopen_failed` issues a new probe id (no `Probe` effect), so the open's late answer misses the id check in `on_probe`. Test `late_probe_after_reopen_ignored`. The other reuse path (`open` while `Editing`) already issued a new id.                                                                                                                                                                                                                                                                                                                                                                                                                                         |

## Sibling table (class: a platform or async effect that ends without reaching its state machine)

| shape                                                                   | result                                    |
| ----------------------------------------------------------------------- | ----------------------------------------- |
| window open fails after trigger 1 / 2 / 3                               | closes, menu unfrozen (flow test, 3 rows) |
| `Show` while the window exists (reuse, reopen after its own AuthFailed) | `focus()`, no failure path                |
| `Show` when the state is already hidden (`title == None`)               | nothing opened, nothing to close          |
| window present but the state is hidden (`draw_prompt`)                  | window dropped (existing r1 code)         |
| stale probe answer after a reopen / after a Profile switch              | ignored (new test / T55)                  |
| stale start state `Exited{q≠p}` / `Idle` before `Connecting{p}`         | ignored (new test)                        |

## Checks (a, b, d, e, i on the changed lines)

- a/b: each finding has a permanent test with a `Fix Round 2` row that names it. I did not run them (quick); I relied on the implementer's green run at ad7b2af.
- d: no secret moves; the new close path drops the buffer (zeroized) and sends or stores nothing. The new log reason
  `window_failed` is a closed tag with the same keys (T48 field set unchanged).
- e: N/A, nothing is provisioned.
- i: module table rows added for the window failure, the not-seen start state and the new probe id on reopen; the
  `prompt_window_failed` and `on_window_failed` docs match the tests. The impl log _Notes_ clear each changed claim.

## Not reviewed

Everything outside the three findings and their siblings (r1 normal review and the r1 security
review cover the rest), and the real `EguiWindow::open` failure (platform; the flow test drives
the one controller call the tray's `Err` arm makes).

## Non-blocking notes

- accept: the plan's F5 log table (closed `reason` list of `password_prompt_closed`) does not list
  `window_failed`; the code's closed enum does and the impl log notes it. Plan text only.

## Commands run

| command                                                                  | exit |
| ------------------------------------------------------------------------ | ---- |
| `git pull`                                                               | 0    |
| `git show ad7b2af`                                                       | 0    |
| `grep` of `tray.rs` dispatch/render order and `view.rs` `same_structure` | 0    |
