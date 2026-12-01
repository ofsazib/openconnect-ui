---
name: create-task
description: Draft a fully-specified OpenConnect UI task (Story, Task, Bug, Spike) as a Markdown file under docs/03-backlog/tasks/<phase>/ — no Jira, no tracker. Covers app. Also how QA files a bug against a task, and how a changed requirement flows into the register and follow-up tasks. Use when the user wants to "create a task", "write a task doc", "file a bug", "spec out" a unit of work, plan the next task from the roadmap, or apply a requirement change.
---

# Create Task

Turn a one-line idea into a fully-specified **task document** at `docs/03-backlog/tasks/<phase>/`. Output
is one Markdown file per task, committed locally on **its own task branch** `task/<id>-<slug>`,
cut from `dev` (never directly on `dev`). The doc is `Ready` there and reaches `dev` with the work
in the task's own PR — there is no planning branch and no planning PR. Pushing the branch reserves
the id. Pre-flight (ORCHESTRATION.md step 0) checks the doc is `Ready` on that branch. No external
services.

**Size:** a story is at most 5 points; a tooling task is split by mechanism (one script, hook or lint rule per task), not bundled.

## Process — 5 phases

### Phase 0 — Sync

`git fetch origin`, `git checkout dev && git pull --ff-only`. The task branch itself is cut in
Phase 4, once the id and slug are known. Fetch again right before picking an id (Phase 4), so two
developers don't take the same number.

### Phase 1 — Context

1. Ask the user for **one sentence**: what are we building and why. (For a QA bug: what broke,
   where, and which task delivered it.)
2. Read `docs/03-backlog/roadmap.md` and find the epic this belongs to. If it fits no epic, say so
   and ask whether to add one.
3. Read the relevant spec sections: the interface spec (highest `vN` in
   `docs/00-requirements/01-interface-specs/`) and the technical spec
   (highest `vNN` in `docs/01-technical-specs/01-architecture/`). Note the exact sections — they
   become `spec_refs`. Use the spec's terms (Profile, Agent, Helper, Session cookie, Tunnel, Connection state, Reconnect policy, Trusted network, Server fingerprint…); never invent new ones.
4. Read the requirements register (`docs/00-requirements/03-requirements/requirements.md`) and
   pick the FR / NFR rows this task delivers — they become `fr_refs`. Check the register's _Spec
   gaps and conflicts_ table for any gap on those rows; settle it in the grilling step. If part of
   the scope matches no row, stop and ask the user: either it is out of scope, or the spec (or an
   ADR) must cover it first and a row is added.
5. **Grill the idea (mandatory).** Invoke the `grilling` skill: one question at a time, each with
   a recommended answer, until you and the user share the same picture. Don't draft before this
   settles.
6. **Grill the UI** (a task that adds or changes a window or menu). The task doc is the
   only UI spec the implementer gets, and it is written in words: no mockup or picture is
   needed. Ask, inside the same grilling, about whatever the spec and the
   app's existing windows don't already settle, one question at a time, each with a
   recommended answer taken from the nearest existing window and the standards. The answers
   must settle this closed list (the _UI description_ in Section 4c):
   1. **Entry and exit:** how the user gets there (menu item, button, link, shortcut) and where
      each way out leads.
   2. **Layout:** the regions from top to bottom (and left to right), and what each holds.
   3. **Elements:** each control's type (button, text field, select, table, list, toggle…), its
      exact label and placeholder, its default, its validation messages, and a list's columns
      and default sort.
   4. **Actions:** what each button or row click does, whether it asks for confirmation (and the
      wording), the success and failure messages, and where the user lands after.
   5. **States:** the wording of loading, empty (first run and no results), error and
      read-only.
   6. **Sizes:** a window's minimum size and what happens when it is resized.
   7. **Content limits:** the longest realistic value of each text (truncated or wrapped), zero
      items, and many items (paging or scrolling).
   8. **Keyboard:** the tab order, the default and cancel keys, and the shortcuts.

   Skip a question the spec or an existing window already answers, and name that source in
   the description instead. Ask only what changes the build; never ask about pixels, fonts or
   colours, which come from the theme's tokens.

