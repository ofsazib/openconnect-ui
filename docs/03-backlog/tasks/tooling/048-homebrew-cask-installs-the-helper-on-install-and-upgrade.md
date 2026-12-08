---
task: "048"
title: "[Desktop] Homebrew cask installs the Helper on install and upgrade"
type: Story
priority: P2
status: In Progress
epic: "none — distribution follow-up (FR-UPD-001)"
parent: ""
depends_on: []
spec_refs: [spec A2, spec A7, §Architecture (helper), §F18, §Non-functional (Packaging)]
adr_refs: [ADR 0013]
fr_refs: [FR-UPD-001, NFR-PKG-001]
security_sensitive: true # changes how the privileged Helper is installed (a root script run by the cask)
data_loss: false
estimate: 3
risk: high # security_sensitive; privileged Helper install path
created: 2026-12-08
---

# 048 — [Desktop] Homebrew cask installs the Helper on install and upgrade

## 1. Objective

Today `brew install` leaves the Helper uninstalled until the app's first launch asks for the
administrator password, and `brew upgrade` removes the old Helper but the new one arrives only at
the next launch (no Tunnel, kill switch off in between). Make the cask install the Helper itself,
so install and upgrade finish with a working Helper. Uninstall already removes it (no change).

## 2. Scope

- **Spec amendment A7** (interface spec v1, Amendments table + the `helper` bullet): "With the
  Homebrew cask, `brew install` and `brew upgrade` install the Helper through the cask's
  postflight as root (sudo prompt in the terminal); the app's first-launch administrator prompt
  stays as the fallback (zip/DMG installs, cask step skipped or failed)." Register: FR-UPD-001,
  NFR-PKG-001 get task 048; one Change log line.
- **Cask template** `packaging/homebrew/openconnect-ui.rb.in`: a `postflight` step, after the
  quarantine removal, that runs
  `{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh <uid>` with `sudo: true`
  and `must_succeed: false`, where `<uid>` is the uid of the user running `brew` (never 0).
  - Runs only when the app is at `#{appdir}/OpenConnect UI.app`; uses the bundle's own
    `install.sh` (no new script, no path or program from outside the bundle).
  - If brew runs as root (uid 0), the step is skipped with a message (the Helper's allowed uid
    must be the real user).
  - On failure or no password (non-interactive `brew upgrade`, sudo refused), the cask prints one
    line: `OpenConnect UI: Helper not installed; the app will ask for your administrator password
    at next launch.` and the install/upgrade still succeeds.
  - On success: `OpenConnect UI: Helper installed.`
- **Upgrade order** is Homebrew's: the old cask's `uninstall` (removes the Helper, pf rules,
  state) runs, then the new app is moved in and postflight reinstalls the Helper.
- **App side:** no change in behaviour — on launch, a Helper present with the matching version
  means no prompt (existing check); verify with a test that a cask-installed Helper
  (installed-by.toml recording `/Applications/OpenConnect UI.app`) is accepted without a prompt.
- **Docs:** README Install / Upgrade lines (and `docs/user-guide.md` if 047 merged first): one
  sudo prompt during `brew install`/`upgrade`; the gap without a Helper is gone; the
  non-interactive fallback.

## 3. Out of Scope

- `SMAppService.daemon` (needs Developer ID + notarization; ADR 0013) — noted as the future path.
- Changes to `install.sh` / `helper-install.sh` checks, uninstall or zap.
- Reconnecting a Tunnel that was up before the upgrade (it drops; the app reconnects per its
  Reconnect policy on next launch as today).

## 4c. Technical Requirements — Desktop

- Design reference: none (packaging); terminal output lines as in Scope, exact wording.
- Menus / windows: none changed.
- Platform code: none in Rust.
- Processes and IPC: the cask runs the bundle's `install.sh` as root via Homebrew's sudo; the
  script already pins PATH, derives every path from its own bundle and refuses outside
  `Contents/Resources/helper` (task 029/034). Its only argument is a decimal uid.
- Stored data: `installed-by.toml` records the app path as today.
- OS states: non-interactive shell (no TTY) → sudo fails → fallback.

## 5. Functional Requirements

- FR-UPD-001 — `brew upgrade` leaves a working Helper (Packaging part).
- NFR-PKG-001 — Helper installed from the bundle by the cask.

## 6. Acceptance Criteria

