# Task 036 — implementer round 5 (fix, run: quick)

## Commands run

| command                                                                                       | exit                                                                        | SHA     |
| --------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- | ------- |
| `make x CMD="cargo fmt --all --check"`                                                        | 0                                                                           | 2e93c76 |
| `make x CMD="cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings"` | 0                                                                           | 2e93c76 |
| `make x CMD="cargo nextest run -p ocui-core control::"`                                       | 0 (27 passed, T-SC7c incl. S1)                                              | 2e93c76 |
| `make x CMD="cargo nextest run -p agent --test control_flow"`                                 | 0 (14 passed)                                                               | 2e93c76 |
| `make security`                                                                               | 2 (KF-019 only: yanked `sha2`, cargo audit + cargo deny; gitleaks no leaks) | 2e93c76 |
| `gitleaks git --log-opts="origin/dev..HEAD" --redact`                                         | 0 (42 commits, no leaks)                                                    | 2e93c76 |
| `node scripts/claims-scan.mjs`                                                                | 0                                                                           | 2e93c76 |
| `node scripts/merge-recheck.mjs --pre-review`                                                 | 0 (`continue`)                                                              | 2e93c76 |

| file edited                                                                                                               |
| ------------------------------------------------------------------------------------------------------------------------- |
| `crates/core/src/control/mod.rs` (module doc)                                                                             |
| `crates/core/src/control/schema_tests.rs` (module doc step 3 and threat line, T-SC7 and T-SC7c docstrings, T-SC7c S1 row) |
| `docs/01-technical-specs/05-security/threat-model.md` (control socket accepted risk)                                      |
| `docs/03-backlog/tasks/p03-hardening-release/036-log-plan.md` (G1-6 row, T&P row, Fix Round 5)                            |

## Not run

| what                      | why                                        |
| ------------------------- | ------------------------------------------ |
| `make test` (writing run) | run: quick; not on the orchestrator's list |
| `test-related`, full gate | run: quick                                 |

## Class sweep

| finding | class                                            | siblings checked                                                                                                                                                          | fixed / tested                                                                                                                                                                                                 |
| ------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r4 F1   | stated limit enumerated by hand over an open set | `git grep` "these shapes pass", "so these pass", "five shapes", "shapes above", "aliased derives pass", "shapes that pass", "Known limit 14" (excluding review/impl logs) | fixed: `schema_tests.rs` threat line ("the step-3 shapes that pass" → "every shape … does not read passes it unseen (step 3 names examples)"); T-SC7c docstring ("the shapes" → "some shapes"); T-SC7c pins S1 |

## Notes

| line                                                                                                  | cleared by                                                            |
| ----------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| `mod.rs` "refuses … whose `#[derive(…)]` attribute (path spelled `derive`) names `Serialize` …"       | T-SC7b (refusing branches); `derives()` `is_ident("derive")`          |
| `mod.rs` "It reads nothing else …, so everything else passes it, for example (T-SC7c)"                | open by statement; examples pinned by T-SC7c (A1, A2, A3, A5, A6, S1) |
| `mod.rs` "and every shape that source check does not read" (not checked, KL14)                        | limit statement, matches KL14                                         |
| `schema_tests.rs` step 3 "these shapes, among others, pass"                                           | T-SC7c                                                                |
| `schema_tests.rs` threat line "every shape [`file_problems`] does not read passes it unseen"          | limit statement, matches KL14                                         |
| T-SC7 docstring "every top-level struct or enum whose `#[derive(…)]` attribute names a serde trait …" | T-SC7 asserts `file_problems(control/mod.rs) == []`                   |
| threat-model "reads nothing else, so everything else passes it, for example: …"                       | KL14 (task doc, orchestrator wording); T-SC7c                         |
| plan G1-6 / T&P rows                                                                                  | same wording as KL14                                                  |

| item for the orchestrator                                                                                                         |
| --------------------------------------------------------------------------------------------------------------------------------- |
| `file_problems` logic unchanged (human decision); only docs plus one T-SC7c row (S1) changed                                      |
| Plan G1-6 and T&P tables re-padded for alignment (whitespace only besides the two cell edits; `git diff -w` shows the edits only) |
| KF-019 (`sha2` yanked) is the only `make security` failure, as on origin/dev                                                      |
| No `.test-evidence*` written (run: quick, no `make test`); reviewer reruns                                                        |
