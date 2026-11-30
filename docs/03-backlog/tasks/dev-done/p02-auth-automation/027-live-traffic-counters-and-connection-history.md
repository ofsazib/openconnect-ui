---
task: 027
title: [Desktop] Live traffic counters and connection history
type: Story
priority: P2
status: Merged to dev
epic: MFA, SSO, launch at login, Trusted networks, split tunnel
parent:
depends_on: [011, 014]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F14; tech §4 Data; architecture.md _Data_; AGENTS.md _No personal data in logs_
adr_refs: []
fr_refs: [FR-STAT-001]
security_sensitive: false # reads interface counters and writes a local history file with ids and numbers only; no guard, secret or outbound call
data_loss: false
estimate: 5
created: 2026-11-25
---

# 027 — [Desktop] Live traffic counters and connection history

## 1. Objective

Show how much traffic the Tunnel is carrying while connected, and keep a short history of past
sessions — when, how long, how much, and how each ended.

## 2. Scope

- Agent `platform/ifstats`: find the `utun*` interface holding the assigned IP from 007's
  `Connected { ip }` (`getifaddrs`, no root) and read its `if_data` byte counters; counters
  are reset to zero at each `Connected`.
- Menu (009): while connected, a disabled line `↓ 12.4 MB  ↑ 1.1 MB` under the status line,
  refreshed every 5 s while connected (no timer when not connected); units B/KB/MB/GB (1000-based), one decimal (B as a whole number).
- `ocui-core::history`: a session record (closed list): `profile_id`, `started_at`, `ended_at`,
  `bytes_in`, `bytes_out`, `end` (`Disconnected | Dropped | Reconnected | GaveUp(reason kind) |
Suspended | AgentQuit`). Written when a session ends (and on Agent quit for an open session,
  marked `AgentQuit`); a reattached session (009) continues counting from the interface.
- File `history.jsonl` in Application Support (0600), one JSON object per line (a first `{"version":1}` header line, then one session per line), append-only;
  pruned to the last 200 sessions and 90 days on start and on each write (rewrite through
  temp + rename); a corrupt line is skipped (counted), never fatal.
- Settings: a `History` tab — table (Profile name — or `deleted Profile` — start, duration,
  Received, Sent (headers; the menu line keeps the arrows: AppKit draws it), end) newest first, `Clear History` (confirm).

## 3. Out of Scope

- Per-app or per-host traffic, graphs, exporting history.
- History for the time the Agent wasn't running (Known limit 1).

## 4c. Technical Requirements — Desktop

- Design reference: 009's menu; 011's Settings window.
- Menus / windows: the counter line; the Settings window gains a tab bar `Profiles` (everything it shows today) / `History`; the History tab: the table (columns and texts as D7 of 027-log-plan.md), `Clear History`, its confirm (`Clear all <n> sessions? This can't be undone.`, buttons `Clear History` / `Cancel`; Return and Escape cancel) and the notes `No sessions yet` / `History could not be read`.
- Platform code: `getifaddrs` in `platform/ifstats` behind a trait (fake in tests).
- Threads: counter reads and history writes on a worker; menu refresh through the proxy.
- Stored data: `history.jsonl` — ids, timestamps, numbers and end kinds only (no IP, server,
  username or SSID).
- Processes and IPC: none new.
- OS states: the interface disappears (drop) → last counters kept for the record; Agent quits
  with a session open → record `AgentQuit` with the bytes so far; sleep (014) → record ends
  `Suspended`, the resumed session is a new record.
- Accessibility: table columns have headers; the counter line is readable by VoiceOver.

## 5. Functional Requirements

- FR-STAT-001 — full: statistics — bytes in/out while connected, and a connection history.

## 6. Acceptance Criteria

- The counter line shows the interface's bytes since `Connected`, formatted as stated, refreshed
  every 5 s while connected and never when not connected (FR-STAT-001).
- The interface is matched by the assigned IP; no match → the line shows `—` (FR-STAT-001).
- Each session end writes exactly one record with the fields in §2 and the right `end` kind
  (table test over 009/010/014 transitions) (FR-STAT-001).
- The file keeps at most 200 records and none older than 90 days after pruning; a corrupt session line is
  skipped and counted (a first line: Known limit 12); a missing file is created (FR-STAT-001).
- The History tab lists records newest first; a deleted Profile shows `deleted Profile`;
  `Clear History` (after confirm) removes every record from the file (only its `{"version":1}` header line stays) (FR-STAT-001).
- No record contains an IP, server, username or SSID (schema test with `deny_unknown_fields`)
  (FR-STAT-001).

## 8. Edge Cases

- Counter wrap (32-bit `if_data` on some paths) → handled by using 64-bit counters or delta
  arithmetic.
