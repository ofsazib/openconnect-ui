---
task: 034
title: "[Desktop] Homebrew release: CI builds ad-hoc apps per architecture, publishes a GitHub release and updates the tap"
type: Story
priority: P3
status: Draft # set Ready by hand only after the developer's local ad-hoc test of the finished app
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [029, 030.02, 031, 036, 037, 031.02, 040]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F18 (amended A2), §Users and scope (Apple Silicon and Intel), §Non-functional (Packaging, amended A2); tech §5 Infra; app.md _Packaging and release_
adr_refs: [0013]
fr_refs: [FR-UPD-001, NFR-PLAT-001]
security_sensitive: true # outbound publishing from CI with a token for the tap repository
data_loss: false
estimate: 5
created: 2026-11-25
---

# 034 — [Desktop] Homebrew release: CI builds ad-hoc apps per architecture, publishes a GitHub release and updates the tap

Rewritten 2026-11-30 (spec amendment A2, ADR 0013). **Start only after the developer has tested
the finished app locally with `make release-adhoc`**: the doc stays `Draft` until then, so
auto-chain does not start it.

## 1. Objective

Users install and update the app with Homebrew: `brew install --cask ofsazib/tap/openconnect-ui`
and `brew upgrade`. A version tag makes CI build one ad-hoc signed app per architecture, attach
them to a GitHub release, and update the cask in `ofsazib/homebrew-tap`.

## 2. Scope

- GitHub Actions workflow on a `v*` tag: two jobs, Apple Silicon and Intel runners, each with
  Homebrew openconnect installed, running `make release-adhoc` (with 031's bundled openconnect)
  and producing `OpenConnect-UI-<version>-<arch>.zip` (`ditto -c -k --keepParent`) and its SHA-256.
- A publish job: create the GitHub release for the tag, attach both zips and a `SHA256SUMS` file.
- A tap job: in `ofsazib/homebrew-tap`, update `Casks/openconnect-ui.rb` (version, per-arch `url`
  and `sha256`) from a template in this repo (`packaging/homebrew/openconnect-ui.rb.in`) and push
  with a fine-grained token limited to that repository (secret `TAP_TOKEN`).
- The cask: `depends_on macos: ">= :ventura"`; `app "OpenConnect UI.app"`; `postflight` runs
  `xattr -dr com.apple.quarantine` on the installed app; `uninstall` runs the app's bundled
  uninstall script (029) with `sudo: true`, `launchctl` and `quit` stanzas for the Agent; `zap`
  removes the user's settings, logs and Keychain items only on `brew uninstall --zap`.
- README: install, upgrade and uninstall with Homebrew; the first-launch Helper prompt (029).
- Creating the `ofsazib/homebrew-tap` repository and the `TAP_TOKEN` secret are the developer's
  steps, listed in the PR's human section.

## 3. Out of Scope

- Developer ID signing and notarization (ADR 0013); the official `homebrew/cask` tap (requires
  notarization).
- Sparkle (035 cancelled).
- A universal app (one app per architecture, 031 Known limit 1).

## 4c. Technical Requirements — Desktop

- Design reference: none.
- Menus / windows: [N/A — no UI]
- Platform code: [N/A — CI and packaging only]
- Threads: [N/A]
- Stored data: GitHub release assets; the cask file in the tap; no secret in the repo, the cask or
  logs (`TAP_TOKEN` only as a masked Actions secret).
- Processes and IPC: CI jobs only.
- OS states: `brew upgrade` while the app runs → the cask's `quit` stanza stops it; the next launch
  updates the Helper (029).
- Accessibility: [N/A]

## 5. Functional Requirements

- FR-UPD-001 — full: CI publishes ad-hoc apps per architecture to a GitHub release and the tap;
  updates through `brew upgrade`.
- NFR-PLAT-001 — release part: an Apple Silicon and an Intel app, macOS 13+.

## 6. Acceptance Criteria

1. A `v*` tag builds both architectures; each zip's app passes `codesign --verify --strict --deep`
   and `lipo -archs` names its architecture only. (NFR-PLAT-001)
2. The GitHub release for the tag has both zips and `SHA256SUMS`, and each hash matches. (FR-UPD-001)
3. The tap's cask names the new version and both sha256 values; `brew audit --cask --strict` (tap
   mode) and `brew style` pass on it. (FR-UPD-001)
