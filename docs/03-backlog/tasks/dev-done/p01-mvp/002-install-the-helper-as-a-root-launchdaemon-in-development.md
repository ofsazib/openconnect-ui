---
task: 002
title: [Desktop] Install the Helper as a root LaunchDaemon in development
type: Story
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [000.01]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Architecture, §Non-functional (Security, Reliability); tech §2, §6; app.md _Privileged helper and IPC_
adr_refs: [0001]
fr_refs: [NFR-ARCH-001, NFR-SEC-002]
security_sensitive: true # privileged Helper install and its socket guard (ownership, mode, peer UID)
data_loss: true # helper-uninstall removes root-owned files; it must remove only its own fixed paths
estimate: 5
created: 2026-11-25
---

# 002 — [Desktop] Install the Helper as a root LaunchDaemon in development

## 1. Objective

Run the Helper the way the architecture requires — as a root LaunchDaemon that keeps running when
the Agent quits — on a development Mac, before Developer ID signing exists. This settles spec gap
3 (dev install) and makes the socket reachable by exactly one user.

## 2. Scope

- `make helper-install` / `make helper-uninstall` (human-run; they use `sudo`), backed by
  `packaging/helper-install.sh`. `make helper-install` builds the Helper (release) as the
  invoking user, then runs the script under `sudo`, which:
  - copies it to
    `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.helper` (root:wheel 0755);
  - writes `/Library/LaunchDaemons/dev.ofsazib.openconnect-ui.helper.plist` (root:wheel 0644):
    Label `dev.ofsazib.openconnect-ui.helper`, ProgramArguments = the Helper path plus
    `--allowed-uid <installing user's uid>`, RunAtLoad true, KeepAlive true, stdout/stderr to
    `/Library/Logs/dev.ofsazib.openconnect-ui/helper.log`;
  - validates the plist (`plutil -lint`), then `launchctl bootstrap system <plist>`;
  - is idempotent: a reinstall boots out the old job first and replaces the files.
- Uninstall: `launchctl bootout system/dev.ofsazib.openconnect-ui.helper`, then removes exactly
  the binary, the plist and the socket directory (closed list), and nothing else.
- Helper changes: at start, when no `--socket` is given, create
  `/var/run/dev.ofsazib.openconnect-ui/` (root:wheel 0755, refusing an existing path that isn't a
  directory owned by the Helper's effective uid, which is root under launchd), bind the socket, then `chown` it
  to the allowed UID with mode 0600. The peer UID check is unchanged.
- The script's options: `--bundle-id <id>` (both subcommands; `make` passes
  `[workspace.metadata.app] bundle-id`), `--helper-bin <absolute path>` (install; `make` passes
  `target/release/helper`), and `--prefix <dir>` and `--dry-run`, so the logic is tested without
  root.
- README: install, uninstall, how to check it's running (`launchctl print`), where the log is.
- Doc fix: `docs/01-technical-specs/07-coding-standards/app.md` _Privileged helper and IPC_ says
  the socket is owned by the allowed user with mode 0600 in a root:wheel 0755 directory (in place
  of "mode `0600`/`0660` with a dedicated group").

## 3. Out of Scope

- `SMAppService`, signing and notarization (P3); code-signature peer check (P3, task doc
  000.01 Known limit 1).
- The Agent installing the Helper or prompting for admin rights.
- Helper `Connect` / `Disconnect` / `Status` (006); openconnect path pinning (005).
- A dedicated group for the socket (the socket is owned by the allowed user instead).

## 4c. Technical Requirements — Desktop

- Design reference: none; no window or menu.
- Menus / windows: [N/A — command line only]
- Platform code: `launchctl bootstrap/bootout/print`, `plutil -lint`, `chown`/`chmod` in the
  script; in the Helper, `std::os::unix::fs` (`chown`, permissions) and `lstat` checks, behind
  its `platform/` module.
