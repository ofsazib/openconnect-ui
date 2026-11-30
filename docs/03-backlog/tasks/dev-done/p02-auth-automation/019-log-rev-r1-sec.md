verdict: FAIL
mode: security
pass_sha: ae356c66252a4db6b71f5945cabc9ef3663f1fe2

# 019 — security review, round 1

run: quick. Full gate not run, by policy; security pass, so 4.1–4.2 skipped (normal reviewer runs
them). Scope: secret storage (Keychain record, adapter, Settings field/worker), the outbound
`ProvideOtp` path (`runtime/totp.rs`, `otp_auto`), guards G1–G6, checks h, i, k.

## 4.0 (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

Matrix-row tests (`totp_flow`, `keychain_locked`, `totp::`, `otp_auto::`) via `make x CMD="cargo
nextest …"`: **not run — denied by the permission system** (run: quick). Covered by the parallel
normal review; my own probes below ran out of tree (`/tmp/probe019sec`, path dep on `ocui-core`,
own target dir; deleted at the end).

## Findings (ranked)

### F1 — G3 stored-record allow-list too wide: non-canonical records decode (security guard)

`crates/core/src/totp/record.rs:66-80` (`decode`). The plan's G3 says the closed allow-list is
"the D14 record shape" and "every other byte string → InvalidTotp"; the `decode` doc says bytes
"that are not the record's JSON" are refused. serde's derived `Deserialize` for `In` also accepts
the JSON **sequence** form, and the checks after it do not pin the canonical text. Branch that
lets it through: `serde_json::from_slice::<In>` (line 70) — `deny_unknown_fields` only covers map
keys. Reproduced with `record::decode` (probe crate, `src/main.rs`, RECORD rows):

| shape                                                            | result                                                 |
| ---------------------------------------------------------------- | ------------------------------------------------------ |
| `[1,"GEZD…QOJQ","SHA1",6]` (array form)                          | **Ok** (same key)                                      |
| `{"v":1,"secret":"GEZD…"…}` (escaped char in secret)             | **Ok**                                                 |
| `{"v":1,"secret":"gezd…qojq"…}` (lower-case secret)              | **Ok** (the `=`/space/`-` canonical check misses case) |
| `<good record>   \n` (trailing whitespace)                       | **Ok**                                                 |
| `{"algorithm":"sha1"…}`                                          | InvalidTotp                                            |
| extra field / dup `secret` / dup `v` / `v:2` / `v:"1"` / `v:1.0` | InvalidTotp                                            |
| `digits:7` / `digits:262` / padded / spaced secret               | InvalidTotp                                            |
| trailing garbage / two records / 513 bytes / non-UTF-8 / empty   | InvalidTotp                                            |

Impact is low (a same-user writer can store a valid record anyway, KL 2), but the guard's stated
closed allow-list is open and this is a security guard (`security_sensitive`). Fixed looks like:
after decoding, re-`encode` the `TotpSecret` and refuse (`InvalidTotp`) unless the bytes equal the
input exactly (canonical form; covers all four shapes and any future serde leniency), plus T7 rows
for the four accepted shapes above (`needs permanent test`):

```rust
for raw in [
    format!(r#"[1,"{B32}","SHA1",6]"#),
    format!(r#"{{"v":1,"secret":"G{}","algorithm":"SHA1","digits":6}}"#, &B32[1..]),
    format!(r#"{{"v":1,"secret":"{}","algorithm":"SHA1","digits":6}}"#, B32.to_lowercase()),
    format!(r#"{{"v":1,"secret":"{B32}","algorithm":"SHA1","digits":6}}
"#),
] { assert_eq!(record::decode(raw.as_bytes()).map(drop), Err(CredentialError::InvalidTotp), "{raw}"); }
```

Class: parsed check whose parser accepts more syntaxes than the declared shape.

### F2 — False zeroization claim: the HMAC output copy is not zeroized (plan step not built)

