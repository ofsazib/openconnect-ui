# 028 — review round 1 (plan re-check)

verdict: FAIL
mode: plan
pass_sha: 7b4b5fa

Scope: F1, F2, F3 (plan `## Plan fix`, 9d941fe); F4, F5, F6, F9 (orchestrator, 3519646); F7/F8
recorded as build text; DF10 (task doc §2, 7b4b5fa). Re-checked the Plan fix section, the lines it
changed (D8, file rows for `notarize.sh` / `check-release.sh` / `release.sh`, check-release item 1,
G3, RC-C2, RC-C4, RC-N2, RC-M3, _Outbound order_, KL2, DF4, DF10, Self-review) and the task doc
§2, AC3, §8, §13. Only finding is wording; the orchestrator treats this as PASS with edits.

## Re-check

| finding                       | result                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 local checks after uploads | fixed: `precheck` step (`check-release.sh <mode> --app …`, items 1, 6–9 via shared `lib.sh check_app`) after `sign` and before `notarize-app` (release) / `dmg` (adhoc); RC-M3 4 precheck rows assert no `xcrun` / no `hdiutil create`; RC-C4 covers the app form with red (`--app` unknown) and per-defect rows; _Outbound order_ and DF4, DF10, README note updated. Items left to `verify` (2–5, 10–12) need the DMG, the ticket or Gatekeeper — holds. |
| F2 no deadline                | fixed: fixed `--timeout 2h` (`NOTARY_TIMEOUT` constant) in D8, `notarize.sh` row, G3 allow-list; RC-N2 asserts every submit argv and adds a timeout row (`In Progress` + exit 1 → exit 1, no staple); KL2 reworded in plan and task doc §8. Zip removed on exit (review note taken).                                                                                                                                                                       |
| F3 release-signer red rows    | fixed: RC-C2 rows for DMG ad-hoc, DMG `Apple Development:` authority, helper with Timestamp but no Developer ID Authority; one stub env variable per row. Self-review 4 now walks items 1–12 to a red row each; spot-checked, holds.                                                                                                                                                                                                                       |
| F4 RC-S4 open decision        | applied in the RC-S4 cell; one stale sibling site left (W1).                                                                                                                                                                                                                                                                                                                                                                                               |
| F5 AC3 / §13 wording          | applied (task doc :76-77, :148-149).                                                                                                                                                                                                                                                                                                                                                                                                                       |
| F6 §8 Known limits 2–10       | applied, matches the given text.                                                                                                                                                                                                                                                                                                                                                                                                                           |
| F9 KL3 static archive         | applied (plan and task doc).                                                                                                                                                                                                                                                                                                                                                                                                                               |
| F7 / F8                       | recorded under _Doc fixes_ as exact build text, F8 adjusted for `precheck` and the 2-hour wait — acceptable.                                                                                                                                                                                                                                                                                                                                               |
| DF10 §2 chain                 | applied in task doc §2.                                                                                                                                                                                                                                                                                                                                                                                                                                    |

Nothing the fix changed broke another item: the app-form usage is part of item 1's closed list (RC-C3/RC-C4); the precheck reuses `check-bundle.sh` (existing sibling row).

## Findings

### W1 — [wording] P2 probe row still carries the open decision F4 removed (plan _Threat & Probe Matrix_, line 153)

old: "`codesign --verify --strict` fails (`invalid destination for symbolic link`); if not, G1 adds a refusal (RC-S4 note)"
new: "`codesign --verify --strict` fails (`invalid destination for symbolic link`); if not, the implementer stops at step 4 and records a plan deviation for re-review (RC-S4)"

| shape               | result                                   |
| ------------------- | ---------------------------------------- |
| RC-S4 status cell   | reworded (F4) — ok                       |
| P2 probe row        | still "G1 adds a refusal" — stale        |
| Known limits        | no symlink entry — consistent with RC-S4 |
| G1 `link` row       | "left to the app's seal" — consistent    |
| Step 4 of the steps | "P1, P2, P3 probes" — consistent         |

## Commands run

| command                                                                              | exit |
| ------------------------------------------------------------------------------------ | ---- |
| `git fetch origin`                                                                   | 0    |
| `git log --oneline -4 origin/task/028-signed-and-notarized-release-dmg-make-release` | 0    |
| `git diff 2940bee 7b4b5fa -- <plan> <task doc>`                                      | 0    |
