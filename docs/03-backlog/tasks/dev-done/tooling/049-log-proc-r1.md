# 049 — round 1 process fixes

Review: 049-log-rev-r1.md F4 [process] (item 4: claims list not written up). Command: `node scripts/claims-scan.mjs` at 209c68d7 (145 lines; the implementer's write-up in 049-log-imp-r1.md covers all but the rows below).

| line                                                   | cleared by                                                                                                           |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------- |
| .github/workflows/check.yml:12                         | reviewer r1 check (049-log-rev-r1.md F4): holds                                                                      |
| .github/workflows/check.yml:13                         | reviewer r1 check: holds                                                                                             |
| .github/workflows/check.yml:14                         | reviewer r1 check: holds                                                                                             |
| .github/workflows/check.yml:16                         | reviewer r1 check: holds                                                                                             |
| .github/workflows/release.yml:11                       | reviewer r1 check: holds                                                                                             |
| docs/01-technical-specs/07-coding-standards/app.md:196 | reviewer r1 check: holds                                                                                             |
| scripts/ci-tools.mjs:41                                | reviewer r1 check: holds                                                                                             |
| scripts/ci-tools.mjs:74                                | not cleared: false while r1 F1 is open (symlinked path fails open); the round 2 fix must make it true and re-list it |
