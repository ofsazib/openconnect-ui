# 005 — orchestration log

task: 005 · branch: task/005-openconnect-argument-builder-and-pinned-root-owned-openconnect · security_sensitive: true · started: 2026-11-25 22:37 · pr: https://github.com/ofsazib/openconnect-ui/pull/9

## Timeline

| When             | Step | Agent (model, mode)                     | Result                                                                 | Duration | Log                     | Commit  | Note                                                                                                                                                      |
| ---------------- | ---- | --------------------------------------- | ---------------------------------------------------------------------- | -------- | ----------------------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 2026-11-25 22:37 | 0    | orchestrator                            | pre-flight PASS                                                        |          |                         |         | doc Ready on origin/dev; depends_on 001, 002 Merged to dev; no task branch, no PR                                                                         |
| 2026-11-25 22:37 | 1    | orchestrator                            | status: In Progress                                                    |          |                         |         | branch cut from origin/dev (worktree)                                                                                                                     |
| 2026-11-25 22:45 | 2    | task-implementer (Opus, build, fresh)   | plan                                                                   | 7m       | 005-log-plan.md         | af40804 | pre-review: continue; plan stop; proposes task-doc fixes (§2, AC8, §8 KL4/5/7) and builder takes `&ProfileFields`                                         |
| 2026-11-25 22:50 | 2    | task-reviewer (Opus, plan)              | plan review: FAIL                                                      | 4m       | 005-log-rev-r1-plan.md  | af40804 | F1 install source allow-list open (any PATH hit), F2 flood probe untested; F3–F8 wording                                                                  |
| 2026-11-25 22:52 | 2    | orchestrator                            | wording applied                                                        |          |                         |         | F3, F4 → plan T6 / KL1, KL3; F4–F8 → task doc §2, §4c, AC8, §8 (KL1, KL3, KL4–7)                                                                          |
| 2026-11-25 22:52 | 2    | task-implementer (Opus, build, resumed) | plan                                                                   | 2m       | 005-log-plan.md         | 8b7b80f | plan fix F1 (two Homebrew paths only, Cellar realpath), F2 (4096-byte head rule, flood rows T8/T14/T21)                                                   |
| 2026-11-25 22:56 | 2    | task-reviewer (Opus, plan, resumed)     | plan review: PASS (with edits)                                         | 1m       | 005-log-rev-r1-plan2.md | 8b7b80f | F1–F8 closed; R1 (plan matrix row) and R2 (task §2 install bullet) [wording] applied                                                                      |
| 2026-11-25 23:06 | 2    | task-implementer (Opus, build, resumed) | green                                                                  | 12m      | 005-log-imp-r1.md       | b69c35a | code b6812a0; fmt, clippy -D warnings, 54 task tests + doctests pass; pre-review: continue (warning: stale branch, 12 behind, docs only)                  |
| 2026-11-25 23:16 | 4    | task-reviewer (Opus, security, fresh)   | PASS                                                                   | 8m       | 005-log-rev-r1-sec.md   | b69c35a | no blocking findings; N1–N5 notes                                                                                                                         |
| 2026-11-25 23:16 | 4    | task-reviewer (Opus, normal, fresh)     | FAIL                                                                   | 9m       | 005-log-rev-r1.md       | b69c35a | F1 guard bypass: pin rule accepts a pinned file / parent writable through a macOS ACL; F2 [wording] run_version comment (applied)                         |
| 2026-11-25 23:16 | 5    | orchestrator                            | status: Changes Requested                                              |          |                         |         | round 2 next: full, approach: change                                                                                                                      |
| 2026-11-25 23:30 | 2    | task-implementer (Opus, fix, fresh)     | green                                                                  | 10m      | 005-log-imp-r2.md       | 318246e | code ca7e153; F1 fixed (refuse any ACL entry; install chmod -N); N4 test; 58 nextest + doctests pass; `make security` (orchestrator): all scanners passed |
| 2026-11-25 23:30 | 2    | orchestrator                            | task doc edits                                                         |          |                         |         | §2, AC6, §8b Guard 2 (ACL shapes); §8 Known limits 8–11                                                                                                   |
| 2026-11-25 23:45 | 4    | task-reviewer (Opus, normal, fresh)     | PASS                                                                   | 11m      | 005-log-rev-r2.md       | 0644503 | F1 closed; 58/58 + doctests; 20 ACL probes; pass_sha 0644503                                                                                              |
| 2026-11-25 23:46 | 6    | orchestrator                            | status: In Review; archived to dev-done/p01-mvp                        |          |                         |         | PR next                                                                                                                                                   |
| 2026-11-25 23:32 | 6    | orchestrator                            | PR opened                                                              |          |                         | 2131ba8 | https://github.com/ofsazib/openconnect-ui/pull/9                                                                                                          |
| 2026-11-25 23:32 | 6b   | orchestrator                            | pre-mr: merge-as-is; status: Merged to dev; FR-RECON-001 → Implemented |          |                         |         | NFR-SEC-003 (005, 006) and NFR-PLAT-002 (005, 020) stay Planned; process-metrics row added; auto-merge next (one try, --match-head-commit)                |

## Decisions

