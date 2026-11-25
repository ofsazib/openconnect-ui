# 004 — development plan

run: quick · round 1 · mode: build · plan review: yes

## Versions (from the local registry and `Cargo.lock`, 2026-11-25)

| Crate | Version | Where | Why |
| --- | --- | --- | --- |
| `security-framework` | `3.7.0`, `default-features = false` | `[workspace.dependencies]`; `agent` `[target.'cfg(target_os = "macos")'.dependencies]`, `agent` dev-dependency (test keychain creation) | the stack's Keychain crate (task §4c); the default features (`alpn`, `session-tickets`, `OSX_10_14`) are TLS-only, not needed; MIT/Apache-2.0 |
| `security-framework-sys` | `2.17.0` (already pulled by the above) | `agent` macOS dev-dependency only | T31 checks core's status constants against the sys crate's |
| `objc2` | `0.6.5` (already in `Cargo.lock` through winit / tray-icon) | `agent` `[target.'cfg(target_os = "macos")'.dependencies]` | `MainThreadMarker::new()` (safe) for the main-thread debug check |
| `core-foundation` | `0.10.1` (new beside 0.9.4; `deny.toml` `multiple-versions = "allow"`) | transitive | — |

## Decisions taken in this plan (for the plan review to confirm)

| # | Question the task doc leaves open | Decision | Why |
| --- | --- | --- | --- |
| D1 | `get` returns "a `SecretString`" (AC 2) and §2 names a `Password` type | `get` returns `Password` (the validated `SecretString` wrapper); `Password::into_secret(self) -> SecretString` and `impl ExposeSecret<str> for Password` hand the `SecretString` on. Doc fix DF1. | One type for every password the store sees; the caller (009) still gets a `SecretString`. |
| D2 | How a locked login keychain becomes `Locked` while the macOS "allow access" prompt (§4c, §8 limit 1) stays possible | The adapter never turns off Keychain user interaction (that switch, `SecKeychainSetUserInteractionAllowed`, is process-wide). Closed status map (`ocui_core::credentials::map_status`): `-25300` → `NotFound`; `-25308` (`errSecInteractionNotAllowed`) → `Locked`; `-128` (`errSecUserCanceled`) and `-25293` (`errSecAuthFailed`) → `AccessDenied`; every other code → `Other(code)`. With interaction allowed, a locked login keychain makes macOS show its own unlock prompt once per call; Cancel there returns `-128` → `AccessDenied`. `Locked` is what a call gets when the OS cannot prompt (interaction off, no GUI session) — the throwaway-keychain test (T20) runs that way. Doc fixes DF2, DF3; Known limit KL1. | Turning interaction off would also suppress the access prompt every unsigned dev build needs (§8 limit 1), and it is a process-global flag. The adapter makes exactly one OS call per lookup and never retries on `Locked`/`AccessDenied` ("no prompt loop"). |
| D3 | Which keychain the adapter targets, and how tests avoid the login keychain | `KeychainStore` holds one `SecKeychain`; every SecItem call names it (search/update/delete: `kSecMatchSearchList = [it]`, add: `kSecUseKeychain = it`). `KeychainStore::login()` takes `SecKeychain::default()` (the user's default keychain, the login keychain unless the user changed it, KL2); `KeychainStore::in_file(path)` opens an existing keychain file (tests). Production and tests run the same code path; only the handle differs. | AC 7 (never the login keychain in tests) by construction: no test calls `login()`. |
| D4 | `delete` of an absent item; `delete_all_for_profile` with none | `delete` → `NotFound`; `delete_all_for_profile` → `Ok(0)` (returns the count removed). | Mirrors the OS; 011's "Forget password" can treat `NotFound` as done. |
| D5 | A stored item whose bytes fail the `Password` rule (edited outside the app) | `get` → `InvalidInput(<rule>)`; the read bytes are zeroized before return. | The closed error set has no other fitting kind; the value never leaves the adapter. |
| D6 | Main-thread check (§13 line 8) | First statement of each of the four adapter methods: `debug_assert!(MainThreadMarker::new().is_none(), "Keychain call on the main thread")`. Debug builds (tests) panic; release builds skip it. | §13 asks for a debug check; a release panic in the menu-bar app is worse than a slow call. |
| D7 | `set` race: item deleted between the duplicate-add and the update | `set` = `SecItemAdd`; on `-25299` (duplicate) → `SecItemUpdate`; if that update returns `-25300` → one more `SecItemAdd`; any status after that goes through `map_status`. At most three OS calls, no loop. | Two overlapping `set`/`delete` callers never leave two items and never spin. |
| D8 | Logging | The adapter emits one `debug` event per call: `event="keychain" op=<get\|set\|delete\|delete_all> profile_id=<uuid> outcome=<ok\|not_found\|locked\|access_denied\|invalid_input\|other> code=<i32 or 0>` (and `removed=<n>` for `delete_all`). No username, account name, label, server or password field exists in any event. | No personal data in logs: ids and codes only. |

## Architecture & Design

### Crates and modules

| Where | Item | What it is |
| --- | --- | --- |
| `crates/core/src/credentials/mod.rs` (new, `ocui_core::credentials`, compiled on every OS) | `pub trait CredentialStore: Send + Sync { fn get(&self, ProfileId, &Username) -> Result<Password, CredentialError>; fn set(&self, ProfileId, &Username, &Password) -> Result<(), CredentialError>; fn delete(&self, ProfileId, &Username) -> Result<(), CredentialError>; fn delete_all_for_profile(&self, ProfileId) -> Result<usize, CredentialError>; }` | the Keychain port; docs say callers run it on a worker thread (it can block and show a macOS prompt) |
| same | `pub const KEYCHAIN_SERVICE: &str = crate::BUNDLE_ID;` `pub fn item_label(ProfileId) -> String` (`"OpenConnect UI — <uuid>"`) | service and label in one place |
| same | `pub enum CredentialError { NotFound, Locked, AccessDenied, InvalidInput(PasswordRule), Other(i32) }` (`thiserror`, `Clone, Copy, PartialEq, Eq, Debug`; not `#[non_exhaustive]`: the set is closed by AC 5) | `Display`: `credential not found`, `keychain is locked`, `keychain access denied`, `invalid password: <rule Display>`, `keychain error <code>`; holds only a rule tag or an `i32`, so no variant can carry text |
| same | `pub mod status { pub const ITEM_NOT_FOUND: i32 = -25300; INTERACTION_NOT_ALLOWED = -25308; USER_CANCELED = -128; AUTH_FAILED = -25293; DUPLICATE_ITEM = -25299; }`, `pub fn map_status(code: i32) -> CredentialError` | the closed status map of D2; `match` with a `_ => Other(code)` default arm; core links no Security framework |
| `crates/core/src/credentials/password.rs` | `pub struct Password(SecretString)`; `pub const MAX_PASSWORD_BYTES: usize = 1024`; `pub enum PasswordRule { Empty, TooLong, LineBreak, Nul, InvalidUtf8 }` (`Display`: `empty`, `longer than 1024 bytes`, `contains CR or LF`, `contains NUL`, `not valid UTF-8`); `Password::parse(SecretString) -> Result<Password, CredentialError>`; `Password::from_utf8(Vec<u8>) -> Result<Password, CredentialError>` (zeroizes the bytes on every refusal); `into_secret(self) -> SecretString`; `impl ExposeSecret<str>`; hand-written `Debug` → `Password([REDACTED])`; no `Display`, no `Clone`, no serde | validated by its only two constructors: 1..=1024 bytes, no `\r` (0x0D), `\n` (0x0A) or `\0`; leading/trailing spaces and every other char kept as is |
| `crates/core/src/credentials/account.rs` | `pub struct AccountName(String)`; `AccountName::new(ProfileId, &Username) -> Self` (`"<uuid>:<username>"`); `as_str()`; `pub fn profile_prefix(ProfileId) -> String` (`"<uuid>:"`, 37 bytes); `pub fn belongs_to(account: &str, ProfileId) -> bool` (`account.starts_with(&profile_prefix(id))`); `Debug` → `AccountName(<uuid>:<redacted>)` | the account-name rule; the only constructor takes the two typed values, so a raw string never becomes an account |
| `crates/core/src/credentials/memory.rs` | `pub struct MemoryCredentialStore { items: Mutex<BTreeMap<String, SecretString>> }`, `new()`, `len()`, `impl CredentialStore` (same account rule, same `NotFound` / `Ok(0)` semantics, `delete_all_for_profile` through `belongs_to`) | the in-memory fake (§2); `Debug` prints only the item count |
| `crates/core/src/lib.rs` | `pub mod credentials;` + crate doc line | — |
| `crates/agent/src/platform/keychain.rs` (new, macOS only) | `pub struct KeychainStore { keychain: SecKeychain }`; `login() -> Result<Self, CredentialError>`; `in_file(&Path) -> Result<Self, CredentialError>`; `impl CredentialStore`; `Debug` → `KeychainStore`; private `fn off_main_thread()` (D6), `fn query(&self, &AccountName) -> ItemSearchOptions` (class generic-password, service, account, `keychains(&[self.keychain])`), `fn log(op, id, &Result)` (D8) | the thin adapter over `security_framework::item::{ItemSearchOptions, ItemAddOptions, ItemAddValue, ItemUpdateOptions, ItemUpdateValue, Location, update_item}`; maps every `security_framework::base::Error` through `map_status(err.code())` and never calls `Error::message()` |
| `crates/agent/src/platform/mod.rs` | `#[cfg(target_os = "macos")] mod keychain; pub use keychain::KeychainStore;` (the `compile_error!` for other OSes already stands) | — |
| `crates/agent/src/lib.rs` | `pub use platform::KeychainStore;` + crate doc line | integration tests and 009/011 reach the adapter |

### Core vs platform

- `ocui-core::credentials` holds the trait, `Password`, `AccountName`, the status map, the label and
  the fake; it depends on `secrecy`, `thiserror` and `uuid` (through `ProfileId`) only.
- `agent::platform::keychain` holds every Security-framework call; nothing outside `platform/`
  names `security_framework`. Both crates keep `#![forbid(unsafe_code)]`: the adapter uses only
  the crate's safe API.

### Operations (adapter)

| Op | OS calls, in order | Result |
| --- | --- | --- |
| `get` | `SecItemCopyMatching` (class, service, account, search list, `load_data`, limit 1) | `Data(bytes)` → `Password::from_utf8(bytes)`; other result shape → `Other(0)`; error → `map_status` |
| `set` | `SecItemAdd` (class, service, account, label, data, `kSecUseKeychain`) → on `-25299` `SecItemUpdate` (query of `get` without `load_data`; update: data + label) → on `-25300` `SecItemAdd` once more | `Ok(())` / `map_status` (D7) |
| `delete` | `SecItemDelete` (class, service, account, search list) | `Ok(())` / `NotFound` / `map_status` |
| `delete_all_for_profile` | `SecItemCopyMatching` (class, service, search list, `load_attributes`, limit all) → for each result whose `acct` attribute passes `belongs_to(acct, id)`: `SecItemDelete` with that exact account | `Ok(count)`; search `-25300` → `Ok(0)`; a delete returning `-25300` (removed meanwhile) is skipped; any other error → `map_status`, stopping there (items already removed stay removed, KL4) |

The `acct` attribute is read from the `SearchResult::Dict` through `simplify_dict()`; the result
is never formatted with `Debug` (`SearchResult`'s `Debug` prints item data).

### Threads

- Keychain calls block and can show a macOS prompt: callers run them on a worker thread
  (`spawn_blocking` / a plain thread); no caller exists yet (009, 011). Debug builds panic on the
  main thread (D6).
- `MemoryCredentialStore` uses one `Mutex`; no lock is held across a call into anything else.

### IPC

N/A — no Helper call; the password reaches the Helper in 006/009.

### Stored data

Keychain generic-password item: service `dev.ofsazib.openconnect-ui`, account `<uuid>:<username>`,
label `OpenConnect UI — <uuid>`, data = the UTF-8 password bytes. Nothing in files, argv, env or
logs.

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list (what passes) | Default branch that refuses |
| --- | --- | --- | --- | --- | --- |
| G1 `Password` | by construction: the field is private; `parse` / `from_utf8` are the only constructors | every `Password` is UTF-8, 1..=1024 bytes, without 0x0D, 0x0A, 0x00 | protects openconnect's `--passwd-on-stdin` line from a second line or a truncation; does not judge password strength, and does not protect against another char openconnect might treat specially (none known) | a byte string that is valid UTF-8, length 1..=1024, and contains none of 0x0D, 0x0A, 0x00 | the check order is UTF-8 → empty → length → byte scan; any byte string not meeting all four is refused with its `PasswordRule`; no path builds a `Password` around unchecked input (T6 builds one from a test-local byte table of every refused shape) |
| G2 account name | by construction: `AccountName::new(ProfileId, &Username)` is the only constructor; `ProfileId` is a canonical 36-char v4 UUID (001) | an account always starts with its own Profile's 36-char id and `:`; `belongs_to` matches the 37-byte prefix exactly | one Profile's username can't make its account look like another Profile's (`<B>:x` as A's username → `<A>:<B>:x`); does not protect items another app writes under our service | accounts whose first 37 bytes equal `"<uuid>:"` of the given id | `belongs_to` returns `false` for every other string, including a 36-char shared prefix without the `:` at byte 37, a shorter string and an uppercase id (T12, T13) |
| G3 error text | by construction: `CredentialError` holds only a `PasswordRule` tag or an `i32`; `map_status` takes an `i32`; the adapter never calls `Error::message()` and never formats a `security_framework::Error` | no error carries a password, username, account, label or server | an OS message (which can name the account) passing through as text; does not cover a caller that formats a `Password` with `expose_secret()` (003 Known limit 1) | `NotFound`, `Locked`, `AccessDenied`, `InvalidInput(rule)`, `Other(code)` | `map_status`'s `_ => Other(code)` arm takes every code not in its four listed ones (T9 with a code defined in the test, `i32::MIN`, `0` and `1`) |
| G4 main thread | `debug_assert!` on `objc2::MainThreadMarker::new().is_none()` | no adapter call runs on the main thread in debug builds | a Keychain prompt or block freezing the menu bar; release builds don't check (KL5) | a call from any thread that is not the process's main thread | the assert panics on the main thread (T25, harness-free test on the real main thread) |

## Test Table

`T` ids are stable; `status` is updated in the round log. Core tests run on any OS; adapter tests
are `#[cfg(target_os = "macos")]` integration tests in `crates/agent/tests/`, every adapter call
made on a spawned worker thread, every keychain a throwaway file (`tempfile` dir +
`security_framework::os::macos::keychain::CreateOptions` with a random password), user interaction
off for the test process's life (`SecKeychain::disable_user_interaction()`).

| ID | source | test (file :: name) | red → green assertion | status |
| --- | --- | --- | --- | --- |
| T1 | §13-1, AC 2, AC 3 | `core/src/credentials/memory.rs` :: `fake_set_get_delete` | set `"pw one"` → `get` exposes `"pw one"`; `delete` → `Ok`; `get` → `Err(NotFound)`; second `delete` → `Err(NotFound)`; `len()` 1 → 0 | planned |
| T2 | §13-1, AC 1 (fake mirrors replace) | `memory.rs` :: `fake_second_set_replaces` | two `set`s on one account → `len() == 1`, `get` = second value | planned |
| T3 | §13-3, AC 3, §8-1, §8b | `memory.rs` :: `fake_delete_all_for_profile_table` | items: A/`alice`, A/`x:y`, A/`<B-uuid>:x`, B/`alice`, P1/`u`, P2/`u` (P1, P2 share 35 chars); `delete_all_for_profile(A)` → `Ok(3)`; then each A get → `NotFound`, each other get → value; `delete_all_for_profile(A)` again → `Ok(0)` | planned |
| T4 | §8-2 | `memory.rs` :: `fake_two_profiles_same_username` | A/`alice` = `a`, B/`alice` = `b` → two items, each get returns its own | planned |
| T5 | AC 4, §8-3 | `core/src/credentials/password.rs` :: `password_length_boundaries` | accepted: `"a"`, `"a"×1024`, `"é"×512` (1024 bytes), `"€"×341 + "a"` (1024 bytes), `" pw "`, `"  "` (spaces only), `"\tpw"` → `expose_secret()` byte-equal; refused: `""` → `InvalidInput(Empty)`, `"a"×1025`, `"é"×512 + "a"` (1025 bytes) → `InvalidInput(TooLong)` | planned |
| T6 | AC 4, §8b, §13-4 | `password.rs` :: `password_refused_shapes_table` | table defined in the test (name, bytes, rule): `"pw\n"`, `"\n"`, `"pw\r\n"`, `"pw\r"`, `"p\0w"`, `"\0"`, `[0xff, 0x61]` (invalid UTF-8), `[0xc3]` (truncated), `[0xed,0xa0,0x80]` (surrogate) → each `from_utf8` → `Err(InvalidInput(rule))` with the expected rule; each `format!("{e}")` and `format!("{e:?}")` contains none of the shape's bytes (lossy text of the shape, the marker `pw` bytes); the same table through `parse(SecretString)` for the UTF-8 rows | planned |
| T7 | AC 6 | `password.rs` :: `password_debug_redacted` | `format!("{p:?}")` and `{p:#?}` = `Password([REDACTED])`, contain no `PLANTED-SECRET-7f3a`; `panic!("{p:?}")` caught → message without the value | planned |
| T8 | AC 4 (proptest) | `password.rs` :: `prop_password_accepts_exactly_the_rule` | for `any::<Vec<u8>>()` up to 1100 bytes: `from_utf8` is `Ok` ⇔ (UTF-8 ∧ 1 ≤ len ≤ 1024 ∧ no 0x0D/0x0A/0x00), and on `Ok` the exposed bytes equal the input | planned |
| T9 | AC 5, G3 | `core/src/credentials/mod.rs` :: `map_status_closed_table` | `-25300 → NotFound`, `-25308 → Locked`, `-128 → AccessDenied`, `-25293 → AccessDenied`; unlisted codes `-25299`, `-34018`, `-50`, `0`, `1`, `i32::MIN`, and `const TEST_ONLY: i32 = -4242` → `Other(code)`; every `Display` text holds only the fixed words and the code | planned |
| T10 | AC 5 | `mod.rs` :: `error_display_and_debug_are_fixed` | the five `Display` strings exactly as listed; no variant's `Debug`/`Display` contains a planted username or server (none can hold one; asserted over every variant) | planned |
| T11 | AC 1, §9b-1 | `core/src/credentials/account.rs` :: `account_name_format` | `AccountName::new(id, &"alice")` = `"<id>:alice"`; `"x:y"` → `"<id>:x:y"`; length = 37 + username bytes; `Debug` = `AccountName(<id>:<redacted>)` with no username | planned |
| T12 | §8-1, §8b, G2 | `account.rs` :: `belongs_to_exact_prefix` | P1 = `aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1`, P2 = `…aaa2`: `belongs_to("<P1>:u", P1)` true, `belongs_to("<P1>:u", P2)` false, `belongs_to("<P1>", P1)` false (no colon), `belongs_to("<P1>x:u", P1)` false, `belongs_to("<P1 uppercase>:u", P1)` false, `belongs_to("", P1)` false; username `"<P2>:x"` on P1 → account belongs to P1, not P2 | planned |
| T13 | §8-1 (proptest) | `account.rs` :: `prop_account_belongs_only_to_its_profile` | for random ids A ≠ B and any valid username (incl. `:` and another id): `belongs_to(AccountName::new(A,u), A)` ∧ ¬`belongs_to(…, B)` | planned |
| T14 | AC 1, §4c label | `mod.rs` :: `service_and_label` | `KEYCHAIN_SERVICE == "dev.ofsazib.openconnect-ui"`; `item_label(id) == "OpenConnect UI — <id>"` and contains no `:` | planned |
| T15 | §13-2, AC 1, AC 2 | `agent/tests/keychain_store.rs` :: `set_twice_leaves_one_item_with_exact_attributes` | throwaway keychain; `set(A, alice, "first")`, `set(A, alice, "second")`; independent search in the test (same keychain, class generic, `load_attributes`, limit all) → exactly 1 item; `svce == "dev.ofsazib.openconnect-ui"`, `acct == "<A>:alice"`, `labl == "OpenConnect UI — <A>"`; `get` → `"second"` | planned |
| T16 | AC 2, §8-3 | `keychain_store.rs` :: `exact_round_trip_of_boundary_passwords` | for `"a"×1024`, `"é"×512`, `"€"×341+"a"`, `" pw "`, `"  "`: set → get byte-equal | planned |
| T17 | AC 2, §4c | `keychain_store.rs` :: `get_absent_is_not_found` | fresh id → `Err(NotFound)` | planned |
| T18 | AC 3, §4c "deleted outside the app" | `keychain_store.rs` :: `item_deleted_outside_is_not_found` | set via adapter; delete with `ItemSearchOptions::delete()` in the test; `get` → `NotFound`; adapter `delete` → `NotFound` | planned |
| T19 | §13-3, AC 3, §8-1, §8-2, §8b | `keychain_store.rs` :: `delete_all_for_profile_removes_only_that_profile` | items A/`alice`, A/`x:y`, A/`<B>:x`, B/`alice`, P1/`u`, P2/`u`, plus an item in the same keychain with service `other.service` and account `<A>:alice` (written by the test); `delete_all_for_profile(A)` → `Ok(3)`; independent search: A's three gone; B, P1, P2 and the other-service item still there with their values; `delete_all_for_profile(P1)` → `Ok(1)`, P2 kept; again on A → `Ok(0)` | planned |
| T20 | §13-6, §8-4, §4c locked | `agent/tests/keychain_locked.rs` :: `get_on_locked_keychain_is_locked` | own test binary (own process); throwaway keychain with an item; lock it with `/usr/bin/security lock-keychain <path>` (exit 0); `get` → `Err(Locked)`; `set` → `Err(Locked)`; one call each returns (no retry: the call count is one per op by construction, see D2/D7) | planned |
| T21 | AC 5, §8b errors, §13-4 adapter side | `keychain_store.rs` :: `stored_bad_bytes_are_invalid_input_without_value` | the test writes items (account `<A>:u`) holding `b"pw\nX"`, `[0xff]`, 1025 × `a` straight through `ItemAddOptions`; adapter `get` → `InvalidInput(LineBreak / InvalidUtf8 / TooLong)`; then adapter `set` replaces one with a valid value and `delete_all_for_profile(A)` removes the rest; `{e}`/`{e:?}` contain no value bytes | planned |
| T22 | AC 6, §13-7 | `keychain_store.rs` :: `no_secret_or_username_in_logs_or_errors` | on the worker thread under `capture_logs()`: set, set again, get, get absent, delete, delete absent, delete_all, get of a bad stored item; positive control: 8 lines with `event="keychain"` and the expected `op=`/`outcome=`; text contains `profile_id=<A>` and none of: the password `PLANTED-SECRET-7f3a`, username `planted.user@example.test`, the account string, the label; same for `format!("{:?}", store)` and every error's `{}`/`{:?}` | planned |
| T23 | AC 6 | `core/src/credentials/memory.rs` :: `fake_debug_and_errors_hold_no_secret` | `{:?}` of a filled `MemoryCredentialStore` = `MemoryCredentialStore { items: 1 }`; contains no password / username | planned |
| T24 | general.md _Concurrency_, D7 | `keychain_store.rs` :: `overlapping_sets_leave_one_item` | two worker threads, gated by a `Barrier(2)`, each `set(A, alice, own value)` 20 times; then independent search → exactly 1 item, `get` ∈ {v1, v2}; a third pair: one thread `set`, the other `delete`, gated → no error other than `NotFound` from `delete`, at most 1 item | planned |
| T25 | §13-8, D6, G4 | `agent/tests/keychain_main_thread.rs` (`harness = false`) :: `main` | on the process's main thread (asserted with `MainThreadMarker::new().is_some()` first): each of `get`, `set`, `delete`, `delete_all_for_profile` on a throwaway-keychain store under `catch_unwind` → panics with `Keychain call on the main thread`; then the same four from a spawned thread → no panic (results `NotFound`/`Ok`); exits 0 | planned |
| T26 | AC 7 | `keychain_store.rs` :: `throwaway_keychain_stays_off_the_search_list` | `security list-keychains -d user` output before and after creating the throwaway keychain is equal and does not hold the temp path; by construction every test store comes from `KeychainStore::in_file` (no test calls `login()`, checked in review by reading; T25/T15–T24 use the same helper) | planned |
| T27 | §9b-2 | covered by T7, T22 | `capture_logs()` from 003 used on the adapter path | planned |
| T28 | §9b-3 | `make security` (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep) after the lockfile change | exit 0 | planned |
| T29 | §13-9 IPC, OS states beyond lock/deny | — | N/A — no Helper call; no sleep/wake or network event in this task | N/A — task §13 line 9 |
| T30 | §4c "user denies the access prompt → AccessDenied" | T9 (status map) | the real prompt needs a human click on a SecurityAgent dialog: N/A in automation — `-128`/`-25293` mapping is unit-tested; QA note §11 covers the real dialog (KL1) | planned (map) |
| T31 | D2 constants | `agent/tests/keychain_store.rs` :: `status_constants_match_security_framework_sys` | `ITEM_NOT_FOUND`, `AUTH_FAILED`, `DUPLICATE_ITEM` equal `security_framework_sys::base::{errSecItemNotFound, errSecAuthFailed, errSecDuplicateItem}`; `INTERACTION_NOT_ALLOWED` is proven by T20 (the real locked status); `USER_CANCELED` (`-128`, `userCanceledErr`) is not in the sys crate: KL3 | planned |
| T32 | general.md _Secrets_ / invariant "VPN credentials only in the Keychain" | T7, T22, T23 | redacted `Debug` of every secret-holding type the diff adds (`Password`, `MemoryCredentialStore`, `KeychainStore`, `AccountName`) | planned |
| T33 | general.md _UI thread_ (stalled fake) | — | N/A — this task adds no UI caller; the worker-thread rule is enforced by G4 (T25); 009/011 test their callers against a stalled fake | N/A — no UI caller in this task |
| T34 | general.md _Deny by default_, _Validate at the boundary_ | G1 T5/T6/T8, G2 T11–T13 | the boundary inputs are the password (typed `Password`) and the stored item bytes (T21); no new entry point, permission or IPC message | planned |

## Threat & Probe Matrix

Probe these first in the build.

| # | Probe | Expected | Test |
| --- | --- | --- | --- |
| P1 | password with `\n`, `\r\n`, `\r`, `\0`, only `\n`, 1025 bytes, invalid UTF-8 | `InvalidInput(rule)`, no value in error | T6, T5 |
| P2 | 1024-byte multi-byte password, space-padded | stored and returned exactly | T5, T16 |
| P3 | username `"<B-uuid>:x"` on Profile A | A's account; not matched by B's prefix; B's items untouched | T3, T12, T19 |
| P4 | two ids sharing 35 chars | `delete_all` on one keeps the other | T3, T12, T19 |
| P5 | same service, other keychain item with `<A>:` account but another service | untouched | T19 |
| P6 | overlapping `set`/`set` and `set`/`delete` on one account | one item at most; no spin | T24 |
| P7 | locked keychain | `Locked`, one OS call per op | T20 |
| P8 | item deleted outside | `NotFound` | T18 |
| P9 | stored bytes edited outside to a refused shape | `InvalidInput`, bytes zeroized, value not in error | T21 |
| P10 | error / log / Debug / panic text | no password, username, account, label, server | T7, T10, T22, T23 |
| P11 | adapter called on the main thread | debug panic | T25 |
| P12 | unknown OS status | `Other(code)`, never a message | T9 |
| P13 | tests touching the login keychain or the user's search list | none: `in_file` only; search list unchanged | T26 |

### State matrix (security_sensitive)

| Keychain / item state | `get` | `set` | `delete` | `delete_all_for_profile` |
| --- | --- | --- | --- | --- |
| unlocked, item absent | `NotFound` (T17) | adds (T15) | `NotFound` (T1, T18) | `Ok(0)` (T3, T19) |
| unlocked, item present (valid) | value (T15, T16) | replaces, one item (T15, T2) | removes (T1) | removes matching (T19) |
| unlocked, item with refused bytes | `InvalidInput` (T21) | replaces with a valid one (T21 tail) | removes (T21 tail) | removes (T21 tail) |
| unlocked, item deleted outside | `NotFound` (T18) | adds (D7 path, T24) | `NotFound` (T18) | skips it (code path; KL4) |
| locked, interaction off | `Locked` (T20) | `Locked` (T20) | `Locked` (T20) | `Locked` (T20) |
| locked, interaction on (production) | macOS unlock prompt once; Cancel → `AccessDenied` (map T9, human QA) | same | same | same |
| access prompt denied | `AccessDenied` (map T9, human QA) | same | same | same |

Roles and proof types: N/A — one local user; the Keychain's ACL is the OS's model (§8 limit 3).

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `ProfileStore::delete` / username update (001) | should remove the Profile's items | no — wiring is 011 (task §3) | KL6 |
| 008 Session cookie and a future TOTP secret under the same service | items whose account starts `<uuid>:` are removed by `delete_all_for_profile` | by design (architecture.md _Data_: Profile deletion removes its items); 008 must pick accounts under `<uuid>:` or document otherwise | KL7 |
| other Keychain writers in the repo | `grep -rn "security_framework\|Keychain" crates/` → none before this task | N/A | — |

## Outbound order

- Every input is typed before the first Keychain call: `Password` (G1) and `AccountName` (G2) are
  built before `set`/`get`/`delete` reach the OS; a refused password never reaches the adapter
  (it can't be built), so zero Keychain writes (T6 + type signature).
- Provider errors: `-25299` duplicate → update (D7); update `-25300` → one re-add; `-25300` →
  `NotFound`; `-25308` → `Locked`; `-128`/`-25293` → `AccessDenied`; any other → `Other(code)`
  (T9, T15, T20, T24).
- No jobs or deadlines: N/A.

## Known limits

1. KL1 — With Keychain user interaction on (production), a locked login keychain shows macOS's
   own unlock prompt once per call; Cancel there is reported as `AccessDenied`, not `Locked`.
   `Locked` is reported for `errSecInteractionNotAllowed` (no prompt possible). The real
   "Deny" / "Cancel" dialogs are checked by hand (task §11).
2. KL2 — `KeychainStore::login()` uses the user's default keychain, which is the login keychain
   unless the user changed the default in Keychain Access.
3. KL3 — `USER_CANCELED = -128` and `INTERACTION_NOT_ALLOWED = -25308` are Apple's `SecBase.h` /
   `MacErrors.h` values, not exported by `security-framework-sys 2.17`; `-25308` is proven by T20,
   `-128` only by reading the header.
4. KL4 — `delete_all_for_profile` is not atomic: an error part-way stops it with the items
   already removed gone and the rest kept; a retry removes the rest.
5. KL5 — the main-thread check runs in debug builds only (D6).
6. KL6 — nothing deletes a Profile's items on Profile delete or username change yet (011).
7. KL7 — any future item (008, TOTP) whose account starts `<uuid>:` under this service is removed
   by `delete_all_for_profile(uuid)`.
8. KL8 — zeroizing covers the buffers this code owns (`Password`, the refused bytes); the copy
   inside the Security framework's `CFData` and any reallocation inside `String`/`Box<str>`
   conversion are outside it.
9. KL9 — the adapter tests turn Keychain user interaction off for their process; they rely on
   nextest's one-process-per-test (the `make` runner); under plain `cargo test` the switch is
   shared by the tests of one binary (the locked test has its own binary).
10. Task §8 known limits 1–3 stand.

## Doc fixes

Applied in the build commit, except task-doc rows (the orchestrator applies those; listed for it).

| file:line | old | new |
| --- | --- | --- |
| DF1 `docs/03-backlog/tasks/p01-mvp/004-keychain-password-store-per-profile.md:72` (§6 AC 2) | `` `get` returns a `SecretString` equal to what was set; `NotFound` when absent (FR-CRED-001). `` | `` `get` returns a `Password` (the validated `SecretString`; `into_secret()` hands it on) equal to what was set; `NotFound` when absent (FR-CRED-001). `` |
| DF2 same file, §8 _Known limits_ (after item 3) | — | `` 4. With Keychain user interaction on, a locked login keychain makes macOS show its unlock prompt once per call; Cancel is reported as `AccessDenied`. `Locked` is reported when the OS cannot prompt (`errSecInteractionNotAllowed`). `` |
| DF2b same file:90 (§8 edge case 4) | `- Keychain locked during \`get\` → \`Locked\`, no prompt loop.` | `- Keychain locked during \`get\` with no prompt possible (\`errSecInteractionNotAllowed\`) → \`Locked\`; with the prompt possible, macOS's unlock prompt shows once per call (Known limit 4); no retry, no prompt loop.` |
| DF3 same file:135 (§11 QA Notes) | `- Lock the login keychain, trigger a read → a clear "Keychain locked" state, not a crash.` | `` - Lock the login keychain, trigger a read → macOS's unlock prompt appears once; Cancel → `AccessDenied` ("Keychain access denied"), not a crash and no second prompt. `` |
| DF4 `docs/01-technical-specs/01-architecture/architecture.md:24` | `  ports/        traits: Keychain, Notifier, NetworkEvents, PowerEvents, TunnelRunner, Clock` | `` credentials/  the Keychain port (`CredentialStore`), `Password`, the account-name rule, an in-memory fake `` + `  ports/        traits: Notifier, NetworkEvents, PowerEvents, TunnelRunner, Clock` |
| DF5 `docs/01-technical-specs/07-coding-standards/app.md` _Rules_ → _Thin platform module_ | `` behind a trait the rest of the app owns (`trait Keychain`, `trait Notifier`, …) `` | `` behind a trait the rest of the app owns (`ocui_core::credentials::CredentialStore`, `trait Notifier`, …) `` |
| DF6 `docs/01-technical-specs/07-coding-standards/app.md` _Tests_ | `` `platform/` has a few `#[cfg(target_os = "macos")]` tests that touch the real OS where it is safe (a Keychain item under a test-only service name, removed after) `` | `` `platform/` has a few `#[cfg(target_os = "macos")]` tests that touch the real OS where it is safe (Keychain tests use a throwaway keychain file the test creates and deletes, never the login keychain) `` |
| DF7 `crates/core/src/lib.rs:3-6` (crate doc) | `` … the redaction types ([`redact`]) and the Profile model … `` | adds `` the Keychain port and `Password` type ([`credentials`]) `` |
| DF8 `crates/core/Cargo.toml` `description` | `… redaction types and the Profile model and store` | `… redaction types, the Profile model and store, and the credential-store port` |
| DF9 `crates/agent/src/lib.rs:1-2` (crate doc) | `… and the opening of its Profile store.` | `… the opening of its Profile store, and its Keychain adapter ([`KeychainStore`]).` |
| DF10 `crates/agent/src/platform/mod.rs:9` (`compile_error!` text) | `(event_loop, home_var, app_support_dir)` | `(event_loop, home_var, app_support_dir, KeychainStore)` |
| DF11 `README.md` _Make targets_ (after line 98) | — | one line: the Keychain tests create a throwaway keychain file in a temp dir and never touch the login keychain or the search list |

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G4 each have threat line, closed allow-list, refusing default branch and its test (T6/T8, T12/T13, T9, T25); refusal = `CredentialError::InvalidInput(rule)` / `false` / `Other(code)` / debug panic |
| 2 Kinds | pass | closed lists: `PasswordRule` (5 kinds), `CredentialError` (5), status map (4 codes, rest → `Other`), adapter `get` result shapes (`Data` → parse, every other `SearchResult` → `Other(0)`); `grep -n "errSec" ~/.cargo/registry/.../security-framework-sys-2.17.0/src/base.rs` → 3 hits, the other two codes in KL3 |
| 3 Locks | pass | one `Mutex` in `MemoryCredentialStore`, held only inside each method; no other lock; the Keychain's own locking is the OS's (T24 overlaps) |
| 4 Tests | pass | every AC (1–7) → T15/T2, T15/T17/T1, T19/T3/T18, T5/T6/T8, T9/T10, T7/T22/T23, T26; §8 1–4 → T3/T12/T19, T4/T19, T5/T16, T20; §8b → T6, T12, T19, T9/T21; §9b 1–3 → T11, T7/T22, T28; §13 lines 1–9 → T1, T15, T19, T6, T16, T20, T22, T25, T29 |
| 5 Known limits | pass | KL1–KL9; task-doc §8 gets DF2 (KL1); the rest are adapter/test details recorded here and under _Known limits_ of the round log |
| 6 Siblings | pass | `grep -rn "security_framework\|Keychain\|keychain" crates/` → only `README`-level mentions, no code; `grep -rn "fn delete" crates/core/src/profile/store.rs` → `ProfileStore::delete` (KL6) |
| 7 Doc fixes | pass | searches: `grep -rn "SecretString" docs/03-backlog/tasks/p01-mvp/004-*.md` (AC 2 → DF1), `grep -rn "Keychain locked\|Locked" docs/03-backlog/tasks/p01-mvp/004-*.md` (§8 line 90 → DF2b, §11 → DF3), `grep -rn "trait Keychain\|ports/" docs/01-technical-specs` (DF4, DF5), `grep -rn "test-only service name" docs/` (DF6), crate docs of `core/src/lib.rs`, `agent/src/lib.rs`, `platform/mod.rs` (DF7, DF9, DF10), `core/Cargo.toml` description (DF8) |
| 8 Outbound order | pass | _Outbound order_: typed inputs before the first OS call; each provider error has an outcome and a row |
| 9 Stale text | pass | no open decision left (D1–D8 are decided, for the plan review to confirm); round 1; Rust idioms only |

## Step-by-Step Instructions

1. `Cargo.toml`: add `security-framework = { version = "3.7.0", default-features = false }`,
   `security-framework-sys = { version = "2.17.0", default-features = false }`, `objc2 = "0.6.5"`
   to `[workspace.dependencies]`. `crates/agent/Cargo.toml`:
   `[target.'cfg(target_os = "macos")'.dependencies] security-framework, objc2`;
   `[target.'cfg(target_os = "macos")'.dev-dependencies] security-framework, security-framework-sys`;
   `secrecy` (dev, for `ExposeSecret`) through `ocui_core::redact`; `[[test]] name = "keychain_main_thread" harness = false`.
   `cargo update -p security-framework --precise 3.7.0` only if the lock picks another.
2. Core, test-first: `credentials/password.rs` (T5–T8), `account.rs` (T11–T13), `mod.rs`
   (T9, T10, T14), `memory.rs` (T1–T4, T23); `lib.rs` `pub mod credentials;`.
3. Agent: `crates/agent/tests/support/throwaway.rs` (create keychain in a `tempdir`, random
   password, `disable_user_interaction` guard, `store()` = `KeychainStore::in_file`, `on_worker(f)`
   helper, raw `add_raw(service, account, bytes)` / `count(service)` / `attrs()` helpers through
   `ItemSearchOptions` / `ItemAddOptions`); tests T15–T19, T21, T22, T24, T26, T31 in
   `tests/keychain_store.rs`; T20 in `tests/keychain_locked.rs`; T25 in
   `tests/keychain_main_thread.rs`.
4. `crates/agent/src/platform/keychain.rs` (`KeychainStore`, D2–D8), `platform/mod.rs`, `lib.rs`
   re-export.
5. Doc fixes DF4–DF11.
6. Runs (quick): `make tools-up`; `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --no-default-features --locked && cargo nextest run --all-features --locked -p ocui-core -E 'test(credentials)' && cargo nextest run --all-features --locked -p agent --test keychain_store --test keychain_locked --test keychain_main_thread"`; `make security` (T28); `node scripts/claims-scan.mjs`.
