# Roadmap

Epics follow the interface spec's build sequence. Each phase depends only on the ones before it.
`create-task` reads this file before drafting a task and adds the new task id under its epic. The
task docs themselves are the source of truth for status.

What each epic must deliver is listed row by row in the requirements register
(`docs/00-requirements/03-requirements/requirements.md`, _Epic_ column), which also tracks status.

<!-- Add a dependency sketch once there are several epics, e.g.
P0 → P1 → P2 ─┬→ P3
              └→ P4
-->

| Epic | Phase id | Scope | Spec sections | Depends on | Tasks |
| --- | --- | --- | --- | --- | --- |
| **Foundation** | `p00-foundation` | Walking skeleton: every component builds, runs and passes `make check` on a clean clone. <what this epic delivers> | <§…> | — | 000.01 |
| **MVP: menu bar, Profiles, Keychain, connect and auto-reconnect** | `p01-mvp` | <what this epic delivers> | <§…> | <earlier epics> |  |
| **MFA, SSO, launch at login, Trusted networks, split tunnel** | `p02-auth-automation` | <what this epic delivers> | <§…> | <earlier epics> |  |
| **Kill switch, import, signed and notarized releases** | `p03-hardening-release` | <what this epic delivers> | <§…> | <earlier epics> |  |

Work that belongs to no epic (tooling, process, a cross-cutting defect) sits outside the epic
table; list those task ids here.

Task docs and their logs are grouped by phase: an open task sits in `docs/03-backlog/tasks/<phase>/`,
and at its PR (ORCHESTRATION step 6) its doc and every `<id>-log-*.md` move to
`docs/03-backlog/tasks/dev-done/<phase>/`, where `<phase>` is the epic's _Phase id_ above (e.g.
`p00-foundation`), or `tooling` for an `epic:` of `none…` or `N/A…`. A bug `PPP.SS` goes
next to its parent.

Task ids are sequential from 001; `000.NN` are the walking-skeleton tasks, one per component.
