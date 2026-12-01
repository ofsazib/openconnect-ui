---
task: 031
title: "[Desktop] Bundle openconnect and its libraries in the app; the Helper runs only a root-owned copy checked against a hash manifest"
type: Story
priority: P3
status: Merged to dev
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [028, 030]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Users and scope (wraps openconnect), §Non-functional (Security: openconnect path pinned and verified; Packaging, amended A2); app.md _Packaging and release_, licence rule
adr_refs: [0001, 0013, 0014, 0015]
fr_refs: [NFR-SEC-003, NFR-PLAT-002]
security_sensitive: true # guard: what the root Helper is allowed to run; third-party code shipped in the app
data_loss: false
estimate: 5
created: 2026-11-25
---

# 031 — [Desktop] Bundle openconnect and its libraries in the app; the Helper runs only a root-owned copy checked against a hash manifest

Rescoped 2026-11-30 (spec amendment A2, ADR 0013): no Developer ID, so the root trust comes from a
root-owned copy and a SHA-256 manifest instead of code signatures. The earlier plan on the task
branch (signature checks) is discarded.

## 1. Objective

Close the last user-to-root path (005 Known limit 1: the root Helper runs Homebrew's openconnect,
which loads user-writable libraries). The app carries its own openconnect, vpnc-script and every
library openconnect loads; the Helper install copies them into a root-owned directory with a
root-owned SHA-256 manifest, and the Helper runs openconnect only from that copy after checking
ownership, modes and hashes. Once installed, the root Helper runs openconnect only from files of the root-owned copy that match its manifest, and that openconnect maps code only from the copy, `/usr/lib/` and `/System/Library/`: the bundle step overwrites the compiled-in paths that name code outside it (p11-kit's config and module paths, gnutls' `pkcs11.conf`, the default vpnc-script) with `/System/ocui-none`, accepts as system dependencies only `/usr/lib/` and `/System/Library/Frameworks/`, and refuses every other run holding a `/` in any section of a bundled Mach-O unless, as a whole, it is `/System/ocui-none` or under those two prefixes, or a `keep` row of `packaging/bundled-paths.txt` names it (Known limit 18); the user-writable inputs left are data (Section 8 Known limits 8, 9, 15) and the install source (Known limit 14).

## 2. Scope

- `make bundle-openconnect` (part of `make bundle`; skipped with a notice when Homebrew openconnect
  is missing): copy the resolved Homebrew openconnect binary, its `vpnc-script`, 025's wrapper and
  every non-system dylib in its load graph (`otool -L`, recursively, rpaths included; system = `/usr/lib/` and `/System/Library/Frameworks/` (sealed system volume; round 3)) into `Contents/Helpers/openconnect/` (`bin/`, `lib/`, `etc/`); rewrite
  each install name and load command with `install_name_tool` to `@loader_path/…`; fail if any
  non-system load path still points outside the bundle. 028's ad-hoc signing walk re-signs the
  rewritten files (arm64 needs a signature to run). The step also fails when a bundled Mach-O
  imports a runtime-loader (`dlopen` family, `NSAddImage`, `NSLinkModule`, CFBundle load) or
  exec-family (`exec*`, `posix_spawn*`, `system`, `popen`, `fork`, `vfork`) symbol outside
  `packaging/bundled-imports.txt` (Known limits 7, 16). It overwrites each compiled-in path string matching a `patch` row of `packaging/bundled-paths.txt` with `/System/ocui-none` and fails when any other run holding a `/` in any section of a bundled Mach-O (split at bytes outside 0x20-0x7e) is not a `keep` row of its file and not, as a whole, `/System/ocui-none` or a path under `/usr/lib/` or `/System/Library/Frameworks/` (rounds 2-4, human rulings; Known limit 18).
