# 012 — review r1 (plan)

verdict: FAIL
mode: plan
pass_sha: f1fe7495735134917b32307e2f7e9c1ee411ecb9

Scope: plan review of `012-log-plan.md` (commit f1fe749) against the task doc, spec §F3/§F5, ADR 0002,
app.md _Rules_ / _Security_ / Rust baseline _Secrets_, general.md _Claims and guards_. No source,
tests, `make` targets or probes (plan mode). 4.0 / 4.1 / 4.2: not applicable in plan mode (run: quick).

## Checklist

| item                              | result                                                                                                                          |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | FAIL — F4 (G1's default-branch test leaves out the input that matters)                                                          |
| 2 Kinds                           | FAIL — F3 (Return × focused control), F2 (Editing phase × Tunnel states not listed)                                             |
| 3 Locks                           | pass — N/A holds: no lock; ordering by the single `settings-worker` queue, writers named                                        |
| 4 AC → test rows                  | FAIL — F1 (the dialog's own AuthFailed has two openers; T43/T05 do not see it), F4                                              |
| 5 Known limits                    | pass (7 listed, each with a task-doc §8 row); F1/F2 may add one                                                                 |
| 6 Siblings                        | FAIL — F2 (G6 siblings: non-menu routes that connect a Profile)                                                                 |
| 7 Doc fixes                       | FAIL [wording] — F6                                                                                                             |
| 8 Outbound order                  | pass — parse before effect, frame encoded before socket, `set` after `Connected` with re-check, all 6 `CredentialError`s mapped |
| 9 Known traps                     | pass — no stale text; proptest is already a workspace dev-dependency (Cargo.toml:34)                                            |

## Rulings on D1–D15 and the §8 Doc-fixes rows

| #                                            | ruling                                                                                                                                                   |
| -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1                                           | accept                                                                                                                                                   |
| D2                                           | accept (attribute-only probe on the worker, stale probe id ignored, user toggle wins); "had Remember on" = this Agent run only must go into task §2 (F6) |
| D3                                           | accept with Known limit 4                                                                                                                                |
| D4                                           | accept for menu connects; the dialog connect setting `attempt` double-handles its own AuthFailed (F1)                                                    |
| D5                                           | accept (G2 re-check on the worker queue; Known limit 5)                                                                                                  |
| D6                                           | accept; the texts and the §8 row are fine                                                                                                                |
| D7                                           | accept; new behaviour, needs the task §4c row (F6)                                                                                                       |
| D8                                           | accept; needs the task §2 row (F6)                                                                                                                       |
| D9                                           | accept; "Connecting + other trigger → ignored" contradicts §4c "reused" without a doc fix (F6)                                                           |
| D10                                          | accept (no other doc site: `grep` of `*.md` outside dev-done/012 is empty)                                                                               |
| D11                                          | accept; G6 siblings missing (F2); task §8 row (F6)                                                                                                       |
| D12                                          | accept                                                                                                                                                   |
| D13                                          | not as written — F3                                                                                                                                      |
| D14                                          | accept                                                                                                                                                   |
| D15                                          | accept                                                                                                                                                   |
| Doc fixes: task §8 Known limits 2–7          | accept, verbatim                                                                                                                                         |
| Doc fixes: task §8 first bullet (note texts) | accept, verbatim                                                                                                                                         |

## Findings (most severe first)

### F1 — The dialog's own `AuthFailed` is handled twice (PromptState reopen and UiModel `attempt` → `AskPassword`)

- Where: plan D4 ("set by a menu Connect click and by a dialog connect"), `begin_prompt_connect`
  ("records `Pending::Connect(p)` and the attempt"), Transitions rows `Connecting(p)` + `Exited{p, AuthFailed}`
  and `Editing(p)` + `open(q, cause)`, controller order "`State` → driver, then `prompt.on_state`, then `model.on_state`".
- What: on a dialog connect that ends `Exited{p, AuthFailed}`, `prompt.on_state` reopens (`Editing(p, AuthFailed)`,
  Remember kept, `[Show]`), then `model.on_state` sees its `attempt` with `connecting_seen` and returns
  `AskPassword(p, AuthFailed)` → `prompt.open` on `Editing(p)` → field cleared again, Remember re-prefilled
  (`remembered[p]` then a new `Probe`; `Ok(true)` checks it), a second `Show` and a second
  `password_prompt_opened` line. The plan's "Remember kept" (T05) holds only for the unit; the flow overrides it:
  the user unchecks Remember, enters a wrong password while an item is stored → reopened with Remember checked.
- Fixed looks like: one owner of the dialog's own AuthFailed, stated in D4 and the Transitions table (e.g.
  `begin_prompt_connect` records the pending click but not `attempt`, or `open(p, AuthFailed)` on an
  `Editing(p, AuthFailed)` reopened in the same message is a no-op), and T43 asserts exactly one
  `password_prompt_opened`, no new `Probe`, Remember as the user left it.
- Class: two event paths producing the same effect (open the dialog) for one outcome.

| shape                                                                                                                                | result                                                                                            |
| ------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| dialog connect, Remember off, stored item present, `AuthFailed`                                                                      | Remember flips to checked after the probe (plan text)                                             |
| dialog connect, Remember on, `AuthFailed`                                                                                            | second `Show` + `Probe` + log line                                                                |
| controller order model → prompt instead                                                                                              | single reopen (prompt `Editing` ignores the state) — order-dependent, unstated                    |
| dialog `CloseRequested` mid-connect, then `AuthFailed`                                                                               | `attempt` still set → dialog reopens after the user closed it; unstated (D7)                      |
| menu connect `AuthFailed` (trigger 2) followed by a 010 give-up `AuthFailed` for the same p, if 010 gives up on a non-connected exit | trigger 2 + trigger 3 → `Editing` re-open clears typing; plan doesn't say whether 010 can do this |

### F2 — G6 siblings incomplete: non-menu routes that connect a Profile, and the `Editing` phase × Tunnel states

- Where: _Siblings_ (only Keychain-writing routes), G6, Transitions (no `Editing` + `on_state` rows; "every pair not listed changes nothing").
- What: the plan lists no route other than the menu that can start or finish a connect while the dialog is
  open: 010's Reconnect driver (its re-check on network change / wake after a give-up, and an attempt for
  another Profile), and the cookie keeper. With `Editing(p)` + `Connected{p}` / `Connecting{p}` / `Connected{q}`
  listed as "no change", a Tunnel that comes up by another route leaves the dialog asking for a password of
  a connected Profile, and its `Connect` then hits `on_start_refused` silently.
