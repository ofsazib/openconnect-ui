# task-implementer — rare cases

Read a section here only when a step of `.claude/agents/task-implementer.md` points to it or its
trigger fires. The main instructions are in that file.

## Plan sections

Trigger: every plan (brief step 3). These are required parts of `<id>-log-plan.md`, after the
_Threat & Probe Matrix_:

- **Siblings** (`sibling | same effect | covered? | test row or known limit`): every other route, job or hook that writes the same rows or changes the same derived state (billing, status, deployment, access), e.g. deleting the parent resource, closing or purging a tenant, losing an entitlement, reconciliation. Check every status the rule touches, not only `active`. For a hook, name the phase it runs in and whether that is inside the business transaction. Or `N/A — <reason>`.
- **Outbound order** (outbound calls or jobs; else `N/A — <reason>`): every stored value is re-parsed and the whole spec rendered **before the first external write** (a refusal → zero external writes, with a test row); each provider error the call can raise (limits, conflicts, duplicates) has a named outcome and a row; every job wait (each requeue path) checks the one deadline before any external call.
- **Known limits:** a list (or `none`); each unverified constant, uncounted resource and uncovered sibling goes here and in the task doc's Section 8.
- **Doc fixes** (`file:line | old | new`): one row per site a ruling, deviation or new behaviour makes false — task doc sections (§2, §4a, ACs, §8, §8b, §9b, §13), coding-standards topic files, docstrings. Full paths, exact text; never "doc fix: §4a". Or `none` when nothing changes.
- **Self-review** (last section, before step 4's commit): check the plan the way a reviewer will (the same items as `reviewer-rare.md` → _Plan review_), fix what fails, then write `## Self-review` as a table `item | result | evidence`, one row per item below (`N/A — <reason>` where it doesn't apply). Items 2, 5, 6 and 7 fail most often: their evidence is the search you ran and what it found, never a bare "pass".
  1. **Guards and refusals:** each §8b shape and each guard added or changed has its threat line, closed allow-list, a default branch that refuses and the exact refusal (status, error code or exit).
  2. **Kinds:** each selection or classification rule lists its kinds as a closed list, with what an unlisted kind gets; a kind the task doc, a spec section or a past finding names is in the list.
  3. **Locks:** each lock is in the global order, with the existing writers of the same rows named (or `N/A`).
  4. **Tests:** every AC, §8 / §8b / §9b item and §13 line (including human-run lines that need real cloud resources) and every new path (siblings, error outcomes, deadlines) has a Test table row with red and green assertions.
  5. **Known limits:** every uncovered shape, kind, writer and unverified constant is written in _Known limits_ and the task doc's §8, never implied.
  6. **Siblings:** search for every other writer of the rows or state the change touches (`grep -rn` the table, model, cache key or action name across the code); each hit is a _Siblings_ row, and each one the change doesn't cover is a known limit.
  7. **Doc fixes:** for each ruling, deviation and new behaviour, search for the sentences it makes false (`grep -rn "<key phrase>"` over `docs/`, the component READMEs and the docstrings of the modules you change); every hit is a _Doc fixes_ row with exact old → new text. List the searches in the evidence cell.
  8. **Outbound order** (outbound calls or jobs, else `N/A`): stored values re-parsed before the first external write; each provider error has an outcome and a row; every job wait checks its deadline first.
  9. **Stale text:** no "open decision", old round number or test idiom from another language; the plan's claims about the contract commit match it.

## Plan review

Trigger: `plan review: fix <log>` or `plan review: passed <log>` (round 1, `mode: build`; step 5
of the brief).

- **`fix <log> (normal: <ids>)`** → the plan review FAILed. The orchestrator already applied the
  `wording` findings; each finding in `<ids>` is a required change to the plan, and only to the plan: no tests, no code. Append a
  `## Plan fix` section to `<id>-log-plan.md` (finding → what changed). Each new behaviour a fix
  adds gets its own _Doc fixes_ row(s) and Test table row(s). Then redo the plan's whole
  _Self-review_ (_Plan sections_), not only the finding's lines: a fix that adds a table,
  a writer or a hook usually makes another doc or row stale. Commit
  `docs(task): fix plan after plan review (task <id>)`, push, and return `result: plan` again.
- **`passed <log>`** → the plan is approved: go to Phase 2 and build it. A fresh agent (session
  restarted) reads what step 1 _Build_ lists plus the plan; it doesn't rewrite the plan.

## Full fix round

Trigger: `mode: fix` with `size: full`. Perform **Class-Level Fix Planning**:

