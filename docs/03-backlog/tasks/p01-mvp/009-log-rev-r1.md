verdict: FAIL
mode: normal
pass_sha: aca4829ce6ff9833da215aeea195187cfae7a598

# 009 — review, round 1 (run: quick, mode: normal)

run: quick. Full gate not run, by policy; scoped to the diff. At quick, test-related is not run either.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## Tests run

- **Run because the orchestrator asked for them** (plan r1 F5 claim): `runtime::tests::ping_runs_on_a_runtime_worker_thread` plus the 4 `ping_helper_cli` tests. 5 out of 5 pass, with the debug `connect_stream` main-thread check in place. **F5 holds.**
- **Not run (quick):** the other tests the implementer added or changed (T1–T49). For those I relied on the implementer's _Commands run_ rows at d2e9f04: `ocui-core ui_model` 22 pass, `agent` 86 pass. HEAD aca4829 changes only the task docs and logs after d2e9f04.
- Not run: preflight and test-related (run level quick).

## Plan2 F9 (release `--socket` refusal)

**Fixed.**

- `cli::check_socket_flag(cli, release)` is at `crates/agent/src/cli.rs:59`. `main.rs:12` calls it with `!cfg!(debug_assertions)` straight after `Cli::parse`, before logging starts and before any socket is opened.
- T44 `socket_flag_check_by_build` covers both values of `release` in the debug suite.
- I also probed the release binary, see the probe table.

## Findings (most severe first)

### F1 — Guard 3 bypass: any stream event clears `pending`, so a second click sends a second `Connect` carrying the password (`crates/core/src/ui_model/mod.rs:271`, also `:283`)

**What's wrong.** `on_state` sets `self.pending = None` on every `StateChanged`, including an `Idle` sent again while nothing changed. `on_helper_down` clears it too. While the first click's Keychain read is still running, the Profile item comes back enabled. A second click then starts a second `connect_task`, which does a second Keychain read and writes a second `Connect` frame with the password.

The task's §8b Guard 3 says the item disables on the first click "until the state changes". This is a security guard (`security_sensitive`, password path), so a bypass is a FAIL.

**How reproduced.** A controller probe against the fake Helper:

1. Start from `Idle`.
2. Click `Work`, with the store's `get` held on a gate.
3. Re-deliver a state while it is held.
4. Click `Work` again, then open the gate.

Result: `connect_frames=2` and `enabled_again=true` for each of the four shapes in the table below.

**Class:** the in-flight click guard is released by events that are not that click's result.

**What "fixed" looks like.**

- A `Connect` pending stays until its own `ConnectOutcome` (`connect_task` always sends one), or until a state that reflects the click (`Connecting` / `Connected` / `Exited` for that Profile).
- A `HelperDown` or a re-delivered identical state does not release it.
- The same rule applies to `Pending::Disconnect` (`DisconnectDone`).
- Add a permanent row to T31 or T5 for each sibling shape below.

