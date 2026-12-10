# Requirements register

One numbered row per requirement in the current interface spec (highest `vN` in
`docs/00-requirements/01-interface-specs/`). It is used to plan epics, link each task to what it delivers, and
track what is built and verified.

## Rules

- **The spec is the source of truth.** Each row is a one-line summary plus a pointer (`§` = the
  interface spec, `tech §` = the technical spec). When a row and the spec disagree, the spec wins
  and the row is fixed. Build and review from the spec section, not from the row alone.
- **Ids are stable.** `FR-<AREA>-NNN` for functional requirements, `NFR-<AREA>-NNN` for quality and
  cross-cutting rules. An id is never renumbered or reused. New rows go at the end of their area.
- **No row without a source.** A row needs a spec section or a recorded decision (an ADR, or a
  new spec version). Scope that arrives any other way goes to the user first.
- **Out of scope is not listed.** Deferred and removed items get no rows.
- **Traceability:** row → task (`fr_refs` in the task doc) → Acceptance Criteria → tests (the
  task's impl log, _AC → test_ table) → QA on `main`.

### Status

| Status        | Meaning                                                                                                                                  | Set by                                    |
| ------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `Open`        | No task covers it yet                                                                                                                    | —                                         |
| `Planned`     | At least one task doc lists it in `fr_refs`                                                                                              | `create-task`, when it writes the task    |
| `Implemented` | Every task that lists it is `Merged to dev` or later                                                                                     | orchestrator, with the task status update |
| `Verified`    | Every task that lists it is `Done` (QA passed on `main`)                                                                                 | orchestrator, with the task status update |
| `Changed`     | The requirement changed after it was built; the code still does the old version. Moves back to `Planned` when the rework task is written | `create-task`, in the change path         |
| `Removed`     | The spec dropped it. The row stays so the id is never reused                                                                             | `create-task`, in the change path         |

An FR may need more than one task (for example, the API in one task and the screen in another). It
stays `Planned` until all of them are merged. NFR rows apply to every task that touches them.
Their status stays `Open` until the task that builds the shared mechanism sets them to `Planned`.

### When a requirement changes

1. **The spec changes first**, in one of two ways:
   - **Amendment** (the default for a small change): edit the current spec in place. Add a row
     `A<n>` (date, change, why, sections) to its _Amendments to v<N>_ table, and put an
     "Amended (A<n>, date)" note at each changed section.
   - **New version** (keeping the old file): for a round of client feedback, a change that
     reopens a recorded decision, or one that touches many sections. It opens with a _What
     changed_ table.

   A technical change becomes an ADR, or an amendment / new version of the tech spec the same
   way. Never edit a row without that source.

2. **Find the impact.** List the rows whose spec sections changed. Their _Tasks_ cells give every
   task, and those tasks' impl logs give every test, that the change touches.
3. **Update each row**, keeping its id:

   | Change                             | Row                                | Status                    | Work                                                                               |
   | ---------------------------------- | ---------------------------------- | ------------------------- | ---------------------------------------------------------------------------------- |
   | Wording only, same behavior        | Edit text and spec ref             | unchanged                 | none                                                                               |
   | Behavior change, no task built yet | Rewrite                            | unchanged                 | A `Ready` task doc is edited. A running task: see step 4                           |
   | Behavior change, already built     | Rewrite                            | `Changed`, then `Planned` | A follow-up task `PPP.SS` (`parent:` = the task that built it) is added to _Tasks_ |
   | Requirement dropped                | Keep; strike the text with `~~…~~` | `Removed`                 | If built, a follow-up task removes the code                                        |
   | New requirement                    | New row at the end of its area     | `Open`                    | Planned like any other row                                                         |

4. **A running task is not rescoped mid-loop.** A task that is `In Progress`, `Changes Requested`
   or `In Review` finishes on the old version, and the change comes as a follow-up task. The one
   exception: when the old behavior must never ship (money, security, data loss), the orchestrator
   sets the task `Blocked`, and the user decides whether to edit or cancel it.
5. **Log it** in the _Change log_ at the end of this file, in the same commit as the row edits.

### Areas

One short prefix per functional area of the spec; add a row when the first requirement of a new
area is written.

| Prefix | Area                                                                 |
| ------ | -------------------------------------------------------------------- |
| PLAT   | Platform and scope (macOS versions, openconnect, protocols)          |
| ARCH   | Process split: Agent, Helper, core                                   |
| SEC    | Secrets, Helper socket, command set                                  |
| REL    | Reliability across restarts                                          |
| PERF   | Resource use                                                         |
| PKG    | Bundle, signing, notarization                                        |
| TEST   | Gates and integration tests                                          |
| FND    | Walking skeleton                                                     |
| MENU   | Menu-bar item and menu                                               |
| PROF   | Profiles                                                             |
| CRED   | Keychain credentials                                                 |
| CONN   | Connect / disconnect through the Helper                              |
| RECON  | Reconnect policy                                                     |
| CERT   | Server fingerprint pinning                                           |
| NOTIF  | Notifications                                                        |
| LOG    | Logs                                                                 |
| AUTH   | MFA and SSO                                                          |
| AUTO   | Automation (login item, connect on launch, Trusted networks, hotkey) |
| NET    | Routing, DNS, kill switch                                            |
| STAT   | Statistics and history                                               |
| IMP    | Import                                                               |
| UPD    | Auto-update and release builds                                       |
| CLI    | Command-line companion                                               |

Spec = `docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md`; `§F<n>` is
item n of its _Features_ list.

---

## Non-functional and cross-cutting requirements

| ID           | Requirement                                                                                                                                                                                                                             | Spec                   | Epic                  | Tasks                                    | Status      |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- | --------------------- | ---------------------------------------- | ----------- |
| NFR-PLAT-001 | Runs on macOS 13+ (the Rust binaries); a release's minimum is the highest minos of its bundled openconnect (cask `depends_on macos`, per architecture), Apple Silicon and Intel; single user on their own Mac                           | §Users and scope       | p01-mvp               | 017, 034, 034.01, 034.02, 034.04, 034.05, 017.01 | Implemented |
| NFR-PLAT-002 | Wraps the installed `openconnect` (Homebrew, v9.x), never reimplements protocols; supports `anyconnect`, `gp`, `pulse`, `nc`, `f5`, `fortinet`, `array` (AnyConnect/ocserv primary)                                                     | §Users and scope       | p01-mvp               | 005, 020, 031                            | Implemented |
| NFR-ARCH-001 | Two binaries plus a shared crate: `agent` (user, menu bar, no Dock icon unless a window is open (FR-MENU-003)), `helper` (root LaunchDaemon, the only thing that runs openconnect, never touches the Keychain), `core` (OS-neutral lib) | §Architecture, spec A6 | p01-mvp               | 002, 029                                 | Implemented |
| NFR-SEC-001  | Secrets flow Keychain → Agent → XPC → Helper → openconnect stdin (`--passwd-on-stdin` / `--cookie-on-stdin`); never in argv, env, logs or files                                                                                         | §Architecture          | p01-mvp               | 006, 008                                 | Implemented |
| NFR-SEC-002  | Helper listens on the XPC Mach service `<bundle id>.helper` (amendment A1); peer code signature (release builds) and UID checked on every message                                                                                       | §Non-functional        | p01-mvp               | 002, 029, 030, 030.01, 030.02, 030.02.01 | Implemented |
| NFR-SEC-003  | Helper accepts only its fixed command set with validated Profile fields (no arbitrary args or paths); openconnect and its libraries run only from a root-owned copy checked against a root-owned SHA-256 manifest (amendment A2)        | §Non-functional        | p01-mvp               | 005, 006, 031, 031.01, 031.02            | Implemented |
| NFR-REL-001  | Helper survives Agent crashes; Agent reattaches to a running Tunnel on restart                                                                                                                                                          | §Non-functional        | p01-mvp               | 006, 009                                 | Implemented |
| NFR-REL-002  | Only one Agent runs per user; a second launch hands over to the first                                                                                                                                                                   | app.md _Menu-bar app_  | p03-hardening-release | 037, 037.01                              | Implemented |
| NFR-PERF-001 | Idle Agent under 30 MB RSS and ~0 % CPU                                                                                                                                                                                                 | §Non-functional        | p01-mvp               | 017, 030.02.02                           | Implemented |
| NFR-PKG-001  | `.app` bundle with the embedded Helper and its LaunchDaemon plist; ad-hoc signing, no Developer ID or notarization (amendment A2)                                                                                                       | §Non-functional        | p03-hardening-release | 028, 029, 029.01, 048, 048.01, 049                    | Implemented |
| NFR-TEST-001 | Gate: `cargo fmt`, `cargo clippy -D warnings`, `cargo test`, `cargo deny`, run natively on macOS; `core` stays platform-neutral so most logic is tested off macOS                                                                       | §Build and test        | p00-foundation        | 000.01, 000.01.01                        | Implemented |
| NFR-TEST-002 | Integration test against a local `ocserv` (Docker) for connect, reconnect and Session cookie reuse, as a separate `make` target outside `check`                                                                                         | §Build and test        | p01-mvp               | 016                                      | Implemented |
| NFR-UX-001   | Modern macOS look: Settings with sidebar and grouped rows, live light/dark theme, menu-bar popover with a status card; every action, shortcut and accessibility label kept                                                              | spec A3                | p04-ui-refresh        | 042, 043, 043.01, 043.03, 045.03         | Implemented |
| NFR-UX-002   | Visual refresh (A5): body text ≥15 pt, titles 22–24 pt, dark-first palette following the macOS appearance live, summary cards, status-dot Profile rows, "In Keychain" credentials, monospace hosts/timers/fingerprints                  | spec A5                | p04-ui-refresh        | 045, 045.01, 045.02, 045.03, 045.04      | Implemented |
| NFR-PLAT-003 | Linux build (A8): Ubuntu 24.04 x86_64, core feature set (Profiles, credentials, connect/disconnect/auto-reconnect, Session cookie reuse, Server fingerprint, OTP/TOTP, notifications, logs); kill switch, Trusted networks, launch at login, global hotkey and update check hidden on Linux; openconnect from apt at `/usr/sbin/openconnect` | spec A8 | p05-linux | 050, 053 | Planned |
| NFR-PLAT-004 | Linux support leaves the macOS build unchanged: Linux code only under `cfg(target_os = "linux")`, Linux crates target-gated, macOS `make check` green, macOS release jobs and packaging untouched | spec A8 | p05-linux | 050, 051, 052, 053, 054, 055, 056 | Planned |
| NFR-SEC-004  | On Linux the VPN password, TOTP secret and Session cookie live only in the Secret Service (collection = bundle id), read just in time as SecretString; no file fallback | spec A8 | p05-linux | 052 | Planned |
| NFR-SEC-005  | Linux Helper: root systemd service; transport per the task 050 ADR; peer uid checked on every message; same fixed, versioned command set; pinned openconnect checked before use; secrets on stdin only | spec A8 | p05-linux | 050, 053 | Planned |
| NFR-UX-003   | On Linux the tray shows a native libappindicator menu with the popover's actions (Connect/Disconnect per Profile, status, Settings, Quit); egui windows unchanged | spec A8 | p05-linux | 054 | Planned |
| NFR-TEST-003 | Ubuntu 24.04 CI gate (fmt, clippy, test, deny) alongside the unchanged, still-required macOS gate | spec A8 | p05-linux | 054 | Planned |
| NFR-PKG-002  | `.deb` (cargo-deb) attached to the GitHub release by a separate job that cannot block the macOS release; depends on openconnect, installs the Helper's systemd unit | spec A8 | p05-linux | 055 | Planned |
| NFR-PKG-003  | Signed apt repository on GitHub Pages; signing key only in GitHub Secrets | spec A8 | p05-linux | 056 | Planned |

## Foundation

| ID         | Requirement                                                                                                                                                                                                                             | Spec              | Epic           | Tasks             | Status      |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------- | -------------- | ----------------- | ----------- |
| FR-FND-001 | Walking skeleton: workspace with `core`, `agent`, `helper`; Agent shows a tray icon with "Quit"; Helper starts, listens on its socket and answers `ping`; `core` has the IPC types with a round-trip test; `make check` passes on macOS | §Walking skeleton | p00-foundation | 000.01, 000.01.01 | Implemented |

## MVP: menu bar, Profiles, Keychain, connect and auto-reconnect

| ID           | Requirement                                                                                                                                                                                  | Spec             | Epic           | Tasks                                               | Status      |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | -------------- | --------------------------------------------------- | ----------- |
| FR-MENU-001  | Menu-bar icon reflects the Connection state: disconnected, connecting, connected, reconnecting, error                                                                                        | §F1              | p01-mvp        | 007, 009, 043, 043.01, 043.02, 043.02.01, 043.02.02 | Implemented |
| FR-MENU-002  | Menu: connect/disconnect per Profile, status line (Profile, assigned IP, uptime), "Settings…", "View logs", "Quit"                                                                           | §F1              | p01-mvp        | 009, 011, 043, 043.01                               | Implemented |
| FR-MENU-003  | Dock icon while an Agent window is open, removed when the last window closes; closing windows never quits the Agent; adding a Profile keeps Settings open with the new Profile selected (A6) | spec A6          | p04-ui-refresh | 046                                                 | Implemented |
| FR-PROF-001  | Add, edit, delete and duplicate Profiles (name, server URL, protocol, username, auth group, options)                                                                                         | §F2, §Vocabulary | p01-mvp        | 001, 011                                            | Implemented |
| FR-PROF-002  | Profiles stored as TOML in `~/Library/Application Support/<app>/profiles.toml`, with no secrets in it                                                                                        | §F2              | p01-mvp        | 001                                                 | Implemented |
| FR-CRED-001  | Password stored per Profile as a Keychain generic-password item (service = bundle id, account = `profile-id:username`)                                                                       | §F3              | p01-mvp        | 004                                                 | Implemented |
| FR-CRED-002  | "Remember password" toggle and "Forget password" action per Profile                                                                                                                          | §F3              | p01-mvp        | 011                                                 | Implemented |
| FR-CRED-003  | Password prompt dialog when none is stored or authentication fails                                                                                                                           | §F3              | p01-mvp        | 012                                                 | Implemented |
| FR-CONN-001  | Connect and disconnect through the Helper, with clean teardown (SIGINT → wait → SIGTERM) so routes and DNS are restored                                                                      | §F4              | p01-mvp        | 006, 009                                            | Implemented |
| FR-RECON-001 | Short drops handled by openconnect's own `--reconnect-timeout`                                                                                                                               | §F5              | p01-mvp        | 005                                                 | Implemented |
| FR-RECON-002 | On unexpected Tunnel exit, retry with exponential backoff and jitter (e.g. 2 s → 60 s cap), reusing the Session cookie first, then full authentication                                       | §F5              | p01-mvp        | 008, 010, 045.02                                    | Implemented |
| FR-RECON-003 | Re-check on network change and on wake; disconnect cleanly before sleep                                                                                                                      | §F5              | p01-mvp        | 014                                                 | Implemented |
| FR-RECON-004 | Give up after N failures or on authentication rejection, and notify                                                                                                                          | §F5              | p01-mvp        | 010, 015, 045.02                                    | Implemented |
| FR-CERT-001  | First connect shows the Server fingerprint, stores it in the Profile and passes `--servercert`; a mismatch warns loudly                                                                      | §F6              | p01-mvp        | 007, 013                                            | Implemented |
| FR-NOTIF-001 | Notifications for connected, disconnected, reconnecting and failed (with reason)                                                                                                             | §F7              | p01-mvp        | 015, 045.02                                         | Implemented |
| FR-LOG-001   | Rolling log file with secrets redacted, `tracing` levels; "View logs" opens it                                                                                                               | §F8              | p01-mvp        | 003, 009                                            | Implemented |

## MFA, SSO, launch at login, Trusted networks, split tunnel

| ID          | Requirement                                                                                   | Spec | Epic                | Tasks       | Status      |
| ----------- | --------------------------------------------------------------------------------------------- | ---- | ------------------- | ----------- | ----------- |
| FR-AUTH-001 | Prompt for an OTP; optionally store a TOTP secret in the Keychain and use `--token-mode=totp` | §F9  | p02-auth-automation | 018, 019    | Implemented |
| FR-AUTH-002 | SAML/SSO login through `--external-browser` for gateways that need web login                  | §F10 | p02-auth-automation | 020         | Implemented |
| FR-AUTO-001 | Launch at login (`SMAppService.mainApp`)                                                      | §F11 | p02-auth-automation | 021, 021.01 | Implemented |
| FR-AUTO-002 | Connect on launch, per Profile                                                                | §F11 | p02-auth-automation | 022         | Implemented |
| FR-AUTO-003 | Trusted networks: no auto-connect (or disconnect) on listed SSIDs                             | §F12 | p02-auth-automation | 023, 023.01 | Implemented |
| FR-AUTO-004 | Global hotkey toggles the default Profile                                                     | §F15 | p02-auth-automation | 022, 024    | Implemented |
| FR-NET-001  | Per-Profile vpnc-script path (e.g. `vpn-slice`) and extra routes                              | §F13 | p02-auth-automation | 025         | Implemented |
| FR-NET-002  | Per-Profile DNS override                                                                      | §F13 | p02-auth-automation | 026         | Implemented |
| FR-STAT-001 | Statistics: bytes in/out and connection history                                               | §F14 | p02-auth-automation | 027, 045.02 | Implemented |

## Kill switch, import, signed and notarized releases

| ID         | Requirement                                                                                                                                   | Spec | Epic                  | Tasks                                            | Status      |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ---- | --------------------- | ------------------------------------------------ | ----------- |
| FR-NET-003 | Kill switch: pf rules block non-Tunnel traffic while "connected" is the desired state                                                         | §F16 | p03-hardening-release | 032                                              | Implemented |
| FR-IMP-001 | Import Profiles from AnyConnect XML and from openconnect command lines                                                                        | §F17 | p03-hardening-release | 033                                              | Implemented |
| FR-UPD-001 | Ad-hoc signed app per architecture published by CI to a GitHub release and the Homebrew tap (cask); updates via `brew upgrade` (amendment A2) | §F18 | p03-hardening-release | 034, 034.01, 034.02, 034.03, 034.04, 034.05, 048, 048.01 | Implemented |
| FR-CLI-001 | CLI companion (`ocui connect work`) talking to the same Helper                                                                                | §F19 | p03-hardening-release | 036, 036.01, 036.02                              | Implemented |

## Spec gaps and conflicts found while building this register

These don't block writing tasks. Each one is settled when the task that needs it is drafted in
`create-task` (the grilling step), and the result goes into that task's Section 7. A settled item
is marked **Resolved** here with the task id.

| #   | Gap or conflict                                                                                                                                                                                | Rows                                 | Settle by                                                                                                                                                                               |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | The spec's walking skeleton includes the Helper answering `ping`; the seeded task 000.01 covers `core` plus one binary. Either widen 000.01 or add a follow-up task for the Helper skeleton.   | FR-FND-001                           | **Resolved** (000.01 widened to the Helper skeleton)                                                                                                                                    |
| 2   | Bundle id is not chosen (needed for Keychain service, log path, Application Support path).                                                                                                     | FR-CRED-001, FR-PROF-002, FR-LOG-001 | **Resolved** (000.01: `dev.ofsazib.openconnect-ui`)                                                                                                                                     |
| 3   | Helper install in development: `SMAppService` needs a signed bundle; the spec allows an admin-prompt installer for dev builds. Which one the MVP uses, and how an agent tests it without root. | NFR-ARCH-001, NFR-SEC-002            | **Resolved** (task 002: `make helper-install` with sudo in dev; SMAppService in P3)                                                                                                     |
| 4   | Session cookie storage: the project rule says Keychain; the spec only says "reuse". Is it persisted across Agent restarts, and how is expiry detected?                                         | FR-RECON-002, NFR-SEC-001            | **Resolved** (task 008: captured with `--printcookie`, kept in the Keychain until rejected or the user disconnects, tried first on reconnect)                                           |
| 5   | "Give up after N failures": N and the total time budget are not given.                                                                                                                         | FR-RECON-004                         | **Resolved** (task 010: 8 failed attempts or 10 minutes; at once on auth or certificate failures)                                                                                       |
| 6   | Reconnect runs in the Agent, but the Helper keeps the Tunnel when the Agent quits (NFR-REL-001). Who reconnects when the Agent is not running?                                                 | FR-RECON-002, NFR-REL-001            | **Resolved** (task 010: only the Agent reconnects; it resumes on start within the 10-minute budget)                                                                                     |
| 7   | openconnect path differs on Apple Silicon (`/opt/homebrew/bin`) and Intel (`/usr/local/bin`); the pinned-path rule needs the allowed list.                                                     | NFR-SEC-003, NFR-PLAT-001            | **Resolved** (task 005, then 031: a root-owned copy of the bundled openconnect tree with a SHA-256 manifest, made by `helper --install-openconnect`)                                    |
| 8   | "Default Profile" for the hotkey is not defined anywhere else.                                                                                                                                 | FR-AUTO-004                          | **Resolved** (task 022: one Default Profile, chosen in Settings; connect on launch and the hotkey use it)                                                                               |
| 9   | `--external-browser` support varies by protocol and openconnect version; which protocols the SSO flow promises.                                                                                | FR-AUTH-002, NFR-PLAT-002            | **Resolved** (task 020: SSO is supported for AnyConnect only; the Agent runs `--authenticate` as the user)                                                                              |
| 10  | Kill switch and DNS override need new Helper commands; each widens the fixed command set (project rule "Helper command set").                                                                  | FR-NET-002, FR-NET-003               | DNS: **Resolved** (task 026: through 025's wrapper, no new Helper command); kill switch: **Resolved** (task 032: rules ride on `Connect`, one new command `KillSwitchOff`, fail closed) |

## Change log

One line per requirement change (see _When a requirement changes_). Newest first.

| Date       | Rows                                 | Change                                                                                                                                                                                                          | Source                | Follow-up tasks               |
| ---------- | ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------- | ----------------------------- |
| 2026-12-08 | FR-UPD-001, NFR-PKG-001              | Changed: the Homebrew cask installs the Helper on install and upgrade (postflight, sudo); the app's first-launch prompt stays as the fallback                                                                   | spec A7               | 048                           |
| 2026-12-06 | NFR-ARCH-001                         | Changed: the Agent shows a Dock icon while an Agent window is open                                                                                                                                              | spec A6               | 046                           |
| 2026-12-01 | NFR-PLAT-001                         | Changed: a release's minimum macOS follows the bundled openconnect's highest minos, stated per architecture in the cask                                                                                         | spec A4               | 034                           |
| 2026-12-01 | NFR-UX-001                           | Added: modern macOS look for Settings and the menu-bar popover                                                                                                                                                  | spec A3               | 042, 043                      |
| 2026-11-30 | FR-UPD-001, NFR-PKG-001, NFR-SEC-003 | Changed: ad-hoc signing and a Homebrew tap instead of Developer ID, notarization and Sparkle; Helper installed by the app with an admin prompt; openconnect trusted through a root-owned copy and hash manifest | spec A2, ADR 0013     | 029, 031, 034 (035 cancelled) |
| 2026-11-30 | NFR-SEC-002, NFR-SEC-001             | Changed: Agent–Helper transport is an XPC Mach service with a per-message peer check (NFR-SEC-001 wording only)                                                                                                 | spec A1, ADR 0012     | 030.01, 030.02                |
| 2026-11-25 | NFR-REL-002                          | Added: single-instance Agent (a rule from the coding standards, not yet in the spec; add it in the next spec version)                                                                                           | app.md _Menu-bar app_ | 037                           |
| 2026-12-06 | NFR-UX-002                           | Added: visual refresh of the Settings window and popover                                                                                                                                                        | spec A5               | 045                           |
| 2026-12-06 | FR-MENU-003                          | Added: Dock icon while a window is open, window stays after adding a Profile                                                                                                                                    | spec A6               | 046                           |

| 2026-12-10 | NFR-PLAT-003, NFR-PLAT-004, NFR-SEC-004, NFR-SEC-005, NFR-UX-003, NFR-TEST-003, NFR-PKG-002, NFR-PKG-003 | Added: Linux (Ubuntu 24.04 x86_64) support, core feature set, no macOS regression | spec A8 | 050–056 |