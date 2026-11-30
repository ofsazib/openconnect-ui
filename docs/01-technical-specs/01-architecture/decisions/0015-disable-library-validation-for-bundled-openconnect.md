# 15. disable-library-validation on the bundled openconnect binary

- Status: accepted
- Date: 2026-11-30

## Context

`make release-adhoc` signs every code file with the hardened runtime (app.md). Under the runtime,
library validation lets an ad-hoc signed binary load only libraries of its own team, and ad-hoc
signatures have none, so dyld refuses the bundled openconnect's own `@loader_path` dylibs
(probed, task 031 P3).

## Decision

`Contents/Helpers/openconnect/bin/openconnect` alone is signed with
`packaging/openconnect.entitlements` (`com.apple.security.cs.disable-library-validation`), keeping
the runtime's other protections; every other bundled file has no entitlements
(`check-release.sh` item 15). What may load is pinned instead by the Helper's copy check (every
dylib of the root-owned copy must match the root-owned SHA-256 manifest before each run) and by
the bundle step: no dependency path outside the copy, `/usr/lib/` and `/System/Library/Frameworks/`, no loader import
outside `packaging/bundled-imports.txt`, and p11-kit's compiled-in config and module paths
overwritten with `/System/ocui-none` (`packaging/bundled-paths.txt`, task 031 round 2).
Rejected: signing that binary without the hardened runtime (drops every runtime protection and
breaks check-release item 9).

## Consequences

- With a Developer ID (ADR 0013's revisit trigger) the entitlement can go: all files would share
  the team.
