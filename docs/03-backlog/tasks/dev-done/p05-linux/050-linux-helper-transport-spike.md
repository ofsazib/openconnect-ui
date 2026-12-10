---
task: 050
title: "[Spike] Linux Helper transport and install design"
type: Spike
priority: P2
status: In Review
epic: Linux support
parent:
depends_on: []
spec_refs: [A8, A1, §Architecture (helper), §Non-functional (Security, Packaging), tech §Helper]
adr_refs: [0001, 0008, 0012, 0014-ship-lgpl-openconnect-dynamically-linked, 0020]
fr_refs: [NFR-PLAT-003, NFR-SEC-005, NFR-PLAT-004]
security_sensitive: true # designs a privileged Helper and its IPC
data_loss: false
estimate: 3
risk: high # security_sensitive; privileged Helper and its IPC
created: 2026-12-10
---

# 050 — [Spike] Linux Helper transport and install design

## 1. Objective

Decide how the privileged Helper runs, is reached and is installed on Ubuntu 24.04, and record it
as an ADR, so tasks 051–056 build one agreed design. The spec amendment A8, the register rows and
the Linux epic land with this task.

## 2. Scope

- Compare two transports for Agent → Helper on Linux:
  (a) a Unix stream socket owned by root, mode 0660, group per the design, with `SO_PEERCRED`
  uid checked on **every message** (each frame carries no identity, so the check binds the
  connection; document how one connection = one peer holds on Linux, unlike A1's macOS concern);
  (b) system D-Bus with a polkit action.
  Recommend one; state what each leaves uncovered.
- systemd unit design: `User=root`, hardening (`ProtectSystem=strict`, `ProtectHome=yes`,
  `NoNewPrivileges=yes`, `PrivateTmp=yes`, `CapabilityBoundingSet=CAP_NET_ADMIN CAP_NET_RAW`,
  `RestrictAddressFamilies`, `DeviceAllow=/dev/net/tun`), socket activation or not; verify each
  setting still lets openconnect create a tun device and run vpnc-script.
- The pinned openconnect path (`/usr/sbin/openconnect` from apt), and the check before use
  (root-owned, not group/world-writable, regular file) — replacing macOS's copy check (task 031).
- `.deb` install/upgrade/remove steps for the Helper (postinst enable+start, prerm stop, purge).
- Which macOS-only features are hidden on Linux and where that decision lives (a `Platform
  capabilities` value in `core`).
- Write the ADR (1–3 sentences + trade-off) in `docs/01-technical-specs/01-architecture/decisions/`.
- A throwaway prototype on an Ubuntu 24.04 VM is allowed; it is not merged.

## 3. Out of Scope

- Any merged product code (tasks 051–056).
- arm64, Ubuntu 22.04, other distros, Flatpak/AppImage/Snap.
- Linux kill switch, Trusted networks, launch at login, hotkey, update check.

## 4c. Technical Requirements — Desktop

- Design reference: none (no UI).
- Platform code: none merged; the ADR names the Linux adapters 051/053 will add.
- Processes and IPC: the decision above; the message set and versioning stay those of tech
  §Helper (unchanged command set).
- Stored data: none.
- OS states: the ADR says what happens on Agent crash (Helper keeps the Tunnel, NFR-REL-001),
  on logout, and on `apt remove` while a Tunnel is up.

## 5. Functional Requirements

- NFR-SEC-005 — design part: the transport, peer check and Helper install, recorded in the ADR.
- NFR-PLAT-003 — design part: feature set and capability flag.
- NFR-PLAT-004 — design part: the cfg / target-gating rules the later tasks follow.

## 6. Acceptance Criteria

- An ADR exists comparing (a) and (b), with the choice, its trade-off, and its known limits (NFR-SEC-005).
- The ADR names the systemd unit settings and states, from the prototype, that openconnect
  connected to the ocserv fixture with them (NFR-SEC-005).
- The ADR states the openconnect path check (owner, mode, file type) (NFR-SEC-005).
- The ADR lists the hidden macOS-only features and the `core` capability value (NFR-PLAT-003).
- The ADR states the rules: Linux code only under `cfg(target_os = "linux")`, Linux crates under
  `[target.'cfg(target_os = "linux")'.dependencies]` (NFR-PLAT-004).
- Amendment A8, the 8 register rows and the Linux epic row are on this branch.
- No file outside `docs/` changes (macOS no-regression: `git diff --stat origin/dev` shows docs only).

## 8. Edge Cases

- Agent and Helper versions differ after a partial upgrade: the existing version field refuses.
- Another local user on the same machine: the uid check refuses them.
- Known limits: root on the machine can always talk to the Helper; out of scope (same as macOS).

## 8b. Hostile shapes

- Design only: the ADR lists the shapes task 053 must refuse — a peer with another uid; a
  peer that connects then forks/passes the fd; an unknown command; a wrong version; an oversize
  frame; a Profile field carrying a path or extra argument; a replaced, symlinked or
  group-writable openconnect binary.

## 9. Dependencies

- None (first task of the epic).

## 9b. Interactions with merged work

- ADR 0012 (XPC transport) and A1 stay valid for macOS; the new ADR applies to Linux only.

## 10. Implementation Notes (optional)

- `SO_PEERCRED` via the `nix` crate or std's `UnixStream::peer_cred` (unstable; check). Non-binding.

## 11. QA Notes

- Nothing to QA; the ADR is reviewed by a human (security_sensitive).

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

Testing skipped — Spike: no merged code. The prototype connection to ocserv is recorded in the ADR.

### Negative and concurrency

- N/A — Spike; the refused shapes are listed in 8b for task 053's tests.

### Desktop

- [ ] macOS no-regression: Given this branch, When `git diff --stat origin/dev` runs, Then only `docs/` files change.

## 14. Spec Reference Summaries (Pre-fetched)

- A8: Linux build for Ubuntu 24.04 x86_64, core features, systemd Helper, apt openconnect, .deb then apt repo; macOS unchanged.
- A1 / ADR 0012: on macOS the Helper is an XPC Mach service checking the peer on every message, because a Unix socket cannot name a frame's sender.
- ADR 0001: Agent (user) / Helper (root) split; the Helper has a fixed command set and takes no paths or free-form arguments.
- Invariant (AGENTS.md): secrets reach openconnect only on stdin; never argv, env, files or logs.
