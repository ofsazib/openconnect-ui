# 046 — plan review, round 1

verdict: FAIL
mode: plan
pass_sha: 5f4a32419469d3a5c28a7c1524582226c0afaf91

All findings are `[wording]` (exact text below); none needs a design change.

Read: task doc, `046-log-plan.md`, spec v1 §Architecture, §Features, A3, A6, ADR 0016, ADR 0017, decisions/README.md _Rules_, register rows FR-MENU-003, NFR-ARCH-001 and the change log, `general.md` _Claims and guards_ / _Guards_. Docstring text of `codec.rs:1-23` and `settings_view.rs:31-47` read only to write the exact replacement text for F3. No code, tests, `make` targets or probes (plan mode). The full gate was not run, by policy, and there was no diff to scope `test-related` to. 4.0 reuse check: N/A, plan mode.

## Checklist

| item                            | result                                                                                                                                                                                           |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1 Threat model / refusal shapes | pass with F6, F7 (G1 spoofed reason not a known limit; G4 has no branch for a missing delegate)                                                                                                  |
| 2 Kinds                         | pass: `DockWindow` 5, unlisted popover → not counted; `QuitKind` 4 System codes, all others User; `WindowCommand` 2, else None; `SettingsKey` 7                                                  |
| 3 Locks                         | N/A: no lock, the dock state is main-thread only (`TrayApp`)                                                                                                                                     |
| 4 AC → test row                 | pass: AC1–6, §8 ×4, §9b ×5, §13 ×8 each have a row; AppKit-only lines are QA rows Q1–Q4 with logic tests T7/T10/T11/T34/T35/T37                                                                  |
| 5 Known limits                  | fail → F6                                                                                                                                                                                        |
| 6 Siblings                      | pass                                                                                                                                                                                             |
| 7 Doc fixes                     | fail → F1–F5, F8. The plan's self-review marked this item pass, but it missed ADR 0016:12, architecture.md:19 and :56-59, and the register change-log row. Rows 12, 18 and 21 have no exact text |
| 8 Outbound / jobs               | N/A: no outbound call or job                                                                                                                                                                     |
| 9 Stale text                    | fail → F8 ("ruling asked" stays after this ruling)                                                                                                                                               |

## Rulings on the orchestrator rows

| row                    | ruling                                                                                                                                              |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| 15 (§4c accessibility) | accept as written: the General section's other toggles are AccessKit check boxes with a toggled state (`settings_view.rs:42-45`); A3 says look only |
| 16 (§2 app menu)       | accept, with the reference made resolvable (F8)                                                                                                     |
| 17 (§4c stored data)   | accept as written                                                                                                                                   |
| 21 (ADR 0018)          | accept: an `unsafe` platform module needs an ADR (0016 is the precedent). Use the exact text in F1, which also covers the change F2 makes to 0016   |
| 22 (NFR-ARCH-001)      | accept, plus a change-log row (F5)                                                                                                                  |

## Findings

### F1 [wording] Doc fix row 21 gives a summary, not the ADR text

`046-log-plan.md:175`. Item 7 asks for exact text. Fixed: replace the row's `new` cell with this file content.
`docs/01-technical-specs/01-architecture/decisions/0018-unsafe-for-the-dock-menu-and-quit-event.md`:

```
# 18. `unsafe` for the Dock menu, the last-window answer and the quit Apple event

- Status: accepted
- Date: 2026-12-06

## Context

Spec A6 shows a Dock icon while an Agent window is open, with a Dock menu, and lets the Agent run on after its last window closes; winit 0.30 has no hook for `applicationDockMenu:` or `applicationShouldTerminateAfterLastWindowClosed:`, and its delegate cannot be replaced (winit downcasts `NSApp.delegate`) (task 046).

## Decision

`platform/dock.rs` adds those two methods to the class of winit's delegate with `class_addMethod` (only when the class has none; else logged `dock_method_exists`), and registers an `NSAppleEventManager` handler for `'aevt'/'quit'` that sends Quit through the popover's Quit path unless the `'why?'` reason is a logout, restart, shutdown or quit-all; it allows `unsafe` like `reopen`. The reopen handler of ADR 0016 now sends `UiMsg::Reopen`, which opens the Settings window while the Dock icon shows and the popover otherwise (this supersedes 0016's "only sends `UiMsg::Activate(Menu)`").

## Consequences

- Rejected: replacing the delegate (winit downcasts it) and a winit fork. A local process can send `'quit'` with a system reason and skip the Quit question, as every `'quit'` did before task 046.
- **Revisit trigger:** winit (or eframe) gains a Dock-menu or quit hook; then this module and its `unsafe` go.
```

