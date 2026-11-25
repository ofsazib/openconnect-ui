# task-implementer — rationale

Why the steps of `.claude/agents/task-implementer.md` exist. Optional reading: no step needs this
file to be carried out, and a rule here never overrides the brief. Read a section only when a step
or a finding points to it.

## Planning (Phase 1)

- If you are starting a new task (round 1) or a fix round, you must plan before you build.
- **Fix-round reading.** A fresh fix implementer's handoff is the review log(s) plus
  `<id>-log-plan.md`. Don't re-read the whole doc tree: the review log and the plan carry what the
  round needs, and the rest costs tokens without changing the fix.
- **Plan review.** The `plan review` field (round 1, `mode: build`) says where you stop and
  start. The orchestrator sets `yes` when its trigger holds (`ORCHESTRATION.md` step 2, a closed
  list): `estimate` ≥ 3, or the task doc names a lock, a concurrency case or a selection /
  classification rule. The orchestrator has the plan reviewed and resumes you with
  `passed <log>` or `fix <log>`; the orch log's `plan` row records your stop.

## Build and self-review (Phase 2)

- Test-first follows red → green → refactor.
- **Reviewer pre-check.** A finding caught here is much cheaper than another round.
- **Top-FAIL check.** These five cause most FAIL rounds. On (5): reviewers find a new shape every
  round when nobody looks for it first; this is where you find it first. The reviewer re-checks
  all five itself.
- **Never rebase onto `dev`:** the orchestrator merges `origin/dev` in (a rebase of a pushed
  branch needs a force-push, which the git guardrails block).

## Test runs

- `test-related` is the Makefile's one selection of the tests the diff affects: prefer it over
  hand-picked paths, so implementer and reviewer select the same way.
- **Final run on a clean tree at the last code commit**: the Test table's `pass` status names
  that SHA, so the reviewer reads results that match the code it reviews.
- **Round log kept short.** The AC/§13 → test mapping lives only in the plan's Test table: a
  second copy in the impl log drifts and doubles what the reviewer reads.
