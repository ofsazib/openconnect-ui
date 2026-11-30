# 038 — reviewer round 1

verdict: FAIL
mode: normal
pass_sha: eb8d3c0

run: quick. Full gate not run, by policy; test-related not run (run level quick).

## 4.0 reuse (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## New tests

| test                                                                           | result                                                   |
| ------------------------------------------------------------------------------ | -------------------------------------------------------- |
| `agent profiles::tests::menu_profiles_outcomes`                                | PASS                                                     |
| `agent::profiles_startup agent_start_logs_profile_load_failure_without_values` | PASS                                                     |
| `agent::profiles_startup agent_start_logs_profile_count`                       | PASS                                                     |
| `cargo fmt --all --check`                                                      | PASS                                                     |
| `cargo clippy -p agent --all-targets --all-features -D warnings`               | PASS (pre-existing `clippy.toml:21` config warning only) |

4.2 test-related: not run (run level quick).

## Findings

### F1 — Test table N/A for the lower file-size boundary does not hold; boundary untested in the Agent

- `docs/03-backlog/tasks/tooling/038-log-plan.md:23` marks "file of exactly `MAX_FILE_BYTES` comment bytes → `(0, false)`" as N/A because "a file of only `#` comments has no `schema_version` and fails as a missing field, so the lower side gives `(0, true)` too". False: `crates/core/src/profile/codec.rs:303` returns `Ok(Vec::new())` for an empty (comments-only) document, so the lower side is `(0, false)` — which is exactly why the old test failed (`1 MiB + 1` `#` bytes → `(0, false)`, task doc §1).
- Reproduced with a temporary probe calling `menu_profiles(&open_store(..))` (deleted): `#`×MAX → `(0, false)`; `#`×(MAX+1) → `(0, true)`.
- Effect: `menu_profiles_outcomes` asserts only the over side; AC1 ("stays correct if `MAX_FILE_BYTES` changes") is half-covered — a regression that lowered the Agent-visible cap below the core constant would still pass. The boundary is cheap and discriminating here.
- Fixed looks like: in `crates/agent/src/profiles.rs` `menu_profiles_outcomes`, add `assert_eq!(with_file(Some(&vec![b'#'; usize::try_from(MAX_FILE_BYTES).unwrap()])), (0, false));` next to the `+ 1` row, and correct the plan's Test table row to `pass`.
- Class: an N/A in the Test table whose stated reason is not true of the code.
- needs permanent test (the assertion above).

| shape                             | result                                          |
| --------------------------------- | ----------------------------------------------- |
| `#` × MAX_FILE_BYTES              | (0, false) — not refused (contradicts plan N/A) |
| `#` × (MAX_FILE_BYTES + 1)        | (0, true)                                       |
| `#` × (1 MiB + 1) (old literal)   | (0, false)                                      |
| empty file                        | (0, false)                                      |
| `schema_version = SCHEMA_VERSION` | (0, false)                                      |

## Probes

| probe                                                                                         | result                                                |
| --------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| plan matrix: grep both files for literal cap / version copies                                 | none left; only `schema_version = 1` rows             |
| `schema_version = SCHEMA_VERSION + 1`                                                         | (0, true)                                             |
| `schema_version = 0` / `-1` / `i64::MAX` / `"5"` / `5.0`                                      | all (0, true)                                         |
| grep `crates/agent` for `2_097_152`, `2 * 1024 * 1024`, `1_048_576`, `schema_version = [2-9]` | only Settings / reconnect-state files (other schemas) |

## Notes (non-blocking)

- defer: `crates/agent/tests/app_settings_worker.rs:497` asserts literal `schema_version = 3` (copy of `ocui_core::settings::SCHEMA_VERSION`); same class, out of this task's files — follow-up task.
- accept: `make security` passed at eb8d3c0; no invariant touched (test-only diff).
- accept: claims-scan's 6 lines cleared as the impl log says, except plan:23 (F1).

## Commands run

| command                                                                                          | exit          |
| ------------------------------------------------------------------------------------------------ | ------------- |
| `git fetch origin`                                                                               | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc …038-….md`                            | 1 (reuse: no) |
| `make x CMD="cargo nextest run -p agent --lib menu_profiles_outcomes"`                           | 0             |
| `make x CMD="cargo nextest run -p agent --test profiles_startup"`                                | 0             |
| `make x CMD="cargo fmt --all --check"`                                                           | 0             |
| `make x CMD="cargo clippy -p agent --all-targets --all-features -- -D warnings"`                 | 0             |
| `make x CMD="cargo nextest run -p agent --test zz_probe_038 --no-capture"` (temp probe, deleted) | 0             |
| `node scripts/claims-scan.mjs`                                                                   | 0             |
| `make security`                                                                                  | 0             |
