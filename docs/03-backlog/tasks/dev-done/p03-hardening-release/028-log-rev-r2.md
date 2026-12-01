# 028 — review round 2 (scoped)

verdict: PASS (scoped)
mode: scoped
pass_sha: 88a9e2a

Scope: r1 F1 (`check_release_release_mode` inside nextest's 120 s budget), r1 N1 (RC-M3 split into
four `release_chain_*` tests), and confirmation of the F2/F3 wording. Diff read: `git diff 282da3b
88a9e2a`, i.e. the code change in a475c3f plus the logs. Full gate not run, by policy. Run level
quick: no preflight, baseline or test-related.

## 4.0 reuse (app)

Not rerun: the round-1 check said `reuse: no` (no `.test-evidence.json`), and a475c3f wrote no
evidence report. The tests were run below.

## Results

- 5 fixed tests alone (`check_release_release_mode`, `release_chain_*`), load ~23–30 on 12 cores: 5/5 PASS; slowest RC-C2 18.0 s.
- fmt check 0; clippy `--all-targets -D warnings` 0; `binary(release_check) | binary(bundle_check)` (load ~25–55): 29/29 PASS. Slowest: RC-C2 50.7 s, `release_chain_runs_in_order` 47.6 s, `dmg_label_follows_the_signature` 38.1 s. All are under half the 120 s budget.

## Findings

None.

- F1 fixed. RC-C2 now does 3 `check-release` runs through `parallel()` (green, run A, run B), each on its own DMG copy with its own stubs.
- No coverage lost in the 11 → 3 merge. The test asserts presence or absence of all 9 release-only messages in every run, so each message appears only in the run that plants its defect and in neither of the others. Reading the stubs (`support/packaging.rs` CODESIGN/XCRUN/SPCTL), each plant is keyed by a distinct env var on a distinct basename, and no plant produces another row's message:

| old row (r1)                           | now                               | the only plant that can produce the message                                                            |
| -------------------------------------- | --------------------------------- | ------------------------------------------------------------------------------------------------------ |
| app not stapled                        | run A                             | `OCUI_UNSTAPLED=OpenConnect UI.app` (stapler stub, by basename)                                        |
| DMG not stapled                        | run B                             | `OCUI_UNSTAPLED=<adhoc dmg name>`                                                                      |
| spctl rejects app                      | run B                             | `OCUI_SPCTL_REJECT=OpenConnect UI.app`                                                                 |
| spctl rejects DMG                      | run A                             | `OCUI_SPCTL_REJECT=<dmg name>`                                                                         |
| helper ad-hoc                          | run A                             | `OCUI_STUB_ADHOC=helper` (only `helper`'s `-d` output left ad-hoc; the `elif` gives no second message) |
| no timestamp (was helper)              | run A, `Contents/Helpers/tool`    | `OCUI_STUB_NO_TIMESTAMP=tool`; message is prefixed with the file                                       |
| no Developer ID authority (was helper) | run A, `Contents/Helpers/wrap.sh` | `OCUI_STUB_NO_AUTHORITY=wrap.sh`; prefixed with the file                                               |
| DMG ad-hoc                             | run B                             | `OCUI_STUB_ADHOC=<adhoc dmg name>`                                                                     |
| DMG Apple Development                  | run A                             | `OCUI_STUB_AUTHORITY` (applies to `*.dmg` only; run A's DMG is plain-named)                            |
| DMG named -adhoc                       | run B                             | file name of the copy                                                                                  |

Both `developer_id_signed` branches (no timestamp; no authority) still have a red row each.

- N1 fixed. RC-M3 is now four tests sharing `stop_cases`. All 7 stop rows and the order and argv-secret asserts are kept. They run on `minimal_fixture` (agent + Helper + data); per-file nested signing stays covered by RC-S2 and RC-R1.
- F2 confirmed: `README.md:135` now names the `history` fallback.
- F3 confirmed: `packaging/check-release.sh:2` now says "Every item that applies runs (items 5–10 … skipped when it does not mount)".

## Class sibling table (long sequential hdiutil/codesign tests; this run)

| shape                                                                                 | result                                 |
| ------------------------------------------------------------------------------------- | -------------------------------------- |
| RC-C2 `check_release_release_mode` (3 runs, parallel)                                 | PASS 50.7 s in the suite, 18.0 s alone |
| RC-M3 `release_chain_runs_in_order`                                                   | PASS 47.6 s                            |
| RC-M3 `release_chain_stops_at_a_rejected_notarization`                                | PASS 36.9 s                            |
| RC-M3 `release_chain_stops_at_the_precheck_before_any_upload` / `_when_signing_fails` | PASS 2.6 s / 2.3 s                     |
| RC-C1 `check_release_fails_on_each_planted_adhoc_defect`                              | PASS 26.5 s                            |
| RC-D2 `dmg_label_follows_the_signature`                                               | PASS 38.1 s                            |
| RC-R1 `release_adhoc_makes_a_labelled_dmg…`                                           | PASS 35.8 s                            |

## Notes

- accept: at host loads of 300 and above (round 1, and the impl log's 485–874), the hdiutil/codesign tests can still pass 120 s. Per AGENT-RULES _Known flakes_ that is load-sensitivity, not a finding. A nextest test-group or a per-binary slow-timeout would be an orchestrator decision (impl-r2 note); not needed at normal load.

## Not reviewed (scoped)

Everything outside F1/N1/F2/F3: guards, scripts, docs and AC checks beyond the changed lines (reviewed in r1 at 282da3b; `packaging/` changed only in its header comment).

## Commands run

| command                                                                                                                                                                                        | exit                    |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------- |
| `git pull --ff-only`                                                                                                                                                                           | 0 (up to date, 88a9e2a) |
| `make x CMD="cargo nextest run … -E 'binary(release_check) & (test(=check_release_release_mode) \| test(/^release_chain_/))'"`                                                                 | 0                       |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent --all-targets --all-features --locked -- -D warnings && cargo nextest run … -E 'binary(release_check) \| binary(bundle_check)'"` | 0                       |
