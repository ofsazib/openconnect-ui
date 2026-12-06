# Roadmap

Epics follow the interface spec's build sequence. Each phase depends only on the ones before it.
`create-task` reads this file before drafting a task and adds the new task id under its epic. The
task docs themselves are the source of truth for status.

What each epic must deliver is listed row by row in the requirements register
(`docs/00-requirements/03-requirements/requirements.md`, _Epic_ column), which also tracks status.

```text
P0 → P1 → P2 → P3 → P4
```

| Epic                                                              | Phase id                | Scope                                                                                                                                                                                                                                                   | Spec sections                                     | Depends on | Tasks                                                                                                                                                                          |
| ----------------------------------------------------------------- | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Foundation**                                                    | `p00-foundation`        | Walking skeleton: every component builds, runs and passes `make check` on a clean clone. Workspace with `core`, `agent` (tray icon + Quit) and `helper` (socket + `ping`), `make bundle` launches the `.app`.                                           | §Walking skeleton, §Architecture, §Build and test | —          | 000.01, 000.01.01, 000.01.02, 000.01.03, 000.01.04, 000.01.05                                                                                                                  |
| **MVP: menu bar, Profiles, Keychain, connect and auto-reconnect** | `p01-mvp`               | Usable daily driver: Profiles, Keychain passwords, connect/disconnect through the Helper, Reconnect policy with Session cookie reuse, sleep/wake and network-change handling, Server fingerprint pinning, notifications, logs, ocserv integration test. | §F1–F8, §Architecture, §Non-functional            | P0         | 001, 002, 003, 004, 005, 005.01, 006, 007, 008, 009, 010, 011, 012, 013, 014, 015, 016, 017                                                                                    |
| **MFA, SSO, launch at login, Trusted networks, split tunnel**     | `p02-auth-automation`   | OTP/TOTP, SSO via external browser, launch at login and connect on launch, Trusted networks, vpnc-script/routes/DNS per Profile, statistics, global hotkey.                                                                                             | §F9–F15                                           | P1         | 018, 019, 020, 021, 022, 023, 023.01, 024, 025, 026, 027                                                                                                                       |
| **Kill switch, import, signed and notarized releases**            | `p03-hardening-release` | pf kill switch, Profile import, Developer ID signing + notarization, auto-update, CLI companion.                                                                                                                                                        | §F16–F19, §Non-functional (packaging)             | P2         | 028, 029, 029.01, 030, 030.01, 030.02, 030.02.01, 030.02.02, 031, 031.01, 031.02, 032, 033, 034, 034.01, 034.02, 034.03, 034.04, 034.05, 035, 036, 036.01, 036.02, 037, 037.01 |
| **UI refresh**                                                    | `p04-ui-refresh`        | Modern macOS look: Settings with a sidebar, grouped rows and a live light/dark theme; a menu-bar popover with a status card in place of the native menu.                                                                                                | spec A3, §F1                                      | P3         | 042, 043, 043.01, 043.02, 043.02.01, 043.02.02, 043.03                                                                                                                         |

Work that belongs to no epic (tooling, process, a cross-cutting defect) sits outside the epic
table; list those task ids here.

- 038, 039 — test defects found by the full gate on 2026-11-30.
- 040, 041 — follow-ups from the 029 / 031 hand-offs (yanked sha2, load-sensitive tunnel tests).

Task docs and their logs are grouped by phase: an open task sits in `docs/03-backlog/tasks/<phase>/`,
and at its PR (ORCHESTRATION step 6) its doc and every `<id>-log-*.md` move to
`docs/03-backlog/tasks/dev-done/<phase>/`, where `<phase>` is the epic's _Phase id_ above (e.g.
`p00-foundation`), or `tooling` for an `epic:` of `none…` or `N/A…`. A bug `PPP.SS` goes
next to its parent.

Task ids are sequential from 001; `000.NN` are the walking-skeleton tasks, one per component.
