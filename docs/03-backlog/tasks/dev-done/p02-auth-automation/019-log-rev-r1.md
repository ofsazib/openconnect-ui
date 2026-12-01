verdict: FAIL
mode: normal
pass_sha: ae356c66252a4db6b71f5945cabc9ef3663f1fe2

run: quick

# 019 — code review, round 1

Read: the task doc, `019-log-plan.md`, `019-log-rev-r1-plan.md`, `019-log-imp-r1.md`,
`019-log-orch.md`, `general.md`, `app.md`, `stack-checks.md` (app), `AGENT-RULES.md`, the
`reviewer-rare.md` sections Guard probes, Security baseline invariants, Security and data loss
check, State matrix and Process findings, the FR-AUTH-001 row (task doc §14), and the diff
`origin/dev...HEAD`. I also read the `hmac` 0.13.0, `digest` 0.11.3, `sha1` 0.11.0, `sha2` 0.11.2,
`block-buffer` 0.12.1 and `hybrid-array` 0.4.15 sources for the zeroize claims.
Full gate not run, by policy; scoped to the diff via test-related. Run level quick: preflight and
test-related not run (run level quick). I ran no tests, as quick requires. Test evidence is the
implementer's _Commands run_: 228d220 and the merged 6f20024 (HEAD changes only log files after
6f20024).

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## New tests / 4.2

- New and changed tests: not run (quick). Implementer evidence at 6f20024: fmt, clippy and check
  exit 0. nextest ran 342 tests: 341 passed, and the 1 failure is `boundaries
core_has_no_os_or_runtime_dependency`, which is known (KF-003).
- test-related: not run (run level quick).
- `make security` (rerun by me at ae356c6): exit 2. cargo audit, cargo deny, osv-scanner, semgrep
  and the gitleaks working-tree scan are clean. The only failure is gitleaks (commits) on
  `tests/it/ocserv/it-user.env`, commit a4466e6, on the local task/016 branch. That is known
  (KF-004).
- Claims list `node scripts/claims-scan.mjs`: 99 lines. The task-doc lines edited in 848decf are
  cleared like this:

| line                                                                       | cleared by                                                                                                      |
| -------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| task doc :33 (otpauth form, each key at most once, no other key)           | T5 Duplicate rows (secret, digits, issuer twice) and UnknownParameter rows; probes R10, R20, R23, R24           |
| task doc :56 (when the dialog appears)                                     | T36 (AuthFailed, UnexpectedPrompt), T38 (NotFound, Locked, AccessDenied, InvalidTotp, Other), T39 (failed send) |
| task doc :60 (Keychain item only; nothing in files, argv, env or logs)     | T23, T25, T43, T31                                                                                              |
| task doc :96 KL 1                                                          | Known limit; mechanism in T36                                                                                   |
| task doc :100 KL 4                                                         | **not cleared: F4**                                                                                             |
| task doc :106 KL 6                                                         | `AutoOtp.manual` is an in-memory `BTreeSet`; T14                                                                |
| task doc :108 KL 7                                                         | **not cleared: F1**                                                                                             |
| task doc :110 KL 8                                                         | Known limit; the gate is checked in T40, T44, T45                                                               |
| task doc :138 §9b                                                          | T36, T38, T39                                                                                                   |
| `totp/mod.rs:10-12` "The HMAC state and its output are zeroized on drop"   | **false: F1**                                                                                                   |
| `record.rs` "decode refuses unknown fields … every refusal is InvalidTotp" | **too wide: F2**                                                                                                |

## Findings (most severe first)

### F1 — The HMAC output is never zeroized. The `totp/mod.rs` claim, the plan step and Known limit 7 are false or stale.

- `crates/core/src/totp/mod.rs:205-206` (`truncated`):
  `let out = mac.finalize().into_bytes();`. Here `digest::CtOutput::into_bytes(&self)` returns
  `self.bytes.clone()` (digest-0.11.3/src/mac.rs:207). Only the `CtOutput` temporary is zeroized
  on drop. The copy `out` is a `hybrid_array::Array<u8, _>`, which has no Drop and does not
  implement `ZeroizeOnDrop` (probe Z3: compile error E0277). `code_at` never zeroizes it either.
  The plan (_Architecture_, `code_at`) says "The HMAC output array is zeroized after truncation".
  That step was missed with no justification.
