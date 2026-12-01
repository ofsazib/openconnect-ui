run: quick

# 037 — implementer round 2 (fix, full, approach: change)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` | 0 | e19a37b |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --all-features"` | 0 | e19a37b |
| `make x CMD="cargo nextest run -p ocui-core control:: instance:: ui_model::"` (152 passed) | 0 | e19a37b |
| `make x CMD="cargo nextest run -p agent --test control_socket --test control_flow --test control_accept --test menu_flow --test single_instance --test tray_quit --test profiles_startup"` (98 passed) | 0 | e19a37b |
| `make x CMD="cargo nextest run -p agent --lib"` (166 passed, 4 failed: `platform::sso::tests::*`, "fake-openconnect missing … run the tests with --workspace"; untouched code, build-layout only) | 2 | e19a37b |
| `make x CMD="cargo nextest run -p cli --test run_table"` (12 passed) | 0 | e19a37b |
| `make security` (all scanners passed) | 0 | e19a37b |
| red check: `ActivateGate::close` body disabled, `make x CMD="cargo nextest run -p agent --test menu_flow hand_over --no-fail-fast"` → both new tests fail (`Ok(())` / `Activated` after the Quit); file restored | 100 | e19a37b~ (uncommitted) |
| `node scripts/claims-scan.mjs` | 0 | e19a37b |

| files edited (e19a37b) |
| --- |
| `crates/core/src/control/{mod.rs,tests.rs,schema_tests.rs}` |
| `crates/agent/src/runtime/control.rs`, `crates/agent/src/ui/controller.rs` |
| `crates/agent/tests/{control_socket.rs,control_flow.rs,control_accept.rs,menu_flow.rs,single_instance.rs}` |
| `docs/01-technical-specs/07-coding-standards/app.md`, `docs/03-backlog/tasks/p03-hardening-release/037-log-plan.md` (`## Fix Round 2`) |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `platform::sso::tests` (4) green | need the workspace-built `fake-openconnect`; `--workspace` runs are not in the quick list; the code is untouched by 037 |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| normal F2 / sec F1 | a second encoding of an allowed wire value (serde's map form of a unit variant, a left-out `Option`) | `git grep -n "decode_request\|decode_reply" crates`: control decoders = `control::decode_request`, `control::decode_reply` (agent server, `ocui`, hand-over client); every enum of both directions (`ActivateTarget`, `Target`, `HelperLink`, `CliRefusal`, `StopKind`, `ControlError`, the `type` tags) | fixed once in `control::canonical` (both decoders); tested `only_the_canonical_form_decodes` (every string leaf of every T-SC3 sample → `{s:null}`, `{s:{}}`; every null field dropped), `canonical_refuses_every_other_encoding` (test-made type), `activate_shapes` (+11), `hostile_request_bodies_are_refused` (+4 `Target`), socket `activate_bad_shapes_over_the_socket` (+6) |
| normal F1 | hand-over acked by a holder about to exit | every way into a quit: `on_quit_answer` (DisconnectAndQuit → wait or exit, KeepRunning → exit), `MenuId::Quit` → `Effect::Exit`, quit-wait end / timeout → `Effect::Exit`, `shutdown`; every way an `Activate` is acked: server `activate`, controller `on_control(Activate)` | gate closed in `ask_quit` (non-Cancel), `Effect::Exit`, `shutdown`; controller path → `Refused{Quitting}`; tested `hand_over_during_the_quit_wait_is_not_acked` (Menu, Settings), `hand_over_closes_with_every_quit_choice` (4 rows), `activate_after_the_gate_closes_gets_no_reply`, `activate_gate_forwards_only_while_open`, `activate_as_a_command_after_quit_is_refused` |
| Helper IPC decoder (`ocui_core::ipc::decode_request`, seed decoder) | maybe the same class | not probed; another protocol and boundary | for the orchestrator |

## Notes

| item | detail |
| --- | --- |
| approach decision | safe by construction: `canonical` (accepted frames = the encodings of the type's values) instead of a string-only decoder per enum; `Target` can't be string-only without a hand-written impl (T-SC7 refuses it) or a wire change. T-SC3's serde-attribute allow-list unchanged (no attribute added) |
| claim: "each `Activate` is forwarded before the close or refused after it" (`control.rs` `ActivateGate` doc) | one `Mutex` around check + send and around `close`; `activate_gate_forwards_only_while_open` |
| claim: "frames accepted are exactly the encodings of `T`'s values" (`mod.rs` `canonical` doc) | equality branch is the only `Ok`; `only_the_canonical_form_decodes` |
| claim: app.md:173 two new clauses | `canonical` tests above; `hand_over_*` tests |
| claim: app.md:87 "exits 0 … or shows … when no Activated comes within 2 s" | unchanged and still true (a refused hand-over retries) |
| changed log line | `control_activate_dropped` now has `reason="quitting"\|"sink_gone"` |
| refactor | `Effect::AskQuit` body moved to `Controller::ask_quit` (clippy `too_many_lines`); same steps, plus the gate close |
| top-FAIL probes | (1) quit chosen while a `Hello`'d connection is open → no reply (row in `hand_over_closes_with_every_quit_choice`); (2) gate race → threaded test; (3) Cancel must keep hand-over working → Cancel row `Activated` + menu wish |
| for the orchestrator: task doc §8 | add Known limit 12: "An `Activate` the first Agent acked before a Quit was chosen (the second launch came while the Quit question was open, or just before the Quit click) is followed by that Quit: the second launch has exited 0 and no Agent runs. A Quit chosen first makes every later hand-over retry (Known limit 5)." Known limit 5 unchanged (now true) |
| for the orchestrator: task doc §8b line 105 | replace with: "`Activate` with a bad `what` ("menu", "QuitXyz", 1, null, a one-key map such as `{"Menu":null}` or `{"Menu":{}}`), a missing `what`, an extra field, a duplicate key → `Malformed` (every control frame is accepted only as the exact JSON its decoded message encodes to; 036's `"profile":{"Default":null}` too); `Activated` sent as a request → `UnknownMessage`; `Activate` before `Hello` → `HelloRequired`; a second frame → `UnexpectedMessage`." |
