# OpenConnect UI

A native macOS menu-bar app, written in Rust, that manages OpenConnect VPN connections. This is the
walking skeleton: the menu-bar Agent (a tray item with "Quit"), the Helper (answers `Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe`, `ProbeFingerprint`, `Suspend`, `Kick`, `ProvideOtp` and `KillSwitchOff` on its XPC Mach
service and runs the root-owned openconnect copy, task 031) and the OS-neutral `core` crate with the Agent ⇄ Helper protocol.

## Install with Homebrew

```sh
brew install --cask ofsazib/tap/openconnect-ui   # the full name also marks the cask trusted (Homebrew 7)
brew upgrade --cask openconnect-ui               # a newer release
brew uninstall --cask openconnect-ui             # the app and its Helper; your settings stay
brew uninstall --zap --cask openconnect-ui       # also your settings, logs and Keychain items
```

The tap `ofsazib/homebrew-tap` holds one cask with an app per architecture (Apple Silicon, Intel),
built by CI from a version tag (`docs/release.md`). The apps are ad-hoc signed, not notarized
(ADR 0013), so macOS treats them as from an unidentified developer; the cask's `postflight_steps`
removes the quarantine attribute, so the first launch shows no Gatekeeper prompt. The cask states
the minimum macOS for each architecture: the app's own binaries run on macOS 13, but the bundled
openconnect needs what its build runner had (expected macOS 15 on both;
the release build sets the actual values; spec A4).

- **Install:** `brew install` asks for your password once (sudo) and installs the Helper,
  printing `OpenConnect UI: Helper installed.`; if sudo fails (no terminal, or three wrong
  passwords) or the install step fails, it prints `OpenConnect UI: Helper not installed; the app
  will ask for your administrator password at next launch.` and the app asks at first launch (see
  _Install the Helper from the app_ below). An account without sudo rights can't install the
  cask; use the zip.
- **Open at login:** turn it on in Settings → General once the app is in /Applications (Homebrew
  installs it there) or ~/Applications; from any other folder the switch can't be turned on and the row says to move the app first. If
  the row says _Needs approval_, allow OpenConnect UI under System Settings > General > Login Items
  (the row's `Open Login Items…` button opens it).
- **Upgrade:** `brew upgrade` quits the app and runs the uninstall below, so the old Helper is
  removed together with the kill switch's pf rules and state file, then installs the new Helper
  (one sudo prompt); a Tunnel that was up has stopped, and between the two steps traffic is not
  blocked outside the Tunnel. A `brew upgrade` with no terminal stops at the uninstall step and
  Homebrew rolls the upgrade back.
- **Uninstall:** `brew uninstall --cask` quits the app, removes the Helper job, runs the app's
  `Contents/Resources/helper/uninstall.sh` as root (the Helper, its LaunchDaemon plist, the
  openconnect copy, the kill switch's pf anchor rules and state file, and the installing app's
  record `installed-by.toml`) and removes the app. Settings
  (`~/Library/Application Support/dev.ofsazib.openconnect-ui`), logs and Keychain items stay;
  `--zap` moves the settings, caches, logs and preferences to the Trash and deletes the Keychain
  items of the service `dev.ofsazib.openconnect-ui` (at most 500). For an app installed with Homebrew, uninstall with
  `brew uninstall --cask`: after Settings → `Uninstall OpenConnect UI…` or moving the app to the
  Trash, Homebrew still lists the cask, and `brew uninstall` / `brew upgrade` stop with "uninstall
  script … does not exist"; run `brew uninstall --force --cask openconnect-ui` (add `--zap` to also
  remove settings, logs and Keychain items) to clear it.
- **By hand, without Homebrew:** download the zip for your Mac and `SHA256SUMS` from the GitHub
  release, check it with `shasum -a 256 -c SHA256SUMS --ignore-missing`, unzip and move the app to
  `/Applications`. macOS blocks its first launch: open System Settings → Privacy & Security and choose
  **Open Anyway**.

## Host needs

- macOS 13 or later (Apple Silicon or Intel) with the Xcode command-line tools (`xcode-select --install`):
  `codesign`, `plutil`, `sips`, `iconutil`, `xcrun`.
