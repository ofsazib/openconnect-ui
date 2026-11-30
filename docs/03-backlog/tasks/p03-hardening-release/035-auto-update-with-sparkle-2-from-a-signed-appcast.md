---
task: 035
title: [Desktop] Auto-update with Sparkle 2 from a signed appcast
type: Story
priority: P3
status: Cancelled
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [029, 034]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F18, §Non-functional (no telemetry); tech §7; app.md _Packaging and release_, _Network calls_
adr_refs: []
fr_refs: [FR-UPD-001]
security_sensitive: true # outbound HTTPS call; code replacement guarded by EdDSA and Developer ID signatures; CI signing key
data_loss: false
estimate: 5
created: 2026-11-25
---

# 035 — [Desktop] Auto-update with Sparkle 2 from a signed appcast

Cancelled 2026-11-30 (spec amendment A2, ADR 0013): updates come through `brew upgrade` from the
Homebrew tap (task 034); Sparkle on an ad-hoc signed app would hit Gatekeeper on every update.

## 1. Objective

Keep users on the latest release without manual downloads: the app checks a signed appcast once a
day, offers updates with release notes, and installs them through Sparkle 2 — accepting only
updates signed with our EdDSA key and our Developer ID — then brings the Helper up to date too.

## 2. Scope

- Embed `Sparkle.framework` 2.x (pinned version, MIT) in `Contents/Frameworks/`; 028's signing walk
  signs it and its XPC services; `THIRD-PARTY.md` (031) lists it.
- Info.plist: `SUFeedURL` = the HTTPS appcast URL on GitHub Releases (fixed at build), `SUPublicEDKey`
  = the EdDSA public key (from `[workspace.metadata.app] sparkle-public-key`),
  `SUEnableAutomaticChecks` = true, `SUScheduledCheckInterval` = 86400,
  `SUEnableSystemProfiling` = false, `SUAutomaticallyUpdate` = false.
