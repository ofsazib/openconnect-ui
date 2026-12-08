---
task: "048"
title: "[Desktop] Homebrew cask installs the Helper on install and upgrade"
type: Story
priority: P2
status: Merged to dev
epic: "none — distribution follow-up (FR-UPD-001)"
parent: ""
depends_on: []
spec_refs:
  [spec A2, spec A7, §Architecture (helper), §F18, §Non-functional (Packaging)]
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
  `{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh` with no argument, `sudo: true` and `must_succeed: false`; install.sh takes the uid from `SUDO_UID`, which sudo sets to the uid of the user running `brew` (helper-install.sh refuses 0).
  - Runs only when the app is at `#{appdir}/OpenConnect UI.app`; uses the bundle's own
    `install.sh` (no new script, no path or program from outside the bundle).
  - Homebrew refuses to run as root; if `SUDO_UID` is 0, helper-install.sh refuses it (exit 2), no Helper is installed and the fallback line prints.
  - On failure or no password (non-interactive `brew install`, sudo refused or three wrong passwords), the cask prints one line: `OpenConnect UI: Helper not installed; the app will ask for your administrator password
at next launch.` and the install still succeeds.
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
- Changes to `helper-install.sh` checks, uninstall or zap (install.sh gains the no-argument `SUDO_UID` mode and uninstall.sh's two hardenings, C1/C2).
- Reconnecting a Tunnel that was up before the upgrade (it drops; the app reconnects per its
  Reconnect policy on next launch as today).

## 4c. Technical Requirements — Desktop

- Design reference: none (packaging); terminal output lines as in Scope, exact wording.
- Menus / windows: none changed.
- Platform code: none in Rust.
- Processes and IPC: the cask runs the bundle's `install.sh` as root via Homebrew's sudo; the
  script already pins PATH, derives every path from its own bundle and refuses outside
  `Contents/Resources/helper` (task 029/034). It takes no argument; the uid comes from `SUDO_UID`.
- Stored data: `installed-by.toml` records the app path as today.
- OS states: non-interactive shell (no TTY) → sudo fails → fallback on `brew install`; `brew upgrade` stops at the old cask's uninstall step (K2).

## 5. Functional Requirements

- FR-UPD-001 — `brew upgrade` leaves a working Helper (Packaging part).
- NFR-PKG-001 — Helper installed from the bundle by the cask.

## 6. Acceptance Criteria

- (FR-UPD-001) The rendered cask has a `postflight` that runs the bundle's
  `Contents/Resources/helper/install.sh` with `sudo: true`, `must_succeed: false` and no argument (uid from `SUDO_UID`) (checked by `release-cask.test.mjs` on the rendered cask, and
  `brew style`/`brew audit --cask` in the existing release checks).
- (FR-UPD-001) On a Mac: `brew install` from the local tap with a password typed → Helper job
  loaded and `ocui`/`agent --ping-helper` answers before the app is opened; first launch shows no
  administrator prompt.
- (FR-UPD-001) `brew upgrade` (interactive) → Helper of the new version answering at the end;
  no prompt at next launch.
- (NFR-PKG-001) Sudo refused / non-interactive `brew install`, or install.sh exits non-zero → install exits 0, prints the fallback line, the app prompts at next launch (existing path).
- `SUDO_UID` of 0 (or not a decimal uid) → install.sh exits 2, fallback line printed, no Helper installed (Homebrew itself refuses to run as root).
- `brew uninstall --cask` unchanged (existing tests pass).

## 8. Edge Cases

- App not in `/Applications` (`--appdir=~/Applications`): the script path follows `appdir`;
  install.sh checks run as today.
- Old Helper still present at postflight (uninstall failed): install.sh replaces it (existing
  install path is idempotent — verify).
- Known limits: the Tunnel up before an upgrade drops; a `brew upgrade` with no TTY fails at the old cask's uninstall step and is rolled back; a user without sudo rights can't `brew install` the cask (zip install still works). Accepted at review r1: a process running as the same user can swap the bundle's install.sh before the cask's sudo step runs (same trust as the app's administrator-prompt path); with `HOMEBREW_SUDO_THROUGH_SUDO_USER` the Helper allows the uid of whoever calls the inner sudo (read in source, not run). The release jobs check the rendered cask in two layers: its Ruby source (Prism, `cask-source-check.rb`: a closed list of DSL calls with literal arguments) before brew loads it, and Homebrew's JSON form (`cask-sudo-check.mjs`: app, postflight, uninstall, zap pinned; no caveats; depends_on only macos). Not covered: a Homebrew release giving an allowed call or pinned value a new root effect; a Ruby other than Homebrew's parsing the file differently from Prism; JSON keys other than those pinned (values of arch, version, sha256, url, name, desc, homepage, livecheck); a user editing their local tap. Accepted at review r2: an empty `variations: {}` passes cask-sudo-check (Homebrew always emits the OS variations, and the source check refuses artifacts inside `on_*`).

## 8b. Hostile shapes

- Threat model: the cask must not become a way to run anything but the bundle's own install.sh
  as root, nor install a Helper allowing another uid. Not covered: a user who edits their local
  tap (they already have sudo).
- Refused: uid 0, a non-decimal uid, more than one argument, or none without `SUDO_UID` (install.sh exits 2);
  a script path outside `#{appdir}/OpenConnect UI.app/Contents/Resources/helper/`; any value
  from the environment (no ENV read in the cask step).
- Allow-list: exactly the one `system_command` with the fixed executable and no argument;
  `cask-source-check.rb` refuses any call, key or node outside its closed list, and `cask-sudo-check.mjs` any root-capable value other than the template's.

## 8c. Rulings (human, 2026-12-08, plan review r1)

- C1+C2 approved: §3 lifted for `install.sh` only. With no argument it takes the uid from
  `SUDO_UID` (0 refused by helper-install.sh) and runs from a clean environment
  (`#!/bin/bash -p`, `env -i`, as uninstall.sh).
- C5 accepted: a user without sudo rights can't `brew install` the cask (zip install still
  works); spec A7 says the cask needs sudo rights to install.
- C6 accepted: AC 4 narrowed to `brew install`; a no-TTY `brew upgrade` fails at the old cask's
  uninstall step and is rolled back (known limit).
- C3, C4, C7, C8 applied as the plan recommends (orchestrator).

## 9. Dependencies

- None (029, 034 merged). Rebase after 047 if it touched README/user-guide.

## 9b. Interactions with merged work

- `scripts/release/render-cask.mjs` and `release-cask.test.mjs`, `release-tap.test.mjs`,
  `release-local-cask.test.mjs` — extend, don't rewrite.
- `release-install-test` (local tap install test) — must pass with the new step in CI. CI runners have passwordless sudo: the postflight installs; the fallback is forced by a planted path.
- The app's Helper presence/version check (task 029) — unchanged.

## 11. QA Notes

- Uninstall, then `brew install --cask ofsazib/tap/openconnect-ui`, type the password; before
  opening the app, `sudo launchctl print system/dev.ofsazib.openconnect-ui.helper`. Open the app:
  no prompt.
- `brew upgrade` to a newer build: Helper version matches the new app, no prompt.
- `brew install` pressing Return at the password prompt three times: install completes, fallback line, prompt at launch. Record what Ctrl-C at the sudo prompt does.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Negative and concurrency

- [ ] Refusals: Given the rendered cask, Then the postflight sudo command's executable is exactly
      the bundle's install.sh and it takes no argument; Given `SUDO_UID` 0 or a non-uid, Then install.sh exits 2 and nothing is installed.
- [ ] State transitions: not installed → install → Helper present; Helper present (old) →
      upgrade → Helper present (new); sudo refused → fallback line, exit 0.
- [ ] Races: N/A — Homebrew runs uninstall, move and postflight in sequence; no shared state
      written by new code.
- [ ] Secrets: N/A — no secret passes; the password is typed into sudo only.
- [ ] Error paths: install.sh exits non-zero → fallback line, install succeeds.

### Desktop

- [ ] `release-cask.test.mjs`: postflight present, sudo, must_succeed false, no argument; `cask-sudo-check` on the rendered cask: the only sudo artifacts are postflight's install.sh and uninstall's uninstall.sh; `cask-source-check.rb` on the rendered cask passes; each refused construct row fails.
- [ ] `brew style` / `brew audit --cask` on the rendered cask pass.
- [ ] `release-install-test` passes in CI (passwordless sudo: Helper installed; fallback forced by a planted path).
- [ ] Hand check on a Mac: install, upgrade, sudo refused (QA notes); output in the PR.

## 14. Spec Reference Summaries (Pre-fetched)

- A2: ad-hoc signed app via the tap cask, `brew upgrade`; Helper installed by the app's
  administrator prompt (A7 adds the cask path, keeps this as fallback).
- ADR 0013: ad-hoc signing, no notarization → no SMAppService daemon.
- Task 029: install.sh/uninstall.sh in `Contents/Resources/helper`, installed-by.toml.