- Fixed looks like: a _Siblings_ row per route that sends `Connect` (menu 009, Reconnect driver 010 incl.
  network/wake re-check, dialog) with "can it run while the dialog is open: yes/no, why", and explicit
  `Editing` rows for `Connecting{*}`, `Connected{*}`, `Disconnecting` (close, or keep, stated), in T04/T08 —
  or a Known limit with the task-doc §8 row.
- Class: guard sibling list covering only one of several routes with the same effect.

| shape                                                                 | result                                                      |
| --------------------------------------------------------------------- | ----------------------------------------------------------- |
| `Editing(p)` + `Connected{p}` (Reconnect driver after network change) | unlisted → dialog stays open                                |
| `Editing(p)` + `Connecting{p}`                                        | unlisted                                                    |
| `Editing(p)` + `Connected{q}`                                         | unlisted                                                    |
| `Editing(p)` + `Disconnecting`                                        | unlisted                                                    |
| Reconnect driver attempt for p while the dialog for p is `Editing`    | not in _Siblings_                                           |
| Reconnect driver attempt for q while the dialog for p is `Connecting` | covered (Connecting + other → close), but not in _Siblings_ |

### F3 — D13 "Return (any focused control) → Connect" collides with egui's keyboard activation of a focused widget

- Where: D13, T33.
- What: egui treats Enter/Space on a focused button or checkbox as a click. With `Cancel` focused, Return gives
  `Cancel` and `Connect` in one frame; with the checkbox focused, Return toggles Remember and connects (with the
  toggled value). The plan names neither the rule nor a test per focused control.
- Fixed looks like: a closed rule per focused control (field, checkbox, `Connect`, `Cancel`) — e.g. Return →
  `Connect` only and the widget's own Enter activation not used, or Return on a focused `Cancel` = `Cancel` —
  and T33 rows for each, asserting exactly one message and Remember unchanged.
- Class: a key rule stated over an open set of focus targets.

| shape                      | result                                           |
| -------------------------- | ------------------------------------------------ |
| field focused + Return     | `Connect` (covered)                              |
| `Connect` focused + Return | click + Return in one frame → one (covered, T33) |
| `Cancel` focused + Return  | unspecified: `Cancel` + `Connect`?               |
| checkbox focused + Return  | unspecified: toggle + `Connect`                  |
| checkbox focused + Space   | unspecified (toggle only expected)               |
| nothing focused + Return   | `Connect` (implied)                              |

### F4 — G1's default-branch test (T04b) excludes the one input a mis-gated store would react to

- Where: G1, T04b ("every input except `Connected{P1}`-with-Remember"), T04 (drives `Connected{P1}` only from `Connecting`).
- What: no row drives `Connected{P1}` with Remember on from `Editing` (after an AuthFailed reopen, after
  `CloseRequested` + reopen, after `on_start_refused` + reopen) or from `Hidden`. T04b, by leaving the input out,
  can't fail on any store-gate bug. Self-review item 1 marked this pass.
