---
task: 036
title: [Desktop] Command-line companion ocui
type: Story
priority: P3
status: Merged to dev
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [022, 030, 030.01]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F19, §Architecture; tech §3 Contract; app.md _Privileged helper and IPC_, _External input_
adr_refs: [0001]
fr_refs: [FR-CLI-001]
security_sensitive: true # a new local IPC endpoint (Agent control socket) and a new Helper peer
data_loss: false
estimate: 5
created: 2026-11-25
---

# 036 — [Desktop] Command-line companion ocui

## 1. Objective

Let users drive the VPN from Terminal and scripts — `ocui connect work`, `ocui status`,
`ocui disconnect` — with the same behaviour as the menu: status and disconnect straight from the
Helper, connects through the running Agent so passwords, prompts, pinning and reconnects work the
same way.

## 2. Scope

- New binary `ocui` (crate `crates/cli`), bundled at `Contents/MacOS/ocui`, signed with identifier `dev.ofsazib.openconnect-ui.cli` (030's allowed list; ad-hoc under A2). It reaches the Helper over the XPC Mach service through the Agent library's `HelperEndpoint` (A1, ADR 0014).
- Commands (clap, closed list), each with `--json`:
  - `ocui status` → Helper `Status` (works without the Agent); prints state, Profile name (if the
    Agent is reachable, else the id), assigned IP and uptime;
  - `ocui list` → Agent: Profiles (name, server host, default marker);
  - `ocui connect [<name>]` → Agent: a normal user connect for the named Profile (case-insensitive
    exact match), or the Default Profile (022) when no name; waits until `Connected`, a failure,
    or `--timeout <s>` (default 60, 5–600); prompts the Agent shows (password, code, SSO, pin)
    appear as usual on screen;
  - `ocui disconnect` → Agent if running (user Disconnect semantics, cookie deleted), else
    Helper `Disconnect`.
    Exit codes: 0 ok (also `connect` when that Profile is already connected, `disconnect` with nothing to stop: `not connected`); 1 failed (reason printed); 2 usage; 3 Agent not running (for `connect` and
    `list`); 4 Helper not running.
- Agent control socket `~/Library/Application Support/dev.ofsazib.openconnect-ui/agent.sock`
  (mode 0600, dir 0700): the same framing as the Helper IPC (length-prefixed, `deny_unknown_fields`,
  64 KiB), its own versioned message set (`Hello`, `List {}`, `Connect { profile: Name | Default }`,
  `Disconnect {}`); peer uid must equal the Agent's uid; in a team-id build the peer must also pass a code-signature check (identifier `…cli`, that team); every A2 build has an empty team id and checks the uid only. No secret ever crosses this socket.
- Settings General: `Command-line tool` shows the `ln -s "<app>/Contents/MacOS/ocui"
~/.local/bin/ocui` command with a `Copy` button; README documents it. Outside an app bundle the row shows `Available when run from the app bundle` and no `Copy` button.

## 3. Out of Scope

- Editing Profiles from the CLI; reading or setting secrets; running without the GUI for
  connects; shell completion files (later).

## 4c. Technical Requirements — Desktop

- Design reference: none (terminal output); Settings row like 021's.
- Menus / windows: the Settings row and Copy button.
- Platform code: the CLI is a plain Rust binary using `ocui-core::ipc` (Helper) and the new
  `ocui-core::control` messages (Agent).
- Threads: the Agent serves the control socket on its runtime; requests reuse 009's connect path.
- Stored data: none new (the socket file only).
- Processes and IPC: new Agent control socket and message set; the CLI is a new Helper peer
  (status and disconnect only).
- OS states: Agent not running → exit 3 for connect/list; Helper not running → exit 4; the
  Agent's socket left over after a crash → replaced at the next start (000.01's stale-socket rule).
- Accessibility: plain text output; `--json` for scripts.

## 5. Functional Requirements

- FR-CLI-001 — full: a CLI companion (`ocui connect work`) talking to the same Helper (status,
  disconnect) and through the Agent for connects.

