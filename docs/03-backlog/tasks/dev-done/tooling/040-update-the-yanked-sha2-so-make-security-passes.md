---
task: 040
title: "[Bug] Update the yanked sha2 0.11.2 so make security passes"
type: Bug
priority: P1
status: Merged to dev
epic: none — cross-cutting dependency defect
parent: 
depends_on: []
spec_refs: [docs/01-technical-specs/07-coding-standards/general.md, docs/01-technical-specs/07-coding-standards/app.md] # app.md dependency audit (cargo deny / audit)
adr_refs: []
fr_refs: [] # dependency hygiene only
security_sensitive: false # lockfile update, no guard or secret change
data_loss: false
estimate: 1
created: 2026-12-01
---

# 040 — [Bug] Update the yanked sha2 0.11.2 so make security passes

## 1. Objective

`sha2 0.11.2` in `Cargo.lock` has been yanked upstream, so `make security` (cargo deny / audit)
exits 2 on `dev` (reported by task 029's security review, 2026-12-01 03:14). Every task's final
runs and the full gate fail on it until the lockfile moves to a non-yanked release.

Steps to reproduce: `make security` on `dev`. Expected: exit 0. Actual: exit 2, yanked `sha2 0.11.2`.
Environment: `dev`, macOS host.

## 2. Scope

- `cargo update -p sha2` to the newest non-yanked compatible release; if none exists in 0.11.x,
  pin the newest non-yanked version every dependent accepts.
- Any `deny.toml` / audit exception added for the yank is removed.

## 3. Out of Scope

- Other dependency upgrades.

## 4c. Technical Requirements — Desktop

- Design reference: none.
- Menus / windows: [N/A — no UI]
- Platform code: [N/A]
- Threads: [N/A]
- Stored data: [N/A]
- Processes and IPC: [N/A]
- OS states: [N/A]
- Accessibility: [N/A]

## 5. Functional Requirements

- [N/A — no register row changes]

## 6. Acceptance Criteria

- `make security` exits 0 on the branch.
- `Cargo.lock` names no yanked crate version (`cargo deny check` / audit clean).
- Every crate that hashes with `sha2` (031's manifest check, 019's TOTP) passes its tests.

## 8. Edge Cases

- No non-yanked compatible release → pin the latest non-yanked one and record why in the impl log.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]

## 9. Dependencies

- None.

## 9b. Interactions with merged work

- 031 manifest hashing and 019 TOTP: their tests rerun.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- `make security` green on `dev` after merge.

## 12. Story Points / Estimate

- 1

## 13. Testing Requirements

### Desktop

- [ ] `make security` exit 0.
- [ ] 031 manifest tests and 019 TOTP tests pass.
- [ ] (state, event), concurrency, secret types: N/A — lockfile only.

## 14. Spec Reference Summaries (Pre-fetched)

- app.md: dependencies pass cargo deny / audit; no yanked or vulnerable versions.