4. On a clean macOS runner, `brew install --cask ofsazib/tap/openconnect-ui` installs the app in
   `/Applications` with no quarantine attribute, and `brew uninstall --cask` removes it and the
   Helper. (FR-UPD-001)
5. The workflow fails, publishing nothing, when the tag is not `v<semver>`, the tag does not match
   the workspace version, or either build fails. (FR-UPD-001)
6. `TAP_TOKEN` appears in no log or artifact; the workflow's permissions are `contents: write` for
   this repository only and the token is scoped to the tap. (FR-UPD-001)

## 8. Edge Cases

- Re-running a tag's workflow → the release is updated, not duplicated; the cask commit is
  idempotent.
- A tap push conflict → retry once after a rebase, then fail.
- Known limits:
  1. Users approve nothing at install, because the cask removes the quarantine attribute; a user
     who downloads the zip by hand gets Gatekeeper's prompt (README explains "Open Anyway").
  2. The app is ad-hoc signed: macOS shows it as from an unidentified developer.
  3. 021's launch at login may not work for an ad-hoc app (checked in the local test).

## 8b. Hostile shapes

- Guard: what CI publishes and with which credentials. Threat model: a pull request or a forked
  workflow publishing a release or using `TAP_TOKEN`; a tag not made by the developer is out of
  scope. Closed allow-list: workflow runs on `push` of a `v*` tag in this repository. Refused,
  each a §13 test or a workflow-lint check: `pull_request` and `pull_request_target` triggers (not
  present); a tag not matching `v<semver>`; a tag version not equal to the workspace version;
  `TAP_TOKEN` exposed to a job that runs untrusted code (only the tap job sees it).

## 9. Dependencies

- 029, 030.02, 031, 036, 037 — every app task; and the developer's local ad-hoc test (manual gate,
  status `Draft` until then).

## 9b. Interactions with merged work

- 028's `make release-adhoc` and `check-release.sh`: used as-is in CI.
- 031's `make bundle-openconnect`: needs Homebrew openconnect on each runner.
- 029's uninstall script: called by the cask's `uninstall`.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- After a release: on a second Mac, `brew install --cask ofsazib/tap/openconnect-ui`, launch,
  install the Helper, connect; `brew upgrade` to the next tag; `brew uninstall --cask` leaves no
  Helper.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] AC 1: per-arch build check in CI (codesign verify, `lipo -archs`).
- [ ] AC 2: release assets and `SHA256SUMS` verified by a CI step.
- [ ] AC 3: `brew audit` / `brew style` on the generated cask in CI.
- [ ] AC 4: install / uninstall test on a clean runner (quarantine attribute absent; Helper gone).
- [ ] AC 5: one test per refused tag shape (no `v`, non-semver, version mismatch) → nothing
      published.
- [ ] AC 6 / 8b: workflow lint: no `pull_request*` triggers, `TAP_TOKEN` only in the tap job;
      logs scanned for the token value in CI.
- [ ] (state, event): N/A — no state machine.
- [ ] Concurrency: two tags pushed close together → the `concurrency` group serialises tap
      updates.
- [ ] Secret-holding types: N/A — none in code; token handled by Actions.

## 14. Spec Reference Summaries (Pre-fetched)

- §F18 (amended A2): ad-hoc app per architecture via CI to a GitHub release and the Homebrew tap;
  updates through `brew upgrade`.
- §Users and scope / NFR-PLAT-001: macOS 13+, Apple Silicon and Intel.
- ADR 0013: no Developer ID or notarization; own tap; cask removes quarantine.
