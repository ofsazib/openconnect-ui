# 017 — review, round 1

verdict: FAIL
mode: normal
pass_sha: 7f6eef21879e13e54feae97d610425a5f7fbadf9

run: quick. Full gate not run, by policy; scoped to the diff. Under run level quick the reviewer runs
no tests and no `make` test or check target: test evidence is the implementer's _Commands run_
(3c9a691) and the final-runs row in `017-log-orch.md` (5dade55). Tree reviewed: HEAD 7f6eef2 plus the
uncommitted whitespace-only (Prettier table) changes to `017-log-imp-r1.md` and `017-log-plan.md`.

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests and 4.2

- 4.1 / 4.2: not run (quick). Evidence read: `bundle_check` 5 tests, `perf_check` 17 tests ×2, the CF /
  unit filter 13 tests, fmt + clippy (all-features and no-default-features), `check-x86.sh` on the
  workspace, real `make bundle` and `make perf` (all at 3c9a691); after the merge at 5dade55 `make x`
  22/22 and check-x86 ok (orch log). `make security`: only `gitleaks git .` red, on commit a4466e6
  that is not an ancestor of HEAD; I re-ran `gitleaks git --log-opts=HEAD .` → 508 commits, no leaks.
- Preflight, test-related: run level quick.
- Plan vs build: steps 1–10 followed; D1–D5 as planned; deviations (quit wait `+30 s`, 3 s settle in
  one setup case, `perf_refuses_bad_knobs` named `perf_refuses_bad_settings`, the D1 unit-row text)
  are justified in the impl log. Every Test table row has its test with the asserted shape (read).
  Plan probe-matrix row 1 (`MACOSX_DEPLOYMENT_TARGET=14.0 make bundle`, "Commands run (one manual
  run)") has no row in the impl log; I ran the equivalent probe (P1 below): holds.

## Findings

### F1 — `app-perf.sh` G6 lets a multi-line `ps` output through; the extra lines are dropped

- `scripts/app-perf.sh:68-73`: `read -r -a fields <<<"$line"` reads only the first line of the `ps`
  output, so `"20480 0.1\n99999 99.9"` passes the "exactly two fields" check, and the second line
  (over budget on both RSS and CPU) never reaches the arithmetic: report `perf: PASS`, exit 0.
- Plan G6 (and plan step 7): "two fields, RSS digits, CPU digits with ≤ 2 decimals; anything else →
  exit 2". A shape outside the allow-list gets through, with a pass verdict, so it is a guard
  bypass, not a parse quirk. Low impact (`ps -p <one pid>` prints one line), but the guard's
  default branch is false as written.
- Reproduced: fake `ps` first on `PATH` printing the two lines, `PERF_SETTLE_SECS=1
PERF_WINDOW_SECS=2 bash scripts/app-perf.sh <stub agent>` → exit 0, `RSS peak 20.0 MB`, `perf: PASS`.
- Fixed looks like: refuse when the output has more than one line (e.g. `[[ $line == *$'\n'* ]] &&
die "cannot read ps output '$line'"`, or read the whole output with `read -r -d '' -a` and keep the
  two-field check), plus a row `"20480 0.1\n99999 99.9"` → exit 2 `cannot read ps output` in
  `perf_refuses_unreadable_samples`.
- Class: a parsed check of tool output that looks at a prefix (the first line) instead of the
  whole output. The class sweep's "parsed checks of tool output" row should cover line count.
- Sibling table (G6 and the other output parsers in the diff):

| shape                                                                                    | result                               |
| ---------------------------------------------------------------------------------------- | ------------------------------------ |
| ps `20480 0.1` + `\n99999 99.9` (second line)                                            | **passes, PASS exit 0** (F1)         |
| ps `\n20480 0.1` (blank first line)                                                      | refused, exit 2                      |
| ps `  20480   0.1  ` (real padding)                                                      | accepted (correct)                   |
| ps `-20480 0.1`, `20480 .5`, `20480 5.`, `20480 1e2`, `20480 10000.0`, `1234567890 0.1`  | refused, exit 2 each                 |
| launchctl `Aqua\nAqua` (multi-line, same parser class)                                   | refused, exit 2                      |
| rustup `x86_64-apple-darwin\r`, ` x86_64-apple-darwin`, `(installed)` suffix, `X86_64-…` | refused, exit 2, cargo not run       |
| vtool: Mac Catalyst slice (`platform MACCATALYST`)                                       | refused, `platform is 'MACCATALYST'` |

- needs permanent test (runnable, bash 3.2):

