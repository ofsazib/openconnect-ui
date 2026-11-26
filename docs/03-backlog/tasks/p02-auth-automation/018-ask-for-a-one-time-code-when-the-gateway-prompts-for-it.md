---
task: 018
title: [Desktop] Ask for a one-time code when the gateway prompts for it
type: Story
priority: P2
status: In Progress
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
  conditional — kept for cookie `Connect`s and the probe); stdin stays open after the password
  line.
- Prompt detection (007's parser gains a kind): after the password line has been written, a
  partial output line (no newline) ending in `:` or `: ` that stays unchanged for 500 ms is a
  `Prompt { label }`; `label` = that text, control characters stripped, cut to 80 chars.
  - The first `Prompt` after the password → `OtpRequested { profile_id, label }` on the
    Subscribe stream; state `AwaitingOtp`.
  - A second unanswered prompt, or any prompt in a cookie `Connect` → teardown with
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
  while `AwaitingOtp` → handled by 014's `Suspend` when 014 lands (not merged).
- Accessibility: the label hint and code field are labelled; focus starts in the code field.

## 5. Functional Requirements

- FR-AUTH-001 — OTP part: prompt for an OTP when the gateway asks for one. (Stored TOTP is 019.)

## 6. Acceptance Criteria

- A password `Connect` has no `--non-inter`; cookie `Connect`s and the probe keep it
  (FR-AUTH-001).
- A fake openconnect that prints `Verification code: ` (no newline) after reading the password
  produces exactly one `OtpRequested` with that label within 1 s; one that prints nothing more
  produces none (FR-AUTH-001).
- `ProvideOtp` in `AwaitingOtp` writes exactly `code\n` to stdin; outside it →
  `NotAwaitingOtp`, nothing written (FR-AUTH-001).
- A code breaking the rule (empty, 65 bytes, a space, CR, LF, NUL, non-ASCII) → `Malformed`,
  nothing written (FR-AUTH-001).
- No `ProvideOtp` within 60 s → teardown and `Exited { OtpTimeout }` (FR-AUTH-001).
- A second prompt, or a prompt during a cookie `Connect` → teardown and
  `Exited { UnexpectedPrompt }`; nothing is written for it (FR-AUTH-001).
- The Agent shows the dialog on `OtpRequested`; `Connect` sends `ProvideOtp`; `Cancel` sends
  `Disconnect` (FR-AUTH-001).
- During a reconnect attempt, `OtpRequested` pauses the policy (no failure counted); timeout, an unexpected
  prompt or cancel → `GaveUp(OtpNeeded)` (FR-AUTH-001).
- The code never appears in logs, errors, `Debug`, or any frame other than `ProvideOtp`; the label
  is shown only in the dialog and never logged (FR-AUTH-001).

## 8. Edge Cases

- Label longer than 80 chars or with ANSI escapes → cut and stripped.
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
- The untrusted-certificate question is never answered: the run ends `Exited { CertUntrusted }`; a prompt after any recorded failure ends with that failure's reason (D3).

## 8b. Hostile shapes

- Guard 1, prompt handling. Threat model: a gateway (or spoofed output) tricking the app into
  sending the code to the wrong field, sending it twice, or showing hostile text. Refused, each a
  §13 test: a second prompt (teardown, nothing written); a prompt before the password was
  written; a prompt in a cookie `Connect`; a label of 10 KiB, with ANSI escapes, with `\0`, with
  RTL override characters (stripped/cut, shown as plain text).
- Guard 2, `ProvideOtp`. Refused: outside `AwaitingOtp`, twice, each code-rule violation, an extra
  field (`field`, `stdin`), before Hello.
- Guard 3, secrecy. The code in logs, errors, `Debug`, or a non-`ProvideOtp` frame — tested with a
  planted code.

## 9. Dependencies

- 012 (dialog plumbing and connect flow; through it every P1 task).

## 9b. Interactions with merged work

- 005's argv closed list: `--non-inter` becomes conditional; its exhaustive token test gains rows.
- 006's stdin handling: stdin stays open for password `Connect`s; the "stdin closed after the
  secret" assertion changes to "closed after the last answer or on teardown".
- 007's parser and state machine: `Prompt`, `AwaitingOtp`, `UnexpectedPrompt`, `OtpTimeout`.
- 010's policy: pause on `OtpRequested`; new give-up reason `OtpNeeded`.
- 015 (not merged): its notice table gains `Code needed for <name>` in 015's own task.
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
