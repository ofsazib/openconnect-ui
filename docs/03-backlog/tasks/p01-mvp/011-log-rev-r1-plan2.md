verdict: FAIL
mode: plan
pass_sha: 6c86c997d77de65c74bcf2de2061b97133d71035

# 011 — review round 1 (plan re-check)

Plan re-check (reviewer-rare.md → _Plan review_ → _Re-check_). Scope: F1, F2, F4, F5 (implementer,
1cd99ae + 6c86c99, `## Plan fix`) and F3, F6, F7 (orchestrator wording, 8a009ee, including the task doc
and 012 doc edits). No code, tests, probes or `make` targets; full gate not run, by policy. Read
with `git diff 8120138 HEAD` and the plan's changed sections. Step 1's "merge `origin/dev`" is an
orchestrator action (per the coordinator), not a finding.

**Every remaining finding is `[wording]`.** Each one has its exact replacement text below.

## Re-check of r1 findings

| r1 finding                              | result                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 `Unknown` deletes a password         | fixed. Initial-form table (`Stored`/`NotStored`/`Unknown`/new draft) at plan `:87-94`. The `keychain_plan` table is keyed on `turned off = baseline_remember && !remember` and is total: I checked all 2 × 2 × typed × status combinations against its 10 rows. An `Unknown` baseline never yields `Remove`/`DropOld`. `Move{None}` with `get` = `NotFound` → no `set`; another `get` error → R10. G2 invariant narrowed. Rows T08, T08b, T14, T16 and probe P18 assert it. One stale sentence in the worker section: W2. |
| F2 deny-list filters                    | fixed. R14 and G4 are closed allow-lists over an exhaustive `match` with no wildcard. Busy + dirty close → `[Discard, Cancel]`. T18/T12 iterate every variant and every `PromptChoice`, and assert `[]` plus unchanged state/view. P19 added.                                                                                                                                                                                                                                                                             |
| F3 [wording] ADR rewrite + eframe sites | applied: DF13 (0004), DF13b (0005), DF13c (0002 `superseded by 5`) and DF16 (tech spec) in the plan with step 10. Task doc `adr_refs`, `:73`, `:85`, `:161` and `:213`, and 012 `:162`, are edited in 8a009ee. DF15 is recorded as deferred.                                                                                                                                                                                                                                                                              |
| F4 username source                      | fixed. `Status` takes the saved username from the list. `Job::Forget(ProfileId)` → `delete_all_for_profile(id)` → `has_password(id, saved)`. Forget is disabled for a new draft. T10/T36 cover a dirty username, an orphan `<P1>:old`, and P2 sharing a username. The sibling row is updated. P20 added. One task doc site still describes the old calls: W1.                                                                                                                                                             |
| F5 `active_profile` row                 | fixed: T27 with the states 009 has (no `Reconnecting`, stated).                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| F6 [wording] Known limits               | applied in the plan (9 reworded, 11–13 added) and in task doc §8 (3–13). The R2 decision row still says "unverified": W3.                                                                                                                                                                                                                                                                                                                                                                                                 |
| F7 [wording] G3 siblings                | applied: 4 rows (Forget, Remove/DropOld/Move delete, stale retries, Set/Move set).                                                                                                                                                                                                                                                                                                                                                                                                                                        |

## Findings

### W1 — [wording] task doc §13-5 still names `delete` + `delete_cookie` for Forget

The F4 fix makes Forget call `delete_all_for_profile(id)` (T36). The task doc's §13 line still
asks for a test of `delete` + `delete_cookie`, so the §13 line and its test row disagree.

- `docs/03-backlog/tasks/p01-mvp/011-settings-window-to-manage-profiles-and-saved-passwords.md:205-206`
  old: ``Given Remember on + password + Save / Remember off + Save / Forget confirmed, then `set` /
    `delete` / `delete` + `delete_cookie`; and Remember off never calls `set`.``
  new: ``Given Remember on + password + Save / Remember off + Save / Forget confirmed, then `set` /
    `delete` / `delete_all_for_profile(id)` (the password under any username of the Profile and
    its Session cookie); and Remember off never calls `set`.``
- Add the matching _Doc fixes_ row in `011-log-plan.md`:
  `| DF22 task doc §13 :205-206 (orchestrator) | \`delete\` + \`delete_cookie\` | \`delete_all_for_profile(id)\` (the password under any username of the Profile and its Session cookie) |`

| site naming Forget's calls                                                | state                |
| ------------------------------------------------------------------------- | -------------------- |
| task doc §2 `:42` "deletes the password and the Session cookie (004/008)" | true as is           |
| task doc §6 `:110` "deletes the password and the cookie at once"          | true as is           |
| task doc §13 `:205-206`                                                   | stale (this finding) |
| plan T10/T36, worker `Forget(id)` bullet                                  | updated              |
| plan Siblings "Forget job" row                                            | updated              |

### W2 — [wording] worker `Save` bullet contradicts the F1 `Move{None}` rule

`011-log-plan.md:185-191` (worker, `Save`) still says "`Move{None}`: `get(old)`, `set(new)`,
`delete(old)`, `delete_cookie` … a failed `get`/`set` stops the plan before any delete of `old`".
That reads as `NotFound` on `get` stopping the plan, while `:117-119` and T14 say `NotFound` →
`delete(old)`, `delete_cookie`, no `set`.

- old: `` `Move{None}`: `get(old)`, `set(new)`, `delete(old)`, `delete_cookie`; ``
  new: `` `Move{None}`: `get(old)` → `Ok`: `set(new)`, `delete(old)`, `delete_cookie`; → `NotFound`: `delete(old)`, `delete_cookie` (no `set`); ``
- old: ``a failed `get`/`set` stops the plan``
  new: ``a `get` error other than `NotFound`, or a failed `set`, stops the plan``

### W3 — [wording] R2 row still calls the wgpu constant unverified

`011-log-plan.md:15` (R2, _Built_ column):

- old: `(unverified constant: Known limit 9)`
- new: `(checked in wgpu 30.0.2: Known limit 9)`

## Non-blocking notes

- N1 _accept_: the plan doesn't say how the busy and read-only allow-lists combine when both
  hold. Their intersection (`{CloseRequested, Answer(Cancel), Answer(Discard), Worker, Active}`)
  is the safe reading; the build should implement that and T12/T18 can assert it with one
  busy + read-only case.
- N2 _accept_: a busy + dirty `Unsaved{Close}` prompt keeps only `[Discard, Cancel]` after the
  job finishes. Say in the impl log whether the prompt is rebuilt with `Save` when `busy` clears.
- N3 _accept_: prettier turned step 1's "`deny.toml` exception (DF12) + ADR 0004 (DF13)" into a
  list bullet "- ADR 0004 (DF13)" (`011-log-plan.md:455`). It's cosmetic; it reads as one step.
- The r1 notes N1–N5 stand (has_password doc line, Remember-on + empty buffer, §2 title/size
  rows, `StoreError::Io` Display in the log line, DF15 deferred to a human).

## Commands run

| command                                                                                     | exit |
| ------------------------------------------------------------------------------------------- | ---- |
| `git pull --ff-only origin task/011-settings-window-to-manage-profiles-and-saved-passwords` | 0    |
| `git log --oneline -6`, `git rev-parse HEAD`                                                | 0    |
| `git diff 8120138 HEAD -- <task doc> <012 doc>`                                             | 0    |
| `git diff --stat 8120138 HEAD`                                                              | 0    |
