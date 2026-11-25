verdict: FAIL
mode: normal
pass_sha: bb67f1ea4471c1d4f98a6e104f19705d956c2273

# 004 — build review, round 1

run: quick. I did not run the full gate, by policy. Under run: quick, I also did not run `test-related`, preflight or a baseline. I reviewed the branch's working tree as it was left (clean at bb67f1e).

## 4.0 reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## New tests and lint

- fmt, clippy `-D warnings` (all targets, all features) and `cargo check --no-default-features` all passed.
- core `test(credentials)`: 16 of 16 passed.
- agent `keychain_store`, `keychain_locked` and `keychain_main_thread`: 13 of 13 passed.
- `nextest list` for `keychain_main_thread` shows exactly `agent::keychain_main_thread main_thread_check` (the protocol works).
- 4.2 `test-related` was not run (run: quick).
- `make security` passed (exit 0, all scanners).

## Findings (most severe first)

### F1 [wording] Two claims say "once per call/operation", and the code makes more than one OS call

- What's wrong:
  - Task doc §8 Known limit 5 (`docs/03-backlog/tasks/p01-mvp/004-keychain-password-store-per-profile.md:98`) and plan KL10 (`004-log-plan.md:220`) both say "the adapter calls the OS once per operation".
  - `set` makes up to 3 SecItem calls: add, then update on a duplicate, then add again (`crates/agent/src/platform/keychain.rs:96-121`, plan D7).
  - `delete_all_for_profile` makes 1 search plus one `SecItemDelete` per matching item (`keychain.rs:123-149`).
- How it was reproduced: T15 (`set_twice_leaves_one_item_with_exact_attributes`) runs the add→update path, and T19 runs search plus 3 deletes. Both are green.
- The code is right. The calls are bounded and there is no retry loop. Only the claim is false.
- Fix:
  - `004-keychain-password-store-per-profile.md:98`:
    - old: `The adapter calls the OS once per operation and never retries;`
    - new: `The adapter makes a fixed, bounded number of OS calls per operation (get and delete: one; set: at most three, add → update → add; delete_all_for_profile: one search plus one delete per matching item) and never retries;`
  - Same change in `004-log-plan.md:220` (KL10).
- Class: absolute count claims about OS calls.

| shape                                   | result                                         |
| --------------------------------------- | ---------------------------------------------- |
| `get`                                   | 1 call: claim holds                            |
| `delete`                                | 1 call: claim holds                            |
| `set` on a new account                  | 1 call: claim holds                            |
| `set` on an existing account            | 2 calls (add -25299, then update): claim false |
| `set` with a delete racing it           | 3 calls (D7): claim false                      |
| `delete_all_for_profile` with N matches | 1 + N calls: claim false                       |

### F2 [wording] Doc comments on `CredentialError::Locked` / `AccessDenied` contradict the round-1 ruling

- What's wrong:
  - `crates/core/src/credentials/mod.rs:76` says `Locked` means "The keychain is locked and the OS could not prompt". Under the ruling, though, a locked keychain with no prompt answers `-25293` and becomes `AccessDenied`, as T20 asserts and task §8 Known limit 4 states.
  - `mod.rs:79` leaves out the locked-keychain case of `AccessDenied`.
- How it was reproduced: T20, `locked_keychain_without_prompt_refuses_read_and_write_allows_delete`, gets `AccessDenied` with `code=-25293`. My probe also gets `AccessDenied` from `set` of a new account on a locked keychain.
- Fix:
  - `mod.rs:76`:
    - old: `/// The keychain is locked and the OS could not prompt (`errSecInteractionNotAllowed`).`
    - new: `/// The OS answered `errSecInteractionNotAllowed`(it needed a prompt and could not show one). A locked keychain file usually answers`errSecAuthFailed` instead, reported as [`CredentialError::AccessDenied`] (task 004 §8 Known limit 4).`
  - `mod.rs:79`:
    - old: `/// The user cancelled or denied a Keychain prompt (`errSecUserCanceled`, `errSecAuthFailed`).`
    - new: `/// The user cancelled or denied a Keychain prompt, or the keychain is locked and no prompt was possible (`errSecUserCanceled`, `errSecAuthFailed`; the status can't tell these apart).`
- Class: doc text describing the status map.

| shape                                                  | result           |
| ------------------------------------------------------ | ---------------- |
| `Locked` doc vs the -25308 map arm                     | matches          |
| `Locked` doc vs a locked keychain with no prompt (T20) | contradicts      |
| `AccessDenied` doc vs -128                             | matches          |
| `AccessDenied` doc vs -25293 from a Deny               | matches          |
| `AccessDenied` doc vs -25293 from a locked keychain    | missing          |
| `map_status` doc (mod.rs:108)                          | matches the code |

## Probes (new, not in the impl log)

