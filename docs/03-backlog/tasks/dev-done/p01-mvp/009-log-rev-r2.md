verdict: FAIL
mode: normal
pass_sha: 6b7aef1

# 009 — review, round 2 (run: quick, mode: normal)

run: quick. Full gate not run, by policy. At quick, test-related is not run either.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## Tests run

- New and changed tests, T50–T56 included: `ocui-core ui_model::*`, `agent` `menu_flow` (T53–T55), `click_result_sent_exactly_once` (T56). **44 out of 44 pass.**
- clippy (`ocui-core`, `agent`, all targets, `-D warnings`): 0. fmt check: 0.
- Not run (quick): preflight and test-related.

## r1 F1 status

The four r1 shapes are fixed and have permanent tests. T53 runs them end to end; T50 covers them in the model. Two more pieces work as described: `ClickId` ownership (private field) and `ClickResult` drop-sends (T56, with a planted panic).

A residual shape of the same class is still open. See F1.

## Findings (most severe first)

### F1 — Guard 3 is still bypassable by a stale or re-delivered state (same class as r1 F1). Known limit 14 documents the bypass instead of closing it (`crates/core/src/ui_model/mod.rs:247-263`, `:427-431`)

**Class:** the in-flight click guard is released by events that are not that click's result. This is the r1 F1 class, so the orchestrator's change-the-approach rule applies.

**What's wrong.** There are two branches that let it through:

1. **`pending_on_state` sets `seen` too widely.** It sets `seen = true` for any `Exited` of `p` or any `Disconnecting`, including one that predates the click. Its own `Sent` then ends the click at once (`:428`, `Sent if !f.seen` → else `None`).
   - The Helper's subscription snapshot is `machine.status()` (`helper/src/tunnel/mod.rs:384`, read-only). After a failure it keeps returning `Exited(p)` until the next command.
   - So retrying a failed Profile is enough: the common "Error: authentication failed → click again" path.
   - If the stream resubscribes during the Keychain read (`Lagged`, `TooManySubscribers`, or `HelperDown` → resubscribe), it re-delivers `Exited(p)` and `seen` becomes true. After `Sent`, the click ends while the view still shows `Exited` (not `busy`, so every item is enabled).
   - The Helper's `Connecting` travels on the other socket, so a click before it arrives starts a second Keychain read and a second `Connect` frame carrying the password.
2. **`Pending::Started(_)` ends on _any_ state (`:262`).** That includes a stale `Idle` or another Profile's state, which is Known limit 14's main case.

**Evidence that ran.**

- T51, first loop (the `exited_p1` and `disconnecting` rows) asserts `pending() == None` right after own `Sent` when a state came before it.
- T51 also asserts that `Started` ends on `Idle` and on `Connected(P2)`.
- With `pending == None` and state `Exited` or `Idle`, the T1 view table gives the Profile items enabled.
- My end-to-end controller probe (below) was **not run**: the permission system denied creating the temporary probe file under `crates/agent/tests/`. The model-level path above did run.

**The task doc contradicts itself.** D17 (§8b Guard 3) says "a re-sent state, a resubscription or `Helper not running` does not re-enable them". Shape 1 is a resubscription that does re-enable them, and Known limit 14 concedes the second `Connect` with the password. So the guard sentence is false, and a security guard has a known bypass. Under _Guard probes_, any bypass of a security guard is a FAIL, and a known limit doesn't change that.

**What "fixed" looks like.**

- `Started` ends only on a state of the click's Tunnel (`Connecting`/`Connected`/`Exited` of `p`, `Disconnecting`) or on `HelperDown`. This closes branch 2.
- `seen` is not set by a state equal to the state the click started from, and not by one re-delivered by a resubscription. One option: record the state at click time and count only a state that differs from it, or count `Exited(p)` only after a `Connecting(p)` seen during this click. This closes branch 1. The trade-off is a possible wait until the next state if the Helper's `Connecting` was dropped by `Lagged`; state it.
- If the orchestrator judges that only an IPC sequence number can fully close it (out of scope), that is a human accept-risk decision, not a reviewer PASS. The impact is narrow: one openconnect still runs, and the password reaches only the Helper, which answers `AlreadyConnected`.
- Then fix D17 and Known limit 14 to match, and add the shapes below as permanent T50/T51/T53 rows.

| shape                                                                                                           | result                                                                                                       |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| state `Exited(P1)` shown; click P1; `Lagged` → resubscribe re-delivers `Exited(P1)` during the read; own `Sent` | click ends (T51 row asserts `None`); items enabled → second `Connect` (**bypass**)                           |
| same, `HelperDown` → resubscribe → `Exited(P1)`                                                                 | `HelperDown` keeps it; `Exited(P1)` sets `seen` → same (**bypass**, by the module table rows T50/T51 assert) |
| `Idle`; click; own `Sent` → `Started`; stale `Idle`                                                             | `None` (T51 asserts) → enabled → second `Connect` (**bypass**, Known limit 14)                               |
| `Exited(P2)` shown; click P1; `Sent`; stale `Exited(P2)`                                                        | `Started` ends on any state → enabled (**bypass**)                                                           |
| `Idle`; click; `Lagged` → resubscribe `Idle`; `Sent`                                                            | `Started`; holds until the next state (T50 row "Idle re-sent, own Sent")                                     |
| plain double click; any r1 F1 shape                                                                             | holds (T53)                                                                                                  |

