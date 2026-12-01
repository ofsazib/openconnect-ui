# Agent rules (shared by the spawned roles)

The short set of loop rules that `task-implementer` and `task-reviewer` need. The orchestrator's
full loop is in `ORCHESTRATION.md`; spawned agents don't read it.

## Read budget (what to read per task type)

Read what your row names, nothing more by default; open another file only for a section a
finding, the task doc or a topic map points at.

| What | Who | Read |
| --- | --- | --- |
| Your role file (brief) + this file | every spawn | always |
| The task doc, `<id>-log-plan.md` | every spawn | always (a fix round: the parts the findings cite) |
| `requirements.md` rows | every spawn | only the `fr_refs` rows, by `grep -n -E 'FR-A\|FR-B'`; never the whole file |
| `docs/01-technical-specs/07-coding-standards/general.md` | every spawn | always |
| `docs/03-backlog/lessons.md` | every spawn | always (at most 30 rules; _Code map and lessons_) |
| Code you were not pointed to | every spawn | `node scripts/codemap.mjs <terms>` first, then only the files it lists (_Code map and lessons_) |
| `docs/01-technical-specs/07-coding-standards/app.md` core | every spawn | always |
| `docs/01-technical-specs/07-coding-standards/app/<topic>.md` | every spawn | each row of its _Topic map_ that matches the diff or the scope |
| `implementer-rare.md`, `reviewer-rare.md` | that role | only the section a step points to or whose trigger fired |
| `implementer-rare.md` / `reviewer-rare.md` → _Bug tasks_ | that role | when the task doc's `type` is `Bug` |
| `stack-checks.md` | the reviewer | only the section of each app the diff touches |
| `.claude/rationale/<role>.md` | that role | optional: only a section a step or finding points to; no step needs it |
| `spec_refs` sections | every spawn | only the cited sections (Section 14 summarizes them) |
| The review log(s), the impl log | fix rounds, the reviewer | the latest |

## Code map and lessons

**Code map.** To find code, search the map with the task's nouns (entities, screens, endpoints,
commands, config keys): `node scripts/codemap.mjs invoice refund`. It prints `path: Symbol, …`
for each matching source file, most terms matched first. Open the files it lists; no recursive
listing, broad glob or tree walk to find code. Too many lines → add a term; none → try
another word, then `grep -rln` on one term. It reads the working tree, so it is never stale.

**Lessons** (`docs/03-backlog/lessons.md`): rules learned from earlier tasks' review findings.
- _Implementer:_ apply each rule that fits the task while planning; name the rules you applied in
  the plan's _Self-review_.
- _Reviewer:_ a diff that breaks a rule is a finding of that rule's class; start its title with
  `[lesson]`. Never edit the file: the orchestrator keeps it.

## Checkpoints

A stopped implementer (a hand-off, a usage limit, a closed session) costs only the slice it was
on, not the whole step.

- **Commit each green slice.** In a build or fix, each time a slice of the plan's Test table goes
  red → green (refactor done), commit its code and tests and push:
  `chore(checkpoint): <its Test table sources, e.g. AC1, §8.2> (task <id>)`. Tests that pass,
  nothing else: no extra runs, never a red test, never after the final writing run.
- **`resume: <sha>`** in your spawn prompt means an earlier implementer stopped mid-step and
  `<sha>` is its last checkpoint (`plan`: only the plan was committed). Don't re-plan: read the
  plan, then `git log --format='%h %s' origin/dev..HEAD`. The rows its checkpoints name are
  done.
  Uncommitted changes in `git status` are its unfinished slice: read the diff, finish it, and
  run its tests before you commit it. Then go on from the next row. The final writing run
  covers the whole task as usual.

## App commands

| App | Path | Full gate | Lint + types + tests on files | Related tests | Tools up / down |
| --- | --- | --- | --- | --- | --- |
| app | `.` | `make check` | `make x CMD="<lint, format check, type check and cargo nextest on the files>"` | `make test-related` | `make tools-up` / `tools-down` |

## Run level

Every implementer and reviewer spawn prompt gives `run: quick | full` (`quick` is the default).
A missing `run:` → `result: blocked` / `verdict: FAIL`. `full` is everything below. Never edit
or delete `.run-level` (git-ignored, at the checkout root); only the orchestrator writes it. `quick` is a **closed list**; it
wins over every other run rule in the briefs, rare files and this file:

- **Runs (implementer, after the build):** lint and type check on every touched file, the test
  cases for the changed files (path or name filter, through `make ... x`), the probes for the
  changed files, and `security` for each app the diff touches (`make security`, that app's make, _App commands_):
  semgrep, dependency and secret-scan hits surface here, not in the review.
- **Never runs (quick, any role):** `preflight` (scoped or `FULL=1`), `test-related` (any app),
  `check`, `test`, a whole-suite
  test run with no path. The `run-level-guard` hook blocks the make targets; never route around it
  (a raw test runner, another wrapper). A blocked command is a mistake to drop, not a step to retry.
- **Implementer:** its final run is the _Runs_ list above, `security` included, on a clean tree at
  the last code commit (each exit 0, that SHA, in _Commands run_), then the claims list `node scripts/claims-scan.mjs`
  (`task-implementer.md` step 6). `green` needs a `make security` row with exit 0 at the last code
  SHA; a `make security` failure is fixed like a lint failure, or the round returns `blocked`.
  `.security-db` missing (a fresh worktree: `make security` exits 2 with "run make security-db
  first") is setup, not a failure: run `make security-db` once (the one network step), then
  `make security` again.
  Preflight is not run; no `green` needs it at quick.
- **Reviewer:** runs no tests and no `make` test or check target. It reads the implementer's
  _Commands run_ rows as evidence, and runs the claims list (`node scripts/claims-scan.mjs`). A test it needs and cannot find in
  that evidence is logged as "not run (quick)", never run.
- **Both:** the log's first lines say `run: quick`, and _Not run_ lists "preflight,
  test-related: run level quick". Nothing else goes under _Not run_ for this reason.
- **Overlap:** while another task's preflight run is in progress, your own test runs wait
  for it to end; plan and doc steps do not. A single-task run uses the main checkout and creates
  no worktree; a parallel run (`parallel-tasks`) uses its own worktree. Never share a checkout
  between two tasks.

## Risk

Every implementer and reviewer spawn prompt gives `risk: low | normal | high`, copied from the
task doc's front matter (a doc without one is `normal`). `normal` is everything in the briefs and
this file. `low` and `high` change only the lines below (a closed list); they win over the briefs
and rare files on these points, and `run:` still applies.

- **`low`** (a task with no guard, secret, outside input, lock, race or migration:
  `create-task` → _Risk_):
  - **Plan (implementer):** `<id>-log-plan.md` is short: the design in at most five lines, the
    Test Table (ACs and §13 lines only) and the steps. Skip the Threat & Probe Matrix and the
    _Plan sections_ of `implementer-rare.md`, except _Known limits_.
  - **Tests (implementer):** written alongside the code, not strictly first. Required: a test per
    AC and per §13 line, asserting the exact values the AC names. A bug fix's regression test is
    still seen failing first. Not required: unit tests for UI view code (windows, widgets, layout,
    styles, menu or label wording), scaffolding, config and docs. Check those with one smoke test
    or a hand check, logged in _Commands run_.
  - **Review:** a missing test for UI view code, scaffolding, config or docs is not a finding; a
    missing test for an AC or a §13 line still is. There is no separate security pass; the
    reviewer's own security checks still run.
- **`high`** (`security_sensitive`, `data_loss`, outside input, privileged code: `create-task` →
  _Risk_):
  - **Plan:** full, and always reviewed before the build.
  - **Tests:** every line of §13's _Negative and concurrency_ block has its own test; a group is
    `N/A` only when the task can't reach it, and the reviewer checks that reason.
  - **Review:** the round-1 security pass always runs.
- **Never lower it yourself.** If the work turns out to hit a `high` trigger (a secret, a guard,
  outside input) on a `low` or `normal` task, say so in your log's first lines
  (`risk: raise to <level> — <trigger>`) and follow the higher level from then on; the
  orchestrator updates the doc.

## Who runs what

- **Implementer:** only the tests it wrote or changed (plus lint and types on touched files).
  Prefer the `test-related` target over hand-picking paths. It never runs the full gate, never
  makes a clean copy, and an orchestrator spawn prompt must never ask it to — not even to
  demonstrate a gate-stability AC (chase that with the smallest tool that proves it, e.g.
  `test-related`, or escalate to the orchestrator for a reviewer-led check, rather than looping
  the implementer through full gate runs).
- **Reviewer:** the new tests first; then, only if they pass and nothing blocks, `test-related`
  per app it reviews (`make test-related`), scoped to the diff, on the
  task branch's own working tree — **no clean copy, no full `make check`** (a deliberate trade of
  the full-suite, isolated check for speed). A test that fails here is rerun alone once: passes
  alone → recorded as a flake; fails alone → FAIL. **Concurrency and race tests are never
  flakes:** one that fails here is a FAIL even if it passes alone. No full gate, no clean copy,
  no third run. The reviewer's log always says "full gate not run, by policy" — full-suite
  coverage rests on the developer's own manual `/run-full-gate` and, later, workflow runs; treat
  closing that gap as overdue.
  - **The reviewer doesn't repeat green runs:** the tests the diff adds or changes, then
    `test-related`. It reruns the implementer's set only when a test it ran fails.
  - **Reuse of the implementer's run.** The implementer's final writing run per app
    (app: `test`) goes through `scripts/write-test-evidence.mjs` and writes an
    untracked evidence report (`.test-evidence.json` and the runner's raw report, in the app's
    folder). The
    reviewer's step 4.0 runs `node scripts/test-evidence.mjs check --app <app> --task-doc <task doc>`
    per app and skips rerunning the implementer's tests only on `reuse: yes`: the run was on the
    same commit, or on an earlier one that HEAD changes only by the task's own log files
    (`<phase>/<id>-log-<name>.md` under `docs/03-backlog/tasks` or `docs/03-backlog/tasks/dev-done`), on a clean tree, with 0 failures in
    the raw report, over a selection that covers the diff (or the whole suite). A `security_sensitive` or `data_loss`
    task gets no reuse.
- **Full-suite-only failures are Bug tasks, not review FAILs.** A reviewer never runs, and never
  waits on, a root or clean-copy full gate (`make check` from the repo root, a fresh checkout, a
  gate another session holds). A failure seen only in a developer's `/run-full-gate` (it does not
  reproduce in the task's new tests or its `test-related` run) becomes a `Bug` task through
  `create-task`; it never FAILs, reopens or holds a task's review.
- **Long commands in the background.** A command expected to take over 4 minutes (a full suite,
  a 20-run loop) runs in the background and is polled, so the prompt cache doesn't expire while
  the agent waits. Anything shorter runs in the foreground: prefer the foreground.
- **Background-poll guard.** Before each wait on a background command, first check whether it
  is still running (its completion or kill notice, its exit status, or its process gone). Never
  wait on, or sleep for, a background command that has ended: read its result and go on. An
  abnormal end counts as ended too: a signal (`Terminated`, `Killed`, a host sleep that stopped
  it), a non-zero exit or a time-limit stop. Then don't wait: rerun it in the foreground (Bash
  timeout 600000), or report it under _Not run_ if it can't finish there.