- Threads: [N/A — the Helper's accept loop is unchanged]
- Stored data: the binary, plist, socket directory and log file listed in §2, with the owners and
  modes there. No secrets anywhere; the plist carries only a path and a uid.
- Processes and IPC: launchd starts the Helper as root. The socket is
  `/var/run/dev.ofsazib.openconnect-ui/helper.sock`, owner = allowed UID, mode 0600, in a
  root:wheel 0755 directory. The peer UID check on every connection is unchanged (PeerRejected
  before any read). No new IPC message.
- OS states: reboot (`/var/run` is cleared; the Helper recreates its directory); Helper crash
  (KeepAlive restarts it; the stale-socket rule from 000.01 replaces a dead socket); Agent quits
  (Helper keeps running); user logs out (Helper keeps running, allowed UID unchanged).
- Accessibility: [N/A]

## 5. Functional Requirements

- NFR-ARCH-001 — Helper part: the Helper runs as a root LaunchDaemon, separate from the Agent,
  and keeps running when the Agent quits. (The `agent`/`helper`/`core` split already exists from
  000.01.)
- NFR-SEC-002 — dev-build part: the socket sits in a root-owned directory, is reachable only by
  the allowed user (owner, 0600), and the peer UID is checked on every connection. The code
  signature check is P3.

## 6. Acceptance Criteria

- After `make helper-install`, `launchctl print system/dev.ofsazib.openconnect-ui.helper` shows
  the job running as root, and `agent --ping-helper` (no `--socket`) gets Pong (NFR-ARCH-001).
- The installed files have exactly the paths, owners and modes in §2; the plist passes
  `plutil -lint` and its ProgramArguments are exactly the Helper path, `--allowed-uid` and the
  installing user's uid (NFR-ARCH-001).
- The socket is owned by the allowed UID, mode 0600, in a root:wheel 0755 directory; a peer with
  another UID gets PeerRejected before anything is read (NFR-SEC-002).
- On the default socket path (no `--socket`), the Helper refuses to start (exit 1, nothing bound)
  when the socket directory path exists as a symlink, a file, or a directory not owned by root
  (the Helper's effective uid; root under launchd) (NFR-SEC-002).
- Quitting or killing the Agent leaves the Helper running; killing the Helper makes launchd
  restart it, and Ping works again (NFR-ARCH-001).
- `make helper-install` twice in a row ends in the same state as once (idempotent).
- `make helper-uninstall` boots out the job and removes exactly the binary, the plist and the
  socket directory; it removes nothing else (closed list in the script, each path built by one
  function from the validated `--bundle-id` and `--prefix`); running it when nothing is installed exits 0 (NFR-ARCH-001).
- The script refuses (exit 2, nothing changed) an unknown option, a `--prefix` that is relative
  or contains `..`, and a run as root without `SUDO_UID` (it can't tell whose uid to allow).
- With `--prefix <tmp>` and a stub `launchctl` on `PATH`, install and uninstall produce and remove
  the same tree under `<tmp>` and call `launchctl` with exactly the expected arguments (tested
  without root).

## 8. Edge Cases

- Reinstall after a rebuild: the old job is booted out before files are replaced.
- Install when the plist exists but the job isn't loaded, and vice versa → converges.
- `/var/run/dev.ofsazib.openconnect-ui/` left by an older run with the wrong mode → the Helper
  fixes the mode if root-owned, refuses if not.
- Allowed UID of a user that no longer exists → the Helper still starts; nobody can connect.
- Uninstall while the Agent is connected → the Agent's next ping fails with Unreachable.
- Known limits:
  1. Install and uninstall need `sudo` and are run by a human; agents test them only through
     `--prefix`/`--dry-run` and a stub `launchctl`. The root end-to-end checks are QA steps.
  2. The allowed UID is fixed at install; another user on the same Mac needs a reinstall.
  3. The Helper binary is not code-signed and the peer check is UID-only until P3.
  4. Guard 2 covers the default socket path only; with an explicit `--socket` the directory is
     neither created, checked nor chmod'ed (000.01 rules).
  5. `/var/run` is `root:daemon 0775`: a `daemon`-group process could rename `/var/run/<id>` after
     the post-bind check; not covered.
  6. The bootout wait is bounded at 20 × 0.25 s; a job slower to exit makes install exit 1
     (rerun).
  7. Two installs running at once are not serialized.
  8. The bundle id is read by both `bundle.sh` and `bundle-id.sh` (same `cargo metadata` query).
  9. `make helper-install` copies `target/release/helper`; a `CARGO_TARGET_DIR` override is not
     followed.
  10. Uninstall leaves the log directory and file; the log is not rotated (task 003).
  11. Guard 2 does not inspect ACLs or file flags on the socket directory (setting them needs
      root). (plan review N1, accepted)
  12. A root run with `--prefix` calls the real `launchctl` against the real job label, so it
      boots out an installed Helper; a sudoer's choice. (plan review N2, accepted)
  13. The script checks only the last path component for a symlink; a symlinked parent under a
      caller-chosen `--prefix` is followed (on a real install the parents are root-owned system
      paths). (security review N1, accepted)
  14. A pre-planted `/Library/Logs/<id>/helper.log` symlink is kept, and launchd follows it as
      root; planting it needs root. (security review N2, accepted)
  15. `bind` sets the socket mode by path, which follows a symlink; inside the root-owned 0755
      directory only the Known limit 5 rename reaches it. (security review N3, accepted)
  16. The allowed user owns the socket file and could widen its mode; the peer UID check still
      refuses every other uid (code running as the allowed user is P3). (review N1, accepted)
  17. A checkout path with a character outside `A-Za-z0-9._-` (e.g. a space) makes
      `make helper-install` exit 2. (security review N5 / review N2, accepted)

## 8b. Hostile shapes

- Guard 1, socket reachability. Threat model: another local user (or a process running as
  another UID) must not talk to the root Helper; it does not protect against code running as
  the allowed user (that is the P3 code-signature check). Allow-list: a peer whose UID equals
  `--allowed-uid`. Refused: another UID (PeerRejected before read); root connecting is also not
  the allowed UID → refused (install refuses allowed uid 0).
- Guard 2, socket directory (default socket path only; an explicit `--socket` keeps the 000.01
  rules, Known limit 4). Threat model: a pre-planted path under `/var/run` redirecting the socket.
  Allow-list: absent (then created 0755) or a directory owned by the Helper's effective uid (root
  under launchd; its mode is set to 0755 and, when root, its group to wheel). Refused: a symlink at the directory path, a symlink to `/tmp`, a regular file, a
  directory owned by a non-root user, a directory with mode 0777 owned by another user.
- Guard 3, uninstall's delete list (data_loss). Must never remove: anything outside the three
  paths; `/Library/LaunchDaemons` or `/Library/PrivilegedHelperTools` themselves; another
  vendor's plist; a path built from an empty or `/`-containing variable. Attacks tried:
  `BUNDLE_ID` empty, `--prefix /`, `--prefix ../x`, a symlink at the binary path pointing at
  `/usr/bin/true` (unlinked, not followed).
- Guard 4, install inputs. Refused: run as plain root (`SUDO_UID` unset), `SUDO_UID=0`,
  `SUDO_UID=4294967295` (`(uid_t)-1`, which chown ignores), a non-numeric `SUDO_UID`, an unknown
  option. The Helper also refuses `--allowed-uid 4294967295` (exit 1).

## 9. Dependencies

- 000.01 (Helper binary, socket guards, `--allowed-uid`, `SocketPath::production()`).

## 9b. Interactions with merged work

- Helper `server/` bind path and the stale-socket rule (000.01): the new chown happens after
  bind and before accept; checked by a test that a client of the allowed UID connects and the
  stale-socket table still passes.
- Helper CLI (`--allowed-uid`, `--socket`): unchanged flags; the plist uses them.
- `packaging/bundle.sh` embeds the Helper in the `.app`; install uses the release build, not the
  bundle (checked: install works without `make bundle`).
- `deny.toml`/semgrep: the script is scanned by `make security`.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- Write the plist with `plutil -create` / `-insert` like `bundle.sh` does, not by string
  templating.
- Paths come from one function of the bundle id (`[workspace.metadata.app] bundle-id`).

## 11. QA Notes

- On a dev Mac: `make helper-install` (enter your password), `launchctl print
system/dev.ofsazib.openconnect-ui.helper`, `ls -ld /var/run/dev.ofsazib.openconnect-ui` (→ `drwxr-xr-x root wheel`), `ls -l /var/run/dev.ofsazib.openconnect-ui/` (→ `helper.sock` owned by you, `srw-------`),
  `agent --ping-helper` → Pong.
- `sudo -u nobody …` (or a second user) connecting → refused.
- `sudo kill <helper pid>` → restarted, Ping works. Reboot → running, Ping works.
- `make helper-uninstall` → the three paths are gone; `/Library/LaunchDaemons` and
  `/Library/PrivilegedHelperTools` still exist with their other contents.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given `--prefix <tmp>` and a stub `launchctl`, when install runs, then the tree under
      `<tmp>` has the binary, plist and log dir with the stated modes, the plist lints, its
      ProgramArguments are exact, and `launchctl` got `bootstrap system <plist>`.
- [ ] Given that state, when install runs again, then `bootout` precedes `bootstrap` and the tree
      is identical (idempotent).
- [ ] Given that state, when uninstall runs, then exactly the three paths are removed and sibling
      files planted in the same directories remain.
- [ ] Given nothing installed, when uninstall runs, then exit 0 and no `rm` of other paths.
- [ ] Given each refused input in §8b Guard 3 and 4, then exit 2 and the tree is unchanged.
- [ ] Given each socket-directory shape in §8b Guard 2, when the Helper starts, then exit 1 and
      nothing is bound (Helper test with a temp root standing in for `/var/run`).
- [ ] Given the Helper bound the socket, then the socket's owner is the allowed UID and mode 0600
      (as non-root the chown is to the test's own uid; the root case is a QA step).
- [ ] Given a peer of another UID, then PeerRejected before read (existing table still passes).
- [ ] Root end-to-end (install, ping, kill → restart, reboot, uninstall): QA steps in §11, not
      run by agents (Known limit 1).
- [ ] UI thread: N/A — no UI. Secrets: none in the plist, script or log (a test checks the plist
      holds only the path and uid arguments).

## 14. Spec Reference Summaries (Pre-fetched)

- §Architecture: the Helper is a root LaunchDaemon, the only component that runs openconnect,
  takes commands over a Unix socket, checks the peer's UID (and code signature), never touches
  the Keychain; installed via `SMAppService` or an admin-prompt installer in dev builds.
- §Non-functional: socket root-owned with restricted mode, peer check on every connection;
  Helper survives Agent crashes.
- app.md _Privileged helper and IPC_: socket in a root-owned directory; uid check via
  `getpeereid`; production path `/var/run/<bundle id>/helper.sock`.
- ADR 0001: dev builds use an admin-prompt installer; every root capability widens the fixed
  command set with refusal tests.
- Register gap 3 is settled here: dev install is `make helper-install` (human, sudo); SMAppService
  in P3.