- An install step, `helper --install-openconnect <app>/Contents/Helpers/openconnect` (run as root
  by `make helper-install` now, and by 029's in-app installer later), reading the source through
  `O_NOFOLLOW` fds only (regular, one link, world-readable, the closed layout): copy
  `Contents/Helpers/openconnect/` to
  `/Library/PrivilegedHelperTools/<bundle id>/openconnect/` (every directory up from it root-owned,
  not group- or world-writable; files root:wheel, binaries 0755, others 0644) and write
  `manifest.sha256` there (root:wheel 0644): one line per file, relative path and SHA-256.
- Helper: the pinned openconnect, vpnc-script and wrapper paths point into that directory. Before
  each run (Connect and the fingerprint probe), it checks, with `O_NOFOLLOW` opens and `fstat` on
  the opened descriptor: every directory in the chain root-owned and not group/world-writable;
  every file listed in the manifest present, a regular file, root:wheel, mode exactly 0755 (`bin/`,
  `etc/`) or 0644 (`lib/`), one link, no ACL entry, and its SHA-256 equal to the manifest; no
  entry in the copy root, `bin/`, `lib/` or `etc/` that the layout and manifest do not list; every
  directory without an ACL entry; the manifest itself root-owned and 0644. Any failure →
  `OpenconnectUnavailable { reason: CopyInvalid }`, nothing run. Dev builds use the same check (no
  separate dev path once installed).
- `THIRD-PARTY.md` (in `Contents/Resources/`: codesign refuses data files under
  `Contents/Helpers`): each bundled component, its version and licence (openconnect LGPL-2.1, GnuTLS
  LGPL-2.1+, nettle LGPL-3.0+/GPL-2.0+, gmp LGPL-3.0+/GPL-2.0+, and the rest the copy step finds),
  and a written source offer; generated by the copy step from Homebrew's metadata.
- ADR 0014: shipping dynamically linked LGPL openconnect and its libraries with notices and a
  source offer; ADR 0015: `disable-library-validation` on the bundled openconnect binary only.

## 3. Out of Scope

- Building openconnect from source; a universal openconnect (Known limit 1).
- The in-app Helper installer (029); this task provides the install step it calls.
- Code-signature verification (no Developer ID, ADR 0013).

## 4c. Technical Requirements — Desktop

- Design reference: none.
- Menus / windows: [N/A — no UI]
- Platform code: file checks and SHA-256 in the Helper's `platform/copy_check.rs` (called by 005's
  `platform/openconnect` `verify()`), the install in `platform/copy_install.rs`; hashing with a
  vetted crate (`sha2`, licence on the allow-list) — core gets a manifest parser (pure, tested on
  any OS).
- Threads: the check runs in the Tunnel task before spawn, bounded at 5 s
  (`OpenconnectUnavailable { reason: CopyCheckTimeout }` past it).
- Stored data: `/Library/PrivilegedHelperTools/<bundle id>/openconnect/` and its
  `manifest.sha256`, root-owned; no secrets.
- Processes and IPC: a one-shot Helper mode `helper --install-openconnect <absolute dir>` (root);
  messages unchanged; `OpenconnectUnavailable`'s reason `Pin` is replaced by `CopyInvalid`, and
  `CopyCheckTimeout` is added (`PROTOCOL_VERSION` stays 2, Known limit 11).
- OS states: app moved or deleted after install → the root-owned copy keeps working; a newer app
  → 029 reinstalls the copy and manifest; the copy modified by root → refused until reinstalled.
- Accessibility: [N/A — no UI]

## 5. Functional Requirements

- NFR-SEC-003 — openconnect part: openconnect and its libraries run only from the root-owned copy,
  checked against the root-owned manifest before every use.
- NFR-PLAT-002 — the app wraps a bundled openconnect 9.x, copied at Helper install; Homebrew is
  needed only on the build machine.

## 6. Acceptance Criteria

1. After `make bundle-openconnect`, every non-system load command and rpath of the binary and its
   dylibs points inside the bundle; a planted outside path fails the step. (NFR-SEC-003)
2. `make release-adhoc` signs every bundled file and `codesign --verify --strict --deep` passes.
   (NFR-PLAT-002)
3. The install step creates the directory and manifest with the owners and modes in Section 2; the
   manifest lists exactly the copied files. (NFR-SEC-003)
4. The Helper refuses with `CopyInvalid` and spawns nothing for each shape in Section 8b; the
   check is a closed allow-list (manifest entries, root:wheel, the stated modes, matching hash) and
   its default branch refuses. (NFR-SEC-003)
