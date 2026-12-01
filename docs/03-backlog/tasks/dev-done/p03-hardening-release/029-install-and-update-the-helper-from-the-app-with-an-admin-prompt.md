---
task: 029
title: "[Desktop] Install and update the Helper from the app with an admin prompt"
type: Story
priority: P3
status: Merged to dev
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [030, 031, 030.01]
spec_refs: [
    docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md,
    docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md,
  ] # spec §Architecture (helper, amended A2), §Non-functional (Security, Packaging, amended A2); app.md _Privileged helper and IPC_, _Menu-bar app_
adr_refs: [0001, 0012, 0013]
fr_refs: [NFR-PKG-001, NFR-ARCH-001, NFR-SEC-002]
security_sensitive: true # privileged install path; the Helper's allowed UID is set here
data_loss: false
estimate: 5
created: 2026-11-25
---

# 029 — [Desktop] Install and update the Helper from the app with an admin prompt

Rewritten 2026-11-30 (spec amendment A2, ADR 0013): SMAppService is replaced by an in-app
installer, since the app is ad-hoc signed.

## 1. Objective

A user who installs the app (Homebrew cask or a local ad-hoc build) can connect without Terminal:
on first launch, when the Helper is missing, or when its version differs from the app's, the app
offers to install the Helper and runs the bundled install script through the macOS administrator
prompt. Settings can also remove the Helper.

## 2. Scope

- Bundle the install and uninstall scripts (today's `packaging/helper-install.sh`, with 030.01's
  `MachServices` and 031's root-owned openconnect copy and manifest) into
  `Contents/Resources/helper/`, together with the Helper binary already embedded.
- Detection in the Agent: the Helper is "missing" when the XPC connection to `<bundle id>.helper`
  is invalid (no such service), "outdated" when its `Pong` version (after `Hello`) differs from the app's, or `Hello` is refused
  `UnsupportedVersion`; "not responding" for the other client errors (D2, D3); "ok" otherwise.
- Install: the Agent runs the bundled script with root through the standard macOS administrator
  authorization dialog
  (`/usr/bin/osascript -e 'do shell script … with administrator privileges'`, `/bin/bash`, the script
  path and (install) the allowed UID as the shell command's only words, both quoted and validated; Touch ID where macOS offers it
  in that dialog). The script copies the Helper to
  `/Library/PrivilegedHelperTools/<bundle id>.helper` (root-owned; D1), installs the LaunchDaemon plist
  with `--allowed-uid <current user's uid>`, runs
  `helper --install-openconnect <app>/Contents/Helpers/openconnect` (031) and bootstraps the job.
- Update: an outdated Helper triggers the same flow ("Update Helper").
- Remove: Settings → "Remove Helper…" runs the bundled uninstall script the same way (bootout,
  delete plist, Helper, openconnect copy).
- Menus: first-run / missing state shows "Install the Helper to connect" and "Install Helper…";
  outdated shows "Update Helper…"; Connect items are disabled while the Helper is missing or outdated, or while an
  install, update or removal runs.
- README: first launch, the admin prompt, and how to remove the Helper by hand (`sudo` commands).

## 3. Out of Scope

- SMAppService (dropped, ADR 0013); code-signature checks (no team id).
- The Homebrew cask's `uninstall` stanza (034 calls this task's uninstall script).
- Launch at login (021), checked separately in the local test.

## 4c. Technical Requirements — Desktop

- Design reference: follows the tray menu (009) and Settings window (011).
- Menus / windows: tray: status line "Install the Helper to connect" (disabled) + "Install Helper…"
  (missing), "Update Helper…" (outdated), "Installing…" / "Updating…" / "Removing…" (disabled,
  while an op runs), "Helper install failed (exit n)" / "Helper removal failed (exit n)"
  (disabled, after a failed op, cleared by the next request or a healthy check); not responding
  adds no tray item. Settings → Helper row, above the tabs: "Helper: " + status text ("Installed,
  version x", "Not installed", "Outdated (x, app y)", "Outdated (unknown, app y)", "Not
  responding", "Checking…", "Installing…", "Updating…", "Removing…"), buttons "Install…" (not
  installed, not responding) / "Update…" (outdated) / "Remove…" (installed, outdated, not
  responding), all disabled while an op runs; a failed op shows the same note as the tray.
