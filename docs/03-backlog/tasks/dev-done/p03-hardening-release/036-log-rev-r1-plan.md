# 036 — review, round 1 (plan)

verdict: FAIL
mode: plan
pass_sha: 947a5d93bdaa94e6d5ba3c6d2964d34ce0b963a7

run: quick. Plan review only: no build, no tests, no probes (reviewer-rare _Plan review_). Full gate
not run, by policy. 4.0 reuse check: N/A (plan mode, nothing built). Read: task doc, `036-log-plan.md`,
interface spec §Architecture / F19 / Non-functional / Amendments A1–A2, tech spec §2–§7,
`architecture.md`, ADR 0012, ADR 0013, `general.md` _Claims and guards_, `app.md` _Layout_, _Rules_,
_Privileged helper and IPC_, _Packaging_, _Security_. Two greps into source to check two closed-list
claims (`TunnelState` has exactly the plan's 7 states: holds; `ensure_private_dir` sets 0700 on an
existing dir: holds, so no finding there).

## Rulings on Q1–Q6

| #   | ruling                                                                                                                           |
| --- | -------------------------------------------------------------------------------------------------------------------------------- |
| Q1  | accept. `cli → agent` lib edge with ADR 0014 beats a second copy of the libxpc `unsafe`. Doc sites: finding 8.                   |
| Q2  | accept. Compile-time `ControlSignature` from `BUILD_SIGNATURE_POLICY`, uid-only under A2, Known limits 4–5 written.              |
| Q3  | accept (Known limit 6).                                                                                                          |
| Q4  | accept (literal AC5; `Starting` lists).                                                                                          |
| Q5  | accept the behaviour; its test row T-C8 and its `--json` shape are missing (finding 4), its task-doc row is missing (finding 8). |
| Q6  | accept (Status kept, `Subscribe` rejected because of `CookieIssued`; Known limit 7); sibling S3 is left undecided (finding 6).   |

## Findings (most severe first)

### 1. §8 "disconnect while reconnecting" refused as `Busy` when a prompt is open

- Where: plan _Flows_ `on_cli_disconnect` (first match): "prompt / trust / sign-in / click pending →
  `Busy`" comes before "Reconnect view active for `p` → `CancelReconnect(p)`".
- What's wrong: a Reconnect attempt that needs the user (Session cookie expired → password prompt,
  OTP dialog, SSO sign-in) has a prompt open while the view is `Attempting`. `ocui disconnect` then
  exits 1 `busy` and the policy goes on: task doc §8 ("cancels the policy and disconnects (user
  semantics)") is not met in that sub-state, and T-D1 only tries states with no prompt. The same
  order refuses a user disconnect of a first connect stuck at a prompt.
- Fixed: put the Reconnect-view row (and the Tunnel-active row) above the prompt row, closing the
  prompt / sign-in the way the menu's Disconnect does, or write it as a Known limit in task doc §8;
  either way a T-D1 row per sub-state below.
- Class: first-match tables must keep every §8 rule reachable from every sub-state.

| shape                                                       | result in the plan                     |
| ----------------------------------------------------------- | -------------------------------------- |
| view `Waiting{p}`, Tunnel `Idle`, no prompt                 | cancel (T-D1)                          |
| view `Attempting{p}`, Tunnel `Connecting`, no prompt        | cancel + disconnect (T-D1)             |
| view `Attempting{p}`, password prompt open                  | `Busy`, policy continues — not covered |
| view `Attempting{p}`, Tunnel `AwaitingOtp`, OTP dialog open | `Busy` — not covered                   |
| view `Attempting{p}`, SSO sign-in running (020)             | `Busy` — not covered                   |
| view `Attempting{p}`, trust flow (013) open                 | `Busy` — not covered                   |

### 2. Agent-reachability rule is not a closed list; Agent running without a control socket bypasses user semantics

- Where: _Flows_ disconnect ("socket `NotFound` / `ConnectionRefused` → Helper `Disconnect`"), exit
  table row 3, probe rows T-A8 / T-S24.
