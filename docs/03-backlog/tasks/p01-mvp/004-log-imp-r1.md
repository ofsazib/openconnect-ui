# 004 — implementation log, round 1

run: quick · mode: build · result: partial (T20 red: D2 status map vs observed OS status)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --no-default-features --locked && cargo nextest run --all-features --locked -p ocui-core -E 'test(credentials)' && cargo nextest run --all-features --locked -p agent --test keychain_store --test keychain_locked --test keychain_main_thread"` | 1 (fmt, clippy, check pass; core 16/16 pass; agent 12/13 pass, T20 `keychain_locked::get_on_locked_keychain_is_locked` fails: `left: AccessDenied right: Locked`) | 80c…→ cbdb713 content + uncommitted (run before the commit; cbdb713 adds only the `nosemgrep` comment line after it) |
| `make x CMD="cargo nextest list --all-features --locked -p agent --test keychain_main_thread"` | 0 — lists exactly `agent::keychain_main_thread main_thread_check` | same |
| T25 red: `|| true` patched into `off_main_thread` temporarily → `cargo nextest run -p agent --test keychain_main_thread` | 1 — `main_thread_check: FAILED: get did not panic on the main thread`; patch reverted | same |
| probe (scratch test, deleted): search with `load_data` on a locked throwaway keychain, user interaction off | status `-25293` (`errSecAuthFailed`); attributes-only search on the same locked keychain → `Ok` | same |
| `make security-db` | 0 | — |
| `make security` | 0 — all scanners passed (semgrep needed `// nosemgrep: rust.lang.security.args.args` on the test-runner args line of `keychain_main_thread.rs`) | cbdb713 |
| `node scripts/claims-scan.mjs` | 0 — 67 lines (3 outside task logs) | cbdb713 |

Files edited: `Cargo.toml`, `Cargo.lock`, `README.md`, `crates/core/Cargo.toml`, `crates/core/src/lib.rs`, `crates/core/src/credentials/{mod,password,account,memory}.rs`, `crates/agent/Cargo.toml`, `crates/agent/src/lib.rs`, `crates/agent/src/platform/{mod,keychain}.rs`, `crates/agent/tests/{keychain_store,keychain_locked,keychain_main_thread}.rs`, `crates/agent/tests/support/throwaway.rs`, `docs/01-technical-specs/01-architecture/architecture.md`, `docs/01-technical-specs/07-coding-standards/app.md`.

## Test table status

| ID | status |
| --- | --- |
| T1–T14, T23 | pass (core, 16 tests incl. 3 proptests) |
| T15–T19, T21, T22, T24, T26, T31 | pass (`keychain_store`, plus `delete_removes_only_that_item`) |
| T20 | **fail** — locked throwaway keychain, interaction off → OS returns `-25293`, mapped by D2 to `AccessDenied`, test expects `Locked` |
| T25 | pass (red seen; nextest list proof) |
| T27, T32, T34 | pass (through T7, T22, T23, T5/T6/T8, T11–T13) |
| T28 | pass (`make security`) |
| T29, T33 | N/A — as in the plan |
| T30 | pass (map, T9); real dialog: human QA |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| final writing run (`make test`) | run level quick; and T20 is red pending the D2 ruling |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| T20: locked keychain gives `-25293`, not `-25308` | OS status → `CredentialError` map | every arm of `map_status` (T9); every adapter op on a locked keychain (`get`, `set` in T20) | not fixed — needs the D2 ruling (Notes) |
| clippy test allowances don't reach `harness = false` binaries or non-`#[test]` helpers | lint scope of test code | `tests/support/throwaway.rs`, `tests/keychain_main_thread.rs`; `crates/helper/tests/common/mod.rs` (unchanged, compiles clean) | `#![allow(...)]` with `reason` on both new files |

## Notes

| item | note |
| --- | --- |
| **question for the orchestrator (D2)** | Observed on this host: a locked keychain file read with user interaction off returns `errSecAuthFailed` (`-25293`), not `errSecInteractionNotAllowed` (`-25308`). Under the confirmed D2 table that is `AccessDenied`, so `Locked` is unreachable in the T20 setup and possibly in production. Options: (a) map `-25293` → `Locked` and keep `-128` → `AccessDenied` (risk: if the ACL "Deny" button returns `-25293`, a denial reads as `Locked`; unverified here, needs a human click); (b) keep the table and change T20 / §13 line 6 / §8-4 to expect `AccessDenied` for a locked keychain (then nothing produces `Locked` in tests); (c) map both `-25293` and `-25308` → `Locked`, `-128` → `AccessDenied`. I did not pick one (implementer-rare _Clarifications_). Change is one arm in `crates/core/src/credentials/mod.rs::map_status`, T9's table, T20, and the plan's D2 / KL1 / DF2–DF3 text. |
| claims list | `README.md:102` "never open the login keychain" → cleared by construction: every test store comes from `Throwaway::store` (`KeychainStore::in_file`); `grep -n "login()" crates/agent/tests` → none; and T26 for the search list. `app.md:62` "`core` never depends on a platform crate" → pre-existing sentence, unchanged meaning (`ocui-core` deps: no security-framework, checked in `crates/core/Cargo.toml`). `app.md:148` "never the login keychain" → same as README:102. Task-log lines (64): plan/review text, not product claims. |
| deviations from plan | `core-foundation 0.10.1` added as a direct macOS dependency of `agent` (needed for `CFData` in `ItemAddValue::Data` / `ItemUpdateValue::Data`; already in the graph through security-framework); `delete_removes_only_that_item` added beside T18; T25 prints a skip line and passes in release builds (re-check note). |
| T26 | the throwaway keychain from `SecKeychainCreate` is not added to the user search list on this host (test green), so no snapshot/restore needed. |
