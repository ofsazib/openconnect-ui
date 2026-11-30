---
task: 034
title: [Desktop] Release CI: signed, notarized DMGs per architecture on a version tag
type: Task
priority: P3
status: Ready
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [031, 030.02]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F18 (signed + notarized DMG via CI), §Users and scope (Apple Silicon and Intel); tech §5 Infra; app.md _Packaging and release_
adr_refs: []
fr_refs: [FR-UPD-001, NFR-PLAT-001]
security_sensitive: true # credentials: signing and notarization secrets used in CI
data_loss: false
estimate: 5
created: 2026-11-25
---

# 034 — [Desktop] Release CI: signed, notarized DMGs per architecture on a version tag

## 1. Objective

Make releases repeatable and off the developer's laptop: pushing a `v*` tag builds the app on an
Apple Silicon and an Intel macOS runner, signs and notarizes each DMG (028), and publishes both to
a GitHub Release.

## 2. Scope

- `.github/workflows/release.yml`, separate from `check.yml`: `on: push: tags: ['v*']` and
  `workflow_dispatch`; `permissions: contents: write` for this workflow only; every action pinned
  by commit SHA (as 000.01's checkout).
- Matrix: `macos-14` (arm64) and `macos-13` (x86_64); each job: checkout → `make host-tools` →
  Homebrew openconnect (pinned version check from 005) → `make release` (028; with 031's
  bundling) → artifact `OpenConnect-UI-<version>-<arch>.dmg`.
- Signing in CI: secrets `MACOS_CERT_P12_BASE64`, `MACOS_CERT_PASSWORD`, `NOTARY_KEY_P8_BASE64`,
  `NOTARY_KEY_ID`, `NOTARY_ISSUER_ID`; a step creates a temporary keychain with a random password,
  imports the certificate, stores a notarytool profile from the API key, runs `make release
SIGN_IDENTITY=… NOTARY_PROFILE=…`, and **always** deletes the keychain and key file at the end
  (`if: always()`). Secrets are never echoed; `set +x` around their use.
- Without the secrets (no Developer ID yet): the jobs run `make release-adhoc`, and the Release is
  created as a **pre-release** named `… (unsigned)`.
- A final job creates the GitHub Release for the tag and uploads both DMGs and their SHA-256 files
  (`shasum -a 256`); release notes from the tag message.
- The tag's version must equal the workspace version (`Cargo.toml`); a mismatch fails the run
  before building.
- README: how to cut a release, which secrets to add (Settings → Secrets → Actions), and that
  `check.yml` stays manual for PRs.

## 3. Out of Scope

- The appcast and in-app updates (035). Running `check.yml` on PRs (left manual by the user).
- Universal DMGs (031 Known limit 1).

## 4c. Technical Requirements — Desktop

- Design reference: none.
- Menus / windows: [N/A]
- Platform code: none in the product; workflow and scripts.
- Threads: [N/A]
- Stored data: GitHub Actions encrypted secrets only; nothing in the repo; the temporary keychain
  lives only for the job.
- Processes and IPC: [N/A]
- OS states: [N/A]
- Accessibility: [N/A]

## 5. Functional Requirements

- FR-UPD-001 — DMG part: a signed and notarized DMG built by CI (auto-update is 035).
- NFR-PLAT-001 — release part: released builds for both Apple Silicon and Intel (one DMG each).

## 6. Acceptance Criteria

- The workflow triggers only on `v*` tags and by hand; it never runs on pull requests or branch
  pushes (FR-UPD-001).
- Every `uses:` is pinned to a 40-character SHA (checked by the semgrep rule from 000.01)
  (FR-UPD-001).
- A tag whose version differs from `Cargo.toml` fails before any build step (FR-UPD-001).
- With no signing secrets, both jobs produce ad-hoc DMGs and the Release is a pre-release marked
  unsigned (FR-UPD-001).
- With secrets (QA): both DMGs pass 028's `check-release.sh` in the job, and the Release holds
  both DMGs plus `.sha256` files (FR-UPD-001, NFR-PLAT-001).
- The temporary keychain and key file are deleted in an `always()` step; no secret value
  appears in the job log (GitHub masking plus `set +x`; a check step greps the log for the
  certificate password's hash prefix and fails if found) (FR-UPD-001).
- `actionlint` passes on the workflow (run locally by the implementer and in `make security` if
  added there) (FR-UPD-001).

## 8. Edge Cases

- Re-pushing a tag → the Release is updated (assets replaced) only via `workflow_dispatch` with an
  explicit input; a normal tag push of an existing tag fails.
- One arch job fails → no Release is published (the publish job needs both).
- macOS runner images change → the job pins `macos-14`/`macos-13` explicitly.
- Known limits:
  1. Signed releases need a Developer ID and the five secrets (none yet).
  2. GitHub-hosted `macos-13` (Intel) runners may be retired by GitHub; the workflow then needs
     a self-hosted Intel runner or drops Intel.

## 8b. Hostile shapes

- Guard: CI secrets. Threat model: secrets leaking into logs, artifacts or a PR-triggered run
  (a fork PR with a modified workflow). Refused / checked, each a §13 test or review probe: the
  workflow has no `pull_request`/`pull_request_target` trigger; `permissions` is not broader than
  `contents: write`; secrets are only read in steps that need them; the keychain password is
  random per run; no `echo` of any secret; artifacts contain only DMGs and checksums.

## 9. Dependencies

- 031 (bundled openconnect; through it 028's `make release`, 030's team id).

## 9b. Interactions with merged work

- `check.yml` (000.01, made manual later): unchanged; `release.yml` is separate.
- 028's `make release` / `release-adhoc` and `check-release.sh` run unchanged inside CI.
- 017's universal Agent build plus 031's single-arch openconnect → per-arch DMGs.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `security create-keychain`, `security import … -T /usr/bin/codesign`, `security
set-key-partition-list`; `xcrun notarytool store-credentials --key … --key-id … --issuer …`.

## 11. QA Notes

- Push a test tag `v0.0.0-test.1` without secrets → a pre-release with two unsigned DMGs. After
  adding a Developer ID and secrets → a normal release with signed, notarized DMGs that open on
  both kinds of Mac with no warning.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Workflow triggers: only tags and dispatch (`actionlint` + a YAML assertion test).
- [ ] SHA pinning of every action (semgrep).
- [ ] Version mismatch step fails (script test).
- [ ] Ad-hoc path without secrets (dry run with `act` or a dispatch on a fork).
- [ ] Keychain cleanup runs on failure (`always()` asserted in the YAML test).
- [ ] Signed path: QA with a Developer ID (Known limit 1).

## 14. Spec Reference Summaries (Pre-fetched)

- §F18: auto-update (Sparkle-compatible appcast), signed + notarized DMG via CI.
- §Users and scope: Apple Silicon and Intel.
- tech §5: release artifacts (signed, notarized DMG) are produced by a human or a release job (p03).