- What's wrong (check 2 + 6): the CLI classifies how the Agent socket fails, but the kinds are
  listed only for two `io::ErrorKind`s; what an unlisted kind yields (fallback, exit 1 or exit 3) is
  not stated per command. And a sibling is missing: the Agent **is** running but serves no control
  socket (planted symlink T-S17, live socket T-S19, path > 103 bytes T-S24, bind error). There
  `ocui disconnect` falls back to Helper `Disconnect`: no cookie delete, no user mark, so the running
  Agent's Reconnect policy may treat the stop as a drop. Neither a guard nor a Known limit covers it.
- Fixed: one closed table `socket outcome → connect/list exit | disconnect route`, default branch
  exit 1 with no fallback; a Known limit (task doc §8) for "Agent running, no control socket →
  disconnect goes to the Helper with no user semantics" (or refuse the fallback when the socket
  path exists); a `run` table test per row.

| socket outcome                                                           | plan says                                                  |
| ------------------------------------------------------------------------ | ---------------------------------------------------------- |
| `NotFound`                                                               | exit 3 / Helper fallback                                   |
| `ConnectionRefused` (stale file)                                         | exit 3 / Helper fallback                                   |
| `$HOME` unset or relative                                                | exit 3; disconnect route not stated                        |
| path > 103 bytes                                                         | exit 3; disconnect route not stated (Agent may be running) |
| `PermissionDenied` / path is a dir or regular file (`ENOTSOCK`)          | not stated                                                 |
| accept then `TooManyClients` / `PeerRejected` / EOF before `Hello` reply | exit 1 implied; disconnect route not stated                |
| Agent running, socket path a planted symlink to another live socket      | not stated (peer-uid check only)                           |

### 3. Socket file removal at quit can delete another Agent's live socket; quit paths incomplete

- Where: Step 4 "remove the socket file on `Effect::Exit`"; G1-4; S7.
- What's wrong: a second Agent that found a live socket (T-S19) serves none, but on its own Quit
  the plan removes `agent.sock` unconditionally, cutting the first Agent off from `ocui` until it
  restarts. Also only `Effect::Exit` is named; `app.md` _Security_ names `Controller::shutdown` as the
  other quit path.
- Fixed: remove only when this Agent bound the socket and the path's `(dev, ino)` still equals the
  bound one; do it on every quit path (closed list: `Effect::Exit`, `Controller::shutdown`); test
  rows: second Agent quits → first Agent's socket still accepts; replaced file → left alone.

| shape                                                | plan                                |
| ---------------------------------------------------- | ----------------------------------- |
| Agent that bound it quits via `Effect::Exit`         | removed                             |
| Agent that bound it quits via `Controller::shutdown` | not stated                          |
| second Agent (refused at bind) quits                 | removes the first's live socket     |
| socket replaced by another file after bind           | removed (not checked)               |
| Agent `SIGKILL`ed                                    | left; stale rule at next start (ok) |

### 4. Test table: missing and undefined rows (self-review item 4 marked pass)

- Q5 drives "T-C8" (`connect work` while `work` is `Connected` → exit 0 `already connected`): no
  such row exists. `Refused{AlreadyConnected}` carries no `profile_id`/`ip`, so the `connect --json`
  object for that exit 0 (`{"ok":true,"profile_id","profile","ip"}`) has no source: define the reply
  (e.g. `AlreadyConnected` as a final `Connected{…}` reply) and the JSON, then add T-C8 (`uim` +
  `clie`).
- Q5 cites T-D3 for disconnect `not connected`; that is T-D4.
- Referenced IDs with no row or assertion: T-S2, T-S4 (`peer_cred` failing → `PeerRejected`), T-S6b,
  T-S9, T-S10, T-S11 (G1-3's range starts at T-S9), T-S22, T-S23, T-S24 (probe matrix only, no
  red → green line).
- G1-3 frame kinds without a row: zero-length frame (`FrameLen` 1..), header then EOF mid-body,
  invalid JSON / non-UTF-8 body, a second command over the real socket (only sans-IO T-SS1),
  `Hello` sent twice.
- Fixed: a row per ID above with red and green assertions.