`crates/core/src/totp/mod.rs:10-12` claims "The HMAC state and its output are zeroized on drop
by the RustCrypto crates' `zeroize` feature"; the plan (Core, `code_at`) says "The HMAC output
array is zeroized after truncation". `truncated()` at `mod.rs:192-194` does
`let out = mac.finalize().into_bytes();` — `CtOutput::into_bytes(&self)` returns a **clone**
(`digest-0.11.3/src/mac.rs:207`); the `CtOutput` temporary is zeroized on drop, the `Array<u8, _>`
copy that is read is not (no `ZeroizeOnDrop`/`Drop` for `Array<u8,_>`). Reproduced: compile probe
`src/bin/zprobe.rs` — `z::<ZeroizeOnDrop>(&mac.finalize())` compiles, `z(&mac.finalize().into_bytes())`
fails `E0277: Array<u8, …>: ZeroizeOnDrop is not satisfied`. (The HMAC _state_ is zeroized: the
sha1/sha2 cores implement `Drop` with the feature; that half of the claim holds.) Impact: the
copy reveals only that counter's code, not the key; but the claim is absolute and false (check i),
and the impl log's "for the orchestrator" KL 7 rewrite rests on it. Fixed looks like:
`let out = mac.finalize(); let bytes: &[u8] = out.as_bytes();` (the `CtOutput` stays the only
copy and is zeroized on drop), or `Zeroizing::new(...)` around the array; then the KL 7 rewrite in
the impl log is true. No runtime test possible; a compile-time assertion
(`fn _z<T: ZeroizeOnDrop>(_: &T)` on the value `truncated` reads) in `totp/tests.rs` would hold it.
Class: zeroization claims over copies made by library accessors.

| shape                               | result                                              |
| ----------------------------------- | --------------------------------------------------- |
| `CtOutput` from `finalize()`        | ZeroizeOnDrop (ok)                                  |
| `finalize().into_bytes()` (used)    | **not zeroized**                                    |
| `Hmac<Sha1>` state (cores)          | zeroized on drop (sha1 `Drop for Sha1Core`)         |
| sha2 cores (256/512)                | zeroized on drop                                    |
| `digits` scratch array in `code_at` | zeroized explicitly                                 |
| `value`/`rest` u32 locals           | not zeroized (code value only; already sent) — note |

## Probes (new; all run)

