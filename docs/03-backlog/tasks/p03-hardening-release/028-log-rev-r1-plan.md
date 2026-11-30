# 028 — review round 1 (plan)

verdict: FAIL
mode: plan
pass_sha: 2940bee

Reviewed: task doc, `028-log-plan.md` (2940bee), NFR-PKG-001 row, interface spec §Non-functional
(Packaging), tech spec line 34, `app.md` _Packaging and release_, `general.md` _Claims and guards_.
No source, tests, make targets or probes (plan mode). One tool fact checked against its own help
text: `xcrun notarytool submit --help` (finding 2).

## Checklist

| item                              | result                                                                                                                                                                                                          |
| --------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | pass: G1–G7 each have mechanism, invariant, threat line, allow-list, refusing default branch with exit; G1 unknown-kind test uses bytes defined in the test; no source regex. §8b N/A (not security_sensitive). |
| 2 Kinds                           | pass, with wording fix F9 (KL3 example)                                                                                                                                                                         |
| 3 Locks                           | N/A — no lock; concurrent runs in one checkout are KL5                                                                                                                                                          |
| 4 AC → test rows                  | FAIL — F3 (check-release item 3 release branch and item 9 Authority branch have no red row). Self-review item 4 said pass.                                                                                      |
| 5 Known limits                    | FAIL — F2 (KL2 states a false fact); F6 (§8 text missing)                                                                                                                                                       |
| 6 Siblings                        | pass                                                                                                                                                                                                            |
| 7 Doc fixes exact                 | FAIL (wording) — F5, F6, F7, F8                                                                                                                                                                                 |
| 8 Outbound order / deadlines      | FAIL — F1 (local checks run after both uploads), F2 (no deadline on `--wait`). Self-review item 8 said pass.                                                                                                    |
| 9 Stale text                      | FAIL (wording) — F4 (RC-S4 open decision)                                                                                                                                                                       |

DF1: agree (make exits 2, the script 1); one more site needs it (F5). DF2: agree; exact text in F6.

## Findings (most severe first)

### F1 — Local release checks run only after both uploads to Apple (plan _Outbound order_, `release.sh` row)

The `release` chain is sign → notarize-app → dmg → sign-dmg → notarize-dmg → verify. The checks
that need no network (`check-bundle.sh`: Info.plist id/version, archs, `minos 13.0`; `CFBundleVersion`
= build; per-file runtime flag of check-release item 9) run only in `verify`, after the app and the
DMG have been uploaded and stapled. A wrong `minos` or build number is submitted twice before it is
caught. _Outbound order_ claims "every local check before the first submit"; that holds only for
credentials, meta and signing. Self-review item 8 marked pass.
Fixed: a `precheck` step after `sign` and before `notarize-app` (both modes) that runs
`check-bundle.sh <app> <id> <version>`, the `CFBundleVersion` check and the item-9 walk on the
signed app (e.g. a `check-release.sh app <adhoc|release> <app> <id> <version> <build>` mode, or a
`lib.sh` function both call); RC-M3 rows: wrong `minos` / `CFBundleVersion 2` / helper without
runtime → `release: step precheck failed`, `calls` has no `xcrun`. Class: outbound order.

| shape                          | result                                                 |
| ------------------------------ | ------------------------------------------------------ |
| wrong minos on agent           | uploaded ×2, caught in verify                          |
| CFBundleVersion ≠ BUILD_NUMBER | uploaded ×2, caught in verify                          |
| short version ≠ cargo version  | uploaded ×2, caught in verify                          |
| nested file without runtime    | Apple rejects (notarization), not caught locally first |
| unsigned nested file           | caught by `sign` (before upload) — ok                  |

### F2 — KL2 is false: `notarytool submit` has `--timeout`; the wait has no deadline (plan KL2, D8, G3)

