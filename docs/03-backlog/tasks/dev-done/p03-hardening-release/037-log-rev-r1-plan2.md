verdict: FAIL
mode: plan
pass_sha: bcfc73d83c0c9c4b6941bf8d3d48b19e908f8840

# 037 — plan review, round 1 re-check

Scope: F1, F2, F3 (implementer plan fix 971b7e0, `## Plan fix`), F4 and F5 (wording applied by the orchestrator in 21b7a1f), note 1 (T-N1), ADR 0016 (DF20), and DF15/DF16 as proposed task-doc text. Plan mode: no source, tests or probes. Full gate not run, by policy. Every finding below is `[wording]`, so the orchestrator treats this review as a PASS with edits.

## Re-check of round-1 findings

| finding | status | evidence |
| --- | --- | --- |
| F1 reopen launch kind | fixed | L1–L4 is a closed list; L2 → `kAEReopenApplication` handler (R1–R3) → `UiMsg::Activate(Menu)`; L3 → Known limit 10; L4 unchanged (one class/id pair, T-F1b). T-F1c needs a wording fix (F7). |
| F2 holder starting / client cap | fixed | H1–H7 is a closed list with outcomes; H5 and H6 → Known limits 7 and 8; T-F2a has a bounded 10 s wait, kills both children in a drop guard, and asserts no `instance_not_responding`; T-F2b and T-F2c added. Option (i) rejected with a reason. |
| F3 AC1 by test | fixed | T-F3 is a process test: no `tray-ready`, the closed list of start-up event counts unchanged, `(dev, ino)` unchanged, exactly one `handed_over`. T-F3b covers `--ping-helper` with the lock held. |
| F4 §8b / stale rows | fixed | Task doc §8b has the five shapes; plan line 85 maps them; D1 line 9 updated. |
| F5 G4 threat line | fixed | Plan line 48 has the new text. |
| note 1 | fixed | The `claim` loop has `seen_held`; T-N1 covers both branches. |
| note 2 | fixed | Known limit 9. |

New surface judged: the reopen handler is a new local-IPC entry point (same-user processes can send `'aevt'/'rapp'`). It reads nothing from the event and can only open the menu, the same effect as `Activate{Menu}`. Accepted as not a guard. Plan items 3 (locks) and 8 (outbound) are unchanged: pass and N/A.

## Findings

### F6 — [wording] ADR 0016 (DF20) does not follow the ADR format and does not name the rejected alternative
`docs/01-technical-specs/01-architecture/decisions/README.md` _Format_ requires `# N. Title`, Status, Date and Context / Decision / Consequences. 0010 and 0012 follow it. DF20's text is a single paragraph headed `# 0016 — …`. The ADR rule asks for "a real trade-off (a reasonable alternative was rejected)", and DF20 names none. The ADR itself is justified: it follows the per-module `unsafe` ADRs 0006/0007/0009/0010/0012.
DF20 new text (replaces the plan's DF20 "new" cell):
```
# 16. `unsafe` for the reopen Apple event

- Status: accepted
- Date: 2026-12-01

## Context

When the app is already running, a double-click, `open -a`, the Dock or Spotlight starts no second process: LaunchServices sends `kAEReopenApplication` to the running Agent, and winit 0.30 has no hook for it (task 037).

## Decision

`platform/reopen.rs` registers an `NSAppleEventManager` handler for `'aevt'/'rapp'` (a `define_class!` object and `setEventHandler:andSelector:forEventClass:andEventID:`, both `unsafe`) that only sends `UiMsg::Activate(Menu)`; it allows `unsafe` like `login_item`, `power`, `ifstats`, `wifi` and `xpc`.

## Consequences

- A reopen of the running app opens its menu. Rejected: leaving reopen unhandled (the usual way users launch an app again would show nothing) and patching winit (a fork to maintain).
- **Revisit trigger:** winit (or eframe) gains a reopen event; then the handler and this `unsafe` go.
```

### F7 — [wording] T-F1c names a test that asserts nothing at run time
`037-log-plan.md` T-F1c row: "`install_reopen_handler` is reached only with a `MainThreadMarker` (type-level)" is a compile-time fact, not a test with a red and a green path. The real AppKit delivery is QA only, and no Known limit says so.
Old → new (T-F1c row, test and status cells): `` `platform::reopen::tests::install_needs_the_main_thread`: … (type-level); the AppKit delivery itself is a QA row (task §11: …) | planned `` → `` N/A — not automated: `install_reopen_handler` takes a `MainThreadMarker` (compile-time), and AppKit's delivery of a real reopen event to the handler is verified by the task §11 QA rows (double-click while running → the menu opens; `open -a` → same); Known limit 11 | N/A — QA ``
Add Known limit 11 (and carry it in DF15): `11. That AppKit delivers a reopen event to the handler (the selector wiring in platform/reopen.rs) is checked by QA only (task §11); the automated tests cover the event codes and the forwarder.`

### F8 — [wording] DF15 / DF16 proposed task-doc text: plan-internal labels, a stale clause, and the reopen behaviour missing from §2 and §4c
- DF15: Known limits 7 and 10 end with "(plan fix F2)" / "(plan fix F1)", and limit 9 says "(D1; …)". These labels mean nothing in the task doc. New DF15 cell: `add as task §8 Known limits 2–10 the plan's Known limits 2, 3, 4, 5, 7, 8, 9, 10, 11 in that order, with "(plan fix F1)" / "(plan fix F2)" removed and "(D1; scoping …" → "(scoping …"`.
- DF16, old → new: `add \`; a first launch with \`--settings\` opens Settings at start\`; \`(same uid rule; the signature rule now accepts the Agent's own identifier, D1)\`and, if the orchestrator agrees,\`security_sensitive\` per D1` → §2: `(\`Settings\` when launched with \`--settings\`)` → `(\`Settings\` when launched with \`--settings\`; a first launch with \`--settings\` opens Settings at start)`; §4c: `(same uid + signature rules)` → `(same uid rule; the signature rule accepts \`<bundle id>\` as well as \`<bundle id>.cli\`)`. The "if the orchestrator agrees" clause is stale (security_sensitive is already true), so self-review item 9 is wrong to pass it.
- Add to DF16 (the reopen behaviour has no task-doc site): §2 append bullet `- A LaunchServices reopen of the running app (double-click, \`open -a\`, Dock, Spotlight: no new process) opens the running Agent's menu through a \`kAEReopenApplication\` handler.`; §4c "Platform code:" append `; a \`kAEReopenApplication\` handler (\`NSAppleEventManager\`) in \`platform/reopen.rs\` (ADR 0016)`.
- DF3 (app.md:33 agent layout, `platform/ (…)`) misses reopen.rs. In DF3's new text, after `instance.rs: the agent.lock flock and the not-responding alert, task 037` add `; reopen.rs: the kAEReopenApplication handler, ADR 0016, task 037`.

## Notes (non-blocking)
- accept: the reopen handler is a same-user local-IPC entry point with no permission check. It reads no event content and its only effect is opening the menu, so spam from a same-user process can only toggle the menu (the same as `Activate`). Flag: entry point.
- accept: T-F2a asserts no `instance_not_responding`, but Known limit 7 makes that possible on a very slow start. If it flakes, look at start-up time before suspecting the lock.

## Commands run

| command | exit |
| --- | --- |
| git pull; git rev-parse HEAD; git log --oneline -5; git diff beb3ede..HEAD --stat | 0 |
| git diff beb3ede..HEAD -- task doc | 0 |
| sed/grep over 037-log-plan.md, decisions/README.md, 0010/0012/0015 heads, app.md:33/233 | 0 |
