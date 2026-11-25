---
task: 005
title: [Desktop] openconnect argument builder and pinned root-owned openconnect
type: Story
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [001, 002]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Architecture (core: openconnect argument builder), §Users and scope, §F5 (reconnect-timeout), §Non-functional (Security); tech §6; app.md _Privileged helper and IPC_, _Processes_
adr_refs: [0001]
fr_refs: [NFR-SEC-003, NFR-PLAT-002, FR-RECON-001]
security_sensitive: true # guard: the closed argv list and the pinned, verified binary the root Helper will run
data_loss: false
estimate: 3
created: 2026-11-25
---

# 005 — [Desktop] openconnect argument builder and pinned root-owned openconnect

## 1. Objective

Decide exactly what the root Helper will run and with which arguments: a root-owned copy of
openconnect and its vpnc-script, checked before every use, and argv built only from a validated
Profile through a closed list of flags. This settles spec gap 7 and closes the path where a
process running as the user could swap the binary the root Helper runs.

## 2. Scope

- `ocui-core::openconnect::args`: `build(profile: &ProfileFields, auth: AuthInput) -> Vec<OsString>`
  (001's validated fields; a `Profile` passes `profile.fields()`) with the closed flag list:
  `--protocol=<p>`, `--user=<username>`, `--authgroup=<g>` (if set), `--passwd-on-stdin` or
  `--cookie-on-stdin` (by `AuthInput::Password | Cookie`), `--non-inter`,
  `--servercert=<pin-sha256:…>` (if set), `--reconnect-timeout=<n>` (if set),
  `--script=<root-owned vpnc-script path>`, then `--`, then the server URL.
- `ocui-core::openconnect::paths`: the two pinned paths, derived from the bundle id:
  `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.openconnect` and
  `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.vpnc-script`.
- Helper `platform/openconnect`: `verify()` checks both pinned files before use — `lstat`
  regular file (not a symlink), owner root, not group- or world-writable, no extended ACL entry, parent
  directory root-owned, not group/world-writable and without an ACL entry; then runs the binary with `--version` (no shell, 5 s
  deadline) and requires `OpenConnect version v9.x`. Returns a typed `Verified` handle; the only
  way to spawn openconnect (006) is through that handle.
- `packaging/helper-install.sh` (from 002) extended: resolve `command -v openconnect`, which must be
  `/opt/homebrew/bin/openconnect` or `/usr/local/bin/openconnect` (Homebrew), to its real file
  under `<prefix>/Cellar/openconnect/`, copy it and `<prefix>/etc/vpnc/vpnc-script` (prefix =
  `/opt/homebrew` or `/usr/local`, the one the hit is in), staged in a private temp dir and
  version-checked there, to the pinned paths (root:wheel 0755), refuse (exit 2) in each case AC8 lists; uninstall removes
  both (added to its closed list).

## 3. Out of Scope

- Spawning openconnect, stdin writing, teardown (006).
- Session cookie capture (008); Server fingerprint first-connect flow (013).
- Signing the copied binary; copying Homebrew's dylibs (Known limit 1).
- Protocol-specific flags beyond the list (P2 tasks add theirs through this builder).

## 4c. Technical Requirements — Desktop

- Design reference: none; no window or menu.
- Menus / windows: [N/A]
- Platform code: `lstat`/permissions checks and running `--version` in the Helper's
  `platform/openconnect`; argv building is pure `ocui-core`.
- Threads: `verify()` is called by the Helper's async runtime off the accept loop (006); the
  `--version` run has a 5 s deadline.
- Stored data: the two root-owned files above. No secrets in argv: the password or cookie is
  never an argument (it goes on stdin in 006).
- Processes and IPC: none spawned for real yet except `openconnect --version` during `verify()`;
  no new IPC message.
- OS states: `brew upgrade openconnect` doesn't change the pinned copy, but once the old keg is
  removed the copy fails `verify()` (`VersionExit`) until `make helper-install` is re-run (Known
  limit 3); the pinned copy deleted → `verify()` returns `Missing`.
- Accessibility: [N/A]

## 5. Functional Requirements

- NFR-SEC-003 — path part: the openconnect path is pinned and verified before use; argv carries
  only validated Profile fields through a closed flag list. (The Helper's command handling is
  006.)
- NFR-PLAT-002 — full for the binary: the app wraps the installed openconnect v9.x and supports
  the protocols `anyconnect`, `gp`, `pulse`, `nc`, `f5`, `fortinet`, `array` via `--protocol`.
- FR-RECON-001 — full: a Profile's `reconnect_timeout_secs` becomes `--reconnect-timeout`, so
  openconnect handles short drops itself (openconnect's default applies when unset).

## 6. Acceptance Criteria

- `build` emits only flags from the closed list in §2, in that order, with `--` before the server
  URL; a test enumerates every Profile field combination and asserts no other token appears
  (NFR-SEC-003).
- The password or cookie is never in the returned argv; `AuthInput` carries only which stdin flag
  to use (NFR-SEC-003).
- Each protocol in the closed list maps to its `--protocol=` value; the builder can't produce
  another (it takes the `Protocol` enum from 001) (NFR-PLAT-002).
- `reconnect_timeout_secs = 60` yields `--reconnect-timeout=60`; unset yields no flag
  (FR-RECON-001).
- `--script=` is always the pinned vpnc-script path; the server URL is the normalized `https://…`
  from 001 (NFR-SEC-003).
- `verify()` refuses (typed error, nothing run) each of: missing file, a symlink, a directory,
  owner not root, group- or world-writable file, a file or parent directory carrying any extended ACL
  entry, parent directory not root-owned or writable by others; refuses a `--version` that isn't `v9.x` or exceeds 5 s (NFR-SEC-003).
- The only constructor of the spawn handle is `verify()` (by construction; 006 can't spawn an
  unverified path) (NFR-SEC-003).
- `helper-install` copies both files to the pinned paths with root:wheel 0755, refuses (exit 2),
  changing nothing, when openconnect is not found on `PATH`, is not
  `/opt/homebrew/bin/openconnect` or `/usr/local/bin/openconnect`, its real file is not a regular
  executable under `<prefix>/Cellar/openconnect/`, its `--version` fails, takes over 5 s or isn't
  v9.x, or `<prefix>/etc/vpnc/vpnc-script` is missing or not a regular file, and `helper-uninstall` removes both (NFR-PLAT-002).

## 8. Edge Cases

- Profile without auth group, fingerprint or timeout → those flags absent, order otherwise fixed.
- Username or auth group that would look like a flag can't occur (001 refuses a leading `-`);
  the builder still passes them as `--user=<v>` (one token), never as two tokens.
- Server URL with a path and port → passed as one token after `--`.
- openconnect v10.0 → refused until the version rule is widened (Known limit 2).
- `--version` prints extra lines → only the first line is parsed; it runs with a cleared
  environment (C locale), and a first line that isn't `OpenConnect version v9.N` (localized or
  otherwise) is refused.
- Intel Mac: install resolves `/usr/local/bin/openconnect` the same way.
- Known limits:
  1. The pinned binary still loads Homebrew's dylibs (libopenconnect from its versioned
     `Cellar/openconnect/<v>/lib`, GnuTLS etc.) from user-writable paths; a
     process running as the user could swap one. Closing that (bundling or signing the
     libraries) is P3.
  2. Only openconnect v9.x is accepted.
  3. After `brew upgrade openconnect`, the pinned copy is unchanged; once Homebrew removes the
     old keg (its default cleanup) or after `brew uninstall openconnect`, the copy can't load its
     libopenconnect and `verify()` refuses (`VersionExit`) until `make helper-install` is re-run.
  4. Install finds openconnect through the `PATH` that `sudo` passes; a sudoers `secure_path`
     without the Homebrew `bin` makes install refuse (exit 2, "not found on PATH").
  5. `verify()` checks each pinned file and its parent directory only, not `/Library` or `/`
     above it (both root-owned on a stock macOS).
  6. Task 025 will swap `--script=` for its wrapper; this builder pins the vpnc-script only.
  7. `helper-install.sh` runs `cp`, `chmod`, `mv`, `plutil`, `launchctl` and the other tools it
     calls through the caller's `PATH` while root (002 behaviour); a user-writable `PATH` entry
     before `/bin` could shadow them. Follow-up Bug.
  8. The install's `--version` check runs the staged copy as root (same trust as the Helper
     running it later).
  9. The socket dir `/var/run/<id>` (002) is made by the Helper and not checked for ACLs; an
     inherited one needs an ACL on root-owned `/var/run`.
  10. Install leaves existing parent dirs (`/Library/PrivilegedHelperTools`, `LaunchDaemons`,
      `Logs`) as they are; an ACL there is refused by `verify()` for the pinned copies (PrivilegedHelperTools; the
      Helper binary there is not checked) or not
      checked (LaunchDaemons, Logs: need root to set).
  11. `verify()` sends SIGKILL to the `--version` child's process group after reaping the child;
      if the group is empty and its id is reused within microseconds the signal could reach an
      unrelated group (needs a full pid wrap). 006 moves to `waitid(WEXITED|WNOWAIT)`, kill the
      group, then reap.

