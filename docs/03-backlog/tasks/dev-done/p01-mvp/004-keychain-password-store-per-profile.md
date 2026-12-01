---
task: 004
title: [Desktop] Keychain password store per Profile
type: Story
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [001, 003]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F3, §Architecture (secrets path); tech §4 Data, §6 Invariants; architecture.md _Data_; app.md _Secrets_
adr_refs: [0001]
fr_refs: [FR-CRED-001]
security_sensitive: true # credentials: stores and reads the VPN password in the Keychain
data_loss: false
estimate: 3
created: 2026-11-25
---

# 004 — [Desktop] Keychain password store per Profile

## 1. Objective

Store each Profile's VPN password in the macOS Keychain and read it back just in time as a
`SecretString`, so the connect flow (009) and the Settings window (011) never hold a password
anywhere else.

## 2. Scope

- `ocui-core::credentials`: a `CredentialStore` trait — `get(profile_id, username)`,
  `set(profile_id, username, password)`, `delete(profile_id, username)`,
  `delete_all_for_profile(profile_id)` — the `Password` type (validated `SecretString`), the
  account-name rule, typed errors, and an in-memory fake for tests.
- Agent `platform/keychain`: the macOS adapter over `security-framework` generic-password items
  in the login keychain: service = `dev.ofsazib.openconnect-ui`, account =
  `<profile-id>:<username>`.
- `Password`: non-empty UTF-8, ≤ 1024 bytes, no CR, LF or NUL; leading/trailing spaces kept.

## 3. Out of Scope

- "Remember password" toggle, "Forget password" action, deleting items on Profile delete or
  username change (UI and wiring in 011; this task provides the calls).
- Password prompt dialog (012). Session cookie storage (008).
- The data-protection keychain and access groups (need signing, P3).

## 4c. Technical Requirements — Desktop

- Design reference: none; no window or menu.
- Menus / windows: [N/A]
- Platform code: `security-framework` (`SecItemAdd`/`CopyMatching`/`Update`/`Delete` on
  `kSecClassGenericPassword`) in the Agent's `platform/keychain`; `ocui-core` gets the
  `CredentialStore` trait and never links the Security framework.
- Threads: Keychain calls can block (and can show a macOS access or unlock prompt); callers run them on a
  worker thread, never the UI thread.
- Stored data: Keychain generic-password item, service `dev.ofsazib.openconnect-ui`, account
  `<profile-id>:<username>`, label `OpenConnect UI — <profile id>` (no username or server in the
  label), data = the password bytes. Nothing in files, argv, env or logs.
- Processes and IPC: [N/A — no Helper call]
- OS states: login keychain locked with the prompt possible → macOS's unlock prompt once per call, Cancel (`errSecUserCanceled`) → `AccessDenied`; keychain locked and no prompt possible → `AccessDenied` when the OS answers `errSecAuthFailed` (as a locked keychain file does), typed `Locked` error when it answers `errSecInteractionNotAllowed` (§8 Known limit 4); `delete` and `delete_all_for_profile` on a locked keychain succeed (the OS removes items without unlocking); user denies the access prompt → `AccessDenied`; item deleted outside the app → `NotFound`.
- Accessibility: [N/A]

## 5. Functional Requirements

- FR-CRED-001 — full: the password is stored per Profile as a Keychain generic-password item with
  service = bundle id and account = `profile-id:username`.

## 6. Acceptance Criteria

- `set` stores the password as a generic-password item with exactly service
  `dev.ofsazib.openconnect-ui` and account `<profile-id>:<username>`; a second `set` for the same
  account replaces it (one item, not two) (FR-CRED-001).
- `get` returns a `Password` (the validated `SecretString`; `into_secret()` hands it on) equal to what was set; `NotFound` when absent (FR-CRED-001).
- `delete` removes that one item; `delete_all_for_profile` removes every item whose account
  starts with `<profile-id>:` and no other item (FR-CRED-001).
- `Password` refuses empty, > 1024 bytes, CR, LF, NUL and invalid UTF-8 with a typed error that
  does not contain the value; 1024 bytes and leading/trailing spaces are accepted (FR-CRED-001).