- Fixed looks like: T04b generates sequences that include `Connected{P1}` and `Connected{P2}` in every phase and
  asserts each `Store` appears only on a step whose pre-state is `Connecting(P1)` with `remember == true`, with the
  sent password and username; T04 adds rows `Editing(P1, Remember on)` + `Connected{P1}` → no `Store`, and
  `Hidden` + `Connected{P1}` → no `Store`.
- Class: unknown-construct test that skips the guarded input.

| shape                                                                   | result                                        |
| ----------------------------------------------------------------------- | --------------------------------------------- |
| `Editing(P1)` reopened after AuthFailed, Remember on, + `Connected{P1}` | not tested                                    |
| `Hidden` after `CloseRequested`, + `Connected{P1}`                      | T07 only (CloseRequested in Connecting), fine |
| `Hidden` after `on_start_refused`, + `Connected{P1}`                    | T13 (ok)                                      |
| `Editing(P2)` after a D9 switch, + `Connected{P1}`                      | not tested                                    |
| random sequence with `Connected{P1}` interleaved                        | excluded by T04b                              |

### F5 — New log lines have no closed field list; T48 checks only the password

- Where: `password_prompt_opened` / `_skipped` / `_busy`, `PasswordSaved` "+ log", T48.
- What: invariant _No personal data in logs_: the plan doesn't state the fields of the new log lines, and T48
  asserts only `PLANTED-pw-012` is absent; the username (`alice`) and Profile name, which the dialog state
  carries, are not asserted absent from `capture_logs()` (T11 does it for `Debug` only).
- Fixed looks like: each new log line listed with its fields (profile id, cause / outcome code), and T48 also
  asserts `alice` and `Work` are absent from `capture_logs()`.
- Class: security baseline — personal data in logs.

| shape                                | result                |
| ------------------------------------ | --------------------- |
| `password_prompt_opened`             | fields unstated       |
| `password_prompt_skipped`            | fields unstated       |
| `password_prompt_busy`               | fields unstated       |
| `PasswordSaved` log (`Failed(e)`)    | fields unstated       |
| `no_saved_password` (kept kind, D10) | fields unchanged (ok) |

### F6 — [wording] Rulings that change task-doc text have no _Doc fixes_ row

Add these rows (orchestrator applies), path `docs/03-backlog/tasks/p01-mvp/012-password-prompt-when-none-is-stored-or-authentication-fails.md`:

| line        | old                                                                                                                  | new                                                                                                                                                                                                                            |
| ----------- | -------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 31–32 (D2)  | `` `Remember password` checkbox (prefilled: checked if the Profile has a stored password or had Remember on), ``     | `` `Remember password` checkbox (prefilled: checked if the Profile has a stored password, by an attribute-only Keychain check on the settings worker, or had Remember on at its last dialog `Connect` in this Agent run), ``   |
| 44 (D8)     | `  - any other outcome → the password is dropped; nothing stored.`                                                   | `  - any other outcome → the password is dropped, nothing is stored and the dialog closes (the menu shows the outcome).`                                                                                                       |
| 55–57 (D7)  | ``while a connect is in flight the controls are disabled and the text says `Connecting…`.``                          | ``while a connect is in flight the controls are disabled and the text says `Connecting…`; the window's close button still closes the dialog (the password is dropped, nothing is stored, the connect already sent goes on).``  |
| 62–63 (D9)  | `a second trigger while the dialog is open → the open dialog is reused (focused, text updated), never a second one.` | `a second trigger while the dialog is open → the open dialog is reused (focused, text updated), never a second one; while the dialog's own connect is in flight, a trigger other than its own AuthFailed is ignored (logged).` |
| 94–95 (D11) | `B's connect is refused while A's dialog is open (menu items disabled); the dialog says which Profile.`              | ``B's connect is refused while A's dialog is open (every Profile item and `Disconnect` disabled; `Settings…`, `View logs`, `Quit` and `Cancel reconnect` keep their own rules); the dialog says which Profile.``               |

## Non-blocking notes

- accept: code-docstring _Doc fixes_ rows without exact text (`ui_model/mod.rs` module paragraph, `settings_worker.rs` `StorePassword` bullet, `controller.rs` paragraph) — the implementer writes them; checked in the normal review.
- accept: Self-review items 1, 4 and 6 were marked pass but miss F4, F1 and F2; for the implementer's next self-review.

## Commands run

| command                                                                                   | exit         |
| ----------------------------------------------------------------------------------------- | ------------ |
| `git fetch origin`                                                                        | 0            |
| `git log --oneline -3 origin/dev`                                                         | 0            |
| `git rev-parse HEAD`                                                                      | 0            |
| `git diff origin/dev...HEAD --stat`                                                       | 0            |
| `git status --short`                                                                      | 0            |
| `grep -rln "No saved password\|NoSavedPassword" --include='*.md' .` (excl. dev-done, 012) | 1 (no match) |
| `grep -n proptest Cargo.toml crates/*/Cargo.toml`                                         | 0            |
