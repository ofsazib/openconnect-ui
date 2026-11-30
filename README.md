# OpenConnect UI

A native macOS menu-bar app, written in Rust, that manages OpenConnect VPN connections. This is the
walking skeleton: the menu-bar Agent (a tray item with "Quit"), the Helper (answers `Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe`, `ProbeFingerprint`, `Suspend`, `Kick`, `ProvideOtp` and `KillSwitchOff` on its Unix
socket and runs the pinned openconnect) and the OS-neutral `core` crate with the Agent ⇄ Helper protocol.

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
cargo run -p agent             # the menu-bar app: a tray item with "Quit" (no Dock icon)
make dev                       # the same, restarted on every change (bacon)
```

A dev Helper on a socket you choose (for `make it` and the socket tests until task 030.02). The Agent has no `--socket`: it reaches the Helper only over XPC, on the Mach service `dev.ofsazib.openconnect-ui.helper` that `make helper-install` registers (see _Install the Helper_ below; debug builds' hidden `--test-mach-service` names another one for tests):

```sh
cargo run -p helper -- --socket /tmp/ocui-test.sock     # prints "ready"; Ctrl-C removes the socket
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

## Install the Helper (development)

The Helper runs as a root LaunchDaemon (job `dev.ofsazib.openconnect-ui.helper`). On a development
Mac, before Developer ID signing exists, install it by hand; both targets ask for your password
(`sudo`):

```sh
make helper-install     # builds the Helper (release) as you, then installs and starts it
launchctl print system/dev.ofsazib.openconnect-ui.helper   # state = running
ls -ld /var/run/dev.ofsazib.openconnect-ui                 # drwxr-xr-x root wheel
ls -l /var/run/dev.ofsazib.openconnect-ui/                 # helper.sock, owned by you, srw-------
cargo run -p agent -- --ping-helper                        # over XPC: the installed Helper
make helper-uninstall   # boots the job out, removes the binary, the openconnect and vpnc-script copies, the vpnc-wrapper, the plist and the socket directory
```

`make helper-install` writes:

| Path                                                                                                                                                                                                                                                    | Owner, mode     |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.helper`                                                                                                                                                                                      | root:wheel 0755 |
| `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.openconnect` (copy of Homebrew's `openconnect` v9.x: `command -v openconnect` must be `/opt/homebrew/bin/openconnect` or `/usr/local/bin/openconnect`, resolving into `Cellar/openconnect/`) | root:wheel 0755 |
| `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.vpnc-script` (copy of `<Homebrew>/etc/vpnc/vpnc-script`)                                                                                                                                     | root:wheel 0755 |
| `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.vpnc-wrapper` (copy of `packaging/vpnc-wrapper.sh`: openconnect's `--script`, it runs the vpnc-script above)                                                                                 | root:wheel 0755 |
| `/Library/LaunchDaemons/dev.ofsazib.openconnect-ui.helper.plist` (ProgramArguments: the Helper path, `--allowed-uid`, your uid; RunAtLoad, KeepAlive)                                                                                                   | root:wheel 0644 |
| `/Library/Logs/dev.ofsazib.openconnect-ui/` (the Helper's stdout and stderr go to `helper.log` here)                                                                                                                                                    | root:wheel 0755 |

The Helper creates `/var/run/dev.ofsazib.openconnect-ui/` (root:wheel 0755) at start and refuses to
start when that path is a symlink, not a directory, or a directory owned by another user. Install
removes every ACL entry (`chmod -N`) from each file in the table and from the log directory; the
Helper refuses to run a pinned copy that carries an ACL entry, or one whose
`/Library/PrivilegedHelperTools` does. Running
`make helper-install` again replaces the files and restarts the job. Install refuses (exit 2, before any install path changes) when
openconnect is not on your `PATH`, is not that Homebrew install, its `--version` fails, takes over
5 s or isn't v9.x, its vpnc-script is missing, or `packaging/vpnc-wrapper.sh` is missing, a symlink or
not a regular file. After `brew upgrade openconnect`, run
`make helper-install` again: the Helper runs only the pinned copy. The allowed uid is the one that ran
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
make bundle      # target/release/bundle/OpenConnect UI.app: universal (arm64 + x86_64), macOS 13+, ad-hoc signed; checks its Info.plist, archs and minos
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
and 0-9). A Helper built with it set checks each peer at accept: the process its audit token
names must be signed by that team as the app (`<bundle id>`) or the `ocui` CLI (`<bundle id>.cli`).
After updating to such a Helper, an older unsigned or ad-hoc signed Agent is refused. After that
check the Helper cannot tell which process on the client side sends or reads a frame: the audit
token names the socket's last user. It reads the token again before it handles each frame sent
before `Subscribe` and before each write to a subscribed connection (a frame sent after
`Subscribe` is answered only with an error, by that write), and refuses (`PeerRejected`) when it changed: that catches the peer after an exec
and another process (a forked holder of the socket) that writes or reads with the usual
write/send/recv calls. Not covered (task 030 Known limit 10): a peer that execs an allowed binary
after connecting but before the Helper reads its token at accept is checked as that binary, and
the frames it queued before the exec are served; a holder that writes with `sendfile(2)` is never
the last user, so its frames are served; another holder's frame followed by the checked process's
own socket use before the Helper's next token read is not seen; a holder that only reads (waiting
with `select` or `poll`) reads everything written since its last use of the socket, Session
cookies included. Follow-up task 030.01 (a redesign: the identity is not taken from the socket's
last user, the Helper speaks first with a nonce, and the `sendfile` writer and the `select`/`poll`
reader are in its scope) must land before any release with a team id; until then none of these
cases is closed. A release needs it set (`check-release.sh` refuses a
Helper built without it); an ad-hoc build needs it empty. Keep it empty for development (the
Helper then logs `signature check disabled: dev build` and checks the uid only).

## Supported Macs and the idle budget

The app runs on macOS 13 or later, on Apple Silicon and Intel, from one universal bundle: `make bundle`
builds the Agent and the Helper for `aarch64-apple-darwin` and `x86_64-apple-darwin` (both targets are in
`rust-toolchain.toml`; `.cargo/config.toml` sets `MACOSX_DEPLOYMENT_TARGET` to 13.0) and joins each pair
with `lipo -create`. `packaging/check-bundle.sh` then checks the archs (`x86_64 arm64`) and `minos 13.0` of `Contents/MacOS/agent`, `Contents/MacOS/helper` and every other regular file in the bundle that `lipo` reads (symlinks are not followed). `make typecheck` (part of `make check`) also runs `cargo check` for
`x86_64-apple-darwin`, so code that only compiles on arm64 fails the gate; tests run on the host only.

```sh
make perf        # human-run, in a logged-in GUI session (not over SSH); not part of check
```

`make perf` builds the bundle, launches its Agent (no Tunnel, no window), waits 30 s, then samples
`ps -o rss=,%cpu=` once a second for 60 s and prints peak and mean RSS and mean and max CPU. It passes
when peak RSS is under 30 MB (30720 KiB) and mean CPU is at most 0.5 %; the Agent then quits through
Quit. `scripts/app-perf.sh` exits 0 within the budget, 1 over it and 2 on a setup error (no GUI
session, the Agent exiting or not quitting); make shows those as success, `Error 1` and `Error 2`. The
recipe clears the test-only `PERF_SETTLE_SECS` / `PERF_WINDOW_SECS` settings, so `make perf` always
measures 30 s + 60 s. Measure with no Tunnel up.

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
