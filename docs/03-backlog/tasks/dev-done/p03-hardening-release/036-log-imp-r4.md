# 036 — implementer, round 4 (fix, full, run: quick)

## Commands run

| command                                                                                                                                                                                                                               | exit                                                                                                                                                                                                                                            | SHA                           |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core control:: && cargo nextest run -p agent --test control_flow"`                | 0 (27 + 14 passed)                                                                                                                                                                                                                              | b9ea605 + uncommitted         |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                        | 0                                                                                                                                                                                                                                               | b9ea605 + uncommitted         |
| `node scripts/merge-recheck.mjs --pre-review`                                                                                                                                                                                         | 0 (`continue`; origin/dev 2 ahead, docs only)                                                                                                                                                                                                   | cd83db5                       |
| `make x CMD="cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core --test boundaries && cargo nextest run -p ocui-core control:: && cargo nextest run -p agent --test control_flow"` | 0 (boundaries 5/5, control 27/27, control_flow 14/14)                                                                                                                                                                                           | cd83db5                       |
| `make security` (clean tree)                                                                                                                                                                                                          | 2: known (KF-019) — `cargo audit` and `cargo deny`, both `Cargo.lock` and `crates/it/Cargo.lock`: only yanked `sha2 0.11.2` (the 2 `error[yanked]` lines; audit's 2 `yanked` warnings); osv-scanner "No issues found", bans/licenses/sources ok | ba36394 (code tree = cd83db5) |
| `gitleaks git . --log-opts="origin/dev..HEAD" --no-banner`                                                                                                                                                                            | 0 (no leaks)                                                                                                                                                                                                                                    | ba36394                       |

| files edited                                                                                                    |
| --------------------------------------------------------------------------------------------------------------- |
| `crates/core/src/control/mod.rs` (module doc)                                                                   |
| `crates/core/src/control/schema_tests.rs` (module doc, `file_problems` / T-SC7 / T-SC7b docstrings, new T-SC7c) |
| `crates/agent/tests/control_flow.rs` (`helper_setup: None`)                                                     |
| `docs/01-technical-specs/05-security/threat-model.md` (entry point, accepted-risk bullet)                       |
| `docs/03-backlog/tasks/p03-hardening-release/036-log-plan.md` (G1-6 row, Threat & Probe row, Fix Round 4)       |

## Not run

| what                            | why                                         |
| ------------------------------- | ------------------------------------------- |
| `make test` (final writing run) | run level quick: not on the quick Runs list |

## Class sweep

| finding       | class                                              | siblings checked                                                                                                                                                                                                                                | fixed / tested                                                                |
| ------------- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| r3 F1         | claim wider than a guard over an open set (rule 5) | `grep -rn "hand-written\|closed-world\|closes \`control" crates/core/src/control docs/01-technical-specs`: only `schema_tests.rs:30`(row items: a second impl of a derived trait does not compile, true) and the`file_problems` message strings | narrowed (human option 2); limit pinned by T-SC7c (A1, A2, A3, A5, A6 → `[]`) |
| merge 6dcbb5a | new `ControllerDeps` field                         | `grep -rn "helper_setup" crates/agent/tests`: every other harness already sets it                                                                                                                                                               | `control_flow.rs`; workspace clippy `--all-targets` compiles                  |

## Notes

| line                                                                                                                    | cleared by                                                                                                     |
| ----------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `mod.rs:16-17` table rows: allow-listed serde attributes, exact variants                                                | T-SC3, T-SC8 (unchanged)                                                                                       |
| `mod.rs:17-21` / `schema_tests.rs:33-38` what `file_problems` refuses (top-level and inline-module items, last segment) | T-SC7, T-SC7b                                                                                                  |
| `mod.rs:21-24` / `schema_tests.rs:39-42` shapes that pass                                                               | T-SC7c                                                                                                         |
| `schema_tests.rs:51-53` a reached impl that writes a key is `unlisted type`                                             | T-SC5c (field type, `<map>`) — same `let … else` branch                                                        |
| `mod.rs:25-27`, `schema_tests.rs:54-55`, threat model: strict parsing, `deny_unknown_fields`, 64 KiB                    | `MAX_FRAME_LEN = 64 * 1024` (`ipc/frame.rs:11`); existing refusal tests T-S15 and the control round-trip tests |
| threat model: same-uid peer, team-id `<bundle id>.cli` signature                                                        | T-S3, T-S5                                                                                                     |

| for the orchestrator                                                                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| KL14 wording: matches b9ea605's task-doc text (same five shapes, same boundary); task doc not edited                                                       |
| KF-018 and KF-003 pass on the merged HEAD (`boundaries` 5/5)                                                                                               |
| Threat model accepted-risk bullet names the owner as "project owner (decision at task 036's review round 3)"; adjust if the human wants another owner line |
