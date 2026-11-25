# Process metrics

One row per task, added by the orchestrator at hand-off (`.claude/ORCHESTRATION.md`, step 7).
Figures come from the task's `<id>-log-usage.md`. Use them to see where time and tokens go.

| Task   | PR                                               | Points | Rounds (small / full) | Total minutes | Total tokens | Slowest phase (minutes)             | Note                                                                                                             |
| ------ | ------------------------------------------------ | ------ | --------------------- | ------------- | ------------ | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| 000.01 | https://github.com/ofsazib/openconnect-ui/pull/1 | 8      | 2 (0 / 2)             | 78            | 1,355,666    | round 1 task-implementer build (29) | run quick; plan review FAIL twice (fixes stated, build); security_sensitive, merged, needs human security review |
| 000.01.01 | https://github.com/ofsazib/openconnect-ui/pull/2 | 1 | 1 (0 / 1) | 8 | 80,249 | round 1 task-implementer (2) | run quick; bug from /run-full-gate, test-only fix |
| 003 | https://github.com/ofsazib/openconnect-ui/pull/6 | 3 | 2 (1 / 1) | 50 | 1,180,110 | round 1 task-implementer build (12) | run quick; plan review FAIL then PASS with edits; r2 small, scoped PASS with process edit; security_sensitive, merged, needs human security review |
| 001 | https://github.com/ofsazib/openconnect-ui/pull/7 | 3 | 2 (1 / 1) | 54 | 1,459,072 | round 1 task-reviewer security (16) | run quick; plan review PASS with edits; r2 small (test-only), dev merge mid-round (003 logging); scoped PASS; security_sensitive, merged, needs human security review |
| 002 | https://github.com/ofsazib/openconnect-ui/pull/5 | 5 | 1 (0 / 1) | 40 | 817,850 | round 1 task-implementer build (12) | run quick; plan review FAIL then PASS with edits; security_sensitive; first auto-merge refused (GitHub 500), dev merge (001, 003) + scoped merge review PASS, merged, needs human security review |
| 005 | https://github.com/ofsazib/openconnect-ui/pull/9 | 3 | 2 (0 / 2) | 56 | 1,207,146 | round 1 task-implementer build (12) | run quick; plan review FAIL then PASS with edits; r1 FAIL (ACL bypass of pin guard), r2 full with approach change, PASS; new dep exacl; security_sensitive, merged, needs human security review |
