---
task: 055
title: "[Desktop] .deb package and Linux release job"
type: Task
priority: P2
status: Ready
epic: Linux support
parent:
depends_on: [052, 053, 054]
spec_refs: [A8, A2, §Non-functional (Packaging)]
adr_refs: [0013, ADR from task 050]
fr_refs: [NFR-PKG-002, NFR-PLAT-004]
security_sensitive: true # installs and enables a root service
data_loss: false
estimate: 3
risk: high # installs a privileged Helper
created: 2026-12-10
---

# 055 — [Desktop] .deb package and Linux release job

## 1. Objective

Build an amd64 `.deb` with `cargo-deb` that installs the Agent, the Helper and its systemd unit,
and attach it to each GitHub release from a separate job that can never block the macOS release.

## 2. Scope

- `cargo-deb` metadata: package `openconnect-ui`; Depends `openconnect, libayatana-appindicator3-1,
  libsecret-1-0, libgtk-3-0`; files: `/usr/bin/openconnect-ui` (Agent), `/usr/libexec/openconnect-ui/helper`,
  `/usr/lib/systemd/system/openconnect-ui-helper.service`, `.desktop` file and icons, XDG autostart not included.
- Maintainer scripts: postinst writes `/etc/openconnect-ui/helper.toml` with the installing user
  (`SUDO_UID`; if unset, refuse with "Install with sudo from your own account.") then
  `systemctl daemon-reload && enable --now`; prerm `stop` + `disable`; postrm purge removes `/etc/openconnect-ui`.
- `release.yml`: new `linux-deb` job on `ubuntu-24.04` that builds the `.deb` and uploads it to
  the same release. The macOS publish step does not `needs:` it.
- README: install steps `sudo apt install ./openconnect-ui_<ver>_amd64.deb`, uninstall, and the GNOME tray note.
- `lintian` clean (errors) on the package.

## 3. Out of Scope

- apt repository (056). arm64. Signing the `.deb` itself.

## 4c. Technical Requirements — Desktop

- Design reference: none (no UI change).
- Platform code: none new.
- Stored data: `/etc/openconnect-ui/helper.toml` (root 0644, served uid only).
- Processes and IPC: systemd unit from 053.
- OS states: upgrade while a Tunnel is up: prerm stops the Helper (Tunnel drops), postinst starts it; the Agent's Reconnect policy reconnects.
- Accessibility: N/A.

## 5. Functional Requirements

- NFR-PKG-002 — full.
- NFR-PLAT-004 — no-regression part.

## 6. Acceptance Criteria

- `sudo apt install ./openconnect-ui_<ver>_amd64.deb` on a clean Ubuntu 24.04 installs openconnect as a dependency, enables and starts the Helper, and the app connects to ocserv (NFR-PKG-002).
- Install without sudo context (`SUDO_UID` unset) fails with the stated message and leaves no enabled service (NFR-PKG-002).
- `apt remove` stops and disables the Helper; `apt purge` removes `/etc/openconnect-ui`; Secret Service items stay (user data) (NFR-PKG-002).
- Upgrade from the previous `.deb` keeps the config and restarts the Helper (NFR-PKG-002).
- `lintian` reports no errors (NFR-PKG-002).
- The release workflow attaches the `.deb` to the release; a forced failure of `linux-deb` still lets the macOS zip and cask publish (NFR-PKG-002, NFR-PLAT-004).
- macOS no-regression: existing macOS jobs in `release.yml`, `packaging/*.sh`, `brew-lock.txt`, the cask and `brew-drift.yml` unchanged (`git diff`); macOS `make check` green (NFR-PLAT-004).

## 8. Edge Cases

- Installed twice: idempotent.
- openconnect already installed from apt: reused.
- Known limits: one user per machine (§Users and scope); another user must reinstall to change the served uid.

## 8b. Hostile shapes

- Guard: postinst's served-uid choice. Threat: the Helper serves a wrong (e.g. root or another) user.
  Allow-list: `SUDO_UID` that is a numeric, existing, non-zero uid. Refused: unset; `0`; non-numeric;
  a uid with no passwd entry. Default refuses and the service is not enabled.
- Package file modes: Helper binary and unit root-owned, not group/world-writable; checked by a CI step on the built package.

## 9. Dependencies

- 052, 053, 054.

## 9b. Interactions with merged work

- Task 049 release pipeline layout and caching; 034 publish step (must not gain `needs: linux-deb`).
- 053's pinned-path check expects apt's `/usr/sbin/openconnect`.

## 10. Implementation Notes (optional)

- Test install/upgrade/remove in a CI `ubuntu-24.04` job with systemd available (runner, not a container). Non-binding.

## 11. QA Notes

- Fresh Ubuntu 24.04 VM: install, connect, upgrade, remove, purge; install without sudo.
- Check the GitHub release shows the macOS zips and the `.deb`.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Negative and concurrency

- [ ] Refusals: SUDO_UID unset / 0 / non-numeric / unknown uid → install fails, service not enabled.
- [ ] State transitions: install → upgrade → remove → purge; install twice; upgrade with Tunnel up then reconnect.
- [ ] Races: N/A — dpkg serialises installs.
- [ ] Secrets: N/A — the package holds no secrets; check `helper.toml` contains only the uid.
- [ ] Error paths: `linux-deb` job failure does not block macOS publish (workflow test or dry run).

### Desktop

- [ ] Given the built `.deb`, Then file owners/modes match 8b and `lintian` has no errors.
- [ ] Given CI on ubuntu-24.04, Then install/connect(fake openconnect or ocserv)/remove pass.
- [ ] Given `git diff origin/dev`, Then no macOS release file changed; macOS `make check` green.

## 14. Spec Reference Summaries (Pre-fetched)

- A8 / NFR-PKG-002: `.deb` on the GitHub release from a separate job; depends on apt openconnect; installs the Helper unit.
- A2 / ADR 0013: macOS ships ad-hoc signed zips and a Homebrew cask; unchanged.
