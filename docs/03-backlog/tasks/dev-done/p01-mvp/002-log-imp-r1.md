# 002 — implementer round 1

run: quick · mode: build · plan: `002-log-plan.md` (passed `002-log-rev-r1-plan2.md`) · code commit a10a25e

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo update -p helper --offline"` (lock entry for the helper's new `thiserror` dependency) | 0 | ec13fd6 + uncommitted |
| `make x CMD="cargo fmt --all && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"` | 0 | ec13fd6 + uncommitted |
| `make x CMD="cargo nextest run --workspace --all-features --locked --no-fail-fast"` (105 tests) | 0 | ec13fd6 + uncommitted (= a10a25e) |
| `make x CMD="cargo nextest run --workspace --all-features --locked -E 'binary(install_script)' --no-fail-fast"` with two script mutations (uid bound 4294967295, symlink check off) | 100 (2 tests red, as intended; script restored) | ec13fd6 + uncommitted |
| `make -n helper-install`, `make -n helper-uninstall` | 0 | ec13fd6 + uncommitted |
| `node scripts/claims-scan.mjs` | 0 | a10a25e |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` | 0 | a10a25e |

| file edited |
| --- |
| `Makefile` (targets `helper-install`, `helper-uninstall`) |
| `packaging/helper-install.sh` (new), `packaging/bundle-id.sh` (new) |
| `crates/helper/Cargo.toml` (`thiserror`; dev `serde_json`), `Cargo.lock` |
| `crates/helper/src/lib.rs`, `cli.rs`, `server/mod.rs`, `server/listener.rs`, `server/socket_dir.rs` (new), `platform/mod.rs`, `platform/macos.rs` |
| `crates/helper/tests/install_script.rs` (new), `crates/helper/tests/lifecycle.rs` |
| `README.md`, `docs/01-technical-specs/07-coding-standards/app.md` |
| `docs/03-backlog/tasks/p01-mvp/002-log-plan.md` (Test table status) |

## Not run

| what | why |
| --- | --- |
| `make test` (final writing run, evidence report) | run level quick: blocked by the run-level guard; the reviewer runs it |
| `make security` (§9b: scripts scanned by gitleaks/semgrep) | run level quick |
| Root end-to-end (AC1, AC3 root group, AC5, reboot, real uninstall) | Known limit 1: QA §11, human with sudo |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F2 `(uid_t)-1` | sentinel inside a numeric uid allow-list | `grep -rn 'allowed_uid\|SUDO_UID' crates packaging`: Helper flag, console lookup, `SUDO_UID` in the script; agent has none | all three refuse 4294967295: `allowed_uid_u32_max_is_refused` (flag + console), `allowed_uid_u32_max_exits_1_and_binds_nothing`, refusal table row; `socket_owner` also returns `None` for it (`socket_owner_table`) |
| F1 owner attributes of a created path | uid, gid, mode of each created path | socket dir (uid, gid, mode); socket (uid, mode; gid irrelevant at 0600); script: BIN, PLIST, LOG_DIR, created parents (chown root:wheel + chmod) | `dir_fix_table`, `ensure_*`, `bind_chowns_socket_to_allowed_uid`, `install_as_root_writes_tree_with_modes_and_owners` (exact chown list + modes under umask 077) |
| F3 cleanup after a post-bind failure | each step between bind and `Ok(Bound)` | stat for `file_id` (removes the file), chmod, lchown, set_nonblocking (one `finish` closure → `remove_if_ours`), `verify_unchanged` (→ `Bound::discard`) | `bind_removes_socket_when_chown_fails`; the other steps share the branch; `start_managed_creates_dir_and_serves` exercises `discard` |
| symlink-following writes in the script | every write target in the script | `BIN`/`PLIST` (replace: unlink symlink, refuse dir), `*.new` (clear_tmp: unlink, refuse dir), `LOG_DIR` and parents (symlink or non-dir → exit 1), `SOCK_DIR` (unlink), `helper.sock` (unlink) | `install_replaces_a_symlink_at_bin_without_following`, `install_refuses_a_directory_at_plist`, `uninstall_unlinks_*` (3), `uninstall_refuses_a_directory_at_bin`; `*.new` symlink and a symlinked parent dir have no own test (same code shape) |

## Notes

| item | detail |
| --- | --- |
| claim `requirements.md:109` | cleared by `bind_chowns_socket_to_allowed_uid`, `start_managed_creates_dir_and_serves`, existing `hostile.rs` other-uid tests; root case QA §11 |
| claim `app.md:99` (root:wheel 0755 dir the helper creates and checks) | `start_managed_creates_dir_and_serves`, `dir_fix_table`, `start_refuses_each_socket_dir_shape`; root group: QA `ls -ld` |
| claim `helper-install.sh:4` (never builds) | by construction: the script calls no `cargo`; `make_helper_install_builds_only_the_helper` |
| claim `helper-install.sh:21` (exit 2 before any change or launchctl call) | `refused_inputs_exit_2_and_change_nothing` (41 rows: snapshot unchanged, empty launchctl and chown logs) |
| claim `helper-install.sh:25` (chown only as root) | `install_as_user_uses_own_uid_and_no_chown`, `install_as_root_writes_tree_with_modes_and_owners` |
| claim `helper-install.sh:39-40` (path rules) | refusal table rows: relative, `../x`, `a/../b`, `/`, trailing `/`, `//`, space |
| claim `helper-install.sh:207` (symlink unlinked, dir refused) | `install_replaces_a_symlink_at_bin_without_following`, `install_refuses_a_directory_at_plist` |
| deviation | `dir_fix` returns `Option<DirFix>` (`None` = wrong owner → `SocketDirError::WrongOwner`) instead of `Result`; same table |
| deviation | `bind` stats the socket for `file_id` right after the bind, before chmod/lchown (so every later failure can use `remove_if_ours`) |
| deviation | `start_managed_creates_dir_and_serves` checks a client connects (listening socket), not Hello/Pong: `server::run` blocks on signals and can't run inside a unit test; Hello/Pong on the same bind path is covered by `lifecycle.rs`/`round_trip.rs` |
| added error variant | `SocketDirError::Create` ("cannot be created: <kind>") for a failed `mkdir`, next to `Open`/`Fix` |
| Test table status | AC1, AC5 and the §8 "uninstall while connected" rows are `pass` for their automated parts; their QA parts stay with QA §11 |
| flake | first run: `hostile::other_uid_with_valid_hello_still_rejected` failed once on `stderr().contains("peer_rejected")` (stderr read before the log line was drained; pre-existing test, unchanged code path); rerun with `--workspace` passed. `agent_e2e` failed in that run only because `-p helper` didn't build the agent binary |
| for the orchestrator | the AC8 refusal table and the §8b Guard 4 text match the script; `make helper-install` builds as the user, then `sudo` |
