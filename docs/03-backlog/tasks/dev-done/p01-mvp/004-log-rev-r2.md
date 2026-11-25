# 004 — review, round 2

verdict: FAIL
mode: normal
pass_sha: 611a45bd87d49b89f4e796a7b8960f0a76cd1004

run: quick · round: 2 · base: origin/dev. Full gate not run, by policy. `test-related` not run (run level quick); scoped to the diff through the task's own tests.

## 4.0 Reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## Test results

- New and changed tests: `cargo nextest run -p agent --lib --test keychain_store --test keychain_locked --test keychain_main_thread` 35/35 passed. `cargo nextest run -p ocui-core -E 'test(credentials)'` 16/16 passed.
- `cargo fmt --all --check`: passed. `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`: passed.
- Race tests T24, T36 and T37 with `--stress-count 20`: 20/20 iterations passed, with no timeout.
- `make security` on the merged HEAD (Cargo.lock changed in the merge): exit 0, all scanners passed.
- 4.2 `test-related`: not run (run level quick).

## Findings

### F1 [wording] Task doc §8 Known limit 9 says how a removed or replaced keychain file fails. Two probed shapes break that claim.

- `docs/03-backlog/tasks/p01-mvp/004-keychain-password-store-per-profile.md:102`, last sentence. The code is right: in all 9 probed shapes, nothing reached the default keychain, so the sec F1 fix holds. Only the claimed results are wrong. A file replaced by a directory answers `Other(100021)`. A file replaced by another (locked) keychain answers `Ok` for set, get and delete_all, through the OS's open handle. A chmod 000 file, a nearby case, answers `Other(-61)`.
- How it was reproduced: a temporary integration test (now deleted). It builds `Throwaway::store()`, changes the file, then runs `set`, `get` and `delete_all_for_profile` on a worker. Then `security find-generic-password -s dev.ofsazib.openconnect-ui -a <acct>` checks the default keychain, and the item is deleted from it.
- Class: claims about how a store behaves after `in_file` succeeded and the file then changed.
- Fix: old → new. Old: `A file removed or replaced after in_file() answers Other(100002) / Other(-25295) (not a permanent test).` New: `A file removed, replaced or made unreadable after in_file() makes set answer Other(<OS status>) (probed: removed or renamed 100002, garbage or truncated -25295, a directory 100021, chmod 000 -61); a file replaced by another keychain can keep working through the OS's open handle; in every probed case nothing reached the default keychain (not a permanent test).`

| shape (after `in_file`)             | result                                                             |
| ----------------------------------- | ------------------------------------------------------------------ |
| untouched (control)                 | set Ok, get Ok, delete_all Ok(1); default: none                    |
| removed                             | set Other(100002), get NotFound, delete_all Ok(0); default: none   |
| renamed away                        | set Other(100002); default: none                                   |
| replaced by garbage                 | set Other(-25295); default: none                                   |
| truncated in place to 100 bytes     | set Other(-25295); default: none                                   |
| replaced by a directory             | set Other(100021); default: none (breaks the claim)                |
| chmod 000                           | set Other(-61); default: none (not in the claim)                   |
| replaced by another locked keychain | set Ok, get Ok, delete_all Ok(1); default: none (breaks the claim) |
| locked                              | set AccessDenied, get NotFound (absent item, KL8); default: none   |

## Probes (new; not in the impl log)

| probe                                                         | result                                                                                                                                                   |
| ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `in_file` on an empty (0-byte) file                           | `Err(Os(-25295))`                                                                                                                                        |
| `in_file` on a FIFO                                           | `Err(NotAFile)`                                                                                                                                          |
| `in_file` on `<keychain>/` (trailing slash)                   | `Ok` (canonicalize resolves to the same file; harmless)                                                                                                  |
| `in_file` on `<dir>/../<dir>/ocui-test.keychain`              | `Ok` (same file)                                                                                                                                         |
| `in_file` on an unlocked valid keychain with a wrong password | `Ok` (KL-R2-5 / §8 KL6, as stated)                                                                                                                       |
| the 9 post-construction shapes above                          | no item ever in the default keychain; afterwards `security find-generic-password -s dev.ofsazib.openconnect-ui` on the default keychain → 44 (none left) |
| stress T24 + T36 + T37 × 20                                   | 20/20 passed                                                                                                                                             |

## Checks

- a / a2: all of §6 AC 1–7 have passing tests whose assertions I read: T15 `set_twice_leaves_one_item_with_exact_attributes`, `get_absent_is_not_found`, `delete_removes_only_that_item`, `delete_all_for_profile_removes_only_that_profile`, the core `password_*` tables, `map_status_closed_table`, `no_secret_or_username_in_logs_or_errors`, `throwaway_keychain_stays_off_the_search_list`. Round 2 rows T35–T38 and the T9 `-67701` row are built as the plan says. No gaps in the Test table.
- b: each §13 line has a test. The IPC N/A holds.
- c: §3 is untouched.
- d: VPN credentials invariant: no secret in argv, env, files or logs. `KeychainOpenError` is `Copy` and holds only a tag or an `i32`; the `in_file` password goes only to `SecKeychainUnlock`. The Helper command set is not touched.
- e: provisioning is N/A.
- f: names, service, account and label match spec §F3.
- g: fmt and clippy are clean. `unsafe` is not used.
- h: `make security` exit 0. sec F1 holds by construction plus probes. sec F2 holds: closed `next_step` (T38), process-wide lock (T36), cross-process deletes (T37).
- i: README.md:108-114, app.md:62 and app.md:154 hold. §8 KL5, KL6 and KL10 hold against the code. KL9 → F1.

## Notes (non-blocking)

- accept: `crates/agent/tests/keychain_store.rs:340` doc comment repeats "Task 004 round 2 F2." twice. This is cosmetic.
- accept: the `KEYCHAIN_CALLS` lock serialises every Keychain call, including one that waits on a prompt (§8 KL5). This was chosen on purpose (one prompt at a time); 009 must keep Keychain calls off any latency-critical path. Flag: lock.
- accept: `login()` per-call default fetch has no test (AC 7 forbids touching the login keychain). It holds by construction (`Target::Default` arm). Flag: guard.

## Commands run

| command                                                                                                                                | exit                           |
| -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------ |
| `git fetch origin && git pull`                                                                                                         | 0                              |
| `node scripts/test-evidence.mjs check --app app --task-doc …004-keychain-password-store-per-profile.md`                                | 1 (reuse: no)                  |
| `make x CMD="cargo nextest run -p agent --lib --test keychain_store --test keychain_locked --test keychain_main_thread"`               | 0 (35/35)                      |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(credentials)'"`                                                                   | 0 (16/16)                      |
| `make x CMD="cargo fmt --all --check"` && `make x CMD="cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"` | 0                              |
| `make x CMD="cargo nextest run -p agent --test zz_probe_rev --no-capture"` (temp probe, deleted)                                       | 0 after fixing the probe setup |
| `make x CMD="cargo nextest run -p agent --test keychain_store -E '…racing_stores                                                       | overlapping_sets               | another_process_deletes' --stress-count 20"` | 0 (20/20) |
| `make security`                                                                                                                        | 0                              |
| `node scripts/claims-scan.mjs`                                                                                                         | 0                              |
| `security find-generic-password -s dev.ofsazib.openconnect-ui` (default keychain, after probes)                                        | 44 (none)                      |