5. The copied openconnect runs (`--version` 9.x) with 006's `env_clear` and Homebrew hidden (no
   Homebrew path on disk or in `PATH` in the test). (NFR-PLAT-002)
6. `THIRD-PARTY.md` lists every bundled component with version and licence and the source offer;
   the copy step fails if a bundled dylib has no entry; the LGPL ADR exists and is linked.
   (NFR-PLAT-002)

## 8. Edge Cases

- A dylib via `@rpath` → rewritten; a missing rpath target fails the step.
- Homebrew upgraded between builds → the next bundle picks up new versions; `THIRD-PARTY.md`
  regenerates.
- Manifest with a blank line, a duplicate path, a path with `..`, an absolute path, or a malformed
  hash → refused (parser test).
- Check exceeds 5 s (stalled filesystem fake) → `CopyCheckTimeout`, nothing run.
- Known limits:
  1. Homebrew installs one architecture, so the bundled openconnect matches the build machine; 034
     builds one app per architecture.
  2. The check trusts root: a process already running as root can rewrite copy and manifest
     together.
  3. Between the check and `exec` the files are root-owned, so only root can swap them (Known
     limit 2); the check does not re-hash after spawn.
  4. LGPL compliance relies on dynamic linking and the source offer staying accurate.
  5. Homebrew bottles carry the build host's `minos` (26.0 on the build Mac); a release built
     there cannot run openconnect below that macOS; `check-release.sh` warns (H1).
  6. A reinstall renames the old copy away and the new one in (two renames); a check in that
     window refuses with `CopyInvalid`.
  7. PKCS#11 config: the bundled `libp11-kit`'s compiled-in config and module paths (`<brew>/etc/pkcs11.conf`, `<brew>/etc/pkcs11/modules`, `<brew>/etc/modules`, `<brew>/Cellar/p11-kit/<v>/lib/pkcs11`, `~/.config/pkcs11/…`) and gnutls' `/etc/gnutls/pkcs11.conf` are overwritten at bundle time with `/System/ocui-none`, so the root openconnect reads no PKCS#11 config and loads no module; proven on the build Mac by T71 (planted modules, `DYLD_PRINT_LIBRARIES`). The copy step's loader-symbol list is closed; a loader API outside it passes.
  8. Closed by task 031.02: the root openconnect trusts no CA (`--no-system-trust` in every argv,
     no `--cafile`) and the bundle step overwrites gnutls' `<brew>/etc/gnutls/cert.pem`.
  9. Closed by task 031.02: openconnect's `GNUTLS_SYSTEM_PRIORITY_FILE` names the copy's
     `etc/gnutls-config` and the bundle step overwrites gnutls' `<brew>/etc/gnutls/config`.
  10. The Agent's SSO run uses the root-owned copy with 020's file check, no hash check (it runs
      as the user).
  11. An Agent and a Helper from different builds fail to decode `CopyInvalid` /
      `CopyCheckTimeout` (no protocol bump); 029 reinstalls on update.
  12. 029 must call `helper --install-openconnect` and remove `<id>/openconnect` on unregister.
  13. A stuck check worker (stalled filesystem) keeps its thread until its read returns; at most
      4 are outstanding.
  14. The install step trusts its source tree: it copies the bytes
      `<app>/Contents/Helpers/openconnect` (or `target/release/openconnect-bundle`) holds at that
      moment. A process running as the user that can write the app bundle and changes those files
      before an administrator-approved (re)install gets its code run as root; with ad-hoc signing
      (ADR 0013) there is no signature to check the source against.
  15. openconnect and gnutls name `<brew>/share/locale` (user-writable) for message catalogs; the
      Helper's `env_clear` leaves no `LANG` or `LC_*`, so the C locale reads none. Not proven by
      an automated test.
  16. The copy step allow-lists the exec calls of the bundled files
      (`packaging/bundled-imports.txt`): `libopenconnect`'s `/bin/sh -c` runs the pinned wrapper;
      its other exec targets come from flags the Helper never passes; p11-kit's `remote` command would come from p11-kit config, which is no longer read (item 7).
  17. External-browser SSO through the root Helper fails closed: `args::build` always passes
      `--external-browser=/usr/bin/false` (human ruling, D9), so a gateway that asks for
      `sso-v2-browser-mode=external` makes the root openconnect spawn `/usr/bin/false` and the
      login fails; SSO runs through the Agent's `--authenticate` (020) instead. `ntlm.c`'s
      `/usr/bin/ntlm_auth` (absent on stock macOS, SIP-protected) is the one fixed exec target not named by a flag.
  18. G9 reads every section of each bundled Mach-O that holds file bytes, code included, as single-byte text split at each byte outside 0x20-0x7e; every run holding a `/` must be, as a whole, `/System/ocui-none` or a `system_path`, or a `keep` row of its file. Not seen: a path built at run time (`getenv("HOME")` + a suffix, printf formats such as `/dev/%s`, `%s/%s`), UTF-16 or UTF-32 (`wchar_t`) text, bytes holding no `/` after a run that passes (`/tmp\x01evil` passes by libopenconnect's `/tmp` row; `/tmp\x01/x` is refused), bytes outside sections (header and load commands, which `check_load_graph` reads; padding; `__LINKEDIT`), a relative path without a `/`. A `keep` row lets its string pass anywhere in its file. T71 (loaded images, planted modules) is the runtime backstop on the build Mac.
  19. The bundled `libp11-kit`, `libgnutls` and `openconnect` are no longer byte-identical to Homebrew's: the `patch` strings of `bundled-paths.txt` are overwritten (equivalent to building with those paths set to `/System/ocui-none`); `THIRD-PARTY.md` and ADR 0014 say so.
  20. `/usr/local` Homebrew (Intel) bottles are not probed; their strings may differ from the arm64 rows and then fail the step until rows are added.
  21. `system_path` allows only `/usr/lib/` and `/System/Library/Frameworks/`: a Homebrew dylib linking another system location fails the bundle step until the list grows (fails closed).
  22. The `keep` rows of Fix Round 3 P5 and Fix Round 4 P6 / P7 (2623 and 98 rows; the file has 2777) belong to these bottle builds; another build holds other runs and fails the bundle step until rows are added (fails closed); a new `P6` row must meet the P6 claim (T84).
  23. Closed by task 031.01: the P6 claim check now walks every non-empty suffix of a run from `/` (`.` skipped, `..` floored at `/`) and refuses a suffix whose depth-0 component lstat reports as anything other than not found or name too long (T84, `p6_suffix_fails`).
  24. The P6 claim is checked on the build Mac only: two table runs (`SW/`, `Sw/` in libunistring) would fail T84 on a Mac with Fink's root-owned `/sw`; such a Mac fails the bundle step (fails closed). Accepted at round 4 review (N2, guard).
  25. The `.gitleaks.toml` allow-list entry for gnutls' three self-test EC keys applies to the whole repo, not only `packaging/bundled-paths.txt`; each is anchored and matched by a 16-character prefix, so a collision with a real key is negligible (about 36 bits). Accepted at round 4 review (N3, secret).
  26. The suffix walk of 031.01 covers `P6` rows only. Runs `path_classify` passes as `sealed` (no row: `/System/ocui-none`, or a path under `/usr/lib/` or `/System/Library/Frameworks/` with `[A-Za-z0-9._+-]` components) and non-`P6` `keep` rows, including words a `<v>` template matches at build time, are not suffix-checked. A pointer into `/usr/lib/xtmp/evil` gives `tmp/evil`, which is `/tmp/evil` from the Helper's working directory `/`. Follow-up task 031.03 (suffix-walk them in the bundle step). Accepted at 031.01 plan review (F1, domain ruling).

## 8b. Hostile shapes

- Guard: what the root Helper runs. Threat model: a process running as the user getting code run
  as root through openconnect, its libraries or scripts; not a process that is already root (Known
  limit 2). Closed allow-list: the files the root-owned manifest lists, each root:wheel, not
  group/world-writable, a regular file, hash equal. Refused, each a §13 test:
  - a byte flipped in the binary, in a dylib, in the vpnc-script, in the wrapper;
  - an extra dylib dropped into `lib/` (not in the manifest);
  - a manifest-listed file missing;
  - a file replaced by a symlink (to a root-owned file elsewhere, and to a user-owned file);
  - a file owned by the user, or group/world-writable;
  - a directory in the chain owned by the user or group/world-writable;
  - the manifest owned by the user, writable by group/world, or edited to match a planted file
    while user-owned;
  - a manifest entry with `..` or an absolute path;
  - `DYLD_*` in the Helper's environment (cleared by 006's `env_clear`);
  - a run holding a `/` in any section of a bundled Mach-O that is not a `keep` row of its file and not, as a whole, `/System/ocui-none`, a path under `/usr/lib/` or `/System/Library/Frameworks/` (volfs `/.vol/…` after a prefix, in a const array or in code included); a dependency outside the copy and those two prefixes; or a `patch` string left in place (T60b, T61, T72, T74, T82, T84);
  - `--install-openconnect` with any flag but `--test-install-root` (exit 2; T44, T44b).

