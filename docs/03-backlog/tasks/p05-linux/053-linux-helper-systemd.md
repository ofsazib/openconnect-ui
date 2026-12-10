---
task: 053
title: "[Desktop] Linux Helper as a root systemd service with per-message peer check"
type: Story
priority: P2
status: Ready
epic: Linux support
parent:
depends_on: [050, 051]
spec_refs: [A8, A1, §Architecture (helper), NFR-SEC-001, NFR-SEC-003, NFR-REL-001]
adr_refs: [0001, ADR from task 050]
fr_refs: [NFR-SEC-005, NFR-PLAT-003, NFR-PLAT-004]
security_sensitive: true # privileged Helper and its IPC
data_loss: false
estimate: 5
risk: high # privileged Helper, IPC parsing, peer check
created: 2026-12-10
---

# 053 — [Desktop] Linux Helper as a root systemd service with per-message peer check

## 1. Objective

Run the Helper on Linux as a root systemd service reached over the transport chosen in task
050's ADR, checking the peer on every message and launching only the pinned openconnect, so
the Agent can connect, disconnect and reconnect a Tunnel on Ubuntu.

## 2. Scope

- Linux `HelperLink` (Agent side) and Helper server (Helper side) per the 050 ADR; same
  versioned message set and validation as macOS (tech §Helper).