## 6. Acceptance Criteria

- Each command and flag in §2 parses; unknown commands, flags or out-of-range `--timeout` → exit 2
  with usage (FR-CLI-001).
- `ocui status` works with only the Helper running and prints the state; `--json` emits a stable
  documented object (FR-CLI-001).
- `ocui connect work` with the Agent running starts exactly one user connect for that Profile and
  exits 0 on `Connected`, 1 with the reason on failure, 1 with `timed out` after `--timeout`
  (FR-CLI-001).
- `ocui connect` with no name uses the Default Profile; none set → exit 1 `no default Profile`;
  an unknown name → exit 1 `no Profile named "<name>"` (FR-CLI-001).
- `ocui connect`/`list` without the Agent → exit 3; any command without the Helper → exit 4
  (FR-CLI-001).
- The control socket is 0600 in a 0700 dir; a peer of another uid is refused before reading; in a
  team-id build an unsigned or wrongly signed peer is refused (FR-CLI-001).
- No message on the control socket carries a password, cookie, code or pin (schema test)
  (FR-CLI-001).

## 8. Edge Cases

- Two `ocui connect` at once → the Agent's single-connect rule; the second gets `already
connecting` (exit 1).
- Profile names with spaces → quoted on the command line; matched exactly ignoring case.
- `ocui disconnect` while reconnecting → cancels the policy and disconnects (user semantics).
- Known limits:
  1. Connects need the Agent (and a GUI session for any prompt); headless connects aren't
     supported.
  2. `ocui disconnect` without the Agent can't delete the stored Session cookie (only the Agent
     can); the next Agent start sees an `Exited` with no user mark and may resume the policy within
     the 10-minute budget (010).
  3. Spec deviation: connects go through the Agent rather than straight to the Helper (see §14). The bundle ships a third binary (`ocui`), beyond the interface spec's "Two Rust binaries" (§Architecture); F19 requires it. Also: a socket path longer than 103 bytes (`$HOME` longer than about 30 characters) is not served; `ocui` then exits 1 `socket_path_too_long` and `disconnect` does not fall back to the Helper.
  4. Team-id builds only (none under A2): the control socket's signature check names the socket's last user, as task 030's Unix-socket check did (030 Known limit 10): a process that holds the socket after the check passes. The control socket carries no secret.
  5. Every shipped build is ad-hoc signed (A2): any process of the same user can drive the Agent through the control socket (list, connect, disconnect; no secret), as it can run `ocui`.
  6. `--timeout` ends `ocui` only; the Agent's connect goes on.
  7. `ocui status` uses the Helper's read-once `Status`: an `Exited` state is reported once; without the Agent running, the next Agent start then sees `Idle` and does not resume the Reconnect policy.
  8. The Helper cannot tell `ocui` from the Agent (same uid; in a team-id build both identifiers pass libxpc's requirement): that `ocui` sends only `Status` and `Disconnect` is a property of the CLI's code (`HelperPort`), not a Helper check.
  9. `ocui disconnect` during the window a menu or CLI Connect / Disconnect command is in flight with no prompt open (until that command's task ends and the Helper's next state arrives: a Keychain access dialog macOS shows has no deadline; the Helper session then has its 5 s handshake and 30 s `COMMAND_DEADLINE`) exits 1 `busy`; a retry after it succeeds (plan fix F1).
  10. An Agent that runs but bound no control socket and left no file at the path (a bind error other than the refused shapes) looks "not running" to `ocui`: `connect` / `list` exit 3 and `disconnect` goes to the Helper, with no cookie delete and no user mark, so the running Agent's Reconnect policy may treat the stop as a drop (plan fix F2).
  11. `sudo ocui status` (euid 0): the Helper drops the message of a uid other than the allowed one and cancels the XPC connection, which `ocui` reports as exit 4 `the Helper is not running` (T-H4 row; accepted note).
  12. `TooManyClients` is written to a 5th connection before its uid is checked; it is a fixed reply with no data, and a peer of another uid cannot reach the 0700 directory (review r1-sec N5).
  13. Team-id builds only: a signature verifier that hits its 2 s deadline leaves its blocking thread running until `SecCodeCheckValidity` returns; the connection is refused at the deadline (review r1-sec N6).
  14. The schema test (G1-6, ocui_core::control schema_tests) checks the shape of the control messages: the Rust types they reach (a closed table, by full path), every enum variant (serde's derived Deserialize list, equal to the parsed source's), the serde attributes on those types (a closed allow-list, parsed) and the JSON keys. It does not check values: a name, reason text, host, Profile id, IP address or version a message holds is data, not a key; and a type outside control/mod.rs that serializes as a string or number (ProfileId, IpAddr today) is not parsed (review r1-sec F1, r2 F1). The source check of `control/mod.rs` (`file_problems`) recognises a serde impl or derive only by its last path segment and does not walk nested items, and reads nothing else, so everything else passes it, for example: an impl of a `use … as` alias of `serde::Serialize` / `Deserialize`; an impl inside a `const _: () = { … }` block or a `fn` body; a serde-deriving type defined by `macro_rules!`; derives written by an alias (`#[derive(Ser, De)]`); a derive inside `cfg_attr`; an impl inside a `static`, a trait or impl body, or another macro's input. A hidden impl that writes a key is still caught by the recorder (`unlisted type`); what escapes is a value written as a string by a type inside `control/mod.rs`. The runtime guard stays the real boundary: control messages are parsed strictly on both sides (serde with `deny_unknown_fields`, unknown fields and messages refused, 64 KiB frames) (review r3 F1; human decision: narrow the claim).