- [Homebrew](https://brew.sh), [rustup](https://rustup.rs), Node 20 or later, git.
- GNU make 4 or later for `make check` (`brew install make` gives `gmake`; macOS ships make 3.81, and
  `make check` re-runs its steps under `gmake`).

Every other tool is pinned: the Rust toolchain in `rust-toolchain.toml`, the rest in `tools.versions`
(cargo-nextest, cargo-llvm-cov, cargo-audit, cargo-deny, bacon, gitleaks, osv-scanner, semgrep). Each make
target checks the versions it needs and, when one is missing or different, names it and its install
command. Install them all, then fetch the security databases (network):

```sh
make host-tools
```

## Build and run

```sh
make build                     # release build of the workspace
cargo run -p agent             # the menu-bar app: a tray item with "Quit" (a Dock icon only while a window is open)
make dev                       # the same, restarted on every change (bacon)
```

When you check the menu-bar icon, launch a local build from Finder
(`target/release/bundle/OpenConnect UI.app` from `make bundle`), or with `open` from Terminal.app,
never from an IDE's or a coding agent's shell: macOS 26 files the icon under the app that launched
it and may keep it hidden (see _Troubleshooting_ › _The menu-bar icon doesn't show_).

The Helper serves only its XPC Mach service `dev.ofsazib.openconnect-ui.helper`, which launchd offers to the job `make helper-install` registers (see _Install the Helper_ below); a Helper started by hand has no service and exits 1. The Agent reaches it only over XPC (debug builds' hidden `--test-mach-service` names another one for tests):

```sh
cargo run -p agent -- --ping-helper                      # the installed Helper over XPC
# helper 0.1.0                                            exit 0; exit 1 "agent: cannot reach the Helper at dev.ofsazib.openconnect-ui.helper: …"
```

`helper --allowed-uid <uid>` sets the only UID allowed to connect (default: the console user).

Both binaries take `--log-level <trace|debug|info|warn|error>` (default `info`; the `RUST_LOG`
environment variable is ignored). The Agent logs to
`~/Library/Logs/dev.ofsazib.openconnect-ui/agent.log.<YYYY-MM-DD, UTC>` (dir `0700`, files `0600`;
stderr with one `log_dir_unusable` warning when that directory is a symlink or not a directory, can't be created or given its mode, or `HOME` is unset,
empty or relative; a directory that exists but can't be written drops lines silently). The Helper logs to `/Library/Logs/dev.ofsazib.openconnect-ui/helper.log.<YYYY-MM-DD, UTC>`
when it runs as root (dir `0755`, files `0644`), and to stderr otherwise. Each binary keeps its 7
newest dated files, each capped at 10 MiB.

The app runs once per user: launching it again (double-click, `open -n`) opens the running app's
menu-bar popover and exits; `agent --settings` brings its Settings window forward instead (or opens Settings
at start when no Agent runs).

## Install the Helper from the app (first launch)

The app (`OpenConnect UI.app`, from the Homebrew cask or `make bundle`) installs its own Helper.
On first launch, while no Helper is installed, the menu-bar popover reads `Install the Helper to connect` and
offers `Install Helper…`; the Profile items that connect are disabled while no Helper is
installed, while the installed one's version differs from the app's, and while an install, update
or removal runs. `Install Helper…` shows the macOS administrator prompt ("OpenConnect UI
needs to install its Helper. Updating stops a VPN connection that is up."; Touch ID where macOS
offers it in that dialog) and runs the app's
`Contents/Resources/helper/install.sh <your uid>` as root (with the Homebrew cask this prompt
appears only when the cask's install step failed), which installs the files listed below
(the Helper from `Contents/MacOS/helper`, the openconnect copy from `Contents/Helpers/openconnect`,
the plist with `--allowed-uid <your uid>`) and starts the job. The install copies these files out of
the app, so it works from a DMG-mounted or translocated app too. A Helper of another version
shows `Update Helper…` (the same install; a running Tunnel drops). Cancelling the prompt changes
nothing; a failed install shows `Helper install failed (exit <n>)` in the menu-bar popover.
Settings → `Helper:` shows the status (`Installed, version x`, `Not installed`,
`Outdated (x, app y)`, `Not responding`, `Checking…`) with `Install…`, `Update…` and `Remove…`;
`Remove…` runs `Contents/Resources/helper/uninstall.sh` through the same prompt; once the job is
stopped it flushes the kill switch's pf anchor and removes its state file (a cancelled Remove,
or one that fails before the job is stopped, leaves the kill switch as it was).

## Uninstall

Settings → General → `Uninstall OpenConnect UI…` (task 029.01) opens a confirmation listing what
goes: the Helper and its files, the kill-switch rules and the app itself (moved to the Trash). A
running VPN connection is disconnected first. The box `Also remove my settings, logs and saved
passwords` (off by default) also removes the app's Keychain items and the folders
`~/Library/Application Support/dev.ofsazib.openconnect-ui` and
`~/Library/Logs/dev.ofsazib.openconnect-ui`. `Uninstall` runs `Contents/Resources/helper/uninstall.sh`
through the same administrator prompt as `Remove…`; only after it succeeds does the app quit,
remove those items when the box is ticked, take itself out of Open at login and move itself to the
Trash. A cancelled prompt changes nothing (the VPN stays disconnected); a failed one shows
`Uninstall failed (exit <n>)`. An `ocui` link you made (e.g. `~/.local/bin/ocui`) stays: remove it
yourself. A copy running from a temporary (translocated) location is not moved: move it to the
Trash yourself. Other files the app or macOS wrote stay (e.g.
`~/Library/Preferences/dev.ofsazib.openconnect-ui.plist`).

A Helper installed from the app records the app's path
(`/Library/Application Support/dev.ofsazib.openconnect-ui/installed-by.toml`). It checks, 2 minutes
after it starts and then every hour, whether a directory is at that path or the app has connected
to it since the last check (or is still connected). Once neither has been true for 24 hours in a row,
it removes itself: the kill-switch rules, the openconnect copy, the plist, the Helper and the
record, then its job. This covers an app whose Trash was emptied, an external drive unplugged for
24 hours, or an app moved or renamed and not opened for 24 hours (the next launch then offers
`Install Helper…`; a lookup of moved apps is follow-up task 029.02). A Helper installed by
`make helper-install`, from a translocated copy, or before this version has no record and never
removes itself.

To remove the Helper by hand:

```sh
sudo launchctl bootout system/dev.ofsazib.openconnect-ui.helper
sudo pfctl -a com.apple/250.dev.ofsazib.openconnect-ui -F rules     # the kill switch's pf anchor
sudo rm -f "/Library/Application Support/dev.ofsazib.openconnect-ui/killswitch.toml"
sudo rm -f "/Library/Application Support/dev.ofsazib.openconnect-ui/installed-by.toml"
sudo rm -f /Library/LaunchDaemons/dev.ofsazib.openconnect-ui.helper.plist /Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.helper
sudo rm -rf /Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui
```

## Command-line tool (ocui)

The app bundle carries `ocui` at `Contents/MacOS/ocui`. Settings → General → Command-line tool shows the
install command with a Copy button; for an app in /Applications it is:

    mkdir -p ~/.local/bin
    ln -s "/Applications/OpenConnect UI.app/Contents/MacOS/ocui" ~/.local/bin/ocui

Commands (each takes `--json`):

- `ocui status` — the Tunnel state from the Helper (works without the app), the Profile name when the app runs, the IP and the uptime.
- `ocui list` — the app's Profiles (name, server host, ★ for the Default Profile).
- `ocui connect [<name>] [--timeout <5..600 s, default 60>]` — a connect through the app, of the named Profile (exact name, case ignored) or the Default Profile; password, code, SSO and server-key prompts appear in the app as usual. On a timeout `ocui` exits and the app's connect goes on.
- `ocui disconnect` — the popover's Disconnect through the app (cancels a reconnect, deletes the Session cookie); without the app, the Helper's Disconnect.

Exit codes: 0 ok (also `connect` when that Profile is already connected, `disconnect` with nothing to stop); 1 failed, with the reason; 2 usage; 3 the app is not running (`connect`, `list`); 4 the Helper is not running.

`--json` prints one object on stdout. Success: `{"ok":true,…}` — `status`: `state`, `profile_id`, `profile`, `ip`, `uptime_secs`, `reason` (each key always present, `null` when unknown); `list`: `profiles` (`id`, `name`, `host`, `default`); `connect`: `profile_id`, `profile`, `ip`, `already_connected`; `disconnect`: `result` (`disconnected`, `not_connected`, `reconnect_cancelled`, `connect_cancelled`), `via` (`agent`, `helper`). Failure: `{"ok":false,"error":"<kind>","message":"…"}`.

`ocui status` reads the Helper's state; an ended connection's reason is reported once, so with the app closed its next start sees no drop to reconnect.

## Install the Helper (development)

The Helper runs as a root LaunchDaemon (job `dev.ofsazib.openconnect-ui.helper`). On a development
Mac, before Developer ID signing exists, install it by hand; both targets ask for your password
(`sudo`):

```sh
make helper-install     # builds the Helper (release) and bundles openconnect as you, then installs and starts it
launchctl print system/dev.ofsazib.openconnect-ui.helper   # state = running
cargo run -p agent -- --ping-helper                        # over XPC: the installed Helper
make helper-uninstall   # boots the job out, removes the binary, the openconnect copy directory (and pre-031 copies), the plist, installed-by.toml and a socket directory left by a 030-era install
```

`make helper-install` writes:

| Path                                                                                                                                                                                                                                                                                                                        | Owner, mode                                                                                                                        |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.helper`                                                                                                                                                                                                                                                          | root:wheel 0755                                                                                                                    |
| `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/` (task 031: a copy of `target/release/openconnect-bundle` written by the installed Helper's `--install-openconnect`: `bin/openconnect`, `lib/*.dylib`, `etc/vpnc-script`, `etc/vpnc-wrapper`, `etc/gnutls-config` (task 031.02), `manifest.sha256`) | root:wheel; directories, `bin/openconnect` and the two `etc/` scripts 0755, `etc/gnutls-config`, dylibs and `manifest.sha256` 0644 |
| `/Library/LaunchDaemons/dev.ofsazib.openconnect-ui.helper.plist` (ProgramArguments: the Helper path, `--allowed-uid`, your uid; RunAtLoad, KeepAlive)                                                                                                                                                                       | root:wheel 0644                                                                                                                    |
| `/Library/Logs/dev.ofsazib.openconnect-ui/` (the Helper's stdout and stderr go to `helper.log` here)                                                                                                                                                                                                                        | root:wheel 0755                                                                                                                    |
| `/Library/Application Support/dev.ofsazib.openconnect-ui/installed-by.toml` (task 029.01: the installing app's path and bundle id, written by an install from the app (`--app-path`); the Helper rewrites its `missing_since` only; `make helper-install` removes a stale one)                                              | root:wheel 0644, in a root:wheel 0700 directory                                                                                    |

The Helper serves only its XPC Mach service and binds no socket (task 030.02); install and uninstall
remove a `/var/run/dev.ofsazib.openconnect-ui/` directory a 030-era install left (holding at most
`helper.sock`) and report any other shape there with a `left in place:` line. Install
removes every ACL entry (`chmod -N`) from the Helper, the plist and the log directory, and
`--install-openconnect` writes the copy without any; before each run the Helper checks the copy
against its manifest (owners, modes, ACLs, SHA-256 of each file, no unlisted entry) and refuses
it otherwise. `make helper-install` first runs `make bundle-openconnect` (Homebrew openconnect is
needed on this Mac only), then installs the copy; running it again replaces the files and restarts
the job. Install refuses (exit 2, before any install path changes) when there is no bundled tree
(`make bundle-openconnect` skipped: no Homebrew openconnect). After `brew upgrade openconnect`, run
`make helper-install` again: the Helper runs only the installed copy; its compiled-in p11-kit
config and module paths are overwritten at bundle time, so no PKCS#11 module from Homebrew is
loaded, and it still reads Homebrew's gnutls CA file and priority settings (data,
`packaging/bundled-paths.txt`). The allowed uid is the one that ran
`make helper-install`; another user on the same Mac needs a reinstall. Uninstall leaves the log
directory. `packaging/helper-install.sh --prefix <dir> --dry-run` shows what it would do without
root.

## Integration test (make it)

`make it` drives the installed Helper, as the Agent would, against a throwaway ocserv in Docker:
eight scenarios for connect, disconnect, reconnect with the Session cookie, a rejected cookie, a
wrong password, a wrong pin, and Suspend / Kick (`crates/it/tests/scenarios.rs`). It is human-run
and never part of `make check` (ADR 0003).

Before it, have Docker Desktop running, run `make helper-install`, quit OpenConnect UI (its
cookie keeper would store the test cookies in your Keychain) and have no Tunnel up. `make it`
checks each of these and stops with exit 2, naming the fix, before any container starts. It asks
for your password once with `sudo -v` (a second prompt only when the image build outlasts sudo's
timeout): its one root step is `tests/it/kill-openconnect.sh`, which ends the Helper's openconnect
with SIGKILL for the reconnect scenario.

While it runs it touches: one utun interface and a `10.217.66.0/24` route (ocserv pushes no
default route and no DNS, so your own traffic is unchanged), a container labelled `ocui-it=1` on
`127.0.0.1:<random port>`, and the `ocui-it-ocserv:local` image, which stays cached. On exit
(pass, failure, Ctrl-C) it ends sudo's timestamp (`sudo -k`, which also ends one your terminal
held before the run), disconnects a Tunnel the run started, then removes the containers carrying
that label and no others. If the run is killed outright (SIGKILL) or that disconnect
fails, a test Tunnel can stay up: start OpenConnect UI and Disconnect, or run `make helper-install`.

Exit codes: 0 every scenario passed; 1 a build, lint, unit test, image build, `docker run` (5
ports tried) or scenario failed; 2 a usage error or a prerequisite; 130 / 143 interrupted. The
fixture user lives in `tests/it/ocserv/it-user.env`, the one path gitleaks allows it at.

## Bundle, sign, notarize, release

```sh
make bundle      # target/release/bundle/OpenConnect UI.app: universal (arm64 + x86_64; RELEASE_ARCH=arm64 or x86_64 for one), ad-hoc signed; its minimum macOS is the bundled openconnect's (see Supported Macs); checks its Info.plist, archs and minos
open "target/release/bundle/OpenConnect UI.app"
make sign SIGN_IDENTITY="Developer ID Application: <name> (<team id>)"   # human or release job
make notarize NOTARY_PROFILE=<keychain profile>                          # human or release job
make dmg            # OpenConnect-UI-<version>.dmg next to the app (-adhoc when the app is ad-hoc signed)
make release-adhoc  # bundle, ad-hoc sign, DMG, check: no credentials, for local testing
make release SIGN_IDENTITY="Developer ID Application: <name> (<team id>)" NOTARY_PROFILE=<keychain profile>   # human only
```

`make release` runs bundle → sign → precheck (the local checks of `packaging/check-release.sh --app`, before any upload) → notarize the app (staple) → DMG → sign the DMG → notarize the
DMG (staple) → `packaging/check-release.sh`, and stops at the first failing step, naming it. It
checks both credentials before anything runs. `SIGN_IDENTITY` is the name of a Developer ID
Application identity in your login keychain (`-`, the ad-hoc identity, is refused: use
`make release-adhoc`); `NOTARY_PROFILE` is a notarytool keychain profile, made once with
`xcrun notarytool store-credentials`. No password goes in the Makefile or the environment. Each notarization waits at most 2 hours; a rejected or timed-out one prints the `xcrun notarytool log <id> --keychain-profile <p>` command (or `xcrun notarytool history --keychain-profile <p>` when the answer has no UUID-shaped id).
`sign` and `notarize` print what they need and stop when `SIGN_IDENTITY` / `NOTARY_PROFILE` is not
set.

Real signing, notarization and the Gatekeeper check need a Developer ID certificate, which the
development Mac does not have yet: they are QA steps. The ad-hoc DMG's app opens the first time
with right-click → Open.

`[workspace.metadata.app] team-id` in `Cargo.toml` is the Developer ID team (10 characters, A-Z
and 0-9). A Helper built with it set serves only its XPC Mach service (task 030.01): libxpc checks every
message against the code requirement (signed by that team as the app, `<bundle id>`, or the
`ocui` CLI, `<bundle id>.cli`) and the Helper checks each message's audit-token uid; a
message that fails is dropped and the connection cancelled. The check names the sender of each
message, so a process that sent before it exec'd an allowed binary and a forked holder of the
connection are refused (task 030 Known limit 10 is closed for these builds). After updating to
such a Helper, an older unsigned or ad-hoc signed Agent is refused. A dev build (empty team id)
checks the uid only (XPC only, like every build since task 030.02). A release needs it set (`check-release.sh` refuses a
Helper built without it); an ad-hoc build needs it empty. Keep it empty for development (the
Helper then logs `signature check disabled: dev build` and checks the uid only).

## Supported Macs and the idle budget

Releases are one app per architecture (Homebrew, above); the Rust binaries target macOS 13.0, and the app's minimum is the highest `minos` of the bundled openconnect: the cask states it per architecture (expected macOS 15 on both: the libraries the macos-15 runners have or build; the release build sets the actual values; spec A4). For one universal bundle, `make bundle`
builds the Agent, the Helper and `ocui` for `aarch64-apple-darwin` and `x86_64-apple-darwin` (both targets are in
`rust-toolchain.toml`; `.cargo/config.toml` sets `MACOSX_DEPLOYMENT_TARGET` to 13.0) and joins each pair
with `lipo -create`. `packaging/check-bundle.sh` then checks the archs (`x86_64 arm64`, or the one `RELEASE_ARCH` names, the bundled openconnect included) and `minos 13.0` of `Contents/MacOS/agent`, `Contents/MacOS/helper`, `Contents/MacOS/ocui` and every other regular file in the bundle that `lipo` reads outside `Contents/Helpers/openconnect/` (symlinks are not followed), and that `LSMinimumSystemVersion` is the highest of 13.0 and the bundled openconnect's `minos`. `make typecheck` (part of `make check`) also runs `cargo check` for
`x86_64-apple-darwin`, so code that only compiles on arm64 fails the gate; tests run on the host only.
`make helper-imports` (part of `make check`) builds the release Helper for both targets and checks each
slice's imported symbols, linked libraries, segments and `__TEXT` sections against closed lists
(`crates/test-support/src/helper_imports.rs`; no listed import opens a listening socket) and refuses a
kernel-entry instruction (`svc`, `syscall`, ...) in `__TEXT,__text` and `__TEXT,__stubs` (not in its `__TEXT` data
sections: task 030.02 Known limit 11); `make bundle` runs the same check on the slices it
built before joining them.

```sh
make perf        # human-run, in a logged-in GUI session (not over SSH); not part of check
```

`make perf` builds the bundle, launches its Agent (no Tunnel, no window), waits 30 s, then samples
`ps -o rss=,%cpu=` once a second for 60 s and prints peak and mean RSS and mean and max CPU. It passes
when peak RSS is under 30 MB (30720 KiB) and mean CPU is at most 0.5 %; the Agent then quits through
Quit. `scripts/app-perf.sh` exits 0 within the budget, 1 over it and 2 on a setup error (no GUI
session, the Agent exiting or not quitting); make shows those as success, `Error 1` and `Error 2`. The
recipe clears the test-only `PERF_SETTLE_SECS` / `PERF_WINDOW_SECS` settings, so `make perf` always
measures 30 s + 60 s. Measure with no Tunnel up and the app not running (a second Agent hands over to it and exits: exit 2).

## Troubleshooting

### The menu-bar icon doesn't show

**Cause.** On macOS 26, Control Center files a menu-bar item under the _responsible process_: the
app that launched it. When OpenConnect UI is started from another app's shell or by a tool (an
IDE's or a coding agent's terminal, a script run by another app), macOS records the icon under
that app (in `trackedApplications` of the `group.com.apple.controlcenter` preferences) and may not
draw it. Opening the app from Finder, Spotlight or Launchpad isn't affected. The app keeps
running: opening it again shows its popover at the top right of the main screen, below the menu
bar.

To confirm, look for `tray_hidden_suspected` in the log folder
(`~/Library/Logs/dev.ofsazib.openconnect-ui/`, or `View logs` in the popover): the app logs it
once, 500 ms after the icon is made, when the icon's place lies outside every screen's menu bar.

**Fix.** Remove the app's records from Control Center, then launch it from Finder:

1. Quit OpenConnect UI (`Quit` in the popover).
2. Give Terminal Full Disk Access (System Settings › Privacy & Security › Full Disk Access).
   Without it, reading the Control Center preferences is refused ("Operation not permitted").
3. Back up the preferences, then make a copy to edit:

   ```sh
   defaults export group.com.apple.controlcenter ~/controlcenter-backup.plist
   defaults export group.com.apple.controlcenter ~/controlcenter-edit.plist
   plutil -convert xml1 ~/controlcenter-edit.plist
   ```

4. In `~/controlcenter-edit.plist`, under `trackedApplications`, delete every entry for
   `dev.ofsazib.openconnect-ui`: the top-level ones and the ones nested under another app's
   bundle id (such as a terminal, IDE or agent). Leave every other app's entries as they are.
5. Write it back and restart Control Center:

   ```sh
   defaults import group.com.apple.controlcenter ~/controlcenter-edit.plist
   killall ControlCenter
   ```

   If anything goes wrong, `defaults import group.com.apple.controlcenter ~/controlcenter-backup.plist`
   puts the old preferences back.

6. Remove Terminal's Full Disk Access again if you granted it only for this.
7. Launch OpenConnect UI from Finder (or Spotlight or Launchpad). The icon shows in the menu bar.

Known limit: `trackedApplications` is private to macOS; its layout may change in later macOS
versions. A full menu bar on a Mac with a notch hides items behind the notch by design; that isn't
this case.

**Dev note: tests.** A test that launches the Agent makes macOS file the icon under the app that
runs the test (its terminal, IDE or coding agent), so the automated tests in
`crates/agent/tests/tray_quit.rs` accept `on-bar=yes` and `on-bar=no`. The check that the icon
really lands on the menu bar, `agent_reports_tray_place_on_the_real_menu_bar`, is ignored by
default. To run it, reset Control Center's records as above, open Terminal from Finder and run
`cargo nextest run -p agent --all-features --test tray_quit --run-ignored only`. It still depends
on Control Center's state: it fails again once macOS files the icon under another app.

## Make targets

`make help` lists them: `help`, `fmt`, `lint`, `typecheck`, `test`, `test-related`, `security`,
`security-db`, `check`, `preflight`, `tools-up`, `tools-down`, `x`, `dev`, `host-tools`, `build`,
`bundle`, `perf`, `sign`, `notarize`, `dmg`, `release`, `release-adhoc`, `helper-install`, `helper-uninstall`, `it`. `make check` (fmt check, clippy, cargo check on the host and for
`x86_64-apple-darwin`, tests with coverage, security) must pass before every push.

The Keychain adapter tests (`crates/agent/tests/keychain_*.rs`) create a throwaway keychain file in
a temp dir through `SecKeychainCreate` and pass it to every call; they never open the login
keychain, and `keychain_store::throwaway_keychain_stays_off_the_search_list` checks that the user's
keychain search list is unchanged. `KeychainStore::in_file` refuses a path that is not a regular
file or that the OS can't open and unlock as a keychain
(`keychain_store::in_file_refuses_a_keychain_that_does_not_resolve`), so a wrong test path can't
make an add fall back to the default keychain.

`TEST_WORKERS` is `0` (serial) or a whole number up to this host's cap (cores minus the reserve in
`.claude/PARALLEL.md`); in a parallel worktree a value that is not a whole number stops make; `make x`
needs `CMD`.

## Docs

Requirements, architecture, coding standards and the backlog are under `docs/` (map:
`docs/README.md`); the rules for coding agents are in `AGENTS.md`.
