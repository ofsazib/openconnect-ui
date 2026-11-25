# Architecture decision records

Significant decisions are recorded here as numbered ADRs, one file per decision, so a reviewer can
find why the code is shaped the way it is without reading the history.

## When to write one

Sparingly — only when all three hold:

- **hard to reverse** (changing it later costs a migration, a rewrite or a broken contract);
- **surprising** (a newcomer reading the code would not guess it);
- **a real trade-off** (a reasonable alternative was rejected).

Anything else goes in the coding standards or the task doc, not here.

## Format

File name: `NNNN-kebab-case-title.md`, numbered from `0001`, never reused.

```markdown
# N. <Title>

- Status: accepted | superseded by N
- Date: YYYY-MM-DD

## Context

<1–3 sentences: the forces at play.>

## Decision

<1–3 sentences: what was decided.>

## Consequences

- <1–3 sentences: what follows, good and bad.>
- **Revisit trigger:** <the condition that reopens it, when the decision defers complexity>
```

## Rules

- A record is never rewritten to change its decision. A new record supersedes it, and the old
  one's status becomes `superseded by N`.
- A change that goes against an accepted ADR includes a new ADR in the same change.
- Tasks that must honor an ADR list it in `adr_refs`.
