---
task: 018
title: [Desktop] Ask for a one-time code when the gateway prompts for it
type: Story
priority: P2
status: Changes Requested
epic: MFA, SSO, launch at login, Trusted networks, split tunnel
parent:
depends_on: [012]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F9, §Architecture (secrets path); tech §3; app.md _Privileged helper and IPC_; AGENTS.md _VPN credentials only in the Keychain_
adr_refs: [0001, 0002]
fr_refs: [FR-AUTH-001]
security_sensitive: true # credentials: a second factor crosses the socket to openconnect's stdin; Helper command set widened
data_loss: false
estimate: 5
created: 2026-11-25
---

# 018 — [Desktop] Ask for a one-time code when the gateway prompts for it

## 1. Objective

Support gateways that ask for a second factor: when openconnect prompts for a one-time code after
the password, ask the user for it and pass it to openconnect on stdin, without ever guessing which
field it belongs to.

## 2. Scope

- Helper: password `Connect`s run without `--non-inter` (005's argv list: the flag becomes
  conditional — kept for cookie `Connect`s and the probe); stdin stays open after the password line; openconnect's environment gains `LC_ALL=C` (its messages in the C locale the parser matches).
- Prompt detection (007's parser gains a kind): after the password line has been written, a
  partial stderr line (no newline) ending in `:` or `: ` that stays unchanged for 500 ms is a
  `Prompt { label }`; `label` = that text, control characters stripped, cut to 80 chars.
  - The first `Prompt` after the password whose label names a code (closed kinds, D22) → `OtpRequested { profile_id, label }` on the
    Subscribe stream; state `AwaitingOtp`.
  - A second unanswered prompt, a prompt of any other kind, or any prompt in a cookie `Connect` → teardown with
    `Exited { reason: UnexpectedPrompt }` (never answered blindly).
- New command (IPC v2, unreleased): `ProvideOtp { code: SecretString }` — only in
  `AwaitingOtp`; writes `code\n` to stdin, drops the code, state back to `Connecting`. Otherwise
  `NotAwaitingOtp`. Code rule: 1–64 bytes, printable ASCII, no space, CR, LF or NUL.
- 60 s with no `ProvideOtp` → teardown, `Exited { reason: OtpTimeout }`.
- Agent: on `OtpRequested`, show the OTP dialog (egui, like 012): title `Code for <name>`, the
  gateway's label in quotes as a hint (`The server asks: "<label>"`), a code field (not masked,
  one-time), `Connect`/`Cancel`; `Cancel` → `Disconnect`. A countdown shows the 60 s.
- Reconnect policy (010): an `OtpRequested` during a policy attempt pauses the policy (no
  backoff, no failure count) and shows the dialog; `OtpTimeout`/`UnexpectedPrompt`/`Cancel` → `GaveUp(OtpNeeded)`, also for a drop from `Connected` (D13).
- Notifications (015): `OtpRequested` while the app isn't in front (`NSApplication.isActive` is false) → notice `Code needed for <name>` (empty body; identifier = Profile id), through 015's gate.

## 3. Out of Scope

- Stored TOTP secrets and generating codes (019). SSO (020). RSA/HOTP soft tokens.
- Gateways that ask for more than one extra field (Known limit 1).

## 4c. Technical Requirements — Desktop

- Design reference: 012's password dialog.
- Menus / windows: OTP dialog as above; Return = Connect, Escape = Cancel; one instance; the menu
  status line shows `Waiting for code — <name>`.
- Platform code: none new (egui, Helper process I/O).
- Threads: the Helper's stderr drain task runs the 500 ms stall timer; the Agent shows the dialog on the
  main thread and sends `ProvideOtp` from a worker.
- Stored data: none. The code is never stored or logged.
- Processes and IPC: `OtpRequested { profile_id, label }` event; `ProvideOtp { code }` command;
  `Exited` reasons `UnexpectedPrompt`, `OtpTimeout`; state `AwaitingOtp`. Peer check unchanged.
- OS states: Agent quits while `AwaitingOtp` → the Helper times out at 60 s and tears down; sleep
  while `AwaitingOtp` → 014's `Suspend` ends the run (`Suspended`; the code timer stops, stdin closes, the dialog closes).
- Accessibility: the label hint and code field are labelled; focus starts in the code field.

## 5. Functional Requirements

- FR-AUTH-001 — OTP part: prompt for an OTP when the gateway asks for one. (Stored TOTP is 019.)

## 6. Acceptance Criteria

- A password `Connect` has no `--non-inter`; cookie `Connect`s and 013's fingerprint probe keep it
  (FR-AUTH-001).
- A fake openconnect that prints `Verification code: ` (no newline) after reading the password
  produces exactly one `OtpRequested` with that label within 1 s; one that prints nothing more
  produces none (FR-AUTH-001).
