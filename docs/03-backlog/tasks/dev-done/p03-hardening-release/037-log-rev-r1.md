verdict: FAIL
mode: normal
pass_sha: 8bf7f2ffd5cce635ed2c590b70fac3ae4ec017c5

# 037 — review round 1 (normal)

run: quick. Full gate not run, by policy; test-related not run (run level quick); scoped to the diff's new and changed tests.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## 4.1 new tests / lint / types

- `cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -D warnings`: exit 0.
- ocui-core `control::`, `instance::`, `ui_model::`: 150 passed.
- agent `control_socket`, `control_flow`, cli `run_table`, agent lib `profiles::|cli::tests|codesign|reopen|tray::tests`: 75 passed.
- agent `single_instance` in-process (15) and process tests (4, incl. `two_agents_launched_together_one_runs_20_times`): 19 passed.
- `ipc::peer`, `tray_quit`, `profiles_startup`, codesign, reopen, handover filter: 19 passed.
- 4.2 test-related: not run (run level quick).
- `make security`: exit 0, all scanners passed.

## Findings

### F1 — Activate during the first Agent's Disconnect-and-Quit wait: the second launch exits 0, nothing is shown, then no Agent runs; task §8 Known limit 5 says the opposite

- Where: `crates/agent/src/runtime/control.rs:572-590` (`activate` answers `Activated {}` whenever `sink.send` is true), `crates/core/src/ui_model/cli.rs:77-85` (`on_activate` → `[]` while a Quit waits). Task doc §8 Known limit 5 (line 95) and plan H-table (H2 covers only "sink gone").
- What's wrong: during "Disconnect and Quit" (up to 20 s, `quit_wait_timeout`) the control socket is still served and the event-loop proxy still accepts events. A second launch gets `Hello`, `Activated` → `HandedOver` → exit 0. The first Agent drops the Activate (`activate what="menu" outcome="skipped"`) and then exits. The user ends with no Agent and saw nothing. Known limit 5 says the second launch "shows the not responding alert and exits 1", which is false. The closed hand-over list H1–H7 is missing "Quit waits (sink alive)".
- Reproduced (temporary test copying `menu_flow.rs`'s harness): connected Tunnel, `start_control_socket`, `quit` with `DisconnectAndQuit`, then `handover::exchange(sock, euid, Menu)` → `Ok(())`. Handling the `UiMsg::Activate` → `Continue`, `take_menu_wish() == false`. Publish `Idle` → `Control::Exit(0)`.
- Fixed looks like: while a Quit waits, the Agent refuses the hand-over rather than acking it. Either the server closes with no reply, the same as the `control_activate_dropped` path (for example a quitting flag the controller sets and the server reads), or the controller removes the socket when the wait starts. Then the second launch retries and takes the lock once the first exits (H2), or shows the alert after 2 s (Known limit 5 becomes true). Add a test for the quit-wait state. If the behaviour is kept instead, rewrite Known limit 5 to describe it and add the state to the H list. Rewording only is the weaker option, because it leaves no Agent running.
- Class: hand-over acked by a holder that is about to exit.
- needs permanent test (probe, in a `menu_flow`-style harness):
  ```rust
  let fake = FakeHelper::start(Some(connected(P1, "10.0.0.1")));
  let mut h = harness(fake.path(), vec![work()], Arc::new(TestStore::default()), None);
  h.desktop.answers.lock().unwrap().extend(&[QuitChoice::DisconnectAndQuit]);
  h.pump_state();
  let tmp = tempfile::Builder::new().prefix("oc").tempdir_in("/tmp").unwrap();
  let data = tmp.path().join("data");
  h.ctl().start_control_socket(Some(&data));
  assert_eq!(h.handle(menu("quit")), Control::Continue);
  fake.wait_for("Disconnect", 1);
  let rt = tokio::runtime::Runtime::new().unwrap();
  let got = rt.block_on(agent::runtime::handover::exchange(&data.join("agent.sock"),
      nix::unistd::geteuid().as_raw(), ActivateTarget::Menu));
  assert_ne!(got, Ok(()), "a quitting Agent must not ack the hand-over"); // today: Ok(())
  ```

| shape | result |
| --- | --- |
| Activate{Menu} during Disconnect-and-Quit wait | `Activated` → exit 0; menu not shown; first then exits 0 — FAIL |
| Activate{Settings} during the wait | same path (`on_activate` → `[]`, `on_activate_table`) — FAIL |
| Quit with no Tunnel (immediate Exit), launch ≥ 30 ms before it | handed over, then the first exits: no Agent (sub-second window; real processes, 4/10 offsets) — same class, narrow |
| Quit with no Tunnel, launch at/after it | lock taken by the second (6/10 offsets) — ok |
| quit alert (AskQuit modal) open, then Cancel | Activate queued and applied after the modal (winit queues) — ok |
| sink gone (loop ended) | `control_activate_dropped`, no reply → retry (test) — ok |

### F2 — G2 `Activate` boundary accepts the map form of `what` (the claim that the frame is "exactly" `"Menu"|"Settings"` is false)

- Where: `crates/core/src/control/mod.rs:229` (`ActivateTarget` derives `Deserialize`). The security pass found the same thing independently (`037-log-rev-r1-sec.md` F1). Reported here for completeness. Fix it once.
- What's wrong: serde's derived enum also decodes `{"Menu":null}`, `{"Settings":null}` and `{"Menu":{}}`. On a real Agent socket these get `Activated`. Plan G2 says "an `Activate` frame is exactly `{"type":"Activate","what":"Menu"|"Settings"}`" and anything else is `Malformed`.
- Fixed looks like: `what` decodes only from a JSON string, and `activate_shapes` plus `activate_bad_shapes_over_the_socket` gain the map rows as `Malformed`. 036's `Target` (`"profile":{"Default":null}` → `Ok(Connect Default)`, probed) is the same class: fix it here or defer it to a named task.
- needs permanent test: `for b in [r#"{"type":"Activate","what":{"Menu":null}}"#, r#"{"type":"Activate","what":{"Settings":null}}"#, r#"{"type":"Activate","what":{"Menu":{}}}"#] { assert_eq!(decode_request(b.as_bytes()), Err(ControlError::Malformed)); }`

| shape (real `agent` socket) | result |
| --- | --- |
| `"what":{"Menu":null}` | Activated — bypass |
| `"what":{"Settings":null}` | Activated — bypass |
| `"what":{"Menu":{}}` | Activated — bypass |
| `"what":{"Menu":[]}` / `{"Menu":0}` / `{"Quit":null}` / two keys | Malformed |
| `"what":"Menu"` (escaped "Menu") | Activated (same string; fine) |
| `"what":["Menu"]`, `"Menu "`, `"settings"`, dup key, extra field | Malformed |

## Probes (new or differing from the impl log)

| probe | result |
| --- | --- |
| real holder; B (Menu), C (`--settings`) while B's menu is open, D (Menu) | all exit 0; holder logged 3 `control_command activate`, 1 `activate` (main thread in menu tracking; rest queued) — D2 as designed |
| 3 launches at once × 3, 5 launches at once × 3 (real processes) | always 1 alive, others exit 0, `instance_lock_taken`=1, `handed_over`=n−1, no `not_responding` / `unavailable` |
| wire shapes on a real holder: before Hello, `Activated` as request, `activate` type, Hello v2, twice in one write | HelloRequired / UnknownMessage / UnknownMessage / UnsupportedVersion / Activated then EOF (second frame unread; nothing forwarded twice) |
| first launch `--settings` (temp HOME) | `instance_lock_taken`, `activate what="settings" outcome="shown"` (D3) |
| temp HOME without `Library/Application Support` | `instance_lock_unavailable kind="dir"`, runs, exit 0 |
| data dir files after start | `agent.lock` 0600 size 0, `agent.sock` 0600 |
| Activate during Disconnect-and-Quit wait | F1 |
| launch timed around an immediate Quit (10 offsets) | F1 sibling table |
| map-form `what` | F2 |
| not run: a SIGSTOPped real holder (the real `NSAlert` would block the probe); covered in-process by `unresponsive_holder_alerts_and_exits_1` | — |

## Notes (non-blocking)

- accept: `MacAlert::show` does not set the accessory activation policy that the plan row names. In the bundle, `LSUIElement` covers it, and outside the bundle (dev) a Dock icon can show briefly while the alert is up.
- accept: `handover::exchange` calls a sync `std::fs::symlink_metadata` in async code. It is a single local lstat on a dedicated one-worker runtime. Use `tokio::fs` if this code is touched again.
- accept: §8b "a second frame → `UnexpectedMessage`" holds at the session layer (`session_activate_rows`). Over the socket, the server closes after `Activated` without reading the next frame, so nothing is forwarded twice.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc …037-….md` | 1 (reuse: no) |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(/^control::/) \| test(/^instance::/) \| test(/^ui_model::/)'"` | 0 (150) |
| `make x CMD="cargo nextest run -p agent -p cli -E 'binary(control_socket) \| binary(control_flow) \| binary(run_table) \| (package(agent) & kind(lib) & test(/profiles::\|cli::tests\|codesign\|reopen\|tray::tests/))'"` | 0 (75) |
| `make x CMD="cargo nextest run -p agent --test single_instance -E 'not (…process tests…)'"` | 0 (15) |
| `make x CMD="cargo nextest run -p agent --test single_instance -E 'test(second_launch_process) \| test(ping_helper_with) \| test(after_sigkill) \| test(two_agents)'"` | 0 (4) |
| `make x CMD="cargo nextest run -p ocui-core -p agent -E '(ipc::peer) \| tray_quit \| profiles_startup \| codesign\|handover\|reopen'"` | 0 (19) |
| `make x CMD="cargo nextest run -p agent --test zz_probe_037 …"` (temporary probe, deleted) | 0 (F1, F2 evidence) |
| real-process probe scripts (temp HOME under /tmp, `--test-mach-service` absent) | — (table above) |
| `node scripts/claims-scan.mjs` | 0 |
| `make security` | 0 |
