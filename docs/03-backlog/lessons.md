# Lessons

Rules learned from review findings, so a later task gets them right the first time instead of in
a fix round. Every implementer and reviewer reads this whole file (`.claude/AGENT-RULES.md` →
_Code map and lessons_), so it stays short: at most 30 rows, each rule at most 30 words.

The orchestrator adds and updates rows when a task passes review (`.claude/ORCHESTRATION.md` →
_Lessons_). You can edit, merge or delete rows by hand at any time. Git merges this file by
keeping both sides' lines (`.gitattributes`), so parallel tasks don't conflict on it.

| Rule                                                                                                                                                                                                    | Class                      | Seen in        |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------- | -------------- |
| Run `make lint` on the final tree after the last test edit; clippy flags `Instant - Duration` in tests too (use `checked_sub` or add to an earlier instant).                                            | lint-claimed-green         | 043.01         |
| Clamp a window placed on screen against the visible frame on all four edges (menu bar, Dock on any side), not only the top; table-test each Dock edge.                                                  | window-placement-clamp     | 043.01         |
| macOS 26 files a menu-bar item under the launching process; test menu-bar UI with a Finder launch, never from an agent or IDE shell.                                                                    | menubar-launch-attribution | 043.02.01      |
| A script that may run as root sets `PATH` to the system directories first and resolves no program (`dirname` included) through the inherited environment before that.                                   | root-script-path-lookup    | 034            |
| A guard over config or expressions parses them against a closed grammar whose default refuses; never match secret or token names with a regex over text.                                                | regex-guard-over-text      | 034            |
| When a write that makes a destructive guard more conservative (a timer reset) fails, keep that state in memory and refuse the destructive step until a write succeeds.                                  | failed-reset-persistence   | 029.01         |
| After resolving a merge conflict in code, run the fmt check and compile the touched files before committing the merge; a conflict block can drop a shared closing brace.                                | merge-conflict-unchecked   | 034            |
| A guard's allow-list match compares the whole field for exact equality after a strict parse; a flag passes only for listed values and type (`false`, null, absent); anything else refuses.              | lossy-parse-guard-match    | 034.01, 034.05 |
| A path-shape guard tests a refused name at every position in a word, its end included, not only before each separator; table-test word-final shapes (`abc/tmp`).                                        | suffix-at-word-end         | 034.02         |
| A scanner picks a file's layout from its magic by a closed list and refuses any other; never infer the layout from a derived count (slice count).                                                       | layout-from-magic          | 034.02         |
| A new background read that runs while a control stays enabled must queue or disable clicks made during it; table-test a click in flight for every trigger of the read.                                  | click-lost-during-reread   | 021.01         |
| A handler reading a field of an OS event reads every slot and type the OS may use, and tests on real OS-built objects, not only the pure classifier.                                                    | os-event-field-shape       | 046            |
| A secret-scanner allow-list names the single rule it silences and the narrowest anchored line shape; test that other rules' secrets on that line are still reported.                                    | scanner-allowlist-scope    | 034.05         |
| Every row of a fix's sibling table becomes a permanent test in the same fix round, including a row that pins a stated limit, with its control case.                                                     | sibling-row-untested       | 034.05         |
| Lay out every text that may hold ⌘ or ★ — fixed strings and user names (Profile, SSID) alike, tooltips included — through the icon-family galley helper; test each under kittest's missing-glyph panic. | glyph-missing-in-font      | 045, 045.01    |
| Each Test table row's assertions prove its whole claim: a hover-only text is asserted absent before the hover, truncation by the elided galley, and the named test exists.                              | test-row-overclaims        | 045            |
| A CI workflow that runs downloaded or unpinned tools never triggers on `main` or tags (job `if` too): the release build restores caches from those refs.                                                | release-cache-scope        | 047            |
| A root-action guard checks the input the tool actually executes (the source), or a closed list of it; a derived form (JSON, summary) drops inputs that still run.                                       | guard-over-derived-form    | 048            |
| A script's "am I the main module" check compares real paths on both sides and refuses any start it doesn't recognise; test it through a symlinked file and folder.                                      | main-module-path-compare   | 049            |
| A guard's refusal message is built from the constant it enforces, and its tests assert the whole message, so a changed rule can't leave a stale message.                                                | stale-refusal-message      | 049            |
