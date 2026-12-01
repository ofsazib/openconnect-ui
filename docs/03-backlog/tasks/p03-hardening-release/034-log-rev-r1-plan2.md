verdict: FAIL
mode: plan
pass_sha: 74d5676

# 034 — plan re-check, round 1 (scope F1–F5)

Re-checked: the plan's `## Plan fix` and every changed line (649494a..74d5676), spec amendment A4
(a24518f), the task doc wording edits (ac9631d), and the open orchestrator Doc fixes D1–D3 and D22.
Not re-reviewed: plan parts the fix didn't touch (G1, G3–G5, G7, the AC 1–9 rows other than §8
re-run and F3). Plan mode, so no code, tests or probes were run. Full gate not run, by policy.

Every finding is `[wording]`. The plan design is sound, and the orchestrator can treat this as
PASS with edits.

## Earlier findings

| finding | result |
| --- | --- |
| F1 spec source | fixed. Interface spec A4 row and line 9 note, tech spec §7 line 44 citing A4. D15 now cites `spec A4`, and its row text and change-log row follow A4 (no fixed 14 / 15). D16 is marked done. D8 marks 14 / 15 as "expected". Register status unchanged: 017's built part (13+ for the Rust binaries) is unchanged, and the release part is 034's own running work, so no `Changed` status or follow-up is due. The tech spec has no amendments table of its own, so citing interface A4 is enough. New wording issue in D8: W3 |
| F2 re-run clobber | fixed, option (a). See the judgment below |
| F3 `.yaml` workflows | fixed. G2 lists the directory with `readdir` + `lstat`; regular `*.yml` / `*.yaml` files are parsed, everything else is refused with `not a known workflow file`. Test rows: `evil.yaml`, test-defined `ocui-test.yml.bak`, `sub/`, symlink. The allow-list now covers every entry kind |
| F4 task doc sites | applied in ac9631d (lines 41, 100, 197, §13 AC 6), recorded as D18–D21 |
| F5 kill switch on upgrade | applied to the plan's Known limit 4. It reaches the task doc through D2 |
| note G6 | applied to G6's "doesn't" column |

## F2: clobbering a partial release

The reason holds. The plan says a release with 0–2 of the 3 assets can't have a cask pointing at it,
because `tap` runs only after `publish`'s verify passes on all 3. The workflow can make a release
partial in only two ways: an earlier `publish` that stopped mid-upload, or `gh` failing. In both
cases `verify` failed, so `install-test` and `tap` were skipped and no cask carries those hashes.
Clobbering is then safe, and it's simpler than "upload only the missing ones": that would mix
assets from two different builds under one `SHA256SUMS`, which `assets.mjs sums` computes only from
the current run's zips.

The one shape outside that reason: a developer deletes one asset by hand from a release a live cask
already points at. A re-run then replaces the remaining zip too, and its new hash breaks the other
architecture until `tap` runs. The cask is already broken for the deleted architecture, and the
plan's _Siblings_ row "GitHub release assets made by hand" covers manual edits, so I accept this
and it is not a finding.

## Findings (all wording)

### W1 — [wording] Task doc §13 AC 8 line still says "CI mode", after D1 made the check fail in every mode

- `034-…md` §13: old "- [ ] AC 8: a fixture binary with a higher `minos` makes `check-release` fail in CI mode." → new "- [ ] AC 8: a fixture binary with a higher `minos` makes `check-release` fail (in every mode, so in CI too)."
- Add it as a Doc fixes row (D24, _orchestrator_) beside D1. AC 8 itself ("In CI, … fails the
  build") stays true.

Sibling sites of D1's ruling: §2 (D1) and §13 AC 8 (missed here). `app.md` (D5), `check-release.sh` /
`lib.sh` headers (D12) and the Makefile help (D13) are already covered.

### W2 — [wording] D2 doesn't say how the plan's 12 Known limits are numbered in the task doc

- The task doc's §8 already has 3 Known limits (quarantine, ad-hoc, launch at login). D2 says "add
  Known limits 1–12 above (4–12 as new items)", which would collide with the 3 existing items or
  drop 3 of the plan's 12.
- Plan D2: old "add Known limits 1–12 above (4–12 as new items)" → new "append the plan's _Known limits_ 1–12 verbatim as §8 Known limits 4–15 (plan n → doc n+3), and inside them change `(P1)` / `(P3)` to `(task 034 plan P1)` / `(task 034 plan P3)` and drop `(F2)`".

### W3 — [wording] D8's README text points at "Known limit 3", which a README reader can't resolve

- Plan D8 new text: old "(expected macOS 14 on Apple Silicon and 15 on Intel; set by the first release build, Known limit 3; spec A4)" → new "(expected macOS 14 on Apple Silicon and 15 on Intel; the first release build sets the actual values; spec A4)".

### W4 — [wording] Task doc §4c says the next launch "updates" the Helper, but `brew upgrade` removed it (plan P3)

- `034-…md` §4c: old "- OS states: `brew upgrade` while the app runs → the cask's `quit` stanza stops it; the next launch updates the Helper (029)." → new "- OS states: `brew upgrade` while the app runs → the cask's `quit` stanza stops it and the uninstall script removes the Helper (with the kill switch's pf rules); the next launch installs the Helper again through the administrator prompt (029; Known limit 7)."
- Add it as a Doc fixes row (D25, _orchestrator_). Known limit 7 is the plan's 4 under W2's
  numbering.

## Orchestrator Doc fixes D1–D3, D22 (text judged)

| row | result |
| --- | --- |
| D1 | the old text matches §2 verbatim; the new text is accurate. W1 adds its missed sibling site |
| D2 | needs W2's numbering |
| D3 | fine |
| D22 | fine; it matches step 5b and the §8 re-run test row (absent / partial / complete) |

## Notes (non-blocking)

- accept: a hand-deleted asset under a live cask (see the F2 judgment). It's covered by the
  _Siblings_ "made by hand" row, and `docs/release.md` D23 tells the developer to delete the whole
  release before rebuilding.

## Commands run

| command | exit |
| --- | --- |
| `git pull --ff-only origin task/034-…` | 0 |
| `git log --oneline -6` | 0 |
| `git diff 649494a 74d5676 -- docs/00-requirements docs/01-technical-specs <task doc>` | 0 |
| `git diff --word-diff=plain 649494a 74d5676 -- 034-log-plan.md` | 0 |
| `grep -n "Amend\|^## " <tech spec>` | 0 |
