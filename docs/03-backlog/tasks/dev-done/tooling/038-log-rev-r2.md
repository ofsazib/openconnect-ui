# 038 — reviewer round 2

verdict: PASS (scoped)
mode: scoped
pass_sha: 45001a4

run: quick. Full gate not run, by policy; test-related not run (run level quick). Scope: r1 F1.

## 4.0 reuse (app)

Not re-run this round. In round 1 it returned `reuse: no` (`.test-evidence.json` missing). I ran the fixed test directly.

## New tests

| test                                                                                         | result |
| -------------------------------------------------------------------------------------------- | ------ |
| `agent profiles::tests::menu_profiles_outcomes` (adds `#` × `MAX_FILE_BYTES` → `(0, false)`) | PASS   |
| `cargo fmt --all --check`                                                                    | PASS   |
| `cargo clippy -p agent --all-targets --all-features -D warnings`                             | PASS   |

## F1 re-check

- `crates/agent/src/profiles.rs:265-266`: the at-limit assertion is in place, next to the `+ 1` row. Both limits come from `MAX_FILE_BYTES`.
- `038-log-plan.md:23`: the false N/A is replaced by a row that names the test and gives the correct reason (`codec.rs:303`). The new F1 row has source F1, and the `## Fix Round 2` table is present.
- The remaining N/A rows (plan:29 §13 state/concurrency/secret types; plan:43 outbound) are true for a diff that only changes tests.

| shape                                 | result                                              |
| ------------------------------------- | --------------------------------------------------- |
| `#` × MAX_FILE_BYTES                  | (0, false), now asserted                            |
| `#` × (MAX_FILE_BYTES + 1)            | (0, true), asserted                                 |
| `#` × (1 MiB + 1)                     | (0, false) (r1 probe; product code unchanged since) |
| empty file                            | (0, false) (r1 probe)                               |
| `schema_version = SCHEMA_VERSION`     | (0, false) (r1 probe)                               |
| `schema_version = SCHEMA_VERSION + 1` | (0, true), asserted                                 |

## Not reviewed

Everything outside F1. That includes `profiles_startup.rs`, which is unchanged since round 1, where it passed.

## Notes (non-blocking)

- accept: `menu_profiles_outcomes` checks that a file at `schema_version = 1` loads, but not one at `SCHEMA_VERSION`. That case is covered in core (`codec_tests.rs`), and my r1 probe showed the Agent returns `(0, false)` for it.

## Commands run

| command                                                                          | exit |
| -------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                               | 0    |
| `git diff eb8d3c0..HEAD`                                                         | 0    |
| `make x CMD="cargo nextest run -p agent --lib menu_profiles_outcomes"`           | 0    |
| `make x CMD="cargo fmt --all --check"`                                           | 0    |
| `make x CMD="cargo clippy -p agent --all-targets --all-features -- -D warnings"` | 0    |