- Peer check on every message: peer uid == the uid the Helper serves (configured at install as
  the installing user's uid; one user, per §Users and scope). Mismatch → message refused, connection closed.
- systemd unit file and hardening per the ADR (shipped by 055; this task adds the file to the repo
  under `packaging/linux/` and a dev install script for testing).
- openconnect launched only from `/usr/sbin/openconnect` after a check: regular file, owned by
  root, not group/world-writable, parent dirs root-owned; fail → refuse with "openconnect is
  missing or unsafe; reinstall the openconnect package."
- Secrets to openconnect on stdin only (`--passwd-on-stdin` / `--cookie-on-stdin`).
- Agent crash: Helper keeps the Tunnel; Agent reattaches on restart (NFR-REL-001).
- `PlatformCapabilities` on Linux: kill switch, Trusted networks, launch at login, hotkey, update check = absent.

## 3. Out of Scope

- `.deb` packaging (055). Linux kill switch. Any macOS change.

## 4c. Technical Requirements — Desktop

- Design reference: none (no UI change; existing Connection state UI reused).
- Platform code: Linux socket/D-Bus and `SO_PEERCRED` only in `platform/linux.rs` of agent and helper.
- Threads: Helper tokio runtime; one task per connection; Tunnel actor unchanged.
- Stored data: Helper config `/etc/openconnect-ui/helper.toml` (served uid only, root 0644); no secrets.
- Processes and IPC: per ADR; frame size cap and version as macOS.
- OS states: suspend/resume via logind `PrepareForSleep` signal (Linux `PowerEvents` adapter) feeds the existing reconnect logic; network change via netlink or NetworkManager signal per plan.
- Accessibility: unchanged.

## 5. Functional Requirements

- NFR-SEC-005 — full.
- NFR-PLAT-003 — Helper and capability part.
- NFR-PLAT-004 — no-regression part.

## 6. Acceptance Criteria

- On Ubuntu 24.04 the Agent connects to the ocserv fixture, disconnects and auto-reconnects (with Session cookie reuse) through the Linux Helper (NFR-PLAT-003).
- Every message from a peer whose uid ≠ the served uid is refused and the connection closed; checked per message by the parsed peer credential, not once per connection only (NFR-SEC-005).
- Unknown command, wrong version and frames over the cap are refused; the dispatcher's default branch refuses (NFR-SEC-005).
- openconnect is started only from the pinned path after the ownership/mode check; a failing check refuses with the stated message (NFR-SEC-005).
- Secrets reach openconnect only on stdin; `/proc/<pid>/cmdline` and `/proc/<pid>/environ` of openconnect contain no secret (NFR-SEC-005).
- Helper keeps the Tunnel when the Agent is killed; the restarted Agent shows Connected (NFR-PLAT-003).
- On Linux, Settings and the tray hide kill switch, Trusted networks, launch at login, hotkey and update check (NFR-PLAT-003).
- macOS no-regression: XPC Helper code untouched beyond 051's port; macOS `make check` green; macOS release files unchanged; manual macOS smoke (connect, reconnect, Helper install/uninstall, kill switch) passes (NFR-PLAT-004).

## 8. Edge Cases

- Helper restarted by systemd mid-Tunnel: openconnect dies; Agent sees Disconnected and the Reconnect policy runs.
- Two Agent connections from the same uid (Agent + `ocui` CLI): both served; Tunnel commands serialised by the Tunnel actor.
- Served uid config missing or unreadable: Helper refuses all messages and logs the reason (ids only).
- Known limits: root can always reach the Helper; a process running as the same user is trusted (same as macOS dev builds).

## 8b. Hostile shapes

- Guard 1 — peer check. Threat: another local user (or a sandboxed service account) drives the
  Helper. Allow-list: peer uid == served uid. Refused: other uid; uid 0 that isn't the served uid
  (logged, refused); a connection whose fd was passed to another process (check re-read per
  message); a peer whose credential can't be read. Default refuses.
- Guard 2 — command dispatch. Allow-list: the fixed versioned command set. Refused: unknown
  command; wrong version; oversize frame; unknown fields; a Profile field with `/`, `--`, NUL,
  newline or a value over its size limit (shared hostile-input corpus groups: path, argv-injection,
  control chars, oversize).
- Guard 3 — binary check. Allow-list: regular root-owned file, mode without g+w/o+w, root-owned
  parent dirs. Refused: missing file; symlink; group-writable; non-root owner; writable parent.

## 9. Dependencies

- 050 (ADR), 051 (ports).

## 9b. Interactions with merged work

- Tunnel actor (030), Reconnect policy and cookie reuse (FR-RECON), CLI companion 036 (uses `HelperLink`): unchanged logic, new transport.
- `fake-openconnect` test fixture: reused on Linux with the pinned-path check pointed at a test root via a cfg(test) seam.

## 10. Implementation Notes (optional)

- `nix::sys::socket::getsockopt(fd, PeerCredentials)` per message. Non-binding.

## 11. QA Notes

- Ubuntu 24.04 VM: install with the dev script, connect/disconnect/reconnect against ocserv, suspend/resume, kill the Agent mid-Tunnel; second local user cannot talk to the Helper.
- macOS smoke list.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Negative and concurrency

- [ ] Refusals: one test per 8b shape for guards 1–3 (other uid, unreadable credential, passed fd, unknown command, wrong version, oversize, unknown field, each hostile Profile field group, missing/symlink/group-writable/non-root/writable-parent binary).
- [ ] State transitions: Connect while Connected → "already connected"; Disconnect while Disconnected → no-op; Helper restart while Connected → Disconnected then reconnect.
- [ ] Races: Agent and CLI send Connect at once → one Tunnel, the other gets "already connecting".
- [ ] Secrets: openconnect cmdline/environ and Helper logs contain no secret; message types holding secrets Debug-redact.
- [ ] Error paths: missing served-uid config; openconnect exits non-zero; socket path busy.

### Desktop

- [ ] Given Ubuntu CI with ocserv, Then connect/disconnect/reconnect with cookie reuse pass.
- [ ] Given Linux, Then capability-hidden rows are absent in Settings and tray model tests.
- [ ] Given logind PrepareForSleep, Then the reconnect path runs (fake signal).
- [ ] Given macOS, When `make check` runs, Then green; manual macOS smoke passes.

## 14. Spec Reference Summaries (Pre-fetched)

- A8 / NFR-SEC-005: Linux Helper is a root systemd service; transport per 050 ADR; uid checked every message; fixed versioned commands; pinned `/usr/sbin/openconnect` checked; secrets on stdin.
- NFR-SEC-003: fixed command set, validated Profile fields, no paths or free-form args.
- NFR-REL-001: Helper survives Agent crashes; Agent reattaches.
