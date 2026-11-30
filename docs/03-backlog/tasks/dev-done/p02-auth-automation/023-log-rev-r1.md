# 023 — review, round 1

verdict: FAIL
mode: normal
pass_sha: f77380f

run: quick (no preflight, no baseline, no `test-related`, by the spawn prompt). Full gate not run, by policy; scoped to the diff (new and changed tests by name filter, since run quick forbids `test-related`).

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## Tests run (4.1)

- `cargo fmt --all --check` and `cargo clippy --all-targets --all-features -p ocui-core -p agent -- -D warnings`: clean.
- ocui-core, the changed modules (`settings`, `launch`, `trust::`, `reconnect`, `notify`, `ui_model`, `settings_model`, `app_settings_store`): 276 run, 276 pass; `cargo test --doc trust` (T43 `compile_fail`): 1 pass.
- agent: `trusted_flow`, `app_settings_worker`, `bundle_check`, `launch_flow`, `settings_flow`, `reconnect_flow`, `trust_flow`, `menu_flow`, `otp_flow`, `password_prompt_flow`, `totp_flow` and `runtime::reconnect`, `runtime::system`, `ui::settings_view`, `platform::wifi` unit tests: 246 run, 246 pass. This includes the race/stall test `stalled_read_keeps_ui`. KF-007 (`totp_flow keychain_errors_open_dialog`) passed here.
- 4.2 `test-related`: not run (run level quick).
- `make security`: exit 2. The only failing step is gitleaks (commits) = KF-008: commits 1dbdc1a and 16d8f7b are not ancestors of HEAD. Branch-scoped `gitleaks git --log-opts="origin/dev..HEAD"` covered 12 commits and found no leaks (exit 0). semgrep, cargo audit, cargo deny and osv-scanner are clean.

## Findings (most severe first)

### F1 — The trusted Disconnect is skipped while a reconnect attempt is in flight, so the Tunnel comes up on a trusted network with `disconnect_on_trusted` on

