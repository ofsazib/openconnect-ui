# 023 — implementation log, round 2

run: quick · mode: fix · size: full · reviews `023-log-rev-r1.md` (FAIL: F1, F2), `023-log-rev-r1-sec.md` (PASS; N3, N4) · code commit c0523d8 · plan: `023-log-plan.md` → _Fix Round 2_

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 02083cc + uncommitted |
| `make x CMD="cargo fmt --all --check && cargo clippy --all-targets --all-features -p ocui-core -p agent -- -D warnings && cargo nextest run --workspace --no-fail-fast -E 'test(/ui_model::/) \| test(/controller/) \| test(/platform::wifi/) \| binary(trusted_flow)'"` (90 run, 90 pass) | 0 | c0523d8 (clean tree) |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'binary(menu_flow) \| binary(launch_flow) \| binary(reconnect_flow) \| binary(settings_flow) \| binary(trust_flow) \| binary(otp_flow) \| binary(password_prompt_flow)'"` (existing tests of the changed controller; 169 run, 169 pass) | 0 | c0523d8 (clean tree) |
| mutation M1: `on_trusted_disconnect` skips on a reconnect view naming the active Profile (the r1 behaviour) | 100: `disconnect_parity`, `disconnect_with_reconnect_view`, `disconnect_skip_reasons`, `join_during_reconnect_attempt` fail | 02083cc + uncommitted (file restored) |
| mutation M2: driver `NetEvent::Lost => None` | 100: `lost_back_join` fails | same (restored) |
| mutation M3: driver `NetEvent::Back => None` | 100: `lost_back_join` fails | same (restored) |
| mutation M4: wake-grace check removed from `TrustWatch::on_reading` | 100: `wake_grace_keeps_verdict` fails | same (restored) |
| mutation M5: `on_read_failed` with a verdict sets the baseline to "no name" | 100: `read_timeout_is_no_join` fails | same (restored) |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | c0523d8 |
| `make security` | 2: only `gitleaks (commits)`, 3 `generic-api-key` findings in 16d8f7b, 1dbdc1a, bd573f6 (task 030's commits, none an ancestor of HEAD: `git merge-base --is-ancestor` → 1 each) = KF-015; semgrep, cargo audit, cargo deny, osv-scanner clean | c0523d8 |
| `gitleaks git --no-banner --redact --exit-code 1 --log-opts="origin/dev..HEAD" .` (15 commits, no leaks) | 0 | c0523d8 |
| `node scripts/claims-scan.mjs` | 0 (152 lines; r2 lines cleared under _Notes_) | c0523d8 |

Files edited: `crates/core/src/ui_model/mod.rs`, `crates/core/src/ui_model/trusted_tests.rs`, `crates/agent/src/ui/controller.rs`, `crates/agent/tests/trusted_flow.rs`, `crates/agent/src/platform/wifi.rs`, `docs/03-backlog/tasks/p02-auth-automation/023-log-plan.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `make test` (writing run, `.test-evidence*`) | run level quick: `test` is in the never-run list |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F1 | trusted Disconnect gated on a menu item whose meaning changes with the Reconnect policy view | `on_trusted_disconnect` × {Connecting, AwaitingOtp, Connected, Disconnecting, Idle, Exited, Suspended} × view {none, Waiting, Offline, Attempting} × busy {none, click pending, prompt open, Quit waiting, trust flow}; unknown Profile (`Disconnect` item); another Profile's `Attempting`; Starting / Down; other Disconnect sources (`on_quit_answer`, `CancelOtp`: no view read); Connect-direction view readers (`on_launch_connect`, `begin_prompt_connect`, trust flow `TrustEffect::Connect`: gate on purpose, not in the class) | fixed: the view is not read; one freeze rule (`frozen_by`) shared with `view()`; tested: `disconnect_parity` (140 cells), `disconnect_with_reconnect_view`, `disconnect_skip_reasons`, flow `join_during_reconnect_attempt` (3 states × flag on/off) |
| F1 (log) | skip log names a reason the code didn't check (`not_enabled` for an enabled `Cancel reconnect`) | every `trusted_disconnect_skipped` site (`grep -rn trusted_disconnect_skipped crates`: controller only) | `reason = TrustedSkip::kind()` (6 tags, exhaustive `match`); tags asserted in core, `click_pending` in flow |
| F2 | plan row claims more than its test asserts | T16 Lost → Back, T16 A → timeout → A, T41 status; the review's other rows T23, T25, T36 already built | built: `lost_back_join`, `read_timeout_is_no_join`, `wake_grace_keeps_verdict` extended; each guarded by a mutation (M2–M5) |
| sec N4 | `unsafe impl` without `// SAFETY:` | `grep -n "unsafe impl" crates/agent/src/platform/*.rs`: the four in `wifi.rs` | comment added to each |

## Notes

| line | cleared by |
| --- | --- |
| `ui_model/mod.rs` module docs: trusted Disconnect "taken whatever the Reconnect policy's view … or a `TrustedSkip` reason" | `disconnect_parity`, `disconnect_with_reconnect_view`, `disconnect_skip_reasons` |
| `on_trusted_disconnect` docs: "while trusted the policy is `Idle`, so a view that names the active Profile is the stale view" | `reconnect::trusted_tests::proptest_clamp` (T12, r1) |
| `on_trusted_disconnect` docs: refusal order no Tunnel → `frozen_by` | `disconnect_skip_reasons` (Idle/Exited/Suspended × views → `NoTunnel`; busy shapes → own reason; Quit waiting with a click pending → `QuitWaiting`) |
| `frozen_by` docs: closed order, `view()` disables by it | `disconnect_skip_reasons` (`LinkDown` at start), `disconnect_parity` (view click vs trusted Disconnect) |
| `TrustedSkip::kind` tag list | `disconnect_skip_reasons` (tags asserted in order) |
| controller module docs: `reason` = `TrustedSkip` kind (six tags) | `trusted_flow::disconnect_skip_reasons` (`no_tunnel`, `click_pending`), core tag test |
| `wifi.rs` SAFETY lines: selectors / signatures | the `#[unsafe(method(...))]` selectors in the same blocks; `fn(&self, &NSString)` / `fn(&self, &CLLocationManager)`, no return |
| test docstrings (`lost_back_join`, `read_timeout_is_no_join`, `wake_grace_keeps_verdict`, `join_during_reconnect_attempt`) | their own assertions |

| for the orchestrator | text |
| --- | --- |
| task doc §8 KL12 replacement (sec N3) | `  12. The `String`s `trust::status_text` / `trust::row_text` return (menu status, Settings rows) and the file text `settings::encode` returns (public; its only caller is `SettingsStore::save`) are plain text; the Agent code that gets them logs neither (T17), but the type does not stop it.` |
| task doc §8 KL9 replacement (F1 makes the r1 text narrower than the code) | `  9. The trusted Disconnect is skipped while a click is pending, a Quit waits, or the password prompt or the trust flow is open (logged `trusted_disconnect_skipped` with that reason); a Tunnel a reconnect attempt started is ended like any other.` |
| KL4 | unchanged; now true for an attempt's Tunnel too |
| behaviour change | `UiModel::on_trusted_disconnect` now returns `Result<(ProfileId, ClickId), TrustedSkip>` (no `now`); with a stale reconnect view in `Disconnecting` it sends `Disconnect` like the item's own click with no view |
| T41 wording | the status line shows the Tunnel while it is up, so "status trusted" is asserted after a drop (status `On trusted network — …`, 0 `Connect`) |
| KF-015 | the gitleaks-commits failure now also lists bd573f6 (task 030, not an ancestor), same class |
| `.test-evidence.json` | none written (quick); the reviewer has the _Commands run_ rows |
| PR | the diff adds `unsafe` (ADR 0010); flag it in the PR description |

## Post-merge final runs

Merge of `origin/dev` (task 032 kill switch, eded98d) at d4fecdf. Known-failure ids after the merge: gitleaks commits = KF-015, `totp_flow keychain_errors_open_dialog` = KF-008 (032's row).

| conflict | resolution |
| --- | --- |
| `crates/core/src/settings_model/mod.rs` | both kept: 023's `filtered` helper (same five filters as dev's inline check in `update`) and 032's `on_close_requested` |
| `crates/core/src/ui_model/mod.rs` fields / `new` | both kept: `trusted: Option<Ssid>` and `kill_switch: KillSwitchStatus` (init `None` / `Inactive`) |
| `crates/core/src/ui_model/mod.rs` `trusted_row` / `view` | both kept: 023's `trusted_row`, 032's `head_items` (`Turn Off Kill Switch` item); `view` uses `head_items` and 023's `frozen_by().is_some()` (dev's inline freeze is the same five conditions) |

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 | d4fecdf (clean tree) |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E 'test(/ui_model::/) \| test(/settings_model::/) \| test(/trust::/) \| test(/controller/) \| test(/platform::wifi/) \| binary(trusted_flow) \| binary(menu_flow) \| binary(launch_flow) \| binary(reconnect_flow) \| binary(settings_flow) \| binary(trust_flow) \| binary(otp_flow) \| binary(password_prompt_flow) \| binary(totp_flow)'"` (395 run, 394 pass) | 100: only `totp_flow keychain_errors_open_dialog` = KF-008 (load-sensitive) | d4fecdf (clean tree) |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'binary(totp_flow)'"` (rerun once; 14 run, 14 pass) | 0 | d4fecdf |
| `make security` | 2: only `gitleaks (commits)` on bd573f6, 16d8f7b, 1dbdc1a (task 030, not ancestors) = KF-015; other steps clean | d4fecdf |
| `gitleaks git --no-banner --redact --exit-code 1 --log-opts="origin/dev..HEAD" .` (17 commits, no leaks) | 0 | d4fecdf |
| `node scripts/claims-scan.mjs` | 0 (156 lines; the merge adds no 023 code or doc line beyond the conflict resolution above) | d4fecdf |
