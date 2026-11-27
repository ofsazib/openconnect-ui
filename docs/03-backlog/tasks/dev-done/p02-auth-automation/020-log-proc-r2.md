# 020 — process fixes, round 2

Closes review round 2 finding 1 (`process`, closed-list item 5: a log row wrong). Corrects two
rows of `020-log-proc-r1.md` (that file is not edited; these rows replace its rows). Checked with
`ls crates/core/tests/profile_store.rs` and the test comments at `reconnect_flow.rs:2166`, `:2181`.

| plan row | as built (corrected) |
| --- | --- |
| T2 / T3 | `crates/core/src/profile/codec_tests.rs` `schema_version_other_than_1_or_2_is_refused`, plus the rows in `crates/core/tests/profile_store.rs`'s table |
| T27 | `crates/agent/tests/reconnect_flow.rs` `sso_cookie_rejected_gives_up_notifies_and_starts_nothing` |
| T27b | `crates/agent/tests/reconnect_flow.rs` `sso_no_cookie_gives_up_and_starts_nothing` |

Round 2's non-blocking wording note (Known limit 17 must say "may end that sign-in", as the threat
model does) is applied in the task doc's §8 Known limit 17.

## Claims list (task-doc lines this commit adds)

`node scripts/claims-scan.mjs origin/dev`, task-doc lines only (the other lines were cleared in
020-log-rev-r1.md and 020-log-rev-r2.md):

| line | cleared by |
| --- | --- |
| :54 menu click always runs the browser flow | plan D9 (accepted, 020-log-rev-r1-plan.md); 020-log-rev-r1.md G5 / T27–T27d |
| :87 v1 loads with no write, saved as v2 on next save | plan D3 (accepted); codec/profile_store tests (020-log-proc-r2.md T2/T3 row) |
| :121 Helper version-checks on every Connect | plan D2 / Known limit 4 (accepted, 020-log-rev-r1-plan.md) |
| :131 `/usr/bin/open` env PATH only, HOME unverified | plan Known limit 10; stated as unverified (QA §11) |
| :136 cookie never reaches a shell | 020-log-rev-r1-sec.md (cookie reaches openconnect on stdin only; D6 ruling) |
| :146–147 sign-in runs only after the pin | 020-log-rev-r2.md (security F1 re-check: pinned Profile needed, `--servercert=<pin>`, no launch before Trust; T35b) |
| :149–151 29786 listener, "may end", token claim unverified | 020-log-rev-r1-sec.md (b); 020-log-rev-r2.md wording note; stated as unverified |
| :167 Guard 2 allow-list minus 11 bytes | plan D6 (accepted); T12 refused shapes (020-log-rev-r1-sec.md probes) |