- 2026-11-25 22:37 — run level: quick — the launch message did not say `full`. `.claude/state` is a symlink to the main checkout's (PARALLEL.md _Usage hold_), so the run-level file is shared with the other worktrees.
- 2026-11-25 22:37 — plan review: yes — trigger item: estimate 3 ≥ 3.
- 2026-11-25 22:37 — security pass: yes (round 1) — the task adds a guard (closed argv list, pinned and verified root-owned binary).
- 2026-11-25 22:52 — plan review FAIL (first): applied F3–F8 wording as given (§8 Known limits numbered 1–7 to match the plan); resume implementer with `plan review: fix 005-log-rev-r1-plan.md (normal: F1, F2)`.
- 2026-11-25 22:52 — F5 (`&ProfileFields` deviation) accept — reviewer ruling: 001's validated type; §2 updated.
- 2026-11-25 22:52 — note KL7 (helper-install.sh tools resolved through the caller's PATH under root, 002) defer, guard — needs a task ("helper-install.sh: pin tool paths under sudo"); written as task doc Known limit 7 and goes in the PR's human-review section.
- 2026-11-25 22:52 — note vpnc-script HOOKS_DIR=/etc/vpnc / PATH prepend accept — 006 keeps env_clear() + fixed PATH (its doc says so).
- 2026-11-25 22:52 — note T17 compile_fail passes on any error accept — implementer keeps field names exact.
- 2026-11-25 22:56 — plan re-check: only R1, R2 [wording] → PASS with edits; applied as given; resume implementer with `plan review: passed 005-log-rev-r1-plan2.md`.
- 2026-11-25 22:56 — note (PATH entry spelled another way, e.g. trailing slash, refuses a real Homebrew install) accept, guard — fails closed and the message names the hit; goes in the PR's human-review section.
- 2026-11-25 22:56 — note (install `--version` timeout kills only the child) accept, guard — staged binary is the admin-trusted Homebrew build; output goes to a file, nothing blocks; goes in the PR's human-review section.
- 2026-11-25 23:16 — round 1 FAIL: F2 [wording] applied as given to crates/helper/src/platform/openconnect.rs (comment only).
- 2026-11-25 23:16 — round 2 size: full — F1 is a guard finding (guards stay full). approach: change — F1 is a bypass of a guard (step 5). Fresh implementer (Opus, fix): the round-1 implementer reported 250,543 tokens, past the ~150k resume limit; handoff is 005-log-rev-r1.md, 005-log-rev-r1-sec.md and 005-log-plan.md.
- 2026-11-25 23:16 — security N1 (vpnc-script source may be a hard link to a root-only file; copy published 0755) defer, guard — needs a task (Known limit 7 follow-up Bug: refuse a source with nlink > 1 or owner other than SUDO_UID/root); goes in the PR's human-review section.
- 2026-11-25 23:16 — security N2 (ACL grants write) — superseded by review F1 (blocking), fixed in round 2.
- 2026-11-25 23:16 — security N3 / review note (killpg after reap, pgid reuse) defer, guard — task 006 (waitid WEXITED|WNOWAIT, kill group, then reap); task doc Known limit and PR human-review section.
- 2026-11-25 23:16 — security N4 (no permanent test that `--version` gets a cleared environment) — passed to the round-2 implementer as a test to add.
- 2026-11-25 23:16 — security N5 (install stages in ${TMPDIR:-/tmp}; under sudo -E the user's temp dir) accept, guard — source is the trusted Homebrew build; staging is private (mktemp); PR human-review section.
- 2026-11-25 23:16 — security process note (claims line packaging/helper-install.sh:395 not in the impl log's cleared list) — passed to the round-2 implementer to clear in its log.
- 2026-11-25 23:16 — review note (production_verify_reads_the_pinned_paths asserts nothing) accept — smoke test for a host with the pinned copy.
- 2026-11-25 23:16 — review note (bash vs Rust version check differ on NUL / invalid UTF-8; install is always stricter) accept.
- 2026-11-25 23:16 — review note (trailing-slash PATH entry installs fine; plan-review note was wrong) accept — exact-match on the resolved hit; double slash fails closed.
- 2026-11-25 23:16 — security reviewer left /private/tmp/ocui-hl-probe (root-owned hard link to /etc/sudoers, 0440); needs `sudo rm` by the human — reported in the hand-off.
- 2026-11-25 23:30 — round 2 approach pick (implementer): verify() closed list (any ACL entry or unreadable ACL refused; stated limit: dirs above the parent unchecked); install safe by construction (`chmod -N` on every path it writes). New dependency exacl 0.13.0 (MIT): no safe std ACL API and the workspace forbids unsafe; cargo deny passes — goes in the PR body.
- 2026-11-25 23:30 — task doc Known limit 8 (plan item, install `--version` as root) added so §8 and the plan share one numbering; Known limit 11 records the deferred killpg-after-reap note (006).
- 2026-11-25 23:46 — r2 note 1 (Helper binary in /Library/PrivilegedHelperTools not ACL-checked; inheritable ACL window between cp and chmod -N on helper.new) defer, guard — needs a task (with Known limit 7, "helper-install.sh: pin tool paths under sudo"); KL 10 widened with the reviewer's text (doc-only, after pass_sha); PR human-review section.
- 2026-11-25 23:46 — r2 note 2 (exacl logs via `log`, no tracing-log bridge, nothing reaches the Helper log) accept — no output, no data leak.
- 2026-11-25 23:31 — correction: the timeline rows stamped 23:30, 23:45 and 23:46 were written with estimated times, not `date`; the real time of the In Review / archive commit (3c6c363) is 23:31. Rows left as written (append-only).

## Related logs

- [005-log-usage.md](005-log-usage.md)
- [005-log-plan.md](005-log-plan.md)
- [005-log-rev-r1-plan.md](005-log-rev-r1-plan.md), [005-log-rev-r1-plan2.md](005-log-rev-r1-plan2.md)
- [005-log-imp-r1.md](005-log-imp-r1.md), [005-log-rev-r1.md](005-log-rev-r1.md), [005-log-rev-r1-sec.md](005-log-rev-r1-sec.md)
- [005-log-imp-r2.md](005-log-imp-r2.md), [005-log-rev-r2.md](005-log-rev-r2.md)
