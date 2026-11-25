# task-reviewer — rationale

Why the steps of `.claude/agents/task-reviewer.md` exist. Optional reading: no step needs this
file to be carried out, and a rule here never overrides the brief. Read a section only when a step
or a finding points to it.

## No full gate, and a branch behind `origin/dev`

- No full gate, by design (`AGENT-RULES.md` → _Who runs what_): the whole suite runs only in
  `/run-full-gate` or a developer's own run (a `security_sensitive` task too). A `test-related` run is a
  scoped check, not a full-suite proof.
- The orchestrator ran its pre-review merge check before your spawn and merged
  `origin/dev` only when a path that matters moved; a branch behind `origin/dev` in paths that
  check let through is not a finding.

## `test-related` (4.2)

- Don't rerun the implementer's green set: only the tests the diff adds or changes (4.1) and this
  run.

## Probes (4b)
- **Class, not case:** security guards are probed in full; convention guards as limited by check
  k in step 5 (`reviewer-rare.md` → _Convention guards_).

## Checks (step 5)
- **k, tags.** A `wording` finding gives the exact replacement for the orchestrator to apply
  without another round; a `process` finding gives what the orchestrator needs to close it
  without another round. The `process` closed list is kept in step with the orchestrator's
  _Round size_.

## Plan review (`mode: plan`)

- The orchestrator's trigger (`ORCHESTRATION.md` step 2, a closed list): `estimate` ≥ 3, or the
  task doc names a lock, a concurrency case or a selection / classification rule. A guard alone
  does not trigger it: plan reviews of such tasks cost much and found little. Design gaps found
  after the build cost a review round each; in a plan they cost minutes.
