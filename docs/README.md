# Docs map

Where each kind of document lives. Agents and skills rely on these paths; don't move them. How
the docs are used day to day: [`docs/ai-development-guide.md`](ai-development-guide.md).

| Path | What goes there |
| --- | --- |
| `docs/00-requirements/01-interface-specs/` | The interface spec (locked requirements), one file per version; the highest `vN` wins. Amendments and feedback rounds are added as the guide's 5.5 says |
| `docs/00-requirements/02-assets/` | Designs, wireframes and screenshots the specs refer to |
| `docs/00-requirements/03-requirements/requirements.md` | The requirements register: one numbered `FR-…` / `NFR-…` row per spec requirement, with epic, tasks and status, plus its _Change log_ |
| `docs/01-technical-specs/01-architecture/` | The technical spec (how we build it), one file per version; the highest `vNN` wins. Also architecture notes such as the deployment plan |
| `docs/01-technical-specs/01-architecture/decisions/` | ADRs, 1–3 sentences each, only for hard-to-reverse, surprising decisions with a real trade-off |
| `docs/01-technical-specs/05-security/` | Security policies and compliance notes |
| `docs/01-technical-specs/06-testing/` | Test plans and QA notes beyond a single task |
| `docs/01-technical-specs/07-coding-standards/` | Coding standards: `general.md` (all components, and the test checklist), `app.md` |
| `docs/03-backlog/roadmap.md` | Phases and epics, each listing its register rows and tasks |
| `docs/03-backlog/tasks/<phase>/` | Open task docs and their logs (`<id>-<slug>.md`, `<id>-log-*.md`) |
| `docs/03-backlog/tasks/dev-done/<phase>/` | Done task docs and their logs, moved here when merged |
| `docs/03-backlog/reviews/` | Standalone review reports (one file per review, from its `TEMPLATE.md`) |
| `docs/03-backlog/process-metrics.md` | One row per finished task: rounds, usage and time |
| `docs/03-backlog/lessons.md` | Rules learned from review findings; every agent reads it |
| `docs/04-releases/` | Release notes, one file per promotion to `main` or production |
| `docs/release.md` | The release procedure: version bump, `dev` → `main`, the `v<X.Y.Z>` tag, what the release workflow does (task 034) |
| `docs/05-weekly-status/` | Weekly status and progress reports, one dated file each |
| `docs/ai-development-guide.md` | The AI development guide: setup, skills and agents, everyday workflows |
| `docs/user-guide.md` | The user guide: install, the Helper, uninstall, the `ocui` reference, troubleshooting, and the development and release reference (moved out of the README, task 047) |
| `docs/assets/` | Images the README shows; its screenshots are rendered by `crates/agent/src/ui/screenshots.rs` (task 047) |

Phases (`<phase>` above) are defined in the roadmap.
