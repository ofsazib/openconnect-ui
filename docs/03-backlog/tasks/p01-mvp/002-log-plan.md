# 002 — development plan

run: quick · round 1 · mode: build · plan review: yes · branch `task/002-install-the-helper-as-a-root-launchdaemon-in-development`

No new crate or tool. `serde_json` (already a workspace dependency, already in `Cargo.lock`) is
added to `crates/helper` `[dev-dependencies]` to read the plist as JSON in tests. `plutil -insert
… -append` needs macOS 12+; the bundle's minimum is 13.0.

## Architecture & Design

### Pieces and where they live

| Piece | File | Runs as / thread | Role |
| --- | --- | --- | --- |
| `make helper-install` | `Makefile` | the developer (build), then `sudo` (script) | `cargo build --release --locked -p helper` **as the user** (a root build would leave root-owned files in `target/`), then `sudo bash packaging/helper-install.sh install --bundle-id "$$(bash packaging/bundle-id.sh)" --helper-bin "$(CURDIR)/target/release/helper"`. No `bundle` prerequisite. |
| `make helper-uninstall` | `Makefile` | `sudo` | `sudo bash packaging/helper-install.sh uninstall --bundle-id "$$(bash packaging/bundle-id.sh)"` |
| `packaging/bundle-id.sh` | new | the developer | Prints `[workspace.metadata.app] bundle-id` from `cargo metadata --no-deps --locked` (same read as `bundle.sh`); exit 1 when absent. Runs before `sudo` because root's `PATH` under `sudo` has no `cargo`. |
| `packaging/helper-install.sh` | new | root (or a test user with `--prefix`) | The installer. Never builds, never calls `cargo`. |
| socket directory guard | new `crates/helper/src/server/socket_dir.rs` | Helper main thread, before the tokio runtime (same place as today's bind) | Creates / checks / fixes `/var/run/<bundle id>/`. |
| socket owner | `crates/helper/src/server/listener.rs` (`bind`) | same | `lchown` after bind and `chmod 0600`, before `Bound` is returned (so before accept). |
| OS calls | `crates/helper/src/platform/{mod,macos}.rs` | — | `euid()` (`nix::unistd::geteuid`), `open_dir_nofollow(path) -> io::Result<File>` (`O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK` via `OpenOptionsExt::custom_flags`), `lchown(path, uid)` (`std::os::unix::fs::lchown`). |

`core` is unchanged (`SocketPath::production()` already gives `/var/run/<bundle id>/helper.sock`).
No new IPC message, no new Helper flag (`--socket`, `--allowed-uid`, `--read-timeout-ms` unchanged).

### Helper start (changed `helper::start`)

```text
start(cli, console_uid) = start_with(cli, console_uid, platform::euid(), SocketPath::production())
start_with(cli, console_uid, euid, managed_socket):
  1. allowed_uid = resolve_allowed_uid(...)            (unchanged)
  2. version                                          (unchanged)
  3. placement:
       cli.socket = Some(p) → Given(p)                 (no directory step: 000.01 behaviour)
       cli.socket = None    → Managed(managed_socket)  (directory = its parent)
  4. Managed only: guard = socket_dir::ensure(dir, owner = euid)?      (refusal → Err, nothing bound)
  5. bound = listener::bind(&socket, allowed_uid, euid, version, read_timeout)?
  6. Managed only: guard.verify_unchanged(dir) — lstat(dir) (dev, ino) == the opened fd's;
     on mismatch remove the socket (remove_if_ours) and Err.
```

`start_with` is private (`pub(crate)`); lib unit tests call it with a temp `managed_socket` and a
chosen `euid` stand-in — the "temp root standing in for `/var/run`" of §13. Production passes
the real euid (0 under launchd).

### `socket_dir::ensure(dir, owner) -> Result<DirGuard, SocketDirError>` (closed list)

Open `dir` with `open_dir_nofollow`; then, by outcome:

| Outcome of open / fstat | Result |
| --- | --- |
| `NotFound` (first try) | `DirBuilder::new().mode(0o755).create(dir)` (not `create_dir_all`: the parent `/var/run` must exist), then open again; a second `NotFound` or a create error → `SocketDirError::Io(kind)` |
| `raw_os_error == ELOOP` (final component is a symlink, incl. a symlink to `/tmp`) | `SocketDirError::Symlink` |
| `raw_os_error == ENOTDIR` (regular file, fifo, socket, device) | `SocketDirError::NotADirectory` |
| any other open error | `SocketDirError::Io(kind)` |
| opened, `fstat` not a directory (defensive) | `SocketDirError::NotADirectory` |
| opened, directory | the pure decision `dir_fix(euid, st_uid, st_gid, mode)` below, then its actions on the fd |

Pure function `dir_fix(euid, st_uid, st_gid, mode) -> Result<DirFix, SocketDirError>` with
`DirFix { set_mode: bool, set_group_wheel: bool }` (closed list; `owner` = `euid`). A directory
the Helper just created goes through the same function (on macOS `mkdir` under `/var/run`,
`root:daemon 0775`, inherits gid `daemon` = 1, so a fresh directory gets `set_group_wheel`):

| `st_uid` | euid | `st_gid` | `mode & 0o7777` | result |
| --- | --- | --- | --- | --- |
| `!= euid` | any | any | any (incl. 0777) | `Err(WrongOwner { uid })` — nothing changed |
| `== euid` | 0 | 0 | 0o755 | `Ok { set_mode: false, set_group_wheel: false }` |
| `== euid` | 0 | 0 | `!= 0o755` | `Ok { set_mode: true, set_group_wheel: false }` |
| `== euid` | 0 | `!= 0` (e.g. daemon 1, staff 20) | 0o755 | `Ok { set_mode: false, set_group_wheel: true }` |
| `== euid` | 0 | `!= 0` | `!= 0o755` | `Ok { set_mode: true, set_group_wheel: true }` |
| `== euid` | `!= 0` | any (left alone: a non-root Helper can't chgrp to wheel) | 0o755 / `!= 0o755` | `Ok { set_mode: false / true, set_group_wheel: false }` |

Actions on the opened fd, in order: `set_group_wheel` → `std::os::unix::fs::fchown(&file,
Some(0), Some(0))`; `set_mode` → `File::set_permissions(0o755)` (fchmod);
`tracing::info!(event = "socket_dir_fixed", group = .., mode = ..)`. A failure of either →
`SocketDirError::Io(kind)` (exit 1, nothing bound).

`DirGuard { file: File, id: (dev, ino) }`; `verify_unchanged(dir)` re-`lstat`s the path.
Messages (`Display`, carried to stderr by `main`'s `helper: {e:#}`, exit 1):
`socket directory <dir> is a symlink` / `… is not a directory` / `… is owned by uid <n>, not <owner>`
/ `… cannot be opened: <kind>` / `… cannot be fixed: <kind>` / `… changed while the socket was bound`. Paths and uids only — no
personal data.

### Socket owner after bind (`listener::bind` gains `euid`)

Pure function `socket_owner(euid, allowed_uid) -> Option<u32>` (closed list):

| euid | allowed_uid | result |
| --- | --- | --- |
| 0 | `1..=u32::MAX-1` (incl. a uid with no user, e.g. 4294967294) | `Some(allowed_uid)` |
| ≠ 0 | `== euid` | `Some(allowed_uid)` (a no-op chown, still called) |
| ≠ 0 | `!= euid` | `None` — a non-root Helper can't give a file away; socket stays its own, mode 0600 (tests of other-uid peers) |

`u32::MAX` (4294967295) is `(uid_t)-1`, which `chown`/`lchown` read as "leave the owner
unchanged". 000.01's `--allowed-uid` parser (clap `u32`) accepts it (its `bad_flags` table
refuses only `-1`, `abc`, `4294967296`), so it is refused one step later: `resolve_allowed_uid`
returns `Err("the allowed uid 4294967295 is (uid_t)-1, which chown ignores")` for it, from the
flag or the console lookup, before any socket work → `main` exit 1, nothing bound. So
`socket_owner` never sees it. Allowed uid 0 is not refused by the Helper (unchanged; the
installer refuses it).

Order inside `bind`: `prepare_socket` (unchanged stale rule) → umask 0177 + bind → `chmod 0600`
→ `lchown` when `Some` → stat for `file_id`. Any failure after the bind removes the socket file
(`remove_if_ours`) before returning `Err`, so a refusal leaves nothing bound (today a failed
`chmod` leaves the file; fixed here).

### `packaging/helper-install.sh`

```text
helper-install.sh install   --bundle-id <id> --helper-bin <abs file> [--prefix <abs dir>] [--dry-run]
helper-install.sh uninstall --bundle-id <id> [--prefix <abs dir>] [--dry-run]
```

`set -euo pipefail`; `umask 022`; every refusal below exits **2 before any write or `launchctl`
call** (parse and validate everything first):

| Input | Accepted (closed allow-list) | Else |
| --- | --- | --- |
| subcommand | `install`, `uninstall` (first argument) | exit 2, usage |
| options | install: `--bundle-id`, `--helper-bin`, `--prefix`, `--dry-run`; uninstall: `--bundle-id`, `--prefix`, `--dry-run`; each at most once; value options need a value | exit 2 (`unknown option`, `missing value`, `repeated`) |
| `--bundle-id` | required; ≤ 200 bytes; ≥ 2 dot-separated components, each `[a-z0-9][a-z0-9-]*` (so no empty, `/`, `..`, space) | exit 2 |
| `--prefix` | absent (= the real `/`), or: absolute, not `/`, no trailing `/`, every component non-empty, not `.`/`..`, chars `[A-Za-z0-9._-]`, ≤ 900 bytes, an existing directory that is not a symlink | exit 2 |
| `--helper-bin` | install only, required; absolute; same charset; an existing regular file (not a symlink) with the execute bit | exit 2 |
| effective uid (`id -u`) | `0`: allowed uid = `SUDO_UID`, which must match `^[1-9][0-9]{0,9}$` and be ≤ 4294967294 (so unset, empty, `0`, `-1`, `abc`, `1 x`, `01`, 4294967295 = `(uid_t)-1`, 4294967296 refused) — install only; not 0: allowed uid = own `id -u`, `SUDO_UID` ignored | exit 2 |
| non-root without `--prefix` and without `--dry-run` | — | exit 2 (`run it with sudo: make helper-install`) |

Paths — one function `paths()` of `$PREFIX` and `$BUNDLE_ID`, literals only:
`BIN=$PREFIX/Library/PrivilegedHelperTools/$ID.helper`,
`PLIST=$PREFIX/Library/LaunchDaemons/$ID.helper.plist`,
`LOG_DIR=$PREFIX/Library/Logs/$ID`, `LOG=$LOG_DIR/helper.log`,
`SOCK_DIR=$PREFIX/var/run/$ID`, `LABEL=$ID.helper`.

Mutating commands go through `run()`: `--dry-run` prints `+ <cmd>` (`printf %q` per arg) and
executes nothing; read-only `launchctl print` still runs. `chown root:wheel` runs only when the
effective uid is 0 (tests: stub `id` → 0 plus stub `chown`).

**install** (after validation):
1. `ensure_dir` for `…/Library/PrivilegedHelperTools`, `…/Library/LaunchDaemons`, `…/Library/Logs`, then `LOG_DIR`: an existing real directory is left as is; a symlink or non-directory → exit 1 naming it (nothing else changed); absent → `mkdir -p`, `chmod 0755`, `chown root:wheel` (root). Existing system dirs are never chmod'ed/chown'ed; `LOG_DIR` is set to 0755 root:wheel every time.
2. `unload`: when `launchctl print system/$LABEL` exits 0 → `launchctl bootout system/$LABEL`, then poll `print` (20 × 0.25 s) until it fails; still loaded → exit 1. Not loaded → no bootout.
3. binary: `rm -f "$BIN.new"`; `cp "$HELPER_BIN" "$BIN.new"`; `chmod 0755`; `chown root:wheel`; `replace "$BIN.new" "$BIN"`.
4. plist: `rm -f "$PLIST.new"`; `plutil -create xml1`; `-insert Label -string $LABEL`; `-insert ProgramArguments -array`; `-insert ProgramArguments -string "$BIN" -append`, `… -string --allowed-uid -append`, `… -string "$UID" -append`; `RunAtLoad -bool true`; `KeepAlive -bool true`; `StandardOutPath`/`StandardErrorPath -string "$LOG"`; `plutil -lint` (fail → `rm -f "$PLIST.new"`, exit 1); `chmod 0644`; `chown root:wheel`; `replace "$PLIST.new" "$PLIST"`.
5. `launchctl bootstrap system "$PLIST"`; failure → exit 1 (`bootstrap failed`; files stay, a rerun converges).

`replace src dest`: dest a symlink → `rm -f dest` (unlinks, never follows; BSD `mv` onto a
symlink-to-dir would move *into* the dir); dest a real directory → `rm -f src`, exit 1; then
`mv -f src dest`.

**uninstall**: `unload` (same as install step 2); then the closed delete list, each by type:
- `BIN`, `PLIST`: absent → nothing; regular file or symlink → `rm -f` (a symlink is unlinked, its target untouched); a directory or other type → left, message, failure recorded.
- `SOCK_DIR`: absent → nothing; symlink → `rm -f` (link only); directory → `rm -f "$SOCK_DIR/helper.sock"` then `rmdir` (fails on any other content → left, message, failure recorded); other type → left, failure recorded.
- Never touched: `LOG_DIR`/`LOG`, the three parent directories, anything else. No `rm -r` anywhere in the script.
Exit 0 when every listed path is gone or was absent; 1 when one was left.

## Guards

| # | Guard | Mechanism | Invariant | Threat line | Closed allow-list (passes) | Default branch |
| --- | --- | --- | --- | --- | --- | --- |
| G1 | Socket reachability (changed: owner) | By construction: socket mode 0600 (unchanged) + `lchown` to the allowed uid when root; peer check `PeerPolicy` unchanged (PeerRejected before read) | Only the allowed uid can open the socket and pass the peer check | Protects against other local uids (incl. root ≠ allowed) talking to the Helper; not against code running as the allowed uid (P3 code signature) | peer uid == `--allowed-uid` | every other uid → PeerRejected (existing `hostile.rs` tests); `socket_owner` non-listed combination → `None` (no give-away) |
| G2 | Socket directory (new) | fd-based: `open(O_NOFOLLOW|O_DIRECTORY)` + `fstat` + pure `dir_fix` + `fchown(0,0)` (euid 0) / `fchmod` on the fd; post-bind `lstat` identity check | The managed socket's parent is a real directory owned by the Helper's euid with mode 0755 (and group wheel when the euid is 0), and the same inode before and after bind | Protects against a pre-planted path at `/var/run/<id>` (symlink, file, foreign-owned dir) redirecting or exposing the socket; not against a root process, and not for an explicit `--socket` (starter's choice; Known limit 4) | absent (then created, then `dir_fix`) · a directory owned by `owner` (mode set to 0755; group set to wheel when euid 0) | every other open outcome → `Err` (exit 1), incl. errno not in the table (`Io(kind)`) |
| G3 | Uninstall delete list (new, data_loss) | By construction: three literal paths from `paths()`, inputs validated (G4) before `paths()`; per-type handling; no `rm -r`; symlinks unlinked | Uninstall removes at most `BIN`, `PLIST`, `SOCK_DIR` (+ the one `helper.sock` inside it) | Protects against deleting other files through empty/odd variables, symlinks, or a bad prefix; not against a root user editing the script | the three paths when they are a file/symlink (BIN, PLIST) or symlink/dir holding only `helper.sock` (SOCK_DIR) | any other type or content → left in place, exit 1 |
| G4 | Installer inputs (new) | Parsed check of each argument against the closed rules in the table above, all before the first write | No write or `launchctl` call happens with an unvalidated input | Protects against a wrong allowed uid (root, garbage), a path outside the intended tree, an unknown option silently ignored; not against a sudoer passing another valid bundle id on purpose | the table above | everything else → exit 2, tree unchanged, `launchctl` not called |

## Test Table

New test files: `crates/helper/tests/install_script.rs` (script + Makefile, stubs `launchctl`,
`chown`, `id` in a temp `bin/` first on `PATH`; `env_clear()` so outer `SUDO_UID` never leaks);
unit tests in `crates/helper/src/server/socket_dir.rs`, `crates/helper/src/server/listener.rs`,
`crates/helper/src/lib.rs`. Stub `launchctl` appends its argv to `$STUB_LOG`, keeps "loaded" as
a file `$STUB_STATE` (bootstrap creates, bootout removes, print exits 0/113 on it), and fails
`bootstrap` with exit 5 when `STUB_FAIL_BOOTSTRAP=1`. `snapshot(prefix)` = sorted list of
(relative path, type, mode & 0o7777, file bytes, link target).

| source | test | red / green assertion | status |
| --- | --- | --- | --- |
| AC1 (launchctl print as root, ping Pong without `--socket`) | QA §11 step 1 (Known limit 1); automated parts: `install_writes_the_tree` (plist), `start_managed_creates_dir_and_serves` | QA: `launchctl print` shows `state = running`, uid 0; `agent --ping-helper` exit 0. Auto: in-process `start_with` on a temp managed socket, then a raw Hello/Ping from a client gets Pong | planned |
| AC2 paths/owners/modes, lint, ProgramArguments | `install_as_root_writes_tree_with_modes_and_owners` (stub `id`→0, `SUDO_UID=501`) | tree = exactly {`Library/PrivilegedHelperTools/<id>.helper` 0755 bytes == helper bin, `Library/LaunchDaemons/<id>.helper.plist` 0644, `Library/Logs/<id>` dir 0755} + parents; `chown` log == `root:wheel <path>` for each created parent, the log dir, `BIN.new`, `PLIST.new` (exact list); `plutil -lint` exit 0; plist JSON == the exact 6-key dict with `ProgramArguments == [<prefix BIN>, "--allowed-uid", "501"]`. Red: any extra key/arg, mode 0644 on BIN, missing chown | planned |
| AC2 non-root `--prefix` run | `install_as_user_uses_own_uid_and_no_chown` | uid arg == `id -u` of test; `chown` stub log empty; modes as above; `SUDO_UID=7` ignored | planned |
| AC3 socket owner, 0600, dir root:wheel 0755 | `bind_chowns_socket_to_allowed_uid` (listener unit) + `start_managed_creates_dir_and_serves` (lib unit) + `dir_fix_table` (socket_dir unit) | socket `uid == allowed (== test uid)`, mode 0600; dir mode 0755, `uid == owner`, gid unchanged for a non-root euid. `dir_fix_table` asserts every row of the `dir_fix` table (both sides: gid 0 / 1 / 20, mode 0o755 / 0o700 / 0o775 / 0o777 / 0o1755, euid 0 / non-0, st_uid == / != euid). Root case (fchown to 0:0 really applied): QA §11 `ls -ld /var/run/dev.ofsazib.openconnect-ui` → `drwxr-xr-x root wheel`, and `ls -l` on the socket → owner = your user, `srw-------` | planned |
| AC3 other UID → PeerRejected before read | existing `hostile.rs::other_uid_gets_peer_rejected_before_any_read`, `other_uid_with_valid_hello_still_rejected` | unchanged; still pass with the new `bind` (euid ≠ allowed → no chown) | planned |
| AC4 / §8b G2 / §13 dir shapes → exit 1, nothing bound | `start_refuses_each_socket_dir_shape` (lib unit, table) | for each of: symlink → temp dir, symlink → `/tmp`, regular file, fifo, dir owned by "another" uid (owner param = test uid + 1), dir mode 0777 owned by "another" uid: `start_with` → `Err` with the exact message; no `helper.sock` created anywhere under the temp root; the shape unchanged (link target, file bytes, mode 0777 kept). Green control row: absent dir → `Ok` | planned |
| AC4 exit code 1 at the binary | existing `lifecycle.rs` refusals prove `start` Err → exit 1 in `main`; plus `socket_dir_error_messages_are_exact` (unit) | `main` path unchanged: any `start` Err → `ExitCode::from(1)` | planned |
| AC5 Agent quit/kill → Helper running; Helper killed → restarted, Ping | QA §11 steps 3; automated: plist `KeepAlive == true`, `RunAtLoad == true` (in AC2 test) | QA: `sudo kill <pid>` → new pid in `launchctl print`, ping exit 0 | planned |
| AC6 / §13 idempotent | `install_twice_is_idempotent` | snapshot after run 2 == after run 1; launchctl log run 2 == [`print system/<label>`, `bootout system/<label>`, `print system/<label>`, `bootstrap system <plist>`] (bootout before bootstrap) | planned |
| AC7 / §13 uninstall exact | `uninstall_removes_exactly_three_paths` | after install + planted siblings (`Library/LaunchDaemons/com.other.plist`, `Library/PrivilegedHelperTools/com.other.helper`, `var/run/<id>/helper.sock` socket, `Library/Logs/<id>/helper.log`): snapshot after == before minus {BIN, PLIST, SOCK_DIR, its `helper.sock`}; launchctl log == [`print`, `bootout`, `print`]; exit 0 | planned |
| AC7 / §13 nothing installed → exit 0 | `uninstall_with_nothing_installed_exits_0` | exit 0; launchctl log == [`print system/<label>`]; snapshot unchanged (planted siblings stay) | planned |
| AC7 non-empty socket dir | `uninstall_leaves_a_socket_dir_with_other_content` | `var/run/<id>/other` planted → exit 1, dir and `other` remain, BIN/PLIST gone | planned |
| AC8 / §8b G4 / §13 refusals exit 2 | `refused_inputs_exit_2_and_change_nothing` (table) | each row: exit 2, stderr names the reason, snapshot unchanged, launchctl log empty. Rows: unknown option `--force`; no subcommand; `reinstall`; `--helper-bin` on uninstall; repeated `--prefix`; `--prefix` missing value; `--prefix` relative `x`; `--prefix ../x`; `--prefix <tmp>/a/../b`; `--prefix /`; `--prefix <tmp>/` (trailing); `--prefix` a symlink to a dir; `--prefix` absent dir; `--prefix` with a space; `--bundle-id ''`; `--bundle-id /`; `--bundle-id a/b`; `--bundle-id ..`; `--bundle-id dev`; `--bundle-id Dev.X`; missing `--bundle-id`; `--helper-bin` relative / missing file / a dir / a symlink / non-executable; root (`id`→0) with `SUDO_UID` unset, `''`, `0`, `-1`, `abc`, `1 2`, `01`, `4294967295` (`(uid_t)-1`, its own row), `4294967296`; non-root without `--prefix`/`--dry-run` | planned |
| AC8 boundary green | `uid_bounds_accepted` | root with `SUDO_UID=1` and `4294967294` → exit 0, ProgramArguments carry that uid; `4294967295` is in the AC8 refusal table (red side of the boundary) | planned |
| AC9 / §13 prefix + stub launchctl | covered by AC2, AC6, AC7 rows | `launchctl` argv lists exact per row | planned |
| §8 reinstall after rebuild | `install_twice_is_idempotent` + `reinstall_replaces_a_changed_binary` | second `--helper-bin` with other bytes → BIN bytes == new; bootout precedes bootstrap | planned |
| §8 plist exists, job not loaded → converges | `install_converges_when_plist_exists_but_job_not_loaded` | state file absent, plist present → log == [`print`, `bootstrap …`] (no bootout); final snapshot == fresh-install snapshot | planned |
| §8 job loaded, plist missing → converges | `install_converges_when_job_loaded_but_plist_missing` | state file present, no files → log == [`print`, `bootout`, `print`, `bootstrap`]; snapshot == fresh | planned |
| §8 bootstrap fails | `bootstrap_failure_exits_1_and_rerun_converges` | `STUB_FAIL_BOOTSTRAP=1` → exit 1, stderr `bootstrap failed`; rerun without it → exit 0, snapshot == fresh | planned |
| §8 bootout never finishes | `install_exits_1_when_job_stays_loaded` | stub with `STUB_STICKY=1` (bootout leaves state) → exit 1 `still loaded`, BIN/PLIST not written | planned |
| §8 wrong-mode dir root-owned → fixed; foreign-owned → refused | `start_fixes_mode_of_own_dir` (unit: dir 0700, 0777 and 0o1755 owned by owner → 0755, Ok) + `dir_fix_table` (gid ≠ 0 under euid 0 → `set_group_wheel`) + G2 table row | red: mode stays 0700 | planned |
| F2 Helper refuses `(uid_t)-1` | `allowed_uid_u32_max_is_refused` (lib unit) + `allowed_uid_u32_max_exits_1_and_binds_nothing` (`lifecycle.rs`) | `resolve_allowed_uid(Some(u32::MAX), …)` → Err with the exact message, also via the console lookup returning `u32::MAX`; `u32::MAX - 1` → Ok. Binary: `--allowed-uid 4294967295` → exit 1, stderr has the message, temp dir empty | planned |
| §8 allowed UID of a non-existent user | `socket_owner_table` (unit: (0, 4294967294) → Some(4294967294)) + `uid_bounds_accepted` | Helper side: chown target is that uid; nobody can connect: QA | planned |
| §8 uninstall while Agent connected → Unreachable | existing `ping_helper_cli.rs::ping_without_helper_exits_1_naming_the_socket` (absent socket) + QA §11 | unchanged | planned |
| §8b G1 root peer ≠ allowed | existing `hostile.rs` other-uid tests (uid ≠ allowed includes 0) + AC8 `SUDO_UID=0` row | — | planned |
| §8b G3 attacks | `uninstall_unlinks_a_symlink_at_bin_and_keeps_its_target` (BIN → symlink to `<tmp>/outside/true-copy`: link gone, target bytes intact); `uninstall_refuses_a_directory_at_bin` (BIN is a dir with a file → left, exit 1); `uninstall_unlinks_symlinked_socket_dir` (SOCK_DIR → symlink to `<tmp>/outside` holding a file: link gone, file intact); empty `BUNDLE_ID`, `--prefix /`, `--prefix ../x` in the AC8 table | as stated | planned |
| §8b G3 symlink-to-dir at PLIST (N3) | `uninstall_unlinks_a_symlink_to_dir_at_plist` | PLIST → symlink to `<tmp>/outside` (a dir holding a file): link gone, dir and file intact, exit 0 | planned |
| §8b G3 install side | `install_replaces_a_symlink_at_bin_without_following` (BIN → symlink to an outside dir: after install BIN is a regular file, outside dir unchanged); `install_refuses_a_directory_at_plist` (exit 1, `.new` removed, dir intact) | as stated | planned |
| §8b G2 non-managed placement untouched | `given_socket_leaves_parent_dir_alone` (lib unit) | `--socket <tmp 0700>/h.sock` → parent mode still 0700, no create | planned |
| G2 swap during bind | `verify_unchanged_refuses_a_swapped_dir` (unit) | ensure → rename dir away, mkdir same path → `verify_unchanged` Err "changed while the socket was bound" | planned |
| G2 unknown open error → refused | `ensure_refuses_unlisted_open_error` (unit) | dir inside a parent with mode 0000 (`EACCES` → `Io(PermissionDenied)`) and a dir whose parent is missing (`<tmp>/absent/x` → create fails → `Io(NotFound)`) → `Err` with the kind in the message (never `Ok`); parent mode restored after | planned |
| bind failure after bind cleans up (F3) | `bind_removes_socket_when_chown_fails` (listener unit) | `bind(<tmp>/h.sock, allowed_uid = own uid + 1, euid = 0 (stand-in), …)` → `socket_owner` = `Some(own+1)`, `lchown` fails EPERM → `Err`; `symlink_metadata(<tmp>/h.sock)` is `NotFound`; the error text is exactly `cannot give the socket <path> to the allowed uid: PermissionDenied` (path and kind only). Red: the file is left. The `chmod` and stat-for-`file_id` failures share the same cleanup branch (one `cleanup_on_err` closure wrapping all three post-bind steps), so this test drives it | planned |
| §9b chown after bind, before accept; stale-socket table | existing `lifecycle.rs` (all) + `round_trip.rs` pass unchanged | — | planned |
| §9b install without `make bundle` | `make_helper_install_builds_only_the_helper` | `make -n helper-install` (MAKEFLAGS/MFLAGS/MAKELEVEL removed) prints `cargo build --release --locked -p helper` and `sudo bash packaging/helper-install.sh install`; does not contain `bundle.sh` or `codesign` | planned |
| §9b `make security` scans the script | `make security` (reviewer / full gate) | gitleaks + semgrep over the repo include `packaging/` | N/A — quick run: not run by the implementer (Not run) |
| bundle-id source | `bundle_id_script_prints_the_compiled_bundle_id` | `bash packaging/bundle-id.sh` stdout == `ocui_core::BUNDLE_ID` + `\n` | planned |
| §13 dry-run | `dry_run_changes_nothing_and_prints_every_write` | install and uninstall `--dry-run` (after a real install for uninstall): snapshot unchanged; stdout lines start `+ ` and list `cp`, `plutil`, `chmod`, `mv`, `launchctl bootstrap …` (install) / `rm -f …` (uninstall); launchctl log == [`print …`] only | planned |
| §13 root end-to-end | QA §11 | N/A — Known limit 1 (human, sudo) | N/A — QA step |
| §13 UI thread | — | N/A — no UI | N/A — no UI |
| §13 secrets: plist only path + uid | AC2 test (exact dict) + existing `hostile.rs::helper_logs_carry_only_ids_and_codes` | plist dict has exactly 6 keys; no env/stdin keys | planned |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| `/var/run/<id>` is a symlink to `/tmp` | refused, `/tmp` untouched | G2 table |
| dir swapped between open and bind | refused after bind, socket removed | `verify_unchanged_refuses_a_swapped_dir` |
| `mv` onto a symlink-to-dir at BIN | link replaced, never moved into | `install_replaces_a_symlink_at_bin_without_following` |
| `--prefix /` / `..` / trailing slash / symlink prefix | exit 2 | AC8 table |
| `SUDO_UID="1 --socket /tmp/x"` | exit 2 | AC8 table (`1 2` row covers space) |
| uninstall with extra file in sock dir | left, exit 1 | `uninstall_leaves_a_socket_dir_with_other_content` |
| reinstall while loaded | bootout → poll → bootstrap | `install_twice_is_idempotent` |
| bootout never completes | exit 1 before writing files | `install_exits_1_when_job_stays_loaded` |
| bootstrap fails | exit 1, rerun converges | `bootstrap_failure_exits_1_and_rerun_converges` |
| non-root Helper with other allowed uid | no chown attempt, serves, other uid rejected | existing hostile tests + `socket_owner_table` |
| Helper with `--socket /tmp/x.sock` as a user | parent never created/chmod'ed | `given_socket_leaves_parent_dir_alone` |
| umask 077 inherited by the script | modes still exact (explicit chmod) | AC2 test runs the script under `umask 077` via `bash -c 'umask 077; exec bash script …'` |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `listener::prepare_socket` (stale rule, removes a dead socket) | writes the socket path | yes — runs after G2, unchanged | existing `lifecycle.rs` |
| `listener::remove_if_ours` on SIGINT/SIGTERM | removes the socket | yes — unchanged; dir left in place (recreated/accepted next start) | existing `signal_removes_socket_and_exits_0` |
| `packaging/bundle.sh` | copies the Helper binary (into the bundle, not `/Library`) | not affected; install doesn't depend on it | `make_helper_install_builds_only_the_helper` |
| `packaging/bundle.sh` bundle-id read | same `cargo metadata` read as `bundle-id.sh` | duplicated read, same field | Known limit 8 |
| Agent `--ping-helper` default path | connects to the managed socket | reader only | QA §11 |
| launchd itself (KeepAlive restart) | restarts the Helper, which re-runs G2 on its own dir | yes — own dir accepted | QA §11 |
| `grep -rn 'set_permissions\|chown\|/var/run\|LaunchDaemons\|PrivilegedHelperTools' crates packaging Makefile` | only `listener.rs`, `socket_path.rs`, `cli.rs` docs, the new files | — | — |

## Outbound order

N/A for network — no outbound calls. The analogue (external writes = files under `/Library`,
`launchctl`): all inputs are validated before the first write or `launchctl` call; a refusal →
zero writes and zero `launchctl` calls (`refused_inputs_exit_2_and_change_nothing` asserts an
empty stub log and an unchanged snapshot). `launchctl` errors: `print` non-zero → "not loaded";
`bootout` non-zero → exit 1; still loaded after 5 s → exit 1; `bootstrap` non-zero → exit 1
(each a test row above).

## Known limits

Numbered as in the task doc §8 (applied in 65989ca).

1. Install/uninstall need `sudo`, run by a human; agents test them only through `--prefix`/`--dry-run` and stub `launchctl`/`chown`/`id`. Root end-to-end checks (incl. the root:wheel group of the socket directory) are QA steps.
2. The allowed UID is fixed at install; another user needs a reinstall.
3. The Helper binary is unsigned and the peer check is UID-only until P3.
4. G2 covers the default (managed) socket path only — the one the plist uses. An explicit `--socket` keeps the 000.01 rule (stale-socket check on the file; its directory is neither created, checked nor chmod'ed), so the README's `/tmp` dev flow keeps working and a manual root run never chmods a shared dir.
5. `/var/run` is `root:daemon 0775`: a `daemon`-group process could rename `/var/run/<id>` after the post-bind check; not covered.
6. The bootout wait is bounded at 20 × 0.25 s; a job slower to exit makes install exit 1 (rerun).
7. Two installs running at once are not serialized.
8. The bundle id is read by `bundle.sh` and `bundle-id.sh` with the same `cargo metadata` query; `bundle.sh` is not refactored here.
9. `make helper-install` copies `target/release/helper`; a `CARGO_TARGET_DIR` override is not followed.
10. Uninstall leaves the log directory and file; the log is not rotated (task 003).
11. G2 does not inspect ACLs or file flags on the socket directory (setting them needs root).
12. A root run with `--prefix` calls the real `launchctl` against the real job label, so it boots out an installed Helper; a sudoer's choice.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `docs/01-technical-specs/07-coding-standards/app.md:98-99` | "They talk over a Unix domain socket in a root-owned directory, mode `0600`/`0660` with a dedicated group; on every connection …" | "They talk over a Unix domain socket owned by the allowed user with mode `0600`, in a root:wheel `0755` directory the helper creates and checks at start; on every connection …" |
| `README.md:32-33` | "(the production path `/var/run/dev.ofsazib.openconnect-ui/helper.sock` needs the install step a later task adds)" | "(the production path `/var/run/dev.ofsazib.openconnect-ui/helper.sock` is what `make helper-install` sets up; see _Install the Helper_)" + new section _Install the Helper (development)_: install, uninstall, `launchctl print system/dev.ofsazib.openconnect-ui.helper`, log path, what uninstall leaves |
| `crates/helper/src/cli.rs:20` | "Socket path (absolute, at most 103 bytes); default /var/run/<bundle id>/helper.sock." | "… default /var/run/<bundle id>/helper.sock, whose directory the Helper creates or checks (root-owned, 0755); a given path's directory is left as is." |
| `crates/helper/src/lib.rs` `start` docstring | "resolves the allowed UID first, then prepares and binds the socket" | "… then (default path only) the socket directory, then prepares, binds and chowns the socket" + errors list adds "a refused socket directory" |
| `crates/helper/src/server/listener.rs` module doc + `bind` doc | "a `0600` bind" / "Prepares `path`, then binds it with mode `0600`" | adds "then gives it to the allowed UID (`socket_owner`)" and "a failure after bind removes the socket" |
| `docs/00-requirements/03-requirements/requirements.md:109` | "Helper socket root-owned with restricted mode/group" | applied by the orchestrator in 65989ca (F4 text) |
| task doc §2, AC4, AC7, §8 Known limits 4–12, §8b Guard 2 | (F4 old text) | applied by the orchestrator in 65989ca (F4 text) |
| task doc §11 QA Notes, first bullet (not mine to edit) | "`ls -l /var/run/dev.ofsazib.openconnect-ui/`," | for the orchestrator: "`ls -ld /var/run/dev.ofsazib.openconnect-ui` (→ `drwxr-xr-x root wheel`), `ls -l /var/run/dev.ofsazib.openconnect-ui/` (→ `helper.sock` owned by you, `srw-------`)," |
| task doc §8b Guard 4 (not mine to edit) | "Refused: run as plain root (`SUDO_UID` unset), `SUDO_UID=0`, a non-numeric `SUDO_UID`, an unknown option." | for the orchestrator: "Refused: run as plain root (`SUDO_UID` unset), `SUDO_UID=0`, `SUDO_UID=4294967295` (`(uid_t)-1`, which chown ignores), a non-numeric `SUDO_UID`, an unknown option. The Helper also refuses `--allowed-uid 4294967295` (exit 1)." |
| `crates/helper/src/lib.rs` `resolve_allowed_uid` docstring | "# Errors\n/// When the flag is absent and the console user can't be read." | "# Errors\n/// When the flag is absent and the console user can't be read, or the uid is 4294967295 (`(uid_t)-1`, which chown ignores)." |

## Step-by-Step Instructions

1. `crates/helper/Cargo.toml`: `serde_json.workspace = true` under `[dev-dependencies]`.
2. `crates/helper/src/platform/{mod,macos}.rs`: add `euid() -> u32`, `open_dir_nofollow(&Path) -> io::Result<File>`, `lchown(&Path, u32) -> io::Result<()>`; re-export from `mod.rs`.
3. Tests first: `crates/helper/src/server/socket_dir.rs` `#[cfg(test)]` (`dir_fix_table`, `ensure_*`, `verify_unchanged_*`, messages); then implement `SocketDirError`, `DirFix`, `dir_fix`, `DirGuard`, `ensure`, `verify_unchanged`; `pub mod socket_dir;` in `server/mod.rs`.
4. Tests first: `listener.rs` `socket_owner_table`, `bind_chowns_socket_to_allowed_uid`, `bind_removes_socket_when_chown_fails`; then `socket_owner`, `bind(path, allowed_uid, euid, version, read_timeout)` with chown and cleanup-on-error.
5. Tests first: `lib.rs` `allowed_uid_u32_max_is_refused`, `start_refuses_each_socket_dir_shape`, `start_managed_creates_dir_and_serves`, `start_fixes_mode_of_own_dir`, `given_socket_leaves_parent_dir_alone`; then `start` → `start_with` with `Placement`.
6. Tests first: `crates/helper/tests/install_script.rs` (stubs, snapshot, every script row above); then `packaging/helper-install.sh` and `packaging/bundle-id.sh`.
7. `Makefile`: `helper-install`, `helper-uninstall` targets (`## …` help lines; add to `.PHONY`); test `make_helper_install_builds_only_the_helper`.
8. Docs: README section, `app.md` fix, docstrings (Doc fixes rows).
9. `make x CMD="cargo fmt --all --check && cargo clippy -p helper --all-targets --all-features --locked -- -D warnings && cargo nextest run -p helper -p agent --all-features --locked"`; then the stale check and the final writing `make test` on a clean tree.
10. Claims scan, class sweep, round log.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G4 each have threat line, allow-list, default branch and exact refusal (G1 PeerRejected; G2 exit 1 + message; G3 left + exit 1; G4 exit 2). Each §8b shape is a Test-table row (G2 table, G3 attack rows, G4 AC8 table) |
| 2 Kinds | pass | Closed lists: G2 open outcomes (7 rows + "any other open error"); `socket_owner` 3 rows; uninstall per-type (absent / file / symlink / dir / other); script inputs table; placement (Given / Managed). §8b kinds checked: symlink, symlink→/tmp, file, foreign-owned dir, foreign 0777 dir — all in the G2 table; fifo added. Plan fix: `dir_fix` closes uid × gid × mode (F1); the uid allow-list excludes the `(uid_t)-1` sentinel in the script and the Helper (F2) |
| 3 Locks | N/A | no locks; KL7 notes no install lock |
| 4 Tests | pass | every AC (1–9), §8 (5 edges + KLs), §8b (G1–G4), §9b (4 items), §13 (10 lines) has a row; human-run AC1/AC5/§13 root line mapped to QA §11 with automated parts |
| 5 Known limits | pass | 12 listed, numbered as task doc §8 (65989ca); the old KL8 (cleanup untestable) dropped: F3 gives it a test |
| 6 Siblings | pass | `grep -rn 'remove_file\|set_permissions\|listener::bind\|prepare_socket' crates` → `listener.rs`, `server/mod.rs`, `lib.rs` only; `grep -rn 'LaunchDaemons\|PrivilegedHelperTools\|/var/run' crates packaging Makefile README.md` → `socket_path.rs`, `cli.rs` (both crates), README:32; each in Siblings or Doc fixes |
| 7 Doc fixes | pass | searched `grep -rn -i '0660\|dedicated group\|restricted mode\|root-owned directory\|/var/run' docs README.md crates packaging` → app.md:98, requirements.md:109, README.md:32, socket_path.rs:33/36 (still true), agent cli.rs:25 (still true), helper cli.rs:20; rows added for each changed sentence |
| 8 Outbound order | pass | validation before any write / `launchctl`; each `launchctl` failure has an outcome and a row |
| 9 Stale text | pass | no open decision, round 1 only, Rust/bash idioms only; no contract (none in this project) |

## Plan fix

Plan review `002-log-rev-r1-plan.md` (FAIL: F1, F2, F3; F4 applied to the task doc and register by the orchestrator in 65989ca).

| finding | change | where |
| --- | --- | --- |
| F1 socket dir group | pure `dir_fix(euid, st_uid, st_gid, mode)` with a closed uid × gid × mode table; euid 0 and gid ≠ 0 (incl. a fresh dir inheriting `daemon`) → `fchown(fd, 0, 0)`; `dir_fix_table` test; QA `ls -ld` line (Doc fixes row for §11); AC3 unchanged | _socket_dir::ensure_, G2 row, AC3 / §8 rows, Doc fixes, Step 3 |
| F2 `(uid_t)-1` sentinel | script allow-list 1..=4294967294, `4294967295` its own AC8 refusal row, green boundary 4294967294; 000.01's clap `u32` accepts `u32::MAX`, so `resolve_allowed_uid` refuses it (exit 1, nothing bound) with a unit and a binary test | _Socket owner after bind_, installer input table, AC8 rows, new F2 row, Doc fixes |
| F3 cleanup after bind untested | `bind_removes_socket_when_chown_fails` (euid stand-in 0, allowed = own + 1 → EPERM); one cleanup branch wraps chmod, lchown and stat; old KL8 dropped, list renumbered to the task doc | Test table, Known limits, Step 4 |
| N3 (optional) | `uninstall_unlinks_a_symlink_to_dir_at_plist` row added | Test table |

