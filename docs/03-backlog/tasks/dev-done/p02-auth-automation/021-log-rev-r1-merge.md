# Task 021 — review round 1, merge re-check

verdict: PASS (scoped)
mode: merge
pass_sha: 42bfa7a1dfcc93dc5ab768bd97012020f600af19

Scope: merge commit 42bfa7a (origin/dev e83a747, task 010, into 15ca960; earlier PASS 686f3a0).
Full gate not run, by policy; run: quick, so no test-related either.

## 4.0 reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## Tests

- I did not rerun the agent tests the merge touches (reconnect_flow, settings_flow, menu_flow, login_item_worker) with nextest: the permission classifier denied the command. I rely on the orchestrator's run on 42bfa7a: nextest -p ocui-core -p agent --all-features 460/460, clippy all-features / no-default-features clean, fmt, make security exit 0.
- test-related: not run (run: quick).

## Merge resolution checked

- controller.rs: `login_worker` (LoginItemWorker) and `driver_tx` / `reconnect_driver` sit side by side. `UiMsg::LoginItemDone` goes to `settings_update`, and `SettingsEffect::LoginItem` goes to the login worker. Shutdown order: Settings worker, then the login worker are joined before `runtime.shutdown_timeout`. The reconnect driver is a runtime task and is dropped there, then the keeper is drained. This matches dev's order with the login worker added, as the docstring says.
- tray.rs: `login_item: Arc::new(crate::MacLoginItem)` and dev's `clock`, `random` and `marker_dir` are all passed to ControllerDeps. main.rs gets dev's `marker_dir`.
- lib.rs, platform/mod.rs, runtime/mod.rs, core lib.rs: both sides' declarations and docs are kept. Dev's new `platform::files` gets `#[forbid(unsafe_code)]`. `runtime::{marker_file, reconnect}` inherit the `runtime` forbid. `core::reconnect` gets the workspace forbid.
- reconnect_flow.rs: the only additions are `#![forbid(unsafe_code)]`, `NoLoginItem` (a LoginItem that does nothing) and `login_item:` in the harness. No test of task 010 changed.
- crates/agent/Cargo.toml `[lints]` still matches `[workspace.lints]` entry for entry, except `unsafe_code = "deny"`. Dev's `nix` dependency is used only under the forbidden `files` module.
- architecture.md: dev's `reconnect.toml` lines and task 021's login_item line both kept.

## Probes (G6 over dev's new modules and test roots; run on a temporary `git archive 42bfa7a` copy in /tmp, now deleted)

Each probe was `#[allow(unsafe_code)] fn __rev_probe() { unsafe {} }` added to the file, checked with `cargo check --all-targets --all-features --keep-going`.

| shape                                                         | result                               |
| ------------------------------------------------------------- | ------------------------------------ |
| crates/agent/src/platform/files.rs (dev, new)                 | E0453, refused                       |
| crates/agent/src/runtime/reconnect.rs (dev, new)              | E0453, refused                       |
| crates/agent/src/runtime/marker_file.rs (dev, new)            | E0453, refused                       |
| crates/core/src/reconnect/mod.rs (dev, new)                   | E0453, refused                       |
| crates/core/src/reconnect/marker.rs (dev, new)                | E0453, refused                       |
| crates/agent/tests/reconnect_flow.rs (dev root, merge forbid) | E0453, refused                       |
| crates/agent/tests/menu_flow.rs (both sides changed)          | E0453, refused                       |
| crates/agent/tests/settings_flow.rs (both sides changed)      | E0453, refused                       |
| control: crates/agent/src/platform/login_item.rs              | compiles (warning only)              |
| `grep -L 'forbid(unsafe_code)' main.rs tests/*.rs`            | prints nothing                       |
| `unsafe` outside login_item.rs (grep crates)                  | none; login_item.rs has 5 `unsafe {` |

## Claims

- app.md:175 (main.rs, each tests/*.rs root and the modules declared in lib.rs / platform/mod.rs other than platform and login_item forbid unsafe): holds after the merge (probes above).
- ADR 0006 (five one-call blocks only in login_item.rs; core, helper and test-support keep `lints.workspace = true`): holds.
- lib.rs:9-10 and platform/mod.rs:1-2 module docs: hold.

## Findings

None.

## Not re-reviewed

Task 010's own code and tests (reviewed under task 010). Task 021's behaviour outside the conflict-resolved files (its PASS at 686f3a0 stands). I did not run the agent integration tests myself (command denied; see Tests).

## Commands run

| command                                                                                                                      | exit                             |
| ---------------------------------------------------------------------------------------------------------------------------- | -------------------------------- |
| git fetch origin                                                                                                             | 0                                |
| git diff / git show --cc 42bfa7a (stats, combined diff, controller, docs)                                                    | 0                                |
| node scripts/test-evidence.mjs check --app app --task-doc .../021-open-at-login-from-settings.md                             | 1 (reuse: no)                    |
| cargo check -p agent -p ocui-core --all-targets --all-features --keep-going (probe copy, core probes)                        | 101 (expected)                   |
| cargo check -p agent ... (probe copy, agent src probes)                                                                      | 101 (expected)                   |
| cargo check -p agent ... (probe copy, test-root probes + login_item control)                                                 | 101 (expected; control compiled) |
| make x CMD="cargo nextest run -p agent --test reconnect_flow --test settings_flow --test menu_flow --test login_item_worker" | denied by permission classifier  |
