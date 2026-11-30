# 036 — implementation, round 2 (fix, full)

run: quick · mode: fix · approach: change · branch `task/036-command-line-companion-ocui` · code SHA `a6836a5`

Plan: `036-log-plan.md` → _Fix Round 2_ (approach pick, sibling table, Test table additions, KL14, Doc fixes, Self-review).

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core control:: && cargo nextest run -p agent --test control_flow"` (clean tree) | 0 (core 20 passed, `control_flow` 14 passed) | a6836a5 |
| mutation: samples without `ControlReply::HelperDown`, `CliRefusal::Busy`, `Target::Default` → `cargo nextest run -p ocui-core control::schema_tests::samples_cover` (file restored after) | 100 (red as planned: 3 `unsampled variants` lines) | a6836a5 + uncommitted (reverted) |
| mutation: `close_user_prompts`' OTP and trust branches disabled → `cargo nextest run -p agent --test control_flow disconnect_closes` (file restored after) | 100 (`disconnect_closes_the_otp_dialog`, `disconnect_closes_the_trust_dialog` FAIL; password-prompt test PASS) | a6836a5 + uncommitted (reverted) |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`; origin/dev +2 docs-only commits) | a6836a5 + uncommitted |
| `make security` | 2: only `gitleaks (commits)` → 847d4e6 (KF-017, not on this branch); cargo audit, cargo deny, osv-scanner, semgrep clean | a6836a5 |
| `gitleaks git . --log-opts=origin/dev..HEAD --no-banner` | 0 (16 commits, no leaks) | a6836a5 |
| `node scripts/claims-scan.mjs` | 0 | a6836a5 |

| file edited | what |
| --- | --- |
| `crates/core/src/control/schema_tests.rs` (new) | `serde_variants`, `TYPES()`, `Recorder`, `problems`, `ALLOWED_KEYS`, full samples, T-SC1..T-SC6 |
| `crates/core/src/control/tests.rs` | old samples, key check, T-SC1, T-SC2 and the misleading "`match`es … fail to compile" doc comment removed (moved) |
| `crates/core/src/control/mod.rs` | `mod schema_tests;`; module doc names the mechanism and its limit |
| `crates/agent/tests/control_flow.rs` | `Harness::ctl`, `Harness::item_enabled`; `disconnect_closes_the_otp_dialog`, `disconnect_closes_the_trust_dialog` |
| `docs/03-backlog/tasks/p03-hardening-release/036-log-plan.md` | G1-6 Guards row, AC7 Test row, _Fix Round 2_ |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| sec r1 F1 | guard over an open set enumerated by hand (sample completeness of a closed-key check) | `grep -rn "fn keys_of\|unlisted_keys\|ALLOWED_KEYS" crates` → only the control schema test; Helper IPC has no no-secret schema guard (it carries the password / code by design); `IpcError::ALL`, `EnvelopeRefusal::ALL`, `openconnect/args.rs`, `ui_model/text.rs`, `ipc/tunnel.rs` "every variant" lists feed tests, not a refusing guard | fixed: types and variants read from serde (`Recorder` + `serde_variants`), closed `TYPES()` with a refusing default; reviewer rows 1–6 plus nested enums, unlisted type, map, wrong-kind rows: T-SC1..T-SC6 (table in plan _Fix Round 2_) |
| sec r1 F1 (nested) | same, one level down | `HelperLink`, `CliRefusal`, `StopKind`, `ControlError` were each sampled with 1 variant | samples now hold all 3 / 7 / 3 / 9 variants; T-SC3 asserts each equals serde's list |
| r1 note | branch of a shared closer without its own controller test | `close_user_prompts`' 3 branches (password prompt: `disconnect_closes_the_password_prompt`, existing; OTP; trust) | OTP and trust tests added, each red under mutation |

## Notes

| line | cleared by |
| --- | --- |
| `036-log-plan.md:95` G1-6 row ("safe by construction where serde reaches … Known limit 14") | T-SC3, T-SC4, T-SC5a..e; KL14 stated in the same row |
| `036-log-plan.md:122` AC7 row | T-SC1, T-SC3 (mutation red recorded above), T-SC2 |
| `036-log-plan.md:465` class sweep ("only …") | the `grep` named in the line |
| `036-log-plan.md:499-500` steps | the files in _Commands run_ |
| `036-log-plan.md:524` Self-review 6 | the `grep` named in the line |
| `schema_tests.rs` module doc ("every named type serde reaches … default refuses") | T-SC5c (`NewLink`, `<map>`), T-SC5e; limit (hand-written `Serialize`, untagged enum) written in the same doc |
| `control/mod.rs:10-14` ("the samples meet every variant serde's derived `Deserialize` lists … outside that check") | T-SC3; limit in the same sentence |
| task doc §2 :46 "No secret ever crosses this socket." and `app.md:161` "No message carries a password, cookie, code or pin." (round 1 lines, unchanged) | T-SC1 + T-SC3; KL14 to be added to task doc §8 (orchestrator, plan _Fix Round 2_ Doc fixes row 1) |

| for the orchestrator | |
| --- | --- |
| Doc fix (task doc, not edited by the implementer) | add Known limit 14 after line 114 of `036-command-line-companion-ocui.md`, text in plan _Fix Round 2_ → _Doc fixes_ row 1 |
| Doc fix (optional) | `docs/01-technical-specs/07-coding-standards/app.md:161` old: `No message carries a password, cookie, code or pin.` → new: `No message carries a password, cookie, code or pin (schema test in ocui_core::control; task 036 Known limit 14).` |
| Approach pick | safe by construction where serde reaches (variants from the derived `Deserialize`, types from the derived `Serialize` via a recording `Serializer`), closed `TYPES()` with a refusing default, stated limit KL14; `serde-reflection` rejected (no internally tagged enum support); no new dependency |
| Probe rows changed | none; T-D1d / T-D1f now also have controller-level tests (`control_flow`) |
| KF-017 | `make security` red only on `gitleaks (commits)` → 847d4e6, another branch's commit; branch-scoped gitleaks exit 0 |
