# OpenConnect UI

A native macOS menu-bar app, written in Rust, for OpenConnect VPN connections: Profiles, Keychain-stored passwords, auto-reconnect and a privileged Helper that runs openconnect.

[![CI](https://img.shields.io/github/actions/workflow/status/ofsazib/openconnect-ui/check.yml?branch=dev&label=CI)](https://github.com/ofsazib/openconnect-ui/actions/workflows/check.yml)
[![Latest release](https://img.shields.io/github/v/release/ofsazib/openconnect-ui)](https://github.com/ofsazib/openconnect-ui/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/ofsazib/openconnect-ui/total)](https://github.com/ofsazib/openconnect-ui/releases)
<!-- The Homebrew badge shows the latest GitHub release: the release workflow's tap job writes the cask from that tag, so the two match only when that release's tap job succeeded (shields.io has no badge for a cask in a third-party tap). -->
[![Homebrew tap](https://img.shields.io/github/v/release/ofsazib/openconnect-ui?label=homebrew%20tap)](https://github.com/ofsazib/homebrew-tap)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
[![Platform: macOS 13+](https://img.shields.io/badge/macOS-13%2B-lightgrey)](https://github.com/ofsazib/openconnect-ui#install)
[![Rust MSRV](https://img.shields.io/badge/dynamic/toml?url=https://raw.githubusercontent.com/ofsazib/openconnect-ui/main/Cargo.toml&query=%24.workspace.package%5B%27rust-version%27%5D&label=rust)](rust-toolchain.toml)
[![Coverage](https://img.shields.io/codecov/c/github/ofsazib/openconnect-ui/dev)](https://codecov.io/gh/ofsazib/openconnect-ui)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen)](CONTRIBUTING.md)

| Menu-bar popover | Settings |
| --- | --- |
| ![The menu-bar popover, dark](docs/assets/popover-dark.png) | ![The Settings window, dark](docs/assets/settings-dark.png) |
| ![The menu-bar popover, light](docs/assets/popover-light.png) | ![The Settings window, light](docs/assets/settings-light.png) |

## Features

- **Profiles** for the protocols openconnect speaks (AnyConnect, GlobalProtect, Pulse, Juniper
  Network Connect, F5, Fortinet, Array), edited in Settings; import them from an AnyConnect XML
  profile or an openconnect command line.
- **Sign-in:** a password kept in the macOS Keychain, a one-time code prompt, a stored TOTP
  secret that answers the code prompt, or single sign-on in your default browser (AnyConnect).
- **Auto-reconnect** with backoff that tries the Session cookie first; suspend on sleep, resume
  on wake and react to network changes.
- **Server fingerprint** pinned on first connect, with a warning when it changes.
- **Kill switch** that blocks traffic outside the Tunnel (pf).
- **Trusted networks:** name the Wi-Fi networks that need no VPN; the app can disconnect when
  you join one.
- Per-Profile **split tunnel**, extra routes, DNS servers and search domains.
- Live traffic counters and a connection history; notifications for connected, connection lost,
  reconnected and failed.
- A Default Profile, connect on launch, a global shortcut, Open at login, and the `ocui`
  command-line tool.
- Dark and light themes that follow the system.

## Install

```sh
brew install --cask ofsazib/tap/openconnect-ui   # the full name also marks the cask trusted (Homebrew 7)
brew upgrade --cask openconnect-ui               # a newer release
```

The cask holds one app per architecture (Apple Silicon, Intel), built by CI from a version tag.
The apps are ad-hoc signed, not notarized
([ADR 0013](docs/01-technical-specs/01-architecture/decisions/0013-ad-hoc-signing-and-homebrew-tap.md)):
the cask removes the quarantine attribute, so Gatekeeper shows no prompt at the first launch. An
app downloaded by hand from a GitHub release needs System Settings → Privacy & Security →
**Open Anyway** once.

`brew install` asks for your password once (sudo) and installs the Helper, the root LaunchDaemon
that runs openconnect; when that step fails, or for an app installed by hand, the app asks for the
administrator password at first launch. Details (Open at login, upgrading, the Helper's files, a
manual install) are in the [user guide](docs/user-guide.md). What changed in each release:
[CHANGELOG.md](CHANGELOG.md).

## Usage

- Click the menu bar icon to open the popover: the Connection state with its Connect or
  Disconnect button, and the Profile list (click a row to connect it; the connected row shows
  Disconnect).
- Add and edit Profiles in Settings (Profiles tab): server, username, sign-in method, Reconnect
  policy, routes and DNS. Passwords and TOTP secrets go to the Keychain.
- From a terminal, link `ocui` once (Settings → General → Command-line tool shows the command),
  then:

  ```sh
  ocui status               # the Tunnel state, also without the app
  ocui list                 # the app's Profiles
  ocui connect "Example VPN"
  ocui disconnect
  ```

  Every command takes `--json`; the full reference and exit codes are in the
  [user guide](docs/user-guide.md).

## Uninstall

Settings → General → `Uninstall OpenConnect UI…` removes the Helper, its kill-switch rules and
the app (moved to the Trash); tick the box to also remove your settings, logs and saved
passwords. With Homebrew:

```sh
brew uninstall --cask openconnect-ui             # the app and its Helper; your settings stay
brew uninstall --zap --cask openconnect-ui       # also your settings, logs and Keychain items
```

Removing the Helper by hand and what each way leaves behind: [user guide](docs/user-guide.md).

## Build from source

On macOS 13 or later with the Xcode command-line tools, Homebrew, rustup, Node 20+ and GNU make 4+:

```sh
make host-tools   # the pinned toolchain and tools, then the security databases (network)
make check        # format, clippy, cargo check, tests with coverage, security
make bundle       # target/release/bundle/OpenConnect UI.app (ad-hoc signed)
```

Open the bundle from Finder (`open "target/release/bundle/OpenConnect UI.app"`): macOS 26 can hide
the menu-bar icon of an app started from an IDE's or a tool's shell. The development Helper
install, the integration test and the release targets are in the
[user guide](docs/user-guide.md) (_Development and release reference_).

## Architecture

- **Agent** (`crates/agent`): the menu-bar app. Profiles, the Keychain, the reconnect logic and
  the windows (egui).
- **Helper** (`crates/helper`): a root LaunchDaemon that starts and stops openconnect; it serves
  only its XPC Mach service.
- **core** (`crates/core`): the OS-neutral state machines, the Agent ⇄ Helper protocol and the
  parsers, with most of the tests.
- **ocui** (`crates/cli`): the command-line tool.

Ports and adapters: the macOS code sits behind traits in the Agent's `platform/` module (and the
Helper's). The
specs, standards and decisions are in [docs/01-technical-specs/](docs/01-technical-specs/).

## Security model

The project's rules ([AGENTS.md](AGENTS.md), _Non-negotiable invariants_), held by review and
by the tests the coding standards list:

- **Helper command set:** the Helper accepts only its fixed, versioned commands over its XPC
  Mach service, checks the peer of each message (uid; also the code signature when built with a
  team id), and takes no path, program or free-form argument from the Agent. It runs only its
  root-owned openconnect copy, checked against a hash manifest before each run.
- **VPN credentials only in the Keychain:** the VPN password, TOTP secret and Session cookie are
  stored only in the macOS Keychain, read just in time, and passed to openconnect on stdin
  (`--passwd-on-stdin` / `--cookie-on-stdin`): not in its arguments, environment, profiles.toml,
  logs or error messages.
- **No personal data in logs:** logs carry ids, with secrets redacted by type.

Report a vulnerability privately as [SECURITY.md](SECURITY.md) says.

## Contributing

Pull requests are welcome: start with [CONTRIBUTING.md](CONTRIBUTING.md) (setup, branch flow,
`make check`, task docs). Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

MIT, see [LICENSE](LICENSE). The app bundles openconnect and its libraries (LGPL and GPL
licensed, dynamically linked) and Rust crates under their own licences:
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
