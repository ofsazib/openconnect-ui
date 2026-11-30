# 036 — development plan (round 1)

run: quick · plan review: yes · branch `task/036-command-line-companion-ocui` (origin/dev merged at `ae2cffc`: spec amendments A1, A2; ADR 0012, 0013)

## Decisions for plan review

The task doc predates A1 (XPC transport, task 030.01) and A2 (ad-hoc signing, ADR 0013). These are
the readings this plan builds on; each one that the domain owner rules otherwise changes the rows
named.

| # | question | decision in this plan | rows it drives |
| --- | --- | --- | --- |
| Q1 | How does `ocui` reach the Helper under A1? | Over the Helper's XPC Mach service `<bundle id>.helper` (privileged lookup), through the Agent library's existing `runtime::link::HelperEndpoint` → `platform::XpcConnector` (task 030.01). `crates/cli` depends on the `agent` lib; no new libxpc module, no new `unsafe`, no Unix-socket path to the Helper (the dev socket goes away in 030.02). Recorded as ADR 0014 (a new crate edge `cli → agent`). Rejected: a second `platform/xpc.rs` in `crates/cli` (a second copy of 750 lines of `unsafe`); `ocui` as a second `[[bin]]` of the `agent` package (§2 names `crates/cli`). | A-1, T-H1..T-H6, T-E1, D-3, D-9 |
| Q2 | What does "release build / team-id build signature check" mean for the CLI peer under A2? | (a) **Helper side:** nothing changes. A team-id Helper's libxpc requirement already allows `identifier "<bundle id>.cli"` (030 `ALLOWED_IDENTIFIERS`); every shipped build (team id empty, ADR 0013) checks the per-message euid only, the same as for the Agent. (b) **Agent control socket:** chosen at compile time from `ocui_core::ipc::BUILD_SIGNATURE_POLICY`: `DevBuild` (every A2 build) → uid check only, one log line `control signature check disabled: dev build`; `TeamId(t)` → after the uid check, the peer's audit token (`LOCAL_PEERTOKEN`) → `SecCodeCheckValidity` against `anchor apple generic and certificate leaf[subject.OU] = "<t>" and identifier "<bundle id>.cli"` within 2 s; the token is read again before each frame (the 030 socket rule). No team-id build is made under A2, so this branch is tested with a fake verifier only (§13 says "fake verifier"). | A-6, G1-2, T-S5..T-S8, Known limits 4, 5 |
| Q3 | `--timeout` passes while the Agent is still connecting | `ocui` exits 1 `timed out`; the Agent's connect goes on (the menu's own attempt; it is not cancelled). | Known limit 6, T-C6 |
| Q4 | "any command without the Helper → exit 4" for `list` | Literal: the Agent's `List` reply carries its Helper link; `Down` → exit 4 (no list printed). `Starting` lists. | T-L3 |
| Q5 | Idempotent outcomes | `ocui connect work` while `work` is `Connected` → exit 0 `already connected`; `ocui disconnect` with nothing to stop → exit 0 `not connected` (Agent and Helper paths). | T-C8, T-D4, T-D6 |
| Q6 | `ocui status` uses the Helper's read-once `Status` | Kept (§2, §14): an `Exited` state is reported once and the Helper then reports `Idle`. Without the Agent running, the next Agent start then sees `Idle`, not `Exited`, and does not resume the Reconnect policy. `Subscribe` was rejected for status: its stream carries `CookieIssued` (the Session cookie) to every subscriber. | Known limit 7, Siblings S1..S4 |

## Architecture & Design

### Crates and modules