| shape                                           | row                                  |
| ----------------------------------------------- | ------------------------------------ |
| already connected → exit 0 + JSON               | missing (T-C8)                       |
| `peer_cred` error                               | T-S4, undefined                      |
| zero-length frame                               | missing                              |
| EOF mid-body                                    | missing                              |
| invalid JSON / non-UTF-8                        | missing (maybe T-S9..S11, undefined) |
| second command / second `Hello` over the socket | missing                              |

### 5. G1-5: the 5 s deadline covers only `Hello`

- Where: probe rows T-S21 / T-S23, G1-5.
- What's wrong: after a valid `Hello`, no deadline is stated for the command frame, nor for a frame
  whose header arrived but whose body never does. Four such connections hold every slot of
  `Semaphore(4)` for the Agent's lifetime; `ocui` then always gets `TooManyClients`. G1-5's
  invariant protects fd exhaustion but its sibling, slot exhaustion, is open (same-uid, but not in
  Known limit 5's list of what a same-uid process can do).
- Fixed: one read deadline (5 s) for every client frame until the command is read (header and
  body), `ControlError` + close at expiry; rows: `Hello` then silence; header then silence; half a
  body then silence (fake clock).

| shape                                          | plan                     |
| ---------------------------------------------- | ------------------------ |
| nothing sent                                   | closed at 5 s (T-S23)    |
| `Hello` then nothing                           | open forever             |
| `Hello` then 4-byte header, no body            | open forever             |
| half a header                                  | not stated               |
| 4 × (`Hello`, silence) then a real `ocui list` | `TooManyClients` forever |

### 6. Sibling S3 left undecided

- Where: _Siblings_ S3 "checked by reading `history/tracker.rs` … during build; covered if `Exited`
  already ended the session".
- What's wrong (check 6): whether the `Idle` a CLI `status` publishes after `Exited` changes the
  session history is left to the build. Decide it now: state the tracker's rule for `Exited → Idle`
  and the T-SB3 assertion (session count and end kind unchanged), or a Known limit.

| shape                                                       | plan                                       |
| ----------------------------------------------------------- | ------------------------------------------ |
| `Connected → Exited → (status) Idle`, Agent running         | "covered if"                               |
| `Exited` while Agent down, status consumes it, Agent starts | not stated                                 |
| `Connecting → Exited → Idle` (never connected)              | not stated                                 |
| `Suspended → Idle`                                          | n/a (Status not read-once for it per plan) |
| `Exited → Idle` twice (two status calls)                    | not stated                                 |

### 7. `ln_command` escape list is fail-open

- Where: T-V1 / `install.rs`: escapes `"`, `$`, `` ` ``, `\`; `\n` → `None`.
- What's wrong (check 2, guard rule 5): an unlisted character passes unchanged into a double-quoted
  shell word; `!` triggers history expansion inside double quotes in zsh (the macOS shell) and bash,
  so a bundle path holding `!` gives a command that does not run as shown.
- Fixed: a closed allow-list of path characters (e.g. ASCII letters, digits, space, `/ . _ - + , ( )`);
  any other character → `None` (the row then shows the note); T-V1 adds `!`, `'`, `é`, tab.

| shape                              | plan                  |
| ---------------------------------- | --------------------- |
| `/Applications/OpenConnect UI.app` | ok                    |
| path with `"` `$` `` ` `` `\`      | escaped               |
| path with `\n`                     | `None`                |
| path with `!`                      | passes, breaks in zsh |
| path with tab / other control char | not stated            |

### 8. [wording] Doc fixes: missing sites and rows with no exact text

Each row below is old → new; add them to _Doc fixes_.

- `docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md:22`:
  `No HTTP API. The only internal contract is the Agent ⇄ Helper IPC in \`core::ipc\`:`→`No HTTP API. The internal contracts are the Agent ⇄ Helper IPC in \`core::ipc\` and the ocui ⇄ Agent control socket in \`core::control\` (task 036, same framing, its own versioned message set). The Agent ⇄ Helper IPC:`
- same file `:17`: `holding three crates (see \`architecture.md\`):`→`holding four shipped crates (see \`architecture.md\`):`; and
`` `core`(OS-neutral),`agent`(menu-bar app, user),`helper` (LaunchDaemon, root). `` → append
`` `cli`(the`ocui` command-line companion, user; task 036). ``
- `docs/01-technical-specs/07-coding-standards/app.md:147`: `(both binaries)` →
  `(the Agent, the Helper and \`ocui\`)`.
- `app.md:166`: `for \`Contents/MacOS/agent\`, \`Contents/MacOS/helper\` and every other regular file`→`for \`Contents/MacOS/agent\`, \`Contents/MacOS/helper\`, \`Contents/MacOS/ocui\` (each required) and every other regular file`.
- `app.md:32` (`crates/agent/` layout line): `runtime/ (tokio tasks, Helper client over link.rs's HelperEndpoint),` →
  `runtime/ (tokio tasks, Helper client over link.rs's HelperEndpoint, control/: the Agent control socket server, task 036),`
  and in its `platform/` mention add `codesign.rs (control-socket peer audit token and SecCode check, task 036)`.
- `docs/01-technical-specs/01-architecture/architecture.md:5`: `crates/helper (root LaunchDaemon that owns the Tunnel).` →
  `crates/helper (root LaunchDaemon that owns the Tunnel), crates/cli (the ocui command-line companion: Helper status/disconnect, connects through the Agent's control socket).`
- Task doc §2 Settings bullet: append `Outside an app bundle the row shows \`Available when run from the app bundle\` and no \`Copy\` button.`
- Task doc §2 exit codes: `Exit codes: 0 ok;` → `Exit codes: 0 ok (also \`connect\` when that Profile is already connected, \`disconnect\` with nothing to stop: \`not connected\`);`
- Task doc §8 KL3: append ` The bundle ships a third binary (\`ocui\`), beyond the interface spec's "Two Rust binaries" (§Architecture); F19 requires it.`
- The rows for `README.md`, `app.md` _Privileged helper and IPC_ and ADR 0014 describe the text
  instead of giving it; put the exact text in the plan (ADR 0014 suggested:
  `The ocui CLI (crates/cli) depends on the agent library and reaches the Helper through runtime::link::HelperEndpoint, so libxpc's unsafe stays in one module per shipped binary. Rejected: a second platform/xpc.rs in crates/cli; ocui as a second [[bin]] of the agent package. Revisit trigger: the agent library's dependencies make ocui's build or binary size a problem.`).

## Self-review re-check

| item           | plan | reviewer                                                                                  |
| -------------- | ---- | ----------------------------------------------------------------------------------------- |
| 1 Guards       | pass | pass except G1-5 (finding 5)                                                              |
| 2 Kinds        | pass | fail: findings 2, 7                                                                       |
| 3 Locks        | N/A  | N/A holds (single-threaded controller, no shared rows); socket file lifecycle → finding 3 |
| 4 Tests        | pass | fail: finding 4 (and 1)                                                                   |
| 5 Known limits | pass | fail: findings 2, 3, 5 need limits or fixes                                               |
| 6 Siblings     | pass | fail: findings 2, 3, 6                                                                    |
| 7 Doc fixes    | pass | fail: finding 8                                                                           |
| 8 Outbound     | N/A  | N/A holds                                                                                 |
| 9 Stale text   | pass | fail: T-C8 / T-D3 references (finding 4)                                                  |

## Notes (non-blocking)

- accept: `sudo ocui status` (euid 0) — the Helper drops the message and cancels the XPC connection;
  the plan may report that as exit 4 "Helper not running". Worth a Known limit line or a `ClientError`
  row in T-H4 when built.
- accept: `cli → agent` pulls the Agent's GUI crates into `cli`'s build graph; ADR 0014's revisit
  trigger covers it.

## Commands run

| command                                                                                                              | exit |
| -------------------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                                   | 0    |
| `git rev-parse HEAD` / `git status --short`                                                                          | 0    |
| `grep` on docs (spec, tech spec, app.md, architecture.md)                                                            | 0    |
| `grep` / `sed` on `crates/core/src/ipc/tunnel.rs` (TunnelState), `crates/agent/src/profiles.rs` (ensure_private_dir) | 0    |
