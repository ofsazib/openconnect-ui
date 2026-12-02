---
task: 044
title: "[Bug] Slow tests time out under the full gate"
type: Bug
priority: P3
status: Merged to dev
epic: none — test tooling
parent:
depends_on: []
spec_refs: [docs/01-technical-specs/07-coding-standards/general.md] # test checklist; app.md _Tests_
adr_refs: []
fr_refs: [] # test infrastructure only: no requirement row; the tests it touches keep their own rows
risk: low
security_sensitive: false # test tooling only
data_loss: false
estimate: 2
created: 2026-12-02
---

# 044 — [Bug] Slow tests time out under the full gate

## 1. Objective

Under `make check`, five tests that pass alone hit nextest's 120 s kill (`slow-timeout = { period = "30s", terminate-after = 4 }`, `.config/nextest.toml`). They are repeat offenders: `release_check` has timed out in every full gate on 2026-12-01 and 2026-12-02. Make the full gate pass reliably without hiding real hangs.

## 2. Scope

Tests (full gate on dev 9a14252, 2198 tests, 10 m 40 s; each passes alone in 18–63 s):

| test                                                                                     | alone |
| ---------------------------------------------------------------------------------------- | ----- |
| `agent::release_check check_release_item_15`                                             | 48 s  |
| `agent::release_check check_release_refuses_a_release_helper_without_a_matching_team_id` | 31 s  |
| `helper::install_script socket_dir_shapes_on_install_and_uninstall`                      | 42 s  |
| `helper::openconnect_bundle bundle_openconnect_dylib_cap`                                | 63 s  |
| `agent::perf_check perf_needs_a_gui_session`                                             | 18 s  |

- Measure why each is slow (subprocess builds, `make`/`codesign`/`lipo` runs, sleeps) and cut the cost where it's cheap (shared fixtures built once, smaller inputs).
- Give the ones that stay heavy their own nextest override: a longer `terminate-after` for exactly these tests and/or `threads-required` so they don't run beside the whole suite. No global timeout change.
- Each override names the test and the reason in a comment.

## 3. Out of Scope

- Changing what the tests assert; the 043.02.02 tray test (separate bug).

## 4c. Technical Requirements — Desktop

- N/A — test tooling (`.config/nextest.toml`, the five tests' fixtures).

## 5. Functional Requirements

- N/A — no requirement row (test infrastructure).

## 6. Acceptance Criteria

- `make check` on dev passes these five tests in three full-gate runs in a row on the developer's 12-core Mac.
- The global `slow-timeout` is unchanged; overrides are per test or per binary, each with a reason comment.
- A test made to hang (fixture) is still killed (the override has a finite `terminate-after`).

## 8. Edge Cases

- Gate run while task worktrees also run tests (shared CPU): the override must hold then too.
- Known limits: a much slower machine may still need a larger budget. The `slow_overrides` guard parses the period and `terminate-after` values and then drops them (`let _ = (secs, times);`); accepted at review r1 N1, as the check still fails closed on any bad shape.

## 8b. Hostile shapes

- N/A — not security_sensitive or data_loss.

## 9. Dependencies

- none.

## 9b. Interactions with merged work

- `.config/nextest.toml`'s existing `binary(tray_quit)` override (043.01) — kept; `scripts/app-test.sh` evidence (junit) unchanged.

## 10. Implementation Notes (optional)

- Non-binding: nextest `[[profile.default.overrides]]` with `filter = "test(=…)"`, `slow-timeout = { period = "60s", terminate-after = 5 }`, `threads-required`.

## 11. QA Notes

- Run `/run-full-gate` three times; none of the five times out.

## 12. Story Points / Estimate

- 2

## 13. Testing Requirements

### Desktop

- [ ] Three full-gate runs: the five tests pass.
- [ ] A hanging fixture under an override is still killed.
- [ ] Negative and concurrency: N/A — risk low (test tooling).

## 14. Spec Reference Summaries (Pre-fetched)

- general.md test checklist: tests are deterministic and bounded; a slow test is made faster or given an explicit budget, never an unbounded one.
