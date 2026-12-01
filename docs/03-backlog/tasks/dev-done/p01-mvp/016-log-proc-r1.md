# 016 — process fixes, round 1

Review r1 F2 [process] (closed list item 5: a log row or status field missing or wrong), closed by the orchestrator at e336562's successor:

| fix                                                                                                       | where                                                  |
| --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| AC6 `make security` row status `not run` → `pass (765c4c1; implementer final runs, make security exit 0)` | `016-log-plan.md` Test table                           |
| new row `otp_events_fail_the_scenario` — pass (765c4c1)                                                   | `016-log-plan.md` Test table, after `only_idle_passes` |
| new row `own_awaiting_otp_is_disconnected_then_idle` — pass (765c4c1)                                     | same                                                   |
| new row `the_fake_helper_refuses_provide_otp` — pass (765c4c1)                                            | same                                                   |

Evidence: `016-log-imp-r1.md` (task 018 merge fix section) records the three tests and `make security` exit 0 at 765c4c1. No command rerun needed.
