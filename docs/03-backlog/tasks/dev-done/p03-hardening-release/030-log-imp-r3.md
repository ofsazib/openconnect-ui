# 030 — implementer round 3

run: quick · mode: fix · size: small · code SHA b0cc9bc (after the orchestrator's merge of origin/dev 757c0a0)

## Commands run

| command                                                                                                                                                                                                                                                                           | exit                                                                              | SHA                                             |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | ----------------------------------------------- |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo nextest run --no-fail-fast -p ocui-core -p helper -E 'test(/ipc::peer/) \| (package(helper) - binary(vpnc_wrapper) - binary(install_script))'"` | 0 (263/263)                                                                       | b0cc9bc code (only a doc comment wrapped after) |
| red: `Writer::write` without the re-check (reverted)                                                                                                                                                                                                                              | 100: T46, T47 fail                                                                | uncommitted, reverted                           |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo nextest run -p helper --lib -E 'test(/signature_tests\|cli::tests/)'"`                                                                          | 0 (38/38, incl. T41–T49, T13)                                                     | b0cc9bc                                         |
| `node scripts/merge-recheck.mjs --pre-review`                                                                                                                                                                                                                                     | `continue`                                                                        | b0cc9bc                                         |
| `make security`                                                                                                                                                                                                                                                                   | 0 (gitleaks ×2 no leaks, semgrep no issues, cargo audit, cargo deny, osv-scanner) | b0cc9bc                                         |

Files edited: `crates/helper/src/server/connection.rs` (`subscriber::Writer`, `serve_subscriber` rewritten, `log_rejection`; `send`/`read_body` generic), `crates/helper/src/server/signature_tests.rs` (`connect_body` + `kill_switch`, `allow_lan`), `crates/helper/src/server/signature_tests/binding.rs` (T48, T49, `KRead`, `Holder::attach`, T46 doc), `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `030-log-plan.md` (G1 row, Known limit 10, `## Fix Round 3`).

## Not run

| what                                                 | why                     |
| ---------------------------------------------------- | ----------------------- |
| `make test` (writing run), preflight, test-related   | run level quick         |
| helper `vpnc_wrapper`, `install_script`; agent tests | untouched by this round |

## Class sweep

| finding                   | class                                       | siblings checked                                                                                                | fixed / tested                                                               |
| ------------------------- | ------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| normal F2, merge (i)/(ii) | per-call-site guard claimed by construction | first State, first KillSwitchChanged, State, KillSwitchChanged, OtpRequested, Lagged, CookieIssued, frame reply | all through `Writer::write` (compile-time single path); T46, T47 red-checked |
| security F1, normal F1    | stated limit narrower than the probe        | sendfile / write / writev / sendmsg / recv / MSG_PEEK / select / poll / FIONREAD (reviewer tables)              | Known limit 10 rewritten; T48, T49 pin today                                 |
| merge fixture             | stale test fixture after merge              | `connect_body` users T1, T38, T47, T49                                                                          | fields added                                                                 |

## Notes

| line                                                                                                 | cleared by                                                                                          |
| ---------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| README team-id paragraph (cannot tell which process; open shapes; 030.01 before any team-id release) | T45–T49, Known limit 10                                                                             |
| `app.md:105` re-check / open shapes sentence                                                         | T41, T42, T45–T49                                                                                   |
| `connection.rs` `serve_subscriber` doc, `subscriber` module doc ("only writer")                      | construction (no `UnixStream`/write half in scope; field private to the child module); T46, T47 red |

| note for the orchestrator                                                                                                                          |
| -------------------------------------------------------------------------------------------------------------------------------------------------- |
| Task doc edits (plan `## Fix Round 3` → Doc fixes): §8 Known limit 10 replaced verbatim; §1 sentence (replaces the round-2 §1 row).                |
| T38 was red after the merge (`connect_body` lacked 032's Profile fields); fixed here. T1's queued-`Connect` row now sends a valid `Connect` again. |
| (iii) `test_killswitch_dir` in T13's list is correct: debug-only, hidden, unrelated to the signature check.                                        |
