# Process metrics

One row per task, added by the orchestrator at hand-off (`.claude/ORCHESTRATION.md`, step 7).
Figures come from the task's `<id>-log-usage.md`. Use them to see where time and tokens go.

| Task   | PR                                               | Points | Rounds (small / full) | Total minutes | Total tokens | Slowest phase (minutes)             | Note                                                                                                             |
| ------ | ------------------------------------------------ | ------ | --------------------- | ------------- | ------------ | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| 000.01 | https://github.com/ofsazib/openconnect-ui/pull/1 | 8      | 2 (0 / 2)             | 78            | 1,355,666    | round 1 task-implementer build (29) | run quick; plan review FAIL twice (fixes stated, build); security_sensitive, merged, needs human security review |
