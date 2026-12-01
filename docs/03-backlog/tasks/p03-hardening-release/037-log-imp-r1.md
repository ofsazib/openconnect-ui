run: quick

# 037 — implementer round 1 (build)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 4490324 + uncommitted |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --all-features"` | 0 | d05dbe5 |
| `make x CMD="cargo nextest run -p ocui-core -p agent -p cli -E 'binary(single_instance) \| binary(control_socket) \| binary(control_flow) \| binary(run_table) \| binary(tray_quit) \| binary(profiles_startup) \| (package(ocui-core) & (test(/^control::/) \| test(/^instance::/) \| test(/^ui_model::/) \| test(/^ipc::peer::/))) \| (package(agent) & kind(lib) & test(/profiles::\|cli::tests\|codesign\|reopen\|tray::tests\|handover/))'"` (253 run, 253 passed) | 0 | d05dbe5 |
| `make x CMD="cargo nextest run -p agent --test single_instance two_agents"` ×3 after the `ensure_private_dir` fix | 0 | 4490324 + uncommitted |
| `make x CMD="cargo nextest run -p agent --test single_instance busy_control"` ×5 after the test fix | 0 | 4490324 + uncommitted |
| `node scripts/merge-recheck.mjs --pre-review` → `merge-dev` | 0 | d05dbe5 |
| `node scripts/claims-scan.mjs` | 0 | 4490324 + uncommitted |

