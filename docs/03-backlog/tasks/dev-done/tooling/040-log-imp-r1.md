# 040 — implementer round 1

## Commands run

| command                                                                                   | exit                                                                                                                     | SHA                   |
| ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | --------------------- |
| `make security` (before the change)                                                       | 2: `error[yanked]` sha2 0.11.2 in `Cargo.lock` and `crates/it/Cargo.lock` (cargo audit ×2, cargo deny ×2)                | 9727f32               |
| `make x CMD="cargo update -p sha2 --precise 0.11.3"`                                      | 0: `Updating sha2 v0.11.2 -> v0.11.3`                                                                                    | 9727f32 + uncommitted |
| `make x CMD="cargo update --manifest-path crates/it/Cargo.toml -p sha2 --precise 0.11.3"` | 0: `Updating sha2 v0.11.2 -> v0.11.3`                                                                                    | 9727f32 + uncommitted |
| `git diff Cargo.lock crates/it/Cargo.lock`                                                | 0: only sha2 `version` and `checksum` lines change, in each lockfile                                                     | 9727f32 + uncommitted |
| `node scripts/merge-recheck.mjs --pre-review`                                             | 0: `continue` (origin/dev not moved)                                                                                     | eb09ea5               |
| `make security` (clean tree)                                                              | 0: gitleaks "no leaks found" ×2; advisories/bans/licenses/sources ok ×2 (root, crates/it); osv-scanner "No issues found" | eb09ea5               |
| `make x CMD="cargo nextest run -p ocui-core totp"`                                        | not run: denied by the session's permission classifier                                                                   | eb09ea5               |

| file edited                                     |
| ----------------------------------------------- |
| `Cargo.lock`                                    |
| `crates/it/Cargo.lock`                          |
| `docs/03-backlog/tasks/tooling/040-log-plan.md` |

## Not run

| what                                                                                             | why                                                                                                                     |
| ------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| AC 3 / §13 line 2: 019 TOTP tests (`cargo nextest run -p ocui-core totp`)                        | the test command (via `make x`) was refused twice by the Claude Code auto-mode permission classifier; not routed around |
| AC 3 / §13 line 2: 031 manifest tests (`cargo nextest run -p helper copy_`, `-p ocui-core copy`) | same refusal                                                                                                            |
| preflight / test-related / `make test`                                                           | run level quick                                                                                                         |

## Class sweep

| finding                   | class                        | siblings checked                                                                | fixed / tested                     |
| ------------------------- | ---------------------------- | ------------------------------------------------------------------------------- | ---------------------------------- |
| yanked sha2 in a lockfile | yanked crate in any lockfile | `Cargo.lock`, `crates/it/Cargo.lock` (the only two; `make security` scans both) | both fixed; `make security` exit 0 |

## Notes

| line               | cleared by                                                                 |
| ------------------ | -------------------------------------------------------------------------- |
| 040-log-orch.md:17 | orchestrator's own log line; diff is lockfile-only                         |
| 040-log-plan.md:10 | `grep -n 'sha2\|yank' deny.toml osv-scanner.toml` → only `yanked = "deny"` |
| 040-log-plan.md:27 | task doc §13 line 3 marks N/A                                              |
| 040-log-plan.md:28 | `git diff` row above                                                       |
| 040-log-plan.md:34 | `git diff` row above                                                       |
| 040-log-plan.md:71 | Test table rows for each AC / §8 / §9b / §13 line                          |

| for the orchestrator                                                                                                                                                   |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| sha2 0.11.3 is the newest 0.11.x and not yanked (crates.io index); §8 fallback not used; root `Cargo.toml` requirement `"0.11.2"` (caret) unchanged, it accepts 0.11.3 |
| no deny.toml / audit exception existed, nothing removed                                                                                                                |
| `docs/03-backlog/known-failures.md` KF-019 can be closed after merge (not edited here: outside Sections 2/3)                                                           |
| the two AC 3 test runs need a reviewer or a permission grant to run                                                                                                    |

## Addendum — AC 3 evidence (human-run, 2026-12-01 09:46)

Appended by the orchestrator on the human's decision: the human had the coordinator session run the AC 3 test commands the classifier refused, on eb09ea5 in this worktree. These rows close the two `not run` rows above.

| AC / row                                              | Command                                                                           | Result    | SHA     |
| ----------------------------------------------------- | --------------------------------------------------------------------------------- | --------- | ------- |
| AC 3, §13 line 2, §9b (019 TOTP)                      | `make x CMD="cargo nextest run -p ocui-core totp"`                                | 27 passed | eb09ea5 |
| AC 3, §13 line 2, §9b (031 manifest parse)            | `make x CMD="cargo nextest run -p ocui-core copy"`                                | 13 passed | eb09ea5 |
| AC 3, §13 line 2, §9b (031 copy_install / copy_check) | `make x CMD="cargo nextest run --workspace -E 'package(helper) & test(/copy_/)'"` | 26 passed | eb09ea5 |

Note: with `-p helper` alone, 3 tests fail with `fake-openconnect missing: run the tests with --workspace` — a test-harness requirement (the fixture binary is built only in a workspace run), not caused by this change; the `--workspace` run above is the valid one.
