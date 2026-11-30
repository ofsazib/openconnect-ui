verdict: PASS (scoped)
mode: scoped
pass_sha: 6bc3986273e588231b174c13b0b6f643f621a771

run: quick

# 019 — scoped review, round 3

Scope: r2 F1 only. I checked that the 15 round-1 G3 sibling rows are permanent T7 rows, and I
checked the plan's T7 row and its _Fix Round 2_ claim.
Read: `019-log-rev-r2.md`, the plan's `## Fix Round 3` section, `019-log-imp-r3.md`, and
`git diff ef73b14..HEAD` (code: `crates/core/src/totp/tests.rs` only; no production code).
Full gate not run, by policy; scoped to the diff via test-related. Run level quick: preflight and
test-related not run; the reviewer runs no tests.

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## New tests / 4.2

- T7 `record_refuses_non_canonical_forms` (15 rows added): not run (quick). The implementer's
  evidence at e763980 is fmt and clippy exit 0, and nextest `test(totp)` 24 run, 24 pass. HEAD
  6bc3986 differs from e763980 by docs only.
- test-related: not run (run level quick).
- `make security`: the implementer ran it at e763980. Exit 2 comes only from the gitleaks commit
  scan, KF-004 (known).

## r2 F1 re-check: fixed

- `tests.rs:406-425`: all 15 rows from r2 F1 are present, and each one asserts
  `Err(InvalidTotp)`. I compared them row by row with the r2 list: `[1,K,"SHA1",6,7]`,
  `[1,K,"SHA1"]`, `[2,K,"SHA1",6]`, `v:"1"`, `digits:"6"`, `v:true`, `v:257`, `v:1.0`,
  `secret:null`, `secret:[K]`, duplicate `secret`, `digits:262`, a space inside `secret`, two
  records, and empty bytes. The space row splits the 32-char `B32` at 16, so it is a real interior
  space.
- Plan T7 row (:227): it lists the 15 rows as "round-1 sibling rows (r2 F1)".
- Plan _Fix Round 2_: the claim now says "17 shapes in round 2 … round 3 adds the 15 remaining
  round-1 sibling-table rows". That is true; the test now holds 17 + 15 rows.
- Plan _Fix Round 3_ row and the class sweep in the implementation log are present.

## Probes (class rule: new sibling shapes for the G3 record check; production code unchanged since r2)

| shape                             | result      |
| --------------------------------- | ----------- |
| canonical record                  | Ok          |
| `digits:-6`                       | InvalidTotp |
| `v:0`                             | InvalidTotp |
| `secret:""`                       | InvalidTotp |
| `algorithm:null`                  | InvalidTotp |
| `[[1,K,"SHA1",6]]` (nested array) | InvalidTotp |
| `null` / `{}` / `[]`              | InvalidTotp |
| `v:[1]`                           | InvalidTotp |
| record wrapped in a JSON string   | InvalidTotp |

## Checks (changed lines)

- a / b: T7 now covers every row of both round-1 sibling tables.
- d, e: no production code changed.
- i: the plan's T7 row and its _Fix Round 2_ / _Fix Round 3_ claims match the test.

## Not reviewed (scoped)

Everything outside r2 F1. That includes the rest of the task diff, which the r2 normal review
covered, the Threat & Probe Matrix, and checks a2 and f.

## Commands run

| command                                                                                  | exit           |
| ---------------------------------------------------------------------------------------- | -------------- |
| `git fetch origin`, `git pull --ff-only`                                                 | 0 (up to date) |
| `git diff ef73b14..HEAD` (stat, crates, plan)                                            | 0              |
| `node scripts/test-evidence.mjs check --app app --task-doc …019-….md`                    | 1 (reuse: no)  |
| `make x CMD="cargo run -q -p ocui-core --example zz_review_probe_019r3"` (deleted after) | 0              |
