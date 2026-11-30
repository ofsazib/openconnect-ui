# 032 — implementation log, round 2

run: quick · mode: fix · size: full · approach: change · fix commit `de8bc95` (plan `## Fix Round 2` in the same commit)

## Commands run

| command                                                                                                                                                                                                              | exit | SHA                                     |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | --------------------------------------- |
| `make tools-up`                                                                                                                                                                                                      | 0    | 0c5bee2                                 |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(/killswitch::/)'"` (41 tests)                                                                                                                                   | 0    | 0c5bee2 + uncommitted (= de8bc95 code)  |
| `make x CMD="cargo nextest run -p helper -E 'test(/killswitch/) \| binary(install_script) \| binary(killswitch_e2e)'"` (58 tests)                                                                                   | 0    | 0c5bee2 + uncommitted (= de8bc95 code)  |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p helper --all-targets --all-features --locked -- -D warnings && cargo fmt --manifest-path crates/it/Cargo.toml --all --check && cargo clippy --manifest-path crates/it/Cargo.toml --all-targets --offline -- -D warnings && cargo check --manifest-path crates/it/Cargo.toml --all-targets --offline"` | 0    | 0c5bee2 + uncommitted (= de8bc95 code)  |
| `make x CMD="cargo check --manifest-path crates/it/Cargo.toml --all-targets --offline"` (normal F2 row)                                                                                                             | 0    | 0c5bee2 + uncommitted (= de8bc95 code)  |
| `make x CMD="cargo test --manifest-path crates/it/Cargo.toml --lib --offline"` (29 tests)                                                                                                                            | 0    | 0c5bee2 + uncommitted (= de8bc95 code)  |
| `bash -n packaging/helper-install.sh`                                                                                                                                                                                | 0    | 0c5bee2 + uncommitted (= de8bc95 code)  |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                       | 0    | 0c5bee2 + uncommitted                   |
| `node scripts/merge-recheck.mjs --pre-review`                                                                                                                                                                        | 0 (`continue`) | de8bc95                       |

Files edited: `crates/core/src/killswitch/addr.rs`, `crates/core/src/killswitch/rules.rs`, `crates/helper/src/killswitch.rs`, `crates/helper/src/killswitch_tests.rs`, `crates/helper/tests/install_script.rs`, `crates/it/src/{fake_helper,preflight,scenario}.rs`, `crates/it/tests/scenarios.rs`, `packaging/helper-install.sh`, `docs/03-backlog/known-failures.md` (KF-008), `032-log-plan.md` (`## Fix Round 2`).

## Not run

| what                                         | why                                                                                                           |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `make test` (final writing run, evidence)    | run level quick (blocked by `run-level-guard.mjs`); no `.test-evidence*` written, so the reviewer reruns       |
| test-related, preflight, full gate           | run level quick                                                                                               |
| `make security`                              | run level quick; no dependency change in round 2                                                              |
| `shellcheck packaging/helper-install.sh`     | not installed on this host; `bash -n` and the T30 rows ran the script                                         |
| real pf / real uninstall on a Mac as root    | QA (§11); T30 stubs print the real upper-case `kern.bootsessionuuid` shape                                    |

## Class sweep

| finding         | class                                                                 | siblings checked                                                                                                                                                  | fixed / tested                                     |
| --------------- | --------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| sec F1          | allow-list bounding size, not address class                           | `Gateway::new` (internet gateway by design), `GatewaySet::from_stored`, LAN multicast lines, `lan_set`; `grep -rn "LanNet::from_iface"`: only addr/rules/controller tests (private nets) | `LanNet` (T4 54 rows, T4b)                         |
| sec F2          | pass by port alone to `any`                                           | every `to any` / `from any` in `rules.rs`: gateway (typed), LAN (typed), NDP (Known limit 20), DHCP                                                               | DHCP fixed consts (T1, T1c, P3 test)               |
| sec F3 / norm F1 | canonical stored value vs raw live value                             | Rust `settle_file_token`, `clear`, `run_boot_id` (all `BootId`); `grep -rn bootsessionuuid` in `*.sh`, `*.mjs`, Makefile → only `helper-install.sh`                | script `canon_boot_id` both sides (T30 4 + 13 rows) |
| norm F2         | widened enum, exhaustive matches outside the gated workspace          | all `Reply::Status {` / `Request::` matches in `crates/it` (7 sites)                                                                                               | 4 sites fixed; `cargo check`/`clippy` of `crates/it` 0 |
| sec note spawn  | failed background start leaves a stale status                         | other Helper workers: none publishes a status                                                                                                                     | T43b                                               |

## Notes

| item                                                                                                                       | cleared by                                                                                                     |
| -------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `addr.rs` module doc: LAN allow-list closed list (4 v4 + 2 v6 ranges, v6 prefix ≥ 16, contiguous, else refused)            | `LAN_RANGES_V4/V6`, `MIN_LAN_PREFIX_V6`, `from_iface` `!inside` → `Err`; T4                                     |
| `LAN_RANGES_V4` / `LAN_RANGES_V6` docstrings                                                                               | the consts themselves; T4 edge rows                                                                            |
| `rules.rs` module doc item 4 / 4c and "no DHCP line passes a packet out to a unicast address"                               | `DHCP4` / `DHCP6` consts; T1 golden, T1c                                                                       |
| `DHCP4` / `DHCP6` docstrings                                                                                               | T1 exact text                                                                                                  |
| `rules.rs` item 5 "(private or link-local only, see `addr`)"                                                               | T4, T4b                                                                                                        |
| `killswitch.rs` module doc + `spawn_with` doc (failed start: jobs fail, status by state read, `Absent` → `Inactive`, else `Degraded`) | exhaustive `match` on `StateRead`; T43b (armed, tampered, absent, `Unavailable`)                               |
| `helper-install.sh:19-22` header (both lower-cased, well-formed UUID, else `stale_token`)                                   | `canon_boot_id`; T30 release rows (case) and refusal rows                                                      |
| `helper-install.sh:404-407` `canon_boot_id` comment                                                                         | the function's regex + `tr`; T30 rows `not-a-uuid`, 35 chars, `UUID x`, no dashes                               |
| KF-008 row wording                                                                                                         | narrowed to what the reviewer observed ("per the security reviewer; not yet triaged")                          |
| for the orchestrator: plan `## Fix Round 2` → _Doc fixes_ (task doc §2 :35, §8 limit 11 :115, limits 22–27, §8b G1 :133, G2 :137) | to apply; KF-008 needs a tracking task                                                                         |
| for the orchestrator: DHCPv4 "and the local subnets" is met through the `allow_lan` subnet rules only (no per-subnet DHCP line without `allow_lan` or in the safe rules: unicast renew falls back to broadcast rebinding) | Known limit 26; reverse needs a decision (would need `getifaddrs` on every arm/restore)                         |
| changed probe rows                                                                                                         | P22–P25 added (plan Fix Round 2)                                                                               |
