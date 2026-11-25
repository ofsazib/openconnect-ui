# AI development guide

How we build OpenConnect UI with Claude Code: which skills and agents exist, what each one does,
and the exact steps for everyday work — planning an epic, creating a task, implementing it, QA, and
changing a requirement.

The detailed rules live in the files this guide links to. If this guide and one of those files
disagree, the file wins; fix this guide.

## 0. Getting started on a freshly seeded project

The workflow was seeded by keel from `.claude/keel.json`. Before the first feature:

1. **Run the walking skeleton.** One task per component, in `docs/03-backlog/tasks/p00-foundation/`:
   - **000.01** scaffolds the repo root (Rust native desktop / menu-bar app (macOS first): tray-icon + muda, eframe/egui windows, objc2 AppKit interop, security-framework Keychain, tokio; .app bundle, codesign + notarytool).
   Start a Claude session and say `Run task 000.01 following .claude/ORCHESTRATION.md.`
   When they are merged, every `make check` passes from a clean clone. Merge them before anything
   else: every later task builds on them.
2. **Put the specs in place.** The interface spec goes in `docs/00-requirements/01-interface-specs/`, the technical
   spec in `docs/01-technical-specs/01-architecture/`. Number each requirement as a row in the register
   (`docs/00-requirements/03-requirements/requirements.md`) and group the rows into epics in the roadmap (`docs/03-backlog/roadmap.md`).
   `/create-task` can draft the rows and epics with you.
3. **Plan the first epic** with 5.1, then create its tasks with `/create-task` (5.2).
4. **Upgrade the process later** with `/keel-upgrade`: it re-renders the workflow files from
   `.claude/keel.json` with the current keel and three-way merges your local edits (the last
   render is kept in `.keel/`). To change a setting (VCS, components, invariants, process
   switches), edit `.claude/keel.json` first, then run it. Review the diff like any other change.

## 1. Where things are

| What | Where |
| --- | --- |
| Requirements (locked) | `docs/00-requirements/01-interface-specs/` — highest `vN` wins |
| Requirements register (numbered FR / NFR rows, with status) | `docs/00-requirements/03-requirements/requirements.md` |
| Technical spec (how we build it) | `docs/01-technical-specs/01-architecture/` — highest `vNN` wins |
| Decisions (ADRs) | `docs/01-technical-specs/01-architecture/decisions/` |
| Coding standards and the test checklist | `docs/01-technical-specs/07-coding-standards/` (`general.md`, `app.md`) |
| Roadmap (epics) | `docs/03-backlog/roadmap.md` |
| Task docs and their logs | `docs/03-backlog/tasks/<phase>/` (open), `docs/03-backlog/tasks/dev-done/<phase>/` (done) |
| Map of the docs folder | `docs/README.md` |
| Project rules Claude always reads | `CLAUDE.md` |
| Skills, agents, orchestration, git hook | `.claude/` |

How they connect:

```text
interface spec ──► register rows (FR-…) ──► roadmap epic ──► task doc (fr_refs)
                                                              │
                          implementer ──► code + tests ──► reviewer ──► PR ──► dev ──► main (QA)
```

## 2. One-time setup

1. Install Claude Code and Node.js (the git hook is a Node script).
   Install each component's toolchain on the host as its README says (every tool version is
   pinned in the repo; `app` builds only on macOS).
   On macOS also run `brew install make`: the parallel `make check` needs GNU make 4+ and macOS
   ships 3.81 (on Windows, run the `make` targets from WSL). First time, each of these should pass:
   - `make check` — app
2. Clone the repo (`github.com/ofsazib/openconnect-ui`) and work from `dev`:
   `git checkout dev && git pull --ff-only`.
3. Optional: install and log in to `gh` so Claude can open PRs. Without it, Claude
   prints the PR link for you to open.
4. Open Claude Code in the repo root. `CLAUDE.md`, the skills, the agents and the hook load
   automatically — nothing to install per developer.

## 3. Rules everyone follows

- **Agents push only to `task/*` branches.** A hook blocks every other push, force-push and branch
  delete. Anything bound for `dev` outside a task branch is committed by Claude and
  **pushed by you**. Claude prints the command.
- **Merges.** After a review PASS the orchestrator merges the task PR into `dev`
  itself (docs-only tasks excepted, see 5.8). Claude never approves an PR. Humans merge
  `dev` → `main`.
- **The spec is the source of truth.** No work starts without a spec section behind it. New scope
  goes into the spec (or an ADR) first.
- **Every test case.** Section 13 of each task doc is the test checklist from
  `docs/01-technical-specs/07-coding-standards/general.md`; every line gets tests or `N/A — <reason>`.