| probe                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | result                                                                                                                                          |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| G1 parser, 70 shapes (§8b list + siblings: NBSP/tab/fullwidth/NUL inside key, unicode-ws edges, 15/16/17/19/22/128/129 chars, 1024/1025 B incl. trimmed whitespace, 1026 B multibyte, 10 KiB, `OTPAUTH://TOTP`, `otpauth:/`, no `/`, `steam`, `javascript:`, `http`, `TESTONLY=1`, `test-only-scheme://x`, dup secret/algorithm/digits/period/issuer, `digits=08/+6/empty`, `period=030/empty`, `Secret=`, `s%65cret`, `%3D` in secret, `#frag`, `&&`, trailing `&`, `?&`, pair without `=`, `issuer=a=b`, label with `/`, 900-char label, spaced/dashed/padded secret in link) | each as plan rule 1–5; no bypass                                                                                                                |
| G1 error texts (Display, Debug, `settings_model::text::totp_text`) for every refused shape                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | no input echoed                                                                                                                                 |
| G3 record (25 shapes)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | see F1                                                                                                                                          |
| G2 Debug: `TotpSecret`, `OtpCode` (`{:?}`/`{:#?}`), `Option<TotpSecret>`, `FormBuffers` with typed key, `AutoOtp`                                                                                                                                                                                                                                                                                                                                                                                                                                                               | redacted / ids only; no key, code or label                                                                                                      |
| `validate` with a bad TOTP + planted text                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | `(Totp, "Not a base32 key")`, no echo                                                                                                           |
| `plan_answer` 0, 26 999, 27 000, 27 001, 29 999, 30 000, 59 999, u64::MAX                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | 27 000 → now; 27 001 → wait 2 999 ms + next counter; no overflow                                                                                |
| G4 race: 200 000 attempts re-armed/disarmed on one thread (Exited, other-Profile AwaitingOtp, Helper down, Quit) while a second thread polls every stale token                                                                                                                                                                                                                                                                                                                                                                                                                  | 0 of 19 365 893 checks live                                                                                                                     |
| G6 S1: Sent → UnexpectedPrompt → next = Dialog; manual round fails again → Dialog; Connected → Read                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | as table                                                                                                                                        |
| G6 S3: `Exited{AuthFailed}` before `TotpDone(Sent)`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | token dead; next = Dialog                                                                                                                       |
| G6 S4/S5/S6: P1 stale `SendFailed` after P2 armed; double request same Profile; manual P1 request while P2 pending                                                                                                                                                                                                                                                                                                                                                                                                                                                              | no dialog; first token dead; P2 disarmed                                                                                                        |
| G6 S7: no TOTP (`NotFound`) → Dialog; user's wrong code `AuthFailed` → next Read (NotFound → Dialog again)                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | as designed                                                                                                                                     |
| G6 S2/S9: Sent → `Exited{Exited{code 1}}` / Sent → `Disconnecting` → `AuthFailed`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | next = Read (automatic) — D3, see notes                                                                                                         |
| `make security`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | exit 2: gitleaks (commits) only, KF-004 (`a4466e6` not an ancestor of HEAD); working-tree gitleaks, cargo audit, cargo deny, osv-scanner: clean |
| Keychain account `-totp` vs enumeration                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | no code parses usernames out of accounts (`belongs_to` prefix only); T9 proptest covers username collision                                      |

Desktop baseline (check h): secret only in Keychain (`set_inner`, service = bundle id); not in
argv/env/files/logs (log lines carry `profile_id`, op, outcome kind, `waited`); Keychain calls off
the main thread (`off_main_thread`, `spawn_blocking_traced`, settings worker); no `unsafe`; no new
IPC message, `ProvideOtp` unchanged; Settings never calls `get_totp`. New deps (hmac, sha1, sha2,
data-encoding, zeroize): RustCrypto / MIT-Apache, pinned in Cargo.lock, cargo deny ok.

## Notes (non-blocking)

- accept (plan review ruled D3): an automatic code whose rejection ends as `Exited{code}` (no
  `Login failed` / `Failed to complete authentication` line) or after a `Disconnecting`/`Suspended`
  leaves the Profile automatic; the reconnect driver retries `Exited{..}` with backoff, so a gateway
  that rejects without a recognised line could see repeated failed logins. Flag: lockout risk;
  _defer_ to a task that treats "Sent, then any exit before Connected" as rejected, if QA sees it.
- accept: `code_at`'s `value`/`rest` u32 locals are not zeroized (the code, already sent).

## Commands run

| command                                                                                   | exit                        |
| ----------------------------------------------------------------------------------------- | --------------------------- |
| `git fetch origin`                                                                        | 0                           |
| `git diff origin/dev...HEAD` (stat, files)                                                | 0                           |
| `cargo run --offline` in `/tmp/probe019sec` (parser, record, Debug, plan, AutoOtp probes) | 0                           |
| `cargo build --offline --bin zprobe` (zeroize compile probe)                              | 101 (expected E0277, F2)    |
| `cargo run --offline --release --bin race` (two-thread token race, Debug, validate)       | 0                           |
| `make x CMD="cargo nextest run … totp_flow / totp / otp_auto / keychain_locked"`          | denied by permission system |
| `node scripts/claims-scan.mjs`                                                            | 0                           |
| `make security`                                                                           | 2 (KF-004 only)             |
| `git merge-base --is-ancestor a4466e6 HEAD`                                               | 1 (not in branch)           |
| `node scripts/test-evidence.mjs check --app app --task-doc …`                             | 0 (reuse: no)               |
