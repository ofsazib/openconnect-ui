# 036 — review, round 1

verdict: FAIL
mode: normal
pass_sha: 3b1731c

Run: quick. Full gate not run, by policy; `test-related` not run (run: quick forbids it). Scoped to
the diff: the new and changed tests, lint and format on the touched crates, probes, `make security`.
The only findings are two `[wording]` doc fixes. The code, tests and probes all hold.

## 4.0 reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests (4.1) and 4.2

| what                                                                                           | result              |
| ---------------------------------------------------------------------------------------------- | ------------------- |
| `cargo fmt --all --check`                                                                      | clean               |
| `cargo clippy -p ocui-core -p agent -p cli --all-targets --all-features -D warnings`           | clean               |
| ocui-core: `control::*`, `ui_model::cli_tests::*`, `cli_requirement_text`, T-SB2, T-SB3        | 52 passed           |
| agent: `control_socket`, `control_flow`, `build_config`, `bundle_check`, `settings_view` tests | 76 passed           |
| cli: unit, `run_table`, `cli_e2e`                                                              | 27 passed           |
| cli: `helper_xpc_e2e` (T-E1, real Helper as a launchd test job over XPC)                       | 1 passed            |
| 4.2 `test-related`                                                                             | not run: run: quick |

Plan2 F1 (by id): T-D1i and T-D1j are in `disconnect_with_a_pending_click_is_an_atomic_busy`
(`crates/core/src/ui_model/cli_tests.rs:387`). It covers 6 rows: connect in flight; prompt plus pending
`Connect(q)`; Attempting plus `Started(p)` plus AwaitingOtp; Attempting plus `Started(p)` plus prompt;
Waiting plus pending `Disconnect(a)`; Tunnel plus `Started(a)`. Each asserts `Refused(Busy)`, which by
its type carries no effect list, and an unchanged `Debug` and `view` snapshot. Row 2b
(`ui_model/cli.rs`) is decided before any effect is built. Holds.

## Findings (most severe first)

### 1. [wording] A misplaced doc line: `close_user_prompts` carries `close_sign_in`'s doc, and `close_sign_in` lost it

- `crates/agent/src/ui/controller.rs:2021`. Old: the line
  ``    /// Closes the running sign-in's [`KillCell`] (its child is killed; no later spawn runs).``
  sits directly above `/// \`Effect::CloseUserPrompts\` (task 036): …`. New: delete it there.
- Re-insert the same line directly above `    fn close_sign_in(&self) {` (`controller.rs:2046`), as on
  `origin/dev:crates/agent/src/ui/controller.rs:1729`.
- Class: a doc comment that moved with an inserted function. Siblings checked: the other new fns in
  `controller.rs` (`attach_control`, `start_control_socket`, `remove_control_socket`, `on_control`,
  `step_watches`) and the moved `general` doc in `settings_view.rs:281`. Each one's doc matches its fn.

### 2. [wording] app.md layout names a `runtime/control/` directory; the code is one file `runtime/control.rs`

- `docs/01-technical-specs/07-coding-standards/app.md:33`, old: `control/: the Agent control socket server, task 036`
  → new: `control.rs: the Agent control socket server, task 036`.
- Class: layout claims vs files. Siblings: `codesign.rs` (exists), `crates/cli/` file list in
  app.md (`args.rs`, `run.rs`, `helper.rs`, `app_link.rs`, `output.rs`: all exist), the
  architecture.md `crates/cli → agent, core` line (matches `crates/cli/Cargo.toml`).

## Probes (all new; none differs from the impl log)

