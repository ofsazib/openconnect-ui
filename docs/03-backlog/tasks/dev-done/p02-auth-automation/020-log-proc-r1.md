# 020 — process fixes, round 1

Closes review round 1 normal finding 2 (`process`, closed-list item 5: a log row missing). The
plan's Test table names that differ from the built tests (the plan and impl logs are not edited;
this file is the missing _Build notes_ rows). Found with `grep -rln "fn <name>" crates`.

| plan row | as built |
| --- | --- |
| T2 / T3 | `crates/core/src/profile/codec_tests.rs` `schema_version_other_than_1_or_2_is_refused`, plus the rows in `crates/agent/tests/profile_store.rs`'s table |
| T16 (three orders) | all three inside `crates/agent/src/runtime/sso_tests.rs` `cancel_kills_and_sends_nothing` |
| T27 | `crates/agent/tests/reconnect_flow.rs` `sso_no_cookie_gives_up_and_starts_nothing` |
| T27b | `crates/agent/tests/reconnect_flow.rs` `sso_cookie_rejected_gives_up_notifies_and_starts_nothing` |
| T27c | `crates/agent/tests/reconnect_flow.rs` `sso_wake_with_no_cookie_starts_nothing` |
| T27d | `crates/agent/tests/reconnect_flow.rs` `sso_network_change_with_no_cookie_starts_nothing` |
| T29 | a table row in `crates/core/src/ui_model/reconnect_tests.rs` |
| T35 / T37b | `crates/agent/tests/reconnect_flow.rs` `sso_click_signs_in_off_the_main_thread_then_connects_with_the_cookie` and `sso_without_pin_probes_first` (the trust-then-sign-in half is round 2's finding 1) |
| T35 refused row | `crates/agent/tests/reconnect_flow.rs` `sso_profile_failing_try_from_is_refused` |
