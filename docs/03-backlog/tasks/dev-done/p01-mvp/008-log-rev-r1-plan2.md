# 008 — plan review, round 1, re-check

verdict: FAIL
mode: plan
pass_sha: 10c6662adab21e003c34cea8cfb9c0785028e68a

Scope: findings 1–7 of `008-log-rev-r1-plan.md`. I checked the plan's `## Plan fix` table, the lines
changed in 35c8605 and 10c6662, and anything those changes could break. Not re-reviewed: the parts of
the plan the fixes didn't touch, which r1 already reviewed. Every finding below is `[wording]`: the
design is sound and only plan text needs an exact edit.

## Re-check of r1 findings

| r1 finding                   | status                  | evidence                                                                                                                                                                                                                                                                                                                                                         |
| ---------------------------- | ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 R1 refuses a space (f5/nc) | fixed                   | R1 now allows `0x20..=0x7E` except `'` and `"`, with no leading or trailing space, and adds `EdgeSpace`. T03 accepts the f5 and nc shapes and `v trailing`, and refuses ` v` and `v `. T09 tests each byte at the middle and at the edges. T30 uses `" v"` and T16 uses ` a`. Known limit 4, Doc fixes §2/AC2/§8b and the Self-review 2 evidence are all updated |
| 2 T38 can't go red           | fixed                   | T38b uses `/usr/bin/sed` under the shared `tunnel_env` builder (T27 asserts `spawn` uses it). Green: the line is read within 2 s while sed is alive. A red control row runs it without `STDBUF1`. T38 is relabelled as fan-out timing only, and Step 7 names T38b and the shared fn                                                                              |
| 3 keeper wiring siblings     | fixed                   | Siblings rows now cover 009 Connect, 012's prompt Connect, 009 Disconnect and Quit, and 009's event reader. The 010 row says "not needed". 011's direct delete is Known limit 10. Known limit 8 is rewritten. The four 009 doc-fix rows match the 009 doc at :46-47, :103 and :160                                                                               |
| 4 F4 / limit 5               | fixed (35c8605)         | F4 row and Known limit 5 now carry the Libc evidence. The task doc §8 row reads "add items 4–10"                                                                                                                                                                                                                                                                 |
| 5 app.md:113 row             | fixed                   | Doc fixes row present                                                                                                                                                                                                                                                                                                                                            |
| 6 task doc §8 bullet 4       | fixed                   | task doc line 104                                                                                                                                                                                                                                                                                                                                                |
| 7 stale open-decision text   | fixed (heading, line 6) | one stale site remains in Self-review item 9 (finding 1 below)                                                                                                                                                                                                                                                                                                   |

## Findings

### 1. [wording] Self-review item 9 still says the decisions are open

- `008-log-plan.md:300`, Self-review item 9 evidence.
- Old: `No old round numbers. The open decisions are labelled Q1–Q5 and block the build until ruled`
- New: `No old round numbers. Q1–Q5 were ruled by plan review r1 (heading of _Clarifications_); no open decision remains`

### 2. [wording] Doc fixes §8b row nests backticks, so the text can't be applied exactly

- `008-log-plan.md:240`, the _new_ cell of the `§8b Guard 1` row. It is a code span that contains
  `` ` v` `` and `` `v ` ``. That ends the span early and drops the leading and trailing spaces the
  refusal hinges on.
- New cell text (plain, no outer backticks): exactly stdout line 1 of a password run, \n-terminated, uncut, value rule. Refused: empty, a leading space (` v`), a trailing space (`v `), `a'b`, `"v"`, `COOKIE='v'`, 4097 bytes, `v\r`, `v\0`, `vé`, an ANSI escape, `v\x7f`, a valid value on line 2, on stderr, in a cookie run, without `\n` at EOF

## Notes (non-blocking)

- accept: Q1 bullet P's "Risk: F4 on older macOS (Known limit 5)" (plan :30-31) is still true: macOS below 12 is out of the supported range.

## Commands run

| command                                                      | exit |
| ------------------------------------------------------------ | ---- |
| `git pull`                                                   | 0    |
| `git log --oneline -4`                                       | 0    |
| `git rev-parse HEAD`                                         | 0    |
| `git diff --stat e9ed474 HEAD`                               | 0    |
| `git diff e9ed474 HEAD -- <plan, task doc, app.md, 009 doc>` | 0    |
