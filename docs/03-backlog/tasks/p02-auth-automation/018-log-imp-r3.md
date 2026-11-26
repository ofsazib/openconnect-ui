run: quick

# 018 — implementation, round 3 (fix, full)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| red check: `take` patched back to drop an empty-label line (`label.as_ref()?`), `cargo nextest run -p ocui-core -E 'test(/armed_line_/)'` (2 FAIL), patch reverted | 100 | aeb0064 (pre-commit) + uncommitted |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`, dev not moved) | aeb0064 (pre-commit) + uncommitted |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --all-features"` (final, clean tree) | 0 | 07784e7 |
| `make x CMD="cargo build --workspace && cargo nextest run -p ocui-core -p helper -p agent -E 'test(/notify::\|openconnect::\|ipc::otp\|ipc::message\|tunnel::otp_tests\|tunnel_otp\|otp_prompt::\|otp_tests::\|platform::process/) \| binary(otp_flow) \| binary(otp_e2e) \| binary(menu_flow) \| binary(password_prompt_flow) \| binary(reconnect_flow) \| binary(settings_flow) \| binary(trust_flow) \| (package(agent) & test(/runtime::\|ui::/))'"` (final, clean tree: 362 passed) | 0 | 07784e7 |
| `make security` (final) | 2: only `gitleaks (commits)`; cargo audit, cargo deny, osv-scanner, semgrep, gitleaks worktree pass | 07784e7 |
| `gitleaks git --no-banner --redact --exit-code 1 --log-opts=HEAD .` (this branch's history) | 0 (no leaks) | 07784e7 |
| `bash scripts/app-security.sh worktree` | 0 | 07784e7 |
| `node scripts/claims-scan.mjs` (final) | 0 | 07784e7 |

Files edited (commit aeb0064): `crates/core/src/openconnect/{prompt.rs, parser.rs}`, `crates/core/src/{tunnel.rs, tunnel_otp_tests.rs}`, `crates/helper/src/platform/process.rs`, `crates/helper/src/tunnel/otp_tests.rs`. Commit 07784e7: `018-log-plan.md` (_Fix Round 3_, Test table rows `pass`).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r2 F1 | a guard drops input it can't render instead of refusing it | every path armed line → `Signal::Prompt`: `PromptTracker::take` (the drop: fixed); `OutputParser::take_prompt` (`prompts.as_mut()?` = stdout only, never armed); `process.rs` `drain` (stall set after each armed read, `take_prompt` on expiry; `forward` stops only once the actor's receiver is gone); machine: `Running` answering cell (now needs `Some(label)`), `Starting` (marks `prompted` for every prompt), `Stopping` / `Idle` / `Exited` (ignore: run already ending); `grep -rn "from_line\|label?\|\.label" crates/core/src crates/helper/src` | by construction: `Prompt.label: Option<OtpLabel>`, `take` gives `Some` for every armed line, `None` label → `Other`; machine `(Code, Some(label))` only. Tests: `armed_line_with_empty_label_still_refused`, `armed_line_empty_label_siblings` (9 shapes × 3 feeds + 3 boundary rows), `prompt_without_label_refused` (5 kinds + recorded failure), `empty_label_prompts_refused` (actor, 5 hang shapes) |

## Notes

| item | note |
| --- | --- |
| task doc l.36 (other-kind prompt → teardown `UnexpectedPrompt`) | holds for empty-label lines: `empty_label_prompts_refused`, `prompt_without_label_refused`; earlier rows T27, T46, T47, `non_code_prompts_never_asked` |
| l.120 KL12 (no K4 token → refused, `UnexpectedPrompt`) | empty label has no token → `Other`: `armed_line_empty_label_siblings`, `empty_label_prompts_refused`; earlier `kind_whole_line_siblings`, T90, T91 |
| l.126 KL18 (> 1024 bytes refused whatever it names) | `\t`×1100, U+200B×400, `0xFF`×1100, CSI×1100 rows → `Other` / `UnexpectedPrompt` (`armed_line_empty_label_siblings`, `empty_label_prompts_refused`); earlier 1025-byte and 10 KiB rows |
| `prompt.rs` module doc "`take` gives a prompt for every armed line; empty label → no label, kind `Other`" | by construction (`take` returns `None` only in `if !self.armed()`); `armed_line_empty_label_siblings` |
| `Prompt.label` doc ("`None` when nothing is left … kind `Other`, refused unshown") | `take`'s `None => PromptKind::Other`; label's only consumer is `Effect::RequestOtp` |
| `tunnel.rs` module doc (answering cell needs a `Code` prompt with a label) | `prompt_without_label_refused` |
| `PromptTracker::take` doc | `armed_rows` (not armed → `None`), `armed_line_empty_label_siblings` |
| label on a refused prompt | never shown or logged: refusal arm drops it; Helper `unexpected_prompt` log has the kind only |
| task-doc text changes | none (l.36, KL12, KL18 hold as written) |
| for the orchestrator | `make security` exit 2 is gitleaks (commits) flagging `tests/it/ocserv/it-user.env:2` in commit a4466e6, which is only on `task/016-ocserv-integration-test-target-make-it` (`gitleaks git` scans every ref in the shared repo); not on this branch (`git merge-base --is-ancestor` = 1); this branch's history and the worktree scan clean |
