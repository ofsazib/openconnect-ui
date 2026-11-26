verdict: PASS (scoped)
mode: scoped
pass_sha: cbb1d93573063984c7de3bcdc5c11b7a459d7d09

# 033 — code review, round 3 (scoped)

run: quick. Full gate not run, by policy; preflight and test-related (4.2): not run, run level
quick. Scope: r2 F1 (T39 lacked the `"…"` context). Read: `033-log-rev-r2.md`, plan
`## Fix Round 3`, `033-log-imp-r3.md`, `git diff 566825a..cbb1d93`. Tree: an unstaged edit to
`033-log-usage.md` (orchestrator's, left alone).

## 4.0 reuse check (app)

- reuse: no
- reason: `security_sensitive` task (no reuse); no `.test-evidence.json` (r2 check)
- retried: (none)

## r2 F1 — fixed

- Code since my r2 `pass_sha`: only `crates/core/tests/import_cmdline.rs` (+39 lines in T39);
  `crates/core/src` unchanged since 0eec67b, so the lexer is the one my r2 probes ran on.
- T39 now loops every printable ASCII char except `"` and `\` in `"a<c>b"` and `"a\<c>b"` against
  the test's own `T39_QUOTED_REFUSED` (`;<>|` → `ShellSyntax`); kept values asserted exactly
  (`\` before `$`/backtick drops, before any other char stays: matches `cmdline.rs:361-367`); plus
  `"a\"b"` → `a"b`, `"a\\b"` → `a\b`. T39 vacuity: no char yields `Ok` without a candidate in
  these forms (my r2 probe: 176 kept, 8 refused, all with a candidate or `Err`), so the
  `if let Some(cand)` never skips.
- Red: implementer mutation (`"…"` arm line 370 `value_char` → `push`) → T39 fails (imp-r3 log).
  Line 366 (`\` + char inside `"…"`) is covered by the `"a\<c>b"` rows with `c` in `;<>|`
  (they expect `ShellSyntax`; a `push` there would return a candidate).
- Test-table row T39 and the impl-log claims row now name the `"…"` context; task KL3 / module
  doc P2 `"…"` claim cleared by T39. Test run: implementer's `import_cmdline` 18/18, fmt, clippy,
  exit 0 at 0e1440c (not rerun, quick).

| sibling shape (`"…"` context)               | result                            |
| ------------------------------------------- | --------------------------------- |
| `-u "a\|b"`, `"a;b"`, `"a<b"`, `"a>b"`      | `ShellSyntax` (r2 probe; T39 row) |
| `-u "a\\\|b"`, `"a\;b"`, `"a\<b"`, `"a\>b"` | `ShellSyntax` (r2 probe; T39 row) |
| `-u "a$b"`, ``"a`b"``, `"a&b"`              | kept literal (r2 probe; T39 row)  |
| `-u "a\$b"`, ``"a\`b"``                     | `a$b`, ``a`b`` (T39 row)          |
| `-u "a\"b"`, `"a\\b"`                       | `a"b`, `a\b` (T39)                |
| `-u "a\nS"`, `"ali\`+LF+`ce"`               | `ShellSyntax`, `alice` (T38)      |

## Ruling: `make security` after 0e1440c

The implementer's skip was reasonable (test file only, no source, dependency or config change;
last green 0eec67b), but check h on a `security_sensitive` task needs it on the reviewed branch,
and gitleaks scans test files too. I ran it at cbb1d93: exit 0 (gitleaks, cargo audit, cargo
deny, osv-scanner, semgrep: "security: all scanners passed"). Holds; nothing to fix.

## Checks (changed lines)

- a/b: r2 F1's `needs permanent test` probe is a real test (T39) with a Test-table row; §13 guard
  table now covers every quoting context. d: no invariant touched (test only). e: N/A.
- i: the task-doc KL6 change (r2 N2: "the read's working copy of the text") is true of
  `cmdline.rs:391`. claims: the imp-r3 `line | cleared by` row holds.

## Not reviewed (scoped)

Everything outside r2 F1 and the KL6 line; r2 notes N1 (defer), N3 (accept) unchanged.

## Commands run

| command                                                                                                                                          | exit |
| ------------------------------------------------------------------------------------------------------------------------------------------------ | ---- |
| `git fetch origin`; `git pull`; `git diff --stat 566825a HEAD`; `git diff 566825a HEAD -- crates/ <task doc>`; `git log --oneline 566825a..HEAD` | 0    |
| `make security`                                                                                                                                  | 0    |
