---
task: 028
title: [Desktop] Signed and notarized release DMG (make release)
type: Task
priority: P3
status: In Progress
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [017]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Non-functional (Packaging); tech §5 Infra; app.md _Packaging and release_
adr_refs: []
fr_refs: [NFR-PKG-001]
security_sensitive: false # signing uses the human's keychain identity and notary profile; no secret is read by the scripts or stored in the repo
data_loss: false
estimate: 3
created: 2026-11-25
---

# 028 — [Desktop] Signed and notarized release DMG (make release)

## 1. Objective

Turn the universal bundle (017) into a release a user can download and open without Gatekeeper
warnings: every piece of code signed with the Developer ID and hardened runtime, notarized,
stapled, and packed in a signed, notarized DMG — with one command, run by a human.

## 2. Scope

- `make dmg`: a DMG (`hdiutil create -format UDZO`) holding `OpenConnect UI.app` and an
  `Applications` symlink, named `OpenConnect-UI-<version>.dmg`.
- `make release` (human-run; needs `SIGN_IDENTITY` and `NOTARY_PROFILE`, as `sign`/`notarize`):
  `bundle` → `sign` → `notarize` (app) → `dmg` → sign the DMG → notarize the DMG → staple both →
  verify. Each step's failure stops the chain with the step named.
- `sign.sh` extended: signs every Mach-O and script inside the bundle inside-out (the Helper, the
  wrapper and pinned files that later tasks embed — 025, 031 — found by walking `Contents/`), each
  with `--options runtime --timestamp`; refuses an unsigned leftover.
- `packaging/check-release.sh`: `codesign --verify --strict --deep`, `spctl --assess --type
execute` (app), `spctl --assess --type open --context context:primary-signature` (DMG),
  `stapler validate` (both), the Info.plist version/build, and the 017 architecture/`minos`
  checks.
- `make release-adhoc`: the same chain with ad-hoc signatures and no notarization, for agents and
  local testing; its DMG is labelled `-adhoc`.
- README: the release steps, what credentials each needs, and that real-signature QA needs a
  Developer ID (Known limit 1).

## 3. Out of Scope

- CI builds (034); auto-update (035); installing the Helper from the app (029).
- Obtaining the Apple Developer membership (a human step).

## 4c. Technical Requirements — Desktop

- Design reference: none.
- Menus / windows: [N/A]
- Platform code: none in the product; scripts only (`codesign`, `hdiutil`, `xcrun notarytool`,
  `stapler`, `spctl`).
- Threads: [N/A]
- Stored data: none; no secret in scripts, Makefile or env (identity name and keychain profile
  name only).
- Processes and IPC: [N/A]
- OS states: [N/A]
- Accessibility: [N/A]

## 5. Functional Requirements

- NFR-PKG-001 — signing part: Developer ID signing and notarization for release builds (the
  embedded Helper's LaunchDaemon registration is 029).

## 6. Acceptance Criteria

- `make release-adhoc` produces a DMG containing the app and an `Applications` link; every
  Mach-O and script in the app is signed (ad-hoc) and `codesign --verify --strict --deep` passes
  (NFR-PKG-001).
- `sign.sh` refuses (exit 1, names the file) when any Mach-O or script inside the bundle is left
  unsigned (planted test) (NFR-PKG-001).
- `make release` without `SIGN_IDENTITY` or `NOTARY_PROFILE` exits 1 before any `codesign` or
  `xcrun` call, naming what's missing (NFR-PKG-001).
- `check-release.sh` fails on each planted defect: an unsigned nested binary, a missing hardened
  runtime flag, a missing staple (for a real release), a wrong `minos` (NFR-PKG-001).
- With a Developer ID (QA): `spctl` accepts the app and the DMG, and both are stapled
  (NFR-PKG-001).

## 8. Edge Cases

- A previous DMG with the same name → replaced.
- Notarization rejected → the chain stops; `notarytool log` command printed for the human.
- Known limits:
  1. No Developer ID certificate exists on the development Mac yet (checked 2026-11-25); agents
     verify the ad-hoc path; real signing and notarization are QA steps once one exists.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]

## 9. Dependencies

- 017 (universal bundle and its checks).

## 9b. Interactions with merged work

- 000.01's `sign.sh`/`notarize.sh`: extended, not replaced; their "exit 1 without credentials"
  tests still pass.
- 017's `check-bundle.sh` checks are reused by `check-release.sh`.
- Later tasks that add code to the bundle (025's wrapper, 029, 031) are signed by the walk.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- Without a Developer ID: `make release-adhoc` → open the DMG, drag to Applications, launch
  (right-click → Open the first time).
- With one: `make release SIGN_IDENTITY=… NOTARY_PROFILE=…` → download the DMG on another Mac →
  opens with no warning.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] `make release-adhoc` → DMG contents and `codesign --verify` pass.
- [ ] Planted unsigned nested binary → `sign.sh` exit 1 naming it.
- [ ] Missing credentials → exit 1 before any `codesign`/`xcrun` (stub tools record calls).
- [ ] `check-release.sh` fails on each planted defect.
- [ ] Real signing / notarization / `spctl`: QA with a Developer ID (Known limit 1).

## 14. Spec Reference Summaries (Pre-fetched)

- §Non-functional: `.app` bundle with embedded Helper and LaunchDaemon plist; Developer ID signing
  - notarization for release builds.
- app.md _Packaging and release_: `make sign` / `make notarize` are human-only, using a keychain
  identity and a notarytool keychain profile; no password in the Makefile or env.
