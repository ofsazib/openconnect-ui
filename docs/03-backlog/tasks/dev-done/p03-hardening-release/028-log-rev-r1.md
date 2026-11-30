# 028 — review round 1

verdict: FAIL
mode: normal
pass_sha: 282da3b7511cb34eced5caeb0c6c46ac93eec756

Full gate not run, by policy; scoped to the diff via the new tests. Run level quick: no preflight,
no baseline, no test-related (spawn prompt).

## 4.0 reuse (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests (4.1)

- `cargo fmt --all --check`: 0. `cargo clippy -p agent --all-targets --all-features --locked -D warnings`: 0. `/bin/bash -n packaging/*.sh`: 0 (shellcheck not installed).
- `cargo nextest run -p agent -E 'binary(release_check) | binary(bundle_check)'` (host load ~300 on 12 cores): 26 run, 24 passed, 2 TIMEOUT at 120 s: `check_release_release_mode`, `release_chain_order_and_stops`.
- 4.3 rerun of the two alone (one nextest call, only those two): `release_chain_order_and_stops` PASS 116.1 s; `check_release_release_mode` TIMEOUT 120.2 s again.
- `make security` on 282da3b: 0 (all scanners passed).
- 4.2 test-related: not run (run level quick).

## Findings

### F1 — `check_release_release_mode` (RC-C2, AC4 release mode) does not pass under the project's runner

- `crates/agent/tests/release_check.rs:889-1001`. Times out at nextest's `slow-timeout` budget (`.config/nextest.toml`: 30 s × 4 = 120 s) in three runs: the post-merge final runs, this review's suite run and its alone rerun. It passed only under `cargo test` (no budget), taking 364 s.
- Test design, not only host load. The test builds a release fixture (sign.sh, dmg.sh, hdiutil create), then runs 11 full `check-release.sh release <dmg>` runs one after another: the green run plus 10 red rows. Each run mounts the DMG, runs check-bundle and does the per-file codesign verify/-d walk through the bash codesign stub. Its siblings fan out their rows with `support/packaging.rs parallel()`: RC-C1 (14 rows) took 75.9 s and RC-C4 took 50.3 s in the same run. RC-C2 is the only DMG-mounting table that runs its rows in sequence. Its cost grows with the row count, so it is the slowest test in the binary and the one that breaks first under load.
- Per AGENT-RULES (rerun alone once; fails alone → FAIL), this is a failure, not a flake. It is also the only test evidence for AC4's release branch (item 3 release, items 9–12).
- Fixed looks like: run the 10 red rows through `parallel()` (the stubs read their per-row env, so the rows are independent; give each row its own `Stubs`/calls file if they share one), or split RC-C2 into a few tests, so that it passes well inside 120 s on this host. Record the measured time in the impl log.
- Class: long sequential tables in hdiutil/codesign tests.

| shape                                                        | result                                                        |
| ------------------------------------------------------------ | ------------------------------------------------------------- |
| RC-C2 sequential, 11 DMG checks                              | TIMEOUT 120 s (×3)                                            |
| RC-C1 parallel, 14 rows                                      | PASS 75.9 s                                                   |
| RC-C4 parallel, app form                                     | PASS 50.3 s                                                   |
| RC-M3 `release_chain_order_and_stops` (parallel, heavy rows) | TIMEOUT in the suite, PASS 116 s alone: at the edge (note N1) |
| RC-R1 real chain                                             | PASS 96 s                                                     |

### F2 — [wording] README notarization failure hint omits the `history` fallback

- `README.md:135`. Old: "a rejected or timed-out one prints the `xcrun notarytool log <id> --keychain-profile <p>` command." New: "a rejected or timed-out one prints the `xcrun notarytool log <id> --keychain-profile <p>` command (or `xcrun notarytool history --keychain-profile <p>` when the answer has no UUID-shaped id)."
- Probe: notarize.sh with stub output `[{...Accepted}]`, a progress line before the JSON, or a non-UUID id → prints `history`, not `log` (KL10).
- Siblings checked: `app.md:143` and the `notarize.sh` header already say this correctly.

### F3 — [wording] check-release header claims "Every item runs"

- `packaging/check-release.sh:2`. Old: "Every item runs; each failure is" → New: "Every item that applies runs (items 5–10 need the mounted DMG and are skipped when it does not mount); each failure is".
- The code skips items 5–10 when the mount fails (plan item 4: "items 5–10 skipped"). The script header is a claim the impl log leaves uncleared ("not listed by the scan").

