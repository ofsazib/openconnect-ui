# 030 — implementer round 1

run: quick · mode: build · code SHA 1dbdc1a, docs e8ffe93

## Commands run

| command                                                                                                                                                                                                                                                      | exit                                                                                                                                                                                                                                           | SHA                               |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| `make x CMD="cargo nextest run -p ocui-core --lib ipc::peer"` (T9–T11, bounds)                                                                                                                                                                               | 0 (5/5)                                                                                                                                                                                                                                        | 1dbdc1a + uncommitted (same code) |
| `make x CMD="cargo nextest run -p helper --lib -E 'test(/signature_tests\|codesign\|cli::tests\|listener::tests\|tests::start\|tests::given\|tests::resolve/)'"` (T1–T8, T12, T14, T15, T18, T19–T22, T29, T37–T39, T40 unit half, T13 `flag_set_is_closed`) | 0 (39/39 after the T19 fix)                                                                                                                                                                                                                    | 1dbdc1a + uncommitted (same code) |
| red check: `SignatureCheck::enforced` with 100 permits → T37 fails (`left: 5`), T38 fails at `WAIT` (`Elapsed`); reverted                                                                                                                                    | 100 (expected)                                                                                                                                                                                                                                 | uncommitted                       |
| `make x CMD="cargo nextest run -p helper --test signature --test manifest"` (T13, T16, T17, T18 binary half, T40)                                                                                                                                            | 0 (6/6)                                                                                                                                                                                                                                        | 1dbdc1a + uncommitted             |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E 'package(helper)'"` (all helper tests: changed connection/lib/listener)                                                                                                                         | 100: 253 passed, 6 failed/timed out in untouched `install_script` / `vpnc_wrapper` / `tunnel` tests (host load avg 9–20)                                                                                                                       | 1dbdc1a + uncommitted             |
| rerun of those 6 alone                                                                                                                                                                                                                                       | 4 pass; `vpnc_wrapper::refused_env_never_runs_vpnc_script`, `refused_dns_env_never_runs_vpnc_script` time out (120 s) again                                                                                                                    | 1dbdc1a + uncommitted             |
| `make x CMD="cargo nextest run -p agent --test release_check --test bundle_check"` (existing 028/017 rows with the new fixture Helper and items 13–14)                                                                                                       | 0 (29/29)                                                                                                                                                                                                                                      | 1dbdc1a + uncommitted             |
| `make x CMD="cargo nextest run -p agent --test release_check -E 'test(/identifiers\|team_id\|dev_build_helper\|sign_signs_helper/)'"` (T23–T28)                                                                                                              | 0 (4/4)                                                                                                                                                                                                                                        | 1dbdc1a + uncommitted             |
| `make x CMD="cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"`                                                                                                                                                                 | 0                                                                                                                                                                                                                                              | 1dbdc1a + uncommitted             |
| `make x CMD="cargo check --workspace --all-targets --no-default-features --locked"`                                                                                                                                                                          | 0                                                                                                                                                                                                                                              | 1dbdc1a + uncommitted             |
| `make x CMD="bash scripts/check-x86.sh"`                                                                                                                                                                                                                     | 0                                                                                                                                                                                                                                              | 1dbdc1a + uncommitted             |
| `cargo fmt --all -- --check`                                                                                                                                                                                                                                 | 0                                                                                                                                                                                                                                              | 1dbdc1a                           |
| clippy path probe: a scratch `crates/helper/src/zz_probe.rs` calling each banned API (removed)                                                                                                                                                               | 101: 5 `disallowed method` errors (set_pid, set_other, UCred::pid, SecStaticCode::from_path, SecCode::path) + `disallowed type LocalPeerPid` on its `use` and a type annotation; a fully qualified value use of `LocalPeerPid` is not reported | uncommitted, removed              |
| clippy misspelled-path probe: `set_pid` → `set_pidd` in clippy.toml (restored)                                                                                                                                                                               | warning `… set_pidd does not refer to a reachable function`; the six real paths give no such warning                                                                                                                                           | uncommitted, restored             |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                               | 0 (98 lines; Notes)                                                                                                                                                                                                                            | e8ffe93                           |
| `node scripts/merge-recheck.mjs --pre-review`                                                                                                                                                                                                                | `merge-dev` (45 paths)                                                                                                                                                                                                                         | e8ffe93                           |

