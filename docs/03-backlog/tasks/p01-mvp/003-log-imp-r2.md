# 003 — implementation log, round 2

run: quick · mode: fix (small) · code commit: d768a0e

## Commands run

| command                                                                                                                                                                                           | exit | SHA                  |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | -------------------- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core --no-fail-fast -E 'test(~logging::)'"` → 39 passed | 0    | d768a0e (clean tree) |
| `node scripts/claims-scan.mjs -- crates/core/src/logging/rolling.rs`                                                                                                                              | 0    | d768a0e              |

| files edited                         |
| ------------------------------------ |
| `crates/core/src/logging/rolling.rs` |

## Not run

| what                    | why             |
| ----------------------- | --------------- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class                                                       | siblings checked                                                                                    | fixed / tested                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------- | ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| F1      | claim about what an I/O error drops vs what the writer does | open error mid-day, open error at the UTC roll, write error mid-day, planted non-file (G5), restart | open retried on the next write: `failed_open_drops_only_that_line_and_the_next_write_opens_again`, `failed_open_at_the_utc_roll_drops_only_that_line`, `unwritable_dir_fixed_before_the_next_line_gets_that_line`; write error: `write_error_mid_day_drops_only_that_line`; G5 unchanged: T25 `planted_symlink_or_dir_at_todays_name_is_not_written` passes; restart: fresh `RollingFile` opens on first write (T8 path) |

## Notes

| item                                                                                                                                                                                                                                                  | note                                                                                                                        |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| claim: `RollingFile` doc "What is dropped: a line whose open or write fails (the next line opens or writes again); every line after the day's `log file full` line; every line of a day whose file name holds a symlink, directory or other non-file" | cleared by the four new tests above, T7 (cap) and T25 (planted non-file)                                                    |
| KL9 ("A failed open or write … drops that line silently")                                                                                                                                                                                             | now matches the code; no doc change needed                                                                                  |
| retry rate                                                                                                                                                                                                                                            | each line of a day whose open failed tries one `lstat` + open on the worker thread; no back-off (not on the logging thread) |
| red evidence                                                                                                                                                                                                                                          | the review's R12 probe failed on e4f426c; the same shape is now `unwritable_dir_fixed_before_the_next_line_gets_that_line`  |