| files edited (d05dbe5) |
| --- |
| `crates/core/src/{lib.rs,instance.rs,control/mod.rs,control/session.rs,control/tests.rs,control/schema_tests.rs,ipc/mod.rs,ipc/peer.rs,ui_model/mod.rs,ui_model/cli.rs,ui_model/cli_tests.rs}` |
| `crates/agent/{Cargo.toml,src/lib.rs,src/main.rs,src/cli.rs,src/instance.rs,src/profiles.rs,src/platform/{mod.rs,instance.rs,reopen.rs,codesign.rs},src/runtime/{mod.rs,control.rs,handover.rs},src/ui/{controller.rs,tray.rs}}` |
| `crates/agent/tests/{single_instance.rs,control_socket.rs,control_flow.rs}`, `crates/cli/tests/run_table.rs` |
| `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/01-technical-specs/01-architecture/architecture.md`, `docs/01-technical-specs/05-security/threat-model.md`, `docs/01-technical-specs/01-architecture/decisions/0016-unsafe-for-the-reopen-apple-event.md` |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| final writing runs (lint/types/tests on a clean tree at the last code SHA) and `make security` | `merge-recheck --pre-review` → `merge-dev`: origin/dev moved over `crates/core/src/ipc/{mod,peer}.rs`, app.md, architecture.md, threat-model.md, README.md (and app tooling); the orchestrator merges, a _Final runs_ spawn runs them on the merged HEAD |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| AC5(b) race test hung: the loser logged `instance_lock_unavailable kind="dir"` and ran unlocked (lstat → NotFound in both, mkdir → EEXIST in one) | check-then-create race on a private dir | every `ensure_private_dir` caller: `platform::InstanceLock::acquire`, `runtime::control::prepare` (bind), `profiles::open_store`, `app_settings` open | fixed once in `profiles::ensure_private_dir` (`AlreadyExists` → the entry is checked like an existing one, `existing_private_dir`); tested `profiles::tests::ensure_private_dir_concurrent_create` (8 threads × 20) and `existing_entry_after_a_lost_create` (dir / file / symlink / socket); race test now also asserts `instance_lock_unavailable == 0` and `instance_lock_taken == 1` per iteration |
| `busy_control_socket_until_deadline_alerts` flaked (`last=closed` instead of `bad_reply`) | reply-before-read then close (036's `TooManyClients` path) resets the connection before the client reads | `handover::exchange` write and read error mapping (both → `Closed`); 036 `TooManyClients` server path | test asserts the outcome (exit 1, one alert, one `instance_not_responding`) and `last` ∈ {`bad_reply`, `closed`} (closed list); 5/5 green |
| `unsafe`-module lists | doc list of modules that allow `unsafe` | `git grep 'ADR 0010'`: app.md:233, lib.rs, platform/mod.rs, agent Cargo.toml (2 comments) | all name `reopen` (ADR 0016) |

## Notes

| item | detail |
| --- | --- |
| handoff | partial work from the interrupted implementer reviewed against the plan and kept: core control/instance/ui_model, agent instance/platform/runtime/ui, tests. Added: `ensure_private_dir` race fix, `cli` run-table row, doc fixes DF1–DF6, DF12, DF13, DF18, DF20 (ADR 0016), DF21, DF23, Cargo.toml comment, `handover.rs` row 1 narrowed |
| plan deviation: §8 edge 2 table | "dir mode 0500 → `Open`" is not reachable: `ensure_private_dir` resets an existing dir to 0700. Covered instead: parent 0500 → `Dir` (`read_only_parent_is_unavailable`) and `agent.lock` a socket → `Open` (extra row) |
| plan deviation: T-F2c / H6 | `Error{TooManyClients}` → `BadReply`, or `Closed` when the server's close resets first (class sweep row 2); outcome unchanged (alert, exit 1) |
| plan deviation: controller | `ControlCommand::Activate` reaching `on_control` (not sent by the server) is answered `Activated {}` and handled like `UiMsg::Activate` (exhaustive match); test `control_flow::activate_as_a_command_is_answered` |
| claims: architecture.md:68 "never written" | `InstanceLock::acquire` opens with `truncate(false)` and never writes; `lock_file_is_0600_and_empty` (size 0; existing content kept) |
| claims: ADR 0016 "only sends `UiMsg::Activate(Menu)`" | `handle_reopen` body is one call to `tray::reopen_forwarded`; `tray::tests::reopen_forwards_activate_menu` |
| claims: app.md:175 closed request list + signature identifiers | `KNOWN_CONTROL_REQUESTS`, `control::tests::activate_shapes`, schema_tests rows; `codesign::tests::control_verifier_uses_the_app_or_cli_requirement` |
| claims: app.md:233 `unsafe` modules | `#[forbid(unsafe_code)]` on every other `lib.rs` / `platform/mod.rs` module; `reopen.rs` module-level `allow` with reason |
| claims: app.md:86 flock / 2 s / alert text / reopen | `ocui_core::instance` constants (`deadline_is_two_seconds_and_retry_fifty_ms`), `unresponsive_holder_alerts_and_exits_1`, reopen: QA (Known limit 10) |
| claims: README "launching it again … opens the running app's menu" | `second_launch_process_exits_before_start_up`, `second_launch_hands_over_menu_and_exits_0`; double-click path QA (§11) |
| top-FAIL probes | (1) race of two launches → found the mkdir race, fixed; (2) pending menu wish before the tray exists → `render` (only call site, creates the tray) is followed by `apply_menu_wish` in `dispatch`; (3) `MacAlert` and real AppKit reopen delivery are not automated (main-thread UI) → fake alert in tests, QA rows |
| for the orchestrator | pre-existing stale per-module `unsafe` lists in `platform/{wifi,power,ifstats,login_item}.rs` docs ("one of the four modules", no `xpc` since 030.01, now no `reopen`) — not changed (outside this task's lines) |
| for the orchestrator | process tests in `single_instance.rs` need a logged-in GUI session (as `tray_quit.rs`); they passed here |

## Fix note — after the dev merge (2f03706)

### Commands run

| command | exit | SHA |
| --- | --- | --- |
| two `agent --settings` launches by hand on a freshly linked binary; `sample` of one child | — (both stuck 10 s at `_dyld_start`, no log; same launches with the already-run binary: lock taken + `handed_over` in < 1 s) | 30791c0 |
| `touch crates/agent/src/main.rs` (fresh link), `make x CMD="cargo nextest run -p agent --test single_instance two_agents"` | 0 (6.9 s) | 840f78b + uncommitted |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` | 0 | 840f78b |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --all-features"` | 0 | 6240286 |
| `make x CMD="cargo nextest run -p ocui-core -p agent -p cli -E '<same filter as above>'"` (253 run, 253 passed) | 0 | 6240286 |
| `make security` (all scanners passed) | 0 | 6240286 |

| files edited |
| --- |
| `crates/agent/tests/single_instance.rs` (`warm_up_binary`, `outputs_of`, race test failure text) |

### Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

### Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| race test red after the merge: iteration 0 "neither launch ended", no log | first exec of a freshly linked `agent` waits ~10 s in `_dyld_start` (macOS checking the new binary; `sample` shows only `_dyld_start`); the merge rebuilt the binary, and the race test's 10 s window was the first exec | every `CARGO_BIN_EXE_agent` spawn with a short window in `single_instance.rs`: `running_holder` waits 30 s (absorbs it; B launches after the holder ran the binary); `after_sigkill` B 30 s; `second_launch_process…` / `ping_helper…` B launch after a holder already ran | `two_agents_launched_together_one_runs_20_times` runs `agent --help` to its end first (≤ 120 s, exit 0 asserted), then the 10 s per-iteration window; a timeout now prints both children's stdout/stderr and the log. Not a code change: no Agent start-up path changed in 030.02 for this |

### Notes

| item | detail |
| --- | --- |
| claim: "first exec … can wait about 10 s in `_dyld_start` while macOS checks the new binary" (test doc) | `sample` at 30791c0 (only `_dyld_start` frame), logs appear after 10 s; second run of the same binary < 1 s |
