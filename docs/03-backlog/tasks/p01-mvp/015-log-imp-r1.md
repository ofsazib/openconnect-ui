# 015 — implementation log, round 1

run: quick · mode: build · plan review: passed (`015-log-rev-r1-plan2.md`) · last code commit: 1c2296e

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 1c2296e |
| `node scripts/merge-recheck.mjs --pre-review` (`continue`: origin/dev not moved since the merge base) | 0 | 1c2296e |
| `make x CMD="cargo fmt --all -- --check && cargo clippy -p ocui-core -p agent --all-targets --all-features --locked -- -D warnings && cargo nextest run -p ocui-core -E 'test(/^notify::\|^ui_model::\|^reconnect::/)' && cargo nextest run -p agent --lib --test menu_flow --test reconnect_flow --test password_prompt_flow --test settings_flow --test trust_flow"` (core 105 passed; agent 214 passed; clean tree) | 0 | 1c2296e |
| `make security-db` (fresh worktree setup) | 0 | 1c2296e |
| `make security` (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep: all passed) | 0 | 1c2296e |
| red check: `on_click_outcome` without the click match and without `UserConnectEnded` (reverted, not committed) → `stale_click_outcome_posts_nothing`, `refused_connect_then_foreign_connect_posts_no_connected`, `no_password_and_already_connected_post_nothing` FAIL | 100 | 1c2296e + uncommitted |
| `node scripts/claims-scan.mjs` (75 lines, cleared under _Notes_) | 0 | 1c2296e |