- `ProvideOtp` in `AwaitingOtp` writes exactly `code\n` to stdin; outside it →
  `NotAwaitingOtp`, nothing written (FR-AUTH-001).
- A code breaking the rule (empty, 65 bytes, a space, CR, LF, NUL, non-ASCII) → `Malformed`,
  nothing written (FR-AUTH-001).
- No `ProvideOtp` within 60 s → teardown and `Exited { OtpTimeout }` (FR-AUTH-001).
- A second prompt, a first prompt whose label names no code (closed kinds, D22), or a prompt during a cookie `Connect` → teardown and
  `Exited { UnexpectedPrompt }`; nothing is written for it (FR-AUTH-001).
- The Agent shows the dialog on `OtpRequested`; `Connect` sends `ProvideOtp`; `Cancel` sends
  `Disconnect` (FR-AUTH-001).
- During a reconnect attempt, `OtpRequested` pauses the policy (no failure counted); timeout, an unexpected
  prompt or cancel → `GaveUp(OtpNeeded)` (FR-AUTH-001).
- The code never appears in logs, errors, `Debug`, or any frame other than `ProvideOtp`; the label
  is shown only in the dialog and never logged (FR-AUTH-001).

## 8. Edge Cases

- Label longer than 80 chars or with ANSI escapes → cut and stripped for the dialog; the prompt's kind is read from the whole line (a field named past char 80 still counts), and a prompt line over 1024 bytes is refused (`UnexpectedPrompt`).
- The prompt arrives in two pipe reads → treated as one partial line.
- A banner line ending in `:` **with** a newline → not a prompt.
- OTP rejected by the gateway → openconnect's failure line → `Exited { AuthFailed }` → 012's
  password prompt (the password may be fine; the dialog text says the password or code was
  rejected).
- User types the code after 59 s and the write races the timeout → whichever comes first wins;
  a late `ProvideOtp` gets `NotAwaitingOtp`.
