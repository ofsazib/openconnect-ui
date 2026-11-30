# 14. Ship LGPL openconnect and its libraries dynamically linked, with notices and a source offer

- Status: accepted
- Date: 2026-11-30

## Context

The root Helper must not run Homebrew's user-writable openconnect (task 031), so the app carries
its own copy of openconnect and every library its load commands name. They are LGPL or GPL (openconnect
LGPL-2.1-only; gnutls, nettle, gmp, libtasn1, libidn2, libunistring, gettext, stoken: LGPL or
dual LGPL/GPL; p11-kit BSD-3-Clause; libtomcrypt, libtommath Unlicense; vpnc-script GPL-2.0, run as
a separate program), all outside app.md's licence allow-list.

## Decision

Ship them as Homebrew builds, each a separate dynamically linked file in
`Contents/Helpers/openconnect/` (install names and load commands rewritten to `@loader_path`, the
compiled-in paths of `packaging/bundled-paths.txt`'s `patch` rows overwritten with
`/System/ocui-none` (task 031 round 2), and each file re-signed ad-hoc), never statically
linked into our binaries. `packaging/bundled-licences.txt` is the closed map of accepted licence
expressions (the copy step fails on any other); `Contents/Resources/THIRD-PARTY.md` lists every
file with version, licence and source archive, says how to replace a library, and carries a
written source offer (answered through the project's GitHub issues for three years after each
release). The GPL parts of the gnutls, libidn2 and gettext expressions cover their command-line
tools, which are not bundled. Rejected: building openconnect from source (a toolchain to
maintain), static linking (LGPL relinking duty), requiring Homebrew on every user's Mac.

## Consequences

- Every release must keep the notices and the source offer accurate (task 031 Known limit 12);
  034 may attach the source archives to each GitHub release.
- A Homebrew upgrade that changes a licence expression fails `make bundle-openconnect` until the
  map (and this ADR) are reviewed.
