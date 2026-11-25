---
name: run-full-gate
description: Run the full gate (`make check`) of the project manually on the current working tree — the ONLY full-suite, whole-repo check anywhere in the development loop (the implementer and reviewer run scoped checks only). Any failure found gets filed as a Bug task via create-task, never fixed inline, unless it's a blocking invariant (money, security, data loss). Use when the user wants to "run the full gate", "run make check", "run the full test suite", or explicitly invokes /run-full-gate.
---

# Run full gate

The manual, developer-triggered counterpart to the scoped checks the task loop runs (the
implementer during build and the reviewer during review run only the tests the diff touches).
This skill runs the real thing: the full `make check`, on the developer's current
working tree, and turns any failure into a tracked task instead of silently fixing or ignoring it.

**The only full-suite check in the whole process.** Neither the implementer nor the reviewer
runs the full gate. A code change can be scoped-tested, reviewed and merged to `dev` without
the full suite ever running against it. This skill, run by a human, is the only thing that
catches a regression outside the diff's own reach until CI runs it. Treat a long gap since
the last run as a real risk, not just a chore.

## Steps

1. **Confirm scope.** The default is the whole repo.

2. **Run the gate** as a background job:
   - `make check`
   `make check` does not wait for task worktrees' test runs: with task worktrees running, say so
   to the user before starting.
   Tell the user up front this can take a while — don't block silently.

3. **All pass:** report success (what ran, test counts, coverage, wall-clock) and stop.
   Nothing to file.

4. **Any failure(s):** for each **distinct** failing check (a lint rule, a type error, a specific
   failing test — not the same underlying failure reported twice), decide:
   - **Blocking invariant** (money, security, data loss — the exception named in
     `.claude/ORCHESTRATION.md` → *Invariants of the process*): stop and escalate to the human
     immediately. Do not file a task for this one; it needs a decision now, not a backlog entry.
   - **Everything else:** never fix it inline, no matter how small it looks. Invoke the
     `create-task` skill to file it as a `Bug` (no `parent`, unless the failure is clearly a
     regression traceable to one specific task's merged work, in which case set `parent` to that
     task's id). Give `create-task` the failing command and the exact error/assertion output — that's the "what broke, where" it asks for in Phase 1.
   - A flake (a load-sensitive test that fails once and passes alone, not a concurrency/race test)
     is not automatically a bug: rerun it alone once. Still passes alone → note it, don't file
     unless it's a repeat offender; a concurrency/race test that fails is never a flake and
     always gets filed.

5. **Report back:** what ran, what passed, what was filed (task ids + titles), what was escalated
   directly. Do not leave a found failure undocumented and unfiled.
