# Task development orchestration (local, doc-backed)

The reproducible driver logic for developing tasks tracked as local Markdown docs, with
`openconnect-ui-domain`, `task-implementer` and `task-reviewer` subagents. This survives a session reset: any orchestrator
(a fresh Claude Code session, or a teammate) can resume by following it.

There is no external tracker — the task id and its status live in the task doc's own frontmatter
(`docs/03-backlog/tasks/<phase>/<id>-<slug>.md`). Agents never approve and push only to `task/*`
branches.
The **orchestrator auto-merges** a task PR into `dev` after a PASS (step 6b), including
`security_sensitive` tasks. Those PRs carry `[security_sensitive]` in the title and human-review
instructions in the description, so a human does a security review on GitHub
(`github.com/ofsazib/openconnect-ui`) after the merge. Humans still open and merge `dev` → `main`.

## Branch flow

```text
task/<id>-<slug>  --PR-->  dev  --(developer tests)-->  PR  -->  main  --(QA)
   agents push here     orchestrator merges              humans open + merge
                        (security_sensitive: merged too, human reviews after)
```

- Task branches are cut from `dev`. Task PRs target `dev`.
- A human promotes `dev` → `main` with a pull request whose description lists the task ids it carries
  (see _Promotion_ in ORCHESTRATION-RARE.md), so QA can trace a bug to its task.
- **Agents push only to `task/*`.** Enforced by `.claude/hooks/git-guardrails.mjs` (blocks push
  to any other branch, force-push, branch deletion, merge/rebase outside `task/*`, `reset --hard`,
  `clean -f`, PR approve, and `gh api` merge). `gh pr merge` is allowed only from a `task/*`
  branch and never with `--delete-branch`. Use `git pull --ff-only` to sync `dev`.
- **Never rebase a pushed task branch** (that needs a force-push, which is blocked). When
  `origin/dev` has moved, the orchestrator runs `git merge origin/dev` on the task branch only
  when `node scripts/merge-recheck.mjs` says `merge-dev` (before a spawn: `--pre-review`, step 2; after
  a PASS: `--pre-mr`, step 6b and _Merge re-check_). The roadmap, the register and the component
  READMEs merge with `merge=union` (`.gitattributes`), so parallel tasks' added lines don't
  conflict; a line both sides edited is kept twice, so after each merge check those files' diff
  (`git diff <pre-merge HEAD> HEAD -- <file>`) for a doubled row and merge it by hand. Agents only `git pull --rebase origin task/<id>-<slug>` to put their own
  unpushed commits on top before `git push`.
- **New task docs** (and the spec amendments, register and roadmap edits that come with them) are
  committed on the task's **own branch** `task/<id>-<slug>`, cut from `dev` by `create-task`
  (Phase 4). The doc is `Ready` there, the task is buildable on that branch, and the doc reaches
  `dev` with the work in the task's own PR — there is no separate planning branch or planning PR.
  Pushing the task branch reserves the id (`create-task` checks
  `git ls-remote --heads origin 'task/<id>-*'` before picking one).
- Anything else that has to land on `dev` directly (a status update after merge) is committed
  locally by the agent and **pushed by a human**. The agent stops and prints the exact command.

## Roles

- **Orchestrator** — the main session. Owns pre-flight, branching, merging `origin/dev` into the
  task branch, every status change, the orchestration log, the implement/review loop, opening the
  PR after a PASS, merging it (step 6b), and escalation. Never writes production code, never
  approves a pull request.
- **openconnect-ui-domain** (`.claude/agents/openconnect-ui-domain.md`) — domain oracle. Resolves ambiguities in requirements, specs, or task docs when the implementer or reviewer is blocked by unclear instructions. Does not write code or plans.
- **task-implementer** (`.claude/agents/task-implementer.md`) — plans and builds. Analyzes requirements, writes the comprehensive plan (`<id>-log-plan.md`), finalizes API contracts, writes tests and implementation strictly following its plan. Updates docs, commits, pushes, and writes its log. On fix rounds, does class-level fix planning before building. Does **not** open the PR.
- **No whole-suite run in the loop.** The full suite
  runs only in `/run-full-gate` or a developer's own run.
- **task-reviewer** (`.claude/agents/task-reviewer.md`) — read-only judge. Runs the new tests,
  then `test-related` scoped to the diff (no full gate, no clean copy;
  see _Who runs what_), probes the claims, checks the branch against the task doc, the test
  checklist, the invariants, the coding standards and (when flagged) security. Writes its review
  log and returns a verdict.
- **Models:** every agent runs on **Opus**, except two closed cases on **Sonnet**: a _Final runs_
  implementer (step 4), and every reviewer of a `risk: low` task (_Risk_, below; its implementer
  stays on Opus). The agent files set `model: opus` in their frontmatter, and the orchestrator
  passes the model on each `Agent` call (`model: opus`, or `model: sonnet` for those two); a
  human's instruction for a run overrides this. The orchestrator session itself runs on Opus too: a
  parallel task is launched with `claude --bg --model opus` (`parallel-tasks` skill), and a
  single-session run is started by the human on Opus (`/model opus` first, since a machine's
  default model may be Sonnet).
- **Opus rate limits.** If an agent is stopped by a rate limit before it finishes, ask the human to wait for the reset. Do not fall back to another model unless instructed.

## Rare cases (read only when they happen)

These live in [ORCHESTRATION-RARE.md](ORCHESTRATION-RARE.md). Read the matching section when:

- **Usage hold** — the usage gate blocks a spawn or resume, or a human asks for a hold.
- **After the PR** — a human says a pull request merged, asks for a `dev` → `main` promotion, or reports a QA result.
- **Post-merge reviews** — a human reviews a merged PR (always for `security_sensitive`), or asks
  for a promotion.
- **Fixes found after the PR is open** — a review of an open PR finds problems to fix in the same PR.
- **Platform contract** — a gate step behaves differently on Windows, macOS or Linux.
- **Deferred (with triggers)** — before adding new process or tooling, to check what is already planned.

## Who runs what

The rules for which tests each role runs (implementer, reviewer, full gate, flakes, state
matrix, one tool call per step, no repeated runs) live in [AGENT-RULES.md](AGENT-RULES.md). The
orchestrator follows them too: a spawn prompt must never ask the implementer to run the full gate.

**Run level.** `quick` is the default for every task. It is `full` only when the human writes
`full` in the launch message; never pick `full` yourself. On `quick`:

1. Before the first spawn, write `quick <id>` to `.run-level` at the root of the checkout the
   agents run in (the task's worktree, or the main checkout). It is git-ignored and per checkout:
   never `.claude/state`, which every task worktree shares with the main checkout, so parallel
   tasks would overwrite each other's level. The `run-level-guard` hook then
   blocks the full-suite targets for every agent in that checkout. It does
   not block `test-related`: at quick those are skipped by
   the agent rules in `AGENT-RULES.md` → _Run level_ only.
2. Put `run: quick` in every implementer and reviewer spawn prompt, with the line "IMPORTANT (run:
   quick only): never run scoped or full preflight, any test baseline, or test-related for any app."
   under it. Log `run level: quick` in the orch log's _Decisions_. Agents follow `AGENT-RULES.md` →
   _Run level_.
3. Merge re-check (step 6b): no `test-related`, no preflight. Run the lint and type check and the
   test cases for the files the merged-in commits changed (the _Runs_ list in `AGENT-RULES.md`),
   `security` for each app the merged-in commits change (`make security`, exit 0;
   `.security-db` missing → `make security-db` once first, as `AGENT-RULES.md`'s _Implementer_
   item says), and the claims list; log
   "merge re-check: targeted tests + security, run level quick".
4. When the task ends (merged, STOP or handed back), delete `.run-level`, and tell
   the human: "run level quick: run `/run-full-gate` on `dev` soon".

`full` writes no file (delete a stale one) and puts `run: full` in the prompts. With no task
running there is no file, so a human's `/run-full-gate` is never blocked.

**Risk.** Each task doc's front matter has `risk: low | normal | high`, set by `create-task` →
_Risk_ from closed triggers. Read it at step 1 (no field, as in older docs → `normal`, the project's
`process.default_risk`; any other value → `normal`, logged). Put `risk: <value>` in every implementer and reviewer spawn prompt, in
the orch log's header line, and log `risk: <value>` in _Decisions_. `normal` is the loop as
written; `low` and `high` change only these steps (a closed list; the agents' side is
`AGENT-RULES.md` → _Risk_):

| Step | `low` | `normal` | `high` |
| --- | --- | --- | --- |
| Plan review (step 2) | skipped: `plan review: skipped (risk low)` | its trigger | always |
| Targeted security pass (step 4) | not spawned | its trigger | always, round 1 |
| Reviewer model (every mode) | Sonnet | Opus | Opus |
| Implementer model | Opus | Opus | Opus |
| Plan and test depth | short plan; tests alongside the code; no unit tests for UI view code, scaffolding, config or docs | as written | every _Negative and concurrency_ line tested |

Never lower `risk` yourself. When an agent's log says `risk: raise to <level> — <trigger>` (the
work hit a trigger the doc missed), set the field to that level in the task doc, log it in
_Decisions_, commit, and use the new level for every later spawn of the task; a step the old
level skipped is not redone (a missed plan review stays skipped), but the next review runs at the
new level, with the security pass when that level calls for one.

**Keep spawns small.** A spawned agent gets its role file (its brief), the spawn prompt and
`AGENT-RULES.md` (its _Read budget_ table says what else it reads). It never gets
`ORCHESTRATION.md`; don't point a spawn prompt at it, or at a `.claude/rationale/` file (the
briefs point to their own rare and rationale sections). Why a rule here exists:
[rationale/orchestration.md](rationale/orchestration.md) (optional).

**Docs-only tasks skip the loop.** A task whose Scope changes only docs, agent and skill files
(no application, infrastructure or test code) is written directly by the session that runs it, with no
implementer or reviewer spawn, and is reviewed by a human in its PR: the orchestrator keeps the
orch log, runs the claims list (`node scripts/claims-scan.mjs`) and Prettier on
the changed docs, and — when the diff touches `.claude/` or `scripts/` — `node --check` on every changed
`.mjs` and `bash -n` on every changed `.sh` (a failure blocks the PR; a rule that should
reach every project goes to keel via `/keel-harvest`), sets `status: In Review`, opens the PR and skips step 6b (no auto-merge). This rule wins over any auto-merge authorization
in a launch message: a docs-only task never runs step 6b.

## Acting on results (no idle turns)

- **Act at once.** When an agent returns `green` or a verdict, take the next step in the same turn.
  Never end a turn waiting for usage figures: a figure Claude Code hasn't reported yet goes in
  the usage log as `pending` (see _Usage log_).
- **Background-poll guard.** The orchestrator's own background commands (`wait-for-reset.mjs`,
  a long `make` it runs itself, `gh` polls) follow `AGENT-RULES.md` → _Background-poll guard_:
  before each wait, check whether the command already ended (its completion or kill notice, a
  non-zero exit, `Terminated`, `Killed`, a host sleep that stopped it); never wait on an ended
  command; rerun a killed one in the foreground.
- **Timestamps.** Every time written to a log (orch log _When_ and _Decisions_, `started:`) comes
  from `date +"%Y-%m-%d %H:%M"` (local time) run at that moment, never estimated or converted to
  UTC.

## Checkpoints (an implementer that stopped)

Implementers commit each green slice as `chore(checkpoint): <Test table sources> (task <id>)`
(`AGENT-RULES.md` → _Checkpoints_), so a stopped one costs only its current slice.

- **Still alive** (this session spawned it and can message it) → continue it with `SendMessage`,
  as always.
- **Otherwise** spawn a fresh implementer with the same fields plus `resume:`: the hash of the
  newest `chore(checkpoint)` commit after the plan commit
  (`git log --format=%h -1 --grep='^chore(checkpoint)' origin/dev..HEAD`), or `plan`
  when there is none. Leave uncommitted changes in place: the new implementer finishes and tests
  them.
- Log a timeline row `implementer resumed from <resume> (<why it stopped>)`.
- A second stop at the same checkpoint → escalate with both stops' reasons, as for `blocked`.

## Round size (fix rounds)

Before each fix round, the orchestrator reads the review log(s) and labels the round. It writes
the label into the spawn prompts (`size:`) and the reason into the orch log's _Decisions_. Round 1
is always `full`.

- **`small`** — all of these hold: at most 2 blocking findings, not counting `wording` or
  `process` findings (see _PASS with edits_); no new route, table, migration or Section 7
  contract change; and **no finding is about concurrency, locks, transactions, idempotency or a
  guard** (those stay `full`).
  `security_sensitive` tasks may have `small` rounds; code changes are allowed.
