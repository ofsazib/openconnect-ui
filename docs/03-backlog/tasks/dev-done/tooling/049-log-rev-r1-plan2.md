# 049 — review, round 1, plan re-check

verdict: PASS
mode: plan
pass_sha: 6be8c30b53579c30af529e0d4c6736f48064f71c

Re-check of `scope:` F1, F2 (implementer, 6be8c30b, `## Plan fix`) and F3–F6 (orchestrator wording, 847ea990) from
049-log-rev-r1-plan.md. Orchestrator rulings taken as given: R1–R5, R7, R8 confirmed; R9 dispatches on the task branch only; N1–N3 accepted.

## Scope results

| Finding             | Result            | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------------- | ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 R6 cold > 60     | fixed             | R6 (plan:14) now has a closed outcome list (a)–(e) per job; `green` only on (a) for both; (b)/(c) return `partial` and escalate (measuring timeout + second dispatch is the orchestrator's, consistent with the one-dispatch ruling). Test table rows plan:53, :62 and Step 9 (plan:178) updated                                                                                                                                                                                                        |
| F2 tap checkout v7  | fixed             | R7 addendum (plan:201) covers v5 (Node 24, runner ≥ 2.327.1), v6 (credential file in `$RUNNER_TEMP` via includeIf; `git -C tap push` inside the same checkout), v6.0.1, v7.0.0; Siblings rows plan:119-120; new WF row plan:70 pins the tap checkout's `with` keys to exactly repository/token/path (parsed lint, refuses `persist-credentials: false`); Known limit 11 plan:138 names first exercise on the next tag and the recovery in docs/release.md _When something fails_ (tap row exists there) |
| F3 task doc wording | landed as written | §2.1 (both sites), §2.5, §6 AC 2, §13 match the replacement text; plan Doc fixes row plan:163 points to it                                                                                                                                                                                                                                                                                                                                                                                              |
| F4 doc-fix sites    | landed as written | plan:164 (app.md:42), :165 (app.md:45), :166 (tools.versions:1-2)                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| F5 eviction claims  | landed as written | plan:144 (release.md:8-9), :151 (release.md:157-158), :153 (app.md:196)                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| F6 known limits     | landed as written | plan:136 (9), :137 (10)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

Anything the change broke: none found. The task doc's front-matter `spec_refs` was reflowed onto two lines in 847ea990 (same list; formatter change, no content change).

## Findings

None.

## Non-blocking notes

- N4 accept: the F2 WF row makes the tap checkout's `with` keys a closed set (repository, token, path); a later change to that step needs a lint edit, which is the intent.

## Commands run

| command                                                                     | exit |
| --------------------------------------------------------------------------- | ---- |
| git pull --ff-only; git log --oneline -5; git show --stat 847ea990 6be8c30b | 0    |
| git diff 2b4f9237 847ea990 -- task doc; git diff 847ea990 6be8c30b          | 0    |
| grep / sed on 049-log-plan.md and docs/release.md                           | 0    |