## Probes (new; all passed except where noted)

| probe                                                                                                                                                  | result                                                                          |
| ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------- |
| `make -s release` with cmdline vars (not env): `SIGN_IDENTITY=- NOTARY_PROFILE=p`; only SIGN; both empty; `SIGN_IDENTITY=" "`; recording stubs on PATH | each: `[release] Error 1`, correct names, no stub call                          |
| `make release` with both set on cmdline (stubs)                                                                                                        | passes the gate; stops at `release: step bundle failed`; no codesign/xcrun call |
| sign.sh --adhoc: Mach-O in `en.lproj`                                                                                                                  | signed, `(adhoc,runtime)`                                                       |
| sign.sh: `Contents/.git` dir                                                                                                                           | refused, nested bundle/unknown dir                                              |
| sign.sh: symlink `X.framework -> real` (in-bundle dir)                                                                                                 | exit 0 (link left to the seal; G1 link row)                                     |
| sign.sh: Mach-O named with a newline                                                                                                                   | signed `(adhoc,runtime)`                                                        |
| sign.sh: 0755 empty file; 0700 `x.py` with no `#!`                                                                                                     | refused, unknown kind                                                           |
| sign.sh: 0644 static archive `.a`                                                                                                                      | read by lipo → signed generic with runtime (G1 rule)                            |
| sign.sh: `CFBundleExecutable=../x`                                                                                                                     | refused                                                                         |
| sign.sh: symlink to `/usr/bin/true`                                                                                                                    | exit 1 (final strict verify)                                                    |
| sign.sh: app path with a trailing `/`                                                                                                                  | exit 0                                                                          |
| sign.sh: two paths / check-release `--app` with no args, `--dmg`, 6 args, empty app, `ADHOC` / release.sh `adhoc` with no app                          | exit 2 each                                                                     |
| notarize.sh status `accepted`, `Accepted ` (space), array, object, JSON array, progress line + JSON                                                    | exit 1, no staple                                                               |
| notarize.sh id `$(touch /tmp/pwn)…`, status `Invalid$(id)`                                                                                             | not echoed or run; /tmp/pwn absent                                              |
| notarize.sh profile `p q`                                                                                                                              | printed `%q`-quoted                                                             |
| dmg.sh version `1 0`, `1.0/x`, `é1`, `$(id)`, `1.0*`, `~`                                                                                              | refused before hdiutil                                                          |
| check-release DMG with `.DS_Store` and an extra link `Apps2` at its top level                                                                          | both named as extra entries; mount detached                                     |

## Notes (non-blocking)

- N1 accept → watch: `release_chain_order_and_stops` timed out in the suite and passed alone at 116 s. Per the rules that is a flake, but it is 4 s under the budget. The F1 fix should leave it margin too (fewer serial `release.sh` rows per thread, or split).
- N2 accept: the impl log says 29 tests; this run selected 26 (the impl's filter added `perf_check make_*`). No gap.
- N3 accept: AC5 / §13.5 is QA-only (KL1); release branches are covered through the D10 stubs (RC-C2, pending F1).
- N4 accept: `make release-adhoc` on the real workspace (P-R) was not repeated (a two-target release build at load ~300); RC-R1 covers the chain on a fixture.

## Commands run

| command                                                                                                                                     | exit                       |
| ------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------- |
| `git fetch origin`                                                                                                                          | 0                          |
| `node scripts/test-evidence.mjs check --app app --task-doc …028-….md`                                                                       | 1 (reuse: no)              |
| `make tools-up`                                                                                                                             | 0                          |
| `make x CMD="cargo fmt --all --check"`                                                                                                      | 0                          |
| `make x CMD="cargo nextest run -p agent --all-features --locked --no-fail-fast -E 'binary(release_check) \| binary(bundle_check)'"`         | 100 (2 timeouts)           |
| `make x CMD="cargo nextest run … -E 'binary(release_check) & (test(=check_release_release_mode) \| test(=release_chain_order_and_stops))'"` | 100 (release_mode timeout) |
| `make x CMD="cargo clippy -p agent --all-targets --all-features --locked -- -D warnings"`                                                   | 0                          |
| `/bin/bash -n packaging/*.sh`                                                                                                               | 0                          |
| `make security`                                                                                                                             | 0                          |
| `node scripts/claims-scan.mjs`                                                                                                              | 0                          |
| probes above (temp dir under /tmp, deleted)                                                                                                 | —                          |