- Keychain errors map to a closed set: `NotFound`, `Locked`, `AccessDenied`, `InvalidInput`,
  `Other(code)`; none carries the password, username or server (FR-CRED-001).
- No password ever appears in a log line, error, panic or `Debug` output (checked with
  `capture_logs()` from 003) (FR-CRED-001).
- The adapter's tests run against a throwaway keychain created and deleted by the test, never
  the user's login keychain.

## 8. Edge Cases

- Username containing `:` → account is still unambiguous because the profile id (UUID) comes
  first and has a fixed length; `delete_all_for_profile` matches `<uuid>:` exactly.
- Two Profiles with the same username → two separate items.
- Password exactly 1024 bytes multi-byte UTF-8 → accepted; 1025 bytes → refused.
- Keychain locked during `get` or `set`: with the prompt possible, macOS's unlock prompt shows once per call and Cancel → `AccessDenied`; with no prompt possible → `AccessDenied` (`errSecAuthFailed`) or `Locked` (`errSecInteractionNotAllowed`) (Known limit 4); no retry, no prompt loop. `delete` / `delete_all_for_profile` on a locked keychain remove the items without unlocking.
- Known limits:
  1. Development builds are not code-signed, so macOS asks "allow access" after each rebuild
     (the item's access list is tied to the binary). Signing (P3) removes this.
  2. Items live in the login keychain, not the data-protection keychain (needs P3 signing and
     an access group).
  3. Any process running as the user that the user allows through the macOS prompt can read
     the item; that is the Keychain's own model.
  4. A locked keychain is usually reported as `AccessDenied`, not `Locked`. With Keychain user interaction on, macOS shows its unlock prompt once per call and Cancel is reported as `AccessDenied`. With no prompt possible, a locked keychain file answers `errSecAuthFailed` (-25293), the same code macOS can give when the user clicks Deny on the access prompt; the status code can't tell the two apart, so both are reported as `AccessDenied` (the debug log keeps the code). `Locked` is reported only for `errSecInteractionNotAllowed` (-25308), which no automated test produces. Deleting needs no unlock: with no prompt possible, `delete` and `delete_all_for_profile` remove the items from a locked keychain file (the password data is never read); whether macOS prompts for a delete with interaction on is not tested. Callers (009–012) treat `Locked` and `AccessDenied` alike: user action needed, no automatic retry.
  5. The adapter makes a fixed, bounded number of SecItem calls per operation (get and delete: one; set: at most four, each chosen by the last one's status — a duplicate leads to an update, an item removed by another process to an add; delete_all_for_profile: one search plus one delete per matching item), plus one SecKeychainCopyDefault per call in the login() store, and never retries on any other status; all calls of the process run one at a time (one lock), so a call waiting on a prompt holds the others; a caller that retries on `AccessDenied` or `Locked` re-shows the macOS prompt each time. The connect flow and Reconnect policy (009) treat both as needing user action (no automatic retry).
  6. The main-thread debug check covers the four store methods only, not the `login()` / `in_file()` constructors (neither shows a prompt: `in_file()` unlocks with the given password).
  7. Copies of the password outside this code's buffers are not zeroized: the CoreFoundation `CFData` the Keychain call needs, and the bytes of an unexpected `get` result shape dropped on the `Other(0)` path.
  8. On a locked keychain, whether an item exists is still visible to the same user (file-keychain attributes are not encrypted; the OS model, see Known limit 3).
  9. A KeychainStore exists only over the current default keychain (login(), fetched on each call) or a keychain file the OS opened and unlocked (in_file(); anything else is refused with KeychainOpenError), because the OS adds an item whose target keychain doesn't resolve to the default keychain. login() follows a change of the default keychain: items in the old default then read NotFound. A file removed, replaced or made unreadable after in_file() makes set answer Other(<OS status>) (probed: removed or renamed 100002, garbage or truncated -25295, a directory 100021, chmod 000 -61); a file replaced by another keychain can keep working through the OS's open handle; in every probed case nothing reached the default keychain (not a permanent test). login() fetching the default keychain on each call holds by construction and has no test (AC 7 forbids opening the login keychain in tests).
  10. errSecInvalidRecord (-67701, an item removed during the call) is reported as NotFound; set returns NotFound only when other processes removed the item during each of its four calls.

## 8b. Hostile shapes

- Guard: `Password` validation and the account-name rule. Threat model: a password that would
  break or inject into openconnect's stdin line; a username that makes one Profile's account
  name match another Profile's items; a secret leaking through errors. It does not protect
  against another app the user lets through the Keychain prompt.
- Refused / safe shapes, each a §13 test: password with `\n`, `\r\n`, `\0`, only a newline,
  1025 bytes, invalid UTF-8; username `other-uuid:x` (can't collide — the account always starts
  with this Profile's own id); `delete_all_for_profile` with a Profile id that is a prefix of
  another (impossible with fixed-length UUIDs; tested with two UUIDs sharing a long prefix).
- Errors: an OS error message from Security framework is mapped to a code, never passed through
  as text (it can contain the account name).

## 9. Dependencies

- 001 (Profile id type, username type), 003 (`SecretString`, `capture_logs()`).

## 9b. Interactions with merged work

- 001's `ProfileId` and `Username` types form the account name; a test checks the format.
- 003's redaction types: `Password` wraps `SecretString`; `capture_logs()` checks no leak.
- New crate `security-framework` (already in the stack) must pass `make security`.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `security_framework::passwords::{set_generic_password, get_generic_password,
delete_generic_password}` cover set/get/delete; `delete_all_for_profile` needs a
  `SecItemCopyMatching` search on service and an account prefix filter done in Rust.
- For tests, a temporary keychain file (`SecKeychain::create`) added to the search list only
  for the test.

## 11. QA Notes

- No UI yet: after 011 ships, set a password, check Keychain Access shows an item "OpenConnect
  UI — <profile id>" with account `<id>:<username>`, and no username or server in the label.
- Lock the login keychain, trigger a read → macOS's unlock prompt appears once; Cancel → `AccessDenied` ("Keychain access denied"), not a crash and no second prompt.
- With an unsigned dev build, click Deny on the "allow access" prompt → `AccessDenied` ("Keychain access denied"), no second prompt; note the `code=` of the `event="keychain"` debug line (-25293 or -128) in the QA log.
- Lock the login keychain, use "Forget password" (after 011) → the item is removed; note whether macOS showed a prompt.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] Given the fake store, when set → get → delete, then the values and `NotFound` are as stated
      (core tests, no macOS API).
- [ ] Given a throwaway keychain, when the adapter sets twice and reads, then one item exists with
      the exact service and account, and the second value is returned.
- [ ] Given items for two Profiles, when `delete_all_for_profile(A)`, then only A's items are
      gone (including a username with `:` and UUIDs sharing a long prefix).
- [ ] Given each refused password shape in §8b, then `InvalidInput` and the error text does not
      contain the value.
- [ ] Given 1024-byte and space-padded passwords, then stored and returned exactly.
- [ ] Given a locked throwaway keychain with Keychain user interaction off, when `get` and `set`, then `AccessDenied` (the OS answers `errSecAuthFailed`; Known limit 4); when `delete` and `delete_all_for_profile`, then they succeed and remove only the matching items (the OS deletes without unlocking; Known limit 4); no retry, no prompt.
- [ ] Given every code path above, when run under `capture_logs()`, then no password appears.
- [ ] UI thread: the adapter is only called from workers (asserted by a debug check that
      panics in tests if called on the main thread).
- [ ] IPC, OS states beyond lock/deny: N/A — no Helper call.

## 14. Spec Reference Summaries (Pre-fetched)

- §F3: password stored per Profile as a generic-password item (service = app bundle id, account
  = `profile-id:username`); "Remember password" toggle; "Forget password"; prompt when none is
  stored or auth fails.
- §Architecture: secrets path Keychain → Agent → socket → Helper → openconnect stdin; never in
  argv, env, logs or files.
- architecture.md _Data_: Keychain items (service = bundle id) owned by the Agent; removed by
  "Forget password" or Profile deletion.
- AGENTS.md _VPN credentials only in the Keychain_: password, TOTP secret and Session cookie are
  the only reversibly stored secrets, only in the Keychain; read just in time, held as
  SecretString.
