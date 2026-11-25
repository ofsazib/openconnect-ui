# 003 — process fixes, round 2

Review: 003-log-rev-r2.md (scoped, reviewed HEAD ec697db). Every blocking finding is `[process]`.

| finding                                  | list item             | fix                                                                                       |
| ---------------------------------------- | --------------------- | ----------------------------------------------------------------------------------------- |
| F1 plan Test table has no rows for r1 F1 | 5 (a log row missing) | added the reviewer's four rows to `003-log-plan.md` _Test Table_, before the _Claims_ row |

- | r1 F1 open fails mid-day | rolling::tests::failed_open_drops_only_that_line_and_the_next_write_opens_again; rolling::tests::unwritable_dir_fixed_before_the_next_line_gets_that_line | pass (d768a0e) |
- | r1 F1 open fails at the UTC roll | rolling::tests::failed_open_at_the_utc_roll_drops_only_that_line | pass (d768a0e) |
- | r1 F1 write error mid-day | rolling::tests::write_error_mid_day_drops_only_that_line | pass (d768a0e) |
- | r1 F1 planted non-file still drops the day | T25 rolling::tests::planted_symlink_or_dir_at_todays_name_is_not_written | pass (d768a0e) |

No command needed (item 5). Result: green → PASS, pass_sha ec697db.