```sh
d=$(mktemp -d); printf '#!/bin/sh\nprintf Aqua\n' > $d/launchctl
printf '#!/bin/sh\nprintf "20480 0.1\\n99999 99.9\\n"\n' > $d/ps
printf '#!/bin/bash\nwhile [ $# -gt 0 ]; do [ "$1" = --perf-quit-after-secs ] && s=$2; shift; done; sleep "$s"\n' > $d/agent
chmod +x $d/*
PATH=$d:/usr/bin:/bin PERF_SETTLE_SECS=1 PERF_WINDOW_SECS=2 bash scripts/app-perf.sh $d/agent; echo "exit $?"
# today: perf: PASS, exit 0; fixed: perf: cannot read ps output '…', exit 2
```

### F2 — [wording] README says check-bundle checks "every Mach-O in the bundle"

- `README.md:108-109`: "`packaging/check-bundle.sh` then checks the archs (`x86_64 arm64`) and
  `minos 13.0` of every Mach-O in the bundle." An open-set claim ("every") the mechanism doesn't hold
  by construction: symlinks are not followed and a file `lipo` can't read is skipped (task §8 Known
  limit 6, which is not where the claim is; `general.md` → _Claims and guards_). The code is right
  (probes P4: all regular-file shapes caught; a symlink to an outside Mach-O is caught only by
  `codesign --verify --strict`).
- Exact replacement, `README.md:108-109`:
  old: "`packaging/check-bundle.sh` then checks the archs (`x86_64 arm64`) and `minos 13.0`\nof every Mach-O in the bundle."
  new: "`packaging/check-bundle.sh` then checks the archs (`x86_64 arm64`) and `minos 13.0`\nof `Contents/MacOS/agent`, `Contents/MacOS/helper` and every other regular file in the bundle that\n`lipo` reads (symlinks are not followed)."
- Class: README restating a guard in wider terms than its header comment and app.md (both already use
  the closed wording). Siblings checked: `packaging/check-bundle.sh:7-14` (closed, ok), `app.md:140`
  (closed, ok), `bundle.sh` header (no claim), `Makefile` bundle help (no claim), task §2 bullet
  ("for both binaries", ok).

## Probes (new; none in the impl log)

| #   | probe                                                                                                                                                                                                                                                                                     | result                                                                                                                                              |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1  | `MACOSX_DEPLOYMENT_TARGET=14.0 cargo build` of a throwaway crate under the worktree, both targets; control: same crate outside the repo                                                                                                                                                   | inside: `minos 13.0` (aarch64, x86_64); outside: `minos 14.0` → `force = true` holds (plan probe row 1)                                             |
| P2  | real bundle (target/release/bundle, built 00:44 from 3c9a691): `lipo -archs`, `vtool -show-build`, `check-bundle.sh` on a copy                                                                                                                                                            | agent, helper `x86_64 arm64`, `platform MACOS`, `minos 13.0`; `check-bundle: ok`                                                                    |
| P3  | `strings` for `OCUI_PERF_SELFTEST_BUSY`: debug agent (all-features) / bundled release agent                                                                                                                                                                                               | 1 / 0 → G8 holds in the shipped artifact                                                                                                            |
| P4  | check-bundle on bundle copies with: Frameworks dylib arm64-only; Frameworks dylib minos 14; helper `x86_64h arm64`; helper Mac Catalyst; hidden `Resources/.x` arm64-only; filename with a newline; `.o` minos 14; helper symlink → outside arm64-only; helper symlink → inside good copy | each refused with the named item, except: symlink outside → only `codesign --verify failed`; symlink inside → ok (target checked as a regular file) |
| P5  | `app-perf.sh` knobs ` 5`, `5 `, `0600`, `+5`, `٥`, `1e1`, `0x5`, `00`; `060`                                                                                                                                                                                                              | all refused exit 2; `060` accepted (= 60)                                                                                                           |
| P6  | session `Aqua\n` / `Aqua\nAqua` / `Aqua\r` / `LoginWindow` / `aqua` / empty; `--session-check x`, `--session-check --session-check`                                                                                                                                                       | accept / refuse ×5; usage exit 2 ×2                                                                                                                 |
| P7  | SIGINT to the script's process group, SIGTERM, SIGHUP to the script, during the settle (stub agent)                                                                                                                                                                                       | exit 2 / 2 / 129; agent gone in all three (plan row "Ctrl-C … probe by hand", not in the impl log)                                                  |
| P8  | two overlapping `app-perf.sh` runs (stub agents, fake ps logging argv)                                                                                                                                                                                                                    | each samples only its own pid (3 calls each, distinct pids); both PASS                                                                              |
| P9  | real debug agent, `PERF_SETTLE_SECS=3 PERF_WINDOW_SECS=3`, temp HOME, `--socket` temp: busy 0 / busy 1                                                                                                                                                                                    | exit 1 `RSS over budget`, CPU 0.00 % / exit 1 `RSS and CPU over budget`, CPU mean 99.60 %; both quit via Quit in 11–12 s (3+3+5)                    |
| P10 | `PERF_WINDOW_SECS=abc make -s perf` (fake launchctl Aqua)                                                                                                                                                                                                                                 | exit 2 `PERF_WINDOW_SECS=abc is not a whole number` from the `--session-check` line (see note N2)                                                   |
| P11 | `make -n perf PERF_WINDOW_SECS=3`; `make help`                                                                                                                                                                                                                                            | measure line starts `env -u PERF_SETTLE_SECS -u PERF_WINDOW_SECS`; help lists `perf`                                                                |
| P12 | check-x86 args `--manifest-path=x`, `--manifest-path ''`, `--target x`, `-- x`; path with a space                                                                                                                                                                                         | usage exit 2 ×4; space path passed as one argv item                                                                                                 |
| P13 | `bash scripts/app-perf.sh agent` with `./agent` executable and another `agent` earlier on `PATH`                                                                                                                                                                                          | the check passes on `./agent`, the PATH one runs (see note N1)                                                                                      |

