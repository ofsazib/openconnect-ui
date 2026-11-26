# 013 — implementer log, round 1 (build)

run: quick · mode build · plan review passed (013-log-rev-r1-plan2.md)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 51357a0 |
| `node scripts/merge-recheck.mjs --pre-review` (→ `continue`, origin/dev not moved) | 0 | 5bf0600 |
| `make security-db` (fresh worktree: `.security-db` missing) | 0 | 8c2b274 |
| `make security` | 0 | 8c2b274 |
| `make x CMD="sh -c 'cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core -p agent -p helper -p ocui-test-support && cargo test -p ocui-core --doc'"` (clean tree; 694 passed, 1 leaky `openconnect::paths::tests::pinned_paths`, untouched; doctests incl. the `PinnedProfile` `compile_fail`) | 0 | 8c2b274 |
| `node scripts/claims-scan.mjs` (77 lines, all `.md`; cleared below) | 0 | 8c2b274 |

Last code commit: 5bf0600; 8c2b274 adds docs only (app.md, README.md).

| files edited | |
| --- | --- |
| core | `openconnect/{args,parser,mod}.rs`, `ipc/{message,tunnel,session,mod,test_fixtures}.rs`, `tunnel.rs`, `trust_model/{mod,tests}.rs` (new), `profile/{model,server_url,mod}.rs`, `ui_model/{mod,text,tests,reconnect_tests}.rs`, `settings_model/{mod,form,tests}.rs`, `reconnect/{mod,tests}.rs`, `lib.rs`, `tests/openconnect_output.rs`, `tests/fixtures/openconnect-9.21.txt` |
| helper | `tunnel/{probe.rs (new),mod.rs,tests.rs}`, `server/connection.rs`, `lib.rs`, `tests/{hostile,tunnel_e2e}.rs`, `tests/common/mod.rs` |
| agent | `runtime/{probe.rs (new),connect,helper_client,mod,reconnect,reconnect_tests,settings_worker}.rs`, `ui/{trust_view.rs (new),controller,tray,mod}.rs`, `platform/macos.rs`, `tests/{trust_flow.rs (new),menu_flow,reconnect_flow,settings_flow,settings_worker,off_main_thread}.rs`, `tests/support/{fake_helper,recording}.rs` |
| docs | `docs/01-technical-specs/07-coding-standards/app.md` (D7), `README.md` (D8), plan Test table status |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `NSAlert` mismatch alert, trust window on screen (T54) | `platform/` adapter and tray wiring: checked by reading; QA §11 |
| `agent::ping_helper_cli ping_refuses_bad_replies` failed in an intermediate run under load | known (KF-001); passed in the final run |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| `TunnelError::Busy` added | closed list widened | `grep -rn "TunnelError::" crates/agent/src crates/helper/src`: `connect.rs` `outcome_of`, `reconnect.rs` `outcome_of_reply`, `probe.rs` `outcome_of`, `cookies.rs` (test only), helper `log_reply` (`?error`) | rows in all three tables; T63, T64, T35 |
| `Reply::{Fingerprint, ProbeFailed}` added | exhaustive reply consumers | `helper_client::step_of` (→ `Down`), helper `log_reply`, core proptest strategy | arms added; proptest round trip |
| `Request::ProbeFingerprint` added | command set | `decode_request`, `KNOWN_REQUESTS`, `ServerSession`, actor `on_command`, agent test fake `kind` | T06, T08, T33, T10 |
| `Connect` builders must carry a pin (G4) | security rule at the sink | `grep -rn "Request::Connect" crates/agent/src`: only `connect.rs:89` (`connect_frame`); `reconnect.rs` calls it | `PinnedProfile` param; T12, T61, T50; Known limit 14 |
| `server_fingerprint` writers | stored pin | Settings Save (`FingerprintPlan`), Clear, `Job::Pin`, 001 duplicate | T23, T62, T49, T44, T24 |
| `Notice` widened (3) | closed text table | `Notice::text`, `is_error`, `connect::outcome_kind`, `probe::kind` | T21 notice rows, `outcome_table_busy_row` |
| `ConnectOutcome::AwaitingTrust` | closed outcome list | `UiModel::on_connect_outcome`, `outcome_kind` | T21 |
| cert shapes after TLS (G3) | parsed text guard | stderr table rows: hint, suggestion, mismatch; latch per `Parser` | T04 (both modes, near-misses), T32 |
| existing tests with pinless Profiles that click Connect | behaviour change (probe first) | `menu_flow`, `reconnect_flow`, `reconnect_tests` fixtures now store a pin; `settings_flow` clicks only a deleted Profile | all pass |

## Notes

| item | detail |
| --- | --- |
| test renames vs plan | T05+T27 → `probe_mismatch_wins_over_untrusted_and_failure_rows` and `probe_verify_refused_spawns_nothing`; T07 → `probe_reply_shapes`; T26 one test incl. the 20 s constant; T29 socket level → `tunnel_e2e::ten_probes_on_ten_connections`; T36 → `probe_deadline_and_a_silent_helper`; T35 adds `probe_task_sends_no_secret_and_returns_the_pin`; T52 → `keys_cancel_and_space_trusts`, `labels_and_selectable_pin`, `replace_needs_the_checkbox`; T63 core row → `connect::tests::outcome_table_busy_row` (+ `trust_flow::connect_refused_busy_shows_notice`); T44, T49 live in `trust_flow.rs` |
| `FingerprintPlan::Clear` rule | derived, not a stored flag: form fingerprint `None` over a baseline with one (the field changes only through `Clear`); `Select`/`Revert` reset both, `Pinned` moves both — same resets as the plan's flag (T62) |
| `trust_request_dropped` log | emitted by the controller when a probe pin or cert `Exited` arrives while the flow is busy and yields no effect |
| trust window wish | `Show` only when a view appears (first use, or the replace view after the alert); `Close` when it goes away |
| `PinnedProfile` | holds the Profile and a copy of its pin (no `unreachable!`); `compile_fail` doctest proves no public constructor |
| for the orchestrator | none of D1–D26 left for me; task doc rows were applied by you |

| claims line | cleared by |
| --- | --- |
| `013-log-plan.md` rulings, architecture, guards, test-table rows (R1–R7, G1–G4, lines 24–281) | the named tests T01–T64 (status `pass` at 8c2b274) |
| `013-log-plan.md` Known limits 1–14 and task doc §8 limits 4–12 | Known-limit entries where the claim is |
| `013-log-plan.md:364` (other uid, every phase) | T33 `other_uid_probe_is_peer_rejected` (peer check precedes any read) |
| `013-log-plan.md:375, 379, 381` siblings | T41, T12/T61, T41 |
| `013-log-plan.md:503, 522` plan-fix / self-review | review `013-log-rev-r1-plan2.md` |
| task doc §8b Guard 3 (line 146) | T04 `tls_latch_table`, T32 `banner_spoof_after_tls_line_is_ignored` |
| `013-log-orch.md`, `013-log-rev-r1-plan*.md` lines | not written by me (orchestrator / reviewer) |