| files edited |
| --- |
| `Cargo.toml`, `Cargo.lock`, `crates/core/Cargo.toml`, `crates/agent/Cargo.toml` |
| `crates/core/src/notify/{mod,tests}.rs` (new), `crates/core/src/lib.rs`, `crates/core/src/reconnect/mod.rs` (`AttemptId::for_test`), `crates/core/src/ui_model/{mod,text}.rs` |
| `crates/agent/src/platform/notifications.rs` (new), `crates/agent/src/platform/mod.rs`, `crates/agent/src/lib.rs`, `crates/agent/src/runtime/{mod,reconnect}.rs`, `crates/agent/src/ui/{controller,tray}.rs` |
| `crates/agent/tests/support/notifier.rs` (new), `crates/agent/tests/{menu_flow,reconnect_flow,password_prompt_flow,settings_flow,trust_flow}.rs` |
| `docs/01-technical-specs/01-architecture/architecture.md` (R4), `docs/01-technical-specs/07-coding-standards/app.md` (R5), `015-log-plan.md` (Test table status) |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F1 (plan): refused user Connects | a source of the `Failed` notice | every `ConnectOutcome` producer: `connect_task` (`UiMsg::ConnectOutcome`), `probe_task` (`UiMsg::ProbeDone`, task 013), the controller's own `Failed` when `connect()` returns `false` (`run`, `prompt_connect`) | table C over all 6 `ConnectOutcome` kinds × 8 `Notice` kinds (`refused_connect_table`, `notice_reason_matches_status_text`); app: `refused_connect_posts_one_notice_per_kind` (7 cases), `no_password_and_already_connected_post_nothing`, `prompt_connect_refused_posts_one_notice`; probe outcomes go through the same `on_click_outcome`; the not-started case sends `UserConnectEnded` and posts nothing (KL6) |
| coordinator note 2: `armed` after a refused Connect | the rule's memory outliving its click | every end of a user Connect without a Tunnel: each outcome ≠ `Sent` (connect and probe), and `connect()` returning `false` | `DriverMsg::UserConnectEnded` → `Watch::disarm` (core `refused_connect_disarms` with an armed control; app `refused_connect_then_foreign_connect_posts_no_connected`, `no_password_and_already_connected_post_nothing`) |
| coordinator note 1 (P16): stale click outcome | a click result matched to the wrong click | the one `connect_click` slot; `ProbeDone` and `ConnectOutcome` both go through it | `stale_click_outcome_posts_nothing` (red seen) |
| F2 (plan): 014 network path | policy inputs the rule classifies | every `Input` variant (exhaustive `match` in `Watch::remember`, no `_`); `Offline`, `Resuming` states in `run()` | `rule_table` rows N1–N12, `network_loss_episode_posts_lost_then_reconnected`, `network_change_kick_posts_nothing` |
| F4 (plan): name lookup | the two Profile lists names come from | driver list (`DriverMsg::Profiles`), controller list (`on_settings_done`), both replaced in `on_settings_done` | `profile_added_after_start_is_notified`, `rename_before_drop_uses_new_name`, `rename_during_episode_uses_new_name`, `unknown_profile_posts_nothing` |
| `ControllerDeps` gained `notifier` | constructors | `grep -rln "ControllerDeps {" crates`: `ui/tray.rs` + 5 test harnesses (incl. 013's `trust_flow.rs`) | all six updated; their suites pass |

## Notes

| item | detail |
| --- | --- |
| plan change: disarm mechanism (coordinator note 2 + correction) | Table W row 4 is unchanged. A refused Connect publishes no Tunnel state, so the controller sends the driver `DriverMsg::UserConnectEnded` for every click outcome other than `Sent` (connect and probe), and when `connect()` could not start a task; the driver calls `Watch::disarm` (no policy step) |
| plan change: 013 merged | `ConnectOutcome::AwaitingTrust` → no notice (trust window asks); `Notice::{FingerprintUnavailable, PinNotSaved, HelperBusy}` → `Couldn't connect` with `Notice::reason()` (`could not read the server fingerprint`, `the server fingerprint could not be saved`, `the Helper is busy, try again`); `GiveUpReason::NoFingerprint` (9th kind, `no server fingerprint stored`) in `give_up_per_reason_kind`; `ProbeDone` outcomes pass through table C; sixth harness `trust_flow.rs` |
| plan change: other | `Notice::kind()` and `Notice::ALL` added next to `reason()`; the default sound is set on each notice (`UNNotificationSound` feature, §3 allows the default); `MacNotifier::available()` added; `request_for` is `pub(crate)`; the driver's per-input step is `Driver::step` (clippy `too_many_lines`); T9 is three refused clicks (Keychain locked) in place of three Connect cycles |
| confirmed in code | `Idle` + `NetworkChanged` is a no-op: `crates/core/src/reconnect/mod.rs:754` (`_ => NOTHING`); `on_settings_done` sends `DriverMsg::Profiles`: `crates/agent/src/ui/controller.rs:609` |
| line refs after the dev merge | plan's `ui_model/mod.rs:896` → `:915`; controller's `on_settings_done` → `:604-609`; `Input::NetworkChanged` → `reconnect/mod.rs:754` |
| top-FAIL 1 (claims) | see the claims rows below |
| top-FAIL 2 (§13 / §8) | each §13 line and §8 case has its own asserting test; every Test table row `pass (1c2296e)` |
| top-FAIL 3 (default branch) | Gn1: an `Event` / `TunnelState` / `Input` / `ConnectOutcome` variant not handled does not compile (exhaustive matches, no `_` in `Watch::remember`, `Event`, `refused_connect`); Gn2: `Gate::on_answer`'s last arm and `on_notice`'s `Off` arm return no effect (`gate_table`). Rule 5's test-defined construct: N/A, closed enums |
| top-FAIL 4: hostile reviewer #1 | "a refused click leaves the rule armed" → probed: `refused_connect_then_foreign_connect_posts_no_connected` (red seen without the disarm) |
| top-FAIL 4: hostile reviewer #2 | "a stale outcome posts for the wrong click" → probed: `stale_click_outcome_posts_nothing` (red seen) |
| top-FAIL 4: hostile reviewer #3 | "the auth callback blocks or posts twice" → probed: `held_authorization_never_blocks` (menu answers while held; one post of the latest after the answer) |
| claim: `notify/mod.rs` "`<text>` is a `&'static str`, so it is never built from a Helper event or a Profile field at run time" | cleared by the type (`&'static str`) and `planted_values_never_in_text` |
| claim: `notify/mod.rs` gate "nothing is posted after" a refusing answer; controller docs "nothing is posted after it" | `gate_table`, `denied_logs_once_and_posts_nothing` |
| claim: `notify/mod.rs` `Notifier` "neither method waits" | by construction: `MacNotifier` calls only the async completion-handler APIs; `held_authorization_never_blocks` for the controller path |
| claim: `platform/notifications.rs` "never touches `UNUserNotificationCenter`" without a bundle id | `center` is `None` (no call); `no_bundle_answers_unavailable` |
| claim: `platform/notifications.rs` "the `NSError` pointer … only checked for null, never read" | by construction: the module is `#[forbid(unsafe_code)]`, so a dereference cannot compile |
| claim: `runtime/mod.rs` `UiMsg::Notice` "sent by the driver only", `NoticeAuth` "sent by the callback … only" | `grep -rn "UiMsg::Notice(\|UiMsg::NoticeAuth(" crates/agent/src`: one sender each (`reconnect.rs` `Driver::step`, `controller.rs` `run_gate`) |
| claim: `runtime/reconnect.rs` "A closed `UiSink` ends the driver" | code: `Driver::step` returns `false` → `return` |
| claim: `ui_model/text.rs` `reason()` relation to `text()` | `notice_reason_matches_status_text` |
| claim: `app.md:63` (`core` never depends on a platform crate) | unchanged sentence, only the trait path renamed; `crates/core/Cargo.toml` has no platform dependency |
| claim: task doc `:105` KL8, `:110` KL11 | `gate_table` (Asking keeps the latest), `network_change_kick_posts_nothing` |
| claims in `015-log-*.md` (plan, orch, plan reviews; 72 lines) | log text of the plan and review rounds, cleared there by their Test table rows and the plan reviews |
| for the orchestrator | the PR description should note the new dependency `objc2-user-notifications` 0.3.2 (no `unsafe` added); the task doc's §8 KL list already carries KL1–12 (R2 applied by the orchestrator) |