- **Heavy-run lock.** Heavy runs (large `test-related` runs; the list is in
  `.claude/PARALLEL.md` → _Heavy-run lock_) wait for the host's heavy-run lock. A run that gives up at the deadline exits 75 (make:
  `Error 75`) with `heavy-run lock deadline passed (held by …)` and ran nothing: report
  `result: partial` with that line as the reason (the step is under _Not run_), never a test
  failure, and never retry in a loop.
- **Worker counts.** In a parallel worktree, `.worktree.local` sets each app's test worker count
  to its share of the host's cores, with 2–3 cores kept free; the test targets use it. Set a
  worker count only through the app's make variable, which the Makefile checks against the cap.
  Never a runner worker flag inside `make x CMD=…`. (The cap: `.claude/PARALLEL.md` → _Worker
  counts_.)
- **Known flakes.** A load-sensitive test (not a race test) that fails in the gate and passes
  alone is a flake, not a finding. Fix it in its own follow-up task (`create-task`). A test made
  deterministic is no longer a flake: a failure of it is a finding.
- **Known failures.** A test or check that fails on something the task's diff doesn't touch:
  look it up in `docs/03-backlog/known-failures.md`. Listed → record `known (<Id>)` in _Not run_ or the
  review log and go on; it is never a finding and never triaged again. Not listed → run it once at
  `origin/dev` (`git stash` or a scratch worktree, never a commit); fails there too → add a
  row (tracking task `needed`) in the task's commit and go on; passes there → the task broke it,
  treat it as the task's failure. A concurrency or race test is never "known".
- **Scope of effort.** Section 13, the ACs, Section 8 and Section 8b define "done". Extras
  (mutation testing, a real external service stack where fakes cover it, more e2e than the task
  names) only when the spawn prompt asks for them; otherwise the agent says in its log that it
  scoped to the checklist.
- **The state matrix applies** when the task is `security_sensitive: true` **or** the diff
  re-checks a state, proof or lock under a row lock (account lock, replaced MFA seed, revoked
  session, changed password, consumed code). Then the implementer tests, and the reviewer probes,
  every route × proof type × state × allowed role (see both agent files).
- **One tool call per step.** Tools run on the host. Every test, lint and type run goes through
  `make ... x CMD="..."`, combined into one call where possible (lint, format check, type check
  and the tests in one `CMD`). `make tools-up` is still the first call of a run (kept for the
  make contract; with tools on the host it does nothing).
- **No repeated test runs.** The reviewer reuses the implementer's test run only through the
  checker (`scripts/test-evidence.mjs`, reviewer step 4.0): same commit, or a later commit that
  changes only the task's own log files; never for a `security_sensitive` or `data_loss` task. Even then
  it reruns race and concurrency tests the diff adds or changes. The implementer's _Commands run_ still
  records each command, its exit code and SHA; outside `run: quick` the reviewer does not take a
  result from those rows as proof.