Class: doc fix without exact text. Siblings checked: rows 12, 18 (F3), row 20 (exact enough: names the lists and the added item), row 14 ("append" + exact text: ok), row 4 (anchored `…`: ok).

### F2 [wording] Doc fix row 10 rewrites ADR 0016 against the ADR rule, and misses its Decision line

`046-log-plan.md:164`. decisions/README.md _Rules_: "A record is never rewritten to change its decision. A new record supersedes it, and the old one's status becomes `superseded by N`." Row 10 edits 0016's Consequences, and leaves 0016:12 ("that only sends `UiMsg::Activate(Menu)`") false. Fixed: replace row 10 with these rows:

- `docs/01-technical-specs/01-architecture/decisions/0016-unsafe-for-the-reopen-apple-event.md:3`: `- Status: accepted` → `- Status: superseded by 18 (the reopen target only; the handler and its unsafe stay)`
- task doc front matter (orchestrator): `adr_refs: [0017]` → `adr_refs: [0016, 0017, 0018]`
- step 10 (`046-log-plan.md:189`): `Doc fixes rows 1–14, 18–21.` → `Doc fixes rows 1–9, 10 (ADR 0016 status), 11–14, 18–21, 23.`

| shape                                                       | result                               |
| ----------------------------------------------------------- | ------------------------------------ |
| ADR 0016:12 Decision "only sends Activate(Menu)"            | missed by the plan                   |
| ADR 0016:16 Consequences                                    | edited in place (rule breach)        |
| ADR 0017 (popover)                                          | unaffected: the popover is unchanged |
| reopen.rs:7-8 / tray.rs:576 / runtime/mod.rs:173 docstrings | covered (rows 7–9)                   |
| app.md:89                                                   | covered (row 2)                      |

### F3 [wording] Doc fix rows 12 and 18 are not exact

`046-log-plan.md:166`, `:172`. Fixed: use these exact replacements.

- Row 12, `crates/core/src/settings/codec.rs`:
  - :4-11 old `` `schema_version` (integer 1, 2 / or 3) `` → `` `schema_version` (integer 1 to 4) ``; old `` `toggle_hotkey` (a canonical `hotkey::Shortcut` string, task 024). A version 1 file may hold only the first three keys ([`V1_KEYS`](super::V1_KEYS)), a version 2 file only the first five ([`V2_KEYS`](super::V2_KEYS)); either is read as version 3 with the missing keys at their defaults (no trusted networks, `disconnect_on_trusted = false`, no toggle shortcut), and written as version 3 at the next save. `` → `` `toggle_hotkey` (a canonical `hotkey::Shortcut` string, task 024) and `show_in_dock` (bool, task 046). A version 1 file may hold only the first three keys ([`V1_KEYS`](super::V1_KEYS)), a version 2 file only the first five ([`V2_KEYS`](super::V2_KEYS)), a version 3 file only the first six ([`V3_KEYS`](super::V3_KEYS)); each is read as version 4 with the missing keys at their defaults (no trusted networks, `disconnect_on_trusted = false`, no toggle shortcut, `show_in_dock = true`), and written as version 4 at the next save. ``
  - :16 old `(no Default Profile, off, no trusted networks, off)` → `(no Default Profile, off, no trusted networks, off; `show_in_dock` on)`
  - :21-23 old `` `schema_version = 3`, `` → `` `schema_version = 4`, ``; old `` `disconnect_on_trusted` and `toggle_hotkey` (only when set). `` → `` `disconnect_on_trusted`, `show_in_dock` (always) and `toggle_hotkey` (only when set). ``
- Row 18, `crates/agent/src/ui/settings_view.rs`:
  - :36-37 old ``error (task 022) and the `Toggle VPN shortcut` recorder`` → ``error (task 022), the `Show in Dock while a window is open` toggle, its inline error and the note `Closing this window keeps OpenConnect UI running in the menu bar.` (task 046) and the `Toggle VPN shortcut` recorder``
  - :43 old `` `Connect on launch`, `Disconnect when I join a trusted network`, `` → `` `Connect on launch`, `Show in Dock while a window is open`, `Disconnect when I join a trusted network`, ``

### F4 [wording] Missing site: architecture.md lists the settings.toml contents

