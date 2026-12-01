---
task: 041
title: "[Bug] Tunnel tests fail under host load since the 5 s openconnect copy check"
type: Bug
priority: P2
status: Merged to dev
epic: none — cross-cutting test defect
parent:
depends_on: []
spec_refs: [
    docs/01-technical-specs/07-coding-standards/general.md,
    docs/01-technical-specs/07-coding-standards/app.md,
  ] # test checklist: concurrency tests are never flakes
adr_refs: []
fr_refs: [] # test-only
security_sensitive: false # test timing only; the 5 s check itself is unchanged
data_loss: false
estimate: 2
created: 2026-12-01
---

# 041 — [Bug] Tunnel tests fail under host load since the 5 s openconnect copy check

## 1. Objective

Since task 031 every `FakeDir` tunnel test runs the 5 s-bounded openconnect copy check, and
`tunnel::tests` became load-sensitive: at load ~58, 3 failures beyond KF-007 (one a concurrency
test); 72/72 pass at load 8–13 (031 review r3 note N1). `tunnel::tests::each_failure_line_sets_the_exit_reason`
also times out under load (030 and 030.01 final runs). Measure and fix — do not label them flakes.

Steps to reproduce: `cargo nextest run -p helper --lib -E 'test(/tunnel::tests/)'` while the host
runs another full build (load > 40). Environment: `dev`, macOS host.

## 2. Scope

- Measure each affected test's time spent in the copy check under load (impl log table).
- Tests that do not test the copy check get a fake copy checker (or a pre-verified FakeDir) so the
  5 s bound is not on their path; tests that do test it keep the real check with a budget derived
  from the shared test budget module (032's pattern), not a literal.
- `each_failure_line_sets_the_exit_reason`: same treatment; record its cause.

## 3. Out of Scope

- Changing the production 5 s bound or the copy check.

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

- [N/A — test-only]

## 6. Acceptance Criteria

- `tunnel::tests` pass 3 runs in a row at load ≥ 40 (generated with a parallel build), including
  the concurrency test and `each_failure_line_sets_the_exit_reason`.
- No production timeout changed; the copy check's own tests still cover the 5 s refusal.

## 8. Edge Cases

- A test that still exceeds its budget → the impl log names it with its measured time; it is not retried or skipped.

### Known limits

- `platform::openconnect::tests::slow_version_times_out_and_is_killed` (a race test on the production 5 s `--version` wait) failed once at load ~48 (5.06 s; its timed `--version` is the fake's first run). Out of this task's scope (production timeout unchanged); needs its own Bug task.
- The per-test time spent inside the copy check was not instrumented (the instrumented runs were refused by the session permission classifier); the copy check as cause of 031 r3 N1's three load-58 failures is unconfirmed — unchanged `dev` passed 3 loaded runs (`041-log-imp-r2.md`). Plan Known limits 1–4.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]

## 9. Dependencies

- None.

## 9b. Interactions with merged work

- 031 copy check, 032 test budget module, KF-007: re-checked; KF-007 updated if its cause is the same.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- Run `make check` while another build runs; the tunnel tests stay green.

## 12. Story Points / Estimate

- 2

## 13. Testing Requirements

### Desktop

- [ ] Three consecutive loaded runs of `tunnel::tests` pass (impl log).
- [ ] Copy-check refusal tests unchanged and green.
- [ ] Concurrency test passes under load (never retried as a flake).

## 14. Spec Reference Summaries (Pre-fetched)

- general.md: a failing concurrency/race test is a bug, never a flake.