Probe code, **needs permanent test**. It goes in `crates/agent/tests/menu_flow.rs` and uses its existing helpers. **Not run** (probe file creation denied).

```rust
fn exited_p1() -> TunnelState {
    TunnelState::Exited { profile_id: id(P1), reason: ExitReason::AuthFailed }
}
#[test]
fn guard3_retry_after_exit_with_resubscribe_sends_one_connect() {
    let fake = FakeHelper::start(Some(exited_p1())); // snapshot stays Exited(P1)
    let p = work();
    let gate = Arc::new(Gate::default());
    let store = TestStore { gate: Some(Arc::clone(&gate)), ..TestStore::with_password(&p, PW) };
    let mut h = harness(fake.path(), vec![p], Arc::new(store), None);
    let _open = OpenOnDrop(Arc::clone(&gate));
    h.pump_state();
    fake.wait_subscribers(1);
    h.handle(menu(&pid(P1)));
    gate.wait_entered();
    fake.publish(&Reply::Error { code: IpcError::Lagged }); // resubscribe → Exited(P1)
    h.pump_state();
    gate.open();
    fake.wait_for("Connect", 1);
    h.pump_outcome(); // Sent; the fake never publishes Connecting (delayed stream)
    assert!(!h.item(&pid(P1)).unwrap().0, "items must stay disabled");
    h.handle(menu(&pid(P1)));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(fake.of_kind("Connect").len(), 1);
    h.shutdown();
}
// sibling: Idle start, no gate, pump_outcome, publish StateChanged(Idle), pump_state → same asserts
```

## Probes (new, or different from the impl log)

| probe                                                                                                                                                                           | result                                                                                                          |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Helper subscription snapshot after `Exited`                                                                                                                                     | `machine.status()`, read-only: stays `Exited(p)` until a command (makes F1 shape 1 reachable)                   |
| Helper `Connecting` reply vs stream publish                                                                                                                                     | separate connections and writer tasks; the Agent gets no ordering between them (Known limit 14's premise holds) |
| controller end-to-end F1 probe                                                                                                                                                  | **not run**: permission denied for the temporary test file                                                      |
| password path after the fix (Guard 2): `ClickResult` holds sink + id + kind only; `connect_task` / `disconnect_task` log lines unchanged; T37 (planted password, logs + frames) | passes; no secret in `ClickResult`, `UiMsg` or the drop path                                                    |
| deps changed since r1-sec `make security` PASS                                                                                                                                  | none (`Cargo.toml` / `Cargo.lock` unchanged)                                                                    |
| `gitleaks dir crates`, `gitleaks git origin/dev..HEAD`                                                                                                                          | no leaks                                                                                                        |

## Checks

- **a / a2.** The ACs are unchanged since r1. The T50–T56 rows exist and pass. The r1 F1 sibling table rows are T53 and T50. The F1 shapes above have no row: T51 asserts the bypassing behaviour as intended.
- **b.** Every r1 `needs permanent test` probe is permanent (T53). The Class sweep is present. It misses the stale-`Exited(p)`-by-resubscription shape (F1).
- **c.** Out of scope untouched.
- **d.** VPN credentials: the password is still only in the `Connect` frame. Helper command set: unchanged.
- **e.** N/A: no provisioning.
- **f.** Terms match the spec.
- **g.** clippy and fmt clean.
- **h.** `make security` stopped at "`.security-db/advisory-db/.git` is missing" (worktree environment). No deps changed since the r1-sec PASS run, and gitleaks run directly is clean.
- **i.** claims-scan: 149 lines. The task-doc lines 39/55/127/141/148 are cleared as in r1. D17 is false under F1, so it is part of F1 and not a separate wording finding. D18 Known limits 15 and 16 hold:
  - 15: the Disconnect re-enable involves no secret.
  - 16: the no-spawn branch has no test reach in 009.

## Non-blocking notes

1. **accept**: Known limit 15 (a second `Disconnect` after `DisconnectDone` while the stream still shows the Tunnel). No secret is involved; the cookie delete is a no-op. Flag: guard.
2. **accept**: Known limit 16. The controller's no-spawn branch ends the click itself, and 011 tests it. Flag: guard.
3. **process** (2): `make security` could not run in this worktree because `.security-db` is missing. It closes with `make security-db`, or with the link the r1-sec review used.

## Commands run

| command                                                                                                                                     | exit                                         |
| ------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------- |
| `git fetch origin`                                                                                                                          | 0                                            |
| `git diff --stat origin/dev...HEAD`; `git diff 97306a8 HEAD -- <code, tests, task doc>`                                                     | 0                                            |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`                                                                      | 1 (reuse: no)                                |
| `make tools-up`                                                                                                                             | 0                                            |
| `make x CMD="cargo nextest run -p ocui-core -p agent -E 'test(/ui_model::/) \| binary(menu_flow) \| test(click_result_sent_exactly_once)'"` | 0 (44 out of 44)                             |
| `make x CMD="cargo clippy -p ocui-core -p agent --all-targets -- -D warnings"`                                                              | 0                                            |
| `make x CMD="cargo fmt --all --check"`                                                                                                      | 0                                            |
| temporary controller probe (copy of `menu_flow.rs` + F1 probe)                                                                              | denied by permission system; nothing created |
| `make security`                                                                                                                             | 2 (`.security-db` missing)                   |
| `gitleaks dir crates`; `gitleaks git --log-opts=origin/dev..HEAD .`                                                                         | 0                                            |
| `node scripts/claims-scan.mjs`                                                                                                              | 0                                            |
