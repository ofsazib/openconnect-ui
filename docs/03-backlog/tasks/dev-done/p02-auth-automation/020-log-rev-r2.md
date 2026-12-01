verdict: FAIL
mode: scoped
pass_sha: c7c233ed51054faa1891f1ba093e6e407e3dc557

run: quick

# 020 — review, round 2 (scoped)

Scope: round 1 normal F1 (T35b), round 1 normal F2 [process] (closed in `020-log-proc-r1.md`),
round 1 security F1 (threat model, plan Known limits 16–17). I read `git diff 0a7f2a6..HEAD`,
`020-log-imp-r2.md`, `020-log-proc-r1.md`, `020-log-rev-r1-sec.md` and the plan's _Fix Round 2_.
Full gate not run, by policy. Preflight and test-related were not run (run level quick). On the
coordinator's request I ran the Agent SSO tests the security pass could not run, by name filter
(no `test-related`, no whole suite).

## Tests run (HEAD c7c233e, clean tree)

- `platform::sso`, `runtime::sso`, every `sso` / `sign_in` row in `crates/agent/tests`, and all of `trust_flow`: 43 + 7 tests, all pass (summary below). That covers T13–T19, T21–T24, T26, T27–T27d, T35, T35b, T36, T37, T44, T44c, T47, T48 and T50.
- `cargo fmt --all --check` and `cargo clippy -p agent --all-targets --all-features -D warnings`: clean.
- `make security`: not rerun. The impl log has exit 2 at 46987ad, which is known (KF-004: gitleaks commits, a4466e6 is not in this branch's history).

## Findings re-checked

| finding | result | evidence |
| --- | --- | --- |
| r1 F1 (§8 trust → sign-in) | fixed | `trust_flow.rs::sso_without_pin_probes_then_trust_starts_sign_in` passes. It asserts one probe and launcher 0 before Trust, then pin stored, `SignInStarted`, launcher `entered_count == 1`, status `Signing in to Work in your browser…`, no `get(` in the store log and zero `Connect` frames. A wrong route to `connect_task` would read the password and send a frame, so the test would fail |
| r1 security F1 (threat model) | fixed (doc; accept is the human decision, documented with owner) | `threat-model.md` _Entry points_ has both rows; _Accepted risks_ has both entries with reason and owner; plan Known limits 16–17. "A sign-in starts only after the Server fingerprint is pinned" holds: `SsoProfile` wraps a `PinnedProfile`, the argv carries `--servercert=<pin>`, and T35 / T35b show the launcher stays at 0 before Trust |
| r1 F2 [process] | **not fixed**: finding 1 below | — |

Sibling table for r1 F1 (§8 continuations through the trust dialog), all run:

| shape | result |
| --- | --- |
| SSO, no pin → probe → Trust → sign-in | pass (T35b) |
| SSO, no pin → probe only | pass (`sso_without_pin_probes_first`) |
| SSO, pinned → click → sign-in → cookie Connect | pass (`sso_click_signs_in_off_the_main_thread_then_connects_with_the_cookie`) |
| Password, no pin → probe → Trust → connect with pin | pass (`first_connect_probes_then_trust_connects_with_pin`) |
| no pin → probe → Cancel in the trust dialog | pass (`cancel_stores_nothing_and_sends_no_connect`) |
| no pin → Quit with the dialog open | pass (`quit_with_dialog_open_stores_nothing`) |
| SSO + non-AnyConnect (refused route) | pass (`sso_profile_failing_try_from_is_refused`) |

## Findings

### 1. [process] `020-log-proc-r1.md` closes r1 F2 with two wrong rows (same class as r1 F2)

- `020-log-proc-r1.md:9`: the path is wrong. `crates/agent/tests/profile_store.rs` doesn't exist.
  Old: ``plus the rows in `crates/agent/tests/profile_store.rs`'s table``
  New: ``plus the rows in `crates/core/tests/profile_store.rs`'s table``
- `020-log-proc-r1.md:11-12`: T27 and T27b are swapped. In the plan, T27 is `CookieRejected` and T27b is no cookie; the test doc comments say the same (`reconnect_flow.rs:2166` "T27 … `CookieRejected`", `:2181` "T27b … no stored cookie").
  Old: `| T27 | … sso_no_cookie_gives_up_and_starts_nothing |` / `| T27b | … sso_cookie_rejected_gives_up_notifies_and_starts_nothing |`
  New: `| T27 | `crates/agent/tests/reconnect_flow.rs` `sso_cookie_rejected_gives_up_notifies_and_starts_nothing` |` / `| T27b | `crates/agent/tests/reconnect_flow.rs` `sso_no_cookie_gives_up_and_starts_nothing` |`
- What closes it: an appended correction in a process log (closed-list item 5). Found with `ls crates/agent/tests/profile_store.rs crates/core/tests/profile_store.rs` and `sed -n 2164,2185p crates/agent/tests/reconnect_flow.rs`. No code or test change is needed.

## Non-blocking notes

- [wording] defer to the task-doc Known limits copy (orchestrator-owned): plan Known limit 17 says that connecting to the port or holding it "makes the sign-in fail". The threat model narrows the connect case to "may end that sign-in" (unverified). Use the threat model's wording when the limit goes into the task doc §8.
- accept, flag (security claim): the threat model's "It cannot take the token" assumes openconnect fails before it spawns the browser when it can't listen (supported by the "Failed to listen on local port 29786" string). That was not probed against a local wildcard-address bind while openconnect binds `127.0.0.1` with address reuse. QA §11, or the deferred `https:` wrapper task, should confirm it.

## Not reviewed (scoped)

Everything outside the three findings. Round 1 already reviewed the rest of the diff at 0a7f2a6, and the only code change since is `crates/agent/tests/trust_flow.rs`.

## Commands run

| command | exit |
| --- | --- |
| `git pull --ff-only` | 0 (up to date) |
| `git diff 0a7f2a6..HEAD --stat` / `-- crates docs/01-technical-specs` / `-- 020-log-plan.md` | 0 |
| `make tools-up` | 0 |
| `make x CMD="cargo build -p ocui-test-support --bin fake-openconnect && cargo nextest run -p agent --no-fail-fast -E 'test(/platform::sso\|runtime::sso\|sso/) \| binary(trust_flow)'"` | 0 (43 passed) |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p agent --no-fail-fast -E 'test(/quit_during_sign_in\|cancel_sign_in_item\|forget_deletes_password_keeps_cookie\|sign_in/)'"` | 0 (7 passed) |
| `ls crates/agent/tests/profile_store.rs crates/core/tests/profile_store.rs` | 1 (agent path missing) |
| `sed -n 2164,2185p crates/agent/tests/reconnect_flow.rs` | 0 |