## Checks

- a / a2 (§6, Test table): AC1–AC6 each met by a named test (read) plus the real-bundle and
  real-`make perf` rows; `fr_refs` NFR-PLAT-001, NFR-PERF-001 each have ACs; no missing row.
- b (§13): 5 lines with tests, Core/UI/OS/IPC `N/A` holds (the quit deadline is UI-loop only).
- c (§3): no signing/notarizing, openconnect, connected-state or CI change.
- d (invariants): Helper command set and VPN credentials untouched. New inputs: `--perf-quit-after-secs`
  (clap range 1..=3600, conflicts; unit test) and `OCUI_PERF_SELFTEST_BUSY` (feature-gated, exact
  `1`; unit test). No log lines, no stored data. Holds.
- e: N/A (no provisioning).
- f: spec terms used (Agent, Helper, Tunnel, Quit); limits 30 MB / ≤ 0.5 % / 30 s + 60 s match §2.
- g: stack checks: no new `unwrap`/`unsafe` outside tests; dev-deps from `[workspace.dependencies]`.
- h: gitleaks on HEAD clean (above); the rest of `make security` green per the orch log.
- i: claims list (77 lines) walked; F2 is the one uncleared open-set claim.

## Notes (non-blocking)

- N1 accept (low): `app-perf.sh` checks `[ -f "$agent" ] && [ -x "$agent" ]` on a bare name relative to
  the cwd but runs `"$agent"` through a `PATH` lookup (P13). `make perf` always passes a path with a
  `/`. Optional fix: `case $agent in */*) ;; *) agent=./$agent ;; esac`.
- N2 accept: the `make perf` recipe clears the knobs only on the measuring line; the first line
  (`--session-check`) still validates an inherited bad knob and fails (P10). It can't shorten the
  measurement, so README:121 holds.
- N3 accept (cosmetic): RSS 30719 KiB prints `RSS peak 30.0 MB` next to `budget: peak < 30 MB` with
  `perf: PASS`.
- N4 accept (flake watch): `perf_idle_debug_agent_cpu_within_budget` was run 5/5 under plain nextest;
  `make test` runs it under `cargo llvm-cov` (instrumented, slower start-up). If it flakes there, the
  plan's Known limit 8 fallback applies.
- N5 accept: the bundle probed in P2 was built from 3c9a691 (before the 5dade55 merge); arch/minos
  depend on build config the merge didn't touch.
- N6 defer (Bug task, per task §8 Known limit 3): real `make perf` RSS peak 66.8 MB > 30 MB budget
  (NFR-PERF-001 miss); not a defect of this task's check.
- N7 defer (orch, already noted): scope `make security`'s gitleaks commit scan to HEAD so parallel
  worktrees don't fail each other.
- N8 accept: README:105 "runs on … Intel" is the spec's support statement; Intel is only compiled and
  linked here (task §8 Known limit 1, QA step §11).

## Commands run

| command                                                                                               | exit            |
| ----------------------------------------------------------------------------------------------------- | --------------- |
| `git fetch origin`; `git status --short`; `git diff origin/dev...HEAD` (stat, code, docs)             | 0               |
| `node scripts/test-evidence.mjs check --app app --task-doc …017-…make-perf.md`                        | 1 (`reuse: no`) |
| `lipo -archs` / `vtool -arch x86_64 -show-build` on the bundled agent, helper; `check-bundle.sh` (P2) | 0               |
| probe scripts P4–P13 under `target/probe-017/` (deleted after)                                        | as in the table |
| `MACOSX_DEPLOYMENT_TARGET=14.0 cargo build` throwaway crate ×2 targets + outside control (P1)         | 0               |
| `bash scripts/app-perf.sh target/debug/agent --socket …` busy 0 / 1 (P9)                              | 1, 1            |
| `make -n perf PERF_WINDOW_SECS=3`; `make help`; `PERF_WINDOW_SECS=abc make -s perf` (P10, P11)        | 0, 0, 2         |
| `node scripts/claims-scan.mjs`                                                                        | 0               |
| `gitleaks git --log-opts=HEAD .`                                                                      | 0               |
