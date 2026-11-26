# 016 — development plan

Task: [016-ocserv-integration-test-target-make-it.md](016-ocserv-integration-test-target-make-it.md) ·
branch `task/016-ocserv-integration-test-target-make-it` · run: quick · plan review: yes.

## Rulings taken (for the plan reviewer to confirm)

| # | Ruling | Why |
| --- | --- | --- |
| R1 | `crates/it` is a **separate cargo workspace** (its own `[workspace]`, `Cargo.lock`, lint table), and the root `Cargo.toml` gets `exclude = ["crates/it"]`. Not `default-members` (§10, non-binding). | Every gate command passes `--workspace` (`Makefile` lint/typecheck/build, `scripts/app-test.sh` nextest/llvm-cov/doctests), and `--workspace` ignores `default-members`; with a separate workspace `cargo metadata` of the root never lists `crates/it`, so no `make check` command can build it, by construction. §9b allows "or a separate workspace". |
| R2 | `make security` also scans `crates/it/Cargo.lock` (cargo audit `--file`, cargo deny `--manifest-path … --config deny.toml`, osv-scanner a second `--lockfile`); `make security-db` also runs `cargo fetch --locked --manifest-path crates/it/Cargo.toml`. | §9b "its dependencies still pass `make security`": a second lock file is otherwise unscanned. |
| R3 | The kill step sends **SIGKILL**: `sudo -n pkill -KILL -f '^<pinned path, dots escaped>( \|$)'`. | `pkill` defaults to SIGTERM, and openconnect logs the session off on SIGTERM/SIGINT (sends BYE), which invalidates the Session cookie; `reconnect_with_cookie` would then see `CookieRejected`. SIGKILL ends it without a logoff (the "connection lost" case the scenario stands for). |
| R4 | `make it` runs `sudo -v` once (the only prompt), and the kill is `tests/it/kill-openconnect.sh` (the only file with `sudo`), which the scenario calls through `OCUI_IT_KILL` (its absolute path, exported by `scripts/it.sh`). | The kill happens in the middle of a Rust scenario; the script is `make it`'s own step, called at that moment. |
| R5 | New prerequisite: **the Agent is not running** (`pgrep -x agent` exit 0 → exit 2, "quit OpenConnect UI first"). | A running Agent subscribes to the Helper; its cookie keeper stores every `CookieIssued` in the user's Keychain by Profile id (`crates/agent/src/runtime/cookies.rs`, `Issued(p)` → `set_cookie(p)`), which breaks §4c "none in the user's Keychain". |
| R6 | DTLS is off in `ocserv.conf` (no `udp-port`); only TCP 443 is published, on `127.0.0.1:<random port>`. | Docker publishes TCP and UDP on separate host ports; openconnect falls back to CSTP over TLS. Connect, reconnect and cookie reuse don't depend on DTLS (Known limit 5). |
| R7 | The random port is chosen by `scripts/it.sh` (`20000 + RANDOM % 40000`); a failing `docker run` removes the labelled container and retries with a new port, at most 5 attempts, then exit 1. | §8 "Port already in use → a new random port"; testable with a fake `docker`. |
| R8 | The gitleaks allow-list entry is the one fixture file `^tests/it/ocserv/it-user\.env$`, not all of `tests/it/`. | Narrower than §2 asks; the same string in any other file (including another file under `tests/it/`) still fails. |
| R9 | Exit codes of `scripts/it.sh` (closed list): `0` every scenario passed; `1` a build, lint, unit test, image build, `docker run` (5 attempts) or scenario failed; `2` usage error or a prerequisite failed (before any container starts); `130` / `143` interrupted (SIGINT / SIGTERM). | AC: prerequisite failure exit 2. |

## Architecture & Design

No product code changes (`crates/core`, `crates/agent`, `crates/helper` untouched). New files:

### `crates/it/` — package `ocui-it`, its own workspace (test-only, never built by `make check`)

