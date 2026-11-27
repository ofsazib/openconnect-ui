# 017 — review, round 2

verdict: PASS
mode: normal
pass_sha: ebd2934a46edff79ed337e7553abcf0a93390ec5

run: quick. Full gate not run, by policy; scoped to the diff. Under run level quick no test or `make`
test/check target was run by the reviewer (an attempted `make x CMD="… nextest --test perf_check"` was
refused by the session's permission layer, consistent with quick); test evidence is the implementer's
_Commands run_ in `017-log-imp-r2.md` (80959dd, clean tree: fmt, clippy ×2 feature sets, `perf_check`
19 tests, red check on the old script). Tree reviewed: HEAD ebd2934, clean.

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests and 4.2

- 4.1 / 4.2: not run (quick). New tests read: `perf_reads_the_whole_ps_output` (10 refused rows →
  exit 2 + `cannot read ps output` + no `perf: PASS`; 4 accepted rows → exit 0, `RSS peak 20.0 MB`,
  last line `perf: PASS`), `perf_refuses_a_second_ps_line` (r1 probe verbatim; exact stderr, empty
  stdout), `perf_refuses_bad_settings` + `5\n`, `\n5`, `5\n6`. Assertions match the plan's Fix Round 2
  Test table; the fake `ps` (`cat` of a file) delivers the bytes unchanged.
- Plan vs build: Fix Round 2 steps 1–3 followed; G6 now has a default branch over the whole output
  (`case *[!0123456789.\ ]*) die`) before the existing two-field / regex checks; header exit text
  updated. F2 wording (README) applied as given in r1. No deviation.
- `make security`: commit scan red only on a4466e6 (not an ancestor of HEAD, orch decision);
  `gitleaks git --log-opts=HEAD .` re-run here → 514 commits, no leaks.

## Findings

None blocking. F1 (r1) fixed: the r1 probe now exits 2 (implementer row + my P-R2-1 row 20).

## Probes (new)

| #      | probe                                                                                                                                                                                                                                                                                                        | result                                                                                               |
| ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| P-R2-1 | `app-perf.sh` with fake `ps` = raw bytes, stub agent, settle 1 / window 1, under `LANG=en_US.UTF-8` and `LANG=C`: `\v`, `\f`, NBSP (U+00A0), thin space (U+2009), fullwidth digits, `\xff`, ESC sequence, `\` , `*`, `[ ]`, `''`, spaces only, 3 fields, `0..1`, `. .`, `20480 .`, 10-digit RSS, second line | all refused exit 2 `cannot read ps output`, both locales; `20480 0.1` control → PASS                 |
| P-R2-2 | same, NUL inside: `20480 0.1\0`, `2048\0 0 0.1`                                                                                                                                                                                                                                                              | accepted (bash drops NUL in `$(…)`) = plan Known limit F1-1, stated in the script comment            |
| P-R2-3 | real `LC_ALL=C ps -o rss=,%cpu= -p <pid>` bytes (own shell, pid 1, WindowServer); `LANG=de_DE.UTF-8` without `LC_ALL`                                                                                                                                                                                        | only spaces, digits, `.`, `\n` → passes the allow-list; de_DE gives `5,7` (script forces `LC_ALL=C`) |
| P-R2-4 | knob `PERF_WINDOW_SECS` = `5\n`, `\n5`, `5\n6`, `5\r`, fullwidth `５`, ` 5`                                                                                                                                                                                                                                  | all exit 2 `is not a whole number 1..600`                                                            |
| P-R2-5 | `gitleaks git --log-opts=HEAD .`                                                                                                                                                                                                                                                                             | 514 commits, no leaks                                                                                |

Sibling table for the F1 class (rule: a parsed check of tool output covers the whole output):

| shape                                                 | result          |
| ----------------------------------------------------- | --------------- |
| ps second line (with and without trailing `\n`)       | refused         |
| ps Unicode spaces / digits (NBSP, U+2009, fullwidth)  | refused         |
| ps control bytes (`\v`, `\f`, `\r`, ESC, BEL in test) | refused         |
| ps invalid UTF-8 byte `\xff`                          | refused         |
| ps glob metacharacters (`*`, `[ ]`, `\`)              | refused         |
| ps NUL byte                                           | accepted (F1-1) |
| env knobs multi-line / CR / fullwidth / leading space | refused         |

## Checks

- a / a2: AC1–AC6 and their tests unchanged since r1 (r1 walk holds; round 2 touched only
  `app-perf.sh` G6 and its tests); the F1 `needs permanent test` probe is `perf_refuses_a_second_ps_line`.
- b (§13): unchanged; holds. c (§3): untouched. d: no invariant surface touched in round 2.
- e: N/A. f: spec terms unchanged. g: test code uses existing helpers (`parallel`, `Fakes`, `text`).
- h: gitleaks on HEAD clean (P-R2-5); rest of `make security` green per the impl log.
- i: claims: `app-perf.sh:12-14` ("ps output other than one line of two numbers") and `:69-71`
  (closed char list; NUL and trailing newlines dropped) hold under P-R2-1/2; README F2 replacement
  matches r1's exact text.

## Notes (non-blocking)

- N1 accept: NUL bytes in `ps` output are dropped before the check (F1-1, stated); `ps` cannot be
  made to print them for a single pid, and dropping can't hide a second sample.
- N2 accept (r1 N1): bare agent name resolves via `PATH`; `make perf` always passes a path with `/`.
- N3 defer (Bug task, §8 Known limit 3): real `make perf` RSS peak 66.8 MB > 30 MB (r1 N6).
- N4 defer (orch): scope `make security`'s gitleaks commit scan to HEAD (r1 N7).

## Commands run

| command                                                                                       | exit            |
| --------------------------------------------------------------------------------------------- | --------------- |
| `git fetch origin`; `git status --short`; `git diff origin/dev...HEAD` / `7f6eef2..HEAD`      | 0               |
| `node scripts/test-evidence.mjs check --app app --task-doc …017-…make-perf.md`                | 1 (`reuse: no`) |
| `make x CMD="cargo fmt … && cargo clippy … && cargo nextest run … --test perf_check"`         | denied (quick)  |
| probe loop P-R2-1/2 (fake ps, stub agent, two locales) under `target/probe-017-r2/` (deleted) | as in the table |
| `LC_ALL=C ps -o rss=,%cpu= -p …` byte dumps (P-R2-3)                                          | 0               |
| knob probe P-R2-4                                                                             | 2 each          |
| `node scripts/claims-scan.mjs`                                                                | 0               |
| `gitleaks git --log-opts=HEAD .`                                                              | 0               |
