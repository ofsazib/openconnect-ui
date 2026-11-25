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
  task's impl log, *AC → test* table) → QA on `main`.

### Status

| Status | Meaning | Set by |
| --- | --- | --- |
| `Open` | No task covers it yet | — |
| `Planned` | At least one task doc lists it in `fr_refs` | `create-task`, when it writes the task |
| `Implemented` | Every task that lists it is `Merged to dev` or later | orchestrator, with the task status update |
| `Verified` | Every task that lists it is `Done` (QA passed on `main`) | orchestrator, with the task status update |
| `Changed` | The requirement changed after it was built; the code still does the old version. Moves back to `Planned` when the rework task is written | `create-task`, in the change path |
| `Removed` | The spec dropped it. The row stays so the id is never reused | `create-task`, in the change path |

An FR may need more than one task (for example, the API in one task and the screen in another). It
stays `Planned` until all of them are merged. NFR rows apply to every task that touches them.
Their status stays `Open` until the task that builds the shared mechanism sets them to `Planned`.

### When a requirement changes

1. **The spec changes first**, in one of two ways:
   - **Amendment** (the default for a small change): edit the current spec in place. Add a row
     `A<n>` (date, change, why, sections) to its *Amendments to v<N>* table, and put an
     "Amended (A<n>, date)" note at each changed section.
   - **New version** (keeping the old file): for a round of client feedback, a change that
     reopens a recorded decision, or one that touches many sections. It opens with a *What
     changed* table.

   A technical change becomes an ADR, or an amendment / new version of the tech spec the same
   way. Never edit a row without that source.
2. **Find the impact.** List the rows whose spec sections changed. Their *Tasks* cells give every
   task, and those tasks' impl logs give every test, that the change touches.
3. **Update each row**, keeping its id:

   | Change | Row | Status | Work |
   | --- | --- | --- | --- |
   | Wording only, same behavior | Edit text and spec ref | unchanged | none |
   | Behavior change, no task built yet | Rewrite | unchanged | A `Ready` task doc is edited. A running task: see step 4 |
   | Behavior change, already built | Rewrite | `Changed`, then `Planned` | A follow-up task `PPP.SS` (`parent:` = the task that built it) is added to *Tasks* |
   | Requirement dropped | Keep; strike the text with `~~…~~` | `Removed` | If built, a follow-up task removes the code |
   | New requirement | New row at the end of its area | `Open` | Planned like any other row |

4. **A running task is not rescoped mid-loop.** A task that is `In Progress`, `Changes Requested`
   or `In Review` finishes on the old version, and the change comes as a follow-up task. The one
   exception: when the old behavior must never ship (money, security, data loss), the orchestrator
   sets the task `Blocked`, and the user decides whether to edit or cancel it.
5. **Log it** in the *Change log* at the end of this file, in the same commit as the row edits.

### Areas

One short prefix per functional area of the spec; add a row when the first requirement of a new
area is written.

| Prefix | Area |
| --- | --- |

---

## Non-functional and cross-cutting requirements

| ID | Requirement | Spec | Epic | Tasks | Status |
| --- | --- | --- | --- | --- | --- |

## Foundation

| ID | Requirement | Spec | Epic | Tasks | Status |
| --- | --- | --- | --- | --- | --- |

## MVP: menu bar, Profiles, Keychain, connect and auto-reconnect

| ID | Requirement | Spec | Epic | Tasks | Status |
| --- | --- | --- | --- | --- | --- |

## MFA, SSO, launch at login, Trusted networks, split tunnel

| ID | Requirement | Spec | Epic | Tasks | Status |
| --- | --- | --- | --- | --- | --- |

## Kill switch, import, signed and notarized releases

| ID | Requirement | Spec | Epic | Tasks | Status |
| --- | --- | --- | --- | --- | --- |

## Spec gaps and conflicts found while building this register

These don't block writing tasks. Each one is settled when the task that needs it is drafted in
`create-task` (the grilling step), and the result goes into that task's Section 7. A settled item
is marked **Resolved** here with the task id.

| # | Gap or conflict | Rows | Settle by |
| --- | --- | --- | --- |

## Change log

One line per requirement change (see *When a requirement changes*). Newest first.

| Date | Rows | Change | Source | Follow-up tasks |
| --- | --- | --- | --- | --- |
