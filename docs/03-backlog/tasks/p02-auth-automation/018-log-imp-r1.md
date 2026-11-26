run: quick

# 018 — implementation, round 1

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(/otp\|prompt\|args::\|parser::\|tunnel::\|reconnect\|ui_model\|password_prompt/)'"` | 0 | 0bfcf1b + uncommitted (core tests then added) |
| `make x CMD="cargo nextest run -p ocui-core"` (one pre-existing failure, see Notes) | 100 | 0bfcf1b + uncommitted |
| `make x CMD="cargo nextest run -p ocui-test-support"` | 0 | 0bfcf1b + uncommitted |
| `make x CMD="cargo nextest run -p helper -E 'not binary(install_script)'"` (2 `agent_e2e` failures: agent binary not built yet) | 100 | 0bfcf1b + uncommitted |
| `make x CMD="cargo nextest run -p helper -E 'test(/openconnect_env_pins\|valid_connect_spawns\|hostile_labels\|session_cookie/)'"` | 0 | 0bfcf1b + uncommitted |
| `make x CMD="cargo nextest run -p helper -E 'binary(otp_e2e)'"` | 0 | 0bfcf1b + uncommitted |
| `make x CMD="cargo nextest run -p agent -E 'binary(menu_flow) \| binary(password_prompt_flow) \| binary(reconnect_flow) \| binary(otp_flow) \| binary(off_main_thread) \| binary(tray_quit) \| test(/runtime::\|ui::/)'"` | 0 | e2bc5fc + uncommitted |
| `make x CMD="cargo fmt --all && cargo clippy --workspace --all-targets --all-features --message-format=short -- -D warnings"` | 0 | e2bc5fc + uncommitted (committed as 555fd06) |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`merge-dev`) | 555fd06 |
| `node scripts/claims-scan.mjs` | 0 | 555fd06 |
| `git merge origin/dev` (27 conflicted files resolved, both sides kept) | 0 | 8e81790 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | 81a4af3 |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings"` (final, clean tree) | 0 | 81a4af3 |
| `make x CMD="cargo build --workspace && cargo nextest run -p ocui-core -p ocui-test-support -p helper -p agent -E 'not (binary(install_script) \| binary(keychain_store) \| binary(keychain_locked) \| binary(keychain_main_thread) \| binary(bundle_check) \| binary(boundaries))'"` (final, clean tree: 928 passed) | 0 | 81a4af3 |
| `make security-db` (`.security-db` missing in this worktree) | 0 | 81a4af3 |
| `make security` (final) | 0 | 81a4af3 |
| `node scripts/claims-scan.mjs` (final) | 0 | 81a4af3 |

