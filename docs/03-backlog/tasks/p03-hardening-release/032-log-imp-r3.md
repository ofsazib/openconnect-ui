# 032 — implementation log, round 3

run: quick · mode: fix · size: full · review `032-log-rev-r2.md` F1 · fix commit `4275f62` (plan `## Fix Round 3` in the same commit)

## Commands run

| command | exit | SHA |
| ------- | ---- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy -p helper --all-targets --all-features --locked -- -D warnings"` (also `-p ocui-test-support` before the T30 rework) | 0 | c3e0dd3 + uncommitted (= 4275f62 code) |
| `make x CMD="cargo nextest run -p helper --no-fail-fast -E 'test(/killswitch/) \| binary(killswitch_e2e) \| binary(install_script) \| binary(hostile)'"` run 1 (15-min load ~21) | 100: 76 pass; KF-009 fail, KF-010 and KF-011 timeout (120 s); every kill-switch test incl. T45, T29 and the new rows pass | c3e0dd3 + uncommitted (before the T30 one-install rework) |
| `make x CMD="cargo nextest run -p helper --no-fail-fast -E 'binary(killswitch_e2e) \| (binary(install_script) & test(/uninstall_/))'"` | 0 (21/21) | c3e0dd3 + uncommitted (= 4275f62 code) |
| `make x CMD="cargo nextest run -p helper -E '<KF-009, KF-010, KF-011 alone>'"` | 0 (3/3; 30 s, 58 s, 86 s) | c3e0dd3 + uncommitted (= 4275f62 code) |
| same batch as run 1, run 2 | 0 (79/79) | c3e0dd3 + uncommitted (= 4275f62 code) |
| `node scripts/merge-recheck.mjs --pre-review` | `merge-dev` (origin/dev moved; 47 paths, see Notes) | 4275f62 |

Files edited: `crates/helper/src/killswitch.rs`, `crates/helper/src/killswitch_tests.rs`, `crates/helper/src/tunnel/mod.rs`, `crates/helper/src/tunnel/killswitch_tests.rs`, `crates/helper/tests/killswitch_e2e.rs`, `crates/helper/tests/common/mod.rs`, `crates/helper/tests/install_script.rs` (T30 one install), `crates/test-support/src/fake_pf.rs`, `docs/03-backlog/known-failures.md` (KF-009, KF-010, KF-011), `032-log-plan.md` (`## Fix Round 3`).

## Not run

| what | why |
| ---- | --- |
| final writing run (`make test`), evidence files | run level quick (`run-level-guard.mjs`), and the stale check says `merge-dev` |
| test-related, preflight, full gate, `make security` | run level quick; no dependency change |
| ocui-core / agent tests | no core or agent file changed this round |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| ------- | ----- | ---------------- | -------------- |
| r2 F1 | a wait shorter than the budget of the work it waits on | start task arm wait; `ClearKillSwitch` reply (no timeout); tunnel unit waits `kill_switch_is`, `wait_state`, Kick reload loop, `spawned_ready` (fake openconnect only: kept); `FakePf::wait_for_line` / `open_gate`; e2e session reads; `common` `ready` line; `hostile` / `tunnel_e2e` (no arm); Agent `COMMAND_DEADLINE` 30 s vs production 12 s + 5 s | arm wait from the config (3 new unit tests); `PF_WAIT`, e2e `session()`, `READY_WAIT`; T45, T29 pass in both batches |

## Notes

| item | cleared by |
| ---- | ---------- |
| `TEST_ARM_WAIT` doc "2 × 30 s + 2 s", `arm_wait()` doc "each at least two operation budgets" | `arm_wait_covers_two_budgets_per_config` |
| `with_kill_switch` doc "never gives up before the worker's own operation budgets run out" | `with_kill_switch_takes_the_workers_arm_wait` + the budget test |
| `PF_WAIT` doc "longer than … 62 s" | `pf_wait_outlasts_the_test_arm_wait` |
| `READY_WAIT` doc (restore before `ready`) | const = `WAIT` + `TEST_BUDGET`; restore is one operation |
| T29 cause | the reviewer's 14.1 s = 12 s `ARM_WAIT` + start; fixed by the same change, so no KF row |
| for the orchestrator: KF-009, KF-010, KF-011 need tracking tasks | — |
| for the orchestrator: `merge-dev`. origin/dev changed: `Cargo.lock`, `Cargo.toml`, `crates/agent/**` (platform, runtime history/reconnect, ui, 9 flow tests), `crates/core/**` (history, traffic, settings_model, ui_model, lib.rs, Cargo.toml), `docs/01-technical-specs/01-architecture/architecture.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/03-backlog/known-failures.md` (KF ids may clash with 009–011 on merge) | final runs after the merge |
