# 006 — development plan

run: quick · round 1 · mode: build · plan review: yes · branch `task/006-helper-connect-disconnect-and-status-commands`

New dependency features, no new crate: the workspace `tokio` gains the `process` feature (the
Helper spawns openconnect through `tokio::process`; it pulls in no crate outside the current
`Cargo.lock`, `signal-hook-registry` and `mio` are already there for `signal`/`net`). The dev-only
crate `ocui-test-support` gains a `[[bin]] fake-openconnect` and takes `tokio`, `nix` (both
workspace deps already). `make security` is rerun by the reviewer per policy (quick: not run here).

## Decision on 004's `Password` rule (orchestrator note)

§8b Guard 1 refuses "a 2 KiB password with `\n` inside (refused by 004's `Password` rule
re-applied here)". Task 004 is not on `dev` (its branch is in review round 2) and is not in
`depends_on`, so 006 cannot import `ocui_core::credentials::Password`.

Ruling: 006 defines the **same rule** privately in `ocui_core::ipc::secret` (`WirePassword`):
UTF-8 (JSON strings are UTF-8 by construction), 1..=1024 bytes, no CR, LF or NUL; leading and
trailing spaces kept. The rule's constant (`MAX_WIRE_PASSWORD_BYTES = 1024`) and its refusal
order (`Empty`, `TooLong`, then the first CR/LF/NUL byte) copy 004's
`crates/core/src/credentials/password.rs` on `origin/task/004-…` at `26e3a3f`, so the two agree
row for row. No file 004 adds is touched (no `credentials/` module here), so the two branches
merge without a conflict.

Follow-up for the orchestrator (Known limit 6 below): whichever of 004 / 006 merges second
replaces `WirePassword`'s private `check` with a call to `credentials::Password::parse` (one rule,
one place), or a small `Chore` task does it. The duplicate is bounded: one private fn, its table
test runs the same rows as 004's.

## Architecture & Design

### Pieces and where they live