Files edited: `Cargo.toml`, `Cargo.lock`, `clippy.toml`, `README.md`, `crates/core/build.rs`, `crates/core/src/lib.rs`, `crates/core/src/ipc/{mod,peer}.rs`, `crates/helper/Cargo.toml`, `crates/helper/src/{lib,cli}.rs`, `crates/helper/src/platform/{mod,codesign}.rs`, `crates/helper/src/server/{mod,listener,connection,signature,signature_tests}.rs`, `crates/helper/tests/{manifest,signature}.rs`, `crates/agent/tests/release_check.rs`, `crates/agent/tests/support/packaging.rs`, `packaging/{lib,sign,check-release}.sh`, `docs/01-technical-specs/07-coding-standards/app.md`, `030-log-plan.md`.

## Not run

| what                                                                                               | why                                                                                                                                                                                                    |
| -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| preflight, test-related                                                                            | run level quick                                                                                                                                                                                        |
| final runs on a clean tree, `make security`                                                        | `merge-recheck --pre-review` → `merge-dev` (origin/dev moved: 45 paths, incl. `Cargo.toml`, `Cargo.lock`, `crates/core/src/lib.rs`, `app.md`); the orchestrator merges, a _Final runs_ spawn runs them |
| `vpnc_wrapper::refused_env_never_runs_vpnc_script`, `refused_dns_env_never_runs_vpnc_script` green | timed out twice under host load; untouched by this task (`packaging/vpnc-wrapper.sh` and its test unchanged)                                                                                           |

## Class sweep

| finding                 | class                                   | siblings checked                                                                                                                                                               | fixed / tested                                                                          |
| ----------------------- | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------- |
| R1 (T38 no red path)    | bound test that never reaches the bound | T37 (permit count, red with 100 permits), T38 (pool of 5, red with 100 permits), T12 (pending A vs served B), T2                                                               | T37, T38 red seen; `Gate::wait_calls` moved off the blocking pool (it hung the red run) |
| G1 peer check entry     | every accepted stream                   | `git grep "accept()" crates/helper/src` → `server/mod.rs` only; `serve_subscriber` only after the check                                                                        | T1 Subscribe/Connect rows                                                               |
| F1 shared blocking pool | pre-auth work on a shared pool          | `git grep spawn_blocking crates/helper` → `tunnel/start.rs:52`, `tunnel/probe.rs:32`, `signature.rs`                                                                           | T38                                                                                     |
| G3 pid/path lookup      | lookup by pid or path                   | six APIs probed with clippy (Commands run); `git grep -n "set_pid\|set_other\|UCred\|\.pid()\|from_path\|SecCode::path\|LocalPeerPid" crates` → none outside clippy.toml/tests | T17; gap: fully qualified `LocalPeerPid` value (Notes)                                  |
| G4 item 14 line parser  | parsing tool output                     | `helper_team_line` (closed shape), `identifier_of`, `team_of`                                                                                                                  | T25 (13 test-defined lines + exit 1), T40 real line                                     |

## Notes

| line                                                                                 | cleared by                                                                         |
| ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------- |
| `Cargo.toml:16` "empty = dev build (no signature check, uid only)"                   | T16, T18                                                                           |
| `README.md:144` "serves only peers signed by that team as the app or the `ocui` CLI" | T1–T3 (fakes), T20/T21 (real refusals); real accept: Known limit 1 (QA)            |
| `README.md:148` "logs `signature check disabled: dev build` and checks the uid only" | T18 (unit + binary)                                                                |
| `clippy.toml:8` comment (reworded in e8ffe93 to what clippy refuses)                 | Commands run clippy probe                                                          |
| `app.md:105` mechanism sentence                                                      | T1–T4, T12, T18, T37; lint part reworded in e8ffe93 to the probe's result          |
| `check-release.sh:2` "items 5–10, 13 and 14 need the mounted DMG"                    | T23–T27 run them through `--app`; the DMG form's mount gate is 028's existing code |
| `lib.sh:30` `helper_team_line` exit 1 for any other line                             | T25, T40                                                                           |
| `lib.sh:146-147` only the Agent and CLI may carry an allowed identifier              | T27                                                                                |
| plan / review log lines (scan rows in `docs/03-backlog/tasks/`)                      | plan text, not code claims                                                         |

