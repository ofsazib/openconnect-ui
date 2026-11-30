# 023 — review, round 2

verdict: PASS
mode: normal
pass_sha: 95608b322add5773eabce36b832d959e2e4e60a6

run: quick (no preflight, no baseline, no `test-related`, by the spawn prompt). Full gate not run, by policy; scoped to the diff (the new and changed tests, by name filter).

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## Tests run (4.1)

- `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings`: clean.
- Added and changed tests (`trust::tests`, `*::trusted_tests`, `reconnect::tests::trusted`, `settings::codec`, `launch::`, `ui_model::` (with 032's `kill_switch_tests`), `settings_model::`, `runtime::reconnect`, `settings_view`, `platform::wifi`, `app_settings_store`): 255 run, 255 pass. `cargo test --doc trust` (T43 `compile_fail`): 1 pass.
- `trusted_flow`, `app_settings_worker`, `bundle_check`: 32 tests in a 50-test run, 50 pass. This includes `stalled_read_keeps_ui` (race/stall) and the round-2 tests `join_during_reconnect_attempt`, `lost_back_join`, `read_timeout_is_no_join` and `wake_grace_keeps_verdict`.
- Changed flow binaries (harness deps): `menu_flow`, `launch_flow`, `reconnect_flow`, `settings_flow`, `trust_flow`, `otp_flow`, `password_prompt_flow`, `totp_flow`: 184 run, 184 pass. KF-008 (`totp_flow keychain_errors_open_dialog`) passed in this run.
- 4.2 `test-related`: not run (run level quick).
- `make security`: exit 2. The only failing step is gitleaks (commits) = KF-015: 3 `generic-api-key` hits in 1dbdc1a, 16d8f7b and bd573f6, none an ancestor of HEAD. Branch-scoped `gitleaks git --log-opts="origin/dev..HEAD"` scanned 20 commits and found no leaks (exit 0). semgrep, cargo audit, cargo deny and osv-scanner are clean.

## Findings

None blocking.

## Round-1 findings re-checked

| finding                                                   | result                                                                                                                                                                                                                                                                                                                                              |
| --------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1: trusted Disconnect skipped during a reconnect attempt | fixed. `on_trusted_disconnect` no longer reads the reconnect view. Its refusals are `NoTunnel` and then `frozen_by`, which is the same rule `view()` uses. `join_during_reconnect_attempt` covers Connecting, AwaitingOtp and Connected, each with the flag on and off. `disconnect_parity` checks 140 cells against the item's click with no view. |
| F1 skip reason tag                                        | fixed. `reason = TrustedSkip::kind()`; `not_enabled` is gone from code and tests.                                                                                                                                                                                                                                                                   |
| F2: T16 Lost → Back, T16 A → timeout → A, T41 status      | built: `lost_back_join` (flag on/off, read counts asserted), `read_timeout_is_no_join`, and `wake_grace_keeps_verdict`, which now asserts the status and 0 `Connect` after a drop.                                                                                                                                                                  |
| sec N3 (KL12), N4 (SAFETY on `unsafe impl`)               | applied. The task doc KL12 names `settings::encode`. Each of the four `unsafe impl` in `wifi.rs` has a `// SAFETY:` line.                                                                                                                                                                                                                           |

## Merge re-check (d4fecdf, task 032)

- `view` uses 032's `head_items`, so `Turn Off Kill Switch` and its enable rule are unchanged. `frozen_by()` covers the same five conditions as dev's inline `frozen`.
- The kill-switch status rows (`Active` / `Degraded`) still return before the state match, so they rank above 023's trusted row.
- `MenuId::KillSwitchOff` is unchanged.
- In `settings_model`, the `filtered` helper equals dev's inline filter (same five clauses), and 032's `on_close_requested` is kept.
- 032's `ui_model::kill_switch_tests` and the flow binaries pass. No lost behaviour found.

## Probes (new; not in the impl log)

| #   | probe                                                                                                                                                | result                                                                                                                                                                                                                 |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| PB  | After a join-during-attempt Disconnect (flag on, Connecting), the Tunnel goes Idle, then the Mac leaves for Cafe, then 60 s pass                     | status `On trusted network — …`, then `Disconnected`; 1 `Connect` total (no auto-connect on leave, §3 holds)                                                                                                           |
| PD  | A reconnect attempt's `Connect` is sent, but the Helper still reports the drop when the trusted verdict lands (flag on); then Connecting → Connected | `trusted_disconnect_skipped reason="no_tunnel"`, 0 `Disconnect`, Tunnel Connected on the trusted network. Covered by KL4 ("A Connect the policy already sent before a trusted verdict lands is not undone"); see notes |
| PE  | Suspended Tunnel; wake already on a trusted network (pre-sleep verdict Cafe), flag on                                                                | the resume `Connect` is sent on the pre-sleep verdict (KL3); the later trusted reading → `no_tunnel` skip while Suspended; status `On trusted network — …`; SSID in no log line                                        |
| PF  | Join (Disconnect held) → leave → join again, flag on                                                                                                 | 1 `Disconnect`; second join logs `click_pending` (no double Disconnect)                                                                                                                                                |
| K   | 032 kill switch rows and item after the merge                                                                                                        | unchanged (code read + `kill_switch_tests` pass)                                                                                                                                                                       |
| S   | `make security` + branch-scoped gitleaks                                                                                                             | KF-015 only; branch scan exit 0                                                                                                                                                                                        |

Sibling shapes of F1's class ("trusted Disconnect gated on menu meaning / UI-seen state"):

| shape                                                                      | result                                        |
| -------------------------------------------------------------------------- | --------------------------------------------- |
| Connecting / AwaitingOtp / Connected × own Attempting/Waiting/Offline view | Disconnect (tests)                            |
| unknown Profile Tunnel × own Attempting                                    | Disconnect (test)                             |
| another Profile's Attempting view                                          | Disconnect (test)                             |
| Connect sent, Helper state not yet Connecting (PD)                         | skipped `no_tunnel` (KL4)                     |
| wake resume Connect on pre-sleep verdict (PE)                              | skipped `no_tunnel` while Suspended (KL3/KL4) |
| second join while the Disconnect is pending (PF)                           | `click_pending`, one Disconnect               |

## Non-blocking notes

- accept (KL4): in PD/PE the policy's `Connect` is already on its way when the trusted verdict lands, so the Tunnel comes up on a trusted network with `disconnect_on_trusted` on and stays up. The real window is from `Connect` sent until the Helper's `Connecting` reaches the UI, which is milliseconds against the 2 s read debounce. KL4 names this case. KL9's "a Tunnel a reconnect attempt started is ended like any other" holds once the Agent has seen the Tunnel state. A follow-up could re-evaluate the join when the first Tunnel state arrives while trusted; defer to a new task if QA sees it.
- accept: `TrustedSkip::LinkDown` cannot come out of `on_trusted_disconnect`. With the link `Starting` or `Down` there is no state, so `NoTunnel` comes first. The variant is still used by `frozen_by` / `view()`. The controller docs list `link_down` among the six tags, which is true of the type, not of a log line that can appear.
- process: the plan's T7 row names `settings::codec_tests::proptest_round_trip`. The test that is built is `settings::codec::tests::trusted_round_trip` (a proptest with `"`, `\`, `]`, `#`, emoji, CJK; it asserts decode(encode) == s). The row lacks the "(actual name)" annotation the other rows have.
- PR: the diff adds `unsafe` (`platform/wifi.rs`, ADR 0010). Every block and every `unsafe impl` has a `// SAFETY:` line. Flag it in the PR description.

## Commands run

| command                                                                                                                                    | exit                                                                     |
| ------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------ |
| `git fetch origin` / `git pull --ff-only`                                                                                                  | 0                                                                        |
| `node scripts/test-evidence.mjs check --app app --task-doc …/023-trusted-networks-by-wi-fi-name.md`                                        | 1 (reuse: no)                                                            |
| `make tools-up`                                                                                                                            | 0                                                                        |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings"`                             | 0                                                                        |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E '…trusted/trust/codec/launch/runtime::reconnect/wifi + binary(trusted_flow    | app_settings_worker                                                      | bundle_check)'"`     | 0 (50)                                                                |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E 'test(/trusted/)                                                              | …                                                                        | test(/ui_model::/)   | test(/settings_model::/)' && cargo test -q -p ocui-core --doc trust"` | 0 (255 + 1) |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'binary(menu_flow)                                                               | …                                                                        | binary(totp_flow)'"` | 0 (184)                                                               |
| `make x CMD="cargo nextest run -p agent --no-fail-fast --no-capture -E 'binary(zz_probe_023)'"` (temp probes PB, PD, PE, PF; file deleted) | 0                                                                        |
| `make security`                                                                                                                            | 2 (gitleaks commits only, KF-015)                                        |
| `gitleaks git --no-banner --redact --exit-code 1 --log-opts="origin/dev..HEAD" .`                                                          | 0                                                                        |
| `git merge-base --is-ancestor {1dbdc1a,16d8f7b,bd573f6} HEAD`                                                                              | 1 each                                                                   |
| `node scripts/claims-scan.mjs`                                                                                                             | 0 (159 lines; the round-2 lines are cleared as the impl log's Notes say) |