`docs/01-technical-specs/01-architecture/architecture.md:19`, `:56-59`. The plan's searches missed these lines. Fixed: add row 23:

- :19 old `settings.toml codec and store (Default Profile, Connect on launch, Trusted networks)` → `settings.toml codec and store (Default Profile, Connect on launch, Trusted networks, toggle shortcut, Show in Dock)`
- :57-58 old `task 023); versioned serde (v1 → v2 migration);` → ``task 023; the toggle shortcut, task 024; `show_in_dock`, task 046); versioned serde (schema_version 4, a migration per old version);``

### F5 [wording] Row 22 changes a register row without a change-log line

`requirements.md` asks for one line per requirement change. Fixed: add to row 22: insert into the change-log table of `docs/00-requirements/03-requirements/requirements.md`, above the `2026-12-01 | NFR-PLAT-001` line (newest first):
`| 2026-12-06 | NFR-ARCH-001 | Changed: the Agent shows a Dock icon while an Agent window is open | spec A6 | 046 |`
Also set row 22's Source cell: `§Architecture` → `§Architecture, spec A6`.

### F6 [wording] G1's spoofed reason is not stated as a known limit

`046-log-plan.md:46`, `:138-149`. Any local process can send `'quit'` with `'why?' = 'rlgo'` (or the other three System codes). The Agent then terminates without the Quit question while a Tunnel is up. This is no regression, since every `'quit'` did this before, but the plan leaves the limit implied. Fixed: append Known limit 11: `11. A local process can send a 'quit' Apple event with a system reason ('quia', 'shut', 'rest', 'rlgo'); the Agent then terminates without the Quit question, as every 'quit' did before this task (G1 classifies the reason, it cannot authenticate the sender).` In G1's threat-line cell, add after "Force Quit / SIGKILL": `or a forged system reason (Known limit 11)`.

### F7 [wording] G4 has no default branch for a missing delegate

`046-log-plan.md:49`, `:23`. `install` reads `NSApp.delegate`, but the plan does not say what a nil delegate gets (item 1: a refusing default). Fixed: G4 default-branch cell, append `; NSApp.delegate is nil → logged dock_delegate_missing, nothing added (no Dock menu; AppKit's defaults)`. No new test row (AppKit-only, like G4). Known limit 5: append `, or when NSApp has no delegate (logged dock_delegate_missing)`.

### F8 [wording] Stale "ruling asked" and an unresolvable reference

- Row 16 `new`: `Known limit 2)` → `046-log-plan.md Known limit 2)`.
- Known limit 10 (`046-log-plan.md:149`): `(Doc fixes row 15; ruling asked).` → `(Doc fixes row 15; accepted in plan review r1).`
- Self-review item 9 (`:204`): `No open decision except the explicit ruling asks (rows 15–17, Known limit 10);` → `No open decision (rows 15–17 ruled in plan review r1);`

## Non-blocking notes

- accept: spec v1 §Architecture:29-30 still says "No Dock icon", and A6's Sections cell names only §F1, §F2. The spec is locked and the requirements owner edits it. Flag this to the human for the next spec version: add §Architecture to A6's Sections.
- accept: spec A6 says "Quit is only from the popover or the Dock menu", while task §2 adds ⌘Q in a focused window. The plan sends ⌘Q, the Dock menu's Quit, the system Dock Quit and `osascript quit` all through the popover's Quit path (`UiMsg::Menu("quit")`), so the Quit rules are unchanged. The orchestrator may want the domain owner to confirm ⌘Q.
- accept: T8 (the fake records the thread) only shows the test's own thread. The real main-thread guarantee is by construction (`MainThreadMarker` in `MacDockPresence`, T38).
- accept: switching the policy while the popover is open (closing the last window → Accessory) may make the app inactive, and the popover closes when it loses focus (ADR 0017). Add this to QA Q3: "close Settings with ⌘W while the popover is open".
- accept: the root cause is not reproduced (Known limit 1). The model tests prove the window is kept and focused, and §11 QA confirms the bug is gone.

## Commands run

| command                                                                                 | exit |
| --------------------------------------------------------------------------------------- | ---- |
| git fetch origin                                                                        | 0    |
| git log --oneline -3 origin/dev                                                         | 0    |
| git rev-parse HEAD                                                                      | 0    |
| git diff --stat origin/dev...HEAD                                                       | 0    |
| git status --short                                                                      | 0    |
| git grep -n -i -E "Activate\(Menu\)\|schema_version\|settings\.toml\|…\|dock" -- '*.md' | 0    |