- Two `Connected` events in one session (openconnect's own reconnect) → one record, counters
  continue.
- Clock change → durations use the monotonic clock; timestamps are wall clock.
- Known limits:
  1. Sessions while the Agent wasn't running are recorded only from when it reattaches.
  2. Counters are for the whole utun interface (all traffic through the Tunnel).
  3. The menu library doesn't report when the menu opens, so the counter line refreshes every
     5 s while connected (017's idle budget is measured disconnected).
  4. A record's bytes are those of the last reading, at most 5 s before the session ended.
  5. The counters are 32 bit (macOS `getifaddrs`): more than 4 GiB in one direction between two readings (5 s) is undercounted by a multiple of 4 GiB, and a reattached session's first reading counts the interface's total modulo 4 GiB.
  6. `Quit and Keep VPN Running` writes an `AgentQuit` record; the session reattached at the next start is a new record that counts again from the interface's start, so the two overlap.
  7. An Agent crash, SIGKILL, or a SIGTERM / SIGINT (the Agent installs no signal handler) writes no record for the open session; the next start records it from the reattach (Known limit 1).
  8. When the interface is replaced within a session (a new `utun`) or vanishes and comes back, the bytes between the last reading of the old one and the first of the new one are not counted.
  9. The open History tab does not refresh when a session ends; selecting `Profiles` and then `History` again reloads it.
  10. Durations use the monotonic clock, which doesn't advance while the Mac sleeps: a session that stays `Connected` across a sleep (its `Suspend` failed) shows a duration without the sleep time.
  11. A drop's record is written when the Reconnect policy decides (up to its 10-minute budget); the Agent quitting before that writes it as `Dropped`.
  12. A `history.jsonl` whose first line is neither the version 1 header `{"version":1}` nor a session record (another version, a header this Agent can't read, a corrupt first line), over 1 MiB, or not a regular file is neither read nor written (one `history_save_failed` warning / the tab shows `History could not be read`); `Clear History` replaces a file or symlink at the path.
  13. Two `utun` interfaces holding the assigned IP: the first in `getifaddrs` order is counted.
  14. When the user clicks Connect of the same Profile just as the policy's own immediate attempt (after `CookieRejected`) has already sent its `Connect` (the attempt's cancel flag is checked before the socket opens, not after), the Tunnel that comes up is the policy's but the dropped session is recorded `Dropped` (the user's step ended the run).
  15. When a lost update (`Lagged`) hides the end of a teardown the user did not start, the next state ends the session `Dropped` (a sleep's `Suspended` lost this way is recorded `Dropped`); a user Disconnect that failed before its teardown (Helper unreachable) leaves `user_disconnect` set, so a later end of that session other than `Idle` / `Suspended` is recorded `Disconnected`.
  16. The logout / restart / shutdown path (AppKit `terminate:` → winit `exiting`) is exercised only by QA (§11, DF17); the automated tests run the controller's `shutdown` it calls.
  17. `UserStepMsg::record` feeds the `Tracker` passed to it, not necessarily the controller's; the ordering guarantee is by construction of the message, and the controller is the only production caller (plan review r1 N1, accepted).
  18. `Tracker`, `Session` and `traffic::IfEntry` print the assigned IP in their `Debug` output; nothing logs them today, and a later task that logs them must redact it (security review r1 N1, accepted).
  19. A directory at `.history.jsonl.tmp` makes every save fail, `Clear History` included; only a process running as the same user can place it, which is outside the threat model (security review r1 N2, accepted).
  20. A version 1 `history.jsonl` left at a wider mode by someone else keeps that mode until the Agent next writes it; every file the Agent writes is 0600 (security review r1 N3, accepted).
  21. A first line with a duplicate key, `{"version":2,"version":1}`, is read as version 1 (the JSON parser keeps the last key); no conforming writer produces it and only a same-user process could plant it, outside the threat model (review r2 N1, accepted).

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]. `history.jsonl` lines are parsed with
  `deny_unknown_fields` and a 4 KiB line cap; bad lines are skipped.

## 9. Dependencies

- 011 (Settings window for the History tab), 014 (`Suspended` end kind; through it 009, 010,
  007).

## 9b. Interactions with merged work

- 009's menu gains the counter line and its 5 s timer (only while connected; 017's idle budget
  is measured disconnected and is unaffected).
- 010/014's states feed the `end` kinds.
- 011's Settings gains a tab.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `getifaddrs` `AF_LINK` entries carry `if_data` with 32-bit byte counters on macOS; the Agent adds deltas modulo 2³² (§8).

## 11. QA Notes

- Connect, download a large file → the counter line grows; disconnect → History shows the session
  with sensible bytes and "Disconnected"; kill openconnect (`sudo pkill -9 openconnect`) → once
  the Reconnect policy reconnects, History shows the dropped session as "Reconnected" and the
  reconnected Tunnel as a new session; cancel the reconnect instead → "Dropped"; let it give up
  (network pulled) → "Gave up: <reason>".
- log out (or restart) with a Tunnel connected → after logging back in, History shows that session as "Agent quit" with its bytes; kill the Agent instead (`kill <pid>`) → no record for it (Known limit 7).

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Fake interface counters → the formatted line at each unit boundary; `—` with no match.
- [ ] Timer runs only while connected (injected clock).
- [ ] Each transition → one record with the right `end`.
- [ ] Pruning: 201 records / a 91-day-old record → removed; corrupt line skipped; missing file.
- [ ] History tab order, deleted-Profile label, Clear History.
- [ ] Record schema refuses extra fields (no IP/server/username/SSID).
- [ ] Core history and formatting in `ocui-core`; I/O on a worker.

## 14. Spec Reference Summaries (Pre-fetched)

- §F14: statistics — bytes in/out, connection history.
- architecture.md _Data_: local files only, no telemetry; AGENTS.md: no personal data in logs.