### Phase 2 — Duplicate check

Search `docs/03-backlog/tasks/*/`, the roadmap, and remote branches (`git ls-remote --heads origin 'task/*'`)
for the same topic. If a near-duplicate exists, show it (id + title + status) and ask whether this
is the same work. Don't continue until the user confirms it's distinct.

### Phase 3 — Draft in plan mode & get acceptance

Draft **every section** of the template, then present the whole draft for acceptance — through
`ExitPlanMode` if plan mode is active, otherwise as a preview in chat. Ask: _"Review each section
and tell me what to change, or say 'accept'."_ Iterate until the user accepts. Nothing is written
to disk before that. Drafting rules:

- **Type:** Story / Task / Bug / Spike. **Title:** `[Area] <action + object>`, Area one of `Desktop`, `Bug`, `Spike` — e.g. `[Desktop] <menu item or window> for <action>`. **Priority:** P1–P4. Confirm all three.
- **`depends_on`:** the task ids that must be merged to `dev` first. Every task depends,
  directly or through another task, on the walking-skeleton task of each component it touches (`000.NN`).
- **`spec_refs`:** every spec section and decision id (e.g. `§6.2`, `L5`, `tech §7`) the task
  must honor.
- **`fr_refs`:** the register rows this task delivers (e.g. `[FR-<AREA>-013, FR-<AREA>-014]`). Every
  row gets at least one Acceptance Criterion. If the task delivers only part of a row (API only,
  UI only), Section 5 says which part. May be empty only for scaffolding, infra-only work or a
  Spike — say why. A Bug copies its parent's rows that it fixes.
- **`security_sensitive`:** `true` only when the task adds or changes one of: a guard (auth,
  tenant or cross-tenant filter, input or header filter, session, MFA, reset or key check);
  credentials or secrets (passwords, tokens, API keys, storage credentials, webhook signing, key
  management); an outbound call (HTTP, webhooks, cloud APIs). A UI over existing endpoints and test-only work are `false`. Say
  which trigger applied.
- **`data_loss`:** `true` for destructive tooling or operations (deleting tenants, stacks, worktrees,
  rows in bulk, volumes). Its destructive paths are probed like security by the reviewer:
  Section 8b lists what must never be removed.
- **`risk` (Risk rule).** It sets how deep the plan, the tests and the review go
  (`ORCHESTRATION.md` → _Risk_, `AGENT-RULES.md` → _Risk_). Decide it after the sections it reads
  are drafted, from these closed lists, and say which trigger applied:
  - **`high`** when any holds: `security_sensitive: true`; `data_loss: true`; the task adds or changes a guard,
    a credential or secret, or code that parses input from outside the app (files, network
    responses, IPC messages, command-line arguments, pasted text); it changes a privileged helper, its IPC
    or a keychain item.
  - **`low`** only when every one holds: `estimate` is 1 or 2; no `high` trigger; Sections 8 and
    8b name no guard, lock, concurrency case or migration; the change
    is UI view code, scaffolding, config, docs, or core logic with no shared mutable state.
  - **`normal`**: everything else.

  The user may raise it, never lower it below what the rule gives. When unsure between two
  levels, pick the higher.
