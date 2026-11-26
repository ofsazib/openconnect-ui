verdict: FAIL
mode: plan
pass_sha: 1b4f471

# 009 — plan review re-check (scope: r1-plan F1–F8, D12–D16)

Read: `009-log-plan.md` at 1b4f471 (`git diff 8d8b080 1b4f471`) and the task-doc edits in 8d8b080 (`git diff dac39cc 8d8b080`). No source, tests or probes (plan mode). Full gate not run, by policy.

## r1 findings

| r1                           | result                                                               | evidence                                                                                                                                                                                                                                                                                             |
| ---------------------------- | -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 tray hidden forever       | fixed                                                                | Main-thread `TRAY_DEADLINE` via `tray_due` and `next_deadline` (plan:53-57, :81-84). `Starting` view stated. `FIRST_EVENT_DEADLINE` is one `timeout` around connect … first event (plan:141-145). Rows T46, T47 cover silent-after-`Subscribe`, `Subscribe` never read, and a partial length prefix. |
| F2 release `--socket`        | design fixed; **its test never runs in the gate**, see F9            | G6, R8, T44r. Known limit 5 matches. 010 sibling row added.                                                                                                                                                                                                                                          |
| F3 stream outcomes           | fixed                                                                | Closed 11-row table (plan:151-163); G1 default branch matches it. T24, T24b, T25 and T27 assert exact `UiMsg` sequences. `Lagged` / `TooManySubscribers` send no `HelperDown` (Known limit 11).                                                                                                      |
| F4 AC10 Keychain             | fixed                                                                | `debug_assert_off_main("keychain")` on each `LazyStore` method; T42 case `lazy_store` (opener count 0); existing `keychain_main_thread.rs` rerun.                                                                                                                                                    |
| F5 `--ping-helper` thread    | fixed (as a claim)                                                   | The plan says `ping_cli` already runs through `run_off_main`, with the existing test `ping_runs_on_a_runtime_worker_thread` plus T48. I couldn't check this in plan mode, so the normal review must run both.                                                                                        |
| F6 cookie on Quit            | fixed                                                                | `Controller::shutdown` drains and joins the keeper, then shuts down the runtime, on every `Control::Exit`. T35 asserts the cookie is gone (Idle, Exited, timeout) and stays (no Tunnel, KeepRunning).                                                                                                |
| F7 Profile start-up outcomes | fixed                                                                | `menu_profiles`: a closed 3-row table, where any outcome not on row 1 is treated as unreadable (plan:93-100). T49 has 9 rows; T17 covers the placeholder.                                                                                                                                            |
| F8 wording                   | applied in 8d8b080, except the Reattach sentence, which is D12 below | `git diff dac39cc 8d8b080` matches the r1 text.                                                                                                                                                                                                                                                      |

## D12–D16

| #   | verdict                                                                                                                                                               |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D12 | accept as written (it replaces r1 F8's last bullet).                                                                                                                  |
| D13 | accept as written.                                                                                                                                                    |
| D14 | accept as written.                                                                                                                                                    |
| D15 | accept as written.                                                                                                                                                    |
| D16 | **change**, see F10 [wording]: the closed list leaves out I/O errors and, read as written, takes in `Lagged` / `TooManySubscribers`. Its old text spans a line break. |

## Findings

### F9 — G6's release refusal (T44r) is never run by `make check`, so the gate can't catch a regression (plan:21, :197, :241, :299, :439)

The refusal lives only in `#[cfg_attr(not(debug_assertions), arg(requires = "ping_helper"))]`. Its only test, T44r, is `#[cfg(not(debug_assertions))]` and runs only via `cargo nextest run --release`. `make check` runs the debug suite (tech §8), so T44r runs once, in this quick run, and never again. If someone later removes or mistypes the `cfg_attr`, the gate stays green while a release tray again sends the Keychain password to any `--socket`. This is a security guard on the credential path (severity follows what it protects).
Fixed looks like: make the rule a parsed check that both builds compile and the debug suite tests, e.g. `fn check_socket_flag(cli: &Cli, release: bool) -> Result<(), clap::Error>` returning a clap `ArgumentConflict`/`MissingRequiredArgument` error (exit 2). `main` calls it with `!cfg!(debug_assertions)` right after `Cli::parse`, before any socket is opened. T44 then covers both values of `release` in the normal suite: release + `--socket` alone → exit 2; release + `--ping-helper --socket` → OK; debug + `--socket` alone → OK. Optionally keep T44r as an extra check. Update G6's mechanism cell and R8 to match. Class: a guard whose only test is outside the gate.

| shape                                                                       | runs in `make check` today? |
| --------------------------------------------------------------------------- | --------------------------- |
| release, `--socket` alone → exit 2 (T44r)                                   | **no**                      |
| release, `--ping-helper --socket` → OK (T44r)                               | **no**                      |
| debug, `--socket` alone → OK (T44)                                          | yes                         |
| both builds, `--socket a.sock` (relative) → exit 2 (T44)                    | yes                         |
| `cfg_attr` deleted or typo'd (`debug_assertion`) → release silently accepts | **not caught**              |

### F10 — [wording] D16: make the list exact

In `docs/03-backlog/tasks/p01-mvp/009-tray-menu-with-connection-state-per-profile-connect-and-reattach.md` §4c, the old text spans two lines:
old:

```
- OS states: Helper not running → status `Helper not running`, Profile items disabled, client
  retries;
```

new:

```
- OS states: Helper not running (the socket is missing or refuses the connection; the connection
  closes or fails with an I/O error; a malformed or unexpected frame other than `Error{Lagged}` /
  `Error{TooManySubscribers}`; or no first event within 5 s) → status `Helper not running`,
  Profile items disabled, client retries;
```

This matches the plan's _Stream outcome table_ rows that send Down (plan:157-163). The implementer copies the same list into the `ui_model` / `subscribe_loop` docs.

## Non-blocking notes

- accept: `Controller::shutdown` joins the keeper on the main thread at exit. If a cookie delete triggers a Keychain prompt, quitting waits on that prompt. This is exit-time only and it's what makes F6 hold; the impl log should mention it as a wait on the main thread.
- accept: Known limit 11 means `TooManySubscribers` on the very first attempt leaves `Starting…` showing, with Profile items disabled, until a slot frees. That needs 4 other subscribers, and no other client exists in P1.
- For the normal review: run `runtime::tests::ping_runs_on_a_runtime_worker_thread` and `ping_helper_cli.rs` against the new `connect_stream` check (F5 can only be checked as a claim here).

## Commands run

| command                                  | exit |
| ---------------------------------------- | ---- |
| `git fetch origin`                       | 0    |
| `git log --oneline -4`                   | 0    |
| `git show --stat HEAD~1 HEAD`            | 0    |
| `git diff dac39cc 1b4f471 -- <task doc>` | 0    |
| `git diff 8d8b080 1b4f471 -- <plan>`     | 0    |