- Where: `crates/core/src/ui_model/mod.rs:462-475` (`on_trusted_disconnect` returns `[]` when `reconnecting()` names the active Profile), and `crates/agent/src/runtime/reconnect.rs` (`trust_report` sends `UiMsg::TrustedNetwork` before the turn's `UiMsg::Reconnect`, so the model still holds the pre-trust view). `crates/agent/src/ui/controller.rs` `on_trusted` logs the skip as `reason="not_enabled"`, but the item (`Cancel reconnect Work`) is enabled.
- What is wrong: §2 says "joining a trusted network with a Tunnel up and `disconnect_on_trusted` on → a normal user Disconnect". Task §8 KL4 says the Tunnel "is ended when the join rule and `disconnect_on_trusted` say so". KL9 limits the skip to a disabled `Disconnect` (click pending, Quit waiting, prompt open). In this case the join rule and the flag both say disconnect, the item is enabled, and nothing ends the Tunnel. `CancelAttempt` sets the attempt's flag, but `run_attempt` has already sent its `Connect`, and no later report comes because the verdict does not change.
- How it was reproduced (flow probe on the `trusted_flow` harness, list `[HOME]`, flag on, start on `Cafe`): Connected → drop → policy attempt → fake Helper gets `Connect` → `Connecting` (status `Reconnecting to Work (attempt 1)…`) → Wi-Fi changes to HOME → `trusted_disconnect_skipped reason="not_enabled"` → `Connected` → status `Work · 10.0.0.1 · up 0m`. Disconnect frames: 0. Runnable code is below, marked `needs permanent test`.
- What "fixed" looks like: either (a) a join with the flag on also ends a Tunnel started by a reconnect attempt, for example by applying the trust step's `Reconnect` view before the trust report's disconnect, or by `on_trusted_disconnect` handling the `Cancel reconnect` cell as cancel plus `Disconnect`, and the skip log names its real reason; or (b) if the orchestrator accepts the gap, a task-doc KL that names this case exactly (KL4 and KL9 now say the opposite). The permanent test is the probe below.
- Class: "trusted Disconnect gated on a menu item whose meaning changes with the Reconnect policy view". Sibling table (`UiModel::on_trusted_disconnect`, core probe):

| shape (Tunnel state × reconnect view)                                                 | result                                   |
| ------------------------------------------------------------------------------------- | ---------------------------------------- |
| Connecting × none                                                                     | `[Disconnect(p, _)]`                     |
| Connecting × Attempting (reconnect Connect sent)                                      | `[]` (FAIL: the Tunnel stays up)         |
| Connecting × Waiting / × Offline (stale view)                                         | `[]`                                     |
| AwaitingOtp × Attempting / Waiting / Offline                                          | `[]`                                     |
| Connected × Attempting / Waiting / Offline (stale view before the turn's `Reconnect`) | `[]`                                     |
| AwaitingOtp × none, Connected × none                                                  | `[Disconnect(p, _)]`                     |
| flow: reconnect attempt Connecting → join HOME, flag on                               | 0 `Disconnect`, Tunnel Connected on HOME |

Probe (`needs permanent test`; harness = `crates/agent/tests/trusted_flow.rs`):

```rust
#[test]
fn join_during_reconnect_attempt_disconnects() {
    let fake = FakeHelper::start(Some(connected()));
    let wifi = FakeWifi::new(LocationAuth::Authorized, Some("Cafe"));
    let mut h = harness(fake.path(), trusted(&[HOME], true, false), wifi.clone(), store());
    h.pump_state(&connected());
    h.drain_quiet();
    fake.script(fake_helper::Script::Reply(Reply::Connecting { profile_id: id() }));
    fake.publish(&Reply::StateChanged { state: dropped(W) });
    h.pump_state(&dropped(W));
    h.drain_quiet();
    for _ in 0..30 {
        if connects(&fake) > 0 { break; }
        h.clock.advance(Duration::from_secs(2));
        h.drain_quiet();
    }
    let connecting = TunnelState::Connecting { profile_id: id() };
    fake.publish(&Reply::StateChanged { state: connecting.clone() });
    h.pump_state(&connecting);
    h.drain_quiet();
    wifi.set(LocationAuth::Authorized, Some(HOME));
    h.wifi_changed();
    h.pump_trust(true);
    h.drain_quiet();
    fake.publish(&Reply::StateChanged { state: connected() });
    h.pump_state(&connected());
    h.drain_quiet();
    assert_eq!(fake.of_kind("Disconnect").len(), 1); // today: 0
    h.shutdown();
}
```

### F2 — Test table rows T16 (flow) and T41 claim assertions that were not built; the driver's `NetEvent::Lost` / `Back` trust rows have no test

- Where: plan PF5 T16 lists this flow: "Connected + flag on, A → `Lost` → `Back` A → fake Helper gets `Disconnect` … A → timeout → A → none". `crates/agent/tests/trusted_flow.rs::disconnect_on_join` drives only `SystemEvent::WifiChanged` reads. No test in the diff sends `PathSample::from_globals(None, None)` (a `NetEvent::Lost`) or a `Back`. No flow test checks "A → timeout → A → no Disconnect". T41 says "status trusted", but `wake_grace_keeps_verdict` doesn't assert the status. The driver rows `NetEvent::Lost → TrustWatch::on_lost` and `Back → read first` (`reconnect.rs` ~755-760) can be deleted without a test failing. The unit `watch_table` tests `on_lost` on `TrustWatch` only.
- How it was reproduced: `grep -n 'from_globals(None' crates/agent/tests/trusted_flow.rs crates/agent/src/runtime/reconnect_tests.rs` finds nothing. My flow probes of the behaviour passed: Lost → Back on HOME with the flag on gives 1 `Disconnect`, and with the flag off gives 0 `Disconnect` and 0 `Connect`. So the code is right today, but nothing guards it.
- What "fixed" looks like: the T16 flow row built as claimed (below), a flow row "A → read timeout → A, flag on → no Disconnect", and T41 asserting `h.status() == STATUS`; or the plan rows restated to what is built.
- Class: a plan row claims more than its test asserts. Siblings checked:

| row                                          | built?                          |
| -------------------------------------------- | ------------------------------- |
| T16 flow Lost → Back → Disconnect            | no                              |
| T16 flow A → timeout → A → none              | no (only unit `on_read_failed`) |
| T41 status trusted after the wake grace      | no assertion                    |
| T23 read before `NetworkChanged` (`Changed`) | yes (`trusted_stops_waiting`)   |
| T25 timeout / in_flight                      | yes                             |
| T36 skip reasons                             | yes                             |

Probe (passes today; `needs permanent test`, since it guards the §11 QA path):

```rust
#[test]
fn lost_back_join_disconnects() {
    let fake = FakeHelper::start(Some(connected()));
    let wifi = authorized_home();
    let mut h = harness(fake.path(), trusted(&[HOME], true, false), wifi.clone(), store());
    h.pump_state(&connected());
    let up = || PathSample::from_globals(Some(("en0", Some("192.168.1.1"))), None);
    h.monitor.emit(SystemEvent::Path(up()));
    h.drain_quiet(); h.clock.advance(Duration::from_secs(3)); h.drain_quiet();
    wifi.set(LocationAuth::Authorized, None);
    h.monitor.emit(SystemEvent::Path(PathSample::from_globals(None, None)));
    h.drain_quiet(); h.clock.advance(Duration::from_secs(3)); h.drain_quiet();
    wifi.set(LocationAuth::Authorized, Some(HOME));
    h.monitor.emit(SystemEvent::Path(up()));
    h.drain_quiet(); h.clock.advance(Duration::from_secs(3)); h.drain_quiet();
    assert_eq!(fake.of_kind("Disconnect").len(), 1);
    h.shutdown();
}
```

## Probes (new; not in the impl log)

| #      | probe                                                                                                                                                                                                                                                                                                                                                                                   | result                                                                                                        |
| ------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| A      | join (flag on) while a reconnect attempt's Connect is in flight                                                                                                                                                                                                                                                                                                                         | FAIL: 0 Disconnect, Tunnel Connected on the trusted network (F1)                                              |
| B      | Lost → Back on the trusted network, Tunnel up, flag on (network monitor only)                                                                                                                                                                                                                                                                                                           | 1 Disconnect (pass; no test, F2)                                                                              |
| C      | same, flag off                                                                                                                                                                                                                                                                                                                                                                          | 0 Disconnect, 0 Connect (pass)                                                                                |
| D      | Remove the trusted network while on it (Connect on launch on)                                                                                                                                                                                                                                                                                                                           | status `Disconnected`, no Connect (Out of Scope §3 holds)                                                     |
| E      | `Add current network` on HOME with an empty list, then a typed duplicate                                                                                                                                                                                                                                                                                                                | trusted report, status shows HOME; duplicate error `This network is already in the list`; HOME in no log line |
| M      | `on_trusted_disconnect` over 3 Tunnel states × 4 reconnect views                                                                                                                                                                                                                                                                                                                        | see F1 table                                                                                                  |
| C1–C15 | codec: v1 + `disconnect_on_trusted` → UnknownKey; v1 `trusted_ssids = 5` → WrongType (not UnknownKey; still refused); nested array / mixed array / inline table / dotted key / `[trusted_ssids]` table → WrongType; `\u007f` → ControlChar; `[]` → empty; `schema_version = 2.0` → WrongType; `0` → Unsupported; duplicate key → syntax error; v2 key with no version → missing version | all refused or as documented                                                                                  |
| R1–R8  | round trip of `\u{2028}`, `\\\"`, `'''`, `\u{feff}x`, `a\u{301}`, `]]`, `x = 1`; `a"]\n#` refused (Cc)                                                                                                                                                                                                                                                                                  | equal after decode(encode)                                                                                    |
| S      | `make security`                                                                                                                                                                                                                                                                                                                                                                         | only KF-008 (gitleaks commits on other refs); branch-scoped gitleaks exit 0                                   |

Merge re-check (86d9230, 027 merged in): `settings_view::draw` keeps 027's tab bar and History early return, and the Trusted panel is drawn on the Profiles tab only. The `settings_model` filters list 023's three messages in all five tables. `controller` / `tray` carry both tasks' deps. The 027 flows and settings_view tests pass. No lost behaviour found.

Deviations checked: the collapsing header (N5) and the `Disconnect <name>` item (N6) were accepted by the orchestrator. F1 is a gap inside N6's shape: the `Cancel reconnect` cell. ADR renumbered to 0010, and every 023 reference says 0010. KL8 is narrowed and KL16 added in the task doc.

## Non-blocking notes

- accept: `Ssid::parse` admits Unicode format characters (U+200B, U+202E RLO, U+FEFF). They are not Cc, they round-trip, and they are matched by exact bytes. Look-alike names fall under KL1 and KL6 (convenience, not a security control).
- accept: D6 ranks the trusted status row above `GaveUp` and the last exit reason. A manual connect that fails on a trusted network shows `On trusted network — <ssid>`, not `Error: …`, unless it raises a notice. This is as planned.
- accept: SSIDs (personal data) are stored in `settings.toml` (0600), not the Keychain, as task §4c and tech §4 specify. They are not secrets.
- defer (→ 023 fix round or a new task): `TrustedMsg::Remove` acts on an index, so a snapshot that changes the list between `Select` and `Remove` can remove another name. Only this window writes the list, so the risk is low.
- process: KF-007 (`totp_flow keychain_errors_open_dialog`) passed in this review's run. The row may be a flake rather than a fixed failure.
- An untracked `docs/03-backlog/tasks/p02-auth-automation/023-log-rev-r1-sec.md` appeared in the worktree during this review. It is not this reviewer's; it was left untouched.
- PR: the diff adds `unsafe` (`platform/wifi.rs`, ADR 0010), and every block has a `// SAFETY:` comment; flag it in the PR description.

## Commands run

| command                                                                                                                                             | exit                                                               |
| --------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| `git fetch origin`                                                                                                                                  | 0                                                                  |
| `node scripts/test-evidence.mjs check --app app --task-doc …/023-trusted-networks-by-wi-fi-name.md`                                                 | 0 (reuse: no)                                                      |
| `make tools-up`                                                                                                                                     | 0                                                                  |
| `make x CMD="cargo fmt --all --check && cargo clippy --all-targets --all-features -p ocui-core -p agent -- -D warnings"`                            | 0                                                                  |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E 'package(ocui-core) & (…changed modules…)' && cargo test -q -p ocui-core --doc trust"` | 0 (276 + 1)                                                        |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E 'package(agent) & (…13 binaries + runtime/settings_view/wifi unit…)'"`                 | 0 (246)                                                            |
| `make x CMD="cargo nextest run -p agent --no-capture -E 'binary(zz_probe_023)'"` (temp probes A–E, deleted)                                         | 100 (A fails, B–E pass)                                            |
| `make x CMD="cargo nextest run -p ocui-core --no-capture -E 'binary(zz_probe_023)'"` (temp probes M, C, R, deleted)                                 | 0                                                                  |
| `make security`                                                                                                                                     | 2 (gitleaks commits only, KF-008)                                  |
| `gitleaks git --no-banner --redact --exit-code 1 --log-opts="origin/dev..HEAD" .`                                                                   | 0                                                                  |
| `git merge-base --is-ancestor 1dbdc1a HEAD` / `16d8f7b HEAD`                                                                                        | 1 / 1                                                              |
| `node scripts/claims-scan.mjs`                                                                                                                      | 0 (125 lines; the code/doc lines are cleared as the impl log says) |