- (FR-UPD-001) The rendered cask has a `postflight` that runs the bundle's
  `Contents/Resources/helper/install.sh` with `sudo: true`, `must_succeed: false` and exactly one
  argument, a decimal uid ≠ 0 (checked by `release-cask.test.mjs` on the rendered cask, and
  `brew style`/`brew audit --cask` in the existing release checks).
- (FR-UPD-001) On a Mac: `brew install` from the local tap with a password typed → Helper job
  loaded and `ocui`/`agent --ping-helper` answers before the app is opened; first launch shows no
  administrator prompt.
- (FR-UPD-001) `brew upgrade` (interactive) → Helper of the new version answering at the end;
  no prompt at next launch.
- (NFR-PKG-001) Sudo refused / non-interactive → install/upgrade exits 0, prints the fallback
  line, the app prompts at next launch (existing path).
- brew run as root → step skipped, message printed, no Helper installed with uid 0.
- `brew uninstall --cask` unchanged (existing tests pass).

## 8. Edge Cases

- App not in `/Applications` (`--appdir=~/Applications`): the script path follows `appdir`;
  install.sh checks run as today.
- Old Helper still present at postflight (uninstall failed): install.sh replaces it (existing
  install path is idempotent — verify).
- Known limits: the Tunnel up before an upgrade drops; Homebrew background autoupdate gets the
  fallback.

## 8b. Hostile shapes

- Threat model: the cask must not become a way to run anything but the bundle's own install.sh
  as root, nor install a Helper allowing another uid. Not covered: a user who edits their local
  tap (they already have sudo).
- Refused: uid 0, a non-decimal uid, more than one argument (install.sh exits 2 — existing);
  a script path outside `#{appdir}/OpenConnect UI.app/Contents/Resources/helper/`; any value
  from the environment (no ENV read in the cask step).
- Allow-list: exactly the one `system_command` with the fixed executable and one uid argument;
  the cask test fails on any other `sudo: true` command in postflight.

## 9. Dependencies

- None (029, 034 merged). Rebase after 047 if it touched README/user-guide.

## 9b. Interactions with merged work

- `scripts/release/render-cask.mjs` and `release-cask.test.mjs`, `release-tap.test.mjs`,
  `release-local-cask.test.mjs` — extend, don't rewrite.
- `release-install-test` (local tap install test) — must pass with the new step in a
  non-interactive CI run (fallback path).
- The app's Helper presence/version check (task 029) — unchanged.

## 11. QA Notes

- Uninstall, then `brew install --cask ofsazib/tap/openconnect-ui`, type the password; before
  opening the app, `sudo launchctl print system/dev.ofsazib.openconnect-ui.helper`. Open the app:
  no prompt.
- `brew upgrade` to a newer build: Helper version matches the new app, no prompt.
- `brew upgrade` with Ctrl-C at the sudo prompt: upgrade completes, fallback line, prompt at
  launch.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Negative and concurrency

- [ ] Refusals: Given the rendered cask, Then the postflight sudo command's executable is exactly
      the bundle's install.sh and its one argument is a uid ≠ 0; Given brew as root, Then the
      step is skipped.
- [ ] State transitions: not installed → install → Helper present; Helper present (old) →
      upgrade → Helper present (new); sudo refused → fallback line, exit 0.
- [ ] Races: N/A — Homebrew runs uninstall, move and postflight in sequence; no shared state
      written by new code.
- [ ] Secrets: N/A — no secret passes; the password is typed into sudo only.
- [ ] Error paths: install.sh exits non-zero → fallback line, install succeeds.

### Desktop

- [ ] `release-cask.test.mjs`: postflight present, sudo, must_succeed false, uid argument.
- [ ] `brew style` / `brew audit --cask` on the rendered cask pass.
- [ ] `release-install-test` passes non-interactively (fallback).
- [ ] Hand check on a Mac: install, upgrade, sudo refused (QA notes); output in the PR.

## 14. Spec Reference Summaries (Pre-fetched)

- A2: ad-hoc signed app via the tap cask, `brew upgrade`; Helper installed by the app's
  administrator prompt (A7 adds the cask path, keeps this as fallback).
- ADR 0013: ad-hoc signing, no notarization → no SMAppService daemon.
- Task 029: install.sh/uninstall.sh in `Contents/Resources/helper`, installed-by.toml.