- Platform code: `crates/agent/src/platform/helper_install.rs` runs `/usr/bin/osascript` with a
  fixed argv (no shell string built from user input; the script path comes from the app's own
  bundle and is checked to be inside it, the UID is the current process's `getuid()`); core gets a
  `HelperInstaller` port with a fake.
- Threads: the admin prompt and script run on a worker; the UI shows "Installing…" and stays
  responsive; the result returns to the UI thread as a message.
- Stored data: none new in the user's files; root-owned files as listed in Section 2.
- Processes and IPC: `osascript` child (exit code and stderr mapped: user cancelled, failed, ok);
  after install the Agent reconnects over XPC (030.01).
- OS states: the user cancels the prompt → nothing changes, the item stays; the app quit during
  install → the script finishes as root, the next launch detects the state; a second Agent
  instance → 037 keeps one.
- Accessibility: menu items and Settings buttons reachable by keyboard with labels as above.

## 5. Functional Requirements

- NFR-PKG-001 — Helper part: the app carries the Helper, its plist and install scripts; ad-hoc
  signing only.
- NFR-ARCH-001 — the Helper is a root LaunchDaemon installed by the app.
- NFR-SEC-002 — install part: the installed Helper's allowed UID is the installing user's.

## 6. Acceptance Criteria

1. With no Helper, the tray shows "Install the Helper to connect" and "Install Helper…", and
   Connect items are disabled. (NFR-ARCH-001)
2. "Install Helper…" runs the bundled install script through the administrator prompt with argv
   exactly `[/usr/bin/osascript, -e, <fixed AppleScript with the quoted script path and UID>]`;
   after success the Helper answers over XPC and Connect is enabled. (NFR-ARCH-001, NFR-PKG-001)
3. The installed plist's `--allowed-uid` equals the installing user's UID. (NFR-SEC-002)
4. A Helper whose `Ping` version differs (or whose `Hello` is refused for its protocol version) from the app's shows "Update Helper…", and updating
   replaces the Helper and the openconnect copy. (NFR-PKG-001)
5. "Remove Helper…" leaves no plist, Helper, openconnect copy or job behind. (NFR-ARCH-001)
6. Cancelling the prompt changes nothing and shows no error dialog; a failed script shows the disabled tray
   item and Settings note "Helper install failed (exit <n>)" ("Helper removal failed (exit <n>)"
   for Remove), no dialog and no stderr text. (NFR-PKG-001)
7. The script path is refused unless it resolves (realpath) inside the running app's bundle; no
   other argument reaches `osascript`. (NFR-SEC-002)

## 8. Edge Cases

- App path with spaces or quotes → quoted correctly (test with both).
- Install while a Tunnel is up (update case) → the script boots out the old Helper (Tunnel drops,
  reconnect policy applies) — the dialog text says so.
- Two clicks on "Install Helper…" → the second is ignored while one is running.
- Known limits:
  1. The bundle is user-writable: a process running as the user can change the install script
     before the user approves the prompt; approving runs it as root. Same trust as any installer
     the user runs.
  2. Touch ID in the administrator dialog depends on macOS; a password always works.
  3. A dev build (no team id) checks the peer UID only (030.01 Known limit 2).
  4. The in-app install runs `helper --install-openconnect` on the app's
     `Contents/Helpers/openconnect` as root after the administrator prompt and copies the bytes the
     bundle holds at that moment. A process running as the user that can write the app (a
     user-owned `/Applications` copy under ADR 0013) and changes those files before an update's
     reinstall gets its code run as root; there is no signature to check the source against (031
     Known limit 14).
  5. The admin prompt has no deadline; an install left at the prompt keeps the item `Installing…`
     until it is answered. Quit does not wait for it and does not kill osascript.
  6. A Helper rebuilt with the same version string is `Ok` (no update offered); dev builds
     reinstall with `make helper-install`.
  7. The Reconnect policy driver's own reconnect attempts are not gated by helper health (a
     `Missing` Helper fails them anyway; an `Outdated` one with the same protocol serves them).
  8. `do shell script` runs its command with `/bin/sh`; that command is `/bin/bash <script> [uid]`,
     so `helper-install.sh` and the wrappers keep to bash 3.2 syntax (macOS `/bin/bash`); the SC
     tests run them with `/bin/bash`.
  9. The cancel mapping reads osascript's `(-128)` error number from its stderr's last line
     (osascript's documented error format); a localized or changed format maps a cancel to
     `Failed(1)` (the user sees `Helper install failed (exit 1)`, nothing else changes).
  10. While the app's first Helper check has not answered, Connect follows only the existing link rules: a launch connect, a hotkey press or a click in that window reaches an outdated Helper that still speaks the protocol (it serves the Tunnel, as in item 7); a missing Helper refuses it.
  11. The app is the main bundle the running Agent was started from: a process running as the user that starts an Agent from another app gets that app's install script offered to the administrator prompt (the same trust as item 1).

## 8b. Hostile shapes

- Guard: what reaches the root install. Threat model: argument injection into the admin-run
  command through the app path or UID; not a modified bundle approved by the user (Known limit 1).
  Closed allow-list: the bundled script path inside the app (realpath-checked) and the numeric UID
  of the current process. Refused, each a §13 test: a script path outside the bundle (symlink out,
  `..`); an app path containing `'`, `"`, `\`, `$(`, a newline (quoted, not interpreted); a
  non-numeric UID (not possible from `getuid()`, but the builder refuses it).

## 9. Dependencies

- 030 (Helper layout), 030.01 (XPC service and `MachServices`), 031 (openconnect copy and
  manifest).

## 9b. Interactions with merged work

- 002's `packaging/helper-install.sh`: becomes the bundled script; `make helper-install` calls the
  same script (one install path).
- 009 tray menu and 011 Settings: new items and Helper row; existing menu tests updated.
- 032 kill switch: "Remove Helper…" leaves the kill switch alone until the removal runs; the
  uninstall script releases it after bootout (`release_kill_switch`), so a cancelled or refused Remove, or one that fails before the bootout, leaves the kill switch as it was (AC 6). Supersedes the "first sends `KillSwitchOff`" note from
  032's hand-off (029 round 1 security F1).
- 023 trusted networks: no interaction beyond Connect being disabled while the Helper is missing.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs (for example
  `AuthorizationServices` with a helper tool), provided argv stays fixed and the prompt is the
  system one.

## 11. QA Notes

- Fresh Mac account: install the app, launch → "Install Helper…" → admin prompt → connect works.
- Cancel the prompt → nothing changes. Install an app with a newer Helper → "Update Helper…".
- Remove Helper → `launchctl print system/<bundle id>.helper` fails; files gone.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] AC 1: Given the fake reports "missing", then the menu items and disabled Connect match.
- [ ] AC 2: Given "Install Helper…", then the fake installer receives exactly the fixed argv;
      after "ok" the menu enables Connect.
- [ ] AC 3: the generated plist's `--allowed-uid` equals `getuid()` (script test in a temp
      prefix).
- [ ] AC 4: Given `Hello` version mismatch, then "Update Helper…"; the update path replaces files
      (temp prefix).
- [ ] AC 5: uninstall leaves nothing (temp prefix).
- [ ] AC 6: user-cancel exit maps to no dialog; failure maps to the message without stderr paths.
- [ ] AC 7 / 8b: one test per refused shape (path outside bundle, symlink out, `..`, each special
      character quoted).
- [ ] (state, event): missing / Install → Installing → ok; Installing / Install (second click,
      already pending) → ignored; ok / version mismatch → outdated; outdated / Update → ok;
      ok / Remove → missing; Installing / cancelled → missing.
- [ ] Concurrency: install requested from tray and Settings at once → one run.
- [ ] UI thread never blocked: a stalled installer fake keeps the tray responsive.
- [ ] Secret-holding types: N/A — none added; no secret in argv, env or logs.

## 14. Spec Reference Summaries (Pre-fetched)

- §Architecture (amended A2): the Helper is installed and updated by the app on first launch
  through the administrator prompt.
- §Non-functional Packaging (amended A2): `.app` with embedded Helper and plist; ad-hoc signing.
- NFR-SEC-002: XPC Mach service; peer UID checked on every message (030.01).
- ADR 0013: ad-hoc signing, Homebrew tap, in-app Helper install, root-owned openconnect copy.
