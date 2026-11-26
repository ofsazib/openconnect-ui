verdict: FAIL
mode: plan
pass_sha: 81201380158b9518fe49b47676c1cd48a0010bc8

# 011 — review round 1 (plan)

Plan review: no code, tests, probes or `make` targets (reviewer-rare.md → _Plan review_); run:
quick. 4.0 reuse check, 4.1, 4.2: N/A in plan mode. Full gate not run, by policy. Facts the plan
cites were checked with read-only git (`git show origin/dev:<file>`, `git grep`) and by reading
the already-downloaded crate sources in `~/.cargo/registry` (egui-winit 0.37.0, egui-wgpu 0.37.0,
wgpu 30.0.2, epaint_default_fonts 0.37.0). Branch is 16 commits behind `origin/dev` (task
000.01.05: `scripts/app-security.sh` and docs only). That isn't a finding. The build should merge
dev before step 1's early `make security`.

## Checklist

| #   | item                            | result                                                                                                                                                                                                                         |
| --- | ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | Threat model and refusal shapes | FAIL: F2. The R14 busy filter and the G4 read-only filter are deny-lists of messages, with no closed allow-list or refusing default. G1–G3 pass.                                                                               |
| 2   | Kinds                           | FAIL: F1. No closed `PasswordStatus` → initial form table. The `Unknown` rows of `keychain_plan` delete a password the user never asked to delete. F4: `Forget`/`Status` username source not stated.                           |
| 3   | Locks                           | pass/N/A: no new lock. Jobs run one at a time on one thread. The Keychain process lock (004) is unchanged. `ProfileStore` has one owner after the move (`git grep` on dev: `open_at_startup` only in `main.rs`/`profiles.rs`). |
| 4   | Each AC to a test row           | FAIL: F5. `UiModel::active_profile` is new API with no row; step 4 cites a T27 the table lacks. Every other §6/§8/§8b/§9b/§13 line has a row.                                                                                  |
| 5   | Known limits stated             | FAIL (wording): F6. Three limits are implied and not written.                                                                                                                                                                  |
| 6   | Siblings                        | FAIL (wording): F7. The G3 sibling table lacks the window's own other Keychain-deleting jobs.                                                                                                                                  |
| 7   | Doc fixes exact and complete    | FAIL (wording): F3. DF13 rewrites accepted ADR 0002, which the ADR rules forbid. Six sites saying `eframe` are missing.                                                                                                        |
| 8   | Outbound order                  | pass: whole form validated before any job; store before Keychain; a refusal means zero Keychain calls (T29); every `CredentialError` maps to a closed banner. No job deadlines (N/A).                                          |
| 9   | Known traps / stale text        | FAIL (in F5): step 4 cites `T27`, which isn't in the Test Table.                                                                                                                                                               |

Self-review rows 1, 2, 4, 5, 6 and 7 were marked pass. F1–F7 fail them. Row 7's grep excluded
the task doc and keel-generated files and missed the tech spec.

## Rulings