All probes were temporary integration tests on a throwaway keychain, run with user interaction off. The probe file has been deleted.

| probe                                                                                | result                                                                                                    |
| ------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------- |
| A/`alice` vs A/`Alice`: set both, get both, delete `alice`                           | 2 items; each get returns its own value; delete removes only `alice` (account matching is case-sensitive) |
| `alice` vs `ALICE`                                                                   | same: separate items                                                                                      |
| `café` NFC vs NFD                                                                    | separate items; no normalization collision                                                                |
| `alice` vs `alice ` (trailing space)                                                 | separate                                                                                                  |
| `alice` vs ` alice` (leading space)                                                  | separate                                                                                                  |
| `a*` vs `ab` (wildcard char)                                                         | separate; matched literally                                                                               |
| `alice` vs `alic` (prefix)                                                           | separate; exact match                                                                                     |
| `α` vs `Α`                                                                           | separate                                                                                                  |
| username of 256 × U+1D54F (1024 bytes)                                               | set Ok, get Ok, `delete_all` → Ok(1), 0 left                                                              |
| locked keychain: `set` of a new account                                              | `AccessDenied`                                                                                            |
| locked keychain: `get` of an absent account                                          | `NotFound` (existence answered without unlock; same-user only, accept)                                    |
| locked keychain: `delete` absent / `delete_all` of another id                        | `NotFound` / `Ok(0)`, item kept                                                                           |
| `delete_all` racing `set` on 3 accounts, Barrier, 30 iterations each                 | no error; no spin                                                                                         |
| `delete_all(A)` with raw items: no account, `<A>` without a colon, `<A uppercase>:x` | `Ok(0)`; all three kept (G2 default refuses; an attribute-less item is skipped)                           |

## Checks

- §6 AC 1–7: all met by passing tests (T15, T17, T19 plus `delete_removes_only_that_item`, T5/T6/T8, T9/T10, T7/T22/T23, T26). I read the assertions. AC 7 also holds by construction: `grep` finds no `login()` or `SecKeychain::default` under `crates/agent/tests`.
- Test table: I found no gap against §6, §8, §8b, §9b, §13 or `fr_refs` FR-CRED-001. T29 and T33 are N/A, and those hold.
- §13: every line has a test except IPC, which is a holding N/A. The matrix has 13 probes.
- §3 Out of Scope: untouched.
- Invariants:
  - VPN credentials only in the Keychain: no secret in argv, env or logs. Debug is redacted for `Password`, `AccountName`, `MemoryCredentialStore` and `KeychainStore`.
  - Security baseline: no new entry point. The log carries ids and codes only.
- Spec: service, account and label match §4c and FR-CRED-001. The status map matches the ruling.
- Stack checks: no `unsafe`; no `unwrap` or `panic` outside tests; dependencies come from `[workspace.dependencies]`; `nosemgrep` and `#[allow]` lines have reasons.
- Docs: README:102 and app.md:62/148 hold. The claims-scan lines outside the task logs are cleared, except the two wording findings above.

## Notes (non-blocking)

- accept: the G4 main-thread `debug_assert!` covers the four trait methods only. `login()` and `in_file()` (SecKeychainCopyDefault/Open) are unchecked, which is fine: neither prompts, and both are constructors. This affects a guard.
- accept: `get_inner`'s `_ => Other(0)` arm drops an unexpected `SearchResult` without zeroizing it (KL8 covers it).
- defer (009): the user-facing copy for `AccessDenied` should say "unlock or allow access" (orchestrator note already recorded).

## Commands run

| command                                                                                                                                                                                                                         | exit                                             |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------ |
| `git fetch origin && git pull`                                                                                                                                                                                                  | 0                                                |
| `git diff --stat origin/dev...HEAD`                                                                                                                                                                                             | 0                                                |
| `node scripts/test-evidence.mjs check --app app --task-doc …004-….md`                                                                                                                                                           | 1 (reuse: no)                                    |
| `make tools-up`                                                                                                                                                                                                                 | 0                                                |
| `make x CMD="cargo fmt --all --check && cargo clippy … -D warnings && cargo check … --no-default-features"`                                                                                                                     | 0                                                |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(credentials)' && cargo nextest run -p agent --test keychain_store --test keychain_locked --test keychain_main_thread && cargo nextest list … --test keychain_main_thread"` | 0                                                |
| `make x CMD="cargo nextest run -p agent --test zz_review_probe --no-capture"` (temp probe)                                                                                                                                      | 100 (probe-helper indexing bug, fixed and rerun) |
| `make x CMD="… --test zz_review_probe -E 'test(other_class)'"`                                                                                                                                                                  | 0                                                |
| `rm crates/agent/tests/zz_review_probe.rs`                                                                                                                                                                                      | 0                                                |
| `make security`                                                                                                                                                                                                                 | 0                                                |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                  | 0                                                |
