# 004 — implementation log, round 2

run: quick · mode: fix · size: full · approach: change · inputs: `004-log-rev-r1.md`, `004-log-rev-r1-sec.md` (sec F1, F2; wording findings applied by the orchestrator in db4cd04)

## Commands run

| command | exit | SHA |
| ------- | ---- | --- |
| probe (temp `crates/agent/tests/zz_probe.rs`, deleted): read calls on 10 keychain shapes, interaction off | 0 (all `-25300`) | 26e3a3f + uncommitted |
| probe (same file): `add_generic_password` / `SecItemAdd` on missing, magic-only, truncated, valid keychain; default-keychain count + delete of the probe service after each | 0 (fallback for all but valid; final count 0) | 26e3a3f + uncommitted |
| probe (same file): `SecKeychainUnlock(password)` on 11 shapes; add after the file is truncated / removed | 0 | 26e3a3f + uncommitted |
| `make x CMD="cargo nextest run … -E 'test(racing_stores) \| test(overlapping_sets_leave_one_item)' --stress-count 60"` (chain only, no lock) | killed at 55/60: T24 55 pass; T36 48 pass, 3 TIMEOUT (deadlock, `sample` taken) | 26e3a3f + uncommitted |
| same + T37, lock added, round-1 transitions | 100: T37 failed 3/60 (`Err(NotFound)`, first add `-25300`) | 26e3a3f + uncommitted |
| same, final transitions (`next_step`) | 0 (60/60) | 26e3a3f + uncommitted |
| same, again | 0 (60/60) | 26e3a3f + uncommitted |
| T35 red: `unlock` line removed → `cargo nextest run -p agent --test keychain_store -E 'test(in_file_refuses)'` | 100 (`not a keychain`: `Ok(())` ≠ `Err(Os(-25295))`), restored | 26e3a3f + uncommitted |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --no-default-features --locked && cargo nextest run -p ocui-core -E 'test(credentials)' && cargo nextest run -p agent --test keychain_store --test keychain_locked --test keychain_main_thread"` | 0 (16 + 16) | 26e3a3f + uncommitted |
| `make x CMD="cargo fmt --all && cargo clippy … -D warnings && cargo nextest run -p agent --lib -E 'test(set_transitions)'"` | 0 | 26e3a3f + uncommitted |
| `node scripts/claims-scan.mjs` | 0 | 26e3a3f + uncommitted |
| `git commit` / `git push` | 0 | cd04090 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 → `merge-dev` (origin/dev moved: Cargo.lock, Cargo.toml, Makefile, README.md, crates/core/{Cargo.toml,src/lib.rs,src/openconnect/*}, crates/helper/*, crates/test-support/*, app.md, packaging/helper-install.sh) | cd04090 |

Files edited: `README.md`, `crates/core/src/credentials/mod.rs`, `crates/agent/src/{lib.rs,platform/mod.rs,platform/keychain.rs}`, `crates/agent/tests/{keychain_store.rs,support/throwaway.rs}`, `004-log-plan.md` (`## Fix Round 2`).

## Not run

| what | why |
| ---- | --- |
| final writing run (`make test`) | `merge-recheck --pre-review` → `merge-dev`; a _Final runs_ spawn runs it on the merged HEAD |
| preflight, test-related, baseline | run level quick |
| `make security` | no dependency change this round; not required by quick |

## Test table status (round 2 rows; others unchanged from round 1)

| ID | status |
| -- | ------ |
| T35 `in_file_refuses_a_keychain_that_does_not_resolve` | pass (red seen) |
| T36 `racing_stores_end_in_a_defined_state` | pass, 120/120 stress (red: 3 deadlocks in 51 without the lock) |
| T24 `overlapping_sets_leave_one_item` | pass, 120/120 stress |
| T37 `set_while_another_process_deletes_returns_ok` | pass, 120/120 stress (red: 3/60 with round-1 transitions) |
| T38 `set_transitions_closed_list` | pass |
| T9 `map_status_closed_table` (`-67701` row) | pass |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| ------- | ----- | ---------------- | -------------- |
| sec F1 | a store names a keychain whose add can fall back to the default | `grep -rn "SecKeychain::open\|SecKeychain::default\|set_location\|ItemAddOptions" crates/` → `keychain.rs` `login`, `in_file`, `keychain()`, `add_item`; `tests/support/throwaway.rs` `add_raw` (keychain from `CreateOptions::create`) | `Target` enum by construction; `in_file` refuses 10 shapes (T35); `login` fetches the default per call (KL-R2-1, untestable under AC 7) |
| sec F2 | OS statuses of overlapping writes | `get` / `delete` (-67701 → `NotFound` in `map_status`), `delete_all_for_profile` per-item delete and search (`is_gone(code)`), `set` add/update (`next_step`) | T9, T38, T24, T36, T37 |
| (new) Security framework deadlock under in-process overlap | in-process concurrency of Keychain calls | all 4 trait methods take `one_call_at_a_time()` after `off_main_thread()`; constructors don't (open/unlock only, before the store exists) | T36 (120/120) |

## Notes

| item | note |
| ---- | ---- |
| for the orchestrator: task doc | Doc fixes rows in `004-log-plan.md` `## Fix Round 2` → task doc §8 KL5 (call count, lock), KL6 (in_file unlocks), new KL9 (keychain target), new KL10 (-67701, `set` `NotFound`) |
| for the orchestrator: merge | origin/dev moved; merge `origin/dev`, then a _Final runs_ spawn (`make test`) |
| claims list | `keychain.rs` module doc "An add whose kSecUseKeychain does not resolve lands in the default keychain" \| reviewer sec F1 table + round-2 probe (4 shapes, both add APIs) |
| claims list | "login names the current default keychain, fetched again on each call … unless the user changes the default between the fetch and the add" \| `Target::Default` arm of `keychain()`; KL-R2-1 |
| claims list | "in_file … a file the OS can't open as a keychain, is refused" \| T35 (10 shapes, closed `?` chain) |
| claims list | "the Security framework's file-keychain code deadlocked when four threads … (3 of 51 runs)" \| stress log + `sample` (two `SecItemDelete` threads on KeychainCore mutexes) |
| claims list | `set_inner` / `next_step` doc "closed list … at most `SET_CALLS`" \| T38 |
| claims list | `KeychainOpenError` doc "Holds no path and no password" \| `Copy` enum of a tag / `i32`; T35 Display/Debug check |
| claims list | core `set` doc "`NotFound` only when other writers removed the item during each of the bounded attempts" \| `next_step` (gone → Add; last call's status returned); serialized in-process |
| claims list | `README.md:104-107` in_file sentence \| T35 |
| claims list | `README.md:102` "never open the login keychain" \| tests get stores only from `Throwaway::store` (`in_file`); `grep -rn "login()" crates/agent/tests` → none |
| top-FAIL 1 | `login()` per-call default has no test \| AC 7 forbids opening the login keychain; by construction + KL-R2-1 |
| top-FAIL 2 | the lock holds every Keychain call while one waits on a prompt \| KL-R2-2 (one prompt at a time is the intended UX; 009 runs calls on one worker) |
| top-FAIL 3 | `set` → `NotFound` after 4 conflicts is not produced by a test \| needs 4 external deletes inside one `set`; transitions unit-tested (T38), KL-R2-3 |
| probes | round-2 probes wrote only the service `dev.ofsazib.ocui-resolve-probe` to the default keychain and deleted it after each add; final count 0 |