`xcrun notarytool submit --help` on this Mac: `--timeout <duration>  Optional time limit for 'wait'
… e.g. '3600', '60m', '1h'`. KL2 says "There is no `--timeout`: a hung Apple service is stopped with
Ctrl-C". Item 8 requires every wait to have one deadline. Fixed: `submit … --wait --timeout <fixed,
e.g. 2h> --output-format json`; a timeout leaves `status` ≠ `Accepted` (G3 refuses, prints the
`log`/`history` command); RC-N2 asserts the submit argv contains `--timeout`; KL2 reworded (F6
text). Class: job deadline. Self-review items 5 and 8 marked pass.

| shape                    | result                                   |
| ------------------------ | ---------------------------------------- |
| Apple queue hangs (app)  | blocks forever                           |
| Apple queue hangs (DMG)  | blocks forever                           |
| network drop during poll | notarytool's own error → G3 refuses — ok |
| `make notarize` alone    | blocks forever                           |
| CI (034) run             | blocks to the job limit                  |

### F3 — check-release release-only branches without a red row (Test table RC-C2)

Item 3 release ("DMG: `cd_flags` has no `0x2`, `codesign -d` shows `Authority=Developer ID
Application: `") has no red row; item 9's release condition has two parts (Authority, Timestamp)
and only "no `Timestamp=`" is tested. An item 3 that always passes would go green. Self-review
item 4 marked pass. Fixed: RC-C2 red rows — stub leaves the DMG ad-hoc in `-d` output → its item-3
message; stub drops `Authority=Developer ID Application:` on `Contents/MacOS/helper` but keeps
`Timestamp=` → `not signed with a Developer ID and a timestamp`; DMG `Authority=Apple Development:`
(not Developer ID) → item-3 message. Class: guard branch without a red test.

| shape                                             | result         |
| ------------------------------------------------- | -------------- |
| DMG ad-hoc in release                             | no row         |
| DMG signed by another authority                   | no row         |
| nested file: Authority missing, Timestamp present | no row         |
| nested file: Timestamp missing                    | RC-C2 row — ok |
| nested file ad-hoc                                | RC-C2 row — ok |

### F4 — [wording] RC-S4 leaves a design decision open (plan Test table, RC-S4 status cell)

old: "planned (P2 probe confirms codesign refuses the outside link; if it does not, the row becomes a G1 refusal of links leaving the app and the plan's Known limits change)"
new: "planned (P2 probe confirms codesign refuses the outside link; if it does not, the implementer stops at step 4 and records a plan deviation for re-review before changing G1)"

### F5 — [wording] DF1 misses the §13 site (task doc line 127); DF1 agreed

Task doc `028-signed-and-notarized-release-dmg-make-release.md:76-77`, AC3:
old: "`make release` without `SIGN_IDENTITY` or `NOTARY_PROFILE` exits 1 before any `codesign` or `xcrun` call, naming what's missing (NFR-PKG-001)."
new: "`make release` without `SIGN_IDENTITY` or `NOTARY_PROFILE` (or with `SIGN_IDENTITY=-`) stops with `Error 1` (`release.sh` exits 1; make itself exits 2) before any `codesign`, `xcrun` or `cargo` call, naming what's missing (NFR-PKG-001)."
`…:127`:
old: "- [ ] Missing credentials → exit 1 before any `codesign`/`xcrun` (stub tools record calls)."
new: "- [ ] Missing credentials (or `SIGN_IDENTITY=-`) → `release.sh` exit 1, `make release` exit 2 with `[release] Error 1`, before any `codesign`/`xcrun`/`cargo` (stub tools record calls)."

### F6 — [wording] DF2 has no exact text

Task doc `…:88-89`, after Known limit 1, add:

```
  2. The `notarytool submit --output-format json` shape (`id`, `status`, value `Accepted`) and its
     exit codes come from Apple's help text, unverified until the first real submission; any other
     shape stops the chain. `submit --wait` uses a fixed `--timeout`; on timeout the chain stops and
     the submission keeps running at Apple (`xcrun notarytool history`).
  3. Code that is neither a Mach-O (`lipo -archs` reads it) nor a `#!` script and has no execute
     bit (e.g. a `0644` `.py` module) is data: sealed by the app's signature, not signed alone.
  4. Nested bundles (a directory with a `.` in its name other than `*.lproj`) and executables of
     unknown kind are refused by `sign.sh` and `check-release.sh`, not signed; a task that needs
     one extends the walk.
  5. Two `make release` / `make release-adhoc` runs at once in one checkout share
     `target/release/bundle/` and its `dmg-staging`: not supported.
  6. A `check-release.sh` killed with SIGKILL leaves its read-only mount (`hdiutil detach <mnt>`).
  7. `packaging/bundle-id.sh` keeps its own cargo-metadata read (it runs before `sudo` for
     `helper-install`); `bundle.sh` and `release.sh` use `packaging/app-meta.sh`.
  8. `check-release.sh` reuses `check-bundle.sh`'s universal rule (`x86_64 arm64`, `minos 13.0`):
     single-arch files (031's dylibs, 034's per-architecture DMGs) fail it until those tasks change
     the rule.
  9. The ad-hoc DMG's app opens with a Gatekeeper prompt (right-click → Open).
  10. A notarization id that is not UUID-shaped is not printed; the human gets
      `xcrun notarytool history --keychain-profile <p>` instead of the `log` command.
