# 012 — review r1

verdict: FAIL
mode: normal
pass_sha: a679ca6b3c6720156667eca5835be91c8345aaae

run: quick. Full gate not run, by policy; at run level quick the reviewer runs no tests and no
`make` test/check target (`AGENT-RULES.md` _Run level_), so the implementer's _Commands run_
rows are the test evidence. Not run: preflight, test-related: run level quick.

## 4.0 Reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

(security_sensitive: no reuse in any case.)

## New tests / 4.2

- New and changed tests: not run (quick). Evidence: impl log _Final runs on merged HEAD_ —
  `make x CMD="cargo clippy … -D warnings && cargo fmt --all -- --check && cargo nextest run -p agent -p ocui-core --no-fail-fast"`
  exit 0, 506 passed, at a13aaf4; HEAD a679ca6 differs from a13aaf4 only in
  `012-log-imp-r1.md`, `012-log-orch.md`, `012-log-usage.md`. Mutation reds logged (store gate,
  Return/Escape consumption, attempt on dialog connect).
- `make security`: orchestrator run at 888c8e4, exit 0 (code unchanged since).
- 4.2 test-related: not run (quick).
- Every Test table row (T01–T59) found in the diff with assertions matching its red/green text
  (read; T04b proptest, T08 table, T33 per-focus rows, T48 field sets, T53, T55 gate, T59).
- Merge 10d4194 (021 conflicts): `runtime/mod.rs`, `controller.rs`, core `lib.rs`,
  `settings_view.rs` resolutions are additive (both sides kept; `LoginItemDone` arm and
  `login_worker` intact; `settings_view` lost only the `PasswordBuffer` import moved with
  `SecretText`); `NoLoginItem` in `password_prompt_flow.rs` is a do-nothing stub. No behaviour
  change to 012 or 021.

## Findings

### F1 — A prompt window that fails to open leaves the prompt state open and the menu frozen

- Where: `crates/agent/src/ui/tray.rs:248-260` (`apply_prompt_wish`, `Err(e)` arm) with
  `crates/agent/src/ui/controller.rs:325` (`set_prompt_open(self.prompt.profile())`) and
  `crates/core/src/ui_model/mod.rs` `frozen … || self.prompt_open.is_some()`.
- What's wrong: when `EguiWindow::open` fails (`Create`, `Surface`, `GpuNotReady`, incl.
  `poll_ready_once` of adapter/device not ready on the first poll), the arm only logs
  `password_prompt_window_failed`. The controller's `PromptState` stays `Editing`, so
  `UiModel::prompt_open` stays `Some` and every Profile item and `Disconnect` stay disabled
  (G6). There is no window to Cancel or close, and `Show` is taken once (`take_prompt_wish`), so
  nothing retries. The menu stays frozen until a Tunnel state from another route, a deletion of
  that Profile in Settings, or Quit. For trigger 3 (auth give-up) the user is left with a
  give-up status and no way to connect any Profile from the menu.
- How reproduced: code path only. Not probed (quick: no test runs, and it needs a real event
  loop). The path is direct: `Err` arm → no message to the controller → `prompt.profile()`
  stays `Some` (controller.rs:325) → `frozen`.
- Fixed looks like: a failed open reports back to the controller (for example dispatch
  `UiMsg::Prompt(PromptMsg::CloseRequested)`, or a dedicated `prompt_window_failed()` that
  closes with its own log reason), so the prompt goes `Hidden`, nothing is sent or stored, and
  the menu unfreezes. A flow test drives that message after `AskPassword` and asserts
  `prompt_view() == None`, Profile items enabled again, 0 frames, no `set`. needs permanent test.
- Class: an effect on the platform side that fails without telling the state machine that
  asked for it (the state says "open", the OS has no window).
- Sibling table:

| shape                                                         | result                                                                               |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| prompt open fails, trigger 1 (menu click, no stored password) | menu frozen, nothing to close (code path)                                            |
| prompt open fails, trigger 2 (menu connect AuthFailed)        | same                                                                                 |
| prompt open fails, trigger 3 (Reconnect give-up)              | same; status shows the give-up only                                                  |
| prompt reuse (`Show` with the window present)                 | `focus()`, no failure path: ok                                                       |
| Settings window open fails (011, `tray.rs:225`)               | logs only, but Settings state does not freeze the menu: no lockout (not this task's) |
| prompt window closed by the OS button                         | `CloseRequested` → `Hidden`, unfrozen: ok (T07, T47)                                 |

## Rulings asked for

- Carried-over plan note (T33, Return/Escape consumed only without modifiers): accept. The code
  (`prompt_view.rs` `take_plain`, `matches_exact(Modifiers::NONE)`) and its module doc agree;
  T33 asserts Shift+Return on `Cancel` → `[Cancel]` and on nothing → `[]`. A modified Return or
  Escape gives at most egui's own activation of the focused control, never a second `Connect`,
  and can't store anything. §4c's "Return = Connect" reads as the plain key.
- Implementer deviation (T53, a Quit choice other than `Cancel` drops the dialog at once):
  accept. It is what §4c "Agent quits with the dialog open → dropped, nothing stored" needs
  during `Disconnect and Quit`'s wait (a `Connected` there must not store). `Cancel` keeps the
  dialog. T53 runs `DisconnectAndQuit` mid-connect and asserts the view is gone, wish `Close`, and
  no `set` after a later `Connected`. The controller's module doc says the same ("Quit drops it
  (nothing is stored)").

## Probes (4b)

Not run (quick: the reviewer runs no tests). Every Threat & Probe Matrix row (P1–P15) maps to a
test in the implementer's green run at a13aaf4 (T03, T04, T04b, T05, T07, T21, T22, T23, T33,
T34, T41, T42, T48, T50, T52, T53, T54, T55, T57); the mapping holds on reading. Shapes checked
by reading the code (not evidence by themselves):

