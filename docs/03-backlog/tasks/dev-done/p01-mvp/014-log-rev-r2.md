# 014 — review round 2 (scoped)

verdict: PASS (scoped)
mode: scoped
pass_sha: 55e10296 (HEAD after `git pull`; code at 689ab4d)

Scope: r1 F1, fixed at 07a23bb and 689ab4d. Also the orchestrator's wording edits in fc63f28: security F1, the `Busy` doc in `ipc/tunnel.rs`; and r1 N4, the KL7 wording.

run: quick. The full gate, preflight and `test-related` were not run, by policy. I used no reuse check; I ran the fix's tests directly.

Not reviewed: everything outside the scope above. r1 notes N1–N3 still stand as non-blocking.

The working tree had uncommitted changes to `014-log-orch.md` and `014-log-usage.md`, made by the orchestrator, not me. I left them untouched.

## Earlier findings

| finding                                     | result                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r1 F1: give-up hidden by Tunnel `Suspended` | Fixed. `icon_and_status`: Tunnel `Suspended` with reconnect `GaveUp` → `gave_up_row` (`Error` icon, 010 text), else `Paused for sleep`. This matches the amended task doc: §2, §4c, §6 last AC, §8 edge case, §9b, §13 last row                                                                                                                                                                                           |
| r1 F1 permanent test                        | `ui_model::reconnect_tests::give_up_wins_over_tunnel_suspended` asserts the probe's literal texts for `KeychainLocked`, `KeychainDenied` and `NoPassword`, plus every `GiveUpReason` × 0/1/2 attempts, each equal to the `Idle` row. `tunnel_suspended_rows_besides_give_up` covers policy `Suspended`, no view, `Attempting`, `Offline`, and `Disconnecting` precedence. Both pass. Test Table row: plan → _Fix Round 2_ |
| r1 F1 sibling table                         | Every row is now covered. `KeychainLocked`, `NoPassword`, `KeychainDenied` and the `Exited` control are tested. The `Resuming` budget give-up while `Disconnecting` shows `Disconnecting…`, then the give-up row once `Suspended` arrives (tested)                                                                                                                                                                        |
| fc63f28 security F1 [wording]               | `crates/core/src/ipc/tunnel.rs:235-236` matches the given replacement text exactly                                                                                                                                                                                                                                                                                                                                        |
| fc63f28 r1 N4 [wording]                     | `014-log-plan.md` KL7 and task doc §8 KL7 now read "Only a primary named `en` + 1 to 3 digits counts", as given                                                                                                                                                                                                                                                                                                           |

## Probes (policy → view, end to end; temporary, deleted)

Each shape runs a wake run with the Helper still `Suspended`, then shows the result in `UiModel`.

| shape                                       | result                                                             |
| ------------------------------------------- | ------------------------------------------------------------------ |
| `KeychainDenied`                            | `Error`, `Error: Keychain access denied — gave up after 1 attempt` |
| `KeychainLocked`                            | `Error`, `Error: Keychain locked — gave up after 1 attempt`        |
| `NoPassword`                                | `Error`, `Error: no saved password — gave up after 1 attempt`      |
| 8 × `Unreachable` (`TooManyFailures`)       | `Error`, `Error: reconnect failed — gave up after 8 attempts`      |
| user Cancel in the wake run (not a give-up) | `Paused for sleep — Work` (per the amended §2; r1 N2 stands)       |
| 3 failures, `Waiting`                       | `Reconnecting to Work (attempt 4) in 138 s…`                       |

## Class sweep

The impl log _Class sweep_ shows the finding, the rule it breaks and the siblings checked (grep of `Paused for sleep` and `ReconnectView::GaveUp`). OK.

## Non-blocking notes

None new.

## Commands run

| command                                                                                                                                                                                                    | exit |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| `git pull`                                                                                                                                                                                                 | 0    |
| `git diff 6469455..HEAD`                                                                                                                                                                                   | 0    |
| `make x CMD="cargo test -p ocui-core --test zz_probe_rev014_r2 -- --nocapture"` (probe, deleted)                                                                                                           | 0    |
| `make x CMD="cargo fmt --all --check && cargo clippy … -D warnings && cargo nextest run -p ocui-core -p agent -E 'ui_model::, ipc::tunnel, menu_flow, password_prompt_flow, reconnect_flow'"` (113 passed) | 0    |