- Known limits:
  1. Only one extra field after the password is answered; a gateway asking two (e.g. a group
     choice and a code) ends `UnexpectedPrompt`.
  2. Prompt detection depends on openconnect printing the field label without a newline and then
     waiting; the 500 ms stall rule can misfire on a very slow line (then the second-prompt rule
     ends the connect safely).
  3. The label is gateway-supplied text shown in the dialog (escaped, cut); it is not trusted for
     anything else.
  4. Unverified constant: openconnect 9.21 writes form labels to **stderr** (D2); checked only against the fake; a prompt on stdout is not detected. 016's ocserv OTP scenario (P2 integration pass) will check the real binary.
  5. A password run whose gateway asks for a field whose label does not end in `:`/`: ` waits on stdin with no prompt detected (no `--non-inter` now): it stays `Connecting` until the user disconnects; a policy attempt stays `Attempting` until `Cancel reconnect`.
  6. An Agent that subscribes during `AwaitingOtp` (restart, a dropped stream, `Lagged` losing the event) shows `Waiting for code — <name>` but no dialog; the Helper ends the run at 60 s (`OtpTimeout`).
  7. The countdown runs on the Agent's clock from receipt; it can show up to the event's delivery time more than the Helper's timer.
  8. A `ProvideOtp` accepted while the child was already reaped (drain grace) replies `Connecting` and writes nothing; the next state is `Exited`.
  9. (removed: 015 merged; the `Code needed for <name>` notice is built, D15.)
  10. Non-ASCII label letters without a glyph in egui's bundled font render as a replacement box.
  11. `OtpCode` allows any printable ASCII; a user who types a password or `yes` into the dialog sends it to the field the label names (the label is shown).
  12. A code prompt whose label has none of K4's tokens, or also has a K1–K3 token, is refused: the run ends `UnexpectedPrompt` (as it ended `Exited` before 018). This includes every non-English label without `code`, `otp`, `pin`, `token` … as a separate word. K4's token list is the closed list to extend.
  13. "Before the password was written" means: the line's first byte was read by the Helper's stderr drain before the gate was set. A prompt openconnect wrote before the password but the drain read after the write began is taken as after it. The pinned openconnect reads `--passwd-on-stdin` before it connects, so only a non-openconnect binary shows this; K3 refuses `Username:` either way.
  14. A gateway field whose label holds a K4 token or the pair `second password` / `time password` but is not a code (for example `Enter the code word of your PIN letter:`, or an AnyConnect `Second Password:` field that holds a second static password) is answered through the dialog, unmasked; the label is shown.
  15. Password and identity words are matched as ASCII words only: a fullwidth or look-alike `Password` next to a code word (`Ｐａｓｓｗｏｒｄ code:`) is answered as a code (gateway-written label, within item 14); a non-ASCII password label with no code word is still refused.
  16. The label filter keeps some invisible or combining characters (U+3164, combining marks such as U+0345); they change only how the quoted hint looks in the dialog.
  17. A failure signal that arrives while `AwaitingOtp` does not refuse a later `ProvideOtp`: the code is written once, to openconnect only (the real openconnect is blocked reading stdin then, so it can't produce this).
  18. A prompt line longer than 1024 bytes is refused (`UnexpectedPrompt`) whatever it names: the prompt kind is read only from a whole line.
  19. "In front" is `NSApplication.isActive` when `OtpRequested` arrives; the notice follows 015's gate and limits (bundle needed, permission).
- Only a prompt whose label names a code is answered (closed kinds, 018-log-plan.md D22): the untrusted-certificate question, any password or passphrase field (except where `password` directly follows `second` or `time`: `Second Password:`, `One-time password:`, `One Time Password:`), and username / login / group / realm / domain fields are refused, as is a label that names none of the code tokens. A refused prompt ends the run with the recorded failure's reason, else `UnexpectedPrompt`; the certificate question ends `Exited { CertUntrusted }`. openconnect runs with `LC_ALL=C`. The kind is read from the whole prompt line, never from the cut label; a line over 1024 bytes is refused.

## 8b. Hostile shapes

- Guard 1, prompt handling. Threat model: a gateway (or spoofed output) tricking the app into
  sending the code to the wrong field, sending it twice, or showing hostile text. Refused, each a
  §13 test: a second prompt (teardown, nothing written); a prompt before the password was
  written; a prompt in a cookie `Connect`; the certificate question, a `Password:` re-prompt, a `Username:` / group prompt and a label naming no code token (refused by kind); a label of 1000 chars, with ANSI escapes, with `\0`, with RTL override characters (stripped/cut, shown as plain text); a field named past the label's 80 chars (refused by kind); a prompt line over 1024 bytes, e.g. 10 KiB (refused, `UnexpectedPrompt`).
- Guard 2, `ProvideOtp`. Refused: outside `AwaitingOtp`, twice, each code-rule violation, an extra
  field (`field`, `stdin`), before Hello.
- Guard 3, secrecy. The code in logs, errors, `Debug`, or a non-`ProvideOtp` frame — tested with a
  planted code.

## 9. Dependencies

- 012 (dialog plumbing and connect flow; through it every P1 task).

## 9b. Interactions with merged work

- 005's argv closed list: `--non-inter` becomes conditional; its exhaustive token test gains rows.
- 006's stdin handling: stdin stays open for password `Connect`s; the "stdin closed after the
  secret" assertion changes to "closed after the last answer or on teardown"; its exact-environment assertions gain `LC_ALL=C`.
- 007's parser and state machine: `Prompt`, `AwaitingOtp`, `UnexpectedPrompt`, `OtpTimeout`.
- 010's policy: pause on `OtpRequested`; new give-up reason `OtpNeeded`.
- 015's notice table gains `Code needed for <name>` (`notify::Event::CodeNeeded`, built by the Agent's controller); 015's table W treats `AwaitingOtp` as `Connecting`; `Desktop` gains `app_in_front`.
- 016's `make it`: a scenario with ocserv configured for a second factor is added there later
  (out of scope here; noted for the P2 integration pass).

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- The stall timer resets on every byte; only a partial stderr line ending in `:`/`: ` arms it.

## 11. QA Notes

- With a gateway (or ocserv with a second factor): connect → the code dialog shows the server's
  label; enter the code → connected. Wait 60 s → disconnected with "code timed out". Cancel →
  disconnected.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given each argv case, then `--non-inter` present / absent as stated.
- [ ] Given a fake that prompts once / never / twice, then one `OtpRequested` / none / teardown
      with `UnexpectedPrompt`.
- [ ] Given `ProvideOtp` in and out of `AwaitingOtp`, then written / `NotAwaitingOtp`.
- [ ] Given each code-rule violation, then `Malformed`.
- [ ] Given 60 s without a code (injected time), then `OtpTimeout`.
- [ ] Given each Guard 1 label shape, then the dialog text is stripped/cut and nothing is logged.
- [ ] Given a policy attempt hitting `OtpRequested`, then paused, no failure counted; timeout →
      `GaveUp(OtpNeeded)`.
- [ ] Given `OtpRequested` with the app not in front / in front, then one `Code needed for <name>` notice / none.
- [ ] Given a planted code, then absent from `capture_logs()`, errors, `Debug` and other frames.
- [ ] Parser and state rows tested in `ocui-core`; dialog through the egui state model.
- [ ] UI thread: `ProvideOtp` sent from a worker. Accessibility: labels, focus in the field.

## 14. Spec Reference Summaries (Pre-fetched)

- §F9: MFA/TOTP — prompt for an OTP; optionally store a TOTP secret in the Keychain and use
  `--token-mode=totp`.
- §Architecture: secrets reach openconnect only on stdin; never argv, env, logs or files.
- AGENTS.md: the TOTP secret is one of the Keychain-only secrets (019).
- openconnect: without `--non-inter`, it asks each extra form field on stdin, printing the
  field's label on stderr without a newline.
