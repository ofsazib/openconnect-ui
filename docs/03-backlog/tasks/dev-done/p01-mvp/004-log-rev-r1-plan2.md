verdict: PASS
mode: plan
pass_sha: 15d1b21e4c3115b166756a98ba163e30d10b01a3

# 004 — plan review, round 1, re-check

Scope: F1 (fixed in 85cb198), F2 and F3 (wording, applied in 6af8310). I checked the plan's _Plan fix_ section
and the lines it changed (`git diff 8eea07c 15d1b21`; most of the diff is table re-alignment) against
`004-log-rev-r1-plan.md`, and looked for anything the change broke.

## Findings re-checked

| finding                         | result | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------- | ------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 T25 not runnable by nextest  | fixed  | T25's row, Step 3 and G4 now spell out the protocol, and each nextest requirement has a branch: `--list` → `main_thread_check: test`; `--list --ignored` → nothing; `main_thread_check --nocapture --exact` → runs; no keychain is touched while listing; a foreign positional filter → no-op exit 0 (plain `cargo test <filter>`). It runs on the process's real main thread and asserts `MainThreadMarker::new().is_some()` first. The red path is stated. Step 6 adds `cargo nextest list` as proof that the protocol works. No new dependency. |
| F2 [wording] §4c sites          | fixed  | DF2c (line 58-59) and DF2d (line 52) match the replacement text exactly. These are task-doc rows the orchestrator applies, per the plan's _Doc fixes_ preamble.                                                                                                                                                                                                                                                                                                                                                                                    |
| F3 [wording] caller prompt loop | fixed  | KL10 is in _Known limits_. DF2e adds task §8 Known limit 5 with the exact text. The Siblings row `009 connect / Reconnect policy` points to KL10.                                                                                                                                                                                                                                                                                                                                                                                                  |

## Broken by the change

None. F1 adds no kind, lock, writer, outbound call or doc claim. Self-review rows 4 and 5 are updated to match.

## Non-blocking notes

- note (accept): T25 relies on `debug_assert!`, so a `--release` test run would make it exit 1. `make test` builds the
  debug profile, so this is fine. Optionally, the check could print a skip line and exit 0 when
  `!cfg!(debug_assertions)`. The build review will look at it.
- The round-1 notes still stand: T26's search-list assumption, AC 7 "checked by reading", and DF4 not needing an ADR.

## Commands run

| command                                                                               | exit |
| ------------------------------------------------------------------------------------- | ---- |
| `git fetch origin` / `git status -sb` / `git log --oneline -4` / `git rev-parse HEAD` | 0    |
| `git diff --stat 8eea07c HEAD` and `git diff 8eea07c HEAD -- <plan, task doc>`        | 0    |
| `grep` / `sed` over `004-log-plan.md`                                                 | 0    |
