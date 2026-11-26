# 017 — review, round 1, plan re-check

verdict: PASS
mode: plan
pass_sha: 4011cfe3162e7f196c588552d511e4443dfb6627

Scope: F1, F2, F3 (plan fix, 4011cfe, `## Plan fix`) and F4, F5, F6 (wording, 231c5a9), plus
anything those changes broke. Not reviewed again: the rest of the plan (PASSed in round 1 except
these findings). Plan mode: no code, tests, probes or make targets. Full gate not run, by policy.

## Re-check

| finding                                                 | result           | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ------------------------------------------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 x86 target missing                                   | fixed            | G11 added (closed allow-list: rustup exit 0 and a line exactly `x86_64-apple-darwin`; everything else → exit 2 before cargo); PC row `check_x86_names_host_tools_when_target_missing` covers missing line, `x86_64-apple-darwin-TestOnly` (test-defined), trailing space, rustup exit 1, no rustup, with a cargo-marker check; control row proves cargo runs with `--target x86_64-apple-darwin` and its exit (0, 7) passes through; Known limit 4 dropped |
| F2 busy assertion                                       | fixed            | busy row asserts exit 1, reason line one of the two CPU reasons, parsed CPU mean > 0.50; a broken busy loop now fails even when RSS is over                                                                                                                                                                                                                                                                                                                |
| F3 knob inheritance                                     | fixed            | recipe line `env -u PERF_SETTLE_SECS -u PERF_WINDOW_SECS bash scripts/app-perf.sh …`; G12; PC row parses `make -n perf PERF_WINDOW_SECS=3` with `PERF_SETTLE_SECS=2` in env (both inheritance routes) and is red on the old recipe; D3 "never sets them" reworded; DF9 states it                                                                                                                                                                           |
| F4 task doc §2 :42, §4c :56, AC4 :79-82, §13.3 :152-153 | applied as given | `git diff adf2b04 231c5a9` on the task doc; AC5 unchanged                                                                                                                                                                                                                                                                                                                                                                                                  |
| F5 task doc §8 bullet :89-90, Known limits 4–7          | applied as given | same diff; plan Known limits 1–7 now match task §8 1–7                                                                                                                                                                                                                                                                                                                                                                                                     |
| F6 DF3, DF12 closed-list wording                        | applied as given | plan lines 176, 185 at 4011cfe                                                                                                                                                                                                                                                                                                                                                                                                                             |

Nothing the fix broke: G11 and G12 each have invariant, threat line, allow-list, refusing default and
a row; the old probe-matrix "impossible by construction" is narrowed with the RUSTFLAGS caveat;
Known-limit numbers in the probe matrix moved 5 → 4 consistently.

## Ruling: conditional Known limit 8 (control row `perf_idle_debug_agent_cpu_within_budget`)

Accept, on these conditions (no AC needs the control; AC4's red path is proven by the busy row's
reason + CPU value, and the green budget path by the stub rows and the human `make perf`):

1. Before dropping it, try one longer settle (`PERF_SETTLE_SECS=15`) as a second attempt; log each
   run's parsed CPU mean in _Commands run_ (5 rows per attempt).
2. If it is dropped, the reason written is the observed one, not the presumed "start-up CPU decays
   slower". Exact text for task §8, after limit 7 (orchestrator):
   ```
     8. `make test` has no idle-CPU control on the debug Agent: its CPU mean after the test settle
        stayed above 0.50 % in the build's runs (<the logged means>); the idle CPU budget is checked
        only by the human-run `make perf` on the release bundle.
   ```
   and the plan's Test-table row becomes `N/A — see Known limit 8`.
3. The release `make perf` run in _Commands run_ is then required evidence (not optional): if its
   CPU mean is also > 0.5 %, that is an NFR-PERF-001 miss → propose a Bug task, per §8 limit 3.

## Findings

None blocking.

## Notes (non-blocking)

- accept: task doc :99-100 Known limit 4's continuation line `not quit through Quit\` (Quit asks …`
  has no indent (lazy continuation; renders the same). Cosmetic; optional fix: indent it 5 spaces
  like the other continuation lines.
- accept: task doc :42 and :79 exceed the doc's usual wrap width; prettier may reflow them.
- carried from round 1: defer → 022 (connect on launch makes `make perf` with the real HOME
  non-idle).

## Commands run

| command                                                             | exit |
| ------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                  | 0    |
| `git log --oneline -5`; `git status --short`                        | 0    |
| `git show --stat 4011cfe 231c5a9`                                   | 0    |
| `git diff -w --word-diff=plain 231c5a9 4011cfe -- …017-log-plan.md` | 0    |
| `git diff adf2b04 231c5a9 -- …017-…make-perf.md`                    | 0    |
| `git show 4011cfe:…017-log-plan.md`                                 | 0    |
