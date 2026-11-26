verdict: FAIL
mode: plan
pass_sha: 34c5fe9069a83d8f9e59db821aed62e94867ea87

# 015 — plan review, round 1

Scope: the task doc, `015-log-plan.md` (commit 34c5fe9), spec §F5 / §F7 / Architecture,
FR-NOTIF-001 / FR-RECON-004 rows, `general.md` → _Claims and guards_ / _Guards_. Mode plan: no
source, no tests, no `make`, no probes (4.0 / 4.1 / 4.2 not applicable). run: quick.

## Rulings asked for

| item                                        | ruling                                                                                      | reason                                                                                                                                                                                                                   |
| ------------------------------------------- | ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| D3 wake run → `Reconnected`                 | accept                                                                                      | §2 line 32 says "the policy reaches `Connected` again"; a wake run is a policy run. It is new user-visible behaviour (a `Reconnected` banner after each wake, with no `lost` before it), so it needs a task doc line: F3 |
| D4 no delegate, click only activates        | accept                                                                                      | §2 line 41 already scopes it ("best effort: activates the app"); a delegate costs a new `unsafe` module and an ADR for a P1 nicety. KL3 / KL4 carry the limits with a revisit trigger                                    |
| D5 pre-Tunnel Connect failures post nothing | reject as written                                                                           | F1                                                                                                                                                                                                                       |
| D9 unknown Profile → skip + debug line      | accept                                                                                      | §8 only asks that nothing breaks; the name is the only identifying text. The name lookup's other Profile kinds are untested: F4                                                                                          |
| R1                                          | accept                                                                                      | matches D4                                                                                                                                                                                                               |
| R2                                          | accept (by reference to the plan's KL3–10 text; KL1's added parenthetical should go in too) | —                                                                                                                                                                                                                        |
| R3                                          | reject as written                                                                           | depends on D5 (F1); its new text is elided (`→ ...`) and §8 line 86 says the same and has no row (F3)                                                                                                                    |

## Findings (most severe first)

### F1 — D5 drops a §2 / §8 case: user Connect failures before a Tunnel get no notice

