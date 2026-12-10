verdict: FAIL
mode: plan
pass_sha: 008664a8

# 051 — plan review, round 1 re-check

Scope: F1–F7 and the round-1 notes (G4 wording, C2 skip) against `051-log-plan.md` at 008664a8
(the "what changed" map and the lines it changed) and the task doc at ec4a41ef, plus anything the
changes broke. Docs only, no source/tests/probes. Full gate not run, by policy (plan mode).

## Re-check of round-1 findings

| finding                  | result                                                                                                                                                                                                                                                                                                                                 |
| ------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 G1 doesn't guard AC1  | closed — G1 rules (c) path/`use`/`extern crate` roots from the metadata-derived macOS set, (d) `extern` blocks and `link` attributes; T2 rows with a test-defined crate (`test_os_crate`), passing controls incl. `crate::test_os_crate`, T2b ties the set to metadata; red-before rows named; macro-argument limit in the threat line |
| F2 pf ungated (option 1) | closed — five modules macOS-gated on their `mod` lines, files unchanged; Linux stubs with values in the stub table and G4 rows (no process spawned, temp dirs stay empty); four POSIX modules named with reason, Known limit 11; a missing gate clashes (E0255) in T14                                                                 |
| F3 entry points          | closed — closed table from the three clap definitions plus every `[[bin]]`, default row "clap refuses"; P11; Siblings gain killswitch.rs, self_check.rs, install_openconnect, tunnel/                                                                                                                                                  |
| F4 C1 scoping            | closed — one keychain per call (`kSecMatchSearchList` = that file), existing bundle-id-service tests on throwaway files named, new second-file survival test with exact bytes, fresh v4 profile ids                                                                                                                                    |
| F5 Kiri                  | partly — default `kiri` and `DOCKER_HOST` unset are in; the refusal is a name deny-list and T16 contradicts step 9 (R1, R2 below)                                                                                                                                                                                                      |
| F6 wording               | closed — task doc §1, §2, §8, §13 at ec4a41ef match the round-1 text                                                                                                                                                                                                                                                                   |
| F7 cask source           | closed — T15 adds `scripts/release/`; the template is under `packaging/`                                                                                                                                                                                                                                                               |
| note G4                  | closed — mechanism reworded; `dead_code` is a backstop                                                                                                                                                                                                                                                                                 |
| note C2                  | closed — runs in `make check`, panics without a launchd domain (no silent skip)                                                                                                                                                                                                                                                        |

## Findings (most severe first)

### R1 — T16's stub `docker` on `PATH` contradicts the script's fixed `PATH`; `make test` could call the real Docker

- Step 9: `scripts/linux-check.sh` has "`PATH` fixed". T16 (run in `make test` by `scripts/app-test.sh`)
  puts a stub `docker` "first on `PATH`". Once the script resets `PATH`, it finds the real `docker`
  instead: the orbstack case still exits before any call, but the "no `DOCKER_CONTEXT`" and
  "`DOCKER_CONTEXT=kiri` → proceeds" cases would start a real container build on the developer's or
  reviewer's machine inside `make test` (network, minutes), or fail where Docker is missing.
- Fixed looks like: the plan picks one seam and says it. For example, the script resolves the docker
  binary once, before fixing `PATH`, through a test-only `LINUX_CHECK_DOCKER` (an absolute path to an
  executable, else exit 2), and T16 sets it to the stub; or T16 runs the script with a `--dry-run` flag
  that prints the `docker` argv/env it would run and stops. T16 also asserts the stub was the only
  docker called (a recorded call for every case that proceeds).

| shape                         | plan result                          |
| ----------------------------- | ------------------------------------ |
| `DOCKER_CONTEXT=orbstack`     | stub never called (ok)               |
| no `DOCKER_CONTEXT`           | real docker after `PATH` reset       |
| `DOCKER_CONTEXT=kiri`         | real docker after `PATH` reset       |
| `DOCKER_HOST=tcp://x`         | real docker after `PATH` reset       |
| host with no docker installed | T16 fails, not a check of the script |

### R2 — The OrbStack refusal is a name deny-list (fails open)

- Design/F5: refuse a context "whose name is `orbstack` or starts with `orbstack`"; Known limit 16
  allows "another non-OrbStack context named in `DOCKER_CONTEXT`". `general.md` Guards rule 5: the
  allow-list lists what passes. `DOCKER_CONTEXT=default` reaches `/var/run/docker.sock`, which OrbStack
  takes over when it's installed, so the run still lands on OrbStack. Names are case-sensitive, so
  `OrbStack` gets through the prefix check too.
- Fixed looks like: allow-list. The effective context (`${DOCKER_CONTEXT:-kiri}`) must be exactly
  `kiri`, else stderr `linux-check: Docker context <name> is not allowed; use kiri` and exit 2 before
  any `docker` call. T16 rows: `orbstack`, `OrbStack`, `default`, `desktop-linux`, a context name
  defined in the test (`made-up-ctx`) → exit 2, stub never called; unset/empty/`kiri` → proceed.
  Update Known limit 16 → `make linux-check` runs only on the Docker context \`kiri\`; any other
  context is refused (exit 2).`and D4's parenthesis →`(\`DOCKER_CONTEXT\` must be \`kiri\`, the
  default; any other context is refused with exit 2)`.

| shape                                     | plan result              |
| ----------------------------------------- | ------------------------ |
| `orbstack`                                | refused                  |
| `orbstack-arm`                            | refused                  |
| `OrbStack`                                | passes                   |
| `default` (socket taken over by OrbStack) | passes, runs on OrbStack |
| `desktop-linux` / `colima` / made-up name | passes                   |

### R3 — [wording] D3's new app.md sentence is absolute with no limits beside it

- D3 new text says outside platform files "no path starts with a crate of the crate's macOS dependency
  table, and there is no `extern` block or `link` attribute". G1 doesn't read macro arguments,
  `macro_rules!` bodies, proc-macro output, `build.rs` or `tests/` (G1 threat line, Known limit 5), and
  `general.md` _Claims_ says a limit written elsewhere doesn't count.
- Exact fix: in D3's new text, replace `(\`crates/core/tests/platform_gating.rs\`, G1).`with`(\`crates/core/tests/platform_gating.rs\`, G1; it does not read macro arguments, \`macro_rules!\`
  bodies, proc-macro output, \`build.rs\` or \`tests/\`).`

## Non-blocking notes

- accept: the Linux stubs of the gated Helper modules repeat their types (`Refusal`, `StateRead`,
  `PfError`, `RemovalReport`) for `self_check.rs`/`killswitch.rs`; drift shows only in `make
linux-check` (Known limit 2). Fine for stubs; the normal review checks variant parity.
- accept: G1 rule (c) doesn't see a macOS crate path inside a derive or other attribute argument
  (`#[derive(objc2::…)]`); worth one T2 row if cheap, else a word in Known limit 5.

## Orchestrator question

- D2: apply now. F4's fix (construction per call, the named existing tests, the second-file survival
  test in C1) closes the risk; the D2 text in the plan ("scoped to that file") is fine as written.

## Commands run

| command                                  | exit |
| ---------------------------------------- | ---- |
| git status --short                       | 0    |
| git pull --ff-only                       | 0    |
| git log --oneline -5                     | 0    |
| git diff c2c66a86..HEAD (task doc, plan) | 0    |
