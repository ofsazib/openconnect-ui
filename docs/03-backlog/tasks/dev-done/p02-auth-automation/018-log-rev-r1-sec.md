verdict: PASS
mode: security
pass_sha: 96f26585015426b88118ad87b9593d36a84881e4

# 018 — security pass, round 1

Scope: the security surface of `git diff origin/dev...HEAD`: §8b Guards 1–3 (prompt kind and
acceptance cell, label filter, code rule, `ProvideOtp` state gate and decode), the AGENTS.md
invariants (Helper command set, VPN credentials only in the Keychain/stdin, no personal data or
secrets in logs), `LC_ALL=C`, `--non-inter` dropped for password runs, stdin lifetime. Checks h,
i, k and step 4b only. Checks a–g, 4.0–4.2 are left to the normal review (security mode). Full
gate not run, by policy. run: quick, so no test-related, preflight or baseline.

Read: task doc, plan (D1–D22, Guards, G1a/G1b, Threat & Probe Matrix, Plan fixes 1–3), impl log
r1; code: `core/ipc/{otp,message,session,secret}.rs`, `core/openconnect/{prompt,parser,args}.rs`,
`core/tunnel.rs` (diff), `helper/platform/process.rs`, `helper/tunnel/{mod,start}.rs`,
`helper/server/connection.rs`, `agent/runtime/otp.rs`, `core/otp_prompt` send path; app.md and
README diffs.

## Findings

None blocking.

## Probes (all run; temporary probe files deleted)

Machine probes (core integration probe against `Machine`, `PromptKind`, `OtpLabel`, `decode_request`):

| #           | probe                                                                                                   | result                                                                               |
| ----------- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| M1          | second code prompt while awaiting                                                                       | teardown, no `RequestOtp`, `Exited{UnexpectedPrompt}`                                |
| M2          | `ProvideOtp` twice; `OtpDeadline` after the answer; prompt after the answer                             | 2nd `NotAwaitingOtp`, no `WriteOtp`; deadline no effect; teardown `UnexpectedPrompt` |
| M3          | code prompt in a cookie run                                                                             | teardown `UnexpectedPrompt`                                                          |
| M4          | code prompt with `before_secret`                                                                        | teardown `UnexpectedPrompt`                                                          |
| M5          | code prompt after `Connected`                                                                           | teardown, `was_connected: true`                                                      |
| M6          | prompt in `Starting`, then `Started`                                                                    | Connecting reply, then teardown `UnexpectedPrompt`                                   |
| M7          | `CertUntrusted` recorded + cert question                                                                | `Exited{CertUntrusted}`, no request                                                  |
| M8          | `AuthFailed` recorded + code prompt                                                                     | `Exited{AuthFailed}`, no request                                                     |
| M10/M11/M13 | `ProvideOtp` in Idle, Running(no prompt), Stopping, after Disconnect, after Suspend                     | all `NotAwaitingOtp`, no `WriteOtp`; Suspend ends `Suspended`                        |
| M12         | `Password:`, `Username:`, `GROUP: [a\|b]:`, `Continue:`, `Enter PEM pass phrase:` in the accepting cell | each teardown `UnexpectedPrompt`, no request                                         |

Kind siblings (G1a, class "only a code field is answered"; 24 shapes): `PASSWORD:`, `Password\u{a0}:`,
`Pin or password:`, `Re-enter password:`, `Second password or Password:`, `Pass\u{200b}word code:`,
`Pass\u{ad}word code:`, `Password second:` → SecretField; `user_name code:`, `Username\u{200b}: code:`
→ IdentityField; `Pass word:`, `Passwort:`, `Password1:`, `pwd:`, `Enter PEM/PKCS#12 pass phrase:`,
`SECOND\tPASSWORD:` → Other (refused, fail closed); ANSI-prefixed cert question → CertQuestion;
`Enter PIN:`, `Enter new PIN:`, `second-password:`, `time password time password:` → Code (KL14);
fullwidth `Ｐａｓｓｗｏｒｄ code:` and Cyrillic-a `Pаssword code:` → Code (note N1).

Label filter (G2): U+202E, U+2066/2069, U+200B, U+FEFF, U+0301, C1 CSI U+009B, OSC `ESC ] … BEL`,
DCS, U+2028, NUL → all stripped; `ESC[` alone and 2048 control bytes + `code:` → no label (no prompt,
nothing answered). Kept: U+3164 (Hangul filler, invisible Lo) and U+0345 (combining, Alphabetic) — note N2.
Label `Deserialize`: U+202E, empty, NUL refused.