- Where: plan D5, Known limit 6, Doc fix R3, Siblings row `connect_task outcomes`.
- What: task §2 line 33 ("a user connect fails → `Couldn't connect …`") and §8 line 86 ("A user
  connect that fails before `Connected` → one `Couldn't connect` notice") cover every failed user
  Connect. D5 keeps only the Tunnel-exit kind and rewrites §2 to match. Left out: Helper
  unreachable, openconnect unavailable, spawn failed, Keychain locked / error. These are the most
  likely first-run failures (Helper not installed). The menu closes on the click, so with no banner
  the user gets no feedback. FR-NOTIF-001 is marked "full" and says "failed (with reason)".
- The reason given does not hold. "Shown in the menu's status line" is true of Tunnel-exit
  failures too, and those still get a notice. "Reach only the main thread" also does not hold: the
  `Gate`, the notifier and the Profile names are on the main thread already.
- Fixed looks like one of these:
  - (a) the controller maps each failing `ConnectOutcome` kind to `Event::Failed{p, kind, text}`,
    with the text from the closed status-line table, and feeds it to the same `Notice::render` +
    `Gate`;
  - (b) the connect task reports the failure to the driver so the rule stays in the runtime.
    Either way the plan must:
  - give the closed list of `ConnectOutcome` kinds and what each one yields. Suggested: notice for
    the failures; none for `NoPassword` (prompt opens), `AlreadyConnected`, and Keychain denied by
    the user, if the plan argues that the user caused it;
  - add a §4c note if the source is on the main thread;
  - add a core table row and a `menu_flow` row per kind (red: no post; green: one
    `Couldn't connect to Work: <text>`);
  - remove KL6 or narrow it to the excluded kinds.
- Class: a sibling source of the same notice (`Failed`) left out of the rule.

| shape (user Connect failure)                     | plan yields               |
| ------------------------------------------------ | ------------------------- |
| Tunnel `Exited{AuthFailed, was_connected:false}` | notice (R5)               |
| Helper unreachable                               | none                      |
| openconnect unavailable / binary check failed    | none                      |
| spawn failed                                     | none                      |
| Keychain locked / error                          | none                      |
| `NoPassword`                                     | none (prompt; acceptable) |

Self-review items 2 and 6 are marked pass but miss this kind.

### F2 — Kinds: 014's network-change path (`Offline`, `Resuming`) has no rule rows or tests

- Where: Table R (`run` includes `Offline` and `Resuming`), the T1 row list, Siblings.
- What: the task's §9 / §9b name 014 as an input. The plan only works through 014's sleep path
  (D3, T17). Nothing says what notices come from:
  - a network loss while connected;
  - an `Offline` run that comes back;
  - a network change that restarts a live Tunnel.
    If 014 restarts the Tunnel itself, `Exited{was_connected:true}` arrives with `run(before)` true,
    so R1 does not fire, and the later `Connected` gives `Reconnected` with no `lost`. That is the
    D3 shape, but nobody decided it.
- Fixed looks like this:
  - a decision row (or an extension of D3) for the network-change episodes;
  - T1 rows for each 014 network input and for the `Offline` / `Resuming` states (before and
    after);
  - one `reconnect_flow` episode row with an exact expected post list;
  - a §2 doc line if the result is a `Reconnected` with no `lost`.
- Class: input kinds the rule must classify, taken from a named dependency.

| shape                                                   | covered in plan? |
| ------------------------------------------------------- | ---------------- |
| sleep → wake → Connected                                | yes (T17)        |
| network down while connected → Offline → up → Connected | no               |
| network change restarts a live Tunnel                   | no               |
| `Offline` run gives up                                  | no               |
| user Disconnect while `Offline`                         | no               |

Self-review item 2 is marked pass but misses this.

### F3 — [wording] Doc fixes incomplete: D3 / D7 have no row, R3 is elided, §8 line 86 has no row

Exact replacements, assuming F1 is fixed by covering the failures (adjust the §8 text to the
closed kind list F1 settles):

- `015-notifications-…-failed.md:32`
  - old: ``  - the policy reaches `Connected` again → `Reconnected to <name>`;``
  - new: ``  - the policy reaches `Connected` again (after a drop, or after a wake from sleep, which posts no notice of its own) → `Reconnected to <name>` (the new `<ip>` in the body);``
- `015-notifications-…-failed.md:33-34`, R3's new text in full:
  - ``  - the policy gives up, or a user connect fails (its Tunnel ends before `Connected`, or the Connect is refused before a Tunnel starts, see §8) → `Couldn't connect to <name>: <reason text>`;``
  - `    (reason from the same table as 009's status line);`
- `015-notifications-…-failed.md:86`
  - old: ``- A user connect that fails before `Connected` → one `Couldn't connect` notice (no "lost").``
  - new: ``- A user connect that fails before `Connected` (Tunnel exit, or a refusal before the Tunnel: <closed list from F1>) → one `Couldn't connect` notice (no "lost"); `NoPassword` and `AlreadyConnected` post none.``
- If D5 is kept instead (the orchestrator overrides F1), R3 still needs this full text, with no
  `...`:
  - ``  - the policy gives up, or a user connect's Tunnel ends before `Connected` → `Couldn't connect to <name>: <reason text>` (a Connect refused before a Tunnel starts: Known limit 6)``
  - `    (reason from the same table as 009's status line);`
  - and line 86 then becomes: ``- A user connect whose Tunnel ends before `Connected` → one `Couldn't connect` notice (no "lost"); refused before a Tunnel starts → none (Known limit 6).``

Self-review item 7 is marked pass but misses these.

### F4 — Kinds for the name lookup (D9): only "deleted" is tested

- Where: D9, Step 6 ("render with the name from `d.deps.profiles`"), T19.
- What: D9 drops a notice when the Profile is not in the driver's list. The plan never says how
  that list follows Settings changes, and it tests only the deleted case. If the list is stale, a
  Profile added after start is silently never notified, and the fail-closed skip hides it. A
  rename would show the old name.
- Fixed looks like this:
  - say which message refreshes the driver's list;
  - add `reconnect_flow` rows: a Profile added in Settings after start, then a user Connect, posts
    `Connected to <new name>`; a Profile renamed before a drop posts `… lost` with the new name.
- Class: the classification kinds of a lookup with a skip default.

| Profile kind at lookup    | covered?  |
| ------------------------- | --------- |
| known at start            | yes (T3)  |
| deleted                   | yes (T19) |
| added after start         | no        |
| renamed after start       | no        |
| renamed during an episode | no        |

### F5 — Test rows: red column missing, and one vacuous assertion

- Where: Test table rows T12–T21.
- What:
  - T12–T21 give only a green path (checklist item 4 asks for both).
  - T18 (start with `Connected` → no post) passes even if notices are never wired.
- Fixed looks like this:
  - add the red path (compile error / the post or line that is absent);
  - give T18 a positive control: after the silent start, a drop posts exactly `[lost]`.
- Class: a "nothing happens" test with no positive control.

| shape | result                                |
| ----- | ------------------------------------- |
| T15   | has a control (`[lost]` stays)        |
| T16   | has a control (1 post)                |
| T17   | has a control (`Reconnected`)         |
| T18   | no control                            |
| T19   | has a control (`notice_skipped` line) |

### F6 — [wording] Gn2 points at the wrong test

- `015-log-plan.md:112`, Guards row Gn2, "default branch" column
  - old: `T8 walks every pair`
  - new: ``T9's `notify::tests::gate_table` walks every pair``

## Checklist (plan review)

| #   | item                          | result                                                                                                                                                |
| --- | ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | threat model / refusal shapes | pass — §8b N/A holds; Gn1 and Gn2 are by construction, with an invariant, a threat line, an allow-list and a refusing default (fix the reference, F6) |
| 2   | kinds                         | FAIL — F1, F2, F4                                                                                                                                     |
| 3   | locks                         | N/A — no lock beyond the one-shot answer `Mutex`, which takes no other lock                                                                           |
| 4   | AC → test rows                | FAIL — F1 (§8 line 86 partly unmapped), F5                                                                                                            |
| 5   | known limits                  | pass, apart from KL6 (F1)                                                                                                                             |
| 6   | siblings                      | FAIL — F1 (connect-outcome sources), F2 (014 network path)                                                                                            |
| 7   | doc fixes                     | FAIL — F3 (wording)                                                                                                                                   |
| 8   | outbound / jobs               | N/A — local OS call only                                                                                                                              |
| 9   | stale text                    | F6 (wording)                                                                                                                                          |

## Notes (non-blocking)

- accept: D1 (the rule in the driver; one in-order stream, matches §4c).
- accept: D6, D7, D8.
- accept: Gate KL8. Only the latest notice is kept while the permission is asked, a one-time
  window.
- accept: KL5. A permission revoked later logs one `notice_post_failed` per post; this is a log
  line, not a guard.

## Commands run

Docs were read with Read / cat / grep (no source).

| command                             | exit |
| ----------------------------------- | ---- |
| `git fetch origin`                  | 0    |
| `git log --oneline -3`              | 0    |
| `git rev-parse HEAD`                | 0    |
| `git status --short`                | 0    |
| `git diff origin/dev...HEAD --stat` | 0    |