## 8b. Hostile shapes

- Guard 1, argv closed list. Threat model: a Profile value turning into an extra openconnect
  option (`--script`, `--setuid`, `-s`, `--config`), or a secret in argv visible in `ps`. Allow-
  list: the flags in §2 only, each value one token. Refused / neutralized shapes, each a §13
  test: username `--script=/tmp/x` (refused at 001; here a test that even an unvalidated value
  stays inside `--user=`), server URL `-s /tmp/x` (refused at 001; `--` keeps it positional),
  auth group with a space, an `AuthInput` with no password flag; a test that the argv never
  contains the planted password.
- Guard 2, pinned binary. Threat model: a user-writable openconnect or vpnc-script run as root.
  Allow-list: the two pinned files with the checks in §6. Refused shapes, each a §13 test: a
  symlink at the pinned path to `/bin/sh`; a hard-linked copy owned by the user; mode 0775;
  mode 0757; parent directory mode 0777; a file ACL `everyone allow write`; a parent ACL
  `everyone allow add_file,delete_child`; a `--version` script that sleeps 10 s; one that prints
  `v8.20`; a binary that prints nothing.

## 9. Dependencies

- 001 (Profile, `Protocol`, `ServerUrl`, fingerprint types), 002 (install/uninstall script,
  `/Library/PrivilegedHelperTools` layout).