| note for the orchestrator                                                                                                                                                                                                                                                           |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Task doc §8 Known limit 9 should add: `sockopt::LocalPeerPid` is refused where imported or named as a type; a fully qualified value use (`getsockopt(fd, nix::sys::socket::sockopt::LocalPeerPid)`) is not linted (clippy probe).                                                   |
| Real verifier on this Mac: this test process → `RequirementNotMet`; ad-hoc client signed `<id>` / `<id>.helper` → `PeerRejected`; `/usr/bin/nc` (Apple) → `RequirementNotMet`; peer exited before accept → `TokenUnavailable` (getsockopt fails), after the token read → `NoGuest`. |
| `codesign` default identifier of a linker-signed nested file is `<name>-<hash>` (T28 asserts the `tool-` prefix).                                                                                                                                                                   |
| The fixture Helper prints `TESTTEAM01` when `OCUI_STUB_RELEASE` is set, so the 028 release-mode rows needed no change.                                                                                                                                                              |

## Final runs (merged HEAD 60e8af2)

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E 'package(helper)'"` (final-runs agent, `/tmp/t030-helper.log`) | 2: 254 passed, 5 timed out (120 s, load avg 3.5–6) | 60e8af2 |
| ↳ `vpnc_wrapper custom_dns_sets_exactly_three_variables`, `refused_dns_env_never_runs_vpnc_script` | known (KF-006) | 60e8af2 |
| ↳ `install_script version_rule_matches_core` alone | 0 (53 s): flake, load-sensitive, not a race test | 60e8af2 |
| ↳ `vpnc_wrapper refused_env_never_runs_vpnc_script` alone | 0 (75 s): flake, load-sensitive, not a race test | 60e8af2 |
| ↳ `make x CMD="cargo nextest run -p helper --lib -E 'test(=tunnel::tests::each_failure_line_sets_the_exit_reason)'"` | 0 (31.9 s): flake, load-sensitive table test, not a race test | 60e8af2 |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo nextest run -p agent --test release_check --test bundle_check"` | 0 (33/33) | 60e8af2 |
| `make security-db` (worktree had no `.security-db/`) | 0 | 60e8af2 |
| `make security` | 2: gitleaks (commits), gitleaks (working tree), semgrep fail; cargo audit, cargo deny, osv-scanner pass | 60e8af2 |

## Final runs — failures (task code, not known)

| check | finding | file:line | introduced by |
| --- | --- | --- | --- |
| gitleaks (commits + working tree) | `generic-api-key` on the test fixture `"Password":"PLANTED-pw-030"` | `crates/helper/src/server/signature_tests.rs:259` | 1dbdc1a (task 030) |
| semgrep | `rust.lang.security.current-exe.current-exe` (blocking) on `Command::new(std::env::current_exe().unwrap())` in `run_child` | `crates/helper/src/server/signature_tests.rs:719` | 1dbdc1a (task 030) |

| note for the orchestrator |
| --- |
| Final-runs rule: failures not fixed here; the build implementer fixes them (existing repo pattern: `// nosemgrep: <rule>` comments; `.gitleaks.toml` allowlist for the fixture, since the commits scan keeps seeing 1dbdc1a). |
| KF-004's commit a4466e6 was not reported by this gitleaks commits scan (763 commits). |
| `make test` (writing run) not run: blocked before it by `make security`. |

## Security fix (847b500)

| command | exit | SHA |
| --- | --- | --- |
| `make security` | 0 (gitleaks commits + working tree: no leaks; semgrep: no issues; cargo audit, cargo deny, osv-scanner pass) | 847b500 + uncommitted (same code) |
| probe: literal changed to `PLANTED-pw-031`, `gitleaks dir -c .gitleaks.toml` on the file (reverted) | leaks found: 1 (allowlist matches only the exact `PLANTED-pw-030`) | uncommitted, reverted |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"` | 0 | 847b500 |
| `make x CMD="cargo nextest run -p helper --lib -E 'test(/signature_tests/)'"` | 0 (20/20) | 847b500 |

Files edited: `.gitleaks.toml` (`regexTarget = "secret"`, `regexes = ['''^PLANTED-pw-030$''']`, header closed list), `crates/helper/src/server/signature_tests.rs` (`// nosemgrep: rust.lang.security.current-exe.current-exe` + reason in `run_child`).

| not run | why |
| --- | --- |
| `make test` (writing run) | run level quick (blocked by run-level-guard) |

| claim line | cleared by |
| --- | --- |
| `.gitleaks.toml:4-5` secrets ignored closed list, matched whole | `make security` pass + the `PLANTED-pw-031` probe |
| `signature_tests.rs` "re-runs its own binary as the child process (T14/T15)" | `run_child` callers T14/T15 (20/20 pass) |
