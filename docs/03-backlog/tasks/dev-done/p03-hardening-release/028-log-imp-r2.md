# 028 — implementation round 2 (fix, small)

run: quick · mode: fix · size: small · review: 028-log-rev-r1.md (F1, N1)

## Commands run

| command                                                                                                                                                                                                                                            | exit   | SHA                                                                                  |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ | ------------------------------------------------------------------------------------ |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent --tests --all-features --locked -- -D warnings"`                                                                                                                                     | 0      | a475c3f                                                                              |
| `make x CMD="cargo nextest run -p agent --all-features --locked -E 'test(check_release_release_mode) \| test(release_chain_runs_in_order)'"` before `minimal_fixture` (load 507 → 545, 12 cores): RC-C2 **82.0 s**, chain order 115.1 s, both PASS | 0      | a475c3f's parent + uncommitted                                                       |
| same filter plus the three `release_chain_stops_*` (5 tests at once, load 485 → 564): stops 14.8 s / 43.1 s / 86.9 s PASS; RC-C2 and chain order TIMEOUT 120 s                                                                                     | 100    | a475c3f                                                                              |
| whole `binary(release_check)` (load 520 → 874): trivial tests took 5–10 s (`check_release_usage` 5.3 s, `make_help…` 10.3 s); RC-C1 96.9 s PASS; RC-C2, RC-D1, RC-D2, RC-R1, chain order TIMEOUT; run stopped by me                                | killed | a475c3f + an uncommitted `.config/nextest.toml` test-group (reverted, not committed) |

Files edited: `crates/agent/tests/release_check.rs`, `028-log-plan.md` (_Fix Round 2_).

## Not run

| what                                                          | why                                                                                                                                                                                                                                          |
| ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| a proof that RC-C2 and the chain tests pass well inside 120 s | host load 485–874 on 12 cores during the round, from processes outside this task (three `openAndSavePanelService` at ~200 % CPU each for days, browsers); at this load even a usage-only test takes 5 s; numbers above are what was measured |
| preflight, test-related                                       | run level quick                                                                                                                                                                                                                              |

## Class sweep

| finding                    | class                                                              | siblings checked                                                                                                                 | fixed / tested                                                                                                           |
| -------------------------- | ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| F1 / N1                    | long sequential tables in hdiutil/codesign tests                   | all `release_check` tests: RC-C1, RC-C4, RC-D2, RC-D3, RC-N2 (stub-only, no hdiutil), RC-M3, RC-R1                               | RC-C2 3 parallel runs; RC-M3 split in 4 tests on a minimal fixture; RC-R1 (one real chain, 96 s in the review) unchanged |
| leaked disk-image attaches | a test killed at the timeout (SIGKILL) leaves its mount (plan KL6) | `hdiutil info`: 49 APFS attaches from round 1's pre-HFS+ runs and the APFS probe, plus HFS+ ones from the round's timed-out runs | detached by hand (only images under this task's temp dirs); they kept 49 `diskimages-helper` processes alive             |

## Notes

| item                 | detail                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| For the orchestrator | the code change is in a475c3f. The 120 s budget can't be shown on this host until its load drops; rerun `make x CMD="cargo nextest run -p agent --all-features --locked -E 'test(check_release_release_mode) \| test(/^release_chain_/)'"` on a quieter host. If the budget still binds, the remaining options are a nextest `test-group` for `binary(release_check)` (max 2 at once) or a per-binary `slow-timeout` override: both change `.config/nextest.toml`, so that is a decision for you |
| Claims               | no doc or comment sentence added except test docstrings (scan: none listed)                                                                                                                                                                                                                                                                                                                                                                                                                      |