- **Test-only findings are `small`.** When every blocking finding says the code is right and only a
  permanent test is missing (the reviewer's probe passed), the round is `small` even if it is the
  same class as an earlier finding: resume the same implementer, no `approach: change`, and close
  it with a `scoped` re-review of those findings (a full round for one missing test is waste).
- **`full`** — anything else.
- **`wording` findings** (the reviewer tags them: the code is right, only a doc, comment or claim
  is false as written, and the reviewer gives the exact replacement text) never make a round
  `full` on their own.
- **`process` findings** (the reviewer tags them: the code and tests are right, only the loop's
  own evidence is missing or wrong, and the reviewer gives the exact command or the missing row).
  A closed list, nothing else is `process`:
  1. a branch behind `origin/dev` in a path `scripts/stale-paths.mjs` calls `matters` (dev moved
     after the step-4 `--pre-review` run);
  2. a check declared N/A without pasted proof;
  3. a command missing from the log evidence;
  4. the claims list not written up as `line | cleared by`;
  5. a log row or a status field missing or wrong.

  A finding that needs a code or test change is never `process`. `process` findings never make a
  round `full` or `small` on their own (only a red command's output can, see _PASS with edits_);
  a stale branch alone never does, since no command runs for it before step 6b.

**PASS with edits.** When every blocking finding of a review is `wording` or `process`, there is
no fix round. No implementer spawn and no re-review:

- **`wording`:** the orchestrator applies each replacement text as the reviewer wrote it, runs
  the claims list (`node scripts/claims-scan.mjs`) and Prettier on the changed docs, and
  commits (`docs(task): apply round <n> wording edits (task <id>)`). A replacement the claims list
  flags, or one that doesn't fit the text as it stands, makes the round a normal `small` round
  instead.
- **`process`:** the orchestrator closes each one itself, by its number in the list above: (1)
  nothing now: the round goes on as a PASS and step 6b's `--pre-mr` run decides whether `origin/dev`
  is merged (`merge-dev` merges it and runs the _Merge re-check_, whose FAIL is a fix round as in
  6b), so a stale branch alone costs no round; (2)–(3) runs the reviewer's command on the reviewed
  HEAD — only a command the loop already runs (`test-related`, `scripts/claims-scan.mjs`, read-only git); any other command makes the finding a
  normal one; (4) runs the claims list (`node scripts/claims-scan.mjs`) and writes each line as
  `line | cleared by`; (5) writes the missing row or corrects the wrong one (a status field: in the
  task doc, which only the orchestrator edits). Command output, rows and the claims write-up go in a
  new file `<id>-log-proc-r<n>.md` (the impl and review logs are append-only, never edited), then
  one commit (`docs(task): apply round <n> process fixes (task <id>)`).
- **Green → PASS.** When every edit fits, every command it ran is green and every claims line is
  cleared, the orchestrator adds a _Decisions_ row and treats the round as a PASS for step 6, with
  the reviewed HEAD as `pass_sha`. The review's timeline row gets _Result_ `PASS (wording applied)`
  when every blocking finding was `wording`, `PASS (edits applied)` when any was `process` — never
  `FAIL`, even though the reviewer's log says `verdict: FAIL`: nothing went back to the
  implementer. **Red → a fix round:** a command that fails, or a claims line it
  can't clear, makes the round a FAIL handled by step 5 with that output as the finding: `small`, or `full`
  when the output is one `small` excludes (concurrency, locks, transactions, idempotency, a
  guard); at `round == MAX_ROUNDS` → `status: Blocked`, escalate.

When a review has both `wording`/`process` findings and others, it is a normal fix round, sized
by its other findings; the orchestrator applies the `wording` and `process` fixes first, as
above, and the fix prompt's `review logs:` line adds `process fixes applied: <finding ids>,
<id>-log-proc-r<n>.md` so the implementer doesn't spend on them.

What changes for a `small` round:

- **Resume, don't respawn.** If this session's implementer from the previous round is still
  alive, continue it with `SendMessage` (round, size, review log path). It already holds the task
  doc, specs and plan, so it reads only the new review log. Spawn fresh (Opus, `mode: fix`) only
  if the session was restarted.
- **Short fix note**, not a re-plan, and only the evidence rows tied to the findings are refreshed
  (see the implementer file).
- **Scoped review, automatically.** Resume the same reviewer with `SendMessage` (or spawn one, Opus)
  with `mode: scoped` and `scope:` = the findings. No human approval is needed for this.
- **A scoped PASS that closes a `small` round opens the PR** (step 6). The PR body says
  "Last round: scoped review of a small fix." A scoped review a human asked for keeps the old rule.
- **Escape hatch:** if the implementer returns `result: partial` with `reason: needs full round`
  (the fix turned out bigger), relabel the round `full` and rerun it as a `full` round.

What a `full` fix round does:

- **Implementer: resume it by default.** Continue the previous implementer with `SendMessage`
  (round, size, review log path), with full fix planning. It already holds the task doc, specs,
  plan and its own code. Spawn a fresh Opus implementer (`mode: fix`) instead when any of these hold:
  - a blocking finding is the same class as a finding from an earlier round ("same class as
    r<n> F<m>") — the old approach failed, so a fresh agent takes a new one (not for a
    test-only finding, above);
  - the previous implementer's context passed about 150k tokens;
  - the previous implementer is gone (session restarted).
    Write which one was used, and why, in the orch log's _Decisions_. A fresh implementer's handoff
    is the review log(s) plus `<id>-log-plan.md`; no separate handoff note is written.
- **Reviewer: always fresh.** Spawn a fresh Opus reviewer, `mode: normal`. Never resume an
  earlier reviewer for a `full` round: a normal review must look at everything from scratch.
- **Only round 1 is open-ended.** From round 2 on, the reviewer still reads everything, but a
  new finding blocks only when it is one of the closed list in `reviewer-rare.md` (_Round 2 and
  later_ → _Blocking from round 2_); every other new finding is a non-blocking note, decided like any
  note (_defer_ to a task). From round 2, a new blocking finding comes only from that list:
  mostly what the fix left open or broke.

## Time

- **No time target.** Time is logged, never limited. Record the start time at step 1. Keep working
  until the task is merged, `Blocked`, or hits `MAX_ROUNDS`; elapsed time never pauses the loop.
  At hand-off, report the total time and the **slowest agent run** (agent, round, minutes).
- **No phase tables.** Agents keep no _Phase timing_ table; the usage log has each run's real
  duration. The orchestrator's timeline has a _Duration_ column. At hand-off it names the slowest
  agent run (from the usage log) in the usage log's _Total_ row and adds one row to
  `docs/03-backlog/process-metrics.md`.

## Spawn prompts

Copy these blocks into the `Agent` call. An agent whose prompt misses a field stops with
`result: blocked` / `verdict: FAIL` and says which field.

```text
openconnect-ui-domain
task: <id>
mode: clarify
question: <text>
```

```text
task-implementer
task: <id>            round: <n>
run: quick | full                                                  (Run level; quick unless the human said full)
risk: low | normal | high                                          (task doc front matter; normal when missing)
IMPORTANT (run: quick only): never run scoped or full preflight, any test baseline, or test-related for any app.
mode: build | fix
plan review: yes | no | passed <log> | fix <log>                   (build, round 1 only; step 2)
size: small | full                                                 (fix only)
review logs: <paths of the latest review log(s)>                 (fix only)
approach: change                                                   (fix only, when step 5's change-the-approach rule fired)
resume: <sha> | plan                                               (only when an earlier implementer stopped mid-step; _Checkpoints_)
```

```text
task-reviewer
task: <id>            branch: task/<id>-<slug>     round: <n>     base: origin/dev
run: quick | full                                                  (Run level; quick unless the human said full)
risk: low | normal | high                                          (task doc front matter; normal when missing)
IMPORTANT (run: quick only): never run scoped or full preflight, any test baseline, or test-related for any app.
mode: normal | scoped | security | merge | plan
scope: <exact findings to re-check | the merge commit>            (scoped and merge only; plan: on the re-check)
size: small | full                                                 (fix rounds only)
log: docs/03-backlog/tasks/<phase>/<id>-log-rev-r<n>[-sec|-merge].md
     (plan: <id>-log-rev-r1-plan.md, its re-check <id>-log-rev-r1-plan2.md)
```

## Task ids & status lifecycle

Task id is `NNN` (standalone) or `PPP.SS` (follow-up / QA bug of task `PPP`) — see `create-task`.
It flows through everything: branch `task/<id>-<slug>`, and logs flat next to the task doc in
`docs/03-backlog/tasks/<phase>/`: `<id>-log-orch.md` (orchestration), `<id>-log-imp-r<n>.md`
(implementer), `<id>-log-rev-r<n>[-sec|-merge].md` (reviewer; a plan review:
`<id>-log-rev-r1-plan[2].md`, step 2), `<id>-log-proc-r<n>.md` (process fixes,
_PASS with edits_), `<id>-log-usage.md` (usage). Every file
for an id starts with `<id>-` (never `<id>.` or `<id>_`), so a task's doc and logs sort together.

```text
Draft → Ready → In Progress → In Review → Merged to dev → In QA → Done
                  ↑    ↓
         Changes Requested        side states: Blocked, Cancelled
```

| Status | Meaning | Set by | Where it's committed |
| --- | --- | --- | --- |
| `Draft` | Doc saved but not yet accepted by its author | create-task | local only |
| `Ready` | Author accepted the doc; may be built | create-task, on the author's accept | the task's own branch |
| `In Progress` | An implementation round is running | orchestrator, before each implementer spawn | task branch |
| `Changes Requested` | Reviewer FAILed; another round will run | orchestrator | task branch |
| `In Review` | Reviewer PASSed; PR open (auto-merge pending, or waiting for a human) | orchestrator, before opening the PR | task branch |
| `Merged to dev` | PR merged (auto-merge, or a human if auto-merge was skipped) | orchestrator, just before `gh pr merge` (auto), or when the human says so | task branch (auto) / `dev` (human pushes) |
| `In QA` | Included in a `dev` → `main` promotion | orchestrator, when the human promotes | `dev` (human pushes) |
| `Done` | QA passed on `main` | orchestrator, when QA says so | `dev` (human pushes) |
| `Blocked` | Implementer blocked, or loop cap hit | orchestrator | task branch |
| `Cancelled` | Work dropped | human decision | wherever the doc lives |

Agents never edit status. QA failures never reopen a task: QA files a new `Bug` task `PPP.SS`
with `parent: PPP` through `create-task`.

## Orchestration log

One per task, `docs/03-backlog/tasks/<phase>/<id>-log-orch.md`, created at step 1, written and committed
by the orchestrator on the task branch, append-only. It is the index of the task:

```markdown
# <id> — orchestration log

task: <id> · branch: task/<id>-<slug> · security_sensitive: true|false · risk: low|normal|high · started: <date> · pr: <PR link, added at step 6>

## Timeline

| When             | Step | Agent (model, mode)                   | Result | Duration | Log                | Commit  | Note |
| ---------------- | ---- | ------------------------------------- | ------ | -------- | ------------------ | ------- | ---- |
| 2026-01-05 10:02 | 2    | task-implementer (Opus, build, fresh) | green  | 15m      | <id>-log-imp-r1.md | abc1234 |      |

## Decisions

- <when> — <decision> — <reason> (scoped review, extra pass, contract fix, Opus fallback, …)

## Related logs

- <links to every <id>-log-imp-_, <id>-log-rev-_, <id>-log-usage.md, and follow-up tasks' orch logs>
```

- One timeline row per event: pre-flight result, each spawn and its result, each status change,
  each `origin/dev` merge, PR opened, hand-off.
- A review closed by _PASS with edits_ is logged `PASS (wording applied)` or `PASS (edits
  applied)`, not `FAIL`; only a review that sends work back to the implementer is a `FAIL` row.
- **Plan review rows** (step 2), Step `2`: the implementer's stop is a row with
  _Result_ `plan` (its plan commit in _Commit_); the reviewer's is `task-reviewer (Opus, plan)`
  with _Result_ `plan review: PASS`, `plan review: PASS (with edits)` (only `wording` / `process`
  findings, applied) or `plan review: FAIL` (its log in _Log_); a task the trigger
  doesn't cover gets one `orchestrator` row with _Result_ `plan review: skipped (<reason>)`.
- On resume, read this file first: its last timeline row says where to continue. After a plan
  review row: `plan` → spawn the plan reviewer; `plan review: PASS` → spawn the implementer with
  `plan review: passed <log>`; the first `plan review: FAIL` → apply its `wording`
  findings, then spawn it with `plan review: fix <log> (normal: <ids>)` (step 2).
- Commit it together with the review logs and usage file (step 4) and at each status change.

## Per-task loop (one task at a time per developer session)

Several developers may run this loop in parallel on different tasks. One session runs one task.

**0. PRE-FLIGHT** (fail fast, before any work):

- Working tree clean. `git checkout dev && git pull --ff-only`.
- The task doc exists at `docs/03-backlog/tasks/<phase>/<id>-<slug>.md` with `status: Ready` on its own
  branch `origin/task/<id>-<slug>` (cut from `dev`; normally its only extra commits are the doc and
  its register/roadmap/spec edits), or on `origin/dev` for a doc that already reached `dev`. No
  planning PR is needed. (A `Draft` doc has not been accepted — stop.)
- Every id in `depends_on` is done enough: its status is `Merged to dev`, `In QA` or `Done`, **or**
  its `task/<dep>-*` branch is already merged into `origin/dev`
  (`git branch -r --merged origin/dev`). Look for the dependency's doc in
  `docs/03-backlog/tasks/*/<dep>-*.md` first, then in `docs/03-backlog/tasks/dev-done/*/<dep>-*.md`.
- **Open PR check (before any branch or spawn).** Run `git fetch origin`, then:
  1. `gh pr list --head "task/<id>-<slug>" --state open`, and
     `gh pr list --search "task <id>" --state open` in case the slug differs. If `gh` is
     missing or not authenticated, ask the human to check GitHub and wait. Never assume none.
  2. `git branch -r --list "origin/task/<id>-*"`, then read `status` in that branch's task doc
     (live path and `dev-done/*/`).
  3. PR open, or branch status `In Review` → **STOP**. Cut no branch, spawn no agent. Report the
     PR link, the round count and the newest verdict; ask the human to merge, request changes or
     close it.
  4. PR closed unmerged, or an unfinished loop (`In Progress`, `Changes Requested`, `Blocked`) →
     resume (next check).
- **Resume check:** the task branch exists from `create-task` on, so its existence alone means
  nothing. If it holds `<id>-log-orch.md` (or, for older tasks, any `<id>-log-*.md`), read it and
  continue from the last recorded step; a branch with only the `Ready` doc is a fresh start.

If pre-flight fails → STOP, report to the human. Do not spawn.

**1. BRANCH.** The doc's own branch: `git checkout task/<id>-<slug>` and `git merge origin/dev` if
`dev` moved. Only when the doc is on `origin/dev` and no task branch exists:
`git checkout -b task/<id>-<slug> dev`. `round = 1`.
Create `<id>-log-orch.md` (with `started: <date time>` — total time counts from here), set
`status: In Progress`, commit both, push. Run `make tools-up`.

**2. IMPLEMENT.** Before every implementer spawn or resume: run `node scripts/merge-recheck.mjs
--pre-review` (it fetches `origin`). `merge-dev` → `git merge origin/dev` on the task branch and
push (the lines after the verdict name the paths that matter); `continue` → no merge (a
`warning: stale branch` line goes in the timeline row). Exit 2 → fix the cause (no `origin/dev`,
a failed fetch, the Python the script needs missing) and rerun; never guess. Set `status: In Progress` on fix rounds.

- One implementer `mode: build` (round 1) or `fix`.

- **Plan review (round 1 only).** Before the first implementer
  spawn: `risk: low` → skipped; `risk: high` → it holds; `risk: normal` → check the trigger, a closed list: `estimate` ≥ 3; or the task doc (Sections 2, 4a, 4b,
  6, 8, 8b) names a lock, a concurrency case (a race, overlapping requests or jobs), or a
  selection / classification rule (a rule that sorts inputs or paths into kinds).
  `security_sensitive` alone does not trigger it (those tasks get the security pass at code
  review; on small bugs the plan phase costs more than the round it could save).
  Write which item fired, or that none did, in _Decisions_.
  - **No item holds, or the task is docs-only** (_Docs-only tasks skip the loop_) → one timeline
    row `plan review: skipped (<reason>)`, and round 1 runs as above with `plan review: no`.
  - **An item holds** → each round-1 implementer spawn carries
    `plan review: yes`. The implementer stops once `<id>-log-plan.md` is committed and pushed and returns `result: plan`. Spawn a fresh
    reviewer (Opus) with `mode: plan` and log `<id>-log-rev-r1-plan.md`. It reads the
    task doc and the plan, no code, and runs no tests (`reviewer-rare.md` → _Plan review_).
  - **PASS** → resume the same implementer (`SendMessage`) with `plan review: passed <log>`; it
    builds from the plan and the round continues at step 3.
  - **FAIL** → first apply every `wording` finding yourself, exactly as _PASS with edits_ below does,
    and commit (`docs(task): apply plan review wording (task <id>)`); then resume the same implementer with
    `plan review: fix <log> (normal: <ids>)`, naming only the findings left: it fixes the plan
    only (no code), commits, pushes
    and returns `result: plan` again. Resume the same reviewer (`SendMessage`) with
    `mode: plan`, `scope:` the findings (the applied wording ones included) and log
    `<id>-log-rev-r1-plan2.md`. PASS → as above. **A second FAIL** escalates only on need:
    - a finding needs a decision (it gives options, or its fix changes the spec, the contract
      in Section 7 or another task's behaviour) → set `status: Blocked`, commit + push, STOP and
      escalate to the human with both plan review logs;
    - every finding has a stated fix (_Fixed looks like_) and none needs a decision → no
      escalation and no third plan review: log `plan review: FAIL (fixes stated, build)`, apply the
      `wording` findings, resume the same implementer with `plan review: fix <log2>, then build`, and the round-1 code
      review checks each of those findings by id (don't wait on a human only to be told
      "apply the stated fixes").
  - **PASS with edits.** A plan review (first or re-check) whose only findings are `wording`
    (exact replacement text given) or `process` (_Round size_'s closed list) is not a FAIL: the
    orchestrator applies each replacement to the plan or task doc as written, closes each
    `process` item, logs a `plan review: PASS (with edits)` row, commits, and resumes the
    implementer with `plan review: passed <log>`. Only a FAIL with at least one normal finding
    counts toward the second-FAIL escalation (a wording-only re-check never escalates).
  - An agent that is gone (session restarted) is spawned fresh (Opus) with the same field; the
    orch log's last plan review row says which (_Orchestration log_).
  - A plan review is not a review round: `round` stays 1, it doesn't count toward `MAX_ROUNDS`,
    _Round size_ doesn't apply to it, and the status stays `In Progress`. Each run gets a usage
    row (_Mode_ `plan`) and a timeline row; commit the plan review log, usage and orch log at each
    plan verdict (`docs(task): plan review (task <id>)`) and push.
  - Step 4's review is unchanged (it still checks the build against the plan). Known limit: a
    defect that only shows in code (a missing test, a wrong exit code, a lock or writer the plan
    doesn't name) is still found there, not here.

- Fix rounds: first label the round `small` or `full` (see _Round size_). Both resume the previous
  implementer with `SendMessage` when it is still alive; a `full` round spawns a fresh one only
  in the cases listed there.
- **Mid-run questions:** If an implementer pauses mid-run to ask a question for `openconnect-ui-domain`, spawn `openconnect-ui-domain` with `mode: clarify` and the implementer's `question`. Once `openconnect-ui-domain` answers, reply to the implementer with the clarification so it can continue.

**3. READ THE RESULT.**

- `plan` → step 2's _Plan review_.
- The implementer returns `green` → go to 4.
- `partial` with `reason: origin/dev moved` (the implementer's stale check before its final runs found a stale
  branch) → `git merge origin/dev` (resolve inside the task's scope, else
  escalate), push, and run the _Final runs_ spawn as in step 4's _Stale check before the review_.
  Not an escalation.
- No result (the implementer ended without a `result:` line, was killed or stopped by a limit
  and can't be continued, or the session that spawned it is gone) → _Checkpoints_. Not an
  escalation.
- Any other `blocked` or `partial` → set `status: Blocked`, log it, commit + push, STOP, escalate.
  Never review a build whose checks didn't actually pass.

**4. REVIEW.** Spawn one reviewer, `mode: normal`. After a
`small` fix round, use `mode: scoped` instead, resuming the previous reviewer with `SendMessage`
when it is still alive (see _Round size_). Every `normal` review is a fresh reviewer.

- **Stale check before the review.** Run `node scripts/merge-recheck.mjs --pre-review` again (it and step 2's run are the only stale-branch checks). `continue` →
  spawn the reviewer. `merge-dev` → `git merge origin/dev`, push, then **Final runs**: spawn a fresh
  implementer on **Sonnet** with `mode: final-runs` (`implementer-rare.md` → _Final runs_: it only
  reruns step 5's final runs
  on the merged HEAD and reports). `green` → spawn the reviewer. `blocked` (a run failed after
  the merge) → resume the build implementer (`SendMessage`; fresh on Opus when it is gone) with
  the failing command and output to fix it, then read its result as in step 3.

- **Targeted security pass (round 1).** At `risk: high` always; at `risk: low` never (the main
  reviewer's own security checks cover it). At `risk: normal`, when the task makes outbound calls (HTTP, webhooks, cloud APIs),
  stores a secret, or adds or changes a guard, spawn one more fresh reviewer with
  `mode: security` in the same message as the round-1 review (log `<id>-log-rev-r1-sec.md`). Its
  findings join the round's; the round PASSes only when both PASS. Later rounds re-check its
  findings like any other (normal or scoped).

- Live path: read `verdict:` from each Agent result. Durable path: the newest
  `<id>-log-rev-r<n>*.md`. No parseable `verdict` → FAIL and re-run that review. Never guess PASS.
- Record usage and the timeline rows, then commit and push on the task branch:
  `git add docs/03-backlog/tasks/<phase>/<id>-log-rev-r<n>*.md docs/03-backlog/tasks/<phase>/<id>-log-usage.md docs/03-backlog/tasks/<phase>/<id>-log-orch.md && git commit -m "docs(task): review round <n> (task <id>)" && git push`.
- **Mid-run questions:** If a reviewer pauses mid-run to ask a question for `openconnect-ui-domain`, spawn `openconnect-ui-domain` with `mode: clarify` and the reviewer's `question`. Once `openconnect-ui-domain` answers, reply to the reviewer with the clarification so it can continue.

**5. VERDICT.**

- PASS → go to 6.
- Every blocking finding `wording` or `process` → _PASS with edits_ (see _Round size_), then 6
  (or a fix round when a `process` command is red).
- Any FAIL and `round < MAX_ROUNDS` (= 5) → set `status: Changes Requested`, add the round's
  timeline row (verdict and finding titles; the review log holds the rest), commit + push,
  `round += 1`, go to 2. The task doc gets no review history.
- **A failed guard changes the approach at once.** When a blocking finding is a bypass of a guard
  (the first one, not the second), or is the same class as a finding of an earlier round (other
  than a test-only finding, _Round size_), the next fix round is not a patch for the new shape. The fix prompt adds `approach: change`, and
  the implementer picks one before fixing (see its file): **safe by construction** (a type that
  only accepts allowed values, a lint rule on imports, a removed capability, a DB constraint;
  judge the resolved file, not the spelling) or **a closed list plus stated limits** (the AC and
  the docs narrowed to the shapes covered, the rest written where the claim is; the guard's
  default branch refuses everything not on the list, `general.md` → _Guards_ rule 5). A text or regex
  guard over source is never extended a second time. The fix closes the class app-wide (a shared helper, the theme, a lint rule) or
  names the task filed for the rest. Record the pick in _Decisions_; the next reviewer prompt
  names it. For a security guard (the reviewer's check k), a closed list also writes the
  remaining risk into the task doc and the PR's human-review section.
- **A class that survives an approach change goes to the human now.** When a blocking finding is
  the same class as one from a round that already ran with `approach: change`, don't spend
  another round on it: set `status: Blocked`, commit + push, STOP and escalate (as at
  `MAX_ROUNDS`) with two options: make the guard's default branch refuse (`general.md` →
  _Guards_ rule 5), or narrow the claim and write the class as a stated limit. Recommend the
  first unless it would refuse code the app already ships. The human's pick is the next fix
  round's brief; a scoped review of that class closes it.
- **Every note is decided.** At each verdict, each non-blocking note gets one _Decisions_ row:
  _defer_ (with the task id that carries it; a note with no task yet goes in the hand-off report
  as "needs a task") or _accept_ (with a reason). A note on a guard, a lock, a wait or a secret is
  never accepted silently: its reason also goes in the task doc's _Known limits_ (create one at
  the end of Section 8 if missing) and, for `security_sensitive`, in the PR's human-review
  section.
- Any FAIL and `round == MAX_ROUNDS` → set `status: Blocked`, commit + push, STOP, escalate with
  all logs. **No PR is opened.** If the human approves one more pass for named findings, record it
  in the task doc's round section and the orchestration log; that pass ends with a `scoped`
  review of exactly those findings plus the gate, and then step 6 still runs.
- **Scoped review.** When a human limits a review, spawn the reviewer with `mode: scoped` and the
  exact `scope`. Its verdict is `PASS (scoped)` or `FAIL`, and its log lists what was not
  re-reviewed. A scoped PASS is never a clean verdict: it never opens the PR and never replaces a
  normal review — **except** the scoped review that closes a `small` fix round (see _Round size_),
  whose PASS counts as the task's PASS for step 6.
  Before a scoped review, the fix log must show finding → class → sibling shapes checked.
- **Probe → permanent test.** A review finding marked `needs permanent test` carries the
  reviewer's probe code in the review log. Pass that log path to the implementer as usual. Before
  a scoped or normal review of a fix round, the plan's Test table must have a row for each such
  finding (`source` = the finding), and the review checks the test exists and passes. Each
  blocking finding's sibling table (at least 5 shapes) becomes parametrized tests the same way.

**6. OPEN THE PR** — only when the task has a PASS (a normal PASS, or the scoped PASS that
closed a `small` fix round) at a `pass_sha` equal to the branch HEAD's tree.

- Set `status: In Review` and update `docs/03-backlog/lessons.md` (_Lessons_), commit + push on the task branch.
- `gh pr create --head task/<id>-<slug> --base dev --title "<task title> (task <id>)" --body "<body>"`.
  For `security_sensitive: true`, the title is `[security_sensitive] <task title> (task <id>)`.
  If `gh` is missing or not authenticated, print the manual link instead:
  `https://github.com/ofsazib/openconnect-ui/compare/dev...task/<id>-<slug>?expand=1`
  and the body to paste.
- **Record the PR link** (from `gh pr create`'s output, or the URL the human gives after
  creating it by hand) in the orch log's header `pr:` field and in a "PR opened" timeline row,
  in `<id>-log-usage.md`'s first line, and later in `process-metrics.md`. Commit it with the
  archive commit below, or in a follow-up commit if the link is only known after it.
- PR body: task id + link to the task doc, one-paragraph summary, verdict and round count, a link
  to `<id>-log-orch.md`, a link to the plan's Test table, the usage and time totals,
  "Last round: scoped review of a small fix" when that applies, and — if
  `security_sensitive: true` — a first section **"Security-sensitive: human security review
  needed"** (the PR is auto-merged, so the review happens after the merge). It tells the human
  reviewer: (1) the PR is already merged to `dev`, or about to be; (2) what to review — Section 8b
  hostile shapes, the reviewer's security probes table (link the review log), auth/secret code paths in the diff; (3) what to check — no secrets in code or logs, authz, input validation; (4) how to record it — save the
  review as `docs/03-backlog/reviews/<PR number>.md` from that folder's template, each finding filed
  as a `Bug` task (`create-task`) or an accepted risk with a reason (or revert the merge on
  GitHub); `dev` → `main` waits while a filed security Bug is open (ORCHESTRATION-RARE.md →
  _Post-merge reviews_).
- **Archive on PR (same commit as `status: In Review`):** move the task doc and every
  `<id>-log-*.md` file from `docs/03-backlog/tasks/<phase>/` to `docs/03-backlog/tasks/dev-done/<phase>/`, where `<phase>` is
  `p<nn>-<kebab-case epic name>` from the doc's `epic:` line (e.g.
  `p00-foundation`), or `tooling` for `epic: none…` / `N/A…`; a bug `PPP.SS` goes
  next to its parent. Later status updates are edited in place there. Any lookup by task id
  (pre-flight, `create-task`) checks both `docs/03-backlog/tasks/*/` and
  `docs/03-backlog/tasks/dev-done/*/`.

**6b. AUTO-MERGE.** Runs right after step 6. **No full gate, no `/run-full-gate`, no extra test run
during the merge** — the developer runs `/run-full-gate` manually, when they choose.

- `security_sensitive: true` tasks are merged like any other. The human review instructions are
  already in the PR description (step 6); in the hand-off, flag the task as "merged, needs human
  security review".
- **Skip and leave the PR for a human** (report why, go to 7) when any of these hold:
  `gh` missing or not authenticated; the PR has conflicts or GitHub
  says it can't merge (approval rules, protected branch, failed workflow run).
- Otherwise: **after a PASS the branch is not brought up to date by default.**
  Run `node scripts/merge-recheck.mjs --pre-mr <pass_sha>` (it fetches `origin`):
  - `merge-as-is` → go on below; `origin/dev` is not merged in and no re-check runs. The combined
    tree is covered by `/run-full-gate` on `dev`, like every whole-suite concern.
  - `merge-dev` (a conflict, a review-class path changed on `dev`, or a GitHub merge method other
    than `merge`; the lines after it say which) → `git merge origin/dev` on the task branch,
    resolve conflicts inside the task's scope (else escalate), push, and run the _Merge re-check_
    (below). Its PASS restores the PASS at the new HEAD (the new `pass_sha`); then run 6b again
    from the top. A re-check FAIL is a normal fix round (step 5).
  - Exit 2 (a failed fetch, no `origin/dev`) → fix the cause and rerun; never guess.
    Never bypass a refusal (no `--force`, no API merge).
- Set `status: Merged to dev` in the task doc (at its `dev-done/<phase>/` path), update the `fr_refs`
  rows in the register (see _Requirements register_), add the "auto-merged" timeline row, commit + push on
  the task branch. Note that commit's SHA: `head=$(git rev-parse HEAD)`.
- Before the one try, wait (a few `gh pr view <number> --json headRefOid,mergeable` polls, seconds
  apart) until the PR shows `$head` as its `headRefOid` and `mergeable` is no longer `UNKNOWN`.
  Waiting is not a merge attempt; if it never settles, treat it as a refusal.
- **One try:** `gh pr merge <number> --merge --match-head-commit <head>` (from the task branch, no
  `--delete-branch`; `--match-head-commit` makes GitHub merge exactly the commit you pushed, or
  refuse). Never delete the branch.
- **On any refusal** (not mergeable, conflict, SHA mismatch, review or check rule, anything): exactly
  **one** commit sets `status: In Review` (and puts the `fr_refs` rows back), adds the timeline row
  "auto-merge refused (<reason>) — human merge", and is pushed. Then report and go to 7. No retry,
  no second merge attempt, no further status commits until the human says the PR merged (see
  _After the PR_ in ORCHESTRATION-RARE.md).
- On success: `git checkout dev && git pull --ff-only`, and confirm the task doc on `dev` reads
  `Merged to dev`.

**7. HAND OFF.** Run `make tools-down`. Add one row to
`docs/03-backlog/process-metrics.md` (its _Brief words_ note says which rows start their _Note_
with the brief sizes). For each `docs/03-backlog/known-failures.md` row whose tracking task is `needed`,
draft one task (`create-task`, `Bug`, one per root cause, not per test) and put its id in the row.
Report to the human: task id, branch, PR link, whether it
was auto-merged (or why not), verdict, rounds, usage and time totals, the slowest agent run, the
notes marked "needs a task", the lessons rows added or updated, summary.
Add the last timeline row. Stop. Do not approve or delete the branch.

**Commit messages:** each subject names the task id(s) the diff actually touches (not the parent's id
on a follow-up's branch) and says what changed.

## Merge re-check (after a PASS)

A merge of `origin/dev` after a PASS happens only on a `--pre-mr` `merge-dev` (step 6b). The
script decides what the PASS needs at the merged HEAD, from path names only:
`git fetch origin`, then `node scripts/merge-recheck.mjs <pass_sha> <pre-merge HEAD> <merge HEAD>`.
Line 1 is the verdict, then one `<path>: <verdict> (<reason>)` line per merged-in path; record the
verdict and the deciding paths in a timeline row. Exit 2 (bad args, no `origin/dev`) → fix and
rerun; never guess.

- **`none`** (closed list: `docs/*`, `.claude/*`, a `*.md` outside the component folders) → the PASS stands at the merged HEAD. No run.
- **`scripted`** (any other path: the default branch) → the orchestrator runs every `run:` line
  the script prints, on the merged tree, with no reviewer:, and the claims list
  (`node scripts/claims-scan.mjs origin/dev`). All pass → the PASS stands; a
  failure is a fix round (step 5).
- **`review`** (closed list) → a scoped merge review: a reviewer with `mode: merge` and
  `scope: <merge commit>` plus the script's `review` lines (resume the last reviewer when alive) checks the merge diff against
  the task: hooks and
  middleware, route matching, and runs `test-related` on the merged tree. Log
  the round's `-merge` review log (the `log:` field). Its PASS counts for step 6. The list:
  - a file the task's diff changes.

No reuse across a merge: a merge of `origin/dev` changes paths outside the task's
own log files, so `scripts/test-evidence.mjs` says `reuse: no` and every `scripted` re-check
reruns the `test-related` lines it prints.

## Lessons

`docs/03-backlog/lessons.md` turns review findings into rules every later spawn reads (`AGENT-RULES.md` →
_Code map and lessons_), so the same kind of mistake costs a fix round once, not in every task.
At step 6, from this task's review logs:

- **Which findings.** Each blocking finding a fix round fixed. Skip `[wording]` and `[process]`
  findings, findings a human waived, and findings that give no general rule (a typo, one wrong
  value).
- **Known class** (a row with the finding's class, or a `[lesson]` finding) → add the task id to
  its _Seen in_. A `[lesson]` finding means the rule did not stop it: make the rule plainer.
- **New class** → add a row: _Rule_ is an instruction an implementer can follow before writing
  code, at most 30 words, naming no file of this task ("Every list endpoint takes a page size
  capped by the server", not "fix `orders.py:40`"); _Class_ is the finding's class; _Seen in_ is
  the task id.
- **At 30 rows**, before adding, delete the row seen in the fewest tasks (the oldest among ties).
  Two rows for one class (parallel branches merged) → merge them into one.
- No finding qualifies → leave the file alone.

## Usage log

One file per task, `docs/03-backlog/tasks/<phase>/<id>-log-usage.md`, created at the first round. It holds
only the usage table plus the PR link line at the top; no
prose sections, notes or narrative (explanations go in the orch log's _Decisions_). After each
agent returns, add one row with the figures Claude Code reports for that run (tokens, tool uses,
duration):

```markdown
| Round | Agent            | Model | Mode     | Result | Tokens | Tool uses | Duration |
| ----- | ---------------- | ----- | -------- | ------ | ------ | --------- | -------- |
| 1     | task-implementer | Opus  | build    | green  | 41,200 | 22        | 6m 10s   |
| 1     | task-reviewer    | Opus  | normal   | FAIL   | 61,300 | 38        | 4m 02s   |
```

- Copy figures exactly, never estimate. A figure Claude Code hasn't reported when the row is
  written is `pending`; fill it in a later commit if it arrives, or leave it. Never wait for it
  (see _Acting on results_).
- Every agent run gets a row, including resumed, fresh, scoped and extra passes.
- The rows cover subagents only; `/cost` shows the whole session.
- At hand-off, add a **Total** row (with `slowest: <round> <agent> <min>` in its _Result_ cell) and put it in the PR body.

## Requirements register

- `docs/00-requirements/03-requirements/requirements.md`: in the same
  commit as each task status change, update the task's `fr_refs` rows. A row becomes
  `Implemented` when every task in its _Tasks_ cell is `Merged to dev` or later, and `Verified`
  when all of them are `Done`.

## Invariants of the process

- One task per developer session. Tasks run in parallel only when neither is in the other's
  `depends_on`.
- A task in the loop is never rescoped by a requirement change. It finishes on the old version
  and the change comes as a follow-up task. The exception is old behavior that must never ship
  (money, security, data loss): set `status: Blocked`, stop, and let the user decide.
- `blocked`/`partial` ≠ green. Never review or open a pull request for a task whose checks didn't run.
- Loop cap = 5 review rounds, then escalate; a class that survives an approach change escalates
  sooner.
- Append-only logs: every round adds new numbered files; nothing is edited or deleted.
  `<id>-log-usage.md` and `<id>-log-orch.md` only gain rows (a `pending` usage cell may be filled
  in).
- New rules apply to tasks started after they merge; a task already running finishes under the
  rules it started with.
- The implementer commits its impl log; the orchestrator commits review, process, usage and orch
  logs. All on the task branch.
- The orchestrator merges task PRs into `dev` (step 6b), `security_sensitive` ones included (a human
  reviews those after the merge); humans merge `dev` → `main`. Agents never approve and push only to `task/*`; a status update that
  can't ride the task branch is pushed by a human. The full gate is never run during the merge.
- The project invariants and the test checklist are enforced at both stages — the implementer
  builds to them, the reviewer FAILs the round if they're missing.

## Escalation triggers (STOP and hand back to the human)

- Pre-flight failure (dirty tree, doc missing or not `Ready`, unmet `depends_on`, or an open PR).
- An implementer returns `blocked`/`partial` (other than a contract fix the orchestrator can make
  from the task doc).
- Review loop hits `MAX_ROUNDS` without PASS.
- A merge conflict with `origin/dev` that can't be resolved inside the task's scope.
- Anything needing an approval, a failed or refused auto-merge, or a
  push to a shared branch.
