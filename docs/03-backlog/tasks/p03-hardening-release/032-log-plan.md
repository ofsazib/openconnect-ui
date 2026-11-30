# 032 — development plan

Task: [Desktop] Kill switch that blocks traffic outside the Tunnel with pf · branch
`task/032-kill-switch-that-blocks-traffic-outside-the-tunnel-with-pf` · run: quick ·
security_sensitive · plan review: yes · base `origin/dev` 0574625.

## Decisions for plan review

The task doc leaves these open, or the code forces a choice. _Built_ is what the build does unless
plan review rules otherwise. Each one that changes a task-doc sentence has a _Doc fixes_ row.

| #   | Question | Built | Alternative | Where it bites |
| --- | --- | --- | --- | --- |
| D1  | Order of the arm steps (§2 says load, then write state) | `pfctl -E` (token) → write state file (`active`, token) → load the anchor → spawn. A failure of a step rolls back only what this arm acquired: flush the anchor, `pfctl -X <new token>`, delete the state file it wrote | §2's order (load → write) | A Helper crash between load and write would leave rules and no state file; the next start flushes them (a leak). State-first makes that crash fail closed (the restart reloads) |
| D2  | When the arm runs relative to `verify()` and who sends it | The Tunnel actor sends `Arm` to the kill-switch worker at `Effect::Start` (same actor step as the `Connect`), the start task awaits its reply first, then `verify()`, then spawn. `Disconnect`, `KillSwitchOff` and `Kick` go to the same FIFO channel from the same actor, so their order is the order the actor took the commands | Arm after `verify()` from the start task (needs an epoch counter so a `Disconnect` that the actor took earlier wins) | A `Connect` whose `verify()` or spawn fails after a fresh arm leaves the rules up (fail closed; the menu shows `Turn Off Kill Switch`). Known limit 13 |
| D3  | How openconnect reaches the gateway on a new spawn while DNS is blocked (010's reconnect spawns a new process that resolves the host again) | When armed and the server host is a DNS name, `args::build` gets `--resolve=<host>:<first gateway address>` (host from the validated `ServerUrl`, address a typed `Gateway`). IP-literal hosts: no flag. No kill switch: no flag | Pass DNS (UDP/TCP 53) to the system resolvers (a DNS leak path; resolver discovery) | openconnect's argv gains one element; 005's argv tests gain rows. `--resolve` exists since openconnect 8.0 (pinned v9.x); its IPv6 form is unverified → QA, Known limit 12 |
| D4  | §8 "re-resolved on each user connect" — the Helper can't tell a user `Connect` from 010's | An `Arm` for the Profile that holds the active switch reuses the stored addresses (no `getaddrinfo`); an `Arm` while inactive resolves; an `Arm` for another Profile while active resolves with the old rules still up (a failure → `KillSwitchFailed`, old rules kept) | Resolve on every `Arm` | DNS is blocked while active, so a reconnect's resolve would fail. Doc fix row on §8 |
| D5  | A `Connect` of a Profile with `kill_switch = false` while the switch is active | The actor sends `Disarm` (= clear) at `Effect::Start`; its failure → `KillSwitchFailed`, nothing spawned | Keep the old rules (the new Profile's gateway is blocked anyway) | The user chose a Profile without the switch |
| D6  | Which `Disconnect` clears | Every `Disconnect` command the actor takes, in every phase (also one refused `NotConnected`): the Agent sends it only for user clicks (menu `Disconnect`, Cancel of the OTP dialog, Quit-and-disconnect) | Only an accepted one | A user Disconnect after the Tunnel already `Exited` still clears |
| D7  | How the Agent learns the switch state | `Reply::Status { state, kill_switch }` (`KillSwitchStatus`: `Active` / `Inactive`); a new stream event `Reply::KillSwitchChanged { kill_switch }`, sent right after the first `StateChanged` of a `Subscribe` and on each change. The Tunnel `Machine` holds the status (`Input::KillSwitch(status)` → `Effect::PublishKillSwitch` iff changed) | Add `kill_switch` to every `StateChanged` | One new reply variant; every exhaustive `Reply` match in the Agent gains a row |
| D8  | Interface pass for the Tunnel | One rule `pass quick on { utun0 … utun63 } all` (64 names from integers 0..=63) | `on utun` (an interface group; Darwin's pf adds no driver groups, unverified) or per-run names | Unverified: pf loading rules for absent interfaces → QA, Known limit 12; `utun64+` is blocked (Known limit 8) |
| D9  | Flush command | `pfctl -a <anchor> -F rules` | `-F all` (also flushes global states and counters, not anchor-scoped) | Other apps' connections are untouched |
| D10 | Token width | Stored and parsed as a decimal string of 1–20 digits that fits `u64` | TOML integer (i64; pf tokens are `uint64_t` and exceed `i64::MAX`) | State file key `token = "…"` |
| D11 | State file keys | `schema_version = 1`, `active = true`, `profile_id`, `gateways`, `port`, `allow_lan`, `token` (closed list; `port` added: the gateway pass rule needs it) | §2's five keys | Doc fix row on §2 |
| D12 | Tampered state file (Guard 2) | Safe rules (lo0, utun, DHCP, block) with a fresh token; the file's own token is never released (it may be another app's); the file is replaced by a valid safe record through temp + rename when its directory passes the check, else the safe state is kept in memory only | Leave the file | A restart keeps failing closed until `KillSwitchOff` |
| D13 | Non-root Helper without the test flag | The kill switch is `Unavailable`: no restore, no pfctl run; `Arm` → `KillSwitchFailed`; `Disarm`/`Clear`/`Reload` with nothing active → no-op | Run `/sbin/pfctl` anyway | Every existing e2e test runs the Helper as the user; none may run the real pfctl |
| D14 | Test seam for the binary | Debug-only flag `--test-killswitch-dir <absolute dir>`: pfctl program `<dir>/pfctl`, state dir `<dir>/state`, required owner the Helper's euid, compiled out of release builds (like `--test-openconnect-dir`) | Unit tests only | §8b "through the full app" needs the binary; app.md's closed list of test-only flags gains one row |
| D15 | `Turn Off Kill Switch` while the Reconnect policy runs | The click also cancels the Reconnect policy (`Effect::CancelReconnect`), so 010 does not re-arm seconds later | Keep reconnecting | The user's escape holds |
| D16 | Menu row placement (§2: "while active and not connected") | New status row after `Connecting` and before `Disconnecting`: link `Up`, switch `Active`, state `Idle`, `Exited`, `Suspended` or `Disconnecting`, no reconnect row and no sign-in/OTP row → icon `Error`, `Kill switch on — internet blocked`. The item `Turn Off Kill Switch` is shown whenever link is `Up`, the switch is `Active` and the state is not `Connected` (any status row) | The row first | The informative reconnect / connecting rows keep winning; the escape item is always there |
| D17 | LAN pass rule shape | `pass out quick <af> from any to <net>` and `pass in quick <af> from <net> to any` | `pass quick from <net>` / `to <net>` without direction | `pass out … from <lan>` would pass all egress (our own address is in the LAN) |
| D18 | LAN subnet allow-list | IPv4 prefix 8..=32, IPv6 prefix 16..=128, not multicast; host bits masked; at most 16 (`MAX_LAN_NETS`), later ones dropped; a refused subnet is skipped alone with one `lan_net_refused` warning (prefix length only) | Skip the whole LAN pass on any refusal | §8b's `0.0.0.0/0` row; `/1`–`/7` refused too |
| D19 | Gateway allow-list | After mapping IPv4-mapped IPv6 to IPv4: IPv4 not unspecified, not broadcast, not multicast; IPv6 not unspecified, not multicast; de-duplicated in `getaddrinfo` order; at most 16 (`MAX_GATEWAYS`); zero left → `NoGateway` (`KillSwitchFailed`) | Only refuse `0.0.0.0` and `::` | §8b names two; mapped and multicast shapes widen the same hole |
| D20 | Protocol version | Stays 2 (tasks 025/026 added required wire fields without a bump; Agent and Helper ship from one build) | Bump to 3 | A mixed install answers `Malformed` instead of `UnsupportedVersion` |
| D21 | Uninstall (002) | `do_uninstall`, before `unload`: `pfctl -a <anchor> -F rules` (via `PATH`, like `launchctl`), `pfctl -X <token>` when the state file's `token` line is exactly `token = "<1-20 digits>"` (best effort), remove the state file, `rmdir` the state dir if empty | Flush only | 029's `Remove Helper` is not merged (Known limit 10) |
| D22 | Deadlines | One 5 s budget per worker op (`KILLSWITCH_DEADLINE`): resolve and each pfctl run get the time left; a pfctl run past it is killed and reaped. The start task waits at most `ARM_WAIT` = 12 s for the arm reply (one queued op ahead + its own) → `KillSwitchFailed` | Per-step 5 s | §4c "5 s bound" |

## Architecture & Design

### Core (OS-neutral, `ocui-core`) — new module `killswitch/`

- `killswitch/mod.rs`: constants `ANCHOR = "com.apple/250.<BUNDLE_ID>"` (built with `concat!` from the build-time id; a test asserts the literal `com.apple/250.dev.ofsazib.openconnect-ui`), `PFCTL = "/sbin/pfctl"`, `MAX_GATEWAYS = 16`, `MAX_LAN_NETS = 16`, `UTUN_COUNT = 64`, `KILLSWITCH_DEADLINE = 5 s`, `ARM_WAIT = 12 s`, `MAX_STATE_BYTES = 4096`; `KillSwitchStatus { Active, Inactive }` (serde, wire); re-exports.
- `killswitch/addr.rs`: `Gateway` (private `IpAddr`, `Gateway::new(IpAddr) -> Result<Gateway, AddrRefusal>`, D19), `GatewaySet` (1..=16, `from_resolved(impl IntoIterator<IpAddr>) -> Result<GatewaySet, AddrRefusal::NoGateway>` dedup + cap + one count of refused), `LanNet` (private address + prefix, `LanNet::from_iface(addr, netmask) -> Result<LanNet, AddrRefusal>`, D18). `Debug` prints family and counts only.
- `killswitch/rules.rs`: `RuleInput { gateways: Option<GatewaySet>, port: u16, lan: Option<Vec<LanNet>> }` (`None` gateways = safe mode); `fn build(&RuleInput) -> Rules` (a `String` newtype whose only constructor is `build`). Fixed templates (closed list, in order):
  1. `pass quick on lo0 all`
  2. `pass quick on { utun0 utun1 … utun63 } all`
  3. per gateway: `pass out quick inet|inet6 proto { tcp udp } from any to <addr> port <port> keep state`
  4. `pass quick inet proto udp from any port 68 to any port 67 keep state` and `… port 67 to any port 68 keep state`
  5. with `allow_lan`: per net `pass out quick <af> from any to <net> keep state`, `pass in quick <af> from <net> to any keep state`; then `pass out quick inet from any to 224.0.0.0/4 keep state`, `pass in quick inet from any to 224.0.0.0/4 keep state`, the same two for `inet6 … ff02::/16`
  6. `block drop quick all`
  Each line ends with `\n`. Values are written only through `Display` of `Ipv4Addr`/`Ipv6Addr`, `u8` prefix and `u16` port.
- `killswitch/pf.rs`: `PfCommand` closed enum: `Enable` → `["-E"]`, `Release(Token)` → `["-X", <u64>]`, `Load` → `["-a", ANCHOR, "-f", "-"]`, `Flush` → `["-a", ANCHOR, "-F", "rules"]`; `fn argv(&self) -> Vec<String>`; `fn stdin(&self) -> bool` (`Load` only). `Token(u64)`, `Token::from_enable_output(&[u8]) -> Result<Token, BadToken>`: exactly one line `Token : <1-20 digits>` fitting u64 (stderr and stdout both scanned, line by line, max 4096 bytes read).
- `killswitch/state.rs`: `StateRecord { profile_id: Option<ProfileId>, gateways: Option<GatewaySet>, port: u16, allow_lan: bool, token: Token }` (gateways `None` = safe record); `encode(&StateRecord) -> String`; `decode(&[u8]) -> Result<StateRecord, Tampered>`: ≤ `MAX_STATE_BYTES`, UTF-8, TOML into a `deny_unknown_fields` raw struct with every key required, `schema_version == 1`, `active == true`, each gateway through `Gateway::new`, `port` 1..=65535, `token` digits. Every other input → `Tampered` (no detail kept).
- `killswitch/controller.rs`: `Controller<O: PfOps>` pure sequencing over a trait `PfOps` (the platform: `resolve(host, port, deadline)`, `lan_nets(deadline)`, `pf(cmd, stdin: Option<&Rules>, deadline) -> Result<PfOutput, PfError>`, `read_state() -> StateRead { Absent | Valid(StateRecord) | Tampered | DirRefused }`, `write_state(&StateRecord) -> io::Result<()>`, `delete_state() -> io::Result<()>`, `now() -> Instant`). Ops (closed list): `restore()`, `arm(ArmRequest)`, `disarm()` (= `clear`), `reload()`, `status()`. In-memory `Option<Active { record, from_file_ok }>`. Every op renders the whole rule text before its first `pf` call (Outbound order). `ArmRequest { profile_id, host: ArmHost (Name(String from ServerUrl) | Ip(IpAddr)), port, allow_lan }` — no free text: `ArmHost::Name` is the validated host of `ServerUrl` and reaches only `getaddrinfo` and openconnect's `--resolve`, never rules or pfctl argv. `ArmOutcome { resolve: Option<IpAddr> }` / `KillSwitchError { Resolve, NoGateway, Pf(PfError), State, TimedOut, Unavailable }`.
- `profile`: `ProfileInput` gains `kill_switch: bool`, `allow_lan: bool`; `ProfileFields` gains both with accessors; `to_input` copies them; `Field::KillSwitch`, `Field::AllowLan` (keys `kill_switch`, `allow_lan`); `ServerUrl::endpoint() -> (ArmHost-ready host text without brackets, port u16, default 443)`.
- `profile/codec.rs`: `SCHEMA_VERSION = 5`, `PROFILE_KEYS` = v4 keys + `kill_switch`, `allow_lan` (13); `PROFILE_KEYS_V4` = today's 11; v1–v4 files read with their lists and get both `false`; a v5 boolean key is optional (absent `false`), a non-boolean → `BadValue` at its line; writing emits both on every Profile.
- `ipc`: `Request::KillSwitchOff {}` (empty body, `deny_unknown_fields`), `KNOWN_REQUESTS` 11; `Reply::KillSwitchCleared {}`, `Reply::KillSwitchChanged { kill_switch }`, `Reply::Status { state, kill_switch }`; `TunnelError::KillSwitchFailed`; `TunnelCommand::KillSwitchOff`; `ServerSession`: `Ready` + `KillSwitchOff` → `Step::Tunnel`, `AwaitHello` → `OutOfOrder`, `Subscribed` → `Malformed`; `ProfileWire` raw struct gains required `kill_switch: bool`, `allow_lan: bool`.
- `tunnel.rs` (`Machine`): `StartResult::KillSwitchFailed` joins the `Unavailable | SpawnFailed` arm → `Refused { KillSwitchFailed }`, `Idle`; field `kill_switch: KillSwitchStatus`; `Input::KillSwitch(status)` → `[Effect::PublishKillSwitch(status)]` iff changed (any phase, no tunnel-state publish); `Input::KillSwitchOff { ticket }` → `Effect::ClearKillSwitch { ticket }` (any phase; the actor answers from the worker's result); `Status` reply carries the field.
- `openconnect/args.rs`: `build(fields, auth)` unchanged; new `build_with_resolve(fields, auth, Option<IpAddr>)` appends `--resolve=<host>:<ip>` only for a DNS-name host (D3).
- `ui_model`: `UiModel.kill_switch: KillSwitchStatus` (set by `on_kill_switch`, reset to `Inactive` on `HelperDown`), status row and item per D16, `MenuId::KillSwitchOff` (`kill_switch_off`), `Effect::KillSwitchOff`, `Notice::KillSwitchFailed` (`Error: kill switch could not be set up`), `reconnect::FailKind::KillSwitchFailed` (counted, retried like `SpawnFailed`).
- `settings_model`: `Fields.kill_switch`, `Fields.allow_lan`; `SettingsMsg::SetKillSwitch(bool)`, `SetAllowLan(bool)` (stored even while the switch is off; the view disables the `Allow local network` box then).

### Helper (`crates/helper`)

- `platform/pf.rs` (macOS adapter, behind `PfOps`): `PfctlRunner { program: PathBuf }` runs `Command::new(program).args(cmd.argv()).env_clear()` with stdin piped only for `Load` (the rules written then closed), stdout/stderr piped (read up to 4096 bytes each), waits with `try_wait` polling every 10 ms until the deadline, then `kill` + `wait` on its own `Child` (→ `PfError::TimedOut`); non-zero exit → `PfError::Exit`; spawn error → `PfError::Spawn(kind)`. `resolve`: `(host, port).to_socket_addrs()` on a spawned thread, `recv_timeout(deadline)`. `lan_nets`: `nix::ifaddrs::getifaddrs` (nix feature `net`), interfaces `IFF_UP`, not `IFF_LOOPBACK`, name not starting with `utun`, each address + netmask through `LanNet::from_iface`.
- `platform/state_file.rs`: `StateDir { dir, required_owner }`: `ensure()` creates the dir 0755 (root:wheel via `fchown_root_wheel` when euid 0) or checks it: `lstat` is a directory, not a symlink, owner = required, no group/other write bit; `read()`: `open(O_RDONLY|O_NOFOLLOW|O_NONBLOCK)`, `fstat`: regular file, owner = required, mode `& 0o7777 == 0o600`, `nlink == 1`, size ≤ 4096 → `state::decode`; ENOENT → `Absent`; `ELOOP` (symlink) and every other refusal → `Tampered`; `write()`: temp `killswitch.toml.new` with `O_CREAT|O_EXCL|O_NOFOLLOW` 0600 (a leftover temp is unlinked first), write, `fsync`, `rename`; `delete()`: `unlink` (ENOENT ok).
- `killswitch/mod.rs` (new): the worker — one OS thread owning `Controller<PlatformOps>`, fed by a `std::sync::mpsc` channel of `Job { Restore, Arm(req, oneshot), Disarm(oneshot), Clear(oneshot), Reload }`; publishes `KillSwitchStatus` on a `tokio::sync::watch`. `KillSwitchHandle` (clone): `arm(req) -> oneshot::Receiver<Result<ArmOutcome, KillSwitchError>>` and `clear()` / `disarm()` / `reload()` send synchronously (unbounded channel: each job comes from one Tunnel-actor command, and the actor's command channel is bounded at 64); `restore().await`; `status_rx()`. `KillSwitchConfig { Production, Test { dir }, Unavailable }` (D13/D14).
- `tunnel/mod.rs`: `TunnelConfig` gains `kill_switch: KillSwitchHandle`; the actor selects on `status_rx.changed()` → `Input::KillSwitch`; `Effect::Start` → `arm` (Profile `kill_switch`) or `disarm` (else), the receiver passed to `start::start`; `TunnelCommand::Disconnect` → `clear()` before feeding the machine (D6); `TunnelCommand::Kick` → `reload()` before feeding; `Effect::ClearKillSwitch { ticket }` → `clear()` then a spawned task maps the result to `KillSwitchCleared {}` / `Refused { KillSwitchFailed }`; `Effect::PublishKillSwitch` → broadcast `StreamEvent::KillSwitch(status)`; `Subscription.first_kill_switch`.
- `tunnel/start.rs`: first `timeout(ARM_WAIT, arm_rx)` → `Err`/timeout → `StartOutcome::KillSwitchFailed`; then `verify()`; argv from `args::build_with_resolve(.., outcome.resolve)`.
- `server/mod.rs::serve`: `killswitch::spawn(cfg)` then `handle.restore().await` before `tunnel::spawn`, `announce_ready()` and the accept loop. `server/connection.rs`: the subscriber writes `KillSwitchChanged` after the first `StateChanged` and for each `StreamEvent::KillSwitch`.
- `cli.rs`: `--test-killswitch-dir` (debug only, absolute). `lib.rs::start_with` picks the `KillSwitchConfig`.

### Packaging

- `packaging/helper-install.sh`: `paths()` gains `KS_DIR=$PREFIX/Library/Application Support/$BUNDLE_ID`, `KS_STATE=$KS_DIR/killswitch.toml`; `do_uninstall` runs `release_kill_switch` before `unload` (D21); header paths list updated.

### Agent (`crates/agent`)

- `runtime/helper_client.rs`: `Step::KillSwitch` for `KillSwitchChanged` → `UiMsg::KillSwitch(status)`; `KillSwitchCleared` on a stream → `Step::Down`.
- `runtime/connect.rs`: `kill_switch_off_task(socket)` sends `KillSwitchOff {}` (result logged by kind); `outcome_of` maps `KillSwitchFailed` → `Notice::KillSwitchFailed`; `reconnect.rs::outcome_of_reply` → `FailKind::KillSwitchFailed`.
- `ui/controller.rs`: `Effect::KillSwitchOff` → spawn `kill_switch_off_task` on the runtime (never on the UI thread) and `DriverMsg::Cancel` when reconnecting (D15).
- `ui/settings_view.rs`: two checkboxes `Kill switch` and `Allow local network` under the DNS section, each with a one-line weak label: `Blocks traffic outside the VPN from Connect until you disconnect.` / `Lets this Mac reach devices on the local network while blocked.`; AccessKit labels equal the visible text.

### Threads

| Piece | Thread |
| --- | --- |
| Rule builder, state codec, Controller | wherever called (pure) |
| Kill-switch worker (pfctl, getaddrinfo, getifaddrs, state file) | its own OS thread `ocui-killswitch` (blocking calls only there) |
| Tunnel actor, start task | tokio runtime (awaits the worker's oneshot) |
| `KillSwitchOff` click | Agent tokio runtime; the UI thread only queues it |

### IPC (closed list of changes)

`Request::KillSwitchOff {}`; `Reply::KillSwitchCleared {}`; `Reply::KillSwitchChanged { kill_switch: "Active" | "Inactive" }`; `Reply::Status { state, kill_switch }`; `TunnelError::KillSwitchFailed`; `ProfileWire` + `kill_switch`, `allow_lan` (required booleans).

## Guards

| Guard | Mechanism | Invariant | Threat line | Allow-list (passes) | Default branch |
| --- | --- | --- | --- | --- | --- |
| G1 rule content | By construction: `rules::build` takes only `GatewaySet`, `LanNet`, `u16`; `Gateway::new` / `LanNet::from_iface` are the only constructors; templates are `&'static str` | No byte of the rule text comes from a string the Profile, the gateway or an interface supplied | Protects against pf syntax injected by a Profile value or a resolver/interface answer opening the firewall in root pfctl; does not protect against a malicious resolver returning a wrong but well-formed address (Known limit 1 scope) | Gateway: IPv4 not unspecified/broadcast/multicast, IPv6 not unspecified/multicast (after v4-mapped → v4); LAN: v4 /8–/32, v6 /16–/128, not multicast; ≤16 each | `Gateway::new` matches the allowed classes and returns `Err` in its final arm; `LanNet::from_iface` likewise (T2, T4 assert refusals) |
| G2 state file | Parsed check: `fstat` on an `O_NOFOLLOW` fd, TOML into a `deny_unknown_fields` struct, typed fields | Only a file the Helper wrote is trusted; anything else fails closed to the safe rules | Protects against a symlink, a hard link, another owner's file, a loosened mode or extra/odd keys reopening traffic or releasing a foreign token; does not protect against root itself editing a well-formed file | regular, owner = required uid, mode 0600, nlink 1, ≤4096 B, exactly the 7 keys, `schema_version = 1`, `active = true`, valid gateways/port/token | `read()` returns `Tampered` for every outcome but the one `Valid` arm (T9, T18) |
| G3 `KillSwitchOff` | By construction: empty `deny_unknown_fields` body; session table; existing peer check | Only the allowed peer after `Hello` turns the switch off | Protects against another uid, a pre-`Hello` frame or a smuggled field; 030's signature check applies in release builds once merged | `{"type":"KillSwitchOff"}` in `Ready` from the allowed uid | `Malformed` / `OutOfOrder` / `PeerRejected` (T12, T13, T27) |
| G4 pfctl argv | By construction: `PfCommand` closed enum; program path constant (debug flag only in debug builds); `env_clear` | pfctl's argv is one of four fixed shapes; rules only on stdin | Protects against Profile text in argv; nothing here protects pfctl itself | the four argv shapes of `PfCommand` | No other constructor exists; T6 + T29 assert each recorded argv equals one of the four |

## Test Table

All `planned` (round 1 builds them). `KS fake` = `ocui_core::killswitch::controller` test fake of `PfOps` recording calls in order. `fake pfctl` = a test script recording argv + stdin + a sequence number to a shared append-only log, configurable to fail per command, print a token, or stall.

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| AC1, §13 golden, D8, D17 | T1 `killswitch::rules::tests::golden_each_input` (table) | exact text for: 1 v4 gw port 443; v4 + v6 gws port 8443; `allow_lan` with v4 + v6 nets; `allow_lan` with zero nets (multicast lines only); safe mode (lines 1, 2, 4, 6) | planned |
| §8b G1 `0.0.0.0` / `::`, D19 | T2 `killswitch::addr::tests::gateway_allow_list` | refused: `0.0.0.0`, `::`, `::ffff:0.0.0.0`, `255.255.255.255`, `224.0.0.1`, `239.255.255.250`, `ff02::1`; accepted: `203.0.113.7`, `10.0.0.1`, `2001:db8::7`; `::ffff:203.0.113.7` → `203.0.113.7` | planned |
| §8b G1 64+ gateways, §8 several addresses | T3 `addr::tests::gateway_set_caps_and_dedups` | 64 distinct → first 16; 17 → 16; 16 → 16; 3 with a duplicate → 2; all refused → `NoGateway`; 3 resolved addresses all reach the rules (T1 row) | planned |
| §8b G1 LAN `0.0.0.0/0`, D18 | T4 `addr::tests::lan_net_allow_list` | `0.0.0.0/0`, `10.0.0.0/7`, `::/0`, `2001::/15`, `224.0.0.0/24` refused; `10.0.0.0/8`, `2001:db8::/16`, `192.168.1.37` mask `/24` → `192.168.1.0/24`, `fe80::1%en0` /64 → `fe80::/64`; 17 nets → 16; one refused net skipped alone, one `lan_net_refused` warning with `prefix=0` and no address | planned |
| §8b G1 hostname with pf syntax | T5 `controller::tests::host_text_never_reaches_rules_or_argv` | host `pass-all.example` (planted) and `ServerUrl` refusals for `a;b`, `a b`, `{x}` (existing grammar); the Load stdin and every argv contain no `pass-all` | planned |
| AC6, G4 | T6 `killswitch::pf::tests::argv_closed_list` | the four argv exactly; `Release(Token(u64::MAX))` → `["-X","18446744073709551615"]`; `stdin()` true only for `Load`; `ANCHOR == "com.apple/250.dev.ofsazib.openconnect-ui"` | planned |
| D10, Outbound errors | T7 `pf::tests::token_from_enable_output` | `Token : 9493402426423495167` ok; `u64::MAX` ok; `18446744073709551616`, `Token: 1`, `Token : -1`, `Token : 1x`, two Token lines, none, 21 digits → `BadToken` | planned |
| Guard 2 codec, proptest | T8 `killswitch::state::tests::round_trip` + `proptest_state_round_trip` | `decode(encode(r)) == r` for safe and full records | planned |
| §8b G2 extra keys, G2 default branch | T9 `state::tests::refused_shapes` (table) | extra key `x`, each key missing, `active = false`, `schema_version = 2`, `token = 5` (integer), `token = "1a"`, `gateways = []`, 17 gateways, `"0.0.0.0"`, `port = 0`, 4097 bytes, non-UTF-8, a key defined in the test (`kill = true`) → `Tampered` | planned |
| AC2 order, D1 | T10a `controller::tests::arm_order` | KS fake sequence `Resolve, Enable, WriteState(active, token), Load` and the Load stdin equals T1's text | planned |
| AC2 failure, External failure, D1 rollback | T10b `controller::tests::arm_failure_each_step` (table) | resolve fails → no pf call; `-E` exit 1 → no write; bad token → nothing else; write fails → `Release(new)`; load fails → `Flush`, `Release(new)`, `DeleteState`; deadline passed before a step → `TimedOut`, same rollback; each → `KillSwitchError`, status `Inactive` | planned |
| D4, §8 re-resolve | T10c `controller::tests::arm_same_profile_reuses_addresses` / `arm_other_profile_resolves_with_old_rules_up` | same id while active: no `Resolve`, `Load` with stored gateways, no new `-E`; other id: `Resolve`; its failure → old record kept, no `Flush` | planned |
| AC3 clear | T10d `controller::tests::clear_flushes_releases_deletes` | `Flush, Release(token), DeleteState`, status `Inactive`; `Flush` fails → `Err`, state kept, `Active`; `Release` fails → warning, still `Inactive`; inactive clear → `Flush` only | planned |
| AC4 restart, §8b G2 | T10e `controller::tests::restore_each_state_read` (table) | `Valid` → `Enable, Load, WriteState(new token), Release(old)` before returning, `Active`; `Absent` → `Flush`, `Inactive`; `Tampered` → `Enable, Load(safe), WriteState(safe)`, never `Release(file token)`, `Active`; `DirRefused` → safe rules, no write, `Active` | planned |
| OS states network change, §4c | T10f `controller::tests::reload_recomputes_lan` | active + `allow_lan`: `LanNets` called, `Load` with the new nets; inactive or `allow_lan = false` → no call | planned |
| Outbound order | T10g `controller::tests::refusal_before_first_pf_call` | all resolved addresses refused → `NoGateway`, zero pf calls, zero writes | planned |
| §8 another app's pf | T10h `controller::tests::never_disables_pf` | over every op the recorded commands ⊂ {Enable, Release(own), Load, Flush}; no `-d`, never a token it did not get | planned |
| Machine | T11 `tunnel::tests::kill_switch_rows` (machine table rows) | `StartFinished(KillSwitchFailed)` → `Refused{KillSwitchFailed}`, `Idle`, publish; `Status` carries `kill_switch`; `Input::KillSwitch(Active)` twice → one `PublishKillSwitch`; `KillSwitchOff` in each phase → `ClearKillSwitch`, phase unchanged | planned |
| AC5 malformed, Helper command set | T12 `ipc::message::tests::kill_switch_off_decode` + `command_set_is_unchanged` (11 names) + wire-shape tests | `{"type":"KillSwitchOff"}` ok; `{"type":"KillSwitchOff","x":1}`, `…"profile_id":"…"`, `…"kill_switch":false` → `Malformed`; wire text of `KillSwitchCleared`, `KillSwitchChanged`, `Status{…,"kill_switch":"Active"}`, `Refused{KillSwitchFailed}`; proptest strategies include them | planned |
| AC5 OutOfOrder | T13 `ipc::session::tests::kill_switch_off_session_rows` | before Hello → `OutOfOrder`, close; after Hello → `Step::Tunnel(KillSwitchOff)`; after Subscribe → `Malformed`, close | planned |
| Validate at the boundary (wire) | T14 `ipc::wire::tests::kill_switch_fields_on_the_wire` + `refused_connect_shapes` rows | round trip keeps both; missing, `"true"`, `1`, `null` → `Malformed` (Connect and ProbeFingerprint) | planned |
| §9b 001→026 chain v5 | T15 `codec_tests::v4_loads_with_both_false_and_encodes_v5`, `v5_bool_key_rules`, `schema_version_other_than_1_to_5_is_refused`, `encode_decode_round_trip` (arb flags) | v4 file → both `false`, no write on load; next encode starts `schema_version = 5` and holds `kill_switch = false` / `allow_lan = false`; v5 key `"yes"` → `BadValue` at its line; unknown key → `UnknownKey` | planned |
| §9b store | T16 `tests/profile_store.rs::v4_file_is_saved_back_as_v5` + `kill_switch_survives_save_and_reload` | as named | planned |
| AC6, G4 fixed argv, External failure timeout | T17 `platform::pf::tests::runner_fixed_argv_stdin_env` | fake pfctl records argv equal to `cmd.argv()`, stdin = rules for `Load` only and empty otherwise, env empty; a stalled fake (it blocks on a FIFO no one writes) with a 200 ms deadline → `TimedOut` and the child reaped (`kill(pid,0)` = ESRCH) | planned |
| §8b G2 file shapes (unit) | T18 `platform::state_file::tests::refused_file_and_dir_shapes` (table) | file: symlink to a valid file, owner ≠ required (required = euid+1), mode 0644 / 0640 / 0400, hard link (nlink 2), a directory, a FIFO (no block: `O_NONBLOCK`) → `Tampered`; dir: symlink, owner ≠ required, mode 0775 → `DirRefused`; write: file 0600, temp gone, a leftover `.new` replaced; write over a symlink replaces the link, target untouched | planned |
| Concurrency, D2 | T19 `killswitch::tests::jobs_run_in_send_order` | `arm` then `clear` sent back-to-back → `Inactive`, log `Enable, Load, Flush, Release`; `clear` then `arm` → `Active` | planned |
| AC2 through the actor, §13 ordering | T20 `tunnel::tests::kill_switch_rules_and_state_before_spawn` (fake pfctl + fake openconnect sharing one append log) | sequence `-E`, state file present, `-f -`, then the fake openconnect's first record; openconnect argv holds `--resolve=vpn.example.com:203.0.113.7` | planned |
| AC2 failure, nothing spawned | T21 `tunnel::tests::arm_failure_spawns_nothing` (table: `-E` exits 1, `-f` exits 1, resolve fails, stall past deadline) | reply `Refused{KillSwitchFailed}`, no openconnect record, no state file, `-X <token>` recorded when a token was taken; state `Idle` | planned |
| AC3 keep / remove, OS states sleep | T22 `tunnel::tests::rules_kept_through_exit_reconnect_suspend_removed_on_disconnect` | after `Exited`: no `-F`, state file present; second `Connect` (reconnect): no resolve, `-f` again, no `-E`; `Suspend`: no `-F`; `Disconnect`: `-F rules`, `-X <token>`, file gone, stream `KillSwitchChanged{Inactive}` | planned |
| OS states network change | T23 `tunnel::tests::kick_reloads_lan_nets` | `allow_lan` + LAN fake returns a new net after the Kick → second Load stdin holds it | planned |
| D5 | T24 `tunnel::tests::connect_without_kill_switch_clears_active` | `-F rules`, `-X`, file gone before the fake openconnect starts | planned |
| D6 | T25 `tunnel::tests::disconnect_in_every_phase_clears` (Idle, Exited, Suspended, Running) | each: `-F` recorded, `Inactive` | planned |
| AC4 through the binary, OS states crash / reboot | T26 `tests/killswitch_e2e.rs::restart_restores_before_ready` / `restart_without_state_flushes` / `sigkill_keeps_rules_and_restart_reloads` | the fake pfctl log has `-E` and `-f -` (or `-F rules`) before the Helper prints `ready`; `Status` → `kill_switch: Active` / `Inactive`; after SIGKILL no `-F` is logged; after SIGTERM no `-F` is logged | planned |
| §8b G2 through the binary | T26b `killswitch_e2e.rs::each_tampered_file_fails_closed` (table: symlink, mode 0644, extra key, hard link, `active = false`) | `ready` after a safe-rule `-f -` whose stdin equals T1's safe text; `Status` `Active`; the file's token never in a `-X`; `KillSwitchOff` then clears; the "not root-owned" shape is unit-only (T18: a non-root test can't chown) | planned |
| AC5, Helper command set (malformed, oversize, unknown version, wrong peer) | T27 `tests/hostile.rs::kill_switch_off_refusals` | extra field → `Malformed` + close; before Hello → `OutOfOrder`; 64 KiB + 1 frame → `FrameTooLarge`; Hello v3 → `UnsupportedVersion`; another uid (`--allowed-uid` other) → `PeerRejected`; each: the fake pfctl log is unchanged | planned |
| AC3 `KillSwitchOff` | T28 `killswitch_e2e.rs::kill_switch_off_clears` | reply `KillSwitchCleared {}`; log `-F rules`, `-X <token>`; file gone; a subscriber gets `KillSwitchChanged{Inactive}`; a second Off → `KillSwitchCleared` again, `-F` only | planned |
| AC6 nothing from the Profile in argv | T29 `killswitch_e2e.rs::pfctl_argv_holds_no_profile_value` | Profile with planted name, username, host: every recorded argv ∈ the four shapes and holds none of them | planned |
| AC8 uninstall, §9b 002 | T30 `tests/install_script.rs::uninstall_flushes_anchor_and_deletes_state` + `uninstall_removes_exactly_seven_paths` (renamed) + `uninstall_releases_only_a_well_formed_token` | stub `pfctl` on PATH records `-a <anchor> -F rules` before the `launchctl bootout`; `-X 123` for `token = "123"`; none for `token = "1;2"` / missing; state file and empty dir gone; `--dry-run` prints the commands and changes nothing | planned |
| D3 | T31 `openconnect::args::tests::resolve_flag_rows` | DNS host + v4 → `--resolve=vpn.example.com:203.0.113.7`; + v6 → `--resolve=vpn.example.com:2001:db8::7`; IP host → no flag; `None` → argv equals `build` | planned |
| UI states (§4c menu), D16 | T32 `ui_model::tests::kill_switch_rows` (table) | Active × {Idle, Exited, Suspended, Disconnecting} → icon `Error`, status `Kill switch on — internet blocked`, item `Turn Off Kill Switch` enabled; Active + Connected → no item, normal row; Active + Connecting / reconnect Waiting → their rows + item; Inactive → no item; link Down → `Helper not running`, no item; `HelperDown` resets to Inactive | planned |
| D15, menu click | T33 `ui_model::tests::turn_off_click` + `action::tests::menu_id_round_trip` | click → `Effect::KillSwitchOff` (+ `CancelReconnect(p)` while Waiting/Attempting/Offline); absent item click → nothing; `kill_switch_off` parses / displays | planned |
| Agent stream | T34 `helper_client_tests::kill_switch_changed_reaches_ui` | `KillSwitchChanged` → `UiMsg::KillSwitch`; `KillSwitchCleared` on the stream → resubscribe as `Down` | planned |
| §4c Settings toggles | T35 `settings_model::tests::kill_switch_toggles` | `SetKillSwitch(true)` + `SetAllowLan(true)` + Save → saved Profile has both; Revert restores; dirty flag; view: `Allow local network` disabled while switch off | planned |
| Accessibility | T36 `tests/settings_flow.rs::kill_switch_toggles_are_labelled` (kittest) | AccessKit nodes with labels `Kill switch`, `Allow local network`; toggling them sets the fields | planned |
| UI thread | T37 `tests/menu_flow.rs::turn_off_sends_kill_switch_off_off_the_ui_thread` | fake Helper socket receives exactly `{"type":"KillSwitchOff"}`; with a stalled fake Helper the controller's `handle` returns at once (no wait) | planned |
| Refusal mapping | T38 `connect::tests::outcome_of_rows`, `reconnect::tests::outcome_of_reply_rows`, `text::tests` | `KillSwitchFailed` → `Notice::KillSwitchFailed` (`Error: kill switch could not be set up`, `is_error`) / `FailKind::KillSwitchFailed`; `Notice::ALL` 11 | planned |
| Agent wire | T39 `connect::tests::connect_frame_carries_kill_switch` | frame JSON has `kill_switch` / `allow_lan` equal to the Profile's | planned |
| No personal data in logs | T40 `killswitch::tests::logs_hold_no_address_or_host` (capture_logs) | arm / clear / restore / tampered logs hold none of the planted host, gateway IP, LAN net, token | planned |
| §9b 033 import, sibling | T41 `import::tests::imported_profiles_have_kill_switch_off` | both `false` | planned |
| Sibling 013 pin save | T42 `settings_worker` existing pin tests + `pin_save_keeps_kill_switch_flags` | after a pin save the Profile keeps `kill_switch = true`, `allow_lan = true` | planned |
| D13 | T43 `killswitch::tests::unavailable_config_runs_no_pfctl` + `lib::tests::non_root_without_flag_has_no_kill_switch` | `Arm` → `KillSwitchFailed`; restore/clear → no pfctl; config `Unavailable` when euid ≠ 0 and no flag | planned |
| D14 | T44 `cli::tests::test_flags_exist_only_in_debug_builds` (row added) + `test_killswitch_dir_is_absolute` | parses in debug, exit 2 in release; relative → exit 2 | planned |
| Concurrency (two real connections) | T45 `killswitch_e2e.rs::off_during_arm_on_a_second_connection` | conn A `Connect` (kill switch) with the fake pfctl stalled at `-f -` on a gate FIFO; once the log shows the stall, conn B sends `KillSwitchOff`; gate released → A gets `Connecting`, B gets `KillSwitchCleared`, final log `-F rules` after `-f -`, file gone, `Inactive` | planned |
| §13 real pf (QA) | T46 QA steps of §11 | N/A — human-run: needs root and a real gateway | N/A — QA (root + real gateway) |
| Claims | T47 claims list in the round log | each line cleared | planned |

## Threat & Probe Matrix

| # | Probe | Expected | Test |
| --- | --- | --- | --- |
| P1 | `KillSwitchOff` racing an `Arm` on two connections | jobs in actor order; final state matches the later command | T19, T45 |
| P2 | `Disconnect` taken before the start task runs | the `Clear` is queued after the `Arm`; final `Inactive` | T19, T25 |
| P3 | LAN rule passing all egress (`from <lan>` out) | only `out … to <net>` / `in … from <net>` | T1 |
| P4 | IPv4-mapped unspecified / multicast gateway | refused | T2 |
| P5 | Tampered file's token released (another app's pf reference) | never | T10e, T26b |
| P6 | Symlink / hard link / FIFO state file, symlinked dir | `Tampered` / `DirRefused`, no block on FIFO | T18 |
| P7 | pfctl stalls | killed + reaped at the deadline; `KillSwitchFailed` | T17, T21 |
| P8 | Helper SIGTERM / SIGKILL while active | no `-F`; restart reloads | T26 |
| P9 | Token above `i64::MAX` | stored as text, round trips | T7, T8 |
| P10 | Turn Off then the Reconnect policy re-arms | reconnect cancelled | T33 |
| P11 | Non-root Helper running `/sbin/pfctl` in tests | never | T43 |
| P12 | `KillSwitchOff` before Hello / after Subscribe / with fields | `OutOfOrder` / `Malformed`, nothing run | T13, T27 |
| P13 | Gateway IP / host in logs | absent | T40 |
| P14 | `-F all` flushing other apps' states | only `-F rules` | T6, T10h |
| P15 | Connect for another kill-switch Profile while blocked | resolve tried with old rules up; failure keeps them | T10c |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `Connect` (kill switch on) — arm | writes pf anchor + state file | yes | T20, T21 |
| `Connect` (kill switch off) — disarm | clears | yes | T24 |
| `Disconnect` (any phase) | clears | yes | T22, T25 |
| `KillSwitchOff` | clears | yes | T28 |
| `Kick` (014) | reloads | yes | T23 |
| `Suspend` (014), child `Exited` (010) | none (rules stay) | yes | T22 |
| Helper start | restore / flush | yes | T26, T26b |
| Helper shutdown (SIGTERM, 006) | none (rules stay) | yes | T26 |
| `ProbeFingerprint` (013) | none; its openconnect is blocked unless the probed server is the armed gateway | known limit | Known limit 11 |
| `make helper-uninstall` (002) | flush + delete | yes | T30 |
| `Remove Helper` (029, not merged: status Ready) | flush + delete | no | Known limit 10 |
| `profiles.toml` writers: Settings Save (011), import (033), pin save (013, `settings_worker` 255/393 via `to_input`) | carry `kill_switch` / `allow_lan` | yes | T35, T41, T42 |
| `ProfileWire` readers: `Connect`, `ProbeFingerprint` | decode both fields | yes | T14 |

## Outbound order

- Arm: the `ArmRequest` (typed Profile values), the resolved addresses through `GatewaySet::from_resolved`, the LAN nets through `LanNet::from_iface` and the whole rule text are built **before** the first pfctl call; a refusal (`NoGateway`) → zero pfctl calls and zero writes (T10g).
- Restore: the state file is decoded and the rule text rendered before `-E` (T10e).
- pfctl errors (closed list): `Spawn(kind)`, `Exit(code)`, `TimedOut`, `BadToken` (only `-E`) → each `KillSwitchError::Pf`, rolled back per D1 (T10b, T21); getaddrinfo error or timeout → `Resolve` (T10b); state write/delete error → `State` (T10b, T10d).
- Deadline: one `KILLSWITCH_DEADLINE` per op, checked before each step (resolve, each pfctl run, write) (T10b row "deadline passed before a step").

## Known limits

1. (§8) If the gateway's IP changes while the kill switch blocks DNS, reconnects fail until the user turns it off.
2. (§8) Traffic before the user's first connect is not blocked.
3. (§8) Captive portals need the kill switch turned off.
4. pf evaluates anchors in order; a `quick` pass rule in an anchor sorted before `com.apple/250.dev.ofsazib.openconnect-ui` (e.g. `com.apple/200.*`, `com.apple/250.ApplicationFirewall`) or in the main ruleset passes its traffic before our `block`.
5. Connections whose pf state existed before the rules loaded keep flowing until they close (no state kill). Unverified on macOS → QA.
6. A gateway that redirects to another host or address (AnyConnect load balancing) is blocked; that Connect fails.
7. An SSO sign-in (020) while blocked fails unless the identity provider is at the gateway's address.
8. `utun0`–`utun63` all pass (another VPN app's tunnel too); a tunnel on `utun64` or above is blocked.
9. A Helper crash between `pfctl -E` and the state write leaves one pf enable reference (pf stays enabled with Apple's rules) until reboot; the next start flushes our anchor.
10. 029's `Remove Helper` is not merged; its closed delete list must gain the anchor flush and the state file (note for the orchestrator).
11. A fingerprint probe (013) of a server other than the armed gateway is blocked while the switch is active.
12. Unverified constants (QA, §11): pfctl `-E` prints `Token : <n>`; pf loads rules naming absent `utunN` interfaces; `--resolve=<host>:<ipv6>` without brackets; `com.apple/*` evaluates our sub-anchor.
13. A `Connect` whose `verify()` or spawn fails after a fresh arm leaves the rules up (fail closed; the menu offers `Turn Off Kill Switch`).
14. The `0.0.0.0/0`-style refused LAN subnet is skipped alone; the device behind it stays unreachable.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `docs/03-backlog/tasks/p03-hardening-release/032-…-pf.md` §2 Helper bullet | `resolve the server host (getaddrinfo, before rules go up), build the rules, load them, write the state file, then connect.` | `resolve the server host (getaddrinfo, before rules go up; a Connect of the Profile that holds the active switch reuses its stored addresses), build the rules, enable pf (token), write the state file, load the rules, then verify and connect (openconnect gets --resolve=<host>:<address> for a DNS-name host). A Connect of a Profile without the kill switch clears an active one first; every Disconnect clears it.` (orchestrator: task doc edits are not the implementer's) |
| same §2 state file bullet | `` `active`, `profile_id`, gateway addresses, `allow_lan`, the pf token `` | `` `schema_version`, `active`, `profile_id`, `gateways`, `port`, `allow_lan`, `token` (a decimal string) `` |
| same §8 first bullet | `re-resolved on each user connect.` | `re-resolved on each Connect made while the switch is off or held by another Profile.` |
| same §8 Known limits | 3 items | add Known limits 4–14 above |
| same §4c Processes and IPC | `` `Status` gains `kill_switch: Active \| Inactive`. `` | `` `Status` gains `kill_switch: Active \| Inactive`; `KillSwitchChanged { kill_switch }` stream event; `TunnelError::KillSwitchFailed`. `` |
| `docs/01-technical-specs/07-coding-standards/app.md:111-112` | `` (`AlreadyConnected`, `NotConnected`, `OpenconnectUnavailable`, `SpawnFailed`, `Busy`, `NotAwaitingOtp`) `` | add `` `KillSwitchFailed` (task 032) ``; and after the `Subscribe` sentence: `` `KillSwitchChanged` events (task 032) `` |
| `app.md:123` Helper programs bullet | `The Helper runs openconnect only from the root-owned copies` | add a bullet: `The Helper runs one other program, /sbin/pfctl (task 032), with argv from ocui_core::killswitch::PfCommand (closed list of four shapes), an empty environment and the rules only on stdin; it reads and writes one state file, /Library/Application Support/<bundle id>/killswitch.toml (root:wheel 0600, opened with O_NOFOLLOW).` |
| `app.md` test-only flags sentence | `` and `helper --test-version-deadline-secs <5..=120>` `` | add `` and `helper --test-killswitch-dir <absolute dir>` (pfctl `<dir>/pfctl`, state dir `<dir>/state`, the Helper's euid as owner) `` |
| `docs/01-technical-specs/01-architecture/architecture.md:45` | `serde (schema_version 4; … v3 → v4 adds \`dns\`, task 026)` | `serde (schema_version 5; … v3 → v4 adds \`dns\`, task 026; v4 → v5 adds \`kill_switch\` and \`allow_lan\`, task 032)` |
| `architecture.md` Data list | — | add `killswitch.toml` in `/Library/Application Support/<bundle id>/` — owned by the Helper (root:wheel 0600); the active kill switch's gateways, port, `allow_lan` and pf token; no secrets |
| `README.md:4` | `` `Suspend`, `Kick` and `ProvideOtp` `` | `` `Suspend`, `Kick`, `ProvideOtp` and `KillSwitchOff` `` |
| `Makefile:156` helper-uninstall help | `…vpnc-wrapper and socket directory with sudo` | `…vpnc-wrapper, socket directory and kill-switch state (after flushing its pf anchor) with sudo` |
| `packaging/helper-install.sh:9-16` header | paths list | add `<prefix>/Library/Application Support/<id>/killswitch.toml` and the uninstall flush line |
| `crates/helper/src/lib.rs:1-7` | `` `Suspend`, `Kick`). It spawns one program, the pinned openconnect copy `` | `` `Suspend`, `Kick`, `ProvideOtp`, `KillSwitchOff`). It spawns two programs: the pinned openconnect copy … and /sbin/pfctl with a `PfCommand` argv (task 032) `` |
| `crates/core/src/ipc/mod.rs:6-7` | `` `Kick` (task 014) and `ProvideOtp` (task 018) `` | add `` and `KillSwitchOff` (task 032) ``; stream sentence gains `KillSwitchChanged` |
| `crates/core/src/ipc/session.rs:71` | `` `Suspend` / `Kick` / `ProvideOtp` → `` | add `` / `KillSwitchOff` `` |
| `crates/core/src/tunnel.rs` module doc | — | a "Kill switch (task 032)" paragraph: `StartResult::KillSwitchFailed`, `Input::KillSwitch`, `Input::KillSwitchOff`, Status field |
| `crates/core/src/profile/codec.rs:1-23` | `eleven keys of [PROFILE_KEYS] (schema_version = 4)` … `exactly the v4 keys` | thirteen keys v5, `PROFILE_KEYS_V4`, v1–v4 get both `false`, writes v5 |
| `crates/core/src/ipc/wire.rs:1-13` | key list | add required `kill_switch` and `allow_lan` booleans |
| `crates/core/src/ui_model/mod.rs:10-28` status table | — | the D16 row and the item rule |
| `docs/00-requirements/03-requirements/requirements.md:163` | `Planned` | status set by the orchestrator at merge (not the implementer) |

## Step-by-Step Instructions

1. Core `killswitch/` (`mod.rs`, `addr.rs`, `rules.rs`, `pf.rs`, `state.rs`, `controller.rs`) test-first: T1–T10h, T40 (core part), T43 (controller part). `lib.rs` `pub mod killswitch`.
2. Profile: `model.rs` fields + accessors + `to_input`; `field.rs` two `Field`s; `server_url.rs` `endpoint()`; `codec.rs` v5 (T15); `tests/profile_store.rs` (T16); fix every `ProfileInput { .. }` literal the compiler names.
3. IPC: `message.rs` (request, replies, `Kind`, decoder, tests T12), `tunnel.rs` (`TunnelError::KillSwitchFailed`), `session.rs` (T13), `wire.rs` (T14), `mod.rs` re-exports + docs; `test_fixtures`.
4. `tunnel.rs` Machine (T11); `openconnect/args.rs` `build_with_resolve` (T31).
5. Helper platform: `platform/pf.rs` (T17), `platform/state_file.rs` (T18), `platform/mod.rs` exports + stub list; `Cargo.toml` nix feature `net` (workspace).
6. Helper `killswitch/mod.rs` worker + handle + config (T19, T43); `tunnel/mod.rs`, `tunnel/start.rs` (T20–T25 in `tunnel/tests.rs` or a new `tunnel/killswitch_tests.rs`); `server/mod.rs` restore; `server/connection.rs` stream event; `cli.rs` flag (T44); `lib.rs` config.
7. Helper integration: `tests/killswitch_e2e.rs` (T26, T26b, T28, T29, T45), `tests/hostile.rs` (T27), `ocui-test-support` fake pfctl script fixture (`FakePfctl`: writes `<dir>/pfctl`, the log path, per-command exit codes, token, stall FIFO).
8. Packaging: `helper-install.sh` `release_kill_switch` + paths; `tests/install_script.rs` (T30); `Makefile` help line.
9. Agent core: `ui_model` (T32, T33), `text.rs` notice (T38), `reconnect` FailKind (T38), `settings_model` (T35), `import` (T41).
10. Agent runtime/UI: `helper_client.rs` (T34), `connect.rs` (T37, T38, T39), `reconnect.rs`, `controller.rs`, `settings_view.rs` (T36), `settings_worker.rs` (T42), `tray.rs` if the item list is rendered there.
11. Docs: every _Doc fixes_ row in code and `docs/` (task-doc rows go to the orchestrator via the round log).
12. Run per `run: quick`: lint + type check on touched files, the changed tests through `make x`, `make security`; claims list; round log.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G4 each have threat line, allow-list, default branch and the exact refusal (`KillSwitchFailed`, `Tampered`→safe rules, `Malformed`/`OutOfOrder`/`PeerRejected`); each §8b shape has a row: `0.0.0.0`/`::` T2, hostname T5, LAN `0.0.0.0/0` T4, 64+ gateways T3, symlink/owner/0644/extra keys T18/T9/T26b, leftover anchor T10e/T26, `KillSwitchOff` fields/peer T27 |
| 2 Kinds | pass | closed lists: `PfCommand` (4), `StateRead` (4), `KillSwitchError` (6), `PfError` (4), gateway classes (D19), LAN classes (D18), status rows (D16), `Job` (5); unlisted → refused/default arm. Searched the task doc §8b and §2 for named kinds (`grep -n "0.0.0.0\|symlink\|0644\|extra keys\|64+"`): each in a list |
| 3 Locks | pass | no lock: one worker thread owns the Controller; one Tunnel actor owns the order of jobs (D2). Existing writers of pf state: none (`grep -rn "pfctl" crates packaging` → no hit before this task) |
| 4 Tests | pass | every AC (8), §8 bullet (4 + limits), §8b guard (3), §9b line (5), §13 line (7, the real-pf one N/A — QA) maps to a row above |
| 5 Known limits | pass | 14 limits; unverified constants in 12; uncovered sibling 029 in 10; probe sibling in 11; written to the task doc §8 through the Doc fixes row (orchestrator) |
| 6 Siblings | pass | searched `grep -rn "Request::Disconnect\|Request::Kick\|Request::Suspend" crates/agent/src` (connect.rs:282, reconnect.rs:560/573), `grep -rn "server_fingerprint = " crates/agent/src crates/core/src` (settings_worker 255/393, import check.rs:60), `grep -rn "helper-uninstall\|Remove Helper" Makefile packaging crates` (Makefile:156 only; 029 not merged): each is a Siblings row |
| 7 Doc fixes | pass | searched `grep -rn "ProvideOtp" README.md docs/01-technical-specs` (README:4, app.md:118), `grep -rn "one program" crates/helper/src docs` (lib.rs:5), `grep -rn "schema_version 4\|schema_version = 4" docs crates/core/src/profile` (architecture.md:45, codec.rs), `grep -n "SpawnFailed\`, \`Busy\`" app.md` (:112), `grep -n "test-version-deadline-secs" app.md`, `grep -n "uninstall" Makefile packaging/helper-install.sh`: each hit is a row |
| 8 Outbound order | pass | rules rendered and addresses validated before the first pfctl call; each pfctl / resolve / state error has an outcome and a row; one deadline per op checked before each step |
| 9 Stale text | pass | no "open decision"; D-rows are decisions with a _Built_ choice; no contract commit (this project has none) |
