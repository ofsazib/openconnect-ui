run: quick

# 018 — implementation, round 2 (fix, full)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo check -p ocui-core --tests"` (after the 015 merge, before any fix: 3 non-exhaustive matches in `notify`; then with the new D15 tests: red) | 101 | b1c2467 + uncommitted |
| red check: `take` patched to classify the cut label, `cargo nextest run -p ocui-core -E 'test(/kind_reads_the_whole_line\|kind_whole_line_siblings\|long_line_still/)'` (2 FAIL), patch reverted | 100 | b1c2467 + uncommitted |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`, dev not moved) | 502dacb |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --all-features"` (final, clean tree) | 0 | 502dacb |
| `make x CMD="cargo build --workspace && cargo nextest run -p ocui-core -p helper -p agent -E 'test(/notify::\|openconnect::\|ipc::otp\|ipc::message\|tunnel::otp_tests\|tunnel_otp\|otp_prompt::\|otp_tests::/) \| binary(otp_flow) \| binary(otp_e2e) \| binary(menu_flow) \| binary(password_prompt_flow) \| binary(reconnect_flow) \| binary(settings_flow) \| binary(trust_flow) \| (package(agent) & test(/runtime::\|ui::/))'"` (final, clean tree: 351 passed) | 0 | 502dacb |
| `make security` (final) | 0 | 502dacb |
| `node scripts/claims-scan.mjs` (final) | 0 | 502dacb |

Files edited (commit 502dacb): `crates/core/src/{ipc/otp.rs, openconnect/prompt.rs, tunnel_otp_tests.rs, notify/mod.rs, notify/tests.rs}`; `crates/helper/src/tunnel/otp_tests.rs`; `crates/agent/src/{ui/controller.rs, platform/macos.rs}`; `crates/agent/tests/{otp_flow, menu_flow, password_prompt_flow, reconnect_flow, settings_flow, trust_flow}.rs`; `018-log-plan.md` (_Fix Round 2_).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r1 F1 | a guard decides on a truncated view of its input | `grep -rn "PromptKind::of\b\|from_line\|LABEL_SOURCE_MAX\|OTP_LABEL_MAX\|MAX_LINE\|\.truncate(\|\.take(" crates/core/src crates/helper/src`: `PromptTracker::take` (fixed: `of_line` on the whole line, head = 1025 bytes); machine tests' `prompt_of` (moved to `of_line`); parser `MAX_LINE` cut (prefix / exact shapes, cookie needs `Newline`: not this class); `OtpLabel::Deserialize` (refuses, no cut); `CERT_QUESTION` (prefix of the line start) | by construction (`of(&OtpLabel)` removed); `kind_reads_the_whole_line`, `kind_whole_line_siblings` (14 shapes × 4 feeds), `long_line_still_detected`, `non_code_prompts_never_asked` +2 rows |
| 015 × 018 merge | exhaustive matches on `TunnelState` / `reconnect::Input` in 015's code | compiler: `notify::state_profile`, `Watch::remember` (state and input matches); `grep -rn "impl Desktop for"`: 6 impls | `awaiting_otp_watch_rows`, `otp_episodes_with_the_real_policy`; every `Desktop` impl gains `app_in_front` |
| D15 notice | notice built outside tables R/W | `grep -rn "CodeNeeded {" crates`: one builder (`controller.rs` `on_otp_requested`), `render`, `kind`, `profile_id` | `code_needed_notice`, `code_needed_notice_only_when_not_in_front` |

## Notes

| item | note |
| --- | --- |
| r1 F1 approach | safe by construction (plan _Fix Round 2_): the only classifier takes the raw line; > 1024 bytes → `Other` |
| r1 F2 | applied by the orchestrator (`018-log-proc-r1.md`); round-2 rows added with `pass` |
| claims list (r1 F3) | `line \| cleared by` below |
| app.md:115 (stdin closed after the answer, at teardown or at exit) | T42 `one_prompt_one_event_then_code_written` (`stdin-eof` after the answer), T43 (teardown; cookie run at once), the actor drops stdin on `Effect::Signal` and on reap |
| task doc l.36 (second / other-kind / cookie prompt → teardown) | T27, T46, T47, `non_code_prompts_never_asked` (now 7 rows incl. the late `Password:` and the 10 KiB line) |
| l.111 KL4 (stderr only, unverified) | stated limit: unverified constant, checked against the fake only |
| l.118 KL11 (any printable ASCII code) | stated limit; T01 `code_rule_rows` pins the rule |
| l.119 KL12 (no K4 token, or a K1–K3 token → refused) | now holds for the whole line: `kind_reads_the_whole_line`, `kind_whole_line_siblings`, T90 `kind_rows`, T91 proptest, T92 |
| l.120 KL13 (before the password = first byte read before the gate) | `drain_reads_gate_at_read_time`, `before_secret_flag` |
| l.122 KL15 (ASCII words only) | stated limit (sec r1 N1 probes); T90 |
| l.123 KL16 (filter keeps U+3164, combining marks) | stated limit (sec r1 N2) |
| l.124 KL17 (failure signal while `AwaitingOtp`) | stated limit (sec r1 N3) |
| l.125 (only a prompt naming a code is answered; refused kinds) | r2 fix: `kind_whole_line_siblings` (each kind past char 80, 1024 / 1025 boundary), T90, T92 `only_code_kind_answered`, `non_code_prompts_never_asked` |
| l.157 (stall timer resets on every byte) | reset on every read (each read ≥ 1 byte); `drain_stall_timer` |
| prompt.rs module doc "reads the whole line, never the cut label; > 1024 bytes → `Other` before any rule" | by construction (`of_line(&[u8])` only); 1024 / 1025 rows |
| otp.rs module doc "kind read from the uncut `filter_line` text, never from the label" | same; `take` calls `of_line(line)` on the tracked bytes |
| notify module doc "tables R and W never give `CodeNeeded`; its one builder is the controller" | `grep -rn "CodeNeeded {" crates`: one construction outside tests (`controller.rs:951`) |
| notify table W: `AwaitingOtp` binds / keeps / unbinds as `Connecting` | `awaiting_otp_watch_rows` |
| controller doc / `Desktop::app_in_front` doc (notice only when not in front) | `code_needed_notice_only_when_not_in_front` |
| for the orchestrator | task-doc rows (exact old → new): plan _Fix Round 2_ → _Doc fixes_ (§2 notifications bullet back, §8 l.105, KL9 removed, KL18/KL19 new, §8 l.125, §8b Guard 1 10 KiB row → refused, §9b 015 line, §13 new line); `handle` split into `on_tunnel_state` / `on_helper_down` / `on_otp_requested` (clippy line limit after the 015 merge) |
| behaviour to note | per 015 R2, a policy attempt's code-dialog `Cancel` posts `Couldn't connect to <name>: code needed`; a user connect ending `OtpTimeout` posts `… code timed out` |
