---
task: 038
title: "[Bug] Agent Profile tests assert stale limits (2 MiB file cap, schema v5)"
type: Bug
priority: P3
status: Merged to dev
epic: none — cross-cutting test defect found by the full gate
parent:
depends_on: []
spec_refs: [
    docs/01-technical-specs/07-coding-standards/general.md,
    docs/01-technical-specs/07-coding-standards/app.md,
  ] # test checklist; crate boundaries
adr_refs: []
fr_refs: [] # test-only fix; no register row changes behaviour
security_sensitive: false # test-only change; no guard, secret or outbound call changes
data_loss: false
estimate: 1
created: 2026-11-30
---

# 038 — [Bug] Agent Profile tests assert stale limits (2 MiB file cap, schema v5)

## 1. Objective

The full gate on `dev` at `e86efae` (2026-11-30) fails two Agent tests whose expectations predate
merged changes: 026 raised `MAX_FILE_BYTES` to 2 MiB and 032 made Profile schema v5 current. The
product behaviour is correct; the tests are stale.

Steps to reproduce: `make check` on `dev` (or `cargo nextest run -p agent -E
'test(=profiles::tests::menu_profiles_outcomes) | test(=agent_start_logs_profile_load_failure_without_values)'`).

- `agent profiles::tests::menu_profiles_outcomes` — `crates/agent/src/profiles.rs:262`: expected
  `(0, true)` for a `1024 * 1024 + 1`-byte file, actual `(0, false)` (the cap is now 2 MiB).
- `agent::profiles_startup agent_start_logs_profile_load_failure_without_values` —
  `crates/agent/tests/profiles_startup.rs:98`: the row `schema_version = 5` expects
  `line 1: field schema_version`, actual `profiles_loaded count=1` (v5 is valid since 032).

Environment: `dev` @ `e86efae`, macOS host, `make check`.

## 2. Scope

- `menu_profiles_outcomes`: derive the oversize file from `ocui_core`'s `MAX_FILE_BYTES` + 1, not a
  literal.
- `profiles_startup`: the unsupported-version row uses `SCHEMA_VERSION + 1` (from core), not a
  literal.
- Any other Agent test in the same files with a literal copy of these limits is switched the same way.

## 3. Out of Scope

- Changing the file cap or the schema version.

## 4c. Technical Requirements — Desktop

- Design reference: none.
- Menus / windows: [N/A — test-only]
- Platform code: [N/A — test-only]
- Threads: [N/A]
- Stored data: [N/A]
- Processes and IPC: [N/A]
- OS states: [N/A]
- Accessibility: [N/A]

## 5. Functional Requirements

- [N/A — test-only defect; no register row changes]

## 6. Acceptance Criteria

- Both tests pass on `dev` and stay correct if `MAX_FILE_BYTES` or `SCHEMA_VERSION` changes again
  (they read the constants).
- The oversize file is still refused and an unsupported schema version still fails the load, with
  the same log shape and no Profile values in the log.

## 8. Edge Cases

- `SCHEMA_VERSION + 1` overflow: not reachable (small constant); a compile-time `const` assertion is
  enough.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]

## 9. Dependencies

- None.

## 9b. Interactions with merged work

- Checked by re-running the named tests and the full gate's test step.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- Run the two tests alone and in the full gate.

## 12. Story Points / Estimate

- 1

## 13. Testing Requirements

### Desktop

- [ ] Given a file of `MAX_FILE_BYTES + 1` bytes, then the menu outcome is `(0, true)`.
- [ ] Given `schema_version = SCHEMA_VERSION + 1`, then the Agent logs `profiles_load_failed` with
      `field schema_version` and no marker values.
- [ ] (state, event): N/A — no state machine touched.
- [ ] Concurrency: N/A — no shared state.
- [ ] Secret-holding types: N/A — none added.

## 14. Spec Reference Summaries (Pre-fetched)

- general.md test checklist: tests must keep matching the code's contracts; a stale assertion is a
  defect of the test, not of the product.