| probe                                                                                                                                                                                                                                 | result                                                                                                                                               |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| pre-Hello bodies: duplicate `version`, duplicate `type`, `type` int / null, `version` "1" / 2^32+1 / -1, JSON array, trailing object, UTF-8 BOM                                                                                       | each `Error{Malformed}`, closed                                                                                                                      |
| Hello with surrounding whitespace                                                                                                                                                                                                     | `Hello{1}` (valid JSON)                                                                                                                              |
| post-Hello: `profile` with both `Name` and `Default`, lowercase `name`, `"default"`, `Name:null`, `Name:""`, 65-char name, C1 `U+0085` name, `\u001b[2J` name, `List` with `x:null`, `Disconnect` with `profile`, duplicate `profile` | each `Error{Malformed}`, no `UiMsg`                                                                                                                  |
| name with bidi override `U+202E`                                                                                                                                                                                                      | accepted (ProfileName's existing rule: not `char::is_control`); note                                                                                 |
| drip-feed Hello one byte per 150 ms, deadline 400 ms                                                                                                                                                                                  | `ReadTimeout` at ~460 ms: the deadline covers the whole frame                                                                                        |
| 200 connections opened and held without reading                                                                                                                                                                                       | the server keeps accepting; afterwards a new client gets `Hello`: no permit leak                                                                     |
| Hello + Disconnect pipelined in one write                                                                                                                                                                                             | both handled, final reply written                                                                                                                    |
| Hello + List + List pipelined                                                                                                                                                                                                         | the `List` reaches the controller, client gets `UnexpectedMessage` (no `Profiles`), then `ControlGone` (the module doc's step 5; see note on T-S11b) |
| client `shutdown(SHUT_WR)` right after the command                                                                                                                                                                                    | the command is delivered, then `ControlGone` at once                                                                                                 |
| controller, OTP dialog open (`AwaitingOtp`), `ocui disconnect`                                                                                                                                                                        | `Stopping{Disconnect}`, dialog closed (`otp_view` None), Helper got `Disconnect`, then `Disconnected{Disconnect}`                                    |
| controller, first-use trust dialog open, `ocui disconnect`                                                                                                                                                                            | trust wish `Close`, `trust_view` None, item enabled, no pin stored, no `Connect`                                                                     |
| CLI args: `--json` alone; `STATUS`; `--timeout 0x10`, `5.0`, `65541`; `--test-agent-socket` with no value                                                                                                                             | exit 2                                                                                                                                               |
| CLI args: `--timeout=5`, `+5`; `connect -- --json`; name `"   "`; name with `U+202E`                                                                                                                                                  | parsed (exit 3 with no Agent); names follow ProfileName's rule                                                                                       |
| CLI names with a tab, `U+0085`, invalid UTF-8                                                                                                                                                                                         | exit 2                                                                                                                                               |
| `gitleaks git . --log-opts=origin/dev..HEAD`                                                                                                                                                                                          | 14 commits, no leaks                                                                                                                                 |

## Notes (non-blocking)

- accept: `crates/agent/tests` has no permanent controller-level test of `close_user_prompts`'
  OTP and trust branches. The model rows T-D1d and T-D1f assert the effects, and both probes above pass.
  A `control_flow` test for each would pin them. Defer to the round that next touches `control_flow.rs`.
- accept: T-S11b in the plan says "`Hello`, `List`, `List` → `Profiles` then `UnexpectedMessage`". The
  design closes after the final reply, so the built test checks a frame after a pending
  `Disconnect`. The plan row was unbuildable as written, and the deviation is not in the impl log.
- accept: F1 row 5's trust close uses `TrustInput::Quit`, not the plan's `TrustInput::UserDisconnect(p)`.
  `UserDisconnect` changes no flow state (`trust_model/mod.rs:48`), so the code is right. The deviation is
  not in the impl log.
- accept: the plan's `start_cli_disconnect` is folded into row 2b's check (equivalent, simpler).
- accept: T-H3 says "8 documented keys"; there are 7 (`ok` plus the 6 the README lists). The code
  matches the README.
- defer (task 037): the control socket's stale rule removes a socket whose `connect` gets
  `ECONNREFUSED`. XNU also returns that for a live listener with a full backlog, so a second
  Agent could replace a live one's socket. The Helper's 000.01 rule has the same shape. It is the same uid, so this is
  not a trust boundary.
- accept: the `serve` accept loop `continue`s on an accept error with no backoff (EMFILE would
  spin). That is the same as the Helper's `accept_failed` loop. Flag for a later hardening task.
- accept: `crates/cli/Cargo.toml` takes `agent` by `path`, not from `[workspace.dependencies]`
  (stack-checks). It is not tooling-enforced, and `build_config.rs` pins the closed dependents list.
- accept: KL 3–11 in task-doc §8 match the plan; KF-017 is the only `make security` red.

## Commands run

| command                                                                                                                                                                | exit                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `git fetch origin`; `git diff origin/dev...HEAD` (stat, files)                                                                                                         | 0                                                                                          |
| `node scripts/test-evidence.mjs check --app app --task-doc …/036-command-line-companion-ocui.md`                                                                       | 1 (`reuse: no`)                                                                            |
| `make x CMD="cargo fmt --all --check"`                                                                                                                                 | 0                                                                                          |
| `make x CMD="cargo clippy -p ocui-core -p agent -p cli --all-targets --all-features -- -D warnings"`                                                                   | 0                                                                                          |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(/control\|cli_\|idle_after_exited\|cli_requirement/)'"`                                                           | 0 (52)                                                                                     |
| `make x CMD="cargo nextest run -p agent -E 'binary(control_socket) \| binary(control_flow) \| binary(build_config) \| binary(bundle_check) \| test(/settings_view/)'"` | 0 (76)                                                                                     |
| `make x CMD="cargo nextest run -p cli -E 'not binary(helper_xpc_e2e)'"`                                                                                                | 0 (27)                                                                                     |
| `make x CMD="cargo build -p helper --bin helper"`; `cargo nextest run -p cli -E 'binary(helper_xpc_e2e)'`                                                              | 0 (1)                                                                                      |
| `target/debug/ocui …` argument probes (two loops)                                                                                                                      | as in the table                                                                            |
| probe test files `crates/agent/tests/zz_rev036_{probe,cf_probe,trust_probe}.rs` (temporary, deleted)                                                                   | 0 (all probes passed)                                                                      |
| `make security`                                                                                                                                                        | 2: only `gitleaks (commits)` (KF-017); cargo audit, cargo deny, osv-scanner, semgrep clean |
| `gitleaks git . --log-opts="origin/dev..HEAD"`                                                                                                                         | 0                                                                                          |
| `node scripts/claims-scan.mjs`                                                                                                                                         | 0 (106 lines; code/doc lines spot-checked, findings 1–2)                                   |
