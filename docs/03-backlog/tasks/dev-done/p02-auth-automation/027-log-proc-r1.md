# 027 — process fixes, round 1

Review: [027-log-rev-r1.md](027-log-rev-r1.md) F3 [process] (closed-list item 5: a log row missing). The
implementer's log is append-only, so the missing row is written here.

| kind      | note                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| deviation | `Open{user_disconnect = true}` + `Connected{p}` (same Profile) continues the session (§8: one record), not the plan table's `Write(Disconnected)` + new session (T34 "connected p" → no write); `started_at` stays the first `Connected`'s `since` (plan: "since updated"; T18); `HistoryView.skipped_note` not built (§4c lists only `No sessions yet` / `History could not be read`; the count is logged as `history_lines_skipped`) |
