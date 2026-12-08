# 13. Ad-hoc signing and a Homebrew tap instead of Developer ID

- Status: accepted
- Date: 2026-11-30

## Context

The project has no paid Apple Developer account, so no Developer ID certificate and no
notarization. Plans that relied on them: the Helper's code-signature checks (030, 031), the
SMAppService Helper install (029), signed and notarized DMGs (034) and Sparkle updates (035). The
official `homebrew/cask` tap requires signed and notarized apps.

## Decision

Release builds are ad-hoc signed (`make release-adhoc`). CI publishes one app per architecture to
a GitHub release and updates a cask in our own tap `ofsazib/homebrew-tap`; the cask's `postflight`
removes the quarantine attribute and its `uninstall` removes the Helper; updates come through
`brew upgrade`. The app installs and updates the Helper on first launch through the macOS
administrator prompt. The root Helper trusts openconnect and its libraries through a root-owned
copy checked against a root-owned SHA-256 manifest written at install, not through signatures.
Rejected: the official `homebrew/cask` (requires notarization), a source-build formula (compile on
every install, app outside /Applications), running Homebrew's openconnect directly (user-writable
libraries loaded as root), Sparkle (every update would hit Gatekeeper again).

## Consequences

- Spec amendment A2; 029, 031 and 034 rewritten, 035 cancelled. A team id stays empty, so 030's
  code-signing half and 030.01's peer requirement stay off; the UID checks remain.
- 021's `SMAppService.mainApp` launch-at-login may refuse an ad-hoc app: checked in the local test.
- Amended by spec A7 (task 048): the cask's `postflight_steps` installs the Helper under sudo; the
  app's administrator prompt is the fallback.
- **Revisit trigger:** a Developer ID becomes available.
