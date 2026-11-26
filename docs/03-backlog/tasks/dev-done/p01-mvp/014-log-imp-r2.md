# 014 — implementer round 2

run: quick · mode: fix · size: small · reviews: `014-log-rev-r1.md` (F1), `014-log-rev-r1-sec.md` (wording applied by the orchestrator in fc63f28) · last code commit: 689ab4d · plan: `014-log-plan.md` → _Fix Round 2_

## Commands run

| command                                                                                                                                                                                                                                                                                                                                                                                                                      | exit | SHA                              |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | -------------------------------- |
| red check: Tunnel `Suspended` arm without the `GaveUp` branch → `give_up_wins_over_tunnel_suspended` fails (`KeychainLocked`: icon `Disconnected`)                                                                                                                                                                                                                                                                           | 101  | 07a23bb + uncommitted (reverted) |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --all-features --locked && cargo check --workspace --all-targets --no-default-features --locked && cargo nextest run -p ocui-core --lib -E 'test(/ui_model::/)' && cargo nextest run -p agent --test menu_flow --test password_prompt_flow"` (45 + 38 passed) | 0    | 689ab4d                          |
| `make security` (all scanners passed)                                                                                                                                                                                                                                                                                                                                                                                        | 0    | 689ab4d                          |
| `node scripts/claims-scan.mjs` (137 lines: the 8 code/spec lines cleared in r1, 129 in task doc / log files)                                                                                                                                                                                                                                                                                                                 | 0    | 689ab4d                          |

Files edited: `crates/core/src/ui_model/mod.rs`, `crates/core/src/ui_model/reconnect_tests.rs`, `docs/03-backlog/tasks/p01-mvp/014-log-plan.md`.

## Test table (rows added)

| source                                                                       | test                                                                                                                                                                                                                                                                                                                                    | status |
| ---------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| r1 F1; §6 last AC; §8 last case; §13 last row                                | `ui_model::reconnect_tests::give_up_wins_over_tunnel_suspended`: `GaveUp{KeychainLocked\|KeychainDenied\|NoPassword, 1}` × Tunnel `Suspended` → icon `Error`, `Error: <text> — gave up after 1 attempt`, both Profile items enabled, unchecked; every `GiveUpReason` × attempts 0/1/2 → same text as the `Idle` row                     | pass   |
| r1 F1; §2/§4c (policy `Suspended` keeps the row; `Disconnecting` precedence) | `ui_model::reconnect_tests::tunnel_suspended_rows_besides_give_up`: policy `Suspended` + Tunnel `Suspended` → `Disconnected`, `Paused for sleep — Work`; no view → same; `Attempting` / `Offline` → their rows; `GaveUp` + `Disconnecting` → `Disconnecting…`, then `Suspended` → give-up row; view cleared → `Paused for sleep — Work` | pass   |

## Not run

| what                                   | why        |
| -------------------------------------- | ---------- |
| `make test`, `test-related`, preflight | run: quick |

## Class sweep

| finding | class                                                          | siblings checked                                                                                                                                                                                                                                                                                                              | fixed / tested                                                                                  |
| ------- | -------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| r1 F1   | precedence of a Tunnel state row over the policy's give-up row | `grep -rn "Paused for sleep\|ReconnectView::GaveUp" crates/*/src`: policy `Suspended`/`Offline` rows (`ui_model/mod.rs:16-17`, kept first by the domain answer), Tunnel `Suspended` arm (fixed), `Idle`/`Exited` arm (shares `gave_up_row`), `reconnecting()` items (`GaveUp` → `None`, every Profile enabled, as for `Idle`) | fixed: Tunnel `Suspended` arm; tested: every `GiveUpReason`, every policy view, `Disconnecting` |

## Notes

| item              | detail                                                                                                                                                                                                                                                                                                        |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| claims (this fix) | `ui_model/mod.rs` status table row "`Suspended` with reconnect `GaveUp` → `Error`, give-up text" — `give_up_wins_over_tunnel_suspended`; row "`Suspended` otherwise → `Paused for sleep`" — `tunnel_suspended_rows_besides_give_up`; `gave_up_row` doc — both tests (literal texts, `1 attempt` / `attempts`) |
| scope             | a notice (`Idle`/`Exited` row 1) is not shown over a Tunnel `Suspended`: the domain answer names only the `GaveUp` view; unchanged                                                                                                                                                                            |
| test split        | the test was split in two after clippy `too_many_lines` (689ab4d)                                                                                                                                                                                                                                             |
