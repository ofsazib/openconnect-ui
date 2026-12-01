verdict: FAIL
mode: plan
pass_sha: beb3ede2d41aa80a569b6a2d234a733d0b6f6130

# 037 — plan review, round 1

Scope: task doc, `037-log-plan.md` (plan commit 3f57da1, HEAD beb3ede), spec_refs (requirements row NFR-REL-002, app.md _Menu-bar app_), `general.md` → _Claims and guards_ / _Guards_. No source, tests, make targets or probes (plan mode). Full gate not run, by policy. 4.0 reuse check: N/A — plan mode, nothing built.
One fact checked outside the repo, read-only: the cargo registry has `tray-icon-0.26.1` `TrayIcon::show_menu` (lib.rs:695, macos/mod.rs:254), so the plan's tray call exists; `winit-0.30.13` has no `Reopen` / `applicationShouldHandleReopen` hook.

## Decisions D1–D4 (asked for by the orchestrator)

| # | ruling | reason |
| --- | --- | --- |
| D1 | accept | The second launch is the Agent binary, so 036's `.cli`-only rule would refuse every hand-over in a team-id build. Widening to `requirement(team)` gives no new capability: code with the Agent's identifier already passes the Helper's `requirement(team)` and can Connect/Disconnect there directly. The guard stays closed (two identifiers under the team anchor; anything else → `PeerRejected`), and G3 has a test. Non-blocking note: least privilege (Agent identity → `Activate` only) is possible later by checking the two requirements separately. |
| D2 | accept | Matches task §4c ("handled on the runtime and forwarded"); Known limit 2 states the cost. |
| D3 | accept | Small, no new state; DF16 gives the text. |
| D4 | accept | Keeps NFR-PERF-001's measurement unchanged; Known limit 4 + DF13. |

## Checklist

| item | result |
| --- | --- |
| 1 Threat model / refusal shapes | pass for G1–G3. G4's threat line is incomplete (F5) |
| 2 Every kind | FAIL: F1 (LaunchServices reopen), F2 (holder still starting; control socket at its client cap) |
| 3 Locks | pass: one flock, nothing else held while it is taken, no other writer of `agent.lock` |
| 4 AC → test row | FAIL: F3 (AC1 / §13 line 1 "no tray" rests on a read check) |
| 5 Known limits | FAIL: F2's kinds are missing from the limits |
| 6 Siblings | pass (the reopen path is reported under F1) |
| 7 Doc fixes | FAIL: F4 (§8b text now false), F5 |
| 8 Outbound order | N/A — no outbound call or job |
| 9 Known traps / stale text | FAIL: F4 (stale "orchestrator decides" / "§8b N/A" text) |

The plan's _Self-review_ marked items 2, 4, 5, 7 and 9 as passing. They fail as shown here.

## Findings (most severe first)

### F1 — A launch kind is missing: a double-click / `open -a` while the app runs never starts a second process
- Where: plan _Architecture_ / _Siblings_ / Test table. Task §1 ("double-click, login item plus a manual start") and §11 QA ("double-click it again in /Applications → the menu opens").
- What's wrong: when the app is already running, macOS LaunchServices does not start a new process for a Finder double-click, Dock, Spotlight or `open -a` (without `-n`). It sends a reopen Apple event (`kAEReopenApplication`) to the running Agent instead. The plan only handles a second *process* (the flock and the hand-over). winit 0.30.13 has no reopen hook. So the QA scenario that matters most ends with nothing shown, and the plan has no row that classifies this kind.
- Fixed looks like: the plan lists the launch kinds as a closed list: (a) a second process via `open -n`, a direct exec or a login-item race → flock + hand-over; (b) a LaunchServices reopen → either a handler (an `NSAppleEventManager` handler for `kAEReopenApplication`, installed on the main thread after the tray exists, that sends `UiMsg::Activate(Menu)`), with a test row (unit: handler → `UiMsg::Activate(Menu)`, plus a QA row), or a Known limit with exact DF text for task §1 / §11. Any other kind gets a stated outcome.
- Class: the plan's launch-kind classification is incomplete.

| shape | result in plan |
| --- | --- |
| `open -n -a "OpenConnect UI"` | covered (second process) |
| exec of `MacOS/agent` | covered |
| Finder double-click while running | missing (reopen event, no process) |
| `open -a "OpenConnect UI"` (no `-n`) while running | missing (reopen) |
| Dock / Spotlight / Launchpad while running | missing (reopen) |
| login item already running + manual double-click (§1) | missing (reopen, not a race) |

### F2 — Missing hand-over kinds: holder still starting, control socket at its client cap
- Where: plan `claim` loop / `NoAnswer` list / Known limits / AC5(b) row.
- What's wrong: the first Agent takes the lock before Profiles, settings and tray, and binds `agent.sock` only after them. A second launch during that window gets `Absent`/`Refused` until the 2 s deadline. A slow start (a Profiles start-up error dialog, a Keychain prompt, a cold GUI start) then gives the second launch the "not responding" alert and exit 1, even though the first Agent is healthy. In the same way, 036's 4-client cap held by `ocui` clients for 2 s → alert. Neither kind is listed or written as a Known limit (only Quit > 2 s is, as limit 5). AC5(b) relies on the winner binding within 2 s. If the loser reaches `NotResponding`, the real `MacAlert.runModal` blocks, so the race test hangs (and leaves children behind) instead of failing cleanly.
- Fixed looks like: add both kinds to the plan's closed list with their outcomes. Then either (i) bind the control socket earlier, or (ii) add Known limits with DF15 text: "6. A second launch while the first Agent is still starting (lock taken, control socket not yet bound) for more than 2 s shows the not-responding alert and exits 1." and "7. A second launch while 036's 4 control clients are all connected for 2 s shows the alert and exits 1." AC5(b) gets a bounded wait that SIGKILLs both children and fails with a message on timeout, and it asserts that the loser never logged `instance_not_responding`.
- Class: the hand-over outcome classification is incomplete, and a known limit is left implied.

