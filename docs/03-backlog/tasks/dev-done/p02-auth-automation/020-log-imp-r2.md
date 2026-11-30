run: quick

# 020 — implementation log, round 2 (fix, small)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'binary(trust_flow)'"` (new T35b passes; 18 tests) | 0 | 46987ad (before commit: same tree) |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | 46987ad |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p agent --no-fail-fast -E 'binary(trust_flow)'"`, clean tree | 0 | 46987ad |
| `make security` | 2 | 46987ad |
| `gitleaks git --no-banner --redact --exit-code 1 --log-opts="HEAD" .` (this branch's history) | 0 | 46987ad |
| `node scripts/claims-scan.mjs` | 0 | 46987ad |

Files edited (46987ad): `crates/agent/tests/trust_flow.rs`,
`docs/01-technical-specs/05-security/threat-model.md`,
`docs/03-backlog/tasks/p02-auth-automation/020-log-plan.md` (_Known limits_ 16, 17; _Fix Round 2_).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `make security` exit 0 | only `gitleaks (commits)` fails, on commit a4466e6 (`tests/it/ocserv/it-user.env`), which is only on `task/016-…` and not in this branch's history; the other steps pass and gitleaks over this branch's history is clean (same as round 1) |
| optional: drop `register` after `spawn_with` | not trivial: the fake launchers don't spawn through `spawn_with` and rely on `register` (review: accept, harmless) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| normal F1 | §8 continuations through a second dialog (trust → connect) | SSO no pin → mismatch / cancel: 013's generic trust tests; Password no pin → trust → connect: 013's tests; SSO pinned → sign-in: T35; SSO no pin → trust → sign-in: new T35b | T35b |
| security F1 | new attacker-reachable capabilities of the `--authenticate` child | `platform/sso.rs`: stdin and stderr `Stdio::null()`, stdout the parsed pipe; the remaining two are `--external-browser=/usr/bin/open` (gateway URL) and openconnect's redirect listener | both in threat-model.md _Entry points_ + _Accepted risks_ |

## Notes

| line | cleared by |
| --- | --- |
| `threat-model.md:34-38` entry rows (URL handed to `/usr/bin/open` as the user; listener on `127.0.0.1:29786`) | review log security finding 1 (probes 12, 13; openconnect 9.21 strings); `platform/sso.rs` argv token `--external-browser=/usr/bin/open` (T8, T21) |
| `threat-model.md` _Accepted risks_ "a sign-in starts only after the Server fingerprint is pinned" | T35 (pinless SSO click probes, launcher 0), T35b (launcher 1 only after `Trust`) |
| `threat-model.md` "a request it sends first may end that sign-in: either way the sign-in fails" | narrowed to "may" (openconnect's handling of a foreign request is not verified); "fails to listen" from the review's probe 13 |
| `threat-model.md` "the Session cookie … goes only to its stdout pipe, read by the Agent" | `platform/sso.rs` (stdout piped, stderr null); T21 |
| owner "the project owner (decision at task 020's review)" | `020-log-orch.md` 2026-11-27 09:58 entry |

| note for the orchestrator | detail |
| --- | --- |
| task-doc §8 Known limits (orchestrator-owned) | add: (4+) "The gateway chooses the login URL openconnect hands to `/usr/bin/open` as the user; sign-in runs only after the Server fingerprint pin, so only a trusted gateway picks it; an `https:`-only external-browser wrapper is deferred (accepted risk, threat model)." and "During a sign-in openconnect listens on `127.0.0.1:29786`; a local process holding or hitting the port can make the sign-in fail but cannot take the token (accepted risk, threat model)." (plan _Known limits_ 16, 17) |
| plan T35 row | its "after `Pinned`" half is now T35b (_Fix Round 2_); the round 1 _Build notes_ row saying it was not driven end to end is superseded |
