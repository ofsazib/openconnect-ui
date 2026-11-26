verdict: PASS
mode: plan
pass_sha: 9c5cdef

# 007 — plan review, round 1 re-check (scope: F1, F2)

Scope: the plan's `## Plan fix`, and the lines changed by bd62c08 (F2 wording, orchestrator)
and a718d08 (F1 fix, R14, plus the repaired P3/P4 strings), checked against r1's F1 and F2.
Plan mode: no code, tests or probes. Full gate not run, by policy.

The verdict is PASS because the only finding is `[wording]`. The orchestrator applies its exact
text (PASS with edits).

## F1: closed

- **R14** sets one closed table per stream: stdout → {P1}, stderr → {P2–P6}. A shape on the
  other stream → `None`, counted.
  - This matches the v9.21 facts checked in r1. `Configured as` is `PRG_INFO` (stdout). The
    cert hint, mismatch, auth and cookie lines are `PRG_ERR` / `fprintf(stderr)`. Form text is on
    stderr (main.c:2838-2845).
- **Construction:**
  - `Parser::new(Stream)` / `OutputParser::new(Stream)`, with `Stream` a closed set of two.
  - Each drain builds the parser of its own stream.
  - `hint` lives only in the stderr parser.
- **G1** is per stream in its invariant, threat line and allow-list. The default branch is
  tested by the wrong-stream rows of T02 / T04 and the test-defined line.
- **Tests:**
  - T01: fixture rows carry their stream; P1 on `out`, P2–P6 on `err`.
  - T02: every accepted P1 row fed on stderr → `None`, +1.
  - T04: every accepted P2–P6 row, including the R1 pair and the mismatch line, fed on stdout →
    `None`, +1, and no hint is set.
  - T29: at actor level, `Configured as` / `Connected as` on stderr → no `Connected` event, the
    state stays `Connecting`.
  - A new Threat & Probe row covers this.
- **Doc fixes rows:** task doc :30 (§2) and :85 (AC1). The old text matches those lines
  verbatim. The §8b :128 row says P1 is matched on stdout only.
- **Known limit 3** is narrowed to stderr / P2–P6 and names the gateway-chosen pin.

Sibling shapes from r1's F1 table, re-run against the fixed plan:

| shape | result |
| --- | --- |
| form `banner` on stderr: `Configured as 1.2.3.4, with SSL` | refused (R14; T02, T29) |
| form `message` on stderr: `Connected as 10.0.0.1, using SSL` | refused (R14; T02, T29) |
| form `error` with `\n`: `x\nConfigured as ::1, …` | refused: each line hits the stderr table (T02 wrong-stream rows) |
| P2–P6 on stdout (R1 pair, mismatch, `Login failed`, cookie) | refused, no hint (T04) |
| form `error` forging the R1 pair with a valid pin | Known limit 3 (stated, pin named) |

## F2: closed

- **Rows present:** all of r1's F2 rows are in _Doc fixes_. Each one's old text matches the
  task doc's line verbatim (AC4 :94-96, §8 :109, §8b :128-129 and :133-134, AC6 :100-101,
  §13-5 :179-180, §13-7 :183-184, §2 :37). Plan line 25 and Known limit 3 are replaced.
- **Prettier damage, checked:**
  - **P3:** now reads 4 spaces + `--servercert` + 1 space (`␠␠␠␠--servercert␠`). This matches
    main.c:2626 `"    --servercert %s\n"`.
  - **P4:** reads `None of the ` (trailing space kept) + digits +
    `␠fingerprint(s) specified via --servercert match server's certificate:␠`. This matches
    main.c:2613.
  - **P1:** `Configured as ` / `Connected as ` keep their trailing space.
  - **Other literals:** the backticked literals in R1, T03 and the §2 Doc fixes row
    (`    --servercert pin-sha256:<44>`) keep their 4 leading spaces.
  - **CommonMark:** these code spans start with a space but don't end with one, so no space is
    stripped from them.
  - **Raw bytes:** checked with `grep -o` on the code spans, spaces made visible.

## Findings

### F3 [wording]: the ruling-coverage claim and the stale-text item are inaccurate

The plan's line 25 says R7, R10 and R12 have a _Doc fixes_ row. None of them do:

- R7 is carried by the app.md row and matches §2.
- R10 and R12 are carried by the §8 Known-limits rows (limits 6 and 4).

That line was r1's own F2 replacement text, so the error is the reviewer's. Self-review item 9
still says "R1–R13". Known limit 3 cites a review finding id instead of the ruling.

Replacements in `docs/03-backlog/tasks/p01-mvp/007-log-plan.md`:

- **:25.** Old: `R1-R5 and R7-R14 have a _Doc fixes_ row (R6 matches §2 as written).`
  → New: `R1-R5, R8, R9, R11, R13 and R14 have a _Doc fixes_ row; R7 is in the app.md row; R10 and R12 are §8 Known limits 6 and 4 (rows "add items 3-8"); R6 matches §2 as written.`
- **:253 (Known limit 3).** Old: `P1 is matched on stdout only (F1).` → New: `P1 is matched on stdout only (R14).`
- **:330 (Self-review 9).** Old: `no open decision (R1–R13 are rulings for review)` → New: `no open decision (R1–R14 are rulings for review)`

## Notes (non-blocking)

- accept: T28 / T38 and T34 don't name the stream their `Configured as` lines go to. R14 forces
  stdout, and T28's positive control (`state="Connected"`) and T34's 1000 `Connected` events
  fail if a line is put on stderr, so the build can't silently get this wrong.
- accept: the task-doc rows in _Doc fixes_ are not yet applied to the task doc. That is the
  orchestrator's step, and the plan's step 13 says so.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin -q`; `git pull --ff-only` | 0 |
| `git log --oneline -5`; `git show --stat bd62c08 a718d08 9c5cdef` | 0 |
| `git diff 4e321cf 9c5cdef -- <plan, task doc>` | 0 |
| `grep -o` on code spans in the plan (space-visible), `sed -n` on the plan and task doc | 0 |
