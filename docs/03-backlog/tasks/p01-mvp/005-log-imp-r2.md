# 005 — implementation log, round 2

run: quick · mode: fix · size: full · approach: change · code commit ca7e153 · plan: `005-log-plan.md` → _Fix Round 2_

## Commands run

| command | exit | SHA |
| ------- | ---- | --- |
| `make tools-up` | 0 | ca7e153 |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p helper -p ocui-test-support --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core -p helper -p ocui-test-support -E 'test(/openconnect/) \| binary(install_script) \| package(ocui-test-support)' && cargo test --doc -p helper -p ocui-core"` (58 passed; doctests ok incl. `Verified` `compile_fail`), clean tree | 0 | ca7e153 |
| `make x CMD="cargo deny check licenses bans sources"` (new crate `exacl` 0.13.0, MIT) | 0 | ca7e153 + uncommitted (same tree) |
| red: `has_acl` forced `false` → `acl_and_sibling_shapes_refused_without_running` | 101 (fails, `left: Ok(())`) | pre-commit, reverted |
| red: `env_clear()` replaced → `version_child_gets_a_cleared_environment` | 101 (fails) | pre-commit, reverted |
| red: `chmod -N` lines removed → `install_leaves_no_acl_on_any_path_it_writes` | 101 (fails on the Helper binary) | pre-commit, reverted |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`; dev moved only docs paths) | ca7e153 |
| `node scripts/claims-scan.mjs` | 0 | ca7e153 |

| files edited |
| ------------ |
| `Cargo.toml`, `Cargo.lock`, `crates/helper/Cargo.toml` (`exacl`) |
| `crates/core/src/openconnect/pin.rs`, `crates/helper/src/platform/openconnect.rs`, `crates/helper/src/platform/openconnect_tests.rs` |
| `packaging/helper-install.sh`, `crates/helper/tests/install_script.rs` |
| `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/03-backlog/tasks/p01-mvp/005-log-plan.md` |

## Not run

| what | why |
| ---- | --- |
| preflight, test-related | run level quick |
| `make security` (advisories) | needs the offline advisory DB; licences, bans, sources run (`cargo deny`, above) |
| T26–T28 | unchanged N/A rows (round 1) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| ------- | ----- | ---------------- | -------------- |
| F1 (verify) | writable by a non-root user, encoded outside the mode bits (macOS DAC = owner + mode + ACL) | file ACL (allow write / append / group / deny / read), parent ACL (allow, deny), inherited ACL, mode 0775/0757/parent 0775, symlinked parent (both files) | fixed (`Acl`, `ParentAcl`); T9 rows, T29 (15 rows), T30 |
| F1 (install) | a written path inherits an ACL from its parent | `grep -n "run cp\|run mkdir\|plutil -create"` in `helper-install.sh`: both copies, the Helper, the plist, ensure_dir-created dirs, log dir | fixed (`chmod -N`); T31 (4 rows), T24 |
| F1 (other lstat guards) | same class, other guard | `grep -rn "symlink_metadata" crates/*/src` → `server/socket_dir.rs` (002 socket dir) | not changed: Known limit 9 (needs root on `/var/run`) |
| N4 | spawn environment not asserted | `grep -rn "Command::new" crates/*/src` → only `run_version` | T32 |

## Notes

| item | detail |
| ---- | ------ |
| pick (approach: change) | closed list plus stated limits for `verify()` (every ACL entry refused; read error refused); by construction for install (`chmod -N` on every written path). Default branch: `has_acl` `!matches!(…, Ok(e) if e.is_empty())`, tested with deny-only / allow-read entries and a read error (T29, T30) |
| new dependency | `exacl` 0.13.0 (MIT; adds `scopeguard` to the lock; `bitflags`, `log`, `uuid` already present). Reason: read the extended ACL without `unsafe` (workspace forbids it). For the PR description |
| claims: `pin.rs:4-13` (pass list, DAC paragraph, stated limit) | cleared by T9 + T29 (every dimension both sides); limit = KL 5 |
| claims: `openconnect.rs:4-8`, `has_acl` docstring | cleared by T29, T30 |
| claims: `packaging/helper-install.sh:16-21` (ACL paragraph) | cleared by T31 (each written path, existing parents kept, created dirs stripped) and T24 (dry-run lines); `mkdir -p` intermediates stated as not covered |
| claims: `packaging/helper-install.sh:406` ("Every refusal exits 2 before any change") | cleared by T20 `install_refuses_missing_or_wrong_openconnect` (snapshot, launchctl log, chown log, stage dir per row, with and without `--dry-run`) |
| claims: `README.md:77-80` (install strips ACLs; Helper refuses an ACL'd copy or parent) | cleared by T31, T29 |
| claims: `app.md:111` (`verify()` pass list) | cleared by T9, T29 |
| task doc edits for the orchestrator | §2 line 40-41, AC6 line 99-100, §8b Guard 2, §8 KL 9-10: exact text in plan _Fix Round 2_ → _Doc fixes_ |
| hostile top 3 | (1) ACL on a dir above the parent → stated limit (KL 5, `pin.rs` docs); (2) plist rewritten by `plutil` after the strip → `chmod -N` runs after the last `plutil`, T31 checks the plist; (3) an ACL that grants nothing slipping through as "harmless" → refused, T29 rows 4, 5, 7, 9 |
| F2 | wording applied by the orchestrator in 8038fd6; not touched |
