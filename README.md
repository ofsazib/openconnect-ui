# OpenConnect UI

A native macOS menu-bar app, written in Rust, that manages OpenConnect VPN connections. This is the
walking skeleton: the menu-bar Agent (a tray item with "Quit"), the Helper (answers `Ping` on its Unix
socket) and the OS-neutral `core` crate with the Agent ⇄ Helper protocol.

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

The Helper, on a socket you choose (the production path `/var/run/dev.ofsazib.openconnect-ui/helper.sock`
needs the install step a later task adds):

```sh
cargo run -p helper -- --socket /tmp/ocui-test.sock     # prints "ready"; Ctrl-C removes the socket
cargo run -p agent -- --ping-helper --socket /tmp/ocui-test.sock
# helper 0.1.0                                            exit 0; exit 1 naming the socket when no Helper runs
```

`helper --allowed-uid <uid>` sets the only UID allowed to connect (default: the console user).

Both binaries take `--log-level <trace|debug|info|warn|error>` (default `info`; the `RUST_LOG`
environment variable is ignored). The Agent logs to
`~/Library/Logs/dev.ofsazib.openconnect-ui/agent.log.<YYYY-MM-DD, UTC>` (dir `0700`, files `0600`;
stderr with one `log_dir_unusable` warning when that directory is a symlink or not a directory, can't be created or given its mode, or `HOME` is unset,
empty or relative; a directory that exists but can't be written drops lines silently). The Helper logs to `/Library/Logs/dev.ofsazib.openconnect-ui/helper.log.<YYYY-MM-DD, UTC>`
when it runs as root (dir `0755`, files `0644`), and to stderr otherwise. Each binary keeps its 7
newest dated files, each capped at 10 MiB.

## Bundle, sign, notarize

```sh
make bundle      # target/release/bundle/OpenConnect UI.app, ad-hoc signed; checks its Info.plist
open "target/release/bundle/OpenConnect UI.app"
make sign SIGN_IDENTITY="Developer ID Application: <name> (<team id>)"   # human or release job
make notarize NOTARY_PROFILE=<keychain profile>                          # human or release job
```

`sign` and `notarize` print what they need and stop when `SIGN_IDENTITY` / `NOTARY_PROFILE` is not set.
The notary profile is made once with `xcrun notarytool store-credentials`; no password goes in the
Makefile or the environment.

## Make targets

`make help` lists them: `help`, `fmt`, `lint`, `typecheck`, `test`, `test-related`, `security`,
`security-db`, `check`, `preflight`, `tools-up`, `tools-down`, `x`, `dev`, `host-tools`, `build`,
`bundle`, `sign`, `notarize`. `make check` (fmt check, clippy, cargo check, tests with coverage,
security) must pass before every push.

`TEST_WORKERS` is `0` (serial) or a whole number up to this host's cap (cores minus the reserve in
`.claude/PARALLEL.md`); in a parallel worktree a value that is not a whole number stops make; `make x`
needs `CMD`.

## Docs

Requirements, architecture, coding standards and the backlog are under `docs/` (map:
`docs/README.md`); the rules for coding agents are in `AGENTS.md`.
