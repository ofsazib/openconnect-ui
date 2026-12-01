# 029 — implementer round 2

run: quick · mode: fix (small) · last code commit 4ff9f48

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | 4ff9f48 |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --locked && cargo nextest run -p agent --no-fail-fast -E 'binary(helper_setup_flow) \| binary(menu_flow) \| binary(password_prompt_flow) \| binary(trust_flow)'"` (78 pass) | 0 | 4ff9f48 (clean tree) |
| `make security` | 2: `cargo audit`, `cargo audit (crates/it)`, `cargo deny`, `cargo deny (crates/it)` fail on yanked `sha2 0.11.2` (`Cargo.lock`, `crates/it/Cargo.lock`, unchanged from `origin/dev`); gitleaks "no leaks found" ×2, osv-scanner "No issues found", semgrep no finding | 4ff9f48 (clean tree) |

Files edited: `crates/agent/src/runtime/helper_check.rs`, `crates/agent/src/ui/controller.rs`, `crates/agent/tests/helper_setup_flow.rs`, `README.md`, `029-log-plan.md` (D13, Test table, probe row, _Fix Round 2_).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `make security` green | yanked `sha2 0.11.2` in both lock files, pre-existing on `origin/dev`; out of scope by the orchestrator's ruling (separate task) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| sec F1 | a side effect committed before the authorization (the administrator prompt) it depends on | `install_task` (now `run_op` only); `run_op` (no write before `run`); `UiModel::on_helper_request` (UI state only); Install / Update (no Helper message before the prompt); `check_task` (read-only, after the op) | pre-send dropped; `rev_remove_not_done_keeps_kill_switch` (Cancelled, Refused ×3, Failed, Done → 0 `KillSwitchOff`), `remove_runs_uninstall_without_kill_switch_off` |

## Notes

| line | cleared by |
| --- | --- |
| `helper_check.rs` docs "It sends the Helper nothing: a `Remove` leaves the kill switch to the uninstall script … a Remove that ends `Cancelled`, `Refused` or `Failed` before the script ran leaves the kill switch as it was" | `rev_remove_not_done_keeps_kill_switch`; `install_task` body (no Helper I/O) |
| controller docs "nothing is sent to the Helper first" | same test |
| README "once the job is stopped it flushes the kill switch's pf anchor and removes its state file (a cancelled or failed Remove leaves the kill switch as it was)" | `helper-install.sh` `do_uninstall` (`unload` → `release_kill_switch`), `uninstall_leaves_nothing_behind` (state file gone), `rev_remove_not_done_keeps_kill_switch` |
| README manual removal: `pfctl -a com.apple/250.<id> -F rules`, `rm …/Application Support/<id>/killswitch.toml` | the anchor and path of `helper-install.sh` `release_kill_switch` / `paths()` |
| Round 1 test `remove_sends_kill_switch_off_first` | replaced by `remove_runs_uninstall_without_kill_switch_off` (asserts 0) |
