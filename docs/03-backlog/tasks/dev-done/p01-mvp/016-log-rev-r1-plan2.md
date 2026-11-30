verdict: FAIL
mode: plan
pass_sha: 56ba3d1

# 016 — plan re-check (round 1, plan fix)

Scope: F1–F4 (plan fix ef7028a, `## Plan fix`) and F5 a–h (wording, 5c224c2 and 56ba3d1). I re-read
the whole plan at 56ba3d1 and the task doc diff `2571372..56ba3d1`. Nothing was built or run (plan mode).
Every finding is `[wording]`.

## Scoped findings

| finding                           | result                                                                                                                                                                                                                                                                                                                 |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 after-hook kinds               | fixed: `teardown::action` is an exhaustive table over all six `TunnelState` kinds plus a foreign id (`016-log-plan.md:68-78`); G4 has been rewritten; row `after_hook_action` covers every cell.                                                                                                                       |
| F2 Tunnel left after an interrupt | fixed: ids are recorded before sending; `cleanup` runs `it-preflight --disconnect-own` before `docker rm`; a failure is reported and cleanup continues; rows cover failure, SIGINT, SIGTERM and a failing disconnect; the Siblings row and Known limit 16 were added (task doc §8 too). One wording slip remains (W1). |
| F3 G6 not closed                  | fixed: `COPY` and `RUN` forms are closed; `ARG` needs a literal default; the version charset is closed; `$` words are confined to named segments; the exact ocpasswd RUN line passes the stated grammar; the fixture parser enforces `[A-Za-z0-9]{24}`; the refused-shapes row has every reviewer shape plus more.     |
| F4 post-Kick assert               | fixed: a fixed 15 s window, then `Status Connected{id}` (`016-log-plan.md:98, 200`)                                                                                                                                                                                                                                    |
| F5 a                              | applied (task doc §2 step 1)                                                                                                                                                                                                                                                                                           |
| F5 b                              | applied (§11), but the new text "(one sudo prompt)" became false with the R4 second `sudo -v` (W2)                                                                                                                                                                                                                     |
| F5 c                              | applied (§8 limits 4–16)                                                                                                                                                                                                                                                                                               |
| F5 d                              | applied (`016-log-plan.md:130, 178`)                                                                                                                                                                                                                                                                                   |
| F5 e                              | applied (limits 11–15)                                                                                                                                                                                                                                                                                                 |
| F5 f                              | applied (`OCUI_IT_OPENCONNECT` is gone; the pinned path comes from `ocui_core`)                                                                                                                                                                                                                                        |
| F5 g                              | applied (1f message)                                                                                                                                                                                                                                                                                                   |
| F5 h                              | applied as a Doc fixes row with the exact text (`016-log-plan.md:333`); `.gitleaks.toml` is edited at build time                                                                                                                                                                                                       |
| reviewer notes                    | adopted (exactly one utun, `lo0` check, second `sudo -v`)                                                                                                                                                                                                                                                              |

## Findings

### W1. [wording] `--disconnect-own` exit code disagrees with the teardown table on `Poll` → `Exited{own}`

The table (`016-log-plan.md:77`) says `Poll` ends at `Idle` or `Exited{∈ own}`. The binary's exit
codes (`:83-84`) map only "ending `Idle`" to 0, so a poll that ends at `Exited{own}` falls into "any other
outcome → 5". Cleanup would then print a false "start OpenConnect UI and Disconnect" line.

- `016-log-plan.md:83-84`: `` `Done` → 0; `Disconnect`/`Poll` ending
`Idle` → 0; `` → `` `Done` → 0; `Disconnect` ending `Idle`, or `Poll` ending `Idle` or `Exited{∈ own}`, → 0; ``
- Add a cell to the `after_hook_action` row (`:216`), or to a `--disconnect-own` outcome unit test:
  `Poll` then `Exited{A}` → exit 0.

| shape                                    | result                                                            |
| ---------------------------------------- | ----------------------------------------------------------------- |
| `Disconnecting{}` → `Idle`               | 0                                                                 |
| `Disconnecting{}` → `Exited{own}`        | 5 (should be 0)                                                   |
| `Disconnecting{}` → deadline             | 5                                                                 |
| `Disconnecting{}` → `Connected{B}`       | the table says fail; the exit code is unstated (5 by "any other") |
| `Connected{own}` → `Disconnect` → `Idle` | 0                                                                 |

### W2. [wording] "one sudo prompt" is false after R4's second `sudo -v`

- `docs/03-backlog/tasks/p01-mvp/016-ocserv-integration-test-target-make-it.md:167` (§11):
  `` `make it` (one sudo prompt) `` → `` `make it` (a sudo prompt; a second one only when the image build outlasts sudo's timeout) ``
- `016-log-plan.md:328` (README Doc fixes row): `the one sudo prompt` → `the sudo prompt (a second one only when the image build outlasts sudo's timeout)`

## Non-blocking notes

- accept: the cleanup at step 3 never runs `--disconnect-own` (run-profiles is emptied first), so a previous
  run's leftover Tunnel is caught by preflight 1f as not Idle (Known limit 16 names the fix).

## Commands run

| command                                                            | exit |
| ------------------------------------------------------------------ | ---- |
| `git status --short` / `git log --oneline -5` / `git fetch origin` | 0    |
| `git diff 2571372 56ba3d1 --stat` / `-- <task doc>` / `-- <plan>`  | 0    |
| `sed -n 1,6p .gitleaks.toml`                                       | 0    |