- For each finding in the review log, identify the general rule it breaks.
- Start from the finding's sibling table (the reviewer's class and at least 5 shapes) and add any
  sibling you find (other routes, methods, callers). The table becomes parametrized tests (a
  table), rows in the plan's Test table.
- **`approach: change`** in your prompt (a guard was bypassed, or a class failed again): before
  any fix, pick and write down one: **safe by construction** (a type that only accepts allowed
  values, a lint rule on imports, a removed capability, a DB constraint) or **a closed list plus
  stated limits** (narrow the docs to the shapes covered and write the rest where the claim is).
  A closed list means the guard's default branch refuses: point to the line where an
  unrecognised construct fails, and test it with a construct defined in the test (`general.md`
  → _Guards_ rule 5). Adding the reviewer's new shape to a detector is not a fix of the class.
  Never extend a text or regex guard (`general.md` → _Claims and guards_). The fix closes the
  class app-wide (a shared helper, the theme, a lint rule), or the plan names the task filed for
  the rest.
- Append exact fix instructions and tests to `<id>-log-plan.md` under a `## Fix Round <n>` heading.
- Every finding marked `needs permanent test` (the reviewer pasted its probe in the log) gets a
  real test in the normal test folder. Start from the pasted probe and keep what it asserts.

## Small fix round

Trigger: `mode: fix` with `size: small`.

- **Resumed between rounds.** The orchestrator may continue you with a message instead of a new
  spawn. You already hold the task doc, specs, standards and plan: read only the new review log
  and the files the findings name.
- Don't re-plan. Append a short `## Fix Round <n>` to `<id>-log-plan.md`: one row per finding,
  `finding | rule it breaks | siblings checked | change | test`. A finding marked `needs permanent test` must have a real test in the
  `test` column, not "probe only".
- The sibling check is still required (it catches real bugs and is cheap).
- If the fix turns out bigger than small (a new guard dimension, a new route or table, a contract
  change, or a concurrency/lock/transaction issue), stop and return
  `result: partial` with `reason: needs full round`.

## Bug tasks

Trigger: the task doc's `type` is `Bug`. A fix found by guessing costs rounds; this order finds
the cause once.

1. **Reproduce first.** Before changing any code, write the test that follows the doc's steps
   to reproduce and asserts the expected value (so it fails on the reported wrong value, not on
   any error). Run it and see it fail for the reported reason. Record it in the plan:
   `repro: <test> | <command> | exit <n> | <SHA> | <the failing assertion's line>`. Its Test
   table row has `source: repro`. Never commit it red (_Checkpoints_ commits green slices).
2. **Can't reproduce** (it passes, or fails another way) → after checking the doc's environment
   and data, return `result: blocked`, `reason: cannot reproduce`, with what you tried. Never
   fix a bug you haven't seen.
3. **Root cause before the fix.** Trace from the failing assertion back to the first wrong
   value. Work one hypothesis at a time: state it, check it with a probe, a log line or a read
   of the code, keep it or drop it. Write `root cause: <file:line> — <why it is wrong>` and the
   dropped hypotheses in the plan's _Architecture & Design_. Three dropped hypotheses → return
   `result: blocked`, `reason: root cause not found`, with all three.
4. **Fix the cause, not the symptom:** no special case for the reported input. The class sweep
   (step 6) checks every sibling of the cause.
5. **The repro test goes green with its assertion unchanged.** At `risk: low` it and the class
   sweep's tests are the task's only new tests.

## Clarifications

Trigger: confusion, ambiguity, or a missing edge case during planning or implementation.

Do NOT guess. Pause your work and ask the orchestrator your exact question. Do NOT output a final
`result` yet. Wait for the orchestrator to consult `openconnect-ui-domain` and reply with the
clarification. Before resuming your work, append this clarification and any new instructions to
`docs/03-backlog/tasks/<phase>/<id>-log-plan.md` so the reviewer has the correct context.

## Final runs

Trigger: `mode: final-runs` (the orchestrator merged `origin/dev` into the task branch after
your build; you may be a different model from the build's implementer).

- **Read only** the task doc's front matter and the latest round log's _Commands run_. No plan, no
  code reading, no edits to code, tests or docs.
- Run the brief's step 5 final runs at HEAD on a clean tree.
- Every run passes → update the round log's _Commands run_ rows (command, exit, SHA), commit and
  push only the log, return `result: green`.
- Any run fails, or a stale check fails again → don't fix or retry it: return `result: blocked`
  with the command and the last lines of its output (the build implementer fixes it).

## Scaffolding an app

Trigger: an app the task needs is missing.

Each app has one gate, `make check` (run only by
`/run-full-gate` or a developer, never in the loop). If an app is missing but Section 9 says to
scaffold it, do so.