- The `hmac` crate itself never zeroizes the key blocks XORed with the pads. In
  `HmacCore::new_from_slice` (hmac-0.13.0/src/block_api.rs:53-68), `buf` from `get_der_key`
  holds key⊕ipad and then key⊕opad on the stack. The inner hash `hash` in `finalize_fixed_core`
  is not zeroized either. With the `zeroize` feature, only the hash cores (`Sha1Core` and
  `Sha256VarCore`/`Sha512VarCore` Drop) and the `BlockBuffer` Drop are zeroized. `Hmac<D>` does
  not even carry the `ZeroizeOnDrop` marker (probe Z1).
- So the comment at `totp/mod.rs:11-12` ("The HMAC state and its output are zeroized on drop by
  the RustCrypto crates' `zeroize` feature") is false for the output and for the pad blocks.
  The impl log clears it only by "features = zeroize". **The implementer's suggested KL 7 text is
  rejected**: it drops the HMAC part, and part of the HMAC state is still not zeroized.
- Fixed means:
  - code: in `truncated`, zeroize the output after reading the four bytes. For example, bind
    `let mut out = …;`, compute the value, then `zeroize::Zeroize::zeroize(out.as_mut_slice());`.
  - `crates/core/src/totp/mod.rs:11-12`: old `The HMAC state and its output are zeroized on drop by the \`RustCrypto\` crates' \`zeroize\` feature.`→ new`The HMAC hash states are zeroized on drop by the \`zeroize\` feature of \`hmac\` / \`sha1\` / \`sha2\`, and [\`code_at\`] zeroizes the HMAC output after truncation; the key blocks the \`hmac\` crate XORs with the inner / outer pads, and its inner hash, are not (Known limit 7).`
  - task doc :108 and plan :339, the same text: old `7. The HMAC crate's internal key-derived state (inner / outer pads), and the transient copies serde_json and security-framework make inside one encode, decode or Keychain read, are not zeroized by this code; each lives for one call.` → new `7. Inside the \`hmac\` crate, the key blocks XORed with the inner / outer pads (built in \`new_from_slice\`) and the inner hash are not zeroized (the hash states are, through the \`zeroize\` feature of \`hmac\` / \`sha1\` / \`sha2\`; \`code_at\` zeroizes the HMAC output); nor are the transient copies serde_json and security-framework make inside one encode, decode or Keychain read. Each lives for one call.`
- Class: a secrecy claim cleared by configuration, not checked against the code path.

| shape                                                    | result                                                            |
| -------------------------------------------------------- | ----------------------------------------------------------------- |
| Z1 `Hmac<Sha1>: ZeroizeOnDrop`                           | not implemented (E0277); its cores zeroize through their own Drop |
| Z2 `CtOutput` (the `finalize()` temporary)               | ZeroizeOnDrop: zeroized                                           |
| Z3 `finalize().into_bytes()` copy (what `code_at` keeps) | not ZeroizeOnDrop (E0277); never zeroized                         |
| `get_der_key` block, key⊕ipad / key⊕opad (source)        | plain stack `Block<D>`, not zeroized                              |
| inner hash `hash` in `finalize_fixed_core` (source)      | plain `Output`, not zeroized                                      |
| `digits` array in `code_at`                              | zeroized (explicit)                                               |

Probe Z3 (compile-only, `crates/core/examples/`, `cargo check -p ocui-core --example …`):

```rust
use hmac::{KeyInit, Mac};
fn zod<T: zeroize::ZeroizeOnDrop>(_: &T) {}
fn main() {
    let mut m = <hmac::Hmac<sha1::Sha1> as KeyInit>::new_from_slice(b"k").unwrap();
    m.update(b"x");
    let out = m.finalize().into_bytes();
    zod(&out); // E0277: Array<u8, _>: ZeroizeOnDrop not satisfied
}
```

### F2 — Guard G3 (stored record) accepts a JSON array: the default branch is too wide.

- `crates/core/src/totp/record.rs:73` (`decode`): `serde_json::from_slice::<In>` uses serde's
  derived `Deserialize`. That derive takes a sequence as well as a map, so
  `[1,"<KEY>","SHA1",6]` decodes to a valid `TotpSecret`. `deny_unknown_fields` has no effect on
  that path.
- The plan's G3 allow-list is "the D14 record shape" with "every other byte string →
  `InvalidTotp`", and the module doc says the record is the JSON object
  `{"v":1,"secret":…,"algorithm":…,"digits":…}`. The array is neither.
- The impact is limited: the values still pass the v, base32, algorithm and digits checks, and a
  same-user writer is KL 2. But this is a security guard in a `security_sensitive` task, and the
  allow-list lets through a shape outside it.
- Reproduced by probe R-series, listed below.
- Fixed means: only a JSON object passes. For example, a hand-written `Deserialize` for `In` that
  calls `deserialize_map` (or `deserialize_struct` with a visitor that has no `visit_seq`). Add T7
  rows for `[1,"<KEY>","SHA1",6]` and the padded form `[ 1 , … ]`, each → `Err(InvalidTotp)`.
- Class: a fail-open default in the guard, at `record.rs:73` (serde's derived seq form).

| shape                                                                    | result                          |
| ------------------------------------------------------------------------ | ------------------------------- |
| `[1,"KEY","SHA1",6]`                                                     | **Ok((Sha1, Six))**: bypass     |
| `[1,"KEY","SHA256",8]`                                                   | **Ok((Sha256, Eight))**: bypass |
| `[ 1 , "KEY" , "SHA1" , 6 ]`                                             | **Ok**: bypass                  |
| `[1,"KEY","SHA1",6,7]`                                                   | InvalidTotp                     |
| `[1,"KEY","SHA1"]`                                                       | InvalidTotp                     |
| `[2,"KEY","SHA1",6]`                                                     | InvalidTotp                     |
| `{"v":1,"v":1,…}` (duplicate key)                                        | InvalidTotp                     |
| `{"v":"1",…}` / `"digits":"6"` / `"v":true` / `"digits":6.0` / `"v":257` | InvalidTotp                     |
| `{"secret":null,…}` / `"secret":["KEY"]`                                 | InvalidTotp                     |
| `{…}[]` (trailing value)                                                 | InvalidTotp                     |

Probe (needs permanent test, as T7 rows):

```rust
let k = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
assert_eq!(record::decode(format!(r#"[1,"{k}","SHA1",6]"#).as_bytes()).map(drop), Err(CredentialError::InvalidTotp));
assert_eq!(record::decode(format!(r#" [ 1 , "{k}" , "SHA256" , 8 ] "#).as_bytes()).map(drop), Err(CredentialError::InvalidTotp));
```

### F3 — The stored record's encode/decode has no proptest round trip (`general.md` → app test checklist).

- `general.md`, app line: "each new parser or decoder of outside input has refused-input tests
  … and a `proptest` round trip where encode/decode or ordering rules apply."
- `totp::record` is an encode/decode pair over Keychain data, and G3 treats that data as outside
  input. T7 round-trips one fixed secret only. `grep -rn proptest crates/core/src/totp
crates/core/src/otp_auto` finds nothing. The plan's Test table has no row for it, so a2 also
  fails.
- Fixed means: add a proptest in `totp/tests.rs` over key bytes (10–80 bytes) × the 3
  algorithms × the 2 digit counts. Check that `decode(encode(s))` gives the same `algorithm`,
  `digits` and key bytes, and the same `code_at` for an arbitrary counter. Then add a Test table
  row for it.
- Class: a checklist line with no row in the Test table.

| shape                      | result                                     |
| -------------------------- | ------------------------------------------ |
| record encode/decode (new) | fixed round trip only (T7); no proptest    |
| `parse_input` (ordering)   | 3 fixed orders (T4); acceptable as a table |
| `AccountName::totp`        | proptest present (T9)                      |
| IPC frame `ProvideOtp`     | unchanged (018's tests)                    |
| `TotpInputError` texts     | table (T5)                                 |

### F4 [wording] — Known limit 4 says "every code prompt" costs a Keychain read, but prompts in the manual round read nothing.

`AutoOtp::on_requested` (`crates/core/src/otp_auto/mod.rs`, the `manual.contains` branch) returns
`Dialog` with no `ReadTotp` (T14, T36).

- Task doc :100 and plan :331, the same text: old `4. Every code prompt costs one Keychain read on a worker before the dialog opens, also for a` → new `4. Every code prompt of a Profile not in its manual round costs one Keychain read on a worker before the dialog opens, also for a`. The rest of the item is unchanged.

| shape                                 | Keychain read?   |
| ------------------------------------- | ---------------- |
| automatic Profile, TOTP stored        | yes              |
| automatic Profile, no TOTP (NotFound) | yes              |
| Profile in its manual round           | no               |
| Keychain locked                       | yes, then dialog |
| prompt after Helper down/up           | yes              |

### F5 [wording] — The TOTP "too long" text says characters, but the cap is 1024 bytes.

`parse_input` checks `input.len()` in bytes. A non-ASCII paste of 600 characters (1200 bytes)
gets "At most 1024 characters", which is false. The password field's text for the same kind of
cap is "At most 1024 bytes". No test asserts the TOTP text.

- `crates/core/src/settings_model/text.rs:83`: old `TotpInputError::TooLong => "At most 1024 characters",` → new `TotpInputError::TooLong => "At most 1024 bytes",`

| shape                                           | text true?           |
| ----------------------------------------------- | -------------------- |
| 1025 ASCII bytes                                | yes                  |
| 600 two-byte chars                              | no                   |
| 10 KiB paste                                    | yes                  |
| password field 1025 bytes                       | "bytes" (consistent) |
| Display of `TooLong` ("longer than 1024 bytes") | yes                  |

## Probes (new; the plan's matrix rows are tests: not run, quick)

| probe                                                                    | result                                                                                   |
| ------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------- |
| R1 `otpauth://totp/x?secret=KEY#frag`                                    | BadBase32                                                                                |
| R2 `otpauth:/totp/x?secret=KEY`                                          | NotSupportedLink                                                                         |
| R3 `otpauth://totp?secret=KEY`                                           | BadLink                                                                                  |
| R4 `otpauth://totp/x/y?secret=KEY`                                       | Ok (label ignored)                                                                       |
| R5 `…&issuer=` (empty)                                                   | Ok (ignored)                                                                             |
| R6–R8 empty `period=` / `digits=` / `algorithm=`                         | BadPeriod / BadDigits / BadAlgorithm                                                     |
| R9 `?=KEY`                                                               | UnknownParameter                                                                         |
| R10 `algorithm=SHA1\0`                                                   | BadAlgorithm                                                                             |
| R11 full-width `Ａ` in the key                                           | BadBase32                                                                                |
| R12 `otpauth\u{200b}://…`                                                | NotSupportedLink                                                                         |
| R13 leading BOM                                                          | BadBase32                                                                                |
| R14 interior `\t`                                                        | BadBase32                                                                                |
| R15 129 chars + `====`                                                   | KeyTooLong                                                                               |
| R16 `algorithm=SHA-1`                                                    | BadAlgorithm                                                                             |
| R17 `digits=+6`                                                          | BadDigits                                                                                |
| R18 `period=30.0`                                                        | BadPeriod                                                                                |
| R19 `secret=%20KEY`                                                      | BadBase32                                                                                |
| R20 `counter=1`                                                          | UnknownParameter                                                                         |
| R21 link with surrounding spaces                                         | Ok (trimmed)                                                                             |
| R22 trailing U+00A0                                                      | BadBase32                                                                                |
| R23 `SECRET=` / R24 `Issuer=`                                            | UnknownParameter                                                                         |
| record: lowercase secret                                                 | Ok (same rule as the parser, D14)                                                        |
| record: array forms                                                      | **bypass (F2)**                                                                          |
| record: other mistyped / duplicate / trailing forms                      | InvalidTotp (F2 table)                                                                   |
| Z1–Z3 zeroize markers                                                    | F1 table                                                                                 |
| state matrix (request × manual/auto × store result × send reply × token) | not run (quick); implementer evidence: T13, T38, T39, T40 in the 342-test run at 6f20024 |

## Checks

- a. ACs 1–7: each has a test row with real assertions (T1–T2, T4–T5/T17, T10/T23/T27–T30,
  T33–T35, T36–T37, T24/T38, T22/T25/T43). Passing rests on the implementer's run (quick).
- a2. Test table: missing the proptest row (F3). The other sources map.
- b. §13 lines 1–8 map. The guard tables have fail-closed rows, except G3 (F2).
- c. Out of Scope: no `--token-mode` / `--token-secret`, no HOTP and no QR code. OK.
- d. Invariants: VPN credentials only in the Keychain holds (Keychain item only; the code is
  only in the `ProvideOtp` frame, T43). The Helper command set is unchanged (no new message).
  Security baseline: the new input is size-limited (1024 bytes / 512-byte record). Logs carry
  ids and kinds only.
- e. Provisioning: none.
- f. Spec terms: Profile, Agent, Helper and Tunnel are used. The §F9 deviation is recorded
  (KL 3, §14).
- g. Stack checks: no new `unsafe`; the one `expect` has a stated reason; dependencies come
  through `[workspace.dependencies]`; Keychain work is off the main thread (T42).
- h. `make security` passes except KF-004 (known). Desktop baseline: secrets only in the
  Keychain, no UI-thread blocking, no comparison of secrets. Memory hygiene: F1.
- i. Docs: F1, F4 and F5. Plan Doc fixes 9–22 are present.
- Plan deviation: the `zeroize` feature of hmac/sha1/sha2 is justified (it adds zeroization),
  but the claims built on it are wrong (F1).

## Notes (non-blocking)

- accept: `settings_worker::save`, the `saved_username` → `None` branch, drops a typed TOTP with
  `failed: None` (status Unknown, no banner). It cannot happen in practice (same thread: the
  write and then the list).
- accept: `AutoOtp` sets `answered` when the request arrives, so an `AuthFailed` that ends the
  connect before the automatic code was sent (for example during a slow Keychain read) still
  makes the Profile manual. That costs at most one extra dialog, which fits "one manual round".
- accept: `record::decode` accepts a lowercase `secret` (encode always writes uppercase). This is
  the parser's own rule (D14).
- defer (KF-003 tracking task): the `boundaries` test this diff extends stays red on `quick-xml`,
  so its new allow-list entries are not proven green.
- flag (lock), accept, already KL 10: `get_totp` holds `KEYCHAIN_CALLS` during a macOS prompt.

## Commands run

| command                                                                                                                   | exit                               |
| ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| `git fetch origin`                                                                                                        | 0                                  |
| `git diff origin/dev...HEAD` (stat and per file)                                                                          | 0                                  |
| `node scripts/test-evidence.mjs check --app app --task-doc …019-….md`                                                     | 1 (reuse: no)                      |
| `make tools-up`                                                                                                           | 0                                  |
| `node scripts/claims-scan.mjs`                                                                                            | 0 (99 lines)                       |
| `make x CMD="cargo run -q -p ocui-core --example zz_review_probe_019"` (parser and record probes; temporary file deleted) | 0                                  |
| same, record sibling shapes                                                                                               | 0                                  |
| `make x CMD="cargo check -q -p ocui-core --example zz_review_probe_019"` (zeroize compile probe; expected E0277; deleted) | 101 (expected)                     |
| `make security`                                                                                                           | 2 (gitleaks commits = KF-004 only) |
| `git diff --stat 6f20024..HEAD`, `git rev-list --count HEAD..origin/dev`                                                  | 0 (logs only; 0 behind)            |
