# Changelog

One section per release, newest first. The release task (`docs/release.md`, step 1) adds the
section for `X.Y.Z` with the pull requests merged into `dev` since the previous tag:

```markdown
## X.Y.Z — YYYY-MM-DD

- <PR title> (#<number>)
```

The first tagged release adds the first section.

## 0.1.5 — 2026-12-08

- [Bug] bundle_check test depends on the host's /usr/bin/true architectures (task 017.01) (#101)
- [security_sensitive] [Desktop] Homebrew cask installs the Helper on install and upgrade (task 048) (#100)
- [Desktop] Open-source readiness: README, badges, license and community files (task 047) (#99)
- [Desktop] Settings window layout fixes: form alignment, min-width overflow and empty states (task 045.03) (#98)
- [Desktop] Popover status card: traffic, failure reason and reconnect countdown (task 045.02) (#97)
- [Desktop] Popover: Profile row wording, disabled Connect hint and list overflow cue (task 045.04) (#96)
- [Desktop] Popover visual polish: status card subtitle, focus ring, footer and Profile rows (task 045.01) (#95)

## 0.1.4 — 2026-12-06

- [Desktop] Visual refresh of the Settings window and menu-bar popover (larger type, modern dark-first theme) (task 045) (#92)
- [security_sensitive] [Desktop] Lock bundled Homebrew formula versions, with a weekly drift check (task 034.05) (#91)
- [Desktop] Dock icon while a window is open, closing keeps the app running, window stays after Add profile (task 046) (#90)
- [Bug] Open at login is not registered for the Homebrew release build (task 021.01) (#89)

## 0.1.3 — 2026-12-03

- [security_sensitive] [Desktop] Release dry run before tagging, and faster release builds (task 034.04) (#86)
- [security_sensitive] [Bug] Release build fails when Homebrew publishes a new formula version mid-run (task 034.03) (#85)

## 0.1.2 — 2026-12-02

- [security_sensitive] [Bug] Intel release build: bundled-path scan flags data-table bytes as compiled-in paths (task 034.02) (#82)

## 0.1.1 — 2026-12-02

- [security_sensitive] [Bug] Release workflow fails: retired arm64 runner, Intel openconnect path check, scan on cancelled jobs (task 034.01) (#79)

## 0.1.0 — 2026-12-02

First release.

- [Bug] Slow tests time out under the full gate (task 044) (#76)
- [Bug] Tray place test depends on the real menu bar (task 043.02.02) (#75)
- [security_sensitive] [Desktop] Homebrew release: CI builds ad-hoc apps per architecture, publishes a GitHub release and updates the tap (task 034) (#74)
- [security_sensitive] [Desktop] Uninstall from the app, and Helper self-removal when the app is gone (task 029.01) (#73)
- [Desktop] Open Settings and prompt windows centred on screen (task 043.03) (#72)
- [Bug] Correct the hidden menu-bar icon cause in the README (task 043.02.01) (#71)
- [Bug] Menu-bar icon parked off screen for the app's bundle id (task 043.02) (#70)
- [Bug] No menu-bar item and no popover window after launch (task 043.01) (#69)
- [Bug] perf_setup_errors misses an Agent that exits at once under load (task 030.02.02) (#68)
- [Desktop] Menu-bar popover with a status card in place of the native menu (task 043) (#66)
- [Bug] Trusted join during a reconnect attempt misses the Disconnect under load (task 023.01) (#65)
- chore(keel): upgrade keel 0.10.1 -> 0.17.0 (#64)
- [Bug] Helper XPC e2e test gets exit 1, not 4, after the Helper stops (task 036.02) (#63)
- [Desktop] Restyle the Settings window with a sidebar and system theme (task 042) (#62)
- [security_sensitive] [Bug] Single-instance tests fail under full-gate load (task 037.01) (#61)
- [Bug] perf_check expects the make check list from before helper-imports (task 030.02.01) (#60)
- [security_sensitive] [Desktop] Single-instance Agent that hands a second launch to the first (task 037) (#59)
- [Bug] Tunnel tests fail under host load since the 5 s openconnect copy check (task 041) (#58)
- [security_sensitive] [Desktop] Root openconnect reads TLS trust and gnutls priorities only from the root-owned copy (task 031.02) (#56)
- [Bug] Update the yanked sha2 0.11.2 so make security passes (task 040) (#57)
- [security_sensitive] [Desktop] Remove the Helper's Unix socket and move the test client to XPC (task 030.02) (#55)
- [Desktop] Backoff in the Agent's ocui control accept loop (task 036.01) (#54)
- [security_sensitive] [Desktop] Command-line companion ocui (task 036) (#53)
- [security_sensitive] [Bug] Copy-check P6 claim must check every suffix of a path run (task 031.01) (#52)
- docs(task): follow-ups 040, 041, 031.01, 031.02, 036.01 from the 029/031/036 hand-offs (#51)
- [Bug] Core boundary allow-lists miss quick-xml and block2 (task 039) (#50)
- [security_sensitive] [Desktop] Install and update the Helper from the app with an admin prompt (task 029) (#49)
- [Bug] Agent Profile tests assert stale limits (2 MiB file cap, schema v5) (task 038) (#48)
- [security_sensitive] [Desktop] Bundle openconnect and its libraries in the app; the Helper runs only a root-owned copy checked against a hash manifest (task 031) (#47)
- docs(task): bug tasks 038, 039 from the full gate on dev (#46)
- [security_sensitive] [Desktop] XPC Mach service for Agent–Helper IPC with a per-message peer check (task 030.01) (#45)
- docs(req): ad-hoc signing and Homebrew tap — spec A2, ADR 0013; rewrite 029, 031, 034; cancel 035 (#44)
- docs(task): tasks 030.01, 030.02 — XPC transport; spec A1, ADR 0012, dependency order (#43)
- [security_sensitive] [Desktop] Code-signature check of every Helper peer (release builds) (task 030) (#42)
- [Desktop] Global hotkey to toggle the Default Profile (task 024) (#41)
- [Desktop] Trusted networks by Wi-Fi name (task 023) (#40)
- [security_sensitive] [Desktop] Kill switch that blocks traffic outside the Tunnel with pf (task 032) (#39)
- [Desktop] Live traffic counters and connection history (task 027) (#38)
- [Desktop] Signed and notarized release DMG (make release) (task 028) (#37)
- [Desktop] Default Profile and connect on launch (task 022) (#36)
- [Desktop] ocserv integration test target (make it) (task 016) (#35)
- [security_sensitive] [Desktop] Per-Profile DNS servers and search domains (task 026) (#34)
- [security_sensitive] [Desktop] Per-Profile split tunnel and extra routes through the app's own vpnc-script wrapper (task 025) (#33)
- [security_sensitive] [Desktop] Single sign-on through the default browser (AnyConnect) (task 020) (#32)
- [security_sensitive] [Desktop] Store a TOTP secret and answer the code prompt automatically (task 019) (#31)
- [Desktop] Universal macOS 13+ bundle and idle budget check (make perf) (task 017) (#30)
- [security_sensitive] [Desktop] Ask for a one-time code when the gateway prompts for it (task 018) (#29)
- [Desktop] Notifications for connected, connection lost, reconnected and failed (task 015) (#28)
- [security_sensitive] [Desktop] Server fingerprint pinning on first connect, with a loud mismatch warning (task 013) (#27)
- [security_sensitive] [Desktop] Suspend on sleep, resume on wake and react to network changes (task 014) (#26)
- [security_sensitive] [Desktop] Password prompt when none is stored or authentication fails (task 012) (#25)
- [security_sensitive] [Desktop] Import Profiles from AnyConnect XML and openconnect command lines (task 033) (#24)
- [Desktop] Open at login from Settings (task 021) (#23)
- [Desktop] Reconnect policy with backoff, Session cookie first and give-up (task 010) (#22)
- [security_sensitive] [Desktop] Settings window to manage Profiles and saved passwords (task 011) (#21)
- [Bug] Version-check tests time out under load (task 005.01) (#20)
- [security_sensitive] [Bug] gitleaks working-tree scan reads ignored build output (task 000.01.05) (#19)
- [security_sensitive] [Desktop] Tray menu with Connection state, per-Profile connect and reattach (task 009) (#18)
- [Bug] Name negative and concurrency tests in task docs (task 000.01.04) (#16)
- [Bug] Run make security in the implementer's final runs (task 000.01.03) (#17)
- [security_sensitive] [Desktop] Capture, store and reuse the Session cookie (task 008) (#15)
- [Bug] Tunnel env assertions fail under coverage (task 006.01) (#14)
- [security_sensitive] [Desktop] Parse openconnect output into Connection state events (task 007) (#13)
- [Bug] Keep the run level per worktree (task 000.01.02) (#12)
- [security_sensitive] [Desktop] Helper Connect, Disconnect and Status commands (task 006) (#11)
- [security_sensitive] [Desktop] Keychain password store per Profile (task 004) (#10)
- [security_sensitive] [Desktop] openconnect argument builder and pinned root-owned openconnect (task 005) (#9)
- P3 task docs (tasks 028–037) (#8)
- [security_sensitive] [Desktop] Install the Helper as a root LaunchDaemon in development (task 002) (#5)
- [security_sensitive] [Desktop] Profile model and profiles.toml store (task 001) (#7)
- [security_sensitive] [Desktop] Rolling log files with secrets redacted by type (task 003) (#6)
- P2 task docs (tasks 018–027) (#4)
- P1 MVP task docs (tasks 001–017) (#3)
- [Bug] Make the make-x refusal test immune to an inherited parallel MAKEFLAGS (task 000.01.01) (#2)
- [security_sensitive] [Desktop] Walking skeleton for app (core, Agent, Helper) (task 000.01) (#1)
