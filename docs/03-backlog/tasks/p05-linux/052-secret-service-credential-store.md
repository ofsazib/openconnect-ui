---
task: 052
title: "[Desktop] Secret Service credential store for Linux"
type: Story
priority: P2
status: Ready
epic: Linux support
parent:
depends_on: [051]
spec_refs: [A8, §Non-functional (Security), NFR-SEC-001]
adr_refs: [ADR from task 050]
fr_refs: [NFR-SEC-004, NFR-PLAT-004]
security_sensitive: true # credentials and secrets
data_loss: false
estimate: 3
risk: high # security_sensitive; secret storage
created: 2026-12-10
---

# 052 — [Desktop] Secret Service credential store for Linux

## 1. Objective

Implement the Linux adapter of the `CredentialStore` port on the freedesktop Secret Service
(GNOME Keyring / KWallet via libsecret's D-Bus API), so the VPN password, TOTP secret and Session
cookie are stored on Linux only in the platform keystore.

## 2. Scope

- Linux `CredentialStore` adapter under `cfg(target_os = "linux")`, using the `secret-service`
  crate (or `keyring` with its Secret Service backend; pick in the plan, ADR if new dep pattern).
- Item attributes: `service = <bundle id>`, `account = <profile id>:<kind>` (kind = password |
  totp | cookie), mirroring the macOS Keychain naming.
- Read just in time into `SecretString`; zeroize after use.
- Locked collection: unlock prompt once per read; user cancels → connection refused with a clear message.
- No Secret Service on the bus → connect refused with "No secret store found. Install and unlock
  GNOME Keyring or KWallet."; never a file fallback.

## 3. Out of Scope

- Migrating macOS Keychain items (none on Linux). Any macOS change.

## 4c. Technical Requirements — Desktop

- Design reference: existing credential rows in Settings; only the label differs on Linux:
  "In Keychain" becomes "In keyring" (word only).
- Platform code: D-Bus calls only in the Linux adapter.
- Threads: D-Bus calls on the tokio runtime, never the UI thread.
- Stored data: Secret Service items as above; nothing in `profiles.toml`, argv, env or logs.
- Processes and IPC: secrets flow Secret Service → Agent → Helper → openconnect stdin (NFR-SEC-001).
- OS states: keyring locked after login or screen lock → prompt on next read.
- Accessibility: unchanged.

## 5. Functional Requirements

- NFR-SEC-004 — full.
- NFR-PLAT-004 — no-regression part.

## 6. Acceptance Criteria

- Saving a Profile's password, TOTP secret or Session cookie on Linux writes a Secret Service item with the attributes above and nothing else to disk (NFR-SEC-004).
- Reading returns a `SecretString`; its Debug and Display print `[REDACTED]` (NFR-SEC-004).
- Deleting a Profile deletes its three items (NFR-SEC-004).
- Locked keyring + user cancels unlock → connect refused with "Keyring is locked. Unlock it to connect." (NFR-SEC-004).
- No Secret Service → connect refused with the message in Scope; no file is created (NFR-SEC-004).
- No secret value appears in logs, IPC error messages, `profiles.toml`, argv or env (NFR-SEC-004).
- macOS no-regression: Linux deps only under `[target.'cfg(target_os = "linux")'.dependencies]`; macOS `make check` green; `cargo tree` for both Apple targets shows no new crate; macOS release files unchanged; manual macOS Keychain smoke (save, connect, delete Profile) passes (NFR-PLAT-004).

## 8. Edge Cases

- Two Agents can't run (single instance, NFR-REL-002); two concurrent reads of the same item from one Agent return the same value.
- Very long Session cookie (8 KiB): stored and read intact.
- Item exists but with a wrong attribute set (from another app): ignored, not read.
- Known limits: any process of the same user with D-Bus access can read an unlocked keyring item; same trust level as the macOS Keychain's per-user model.

## 8b. Hostile shapes

- Guard: the adapter reads only items whose attributes match exactly. Threat: another app's item
  with a lookalike service name is read as ours. Allow-list: `service == <bundle id>` AND `account`
  matching `<uuid>:(password|totp|cookie)`. Refused: a different service; an account with an
  unknown kind; an account with extra segments; a non-UUID profile id. Default branch refuses.

## 9. Dependencies

- 051 (`CredentialStore` port).

## 9b. Interactions with merged work

- Settings credential rows (tasks 045.x): label word only.
- Reconnect with Session cookie reuse (FR-RECON): reads the cookie through the port; unchanged logic.

## 10. Implementation Notes (optional)

- Test against a real `gnome-keyring-daemon` in CI under `dbus-run-session`. Non-binding.

## 11. QA Notes

- Ubuntu 24.04 desktop: add a Profile, save password, log out/in, connect (keyring unlock prompt), delete Profile, check `seahorse` shows no leftover items.
- macOS: Keychain smoke as in Section 6.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Negative and concurrency

- [ ] Refusals: Given items with a foreign service / unknown kind / extra segment / non-UUID id, When read, Then each is ignored.
- [ ] State transitions: Given a locked keyring, When the user cancels, Then connect is refused; When unlocked, Then connect proceeds.
- [ ] Races: Given two concurrent reads of the same item, Then both return the same value and no error.
- [ ] Secrets: Given a read secret, When Debug/Display/logged, Then `[REDACTED]`; captured logs contain no secret.
- [ ] Error paths: Given no Secret Service on the bus, Then the stated message and no file written.

### Desktop

- [ ] Given Linux, When save/read/delete each kind, Then the round trip holds (real keyring in CI).
- [ ] Given an 8 KiB cookie, Then it round-trips intact.
- [ ] Given the UI thread, Then no D-Bus call runs on it (stalled fake keeps the UI responsive).
- [ ] Given macOS, When `make check` runs, Then green; `cargo tree` for Apple targets unchanged.
- [ ] Manual macOS Keychain smoke passes.

## 14. Spec Reference Summaries (Pre-fetched)

- A8 / NFR-SEC-004: Linux secrets only in the Secret Service, read just in time as SecretString, no file fallback.
- NFR-SEC-001: secrets reach openconnect only via the Helper on stdin; never argv, env, logs or files.
- Invariant: secure storage on device — platform keystore only.