| where | what | OS-neutral? | thread |
| --- | --- | --- | --- |
| `crates/core/src/control/mod.rs` (new, `ocui_core::control`) | Agent control protocol: `CONTROL_PROTOCOL_VERSION = 1`, `ControlRequest`, `ControlReply`, `ControlError`, `Target`, `ControlName`, `ReasonText`, `HelperLink`, `ListedProfile`, `decode_request`, `decode_reply`, `KNOWN_CONTROL_REQUESTS`; frames through the existing `ipc::frame` codec (4-byte BE length, 1..=64 KiB) | yes | — |
| `crates/core/src/control/session.rs` (new) | sans-IO server session: `Hello` first, then exactly one command, then only replies; every other frame → its `ControlError` and close | yes | — |
| `crates/core/src/control/watch.rs` (new) | `ConnectWatch` / `DisconnectWatch`: closed tables from a `WatchInput` snapshot of the menu model to `Pending` or a final reply | yes | — |
| `crates/core/src/control/install.rs` (new) | `ln_command(exe: &Path) -> Option<String>`: the Settings row's `ln -s "<app>/Contents/MacOS/ocui" ~/.local/bin/ocui` | yes | — |
| `crates/core/src/ui_model/mod.rs` | `UiModel::on_cli_connect(p, now) -> Result<(ClickId, Vec<Effect>), CliRefusal>`, `UiModel::on_cli_disconnect(now) -> Result<(DisconnectPlan, Vec<Effect>), CliRefusal>`, `UiModel::watch_input() -> WatchInput` | yes | main |
| `crates/agent/src/runtime/control/server.rs` (new) | bind (stale rule, symlink refusal, `0600` in the `0700` dir), accept loop (at most 4 connections), per connection: uid check before any read → signature check (team-id build) → frames → `UiMsg::Control` → wait for the controller's replies → write; `ControlGone` on close | no I/O in logic: frame/peer I/O only | tokio runtime |
| `crates/agent/src/runtime/control/peer.rs` (new) | `ControlSignature::{Disabled, Enforced(Arc<dyn ControlVerifier>)}`, `from_build(policy)` | yes (trait) | blocking pool for `verify` |
| `crates/agent/src/platform/codesign.rs` (new, safe code) | `peer_audit_token(fd)` (`nix` `LocalPeerToken`), `SecCliVerifier` (`security-framework`) | macOS | blocking pool |
| `crates/agent/src/ui/controller.rs` | `UiMsg::Control(ControlTicket, ControlCommand)` → resolve target → model call → reply / watch; `UiMsg::ControlGone(ticket)` → drop watch; after each handled message: step every watch | — | main |
| `crates/agent/src/runtime/link.rs` | `HelperEndpoint::production()` and `#[cfg(debug_assertions)] HelperEndpoint::test_service(MachServiceName)`; `from_cli` calls them (pinned copy in `tests/build_config.rs` updated; both still build `Transport::Xpc`) | — | — |
| `crates/agent/src/ui/settings_view.rs`, `core/settings_model/general.rs` | General: `Command-line tool` row: the command (read-only, selectable) + `Copy`; no bundle → note `Available when run from the app bundle`, no button | view model yes | main |
| `crates/cli/` (new package `cli`, bin `ocui`, `#![forbid(unsafe_code)]`, workspace lints) | `args.rs` (clap), `run.rs` (`run(Args, &dyn HelperPort, &dyn AgentPort, &dyn Clock, &mut Out) -> Exit`), `helper.rs` (`HelperPort`: `status()`, `disconnect()` only; `XpcHelper(HelperEndpoint)`), `agent.rs` (`AgentPort`: `list()`, `connect(target, deadline)`, `disconnect()`; `SocketAgent` over `tokio::net::UnixStream`), `output.rs` (text and `--json`), `main.rs` | `run`, `args`, `output` yes | `main` builds a multi-thread runtime and `spawn`s the work (the Agent lib's `debug_assert_off_main` panics on the main thread) |
| `packaging/bundle.sh`, `check-bundle.sh` | `ocui` joined with lipo, ad-hoc signed `--identifier <bundle id>.cli` before the app; `Contents/MacOS/ocui` required | — | — |

### Control protocol (`ocui_core::control`)

Internally tagged by `type`, `deny_unknown_fields`, field-less variants as empty structs.

| request | fields | replies (closed) |
| --- | --- | --- |
| `Hello` | `version: u32` | `Hello { version: 1 }`, `Error { error: UnsupportedVersion }` |
| `List {}` | — | `Profiles { profiles: [ { id, name, host, default } ], helper: Up \| Down \| Starting }` |
| `Connect` | `profile: {"Name": ControlName} \| "Default"` | now: `Refused { refusal }`, `HelperDown {}`, or `Connected { profile_id, name, ip, already: true }` (that Profile is already `Connected`, plan fix F4); else `Started { profile_id, name }`, then exactly one of `Connected { profile_id, name, ip, already: false }`, `Failed { reason: ReasonText }`, `HelperDown {}` |
| `Disconnect {}` | — | now: `NotConnected {}`, `Refused { refusal }`, `HelperDown {}`; else `Stopping { what }` (`what`: `Disconnect` \| `ReconnectCancelled` \| `ConnectCancelled`), then `Disconnected { what }` or `HelperDown {}` |

- `ControlName`: `ProfileName`'s rule (1–64 chars, no control character), `#[serde(try_from = "String")]`; matched against the listed Profiles by `ProfileName::key()` (lowercase, exact).
- `ReasonText`: 1–256 chars, no control character (encode truncates on a char boundary; decode refuses).
- `CliRefusal` / `refusal` (closed): `NoDefaultProfile`, `NoSuchProfile`, `AlreadyConnecting`, `ConnectedToOther { name }`, `Busy` (connect: prompt, trust flow or sign-in open; disconnect: only a command in flight with no prompt, plan fix F1), `AgentStarting`, `Quitting`.
- `ControlError` (closed): `Malformed`, `FrameTooLarge`, `UnsupportedVersion`, `UnknownMessage`, `HelloRequired`, `UnexpectedMessage`, `PeerRejected`, `TooManyClients`, `ReadTimeout` (plan fix F5). Every one closes the connection.
- No field of any message has a secret type; the closed key set is in T-SC1.

### Flows

- **connect:** CLI → `Hello` → `Connect{target}`. Server → `UiMsg::Control(t, Connect(target))` → controller (main): resolve (`Default` → model's resolved Default Profile, none → `NoDefaultProfile`; `Name` → key match, none → `NoSuchProfile`) → `UiModel::on_cli_connect(p)`; refusal → `Refused`; ok → effects run exactly like the item's click (009's `connect_task`, 012 prompt, 013 trust, 020 SSO), reply `Started`, `ConnectWatch{t, p}` stored. After every handled `UiMsg`, each watch steps on `model.watch_input()`; a final reply is sent and the watch removed. `UiMsg::ControlGone(t)` removes it (nothing else changes).
- **disconnect:** Agent reached (`Hello` answered) → `UiModel::on_cli_disconnect` (table below); otherwise the closed _Agent socket outcomes_ table (plan fix F2) decides: Helper fallback only for `NotFound` and `ConnectionRefused`; Helper `Disconnected` → exit 0; `Refused{NotConnected}` → exit 0 `not connected`.
- **status:** Helper `Status {}` (exit 4 when `ClientError::NotRunning`), then Agent `List` for the name (any Agent failure → the id is printed).
- **list:** Agent `List`.

`on_cli_connect` (first matching row): Quit waits → `Quitting`; link `Starting` → `AgentStarting`; link `Down` → reply `HelperDown`; prompt open / trust busy / sign-in running → `Busy`; click pending → `AlreadyConnecting`; Tunnel `Connected{p}` → final `Connected{…, already: true}` (exit 0 `already connected`); `Connected{q≠p}` → `ConnectedToOther{q}`; `Connecting` / `AwaitingOtp` / `Disconnecting` (any) → `AlreadyConnecting`; Reconnect view `Waiting` / `Offline` / `Attempting` / `Suspended` / `Resuming` → `AlreadyConnecting`; else (Up with `Idle` / `Exited` / `Suspended`, view none or `GaveUp`) → `on_click(MenuId::Profile(p))`. An empty effect list there (item disabled for a reason not above) → `Busy` (default branch refuses).

`on_cli_disconnect`: superseded by the table in _Plan fix_ F1 (Reconnect, sign-in and prompt rows come before the `Busy` row).

`ConnectWatch{p}` (first matching row): link `Down` → `HelperDown`; `Connected{p}` → `Connected`; `Connected{q≠p}` → `Failed("connected to <q>")`; Quit waits → `Failed("the Agent is quitting")`; settled (no pending click, no prompt, no trust flow, no sign-in, Reconnect view none or `GaveUp`, Tunnel `Idle` / `Exited` / `Suspended`) → `Failed(<status line>)`, the plain `Disconnected` status → `Failed("cancelled")`; else `Pending`. `DisconnectWatch`: `Down` → `HelperDown`; no pending click, no prompt, no trust flow, no sign-in, Reconnect view none or `GaveUp`, and Tunnel `Idle` / `Exited` / `Suspended` → `Disconnected{what}`; else `Pending`.

### CLI exit codes and output

| outcome | exit | text (stderr for errors) | `--json` (stdout, one object) |
| --- | --- | --- | --- |
| ok | 0 | command output | `{"ok":true,…}` |
| clap error, `--timeout` outside 5..=600, bad name (`ControlName` refuses) | 2 | clap usage | none (clap text) |
| failed / refused / timed out / bad reply / Agent peer of another uid | 1 | `ocui: <message>` | `{"ok":false,"error":"<kind>","message":"…"}` |
| Agent not running (`connect`, `list`; only the `NotFound` and `ConnectionRefused` rows of the F2 table) | 3 | `ocui: the OpenConnect UI app is not running` | `error: "agent_not_running"` |
| Helper not running | 4 | `ocui: the Helper is not running` | `error: "helper_not_running"` |

`status --json`: `{"ok":true,"state":"Idle|Connecting|AwaitingOtp|Connected|Disconnecting|Exited|Suspended","profile_id":str|null,"profile":str|null,"ip":str|null,"uptime_secs":int|null,"reason":str|null}` (every key always present). `list --json`: `{"ok":true,"profiles":[{"id","name","host","default"}]}`. `connect --json`: `{"ok":true,"profile_id","profile","ip","already_connected":bool}`. `disconnect --json`: `{"ok":true,"result":"disconnected|not_connected|reconnect_cancelled|connect_cancelled","via":"agent|helper"}`. Error kinds (closed): `failed`, `timed_out`, `no_default_profile`, `no_such_profile`, `already_connecting`, `connected_to_other`, `busy`, `agent_starting`, `quitting`, `bad_reply`, `agent_peer_rejected`, `home_unusable`, `socket_path_too_long`, `agent_socket_invalid`, `agent_unreachable`, `agent_not_running`, `helper_not_running`.

### IPC messages added

Agent control socket only (above). Helper: none; `ocui` sends `Hello`, `Status {}`, `Disconnect {}` and nothing else (by construction: `HelperPort` has exactly `status` and `disconnect`; `XpcHelper` calls `helper_client::command` with those two requests only).

## Guards

| guard | mechanism | invariant | threat line | closed allow-list | default branch / unknown construct |
| --- | --- | --- | --- | --- | --- |
| G1-1 control socket peer uid | `tokio::net::UnixStream::peer_cred()` before the first read; `PeerPolicy::check` | a connection is served only when its peer euid equals the Agent's euid | protects: another local user driving the Agent; not: a same-uid process (Known limit 5) | `peer uid == agent uid` | any other uid, or `peer_cred` failing → `Error{PeerRejected}` written, nothing read, closed (T-S3, T-S4) |
| G1-2 control socket signature (team-id build) | `ControlSignature` from `BUILD_SIGNATURE_POLICY` (by construction: `DevBuild` has no verifier); `Enforced` → `ControlVerifier::verify(token)` on the blocking pool within 2 s; token re-read before each frame | in a team-id build a peer is served only when its code satisfies the `.cli` requirement for that team | protects: an unsigned or other-signed same-uid binary; not: a process that holds the socket after the check (030 Known limit 10, here Known limit 4) | `verify` → `Ok` | every `Err`, a timeout, a panic, a token read error or a changed token → `PeerRejected` (T-S5..T-S8; T-S7 uses a verifier type defined in the test) |
| G1-3 control frames | `FrameLen::from_header` (no buffer above 64 KiB; 0 → `Malformed`), `decode_request` (`deny_unknown_fields`, `ControlName` `try_from`), `ControlSession` | only the closed request set, in the order `Hello` → one command, is acted on | protects: hostile frames from an allowed peer; not: — | `KNOWN_CONTROL_REQUESTS` with valid fields, in session order | any other `type`, an extra field, a bad name, a second command, a frame before `Hello`, a second `Hello`, a zero-length frame, invalid JSON or non-UTF-8, EOF mid-frame → its `ControlError` (EOF: closed silently), closed, no `UiMsg` sent (T-S9..T-S16, T-S11b; T-S12 `type` defined in the test) |
| G1-4 socket file | `symlink_metadata` stale rule (closed list) before bind; dir through `ensure_private_dir` (refuses a symlinked dir); `chmod 0600` after bind; removal at quit only through `BoundSocket::remove_if_ours` (plan fix F3) | the Agent binds only a fresh socket in its own `0700` directory and removes only the socket it bound | protects: a planted symlink or file redirecting the bind; a live second Agent's socket | absent; a socket nobody accepts on (removed) | a symlink, file, dir, fifo, a live socket, an inspect error → not served, `control_socket_unavailable` logged with the kind, the Agent runs on (T-S17..T-S20) |
| G1-5 connection count and slot hold | `Semaphore(4)` `try_acquire` at accept; one read deadline (5 s, injectable) on every client frame (header and body) until the command is read; a 5 s write deadline per reply; after the command no client frame is read except to refuse it | at most 4 control connections are open, and a connection holds a slot without a command for at most 5 s per frame | protects: fd and slot exhaustion by a same-uid peer; not: one watch held by a real `Connect` (only one can be pending: the second gets `AlreadyConnecting`) | the first 4; frames that arrive within the deadline | the 5th → `Error{TooManyClients}`; a deadline passing → `Error{ReadTimeout}`; closed (T-S21, T-S23a..e) |
| G1-6 schema | serde output key set compared with a closed allow-list | no control message carries a password, cookie, code or pin | protects: a future field leaking a secret over the socket | keys in T-SC1 | any other key fails the test (T-SC1, T-SC2 with a test-defined message) |
| G2 CLI inputs | clap derive (closed subcommands, `value_parser!(u16).range(5..=600)`), `ControlName::try_from` | the CLI sends only a validated name or `Default`; the name is never a path or a command | protects: odd names and flags; not: — | `status`, `list`, `connect [NAME] [--timeout S]`, `disconnect`, global `--json`; debug-only `--test-agent-socket`, `--test-agent-uid`, `--test-mach-service` (compiled out of release builds) | any other token → clap exit 2 (T-P table incl. a test-made subcommand) |
| G2-b CLI reply validation | `decode_reply` + `ControlName` / `ReasonText` / `HelperLink` types; peer uid of the Agent socket | the CLI prints only validated Agent text (no control characters reach the terminal) | protects: terminal escape injection by a fake Agent | the closed `ControlReply` set | anything else → exit 1 `bad_reply` (T-A5, T-A6) |

## Test Table

Status: all `planned` (plan stop). File key: `ctl` = `crates/core/src/control/tests.rs`, `uim` = `crates/core/src/ui_model/cli_tests.rs`, `srv` = `crates/agent/tests/control_socket.rs`, `cf` = `crates/agent/tests/control_flow.rs` (Controller with fakes), `cli` = `crates/cli/src/*` unit tests, `clie` = `crates/cli/tests/cli_e2e.rs` (the `ocui` binary against a fake Agent socket), `clix` = `crates/cli/tests/helper_xpc_e2e.rs` (the `ocui` binary against the real Helper as a launchd test job, `--test-mach-service`, debug build), `sv` = `crates/agent/src/ui/settings_view.rs` tests.

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| AC1 parse | T-P1 `cli::args` parse table | each of `status`, `list`, `connect`, `connect work`, `connect "My VPN"`, `connect --timeout 5`, `--timeout 600`, `disconnect`, each with `--json` before and after the subcommand → the expected `Args` | planned |
| AC1 exit 2 | T-P2 `cli::args` refuse table | `--timeout 4`, `601`, `0`, `-1`, `abc`, `connect a b`, `frob`, `status --frob`, a name of 65 chars, a name with `\u{1b}` / `\n` / `\0`, no subcommand → `Err` with `exit_code() == 2`; `clie` T-P3 runs the binary with `frob` → exit 2, usage on stderr, stdout empty | planned |
| AC2 status | T-H1 `run` with fake Helper `Status{Connected}` + fake Agent list | exit 0; text `Connected · Work · 10.0.0.2 · up 1h 2m 3s` (uptime from the injected wall clock) | planned |
| AC2 only Helper | T-H2 fake Agent `NotRunning` | exit 0, id printed in place of the name | planned |
| AC2 `--json` | T-H3 one row per state (7 states) | parsed object has exactly the 8 documented keys with the documented values / `null` | planned |
| AC2 real Helper | T-E1 `clix` | `ocui status --json` against the launchd Helper → exit 0, `"state":"Idle"`; Helper job stopped → exit 4 | planned |
| AC3 connect ok | T-C1 `cf` | `Control(t, Connect(Name("work")))` → exactly one `Effect::Connect(work)` (connect_task fake records 1 call), reply `Started`; state `Connecting{work}` → no reply; `Connected{work, ip}` → `Connected{ip}`, watch removed | planned |
| AC3 exit 0 | T-C2 `clie` fake Agent `Started` then `Connected` | exit 0, `Connected to Work (10.0.0.2)` | planned |
| AC3 failure | T-C3 `cf` `Exited{work, AuthFailed}` after `Connecting`, prompt then cancelled | no reply while the prompt is open; reply `Failed{"Error: …"}` (the status line) after cancel; `clie` T-C4: `Failed` → exit 1, reason on stderr | planned |
| AC3 timeout | T-C5 `cli::run` with a fake `Clock` whose deadline fires | exit 1 `timed out`; the fake Agent saw the connection closed; T-C6 `cf`: `ControlGone(t)` → watch removed, `Effect` list empty, the connect click still pending | planned |
| AC4 default | T-C7 `cf` | `Connect(Default)` with Default = `work` listed → `Effect::Connect(work)`; Default unset → `Refused{NoDefaultProfile}` → `clie` exit 1 `no default Profile`; Default id not listed → same | planned |
| AC4 unknown | T-C9 `cf` + `clie` | `Name("nope")` → `Refused{NoSuchProfile}`; binary prints `no Profile named "nope"`, exit 1 | planned |
| AC5 no Agent | T-A1 `clie` (socket path absent, and a socket file nobody accepts) | `connect`, `list` → exit 3; `disconnect` falls back to the Helper fake (unit `run`) | planned |
| AC5 no Helper | T-A2 `run` table | `status` (`NotRunning`), `disconnect` (no Agent, Helper `NotRunning`), `connect` (Agent `HelperDown`), `list` (Agent `helper: Down`) → exit 4 | planned |
| AC6 modes | T-S1 `srv` | after bind: socket mode `0o600`, dir mode `0o700`, owner = euid | planned |
| AC6 uid | T-S3 `srv` policy allowing `euid + 1` | client reads `Error{PeerRejected}`; the server read 0 bytes (fake controller got no `UiMsg`) | planned |
| AC6 signature | T-S5 `srv` `Enforced(fake → Err(Unsigned))`, T-S6 `Err(Invalid)` | `PeerRejected`, no `UiMsg` | planned |
| AC7 schema | T-SC1 `ctl` | every variant of `ControlRequest` / `ControlReply` (built from an exhaustive `match`-checked list) serialized; the set of all object keys ⊆ {`type`,`version`,`profiles`,`id`,`name`,`host`,`default`,`helper`,`profile`,`Name`,`profile_id`,`ip`,`reason`,`refusal`,`error`}; T-SC2: a message type defined in the test with a `password` key fails the same check | planned |
| §8 two connects | T-R1 `srv`+`cf` | two real connections each send `Connect(work)`; the controller pump is held by a gate until both `UiMsg::Control` are queued, then released → exactly one `Effect::Connect`, the other reply `Refused{AlreadyConnecting}`; `clie` T-R2: two `ocui connect work` processes against the gated fake Agent → one exit 0, one exit 1 `already connecting` | planned |
| §8 spaces | T-C10 `cf` + T-P1 | `"my vpn"` vs Profile `My VPN` → match; `"My  VPN"` (two spaces), `"My VPN "` → `NoSuchProfile` | planned |
| §8 disconnect while reconnecting | T-D1 `uim` + `cf` | view `Waiting{work}`, Tunnel `Idle` → `CancelReconnect(work)`, reply `Disconnected` (result `reconnect_cancelled`); view `Attempting{work}`, Tunnel `Connecting{work}` → `CancelReconnect(work)` + `Disconnect(work, c)`; reply after `Idle` | planned |
| §8 KL1–3 | N/A — known limits, written in §8 | — | N/A — limits |
| §8b shape: other uid | T-S3 | above | planned |
| §8b shape: unsigned team-id peer | T-S5, T-S7 (verifier type defined in the test that panics), T-S8 (verifier that sleeps past 2 s) | `PeerRejected` each | planned |
| §8b shape: unknown message | T-S12 `{"type":"Frob"}` (defined in the test) after Hello | `Error{UnknownMessage}`, closed, no `UiMsg` | planned |
| §8b shape: extra fields | T-S13 `{"type":"List","x":1}`, `{"type":"Hello","version":1,"x":1}`, `{"type":"Connect","profile":"Default","y":1}` | `Error{Malformed}` | planned |
| §8b shape: 65 KiB frame | T-S14 header `65 537` | `Error{FrameTooLarge}`, no body read (the client's 1 extra byte is never consumed) | planned |
| §8b shape: 10 KiB name / control chars | T-S15 name `"a"×10240`, `"a\u{0}b"`, `"a\u{1b}[31m"`, `"a\nb"`, `"\u{7f}"` | `Error{Malformed}`, no `UiMsg` | planned |
| §8b shape: before Hello | T-S16 `List{}` first; `Hello{version:2}` | `HelloRequired`; `UnsupportedVersion` | planned |
| §8b shape: symlink | T-S17 `srv` socket path is a symlink to a socket elsewhere | not bound, `control_socket_unavailable` with kind `symlink`, target untouched | planned |
| §8b guard 2 | T-P2 | above | planned |
| §9b 000.01 codec, stale rule | T-S18 stale socket (bound, nobody accepting) → removed and rebound; T-S19 live socket → refused; T-S20 regular file → refused, untouched | planned |
| §9b 009/010 | T-C1 (009 `connect_task` called through the click), T-D1 (010 cancel), T-D2 `cf` the CLI disconnect runs the same `disconnect_task` and its cookie delete as the item's click (fake keeper records `Forget(work)`) | planned |
| §9b 030 identifiers | T-I1 `crates/core/src/ipc/peer.rs` existing `allowed_identifiers` test unchanged; T-I2 `ctl` `cli_requirement(team)` text exact | planned |
| §9b 017/028 bundle | T-B1 `crates/agent/tests/bundle_check.rs`: a bundle without `Contents/MacOS/ocui` fails `check-bundle.sh`; with it (universal, minos 13.0) passes; T-B2 `release_check.rs` T27/T28 rows unchanged and green | planned |
| §13 parse table | T-P1, T-P2, T-P3 | above | planned |
| §13 fake Helper / fake Agent, each exit code | T-H1..T-H3, T-A1, T-A2, T-C2, T-C4, T-C9, T-D3..T-D6 (exit 0/1/2/3/4 each at least once through the binary in `clie`) | above | planned |
| §13 injected time | T-C5 (timeout), T-C11 (`Connected` before the deadline → exit 0), T-C12 (`Failed` before → exit 1) | above | planned |
| §13 socket mode, uid, signature, each Guard 1 shape | T-S1..T-S21 | above | planned |
| §13 schema | T-SC1, T-SC2 | above | planned |
| §13 core + handler with fakes | `ctl`, `uim`, `cf` | above | planned |
| disconnect via Agent | T-D3 `cf` Tunnel `Connected{work}` → `Disconnect(work, c)`, `Stopping`, then `Idle` → `Disconnected`; T-D4 nothing active → `NotConnected` (exit 0); T-D5 prompt open → `Busy` | planned |
| disconnect via Helper | T-D6 `run` no Agent: Helper `Disconnected` → exit 0 `disconnected`; `Refused{NotConnected}` → exit 0 `not connected`; `NotRunning` → 4; other `ClientError` → 1 | planned |
| list | T-L1 `cf` reply lists every Profile sorted, `default` only on the resolved Default; T-L2 `clie` text `★ Work  vpn.example.com` / JSON keys; T-L3 `helper: Down` → exit 4 | planned |
| `on_cli_connect` table | T-U1 `uim` one row per table line (incl. the default branch: an item disabled by a reason the table doesn't list, made by a test-built model → `Busy`) | planned |
| watch tables | T-W1 `ctl` one row per `ConnectWatch` / `DisconnectWatch` line | planned |
| session order | T-SS1 `ctl` sans-IO: `Hello` → `List` → second `List` → `UnexpectedMessage` | planned |
| Settings row | T-V1 `install` table (plan fix F7): `/Applications/OpenConnect UI.app/Contents/MacOS/agent` → `ln -s "/Applications/OpenConnect UI.app/Contents/MacOS/ocui" ~/.local/bin/ocui`; `/Users/x/Apps/My-App_2 (old),v+1.app/…` → accepted; a path holding any of `"`, `$`, `` ` ``, `\`, `!`, `'`, `é`, tab, `\n`, `\u{1}`, `~`, `*` → `None`; `target/debug/agent`, a relative path → `None`; T-V2 `sv` kittest: row label `Command-line tool`, command text, `Copy` click → egui output's copied text equals the command; `None` → the note, no `Copy` button | planned |
| Invariant: Deny by default | T-S3, T-S5, T-S12 | above | planned |
| Invariant: Validate at the boundary | T-S13..T-S16, T-A5 (CLI refuses a reply with an extra field), T-A6 (a `name` with `\u{1b}` in `Profiles` → exit 1 `bad_reply`) | planned |
| Invariant: No personal data in logs | T-LG1 `srv` + `cf` with `capture_logs()`: the logged lines of a connect / refusal / peer rejection carry `ticket`, `profile_id`, `kind` only; the Profile name `MarkerName` and the host never appear | planned |
| Invariant: No secrets in code | `make security` row in the round log | planned |
| Invariant: Secure storage on device | T-SC1 (no secret crosses), T-LG1 | planned |
| Invariant: Helper command set | T-H5 `cli::helper`: the encoded frames `XpcHelper` sends are exactly `Hello{2}` + `{"type":"Status"}` and `Hello{2}` + `{"type":"Disconnect"}` (built by `helper_requests()`, a closed two-item list; `HelperPort` has no other method); no Helper command is added or changed, so the malformed / oversize / unknown-version / wrong-peer rows of the Helper are N/A — existing Helper tests unchanged | planned |
| Invariant: VPN credentials only in the Keychain | T-SC1; T-E1 `ocui` argv/env carry no secret (none exists in the CLI) | planned |
| Desktop: core without the OS | `ctl`, `uim`, `cli::run` tests run with fakes | planned |
| Desktop: UI states | T-V2 | planned |
| Desktop: UI thread | T-UT1 `cf`: the controller's `Control` handling returns without awaiting (it only queues effects and `try_send`s replies); a stalled fake reply channel (full) → the reply is dropped and logged `control_reply_dropped`, the handler returns | planned |
| Desktop: OS events | N/A — the task handles no sleep/wake or network event; a second Agent instance → T-S19 (live socket → second Agent serves no control socket) | planned |
| Desktop: Local IPC | T-S3, T-S12..T-S16 | planned |
| Desktop: Secrets | T-SC1 | planned |
| Positive: roles | N/A — one user; the only peer roles are same-uid (T-C1) and other-uid (T-S3) | N/A — single user |
| Positive: state transitions | T-U1, T-W1 | planned |
| Negative: boundaries | T-P1/T-P2 (5, 600, 4, 601), T-S15 (64 / 65 chars), T-S14 (65 536 ok / 65 537 refused), T-S21 (4th ok, 5th refused), T-RT1 `ReasonText` 256 / 257 | planned |
| Negative: concurrency | T-R1, T-R2 | planned |
| Negative: external failure | T-A3 Agent closes mid-connect → exit 1 `the app closed the connection`; T-A4 Agent replies nothing within the 5 s handshake (fake clock) → exit 1; T-H4 Helper `TimedOut` / `Closed` / `BadReply` → exit 1; `NotRunning` (also what `sudo ocui status` gets: Known limit 11) → exit 4 | planned |
| Negative: hostile shapes | §8b rows above | planned |
| Negative: claims | claims list in the round log | planned |
| Proptest | T-PT1 `ctl` encode → decode round trip of every request / reply with arbitrary valid names and reasons | planned |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| peer of another uid sends a valid `Hello` | refused before the read | T-S3 |
| same-uid unsigned binary, team-id build | refused | T-S5 |
| token changes between frames (team-id) | `PeerRejected` | T-S6b (fake token source returning a second value) |
| 2 `connect` overlapping | one click | T-R1, T-R2 |
| `connect` while a password prompt is open for another Profile | `Busy` | T-U1 |
| `connect` while the Reconnect policy waits | `AlreadyConnecting`; no `CancelReconnect` (the menu click on that item would cancel) | T-U1 |
| CLI disconnects mid-watch (Ctrl-C) | `ControlGone`; the connect goes on; no reply written to a closed socket panics | T-C6, T-S22 (client drops after `Started`) |
| Agent quits during a watch | client sees EOF → exit 1 | T-A3 |
| fake Agent sends `Profiles` with an escape in a name | exit 1 `bad_reply`, nothing printed | T-A6 |
| fake Agent of another uid on the socket path | exit 1 `agent_peer_rejected` | T-A7 `clie` with `--test-agent-uid` (debug-only expected uid override) |
| 5 idle connections | 5th refused; idle ones closed after the 5 s `Hello` deadline | T-S21, T-S23 |
| `Hello` never sent (slowloris) | closed at 5 s | T-S23 |
| `connect` with a 10 KiB name | `Malformed` | T-S15 |
| socket path planted as a symlink before start | not bound | T-S17 |
| `ocui status` while Exited, Agent running | the Agent's menu keeps `Error: <reason>` after the published `Idle` | S1 / T-SB1 |
| `ocui status` during a reconnect `Waiting` | the policy stays `Waiting` | S2 / T-SB2 |
| `$HOME` unset or relative for `ocui` | exit 1 `home_unusable`; `disconnect` does not fall back (F2 table) | T-A8 |
| socket path > 103 bytes | the Agent logs `control_socket_unavailable` kind `path_too_long`; `ocui` exit 1 `socket_path_too_long`, no Helper fallback | T-S24, T-A9, Known limit 3 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| S1 Helper `Status` read-once (`Exited` → `Idle`, published) seen by the Agent's model | a CLI `status` publishes `Idle` after `Exited` to the Agent | yes: `on_state(Idle)` keeps `last_error`; status line stays `Error: <reason>` | T-SB1 `uim` |
| S2 the same `Idle` seen by the Reconnect policy driver | `Waiting` + `Idle` | yes: no transition (core table) | T-SB2 `crates/core/src/reconnect/tests.rs` row added |
| S3 the same `Idle` seen by the history tracker | session end | yes, decided (plan fix F6): the tracker's closed table has no `Idle` row for `None` or `AwaitDecision` ("every pair not listed changes nothing"); `Exited` already moved it to one of them | T-SB3 `crates/core/src/history/tracker_tests.rs` |
| S4 next Agent start after a CLI `status` consumed `Exited` | no resume | no | Known limit 7 |
| S5 menu Profile click | same `on_click` path | yes, shared | T-C1 |
| S6 hotkey (024) / launch connect (022) / trusted disconnect (023) | other non-menu callers of `on_click` / `on_trusted_disconnect` | unchanged; their tests run in the build's related set | existing `hotkey_tests`, `default_tests`, `trusted_tests` |
| S7 task 037 (single-instance Agent, open) | a second Agent instance | the second Agent sees a live socket and serves none | T-S19; noted for 037 |
| S8 task 030.02 (removes the Helper socket) | Helper transport | `ocui` uses XPC only | T-E1 |
| S9 `release-adhoc` / `sign.sh` | `ocui` signing identifier | already mapped (`Contents/MacOS/ocui` → `.cli`) | T-B2 |
| S10 `tests/build_config.rs` G7 pin of `link.rs` | link.rs changes | pinned copy updated; G7 (only `Transport::Xpc` outside `test-connector`) still asserted | T-G7 (existing test, updated) |

## Outbound order

N/A — no outbound network call or job; the only external writes are the Helper `Disconnect` (one request, nothing re-parsed from storage) and the Agent's existing connect path.

## Known limits

1. Connects need the Agent and a GUI session for any prompt (task doc §8 KL1).
2. `ocui disconnect` without the Agent can't delete the stored Session cookie (task doc §8 KL2).
3. Spec deviation: connects go through the Agent (task doc §8 KL3). Also: a socket path longer than 103 bytes (`$HOME` longer than about 30 characters) is not served; `ocui` then exits 1 `socket_path_too_long` and `disconnect` does not fall back to the Helper.
4. Team-id builds only (none under A2): the control socket's signature check names the socket's last user, as task 030's Unix-socket check did (030 Known limit 10): a process that holds the socket after the check passes. The control socket carries no secret.
5. Every shipped build is ad-hoc signed (A2): any process of the same user can drive the Agent through the control socket (list, connect, disconnect; no secret), as it can run `ocui`.
6. `--timeout` ends `ocui` only; the Agent's connect goes on.
7. `ocui status` uses the Helper's read-once `Status`: an `Exited` state is reported once; without the Agent running, the next Agent start then sees `Idle` and does not resume the Reconnect policy.
8. The Helper cannot tell `ocui` from the Agent (same uid; in a team-id build both identifiers pass libxpc's requirement): that `ocui` sends only `Status` and `Disconnect` is a property of the CLI's code (`HelperPort`), not a Helper check.
9. `ocui disconnect` during the window a menu or CLI Connect / Disconnect command is in flight with no prompt open (at most the 30 s `COMMAND_DEADLINE`) exits 1 `busy`; a retry after it succeeds (plan fix F1).
10. An Agent that runs but bound no control socket and left no file at the path (a bind error other than the refused shapes) looks "not running" to `ocui`: `connect` / `list` exit 3 and `disconnect` goes to the Helper, with no cookie delete and no user mark, so the running Agent's Reconnect policy may treat the stop as a drop (plan fix F2).
11. `sudo ocui status` (euid 0): the Helper drops the message of a uid other than the allowed one and cancels the XPC connection, which `ocui` reports as exit 4 `the Helper is not running` (T-H4 row; accepted note).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `docs/03-backlog/tasks/p03-hardening-release/036-command-line-companion-ocui.md` §2 bullet 1 | `signed with identifier \`dev.ofsazib.openconnect-ui.cli\` (030's allowed list).` | `signed with identifier \`dev.ofsazib.openconnect-ui.cli\` (030's allowed list; ad-hoc under A2). It reaches the Helper over the XPC Mach service through the Agent library's \`HelperEndpoint\` (A1, ADR 0014).` |
| same, §2 control socket bullet | `in release builds the peer must also pass 030's signature check (identifier \`…cli\`).` | `in a team-id build the peer must also pass a code-signature check (identifier \`…cli\`, that team); every A2 build has an empty team id and checks the uid only.` |
| same, AC6 | `in a team-id build an unsigned or wrongly signed peer is refused` | unchanged (holds as written; tested with a fake verifier) |
| same, §8 Known limits | 3 items | + items 4–8 of this plan's _Known limits_ (and the path-length sentence of item 3) |
| same, §9b | `030's identifier list already includes \`…cli\`.` | `030's identifier list already includes \`…cli\`; 030.01's \`HelperEndpoint\` (XPC) is the CLI's Helper transport.` |
| `docs/01-technical-specs/07-coding-standards/app.md` _Layout_ | see _Plan fix_ F8 | exact text in F8 |
| same, _Privileged helper and IPC_ | see _Plan fix_ F8 | exact text in F8 |
| `docs/01-technical-specs/01-architecture/architecture.md:31-40` | `crates/agent → core …` list without cli | add `crates/cli → agent, core (the ocui CLI; ADR 0014)` and the sentence `- \`cli\` uses the \`agent\` library only for its Helper transport (\`runtime::link\`, \`helper_client\`); \`agent\` never depends on \`cli\`.` |
| `docs/01-technical-specs/01-architecture/architecture.md` _Data_ | (none) | `agent.sock` in the same directory: the Agent's control socket (task 036), mode 0600, removed at quit, replaced at start by the stale rule |
| `docs/01-technical-specs/01-architecture/decisions/0014-cli-reuses-the-agent-library-for-xpc.md` | see _Plan fix_ F8 | exact text in F8 |
| `README.md` (new section after _Build and run_) | see _Plan fix_ F8 | exact text in F8 |
| `packaging/bundle.sh:7-8` header | `Contents/MacOS/agent … Contents/MacOS/helper` | + `Contents/MacOS/ocui  the CLI, universal, signed \`--identifier <bundle id>.cli\`` |
| `packaging/check-bundle.sh:10-15` header | agent and helper required | agent, helper and ocui required |
| `crates/agent/src/runtime/link.rs` module doc | `[\`HelperEndpoint::from_cli\`] builds it on …` | + `[\`HelperEndpoint::production\`] / debug-only [\`HelperEndpoint::test_service\`] are the same two endpoints for the \`ocui\` CLI` |
| `crates/core/src/ipc/peer.rs:37` | `The signing identifiers a peer may carry (closed list): the Agent app and the \`ocui\` CLI.` | unchanged (still true) |
| `docs/00-requirements/03-requirements/requirements.md:166` | — | none (row status is the orchestrator's) |

## Step-by-Step Instructions

1. `crates/core/src/control/{mod.rs,session.rs,watch.rs,install.rs,tests.rs}`; `pub mod control;` in `crates/core/src/lib.rs`; `cli_requirement(team)` in `ipc/peer.rs`. Tests T-SC1, T-SC2, T-SS1, T-W1, T-V1, T-RT1, T-PT1, T-I2 first (red), then code.
2. `crates/core/src/ui_model/mod.rs`: `CliRefusal`, `DisconnectPlan`, `on_cli_connect`, `on_cli_disconnect`, `watch_input`; tests `ui_model/cli_tests.rs` (T-U1, T-D1, T-SB1); `reconnect/tests.rs` T-SB2; `history/tracker_tests.rs` T-SB3.
3. `crates/agent/src/runtime/link.rs`: `production()`, `test_service()`; `from_cli` uses them; update the pin in `crates/agent/tests/build_config.rs`.
4. `crates/agent/src/runtime/control/{mod.rs,server.rs,peer.rs}`, `platform/codesign.rs` (safe; `nix` gains the `socket` feature for the agent), `UiMsg::Control`, `UiMsg::ControlGone`, a `ControlReplies` sender in the controller deps; start the server from `ui::tray::run` on the runtime with `profiles::data_dir()`; remove the socket file through `BoundSocket::remove_if_ours` on both quit paths (`Effect::Exit`, `Controller::shutdown`; plan fix F3). Tests `crates/agent/tests/control_socket.rs` (T-S*, T-R1, T-LG1, T-S22..T-S24).
5. `crates/agent/src/ui/controller.rs`: control handling and watches; `crates/agent/tests/control_flow.rs` (T-C1, T-C3, T-C6, T-C7, T-C9, T-C10, T-D1..T-D5, T-L1, T-UT1).
6. Settings: `settings_model/general.rs` `cli_command: Option<String>` (from `install::ln_command(current_exe)` in `main.rs`), `settings_view.rs` row + `Copy` (`ctx.copy_text`); T-V2.
7. `crates/cli/` (`Cargo.toml` with `agent`, `ocui-core`, `clap`, `tokio`, `serde_json`, `anyhow`, `thiserror`; `[package.metadata.app] test-uses-bins = ["helper", "ocui-test-support"]`; workspace member): `args.rs`, `run.rs`, `helper.rs`, `agent.rs`, `output.rs`, `main.rs`; unit tests T-P1, T-P2, T-H1..T-H4, T-A2, T-C5, T-C11, T-C12, T-D6; `tests/cli_e2e.rs` (T-P3, T-A1, T-A3..T-A8, T-C2, T-C4, T-C9, T-L2, T-L3, T-R2); `tests/helper_xpc_e2e.rs` (T-E1).
8. `packaging/bundle.sh` (`for bin in agent helper ocui`; sign `ocui` with `--identifier "$BUNDLE_ID.cli"` before the app), `packaging/check-bundle.sh` (ocui required); `crates/agent/tests/bundle_check.rs` T-B1 and the fixtures in `tests/support/packaging.rs`.
9. Docs: the _Doc fixes_ rows, ADR 0014, README section.
10. Quick-run set: lint + format check + type check on touched files, the tests above by path, the probes, `make security`; `node scripts/claims-scan.mjs`; round log.

## Plan fix

Review: `036-log-rev-r1-plan.md` (FAIL; normal findings 1–7, wording finding 8). Rulings Q1–Q6 accepted. The orchestrator applied F8's three task-doc replacements (`c741c47`). The edits above (protocol, flows, exit table, Guards, T-V1, probes, Siblings S3, Known limits 3 and 9–11, step 4) are part of this fix.

| finding | what changed |
| --- | --- |
| 1 `disconnect` refused `Busy` with a prompt open | `on_cli_disconnect` reordered (table F1): the Reconnect, sign-in, prompt / OTP / trust rows come before `Busy`, and they close what is open; `Busy` is left only for a command in flight with no prompt (Known limit 9). New effect `Effect::CloseUserPrompts(p)`. T-D1a..T-D1h. |
| 2 Agent reachability not a closed list | Table F2 (`Agent socket outcome → connect / list exit, disconnect route, status`), default branch exit 1 with no fallback; Helper fallback only for `NotFound` and `ConnectionRefused`; Known limit 10. T-A1, T-A8..T-A12. |
| 3 socket removal at quit | `BoundSocket { path, dev, ino }` made only by a successful bind; `remove_if_ours()` removes the path only when its `lstat` `(dev, ino)` still equals the bound pair and it is a socket; called from both quit paths (closed list: `Effect::Exit`, `Controller::shutdown`), at most once. T-S25..T-S28. |
| 4 missing / undefined test rows | Already-connected becomes a final `Connected{…, already: true}` reply and `already_connected` in `connect --json`; T-C8 added; Q5's reference fixed to T-D4; rows T-S2, T-S4, T-S6b, T-S9, T-S10, T-S11, T-S11b, T-S22, T-S23a..e, T-S24 defined below. |
| 5 deadline only on `Hello` | G1-5: one injectable 5 s read deadline on every client frame (header and body) until the command is read, `ControlError::ReadTimeout`; 5 s write deadline per reply. T-S23a..e. |
| 6 S3 undecided | Decided from the tracker's closed table: `Idle` after `Exited` changes nothing (no row for `None` / `AwaitDecision` + `Idle`). T-SB3. |
| 7 `ln_command` fail-open escape list | Closed allow-list of path characters: ASCII letters, digits, space, `/ . _ - + , ( )`; any other character → `None` (the row shows the note); no escaping. T-V1 updated. |
| 8 wording | rows in F8 below, copied from the review; exact text for the README section, the app.md IPC bullet and ADR 0014. |
| note: `sudo ocui status` | Known limit 11 and the T-H4 row. |

### F1 — `on_cli_disconnect` (first matching row; `p` = the Profile the row names)

| # | condition | effects | reply now | watch |
| --- | --- | --- | --- | --- |
| 1 | a Quit waits | — | `Refused{Quitting}` | — |
| 2 | link `Starting` / `Down` | — | `Refused{AgentStarting}` / `HelperDown` | — |
| 3 | Reconnect view `Waiting` / `Offline` / `Attempting` / `Suspended` / `Resuming` of `p` (any prompt, dialog, sign-in or trust flow open) | `CancelReconnect(p)` (the menu's `Cancel reconnect`, enabled while a prompt is open); `CloseUserPrompts(p)` when the password prompt, the OTP dialog or the trust flow is open; `CancelSignIn(c)` when a sign-in runs; a Disconnect click of `a` when a Tunnel is active (`Connecting` / `AwaitingOtp` / `Connected` / `Disconnecting` of `a`) | `Stopping{ReconnectCancelled}` | `DisconnectWatch` |
| 4 | a sign-in runs (`signing_in = (p, c)`) | `CancelSignIn(c)` | `Stopping{ConnectCancelled}` | yes |
| 5 | the password prompt, the OTP dialog or the trust flow is open for `p` | `CloseUserPrompts(p)` (closes the prompt and its typed password the way `AskQuit` does, the OTP dialog by `otp.on_quit`, the trust flow by `TrustInput::UserDisconnect(p)`); a Disconnect click when a Tunnel is active | `Stopping{ConnectCancelled}` (no Tunnel) / `Stopping{Disconnect}` | yes |
| 6 | a click is pending (a Connect or Disconnect command in flight, none of the above) | — | `Refused{Busy}` (Known limit 9) | — |
| 7 | a Tunnel is active | Disconnect click (009/010 user Disconnect, cookie deleted) | `Stopping{Disconnect}` | yes |
| 8 | otherwise | — | `NotConnected` | — |

Rows 3–5 and 7 start the Disconnect click through a new `UiModel::start_cli_disconnect(a)` that skips `frozen_by`'s `PromptOpen` / `TrustBusy` reasons only (the effects close both in the same step); any other `frozen_by` reason reaching it → `Refused{Busy}` (default branch).

### F2 — Agent socket outcomes (`ocui`, closed; first match)

| # | outcome | `connect` / `list` | `disconnect` | `status` name lookup |
| --- | --- | --- | --- | --- |
| 1 | `$HOME` unset, empty or relative | exit 1 `home_unusable` | exit 1, no Helper call | id printed |
| 2 | socket path longer than 103 bytes | exit 1 `socket_path_too_long` | exit 1, no Helper call | id |
| 3 | `lstat` → `NotFound` | exit 3 `agent_not_running` | Helper `Disconnect` | id |
| 4 | `lstat` → not a socket (symlink, file, dir, fifo), or `lstat` fails another way | exit 1 `agent_socket_invalid` | exit 1, no Helper call | id |
| 5 | `connect` → `ConnectionRefused` (a stale socket: the Agent crashed) | exit 3 | Helper `Disconnect` | id |
| 6 | `connect` → any other error (`PermissionDenied`, …) | exit 1 `agent_unreachable` | exit 1, no Helper call | id |
| 7 | connected, peer uid ≠ `ocui`'s euid | exit 1 `agent_peer_rejected` | exit 1, no Helper call | id |
| 8 | any `Error{…}` reply, EOF or the 5 s deadline before the `Hello` reply | exit 1 `agent_unreachable` | exit 1, no Helper call | id |
| 9 | `Hello{1}` answered | the command | through the Agent | name |
| — | anything else (default) | exit 1 `agent_unreachable` | exit 1, no Helper call | id |

### F3 — socket file lifecycle

| shape | result | test |
| --- | --- | --- |
| this Agent bound it, quits via `Effect::Exit` | removed | T-S25 |
| this Agent bound it, quits via `Controller::shutdown` only | removed (once) | T-S26 |
| a second Agent (refused at bind, T-S19) quits | not touched: the first Agent's socket still accepts a `Hello` | T-S27 |
| path replaced by another file or socket after the bind | left alone (`(dev, ino)` differs) | T-S28 |
| Agent `SIGKILL`ed | left; stale rule at the next start | T-S18 |

### New and changed Test Table rows

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| F1 row 3, `Waiting{p}`, Tunnel `Idle` | T-D1a `uim` + `cf` | `[CancelReconnect(p)]`, reply `Stopping{ReconnectCancelled}` then `Disconnected` | planned |
| F1 row 3, `Attempting{p}`, `Connecting{p}` | T-D1b | `CancelReconnect(p)` + `Disconnect(p, c)`; `Disconnected` after `Idle` | planned |
| F1 row 3, `Attempting{p}`, password prompt open | T-D1c | `CancelReconnect(p)` + `CloseUserPrompts(p)`; the controller's prompt closed (no window wish `Open`), `Disconnected` | planned |
| F1 row 3, `Attempting{p}`, `AwaitingOtp{p}`, OTP dialog open | T-D1d | `CancelReconnect(p)` + `CloseUserPrompts(p)` + `Disconnect(p, c)` | planned |
| F1 row 3, `Attempting{p}`, SSO sign-in running | T-D1e | `CancelReconnect(p)` + `CancelSignIn(c)`; the sign-in's cancel channel fired | planned |
| F1 row 3, `Attempting{p}`, trust flow open | T-D1f | `CancelReconnect(p)` + `CloseUserPrompts(p)`; trust flow closed | planned |
| F1 rows 4, 5 (first connect at a prompt, no Reconnect) | T-D1g sign-in → `CancelSignIn`; T-D1h password prompt → `CloseUserPrompts`, `Stopping{ConnectCancelled}`, `Disconnected` | planned |
| F1 row 6 | T-D5 (changed) command in flight, no prompt → `Refused{Busy}`, exit 1 `busy` | planned |
| F1 default | T-D1i a model frozen by a reason made in the test reaching `start_cli_disconnect` → `Busy` | planned |
| F2 rows 1–9, default | T-A1 (rows 3, 5 → exit 3; disconnect falls back), T-A8 (row 1), T-A9 (row 2), T-A10 (row 4: symlink, regular file, dir), T-A11 (row 6: socket mode 0000 → `PermissionDenied`), T-A7 (row 7), T-A12 (row 8: fake Agent replies `Error{TooManyClients}`, EOF, silence past the injected deadline); each: exit code, and for `disconnect` whether the fake Helper got a call (only rows 3, 5) | planned |
| F3 | T-S25..T-S28 as in the F3 table | planned |
| Q5 already connected | T-C8 `uim` + `cf` + `clie`: `Connected{work}` → `Connect(work)` gives no effect, reply `Connected{…, already: true}`; binary exit 0, text `Already connected to Work (10.0.0.2)`, JSON `"already_connected":true` | planned |
| G1-1 bind dir | T-S2 `srv` data dir is a symlink to a 0700 dir → not served (`ensure_private_dir` refuses), nothing created at the target | planned |
| G1-1 `peer_cred` error | T-S4 `srv` injected `PeerCred` source returning an error → `Error{PeerRejected}`, 0 bytes read | planned |
| G1-2 token change | T-S6b `srv` `Enforced` with a fake token source returning token A at accept and B before the first frame → `PeerRejected`, no `UiMsg` | planned |
| G1-3 zero-length | T-S9 header `0` → `Error{Malformed}` | planned |
| G1-3 EOF mid-body | T-S10 header `100`, 10 bytes, EOF → connection closed, no reply, no `UiMsg`, server task ended (no leak: semaphore permit back) | planned |
| G1-3 bad body | T-S11 `{not json`, bytes `0xff 0xfe` → `Error{Malformed}` | planned |
| G1-3 order over the socket | T-S11b `Hello`, `Hello` → `UnexpectedMessage`; `Hello`, `List`, `List` → `Profiles` then `UnexpectedMessage` | planned |
| client drops after `Started` | T-S22 the client closes after `Started`; the controller gets `ControlGone(t)`; the later final reply is dropped with `control_reply_dropped` logged, no panic | planned |
| G1-5 deadlines (injected 200 ms) | T-S23a nothing sent; T-S23b `Hello` then silence; T-S23c `Hello` + header, no body; T-S23d 2 bytes of a header; T-S23e half a body → each `Error{ReadTimeout}` (or close for a half header) at the deadline and the permit returns; then 4 × (`Hello`, silence) followed after the deadline by a real `List` → `Profiles` | planned |
| path too long (Agent) | T-S24 `srv` data dir making the path 104 bytes → not bound, `control_socket_unavailable` kind `path_too_long`; 103 bytes → bound | planned |
| S3 | T-SB3 tracker in `AwaitDecision` (after `Exited{was_connected: true}`), in `None` (after `Exited{was_connected: false}`), each fed `Idle` once and twice → state unchanged, no `Write` | planned |
| F7 | T-V1 (changed, above) | planned |
| note: sudo | T-H4 (changed): `NotRunning` → exit 4 | planned |

### F8 — Doc fixes added (old → new, copied from the review)

| file:line | old | new |
| --- | --- | --- |
| `docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md:22` | `No HTTP API. The only internal contract is the Agent ⇄ Helper IPC in \`core::ipc\`:` | `No HTTP API. The internal contracts are the Agent ⇄ Helper IPC in \`core::ipc\` and the ocui ⇄ Agent control socket in \`core::control\` (task 036, same framing, its own versioned message set). The Agent ⇄ Helper IPC:` |
| same file `:17` | `holding three crates (see \`architecture.md\`):` | `holding four shipped crates (see \`architecture.md\`):` |
| same file `:18` | `` `core` (OS-neutral), `agent` (menu-bar app, user), `helper` (LaunchDaemon, root). `` | `` `core` (OS-neutral), `agent` (menu-bar app, user), `helper` (LaunchDaemon, root), `cli` (the `ocui` command-line companion, user; task 036). `` |
| `docs/01-technical-specs/07-coding-standards/app.md:147` | `(both binaries)` | `(the Agent, the Helper and \`ocui\`)` |
| `app.md:166` | `for \`Contents/MacOS/agent\`, \`Contents/MacOS/helper\` and every other regular file` | `for \`Contents/MacOS/agent\`, \`Contents/MacOS/helper\`, \`Contents/MacOS/ocui\` (each required) and every other regular file` |
| `app.md:32-33` (`crates/agent/` layout line) | `runtime/ (tokio tasks, Helper client over link.rs's HelperEndpoint),` | `runtime/ (tokio tasks, Helper client over link.rs's HelperEndpoint, control/: the Agent control socket server, task 036),`; and in its `platform/` mention add `codesign.rs (control-socket peer audit token and SecCode check, task 036)` |
| `app.md` _Layout_ (after the `crates/helper/` line) | — | `  crates/cli/                 the ocui command-line companion (package cli, task 036): args.rs (clap), run.rs, helper.rs (Status and Disconnect over the agent library's HelperEndpoint), agent.rs (the Agent control-socket client), output.rs` |
| `docs/01-technical-specs/01-architecture/architecture.md:5` | `crates/helper (root LaunchDaemon that owns the Tunnel).` | `crates/helper (root LaunchDaemon that owns the Tunnel), crates/cli (the ocui command-line companion: Helper status/disconnect, connects through the Agent's control socket).` |
| task doc §2 Settings bullet | — | applied by the orchestrator (`c741c47`) |
| task doc §2 exit codes | — | applied (`c741c47`) |
| task doc §8 KL3 | — | applied (`c741c47`) |
| task doc §8 Known limits (still open) | items 1–3 | + this plan's _Known limits_ items 4–11 and the path-length sentence of item 3, verbatim |
| `app.md` _Privileged helper and IPC_ (new bullet after the wire-format bullet) | — | exact text below (IPC bullet) |
| `docs/01-technical-specs/01-architecture/decisions/0014-cli-reuses-the-agent-library-for-xpc.md` | — | exact text below (ADR 0014) |
| `README.md` (new section after _Build and run_) | — | exact text below (README) |

**app.md IPC bullet (exact):**

```text
- The Agent control socket (task 036): `~/Library/Application Support/<bundle id>/agent.sock`, mode 0600 in the Agent's 0700 data directory, bound by the Agent at start after the stale-socket rule (absent → bind; a socket nobody accepts on → removed and rebound; a live socket, a symlink, a file, a directory or an inspect error → not served, `control_socket_unavailable` logged, the Agent runs on) and removed at quit only when its `(dev, ino)` is still the bound one. Frames as the Helper IPC (4-byte big-endian length, 1..=64 KiB, JSON tagged by `type`, `deny_unknown_fields`); messages in `ocui_core::control` (closed list: `Hello`, `List {}`, `Connect { profile }`, `Disconnect {}`), `Hello` first, then one command. Each connection: peer euid equal to the Agent's before any read (`PeerRejected`), in a team-id build the peer's code signature (`identifier "<bundle id>.cli"`, that team; 2 s), at most 4 connections (`TooManyClients`), a 5 s deadline on every client frame until the command is read (`ReadTimeout`). No message carries a password, cookie, code or pin.
```

**ADR 0014 (exact):**

```text
# 14. The ocui CLI reuses the Agent library for its Helper link

- Status: accepted
- Date: 2026-11-30

The ocui CLI (crates/cli) depends on the agent library and reaches the Helper through runtime::link::HelperEndpoint, so libxpc's unsafe stays in one module per shipped binary. Rejected: a second platform/xpc.rs in crates/cli; ocui as a second [[bin]] of the agent package. Revisit trigger: the agent library's dependencies make ocui's build or binary size a problem.
```

**README section (exact):**

```text
## Command-line tool (ocui)

The app bundle carries `ocui` at `Contents/MacOS/ocui`. Settings → General → Command-line tool shows the
install command with a Copy button; for an app in /Applications it is:

    mkdir -p ~/.local/bin
    ln -s "/Applications/OpenConnect UI.app/Contents/MacOS/ocui" ~/.local/bin/ocui

Commands (each takes `--json`):

- `ocui status` — the Tunnel state from the Helper (works without the app), the Profile name when the app runs, the IP and the uptime.
- `ocui list` — the app's Profiles (name, server host, ★ for the Default Profile).
- `ocui connect [<name>] [--timeout <5..600 s, default 60>]` — a connect through the app, of the named Profile (exact name, case ignored) or the Default Profile; password, code, SSO and server-key prompts appear in the app as usual. On a timeout `ocui` exits and the app's connect goes on.
- `ocui disconnect` — the menu's Disconnect through the app (cancels a reconnect, deletes the Session cookie); without the app, the Helper's Disconnect.

Exit codes: 0 ok (also `connect` when that Profile is already connected, `disconnect` with nothing to stop); 1 failed, with the reason; 2 usage; 3 the app is not running (`connect`, `list`); 4 the Helper is not running.

`--json` prints one object on stdout. Success: `{"ok":true,…}` — `status`: `state`, `profile_id`, `profile`, `ip`, `uptime_secs`, `reason` (each key always present, `null` when unknown); `list`: `profiles` (`id`, `name`, `host`, `default`); `connect`: `profile_id`, `profile`, `ip`, `already_connected`; `disconnect`: `result` (`disconnected`, `not_connected`, `reconnect_cancelled`, `connect_cancelled`), `via` (`agent`, `helper`). Failure: `{"ok":false,"error":"<kind>","message":"…"}`.

`ocui status` reads the Helper's state; an ended connection's reason is reported once, so with the app closed its next start sees no drop to reconnect.
```

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1-1..G1-6, G2, G2-b, now G1-5 with the per-frame deadline (`ReadTimeout`) and G1-4 with `remove_if_ours`; each has invariant, threat line, allow-list, default branch and exact refusal; unknown-construct tests T-S7, T-S12, T-SC2, T-U1, T-D1i, T-P2 use constructs defined in the test |
| 2 Kinds | pass | closed lists: requests (4), `ControlError` (9), `CliRefusal` (7), `Stopping`/`Disconnected` `what` (3), error kinds (17), F1 table (8 rows + default), F2 table (9 rows + default), F3 table (5), `ln_command` allow-list (F7); `grep -n "enum TrustedSkip\|pub enum ReconnectView" -A12 crates/core/src/ui_model/mod.rs crates/core/src/reconnect/mod.rs` → `LinkDown`, `QuitWaiting`, `ClickPending`, `PromptOpen`, `TrustBusy` and the views `Waiting`, `Attempting`, `Offline`, `Suspended`, `Resuming`, `GaveUp` all placed in F1 / `on_cli_connect` |
| 3 Locks | N/A — single-threaded controller; one `Semaphore(4)`; the socket file is the only shared resource and F3 covers its lifecycle |
| 4 Tests | pass | review finding 4's IDs all defined (T-C8, T-S2, T-S4, T-S6b, T-S9..T-S11b, T-S22, T-S23a..e, T-S24); F1 sub-states T-D1a..i; F2 rows T-A1, T-A7..T-A12; F3 T-S25..T-S28; `grep -o "T-[A-Z]*[0-9]*[a-z]*" 036-log-plan.md \| sort -u` checked against the Test Table rows |
| 5 Known limits | pass | 11 items; 9 (busy window), 10 (Agent without a socket file), 11 (sudo) added; each in the task-doc §8 Doc fixes row |
| 6 Siblings | pass | S3 decided (tracker table rows read: `crates/core/src/history/tracker.rs:28-45`); quit paths `grep -n "Effect::Exit\|pub fn shutdown" crates/agent/src/ui/controller.rs` → both in F3; second-Agent sibling S7 → T-S27 |
| 7 Doc fixes | pass | F8 rows copied from the review; exact text for the README, app.md IPC bullet and ADR 0014; `grep -n "three crates\|only internal contract" docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md` → :17, :22 (rows) |
| 8 Outbound order | N/A — no outbound call or job |
| 9 Stale text | pass | Q5's T-D3 → T-D4; T-C8 now exists; "covered if" removed from S3; superseded `on_cli_disconnect` sentence points to F1 |
