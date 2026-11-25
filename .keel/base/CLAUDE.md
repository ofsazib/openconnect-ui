# OpenConnect UI

A native macOS menu-bar app, written in Rust, that manages OpenConnect VPN connections for a single user: Profiles, Keychain-stored credentials, auto-reconnect and a privileged Helper that runs openconnect.

## Repo basics

- Branch flow: `task/<id>-<slug>` (cut from `dev`) → PR to `dev` → developer tests → PR
  `dev` → `main` → QA. Working branch is `dev`.
- Remote: GitHub (`github.com/ofsazib/openconnect-ui`); the CLI is `gh`.
- **Agents push only to `task/*` branches** and never approve, force-push or delete
  branches — enforced by `.claude/hooks/git-guardrails.mjs`.
  After a review PASS the orchestrator auto-merges the task PR into `dev` (`gh pr merge`, ORCHESTRATION.md), including
  `security_sensitive` tasks (title prefixed `[security_sensitive]`, description has human review
  instructions; a human reviews after the merge). No full gate runs during the merge; the
  developer runs `/run-full-gate` manually.
  New task docs are committed on their own task branch
  `task/<id>-<slug>` (cut from `dev`) and reach `dev` with the task's PR. Humans merge `dev` → `main`.
- Stack (per the technical spec, the highest `vNN` in `docs/01-technical-specs/01-architecture/`):
  - `app`: Rust native desktop / menu-bar app (macOS first): tray-icon + muda, eframe/egui windows, objc2 AppKit interop, security-framework Keychain, tokio; .app bundle, codesign + notarytool. Standards: `docs/01-technical-specs/07-coding-standards/app.md`.
- Layout:
  - `.` — `app` (native desktop app). `make check` is its gate; it runs on macOS with the host tools `README.md` lists. Signing,
    notarizing and publishing a release build are human-only.
  The walking-skeleton tasks (000.NN, one per component) build this layout. Check before assuming any other build/test command
  exists.
- Architecture: hexagonal (ports and adapters, state machine, message passing) — `docs/01-technical-specs/01-architecture/architecture.md`. New code follows it;
  a change to it needs an ADR.
- Specs: interface spec = highest `vN` in `docs/00-requirements/01-interface-specs/` (locked
  requirements); technical spec = highest `vNN` in `docs/01-technical-specs/01-architecture/`.
- Requirements register: `docs/00-requirements/03-requirements/requirements.md` — one numbered
  row (`FR-…` / `NFR-…`) per spec requirement, with epic, tasks and status. Tasks list the rows
  they deliver in `fr_refs`. The spec wins if a row disagrees with it.

## Coding standards

Before writing or reviewing code, read `docs/01-technical-specs/07-coding-standards/general.md`
plus the standards file of the component you're touching (`docs/01-technical-specs/07-coding-standards/app.md`). `general.md` also defines the
test checklist — what "all test cases, positive and negative" means for every task.

## Task workflow (docs, not an external tracker)

Tasks are local Markdown docs under `docs/03-backlog/tasks/` (open tasks in
`docs/03-backlog/tasks/<phase>/`, done ones in `docs/03-backlog/tasks/dev-done/<phase>/`; `<phase>`
is defined in `docs/03-backlog/roadmap.md`), grouped into epics in `docs/03-backlog/roadmap.md`.
Full loop — skill, agents, and orchestration logic — is in
[.claude/ORCHESTRATION.md](.claude/ORCHESTRATION.md) and `.claude/skills/create-task/`. Use the
`create-task` skill to write up new work, including QA bugs.
A task doc's Section 4c is the full spec of its menus and windows; the code always follows
`docs/01-technical-specs/07-coding-standards/app.md` and the existing code under `.`.
The step-by-step guide for people (planning an epic, creating and running tasks, QA, requirement changes) is
`docs/ai-development-guide.md`.
To run independent tasks in parallel, one per git worktree, use the
`parallel-tasks` skill; a session in a worktree also follows [.claude/PARALLEL.md](.claude/PARALLEL.md).

## Shared rules (all agents)

Invariants, terminology and working conventions are in `AGENTS.md`, shared with other coding agents:

@AGENTS.md