## 9. Dependencies

- 028 (ad-hoc signing walk), 030 (merged Helper layout).

## 9b. Interactions with merged work

- 005's pinned paths and `verify()`: replaced by the copy check; 005's tests updated (listed in the
  impl log).
- 025's wrapper is bundled, copied and checked the same way.
- 002's `make helper-install`: runs `make bundle-openconnect` as you, then with sudo
  `helper-install.sh install --openconnect-dir target/release/openconnect-bundle`, which runs
  `helper --install-openconnect` with the installed Helper; `--test-version-wait` and the Homebrew
  staging go; the legacy `<id>.openconnect`, `.vpnc-script` and `.vpnc-wrapper` files are removed.
- 017's universal bundle: `check-release.sh` warns when the bundled openconnect's architecture
  differs from the Agent's.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs. The copy step is like
  `dylibbundler`, written as a small testable script.

## 11. QA Notes

- `make release-adhoc`, `make helper-install`, then `brew uninstall openconnect` → connect still
  works from the root-owned copy. `sudo` append a byte to the copied vpnc-script → the next connect
  shows "openconnect unavailable"; reinstall the Helper → works again.
- Plant `<brew>/etc/pkcs11/modules/x.module` naming a module that writes a marker file; connect →
  no marker (Known limit 7; automated by T71).

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] AC 1: load graph resolved, all paths inside the bundle; a planted outside path fails.
- [ ] AC 2: `codesign --verify --strict --deep` passes after `make release-adhoc`.
- [ ] AC 3: Given the install step into a temp root (test prefix), then owners, modes and manifest
      lines match exactly.
