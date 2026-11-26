run: quick

# 010 implementer, round 4 (fix, small)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check"` | 0 | 379e845 |
| `make x CMD="cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"` | 0 | 379e845 |
| `make x CMD="cargo nextest run -p agent -p ocui-core --all-features --locked -E 'binary(reconnect_flow) \| test(reconnect::) \| binary(settings_flow) \| binary(menu_flow)'"` | 0 (63 passed) | 379e845 |
| `make security` | 0 | 379e845 |
| `node scripts/claims-scan.mjs` | 0 (131 lines, all under `docs/03-backlog/`) | 379e845 |
| red check (temporary, reverted): driver without `Input::ProfileGone` → T20m fails (view never clears) | 1 | 379e845 + uncommitted |

| file edited | commit |
| --- | --- |
| `crates/core/src/reconnect/mod.rs` (`Input::ProfileGone`, two table rows), `crates/core/src/reconnect/tests.rs` (T8b, T27 4 × 16), `crates/agent/src/runtime/reconnect.rs` (`policy_profile`, `Profiles` arm, docs), `crates/agent/tests/reconnect_flow.rs` (T20m 6 rows) | 379e845 |
| `010-log-plan.md` (`## Fix Round 4`) | this log's commit |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r3 F1 | driver state keyed by a Profile id, changed by Settings at run time | `grep -n 'profile_id' crates/core/src/reconnect/mod.rs` state fields: `Waiting.profile_id`, `Attempting.profile_id` (ended by `ProfileGone`), `run_drop` / `cancelled` (keyed by `(id, at)`; a stale one matches only its own drop, no retry), `last` (a state, not retried); driver `deps.profiles` (replaced) | T8b, T27, T20m |

## Notes

| line | cleared by |
| --- | --- |
| core table rows `ProfileGone(p)` in `Waiting` / `Attempting` → `Idle` (no marker, `user_stopped` unchanged) | T8b, T27 |
| `reconnect.rs` docs: "when the list no longer holds the Profile the policy is `Waiting` / `Attempting` for, the driver feeds `Input::ProfileGone` … any other list change runs no policy step" | `Profiles` arm (`continue` unless `policy_profile` is gone); T20m rows |

| for the orchestrator | detail |
| --- | --- |
| `010-log-usage.md` | has uncommitted working-tree edits that aren't mine; left as is (as `010-log-orch.md` was in round 3) |
