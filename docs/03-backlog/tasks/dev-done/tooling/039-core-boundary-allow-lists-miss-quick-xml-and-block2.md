---
task: 039
title: "[Bug] Core boundary allow-lists miss quick-xml (033) and block2 (030.01)"
type: Bug
priority: P3
status: Merged to dev
epic: none — cross-cutting test defect found by the full gate
parent:
depends_on: []
spec_refs: [docs/01-technical-specs/07-coding-standards/general.md, docs/01-technical-specs/07-coding-standards/app.md] # test checklist; crate boundaries
adr_refs: []
fr_refs: [] # test-only fix; no register row changes behaviour
security_sensitive: false # test-only change; no guard, secret or outbound call changes
data_loss: false
estimate: 1
created: 2026-11-30
---

# 039 — [Bug] Core boundary allow-lists miss quick-xml (033) and block2 (030.01)

## 1. Objective

The full gate on `dev` at `e86efae` (2026-11-30) fails two crate-boundary tests: merged tasks
added dependencies that the closed lists in `crates/core/tests/boundaries.rs` do not name.

Steps to reproduce: `cargo nextest run -p ocui-core -E 'test(=core_has_no_os_or_runtime_dependency) |
test(=test_support_depends_only_on_its_closed_list)'`.

- `core_has_no_os_or_runtime_dependency` (`boundaries.rs:80`): `core depends on {… "quick-xml" …}`
  — added by 033 (Profile import from AnyConnect XML, `e51c8e7`).
- `test_support_depends_only_on_its_closed_list` (`boundaries.rs:127`): `test-support depends on
  {"block2", …}` — added by 030.01 (XPC end-to-end tests, `560f47a`).

Environment: `dev` @ `e86efae`, macOS host, `make check`.

## 2. Scope

- `quick-xml` in core: pure-Rust, OS-neutral XML parsing for 033's import; add it to core's closed
  list with a one-line reason comment, after checking it pulls no OS or runtime dependency
  (`cargo tree -p ocui-core -e normal`).
- `block2` in test-support: an Apple-only crate in the OS-neutral test-support crate breaks the
  boundary's intent. Either move the XPC test helper that needs it into the `helper` / `agent`
  crate's own test code (preferred), or, if it must stay, add it to the closed list as a
  macOS-only target dependency with the reason, per app.md's crate rules.

## 3. Out of Scope

- Changing what 033 or 030.01 do.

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

- Both boundary tests pass on `dev`.
- `ocui-test-support` has no Apple-only dependency in its non-target-specific dependencies (or the
  exception is a `cfg(target_os = "macos")` dependency named in the list with its reason).
- Each closed-list entry added has a reason comment naming the task that needs it.

## 8. Edge Cases

- A transitive dependency of `quick-xml` not on the list → the test names it; add only with a
  reason, or pin a feature set that avoids it.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]

## 9. Dependencies

- None.

## 9b. Interactions with merged work

- Checked by re-running the named tests and the full gate's test step.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- Run `cargo nextest run -p ocui-core` and the full gate.

## 12. Story Points / Estimate

- 1

## 13. Testing Requirements

### Desktop

- [ ] Both boundary tests pass.
- [ ] The XPC e2e tests (030.01) still pass after any move of the `block2` helper.
- [ ] (state, event): N/A — no state machine touched.
- [ ] Concurrency: N/A — no shared state.
- [ ] Secret-holding types: N/A — none added.

## 14. Spec Reference Summaries (Pre-fetched)

- general.md test checklist: tests must keep matching the code's contracts; a stale assertion is a
  defect of the test, not of the product.