- **No `Co-Authored-By:` lines** in commit messages. The seeded `.claude/settings.json` turns
  Claude Code's commit and PR attribution off (`"attribution"`); keep it off.
- **One task per Claude session.** Two developers can run two tasks in parallel if neither
  depends on the other.

## 4. Skills and agents

| Name | Kind | You call it? | What it does |
| --- | --- | --- | --- |
| `create-task` | skill (`/create-task`) | **Yes** | Writes a task doc: grills the idea, picks register rows, drafts every section, waits for your accept, then writes and commits it on the task's own branch. Also files QA bugs and applies requirement changes |
| `grilling` | skill (`/grilling`) | **Yes** | Asks one question at a time, each with a recommended answer, until the plan is settled. Used to break an epic into tasks, and inside `create-task` |
| Orchestrator | the main Claude session | **Yes** — by asking it to run a task | Follows `.claude/ORCHESTRATION.md`: branches, spawns the implementer and reviewer, loops up to 3 review rounds, opens the PR and merges it after a PASS |
| `task-implementer` | agent | No — the orchestrator spawns it | Plans, writes tests first, builds, runs `make check`, rebases, pushes the task branch, writes its round log |
| `task-reviewer` | agent | No — the orchestrator spawns it | Read-only judge. Re-runs the checks, checks the task doc, test checklist, register rows, invariants and standards, and returns PASS or FAIL |
| `parallel-tasks` | skill | **Yes** — `start <id>`, `task status`, `clean up <id>` | Starts tasks in their own git worktrees and background sessions, reports their progress, cleans them up (5.7) |

The implementer works test-first (red → green → refactor). If your personal Claude setup has a
`tdd` skill, it is used; the workflow doesn't need it.

## 5. Everyday workflows

### 5.1 Plan an epic

Do this once per epic, just before building it (not all epics up front).

1. Ask Claude:
   `/grilling Break epic P2 into tasks, starting from its rows in the requirements register.`
2. Answer the questions until you agree on a task list, its order and dependencies. Every register
   row for the epic must land in some task.
3. Create each task with 5.2.

### 5.2 Create a task

1. `git checkout dev && git pull --ff-only`. Claude cuts the task's own branch
   `task/<id>-<slug>` from `dev` once the id is picked; task writing never happens
   directly on `dev`.
2. Ask Claude: `/create-task <one sentence: what and why> (P2)`.
3. Claude reads the roadmap, spec and register, then grills you. Answer each question.
4. Claude shows the full draft. Reply with changes, or `accept`.
5. Claude writes `docs/03-backlog/tasks/<phase>/<id>-<slug>.md` with `status: Ready`, adds the id to the
   roadmap and the register rows, and commits on `task/<id>-<slug>` when you say "commit".
6. **You push the branch** (`git push origin task/<id>-<slug>`) to reserve the id. The task is
   buildable on that branch right away; the doc reaches `dev` with the task's own
   PR (no separate planning PR).

### 5.3 Implement a task

1. Make sure the task doc is `Ready` on its pushed task branch (or on `origin/dev`), and
   its `depends_on` tasks are merged.
2. Start a fresh Claude session and ask:
   `Run task 012 following .claude/ORCHESTRATION.md.`
3. Claude runs the loop on its own: branch `task/012-…` → implementer → reviewer → fix rounds if
   needed (max 3) → PR to `dev`. You don't need to step in unless it stops.
4. After a PASS it merges the PR into `dev` itself and sets the task and its
   register rows to `Merged to dev`. If it can't (a conflict, a failed re-check), it
   says why and leaves the PR for you to merge.
