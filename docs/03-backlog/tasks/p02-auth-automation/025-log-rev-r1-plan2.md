verdict: FAIL
mode: plan
pass_sha: aa06a71425962414965e08361160e65aec3cd35f

# 025 — plan review, round 1, re-check

Scope: F1–F3 (implementer plan fix c7a4e9f, `## Plan fix`), F4–F5 (orchestrator wording c980005),
the D4 note on T9. Not re-reviewed: plan parts the fix did not touch (passed in
`025-log-rev-r1-plan.md`). Plan mode: no source, tests, make targets or probes; full gate not run,
by policy.

## Re-check

| item                     | result                                                                                                                                                                                                              |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 D9 presence           | fixed: `if /usr/bin/printenv "$n" >/dev/null` (0 present, 1 absent, other → refuse), value read only when present, present-empty → refuse; T20a (absent-index path, red under 659515f) and T23a (four empty shapes) |
| F2 `only` + gateway IPv6 | fixed: D8 sets `CISCO_IPV6_SPLIT_INC` = IPv6 count, `0` when none, after unsetting the server's entries; T22a covers address, netmask-only, neither                                                                 |
| F3 hidden `include` rows | rule fixed (Architecture `validate` line); T30a's sequence breaks the plan's own message filter (F6)                                                                                                                |
| F4 task-doc wording      | applied as given (§2 ×3, §6 AC4, §8 server+extra, KL 4–14, §8b Guard 2, §9b, §13)                                                                                                                                   |
| F5 `/0`                  | applied (`025-log-plan.md:41`)                                                                                                                                                                                      |
| D4 note on T9            | fixed: first group `2fff`, outside the reserved list                                                                                                                                                                |
| side effects             | none found: D8/D9/T9 edits change no other row; task doc §2 wrapper bullet still true                                                                                                                               |

## Findings

### F6 — [wording] T30a sends `SetRoutingMode` while the Save job runs, which the plan's filter blocks

`025-log-plan.md` T30a row (_Plan fix_ → _Test Table (added rows)_) does "Save → … before the
result, `SetRoutingMode(Only)` → rows still …". `:79-81` puts `SetRoutingMode` in the filter
tables "blocked while busy", and T31 asserts it is ignored while busy. So in T30a the switch back is
a no-op and the following assertions (errors on `Include(0)`, `Include(1)`, `Extra(0)`) fail, or
the implementer has to weaken the filter. Replace the T30a assertion cell
old: `` `only` with include rows `bad`, `""`, `172.16.0.0/12` and extra `172.16.0.0/12` → `SetRoutingMode(Server)` → Save → no error, `Job::Save` input `include == []`, `extra == ["172.16.0.0/12"]`; before the result, `SetRoutingMode(Only)` → rows still `bad`, `""`, `172.16.0.0/12`; Save → errors `(Include(0), BadFormat text)`, `(Include(1), Required)`, `(Extra(0), Duplicate text)` and no `Job` ``
new: `` `only` with include rows `bad`, `""`, `172.16.0.0/12` and extra `172.16.0.0/12` → `SetRoutingMode(Server)` → `validate` returns no error; `SetRoutingMode(Only)` → rows still `bad`, `""`, `172.16.0.0/12`, Save → errors `(Include(0), BadFormat text)`, `(Include(1), Required)`, `(Extra(0), Duplicate text)` and no `Job`; `SetRoutingMode(Server)` → Save → no error, `Job::Save` input `include == []`, `extra == ["172.16.0.0/12"]` ``

| shape                                 | result                                                                    |
| ------------------------------------- | ------------------------------------------------------------------------- |
| switch mode with no job in flight     | allowed (filter passes)                                                   |
| switch mode while Save in flight      | blocked (T31) — T30a as written                                           |
| Save in `only` with errors            | no `Job`, not busy — new order relies on this                             |
| Save in `server` with hidden bad rows | `Job::Save`, `include == []`                                              |
| switch back after Save result         | form reloads from the store (`include == []`) — not what F3 asked to show |

## Notes (non-blocking)

- Accept: D9's "printenv status other than 0/1 → refuse" branch is checked by reading only. A
  test can't trigger it because `/usr/bin/printenv` is an absolute system path (G2b). Flag: the
  next review reads the `else` arm and confirms it ends in the refuse call.

## Commands run

| command                                       | exit |
| --------------------------------------------- | ---- |
| `git pull --ff-only`                          | 0    |
| `git log --oneline -4` / `git rev-parse HEAD` | 0    |
| `git diff 659515f c980005 -- <task doc>`      | 0    |
| `git diff 659515f c7a4e9f -- 025-log-plan.md` | 0    |