- `Cargo.toml`: `[workspace]` (empty, it is its own root), `[package] name = "ocui-it"`, `publish = false`,
  edition/rust-version/licence copied from the root; deps: `ocui-core = { path = "../core" }`,
  `tokio` (`rt-multi-thread`, `net`, `io-util`, `time`, `macros`, `process`), `secrecy`, `serde_json`
  — same versions as the root's `[workspace.dependencies]`; `[lints]` a copy of the root's
  `[workspace.lints]` (`unsafe_code = "forbid"`, clippy pedantic + the deny list). `Cargo.lock` committed;
  every cargo call uses `--locked --target-dir target/it` (the root's git-ignored `target/`).
- `src/lib.rs` (`#![forbid(unsafe_code)]`), modules:
  - `client` — `Conn`: `UnixStream` to `SocketPath::production()`, `Hello{PROTOCOL_VERSION}` and its
    `Hello{2}` ack, then `request(&Request) -> Result<Reply, ItError>` (frames via
    `ocui_core::ipc::encode_zeroizing` / `FrameLen::from_header` / `decode_reply`); `Events`:
    a second `Conn` after `Subscribe {}`, `next(deadline) -> Result<Reply, ItError>` and
    `wait_for(deadline, pred) -> Result<Reply, ItError>` (reads events until `pred` matches; the
    deadline is one `tokio::time::timeout` around the whole wait). Every exchange has a deadline
    (handshake 5 s, command 30 s, state waits 60 s); `ItError` is a closed enum
    (`NotRunning`, `Io(kind)`, `TimedOut`, `Closed`, `BadReply`, `Protocol(IpcError)`).
  - `preflight` — `verdict(Result<Reply, ItError>) -> Verdict` (pure): `Ok(Status{state: Idle{}})` →
    `Verdict::Idle`; `Ok(Status{state: <any other kind>})` → `Verdict::Busy(kind)`; `Err(NotRunning |
    Io | TimedOut | Closed | Protocol(_))` → `Verdict::Unreachable`; any other `Ok(reply)` or
    `Err(BadReply)` → `Verdict::BadReply`. `Verdict::exit_code()`: `Idle` 0, `Unreachable` 3,
    `Busy` 4, `BadReply` 5 (exhaustive `match`, no wildcard over `Verdict`).
  - `fixture` — reads `tests/it/ocserv/it-user.env` (path from `CARGO_MANIFEST_DIR/../../tests/it/ocserv/it-user.env`)
    at run time: exactly two lines `IT_USER=<v>` and `IT_PASSWORD=<v>`, any other key, a duplicate or
    a missing key refused; the password goes straight into `WirePassword::parse(SecretString)`.
    The string is never in Rust source.
  - `env` — `ItEnv { port: u16, container: String, kill: PathBuf }` from `OCUI_IT_PORT`,
    `OCUI_IT_CONTAINER`, `OCUI_IT_KILL` (each required; port 1..=65535; container `[0-9a-f]{12,64}`;
    kill an absolute existing path), refusal names the variable.
  - `host` — macOS facts the scenarios assert, each read from a tool's output: `utun_interfaces()`
    (`ifconfig -l`, split on whitespace, names starting `utun`), `default_gateway()` (`route -n get
    default`, the `gateway:` and `interface:` fields), `docker_restart(container)`,
    `server_pin(container)` (`docker exec <c> sh -c 'openssl x509 -in /etc/ocserv/server-cert.pem
    -pubkey -noout | openssl pkey -pubin -outform der | openssl dgst -sha256 -binary | openssl base64 -A'`
    → `pin-sha256:<b64>` parsed with `Fingerprint`'s own rule), `kill_openconnect(kill)`
    (runs `OCUI_IT_KILL`, asserts exit 0 = a process was matched). All via `tokio::process::Command`
    with fixed argv (no shell for host commands; the `docker exec … sh -c` string is a constant).
  - `scenario` — `Ctx { env, conn, events, profile_id }`, `profile(pin: Option<&str>) -> ProfileWire`
    (`https://127.0.0.1:<port>`, protocol `anyconnect`, user `it-user`, a fresh `ProfileId`),
    `run(body)`: before → `Status` must be `Idle` (else the scenario fails, nothing sent); after
    (also on a failed body) → `Status`; when it names **this scenario's** `profile_id` and is not
    `Idle`, `Disconnect`; a state for another Profile is left alone and the scenario fails.
    `in_pool(ip)`: `10.217.66.0/24`, not `.0`, not `.255`.
- `src/bin/it-preflight.rs` — connects, `Ping` (prints the Helper version), `Status`, prints the
  state kind, exits `verdict(..).exit_code()`. No secret, no Profile.
- `tests/scenarios.rs` — the eight scenarios, each one `#[tokio::test(flavor = "multi_thread")]`
  named as in §2, each through `scenario::run`. `scripts/it.sh` runs them with `--test-threads=1`.

| scenario | sends (in order) | asserts |
| --- | --- | --- |
| `probe_then_pin` | `ProbeFingerprint{profile(no pin)}` | reply `Fingerprint{pin}`, `pin == host::server_pin(container)` |
| `connect_with_password` | `Subscribe`; `Connect{profile(pin), Password}` | `Connecting{profile_id}`; events reach `Connected{profile_id, ip}` with `in_pool(ip)`; a `CookieIssued{profile_id}` event; `default_gateway()` equals the value read before `Connect` |
| `disconnect_clean` | connect as above; `Disconnect` | `Disconnected{how: Clean}`; the utun that appeared after `Connect` (set difference of `utun_interfaces()`) is gone; `Status` `Idle` |
| `reconnect_with_cookie` | connect (password), keep the cookie; `host::kill_openconnect`; `Connect{profile(pin), Cookie(cookie)}` | event `Exited{profile_id, was_connected: true}` after the kill; second `Connected{profile_id, ip in pool}`; the second `Connect` frame's secret is `Secret::Cookie` (by construction: the call takes a `SessionCookie`) |
| `cookie_rejected_then_password` | connect (password), keep the cookie; `Disconnect`; `docker_restart`; wait until `ProbeFingerprint` answers `Fingerprint` (≤ 60 s); `Connect{…, Cookie}`; then `Connect{…, Password}` | event `Exited{reason: CookieRejected}`; then `Connected` with `ip` in pool |
| `wrong_password` | `Connect{profile(pin), Password(<fixture> + "-wrong")}` | event `Exited{reason: AuthFailed, was_connected: false}`; no `Connected` event before it |
| `pin_mismatch` | `Connect{profile(wrong pin = pin-sha256 of 32 zero bytes), Password}` | event `Exited{reason: CertMismatch{pin}}` with `pin == host::server_pin(container)` |
| `suspend_and_kick` | connect (password), keep the cookie; `Suspend`; `Connect{…, Cookie}`; `Kick` | `Suspended{how: Hangup}` and event `Suspended{profile_id}`; then `Connected` (ip in pool) and `default_gateway()` unchanged; `Kicked{}`; afterwards the stream reaches `Connected{profile_id}` within 60 s with no `Exited` event between `Kicked` and it, and `Status` is `Connected` |

### `tests/it/` — fixtures and the kill step

- `tests/it/ocserv/Dockerfile`: `FROM debian:bookworm-slim@sha256:<index digest>` (the multi-arch
  index digest, resolved once with `docker buildx imagetools inspect` and written in the file);
  `ARG OCSERV_VERSION=<v>` / `ARG OPENSSL_VERSION=<v>` (the bookworm versions at build time,
  recorded in the round log); `RUN apt-get update && apt-get install -y --no-install-recommends
  ocserv=${OCSERV_VERSION} openssl=${OPENSSL_VERSION} && rm -rf /var/lib/apt/lists/*`; a
  self-signed EC P-256 certificate (`openssl req -x509 … -subj /CN=ocui-it`) into
  `/etc/ocserv/server-{cert,key}.pem`; `COPY it-user.env` + `ocpasswd -c /etc/ocserv/ocpasswd it-user`
  fed the password on stdin, then the copied env file removed; `COPY ocserv.conf`; `EXPOSE 443/tcp`;
  `CMD ["ocserv", "--foreground", "-c", "/etc/ocserv/ocserv.conf"]`.
- `tests/it/ocserv/ocserv.conf`: `auth = "plain[passwd=/etc/ocserv/ocpasswd]"`, `tcp-port = 443`
  (no `udp-port`), `ipv4-network = 10.217.66.0`, `ipv4-netmask = 255.255.255.0`,
  `route = 10.217.66.0/255.255.255.0` (the only route: no default route), no `dns` line,
  `cookie-timeout = 300`, `isolate-workers = false`, `max-clients = 4`, `socket-file`, `run-as-user`
  per the Debian defaults.
- `tests/it/ocserv/it-user.env`: `IT_USER=it-user`, `IT_PASSWORD=<24 random chars>` — the only copy
  of the fixture password.
- `tests/it/kill-openconnect.sh <pinned openconnect path>`: `exec sudo -n pkill -KILL -f "^${escaped}( |$)"`
  where `escaped` is the path with `.` escaped (the path's charset is `A-Za-z0-9/._-`, checked by
  `core/build.rs`; the script refuses any other byte, exit 2).

### `scripts/it.sh` — `make it`'s driver (bash, `set -uo pipefail`)

`usage: bash scripts/it.sh --openconnect <abs path> [--docker-timeout <secs 1..60>]` (closed flag
list; anything else exit 2). Steps, in order:

1. Prerequisites (each failure: one stderr line naming the fix, exit 2, no `docker run`):
   a. `docker` on `PATH` — fix "install Docker Desktop and start it";
   b. `docker info` ends with 0 within `--docker-timeout` (default 5 s; a bash background job plus a
      poll, killed at the deadline; macOS has no `timeout`) — fix "start Docker Desktop";
   c. `--openconnect` path is an executable file — fix "run make helper-install";
   d. `pgrep -x agent` exit 1 (no process) — exit 0 → fix "quit OpenConnect UI (the Agent) first";
      any other status → refuse naming it;
   e. build + check `crates/it`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
      `cargo test --lib` (failure → exit 1);
   f. `cargo run --bin it-preflight`: `0` → go on; `3` → fix "the Helper is not installed or not
      answering: run make helper-install"; `4` → "the Helper is running a Tunnel: disconnect it
      first"; **any other status** → "Helper preflight failed (exit N)"; all exit 2;
   g. `sudo -v` — fails → "sudo is needed for the kill step", exit 2.
2. `trap cleanup EXIT`, `trap 'exit 130' INT`, `trap 'exit 143' TERM`; `cleanup` removes
   `docker ps -aq --filter label=ocui-it=1` with `docker rm -f` (nothing when the list is empty).
3. `cleanup` once (a previous run's leftovers).
4. `docker build -t ocui-it-ocserv:local tests/it/ocserv` (failure → exit 1).
5. Up to 5 times: port = `20000 + RANDOM % 40000`; `docker run -d --label ocui-it=1 --cap-add
   NET_ADMIN --device /dev/net/tun -p 127.0.0.1:$port:443/tcp ocui-it-ocserv:local`; success →
   container id from stdout; failure → `cleanup`, next port. Five failures → exit 1.
6. `OCUI_IT_PORT=$port OCUI_IT_CONTAINER=$id OCUI_IT_KILL=$PWD/tests/it/kill-openconnect.sh` (plus
   the pinned path as `OCUI_IT_OPENCONNECT`) `cargo test --locked --manifest-path crates/it/Cargo.toml
   --target-dir target/it --test scenarios -- --test-threads=1`; its status is the script's (0 / 1).
7. EXIT trap → `cleanup`.

### Makefile

`it: ## ocserv integration test: Docker, the installed Helper, sudo once for the kill step (human-run, not part of check; scripts/it.sh)`
→ `@$(TOOLS) rust` then `@id=$$(bash packaging/bundle-id.sh) && bash scripts/it.sh --openconnect "/Library/PrivilegedHelperTools/$$id.openconnect"`.
`.PHONY` gains `it`. `check` and its lock unchanged.

### Threads and IPC

- The scenarios are tokio tests run one at a time (`--test-threads=1`); each holds two connections
  to the Helper (commands, and one `Subscribe` stream read on the same task between commands).
- IPC: v2, production socket, the existing messages only (no new message).

## Guards

| guard | mechanism | invariant | threat line | allow-list (passes) | default branch |
| --- | --- | --- | --- | --- | --- |
| G1 busy refusal | `preflight::verdict` exhaustive `match` over `Result<Reply, ItError>` (by construction: the compiler checks every `TunnelState` kind is matched) + `scripts/it.sh` `case` on the exit status | a container starts only after the Helper answered `Status{Idle}` | protects a running user Tunnel from the scenarios' `Disconnect`/`Suspend`; doesn't stop the user connecting after the check (G4 covers that) | `Status{Idle{}}` → exit 0 → script goes on | every other reply / error → 3, 4 or 5; script: any status other than 0 → exit 2 (`*)` branch) |
| G2 label-scoped cleanup | by construction: the only `docker rm` argument list is `docker ps -aq --filter label=ocui-it=1` output; no `rm` by name | `make it` removes only containers carrying `ocui-it=1` | protects the user's other containers; doesn't protect a user container that carries the same label | ids from the label-filtered `ps` | no other `rm` call exists in the script |
| G3 prerequisites | `scripts/it.sh` checks 1a–1g, each an exit status (no output parsing) | no container starts unless all seven pass | stops a run that would hang (Docker down), fail late (no Helper) or write the user's Keychain (Agent running) | exit 0 of each check (1d: exit 1 of `pgrep`) | every other status → exit 2 with the fix |
| G4 own-Tunnel teardown | `scenario::run` compares `Status`'s `profile_id` with the scenario's fresh `ProfileId` | a scenario disconnects only a Tunnel it started | a user connect during the run is not torn down | `Status` naming this scenario's id | another id → no `Disconnect`, scenario fails |
| G5 kill pattern | `kill-openconnect.sh` builds an anchored pattern from the pinned path, refusing any byte outside `A-Za-z0-9/._-` | the kill matches only processes whose argv starts with the pinned openconnect path | protects the Helper (`….helper`) and other processes; doesn't tell this Helper's openconnect from another started at the same pinned path (only one Tunnel exists) | `^<escaped path>( |$)` | a path with another byte → exit 2, no `pkill` |
| G6 image pins (test-time) | `scripts/tests/it-dockerfile.test.mjs` tokenises the Dockerfile by its grammar (logical lines joined at `\`, instruction keyword + args; RUN split on `&&` into shell words; quotes, `$(`, backticks refused) | the image's base is pinned by digest and each apt package by version | stops a floating base or package; doesn't check what ocserv itself downloads (nothing) | instructions `FROM ARG RUN COPY EXPOSE CMD`; `FROM` exactly one word `<name>@sha256:<64 hex>`; RUN segments starting `apt-get update`, `apt-get install` (flags `-y`, `--no-install-recommends`; every package word `name=<value>`), `rm`, `mkdir`, `chmod`, `openssl`, `ocpasswd`, `.`/`printf` piping into `ocpasswd` | any other instruction, FROM form, RUN command, apt sub-command or unversioned package → test fails |
| G7 gitleaks path allow-list | `.gitleaks.toml` `[allowlist] paths` gains `'''^tests/it/ocserv/it-user\.env$'''` (gitleaks' own matcher) | the fixture password is accepted only in that file | stops the fixture string leaking into other files; doesn't stop it in that file's history | that one path (plus the existing `target/`, `.security-db/`) | every other path is scanned |

## Test Table

`status` for all rows: `planned`. Script tests (node, run by `make test` in `check`, no Docker):
`scripts/tests/it-script.test.mjs` with fake `docker`, `cargo`, `pgrep`, `sudo` on a temp `PATH`
(`<fake dir>:/usr/bin:/bin`), each logging its argv (and, for `cargo test`, the `OCUI_IT_*` env) to
a file; Rust rows run only in `make it` (human).

| source | test | red / green assertion | status |
| --- | --- | --- | --- |
| AC1, §13 l1 | `crates/it/tests/scenarios.rs::probe_then_pin` | green: `Fingerprint{pin}` == `server_pin`; red: a pin read from another cert (seen once by pointing `server_pin` at a temp cert) fails | planned |
| AC1, §13 l1 | `…::connect_with_password` | `Connecting{id}`, `Connected{id, ip∈10.217.66.0/24}`, `CookieIssued{id}`; red: `in_pool` unit row | planned |
| AC1, §13 l1 | `…::disconnect_clean` | `Disconnected{Clean}`; new utun gone; `Status Idle` | planned |
| AC1, §13 l1 | `…::reconnect_with_cookie` | `Exited{was_connected:true}` after kill; `Connected` after cookie `Connect` | planned |
| AC1, §13 l1 | `…::cookie_rejected_then_password` | `Exited{CookieRejected}`, then `Connected` | planned |
| AC1, §13 l1 | `…::wrong_password` | `Exited{AuthFailed, was_connected:false}`, no `Connected` before | planned |
| AC1, §13 l1 | `…::pin_mismatch` | `Exited{CertMismatch{pin}}`, `pin == server_pin` | planned |
| AC1, §13 l1 | `…::suspend_and_kick` | `Suspended{Hangup}`; cookie `Connected`; `Kicked{}`; `Connected` again, no `Exited`; `Status Connected` | planned |
| AC1 | `make it` run (human, Final runs) | exit 0, "8 passed" in cargo's summary | planned |
| AC2, §13 l2 | `it-script: docker not on PATH → exit 2, names Docker Desktop, no docker run` | exit 2; stderr contains `install Docker Desktop`; log has no `run` | planned |
| AC2, §8 l2, §13 l2 | `it-script: docker info hangs → exit 2 within the timeout` | `--docker-timeout 1`, fake `info` sleeps 30 s → exit 2 in < 5 s; stderr `start Docker Desktop`; the fake `info` process is gone afterwards | planned |
| AC2, §13 l2 | `it-script: docker info fails → exit 2` | fake `info` exit 1 → exit 2, `start Docker Desktop` | planned |
| AC2, §13 l2 | `it-script: pinned openconnect absent → exit 2, make helper-install` | `--openconnect <tmp>/missing` → exit 2, `make helper-install`; also a non-executable file → exit 2 | planned |
| AC2, §13 l2 | `it-script: Helper ping fails → exit 2, make helper-install` | fake `cargo run` exit 3 → exit 2, `make helper-install`, no docker `run`/`build` | planned |
| §8 l4, §13 l4 | `it-script: Helper busy → refuses` | fake `cargo run` exit 4 → exit 2, `disconnect it first`, no docker `run` | planned |
| G1 default | `it-script: an unknown preflight status refuses` | exit 7 (a status defined in the test) → exit 2, `Helper preflight failed (exit 7)` | planned |
| G1, §13 l4 | `crates/it/src/preflight.rs::tests::only_idle_passes` (in `make it` step 1e) | table: `Idle` → 0; `Connecting`, `Connected`, `Disconnecting`, `Exited`, `Suspended` → 4; `Err(NotRunning/TimedOut/Closed/Io/Protocol)` → 3; `Pong`, `Refused`, `Err(BadReply)` → 5 | planned |
| R5, G3 | `it-script: Agent running → exit 2` | fake `pgrep` exit 0 → exit 2, `quit OpenConnect UI`; `pgrep` exit 2 → exit 2 naming the status | planned |
| G3 | `it-script: sudo -v fails → exit 2` | fake `sudo` exit 1 → exit 2, `sudo is needed`, no docker `run` | planned |
| G3 order | `it-script: happy path call order` | log order: `docker info` → `pgrep` → `cargo fmt/clippy/test --lib` → `cargo run --bin it-preflight` → `sudo -v` → `docker ps -aq --filter label=ocui-it=1` → `docker build` → `docker run` (with `--label ocui-it=1 --cap-add NET_ADMIN --device /dev/net/tun -p 127.0.0.1:<p>:443/tcp`) → `cargo test --test scenarios -- --test-threads=1` with `OCUI_IT_PORT=<p>`, `OCUI_IT_CONTAINER=<id>`, `OCUI_IT_KILL=<abs>/tests/it/kill-openconnect.sh` → `docker rm -f <id>`; exit 0 | planned |
| AC3, §13 l3 | `it-script: a failing scenario removes the container` | fake `cargo test` exit 1 → script exit 1; last calls `ps --filter label` then `rm -f <id>` | planned |
| AC3, §13 l3 | `it-script: Ctrl-C during the scenarios removes the container` | spawn detached; wait for the fake `cargo test` marker file; `SIGINT` to the process group → exit 130; `rm -f <id>` logged | planned |
| AC3 | `it-script: SIGTERM removes the container` | as above with `SIGTERM` → exit 143 | planned |
| AC3 | `it-script: a failed image build leaves nothing` | fake `build` exit 1 → exit 1, no `run`, cleanup `ps` logged | planned |
| §8 l1 | `it-script: a failed docker run retries on a new port` | fake `run` fails once → second `run` with a different port, exit 0; fails 5× → exit 1, 5 `run` calls, `cleanup` after each | planned |
| §8 l3, G2 | `it-script: leftovers are removed by label before the build` | fake `ps` returns `aaa bbb` → `rm -f aaa bbb` before `build`; every `rm` argument came from a label-filtered `ps` | planned |
| G2 default | `it-script: no rm without the label filter` | across every case above, each `docker rm` call is preceded by a `ps -aq --filter label=ocui-it=1` call whose output it equals | planned |
| usage | `it-script: unknown flag / missing --openconnect / bad timeout → exit 2` | `--foo`, no args, `--docker-timeout 0`, `61`, `x` → exit 2 `usage:` | planned |
| G5 | `it-script: kill-openconnect refuses a path outside the charset` | `bash tests/it/kill-openconnect.sh '/a b'`, `'/a;b'`, `'/a*b'` → exit 2, fake `sudo` not called; `/Library/x.openconnect` → fake `sudo` argv `-n pkill -KILL -f ^/Library/x\.openconnect( |$)` | planned |
| AC4, §13 l5 | `scripts/tests/it-workspace.test.mjs: crates/it is not a root workspace member` | `cargo metadata --format-version 1 --no-deps --locked` at the root: no `workspace_members` / `workspace_default_members` entry whose manifest is under `crates/it/`; `crates/it/Cargo.toml` parsed by `cargo metadata --manifest-path crates/it/Cargo.toml --no-deps` has `workspace_root` = `crates/it` | planned |
| AC4, §13 l5 | check log (Final runs) | the `make test` writing-run log has no `ocui-it` / `crates/it` compile line | planned |
| AC4 | `it-workspace: make help lists it` | `make -s help` has a line `  it ` … `ocserv integration test` | planned |
| AC5, G6 | `scripts/tests/it-dockerfile.test.mjs: the real Dockerfile passes` | parse of `tests/it/ocserv/Dockerfile` → ok | planned |
| AC5, G6 default | `it-dockerfile: refused shapes` (constructs defined in the test) | `FROM debian:bookworm-slim`, `FROM debian`, `FROM --platform=x debian@sha256:…`, `FROM $BASE`, `ADD http://x /`, `RUN apt-get install -y ocserv`, `RUN apt-get install -y "ocserv=1"`, `RUN apt-get upgrade`, `RUN curl x`, `RUN wget x`, `RUN apt-get install -y ocserv=$(x)`, `HEALTHCHECK …`, `MYINSTR x` → each refused, naming the line | planned |
| AC6, G7, §13 l6 | `scripts/tests/app-security.test.mjs: fixture allowed only at its path` (needs gitleaks; skips naming `make host-tools` otherwise) | temp repo with the real `.gitleaks.toml`: the real `it-user.env` at `tests/it/ocserv/it-user.env` → `gitleaks dir` exit 0; same content at `src/it-user.env`, at `tests/it/other.env` and at `tests/it/ocserv/it-user.env.bak` → exit 1 | planned |
| AC6 | `make security` (Final runs, human or `make security` run) | passes with the fixture committed | planned |
| R2 | `app-security.test.mjs: run scans crates/it/Cargo.lock` (shim tests) | the shim log holds `cargo audit … --file crates/it/Cargo.lock`, `cargo deny --manifest-path crates/it/Cargo.toml … check --config deny.toml`, osv-scanner with both `--lockfile` | planned |
| AC7 | `connect_with_password`, `suspend_and_kick` default-gateway asserts | `gateway` and `interface` of `route -n get default` equal before and while `Connected` | planned |
| fixture | `crates/it/src/fixture.rs::tests` | two keys ok; missing / duplicate / unknown key / extra line refused | planned |
| env | `crates/it/src/env.rs::tests` | each missing var named; port 0 / 65536 / `x` refused; container `ABC` / 11 chars refused; relative kill path refused | planned |
| host parse | `crates/it/src/host.rs::tests` | `route -n get default` sample → gateway + interface; no `gateway:` → error; `ifconfig -l` sample → utun set | planned |
| pool | `crates/it/src/scenario.rs::tests::in_pool` | `10.217.66.2` true; `.0`, `.255`, `10.217.67.2`, IPv6 false | planned |
| §13 l7 | — | N/A — test harness; the product code is unchanged (§13 says so) | N/A — product unchanged |
| §8b | — | N/A — not security_sensitive or data_loss; its safety rule is G1 + G2 rows | N/A — see G1/G2 rows |
| §9b 000.01 Makefile | `it-workspace: make help lists it` + `check` recipe unchanged (diff) | as above | planned |
| §9b gitleaks | G7 row | as above | planned |
| §9b deny.toml | R2 row | as above | planned |

### §13 line → rows

| §13 line | rows |
| --- | --- |
| 1 eight scenarios | the eight `scenarios.rs` rows |
| 2 missing prerequisites | docker not on PATH, docker info hangs/fails, openconnect absent, Helper ping fails |
| 3 failing scenario / Ctrl-C | failing scenario, Ctrl-C, SIGTERM |
| 4 Helper `Connected` refuses | Helper busy (script), `only_idle_passes` (crate) |
| 5 `make check` doesn't compile crates/it | `it-workspace` metadata row, check-log row |
| 6 fixture planted elsewhere | gitleaks row |
| 7 Core / UI / OS | N/A row |

## Threat & Probe Matrix

| # | probe | expected | test |
| --- | --- | --- | --- |
| P1 | `pkill` with SIGTERM logs the session off | R3: SIGKILL; `reconnect_with_cookie` gets `Connected`, not `CookieRejected` | `reconnect_with_cookie`, kill-openconnect argv row |
| P2 | the Agent running stores the test cookie in the Keychain | R5 refusal | Agent running row |
| P3 | a user Tunnel up when `make it` starts | refused, exit 2, no container | Helper busy row, `only_idle_passes` |
| P4 | the user connects during the run | G4: no `Disconnect` of a foreign id; scenario fails | `scenario::run` (code review row in Self-review; not reproducible without a second client — Known limit 9) |
| P5 | Ctrl-C / SIGTERM / failure at each stage (build, run, tests) | container removed; exit 130/143/1 | the four cleanup rows |
| P6 | other containers on the host | never removed | G2 rows |
| P7 | ocserv pushes a default route or DNS | config has one `route` and no `dns`; gateway asserted unchanged | AC7 row |
| P8 | Docker Desktop hung | exit 2 after the timeout, no hang | docker info hangs row |
| P9 | port taken | retry with a new port | retry row |
| P10 | the fixture password in a log or a panic message | the password lives only in `WirePassword` (redacted `Debug`); assertions print `Reply` `Debug` (cookie, pin, IP redacted) | `fixture::tests` + code review |
| P11 | `wrong_password`: openconnect waits for a second password | stdin closed after one write → it ends; each wait has a 60 s deadline, so a hang fails instead of blocking | `wrong_password` |
| P12 | `Kick` without DTLS | SIGUSR2 reconnects CSTP; final state `Connected`, no `Exited` | `suspend_and_kick` |
| P13 | ocserv restart keeps the cookie | it doesn't (sec-mod memory); `CookieRejected` | `cookie_rejected_then_password` |
| P14 | a floating base or package | G6 | Dockerfile rows |
| P15 | the kill matching the Helper itself | anchored pattern on `….openconnect` | kill-openconnect row |
| P16 | an older installed Helper (protocol v1) | `Hello` refused → preflight exit 3 → "run make helper-install" | `only_idle_passes` (`Protocol(UnsupportedVersion)` → 3) |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| the user's Agent (Subscribe, cookie keeper, Reconnect policy, sleep/wake `Suspend`/`Kick`) | writes Keychain cookies for issued Profiles; sends Tunnel commands | yes: R5 refuses while it runs | Agent running row |
| a user Tunnel in the Helper's one slot | `Disconnect`/`Suspend` would end it | yes: G1 at start, G4 during | busy rows; Known limit 9 |
| other Docker containers / images | `rm -f` | yes: G2 | label rows; the image `ocui-it-ocserv:local` stays cached (§4c) |
| `make security` over a second lock file | deps unscanned | yes: R2 | R2 row |
| `scripts/app-related.mjs` | a `crates/it/` path is "any other path" → every member selected | not changed (widest selection is safe) | Known limit 10 |

## Outbound order

N/A — no product outbound call. The harness's network use (human-run): `docker build` pulls the
digest-pinned base and the version-pinned Debian packages; nothing else.

## Known limits

1. Needs a human (sudo for the kill step, the installed Helper, Docker); agents and `make check` don't run it (ADR 0003).
2. Covers ocserv/AnyConnect only.
3. openconnect's message table (007) is verified only for the lines these scenarios produce.
4. A pinned Debian package version that the mirror no longer carries fails `docker build` (exit 1); bump the `ARG` and the round log.
5. DTLS is off (TCP-only CSTP); DTLS paths are not covered.
6. The Agent check is `pgrep -x agent`: any process named `agent` makes `make it` refuse.
7. `crates/it` is linted and unit-tested by `make it` (step 1e), not by `make check`.
8. The kill relies on the `sudo -v` timestamp (default 5 min, per tty); a run longer than sudo's timeout fails the kill step (`sudo -n` exit 1) instead of prompting.
9. A user connecting during the run is detected (G4: the scenario fails) but not prevented; no test reproduces it.
10. `scripts/app-related.mjs` treats `crates/it/` changes as "any other path" (every member's tests run).

## Doc fixes

I don't edit the task doc; rows 1–6 are for the orchestrator.

| file:line | old | new |
| --- | --- | --- |
| docs/03-backlog/tasks/p01-mvp/016-ocserv-integration-test-target-make-it.md:47–48 (§2 `reconnect_with_cookie`) | `kill the openconnect child with \`sudo pkill -f <pinned openconnect path>\`` | `kill the openconnect child with \`sudo pkill -KILL -f <pinned openconnect path>\` (SIGKILL: SIGTERM would log the session off)` |
| …016….md:75–76 (§4c Processes and IPC) | `the kill step uses \`sudo pkill -f <pinned openconnect path>\` run by \`make it\` itself, the only sudo step` | `the kill step is \`tests/it/kill-openconnect.sh\` (\`sudo -n pkill -KILL -f\` on the pinned path, after \`make it\`'s one \`sudo -v\`), the only sudo step` |
| …016….md:89–90 (AC2) | `Each missing prerequisite (Docker down, Helper not installed or not answering, pinned openconnect missing)` | `Each missing prerequisite (Docker down, Helper not installed or not answering, pinned openconnect missing, the Agent running, sudo refused)` |
| …016….md:126–127 (§9b) | `the 19-target \`make help\` test updates to 20` | `\`make help\` lists 22 targets (21 before; no automated count test exists)` |
| …016….md:129–130 (§9b deny.toml) and :135–136 (§10) | `default-members` … `make it` runs \`cargo test -p it\`` | `\`crates/it\` is a separate workspace (root \`exclude\`); \`make security\` scans its \`Cargo.lock\`; \`make it\` runs \`scripts/it.sh\`` |
| …016….md:156–157 (§13 l5) | `asserted by \`cargo metadata\` default-members` | `asserted by \`cargo metadata\` workspace_members` |
| README.md:105–107 (Make targets) | `` `bundle`, `sign`, `notarize`. `` | `` `bundle`, `sign`, `notarize`, `helper-install`, `helper-uninstall`, `it`. `` |
| README.md (new section after "Install the Helper (development)") | — | `## Integration test (make it)`: prerequisites (Docker Desktop running, `make helper-install`, the Agent quit, no Tunnel up), what it touches (one utun interface and a `10.217.66.0/24` route while running, the `ocui-it-ocserv:local` image stays cached, containers labelled `ocui-it=1` removed), the one sudo prompt, exit codes (R9) |
| docs/01-technical-specs/07-coding-standards/app.md:33 (Layout) | after `crates/test-support/ …` | add `crates/it/  test-only, its own workspace (not built by make check): the make it ocserv client (package ocui-it)` and `tests/it/  make it fixtures: ocserv Dockerfile and conf, the fixture user, kill-openconnect.sh` |
| app.md:34 (Layout scripts) | `scripts/ check-tools.sh, check-workers.sh, app-test.sh, app-related.mjs, app-security.sh,` | `… app-security.sh, it.sh,` |
| Makefile:72 (`security` help) | `osv-scanner (Cargo.lock)` | `osv-scanner (Cargo.lock, crates/it/Cargo.lock); cargo audit and cargo deny also over crates/it` |
| scripts/app-security.sh:5–11 (header) | `cargo audit, cargo deny check, osv-scanner (Cargo.lock)` / `every crate in Cargo.lock (cargo fetch, all targets)` | `… over Cargo.lock and crates/it/Cargo.lock` / `every crate in both lock files` |
| .gitleaks.toml:1–2 (comment) | `Paths skipped (closed list): build output and the security databases` | `Paths skipped (closed list): build output, the security databases, and the make it fixture tests/it/ocserv/it-user.env` |

## Step-by-Step Instructions

1. Tests first (red): `scripts/tests/it-script.test.mjs`, `scripts/tests/it-dockerfile.test.mjs`,
   `scripts/tests/it-workspace.test.mjs`, the gitleaks and R2 shim cases in
   `scripts/tests/app-security.test.mjs`. Run `make x CMD="node --test scripts/tests/it-*.test.mjs scripts/tests/app-security.test.mjs"` → red.
2. `scripts/it.sh` (steps 1–7 above) and `tests/it/kill-openconnect.sh` → script rows green.
3. `tests/it/ocserv/{Dockerfile,ocserv.conf,it-user.env}`; resolve the base digest and the two
   package versions (`docker buildx imagetools inspect debian:bookworm-slim`, `apt-cache policy`
   in that image); Dockerfile rows green.
4. `.gitleaks.toml` path; `scripts/app-security.sh` second lock file (run + fetch) → gitleaks and
   R2 rows green.
5. `crates/it/` (Cargo.toml, `Cargo.lock` via `cargo generate-lockfile` then `--locked`, `src/`
   modules with their unit tests, `src/bin/it-preflight.rs`, `tests/scenarios.rs`); root
   `Cargo.toml` `exclude`; `Makefile` `it` target + `.PHONY` → workspace rows green;
   `cargo test --lib` and `cargo clippy` of `crates/it` green.
6. Docs: README, app.md Layout, Makefile help text, app-security.sh header, `.gitleaks.toml` comment.
7. Commits: `test(it): …`, `feat(it): …`, `docs(it): …` (task 016). Final writing run `make test`
   on a clean tree; `make it` is a human row (Final runs / QA) unless Docker and the Helper are
   available to the implementer, in which case it runs once and its result goes in the round log.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G7 each have invariant, threat line, allow-list, default branch and the exact refusal (exit 2 + fix text; G6 test failure; G7 gitleaks exit 1); default-branch tests use test-defined constructs (exit 7, `MYINSTR`, `/a;b`) |
| 2 Kinds | pass | closed lists: `TunnelState` kinds (6, compiler-checked), `ItError` (6), prerequisites (7), exit codes (R9), Dockerfile instructions/RUN commands (G6), env vars (3), fixture keys (2); searched `grep -n "pub enum\|^    [A-Z]" crates/core/src/ipc/tunnel.rs` for the full state/reason lists |
| 3 Locks | N/A — no lock; `make it` does not take the heavy-run lock (it builds a separate workspace into `target/it`) |
| 4 Tests | pass | every AC (7), §8 (4 + limits), §13 (7) and §9b (3) line maps to a row (§13 line → rows table); human-only rows (eight scenarios, `make it`, `make security`) are marked as such |
| 5 Known limits | pass | 10 limits; 1–3 copied from §8; 4–10 are new and listed for §8 (orchestrator adds them to the task doc) |
| 6 Siblings | pass | `grep -rn "CookieIssued\|set_cookie" crates/agent/src` → the cookie keeper (R5); `grep -n -e "--workspace" Makefile scripts/*.sh` → 6 hits, the reason for R1; `grep -rn "Cargo.lock" scripts Makefile` → app-security.sh lines 7, 11, 41, 79 (R2); app-related.mjs classification read (Known limit 10) |
| 7 Doc fixes | pass | `grep -rn -e "make it" -e "crates/it" -e "default-members" docs README.md .claude/*.md` → tech spec §8 l54 and ADR 0003 (still true, no change), 018 task (still true); README Make targets list (stale: lacks helper-install/uninstall, row added); app.md Layout (rows added); `grep -n "19" …000.01*` → only the dev-done logs (history, not changed) |
| 8 Outbound order | N/A — no product outbound call |
| 9 Stale text | pass | no open decision; rulings R1–R9 are stated as decisions for the reviewer; no non-Rust/JS idiom |