5. It ends with the PR link, whether it was merged, the verdict, the token usage per round
   (also saved in the task's `<id>-log-usage.md`) and a summary.
   If the task is `security_sensitive`, its PR title starts with `[security_sensitive]`
   and the description says what to review: a human does that review after the merge.
6. Test it on `dev`. If you merged the PR yourself, tell Claude
   `PR for task 012 is merged.` It sets `Merged to dev` on the task and the
   register rows, and commits. **You push:** `git push origin dev`.

If Claude stops with `Blocked`, read the newest log next to the task doc (`<id>-log-*.md`). Usual
causes: a gap in the task doc (fix it with `create-task` and rerun), a failing check it couldn't
fix, or a rebase conflict outside the task's scope.

**Resume after a session reset:** ask the same thing again (`Run task 012 …`). The orchestrator
finds the existing branch and logs and continues from the last step.

### 5.4 Promote to main and QA

1. Ask Claude: `List the tasks ready to promote from dev to main.` Paste the
   list into the `dev` → `main` PR description, and merge it.
2. Tell Claude: `dev was promoted to main.` It sets those tasks to `In QA`.
   You push `dev`.
3. QA tests on main:
   - **Pass** → tell Claude `QA passed for task 012`. The task becomes `Done`, its register rows
     `Verified`. You push `dev`.
   - **Fail** → `/create-task Bug: <what broke, where> in task 012`. This creates bug task
     `012.01` with `parent: 012`. It goes through 5.3 like any task. Task 012 stays `In QA` until
     its bugs are `Done`.

### 5.5 A requirement changes

Full rules: the register's _When a requirement changes_.

1. **Write the spec change first.** Usually as an **amendment** to the current version: add a row
   `A<n>` (date, change, why, sections) to its _Amendments to v&lt;N&gt;_ table and an
   "Amended (A<n>)" note at each changed section. Make a **new version** instead (copy to the next
   `vN` file, keep the old file, open with a _What changed since v&lt;N&gt;_ table) only for a
   round of stakeholder feedback, a change that reopens a key decision, or one that touches many
   sections. Claude can write either for you.
2. Commit it and push it to `dev`.
3. Ask Claude: `/create-task Requirement change: <what changed>, from interface spec <version> A<n>.`
4. Claude lists the affected register rows and tasks, and waits for your OK. Then:
   - not built yet → it edits the row and the `Ready` task doc;
   - already built → it marks the row `Changed` and writes a follow-up task `PPP.SS`;
   - task running right now → it leaves that task alone and plans a follow-up (unless the old
     behavior must never ship — then you decide whether to block it);
   - dropped → the row is marked `Removed`.
5. Claude logs the change in the register's _Change log_ and commits. You push `dev`.

### 5.6 A technical decision changes

- **Small, hard-to-reverse decision** → an ADR in `docs/01-technical-specs/01-architecture/decisions/`, 1–3 sentences. Only when it is
  hard to reverse, surprising, and a real trade-off.
- **Bigger change** → a new tech spec version: copy the newest `…-vNN.md` to the next number, add
  a _What changed since vNN_ table at the top, edit, commit, push. Tasks pick up the newest version
  on their own.
- If it changes what a requirement means, follow 5.5 too.

### 5.7 Run tasks in parallel (the coordinator session)

The main checkout's session that starts and watches task worktrees (the `parallel-tasks` skill) is
the coordinator. It can use a large share of all tokens, so keep it small:

- Say `start 012`, `task status` or `clean up 012`. Status comes from `bash scripts/task-status.sh`
  (one line per worktree: branch, status, round, last orch-log line), not from reading logs.
- After each start, status or clean-up exchange, start a fresh session (`/clear`): the next
  exchange needs none of the old context. The coordinator never reads `ORCHESTRATION.md`; the
  task sessions do.

### 5.8 Docs-only tasks

A task that changes only docs, agent or skill files skips the implement → review loop: one session
writes it directly, clears the claims list (`docs/01-technical-specs/07-coding-standards/general.md` → _Claims and guards_) and formats
the changed docs, and opens the PR. A human reviews it there; it is never auto-merged
(`.claude/ORCHESTRATION.md` → _Docs-only tasks skip the loop_).

## 6. Prompt cheat sheet

| I want to… | Say |
| --- | --- |
| Break an epic into tasks | `/grilling Break epic P3 into tasks from its register rows.` |
| Create a task | `/create-task <one sentence: what and why>` |
| File a QA bug | `/create-task Bug: <what broke, where, which task>` |
| Apply a requirement change | `/create-task Requirement change: <what>, from <spec version or ADR>.` |
| Build a task | `Run task 012 following .claude/ORCHESTRATION.md.` |
| Resume a task | `Run task 012 following .claude/ORCHESTRATION.md.` (same prompt) |
| Record a merge you did yourself | `PR for task 012 is merged.` |
| Prepare a promotion | `List the tasks ready to promote from dev to main.` |
| Record QA | `QA passed for task 012.` |
| See progress | `Which register rows for P2 are still Open or Planned?` |
| Check running tasks | `task status` (then `/clear`) |
| Upgrade the workflow files | `/keel-upgrade` |

## 7. Common mistakes

- **Asking Claude to push `dev` or force-push.** It can't — the hook blocks it. You do
  those.
- **Starting a task whose doc isn't pushed.** Push the task branch first; pre-flight checks the
  remote.
- **Creating a task without pulling first.** Two people pick the same id. Always pull, and push
  soon after creating.
- **Editing the register or roadmap by hand mid-task.** `create-task` and the orchestrator update
  them, with the task's own commits.
- **Changing scope in chat while a task runs.** Change the spec or task doc, and let a follow-up
  task carry it (5.5).
- **Adding features the spec doesn't have.** Put them in the spec (or an ADR) first, then the
  register, then a task.
- **Treating `blocked` as done.** A task is only ready for review when `make check` ran and
  passed.
