# 19. Bundled Homebrew formulae locked to a homebrew-core commit

- Status: accepted
- Date: 2026-12-06

## Decision

Release builds bundle exactly the Homebrew formula versions in `packaging/brew-lock.txt` (one homebrew-core commit plus per-arch version, artifact and sha256), installed from that pinned commit. This supersedes 034.01 Guard 4's "Homebrew's current stable" rule: a new stable version of a Homebrew formula no longer changes or breaks a release build (a release of Homebrew itself still can: docs/release.md, Known limits). The cost is that security fixes ship only when a human bumps the lock; the weekly `brew-drift` workflow reports when Homebrew is ahead (TLS stack marked).
