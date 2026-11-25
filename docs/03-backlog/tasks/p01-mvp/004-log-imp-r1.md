# 004 — implementation log, round 1

run: quick · mode: build · plan review passed (004-log-rev-r1-plan2.md) · D2 ruling: domain clarify, option (b)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | afcf267 |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --no-default-features --locked && cargo nextest run --all-features --locked -p ocui-core -E 'test(credentials)' && cargo nextest run --all-features --locked -p agent --test keychain_store --test keychain_locked --test keychain_main_thread && cargo nextest list --all-features --locked -p agent --test keychain_main_thread"` | 0 — core 16/16, agent 13/13; list = exactly `agent::keychain_main_thread main_thread_check` | afcf267 (clean tree) |
| T25 red: `\|\| true` patched into `off_main_thread` → `cargo nextest run -p agent --test keychain_main_thread` | 1 — `get did not panic on the main thread`; patch reverted | cbdb713 + uncommitted |
| probe (scratch, deleted): `load_data` search on a locked throwaway keychain, interaction off | `-25293`; attributes-only search `Ok` | cbdb713 + uncommitted |
| probe (T20 with prints, reverted): `get`, `set`, `delete`, `delete_all_for_profile` on a locked keychain | `AccessDenied` (`-25293`), `AccessDenied` (`-25293`), `Ok(())`, `Ok(1)` | 4048001 − 1 + uncommitted |
| `make security-db` | 0 | — |
| `make security` | 0 — all scanners passed | afcf267 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 — `continue` (origin/dev not moved) | afcf267 |
| `node scripts/claims-scan.mjs` | 0 — 79 lines (3 outside task logs) | afcf267 |

Files edited: `Cargo.toml`, `Cargo.lock`, `README.md`, `crates/core/Cargo.toml`, `crates/core/src/lib.rs`, `crates/core/src/credentials/{mod,password,account,memory}.rs`, `crates/agent/Cargo.toml`, `crates/agent/src/lib.rs`, `crates/agent/src/platform/{mod,keychain}.rs`, `crates/agent/tests/{keychain_store,keychain_locked,keychain_main_thread}.rs`, `crates/agent/tests/support/throwaway.rs`, `docs/01-technical-specs/01-architecture/architecture.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/03-backlog/tasks/p01-mvp/004-log-plan.md`.

## Test table status

| ID | status |
| --- | --- |
| T1–T14, T23 | pass (core, 16 tests incl. 3 proptests) |
| T15–T19, T21, T22, T24, T26, T31 | pass (`keychain_store`, 12 tests incl. `delete_removes_only_that_item`) |
| T20 | pass under the ruling (`locked_keychain_without_prompt_refuses_read_and_write_allows_delete`: `get`, `set`, `get` again → `AccessDenied` with `code=-25293`; `delete` → `Ok`, item gone by attribute search; `delete_all_for_profile` → `Ok(2)`, Profile A's items gone, B's item and the other-service item kept; one log event per op, no retry) |
| T25 | pass (red seen; nextest list proof) |
| T27, T32, T34 | pass (through T7, T22, T23, T5/T6/T8, T11–T13) |
| T28 | pass (`make security`) |
| T29, T33 | N/A — as in the plan |
| T30 | pass (map, T9); real dialog: human QA |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| locked keychain answers `-25293`, not `-25308` | OS status → `CredentialError` map | every adapter op on a locked keychain (`get`, `set`, `delete`, `delete_all_for_profile`) in T20 | ruling (b): map unchanged; T20 asserts each op's observed result |
| debug log dropped the OS code for mapped errors (`AccessDenied` logged `code=0`) | log fields of the adapter | all four ops through one `log_call`; `Fail { error, code }` carries the OS code on every OS failure path (`get`, `set` add/update/re-add, `delete`, `delete_all` search/delete) | fixed; T20 asserts `code=-25293`, T22 asserts `code=-25300` and `code=0` |
| clippy test allowances don't reach `harness = false` binaries or non-`#[test]` helpers | lint scope of test code | `tests/support/throwaway.rs`, `tests/keychain_main_thread.rs`; `crates/helper/tests/common/mod.rs` (unchanged) | `#![allow(...)]` with `reason` on both files |
| semgrep `rust.lang.security.args.args` on the test runner's args | semgrep finding in test code | `grep -rn "env::args" crates/` → only `keychain_main_thread.rs` | `// nosemgrep: rust.lang.security.args.args` with the reason line |

## Notes

| item | note |
| --- | --- |
| ruling | domain clarify (round 1), option (b): `map_status` and T9 unchanged; T20 renamed `locked_keychain_without_prompt_is_access_denied`; plan D2, T20, T31, P7, state matrix, KL1, KL3 edited as instructed; plan `## Build ruling (round 1)` records it |
| delete ruling | domain ruling (round 1): `delete` / `delete_all_for_profile` succeeding on a locked keychain is OS behaviour, no secret is read; no map arm. T20 renamed and extended; plan T20, P7, state matrix, KL1 updated. On the locked keychain the other-service item is checked by attributes (its data can't be read while locked). |
| deviations from plan | `core-foundation 0.10.1` direct macOS dependency of `agent` (`CFData` for item data; already in the graph); extra test `delete_removes_only_that_item`; T25 skips with a line in release builds; the adapter logs the real OS code (task §8 Known limit 4 "the debug log keeps the code") |
| claims list | `README.md:102` "never open the login keychain" → by construction: every test store comes from `Throwaway::store` (`KeychainStore::in_file`); `grep -rn "login()" crates/agent/tests` → none; T26 for the search list. `app.md:62` "`core` never depends on a platform crate" → pre-existing sentence; `crates/core/Cargo.toml` has no security-framework / objc2. `app.md:148` → as README:102. `keychain.rs` `log_call` doc "No username, account name, label or password is a field" → by construction (its parameters are `op`, `id`, outcome tag, code, count) and T22. `password.rs` "its only constructors" → private field, T6/T8. `account.rs` "Its only constructor" → private field; T11–T13. Task-log lines: plan/review text, not product claims. |
| T26 | `SecKeychainCreate` does not add the keychain to the user search list on this host (test green) |
