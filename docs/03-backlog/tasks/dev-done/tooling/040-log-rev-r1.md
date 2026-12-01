# 040 — reviewer round 1

verdict: PASS
mode: normal
pass_sha: c347af5bd5f29dd5463d7fa5fbc94e203c0a4b38

Full gate not run, by policy; run level quick: no preflight, no baseline, no test-related.

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## Tests

- No new or changed tests in the diff (lockfile-only: `Cargo.lock`, `crates/it/Cargo.lock`, sha2 version + checksum lines only; rest is task docs/logs).
- `make security` on the clean tree at c347af5: exit 0 (cargo audit/deny ok for root and crates/it, `yanked = "deny"` in deny.toml so no yanked crate remains; osv-scanner "No issues found"; gitleaks clean). Filtered advisories are pre-existing config, not touched by the diff.
- AC 3 (019 TOTP, 031 manifest): my run of `make x CMD="cargo nextest run -p ocui-core totp"` was refused by the session permission classifier; not routed around. Accepted the human-run evidence in 040-log-imp-r1.md "Addendum — AC 3 evidence" (27 + 13 + 26 passed on eb09ea5). `git diff --stat eb09ea5 HEAD` touches only the four 040 docs/logs, so that evidence applies to the reviewed code.
- 4.2 test-related: not run (run level quick).

## Findings

None blocking.

## Probes

| probe                                            | result                                                                           |
| ------------------------------------------------ | -------------------------------------------------------------------------------- |
| lockfile diff limited to sha2 (both workspaces)  | pass: only `version` 0.11.2→0.11.3 and `checksum` in each                        |
| crates/it lockfile left on 0.11.2                | pass: updated; `make security` scans both and is green                           |
| deny.toml / osv-scanner exception for the yank   | none exists (`yanked = "deny"` only); nothing to remove                          |
| code changed after AC 3 evidence SHA             | pass: eb09ea5..HEAD docs-only                                                    |
| other sha2 users beyond core/helper/test-support | none: `git grep sha2` hits only Cargo.toml dep and `pin-sha256:` string literals |
| §3 out of scope (other upgrades)                 | pass: no other crate changed                                                     |

## Notes (non-blocking)

- accept: root `Cargo.toml:64` still says `sha2 = { version = "0.11.2", ... }`; the caret requirement accepts 0.11.3 and normal resolution never picks a yanked version, and §2 asks only for the lockfile move. Raising the floor to 0.11.3 could be a later hygiene item.
- defer (orchestrator): close KF-019 in `docs/03-backlog/known-failures.md` after merge, as the impl log notes.

## Commands run

| command                                                               | exit                                                                                 |
| --------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| `git fetch origin`                                                    | 0                                                                                    |
| `git diff origin/dev...HEAD` (stat + lockfiles + task doc)            | 0                                                                                    |
| `node scripts/test-evidence.mjs check --app app --task-doc …040-….md` | 1 (reuse: no)                                                                        |
| `make security`                                                       | 0                                                                                    |
| `make x CMD="cargo nextest run -p ocui-core totp"`                    | denied by permission classifier                                                      |
| `git diff --stat eb09ea5 HEAD`                                        | 0                                                                                    |
| `node scripts/claims-scan.mjs`                                        | 0 (10 lines; all cleared by the impl log table or self-evidently log/evidence lines) |
| `git grep -n sha2`                                                    | 0                                                                                    |
