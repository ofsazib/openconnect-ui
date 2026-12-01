verdict: FAIL
mode: plan
pass_sha: f9df9a1

# 003 — plan review, round 1, re-check

Scope: F1 and F2 (implementer plan fix, f9df9a1, `## Plan fix`) and F3–F6 (wording from the orchestrator, 10e157b), plus anything those changes broke. Run: quick. No source code, tests or probes. Only the two findings below remain, and both are `[wording]`.

## Re-check of round-1 findings

| finding               | result | evidence (plan line)                                                                                                                                                                                                                                                                                                                                                         |
| --------------------- | ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 error chain        | fixed  | G1 threat line now lists `?outer`, `%e` over each `source()` link, and `{:#?}`. T15 adds `Outer(#[source] Inner)` and `Inner(SecretString)` with these shapes and states both the red and green paths. T18 runs the same shapes through the file. P4 updated.                                                                                                                |
| F2 HOME kinds         | fixed  | `home_var()` reads `HOME` only, with no passwd fallback. `classify_home` is a closed list: unset, `""` and relative give `None`; absolute gives `Some`. `None` maps to `Sink::Unusable(NoHome)`, which writes to stderr with one warning, so KL11 now matches the design. Tests T34, T35, T36 and I7, plus P14, cover all four kinds. G3's default branch includes `NoHome`. |
| F3 capture_logs limit | fixed  | KL14 added. The docstring repeats it verbatim. T32 checks that an event from a spawned thread is not captured.                                                                                                                                                                                                                                                               |
| F4 Doc fixes          | fixed  | Every exact row from round 1 is present: §2 appender, §2 cap, AC1, AC3, §11, §13 cap, §9b HOME, and the README with UTC. KL row now covers 4–14.                                                                                                                                                                                                                             |
| F5 red/green, AC7     | fixed  | T8, T10, T25 and T26 have red assertions. The AC7 row is now "by construction: G6 + T19, I1, I2".                                                                                                                                                                                                                                                                            |
| F6 exit-path siblings | fixed  | Two Siblings rows added. KL2 extended to cover abort-on-panic.                                                                                                                                                                                                                                                                                                               |

## Findings

### R1 — [wording] Formats section's warning reasons omit `NoHome` (stale after F2)

- Where: `docs/03-backlog/tasks/p01-mvp/003-log-plan.md`, `### Formats`, line ~60.
- Problem: the line lists `reason=Symlink|NotADirectory|Io(kind)`. T36, I7 and KL11 all require `reason=NoHome`.
- Fix (old → new): `` `WARN ... event="log_dir_unusable" reason=Symlink|NotADirectory|Io(kind)` `` → `` `WARN ... event="log_dir_unusable" reason=NoHome|Symlink|NotADirectory|Io(kind)` ``

### R2 — [wording] Stale text in the Self-review and Siblings tables

- Where: plan `## Self-review` row 5, and `## Siblings` row "panic with `panic = "abort"`".
- Fix (old → new):
  - Self-review row 5: `13 items; 4–13 carried to the task doc via Doc fixes` → `14 items; 4–14 carried to the task doc via Doc fixes`
  - Siblings row: `Known limit 2 (extend: "or the process aborts on panic")` → `Known limit 2`
- Self-review note: row 5 was marked pass with a stale count.

## Checklist (re-check)

| item                           | result                                                                          |
| ------------------------------ | ------------------------------------------------------------------------------- |
| 1 Threat model, refusal shapes | pass                                                                            |
| 2 Kinds                        | pass                                                                            |
| 3 Locks                        | N/A: no lock beyond the appender channel, the `AtomicBool` and the test `Mutex` |
| 4 AC → rows                    | pass                                                                            |
| 5 Known limits                 | pass                                                                            |
| 6 Siblings                     | pass                                                                            |
| 7 Doc fixes                    | pass                                                                            |
| 8 Outbound                     | N/A: no outbound call or job                                                    |
| 9 Stale text                   | FAIL ([wording]): R1, R2                                                        |

## Commands run

| command                                      | exit |
| -------------------------------------------- | ---- |
| `git pull --ff-only`                         | 0    |
| `git log --oneline -5`                       | 0    |
| `git status --short`                         | 0    |
| `git diff c65ea96 HEAD -- <plan> <task doc>` | 0    |
