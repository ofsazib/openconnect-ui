# 004 — review round 1, security pass

verdict: FAIL
mode: security
pass_sha: bb67f1ea4471c1d4f98a6e104f19705d956c2273

run: quick. Full gate not run, by policy. This is a security pass (reviewer-rare _Security pass_), so 4.0–4.2 and checks a–g are skipped and the normal review runs them. In scope: the secret storage (`crates/agent/src/platform/keychain.rs`, `crates/core/src/credentials/*`), guards G1–G4 and P13, logs and errors, `make security`, and the claims in the diff. Probes ran from a scratch crate outside the worktree (`/tmp/ocui004-probe`, path deps on the branch crates, now deleted), so the tree stayed clean for the parallel reviewer.

## Findings (most severe first)

### F1. Fail-open keychain target: `KeychainStore::in_file` accepts a keychain that doesn't resolve, and `set` then writes the password into the user's login keychain

- Where: `crates/agent/src/platform/keychain.rs:52-55` (`in_file` returns `Ok` for any path because `SecKeychainOpen` doesn't check that the file exists) and `:77` (`Location::FileKeychain`: `SecItemAdd` with an unresolvable `kSecUseKeychain` falls back to the default keychain). The module doc at `:4-6` says "Every call names the one keychain the store holds". That is false for `add`.
- Repro: `KeychainStore::in_file("<tmp>/missing.keychain")` then `set(a, "ocui-probe", pw)` returns `Ok(())`. `get` on the same store returns `NotFound`, because the search uses the unresolvable keychain. `security find-generic-password -s dev.ofsazib.openconnect-ui -a <a>:ocui-probe` finds the item in `~/Library/Keychains/login.keychain-db`. The password is now outside the keychain the store owns. `delete` and `delete_all_for_profile` on that store can't remove it, so a later "Forget password" would leave it behind. A test whose throwaway path is wrong writes a secret into the developer's login keychain. Only the `Throwaway` helper creating the file first keeps README.md:101-104 ("never open the login keychain") and P13 true. The adapter adds no protection of its own.
- Class: every operation of one store must target the one keychain the store holds. A keychain that can't be resolved must be refused (fail closed), never replaced by the default.
- Fixed looks like: `in_file` (and `login`) refuse a keychain that doesn't resolve. For example, check that the path is a regular file and that `SecKeychainGetStatus` returns `Ok`, and map `errSecNoSuchKeychain` (-25294) to a typed error. Alternatively, `set` must not add through a keychain ref that can't be searched. Add a table test over the shapes below that asserts `in_file` → `Err` and that no `set` happens. The refusal happens before any write, so the test never needs to read the login keychain.
- Sibling table (each item the probe wrote was deleted from the login keychain right away; a final check found 0 items left):

| shape                                      | result                                                                        |
| ------------------------------------------ | ----------------------------------------------------------------------------- |
| missing file in a temp dir                 | `in_file` Ok; `set` Ok; same-store `get` NotFound; **item in login keychain** |
| directory path                             | same: **item in login keychain**                                              |
| non-keychain file (`b"not a keychain"`)    | same: **item in login keychain**                                              |
| relative missing path `nope-ocui.keychain` | same: **item in login keychain**                                              |
| empty path `""`                            | same: **item in login keychain**                                              |
| path under `/nonexistent/` (first probe)   | same: **item in login keychain**                                              |
| keychain file deleted after `in_file`      | `set` → `Other(100002)`; nothing in login keychain                            |
| control: valid throwaway                   | `set` Ok; nothing in login keychain                                           |

- Probe, `needs permanent test` (run on a worker thread with interaction off):

```rust
let dir = tempfile::tempdir().unwrap();
for p in [dir.path().join("missing.keychain"), dir.path().to_path_buf(), PathBuf::from("")] {
    assert!(KeychainStore::in_file(&p).is_err(), "{p:?} must be refused, not fall back to the default keychain");
}
```

### F2. Overlapping `set`/`delete` makes `set` fail with `Other(-67701)`, so T24 is flaky (5 of 20 runs fail)

- Where: `crates/agent/src/platform/keychain.rs:106-117` (`set_inner`). It handles only `ITEM_NOT_FOUND` from `update_item` and `DUPLICATE_ITEM` from the first `add`. A record deleted during the update comes back as `errSecInvalidRecord` (-67701). A re-add that races another add comes back as `-25299`. Both surface as `Other(code)`. The test `crates/agent/tests/keychain_store.rs:280` does `.unwrap()` on `set` while `delete` runs.
- Repro: `make x CMD="cargo nextest run --all-features --locked -p agent --test keychain_store -E 'test(overlapping_sets_leave_one_item)'"` run 20 times failed 5 times. Every failure was `called Result::unwrap() on an Err value: Other(-67701)` at keychain_store.rs:280:51.
- Class: mapping OS status codes from racing writes in `set`. A valid `set` that overlaps a `delete` or another `set` must either succeed or return a defined error, and the test must assert that contract.
- Fixed looks like: `set_inner` treats `-67701` from the update like `ITEM_NOT_FOUND` (one re-add) and treats `DUPLICATE_ITEM` on the re-add as one final update, still with no loop. Or the task doc and T24 define the error a racing `set` may return. Either way, T24 passes in ≥ 50 back-to-back runs. Plan P6 ("one item at most; no spin") still holds; this finding is about the result of `set`.
- Sibling table:

| shape                                                                      | result                                                    |
| -------------------------------------------------------------------------- | --------------------------------------------------------- |
| T24 first half: 2 threads, one store, `set`/`set` × 20                     | no error in 20 runs                                       |
| T24 second half: 2 threads, one store, `set`/`delete` × 20, run 20 times   | **5/20 runs fail, `Other(-67701)`**                       |
| same shape, 30 runs from the scratch crate                                 | **2 `set` errors `Other(-67701)` in 600 calls**           |
| 4 threads, 4 separate `KeychainStore`s, `set` × 25 plus `delete` every 5th | **`Other(-67701)` × 3, `Other(-25299)` × 2**; 1 item left |
| `set` over an item deleted outside, no race (T18 path)                     | adds; fine                                                |

### F3. [wording] Known limit 5 says the adapter "calls the OS once per operation", which is false for `set` and `delete_all_for_profile`

- Where: `docs/03-backlog/tasks/p01-mvp/004-keychain-password-store-per-profile.md:98`. `set` makes up to 3 OS calls: add, update, re-add (`keychain.rs:101-117`). `delete_all_for_profile` makes 1 search plus 1 delete per matching item (`:121-143`). The no-retry part of the sentence is true.
- Replacement, old → new: "The adapter calls the OS once per operation and never retries;" → "The adapter makes a fixed number of OS calls per operation (`get` and `delete`: one; `set`: an add, then on a duplicate one update and at most one re-add; `delete_all_for_profile`: one search, then one delete per matching item) and never retries on an error;"
- Sibling table:

| shape                                      | result                             |
| ------------------------------------------ | ---------------------------------- |
| `get`                                      | 1 call; claim holds                |
| `delete`                                   | 1 call; claim holds                |
| `set`, new item                            | 1 call                             |
| `set`, existing item                       | 2 calls (add → duplicate → update) |
| `set`, item deleted between add and update | 3 calls                            |
| `delete_all_for_profile`, n items          | 1 + n calls                        |

## Probes (new or different from the impl log)

| #      | probe                                                                                                                   | result                                                                                                 |
| ------ | ----------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| S1     | `set(A,"Alice")`, then `get`/`delete(A,"alice")`; `set(A,"alice")`                                                      | `NotFound` / `NotFound`; Alice kept; 2 items (account match is case-sensitive)                         |
| S2     | `set` NFC `josé`, `get` NFD `josé`                                                                                      | `NotFound` (no normalization collision)                                                                |
| S3     | trailing-space username; raw `<A>:bobx`, then `get(A,"bob")`/`get(A,"bo")`                                              | `NotFound` for all (no prefix match in the OS query)                                                   |
| S4     | same account under services `DEV.OFSAZIB.OPENCONNECT-UI`, `…openconnect-ui.evil`, `…openconnect`, `…openconnect-ui `    | `get` NotFound, `delete` NotFound, `delete_all` Ok(0); 4/4 kept                                        |
| S5     | accounts `<A-UPPER>:x`, ` <A>:x`, `<A>` (no colon), B's username `<A>:x`, plus `<A>:x`                                  | `delete_all(A)` removes exactly 1; 4 left; B's item still readable                                     |
| S6     | 256-emoji username (1024-byte username, 1061-byte account), 1023-byte € password                                        | round trip Ok                                                                                          |
| S7     | `capture_logs()` over set/get/missing get/stored `secret\n`/delete ×2/delete_all/locked get+set; errors' Debug included | no password, username, label or account text; 9 lines carry `op`, `profile_id`, `outcome`, `code` only |
| S8–S8f | `in_file` on keychains that can't be resolved                                                                           | F1                                                                                                     |
| S9     | concurrent set/delete                                                                                                   | F2                                                                                                     |
| S10    | `set` over a raw item with no label                                                                                     | label rewritten to `OpenConnect UI — <id>`, new data                                                   |
| S11    | diff scan: `unsafe`, `env::`, `Command::new`, prints                                                                    | no `unsafe`; `env::args` and `/usr/bin/security` (fixed args) only in tests                            |
| S12    | locked keychain, `get` of an absent item                                                                                | `NotFound` without unlock (file-keychain attributes are not encrypted)                                 |

## Checks h, i, k

- h: `make security` exit 0 ("all scanners passed"). No secret in argv, env, files or logs in the diff. `CredentialError` holds only a tag or an `i32`. No OS message text is read. `Password` and `AccountName` `Debug` are redacted. F1 is the open item: a secret can land in a keychain the store doesn't own.
- i: `claims-scan` lines outside task logs are README.md:102, app.md:62 and app.md:148, and the task doc KL4/KL5. README.md:102 and app.md:148 hold by construction of `Throwaway`, but the adapter doesn't enforce them (F1). KL5 is false (F3). keychain.rs:4 "Every call names the one keychain" is false for add (F1; needs code, so not wording).
- k: G1–G4 are security guards. G2 was probed with S1–S5; no bypass. G1 is covered by the proptest plus the refused-shapes table, no bypass. The keychain-target guard (P13) fails open (F1).

## Notes (non-blocking)

- accept (secret): `CFData::from_buffer(data)` (keychain.rs:72, :108) and the `Vec` that `SearchResult::Data` copies out are freed by CoreFoundation / security-framework without zeroizing. These are library and OS copies outside `secrecy`'s reach, and the Keychain call needs them.
- accept: S12. Item existence can be seen on a locked file keychain; that is the OS model (KL3).
- process: the first S8 probe and the F1 sibling probes created 7 items in the reviewer host's login keychain. Each was deleted (`security delete-generic-password`), and a final `find-generic-password -s dev.ofsazib.openconnect-ui` returned 44 (none left).

## Commands run

| command                                                                                                                                 | exit              |
| --------------------------------------------------------------------------------------------------------------------------------------- | ----------------- |
| `git fetch origin`                                                                                                                      | 0                 |
| `git diff origin/dev...HEAD` (stat, code, docs)                                                                                         | 0                 |
| `make security`                                                                                                                         | 0                 |
| scratch crate `/tmp/ocui004-probe` `cargo run` (S1–S10)                                                                                 | 0                 |
| scratch `cargo run --bin p2` (F1 siblings)                                                                                              | 0                 |
| scratch `cargo run --bin p3` (F2, 30 runs)                                                                                              | 0                 |
| `security find-generic-password` / `delete-generic-password` (probe cleanup)                                                            | 0 / 44 at the end |
| `make x CMD="cargo nextest run --all-features --locked -p agent --test keychain_store -E 'test(overlapping_sets_leave_one_item)'"` × 20 | 5 fails           |
| `node scripts/claims-scan.mjs`                                                                                                          | 0                 |
