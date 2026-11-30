# 024 — implementation log, round 2 (small fix)

## Commands run

| command                                                                | exit                                                                                                                                         | SHA                 |
| ---------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| `cargo nextest run -p ocui-core hotkey`                                | 0 (20/20, incl. `ui_model::hotkey_tests::blocked_table`)                                                                                     | 00922c0 (same tree) |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | 0                                                                                                                                            | 00922c0 (same tree) |
| `cargo fmt --all --check`                                              | 0                                                                                                                                            | 00922c0 (same tree) |
| `make security`                                                        | 2: only `gitleaks (commits)` on bd573f6, 16d8f7b, 1dbdc1a (task 030 branch, not in this branch) = known (KF-015); every other scanner passed | 00922c0             |
| `node scripts/claims-scan.mjs`                                         | 0                                                                                                                                            | 00922c0             |

| files edited (00922c0)                                                                                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/core/src/ui_model/hotkey_tests.rs` (F1 row), `crates/core/src/settings_model/mod.rs` (F2), `crates/core/src/ui_model/mod.rs` (N2), `024-log-plan.md` (_Fix Round 2_) |

## Not run

| what        | why                                     |
| ----------- | --------------------------------------- |
| `make test` | on the quick run level's never-run list |

## Class sweep

| finding | class                                            | siblings checked                                          | fixed / tested                                                             |
| ------- | ------------------------------------------------ | --------------------------------------------------------- | -------------------------------------------------------------------------- |
| F1      | a matrix row claimed `pass` with cells not built | every action × `QuitWaiting` cell of PF1                  | reachable cell tested; 3 unreachable cells N/A in the plan's _Fix Round 2_ |
| F2      | a doc line moved off its item                    | the doc line of each filter fn in `settings_model/mod.rs` | `confirm_passes` doc restored; the others hold                             |

## Notes

| line                                       | cleared by                                                                         |
| ------------------------------------------ | ---------------------------------------------------------------------------------- |
| ADR 0011 l.22–23 (unchanged since round 1) | as in round 1's Notes                                                              |
| N1, N3, N4 of the review                   | not applied (accept notes; N1 is a follow-up candidate: muda shows ⌫ for `Delete`) |