## 8b. Hostile shapes

- Guard 1, the Agent control socket. Threat model: another local process (or user) driving the
  Agent, or the socket used to extract secrets. Allow-list: same-uid peer (plus 030's signature
  in release builds); the closed message set with no secret fields. Refused, each a §13 test: a
  peer of another uid; an unsigned peer in a team-id build; an unknown message; extra fields; a
  65 KiB frame; `Connect` with a name of 10 KiB or with control characters; messages before Hello;
  a socket path that's a symlink (refused at Agent start).
- Guard 2, the CLI's inputs. clap-parsed, bounded; the Profile name is matched against the store,
  never used as a path or command.

## 9. Dependencies

- 022 (Default Profile), 030 (signature check and the allowed-identifier list); through them the
  Agent and Helper.

## 9b. Interactions with merged work

- 000.01's frame codec and stale-socket rule are reused for the Agent socket.
- 009's connect path and 010's user-cancel semantics serve CLI requests.
- 030's identifier list already includes `…cli`; 030.01's `HelperEndpoint` (XPC) is the CLI's Helper transport.
- 017/028: the bundle gains a third binary; universal build and signing walk cover it.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- `ln -s` the CLI, run `ocui status` (Agent closed) → state from the Helper; open the app,
  `ocui connect work` → connects (prompts if needed) and exits 0; `ocui disconnect` → idle;
  `ocui connect nope` → exit 1 with the message.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] CLI parse table (commands, flags, bounds, exit 2).
- [ ] status/disconnect against a fake Helper; connect/list against a fake Agent socket; each exit
      code.
- [ ] connect waits for Connected / failure / timeout (injected time).
- [ ] Control socket mode, peer uid refusal, signature refusal (fake verifier), each Guard 1 shape.
- [ ] Schema test: no secret field in any control message.
- [ ] Core messages in `ocui-core::control`; Agent handler tested with fakes.

## 14. Spec Reference Summaries (Pre-fetched)

- §F19: CLI companion (`ocui connect work`) talking to the same helper.
- §Architecture: the Agent owns Keychain access and the Reconnect policy; the Helper runs
  openconnect. Connects go through the Agent so this split holds; status and disconnect go to the
  Helper directly.