| shape (while the first click's Keychain read is held)          | result                                                |
| -------------------------------------------------------------- | ----------------------------------------------------- |
| `StateChanged(Idle)` sent again (Idle → Idle)                  | **2 `Connect` frames**                                |
| `Error{Lagged}`, then resubscribe, whose first event is `Idle` | **2 `Connect` frames**                                |
| `Error{TooManySubscribers}`, then resubscribe → `Idle`         | **2 `Connect` frames**                                |
| `Error{Malformed}` → `HelperDown`, then resubscribe → `Idle`   | **2 `Connect` frames**                                |
| no event in between (plain double click, T31)                  | 1 frame (holds)                                       |
| `CookieIssued` in between (keeper only, `on_state` not called) | 1 frame (holds, by code: it never reaches `on_state`) |

Probe code, **needs permanent test**. It goes in `crates/agent/tests/menu_flow.rs`, which already has the `harness` / `Gate` / `TestStore` / `FakeHelper` helpers:

```rust
fn guard3_probe(redeliver: &str) -> usize {
    let fake = FakeHelper::start(Some(TunnelState::Idle {}));
    let p = work();
    let gate = Arc::new(Gate::default());
    let store = TestStore { gate: Some(Arc::clone(&gate)), ..TestStore::with_password(&p, PW) };
    let mut h = harness(fake.path(), vec![p], Arc::new(store), None);
    h.pump_state();
    fake.wait_subscribers(1);
    h.handle(menu(&pid(P1)));
    gate.wait_entered();
    assert!(!h.item(&pid(P1)).unwrap().0, "disabled after first click");
    match redeliver {
        "idle" => fake.publish(&Reply::StateChanged { state: TunnelState::Idle {} }),
        "lagged" => fake.publish(&Reply::Error { code: IpcError::Lagged }),
        "too_many" => fake.publish(&Reply::Error { code: IpcError::TooManySubscribers }),
        "down" => { fake.publish(&Reply::Error { code: IpcError::Malformed });
                    h.pump_until(|m| *m == UiMsg::HelperDown); }
        _ => unreachable!(),
    }
    h.pump_state();
    h.handle(menu(&pid(P1)));
    gate.open();
    std::thread::sleep(Duration::from_millis(500));
    let n = fake.of_kind("Connect").len();
    h.shutdown();
    n
}
// for each of "idle", "lagged", "too_many", "down": assert_eq!(guard3_probe(shape), 1);
```

## Probes (new, or different from the impl log)

| probe                                                                   | result                                                                                                           |
| ----------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| release `agent --socket /tmp/a.sock`                                    | exit 2, `--socket requires --ping-helper in release builds`                                                      |
| release `--socket=/tmp/a.sock`                                          | exit 2                                                                                                           |
| release `--self-test-quit --socket …` and `--socket … --self-test-quit` | exit 2 (both orders)                                                                                             |
| release `--log-level debug --socket …`                                  | exit 2                                                                                                           |
| release `--socket a --socket b`                                         | exit 2 (clap, can't be used more than once)                                                                      |
| release `--ping-helper --socket <none> --timeout-ms 100`                | exit 1, "Helper is not running" (allowed)                                                                        |
| socket from the environment                                             | none: there is no `env =` on any flag, and the only `env::var_os` is `HOME`                                      |
| Guard 3 siblings                                                        | F1                                                                                                               |
| `Connected{since: 0}`, known Profile named `R&D`, IPv6 IP               | status `R&D · fe80::1 · up 498801h 3m`; typed IP only; label `Disconnect R&D` (escaped by `muda_text` at render) |
| `Connected{since: u64::MAX}`                                            | `up 0m` (future `since` clamped, no panic)                                                                       |
| Quit clicked during the 20 s `Disconnect and Quit` wait                 | `Continue`, ignored, while the item shows enabled; `View logs` also ignored (plan T16 rule; note 1)              |
| semgrep (owasp-top-ten + rust packs), run directly                      | 0 findings, 356 files                                                                                            |
| gitleaks git / dir                                                      | no leaks                                                                                                         |

## Checks

- **a, a2.** Each AC maps to a Test table row. The row assertions I read match the Test table: T28, T29, T30, T31, T32, T33, T34, T35, T36, T37, T38, T42, T44 and T49. Guard 3 (§8b) has a row (T31), but it covers only one shape; see F1.
- **b.** §13: every line has a row. §8 cases have rows.
- **c.** Out of scope: the Helper is untouched, and there is no Settings, prompt or reconnect work.
- **d.** Invariants:
  - VPN credentials: the password is only inside `Connect`; it is encoded before the socket opens; the `Request` is dropped; the frame is zeroizing.
  - T37 has a positive control.
  - No argv, env or log path carries the password.
  - Helper command set: unchanged.
- **e.** N/A: no provisioning.
- **f.** Spec terms and texts match §2.
- **g.** Clippy and fmt: the implementer ran them at d2e9f04 (not rerun, quick).
- **h.** `make security` results:
  - cargo deny, cargo audit and osv-scanner: ok.
  - semgrep: failed inside the `make security` run. Run directly with the same rule packs, it found 0 findings.
  - A second `make security` run stopped at "`.security-db/advisory-db/.git` is missing". The shared DB link vanished between my runs, which is an environment problem.
  - gitleaks, run directly: clean.
- **i.** claims-scan: 111 lines, all in the 009 task doc and logs. The four task-doc lines (39, 55, 127, 141) are cleared as the impl log says. D4–D11 are applied.

## Non-blocking notes

1. **accept** (plan T16 ruling): during the 20 s `Disconnect and Quit` wait, `Quit` and `View logs` are shown enabled but clicks on them are ignored. A developer may want them to look disabled, or `Quit` to act as quit-now.
2. **accept** (QA, Known limit 7 class): the active item is a `CheckMenuItem`, and AppKit/muda toggle its check on click. A click the model ignores, with the menu structure unchanged, leaves the check toggled until the next rebuild.
3. **accept**: `since` from the Helper is not bounded below, so `since: 0` shows a huge uptime. It is typed `u64`; there is no injection and no panic.
4. **process**: `make security` was not run by the implementer, which quick allows. Mine is under h.

## Commands run

| command                                                                                                              | exit                                                             |
| -------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| `git fetch origin`                                                                                                   | 0                                                                |
| `git diff --stat origin/dev...HEAD`, `git diff origin/dev...HEAD -- <files>`                                         | 0                                                                |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`                                               | 1 (reuse: no)                                                    |
| `make tools-up`                                                                                                      | 0                                                                |
| `make x CMD="cargo nextest run -p agent -E 'test(ping_runs_on_a_runtime_worker_thread) \| binary(ping_helper_cli)'"` | 0 (5 out of 5)                                                   |
| `make x CMD="cargo build --release -p agent"`                                                                        | 0                                                                |
| release-binary `--socket` probes (table)                                                                             | 2 / 1 as listed                                                  |
| `make x CMD="cargo nextest run -p agent --test zz_rev009_probe --no-capture …"` (temporary probe file, now deleted)  | 100 (4 Guard 3 probes fail = F1; 2 pass)                         |
| `make security`                                                                                                      | 1 (semgrep, in the make run) / 1 (DB link missing, on the rerun) |
| `semgrep scan … --config owasp-top-ten.yml --config rust.yml .`                                                      | 0 (0 findings)                                                   |
| `gitleaks git …`, `gitleaks dir …`                                                                                   | 0                                                                |
| `node scripts/claims-scan.mjs`                                                                                       | 0                                                                |
