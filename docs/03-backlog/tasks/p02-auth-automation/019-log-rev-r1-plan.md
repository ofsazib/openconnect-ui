verdict: FAIL
mode: plan
pass_sha: 2312f9d

# 019 — plan review, round 1

Read: task doc (full), `019-log-plan.md` (2312f9d), spec §F9 (interface spec lines 72–73),
architecture.md _Data_ (line 49), tech spec security lines 38–39, FR-AUTH-001 row
(requirements.md:148), `general.md` → _Claims and guards_ / _Guards_, 018 task doc (states,
KL 6/17), 011/012 plan logs for `has_password` semantics (exact account `(id, username)`, not a
prefix search, so the new item cannot flip it). No source, tests or probes (plan mode). Full gate
not run, by policy. run: quick.

Every finding below is `[wording]`: the design holds; the plan and task doc text need the exact
edits given. The orchestrator may treat this as PASS with edits.

## Rulings asked for

- **D1 (`<profile-id>:-totp`): accepted.** `totp` is a legal 001 username, so `<id>:totp` would
  be the password account of a user named `totp`; a leading `-` is refused by 001, same rule as
  008's `-session-cookie`, and `-totp` ≠ `-session-cookie`. `grep -rn ':totp' docs` finds no site
  outside the 019 task doc and its logs, so Doc fixes 1–3 are complete for the account name.
- Doc fixes 4, 5, 6, 7, 8, 8b: accepted as written. Doc fix 23 (requirements row unchanged, the
  deviation stays in §14 / KL 3): accepted.
- D2–D14: accepted, with the doc-fix gaps in W2–W4.

## Checklist

| item                            | result                                                                                                                                                                                                                        |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model / refusal shapes | pass — G1–G6 each have invariant, threat line, closed allow-list, refusing default; every §8b shape is a T5 row; unknown constructs `TESTONLY=1`, `test-only-scheme://x` are test-defined; G1 one split rule unspecified (W5) |
| 2 Kinds                         | pass with W5 — parser rules, query keys, algorithms, digits, `ExitReason` (7 named), `TotpOutcome`, `AutoEffect`, `TotpStatus` closed                                                                                         |
| 3 Locks                         | pass — no new lock; `KEYCHAIN_CALLS` shared as before (note N2)                                                                                                                                                               |
| 4 AC → test rows                | pass — AC1–AC7, §8 l1–4, §8b G1/G2, §9b 3 lines, §13 l1–8 each mapped; RFC vectors in T1/T2/T33–T35 checked by hand (T34: 1111111109 = 29 s in → 1000 ms, counter 37037037 → 050471; 1234567887 = 27 s in → left 3000 → now)  |
| 5 Known limits                  | FAIL (wording) — W1 (KL 1 false), W4 (KL 2 extension not carried), W6 (buffers not zeroized beyond KL 7)                                                                                                                      |
| 6 Siblings                      | pass — store impls, closed `CredentialError` tables, `delete_all_for_profile` callers, username Move/DropOld, Duplicate, Import, reconnect driver, 012 `has_password` (exact account, unaffected)                             |
| 7 Doc fixes exact and complete  | FAIL (wording) — W2 (two "only after" sites), W3 (D4 confirm prompt has no row), W4                                                                                                                                           |
| 8 Outbound order                | pass — parse before job, record re-parsed before code, token before encode, reply table closed                                                                                                                                |
| 9 Known traps                   | pass — no stale text                                                                                                                                                                                                          |

Self-review: items 5 and 7 marked pass; W1–W4, W6 fail them.

## Findings (ranked)

### W1 [wording] KL 1 "fails once" is false by the plan's own design

Task doc §8 line 98, plan _Known limits_ 1, QA notes line 135. After the manual success the
Profile is automatic again (G6 `Connected` row), so a skewed clock fails every automatic attempt
that follows a success: auto fail → manual → success → auto fail → … . Each failure also costs a
torn-down connect and a gateway-side failed login.
Fix (task doc §8 line 98–99 and plan KL 1, same text):
old: `1. Codes depend on the Mac's clock; a clock off by more than a period fails once, then the manual dialog takes over.`
new: `1. Codes depend on the Mac's clock; with a clock off by more than a period, every automatic code is rejected: that connect ends AuthFailed, the next attempt shows the manual dialog, and after its success the next connect is automatic again and fails again. Each rejection counts as a failed login at the gateway.`
QA notes line 135: `→ the dialog appears once.` → `→ that connect fails, the next one shows the dialog; after it connects, the following connect fails again.`

| shape                          | result                                         |
| ------------------------------ | ---------------------------------------------- |
| skew, first connect            | auto fails (matches)                           |
| skew, after manual success     | auto again → fails (contradicts "once")        |
| skew, manual code rejected     | stays manual (fine)                            |
| clock fixed after manual round | auto succeeds (fine)                           |
| skew, background reconnect     | reconnect driver `GaveUp` on AuthFailed (fine) |

### W2 [wording] "dialog only after a rejected automatic code" is false at two sites

Task doc §4c line 57–58 and §9b line 124. Per the plan the dialog also opens for a Profile with no
TOTP (NotFound), Keychain locked/denied/InvalidTotp (AC6, T38) and a failed send (D10). No doc fix
row covers either line.

