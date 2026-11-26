verdict: PASS
mode: normal
pass_sha: fd6d55d333fd0b3075ca77f4501cb94cf62cad23

# 015 — review, round 1 (build)

run: quick. Full gate not run, by policy. test-related was also not run: run level quick forbids it.
Instead the new and changed tests were run by path or name filter, together with lint and types.

## 4.0 Reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests (4.1)

| run                                                                                                                                    | result                            |
| -------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| `cargo nextest run -p ocui-core -E 'test(/^notify::/) \| test(/^ui_model::text/)'`                                                     | 18 passed                         |
| `cargo nextest run -p agent --lib -E 'test(/notifications/)'`                                                                          | 3 passed (T8b, T10, answer table) |
| `cargo nextest run -p agent --test menu_flow --test reconnect_flow --test password_prompt_flow --test settings_flow --test trust_flow` | 126 passed                        |
| `cargo clippy -p ocui-core -p agent --all-targets --all-features --locked -- -D warnings`                                              | clean                             |
| `cargo fmt --all -- --check`                                                                                                           | clean                             |
| `make security`                                                                                                                        | all scanners passed               |

4.2 `test-related`: not run (run level quick).

## Plan vs code

- Steps 1–13 were followed. The new design (Watch in the driver, Gate and table C in the controller, and `MacNotifier` under `forbid(unsafe_code)`) matches the plan and its Plan fix.
- The deviations are logged in the impl log: 013's `AwaitingTrust` and the three new `Notice` kinds, the default sound, and `Driver::step`. All are justified. §3 allows the default sound.
- Coordinator note P16 is built. `on_click_outcome` acts only when `connect_click` holds the same `ClickId`. Its test is `stale_click_outcome_posts_nothing`, and probe RP4 covers the ProbeDone sibling.
- Coordinator note "armed leak" is built. `DriverMsg::UserConnectEnded` → `Watch::disarm` (`runtime/reconnect.rs:421`) is sent for every outcome other than `Sent`, and when `connect()` returns false (`controller.rs:513`, `:753`, `:819`). Its tests are `refused_connect_then_foreign_connect_posts_no_connected`, `no_password_and_already_connected_post_nothing` and core `refused_connect_disarms`. Probes RP3 and RP6 also cover it.
- Confirmed in code: `Idle` + `NetworkChanged` is a no-op. `Policy::step`'s arm at `crates/core/src/reconnect/mod.rs:754` matches only `Waiting`, and its `_ => NOTHING` is at `:760`; the impl log cites `:754` for the `_` line, which is off by six lines.
- Confirmed in code: `on_settings_done` sends `DriverMsg::Profiles(result.list.clone())` at `crates/agent/src/ui/controller.rs:609`, right after `self.profiles.clone_from(...)`.
- Guards Gn1 and Gn2 both hold by construction. `Notice` has private fields and its only constructor is `render`. The `Event` texts are `&'static str`. `Gate::on_answer` and `on_notice` use exhaustive matches with no `_` arm, and `gate_table` walks the pairs.
- New dependency: objc2-user-notifications 0.3.2. It goes through `make security` (cargo deny / audit / osv) clean, and no `unsafe` was added.

## Findings

None blocking.

## Probes (new; temporary test file built from the trust_flow harness, deleted after the run)

| #                           | probe                                                                                                                                                        | result                                                                                   |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------- |
| RP1                         | pinless Profile: Connect → probe → Trust → Connect → `Connecting` → `Connected` (the trust path re-arms through `Effect::Connect`)                           | posts `["Connected to Work"]`: pass                                                      |
| RP2                         | probe `ProbeFailed{Timeout}` and `{Network}` (ProbeDone → table C `FingerprintUnavailable`)                                                                  | exactly one `Couldn't connect to Work: could not read the server fingerprint` each: pass |
| RP3                         | probe pin → Cancel (`AwaitingTrust` disarms), then a `Connecting` → `Connected` the user did not start                                                       | 0 posts: pass                                                                            |
| RP4                         | stale `ProbeDone` of an earlier click handled again while a later click is in flight                                                                         | no extra post; the in-flight click still posts (2 total): pass                           |
| RP5                         | Helper publishes `Connecting`, the Connect's own connection then closes (`Failed`), and the Tunnel reaches `Connected`                                       | `["Couldn't connect to Work: Helper not running"]`, and no `Connected` post: see note N1 |
| RP6                         | refused Connect of Home (`SpawnFailed`), then a `Connecting` → `Connected` of Work the user did not start                                                    | only `Couldn't connect to Home: openconnect could not start`: pass                       |
| class: stale click / disarm | five shapes: `ConnectOutcome` stale (impl test), `ProbeDone` stale (RP4), `AwaitingTrust` (RP3), `AlreadyConnected` (impl test), refused other Profile (RP6) | all pass                                                                                 |