- **Tests — cover every case, positive and negative** (`docs/01-technical-specs/07-coding-standards/general.md` → test checklist). Section 13 is a dynamic checklist prepared according to task requirements. You do not need to keep a fixed checklist, but you must ensure that relevant validation, auth, and security cases aren't dropped. Write concrete Given/When/Then cases for the scenarios that apply to the task. Only a Spike may write `Testing skipped — <reason>`.
  **Negative and concurrency lines (required).** Section 13 has a _Negative and concurrency_ block
  with one Given/When/Then line for each of these that applies, or `N/A — <reason>` for the whole
  group. A closed list:
  1. **Refusals:** one test per refused shape for each guard in Section 8b, and one per refusal
     an AC states (wrong role, invalid input, missing or foreign id, over a cap);
  2. **State transitions:** each (state, event) pair the ACs mention, including "already
     running" / "already pending" / "already done";
  3. **Races:** a two-caller race for each piece of shared mutable state the task writes (a row,
     a counter, a file, a cache, an in-memory map): both start, the outcome the AC names holds;
  4. **Secrets:** a test that each type holding a secret (token, key, password) prints redacted
     in its Debug / string form and in the logs;
  5. **Error paths:** each error path named in the ACs or in Section 8 _Known limits_.

  Reviewers keep asking for these as "needs a permanent test"; listing them here saves a plan round.

  **Depth by `risk`.** `normal`: as above. `low`: Section 13 lists only the lines that cover an AC
  (happy path first, then each refusal or error path an AC states); no boundary matrices; UI view
  code, scaffolding, config and docs get one smoke or hand-check line instead of unit tests; the
  _Negative and concurrency_ groups the Risk rule excludes are `N/A — risk low`. `high`: every
  group of the block is filled, and `N/A` only for a group the task can't reach, with the reason.
- **Bug (from QA):** id is a follow-up of the task that delivered the feature (see numbering),
  `parent:` set, and the doc includes steps to reproduce, expected vs actual, and the
  environment (`main`). If no single parent can be named, use a standalone id and leave
  `parent` empty.