Decode (G3/G5): `code` null / array / object / `true` / `"12 "` / `\u007f` / lone `\ud800` / `\t`,
duplicate `type`, extra `profile_id`, `Code` key, trailing comma → `Malformed`; `provideotp` →
`UnknownCommand`; `12` → accepted (allowed bytes). `Debug` of `Request::ProvideOtp`,
`TunnelCommand::ProvideOtp`, `OtpRule` error and the serde error (`code refused at line 1 column 14`)
hold no planted code.

Real Helper binary + fake openconnect, separate Unix-socket connections:

| probe                                                             | result                                                                                                          |
| ----------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| two `ProvideOtp` on two connections, released together, ×3 rounds | each round exactly one `Connecting`, one `NotAwaitingOtp`; fake stdin = 2 lines (password + one code), then EOF |
| `ProvideOtp` on the Subscribe connection                          | `Malformed`, closed                                                                                             |
| Helper stderr after the race                                      | no code, no planted label, no password                                                                          |
| prompt `Password:\rVerification code: `                           | refused (K2), `Exited{UnexpectedPrompt}`, stdin = password only                                                 |

Implementer tests rerun as probe evidence (process/socket paths): helper `otp_tests::*` (12),
`otp_e2e` (2), agent `otp_flow` (5) and `runtime::otp` (2): all pass, including
`planted_code_and_label_not_logged`, `planted_code_and_label_absent`, `openconnect_env_pins_c_locale`.

## Invariants (check h)

- Helper command set: `ProvideOtp` decoded with `deny_unknown_fields`, only after `Hello`
  (`OutOfOrder`), `Malformed` in a subscription, oversize / unknown version / wrong peer refused
  (`otp_e2e provide_otp_hostile_frames`); no path, program or argv from the Agent; the code reaches
  only openconnect's stdin and stdin closes after it.
- VPN credentials: argv for a password run has no secret and no `--non-inter`; env exactly
  `PATH`, `STDBUF1=L`, `LC_ALL=C`; `OtpCode` has no `Clone`/`Display`, `Debug` redacted,
  zeroized on drop on every refusal path (actor parks it for one step).
- Logs: new log lines carry event, profile id, kind, outcome or I/O error kind only; the label's
  `Debug` is a char count.
- `make security` passed on HEAD. No new `unsafe`; the only new dependency feature is tokio
  `test-util` (dev-dependency).

## Docs (check i)

app.md:106-115 and README match the code (env list, `NotAwaitingOtp`, `OtpRequested`, stdin
closed after the answer / at teardown / at exit — the actor drops it on `Effect::Signal`, on reap
and in `write_answer`). claims-scan: 111 lines, the 018 code-doc ones cleared as the impl log
says; no new open-set claim broken by a probe.

## Notes (non-blocking)

- N1 accept: K2/K3 match ASCII tokens only, so a gateway label with fullwidth or homoglyph
  `Password` plus a K4 token (`Ｐａｓｓｗｏｒｄ code:`) is answered. The label is gateway text either
  way (a hostile gateway can name a password field `code`), so this is inside KL14 and adds no
  reach; plain non-ASCII password labels without a K4 token are refused (fail closed).
- N2 accept: the label allow-list keeps U+3164 (invisible Hangul filler) and Alphabetic
  combining marks such as U+0345. They render as blank / stacked marks in the quoted hint only;
  §8b's named shapes (ANSI, NUL, RTL, 10 KiB) are all stripped or cut. Defer to a later
  label-hardening task if wanted (drop `Default_Ignorable_Code_Point` and Mn/Me).
- N3 accept: a failure signal arriving while `AwaitingOtp` leaves `ProvideOtp` accepted (the code
  is still written once, then the run exits with the failure). The real openconnect is blocked
  on its stdin read then, so this is not reachable from it, and the code goes only to openconnect.

## Commands run

| command                                                                                                                                        | exit |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                                                             | 0    |
| `make x CMD="cargo test -p ocui-core --test zz_rev018_probe -- --nocapture --test-threads=1"` (first try: lint on a bidi literal in the probe) | 101  |
| same, after the fix                                                                                                                            | 0    |
| `make x CMD="cargo nextest run -p helper -E 'test(/otp_tests::\|binary(otp_e2e)/) \| binary(otp_e2e)'"`                                        | 0    |
| `make x CMD="cargo nextest run -p helper -E 'binary(zz_rev018_probe)' --no-capture"`                                                           | 0    |
| `make x CMD="cargo nextest run -p agent -E 'binary(otp_flow) \| test(/runtime::otp/)'"`                                                        | 0    |
| `rm` of both probe files (tree clean)                                                                                                          | 0    |
| `make security`                                                                                                                                | 0    |
| `node scripts/claims-scan.mjs`                                                                                                                 | 0    |