Threat matrix P1–P18: each is backed by the named tests, which ran green above. Concurrency: N/A (main-thread gate, single driver task). T13b covers the pending authorization answer.

## Checks

- a / a2 (ACs, Test table): AC1–AC6 each have asserting tests (rule_table, bad_network_episode_two_notices + episode_posts_lost_then_reconnected, give_up_per_reason_kind + give_up_posts_one_couldnt_connect, notices_of_one_profile_share_identifier + request_carries_profile_id, denied_logs_once_and_posts_nothing + gate_table, planted_values_never_in_text + connected_shows_ip). Each `fr_refs` row (FR-NOTIF-001, FR-RECON-004) has an AC. No difference from the plan's table.
- b (§13 and §8): all 7 lines have tests. The §8 cases are tested: the user connect failure kinds (T6, T29, T30), give-up AuthFailed (T7), a different IP (T12b) and a Profile deleted (T15).
- c (§3): untouched. No settings, and no action buttons.
- d (invariants): No personal data in logs holds. `notice_*` and `notifications_off` lines carry the kind and Profile id only (asserted in T3/T14). `Notice` and `Event` have a hand-written `Debug`. Helper command set: not touched. VPN credentials: not touched (no secret reaches a notice, checked by T11).
- e (provisioning): N/A.
- f (spec match): the texts match §2. The spec terms are used.
- g (coding standards): clippy -D warnings and fmt are clean. The platform code is in `platform/` behind the core port. app.md was updated.
- h (security): `make security` passed. Not security_sensitive.
- i (docs and claims): R4–R13 were applied. Claims scan: 88 lines, all cleared by the impl log's _Notes_ rows.

## Notes (non-blocking)

- N1, defer to a follow-up task (notifications polish). Probe RP5 shows the problem: when the Connect's reply is lost after the Helper has published `Connecting` (the 30 s `COMMAND_DEADLINE` timeout, or the connection closing), the user gets `Couldn't connect … Helper not running`. `UserConnectEnded` also unbinds the user connect, so the Tunnel's later `Connected` posts nothing. KL12 covers the text, but not a Tunnel that came up anyway. A possible fix: for `ConnectOutcome::Failed`, post nothing when the driver has already bound a `Connecting` for that Profile, or let the Tunnel states decide. The window is narrow (the Helper replies `Connecting` together with the state), so this is accepted for this task.
- N2, accept. The impl log's line ref `reconnect/mod.rs:754 (_ => NOTHING)` should be `:760` (`:754` is the arm's start). This is log text only, and the claim itself holds.
- N3, accept. The tree has uncommitted changes to `015-log-orch.md` and `015-log-usage.md` made by the orchestrator. The reviewer did not touch them. They do not affect the code reviewed.

## Commands run

| command                                                                                                                                             | exit          |
| --------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`                                                                                                                                  | 0             |
| `git diff --stat origin/dev...HEAD` / `git diff origin/dev...HEAD -- <paths>`                                                                       | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc <015 doc>`                                                                               | 1 (reuse: no) |
| `make tools-up`                                                                                                                                     | 0             |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(/^notify::/) \| test(/^ui_model::text/)'"`                                                     | 0             |
| `make x CMD="cargo nextest run -p agent --lib -E 'test(/notifications/)' ..."`                                                                      | 0             |
| `make x CMD="cargo nextest run -p agent --test menu_flow --test reconnect_flow --test password_prompt_flow --test settings_flow --test trust_flow"` | 0             |
| `make x CMD="cargo clippy -p ocui-core -p agent --all-targets --all-features --locked -- -D warnings"`                                              | 0             |
| `make x CMD="cargo fmt --all -- --check"`                                                                                                           | 0             |
| `make x CMD="cargo nextest run -p agent --test zz_rev015_probe --no-capture"` (temporary probe file, deleted)                                       | 0             |
| `make security`                                                                                                                                     | 0             |
| `node scripts/claims-scan.mjs`                                                                                                                      | 0             |