- §4c line 57–58: `018's dialog appears only after a rejected automatic code.` → `018's dialog appears for a Profile without a stored TOTP, after a rejected automatic code (AuthFailed or UnexpectedPrompt), and when the automatic answer cannot be made (Keychain NotFound, locked, denied or an invalid record, or a failed send).`
- §9b line 124: `- 018's dialog is shown only after a rejected automatic code.` → `- 018's dialog is shown for Profiles without a stored TOTP as before; with one, only after a rejected automatic code or when the automatic answer cannot be made (Keychain error, invalid record, failed send).`
  | shape                                      | dialog?           |
  | ------------------------------------------ | ----------------- |
  | no TOTP stored                             | yes (NotFound)    |
  | Keychain locked / denied                   | yes               |
  | corrupt record                             | yes (InvalidTotp) |
  | send `Refused{NotConnected}` / socket gone | yes (D10)         |
  | rejected automatic code                    | yes               |

### W3 [wording] D4 (Remove TOTP is confirmed) has no Doc fixes row

Task doc §2 line 38–39: old `when one is stored the field shows \`••••••\` and a \`Remove TOTP\` button;`→ new`when one is stored the field shows \`••••••\` and a \`Remove TOTP\` button, confirmed by the prompt \`Remove the saved TOTP secret for "<name>"?\` (\`Remove\` default / \`Cancel\`);`
Siblings: Forget prompt text and Delete prompt text change (Doc fixes 14/15 cover code; task doc
does not quote them — fine).

### W4 [wording] KL 2 extension not carried to the task doc

Plan KL 2 adds "a same-user process can also write a valid record", and G3 cites it as "(KL 2)",
but Doc fix 5 copies only KL 4–9. Add a Doc fixes row: task doc §8 line 100–101 old `can generate codes — the same trust as the password item.` → new `can generate codes — the same trust as the password item; a same-user process that can write the item can also store a valid record of its own.`

### W5 [wording] G1 rule 4: where a query pair splits is unstated

`secret=<key>====` (padded secret in a link, common in exported links) is accepted only if a pair
splits at its **first** `=`; the plan says only "a pair without `=` → BadQuery". Plan rule 4:
old `The query splits on \`&\`; an empty pair or a pair without \`=\` → \`BadQuery\`;`→ new`The query splits on \`&\`; each pair splits at its first \`=\` (key before, value after, the value may hold more \`=\`); an empty pair or a pair without \`=\` → \`BadQuery\`;`and add to T4:`otpauth://totp/x?secret=<32-char key>====`→ same key bytes as the unpadded row; to T5:`secret==KEY…`→ BadBase32 (interior`=`).

| shape            | rule-4 result               |
| ---------------- | --------------------------- |
| `secret=KEY====` | depends on split (unstated) |
| `secret==KEY`    | depends on split            |
| `issuer=a=b`     | depends on split            |
| `secret=`        | KeyTooShort (stated)        |
| `&secret=KEY`    | BadQuery (stated)           |

### W6 [wording] Zeroizing claim stops at the parser; record and Keychain copies not stated

G2 lists `Zeroizing` buffers as mechanism, rule 5 makes parser buffers zeroizing, but the record
path is open: serde_json decoding `"secret"` into a plain `String`, `data-encoding`'s `encode`
returning a plain `String`, and the security-framework read's `Vec<u8>` before wrapping. KL 7
names only the HMAC state. Plan text:

- `record::encode` bullet, append: `the base32 text is written with \`BASE32_NOPAD.encode_append\` into a \`Zeroizing<String>\`; \`record::decode\` deserializes \`secret\` into \`Zeroizing<String>\` (zeroize's \`serde\` feature).`
- KL 7 old `The HMAC crate's internal key-derived state (inner / outer pads) is not zeroized by this code; it lives for one \`code_at\` call.`→ new`The HMAC crate's internal key-derived state (inner / outer pads), and the transient copies serde_json and security-framework make inside one encode, decode or Keychain read, are not zeroized by this code; each lives for one call.`

## Notes (non-blocking)

- N1 accept: a corrected TOTP saved while the Profile is in `manual` still gets one dialog until a
  `Connected` (the flag is in `AutoOtp`, Settings does not clear it). Consistent with "one manual
  round"; implementer may state it under KL 6.
- N2 accept: a `get_totp` that waits on a macOS Keychain prompt holds `KEYCHAIN_CALLS`, so Settings
  jobs queue behind it (bounded by the user's answer); KL 4 covers the dialog delay only. Flag: lock.
- N3 accept: 018 KL 6 (Agent subscribes during `AwaitingOtp`, no `OtpRequested`) also means no
  automatic answer in that case; inherited, ends in `OtpTimeout`.

## Commands run

| command                                            | exit         |
| -------------------------------------------------- | ------------ |
| `git fetch origin`                                 | 0            |
| `git log --oneline -1 2312f9d`                     | 0            |
| `git diff origin/dev...HEAD --stat`                | 0            |
| `git status --short`                               | 0            |
| `grep -rn ':totp' docs` (non-019)                  | 1 (no match) |
| `grep` of spec / requirements / 011, 012, 018 docs | 0            |