Files edited (code commits 0bfcf1b, e2bc5fc, 555fd06): `crates/core/src/{ipc/otp.rs, ipc/message.rs, ipc/mod.rs, ipc/secret.rs, ipc/session.rs, ipc/tunnel.rs, lib.rs, openconnect/{args,mod,parser,prompt}.rs, otp_prompt/{mod,tests}.rs, password_prompt/{mod,tests}.rs, reconnect/{mod,tests}.rs, tunnel.rs, tunnel_otp_tests.rs, ui_model/{mod,prompt_tests,text}.rs}`; `crates/helper/{Cargo.toml, src/platform/process.rs, src/server/connection.rs, src/tunnel/{mod,start,tests,otp_tests}.rs, tests/{otp_e2e,tunnel_e2e}.rs}`; `crates/test-support/{src/bin/fake-openconnect.rs, src/fake.rs, tests/fake_bin.rs}`; `crates/agent/{src/runtime/{mod,helper_client,helper_client_tests,otp,reconnect}.rs, src/ui/{controller,mod,otp_view,tray}.rs, tests/{otp_flow.rs, support/fake_helper.rs}}`; `README.md`; `docs/01-technical-specs/07-coding-standards/app.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `boundaries`, `install_script`, `keychain_*`, `bundle_check` test binaries | not touched by this task; `boundaries::core_has_no_os_or_runtime_dependency` fails on dev already (core depends on `quick-xml`, task 033) |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| new `TunnelState::AwaitingOtp` | exhaustive state consumers | compiler: `ui_model`, `password_prompt`, `reconnect` (+ driver `state_profile`), `otp_prompt`, `cookies::keeper_msg` (wildcard arm, `None`), `helper_client` | T52, T58, T59, T75; existing suites pass |
| new `ExitReason::{UnexpectedPrompt, OtpTimeout}` | exhaustive reason consumers | compiler: `reason_text`, policy `start` / `Attempting`, machine test helpers | T51, T53, T60 |
| new `Reply::OtpRequested` / `Request::ProvideOtp` | exhaustive message consumers | compiler: `connection::log_reply`, `helper_client::step_of`, `session`, `decode_request`, test `fake_helper::kind` | T15–T17, `stream_forwards_otp_requested` |
| openconnect's env gains `LC_ALL=C` | exact-env assertions | `grep -rn "STDBUF1=L" crates` → `tunnel/tests.rs` ×2, `tunnel_e2e.rs` | updated; T93 |
| password run without `--non-inter` | argv assertions | `grep -rn "non-inter" crates` → `args.rs`, `tunnel_e2e.rs:206` | updated; T07 |
| password run keeps stdin open | fake read stdin to EOF before `ready` | fake rewritten (reader thread); all helper tunnel tests rerun | T85, T43 |

## Notes

| item | note |
| --- | --- |
| claims list | the only non-log hit: `app.md:115` (stdin closed after the answer, at teardown or at exit) — cleared by T42 (`stdin-eof` after the answer), T43 (after teardown; cookie run at once) and the actor dropping `stdin` on reap |
| pre-existing failure | `ocui-core::boundaries core_has_no_os_or_runtime_dependency`: core depends on `quick-xml` (task 033), not on the allow-list; not touched by this task |
| deviation | reconnect T50–T54 added to `reconnect/tests.rs` (reuses its `Run` helper), not a new `otp_tests.rs`; ui_model T56/T59/T60 in `ui_model/prompt_tests.rs`; T84 in `tests/otp_flow.rs` (the socket's main-thread panic guard is the existing `connect_stream` check that `otp_task` goes through) |
| deviation | `OtpDeadline` tear-down emits no `CancelOtpTimer` (the timer has fired), as the plan's table row states |
| deviation | T49b's ANSI shape is `ESC[1mVerification code ESC[0m: ` — a line that ends in `ESC[0m ` is not armed (its last bytes are not `: `); the unit test T03 keeps the `ESC[31mCode:ESC[0m ` shape |
| deviation | T49f2 is a drain-level test on paused time (`drain_reads_gate_at_read_time`), no actor hook |
| T93 | the coverage variables are filtered by exact name (`__LLVM_PROFILE_RT_INIT_ONCE`, `LLVM_PROFILE_FILE`), not by prefix |
| P17 | one log kind, `otp_write_failed` (`error = "no_stdin"` when nothing is held) |
| Test table | every row `pass` at 81a4af3 except the N/A ones (D15: 015 not merged; §9b 016 out of scope); D16/D17 rows of _Plan fix 3_ `pass` at 81a4af3 |
| merge | `tunnel.rs`, `tray.rs`, `fake_helper.rs` and the agent's `reconnect.rs` were rebuilt from dev's version with 018's changes re-applied; 013's probe env test now expects `LC_ALL=C`; `otp_flow` seeds a stored pin (013: no reconnect without one) |
| task-doc rows | _Plan fix 3_ → _Doc fixes_: §4c OS states, AC1, KL9 (exact old → new) |
| for the orchestrator | 013 and 014 merged in 8e81790; D16 (Suspend while `AwaitingOtp`) and D17 (probe keeps `--non-inter`) built and tested (_Plan fix 3_) |