## 9b. Interactions with merged work

- 002's install script: adds two copies and two uninstall paths; its existing tests (stub
  `launchctl`, `--prefix`) gain rows for them, and the uninstall closed-list test still shows no
  other path removed.
- 001's validated types are the builder's only inputs (no `&str` entry point).
- 003's `capture_logs()`: `verify()` errors log the reason, not file contents.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `verify()` checks with `std::os::unix::fs::MetadataExt` (`uid`, `mode`) on `symlink_metadata`;
  run `--version` with `std::process::Command` (no shell), `env_clear()` plus a fixed `PATH`.
- Tests for the root-owned checks use a temp dir and assert the "owner not root" refusal (tests
  don't run as root); the positive root-owned case is a QA step and an injected-owner test.

## 11. QA Notes

- After `make helper-install`: `ls -l /Library/PrivilegedHelperTools/` shows both copies
  root:wheel 0755; `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.openconnect
--version` prints v9.x.
- `brew uninstall openconnect` then `make helper-install` → refuses with a clear message.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] Given every combination of optional Profile fields and both `AuthInput` kinds, then argv
      matches the expected token list exactly (table test) and has `--` right before the URL.
- [ ] Given each protocol, then `--protocol=<value>` is correct.
- [ ] Given a planted password in the Profile's surroundings, then it never appears in argv.
- [ ] Given each Guard 1 shape in §8b, then it stays one `--flag=value` token or after `--`.
- [ ] Given each Guard 2 shape in §8b (temp dir, injected owner/mode), then `verify()` refuses
      with the matching typed error and does not run the file (proved by a marker the planted
      script would write).
- [ ] Given a fake openconnect printing `OpenConnect version v9.21`, then `verify()` returns the
      handle; `v8.20`, `v10.0`, empty output, 10 s sleep → refused.
- [ ] Given the install script with `--prefix` and a fake `openconnect` on `PATH`, then both
      copies land with 0755 and uninstall removes them (and nothing else).
- [ ] Given no openconnect on `PATH` / a v8 fake, then install exits 2 and changes nothing.
- [ ] Core builder tested without macOS; Helper checks tested with temp dirs; root-owned
      positive case is a QA step.
- [ ] UI thread, OS states: N/A — Helper-side and pure code.

## 14. Spec Reference Summaries (Pre-fetched)

- §Architecture: `core` holds the openconnect argument builder; the Helper is the only component
  that runs openconnect; secrets go to openconnect on stdin (`--passwd-on-stdin` /
  `--cookie-on-stdin`), never argv.
- §Users and scope / NFR-PLAT-002: wraps installed openconnect (Homebrew, v9.x); protocols
  `anyconnect`, `gp`, `pulse`, `nc`, `f5`, `fortinet`, `array`.
- §F5: openconnect's own `--reconnect-timeout` handles short drops.
- §Non-functional / NFR-SEC-003: the Helper accepts only its fixed command set with validated
  Profile fields; openconnect path pinned and verified.
- app.md: processes started with an argument list, never through a shell.
- Register gap 7 is settled here: one pinned, root-owned copy under
  `/Library/PrivilegedHelperTools/`, made at install from Homebrew on either architecture.