| shape                                                                                                   | result                                                                                                                                |
| ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `Store` built anywhere but `connected()`                                                                | no: single construction (`password_prompt/mod.rs`), `InFlight.password` dropped on every other exit                                   |
| worker `set` after a Settings delete / username change                                                  | `Skipped`, no Keychain call (`store_password` checks `saved_username`)                                                                |
| dialog `Connect` while Reconnect `Attempting`, Quit wait, pending click                                 | `begin_prompt_connect` → `None` → `Hidden`                                                                                            |
| trigger 2 during `Disconnect and Quit` wait                                                             | `on_state` returns `Exit(0)` before `asks`: no prompt                                                                                 |
| typed password reaching argv/env/logs/Debug                                                             | only `PasswordSource::Typed` → stdin frame; `Debug` redacted (`Typed([REDACTED])`, derived `PromptEffect` over redacting fields, T11) |
| two `Connect`s in one frame (click + Return, held Return)                                               | deduped in `draw`; second `Connect` in `Connecting` → `[]`                                                                            |
| failed prompt window open                                                                               | F1                                                                                                                                    |
| stale start state `Exited{q≠p}` re-sent (Lagged resubscribe) before `Connecting{p}` of a dialog connect | dialog closes (`tunnel_busy`), password dropped, nothing stored; that connect's `AuthFailed` then gives no prompt (note N1)           |

## Checks a–k

- a, a2, b: every AC, §8 item, §8b shape, §9b row and §13 line has a test row that asserts it;
  `security_sensitive`: 15 matrix rows (≥ 10). FR-CRED-003 delivered in full.
- c: §3 untouched (no OTP/fingerprint/Settings scope change).
- d: Helper command set: no new command or frame (009 `Connect` reused). VPN credentials: typed
  password only in `Password`/`SecretString`, sent on the `Connect` frame (stdin path), stored
  only via the worker's Keychain `set`; T30, T11, T48. Security baseline: new input (the field)
  validated by 004's `Password::parse` (T03, T41, T54); new log lines carry ids and closed tags
  only (T48 field sets, absence of password, username, name, server).
- e: N/A — no provisioning.
- f: spec terms (Profile, Tunnel, Reconnect policy, Session cookie) used; texts match §2/§8.
- g: no new `unwrap`/`expect`/`panic!`/`unsafe` outside tests; no new dependency; Keychain calls
  on `settings-worker` (T49); clippy -D warnings and fmt clean in the final run.
- h: `make security` exit 0 (888c8e4); secrets/injection/storage walk above: no issue.
- i: doc fixes applied (ui_model module docs, connect.rs table, settings_worker, controller,
  tray, lib docs, app.md line). `node scripts/claims-scan.mjs`: 102 lines, all in task logs /
  plan / task doc; the code claims are cleared per the impl log _Notes_ table, and the task-doc
  claims (§2, §4c, §8) hold on reading, except "the dialog … closes" style claims are not broken
  by F1 (F1 is a missing close path, not a false sentence).

## Non-blocking notes

- N1 accept (Known limit 2 class; flag: state check): `PromptState::on_state` in `Connecting(p)`
  treats `Idle` / `Exited{p}` before `Connecting{p}` as the re-sent start state but closes on
  `Exited{q≠p}`, though `begin_prompt_connect` accepts a start state `Exited{q}`. Only a
  `Lagged` resubscribe re-sends it; the failure direction is safe (dialog closes, nothing
  stored). Could be folded into F1's fix round by treating any `Idle`/`Exited` before `seen`
  as the start state (T08 row change).
- N2 accept: `prompt_view.rs` doc "at most one message per frame" for Space/modified keys: a
  Space on `Cancel` plus a plain Return in the same frame yields `[Cancel, Connect]`; the
  `Connect` then hits a hidden state and does nothing. Harmless; no doc change required.

## Commands run

| command                                                                                                                                                      | exit          |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------- |
| `git fetch origin && git pull`                                                                                                                               | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc docs/03-backlog/tasks/p01-mvp/012-password-prompt-when-none-is-stored-or-authentication-fails.md` | 1 (reuse: no) |
| `git diff origin/dev...HEAD` (stat, per-file)                                                                                                                | 0             |
| `git show 10d4194 --cc -- <conflicted files>`                                                                                                                | 0             |
| `git diff --stat a13aaf4 HEAD`                                                                                                                               | 0             |
| `git rev-list --count HEAD..origin/dev`                                                                                                                      | 0 (0 behind)  |
| `node scripts/claims-scan.mjs`                                                                                                                               | 0             |