- [ ] AC 4 / 8b: one test per refused shape → `CopyInvalid`, nothing spawned (fake filesystem for
      ownership; real files for hashes and symlinks).
- [ ] AC 5: copied openconnect runs with Homebrew hidden and `env_clear`.
- [ ] AC 6: `THIRD-PARTY.md` completeness check; LGPL ADR present.
- [ ] Manifest parser: each malformed shape in Section 8 refused.
- [ ] Error path: check over 5 s → `CopyCheckTimeout`, nothing run.
- [ ] (state, event): Idle / Connect with a valid copy → Starting; Idle / Connect with an invalid
      copy → stays Idle with `OpenconnectUnavailable`; fingerprint probe with an invalid copy →
      refused the same way; Connect while already Starting → unchanged 006 behaviour.
- [ ] Concurrency: two Connect checks racing on the same copy → both read-only, same result.
- [ ] Secret-holding types: N/A — none added.

## 14. Spec Reference Summaries (Pre-fetched)

- §Users and scope / NFR-PLAT-002: wraps openconnect 9.x; now bundled in the app and copied at
  Helper install.
- §Non-functional Security / NFR-SEC-003 (amended A2): fixed command set; openconnect and its
  libraries run only from a root-owned copy checked against a root-owned SHA-256 manifest.
- ADR 0013: no Developer ID; ad-hoc signing; root trust from a root-owned copy and hash manifest.
- app.md: licences outside the allow-list need an ADR (the LGPL ADR here).
