# 032 — process fixes, round 1

Review: 032-log-rev-r1.md F3 (`process`, item 5: a log row wrong). Applied by the orchestrator on 2026-11-30 15:05.

| Finding  | Fix                                                                                                                           | Evidence                                                                                                                                    |
| -------- | ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| F3 (T18) | plan Test table T18 renamed to `platform::state_file_tests::{refused_file_shapes, refused_dir_shapes, write_path}`            | `grep -n "fn refused_file_shapes\|fn refused_dir_shapes\|fn write_path" crates/helper/src/platform/state_file_tests.rs` → lines 45, 98, 123 |
| F3 (T26) | plan Test table T26 `restart_with_failing_load_reports_degraded` → `restart_with_failing_pfctl_still_serves` (its `"f"` case) | `crates/helper/tests/killswitch_e2e.rs:146`                                                                                                 |
