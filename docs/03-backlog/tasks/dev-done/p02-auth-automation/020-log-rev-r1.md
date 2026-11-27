verdict: FAIL
mode: normal
pass_sha: 0a7f2a69c9466344deca089b493e4564a660b4ff

run: quick

# 020 — review, round 1

Full gate not run, by policy; scoped to the diff. Run level quick: the reviewer runs no tests and
no `make` test or check target. The evidence is the implementer's _Commands run_ (73e0db8 and
f84e110; HEAD 0a7f2a6 differs from f84e110 only by task log files).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| 4.0 reuse check, 4.1 / 4.2 test runs, 4b probes as tests, state-matrix probes | not run (quick): the reviewer runs no tests; the implementer's rows are the evidence (core 488, agent 257 + off_main_thread, helper 79 at f84e110, exit 0) |
| `make security` exit 0 | known (KF-004): only `gitleaks (commits)` fails, on a4466e6 of `task/016-…`, which is not an ancestor of this branch; gitleaks over this branch's history exited 0 (impl log) |

## Findings (most severe first)

### 1. §8 "No pin yet → probe and trust dialog first, then the browser flow": the "then the browser flow" half has no test; the plan's T35 row says `pass` for an assertion that isn't built

- Where: plan Test table row T35 (`sso_without_pin_probes_first_then_signs_in`: "after `Pinned` → launcher count 1"); built as `crates/agent/tests/reconnect_flow.rs:2315` `sso_without_pin_probes_first`, which stops after the probe (`entered_count == 0`). Impl log _Not run_ and plan _Build notes_ say it out loud: "T35 continuation after `Pinned` … not driven end to end".
- Why it blocks: the step brief says each §8 case gets a test, and a `pass` row whose test doesn't assert what it claims fails (check a2 / b). The continuation runs `TrustEffect::Connect` (`controller.rs:936`) → `model.on_click` → `Controller::connect` against the Profile list after the 013 `Job::Pin` save. Only that list update sends it to `ConnectKind::Sso`, so a pinned SSO Profile goes to the sign-in and not to `connect_task` (a password read). 013's tests cover this continuation only for password Profiles. Reading the code is not evidence.
- How it was found: `grep -n -i "sso" crates/agent/tests/trust_flow.rs` finds only the fake launcher field. No test in `crates/agent/tests` drives `Pinned` / `trusted_connect` for an SSO Profile.
- What "fixed" looks like: a test (in `trust_flow.rs`, whose harness already has `FakeLauncher`) that clicks an unpinned SSO Profile, answers the probe with a Server fingerprint, trusts it in the dialog, then asserts launcher `entered_count == 1`, password `get` count 0, no `Connect{Password}` frame, and status `Signing in to Work in your browser…`. Then mark T35's row with the real test name.
- Class: §8 edge case continuations through a second dialog (trust → connect). Siblings:

| shape | result |
| --- | --- |
| SSO, no pin, probe → trust → sign-in | no test (this finding) |
| SSO, pinned, click → sign-in | tested (`sso_click_signs_in_off_the_main_thread_then_connects_with_the_cookie`) |
| SSO, no pin, probe only | tested (`sso_without_pin_probes_first`) |
| SSO, no pin, probe → mismatch alert / cancel | covered by 013's generic trust tests (no SSO-specific effect) |
| Password, no pin, probe → trust → connect | 013's existing tests |
| SSO + non-AnyConnect (refused route) | tested (`sso_profile_failing_try_from_is_refused`) |

### 2. [process] The plan's Test table names several tests that don't exist under those names

- Where: `020-log-plan.md` Test table and _Build notes_. The built names are: T2 `codec_tests::schema_version_other_than_1_or_2_is_refused` plus the `profile_store.rs` rows table ("schema 3", "schema 0"); T3 is a row in the same table ("v1 with auth", "v1 with a bad server"); T16's three orders are inside `cancel_kills_and_sends_nothing`; T27–T27d have an `sso_` prefix (`sso_cookie_rejected_gives_up_notifies_and_starts_nothing`, …); T29 is a row of a `ui_model/reconnect_tests.rs` table; T35 / T37b are `sso_click_signs_in_off_the_main_thread_then_connects_with_the_cookie` and `sso_without_pin_probes_first`. _Build notes_ renames only T17, T23 and T44c.
- What closes it: a _Build notes_ row per renamed test (old name → `file::fn`). Found with `grep -rln "fn <name>\b" crates` for each Test table name.

