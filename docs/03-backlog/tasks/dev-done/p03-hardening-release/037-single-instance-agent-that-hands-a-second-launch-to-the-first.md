---
task: 037
title: [Desktop] Single-instance Agent that hands a second launch to the first
type: Story
priority: P3
status: Merged to dev
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [036]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # app.md _Menu-bar app_ (single instance); spec §Non-functional (Reliability)
adr_refs: []
fr_refs: [NFR-REL-002]
security_sensitive: true # plan D1: the second launch (the Agent binary) must pass 036's control-socket signature check, so that check widens from the CLI identifier to app-or-CLI (a guard change)
data_loss: false
estimate: 2
created: 2026-11-25
---

# 037 — [Desktop] Single-instance Agent that hands a second launch to the first

## 1. Objective

Make sure only one Agent runs per user: a second launch (double-click, login item plus a manual
start, `open -n`) hands over to the running one — which shows its menu — and exits, so there are
never two menu-bar icons fighting over the Helper.

## 2. Scope

- New register row NFR-REL-002: "Only one Agent runs per user; a second launch hands over to the
  first" (source: app.md _Menu-bar app_; recorded in the register's change log for the spec's next
  version).
- Agent start: take an exclusive non-blocking `flock` on
  `~/Library/Application Support/dev.ofsazib.openconnect-ui/agent.lock` (0600) before creating the
  tray, the control socket or any timer; hold it for the process lifetime (released by the OS on
  exit or crash).
- Lock held by another process → connect to 036's control socket and send `Activate { what: Menu
| Settings }` (`Settings` when launched with `--settings`; a first launch with `--settings` opens Settings at start), wait up to 2 s for `Activated`, then
  exit 0; if the socket doesn't answer → show an alert `OpenConnect UI is already running but not
