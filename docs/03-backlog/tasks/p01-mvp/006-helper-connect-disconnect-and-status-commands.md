---
task: 006
title: [Desktop] Helper Connect, Disconnect and Status commands
type: Story
priority: P1
status: Changes Requested
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [003, 005]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F4, §Architecture (secrets path), §Non-functional (Security, Reliability); tech §3 Contract, §6; app.md _Privileged helper and IPC_
adr_refs: [0001]
fr_refs: [FR-CONN-001, NFR-SEC-001, NFR-SEC-003, NFR-REL-001]
security_sensitive: true # privileged Helper IPC: new commands carrying a secret; the root process starts openconnect
data_loss: false
estimate: 5
created: 2026-11-25
---

# 006 — [Desktop] Helper Connect, Disconnect and Status commands

## 1. Objective

Let the Agent start and stop a Tunnel through the root Helper: the Helper takes a validated
Profile and the password, runs the pinned openconnect with the password on stdin, tears it down
cleanly so routes and DNS are restored, and keeps the Tunnel running when the Agent goes away.

## 2. Scope

- IPC protocol version 2 (`ocui-core::ipc`): Hello with version 1 is refused
  (`UnsupportedVersion`). New commands, all struct variants with `deny_unknown_fields`:
  - `Connect { profile: ProfileWire, secret: Secret }` — `ProfileWire` is the Profile's fields
    (id, name, server URL, protocol, username, auth group, options) decoded through the same
    validated `ocui-core` types as 001; `Secret::Password(SecretString)` (008 adds `Cookie`).
  - `Disconnect {}` and `Status {}`.
  - Replies: `Connecting { profile_id }`, `Disconnected { how: Clean | Terminated | Killed }`,
    `Status { state }` with `state` = `Idle` | `Starting { profile_id }` | `Running { profile_id, since }` |
    `Exited { profile_id, code_or_signal }`; errors `AlreadyConnected`, `NotConnected`,
    `OpenconnectUnavailable { reason }` (from 005's `verify()` error kind), `SpawnFailed`;
    refusals come as `Refused { error }` and keep the connection open.
- Helper `tunnel` module: one Tunnel at a time. On `Connect`: `verify()` (005) → build argv
  (005) → spawn without a shell, `env_clear()` plus a fixed `PATH`, stdin piped → write the
  password and `\n` to stdin, then close stdin and drop the secret. stdout/stderr are drained and
  discarded (007 parses them).
- Teardown on `Disconnect` and on Helper SIGTERM/SIGINT: SIGINT → wait 10 s → SIGTERM → wait 5 s
  → SIGKILL (logged as a warning). An Agent disconnecting or crashing never tears down the
  Tunnel.
- Unexpected openconnect exit → state `Exited` with the code or signal, kept until the next
  `Connect` or `Status` read by the Agent.
- `agent --ping-helper` keeps working (it speaks version 2).

## 3. Out of Scope

- Agent connect flow, Keychain read and menu (009). Session cookie (008).
- Parsing openconnect output: connected state, assigned IP, Server fingerprint, auth failure
  (007). Event push (`Subscribe`, 007).
- Reconnect policy (010). Multiple simultaneous Tunnels.

## 4c. Technical Requirements — Desktop

- Design reference: none; no window or menu.
- Menus / windows: [N/A]
- Platform code: process spawn and signals (`std::process`, `nix`-style `kill`) in the Helper's
  `platform/`; the Tunnel state machine (`Idle → Starting → Running → Stopping → Exited/Idle`; `Status` reports `Starting` while verify, spawn and the stdin write run, and `Running` while `Stopping`) in `ocui-core` so it is
  tested without processes.
- Threads: the Helper's tokio runtime: one task per client connection, one task owning the
  Tunnel (commands reach it over a channel, so two clients can't race on it), one drain task per
  output pipe. Teardown waits are async timers, never blocking the accept loop.
- Stored data: none. The password lives only in the `Connect` frame buffer and openconnect's
  stdin; the buffer is zeroized after decode (`SecretString`).
- Processes and IPC: version 2 messages above; peer UID check unchanged on every connection; the
  frame limit (64 KiB) unchanged. openconnect runs as root with the closed argv from 005.
- OS states: Agent quits or crashes → Tunnel keeps running, a new Agent sees it via `Status`;
  Helper stopped by launchd (SIGTERM) → Tunnel torn down first; Helper killed with SIGKILL →
  openconnect is left running (Known limit 2); Mac sleep is handled by 014.
- Accessibility: [N/A]

## 5. Functional Requirements

- FR-CONN-001 — Helper part: connect and disconnect through the Helper with clean teardown
  (SIGINT → wait → SIGTERM) so routes and DNS are restored. The Agent part is 009.
- NFR-SEC-001 — Helper part: the password travels Agent → socket → Helper → openconnect stdin
  only; never argv, env, logs or files.
- NFR-SEC-003 — command part: the Helper accepts only its fixed, versioned command set with
  validated Profile fields; nothing else reaches openconnect.
- NFR-REL-001 — Helper part: the Tunnel survives the Agent quitting or crashing; `Status` lets a
  restarted Agent find it.

## 6. Acceptance Criteria

- Hello version 1 → `UnsupportedVersion` and close; version 2 → Ready; every command before Hello
  → `OutOfOrder` (as in 000.01) (NFR-SEC-003).
- `Connect` with any field failing 001's validation (each refused shape from 001 §8b), an
  unknown field, or a missing field → `Malformed`, nothing spawned (NFR-SEC-003).
- A valid `Connect` while `Idle` spawns exactly the pinned binary with exactly 005's argv, writes
  the password plus `\n` to stdin, closes stdin, and replies `Connecting { profile_id }`
  (FR-CONN-001, NFR-SEC-001).
- The password never appears in argv (`ps`), the child's environment, any log line, any reply or
  error (checked with `capture_logs()` and by reading the child's argv/env in the test fake)
  (NFR-SEC-001).
- `Connect` while `Running` → `AlreadyConnected`, nothing spawned (FR-CONN-001).
- `verify()` failing → `OpenconnectUnavailable` with the reason kind only, nothing spawned
  (NFR-SEC-003).
- `Disconnect` while `Running` sends SIGINT; a child that exits within 10 s → `Disconnected {
how: Clean }`; one that ignores SIGINT gets SIGTERM after 10 s → `Terminated`; one that ignores
  both gets SIGKILL after 5 more s → `Killed` and a warning log (FR-CONN-001).
- `Disconnect` while `Idle` → `NotConnected` (FR-CONN-001).
- The Agent's connection closing (or the Agent being killed) leaves the child running and the
  state `Running`; a new connection's `Status` returns `Running { profile_id, since }`
  (NFR-REL-001).
- Helper receiving SIGTERM tears the Tunnel down (same sequence) before exiting 0
  (FR-CONN-001).
- An unexpected child exit → `Status` returns `Exited { profile_id, code_or_signal }`
  (FR-CONN-001).
- Two clients sending `Connect` at the same time → exactly one spawn; the other gets
  `AlreadyConnected` (FR-CONN-001).

## 8. Edge Cases

- `Disconnect` from a second client while the first is waiting on a `Connect` reply → teardown
  runs; the first client gets its `Connecting` reply then sees `Status` change.
- Child exits during the 10 s SIGINT wait → `Clean`, no SIGTERM sent.
- Child exits between SIGTERM and the deadline → `Terminated`, no SIGKILL.
- stdin write fails because the child already exited → `SpawnFailed`, state `Exited`.
- A `Connect` frame near the 64 KiB limit with a long but valid Profile → accepted.
- Output pipes filling (openconnect chatty) → drained, never blocks the child.
- Known limits:
  1. Until 007, `Running` means "openconnect is running", not "the Tunnel is up".
  2. If the Helper itself is killed with SIGKILL, openconnect keeps running, unsupervised; the
     next Helper start doesn't adopt it (it reports `Idle`).
  3. The peer check is UID-only until P3, so any process running as the allowed user can send
     `Connect`/`Disconnect`.
  4. Secret copies outside the zeroizing types (closed list): (a) serde_json's private scratch
     buffer, which holds a decoded string only when it contains a JSON escape (`\"`, `\\`, `\t`,
     `\uXXXX`) and is freed without zeroing; (b) the kernel pipe buffer, which holds the line until
     openconnect reads it; (c) `encode`'s output `Vec` on the sending side (serde_json grows it by
     reallocating; the Agent's send path is 009's, which wraps its frame in `Zeroizing`); (d) a core
     dump taken while a `Connect` is in flight (macOS default `ulimit -c 0`). The Helper's frame
     body (`Zeroizing`), the `WirePassword` `String` (zeroized on refusal, `SecretString` on
     accept) are zeroized; decoding builds no `serde_json::Value` and no serde `Content` buffer.
  5. `--test-openconnect-dir` exists in debug builds; a debug Helper run as root by hand could be
     pointed at another dir (it still applies the full pin rule with owner = its euid, i.e. root).
     `make helper-install` installs the release build only. Its absence from release builds rests
     on `cfg(debug_assertions)` alone, with no automated test (plan review N2/N5, accepted).
  6. Closed: `WirePassword` wraps 004's `Password` and calls `Password::parse`, so the IPC and
     the Keychain apply one rule.
  7. One Tunnel per Helper process; a second Helper can't bind the same socket (000.01's rule), but
     a second Helper on another `--socket` would own its own Tunnel (dev/test only; launchd runs
     one).
  8. `Stopping{Kill}` waits for the exit with no further deadline: a process SIGKILL can't end
     (uninterruptible sleep) holds the teardown; launchd's own exit timeout then kills the Helper
     (Known limit 2 applies).
  9. Teardown time at Helper shutdown is up to 15 s plus the reap, plus, when SIGTERM arrives in
     `Starting`, the rest of `verify()` (005's `--version` deadline) and the stdin write;
     launchd's default `ExitTimeOut` is 20 s (the plist from 002 does not set one), so a shutdown
     that overruns it is Known limit 2.
  10. SIGTERM to the Helper during `Starting` still lets the spawn and stdin write finish, so
      openconnect gets the password and is SIGINTed at once (review r1 N1, accepted; a later task may
      skip the spawn when shutdown is already pending).
  11. A panic in the Helper's start task after the spawn would leave the child unsupervised
      (guard G3); no panic path exists today (review r1 N3, accepted).

## 8b. Hostile shapes

- Guard 1, command decode. Threat model: a peer of the allowed UID sending fields that would
  reach openconnect unvalidated, or a command outside the set. Allow-list: Hello v2, `Ping`,
  `Connect`, `Disconnect`, `Status`; `ProfileWire` fields through 001's types. Refused shapes,
  each a §13 test: Hello v1, v3, u32::MAX; `Connect` with an extra field (`args`, `binary`,
  `script`), with `protocol = "openvpn"`, server URL `-s /tmp/x`, username `--script=x`, a
  username with `\n`, a 2 KiB password with `\n` inside (refused by 004's `Password` rule: `WirePassword` calls
  `credentials::Password::parse`), an empty secret; an unknown command `Exec {}`; a command with a path field.
- Guard 2, secret handling. Threat model: the password leaking into argv, env, logs, replies,
  errors, a panic or a core dump of the frame buffer. Refused: each path tested with a planted
  password through `capture_logs()` and a fake openconnect that records its argv and env.
- Guard 3, the Tunnel's single owner. Threat model: two connections racing to spawn two
  openconnect processes. Tested with N concurrent `Connect`s → one spawn.
- Guard 4, teardown. Must never kill a process other than its own child: SIGINT/SIGTERM/SIGKILL
  go to the stored child handle, never to a pid read from anywhere else; a test with a reused pid
  scenario (child reaped) sends nothing.

## 9. Dependencies

- 003 (`SecretString`, `capture_logs()`), 005 (`verify()` handle, argv builder; through it 001
  and 002).

## 9b. Interactions with merged work

- 000.01's IPC session state machine and frame codec: new variants added; the existing hostile
  table (frame sizes, decode, out-of-order, peer UID) runs again against version 2 and still
  passes.
- `agent --ping-helper` and `helper/tests/agent_e2e.rs`: updated to version 2; the
  `test-uses-bins` edge (000.01) keeps the Helper's e2e test selected on Agent-only changes.
- 002's root socket and launchd job: unchanged; `Status` works through the installed Helper (QA).
- 005's `Verified` handle is the only way to spawn.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- Tests use a fake openconnect (a small test binary placed at a temp "pinned" path with an
  injected verifier) that records argv/env, reads one stdin line, and can ignore SIGINT/SIGTERM
  on request.
- Keep the Tunnel actor in `ocui-core` as a pure state machine with an effects enum; the Helper
  executes the effects.

## 11. QA Notes

- After 002 + 005 install: with a test ocserv or a real gateway, send `Connect` through a dev
  client (or wait for 009), check `ps` shows openconnect without the password, the VPN comes up,
  `Disconnect` restores routes (`netstat -rn`) and DNS (`scutil --dns`).
- Quit the Agent with the Tunnel up → it stays up; restart the Agent → `Status` shows it.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given Hello v1/v2/v3, then refused/Ready/refused; every new command before Hello →
      `OutOfOrder`.
- [ ] Given each refused `Connect` shape in §8b Guard 1, then `Malformed` and the fake binary
      was never started.
- [ ] Given a valid `Connect`, then the fake records exactly 005's argv, an env holding only the
      fixed `PATH`, and one stdin line equal to the password; reply `Connecting`.
- [ ] Given a planted password, then it is absent from argv, env, every log line
      (`capture_logs()`), every reply and error.
- [ ] Given `Running`, then a second `Connect` → `AlreadyConnected`; 10 concurrent `Connect`s →
      one spawn.
- [ ] Given the fake exits on SIGINT / ignores SIGINT / ignores both, then `Clean` / `Terminated`
      after 10 s / `Killed` after 15 s with a warning (timers injected so the test is fast).
- [ ] Given `Idle`, then `Disconnect` → `NotConnected`.
- [ ] Given the client connection closes, then the fake keeps running and a new client's `Status`
      → `Running`.
- [ ] Given the Helper gets SIGTERM with a Tunnel running, then the teardown sequence runs before
      exit 0.
- [ ] Given the fake exits with code 2 / killed by SIGSEGV, then `Status` → `Exited` with it.
- [ ] Given `verify()` fails, then `OpenconnectUnavailable` and nothing spawned.
- [ ] Given a reaped child, then teardown sends no signal.
- [ ] The Tunnel state machine is tested in `ocui-core` without processes.
- [ ] UI thread: N/A (Helper). OS states beyond Agent quit and Helper SIGTERM: 014 and QA.

## 14. Spec Reference Summaries (Pre-fetched)

- §F4: connect / disconnect via the Helper, with clean teardown (SIGINT → wait → SIGTERM) so
  routes and DNS are restored.
- §Architecture: secrets path Keychain → Agent → socket → Helper → openconnect stdin
  (`--passwd-on-stdin` / `--cookie-on-stdin`); never in argv, env, logs or files. The Helper is
  the only component that runs openconnect, takes commands over a Unix socket and verifies the
  peer.
- tech §3: Agent ⇄ Helper IPC in `core::ipc`, versioned, fixed command set (e.g. Ping, Connect,
  Disconnect, Status, Subscribe), typed replies and events.
- §Non-functional: Helper only accepts the fixed command set with validated Profile fields;
  Helper survives Agent crashes; Agent reattaches to a running session on restart.
- app.md _Privileged helper and IPC_: each side survives the other restarting; the Helper keeps
  running when the app quits; unknown version / oversize frame / unknown command → typed error
  and close.