## Checks

| check | result |
| --- | --- |
| a ACs | AC1–AC8 each have tests that read right (assertions checked): codec / store T1–T4, T6, T38, T41, T8 / T21 / T22 / T17, T13–T15, T18, T16 / T36, T19 / T42, T26 / T27–T27d / T28, T33 / T37 / T39 / T45–T47 / T50. The AC3 "then the browser flow" part of §8 → finding 1 |
| a2 Test table | finding 1 (T35 `pass` overstated), finding 2 (names) |
| b §13 | 9 lines covered except the §8 continuation (finding 1); Guard 1 refused shapes T22 (symlink, user-owned, 0775, 0757, parent group-writable, missing, FIFO, ACL); Guard 2 T12 (008 shapes, the 11 SHELL_BYTES, 1 MiB line, cut line, CR); Guard 3 store rows |
| c Out of Scope | untouched: no other protocol's SSO, no web view, no `--token-mode` |
| d invariants | VPN credentials: the cookie goes only to the Keychain (keeper `Issued`) and the Helper frame (`Secret::Cookie`, sent to openconnect on stdin by 008). The argv is the closed 8 tokens with no secret (T8). `SignInEnd` / `AuthArgs` / `SsoProfile` / `SignInChild` / `KillCell` `Debug` are redacted (T42, T19). The read buffer is zeroized after each feed. Helper command set: unchanged (D5: no `auth` on the wire, T7). Validate at boundary: `auth` key (closed list, T4), stdout line rule (T12), menu id (T33b) |
| e provisioning | N/A — no external provisioning |
| f spec | Session cookie, Profile, Agent, Helper, Reconnect policy terms used; texts match §4c (`Signing in to <name> in your browser…`, `Cancel sign-in`, `Sign in again to <name>`, `Single sign-on is supported for AnyConnect only`) |
| g standards | clippy / fmt / check clean at f84e110 (impl log); `platform::sso` is `#[forbid(unsafe_code)]` |
| h security | the plan-review note was checked. `Launcher::launch` takes `&KillCell` and spawns inside `KillCell::spawn_with` (`runtime/sso.rs`). Spawning is refused once the cell is closed, and the child is registered under the lock, so no Quit window remains. `Effect::Exit` and `shutdown()` call `close_sign_in()` first (`controller.rs`). T44 asserts kill count 1 before the runtime shuts down, and the held-launch row asserts no spawn. The pin check runs before spawn in the same function, with `env_clear` + `PATH` only, no shell, `process_group(0)`, `kill_on_drop` |
| i docs | app.md, threat-model.md and architecture.md match the code. "The Agent runs one" was checked: `grep -rn "Command::new\|process::Command" crates/agent/src` finds only `platform/sso.rs`. `claims-scan` gives 105 lines; the ones the impl log's _Notes_ tables clear hold |

## Non-blocking notes

- accept, flag (lock): `KillCell`'s lock is held across `fork`/`exec`, so `close()` on the main thread can wait for one spawn (milliseconds). This is disclosed in _Build notes_.
- accept: `connect_frame` posts `UiMsg::ConnectBuilt` before the post-cookie cancel check. The trust model ignores `ConnectBuilt` for flow state, so a cancel there leaves no visible effect.
- accept: `KillCell::register` after `spawn_with` is redundant (the spawn already registered the child). It is harmless and keeps the fake launchers honest.
- defer to 022: as the plan re-check said, a launch-time auto-connect of an SSO Profile must route through G5 (no browser without a click).

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git diff --stat origin/dev...HEAD`, `git diff origin/dev...HEAD -- <code and doc paths>` | 0 |
| `grep -rln "fn <name>\b" crates` over every Test table name | 0 |
| `grep -n -i "sso\|launcher" crates/agent/tests/trust_flow.rs`; `grep -rn "Command::new\|process::Command" crates/agent/src` | 0 |
| `grep -n "KF-004" docs/03-backlog/known-failures.md` | 0 |
| `node scripts/claims-scan.mjs` | 0 (105 lines) |