- **Hostile shapes (Section 8b) — mandatory when `security_sensitive: true` or
  `data_loss: true`.** List the inputs, callers and query or request shapes the guard must
  refuse — not only the happy path it must allow (e.g. for a tenant guard: raw SQL, bulk DML,
  joins, relationship moves, another tenant's id; for an auth check: wrong surface, wrong method,
  trailing slash, missing vs existing id). Input shapes a shared hostile-input corpus already
  holds (where a component's standards name one) are named by group, not re-listed; 8b lists only
  shapes beyond them. Each line maps to a
  Section 13 test. An absolute promise ("never leaks", "fails closed") is only written if
  Section 8b says how it is attacked. **Per guard:**
  - a **threat-model line** (what it protects against, and what it doesn't);
  - a **closed allow-list** of what passes, with a test that an unknown construct is refused;
    the AC says the guard's default branch refuses whatever the list doesn't match
    (`general.md` → _Guards_);
  - the **mechanism** in Section 4c, picked by `general.md` → _Claims and guards_ (by
    construction first, else a parsed check; never a regex over source). An AC that promises a
    guard names that mechanism.
  - Guard and tooling tasks give the closed list of shapes in the AC itself.
- **Interactions (Section 9b).** Name what already-merged tasks built that this one touches:
  shared hooks and middleware (order matters), savepoints and transactions, route matching,
  test helpers, generated types. Each line maps to a test or a review probe.
- **Consistency pass.** Before acceptance, read Sections 10 and 11 against the ACs and the
  standards: QA notes, return values and contracts must match what the ACs say (a QA note that
  contradicts an AC becomes a false bug report later). Also:
  - every refusal, state pair, race and error path in Sections 6, 8 and 8b has a Section 13 line
    (the _Negative and concurrency_ block);
  - each window or menu the task adds or changes has a _UI description_ that answers all
    eight UI questions (or names the source that does); every element has its exact wording; and
    every action with a visible outcome has an AC or a Section 13 line;
  - `risk` matches the Risk rule against the final draft: no `high` trigger missed, and `low`
    only when every `low` condition still holds;
  - code suggested in Sections 4c or 10 is marked "non-binding: the implementer may choose
    another shape that meets the ACs";
  - every refusal, state pair, race and error path in Sections 6, 8 and 8b has a Section 13 line;
- **Enforceable ACs.** ACs follow `general.md` → _Claims and guards_ → _Claims_: a closed list
  of what the mechanism covers, the mechanism and the layer it works at named, never "any form"
  or "every file" unless the mechanism holds it by construction. Ask "how will a reviewer break
  this?" before acceptance, not in review.

Check the test checklist one last time right before Phase 4.

### Phase 4 — Write, commit, hand off the push

1. `git fetch origin` again, then pick the id (below). Before taking it, check no branch holds it:
   `git ls-remote --heads origin 'task/<id>-*'` must print nothing.
2. Slugify the title (lowercase kebab-case, no `[Area]`), then cut the branch:
   `git checkout -b task/<id>-<slug> origin/dev`.
3. Write `docs/03-backlog/tasks/<phase>/<id>-<slug>.md` from the template with **`status: Ready`**
   (the user's acceptance is the sign-off). `<phase>` is the epic's phase id from the roadmap
   epic table (e.g. `p00-foundation`), or `tooling` for `epic: none…` /
   `N/A…`; a bug `PPP.SS` goes in its parent's folder. Add the task id under its epic in
   `docs/03-backlog/roadmap.md`. In the requirements register, add the task id to the _Tasks_
   cell of every row in `fr_refs`, and set `Open` rows to `Planned`. If grilling settled a row in
   the _Spec gaps and conflicts_ table, mark it **Resolved (task <id>)**.
4. Commit them on `task/<id>-<slug>`: `docs(task): add task <id> — <title>`. Don't push unless
   the user asks; the hook allows pushes to `task/*` only.
5. Print: `Created: docs/03-backlog/tasks/<phase>/<id>-<slug>.md — <title>`, then
   **"Run `git push origin task/<id>-<slug>` to reserve task <id>. The task is buildable on that
   branch now; the doc reaches `dev` with the task's PR."** Several tasks planned in one session
   each get their own branch (`git checkout dev` between them).

If scope changes later during the build, update the task doc and note the change inline. Never
build out-of-scope work silently. Review rounds are never appended to the task doc: they live in
the review logs and the orch log.

### Requirement change path

Use this when the user brings a change to an existing requirement (a new spec version, an ADR, a
client decision). It follows the register's _When a requirement changes_ section.

1. **Source check.** Confirm the change is in the spec — an amendment row `A<n>` in the current
   version, or a new version — or in an ADR. If it isn't yet, write it first (the register's
   _When a requirement changes_ says which kind: an amendment unless it's a client feedback
   round, reopens a recorded decision, or touches many sections), and show it to the user.
2. **Impact.** List the affected register rows, each row's tasks and their statuses. Show the list
   to the user before changing anything.
3. **Per row**, following the register's table:
   - Not built, task `Ready` → edit the row and the task doc (Sections 5, 6, 13 and `spec_refs`).
   - Task running (`In Progress`, `Changes Requested`, `In Review`) → leave it. Plan a follow-up,
     unless the old behavior must never ship: then tell the user, who decides whether to block or
     cancel it.
   - Built (`Merged to dev`, `In QA`, `Done`) → set the row to `Changed` and draft a follow-up
     task `PPP.SS` with `parent: PPP` through the normal phases. The row goes to `Planned` once
     the follow-up is written.
   - Dropped → strike the row's text, set `Removed`; if built, a follow-up task removes the code.
4. **Log** one line in the register's _Change log_. Commit the row edits, task doc edits and the
   log on the branch of the task they belong to: a new follow-up task's own branch
   `task/<PPP.SS>-<slug>` (cut from `dev` as in Phase 4), or the existing branch of a `Ready` task
   whose doc changed: `docs(req): <rows> — <change> (<source>)`. Don't push.

### Task id numbering

- **Standalone / micro-task** → `NNN`, `NNN.SS`, `NNN.SS.SS`: base features use `NNN` (zero-padded
  to 3 digits; `000.NN` are the walking-skeleton tasks). Micro-tasks (split by stack or logical chunks)
  append a number (e.g. `011.01`, `011.02`, `011.01.01`).
  Also check `git ls-remote --heads origin 'task/<id>-*'` so an id held by a pushed task branch
  (doc not yet on `dev`) isn't reused.
- **Follow-up / QA bug of task `PPP`** → `PPP.SS`: highest `PPP.SS` + 1 across
  `docs/03-backlog/tasks/*/`, `docs/03-backlog/tasks/dev-done/*/` and the pushed task branches
  (`git ls-remote --heads origin 'task/PPP.*'`), `SS` zero-padded to 2 digits,
  starting at `01`. Append a number if splitting into micro-tasks (e.g. `011.02.01`).
- The id flows everywhere: file, branch `task/<id>-<slug>`, logs sitting flat next to the doc in
  `docs/03-backlog/tasks/<phase>/`: `<id>-log-imp-r<n>.md`, `<id>-log-rev-r<n>.md`, `<id>-log-usage.md`.

### Status lifecycle

`Draft` → `Ready` → `In Progress` → `In Review` → `Merged to dev` → `In QA` → `Done`, plus
`Changes Requested`, `Blocked`, `Cancelled`. create-task writes `Ready` on acceptance (or `Draft`
if the user wants to save an unfinished doc). Who sets the rest: see
[ORCHESTRATION.md](../../ORCHESTRATION.md).

## Template

Fill every section exactly as named below (do NOT rename `1. Objective` to `Goal`, or `2. Scope` to `Context`). Use `[N/A — reason]` where a section genuinely doesn't apply. No emojis in
headings.

```markdown
---
task: <id> # NNN (standalone) or PPP.SS (follow-up / bug)
title: <[Area] action + object>
type: Story | Task | Bug | Spike
priority: P1 | P2 | P3 | P4
status: Ready # see ORCHESTRATION.md for the full lifecycle
epic: <roadmap epic, e.g. Foundation>
parent: <PPP or empty> # set for follow-ups and QA bugs
depends_on: [] # task ids that must be merged to dev first
spec_refs: [] # e.g. [§6.2, §8.4, L5, tech §7]
adr_refs: [] # related ADRs included in the task
fr_refs: [] # register rows delivered, e.g. [FR-<AREA>-002, FR-<AREA>-003]
security_sensitive: false # true only for a new/changed guard, credentials or secrets, outbound calls, a privileged helper or its IPC, a keychain item
data_loss: false # true for destructive tooling or operations
estimate: <1 | 2 | 3 | 5 | 8 | 13>
risk: normal # low | normal | high, from the Risk rule (Phase 3); sets plan, test and review depth
created: <YYYY-MM-DD>
---

# <id> — <[Area] action + object>

## 1. Objective

<1–3 sentences: what we're building and why.>

## 2. Scope

- <what IS included>

## 3. Out of Scope

- <what is explicitly excluded, to prevent scope creep>

## 4c. Technical Requirements — Desktop

- Design reference: <the reference window or menu this follows; or "none">
- UI description: <in words, from the Phase 1 UI questions: in full when there is no reference,
  else only what differs from it>
  - Entry and exit: <menu item, shortcut or tray click that opens it; how it closes and where
    focus goes>
  - Layout: <the menu as a tree, or the window's regions top to bottom, and what each holds>
  - Elements: <per control: type, exact label, default, validation messages>
  - Actions: <per menu item or button: what happens, confirmation wording, success and failure
    messages or notifications>
  - Sizes: <minimum window size; what happens on resize>
  - Content limits: <longest realistic values (truncate or wrap), zero items, many items>
  - Keyboard: <tab order, default and cancel keys, shortcuts>
- Menus / windows: <each menu item and window, its states (enabled, disabled, checked) and wording>
- Platform code: <the OS APIs this needs, behind the platform module (`docs/01-technical-specs/07-coding-standards/app.md`); what the core crate or module gets instead (a trait, a message)>
- Threads: <what runs on the UI / main thread, what runs on a worker or async runtime, and how results get back to the UI thread>
- Stored data: <files (where, format, migration from the previous format), keychain items (service and account names) — never secrets in files, argv or env>
- Processes and IPC: <a helper or child process this starts or talks to; each message, its version and the peer check>
- OS states: <sleep / wake, network change, login / logout, a second instance started, the app killed mid-operation>
- Accessibility: <keyboard reach and screen-reader labels for each new control>

## 5. Functional Requirements

- <FR id> — <full | API part | UI part>: <behaviour from the caller's / user's perspective>
- (one line per row in `fr_refs`; the register row is a summary — the spec section is the detail)

## 6. Acceptance Criteria

- <testable, binary Yes/No statements, e.g. "Returns 404 if the resource does not exist">
- <every `fr_refs` row has at least one AC; tag each AC with its row, e.g. "(FR-<AREA>-013)">

## 8. Edge Cases

- <null/empty input, boundaries, concurrent requests, caps and quotas, duplicate delivery,
  missing data, heavy payloads — each must map to a Section 13 test>
- Known limits: <what the guards and claims don't cover, written here where the claim is>

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss], or, per guard: <threat-model line>; <closed
  allow-list>; <each input, caller or query/request shape it must refuse, and how it is
  attacked — each maps to a Section 13 test>

## 9. Dependencies

- <tasks (mirror `depends_on`), or app scaffolding needed first>

## 9b. Interactions with merged work

- <hooks, middleware, savepoints, route matching, test helpers or generated code from earlier
  tasks that this change meets, and how each is checked>

## 10. Implementation Notes (optional)

- <patterns, libraries, performance considerations>

## 11. QA Notes

- <what QA should verify on main; data setup; edge conditions to probe>
- For a Bug: steps to reproduce, expected vs actual, environment.

## 12. Story Points / Estimate

- <Fibonacci: 1, 2, 3, 5, 8, 13>

## 13. Testing Requirements

Prepare this checklist dynamically according to the task requirements. Ensure validation and security cases aren't dropped if applicable. Provide concrete Given/When/Then cases.

### Negative and concurrency

One Given/When/Then line per item that applies; `N/A — <reason>` for a group that doesn't. Depth
follows `risk` (Phase 3 → _Tests_ → _Depth by `risk`_).

- [ ] Refusals: <one per refused shape of each Section 8b guard, and per refusal an AC states>
- [ ] State transitions: <each (state, event) pair the ACs mention, incl. "already running /
      already pending">
- [ ] Races: <two callers on each piece of shared mutable state; the outcome the AC names>
- [ ] Secrets: <each secret-holding type is redacted in Debug / string form and logs>
- [ ] Error paths: <each error path in the ACs or Section 8 Known limits>

### Desktop

- [ ] <Custom checklist item based on requirements>
- [ ] <Closed list (Phase 3 _Tests_), one Given/When/Then line per item that applies (or
      N/A — reason): each Section 8b guard and AC refusal, one test per refused shape; each
      (state, event) pair the ACs mention, including "already running / already pending";
      shared mutable state or concurrent callers, two racing callers; each new secret-holding
      type, a redacted Debug/log test; each error path in the ACs or Known limits, the stated
      result holds>
- [ ] <Desktop checklist, one line per item that applies (or N/A — reason): core logic tested
      without the OS (fakes behind the platform trait); each Section 4c menu / window state;
      UI thread never blocked (slow work on a worker, tested with a stalled fake); each OS state
      in 4c; each IPC message refused when malformed, from the wrong peer or the wrong version;
      no secret in argv, env, logs or files>

## 14. Spec Reference Summaries (Pre-fetched)

- <Plain-text summaries of the spec references and related ADRs in this document to prevent the need for downstream AI file-reading>
```

## Notes

- Keep V1 simple — prefer the simplest correct option; defer complexity behind a documented
  trigger.