| shape | result in plan |
| --- | --- |
| holder quitting (Quit > 2 s) | Known limit 5 |
| holder answers Hello only | AC3 (d) |
| holder still starting, socket not yet bound | missing |
| holder shows a start-up modal before bind | missing |
| control socket at its 4-client cap | missing |
| AC5(b) loser hits NotResponding (real NSAlert blocks) | not handled in the test |

### F3 — AC1 / §13 line 1 "no tray created (fake tray)" is proved only by a read check
- Where: Test table row AC1 ("No tray created: … read check, main.rs excluded from coverage") and _Siblings_ (`--ping-helper`, 021/022 "read check").
- What's wrong: §13 line 1 asks for a test, and AC1 says "without creating a tray icon, socket or timer". The in-process test only proves that `start` returns `Exit(0)`. Nothing that runs shows `main` returns before `tray::run`, the socket bind or the timers. A read check is not evidence.
- Fixed looks like: add a process row in `single_instance.rs`. Holder A runs as in the AC4 row (temp HOME with `Library/Application Support`, `--perf-quit-after-secs 60 --test-mach-service <absent>`, wait until `agent.sock` accepts). Then run B with `--self-test-quit --test-mach-service <absent>` and assert: exit 0; stdout has no `tray-ready`; B's log has `event="handed_over"` and no control-socket-listening, login-item, connect-on-launch or timer start event; `agent.sock` `(dev, ino)` unchanged. AC5(b) can share the assertions.
- Class: an AC is backed by a read check instead of a test.

| shape | result in plan |
| --- | --- |
| loser creates tray | read check only |
| loser binds socket | in-process inode check (no `main`) |
| loser starts timers / 021 / 022 | read check only |
| loser prints `tray-ready` | not asserted |
| `--ping-helper` takes no lock | read check only (note: acceptable if F3's row also runs `--ping-helper` with the lock held → it still pings) |

### F4 — [wording] §8b and the plan's §8b / D1 rows are stale now that security_sensitive is true
- `docs/03-backlog/tasks/p03-hardening-release/037-single-instance-agent-that-hands-a-second-launch-to-the-first.md` §8b, old → new:
  old: `- [N/A — not security_sensitive or data_loss]. \`Activate\` rides 036's guarded control socket.`
  new: `- \`Activate\` with a bad \`what\` ("menu", "QuitXyz", 1, null), a missing \`what\`, an extra field, a duplicate key → \`Malformed\`; \`Activated\` sent as a request → \`UnknownMessage\`; \`Activate\` before \`Hello\` → \`HelloRequired\`; a second frame → \`UnexpectedMessage\`.`
  `- \`Activate\` from another uid or (team-id build) a signature that is neither \`<bundle id>\` nor \`<bundle id>.cli\` → \`PeerRejected\`, nothing forwarded.`
  `- The second launch's client: a server of another uid, \`Hello{2}\`, an \`Error\` reply, a wrong reply, EOF, a 70 KiB frame → not handed over (alert, exit 1).`
  `- \`agent.lock\` or its directory a symlink, a directory, unwritable → runs without the lock, a warning with no path; the lock fd is close-on-exec.`
  `- A same-uid process that holds \`agent.lock\` and answers the protocol makes a second launch exit 0 (not guarded: a same-uid process can already stop the Agent).`
- `037-log-plan.md:85`, old → new: `| §8b | N/A — task doc: not security_sensitive or data_loss (see D1: the orchestrator may change this) | N/A — task doc |` → `| §8b (security_sensitive: true, D1) | each §8b shape → its row: AC6 rows, AC6 peer rows, G4 table, §8 edge 2 table, lock_fd_is_close_on_exec | planned |`
- `037-log-plan.md:9` (D1 "what it changes"), old → new: `**The orchestrator decides** whether to flip \`security_sensitive\` (and run a targeted security pass).` → `The orchestrator set \`security_sensitive: true\`.`
- Add a DF19 row: task doc §8b old → new as above.

### F5 — [wording] G4's threat line leaves out the same-uid imposter
- `037-log-plan.md:48` (G4 threat line), old → new: `protects against exiting silently when something else serves \`agent.sock\`` → `protects against exiting silently when something that does not speak the protocol, or runs as another uid, serves \`agent.sock\`; does not protect against a same-uid process that holds \`agent.lock\` and answers \`Hello\`/\`Activated\` (it can already stop the Agent)`.

## Notes (non-blocking)
- accept: `claim` going `Held` → failed hand-over → `try_lock` `Unavailable` → `Unlocked` runs a second Agent while the first may still hold the lock. Rare (an errno that changes between two tries), and 036's `LiveSocket` bind refusal is the fallback. Better: after any `Held`, treat `Unavailable` as still `Held`, or list it as a Known limit.
- accept: D1 least-privilege scoping (Agent identity → `Activate` only) deferred to a hardening task; no escalation today (the Helper already accepts the same identity). Flag: guard.

## Commands run

| command | exit |
| --- | --- |
| git fetch origin | 0 |
| git rev-parse HEAD; git status --short; git log --oneline -1 -- 037-log-plan.md | 0 |
| grep tray-icon-0.26.1 show_menu / winit-0.30.13 Reopen (cargo registry, read-only) | 0 |
