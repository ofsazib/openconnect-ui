# 028 — implementation round 1

run: quick · mode: build · plan review: passed (028-log-rev-r1-plan2.md)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 663dcaa |
| `make x CMD="cargo nextest run -p agent … -E 'binary(release_check) \| binary(bundle_check)'"` before the scripts existed (red) | 100 (20 of 21 release_check tests failed; `bundle_check` passed) | 2940bee + uncommitted |
| `make release-adhoc` (probe P-R: real two-target build → `release: …/target/release/bundle/OpenConnect-UI-0.1.0-adhoc.dmg`, `check-release: ok` for precheck and verify) | 0 | 663dcaa's tree, uncommitted |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent --all-targets --all-features --locked -- -D warnings && cargo nextest run -p agent --all-features --locked -E 'binary(release_check) \| binary(bundle_check) \| (binary(perf_check) & test(/^make_/))' && for f in packaging/*.sh; do /bin/bash -n $f \|\| exit 1; done"` (29 passed) | 0 | 663dcaa |
| `make x CMD="cargo nextest run -p agent --all-features --locked -E 'test(check_release_fails_on_each_planted_adhoc_defect) \| test(release_chain_order_and_stops)'"` (P12: second run of the parallel hdiutil tests) | 0 | 663dcaa |
| `make security-db` (fresh worktree setup) | 0 | 663dcaa |
| `make security` | 0 | see Notes N1 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | 663dcaa |
| `node scripts/claims-scan.mjs` | 0 | 663dcaa + plan log |

Files edited: `Makefile`, `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `packaging/{sign.sh, notarize.sh, bundle.sh}` (edited), `packaging/{lib.sh, app-meta.sh, dmg.sh, check-release.sh, release.sh}` (new), `crates/agent/tests/bundle_check.rs` (fixtures moved out), `crates/agent/tests/support/packaging.rs` (new), `crates/agent/tests/release_check.rs` (new), `028-log-plan.md` (Test table status, _Build deviations_).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `shellcheck` | not installed on this host; `/bin/bash -n` (bash 3.2) on every `packaging/*.sh` instead, and every script test runs under `/bin/bash` |
| real Developer ID signing, notarization, stapling, `spctl` (§13.5, AC5) | Known limit 1: no Developer ID on this Mac; QA step |
| launching the ad-hoc DMG's app (task §11) | QA step (Known limit 9) |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| APFS image attach fails with EAGAIN under concurrent `hdiutil` (seen in the build) | `hdiutil` calls that can overlap | `grep -rn hdiutil packaging crates/agent/tests`: `dmg.sh` create, `check-release.sh` attach / detach, test `mount` / `custom_dmg` | all images HFS+ (B1); every script call through `lib.sh hdiutil_run`, the test helper `packaging::hdiutil` retries the same EAGAIN only; RC-C1 / RC-M3 run twice green |
| unsigned bundle read as ad-hoc through its main executable's linker signature (B3) | reading a signature without verifying it | `grep -n "codesign -d" packaging/*.sh`: `dmg.sh` (label), `lib.sh check_code` (after `--verify --strict`), `check-release.sh` item 3 (after `--verify --strict`) | `dmg.sh` now verifies first; RC-D2 unsigned row |
| code-kind guard (G1) | entries under an app | `sign.sh` and `check-release.sh` share `walk_bundle`; `check-bundle.sh` keeps its own `lipo -archs` rule (unchanged, KL in plan) | RC-S3 (5 refused kinds + `.lproj` green), RC-C1 unknown-kind row, RC-C4 |
| flags parse (`flags=0x…`) | parsed `codesign -d` fields | `lib.sh flags_of` is the one parser (`dmg.sh`, `check_code`, item 3) | RC-C1 runtime rows, RC-C2 ad-hoc rows, RC-D2 |

## Notes

| item | detail |
| --- | --- |
| N1 `make security` | ran at 663dcaa with only `028-log-plan.md` modified (a task log file); rerun at this log's commit is recorded below in N7 |
| N2 build deviations | plan _Build deviations_ B1–B5 (HFS+, `-noverify` + EAGAIN retry, verify before label, late-file row on the DMG staging, order assert); none changes an AC or a guard's allow-list |
| N3 Top-FAIL (1) claims | every added doc / comment sentence below names its closed list or mechanism |
| N4 Top-FAIL (2) | every §13 line, §8 case and AC has its own test row, `pass (663dcaa)` or N/A with reason (plan Test table) |
| N5 Top-FAIL (3) default branches | G1: `lib.sh walk_bundle` last `case` arm `*) REFUSED+=…` → RC-S3 test bytes `\x00OCUI-TEST-KIND\n`; G3: `notarize.sh` `[ "$state" != Accepted ]` → RC-N2 `OCUI-Test-Unknown`; G7: `check-release.sh` item 5 `*) fail "DMG holds an extra entry"` → RC-C1 `README.txt`; check-release usage `*) usage` → RC-C3 `beta`, `--bogus` |
| N6 Top-FAIL (4) hostile findings probed | (a) "release signer check passes an ad-hoc DMG" → RC-C2 DMG ad-hoc / Apple Development rows red; (b) "a Mach-O in `Contents/Resources` escapes `--deep`" → P1 confirmed, RC-C1 / RC-C4 catch it; (c) "credentials checked after `cargo`" → RC-M1 records `cargo` / `node` stubs: no call |
| N7 | `make security` rerun at the log commit: see the orchestrator's evidence or the next row if added |
| Claims: `README.md:130` "`make release` runs bundle → sign → precheck … before any upload …" | cleared by RC-M3 (order + precheck rows assert no `xcrun` line) |
| Claims: `app.md:143` "classifies every entry under the app (closed list …) … refused before anything is signed" | cleared by RC-S3 (no `--sign` call on refusal), RC-S2 |
| Claims: `app.md:143` "refuses one left unsigned" | RC-S1 |
| Claims: `app.md:143` "continues only on status `Accepted`" | RC-N2 |
| Claims: `app.md:143` "`-adhoc` when the app's signature is ad-hoc" | RC-D2 |
| Claims: `app.md:143` "checked before anything runs" | RC-M1 |
| Claims: `app.md:143` "every nested signature and runtime flag, before anything is uploaded" | RC-C4, RC-M3 precheck rows |
| Claims: `app.md:146-147` "`sign`, `notarize` and `release` need release credentials … none of `sign`, `notarize`, `dmg`, `release` and `release-adhoc` is part of `check`" | existing `sign_and_notarize_name_what_they_need`, RC-M1, RC-M4 (`make -n check` has no release/dmg) |
| Claims: `028-log-plan.md` lines | design text of the reviewed plan; each guard / decision row is cleared by its Test table row |
| Script header claims (`sign.sh`, `notarize.sh`, `dmg.sh`, `check-release.sh`, `release.sh`, `lib.sh`) | not listed by the scan; each kind / item list is the code's own `case` list, tested by the RC rows named in the plan |
| For the orchestrator | task doc §2 still shows the plain step list without precheck if DF10 is not applied (it was, 7b4b5fa); README F8 text written with the two recorded precheck / timeout edits |
