# 018 — process fixes, round 1

Applied by the orchestrator before the round-2 fix spawn (_PASS with edits_ → mixed review).

| Finding | Kind        | Fix                                                                                                                                                                                                                         |
| ------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r1 F2   | process (5) | `018-log-plan.md` Test table: the 84 rows still `planned` set to `pass (81a4af3)`, per the impl log's _Commands run_ at 81a4af3 (928 passed); command: `sed -i '' 's/\| planned \|$/\| pass (81a4af3) \|/' 018-log-plan.md` |
| r1 F3   | process (4) | not closed here: task doc l.119 and l.122 can be cleared only after r1 F1; the round-2 implementer writes the full `line \| cleared by` claims list in its fix log                                                          |
