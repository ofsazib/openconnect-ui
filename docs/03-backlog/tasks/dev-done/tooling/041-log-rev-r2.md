# 041 — review round 2

verdict: PASS (scoped)
mode: scoped
pass_sha: 2091fd6

run: quick · round 2 · base origin/dev a62f9e5 (an ancestor of HEAD)

Full gate not run, by policy. Run level quick: the reviewer runs no tests and no test-related. Diff reviewed: `git diff e80ac3b 2091fd6`. It touches only docs and two doc-comment lines in `crates/test-support/src/budget.rs`.

## 4.0 Reuse check (app)

- reuse: not re-run: no code changed since round 1 except doc comments. Round 1's result stands: `reuse: no` (no `.test-evidence.json`).
- retried: (none)

## Scope checked

### r1 F1 (§2 measurement): fixed

- `041-log-imp-r2.md` closes it with option (a). It ran three loaded `tunnel::` runs (load 46–65) on unchanged `origin/dev` a62f9e5, from a `git archive` scratch copy with no source edit. All three were 73/73 with no failures, so there is no failure message to record. Per-test times are in its table.
- plan:9 now says the copy-check cause of the three N1 failures is **unconfirmed** and cites those runs. The one failure actually seen (`shutdown_during_probe`, `FAKE_WAIT`) is named.
- plan:10 confirms `each_failure_line_sets_the_exit_reason` is load-sensitive on dev (95–113 s of 120 s, against 3.5–10.0 s on the branch). It says the copy check's share is not measured.
- The Test table §2 row and Known limit 4 state the same scope. Option (a) made the instrumented timing conditional on the human granting permission, so leaving it out with a Known limit meets the fix.

| sibling shape (class: deliverable replaced by a stand-in)               | result                                                                                                         |
| ----------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| plan:9 cause sentence (N1 failures)                                     | reworded to "unconfirmed", cites the r2 runs                                                                   |
| plan:10 cause sentence (`each_failure_line…`)                           | "confirmed load-sensitive" with measured times; copy-check share marked not measured                           |
| Test table `§2 measure under load` row                                  | `pass` now names exactly what was measured and what was not                                                    |
| Known limit 4                                                           | written where the claim is (plan), as `general.md` → _Claims_ requires                                         |
| Test table AC 1 `each_failure_line…` row, "red: 120 s timeout (KF-007)" | still consistent: KF-007's timeouts were seen in batches; the r2 dev runs at 95–113 s sit just under the limit |
| `041-log-imp-r1.md` Notes "KF-007: same cause (… plus the copy check)"  | old log, append-only; plan:10 now qualifies it. Not a finding                                                  |

### r1 F2 / F3 [wording]: applied

- `budget.rs:15` and `:49` match the replacement text; the escaped backticks in my text were applied as plain backticks, which is right.
- `041-log-plan.md:23` caller list matches the replacement text word for word.

### r1 F4 [process]: applied

- `041-log-proc-r1.md` has the final-runs `| command | exit | SHA |` rows at 448412a: 141/141; three loaded runs 74/74 at load 46.8–51.2; `make security` 0; `security-db` 2 (network, db present).
- The rows are in `041-log-proc-r1.md` instead of being appended to `041-log-imp-r1.md`. That still closes item (5): the rows exist and are linked.

## Findings

None blocking.

## Notes (non-blocking)

- accept: `budget.rs:15` (117 columns) and `:49` (138 columns) are now longer than the file's ~100-column doc-comment wrapping. The cause was my single-line replacement text. No tool enforces it (stable rustfmt leaves comments alone; `cargo fmt --check` exit 0 per `041-log-proc-r1.md`). Re-wrap the two lines when the file is next touched.
- carried from r1, unchanged: defer `slow_version_times_out_and_is_killed` (a race test, load-sensitive, first-run timed call) to a new Bug task. Flag: wait.
- claims-scan: 26 lines. The new lines (plan:9, :10, Known limit 4, the imp-r2 and proc-r1 rows) are cleared as `041-log-imp-r2.md` → _Claims list_ and `041-log-proc-r1.md` say. The rest are review-log lines.

## Not reviewed (scoped)

Everything outside r1 F1–F4 and the `e80ac3b..2091fd6` diff. Round 1's review of the code stands; no code changed since.

## Commands run

| command                                        | exit         |
| ---------------------------------------------- | ------------ |
| `git fetch origin`                             | 0            |
| `git diff e80ac3b HEAD` (stat + listed files)  | 0            |
| `git merge-base --is-ancestor origin/dev HEAD` | 0            |
| `awk` line-length check on `budget.rs`         | 0            |
| `node scripts/claims-scan.mjs`                 | 0 (26 lines) |