```

(Plan _Known limits_ 2–3 get the same text as items 2–3 above, per F2 and F9.)

### F7 — [wording] DF3 new text not exact (`app.md:36`)

old: " packaging/ bundle.sh, check-bundle.sh, sign.sh, notarize.sh, entitlements, icon-1024.png"
new: " packaging/ bundle.sh, bundle-id.sh, app-meta.sh, check-bundle.sh, sign.sh, notarize.sh, dmg.sh, release.sh, check-release.sh, lib.sh, helper-install.sh, vpnc-wrapper.sh, entitlements, icon-1024.png"

### F8 — [wording] DF5 is a description, not old → new text (`README.md:118-129`)

old: the section from "## Bundle, sign, notarize" through "Makefile or the environment."
new:

````
## Bundle, sign, notarize, release

```sh
make bundle      # target/release/bundle/OpenConnect UI.app: universal (arm64 + x86_64), macOS 13+, ad-hoc signed; checks its Info.plist, archs and minos
open "target/release/bundle/OpenConnect UI.app"
make sign SIGN_IDENTITY="Developer ID Application: <name> (<team id>)"   # human or release job
make notarize NOTARY_PROFILE=<keychain profile>                          # human or release job
make dmg            # OpenConnect-UI-<version>.dmg next to the app (-adhoc when the app is ad-hoc signed)
make release-adhoc  # bundle, ad-hoc sign, DMG, check: no credentials, for local testing
make release SIGN_IDENTITY="Developer ID Application: <name> (<team id>)" NOTARY_PROFILE=<keychain profile>   # human only
```

`make release` runs bundle → sign → notarize the app (staple) → DMG → sign the DMG → notarize the
DMG (staple) → `packaging/check-release.sh`, and stops at the first failing step, naming it. It
checks both credentials before anything runs. `SIGN_IDENTITY` is the name of a Developer ID
Application identity in your login keychain (`-`, the ad-hoc identity, is refused: use
`make release-adhoc`); `NOTARY_PROFILE` is a notarytool keychain profile, made once with
`xcrun notarytool store-credentials`. No password goes in the Makefile or the environment. A
rejected notarization prints the `xcrun notarytool log <id> --keychain-profile <p>` command.
`sign` and `notarize` print what they need and stop when `SIGN_IDENTITY` / `NOTARY_PROFILE` is not
set.

Real signing, notarization and the Gatekeeper check need a Developer ID certificate, which the
development Mac does not have yet: they are QA steps. The ad-hoc DMG's app opens the first time
with right-click → Open.
````

### F9 — [wording] KL3 example contradicts G1 (plan _Known limits_ 3)

G1 classes any file `lipo -archs` reads as `macho`; `lipo` reads static archives, so "a static
archive" is not data under G1. old: "(e.g. a `0644` `.py` module, a static archive)" → new: "(e.g.
a `0644` `.py` module)".

## Notes (non-blocking)

- accept: DF8 (script header comments) has no old → new text; the headers are new code written with
  the rewrite and are checked at code review.
- accept: §13.5 / AC5 real-signature checks N/A under KL1; release branches are covered by D10 stubs.
- note: the app zip `notarize.sh` writes next to the app is not said to be removed after submit;
  say so in the `notarize.sh` row or leave it as a build artifact.

## Commands run

| command                                           | exit |
| ------------------------------------------------- | ---- |
| `git fetch origin`                                | 0    |
| `git log --oneline -1 2940bee`                    | 0    |
| `git diff --stat origin/dev...HEAD`               | 0    |
| `git ls-tree --name-only origin/dev packaging/`   | 0    |
| `xcrun notarytool submit --help` (help text only) | 0    |
