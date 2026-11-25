# Orchestration — rationale

Why rules of `.claude/ORCHESTRATION.md` exist, with the evidence behind them. Optional reading
for the orchestrator: no step needs this file, a rule here never overrides
`ORCHESTRATION.md`, and spawned agents never get it. Add the task ids that show a rule's cost
here as they happen, not in `ORCHESTRATION.md`.

## Acting on results

- **Act at once.** Loops stall when the orchestrator ends a turn waiting for usage figures.
- **Timestamps.** Estimated times drift, and converted times end up in UTC; only `date` at that
  moment is reliable.

## Docs-only tasks

- The rule wins over a launch message because a launch message that authorizes auto-merge would
  otherwise merge docs-only changes that no human or reviewer has read.

## Round size

- Findings about concurrency, locks, transactions, idempotency or a guard stay `full`: a narrow
  check is most likely to miss something there.

## Plan review (step 2)

- Design gaps found after the build cost a review round each; in a plan they cost minutes.

## A failed guard changes the approach (step 5)

- A text or regex guard over source is never extended a second time: each extension closes the
  shape just found and leaves the next one open, and tasks lose 4–5 rounds that way.
- A class that survives an approach change goes to the human: further rounds on the same class
  rarely converge.

## Role briefs

- Tokens per story point grow as the loop text grows, because every spawned agent re-reads it.
  Each role file is a brief (steps, closed checklists, commands, output format); trigger-specific
  steps live in the rare files, and history and evidence live here and in
  `rationale/implementer.md` / `rationale/reviewer.md`. `docs/03-backlog/process-metrics.md` shows the trend.
