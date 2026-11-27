verdict: PASS
mode: plan
pass_sha: 3eabb62

# 026 — plan review, round 1 re-check

Scope: F1 (implementer, f186b99), F2–F4 (orchestrator, 2728afb), task-doc §8 Known limits 3–7
(3eabb62). Read: `git diff 2ebf456 HEAD` of the plan and the task doc, the plan's _Plan fix_ section.
Not re-reviewed: plan sections the fix didn't touch (D3–D11, D13–D17, Guards, Siblings, Outbound
order), which passed in round 1. Full gate not run (plan mode).

## Re-check

| finding                      | result | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| ---------------------------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1                           | fixed  | D1 now (c): `INTERNAL_IP4_DNS` = every server in Profile order (IPv6 expanded), `INTERNAL_IP6_DNS` = the IPv6 servers or unset. D2 is N/A, because `custom` always has ≥ 1 server. D12 is rewritten. Old Known limits 3/4 are removed and the rest renumbered; the references at plan:194, :220 and :341 match the new numbers. T19 adds rows for v4+v6 Profile order, v6 first, only v6 (both variables) and only v6 + domains. `DNS_HELP` is rewritten and keeps §8's "documented in the Settings help text" true; T27 asserts the exact text. New Known limit 7 covers the expanded IPv6 text. |
| F2                           | fixed  | Known limit 6 (plan and task doc): NAT64 `64:ff9b::/96` and `100::/64` are accepted, outside `::/16`. Correct: their first groups are `0x0064` and `0x0100`. T1 includes `64:ff9b::808:808`.                                                                                                                                                                                                                                                                                                                                                                                                      |
| F3                           | fixed  | Task doc §2 Profile bullet and §2 wrapper bullet match the given text. §14 matches. §8's first bullet is unchanged and true under (c). The wrapper-header row names "INTERNAL_IP4_DNS carries every server (D1 c)".                                                                                                                                                                                                                                                                                                                                                                               |
| F4                           | fixed  | T16 lists `tunnel/otp_tests.rs:542`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| task-doc §8 Known limits 3–7 | pass   | Items 3–7 match plan Known limits 3–7 word for word, apart from the D-references and the `(D10, …)` aside; they agree with vpnc-script lines 630–745 read in round 1. No old limit text about IPv6 servers being ignored remains (`grep -n "IPv6"` on the task doc: lines 30, 36, 81, 97, 147, all consistent with (c)).                                                                                                                                                                                                                                                                          |

Nothing the change broke: I found no remaining reference to the removed limits or the old D1 mapping.
`grep "Known limit"` over the plan and the task doc shows every number matches the renumbered list.

## Notes (non-blocking)

- accept: the plan's Doc-fixes table now begins with `same, §8 Known limits`. The row that named
  the task-doc path was dropped with F3, so "same" points at nothing. The task-doc rows are already
  applied (2728afb, 3eabb62), so the build is unaffected. If the plan is edited again, replace
  `same, §8 Known limits` with
  `docs/03-backlog/tasks/p02-auth-automation/026-per-profile-dns-servers-and-search-domains.md §8 Known limits`.

## Commands run

| command                                                                                      | exit |
| -------------------------------------------------------------------------------------------- | ---- |
| git fetch origin                                                                             | 0    |
| git log --oneline -6                                                                         | 0    |
| git status --short                                                                           | 0    |
| git diff 2ebf456 HEAD --stat / -- task doc                                                   | 0    |
| grep/sed on 026-log-plan.md and the task doc (D1, D2, D12, DNS_HELP, Known limits, T16, T19) | 0    |
