# 017 — review, round 1, plan

verdict: FAIL
mode: plan
pass_sha: adf2b04f5b43a9a4c777cf4d420101a3d8c8b4e4

Plan reviewed: `017-log-plan.md` at adf2b04 (the working-tree copy differs only by table
re-formatting, checked with `git diff -w --word-diff`). Plan mode: no code, tests, probes or make
targets; 4.0 / 4.1 / 4.2 not applicable. Full gate not run, by policy.

## Rulings asked for

| item                                                                 | ruling                                                                                                                                                 |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| D1 `--perf-quit-after-secs` → existing `Menu(Quit)`                  | accept (one `WaitUntil` deadline, hidden flag on the app.md closed list via DF4)                                                                       |
| D2 script codes 0/1/2, make exits 2                                  | accept (GNU make exits 2 on any failed recipe)                                                                                                         |
| D3 `PERF_SETTLE_SECS` / `PERF_WINDOW_SECS` knobs                     | accept with F3 (make perf must clear them)                                                                                                             |
| D4 stub test for the pass logic, real numbers from human `make perf` | accept; AC4 / §13.3 reworded (F4) so the review doesn't read AC4 as manual-only                                                                        |
| D5 `scripts/check-x86.sh` from `typecheck`                           | accept                                                                                                                                                 |
| DF1                                                                  | accept, with the exact per-site text in F4 (DF1 as written misses §13.3, isn't per-site, and AC5 needs no change: `make perf` over SSH really exits 2) |
| DF2                                                                  | accept as written                                                                                                                                      |
| Known limit 4                                                        | reject: testable with a fake `rustup` on PATH (F1); drop it                                                                                            |
| Known limits 5, 6, 8                                                 | accept; text for task §8 in F5                                                                                                                         |
| Known limit 7                                                        | accept, extended with "a file `lipo` can't read is treated as not Mach-O" (F5)                                                                         |

## Findings (most severe first)

### F1 — §8 "x86_64 target not installed" row is N/A, but it is testable without touching the toolchain

- plan Test Table row "§8 x86 target missing" (N/A — needs uninstalling a rustup target), Known limit 4.
- The plan's own design makes `check-x86.sh` decide from `rustup target list --installed`. The plan
  already puts fake tools first on `PATH` for the PC tests; a fake `rustup` printing only
  `aarch64-apple-darwin` drives the message branch with nothing uninstalled. So the N/A doesn't hold
  (check a2), and the self-review item 4 "pass" is wrong for this row.
- Fixed looks like: PC row `check_x86_names_host_tools_when_target_missing` (table): fake `rustup`
  prints `aarch64-apple-darwin` only, exit 0 → script exit 2, stderr names `make host-tools`, a fake
  `cargo` marker is not written; fake `rustup` prints `x86_64-apple-darwin-TestOnly` → exit 2 (no
  exact line match); fake `rustup` exits 1 → exit 2 (default branch refuses). Known limit 4 removed.
- Class: an N/A on a branch that a PATH stub reaches.

| shape                                                           | result                   |
| --------------------------------------------------------------- | ------------------------ |
| target missing (fake rustup without the line)                   | not in Test Table        |
| near-miss line (`x86_64-apple-darwin-TestOnly`, trailing space) | not in Test Table        |
| rustup exits non-zero                                           | not in Test Table        |
| rustup not on PATH                                              | not in Test Table        |
| target present (fake rustup lists it) → cargo runs              | implied by AC3 rows only |

### F2 — the busy-loop test asserts `perf: FAIL (CPU over budget)` on a debug Agent whose RSS the plan says is larger

- plan Test Table row "AC4 / §13.3 busy" (`perf_fails_on_the_busy_agent`) vs D4 ("the test binary is a
  debug build (larger RSS …) … would flake").
- If the debug Agent's peak RSS is ≥ 30720 KiB the script prints `RSS and CPU over budget`, so the
  exact assertion flakes; and an exit-1 check alone would pass on RSS even with the busy loop
  broken, so it would not prove the CPU path AC4 names.
- Fixed looks like: assert exit 1, the reason line is exactly one of `perf: FAIL (CPU over budget)` /
  `perf: FAIL (RSS and CPU over budget)`, and the parsed `CPU mean <a> %` value is > 0.50. Add a
  control row with the same debug Agent and no `OCUI_PERF_SELFTEST_BUSY`: its `CPU mean` line ≤ 0.50
  is asserted only if not flaky; otherwise say why it is left out in Known limits.
- Class: a test assertion that depends on an unbudgeted second metric.

| shape                               | result                                                                                   |
| ----------------------------------- | ---------------------------------------------------------------------------------------- |
| debug RSS < 30 MB, busy             | passes as planned                                                                        |
| debug RSS ≥ 30 MB, busy             | exact assertion fails (flake)                                                            |
| debug RSS ≥ 30 MB, busy loop broken | exit 1 still; only the reason line catches it                                            |
| busy env `1` but feature off        | test is `cfg(feature)`; `make test` uses `--all-features` (scripts/app-test.sh:25), runs |
| CPU mean just above 0.50            | covered by stub boundary rows                                                            |

### F3 — `make perf` inherits `PERF_SETTLE_SECS` / `PERF_WINDOW_SECS` from the caller's environment

- plan D3 ("`make perf` never sets them"), `make perf` recipe, help text "30 s settle, 60 s of ps
  samples", DF9 README.
- make passes the caller's environment to the recipe, so `PERF_WINDOW_SECS=3 make perf` (or a value
  left exported in a shell after running the tests by hand) measures 3 s and still prints `PASS`
  with exit 0. The help text and README claim 30 s / 60 s as fixed.
- Fixed looks like: the recipe's last line is
  `@env -u PERF_SETTLE_SECS -u PERF_WINDOW_SECS bash scripts/app-perf.sh "target/release/bundle/OpenConnect UI.app/Contents/MacOS/agent"`;
  a PC row parses `make -n perf` and asserts that line's tokens start with
  `env -u PERF_SETTLE_SECS -u PERF_WINDOW_SECS bash scripts/app-perf.sh`.
- Class: an absolute claim ("never") about values the caller controls.

| shape                                                                          | result                                           |
| ------------------------------------------------------------------------------ | ------------------------------------------------ |
| `PERF_WINDOW_SECS` exported in the caller                                      | reaches the script (gap)                         |
| `PERF_SETTLE_SECS` exported                                                    | reaches the script (gap)                         |
| `make perf PERF_WINDOW_SECS=3` (command-line var, exported to recipes by make) | reaches the script (gap)                         |
| `MACOSX_DEPLOYMENT_TARGET=14.0`                                                | held by `force = true` (planned CF test + probe) |
| `OCUI_PERF_SELFTEST_BUSY=1`                                                    | no effect: feature not in the bundle (G8)        |

### F4 — [wording] DF1 is not per-site and misses §13.3; AC4 names `make perf` for a path only the script can take

`make bundle` passes no feature, so the busy loop can't reach `make perf`; the plan (rightly) runs
`scripts/app-perf.sh` on the test Agent. Exact replacements in
`docs/03-backlog/tasks/p01-mvp/017-universal-macos-13-bundle-and-idle-budget-check-make-perf.md`:

- :42 old `through Quit (no Tunnel → immediate). Exit 1 on a budget miss, 2 on a setup error.`
  → new `through Quit (no Tunnel → immediate). \`scripts/app-perf.sh\` exits 1 on a budget miss and 2 on a setup error; \`make perf\` exits 2 on either (make's rule: \`Error 1\` / \`Error 2\`).`
- :79-81 old
  ``- `make perf` on the current code prints the report and exits 0 when the budget holds; with an`` /
  `  injected busy loop (a test-only env var compiled only in a \`perf-selftest\` feature) it exits 1`/` (NFR-PERF-001).`→ new
`` -`scripts/app-perf.sh`prints the report and exits 0 when the budget holds (stub`ps`in`make test`; ``
` the release bundle's real numbers come from a human-run \`make perf\`, §3); on an Agent built with`
` the test-only \`perf-selftest\` feature and \`OCUI_PERF_SELFTEST_BUSY=1\` it exits 1 with CPU over`
` budget (NFR-PERF-001).`
- :141-142 old
  ``- [ ] Given `make perf` with the `perf-selftest` busy loop, then exit 1; without it, exit 0 and`` /
  `      the report.`
  → new
  ``- [ ] Given `scripts/app-perf.sh` on the `perf-selftest` Agent with `OCUI_PERF_SELFTEST_BUSY=1`, then``
  `      exit 1 (CPU over budget); given samples within the budget (stub \`ps\`), exit 0 and the report.`
- AC5 (:83-84) unchanged (`make perf` over SSH does exit 2).
- :56 (DF2) old `- Platform code: none in the product; build settings and scripts only.` → new
  ``- Platform code: none in `platform/`; the Agent gains the hidden `--perf-quit-after-secs` flag (the Quit path) and the `perf-selftest` feature (off in the product).``

### F5 — [wording] Known limits 4–8 and the §8 "target not installed" bullet have no exact task-doc text

Same task doc:

- :88-89 old ``- The x86_64 target not installed → `rustup` installs it from `rust-toolchain.toml` on first use;`` /
  `` `make host-tools` covers it. `` → new
  ``- The x86_64 target not installed → `scripts/check-x86.sh` exits 2 naming `make host-tools` (which``
  ``installs both targets listed in `rust-toolchain.toml`).``
- after :97 (`3. The budget numbers …`) add:
  ```
    4. `make perf` with a Tunnel already up through the installed Helper ends with `the agent did
       not quit through Quit` (Quit asks about the Tunnel); measure with no Tunnel up. A second
       Agent already running shows a second menu-bar item during the run.
    5. `make perf` exits 2 on any failure (make's rule); the script's own 1 / 2 show as `Error 1` /
       `Error 2`.
    6. `check-bundle.sh` checks regular files only: a symlinked Mach-O is not followed, and a file
       `lipo` can't read is treated as not Mach-O (`Contents/MacOS/agent` and `helper` are always
       checked).
    7. `make test` checks the script's budget arithmetic and report against a stub `ps`; the release
       Agent's real numbers come from a human-run `make perf`, not from `make test`.
  ```
  (plan Known limit 4 dropped per F1; renumber the plan's list to match.)

### F6 — [wording] DF3 says "each Mach-O" over an open set

- plan DF3 new text, `checks both archs and \`minos 13.0\` of each Mach-O`→ replace with
`` checks, for`Contents/MacOS/agent`, `Contents/MacOS/helper`and every other regular file in the bundle that`lipo`reads, that the archs are exactly`x86_64 arm64`and each slice has one`LC_BUILD_VERSION`with`minos 13.0` ``.
Same closed-list wording for DF7 (`checks its Info.plist, archs and minos` is fine) and DF12's
  header comment.

## Plan-review checklist

| item                      | result                                                                                                     |
| ------------------------- | ---------------------------------------------------------------------------------------------------------- |
| 1 threat model / refusals | pass for G1–G10; G4 unknown value test-defined (`TestOnlySession`); G6 parses `ps` machine output (rule 2) |
| 2 kinds                   | pass with F5 (lipo-unreadable file kind now stated)                                                        |
| 3 locks                   | N/A — no lock; `perf` outside the heavy-run list                                                           |
| 4 AC → test rows          | FAIL: F1 (§8 N/A doesn't hold), F2 (AC4 red path not proven)                                               |
| 5 known limits            | FAIL→wording: F5                                                                                           |
| 6 siblings                | pass; env-var siblings listed in F3                                                                        |
| 7 doc fixes               | FAIL→wording: F4, F6                                                                                       |
| 8 outbound                | N/A — no outbound call or job                                                                              |
| 9 stale text              | pass                                                                                                       |

Self-review item 4 marked pass; F1 and F2 show it isn't.

## Notes (non-blocking)

- defer → task 022 (connect on launch, FR-AUTO-002): once a Profile can connect on launch, `make
perf` with the real `HOME` starts a Tunnel and stops being idle; 022 must make the perf run skip it
  (or add a Known limit). Not reachable on current code.
- accept: plan's probe matrix says the busy loop in `make bundle` is "impossible by construction";
  a caller `RUSTFLAGS='--cfg feature="perf-selftest"'` would compile it in (and still needs the env
  var). Plan-only text; DF4's app.md sentence is accurate.
- accept: DF9 (README section) and DF11/DF12 (comments) are new text the build writes; check them in
  the normal review.

## Commands run

| command                                                                             | exit |
| ----------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                  | 0    |
| `git diff --stat` / `git diff -w --word-diff=porcelain adf2b04 -- …017-log-plan.md` | 0    |
| `git show adf2b04:docs/03-backlog/tasks/p01-mvp/017-log-plan.md`                    | 0    |
| `git grep -n … -- packaging/bundle.sh Makefile scripts/app-test.sh`                 | 0    |
| `git grep -n -i … -- docs/00-requirements docs/03-backlog/roadmap.md crates`        | 0    |
| `git rev-parse adf2b04 HEAD`; `git rev-list --count HEAD..origin/dev` (0)           | 0    |
