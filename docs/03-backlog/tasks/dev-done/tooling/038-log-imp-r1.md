# 038 — implementer round 1

run: quick

## Commands run

| command                                                                                                                                                                                                                                                                                            | exit | SHA                                           |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | --------------------------------------------- |
| `node scripts/merge-recheck.mjs --pre-review` → `continue`                                                                                                                                                                                                                                         | 0    | e56f152                                       |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent --all-targets --all-features -- -D warnings && cargo check -p agent --all-targets --all-features && cargo nextest run -p agent --lib menu_profiles_outcomes && cargo nextest run -p agent --test profiles_startup"` (3/3 tests pass) | 0    | e56f152 (clean tree)                          |
| `make security-db` (fresh worktree setup)                                                                                                                                                                                                                                                          | 0    | e56f152                                       |
| `make security`                                                                                                                                                                                                                                                                                    | 0    | e56f152 (clean tree)                          |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                                                                     | 0    | e56f152 + uncommitted (plan status, this log) |

| file edited                                     |
| ----------------------------------------------- |
| `crates/agent/src/profiles.rs`                  |
| `crates/agent/tests/profiles_startup.rs`        |
| `docs/03-backlog/tasks/tooling/038-log-plan.md` |

## Not run

| what                    | why             |
| ----------------------- | --------------- |
| preflight, test-related | run level quick |

## Class sweep

| finding                                    | class                                                | siblings checked                                                                                                                                                                                                                                                                                                                                                              | fixed / tested                     |
| ------------------------------------------ | ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| literal Profile file cap in Agent test     | literal copy of a core size cap in `crates/agent`    | `grep -rn "1024 \* 1024" crates/agent` — only the fixed line                                                                                                                                                                                                                                                                                                                  | fixed (`MAX_FILE_BYTES + 1`)       |
| literal unsupported Profile schema version | literal `schema_version = N` in `crates/agent` tests | `grep -rn "schema_version = [0-9]" crates/agent`: profiles.rs / profiles_startup.rs hits are all `= 1` (valid migrated version, not a limit); `= 99` in `menu_profiles_outcomes` switched to `SCHEMA_VERSION + 1`; `app_settings_worker.rs` / `settings_worker.rs` / `reconnect_flow.rs` hits are Settings / reconnect-state files (other schemas), outside this task's files | fixed in scope; others noted below |

## Notes

| line                                                        | cleared by                                                                                                |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| plan:23 lower boundary covered in core `codec_tests.rs:349` | `file_size_cap_is_checked_before_parsing` asserts a file of exactly `MAX_FILE_BYTES` decodes to 1 Profile |
| plan:38 every sibling hit checked                           | Class sweep table above                                                                                   |
| both files: "`SCHEMA_VERSION + 1` cannot overflow"          | `const _: () = assert!(SCHEMA_VERSION < i64::MAX)` (compile-time)                                         |

| for the orchestrator                                                                                                                                                                                                                                                               |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/agent/tests/app_settings_worker.rs:497` asserts `starts_with("schema_version = 3\n")`, a literal copy of `ocui_core::settings::SCHEMA_VERSION`; out of this task's files (Scope: "in the same files"), passes today, would go stale on a Settings v4 — candidate follow-up |
| clippy prints a pre-existing `clippy.toml:21` warning (`nix::...::LocalPeerPid` not reachable from `agent`); not from this diff, exit 0                                                                                                                                            |
| the combined `-E` nextest filter command was refused by the auto-mode permission classifier; the same two tests ran by `--lib` name filter and `--test profiles_startup` instead                                                                                                   |
| Red side: both tests failed on `dev` @ `e86efae` (task doc §1); not re-run red here                                                                                                                                                                                                |
