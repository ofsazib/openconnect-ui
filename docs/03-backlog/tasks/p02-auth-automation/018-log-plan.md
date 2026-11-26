# 018 — development plan

Task: [Desktop] Ask for a one-time code when the gateway prompts for it · branch
`task/018-ask-for-a-one-time-code-when-the-gateway-prompts-for-it` · run: quick ·
security_sensitive · plan review: yes.

## Decisions for plan review

The task doc leaves these open, or they follow from the current code (014, 015 and 013 are not
merged); _Built_ is what the build does unless plan review rules otherwise.

| #   | Question | Built | Where it bites | Tests |
| --- | --- | --- | --- | --- |
| D1 | Wire shape of "`OtpRequested` on the Subscribe stream" and "state `AwaitingOtp`" | Two items: a new stream event `Reply::OtpRequested { profile_id, label: OtpLabel }` (sent once per accepted prompt) and a new wire state `TunnelState::AwaitingOtp { profile_id }` (no label: the label reaches only the dialog). The actor's `broadcast` channel carries `StreamEvent::{State(TunnelState), OtpRequested{..}}` so both keep their order; the machine returns `[RequestOtp, SetOtpTimer, Publish(AwaitingOtp)]`, so the event precedes its state. `Status` reports `AwaitingOtp`. | An Agent that subscribes during `AwaitingOtp` sees the state, not the label (KL6) | T20, T21, T40, T41, T60 |
| D2 | Which stream "a partial output line" is read on | **stderr only**: openconnect 9.21 prints form-field labels with `fprintf(stderr, …)` (`main.c` `prompt_for_input`); stdout carries the `--printcookie` Session cookie and the vpnc-script's output, so stdout bytes never enter the prompt tracker. | KL4 (unverified constant); task doc §2 wording (_Doc fixes_) | T10, T12 |
| D3 | Which prompts are answered (Guard 1) | **Amended by _Plan fix_ F1: the cell below also requires the label's kind to be `Code` (closed kind list K1–K5, default refuses), and the child runs with `LC_ALL=C`.** Exactly one accepting cell: phase `Running`, password run, no prompt yet, no failure signal recorded (`AuthFailed`, `CertUntrusted`, `CertMismatch`, `CookieRejected`), no `Connected` yet, the prompt's line not started before the secret write (D4). Every other (phase, prompt) pair refuses: in `Running` a teardown that ends `Exited { reason }` with reason = the recorded failure, else `UnexpectedPrompt`; in `Starting` the run is marked and torn down the same way once started; `Stopping` / `Idle` / `Exited` ignore it (no child to answer). Without `--non-inter`, openconnect asks the untrusted-certificate question `Enter 'yes' to accept, 'no' to abort; anything else to view: ` after printing 007's `TRUST_HINT` lines, so the recorded `CertUntrusted` refuses it and the run still ends `Exited { CertUntrusted }` (013's flow unchanged). | Probes P1, P2, P13 | T22–T27 |
| D4 | "a prompt before the password was written" (§8b) | **Amended by _Plan fix_ F2: the scope is "a line whose first byte the stderr drain read before the gate was set" (KL13), not openconnect's write order.** Each partial stderr line records whether its first byte arrived before the Helper began writing the secret. `process::spawn` returns stdin as `GatedStdin` (ChildStdin + a shared `AtomicBool`); `write_secret` sets the flag (SeqCst) before its first byte, so the flag is set by construction before openconnect can read the password. A prompt whose line began earlier carries `before_secret: true` and is refused (D3). A prompt that reaches the machine while it is still `Starting` is refused too. | P6 | T13, T28 |
| D5 | How a Helper-side teardown ends in `Exited { UnexpectedPrompt / OtpTimeout }` | `Phase::Stopping` gains `exit: Option<(ExitReason, bool)>` (reason, was_connected). `Running` → `Stopping { exit: Some(..) }` with `Signal(Int)`, `SetTimer(Int)`; its `ChildExited` → `Exited { reason, at, was_connected }` instead of `Idle`; `Disconnect` waiters joining it still get `Disconnected`. Wire state while stopping: `Disconnecting`. | §9b 007 | T29, T30 |
| D6 | `ProvideOtp`'s success reply | `Reply::Connecting { profile_id }` ("state back to `Connecting`"); no new reply variant. The machine replies at once; the actor writes `code\n` in a spawned task (`process::write_answer`, then stdin is dropped) and drops the code. A write error logs `otp_write_failed` with the I/O error kind only. | KL10 | T31, T42 |
| D7 | When a password run's stdin closes (§9b 006) | Held by the actor after the password; dropped (closed) on the first of: the OTP answer written, the actor sending any teardown signal, the child reaped. A cookie run's stdin is dropped right after the cookie, as today. | | T43, T44 |
| D8 | The 60 s timer | Machine effects `SetOtpTimer` / `CancelOtpTimer`, input `OtpDeadline`; the actor's own `otp_timer` slot of `TunnelConfig::otp_wait` (`OTP_WAIT` = 60 s in production; a `#[cfg(test)]` field shortens it in actor tests; the machine tests feed `OtpDeadline` directly — "injected time"). No new hidden CLI flag. | | T29, T32, T45 |
| D9 | The label rule ("control characters stripped, cut to 80 chars"; §8b ANSI, NUL, RTL) | `OtpLabel` (core `ipc::otp`): from the line's first 1024 bytes, UTF-8 lossy; a CSI sequence (`ESC [` … final byte `0x40..=0x7E`) is dropped whole, `ESC` + its next char is dropped; then a **closed allow-list** keeps a char only when it is printable ASCII `0x20..=0x7E` or `char::is_alphanumeric()` (non-ASCII letters and digits); every other char (C0/C1 controls, NUL, DEL, bidi and zero-width format chars, symbols outside ASCII) is dropped; cut to 80 chars. Never empty (the line ended with `:`). `Deserialize` re-checks the same rule (≤ 80 chars, every char allowed, non-empty) or the reply is `Malformed`. `Debug` prints `OtpLabel([redacted; <n> chars])`. | KL3, KL11 | T03–T06 |
| D10 | The code rule ("1–64 bytes, printable ASCII, no space, CR, LF or NUL") | `OtpCode` (core `ipc::otp`): `SecretString`, 1..=64 bytes, every byte in `0x21..=0x7E` (the allow-list; space, CR, LF, NUL, DEL, non-ASCII fall outside it). `parse` and `Deserialize` are its only constructors; no `Clone`/`Display`; `Debug` = `OtpCode([REDACTED])`; `Serialize` writes the value (the Agent's frame). Refusals carry `OtpRule::{Empty, TooLong, NotAllowed}` with no part of the value. | | T01, T02 |
| D11 | Where the dialog's state lives | New OS-neutral module `ocui_core::otp_prompt` (`OtpState`, `OtpView`, `OtpMsg`, `OtpEffect`), like 012's `password_prompt`; the code buffer is 012's `PasswordBuffer` (zeroizing), edited through `SecretText`, shown unmasked. The countdown runs from the Agent's receipt of `OtpRequested` (`OTP_WAIT` − elapsed, rounded up to whole seconds, floor 0). | KL7 | T70–T79 |
| D12 | What `Cancel` sends | The controller sends the driver `DriverMsg::OtpCancelled` first, then spawns `Disconnect` (a fresh click id, not a pending menu click; no `UserDisconnect` to the driver — it would turn `GaveUp` into `Idle` — and no keeper `UserDisconnect`). | §2 policy row | T82, T90 |
| D13 | Reconnect policy rows | `Attempting{p}` + `AwaitingOtp{p}` → unchanged (paused: `Attempting` has no timer, `failures` unchanged); + `AwaitingOtp{q≠p}` → `Idle`; `Waiting`/`GaveUp` + `AwaitingOtp` → `Idle` (as `Connecting`); `Attempting{p, n}` + `Exited{p, OtpTimeout \| UnexpectedPrompt}` → `GaveUp(OtpNeeded, n)`; `Attempting{p, n}` + `OtpCancelled` → `GaveUp(OtpNeeded, n)` + `CancelAttempt(id)`; `start(OtpTimeout \| UnexpectedPrompt)` (a drop after `Connected`) → `GaveUp(OtpNeeded, 0)`; `OtpCancelled` in any other state → nothing. `GiveUpReason::OtpNeeded` text: `code needed`. | | T50–T55 |
| D14 | "the dialog text says the password or code was rejected" (§8) | New `Cause::CodeRejected` (text `The password or code was rejected — try again`). The menu model keeps `otp_seen: Option<ProfileId>` (set by `AwaitingOtp{p}`, cleared by a menu/prompt `Connect` and by `Connected`); each of 012's three `AskPassword(p, AuthFailed)` sources emits `CodeRejected` instead when `otp_seen == Some(p)`. The password prompt's own `Connecting(p)` phase sets a flag on `AwaitingOtp{p}` and reopens with `CodeRejected`. | | T56, T57 |
| D15 | §2 "Notifications (015)" and §9b "015's notice table" | **N/A — 015 is not merged** (no `Notifier`, no notice table in the code). Nothing built; a _Doc fixes_ row asks the orchestrator to move the line into 015's task doc. | KL9 | — |
| D16 | §4c "sleep while `AwaitingOtp` → 014's `Suspend` ends it" | **N/A — 014 is not merged** (no `Suspend`). Nothing built; _Doc fixes_ row for 014's doc. | KL9 | — |
| D17 | AC1 "the probe keeps it" | **N/A — 013's probe is not merged**; `args::build` has no probe mode. The cookie row is built and tested; _Doc fixes_ row notes it for 013. | KL9 | T07 |
| D18 | Password prompt (012) open in `Connecting(p)` when `OtpRequested{p}` arrives | Both stay: the password prompt keeps `Connecting…` (it still stores the password on `Connected`); the OTP dialog opens above it. `AwaitingOtp{p}` counts as its own `Connecting{p}` (seen). In `Editing`, `AwaitingOtp` closes it like `Connecting`. | | T58 |
| D19 | `OtpRequested` for a Profile the Agent doesn't list | The dialog opens with title `Code for unknown Profile` (the user can still answer or cancel). | | T71 |
| D20 | `HelperDown` while the dialog is open | `Editing`: stays open (a stream blip; the next subscription's states decide). `Sending`: closes. | | T75 |
| D21 | The fake openconnect reads stdin to EOF before `ready` (a password run's stdin now stays open) | The fake reads the **first line**, records `stdin`, writes `ready`; a reader thread keeps reading, rewrites `stdin` with every byte so far after each read and writes `stdin-eof` at EOF. New modes (closed list): `prompt` (prints `<tmp>/prompt-<i>` for i = 1.. to stderr without newline after `ready`; after each, waits for one more stdin line — recorded `answered-<i>` — or for the file `<tmp>/prompt-go-<i>`; records `prompted-<i>`), `prompt-early` (prompt 1 printed before reading stdin), `prompt-gate` (waits for `<tmp>/prompt-go-0` before prompt 1), `prompt-split` (each prompt in two writes, split at its middle byte). Existing assertions `stdin == "<secret>\n"` keep holding. | | T85, T86 |

## Architecture & Design

### Core (OS-neutral, `ocui-core`)

- `ipc::otp` (new): `OtpCode`, `OtpRule`, `OtpLabel`, `OTP_CODE_MAX = 64`, `OTP_LABEL_MAX = 80`,
  `LABEL_SOURCE_MAX = 1024`. Re-exported from `ipc`.
- `ipc::message`: `KNOWN_REQUESTS` gains `ProvideOtp` (7 names); `Kind::ProvideOtp`;
  `ProvideOtpBody { code: OtpCode }` with `deny_unknown_fields`; `Request::ProvideOtp { code }`;
  `Reply::OtpRequested { profile_id, label }`. `PROTOCOL_VERSION` stays 2 (unreleased v2).
- `ipc::session`: `Ready` + `ProvideOtp` → `Step::Tunnel(TunnelCommand::ProvideOtp { code })`;
  `AwaitHello` + `ProvideOtp` → `OutOfOrder`, close; `Subscribed` + it → `Malformed`, close (existing rows).
- `ipc::tunnel`: `TunnelState::AwaitingOtp { profile_id }`; `ExitReason::{UnexpectedPrompt, OtpTimeout}`;
  `TunnelError::NotAwaitingOtp`.
- `ipc::secret`: `Secret::auth(&self) -> AuthInput` (exhaustive, in-crate), used by the actor and `start`.
- `openconnect::args`: `--non-inter` only in the `AuthInput::Cookie` arm (exhaustive match).
- `openconnect::prompt` (new): `PromptTracker` — per stderr line: `len`, the first
  `LABEL_SOURCE_MAX` bytes (zeroized on reset), the last two bytes, `before_secret`. API:
  `feed(bytes, secret_started)`, `armed() -> bool` (a partial line of ≥ 1 byte whose last byte is
  `:` or whose last two bytes are `: `), `take() -> Option<Prompt>` (builds the label, resets).
  `PROMPT_STALL = 500 ms`.
- `openconnect::parser`: `Signal::Prompt(Prompt)` where `Prompt { label: OtpLabel, before_secret: bool }`
  (`Debug` redacted, kind `Prompt`). `OutputParser` for `Stream::Stderr` owns a `PromptTracker`;
  `feed_gated(bytes, secret_started)`, `prompt_armed()`, `take_prompt() -> Option<Signal>`
  (also drops the `LineReader`'s pending partial line, so the output after the answer starts a
  new line). `Stream::Stdout` parsers never arm.
- `tunnel` (machine): `Input::Connect { ticket, profile_id, auth }`, `Input::ProvideOtp { ticket }`,
  `Input::OtpDeadline`; `Effect::RequestOtp { profile_id, label }`, `Effect::WriteOtp`,
  `Effect::SetOtpTimer`, `Effect::CancelOtpTimer`; `Phase::Starting { .., auth, prompted }`,
  `Phase::Running { .., auth, otp: Otp::{None, Awaiting, Answered} }`, `Phase::Stopping { .., exit }`.
  Transition rows (added; every other pair keeps today's row):

  | phase | input | next | effects |
  | --- | --- | --- | --- |
  | `Running{Password, otp None, failure None, link None}` | `Prompt{label, before_secret: false}` | `Running{otp Awaiting}` → wire `AwaitingOtp` | `RequestOtp{p, label}`, `SetOtpTimer`, `Publish` |
  | `Running` (any other cell) | `Prompt{..}` | `Stopping{Int, exit: (failure or UnexpectedPrompt, link.is_some())}` | `CancelOtpTimer` (when Awaiting), `Signal(Int)`, `SetTimer(Int)`, `Publish(Disconnecting)` |
  | `Starting` | `Prompt{..}` | `Starting{prompted: true}` | — |
  | `Starting{prompted}` | `StartFinished(Started)` | `Stopping{Int, exit: (UnexpectedPrompt, false)}` (waiters/shutdown as today) | `Reply Connecting`, `Signal(Int)`, `SetTimer(Int)` |
  | `Stopping`, `Idle`, `Exited` | `Prompt{..}` | unchanged, `ignored_signals + 1` | — |
  | `Running{Awaiting}` | `ProvideOtp{t}` | `Running{Answered}` → wire `Connecting` | `CancelOtpTimer`, `WriteOtp`, `Reply(t, Connecting{p})`, `Publish` |
  | every other phase / otp | `ProvideOtp{t}` | unchanged | `Reply(t, Refused{NotAwaitingOtp})` |
  | `Running{Awaiting}` | `OtpDeadline` | `Stopping{Int, exit: (OtpTimeout, link.is_some())}` | `Signal(Int)`, `SetTimer(Int)`, `Publish` |
  | every other | `OtpDeadline` | unchanged | — |
  | `Running{Awaiting}` | `Disconnect`, `Shutdown`, `ChildExited` | today's row | `CancelOtpTimer` first |
  | `Stopping{exit: Some((r, w))}` | `ChildExited{at}` | `Exited{r, at, w}` | `CancelTimer`, waiters `Disconnected`, `ShutdownDone` if shutdown |

  Wire state: `Running{otp Awaiting}` → `AwaitingOtp{p}` (before the address rule).
- `reconnect`: `Input::OtpCancelled`; `GiveUpReason::OtpNeeded`; rows of D13 (exhaustive
  `ExitReason` arms, no `_`).
- `ui_model`: `AwaitingOtp{p}` behaves as `Connecting{p}` for `active`, `tunnel_up`, `busy`,
  `is_fresh` (Connect of `p`), the user attempt's `connecting_seen`; status row
  `Waiting for code — <name>` (`… — unknown Profile`), icon `Connecting`, frame A, placed before
  the reconnect rows; `otp_seen` (D14); `Effect::CancelOtp(ProfileId, ClickId)` from
  `UiModel::otp_cancel(p)` (fresh click id, no pending). `reason_text`: `UnexpectedPrompt` →
  `server asked for more than a code`, `OtpTimeout` → `code timed out`.
- `password_prompt`: `Cause::CodeRejected` + `FAILED_CODE_TEXT`; rows of D18.
- `otp_prompt` (new): phases hidden / `Editing { profile_id, name, label, buffer, error,
  opened_at, focus }` / `Sending { profile_id }`. Transitions (closed):

  | phase | input | next | effects |
  | --- | --- | --- | --- |
  | any | `on_requested(p, name?, label, now)` | `Editing` (fresh buffer, new focus id) | `Show` |
  | `Editing` | `Connect`, `OtpCode::parse` refuses | unchanged, inline error | — |
  | `Editing(p)` | `Connect`, valid | `Sending(p)`, buffer cleared | `Send{p, code}` |
  | `Editing(p)` | `Cancel`, `CloseRequested`, window failed | hidden | `Close`, `Cancel{p}` |
  | `Sending` | `CloseRequested` | hidden | `Close` |
  | `Sending` | `Cancel` / `Connect` | unchanged | — |
  | `Sending` | `on_sent(any outcome)` | hidden | `Close` |
  | `Editing(p)` / `Sending(p)` | state `AwaitingOtp{p}` | unchanged | — |
  | `Editing` / `Sending` | any other state | hidden | `Close` |
  | `Editing` | Helper down | unchanged | — |
  | `Sending` | Helper down | hidden | `Close` |
  | open | Profiles changed | name updated (gone → `unknown Profile`) | — |
  | open | Agent quits | hidden (buffer zeroized) | — |

  View: title `Code for <name>`, hint `The server asks: "<label>"`, field (editable only in
  `Editing`), `<s> s left`, error text, `Connect` (enabled in `Editing` with a non-empty buffer),
  `Cancel` (enabled in `Editing`), `focus`. `next_deadline(now)` = the next whole-second step
  while open.

### Helper (`crates/helper`)

- `platform/process.rs`: `GatedStdin`; `spawn` returns it; the stderr drain takes the gate:
  `drain(from, stream, mode, tx, gate)` selects between `read` and a `PROMPT_STALL` sleep that is
  armed only while `parser.prompt_armed()` and reset on every read (§10); on expiry it sends
  `take_prompt()`. `write_secret(&mut GatedStdin, &Secret)` (sets the gate, writes, flushes; no
  close); `write_answer(GatedStdin, OtpCode)` (writes `code\n`, flushes, drops both).
- `tunnel/start.rs`: `StartOutcome::Started(child, signals, Option<GatedStdin>)` — `Some` for a
  password run, dropped for a cookie run.
- `tunnel/mod.rs` (actor, one tokio task): holds `stdin: Option<GatedStdin>`,
  `otp_code: Option<OtpCode>` (parked like the `Connect` secret, dropped right after the
  machine step), `otp_timer`; `StreamEvent` broadcast; `TunnelCommand::ProvideOtp`; drops `stdin`
  on `Effect::Signal(_)` and on reap; `Effect::WriteOtp` spawns `write_answer`. Logs (kinds and ids
  only): `otp_requested`, `otp_provided`, `otp_timeout`, `unexpected_prompt`, `otp_write_failed`.
- `server/connection.rs`: `serve_subscriber` maps `StreamEvent::OtpRequested` → `Reply::OtpRequested`;
  `log_reply` arm (no label).

### Agent (`crates/agent`)

- `runtime/helper_client.rs`: `Step::Otp` for `Reply::OtpRequested` → `UiMsg::OtpRequested
  { profile_id, label }`; `TunnelState::AwaitingOtp` passes through `State`.
- `runtime/otp.rs` (new): `otp_task(socket, code, result)` — encodes `ProvideOtp` with
  `encode_zeroizing` before the socket opens, `helper_client::command_frame`, maps the reply
  (closed: `Connecting` → `Sent`; `Refused{NotAwaitingOtp}` → `NotAwaiting`; anything else and
  every `ClientError` → `Failed`) and sends `UiMsg::OtpSent(outcome)` exactly once (drop → `Failed`).
- `runtime/mod.rs` `UiMsg`: `OtpRequested { profile_id, label }`, `Otp(OtpMsg)`, `OtpSent(OtpOutcome)`.
- `runtime/reconnect.rs`: `DriverMsg::OtpCancelled` → `Input::OtpCancelled`; `state_profile` arm.
- `runtime/cookies.rs`: `keeper_msg` arms (`AwaitingOtp` / `OtpRequested` → `None`).
- `ui/controller.rs`: owns `OtpState` + `otp_wish`; `UiMsg::OtpRequested` → `otp.on_requested`;
  states, Helper down, Profiles, Quit reach it; `OtpEffect::Send` → `spawn_traced(otp_task)` on the
  runtime (never on the main thread); `OtpEffect::Cancel` → `drive(OtpCancelled)` then
  `model.otp_cancel(p)` → `Effect::CancelOtp` → `disconnect_task`; `next_deadline` includes the
  dialog's.
- `ui/otp_view.rs` (new): egui view (keys rule as 012's: plain Return = `Connect`, Escape =
  `Cancel`, taken before widgets); AccessKit labels `Code` (field, `Role::TextInput`), the hint
  label, `Connect`, `Cancel`; focus in the field once per `focus` value; undo cleared per frame.
- `ui/tray.rs`: a third window slot `otp_window` (380×200, not resizable, always on top), opened
  / focused / closed from `take_otp_wish()`; `otp_window_failed()` on error.

### Threads

Drains and the stall timer: Helper tokio tasks. Machine + actor: one Helper tokio task. Dialog
state and view: the Agent's main thread; `ProvideOtp` and the cancel's `Disconnect`: Agent
runtime workers. IPC messages added: `ProvideOtp { code }`, `OtpRequested { profile_id, label }`,
state `AwaitingOtp`, reasons `UnexpectedPrompt` / `OtpTimeout`, refusal `NotAwaitingOtp`.

## Guards

| guard | mechanism | invariant | threat line | closed allow-list | default branch → refusal (test) |
| --- | --- | --- | --- | --- | --- |
| G1 prompt acceptance | exhaustive `match` on (phase, input) in `Machine::transition`; one accepting arm, which also requires `PromptKind::Code` (_Plan fix_ F1: G1a, G1b) | the code prompt is the first prompt of a password run, after the secret write began, with no failure signal and no address | protects: the code (or a `yes`) sent to the certificate question, a second field, a pre-password field, a cookie run's prompt; not: a gateway whose first extra field is not a code (KL1, its label is shown) | the one cell of D3 | any other cell → teardown `Exited{failure or UnexpectedPrompt}` / ignored when no child; T22–T28 loop every phase × prompt shape incl. a `Prompt` built in the test |
| G2 label filter | char allow-list in `OtpLabel::from_line` (by construction: the only constructor besides the checking `Deserialize`) | every label char is printable ASCII or alphanumeric; ≤ 80 chars | protects: ANSI/bidi/NUL/control spoofing in the dialog, oversize; not: misleading wording (KL3) | `0x20..=0x7E`, `char::is_alphanumeric` | everything else dropped; T04 proptest over arbitrary chars and over chars generated in the test; T05 decode refusal |
| G3 code rule | `OtpCode::parse` byte allow-list; `Deserialize` calls it | 1..=64 bytes in `0x21..=0x7E` | protects: CR/LF/NUL injection into openconnect's stdin (answering a further field), oversize; not: a wrong code (gateway rejects) | `0x21..=0x7E` | any other byte or length → `OtpRule`, frame `Malformed`, nothing written; T01, T02 (proptest), T15 |
| G4 `ProvideOtp` state gate | machine arm `Running{otp Awaiting}` only | a code is written at most once per run, only while asked | protects: unsolicited, repeated, late codes; not: — | `Running{Awaiting}` | every other phase/otp → `Refused{NotAwaitingOtp}`, no `WriteOtp`; T31 over every phase |
| G5 request decode | `deny_unknown_fields` body, `KNOWN_REQUESTS`, `ServerSession` table | `ProvideOtp` carries exactly one valid `code` and only after `Hello` | protects: smuggled `field`/`stdin`/`path` keys, pre-auth use; not: — | `{"type":"ProvideOtp","code":<valid>}` | extra/missing/duplicate field, bad code → `Malformed`; before `Hello` → `OutOfOrder`; T15, T16, T46 |
| G6 policy exit arms | exhaustive `match ExitReason` (no `_`) in `start` and `Attempting` | OTP endings never count as a failure or retry | protects: retry loops hammering the gateway with stale OTP prompts | the D13 rows | a new reason fails to compile; T50–T55 |
| G7 argv | exhaustive `match AuthInput` | `--non-inter` absent only for `Password` | protects: a cookie run waiting on stdin; not: 013's probe (not merged) | `Password` → no flag; `Cookie` → flag | T07 loops `AuthInput::ALL` |
| G8 dialog message filter | exhaustive `match (phase, OtpMsg)` | at most one `Send` per open; nothing in `Sending` | protects: double submit, edit while sending | the table rows | unlisted pairs → no effect; T72, T73 |

## Test Table

`status`: `planned` until the build runs them. Paths: `args` = `crates/core/src/openconnect/args.rs`;
`prompt` = `crates/core/src/openconnect/prompt.rs`; `otp` = `crates/core/src/ipc/otp.rs`;
`msg` = `crates/core/src/ipc/message.rs`; `sess` = `crates/core/src/ipc/session.rs`;
`mach` = `crates/core/src/tunnel_otp_tests.rs` (new, `#[path]` from `tunnel.rs`);
`pol` = `crates/core/src/reconnect/otp_tests.rs`; `uim` = `crates/core/src/ui_model/otp_tests.rs`;
`pp` = `crates/core/src/password_prompt/tests.rs`; `otpm` = `crates/core/src/otp_prompt/tests.rs`;
`proc` = `crates/helper/src/platform/process.rs` tests; `actor` = `crates/helper/src/tunnel/otp_tests.rs`;
`e2e` = `crates/helper/tests/otp_e2e.rs`; `fake` = `crates/test-support/tests/fake_bin.rs`;
`hc` = `crates/agent/src/runtime/helper_client_tests.rs`; `rt` = `crates/agent/src/runtime/otp.rs` tests;
`view` = `crates/agent/src/ui/otp_view.rs` kittest; `flow` = `crates/agent/tests/otp_flow.rs`;
`rflow` = `crates/agent/tests/reconnect_flow.rs`; `omt` = `crates/agent/tests/off_main_thread.rs`.
Planted values: code `PLANTED-otp-018`, label `PLANTED-label-018:`, password `PLANTED-pw-018`.

| source | test | red / green assertions | status |
| --- | --- | --- | --- |
| §2 code rule, AC4, §13 l4, G3 | T01 `otp::code_rule_rows` | ok: `1`, 64×`a`, `!~`, `123456`; refused with rule: `""` Empty, 65×`a` TooLong, `12 34`, `12\r`, `12\n`, `12\0`, `12\x7f`, `12é`, `\t1` NotAllowed; `Debug` = `OtpCode([REDACTED])` for a planted code | planned |
| G3 | T02 `otp::proptest_code_rule` | any `String`: `parse` ok ⇔ 1..=64 bytes all in `0x21..=0x7E`; a refusal's `Debug`/`Display` holds no input byte run ≥ 4 | planned |
| §2 label, §8 l1, §8b G1 shapes, §13 l6 | T03 `otp::label_shapes` | `Verification code: ` → same; 10 KiB of `a` + `:` → 80 `a`; `\x1b[31mCode:\x1b[0m ` → `Code: `; `Co\0de:` → `Code:`; `\u{202E}edoC:` → `edoC:`; `\u{200B}Code:` → `Code:`; C1 `\u{9b}31mCode:` → `31mCode:`; `Bestätigungscode:` kept; `"x":` keeps quotes; all ≤ 80 chars | planned |
| G2 | T04 `otp::proptest_label_allow_list` | arbitrary bytes and arbitrary `char`s (generated in the test) ending in `:` → every output char printable ASCII or alphanumeric, ≤ 80 chars, non-empty | planned |
| G2 boundary | T05 `otp::label_decode_rechecks` | decode `Reply::OtpRequested` with label of 80 chars ok, 81 chars / `\u{202E}` / `\x1b` / empty → `Malformed` | planned |
| AC9 (label) | T06 `otp::label_debug_redacted` | `Debug` of label, `Reply::OtpRequested`, `Signal::Prompt`, `Effect::RequestOtp` holds no planted label text, holds the char count | planned |
| AC1, §13 l1, §9b 005, G7 | T07 `args::non_inter_per_auth` (extends `every_field_combination_matches_the_token_list`) | every field combination: `Password` argv has no `--non-inter`, `Cookie` argv has it exactly once at today's position; the closed-list check still passes | planned |
| §2 stall rule, §8 l3 | T10 `prompt::armed_rows` | armed: `Code:`, `Code: `; not: `Code`, `Code:  `, `Code:\n`, `Banner:\n` then nothing, empty; after `take()` not armed; a stdout `OutputParser` never armed | planned |
| §8 l2 | T11 `prompt::two_reads_one_line` | feed `Verification ` then `code: ` → armed once, label `Verification code: ` | planned |
| §8b 10 KiB | T12 `prompt::long_line_still_detected` | 10 KiB partial ending `: ` (past `MAX_LINE`) → armed, label 80 chars; the line after `take()` parses `Configured as 10.0.0.5` as `Connected` | planned |
| D4 | T13 `prompt::before_secret_flag` | first byte fed with `secret_started = false` → `before_secret: true` even if later bytes come after the gate; a line begun after → `false` | planned |
| AC2 timing, §8 l2, §10 | T14 `proc::drain_stall_timer` (paused tokio time, duplex reader) | `Code: ` + 499 ms → no signal; +1 ms → one `Prompt`; bytes at 400 ms reset the timer (fires 500 ms after the last byte); `Banner:\n` + 10 s → none; two writes → one prompt; nothing after the prompt → no second | planned |
| AC4, G3, G5 | T15 `msg::provide_otp_decode` | `{"type":"ProvideOtp","code":"123456"}` ok; each T01 refused code, missing `code`, `"code":1`, extra `field`/`stdin`, duplicate `code`, `type` not first → `Malformed`; `KNOWN_REQUESTS` has 7 names; refusal frame holds no code bytes | planned |
| G5 | T16 `sess::provide_otp_rows` | `AwaitHello`+ProvideOtp → `OutOfOrder` close; `Ready` → `Tunnel(ProvideOtp)`; `Subscribed` → `Malformed` close | planned |
| wire shapes | T17 `msg::otp_wire_shapes` | `ProvideOtp`, `OtpRequested`, `AwaitingOtp`, `NotAwaitingOtp`, `UnexpectedPrompt`, `OtpTimeout` encode to their documented JSON; proptest round trip of the new replies | planned |
| AC2 (one), D1 | T20 `mach::first_prompt_requests` | `Connect(Password)`→`Started`→`Prompt` = `[RequestOtp{p,label}, SetOtpTimer, Publish(AwaitingOtp{p})]` | planned |
| D1 | T21 `mach::status_reports_awaiting` | `Status` in Awaiting → `AwaitingOtp{p}` | planned |
| AC6, §13 l2, §8b, P3 | T22 `mach::second_prompt_while_awaiting` | → `Stopping{exit UnexpectedPrompt}`, `[CancelOtpTimer, Signal(Int), SetTimer(Int), Publish(Disconnecting)]`, no `WriteOtp`; child exit → `Exited{UnexpectedPrompt}` | planned |
| KL1, P4 | T23 `mach::prompt_after_answer` | Answered + `Prompt` → teardown `UnexpectedPrompt` | planned |
| AC6 cookie, §8b, P5 | T24 `mach::prompt_in_cookie_run` | `Connect(Cookie)` + `Prompt` → teardown `UnexpectedPrompt`, no `RequestOtp` | planned |
| D3, P1, P2 | T25 `mach::prompt_after_failure_keeps_reason` | for each failure signal (`AuthFailed`, `CertUntrusted`, `CertMismatch`, `CookieRejected`) then `Prompt` → no `RequestOtp`, `Exited{that reason}` | planned |
| D3, P13 | T26 `mach::prompt_after_connected` | `Connected` + `Prompt` → `Exited{UnexpectedPrompt, was_connected: true}` | planned |
| G1 (default refuses) | T27 `mach::every_phase_prompt_pair` | table over every phase × {Prompt(before false), Prompt(before true), Prompt with a label built in the test}: only the D3 cell yields `RequestOtp` | planned |
| §8b before-password, D4, P6 | T28 `mach::prompt_before_secret` | `Prompt{before_secret: true}` in the accepting cell → teardown; `Prompt` in `Starting` → after `Started`: `Stopping{UnexpectedPrompt}` + `Reply Connecting` | planned |
| AC5, §13 l5 | T29 `mach::otp_deadline_times_out` | Awaiting + `OtpDeadline` → teardown, exit → `Exited{OtpTimeout, at}`; stale `OtpDeadline` in every other phase → no effect | planned |
| D5 | T30 `mach::self_teardown_with_waiters_and_shutdown` | `Disconnect` / `Shutdown` during a self-teardown → `Disconnected` reply / `ShutdownDone`, end `Exited{reason}` | planned |
| AC3, §13 l3, G4 | T31 `mach::provide_otp_only_when_awaiting` | Awaiting → `[CancelOtpTimer, WriteOtp, Reply(Connecting{p}), Publish(Connecting)]`; every other phase/otp (Idle, Starting, Running None/Answered, Stopping, Exited) → `Refused{NotAwaitingOtp}`, no `WriteOtp`; twice → second refused | planned |
| §8 race, P7 | T32 `mach::race_both_orders` | `OtpDeadline` then `ProvideOtp` → refused; `ProvideOtp` then `OtpDeadline` → ignored, no teardown | planned |
| invariant | T33 `mach::proptest_otp_sequences` | random input sequences: ≤ 1 `RequestOtp` and ≤ 1 `WriteOtp` per `Connect`; `WriteOtp` only right after a `RequestOtp` with no teardown between; `Publish` iff wire state changed (007's property kept) | planned |
| AC2, §13 l2 | T40 `actor::one_prompt_one_event_within_1s` | fake `prompt` + `prompt-gate`; t0, create `prompt-go-0`; exactly one `OtpRequested{p, "Verification code: "}` with t1 − t0 < 1 s, then `StateChanged(AwaitingOtp)`; nothing written beyond `PW\n` | planned |
| AC2 none | T41 `actor::no_prompt_no_event` | fake prints `Please wait:\n` then `Configured as 10.0.0.5` on stderr → events Connecting, Connected; zero `OtpRequested` | planned |
| AC3 | T42 `actor::provide_otp_writes_code_line` | after T40's event, `ProvideOtp(PLANTED-otp-018)` → `Connecting{p}`; record `stdin == "PW\nPLANTED-otp-018\n"`, `stdin-eof` present; state Connecting then (fake output) Connected | planned |
| D7, §9b 006 | T43 `actor::password_stdin_open_until_answer_or_teardown` | password run without prompt: no `stdin-eof` while running; after `Disconnect` → `stdin-eof`; cookie run → `stdin-eof` right after the cookie | planned |
| AC3 out | T44 `actor::provide_otp_outside_awaiting` | Idle, Connecting, Connected, after answer → `Refused{NotAwaitingOtp}`, `stdin` unchanged | planned |
| AC5, §13 l5 | T45 `actor::otp_timeout_tears_down` | `otp_wait` = 300 ms: no `ProvideOtp` → `Disconnecting`, `Exited{OtpTimeout}`; child got SIGINT; one `OtpRequested` in total | planned |
| AC6, §13 l2, P3 | T46 `actor::second_prompt_unexpected` | two prompts, `prompt-go-1` created (unanswered) → `Exited{UnexpectedPrompt}`; stdin `PW\n` only; after-answer variant → stdin `PW\ncode\n` only | planned |
| AC6 cookie, P5 | T47 `actor::cookie_run_prompt_unexpected` | cookie run with `prompt` → `Exited{UnexpectedPrompt}`, argv has `--non-inter` | planned |
| P1 | T48 `actor::cert_question_never_answered` | stderr `TRUST_HINT`, `    --servercert <pin>`, then prompt `Enter 'yes' to accept, 'no' to abort; anything else to view: ` → no `OtpRequested`, `Exited{CertUntrusted{pin}}`, stdin `PW\n` | planned |
| P6, §8b | T49 `actor::prompt_before_password_refused` | `prompt-early` + `before_stdin` hook holding the write until `prompted-1` exists and 600 ms passed → `Exited{UnexpectedPrompt}`, no `OtpRequested` | planned |
| §8b label shapes, §13 l6 | T49b `actor::hostile_labels_filtered` | each of 10 KiB / ANSI / NUL / RTL label files → the event's label equals T03's expected value | planned |
| §8 race, P7, P8, concurrency | T49c `actor::two_overlapping_provide_otp` | two `TunnelHandle::call(ProvideOtp)` from two tasks released together by a `Barrier` → exactly one `Connecting`, one `Refused{NotAwaitingOtp}`; stdin holds the code once | planned |
| §8 race | T49d `actor::late_provide_otp_after_timeout` | `otp_wait` 300 ms; `ProvideOtp` sent after `Disconnecting` observed → `NotAwaitingOtp`, nothing written | planned |
| P14–P17 | T49e `actor::awaiting_otp_exits` | Disconnect while Awaiting → `Idle`, no later `OtpTimeout`; Shutdown → done; child exits on its own → `Exited{Exited{code}}` | planned |
| AC9, §8b G3, §13 l8 | T49f `actor::planted_code_and_label_not_logged` | `capture_logs()` over T42/T46 flows holds neither planted code nor label; `Debug` of `TunnelCommand::ProvideOtp`, `Envelope` redacted; every non-`ProvideOtp` frame (stream, replies) lacks the code | planned |
| G5, invariant _Helper command set_ | T46e `e2e::provide_otp_hostile_frames` | through the Helper binary: before `Hello` → `OutOfOrder`+EOF; extra `field`/`stdin` → `Malformed`+EOF; each bad code → `Malformed`+EOF; oversize frame → `FrameTooLarge`; `Hello{3}` → `UnsupportedVersion`; wrong peer (`--allowed-uid` other) → `PeerRejected` before read; in each case the fake's stdin unchanged | planned |
| AC2/AC3 full app | T47e `e2e::otp_round_trip` | Helper binary + fake: subscribe, connect, `OtpRequested` frame, `ProvideOtp` → `Connecting`, stdin record, `Connected` | planned |
| AC8, §13 l7, D13 | T50 `pol::awaiting_pauses_attempt` | `Attempting{p, n, sent}` + `AwaitingOtp{p}` → state unchanged, `failures` unchanged, `deadline() == None` | planned |
| AC8 | T51 `pol::otp_endings_give_up` | `Attempting{p,n}` + `Exited{p, OtpTimeout}` / `UnexpectedPrompt` → `GaveUp(OtpNeeded, n)`; `OtpCancelled` → `GaveUp(OtpNeeded, n)` + `CancelAttempt(id)` | planned |
| D13 | T52 `pol::awaiting_other_rows` | Waiting/GaveUp + AwaitingOtp → Idle; Attempting{p} + AwaitingOtp{q} → Idle; Idle + AwaitingOtp → nothing; `OtpCancelled` in Idle/Waiting/GaveUp → nothing | planned |
| D13 | T53 `pol::drop_with_otp_reason` | Idle + `Exited{p, OtpTimeout, was_connected: true}` → `GaveUp(OtpNeeded, 0)` | planned |
| D13 text | T54 `pol::otp_needed_text` | `OtpNeeded.text() == "code needed"`, kind `OtpNeeded` | planned |
| AC8 full | T55 `rflow::policy_attempt_pauses_on_otp` | real driver + fake Helper: drop → attempt sent → `OtpRequested` + `AwaitingOtp` → no second attempt and view `Attempting` for 3 backoff units; dialog Cancel → `GaveUp{OtpNeeded}` view, `Disconnect` frame recorded, no `UserDisconnect` effect (view not Idle) | planned |
| §8 OTP rejected, D14 | T56 `uim::code_rejected_cause` | user connect → Connecting → AwaitingOtp{p} → Connecting → `Exited{p, AuthFailed}` → `AskPassword(p, CodeRejected)`; without AwaitingOtp → `AuthFailed`; reconnect `GaveUp{AuthFailed}` after AwaitingOtp → `CodeRejected` | planned |
| D14 | T57 `pp::code_rejected_text_and_reopen` | `open(p, CodeRejected)` → view text `The password or code was rejected — try again`; `Connecting(p)` + AwaitingOtp{p} + `Exited{p, AuthFailed}` → reopened with that text | planned |
| D18 | T58 `pp::awaiting_otp_rows` | `Editing` + AwaitingOtp → Close; `Connecting(p)` + AwaitingOtp{p} → seen, stays; AwaitingOtp{q} → Close | planned |
| §4c status line | T59 `uim::awaiting_status_and_items` | AwaitingOtp{p} → status `Waiting for code — Work` (unknown → `… — unknown Profile`), icon `Connecting`, item `Disconnect Work` checked/enabled; status wins over reconnect `Attempting`; is fresh for `Connect(p)` | planned |
| AC9 label not in menu | T60 `uim::label_never_in_menu` | after `OtpRequested` with planted label, no `View` item or status contains it; `reason_text` for the two new reasons | planned |
| AC7, §13 l9 | T70 `otpm::open_texts` | `on_requested(Work, "Verification code: ")` → `[Show]`; title `Code for Work`, hint `The server asks: "Verification code: "`, `60 s left`, Connect disabled while empty | planned |
| D19 | T71 `otpm::unknown_profile_title` | unknown → `Code for unknown Profile` | planned |
| AC7 | T72 `otpm::connect_and_cancel` | valid code → `[Send{p, code}]` once (a second `Connect` in `Sending` → nothing); `Cancel` → `[Close, Cancel{p}]`; invalid code → inline error per `OtpRule`, no effect | planned |
| G8 | T73 `otpm::every_phase_msg_pair` | table over phases × `OtpMsg`, only the listed rows act | planned |
| countdown | T74 `otpm::countdown_and_deadline` | at +0 `60 s left`, +0.5 s `60`, +1 s `59`, +59.5 s `1`, +61 s `0 s left`; `next_deadline` = next whole second | planned |
| D20 | T75 `otpm::state_and_helper_rows` | AwaitingOtp{p} keeps; Connecting/Disconnecting/Exited/Idle/other Profile → Close; Helper down: Editing keeps, Sending closes; `on_sent` closes | planned |
| AC9 | T76 `otpm::debug_redacted` | `Debug` of `OtpState`, `OtpView`, `OtpEffect::Send` holds no planted code or label | planned |
| §4c keys, a11y, §13 l10 | T77 `view::labels_focus_keys` | field labelled `Code` (`Role::TextInput`, not password), hint label present, buttons labelled; focus starts in the field; plain Return → one `Connect`, Escape → one `Cancel` per focus target; in `Sending` keys send nothing | planned |
| one instance | T78 `otpm::second_request_reuses` | a second `on_requested` while open → same dialog, fresh buffer, new focus, `[Show]` | planned |
| glyphs | T79 `view::fixed_texts_have_glyphs` | titles, hint with an ASCII label, countdown, every `OtpRule` text render | planned |
| AC7 full | T80 `flow::dialog_on_request_and_send` | fake Helper pushes `OtpRequested` → `controller.otp_view()` open; type `PLANTED-otp-018`, `Connect` → fake records one `ProvideOtp` frame with body `{"type":"ProvideOtp","code":"PLANTED-otp-018"}`; reply `Connecting` → dialog closed | planned |
| AC7 cancel, D12 | T82 `flow::cancel_sends_disconnect` | `Cancel` → one `Disconnect` frame, no `ProvideOtp`, the dialog closed, the menu not frozen | planned |
| AC9 Agent | T83 `flow::planted_code_and_label_absent` | `capture_logs()`, every non-`ProvideOtp` frame the fake recorded, `Debug` of every `UiMsg` sent → no planted code; logs → no planted label | planned |
| §13 l10 UI thread | T84 `omt::provide_otp_runs_off_main` | the fake Helper holds the `ProvideOtp` reply; `controller.handle` returns within 100 ms; the frame was written from an `agent-runtime` thread; `connect_stream` panics on the main thread in debug (existing guard) | planned |
| D21 | T85 `fake::stdin_first_line_then_rest` | fake run: `ready` after the first line; later lines appended; `stdin-eof` at close | planned |
| D21 | T86 `fake::prompt_modes` | `prompt`, `prompt-early`, `prompt-gate`, `prompt-split` print the files' bytes on stderr in the documented order and records | planned |
| §13 l9 core | — | covered by T10–T33, T50–T60, T70–T76 (all in `ocui-core`) | planned |
| AC1 probe, §4c sleep, §2 notifications, §9b 013/014/015 | — | N/A — 013, 014, 015 are not merged (D15–D17, KL9) | N/A — not merged |
| §9b 016 `make it` | — | N/A — out of scope per §9b (P2 integration pass) | N/A — out of scope |
| §13 _Roles_ | — | N/A — one user; the peer check is unchanged and covered by T46e | N/A — single user |
| §13 _External failure_ | T49e, T49d, T84 | child exits, Helper slow, write after reap (KL10) → clean outcome, no partial state | planned |

## Threat & Probe Matrix

| # | probe | expected | test |
| --- | --- | --- | --- |
| P1 | untrusted certificate: hint + `--servercert` line + the yes/no question | no dialog; `Exited{CertUntrusted}`; nothing written after the password | T25, T48 |
| P2 | `Login failed` then a `Password:` re-prompt | `Exited{AuthFailed}` → 012's prompt | T25, T56 |
| P3 | second prompt while the first is unanswered | teardown `UnexpectedPrompt`, nothing written | T22, T46 |
| P4 | second prompt after the answer | teardown; stdin holds one code | T23, T46 |
| P5 | prompt in a cookie run | teardown `UnexpectedPrompt` | T24, T47 |
| P6 | prompt begun before the password write | teardown `UnexpectedPrompt` | T28, T49 |
| P7 | `ProvideOtp` racing the 60 s deadline | whichever the actor takes first wins; late → `NotAwaitingOtp` | T32, T49d |
| P8 | two `ProvideOtp` overlapping on two connections | one written, one refused | T49c |
| P9 | `ProvideOtp` before `Hello`, in a Subscribe stream, extra fields, bad codes, oversize, unknown version, wrong peer | refused, nothing written | T15, T16, T46e |
| P10 | hostile labels (10 KiB, ANSI, NUL, RTL, ZW, C1, quotes) | filtered by the allow-list | T03, T04, T49b |
| P11 | planted code in logs, `Debug`, errors, other frames | absent | T01, T49f, T76, T83 |
| P12 | label in logs or the menu | absent | T06, T49f, T60, T83 |
| P13 | prompt after `Connected` | teardown `UnexpectedPrompt`, `was_connected: true`; policy `GaveUp(OtpNeeded)` | T26, T53 |
| P14 | `Disconnect` / Cancel during `AwaitingOtp` | `Idle`; no stale timeout | T49e, T82 |
| P15 | Helper shutdown during `AwaitingOtp` | teardown, shutdown completes | T30, T49e |
| P16 | openconnect exits while awaiting | `Exited{Exited}`, timer cancelled | T49e |
| P17 | `ProvideOtp` after the child was reaped (drain grace) | reply `Connecting`, nothing written, `otp_write_failed`/skipped logged by kind, then `Exited` | T49e (KL10) |
| P18 | stall boundary 499 / 500 ms; reset on each byte | exact | T14 |
| P19 | a policy attempt meets the prompt | paused, no failure counted; Cancel/timeout → `GaveUp(OtpNeeded)` | T50, T51, T55 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `Machine` phases `Idle`/`Starting`/`Running`/`Stopping`/`Exited` | receive `Prompt`, `ProvideOtp`, `OtpDeadline` | yes, every pair | T27, T29, T31 |
| teardown starters: `Disconnect`, `Shutdown`, new self-teardown | enter `Stopping` | yes; `exit` joins waiters / shutdown | T30 |
| writers of openconnect's stdin: `write_secret`, `write_answer` | write to the child | yes; only these two (`grep -rn "stdin" crates/helper/src`) | T42, T43 |
| broadcast publishers: `Effect::Publish`, `Effect::RequestOtp` | stream events | yes, one channel, ordered | T40 |
| `TunnelState` consumers: `ui_model`, `password_prompt`, `reconnect` (+ driver `state_profile`), `cookies::keeper_msg`, `helper_client`, `otp_prompt`, agent test `fake_helper` | must place `AwaitingOtp` | yes (exhaustive matches) | T52, T58, T59, T75, `cookies` keeper table extended |
| `ExitReason` consumers: `reason_text`, policy `start` / `Attempting`, `ui_model::attempt_on_state`, `password_prompt::on_state`, keeper (`CookieRejected` only) | must place the 2 new reasons | yes | T51, T53, T60; keeper table row "new reasons keep the cookie" |
| `Reply` consumers: `helper_client::step_of`, `connect::outcome_of`, `reconnect::outcome_of_reply`, `keeper_msg`, `connection::log_reply`, `fake_helper` | must place `OtpRequested` / `NotAwaitingOtp` | yes; `OtpRequested` as a `Connect` reply → `Failed` (closed default) | hc row in T80, existing outcome tables extended |
| `Request` consumers: `ServerSession`, `decode_request`, `fake_helper::kind` | must place `ProvideOtp` | yes | T15, T16 |
| `args::build` callers: `tunnel/start.rs`; 013's probe | argv | `start.rs` yes; probe not merged | T07; KL9 |
| Agent `Disconnect` senders: menu click, Quit, OTP Cancel | stop the Tunnel | yes; OTP Cancel skips `UserDisconnect` (D12) | T82, T55 |
| policy inputs from the controller: `UserConnect`, `UserDisconnect`, `Quit`, `Cancel`, `Profiles`, new `OtpCancelled` | change the policy | yes | T51, T52 |
| windows on the Agent loop: Settings, password prompt, new OTP dialog | main-thread egui windows | yes, own slot | T77, tray attributes test |
| `Subscribe` re-subscription during `AwaitingOtp` | Agent sees state, no label | no | KL6 |

## Outbound order

- Helper: the code is parsed by `OtpCode` while the frame is decoded (before the session or the
  actor sees it); the machine decides (G4) before the one external write (`write_answer` to
  openconnect's stdin); a refusal makes zero writes (T31, T44, T46e). No provider errors; the
  write's I/O error (`BrokenPipe` after the child closed stdin) → `otp_write_failed` with its kind,
  the state stream reports what follows (T49e).
- Agent: `OtpCode::parse` runs in the model before `Send`; the frame is encoded
  (`encode_zeroizing`) before the socket opens; the one wait is `COMMAND_DEADLINE`, then
  `Failed` → dialog closed (T72, T84).
- No job or requeue: N/A.

## Known limits

1. (task doc KL1) Only one extra field after the password is answered; a second ends `UnexpectedPrompt`.
2. (task doc KL2) Detection depends on openconnect printing the label without a newline and waiting; a slow line ending in `:` that stalls 500 ms is taken for a prompt (the second-prompt rule ends the connect).
3. (task doc KL3) The label is gateway text shown in the dialog (filtered, cut); not trusted for anything else.
4. Unverified constant: openconnect 9.21 writes form labels to **stderr** (D2); checked only against the fake; a prompt on stdout is not detected. 016's ocserv OTP scenario (P2 integration pass) will check the real binary.
5. A password run whose gateway asks for a field whose label does not end in `:`/`: ` waits on stdin with no prompt detected (no `--non-inter` now): it stays `Connecting` until the user disconnects; a policy attempt stays `Attempting` until `Cancel reconnect`.
6. An Agent that subscribes during `AwaitingOtp` (restart, a dropped stream, `Lagged` losing the event) shows `Waiting for code — <name>` but no dialog; the Helper ends the run at 60 s (`OtpTimeout`).
7. The countdown runs on the Agent's clock from receipt; it can show up to the event's delivery time more than the Helper's timer.
8. A `ProvideOtp` accepted while the child was already reaped (drain grace) replies `Connecting` and writes nothing; the next state is `Exited`.
9. 013 (probe argv), 014 (`Suspend` while `AwaitingOtp`) and 015 (`Code needed for <name>` notice) are not merged; their parts of §2 / §4c / §9b are not built here.
10. Non-ASCII label letters without a glyph in egui's bundled font render as a replacement box.
11. `OtpCode` allows any printable ASCII; a user who types a password or `yes` into the dialog sends it to the field the label names (the label is shown).

Each is also a _Doc fixes_ row for the task doc's §8.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `crates/core/src/openconnect/args.rs:4-9` | `--passwd-on-stdin --printcookie \| --cookie-on-stdin` / `--non-inter  [--servercert=…]` | `--passwd-on-stdin --printcookie \| --cookie-on-stdin --non-inter` / `[--servercert=…]`; plus: "`--non-inter` only for `AuthInput::Cookie`: a password run answers one form field on stdin (task 018)" |
| `crates/core/src/openconnect/args.rs:28` | `` /// `--passwd-on-stdin --printcookie`: the VPN password; openconnect prints the Session cookie. `` | `` … ; no `--non-inter`, so openconnect can ask one more field (task 018). `` |
| `crates/helper/src/platform/process.rs:14` | `` [`write_secret`] writes the secret (password or Session cookie) and `\n`, then closes stdin. `` | `` [`write_secret`] marks the stdin gate, then writes the secret and `\n`; the caller drops stdin at once for a cookie run and keeps it for a password run's one answer, which [`write_answer`] writes (`code\n`) before closing it (task 018). The stderr drain arms a 500 ms stall timer on a partial line ending in `:` or `: ` and sends `Signal::Prompt` when it expires. `` |
| `crates/helper/src/platform/process.rs:158` | `/// Writes the secret and `\n` to `stdin`, then closes it (drop).` | `/// Sets the gate, then writes the secret and `\n` to `stdin`; does not close it.` |
| `crates/core/src/tunnel.rs:69` | `/// openconnect runs: the secret and `\n` were written, stdin closed.` | `/// openconnect runs: the secret and `\n` were written (stdin closed for a cookie run, held for a password run's one OTP answer).` |
| `crates/core/src/tunnel.rs:12-18` | `Only `Running` takes them: … every other (phase, signal) pair … changes nothing` | adds the `Prompt` rows (D3) and `ProvideOtp` / `OtpDeadline` / self-teardown rows; wire state `AwaitingOtp` |
| `crates/helper/src/tunnel/start.rs:17` | `/// openconnect runs; the secret and `\n` were written and stdin closed.` | `/// openconnect runs; the secret and `\n` were written; a password run's stdin is returned for the OTP answer.` |
| `crates/helper/src/tunnel/mod.rs:12-13` | `Each [`Effect::Publish`] goes to a `broadcast` channel of [`SUBSCRIBER_QUEUE`] events` | `Each [`Effect::Publish`] and [`Effect::RequestOtp`] goes to a `broadcast` channel of [`SUBSCRIBER_QUEUE`] events (`StreamEvent`)` |
| `crates/helper/src/server/connection.rs:16-21` | `` `Connect`, `Disconnect` and `Status` go to the Tunnel actor `` | `` `Connect`, `Disconnect`, `Status` and `ProvideOtp` go to the Tunnel actor ``; `serve_subscriber` doc adds `OtpRequested` |
| `crates/core/src/ipc/mod.rs:5-9` | `` the commands after it are `Ping`, `Connect`, `Disconnect`, `Status` and `Subscribe` `` / `` and of [`Reply::CookieIssued`] events (task 008) `` | `` … `Status`, `Subscribe` and `ProvideOtp` (task 018) `` / `` …, of [`Reply::CookieIssued`] events (task 008) and of [`Reply::OtpRequested`] events (task 018) `` |
| `crates/core/src/ipc/session.rs:52-56` | `` `Ready` + `Connect` / `Disconnect` / `Status` → [`Step::Tunnel`] `` | `` `Ready` + `Connect` / `Disconnect` / `Status` / `ProvideOtp` → [`Step::Tunnel`] `` |
| `crates/core/src/ipc/tunnel.rs:1-4` | `the Tunnel refusals. The only text a type here holds is a Server fingerprint` | unchanged text; `ExitReason` / `TunnelError` / `TunnelState` variant docs added |
| `docs/01-technical-specs/07-coding-standards/app.md:27` | `(incl. the menu, Settings and password prompt view models)` | `(incl. the menu, Settings, password prompt and OTP dialog view models)` |
| `docs/01-technical-specs/07-coding-standards/app.md:109` | `` (`AlreadyConnected`, `NotConnected`, `OpenconnectUnavailable`, `SpawnFailed`) `` | `` (`AlreadyConnected`, `NotConnected`, `OpenconnectUnavailable`, `SpawnFailed`, `NotAwaitingOtp`) `` |
| `docs/01-technical-specs/07-coding-standards/app.md:111` | `` `StateChanged` events (the current state first) and `CookieIssued` events (task 008) `` | `` `StateChanged` events (the current state first), `CookieIssued` events (task 008) and `OtpRequested` events (task 018) `` |
| `docs/01-technical-specs/07-coding-standards/app.md:114-115` | `the password or Session cookie on stdin then stdin closed` | `the password or Session cookie on stdin; a cookie run's stdin is then closed, a password run's stays open for one OTP answer and is closed after it, at teardown or at exit (task 018)` |
| `README.md:3-4` | `` answers `Ping`, `Connect`, `Disconnect`, `Status` and `Subscribe` `` | `` answers `Ping`, `Connect`, `Disconnect`, `Status`, `Subscribe` and `ProvideOtp` `` |
| `crates/core/src/ui_model/mod.rs:12-22` | status table | adds row `` `AwaitingOtp` (any reconnect view) \| `Connecting` \| `Waiting for code — <name>` `` before the reconnect rows; fresh-state list adds `AwaitingOtp` of `p`; active rule adds `AwaitingOtp`; source rules add `CodeRejected` |
| `crates/core/src/ui_model/text.rs:10-13` | reason_text closed table | adds `UnexpectedPrompt` → `server asked for more than a code`, `OtpTimeout` → `code timed out` |
| `crates/core/src/password_prompt/mod.rs:9-33` | transition table | adds the D18 rows and `CodeRejected` |
| `crates/core/src/reconnect/mod.rs:22-40` | transition table | adds the D13 rows |
| `crates/agent/src/runtime/helper_client.rs:10-16` | stream table | adds `` `OtpRequested` \| — \| `OtpRequested{..}` \| no ``; `OtpRequested` leaves the "any other reply" list |
| `crates/agent/src/ui/controller.rs:1-30` | module docs | adds the OTP dialog paragraph (D11, D12) |
| `crates/test-support/src/bin/fake-openconnect.rs:4-11` | modes list; stdin read to EOF | the D21 modes; first line then the rest |
| `crates/test-support/src/fake.rs` `Record::stdin` doc | `Every byte it read on stdin, up to EOF (empty until `ready`).` | `Every byte it read on stdin so far (the first line at `ready`; later reads appended; `stdin-eof` marks EOF).` |
| task doc §2 bullet 2 (orchestrator) | `a partial output line (no newline)` | `a partial stderr line (no newline)` (D2) |
| task doc §2 "Notifications (015)" bullet, §9b 015 line (orchestrator) | as written | moved to 015's task doc §2 (015 not merged, D15) |
| task doc §4c OS states "sleep while `AwaitingOtp` → 014's `Suspend` ends it" (orchestrator) | as written | moved to 014's task doc (D16) |
| task doc AC1 "cookie `Connect`s and the probe keep it" (orchestrator) | as written | "cookie `Connect`s keep it (013's probe keeps it when 013 lands)" (D17) |
| task doc §8 Known limits (orchestrator) | items 1–3 | appends items 4–11 of 018-log-plan.md _Known limits_ verbatim as items 4–11 (plus F1/F2 limits as ruled) |

## Step-by-Step Instructions

1. `crates/core/src/ipc/otp.rs`: `OtpCode`, `OtpRule`, `OtpLabel`; T01–T06 red, then green.
2. `ipc::message` / `session` / `tunnel` / `secret`: `ProvideOtp`, `OtpRequested`, `AwaitingOtp`,
   two reasons, `NotAwaitingOtp`, `Secret::auth`; T15–T17.
3. `openconnect::args` conditional `--non-inter` (T07); `openconnect::prompt` `PromptTracker` and
   `Signal::Prompt` + `OutputParser` gating (T10–T13).
4. `tunnel.rs` machine rows + `tunnel_otp_tests.rs` T20–T33; fix existing machine tests for
   `Input::Connect { auth }` and `Stopping { exit }`.
5. `reconnect` rows + `otp_tests.rs` T50–T54; `ui_model` + `otp_tests.rs` T56, T59, T60;
   `password_prompt` T57, T58; new `otp_prompt` module + T70–T76, T78.
6. `test-support`: fake stdin reader thread and prompt modes; `FakeDir::set_prompts`,
   `FakeDir::go`; T85, T86.
7. Helper: `GatedStdin`, gated drain with the stall timer (T14), `write_answer`, `start.rs`
   stdin hand-back, actor (`StreamEvent`, `otp_timer`, parked code, stdin drop rules),
   `connection.rs`; `tunnel/otp_tests.rs` T40–T49f; `tests/otp_e2e.rs` T46e, T47e; existing
   e2e argv assertion (`tunnel_e2e.rs:206`) loses `--non-inter` for the password run.
8. Agent: `UiMsg` variants, `helper_client` `Step::Otp`, `runtime/otp.rs` (`otp_task`, outcome
   table), `DriverMsg::OtpCancelled`, keeper arms, controller wiring, `ui/otp_view.rs` (T77, T79),
   tray third window + attributes test; `tests/support/fake_helper.rs` (`ProvideOtp` kind, push
   `OtpRequested`); `tests/otp_flow.rs` T80–T83; `off_main_thread.rs` T84; `reconnect_flow.rs` T55.
9. Doc fixes above (code and standards rows; task-doc rows are for the orchestrator).
10. Run (quick): `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets
    --all-features -- -D warnings && cargo nextest run -p ocui-core -p ocui-helper -p ocui-agent
    -p ocui-test-support -E '<filter of the changed test modules>'"`, `make security`, then
    `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G8 each with invariant, threat line, allow-list, default branch and test; §8b Guard 1 shapes → T22, T24, T28, T03/T49b; Guard 2 → T31, T15, T16, T46e, T49c; Guard 3 → T49f, T83 |
| 2 Kinds | pass | closed lists: prompt acceptance cell (1) vs every phase (T27); `Otp` (3); `OtpRule` (3); label allow-list (2 classes); `ExitReason` (7), `TunnelError` (5), `TunnelState` (6), `GiveUpReason` (9), `Cause` (3), `OtpMsg`/`OtpEffect`/`OtpOutcome`; the failure signals named by §8 and 007 (4) each a T25 row; unlisted → refused |
| 3 Locks | N/A — no lock; ordering by the single actor task (Helper) and the main thread (Agent) | `grep -rn "Mutex\|RwLock" crates/helper/src/tunnel` → none |
| 4 Tests | pass | AC1–AC9, §8 (5 items + 3 KL), §8b (3 guards, every shape), §9b (6 lines: 005 T07, 006 T43, 007 T20–T33, 010 T50–T55, 015 N/A, 016 N/A), §13 (10 lines) mapped above |
| 5 Known limits | pass | 11 listed; each a task-doc §8 _Doc fixes_ row; unverified constant (stderr) is KL4 |
| 6 Siblings | pass | `grep -rln "TunnelState::Connecting" crates` (20 files), `grep -rln "ExitReason::" crates` (21), `grep -rln "Reply::CookieIssued\|CookieIssued {" crates` (12), `grep -rn "non-inter" crates docs` (args.rs, cmdline.rs import list — unrelated, tunnel_e2e.rs:206, task docs 013/018/020) → every production hit is a _Siblings_ row; 013 probe → KL9 |
| 7 Doc fixes | pass | `grep -rn "stdin closed\|closes stdin\|then closes it\|stdin then"` (tunnel.rs:69, process.rs:14/158, start.rs:17, app.md:115), `grep -rn "StateChanged\` events"` (app.md:111), `grep -n "Subscribe\` on its Unix"` (README.md:4), `grep -n "SpawnFailed\`) gets"` (app.md:109), `grep -n "password prompt view models"` (app.md:27) → each a row |
| 8 Outbound order | pass | _Outbound order_: code validated at decode, gate before the write, frame encoded before the socket |
| 9 Stale text | pass | round 1; D1–D21 each with a built default (no open decision); Rust idioms only |

## Plan fix

Review: `018-log-rev-r1-plan.md` (normal: F1, F2). F3 (wording) was applied by the orchestrator in
73c5e72 and is not redone here.

| finding | what changed |
| --- | --- |
| F1 — G1 accepts any unclassified first prompt | (1) The prompt's label is classified into a **closed list of kinds** (K1–K5 below). Only `Code` is answered; every other kind, including one no rule matches, is refused (default branch refuses). (2) openconnect runs with `LC_ALL=C`, so its own texts (the certificate question, `TRUST_HINT`, the failure lines) are the English strings the parser and classifier compare against. This is an invariant of `apply_tunnel_env`, and a spawned-env test checks it. (3) Unmasked `Password:` re-prompt: **refused** (K2), never shown in the dialog. New D22, G1a, G1b, T90–T96, KL12, KL14, _Doc fixes_ rows. |
| F2 — `before_secret` is decided when the drain reads the bytes | D4 reworded to its real scope: "a line whose first byte the stderr drain read before the gate was set". The losing order is stated as KL13 (plan and task doc §8) and tested at its stated outcome (T13b, T49f2). K3 also refuses the field a pre-password prompt would most likely be (`Username:`), whatever the order. |

### D22 — prompt kinds (closed, checked in this order; the first match wins)

The kind comes from the filtered label (D9). Matching works on **tokens**: the label lowercased
(ASCII), split at every char that is not ASCII alphanumeric. It runs in core
(`ocui_core::openconnect::prompt::PromptKind::of(&OtpLabel)`) on the Helper, inside the machine's
`Prompt` arm.

| # | kind | rule | result |
| --- | --- | --- | --- |
| K1 | `CertQuestion` | label starts with `Enter 'yes' to accept` (openconnect 9.21's C-locale text, pinned by `LC_ALL=C`) | refused: teardown, reason = recorded failure, else `UnexpectedPrompt` |
| K2 | `SecretField` | tokens contain `password`, `passwd` or `passphrase`, except where `password` directly follows `second` or `time` (`Second Password:`, `One-time password:`, `One Time Password:`); the exception applies to **every** `password` token separately (each must be paired), so `Time-based password or Password:` still refuses | refused (same teardown); never shown, so a password is never typed into the unmasked field |
| K3 | `IdentityField` | tokens contain `username`, `user`, `login`, `group`, `realm` or `domain` | refused (same teardown) |
| K4 | `Code` | tokens contain `code`, `passcode`, `tokencode`, `otp`, `totp`, `token`, `pin`, `response`, `verification`, `challenge`, `2fa`, `mfa` or `authenticator`, the token `onetimepassword`, or the pairs `second password` and `time password` | answered: the D3 cell → `OtpRequested` |
| K5 | `Other` | anything else, including a label whose tokens match none of K1–K4 (non-English labels such as `Bestätigungscode:` tokenise to `best`, `tigungscode`) | refused (same teardown) |

K1–K3 run before K4, so `Username or code:` and `Password or code:` are refused. A refused kind
ends the run the way it ended before 018, when `--non-inter` made openconnect exit at that prompt.
The plan doesn't add a new failure mode. It covers no new prompt kind beyond K4. The machine's
accepting arm is `Prompt { kind: Code, before_secret: false, .. }` in the D3 cell. Every other
`PromptKind`, and a kind added later, falls into the refusing arm: the `match` names `Code` only,
with a `_` arm that tears down. That `_` is the deliberate default-refuse arm (guards rule 5); the
enum is `#[non_exhaustive]`-free and internal.

### Guards added or changed

| guard | mechanism | invariant | threat line | closed allow-list | default branch → refusal (test) |
| --- | --- | --- | --- | --- | --- |
| G1a prompt kind | ordered closed table `PromptKind::of`; the machine answers only `Code` | only a label naming a code is answered; the certificate question, any password/passphrase field and identity/choice fields are never answered | protects: `yes` to the certificate question, the VPN password typed unmasked, a username/group sent as a code; not: a gateway that names a non-code field with a K4 token (KL14) | K4 tokens and the `second password` pair, after K1–K3 refuse | K5 `Other` and every non-`Code` kind → teardown; T90 rows, T91 proptest over labels built in the test (any label without a K4 token → not `Code`), T92 machine loop over every kind |
| G1b child locale | by construction: `apply_tunnel_env` is the one place the env is built; it sets exactly `PATH`, `STDBUF1=L`, `LC_ALL=C` | openconnect prints its C-locale (English) messages, so `TRUST_HINT`, the failure lines and K1 match | protects: a localised openconnect hiding the certificate hint / question or a failure line from the parser; not: a gateway's own text (K5 default) | `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, `STDBUF1=L`, `LC_ALL=C` | any other variable is absent: T93 (env equals exactly these three, plus the coverage runtime's own variables, which are filtered); 006's env tests updated to the same list |

### Test Table additions

| source | test | red / green assertions | status |
| --- | --- | --- | --- |
| F1, D22 | T90 `prompt::kind_rows` | `Enter 'yes' to accept, 'no' to abort; anything else to view: ` → `CertQuestion`; `Password:`, `password: `, `New password:`, `Passphrase:`, `Password or code:` → `SecretField`; `Second Password:`, `One-time password:`, `One Time Password:`, `OneTimePassword:` → `Code`; `Time-based password or Password:` → `SecretField`; `Username:`, `GROUP: [a\|b]:`, `Login:`, `Username or code:` → `IdentityField`; `Verification code: `, `Response:`, `PIN:`, `OTP:`, `Token:`, `Passcode:`, `Enter your 2FA challenge:` → `Code`; `Continue:`, `Bestätigungscode:`, `:` → `Other` | planned |
| G1a | T91 `prompt::proptest_kind_default_refuses` | labels generated in the test from tokens not in K4 (plus random separators) → never `Code`; adding one K2/K1/K3 token to a K4 label → not `Code` | planned |
| G1a, F1 | T92 `mach::only_code_kind_answered` | in the D3 cell, every `PromptKind` → only `Code` yields `RequestOtp`; others → `Stopping{exit: failure or UnexpectedPrompt}`, no `RequestOtp` | planned |
| G1b, F1 | T93 `actor::openconnect_env_pins_c_locale` (+ `tunnel_e2e.rs:195`, `tunnel/tests.rs:198/1109` updated) | the fake's recorded env (coverage vars filtered) is exactly `PATH=…`, `STDBUF1=L`, `LC_ALL=C`; a Helper started with `LANG=de_DE.UTF-8` and `LC_ALL=de_DE.UTF-8` in its own env still gives the child `LC_ALL=C` and no `LANG` | planned |
| F1 cert, unrecognised hint | T94 `actor::cert_question_without_hint_refused` | stderr shows only the question (no `TRUST_HINT` lines) → no `OtpRequested`, `Exited{UnexpectedPrompt}`, stdin `PW\n` only | planned |
| F1 password re-prompt | T95 `actor::password_reprompt_after_unknown_error_refused` | stderr `Invalid credentials (gateway text)\n` then `Password:` → no `OtpRequested`, `Exited{UnexpectedPrompt}`, stdin `PW\n` only | planned |
| F1 username/group | T96 `actor::identity_prompts_refused` | `Username:` / `GROUP: [a\|b]:` as the first prompt → `Exited{UnexpectedPrompt}`, nothing written | planned |
| F2 | T13b `prompt::read_after_gate_is_after` | bytes fed with `secret_started = true` (whatever they were written before) → `before_secret: false`; the stated KL13 outcome | planned |
| F2 | T49f2 `actor::prompt_written_before_read_after_gate` | `prompt-early` printing a K4 label, the drain's stderr read held (test hook on the drain: `#[cfg(test)]` gate the stderr read until `write_secret` returned) → `OtpRequested` arrives (KL13's stated outcome); with `Username:` as the label → refused by K3 | planned |

Existing rows changed: T20, T40, T42, T45, T46, T49b, T49c, T49d use K4 labels
(`Verification code: `), so they still answer. T48 now also asserts that the refusal holds under
`LC_ALL=C` (the hint is matched). T49 uses `Username:`, which K3 refuses too, and the test asserts
that `UnexpectedPrompt` comes from the `before_secret` arm: the label is swapped to
`Verification code: ` in a second row.

### Known limits added

12. A code prompt whose label has none of K4's tokens, or also has a K1–K3 token, is refused: the run ends `UnexpectedPrompt` (as it ended `Exited` before 018). This includes every non-English label without `code`, `otp`, `pin`, `token` … as a separate word. K4's token list is the closed list to extend.
13. "Before the password was written" means: the line's first byte was read by the Helper's stderr drain before the gate was set. A prompt openconnect wrote before the password but the drain read after the write began is taken as after it. The pinned openconnect reads `--passwd-on-stdin` before it connects, so only a non-openconnect binary shows this; K3 refuses `Username:` either way.
14. A gateway field whose label holds a K4 token or the pair `second password`/`time password` but is not a code (for example `Enter the code word of your PIN letter:`, or an AnyConnect `Second Password:` field that holds a second static password) is answered through the dialog, unmasked; the label is shown.

### Doc fixes added (exact old → new)

| file:line | old | new |
| --- | --- | --- |
| task doc §8, last bullet (l.113) | `- The untrusted-certificate question is never answered: the run ends `Exited { CertUntrusted }`; a prompt after any recorded failure ends with that failure's reason (D3).` | `- Only a prompt whose label names a code is answered (closed kinds, 018-log-plan.md D22): the untrusted-certificate question, any password or passphrase field (except `Second Password`), and username / login / group / realm / domain fields are refused, as is a label that names none of the code tokens. A refused prompt ends the run with the recorded failure's reason, else `UnexpectedPrompt`; the certificate question ends `Exited { CertUntrusted }`. openconnect runs with `LC_ALL=C`.` |
| task doc §8 Known limits (after item 3) | — | the plan's _Known limits_ 4–11 (orchestrator row from 73c5e72), then `12.`, `13.`, `14.` verbatim from _Plan fix_ → _Known limits added_ |
| task doc §2 bullet 2, sub-bullet 1 (l.33) | `- The first `Prompt` after the password → `OtpRequested { profile_id, label }` on the` | `- The first `Prompt` after the password whose label names a code (closed kinds, D22) → `OtpRequested { profile_id, label }` on the` |
| task doc §2 bullet 2, sub-bullet 2 | `- A second unanswered prompt, or any prompt in a cookie `Connect` → teardown with` | `- A second unanswered prompt, a prompt of any other kind, or any prompt in a cookie `Connect` → teardown with` |
| task doc §8b Guard 1 (l.116-120) | `a prompt in a cookie `Connect`; a label of 10 KiB,` | `a prompt in a cookie `Connect`; the certificate question, a `Password:` re-prompt, a `Username:` / group prompt and a label naming no code token (refused by kind); a label of 10 KiB,` |
| `docs/01-technical-specs/07-coding-standards/app.md:114` | `openconnect runs with an empty environment plus` / `` `PATH=/usr/bin:/bin:/usr/sbin:/sbin` and `STDBUF1=L` `` | `` … `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, `STDBUF1=L` and `LC_ALL=C` (task 018: its messages in the C locale) `` |
| `crates/helper/src/platform/process.rs:4-5` | `` (exactly `PATH=`[`TUNNEL_PATH`] and `STDBUF1=L`, which makes libc line-buffer openconnect's stdout so the `--printcookie` line arrives at once; task 008) `` | `` (exactly `PATH=`[`TUNNEL_PATH`], `STDBUF1=L`, which makes libc line-buffer openconnect's stdout so the `--printcookie` line arrives at once (task 008), and `LC_ALL=C`, which keeps openconnect's messages in the C locale the parser matches (task 018)) `` |
| `crates/helper/src/platform/process.rs:39-41` | `/// Clears `cmd`'s environment and sets exactly `PATH=`[`TUNNEL_PATH`] and [`TUNNEL_STDBUF`]; the` | `/// Clears `cmd`'s environment and sets exactly `PATH=`[`TUNNEL_PATH`], [`TUNNEL_STDBUF`] and [`TUNNEL_LOCALE`] (`LC_ALL=C`); the` |
| plan D4 Built cell | `the flag is set by construction before openconnect can read the password` | unchanged; scope stated by the amendment note and KL13 |

### Steps changed

- Step 3 adds `PromptKind` + T90, T91, T13b.
- Step 4 adds T92.
- Step 7 adds `TUNNEL_LOCALE` in `apply_tunnel_env`, T93–T96, T49f2, and the `#[cfg(test)]` stderr-read hold hook. It also updates 006's three env assertions.

## Self-review (after plan fix)

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1 + G1a (kind) + G1b (locale) + G2–G8. Each has an invariant, a threat line, an allow-list, a default branch and a test. F1's shapes table: cert question after the hint → T48; without or after a changed hint → K1 (T94) and `LC_ALL=C` (T93); `Login failed` + `Password:` → T25; gateway text + `Password:` → K2 (T95); `Username:` / `GROUP:` → K3 (T96); `Response:` → K4 (T90). F2's shapes table: written+read before → T49; written before, read after → KL13 + T13b/T49f2; split → T13; `Starting` → T28; after → T40. |
| 2 Kinds | pass | prompt kinds K1–K5 closed, ordered, default `Other` refused (T91 builds labels in the test). Plus the earlier lists: `Otp`, `OtpRule`, label char classes, `ExitReason` (7), `TunnelError` (5), `TunnelState` (6), `GiveUpReason` (9), `Cause` (3). Every prompt the review names (cert question, `Password:`, `Username:`, `GROUP:`, `Response:`) is a T90 row. |
| 3 Locks | N/A — single actor task and main thread | unchanged; `GatedStdin`'s `AtomicBool` is not a lock |
| 4 Tests | pass | every AC, §8, §8b, §9b and §13 row as before, plus T13b, T49f2, T90–T96 for F1/F2. Each new row has its red and green assertions. |
| 5 Known limits | pass | 14 listed (11 + KL12–KL14). The task-doc §8 rows: 4–11 (orchestrator, 73c5e72), 12–14 in _Plan fix_ _Doc fixes added_. |
| 6 Siblings | pass | `grep -rn "env_clear\|apply_tunnel_env" crates/helper/src` → `process.rs` (`apply_tunnel_env`, the tunnel) and `openconnect.rs:261` (`--version` probe: `PATH` only; its output is parsed for the version number only, so no locale need; unchanged). `grep -rn "STDBUF1=L" crates` → `tunnel/tests.rs:201,1112` and `tunnel_e2e.rs:196`, updated in T93. Prompt-kind siblings: K1–K5 cover the review's 7 shapes. |
| 7 Doc fixes | pass | `grep -n "STDBUF1" docs/01-technical-specs/07-coding-standards/app.md crates/helper/src/platform/process.rs` → app.md:114, process.rs:4-5 and 39-41 (rows added). `grep -n "First \`Prompt\`\|second unanswered\|prompt in a cookie" <task doc>` → §2 l.33-36 and §8b (rows added). The §8 last bullet (73c5e72) is replaced, not appended. |
| 8 Outbound order | pass | unchanged; the kind is decided in the machine before `RequestOtp`, and no write happens for a refused kind |
| 9 Stale text | pass | D3, D4 and G1 cells carry their amendment notes. No open decision: D22 is built as written; a different token list is plan review's call. |

## Plan fix 2

Review: `018-log-rev-r1-plan2.md` (F4; F5 applied by the orchestrator).

| finding | what changed |
| --- | --- |
| F4 — K2 refused `One-time password:` | D22 K2: the exception covers every `password` token that directly follows `second` or `time` (each token paired separately); K4 gains the token `onetimepassword` and the pairs `second password` / `time password`; T90 rows `One-time password:`, `One Time Password:`, `OneTimePassword:` → `Code`, `Time-based password or Password:` → `SecretField`; KL14 replaced by the review's text. |
| non-blocking | T93 filters the coverage runtime's variables by exact name from a closed list in the test (no prefix match). P17 logs one kind: `otp_write_failed` (also for a missing stdin, `error = "no_stdin"`). |

Self-review re-run for the changed rows: item 2 (kinds) — the K2 exception and K4 now name the same pairs, every `password` token is paired or refused (T90 rows); item 5 — KL14 text updated (task doc row applied by the orchestrator); other items unchanged.

## Plan fix 3 — after dev merge

013 and 014 are merged (`8e81790`); D16 and D17 are built. D15 (015) stays N/A.

| item | built | test |
| --- | --- | --- |
| D16 — `Suspend` while `AwaitingOtp` | the machine's `Running` + `Suspend` arm also covers `otp Awaiting`: `CancelOtpTimer` first, then 014's `Signal(Hup)`, `SetTimer(Hup)` → `Disconnecting` → child exit → `Suspended`, the suspender answered `Suspended{Hangup}`; a late `ProvideOtp` is refused `NotAwaitingOtp`, a late `OtpDeadline` changes nothing. The actor drops the held stdin on the SIGHUP (every `Effect::Signal`). The stall timer lives in the stderr drain, which ends at the child's EOF; a prompt it sends meanwhile reaches `Stopping` and is ignored. The code dialog closes on `Suspended` (any state but `AwaitingOtp{p}`). | `tunnel::otp_tests::suspend_while_awaiting_otp` (core), `tunnel::tests::otp_tests::suspend_while_awaiting_otp` (actor + fake `hup`), `otp_prompt::tests::state_and_helper_rows` (`Suspended` row) |
| D17 — 013's probe argv keeps `--non-inter` | `args::build`: `--non-inter` for `AuthInput::Cookie` and `AuthInput::None` (the probe), never for `Password` | `args::tests::every_field_combination_matches_the_token_list` (T07: count = 1 for `Cookie` and `None`, 0 for `Password`); 013's `probe_spawns_with_dummy_pin_and_empty_stdin` (env now with `LC_ALL=C`) |
| merge | `TunnelState::Suspended`, policy `Suspended`/`Resuming`/`Offline`: `AwaitingOtp` behaves as `Connecting` in the policy's "another tunnel" rows; `OtpCancelled` in the new policy states changes nothing; `Stopping` keeps 014's `suspenders` beside 018's `exit` (a Helper-side teardown holds no suspender) | existing 013/014 suites and 018 suites pass |

### Doc fixes (task doc, exact old → new, for the orchestrator)

| site | old | new |
| --- | --- | --- |
| §4c OS states (l.64-65) | `sleep\n  while `AwaitingOtp` → handled by 014's `Suspend` when 014 lands (not merged).` | `sleep\n  while `AwaitingOtp` → 014's `Suspend` ends the run (`Suspended`; the code timer stops, stdin closes, the dialog closes).` |
| AC1 (l.74) | `cookie `Connect`s keep it (013's probe keeps it when 013 lands)` | `cookie `Connect`s and 013's fingerprint probe keep it` |
| §8 KL9 (l.116) | `9. 013 (probe argv), 014 (`Suspend` while `AwaitingOtp`) and 015 (`Code needed for <name>` notice) are not merged; their parts of §2 / §4c / §9b are not built here.` | `9. 015 (`Code needed for <name>` notice) is not merged; its part of §2 / §9b is not built here.` |
