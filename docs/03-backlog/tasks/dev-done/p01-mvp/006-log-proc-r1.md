# 006 — process fixes, round 1

Reviewed HEAD: 0d624b9. Findings applied by the orchestrator (ORCHESTRATION.md _PASS with edits_ → `process`), alongside a normal fix round for F1.

| Finding | Closed-list item    | Fix                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| r1 F2   | 5 (a log row wrong) | `006-log-plan.md` Test table: T45 → `tests/tunnel_e2e.rs::client_close_leaves_tunnel_running` (a) and `::killed_client_after_connecting_leaves_tunnel_running` (b); T47 → covered inside `tests/tunnel_e2e.rs::sigterm_tears_down_before_exit_0`; T57 → covered inside `helper tunnel::tests::valid_connect_spawns_pinned_binary_with_005_argv`; T58 → `ocui-test-support` `src/fake.rs` fixture (test at `fake.rs:247`) |

No command was needed (row rename only).