| #   | ruling                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R1  | **Accept** `egui` + `egui-winit` (accesskit) + `egui-wgpu`/`wgpu` (Metal) on `TrayApp`'s own loop, not `eframe` and not `egui_glow`. Verified: egui-winit 0.37.0 and egui-wgpu 0.37.0 depend on `winit = "0.30.13"` (= the workspace pin, so `ActiveEventLoop` is the same type) and `accesskit_winit 0.34.0`. wgpu 30 `create_surface(Arc<Window>)` is a safe API (the `unsafe` sits inside wgpu), so `unsafe_code = "forbid"` holds. winit allows one `EventLoop` per process, so "one loop" holds by construction. It departs from ADR 0002 and adds a new library (wgpu), so it needs a new superseding ADR (F3). |
| R2  | **Accept.** Verified: wgpu 30.0.2 `src/backend/wgpu_core.rs` `request_adapter`/`request_device` return `Box::pin(ready(..))`, and the `async move` wrapper in `api/instance.rs` is ready on first poll. Keep the `gpu_not_ready` fallback. Reword Known limit 9 (F6). `Waker::noop` is stable on the pinned 1.100.                                                                                                                                                                                                                                                                                                    |
| R3  | **Accept** a `[[licenses.exceptions]]` entry scoped to crate `epaint_default_fonts` only (`OFL-1.1`, `Ubuntu-font-1.0`), plus ADR 0004 (app.md _Licences_: "anything else needs an ADR"). The global `allow` list stays unchanged. Licence string verified in `epaint_default_fonts-0.37.0/Cargo.toml:46`. The system-font alternative isn't needed.                                                                                                                                                                                                                                                                  |
| R4  | **Accept** `CredentialStore::has_password`. `KeychainStore` overrides it with an attribute-only search and `LazyStore` forwards it. Note N1: say in the trait doc that the default body loads the secret, so it is for fakes only.                                                                                                                                                                                                                                                                                                                                                                                    |
| R5  | **Accept** the `settings-worker` std thread (cookie-keeper shape, one job at a time). The quit-time join needs a Known limit (F6).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| R6  | Accept (no trim; `" 30"` refused by `parse`; range is 001's).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| R7  | Accept.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| R8  | Accept.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| R9  | Accept, with the cookie side effect written as a Known limit (F6).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| R10 | Accept.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| R11 | Accept the texts as written.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| R12 | Accept.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| R13 | Accept.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| R14 | Accept the intent (one job in flight). The filter must be a closed allow-list (F2).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| R15 | Accept (`platform/egui_window.rs`, Settings-agnostic, reused by 012/013).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |

## Doc fixes rulings

| DF                                  | ruling                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| DF1–DF7, DF9, DF12, DF14            | accept as written                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| DF8 `architecture.md:5,12`          | accept (a project doc; `/keel-upgrade` merges it)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| DF10, DF11                          | accept, extended by F3 (more task doc sites) and F6 (Known limits 11–13)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| DF13                                | **replace** (F3): a new ADR supersedes 0002. 0002's text is not amended.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| DF15 `CLAUDE.md:19`, `AGENTS.md:11` | **not needed for this task; defer to a human** as one keel-sourced change with the other keel-generated stack strings (`.claude/keel.json:39` `notes` and the `app` stack text it generates into `general.md:6,18,107` and `docs/ai-development-guide.md:15`). The canonical sites (new ADR, tech spec §1, app.md _Stack_) carry the decision in this task, and CLAUDE.md sends agents to app.md for the stack rules. Proposed _defer_: a human edits `.claude/keel.json` and the generated lines to "egui windows (egui-winit + egui-wgpu, ADR 0005)". |

## Findings

### F1 — `keychain_plan` deletes a stored password when the status probe failed (`Unknown`); no closed status → form table

- `011-log-plan.md:87-98` with `:69` and `:288`. The plan never says what `remember`, the hint
  and `forget` start as for each `PasswordStatus`. T16 implies `Unknown` → forget enabled. The
  table is keyed on "Remember now", not "Remember turned off". It can't tell "the user unticked
  it" from "it was never ticked".
- Two rows lose data for `Unknown` (the `has_password` probe failed, for example on `Locked` or
  `Other`, while an item may exist):
  - `yes | on | no | Unknown → DropOld`: on a username change, `delete(old)` removes the only
    copy. §2 says a username change _moves_ the stored password.
  - `yes | off | — | any → DropOld`: same, when `Unknown` starts with Remember off and the user
    never touched the checkbox.
- This is data loss of a credential the user didn't ask to remove, on a `security_sensitive`
  task.
- Fixed looks like (plan text plus rows in T08/T14/T16):
  - Closed table `PasswordStatus → (remember, password_hint, forget)`: `Stored → (on, ••••••••,
enabled)`; `NotStored → (off, none, disabled)`; `Unknown → (off, none, enabled)`.
  - `keychain_plan` keys on `remember_turned_off = baseline_remember && !remember`.
  - Username change with baseline `Unknown` and Remember not turned off → `Move { old, password:
None }`. `get(old)` = `NotFound` means nothing to move: skip `set`, then `delete(old)`
    (`NotFound` = done) and `delete_cookie`. Any other `get` error follows R10 (keep old, delete
    cookie, banner).
  - Remember-off rows yield `Remove`/`DropOld` only when Remember was turned off, or the status
    is `NotStored`.
  - T08 asserts every `Unknown` row. T14 asserts `Unknown` + username change → no `delete(old)`
    before a successful `get`/`set`.
- Class: a delete chosen from an unknown state (fail-open on uncertainty).

| shape                                                 | result in plan                                          |
| ----------------------------------------------------- | ------------------------------------------------------- |
| Unknown, username changed, Remember on, nothing typed | `DropOld`: old password deleted                         |
| Unknown, username changed, Remember untouched off     | `DropOld`: old password deleted                         |
| Unknown, username same, Remember untouched off        | `Keep` (right only if Unknown starts off; not stated)   |
| Unknown, username same, Remember ticked then unticked | `Keep` (right, but depends on the unstated start state) |
| Stored, username changed, Remember turned off         | `DropOld` (right: user's choice)                        |
| NotStored, username changed, any                      | `DropOld` (harmless: `NotFound` = done)                 |

### F2 — R14 busy and G4 read-only filters are deny-lists: unlisted messages pass

- `011-log-plan.md:27` (R14) drops `Save, Select, Add, Duplicate, DeleteClicked, ForgetClicked`
  while busy. `:248` (G4) drops "messages that start jobs" while read-only, and its allow-list
  is `—`. general.md _Guards_ rule 5: the allow-list names what passes and the default refuses.
- Messages that pass today:
  - `Answer(Save)` / `Answer(Confirm)` on a prompt opened while busy. `CloseRequested` while
    busy and dirty opens `Unsaved{Close}`, and `Answer(Save)` then starts a second `Save` job.
  - `SetRemember`, `SetProtocol`, `ClearFingerprint` and `Revert` mutate the form while a Save
    is in flight. The `Saved` result then lands on a changed form.
  - A future `SettingsMsg` variant passes by default.
- Fixed looks like: a closed allow-list per state, as an exhaustive `match` on `SettingsMsg` (a
  new variant fails to compile).
  - Busy passes `{Worker, Active, CloseRequested, Answer(Cancel), Answer(Discard)}`.
    `CloseRequested` while busy opens the prompt with only `Discard`/`Cancel`, or the plan states
    `Save` is queued until the result.
  - Read-only passes `{Select, CloseRequested, Answer(Cancel|Discard), Worker, Active}`.
  - Every other message → `[]` and no state change.
  - T18 and T12 iterate every `SettingsMsg` variant (each `Answer` choice too) and assert `[]`
    plus `state` unchanged for each one off the list.
- Class: fail-open message filter.

| shape                                                    | result in plan            |
| -------------------------------------------------------- | ------------------------- |
| `Answer(Save)` while busy (prompt from `CloseRequested`) | second `Save` job         |
| `Answer(Confirm)` while busy (prompt opened before busy) | job not listed as dropped |
| `SetRemember(false)` while busy                          | form mutated mid-Save     |
| `ClearFingerprint` / `SetProtocol` while busy            | form mutated mid-Save     |
| `Revert` while busy                                      | baseline reset mid-Save   |
| `SetRemember` / `ClearFingerprint` while read-only       | not in G4's list          |

### F3 — [wording] DF13 rewrites accepted ADR 0002; six `eframe` sites missing from _Doc fixes_

- ADR README _Rules_: "A record is never rewritten to change its decision. A new record supersedes
  it". DF13's "1-line amendment to ADR 0002" changes its decision (`Use eframe/egui`). app.md:4: a
  new library (wgpu) needs an ADR.
- Exact replacements and additions in `011-log-plan.md` _Doc fixes_:
  - DF13 → `new docs/01-technical-specs/01-architecture/decisions/0004-egui-default-fonts-licence.md | — | ADR (R3): Context: egui's default_fonts pulls epaint_default_fonts, licensed (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0. Decision: allow OFL-1.1 and Ubuntu-font-1.0 for that crate only, as a deny.toml [[licenses.exceptions]] entry. Consequences: the global allow-list is unchanged; Revisit trigger: egui drops or relicenses its bundled fonts.`
  - DF13b (new) → `new docs/01-technical-specs/01-architecture/decisions/0005-egui-on-the-agents-winit-loop.md | — | ADR: Context: eframe owns its event loop, makes its window at start and exits when it closes; the Agent already runs one winit loop for the tray. Decision: windows use egui with egui-winit (accesskit) and egui-wgpu/wgpu (Metal) on the Agent's own loop, each window made on demand and dropped on close; supersedes ADR 0002's eframe choice (egui stays). Consequences: no eframe; wgpu is a new dependency; Revisit trigger: the windows need native accessibility or a look egui can't reach (as 0002).`
  - DF13c (new) → `docs/01-technical-specs/01-architecture/decisions/0002-egui-for-windows.md:3 | - Status: accepted | - Status: superseded by 5`
  - DF16 (new) → `docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md:9 | Windows: \`eframe\`/\`egui\` (ADR 0002). | Windows: \`egui\` with \`egui-winit\` + \`egui-wgpu\` on the Agent's winit loop (ADR 0005).`
  - DF17 (orchestrator) → task doc `:11 | adr_refs: [0001, 0002] | adr_refs: [0001, 0002, 0004, 0005]`
  - DF18 (orchestrator) → task doc §4c `:73 | window via \`eframe\`/\`egui\` integrated | window via \`egui\` (\`egui-winit\` + \`egui-wgpu\`, ADR 0005) integrated`
  - DF19 (orchestrator) → task doc §9b `:161 | New crates (\`eframe\`/\`egui\`, \`accesskit\`) | New crates (\`egui\`, \`egui-winit\`, \`egui-wgpu\`, \`wgpu\`, \`accesskit_winit\`; \`epaint_default_fonts\` under ADR 0004)`
  - DF20 (orchestrator) → task doc §14 `:213 | - ADR 0002: windows with eframe/egui, rendered | - ADR 0002 (superseded by 0005: egui on the Agent's loop, no eframe): windows rendered`
  - DF21 (orchestrator) → `docs/03-backlog/tasks/p01-mvp/012-password-prompt-when-none-is-stored-or-authentication-fails.md:162 | - ADR 0002: windows with eframe/egui. | - ADR 0005: windows with egui on the Agent's winit loop (\`platform/egui_window.rs\` from 011).`
  - Keel-generated strings (`general.md:6,18,107`, `docs/ai-development-guide.md:15`,
    `.claude/keel.json:39`): deferred with DF15 (see _Doc fixes rulings_).
- Class: decision text left stale at a second site.

| site saying eframe                                     | in plan's DF list               |
| ------------------------------------------------------ | ------------------------------- |
| ADR 0002 decision                                      | yes, but as a forbidden rewrite |
| tech spec v01 §1 `:9`                                  | no                              |
| task doc `:73`, `:161`, `:213`                         | no (only `:85`)                 |
| 012 task doc `:162`                                    | no                              |
| `general.md:6,18,107`, ai guide `:15`, keel.json `:39` | no (deferred by ruling)         |

### F4 — `Forget` and `Status` don't say which username they use

- `011-log-plan.md:53-55, 174`: `Job::Forget { id, username }` and `Job::Status { id, username }`
  don't name the username's source. If the form's dirty `username` buffer is used, Forget deletes
  `<id>:<typed name>`, gets `NotFound` (= `Ok`) and reports success while the stored password
  stays.
- Fixed looks like:
  - The plan states both jobs take the saved (baseline) username, never the buffer.
  - T10 gains a row: dirty username `bob` (saved `alice`) + `ForgetClicked` + `Confirm` →
    `Run(Forget{id, alice})`.
  - T36 asserts `delete(id, alice)`.
  - Option, preferred: Forget runs `delete_all_for_profile(id)`. It deletes the password(s) and
    the cookie, also the orphans of Known limits 4/5, by 004's id-prefix rule. T36 then asserts
    that call and that a second Profile's items stay.
- Class: credential op keyed on unsaved input.

| shape                                                  | result in plan                                     |
| ------------------------------------------------------ | -------------------------------------------------- |
| Forget with dirty username                             | unspecified: may delete nothing and report success |
| Status after username typed, not saved                 | unspecified                                        |
| Forget after a failed move (orphan under old username) | orphan stays (Known limit 5)                       |
| Forget with clean form                                 | right                                              |
| Forget on a never-saved new draft                      | not stated (should be disabled: `NotStored`)       |

### F5 — No test row for `UiModel::active_profile`; step 4 cites a missing T27

- `011-log-plan.md:144-147` adds `UiModel::active_profile` ("the active id while busy, the same
  rule the view uses"). Plan R12/T46 and the `Active(..)` messages depend on it. Step 4 (`:413`)
  says "T26, T27", but the Test Table has no T27.
- Fixed looks like: add row `| §9b 009 menu, R12 | T27 ui_model::tests::active_profile_matches_view | for Idle, Connecting P1, Connected P1, Reconnecting P1, busy after a click on P2, Disconnecting P1: active_profile() equals the Profile id the view marks active; Idle → None. Red today: method missing. | planned |`.
- Class: new API without a row (stale reference).

| shape              | result |
| ------------------ | ------ |
| Connected P1       | no row |
| busy click pending | no row |
| Idle               | no row |
| Reconnecting       | no row |
| Disconnecting      | no row |

### F6 — [wording] Three limits implied, not written; Known limit 9 can be stated as verified

Replace and add in `011-log-plan.md` _Known limits_ (and carry them in DF10):

- `:370-371` 9 → `9. Checked constant: wgpu 30.0.2's native adapter and device futures are ready on first poll (src/backend/wgpu_core.rs returns ready(..)); a wgpu bump must re-check it. If one is not ready, the window does not open (settings_window_failed, reason gpu_not_ready).`
- add `11. Opening the Settings window creates the wgpu device, surface and egui renderer on the main thread (a one-off at open, not per frame); the tray's menu is unresponsive for that moment.`
- add `12. Quit joins the settings-worker thread (queued jobs run first); a job waiting on a Keychain prompt or a stalled profiles.toml write delays the exit until it returns.`
- add `13. A retried StaleItem::Cookie(id) delete removes the Profile's current Session cookie, which may be one the cookie keeper stored after the failure; the next connect then runs full authentication.`

### F7 — [wording] G3 sibling rows missing: the window's other Keychain-deleting jobs

Add to `011-log-plan.md` _Siblings_ (after `:341`):

```
| Forget job | deletes Keychain items | yes: by construction, account `<id>:<saved username>` and cookie of `id` only (or delete_all_for_profile(id), F4) | T36 |
| Save plan `Remove` / `DropOld` / `Move` delete(old) | deletes the password item | yes: by construction, account `<job id>:<username>` | T28, T31 |
| Stale retries (`StaleItem::Password/Cookie/AllOf`) | deletes Keychain items | yes: each entry carries the id it failed for; ids are never reused | T32 |
| Save plan `Set` / `Move` set(new) | writes the password item | yes: `<saved id>:<saved username>`; only Remember-on rows (G2) | T08, T28 |
```

## Non-blocking notes

- N1 _accept_: the `has_password` default body loads the secret (worker thread only). The trait
  doc should say so ("fakes only; a production store overrides it with a no-data lookup").
- N2 _accept_: Remember on + `NotStored` + empty buffer → `Keep`, and the checkbox goes back off
  with no message. The password `Empty → Required` text row is then unreachable (`validate` only
  parses a non-empty buffer). Either drop the row or show `Required` in that case. The build
  decides; say which in the impl log.
- N3 _accept_: §2 title `OpenConnect UI Settings`, ~640×420 resizable, and the `● connected` list
  marker have no rows (§2 is not in checklist item 4). A pure `settings_window_attributes()` and a
  view-row text assertion would cover them cheaply.
- N4 _defer_ (normal review): check that the `StoreError::Io` Display in
  `settings_save_refused … error=` carries no path with the home directory (No personal data in
  logs).
- N5 _defer_ (DF15 group): a human updates the keel-generated stack string (`.claude/keel.json`,
  `CLAUDE.md`, `AGENTS.md`, `general.md`, `ai-development-guide.md`).

## Commands run

| command                                                                                       | exit |
| --------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                            | 0    |
| `git grep -n eframe origin/dev -- .`                                                          | 0    |
| `git grep -n "disabled until 011\|seven methods\|once at start-up" origin/dev -- crates docs` | 0    |
| `git show origin/dev:{deny.toml,Cargo.toml,rust-toolchain.toml,.claude/keel.json}`            | 0    |
| `git rev-list --count HEAD..origin/dev` (16)                                                  | 0    |
| `git diff --stat HEAD...origin/dev`                                                           | 0    |
| `grep` of cached crate manifests/sources (egui-winit, egui-wgpu, wgpu, epaint_default_fonts)  | 0    |