| Piece | File | Layer / runs on | Role |
| --- | --- | --- | --- |
| Protocol version | `crates/core/src/ipc/mod.rs` | core, pure | `PROTOCOL_VERSION = 2`. Module doc rewritten (command set, which refusals close). New re-exports. |
| Wire Profile | new `crates/core/src/ipc/wire.rs` | core, pure | `pub struct ProfileWire(Profile)`: serde `try_from = "RawProfileWire"`, `into = "RawProfileWire"`. `RawProfileWire` (private, `deny_unknown_fields`): required `id`, `name`, `server_url`, `protocol`, `username` (all `String`); optional `auth_group: Option<String>`, `reconnect_timeout_secs: Option<i64>`, `server_fingerprint: Option<String>` (absent or `null` = not set). `TryFrom` = `ProfileId::parse(id)` then `ProfileFields::parse(&ProfileInput{..})` (001's one validation path); the `FieldError` is dropped (decode → `Malformed`). `ProfileWire::profile(&self) -> &Profile`, `into_profile`. `Debug` = `Profile`'s (id only). |
| Wire secret | new `crates/core/src/ipc/secret.rs` | core, pure | `pub enum Secret { Password(WirePassword) }` (externally tagged: `{"Password":"…"}`; `#[non_exhaustive]`, 008 adds `Cookie`). `pub struct WirePassword(SecretString)`: hand-written `Deserialize` (a `String`, the rule above, on refusal the `String` is zeroized before the error returns), hand-written `Serialize` (exposes, for the Agent's encode), `Debug` = `WirePassword([REDACTED])`, no `Display`, no `Clone`; `PartialEq` compares lengths then XOR-folds every byte (no early exit; used by tests, the Helper makes no decision by comparing passwords); `expose_secret()` through `ExposeSecret<str>`. |
| Messages | `crates/core/src/ipc/message.rs` | core, pure | `Request` + `Connect { profile: ProfileWire, secret: Secret }`, `Disconnect {}`, `Status {}`. `KNOWN_REQUESTS = ["Hello","Ping","Connect","Disconnect","Status"]`. `Reply` + `Connecting { profile_id: ProfileId }`, `Disconnected { how: Teardown }`, `Status { state: TunnelState }`, `Refused { error: TunnelError }`. `Request` loses `Clone` (the secret is never copied); keeps `PartialEq`, `Eq`, `Debug`, and its derived `Serialize` (tag first). **Decoding (F1):** `Request` gets a hand-written `Deserialize` instead of serde's internally-tagged derive (which buffers every value into owned `Content`, so an escaped password string would be copied): `decode_request` runs `serde_json::Deserializer::from_slice` + `RequestSeed { refusal: &mut Option<IpcError> }`. Its `visit_map` reads the **first** key, which must be `type` (else `Malformed`), and its value through a `TypeName` visitor that matches the borrowed `&str` against `KNOWN_REQUESTS` without allocating (unknown string → sets `refusal = UnknownCommand`, then errors). The rest of the same map goes, through `serde::de::value::MapAccessDeserializer`, into a derived per-variant body struct with `deny_unknown_fields` (`HelloBody { protocol_version }`, `EmptyBody {}`, `ConnectBody { profile: ProfileWire, secret: Secret }`), which reads each value straight from the input: no `serde_json::Value`, no `Content` buffer. Duplicate keys are refused by the derived body structs (serde's duplicate-field error) and a second `type` key is an unknown field of the body → `Malformed`. `classify_refused` and its `serde_json::Value` parse are deleted. Wire rule change: `type` must be the first key (the Agent's derived `Serialize` always writes it first); a body whose `type` is later is `Malformed`. |
| Tunnel wire types | new `crates/core/src/ipc/tunnel.rs` | core, pure | `TunnelState` (tag `kind`, struct variants, `deny_unknown_fields`): `Idle {}`, `Starting { profile_id }`, `Running { profile_id, since }` (`since`: Unix seconds, `u64`), `Exited { profile_id, code_or_signal: ExitKind }`. `ExitKind { Code(i32), Signal(i32), Other }`. `Teardown { Clean, Terminated, Killed }`. `TunnelError { AlreadyConnected, NotConnected, OpenconnectUnavailable { reason: UnavailableReason }, SpawnFailed }`. `UnavailableReason { Pin, VersionSpawn, VersionTimeout, VersionExit, VersionUnsupported }` (the kind of 005's `VerifyError`, nothing else). All `Copy`, no text field. |
| Sans-IO session | `crates/core/src/ipc/session.rs` | core, pure | `ServerSession::handle` returns `pub enum Step { Reply { reply, close }, Tunnel(TunnelCommand) }`. `pub enum TunnelCommand { Connect { profile: Profile, secret: Secret }, Disconnect, Status }` (`Debug` derived: `Profile` and `Secret` redact). Transition list in _Session transitions_. `ClientSession` unchanged (it reads `PROTOCOL_VERSION`). |
| Tunnel state machine | new `crates/core/src/tunnel.rs` (+ `pub mod tunnel;` in `lib.rs`) | core, pure, no clock, no process | `pub struct Machine`, `pub fn handle(&mut self, input: Input) -> Vec<Effect>`, `pub fn status(&self) -> TunnelState` (read-only, for tests). Inputs, effects and phases in _Tunnel machine_. Constants `SIGINT_WAIT = 10 s`, `SIGTERM_WAIT = 5 s`. |
| Redact | `crates/core/src/redact.rs` | core | re-exports `secrecy::zeroize::Zeroizing` (frame buffer). |
| Shared refused shapes | `crates/core/src/profile/mod.rs` | core, tests | `mod test_shapes` becomes `pub(crate) mod test_shapes` (still `#[cfg(test)]`) so `ipc` tests feed every 001 §8b row into `Connect`. |
| Tunnel actor | new `crates/helper/src/tunnel/mod.rs` | Helper, tokio: **one task** owns `Machine` + the child | `pub struct TunnelHandle(mpsc::Sender<Envelope>)`, `async fn call(&self, cmd: TunnelCommand) -> Option<Reply>`, `async fn shutdown(&self)`. `pub fn spawn(config: TunnelConfig) -> (TunnelHandle, JoinHandle<()>)`. The loop: `select!` over the command channel, the in-flight start task (`JoinHandle<StartOutcome>`), `child.wait()` (when a child is held) and the one teardown timer (`Option<Pin<Box<Sleep>>>`, replaced on each `SetTimer`, so a stale timer can't fire). Each machine `Effect` is executed here (_Effects_). Replies go back over the `oneshot` in the `Envelope`; a closed `oneshot` (client gone) is ignored. |
| Tunnel config | `crates/helper/src/tunnel/mod.rs` | Helper | `pub struct TunnelConfig { verify: Arc<dyn Fn() -> Result<Verified, VerifyError> + Send + Sync>, timers: TeardownTimers, #[cfg(test)] before_stdin: Option<Arc<dyn Fn(u32) + Send + Sync>> }` (the hook gets the child pid and runs on `spawn_blocking` between spawn and the stdin write). `TunnelConfig::production()` = `verify` + `SIGINT_WAIT`/`SIGTERM_WAIT`. |
| Start task | `crates/helper/src/tunnel/start.rs` | Helper: `spawn_blocking(verify)` then async spawn + stdin write on a tokio task | `async fn start(cfg, profile: Profile, secret: Secret) -> StartOutcome`: `verify()` → `Err(e)` = `Unavailable(reason_of(&e))`; `args::build(profile.fields(), AuthInput::Password)`; `platform::process::spawn(&verified, argv)` → `Err` = `SpawnFailed`; `write_secret(stdin, &secret)` → `Err` = `StdinFailed(child)`; else `Started(child, since_unix_secs())`. `secret` is dropped (zeroized) at the end of `start` on every branch. `reason_of` is an exhaustive `match` on `VerifyError` (no `_` arm). |
| Process adapter | new `crates/helper/src/platform/process.rs` | Helper, `platform/` (OS calls only) | `pub const TUNNEL_PATH = "/usr/bin:/bin:/usr/sbin:/sbin"`. `spawn(verified: &Verified, argv: Vec<OsString>) -> io::Result<RunningChild>`: `tokio::process::Command::new(verified.openconnect())`, `.args(argv)`, `.env_clear().env("PATH", TUNNEL_PATH)`, `.current_dir("/")`, stdin/stdout/stderr piped, `.process_group(0)`, `kill_on_drop(false)`; the two output pipes each go to a drain task (read to EOF into a 8 KiB scratch buffer, discarded). `write_secret(stdin, &Secret) -> io::Result<()>`: `write_all(password bytes)`, `write_all(b"\n")`, `flush`, then the `ChildStdin` is dropped (closed). `RunningChild::signal(sig) -> Signalled { Sent, NoChild }`: `child.id()` (`None` once tokio reaped it) → `nix::sys::signal::kill`; `RunningChild::wait() -> ExitKind` (`code()` → `Code`, `ExitStatusExt::signal()` → `Signal`, neither → `Other`). |
| Server wiring | `crates/helper/src/server/{mod,connection}.rs` | Helper, tokio | `serve`: spawns the actor, keeps connection tasks in a `JoinSet` (finished ones reaped in the `select!`); on SIGINT/SIGTERM: drop the listener, remove the socket file, `abort_all` connection tasks, `tunnel.shutdown().await` (teardown runs), then return `Ok` → exit 0. `connection::handle`: body read into `Zeroizing<Vec<u8>>` (zeroized when dropped after decode); `Step::Reply` as before; `Step::Tunnel(cmd)` → `tunnel.call(cmd).await` → send the reply, keep the connection (`close = false`). |
| Debug-only test pins | `crates/helper/src/cli.rs`, `lib.rs`, `platform/openconnect.rs` | Helper, `#[cfg(debug_assertions)]` only | hidden `--test-openconnect-dir <absolute dir>`: the Helper verifies `<dir>/openconnect` and `<dir>/vpnc-script` with the required owner = its own euid (instead of 0), through the same `verify_with`. The field, its parser and the `verify_in(dir, owner)` fn do not exist in a release build (`make build`, `make helper-install` and `make bundle` build `--release`). |
| Fake openconnect | new `crates/test-support/src/bin/fake-openconnect.rs` | dev-only binary | See _Fake openconnect_. Built by every `--workspace` test run; helper's `[package.metadata.app] test-uses-bins` becomes `["agent", "ocui-test-support"]`; located by `fake_bin()` (unit tests: `current_exe()` → `target/<profile>/deps/..` → `fake-openconnect`; e2e: next to `CARGO_BIN_EXE_helper`), which panics when it is absent or older than its source (T58). |

Thread map: the accept loop, each connection task, the actor task, the start task and the two
drain tasks are tokio tasks on the Helper's multi-thread runtime; `verify()` runs on
`spawn_blocking`. Teardown waits are `tokio::time::sleep` inside the actor's `select!`, so no
wait blocks the accept loop or a connection. The machine and wire types are OS-neutral `core`
code; every OS call (spawn, kill, wait, pipes) is in `helper/src/platform/process.rs`.

### Session transitions (`ServerSession`, closed list)

| state | input | step | next |
| --- | --- | --- | --- |
| `AwaitHello` | `Hello{2}` | `Reply{Hello{2}}` | `Ready` |
| `AwaitHello` | `Hello{v≠2}` | `Reply{Error{UnsupportedVersion}}`, close | `Closed` |
| `Ready` | `Ping` | `Reply{Pong}` | `Ready` |
| `Ready` | `Connect{profile, secret}` | `Tunnel(Connect{profile.into_profile(), secret})` | `Ready` |
| `Ready` | `Disconnect` / `Status` | `Tunnel(Disconnect)` / `Tunnel(Status)` | `Ready` |
| any | `Err(code)` (decode / frame) | `Reply{Error{code}}`, close | `Closed` |
| every other pair (`AwaitHello`+`Ping`/`Connect`/`Disconnect`/`Status`, `Ready`+`Hello`, `Closed`+anything) | | `Reply{Error{OutOfOrder}}`, close | `Closed` |

`Refused{…}` replies come from the actor and never close; `Error{…}` replies always close
(unchanged meaning).

### Tunnel machine (`ocui_core::tunnel`)

Phases: `Idle`; `Starting { profile_id, connector: Ticket, waiters: Vec<Ticket>, shutdown: bool, failed: bool }`;
`Running { profile_id, since }`; `Stopping { profile_id, since, stage: Stage, waiters: Vec<Ticket>, shutdown: bool }`
(`Stage { Int, Term, Kill }`); `Exited { profile_id, code_or_signal }`.

Inputs: `Connect { ticket, profile_id }`, `Disconnect { ticket }`, `Status { ticket }`,
`Shutdown`, `StartFinished(StartResult)` (`Started { since }` / `Unavailable(reason)` /
`SpawnFailed` / `StdinFailed`), `ChildExited(ExitKind)`, `Deadline(Stage)`.

Effects (closed list): `Reply { ticket, reply }`, `Start`, `Signal(Stage)` (to *the* child; no
pid in any effect), `SetTimer(Stage)`, `CancelTimer`, `WarnKilled`, `ShutdownDone`.

| phase | input | effects | next |
| --- | --- | --- | --- |
| `Idle` / `Exited` | `Connect` | `Start` | `Starting{waiters:[], connector:ticket}` |
| `Starting` / `Running` / `Stopping` | `Connect` | `Reply(Refused AlreadyConnected)` | same |
| `Starting` | `StartFinished(Started{since})` | `Reply(connector, Connecting)`; if waiters or shutdown: `Signal(Int)`, `SetTimer(Int)` | `Running` or `Stopping{Int, waiters, shutdown}` |
| `Starting` | `Unavailable(r)` / `SpawnFailed` | `Reply(connector, Refused …)`; each waiter `Refused NotConnected`; if shutdown `ShutdownDone` | `Idle` |
| `Starting` | `StdinFailed` | `Reply(connector, Refused SpawnFailed)`; `Signal(Kill)` | `Starting{failed:true}` (no more replies to the connector) |
| `Starting{failed}` | `ChildExited(k)` | waiters `Refused NotConnected`; if shutdown `ShutdownDone` | `Exited{k}` |
| `Running` | `Disconnect` | `Signal(Int)`, `SetTimer(Int)` | `Stopping{Int, [ticket]}` |
| `Starting` / `Stopping` | `Disconnect` | none (ticket joins `waiters`; no second signal) | same |
| `Idle` / `Exited` | `Disconnect` | `Reply(Refused NotConnected)` | same |
| `Running` | `ChildExited(k)` | none | `Exited{k}` |
| `Stopping{s}` | `ChildExited(_)` | `CancelTimer`; each waiter `Disconnected{how(s)}` (`Int→Clean`, `Term→Terminated`, `Kill→Killed`); if shutdown `ShutdownDone` | `Idle` |
| `Stopping{Int}` | `Deadline(Int)` | `Signal(Term)`, `SetTimer(Term)` | `Stopping{Term}` |
| `Stopping{Term}` | `Deadline(Term)` | `Signal(Kill)`, `WarnKilled` | `Stopping{Kill}` (no timer: waits for the exit) |
| any other phase/stage | `Deadline(_)` | none (stale) | same |
| `Idle` | `Status` | `Reply(Status Idle)` | `Idle` |
| `Starting` | `Status` | `Reply(Status Starting{id})` | same |
| `Running` / `Stopping` | `Status` | `Reply(Status Running{id, since})` | same |
| `Exited{k}` | `Status` | `Reply(Status Exited{id, k})` | `Idle` (read once) |
| `Idle` / `Exited` | `Shutdown` | `ShutdownDone` | same |
| `Running` | `Shutdown` | `Signal(Int)`, `SetTimer(Int)` | `Stopping{Int, [], shutdown:true}` |
| `Starting` / `Stopping` | `Shutdown` | none (flag set) | same |
| any | `StartFinished`/`ChildExited` in a phase not listed above | none | same (the actor never sends these then; a table test checks they are ignored) |

`Stopping` keeps `since`, so `Status` keeps answering `Running` until the child exits (Known
limit 1 wording: "openconnect is running").

### Effects (actor)

| Effect | What the actor does |
| --- | --- |
| `Start` | takes the `Profile` + `Secret` it parked for that ticket and spawns the start task. A `Connect` the machine refuses drops its `Secret` (zeroized) at once. |
| `Signal(s)` | `child.signal(sig(s))` on the stored `RunningChild` only; `NoChild` (already reaped, or none) sends nothing and logs `debug event="signal_skipped"`. `sig`: `Int→SIGINT`, `Term→SIGTERM`, `Kill→SIGKILL` (exhaustive). |
| `SetTimer(s)` | `timer = Some((s, sleep(timers.for(s))))` |
| `CancelTimer` | `timer = None` |
| `WarnKilled` | `warn event="teardown_killed" profile_id` |
| `Reply` | `oneshot.send(reply)`; error ignored |
| `ShutdownDone` | the actor loop returns; `TunnelHandle::shutdown` resolves |

Logs (ids and codes only): `info tunnel_started profile_id pid`, `info tunnel_exited profile_id code_or_signal`,
`info teardown_signal profile_id signal`, `warn teardown_killed profile_id`, `warn tunnel_refused code`,
`info connecting/disconnected/status` in `connection::log_reply`. No field ever holds a Profile
value other than the id, and none holds the `Secret`.

### Fake openconnect (`crates/test-support/src/bin/fake-openconnect.rs`)

Its own path is `<tmp>/pins/openconnect` (copied there by the test, mode 0755); it reads its mode
from `<tmp>/mode` and writes under `<tmp>/records/`. Closed mode list (one per line):

| mode | behaviour |
| --- | --- |
| (argv `--version`) | writes `records/version-<pid>`; if mode `version-gate`, polls for `<tmp>/gate` (≤ 4 s); prints `OpenConnect version v9.21`, exits 0 |
| default | writes `records/<pid>/argv` (NUL-joined), `env` (NUL-joined `k=v` from `std::env::vars_os`), then `stdin` (all bytes to EOF), then `ready`; sleeps until a signal (default actions) |
| `ignore-int` / `ignore-int-term` | before reading stdin, registers tokio handlers for SIGINT / SIGINT+SIGTERM that append `INT` / `TERM` to `records/<pid>/signals` |
| `slow-int` / `slow-term` | as `ignore-int` / `ignore-int-term`, but exits 0 100 ms after the first INT / TERM |
| `exit=<n>` | after `ready`, exits with code `n` |
| `segv` | after `ready`, `exec`s `/bin/sh -c 'kill -SEGV $$'` (same pid, default disposition), so it dies by SIGSEGV |
| `exit-early` | writes `records/<pid>/argv`, `env` and `early`, then exits 7 without reading stdin (its stdin read end closes with it) |
| `chatty` | writes 1 MiB to stdout and 1 MiB to stderr before reading stdin |

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list (passes) | Default branch (refuses) + test |
| --- | --- | --- | --- | --- | --- |
| G1 command decode | By construction: serde types with `deny_unknown_fields` on every struct variant and on `RawProfileWire`; field values only through 001's constructors (`ProfileId::parse`, `ProfileFields::parse`) and `WirePassword`'s rule; classification by the hand-written `RequestSeed` (first key `type`, then a derived `deny_unknown_fields` body), never text and never a `serde_json::Value` | Only `Hello{2}`, `Ping{}`, `Connect{profile, secret}`, `Disconnect{}`, `Status{}` reach the session; a `Connect` reaches the actor only with a `Profile` that passed 001 and a password that passed the rule | Protects against a peer of the allowed UID sending a field that would reach openconnect unvalidated or a command outside the set. Does not protect against a valid-but-hostile Profile from that peer (Known limit 3) | `type` ∈ `KNOWN_REQUESTS` with exactly its fields; `Secret` ∈ {`Password`} | the seed refuses anything else → `UnknownCommand` (first key `type` with a string outside `KNOWN_REQUESTS`) / `Malformed` (every other shape, including `type` not first and duplicate keys); T04 includes a test-defined `TestOnlyCommandXyz` and a test-defined secret kind `TestOnlySecretXyz` |
| G2 secret handling | By construction: `WirePassword` has no `Display`/`Clone`, a redacting `Debug`, and `Secret` moves Agent frame → session → actor → start task → `write_secret` (one `expose_secret` call site in the Helper: `platform::process::write_secret`); `args::build` takes no secret (005); the frame body is `Zeroizing`; spawn uses `env_clear()` + one fixed var | The password reaches openconnect only on stdin; argv, env, logs, replies and errors hold none of it | Protects against leaks through argv, env, logs, replies, errors, `Debug`/panic text. Decoding builds no `serde_json::Value` and no serde `Content` buffer (the hand-written `RequestSeed`), so a refused or accepted `Connect` leaves no un-zeroized parsed copy; the one decode-side copy left is serde_json's private scratch buffer, used only for a string holding a JSON escape (Known limit 4). Does not cover the kernel pipe buffer, the Agent-side encode buffer (009) or a core dump (Known limit 4) | stdin of the spawned child | Any other path does not compile (`%secret` refuses, no `Display`); tests T08, T21, T42, T47 plant a password and search argv, env, every log line, every reply frame, `Debug` |
| G3 single owner | By construction: the `Machine` and the child live in one actor task; connections only hold a `mpsc::Sender` | At most one openconnect child exists per Helper | Protects against two connections racing to spawn. Does not cover a second Helper process (the socket's stale-socket rule from 000.01 refuses a second one) | `Idle`/`Exited` + `Connect` → `Start` | every other phase + `Connect` → `AlreadyConnected` (table T10; real overlap T43) |
| G4 teardown target | By construction: signals go only through `RunningChild::signal`, which reads `child.id()` of the stored `tokio::process::Child`; no fn takes a pid; only the actor reaps (`wait`), and tokio returns `None` from `id()` after reaping, so the pid can't be reused between check and `kill` | A teardown signal reaches only this Helper's own unreaped child | Protects against signalling a recycled pid. Does not reach openconnect's own children (vpnc-script runs are short; openconnect handles them) | `RunningChild` with `id() = Some` | `NoChild` → nothing sent (T31: reaped child + a live sentinel process records no signal) |
| G5 test pins flag | By construction: `#[cfg(debug_assertions)]` on the flag, its parser and `verify_in` | A release Helper has no way to point `verify` anywhere but the production pins | Protects against a release LaunchDaemon being told to run another binary. A debug build run as root by hand has the flag (Known limit 5) | absolute dir, then the full `verify_with` file checks with owner = euid | relative path → clap exit 2 (T53); a dir failing the pin rule → `OpenconnectUnavailable{Pin}` (T54) |

## Test Table

Status `planned` for every row (plan review: yes). Fake = `fake-openconnect`. "Nothing spawned" =
no `records/<pid>/` dir and no `records/version-*` file unless the row says otherwise.

| source | test | status |
| --- | --- | --- |
| AC1, §13 l.1, §8b G1 (Hello v1, v3, u32::MAX) | T01 `core ipc::session::tests::server_session_table`: `hello(1)`, `hello(3)`, `hello(0)`, `hello(u32::MAX)` → `Reply{Error{UnsupportedVersion}}, close`; `hello(2)` → ack `Hello{2}`, `close=false`. Red: today `hello(1)` acks | planned |
| AC1, §13 l.1 (new commands before Hello) | T02 same table: `connect()`, `disconnect()`, `status()` in `AwaitHello` → `OutOfOrder`, close; each in `Closed` → `OutOfOrder` | planned |
| §2 session routing | T03 same table: `Ready` + each new command → `Step::Tunnel(cmd)` (profile id and command kind asserted), session stays `Ready` (a following `Ping` → `Pong`) | planned |
| AC2, §13 l.2, §8b G1 (unit) | T04 `core ipc::message::tests::connect_refused_shapes`: each → `Err(Malformed)`: top-level extra `args`, `binary`, `script`; same three inside `profile`; `protocol:"openvpn"`; `server_url:"-s /tmp/x"`; `username:"--script=x"`; `username:"a\nb"`; password 2048 bytes with `\n` at 1000; password `"a\nb"`, `"a\rb"`, `"a\u0000b"`, `"\n"`; `secret:{}`; `secret:{"Password":""}`; `secret:"x"`; `secret:{"TestOnlySecretXyz":"x"}`; `secret:{"Cookie":"x"}`; missing `profile`; missing `secret`; profile missing each of `id`,`name`,`server_url`,`protocol`,`username`; `id` not v4; and **every** row of `profile::test_shapes::refused_field_shapes()` placed in its field. `{"type":"Exec"}`, `{"type":"TestOnlyCommandXyz","path":"/bin/sh"}` → `UnknownCommand`; `{"type":"Disconnect","path":"/bin/sh"}`, `{"type":"Status","x":1}`, `{"type":"Disconnect","binary":"/bin/sh"}` → `Malformed`. Duplicate keys (N1), each → `Malformed`: `profile` with two `username` keys (valid, then `--script=x`); two `secret` keys (valid, then `{"Password":"a\nb"}`); `secret:{"Password":"x","Cookie":"y"}`; a second `type` key (`{"type":"Connect",…,"type":"Exec"}`) | planned |
| §8b G1 password boundaries (004 rule rows) | T05 `core ipc::secret::tests::password_rule_table`: accepted: 1 byte, 1024 bytes ASCII, 1024 bytes of 4-byte chars (256 × `😀`), `" pw "` (spaces kept, exposed value equal); refused: 0 bytes, 1025 bytes, 1023 + `é` (1025), CR, LF, NUL at start/middle/end. Red: rule absent | planned |
| §2 wire shapes | T06 `core ipc::message::tests::requests_and_replies_have_their_documented_wire_shape` extended: exact JSON of `Connect` (all keys), `Disconnect{}`, `Status{}`, `Connecting`, each `Disconnected{how}`, each `Status{state}` (4 kinds, `Exited` with `Code`, `Signal`, `Other`), each `Refused{error}` incl. each `UnavailableReason`; `decode_reply` refuses an extra field on each new reply and on `TunnelState` | planned |
| app.md proptest rule | T07 `proptest_request_round_trip` / `proptest_reply_round_trip` extended with `Connect` (valid profile strategy: name/username/group from safe char sets and lengths up to their max, each protocol, optional fields, password 1..=1024 bytes without CR/LF/NUL), `Disconnect`, `Status`, every new reply | planned |
| AC4, §8b G2 (Debug/errors) | T08 `core ipc::message::tests::connect_debug_and_errors_hold_no_secret`: planted `PLANTED-pw-006` and username `planted-user-006`: `format!("{:?}")` of `Request::Connect`, `Step::Tunnel`, `TunnelCommand`, `Secret`, `WirePassword` holds neither (and holds `[REDACTED]` and the profile id); a refused `Connect` holding the planted password → `Error{Malformed}` frame without it | planned |
| AC2 nothing leaks in refusal | T09 `core ipc::message::tests::error_reply_carries_no_peer_text` extended with a `Connect` frame | planned |
| AC3/5/7/8/11, §8 edges 1–3, §13 l.13 | T10 `core tunnel::tests::machine_table`: every row of the _Tunnel machine_ table as a `(name, inputs, expected effects per input, final status)` case, including: stale `Deadline(Int)` after `ChildExited`; `Deadline(Term)` in `Stopping{Int}`; two `Disconnect`s while `Running` → one `Signal(Int)`, both tickets get `Disconnected`; `Disconnect` in `Starting` then `Started` → `Connecting` to the connector first, then `Signal(Int)`; `Disconnect` in `Starting` then `Unavailable` → waiter `NotConnected`; `Exited` + `Status` twice → `Exited`, then `Idle`; `Exited` + `Connect` → `Start`; `Shutdown` in each phase | planned |
| §8b G4 (core side) | T11 `core tunnel::tests::idle_and_exited_never_signal`: every `Input` kind fed to `Idle` and `Exited` → no `Signal` effect | planned |
| §2 timings | T12 `core tunnel::tests::teardown_waits_are_10_and_5_seconds`: `SIGINT_WAIT == 10 s`, `SIGTERM_WAIT == 5 s` | planned |
| AC6 (reason kind only) | T13 `helper tunnel::start::tests::reason_of_each_verify_error`: each `VerifyError` variant (Pin × each `PinReason` and file, VersionSpawn, Timeout, Exit, Unsupported) → its `UnavailableReason`; encoded reply holds no path | planned |
| AC3, §13 l.3 | T20 `helper tunnel::tests::valid_connect_spawns_pinned_binary_with_005_argv` (fake, `current_thread` runtime): reply `Connecting{id}`; `records/<pid>/argv` == `args::build(fields, AuthInput::Password)` exactly; spawned program == the verified `<tmp>/pins/openconnect` (fake records `current_exe`); `env` == exactly `["PATH=/usr/bin:/bin:/usr/sbin:/sbin"]`; `stdin` == password bytes + `\n` and EOF; `Status` → `Running{id, since}` with `t0 ≤ since ≤ t1` | planned |
| AC4, §13 l.4, §8b G2 | T21 `helper tunnel::tests::planted_password_reaches_only_stdin`: under `capture_logs()` (actor on the test thread), Connect → Status → Disconnect, plus a refused Connect (AlreadyConnected): the planted password is absent from every log line, every reply frame (encoded), recorded argv and env; positive controls `tunnel_started`, `teardown_signal` lines present | planned |
| AC5, §13 l.5 (unit) | T22 `helper tunnel::tests::connect_while_running_is_already_connected`: second `Connect` → `Refused{AlreadyConnected}`; exactly one `records/<pid>` dir and one `version-*` file | planned |
| AC7, §13 l.6 (Clean) | T23 `…::disconnect_clean_on_sigint`: default fake → `Disconnected{Clean}`; child exit is by SIGINT; `Status` → `Idle` | planned |
| AC7, §13 l.6 (Terminated) | T24 `…::disconnect_terminated_after_sigint_wait` (timers 300 ms / 300 ms): `ignore-int` → `Terminated`; `signals` == `INT\n` only before TERM kills it; elapsed ≥ 300 ms | planned |
| AC7, §13 l.6 (Killed + warn) | T25 `…::disconnect_killed_after_both_waits`: `ignore-int-term` → `Killed`; `signals` == `INT\nTERM\n`; exit by signal 9; `capture_logs` holds `WARN` `teardown_killed`; elapsed ≥ 600 ms | planned |
| §8 edge 2 | T26 `…::child_exiting_during_sigint_wait_is_clean`: `slow-int`, timers 2 s / 2 s → `Clean`; `signals` == `INT\n` (no TERM); elapsed < 2 s | planned |
| §8 edge 3 | T27 `…::child_exiting_during_sigterm_wait_is_terminated`: `slow-term`, timers 300 ms / 2 s → `Terminated`; `signals` == `INT\nTERM\n`; exit code 0 (not signal 9) | planned |
| AC8, §13 l.7 | T28 `…::disconnect_when_idle_or_exited_is_not_connected`: fresh actor → `Refused{NotConnected}`; after an `exit=2` child → `NotConnected` and `Status` still `Exited` | planned |
| AC11, §13 l.10 | T29 `…::unexpected_exit_is_reported_once`: `exit=2` → `Status` `Exited{id, Code(2)}`, then `Idle`; `segv` → `Exited{id, Signal(11)}`; then a new `Connect` spawns again | planned |
| AC6, §13 l.11 | T30 `…::verify_failure_is_unavailable_and_spawns_nothing`: pins file mode 0775 → `Refused{OpenconnectUnavailable{Pin}}`; no `records/` entry at all (not even `version-*`); `Status` `Idle` | planned |
| §8b G4, §13 l.12 | T31 `helper platform::process::tests::reaped_child_gets_no_signal`: spawn fake `exit=0`, `wait()` it, then `signal(Int/Term/Kill)` → `NoChild` each; a live sentinel fake (`ignore-int-term`) spawned separately has an empty `signals` file afterwards | planned |
| §8 edge 4 | T32 `helper tunnel::tests::stdin_write_failure_is_spawn_failed_then_exited`: `exit-early` fake; the `before_stdin` hook (test-only) polls `/bin/ps -o stat= -p <pid>` until it reports `Z` (exited, not yet reaped: an event, not a sleep), so the write meets a closed read end (`BrokenPipe`) → `Refused{SpawnFailed}`; the machine's `Signal(Kill)` hits the zombie harmlessly; `Status` → `Exited{id, Code(7)}` exactly | planned |
| §8 edge 6 | T33 `…::chatty_child_does_not_block`: `chatty` → `Connecting`; `stdin` recorded in full; `Status` `Running` | planned |
| AC10 (unit) | T34 `…::shutdown_tears_down_then_finishes`: Running + `shutdown()` → fake `signals`/exit by SIGINT, `shutdown()` returns after the child is reaped; `Idle` actor `shutdown()` returns at once | planned |
| External failure (spawn) | T35 `…::spawn_failure_is_spawn_failed_and_idle`: `version-gate` fake; while `--version` waits, the test removes `pins/openconnect`, then creates `gate` → `Refused{SpawnFailed}`; `Status` `Idle`; no `records/<pid>` dir | planned |
| AC1, §9b (hostile table on v2) | T40 `helper tests/hostile.rs`: existing table runs with `PROTOCOL_VERSION = 2`; `{"type":"Connect"}` row moves to `Malformed`, `Exec{}` added as `UnknownCommand`; new rows: Hello v1, v3, u32::MAX → `UnsupportedVersion` + EOF; `Connect`/`Disconnect`/`Status` before Hello → `OutOfOrder` + EOF | planned |
| AC2, §13 l.2, §8b G1 (full app) | T41 `helper tests/tunnel_e2e.rs::each_refused_connect_shape_is_malformed_and_spawns_nothing`: Helper with `--test-openconnect-dir`; each §8b shape from T04's named list, including the four N1 duplicate-key shapes (not the 001 table: that runs at unit level) after Hello → `Error{Malformed}` + EOF; `Exec{}` → `UnknownCommand`; after all, `records/` is empty and a fresh connection still gets `Pong` | planned |
| AC3, AC4 (full app) | T42 `…::valid_connect_through_the_socket`: `Connecting{id}`; argv/env/stdin as T20; recorded argv (what `ps` shows) lacks the password | planned |
| AC12, §13 l.5, §8b G3 (real overlap) | T43 `…::ten_concurrent_connects_spawn_once`: `version-gate`; 10 connections each Hello'd, a `Barrier` releases 10 `Connect` writes; the 9 `Refused{AlreadyConnected}` arrive while `--version` is held (gate not yet created; proves overlap); then `gate` → the 10th gets `Connecting`; exactly 1 `version-*` and 1 `records/<pid>` | planned |
| §8 edge 1 | T44 `…::disconnect_while_connect_pending`: `version-gate`; A sends `Connect`, wait for `version-*`; B sends `Disconnect` (no reply yet); create `gate` → A gets `Connecting`, B gets `Disconnected{Clean}`; A's `Status` → `Idle` | planned |
| AC9, §13 l.8, NFR-REL-001 | T45 `…::client_close_and_kill_leave_tunnel_running`: (a) client drops its socket after `Connecting`; (b) a `/usr/bin/nc -U <socket>` child sends Hello+Connect, the test reads `Connecting` from its stdout, then `SIGKILL`s `nc`. Each time: `kill(fake_pid, 0)` succeeds, `signals` empty, new connection `Status` → `Running{id, since}` | planned |
| AC10, §13 l.9 | T46 `…::sigterm_tears_down_before_exit_0` (and SIGINT variant): Running; `SIGTERM` to the Helper → Helper exits 0; before that exit the fake was gone (its pid no longer exists when `wait` returns; the `slow-int` fake recorded `signals == INT\n` and exited 0, so no SIGTERM was sent); socket file removed | planned |
| AC4, §13 l.4 (full app logs) | T47 `…::planted_password_absent_from_helper_output`: `--log-level trace`, the T42 + T46 flows with the planted password: Helper stderr lacks it; holds `tunnel_started` and `teardown_signal` | planned |
| §8 edge 5 | T48 `…::connect_frame_at_64k_is_accepted`: max-length valid Profile (64-char name, 2048-byte URL, 256-char username, 128-char group, timeout, fingerprint) + 1024-byte password + JSON whitespace to exactly 65 536 body bytes → `Connecting`; same + 1 byte → `Error{FrameTooLarge}` and nothing spawned | planned |
| general.md Helper command set (wrong peer) | T49 `…::wrong_peer_sends_nothing_for_each_new_command`: `--allowed-uid <me+1>`; `Connect`/`Disconnect`/`Status` each → `Error{PeerRejected}` + EOF; nothing spawned | planned |
| general.md Helper command set (oversize) | T50 `…::oversize_new_commands_are_refused`: length `MAX+1` header followed by a `Connect`/`Disconnect`/`Status` body prefix → `FrameTooLarge`; nothing spawned | planned |
| general.md Helper command set (unknown version) | T51 `…::v1_client_cannot_connect`: Hello v1 → `UnsupportedVersion`, the `Connect` written after it gets EOF; nothing spawned | planned |
| §9b agent ping, round trip | T52 existing `agent_e2e.rs`, `round_trip.rs`, `lifecycle.rs`, `logging.rs`, `agent ping_helper_cli.rs`, agent `helper_client` unit tests pass unchanged on v2; `client_opening_is_hello_then_ping` asserts `protocol_version: 2` | planned |
| G5 | T53 `helper cli::tests::test_openconnect_dir_is_absolute`: relative path → clap error (exit 2 path); absolute accepted (debug build). Release absence: by `cfg`, not testable in the debug suite → `N/A — compiled out of release builds; reviewer checks the cfg attributes` | planned |
| AC6 (full app), Refused keeps connection | T54 `…::unavailable_through_the_socket_keeps_connection`: pins dir mode 0775 → `Refused{OpenconnectUnavailable{Pin}}`; same connection then `Status` → `Idle`; nothing spawned | planned |
| F1, §8b G2 (no parsed copy) | T56 `core ipc::message::tests::decoder_buffers_nothing`: behavioural witness that the hand-written seed (not serde's tag-buffering derive) runs: `{"profile":…,"secret":…,"type":"Connect"}` (valid otherwise) → `Malformed`, `{"x":1,"type":"Exec"}` → `Malformed` (serde's derive would accept the first and the old classifier would answer `UnknownCommand` for the second); the same `Connect` with `type` first → `Ok`; a valid `Connect` whose password holds `\"`, `\\` and `\u00e9` escapes decodes to the exact unescaped value. Red: today's derive accepts any key order | planned |
| §9b item 2 (`test-uses-bins` edge) | T55a `scripts/tests/app-related.test.mjs` existing case `agent-only file` → `['agent','helper']` still passes; new case `test-support fake` (`crates/test-support/src/bin/fake-openconnect.rs`) → selection includes `helper` (dev-dependency edge and `test-uses-bins`). T55b `helper tests/manifest.rs::helper_test_uses_bins_names_agent_and_fake`: parses `crates/helper/Cargo.toml` with `toml` (dev-dep) → `package.metadata.app.test-uses-bins == ["agent", "ocui-test-support"]` | planned |
| §9b item 3 (002 root socket, launchd job, installed Helper) | `Status` through the `make helper-install` Helper | N/A — QA §11: needs root and launchd; 006 changes neither the socket setup nor the plist (no file under `packaging/` or `server/socket_dir.rs` in the diff) |
| §9b item 4 (`Verified` is the only way to spawn) | By construction: `platform::process::spawn(verified: &Verified, argv)` is the only spawn of openconnect for a Tunnel, its program is `verified.openconnect()`, and `Verified` has private fields with no public constructor; its constructors are `verify` (production), `verify_with` (private to `platform::openconnect`) and `verify_in` (`#[cfg(debug_assertions)]`, crate-private). T57 `helper platform::process::tests::spawn_runs_the_verified_path`: the recorded `current_exe` equals `verified.openconnect()`; plus 005's existing `compile_fail` doctest on `Verified { … }` (still passes) | planned |
| F2 (fake build / staleness, fail closed) | T58 `helper` test fixture `fake_bin()` (shared by unit and e2e tests): panics `"fake-openconnect missing at <path>: run the tests with --workspace"` when absent, and `"fake-openconnect at <path> is older than its source: rebuild with --workspace"` when its mtime is older than `crates/test-support/src/bin/fake-openconnect.rs`; a unit test points it at a temp path (absent) and at a temp file older than a touched temp source (stale) and asserts each panic message | planned |
| §13 l.14 UI thread | N/A — Helper only, no UI thread | N/A — Helper has no UI |
| §13 l.14 OS states beyond Agent quit and Helper SIGTERM | N/A — 014 (sleep/wake) and QA (§11) | N/A — out of scope per §13 |
| §11 QA (real gateway, routes/DNS restored) | human-run, not automated | N/A — needs a real VPN gateway and root (QA notes) |
| Claims | each sentence the diff adds, cleared in the impl log (`claims-scan`) | planned |

## Threat & Probe Matrix

Tested first (in this order) because a reviewer probes them:

| # | probe | expected | test |
| --- | --- | --- | --- |
| P1 | 10 concurrent `Connect` while verify is held | 1 spawn, 9 `AlreadyConnected` | T43 |
| P2 | `Connect` while `Stopping` | `AlreadyConnected`, no spawn | T10 |
| P3 | `Disconnect` ×2 concurrent while `Running` | one SIGINT, both replied | T10 (+ T24 `signals` count) |
| P4 | stale timer after the child exits | no SIGTERM | T26, T10 |
| P5 | `Disconnect` from B during A's `Starting` | A `Connecting`, B `Clean` | T44, T10 |
| P6 | SIGTERM during `Starting` | start finishes, then teardown, then exit 0 | T10 (`Shutdown` in `Starting`); binary path covered by T46 for `Running` |
| P7 | reaped child / recycled pid | no signal | T31, T11 |
| P8 | password through argv/env/logs/replies/Debug/refusal frames | absent | T08, T09, T21, T42, T47 |
| P9 | hostile `Connect` fields, extra keys, unknown secret kinds, unknown commands | `Malformed` / `UnknownCommand`, nothing spawned | T04, T41 |
| P10 | wrong peer / oversize / v1 for each new command | refused, nothing spawned | T49, T50, T51 |
| P11 | Agent killed mid-session | Tunnel stays `Running` | T45 |
| P12 | spawn fails after verify passed | `SpawnFailed`, `Idle` | T35 |
| P13 | child exits before the stdin write | `SpawnFailed`, `Exited{Code(7)}` | T32 |
| P14 | chatty child | not blocked | T33 |

State matrix (security_sensitive): command × phase × peer. Peer: allowed uid (all rows above) /
other uid (T49: refused before any read, for every command). Command × phase: every pair is a row
of T10.

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `verify()` (`platform/openconnect.rs`) spawns `--version` | spawns the pinned binary | yes: called only from the start task (and tests); unchanged | T20, T30 |
| `serve` signal handling (SIGINT/SIGTERM) | ends the Helper | yes: now runs the teardown first | T46, T34 |
| `connection::handle` refusals (`Error{…}` + close) | replies to a peer | yes: unchanged for protocol errors; `Refused{…}` never closes | T40, T54 |
| Agent `helper_client` (`ClientSession`) | speaks the protocol | yes: reads `PROTOCOL_VERSION` (now 2) | T52 |
| `Bound::discard` / `remove_if_ours` | socket removal at exit | yes: unchanged, still after the listener drops | T46 (socket gone) |
| Helper killed by SIGKILL | openconnect left running | not covered (can't run code) | Known limit 2 (task doc §8) |
| Helper tests run another member's binary (`ocui-test-support`'s `[[bin]] fake-openconnect`), like helper → `agent` (000.01) | tests depend on a binary cargo builds only for `--workspace` runs | yes: (1) `scripts/app-test.sh` runs nextest with `--workspace` in both modes, which builds every member's bins first; (2) `crates/helper/Cargo.toml` `test-uses-bins = ["agent", "ocui-test-support"]` (plus the existing dev-dependency edge) so `test-related` selects helper when the fake changes; (3) `fake_bin()` fails closed when the binary is missing or older than its source | T55a, T55b, T58 |
| A second Helper process | a second Tunnel owner | stale-socket rule (000.01) refuses a second listener on the same socket | Known limit 7 |

Search run: `grep -rn "Command::new\|process::Command\|kill(\|killpg" crates/` → `verify`'s
`run_version` (+ its `killpg`) and test files only; `grep -rn "PROTOCOL_VERSION" crates/` → session,
client, tests.

## Outbound order

The one outbound write is spawning openconnect (and writing its stdin). Before it: the frame is
decoded and every Profile field re-parsed through 001's constructors and the password rule
(session), the machine admits the `Connect` (phase), and `verify()` passes. A refusal at any of
these → zero spawns (T04/T41, T22/T43, T30/T54). Errors the spawn can raise: `verify` error →
`OpenconnectUnavailable{reason}`; `spawn` `io::Error` → `SpawnFailed`, `Idle` (T35); stdin write
error → `SpawnFailed`, child killed, `Exited` (T32). No job queue, no retries: N/A for deadlines
beyond the teardown timers (T24–T27).

## Known limits

1. (task doc §8, 1) Until 007, `Running` means "openconnect is running". `Starting` covers verify +
   spawn + the stdin write.
2. (task doc §8, 2) Helper killed with SIGKILL → openconnect keeps running; the next Helper reports
   `Idle` (`kill_on_drop(false)` is deliberate).
3. (task doc §8, 3) Peer check UID-only until P3.
4. Secret copies outside the zeroizing types (closed list): (a) serde_json's private scratch
   buffer, which holds a decoded string only when it contains a JSON escape (`\"`, `\\`, `\t`,
   `\uXXXX`) and is freed without zeroing; (b) the kernel pipe buffer, which holds the line until
   openconnect reads it; (c) `encode`'s output `Vec` on the sending side (serde_json grows it by
   reallocating; the Agent's send path is 009's, which wraps its frame in `Zeroizing`); (d) a core
   dump taken while a `Connect` is in flight (macOS default `ulimit -c 0`). The Helper's frame body
   (`Zeroizing`), the `WirePassword` `String` (zeroized on refusal, `SecretString` on accept) are
   zeroized; decoding builds no `serde_json::Value` and no serde `Content` buffer (F1, T56).
5. `--test-openconnect-dir` exists in debug builds; a debug Helper run as root by hand could be
   pointed at another dir (it still applies the full pin rule with owner = its euid, i.e. root).
   `make helper-install` installs the release build only.
6. The password rule is written twice (here and in 004) until the second of the two merges
   (see _Decision on 004's `Password` rule_).
7. One Tunnel per Helper process; a second Helper can't bind the same socket (000.01's rule), but
   a second Helper on another `--socket` would own its own Tunnel (dev/test only; launchd runs one).
8. `Stopping{Kill}` waits for the exit with no further deadline: a process SIGKILL can't end
   (uninterruptible sleep) holds the teardown; launchd's own exit timeout then kills the Helper
   (Known limit 2 applies).
9. Teardown time at Helper shutdown is up to 15 s plus the reap, plus, when SIGTERM arrives in
   `Starting`, the rest of `verify()` (005's `--version` deadline) and the stdin write; launchd's
   default `ExitTimeOut` is 20 s (the plist from 002 does not set one), so a shutdown that overruns
   it is Known limit 2.

Items 4–9 go into the task doc's §8 (doc fix rows below; the orchestrator applies them: the
implementer doesn't edit the task doc).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `crates/core/src/ipc/mod.rs:5-7` | "the only command after it is [`Request::Ping`], answered by [`Reply::Pong`]. Every refusal is a [`Reply::Error`] holding an [`IpcError`] code, after which the Helper closes the connection." | "the commands after it are `Ping`, `Connect`, `Disconnect` and `Status` (closed list, [`KNOWN_REQUESTS`]). A protocol refusal is a [`Reply::Error`] holding an [`IpcError`] code, after which the Helper closes the connection; a Tunnel refusal is a [`Reply::Refused`] holding a [`TunnelError`], and the connection stays open." |
| `crates/core/src/ipc/session.rs:28-31` (`ServerSession` doc) | "`Ready` + `Ping` → `Pong`, `Ready`" list | the closed list of _Session transitions_ |
| `crates/core/src/ipc/message.rs:3-5` (module doc) | "Every variant of [`Request`] and [`Reply`] is a struct variant (a field-less command is written `Ping {}`): serde applies `deny_unknown_fields` to struct variants of an internally-tagged enum, but not to unit variants, so a unit variant would accept `{\"type\":\"Ping\",\"x\":1}`." | "Every variant of [`Request`] and [`Reply`] is a struct variant (a field-less command is written `Ping {}`). [`Reply`] decodes through serde's internally-tagged derive, which applies `deny_unknown_fields` to struct variants but not to unit variants. [`Request`] decodes through [`decode_request`]'s hand-written seed: first key `type`, then one `deny_unknown_fields` body struct per command, read straight from the input." |
| `crates/core/src/ipc/message.rs:95-101` (`decode_request` doc) | "Closed classification: a body that parses as a [`Request`] is that request; a JSON object whose `type` is a string outside [`KNOWN_REQUESTS`] is [`IpcError::UnknownCommand`]; every other body is [`IpcError::Malformed`]." | "Closed classification: a body that parses as a [`Request`] is that request; a JSON object whose first key is `type` with a string value outside [`KNOWN_REQUESTS`] is [`IpcError::UnknownCommand`]; every other body (including `type` not first, a duplicate key, an unknown field) is [`IpcError::Malformed`]. Decoding reads each value straight from `body` into its typed field: it builds no `serde_json::Value` and no serde `Content` buffer." |
| `docs/01-technical-specs/07-coding-standards/app.md:116-118` (Wire format) | "one serde JSON object, internally tagged by `type`, with `deny_unknown_fields`;" | "one serde JSON object, internally tagged by `type` (requests: `type` is the first key), with `deny_unknown_fields`;" |
| `crates/core/src/lib.rs:3-7` | "… the openconnect argument builder, pinned paths, version rule and pin rule ([`openconnect`])." | add "and the Helper's Tunnel state machine ([`tunnel`])" |
| `crates/helper/src/lib.rs:3-5` | "answers the fixed command set of `ocui_core::ipc` (`Hello`, then `Ping`). It spawns one program: the pinned openconnect copy with `--version`, inside [`verify`], after its file checks pass." | "answers the fixed command set of `ocui_core::ipc` (`Hello`, then `Ping`, `Connect`, `Disconnect`, `Status`). It spawns one program, the pinned openconnect copy: with `--version` inside [`verify`], and for `Connect` with the argv of `ocui_core::openconnect::args::build`, after `verify` passes." |
| `crates/helper/src/server/mod.rs:43-44` (`run` doc) | "Runs the Helper … until SIGINT or SIGTERM, then removes the socket file …" | "… until SIGINT or SIGTERM, then stops accepting, removes the socket file, tears the Tunnel down (SIGINT → 10 s → SIGTERM → 5 s → SIGKILL) and returns." |
| `crates/helper/src/server/connection.rs:10-12` | handle doc | add "`Connect`, `Disconnect` and `Status` go to the Tunnel actor; its reply is sent and the connection stays open." |
| `crates/agent/src/runtime/helper_client.rs:1` | unchanged ("`Hello`, then `Ping`") | none (still true) |
| `docs/01-technical-specs/07-coding-standards/app.md:157-158` | "Test-only hidden flags (closed list): `agent --self-test-quit`, `agent --timeout-ms <50..=60000>`, `helper --read-timeout-ms <50..=60000>`; each sets a deadline …" | "… `helper --read-timeout-ms <50..=60000>`, and in debug builds only `helper --test-openconnect-dir <absolute dir>` (verifies `<dir>/openconnect` and `<dir>/vpnc-script` with the Helper's own euid as the required owner; compiled out of release builds); each of the first three sets …" |
| `docs/01-technical-specs/07-coding-standards/app.md:103-108` (Privileged helper and IPC, "an unknown version … closes the connection") | unchanged sentence | append: "A command the Helper refuses for the Tunnel's state (`AlreadyConnected`, `NotConnected`, `OpenconnectUnavailable`, `SpawnFailed`) gets `Refused` and the connection stays open. openconnect runs with an empty environment plus `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, its own process group, the password on stdin then stdin closed; teardown is SIGINT → 10 s → SIGTERM → 5 s → SIGKILL to that child only." |
| `docs/01-technical-specs/01-architecture/architecture.md:17-22` (layout) | no `tunnel` line | add `  tunnel        the Helper's Tunnel state machine (Idle → Starting → Running → Stopping → Exited/Idle), pure` |
| `README.md:4` | "the Helper (answers `Ping` on its Unix socket)" | "the Helper (answers `Ping`, `Connect`, `Disconnect` and `Status` on its Unix socket and runs the pinned openconnect)" |
| task doc `006-…md` §2 bullet "Replies" (line 33) | "`state` = `Idle` \| `Running { profile_id, since }` \| `Exited { profile_id, code_or_signal }`" | "`state` = `Idle` \| `Starting { profile_id }` \| `Running { profile_id, since }` \| `Exited { profile_id, code_or_signal }`; refusals come as `Refused { error }` and keep the connection open" (orchestrator applies) |
| task doc `006-…md` §4c Platform code (line 62) | "the Tunnel state machine (`Idle → Running → Exited/Idle`)" | "the Tunnel state machine (`Idle → Starting → Running → Stopping → Exited/Idle`; `Status` reports `Starting` while verify, spawn and the stdin write run, and `Running` while `Stopping`)" (orchestrator applies) |
| task doc §8 Known limits | 3 items | add items 4–9 of _Known limits_ above (orchestrator applies) |
| task doc §8b Guard 1 | "(refused by 004's `Password` rule re-applied here)" | "(refused by the same rule as 004's `Password`, written in `ipc::secret` until 004 merges: Known limit 6)" (orchestrator applies) |

Searches: `grep -rn -i -E "then .Ping|only command|spawns one program|Every refusal|test-only hidden flags|answers .Ping|Hello.{0,10}Ping" docs/01-technical-specs docs/00-requirements README.md crates`
(hits: `app.md:157`, `README.md:4`, `ipc/mod.rs:5-6`, `session.rs:115` (client doc, still true),
`helper/src/lib.rs:4`, `agent cli.rs:22` / `helper_client.rs:1` (still true: the Agent only
pings), `requirements.md:122` and the v1 interface spec `:112` (FR-FND-001, walking skeleton:
still true)); `grep -n -i "helper\|ipc" architecture.md` (layout lines 17-31).

## Step-by-Step Instructions

1. `Cargo.toml`: tokio features + `"process"`. `crates/helper/Cargo.toml`: `test-uses-bins = ["agent", "ocui-test-support"]`, dev-dep `toml`. `crates/test-support/Cargo.toml`: deps `tokio`
   (`rt`, `signal`, `macros`), `nix`; `[[bin]] name = "fake-openconnect"`.
2. Core, red first: T01–T03 rows in `session.rs` tests; T04–T09 in `message.rs` /
   `secret.rs` / `wire.rs` / `tunnel.rs` (ipc) tests; T10–T12 in `crates/core/src/tunnel.rs`.
   Run → red (`make x CMD="cargo nextest run --workspace -E 'package(ocui-core)'"` with clippy
   and fmt in the same `CMD`).
3. Implement `ipc/secret.rs`, `ipc/wire.rs`, `ipc/tunnel.rs`, message variants, `KNOWN_REQUESTS`,
   `PROTOCOL_VERSION = 2`, session `Step` enum, `tunnel.rs` machine; make
   `profile::test_shapes` `pub(crate)`; `redact` re-export → green.
4. `fake-openconnect` binary (modes table).
5. Helper, red first: T13, T20–T35 in `crates/helper/src/tunnel/tests.rs` and
   `platform/process.rs` tests (a `Fixture` copying `fake-openconnect` from
   `current_exe()/../fake-openconnect` into `<tmp>/pins/`, calling `verify_with(pins, me())` for the
   config's `verify` closure, a call counter); T53 in `cli.rs`.
6. Implement `platform/process.rs`, `tunnel/{mod,start}.rs`, `cli.rs` flag (+ `lib.rs`
   `verify_in`, `start_with` passing a `TunnelConfig` into `Bound`/`Settings`),
   `server/{mod,connection}.rs` → green.
7. Binary e2e: extend `tests/common/mod.rs` (`Helper::start_with_pins`, `fake_bin()`, `PinsDir`
   fixture, `connect_v2()`, `connect_frame(...)`), `tests/hostile.rs` (T40), new
   `tests/tunnel_e2e.rs` (T41–T51, T54); update `session.rs` client test (T52); `tests/manifest.rs` (T55b);
   new case in `scripts/tests/app-related.test.mjs` (T55a); T56 with the core decoder (step 2–3); T57, T58 with step 5.
8. Doc fixes (table above, minus the task-doc rows).
9. Quick-run final: `make tools-up`, then one `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run --workspace --all-features -E '<filter: ocui-core ipc/tunnel tests + helper tests>'"`
   on a clean tree at the last code commit; `node scripts/claims-scan.mjs`; impl log.

## Plan fix

| finding | what changed |
| --- | --- |
| F1 (option a) | `Request` decoding is a hand-written `RequestSeed` (first key `type`, then derived `deny_unknown_fields` body structs through `MapAccessDeserializer`); `classify_refused` and its `serde_json::Value` are deleted (_Messages_ row). G1 mechanism and default, G2 threat line, Known limit 4 (closed list a–d) rewritten. New row T56; doc-fix rows for the `decode_request` doc and app.md wire format; task doc §8 row (Known limit 4 text) is covered by the existing "add items 4–9" row |
| F2 | Test rows T55a/T55b (§9b item 2), §9b item 3 `N/A — QA §11`, T57 + construction statement (§9b item 4), T58 (fake missing/stale fails closed); _Siblings_ row for the cross-member test binary; design row names the build and selection mechanism; Step 1 and 7 updated |
| N1 | four duplicate-key shapes added to T04 and T41 |
| F3–F6 | applied by the orchestrator in 93f16fb |

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G5 each have mechanism, invariant, threat line, allow-list and the refusing default with its test (G1: seed default + `TestOnlyCommandXyz`/`TestOnlySecretXyz` + duplicate keys + `type` not first in T04/T56; G3: every non-admitting phase in T10; G4: `NoChild` T31; G5: relative path T53, bad pins T54). Exact refusals: `Error{Malformed/UnknownCommand/UnsupportedVersion/OutOfOrder/PeerRejected/FrameTooLarge}` + close; `Refused{AlreadyConnected/NotConnected/OpenconnectUnavailable{reason}/SpawnFailed}` + open |
| 2 Kinds | pass | Closed lists with their default: request `type`s (`KNOWN_REQUESTS`, other string → `UnknownCommand`, else `Malformed`); `Secret` kinds (`Password`; others → `Malformed`, `Cookie` included as a named row since 008 names it); `UnavailableReason` (exhaustive `match` on `VerifyError`, no `_`); `ExitKind` (`Code`/`Signal`/`Other` for neither); `Stage`→signal (exhaustive); machine inputs × phases (table, the "any other" row ignores). Search: `grep -n "enum VerifyError" -A25 crates/helper/src/platform/openconnect.rs` → 5 variants, all mapped |
| 3 Locks | N/A — no lock: the Tunnel has one owner task (G3); no mutex is added |
| 4 Tests | pass | Every AC (12), §8 edge (6 + limits), §8b guard (4 + G5), §9b item (4: T40/T52, T55a/T55b, N/A — QA §11, T57), §13 line (14) maps to a T-row above; F1 has T56, F2's fail-closed fixture T58; new paths (spawn failure T35, stdin failure T32, Refused keeps connection T54, shutdown T34/T46) have rows |
| 5 Known limits | pass | 9 items; item 4 is now a closed list (a–d) of every secret copy outside the zeroizing types, checked against the decode path: body (`Zeroizing`) → seed (borrowed `&str` or serde_json scratch for escapes) → `WirePassword` `String` (zeroized) → `SecretString` → `write_secret`; the encode side (c); 4–9 are new and have task-doc §8 doc-fix rows; unverified constant: launchd `ExitTimeOut` default 20 s (item 9, from launchd.plist(5), not tested) |
| 6 Siblings | pass | `grep -rn "Command::new\|process::Command\|kill(\|killpg" crates/` → `platform/openconnect.rs:run_version` (+ `killpg`), tests only; `grep -rn "PROTOCOL_VERSION" crates/` → session/client/tests; `grep -rn "tokio::spawn\|signal(SignalKind" crates/helper/src` → `server/mod.rs` only; `grep -rn "test-uses-bins\|CARGO_BIN_EXE\|with_file_name" crates scripts` → helper `Cargo.toml` (agent), `tests/common/mod.rs` and `agent_e2e.rs` (agent bin), `scripts/app-related.mjs` → the cross-member binary row. Each hit is a _Siblings_ row |
| 7 Doc fixes | pass | Searches listed under _Doc fixes_, plus `grep -rn "internally tagged\|classify\|Closed classification" crates/core/src docs/01-technical-specs` for F1 (hits: `message.rs` module doc l.3-5, `decode_request` doc, app.md wire format: a row each); each false-made sentence has a row with old → new; still-true hits listed as such |
| 8 Outbound order | pass | _Outbound order_: all parsing + phase + verify before spawn; each error has an outcome and a row (T30/T35/T32) |
| 9 Stale text | pass | No "open decision" left (the 004 question is ruled); round 1; Rust test idioms only; no contract commit in this project |