- Agent `platform/updater`: `SPUStandardUpdaterController` via objc2; menu item `Check for
Updates…`; Settings General: `Check for updates automatically` (bound to Sparkle's setting).
  An update is never installed while a Tunnel is connecting or reconnecting (the Agent defers
  Sparkle's install via its delegate until idle or connected).
- 034 extended: `generate_appcast` builds `appcast.xml` from the release DMGs, signed with the
  EdDSA private key (CI secret `SPARKLE_ED_PRIVATE_KEY`, never in the repo), uploaded to the
  Release; per-architecture items (`sparkle:architectures` or separate feeds per arch, matching
  034's two DMGs).
- Helper after update: the Hello reply gains `helper_build` (the build number); the Agent compares
  it with its own build at start; if different and no Tunnel is up, it restarts the Helper through
  029's `SMAppService` (`unregister` → `register`); with a Tunnel up, it waits until the Tunnel is
  idle, then restarts. Dev installs (002) show `Run make helper-install to update the Helper`.

## 3. Out of Scope

- Silent automatic installs; delta updates; beta channels.
- Updating the Homebrew openconnect used by dev builds.

## 4c. Technical Requirements — Desktop

- Design reference: Sparkle's standard update window.
- Menus / windows: `Check for Updates…` menu item; Settings checkbox; Sparkle's own dialogs.
- Platform code: Sparkle 2 via objc2 in `platform/updater` behind an `Updater` trait.
- Threads: Sparkle runs on the main thread as designed; the Helper restart runs on a worker.
- Stored data: Sparkle's own preferences (check time, skipped version) in the app's defaults
  domain; no personal data sent (system profiling off).
- Processes and IPC: one outbound HTTPS request per day to the fixed appcast URL, plus the DMG
  download when installing; Hello reply gains `helper_build`.
- OS states: offline → the check fails quietly (logged at info), retried next day; app quits
  mid-download → Sparkle resumes or restarts later; update check while the kill switch (032)
  is active and not connected → blocked until the Tunnel is up (Known limit 2).
- Accessibility: Sparkle's dialogs are standard AppKit (VoiceOver-ready).

## 5. Functional Requirements

- FR-UPD-001 — update part: auto-update from a Sparkle-compatible appcast.

## 6. Acceptance Criteria

- The bundle embeds Sparkle at the pinned version, signed with the app; Info.plist has exactly the
  keys and values in §2; `check-release.sh` checks them (FR-UPD-001).
- `SUFeedURL` is HTTPS and fixed at build; there is no runtime way to change it (no Settings field,
  no env var) (FR-UPD-001).
- An appcast item whose EdDSA signature doesn't verify, or whose app isn't signed by our team, is
  refused by Sparkle and nothing is installed (QA with a tampered appcast; unit test of the
  Info.plist keys) (FR-UPD-001).
- No install starts while a Tunnel is connecting or reconnecting; it starts once idle or connected
  (delegate test with fakes) (FR-UPD-001).
- After an update, a `helper_build` different from the Agent's triggers exactly one Helper restart
  when no Tunnel is up, and none while a Tunnel is up (until idle) (FR-UPD-001).
- 034's release run produces `appcast.xml` signed with the CI key; the private key is never
  written to the repo or logs (FR-UPD-001).
- Automatic checks are daily and can be turned off in Settings; system profiling is off
  (FR-UPD-001).

## 8. Edge Cases

- User skips a version → Sparkle doesn't offer it again; the next version is offered.
- Downgrade attempt (older version in the appcast) → not offered (Sparkle compares versions).
- Two DMGs (arm64 / x86_64) → each Mac gets its own architecture's item.
- Known limits:
  1. Real updates need a Developer ID and the EdDSA key pair (neither exists yet); agents test the
     integration with fakes and an unsigned local appcast in a test build.
  2. With the kill switch active and the Tunnel down, the update check can't reach GitHub until the
     user connects or turns the switch off.

## 8b. Hostile shapes

- Guard: what gets installed. Threat model: a network attacker or a compromised download serving a
  malicious update. Allow-list: an appcast fetched over HTTPS from the fixed URL, an item signed
  with our EdDSA key, an app signed by our team. Refused, each a §13 test or QA probe: an HTTP
  feed URL (build fails), a feed URL from an env var or defaults write (ignored), an item with a
  bad EdDSA signature, an item for an older version, a DMG with a valid EdDSA signature but an
  app signed by another team, an appcast that is 10 MiB or malformed XML.

## 9. Dependencies

- 029 (SMAppService Helper, for the post-update restart), 034 (release CI, extended with the
  appcast).

## 9b. Interactions with merged work

- 028's signing walk signs Sparkle and its XPC services; `check-release.sh` gains the Info.plist
  checks.
- 029's `SMAppService` calls are reused for the Helper restart.
- 034's workflow gains the appcast step and one more secret.
- 006's Hello reply gains `helper_build` (an additive field; versions ship together).
- 021's General section gains the checkbox; 009's menu gains `Check for Updates…`.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- Sparkle's `generate_keys` makes the EdDSA pair once (human step); the public key goes in the
  workspace metadata.

## 11. QA Notes

- With two signed releases: install the older one, `Check for Updates…` → the dialog with notes →
  Install → the app relaunches at the new version and the Helper restarts (log line). Tamper with
  the appcast signature → no update offered.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Info.plist keys and values (bundle check).
- [ ] No runtime override of the feed URL (env var, defaults write) — ignored.
- [ ] Delegate defers install while connecting/reconnecting (fake states).
- [ ] Helper restart on build mismatch: once when idle; deferred while a Tunnel is up.
- [ ] Appcast generation in the release workflow (dry run without the key → step skipped and the
      Release marked unsigned).
- [ ] Real update, tampered signature, other-team app: QA (Known limit 1).

## 14. Spec Reference Summaries (Pre-fetched)

- §F18: auto-update (Sparkle-compatible appcast), signed + notarized DMG via CI.
- §Non-functional / tech §7: no telemetry; everything stays on the Mac (system profiling off;
  the only outbound call is the update check).