responding` and exit 1.
- The running Agent handles `Activate`: opens the tray menu (`Menu`) or brings the Settings window
  forward (`Settings`).
- A LaunchServices reopen of the running app (double-click, `open -a`, Dock, Spotlight: no new process) opens the running Agent's menu through a `kAEReopenApplication` handler.
- `--self-test-quit` and test runs use a temp Application Support dir, so tests never collide with
  a real running Agent.

## 3. Out of Scope

- Multiple users on one Mac (each user has their own lock; the Helper's owner rule, 029, decides
  who can connect).

## 4c. Technical Requirements — Desktop

- Design reference: 009's menu; 011's Settings.
- Menus / windows: the menu opens / Settings comes forward on `Activate`; the "not responding"
  alert.
- Platform code: `flock` (std/libc) in `platform/instance`; opening the tray menu programmatically through `tray-icon`; a `kAEReopenApplication` handler (`NSAppleEventManager`) in `platform/reopen.rs` (ADR 0016).
- Threads: the lock is taken on the main thread at start before the event loop; `Activate` handled
  on the runtime and forwarded to the main thread.
- Stored data: `agent.lock` (empty file).
- Processes and IPC: `Activate { what }` / `Activated` added to 036's control message set (same uid rule; the signature rule accepts `<bundle id>` as well as `<bundle id>.cli`).
- OS states: crash → the OS releases the lock; the next launch takes it; launched at login (021)
  while a manual launch races → one wins the lock.
- Accessibility: the alert is a standard `NSAlert`.

## 5. Functional Requirements

- NFR-REL-002 — full: only one Agent runs per user; a second launch hands over to the first.

## 6. Acceptance Criteria

- A second Agent started while one runs sends `Activate { Menu }`, gets `Activated`, and exits 0
  without creating a tray icon, socket or timer (NFR-REL-002).
- `--settings` on the second launch sends `Activate { Settings }` and the first brings Settings
  forward (NFR-REL-002).
- A lock held by a process whose control socket doesn't answer within 2 s → the alert, exit 1
  (NFR-REL-002).
- After the first Agent is killed with SIGKILL, a new launch takes the lock and starts normally
  (NFR-REL-002).
- Two Agents launched at the same moment → exactly one runs (race test, 20 iterations)
  (NFR-REL-002).
- `Activate` with extra fields → `Malformed`; from another uid → refused (036's rules)
  (NFR-REL-002).

## 8. Edge Cases

- The lock file deleted while the Agent runs → the lock stays held on the open file; a new launch
  creates a new file and could start a second instance (Known limit 1).
- Application Support not writable → the Agent starts without the lock and logs a warning (no
  hand-over).
- Known limits:
  1. Deleting `agent.lock` by hand while an Agent runs defeats the check until the next restart.
  2. The runtime answers `Activated` (D2): a first Agent whose main thread hangs still makes the second launch exit 0 with nothing shown.
  3. An Agent from before task 037 (no lock) still running during an update: the new Agent takes the lock, its control socket is refused (`LiveSocket`), and two Agents run until the old one quits.
  4. `make perf` while the app runs: the measured Agent hands over and exits; the script stops with exit 2 (`the agent exited during the measurement`). README tells to quit the app first.
  5. A first Agent whose Quit takes longer than 2 s (waiting for a Disconnect) when the second launch comes: the second shows the "not responding" alert and exits 1.
  6. A second launch while the first Agent is still starting (lock taken, control socket not yet bound) for more than 10 s (task 037.01; 2 s before it) shows the not-responding alert and exits 1.
  7. A second launch while 036's 4 control clients are all connected for 2 s shows the not-responding alert and exits 1.
  8. In a team-id build the Agent's own identifier passes the control socket's signature check for every control command, not only `Activate` (scoping the Agent identity to `Activate` is deferred to a later hardening task).
  9. A LaunchServices reopen (double-click, `open -a`, Dock, Spotlight while the app runs) that arrives before the event loop has started (before `resumed`) is handled by AppKit's default handler (nothing shown); one after it opens the menu.
  10. That AppKit delivers a reopen event to the handler (the selector wiring in platform/reopen.rs) is checked by QA only (task §11); the automated tests cover the event codes and the forwarder.
  11. `agent.lock` is set to mode 0600 at start; if a same-uid process has replaced it with a hard link to another file, that file's mode changes too (it needs a writer in the 0700 data directory, which can already stop the Agent).
  12. An `Activate` the first Agent acked before a Quit was chosen (the second launch came while the Quit question was open, or just before the Quit click) is followed by that Quit: the second launch has exited 0 and no Agent runs. A Quit chosen first makes every later hand-over retry (Known limit 5). On the perf-deadline and tray-failure exit paths the gate closes in shutdown, just after the exit decision, so the same applies in that short window.

## 8b. Hostile shapes

- `Activate` with a bad `what` ("menu", "QuitXyz", 1, null, a one-key map such as `{"Menu":null}` or `{"Menu":{}}`), a missing `what`, an extra field, a duplicate key → `Malformed` (every control frame is accepted only as the exact JSON its decoded message encodes to; 036's `"profile":{"Default":null}` too); `Activated` sent as a request → `UnknownMessage`; `Activate` before `Hello` → `HelloRequired`; a second frame → `UnexpectedMessage`.
- `Activate` from another uid or (team-id build) a signature that is neither `<bundle id>` nor `<bundle id>.cli` → `PeerRejected`, nothing forwarded.
- The second launch's client: a server of another uid, `Hello{2}`, an `Error` reply, a wrong reply, EOF, a 70 KiB frame → not handed over (alert, exit 1).
- `agent.lock` or its directory a symlink, a directory, unwritable → runs without the lock, a warning with no path; the lock fd is close-on-exec.
- A same-uid process that holds `agent.lock` and answers the protocol makes a second launch exit 0 (not guarded: a same-uid process can already stop the Agent).

## 9. Dependencies

- 036 (Agent control socket and its peer rules).

## 9b. Interactions with merged work

- 036's control message set gains `Activate`/`Activated`; its schema and refusal tests gain rows.
- 000.01's `--self-test-quit` / `tray_quit.rs` and every Agent test use a temp Application Support
  directory.
- 021's launch at login and 022's connect on launch run only in the instance that holds the lock.
- Closes 000.01 Known limit 9 and 009 Known limit 1.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- With the app running, double-click it again in /Applications → the menu opens, no second icon.
  `open -n -a "OpenConnect UI"` → same. Force-quit the app, launch → starts normally.

## 12. Story Points / Estimate

- 2

## 13. Testing Requirements

### Desktop

- [ ] Second launch → `Activate { Menu }` and exit 0, no tray created (fake tray).
- [ ] `--settings` → `Activate { Settings }`.
- [ ] Unresponsive holder → alert and exit 1 (fake socket that never answers).
- [ ] SIGKILL'd holder → next launch takes the lock.
- [ ] Race: two launches × 20 → one runs.
- [ ] `Activate` schema and peer refusals.

## 14. Spec Reference Summaries (Pre-fetched)

- app.md _Menu-bar app_: a menu-bar app runs as a single instance.
- §Non-functional (Reliability): Helper survives Agent crashes; Agent reattaches on restart (one
  Agent at a time keeps this simple).
