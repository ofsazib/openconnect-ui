# 002 — review round 1 (plan)

verdict: FAIL
mode: plan
pass_sha: b809788330db9d882ff963a00d22850a005c1907

run: quick · round 1 · reviewed: `002-log-plan.md`, the task doc, spec_refs (interface spec §Architecture/§Non-functional, tech spec §2), app.md _Privileged helper and IPC_, general.md _Claims and guards_ / _Guards_, register rows NFR-ARCH-001 / NFR-SEC-002. No source code, tests, `make` or probes (plan mode). 4.0 / 4.1 / 4.2: N/A in plan mode.

## Checklist

| item                              | result                                                                                                                           |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | FAIL: F2 (G4/G1 allow-list includes the chown sentinel uid)                                                                      |
| 2 Kinds                           | FAIL: F1 (the socket directory's group is not in the closed list)                                                                |
| 3 Locks                           | N/A: the plan takes no lock (KL7 states that installs aren't serialized)                                                         |
| 4 AC → test rows                  | FAIL: F3 (the new cleanup-after-bind behaviour is marked N/A, but a non-root test is possible)                                   |
| 5 Known limits                    | pass, apart from F3 (KL8 is false) and note N1                                                                                   |
| 6 Siblings                        | pass                                                                                                                             |
| 7 Doc fixes exact                 | FAIL: F4 [wording] (the task doc row has no exact text)                                                                          |
| 8 Outbound order                  | pass: every input is validated before the first write or `launchctl` call, and each `launchctl` failure has an outcome and a row |
| 9 Stale text                      | pass                                                                                                                             |

Self-review items 2, 4 and 7 are marked pass but fail (F1, F3, F4).

## Rulings on the three flagged decisions

1. **G2 only on the default (managed) socket path:** accepted. The plist uses the default path. An explicit `--socket` is the developer's own choice and keeps the 000.01 rules. KL4 states this, and the doc text is in F4.
2. **Directory owner = the Helper's euid, not literal root:** accepted. It is the same as root under launchd, and it makes the table testable without root. The doc text is in F4.
3. **`--bundle-id` / `--helper-bin` script options:** accepted. `cargo` is not on root's `PATH` under `sudo`. The bundle id is validated strictly and the `.helper` suffix bounds the paths. G4's threat line already says it does not protect against a sudoer passing another valid id. The doc text is in F4 (§2 and AC7).

## Findings (most severe first)

### F1. The socket directory gets group `daemon`, not `wheel`; group is missing from G2's closed list

- Plan `socket_dir::ensure` table (plan lines 50–59) and test rows AC3 / `start_managed_creates_dir_and_serves`. These check only `uid` and `mode`.
- On this Mac, `ls -ld /var/run` gives `drwxrwxr-x root daemon`. macOS `mkdir` uses BSD semantics: a new directory takes the parent's gid. So `DirBuilder::new().mode(0o755).create("/var/run/<id>")` run as root yields **root:daemon** 0755. The task doc §2, §4c and AC3, and the plan's own app.md doc fix, all say **root:wheel 0755**, so QA §11 `ls -l` will fail AC3. An existing own directory with a gid other than 0 is also accepted silently.
- Fixed: add gid to the closed list. When euid == 0, a created directory or an existing own directory with gid ≠ 0 gets `std::os::unix::fs::fchown(&file, Some(0), Some(0))` on the fd. When euid ≠ 0, the gid is left alone. Add a pure decision function (for example `dir_fix(euid, st_uid, st_gid, mode)`) with its own table test. Add a QA §11 line: `ls -ld /var/run/dev.ofsazib.openconnect-ui` shows `root wheel`. The alternative is to change AC3, §2, §4c and app.md to "root-owned, mode 0755". That changes an AC, so it is the orchestrator's call; group bits r-x equal other bits, so it makes no security difference.
- Class: owner attributes of a created path. Every attribute the AC names (uid, gid, mode) needs its own row.

| shape                                                      | result in plan                                 |
| ---------------------------------------------------------- | ---------------------------------------------- |
| absent dir, created by root under `/var/run` (root:daemon) | becomes root:daemon 0755 (AC3 says root:wheel) |
| existing root:daemon 0755                                  | accepted as is                                 |
| existing root:staff 0775                                   | mode fixed, gid kept                           |
| existing root:wheel 0700                                   | fixed to 0755 (ok)                             |
| non-root test euid                                         | gid untested (ok if documented)                |

### F2. The G4 / socket-owner allow-list includes uid 4294967295, the `(uid_t)-1` "don't change" sentinel

- Plan G4 row (line 99: "≤ 4294967295"), the `socket_owner` table (line 73: "0 | any → Some(allowed_uid)"), and test row `uid_bounds_accepted`, which asserts `SUDO_UID=4294967295` → exit 0 with that uid in ProgramArguments.
- `chown`/`lchown` read uid `-1` (`u32::MAX`) as "leave the owner unchanged". Std `lchown(path, Some(u32::MAX), None)` passes -1, so the call succeeds and does nothing. The socket stays root-owned with mode 0600, and the plan's invariant "socket owner == allowed uid" is false while the test calls it green. The result happens to be fail-closed (nobody can connect), but the guard's allow-list is too wide and a test enshrines it.
- Fixed: the script accepts `1..=4294967294` (refuse `4294967295` as its own AC8 row). `socket_owner` (or `resolve_allowed_uid`) refuses `u32::MAX`, so the Helper exits 1 with nothing bound; add a unit row. The green boundary becomes `4294967294`. The plan must also say whether 000.01's `--allowed-uid` parser accepts `u32::MAX`; the reviewer could not read source in plan mode.
- Class: sentinel values inside a numeric allow-list.

| shape                                            | result in plan                                           |
| ------------------------------------------------ | -------------------------------------------------------- |
| `SUDO_UID=4294967295`                            | accepted (green row)                                     |
| `--allowed-uid 4294967295` at the Helper, euid 0 | chown is a no-op, start succeeds                         |
| `SUDO_UID=4294967294` (macOS `nobody`)           | accepted; chown works; §8 "user doesn't exist" covers it |
| `SUDO_UID=0`                                     | refused (ok)                                             |
| `SUDO_UID=4294967296`                            | refused (ok)                                             |

### F3. Cleanup after a failed post-bind step is marked N/A, but a non-root test exists

- Plan Test table row "bind failure after bind cleans up" (`N/A — Known limit 8`), and KL8: "no non-root way to make `chmod`/`lchown` fail".
- This is a new behaviour ("today a failed `chmod` leaves the file; fixed here") claimed only by reading. KL8 is false: `listener::bind(path, allowed_uid, euid, …)` takes `euid` as a parameter. A non-root test can call `bind(tmp/h.sock, allowed_uid = own uid + 1, euid = 0, …)`. `socket_owner` then returns `Some(own+1)`, and `lchown` fails with EPERM, which runs the cleanup path.
- Fixed: add row `bind_removes_socket_when_chown_fails`: `Err`, no file at the path, and the error message names the socket path and nothing else. Drop KL8 from the plan's Known limits.
- Class: a behaviour claim cleared "by reading". general.md _Claims_ asks for a named test when one is possible.

| shape                                     | result in plan                                             |
| ----------------------------------------- | ---------------------------------------------------------- |
| lchown EPERM (euid stand-in 0, other uid) | untested, but testable                                     |
| chmod failure                             | untested (no non-root trigger; KL may stay for chmod only) |
| stat-for-file_id failure                  | untested                                                   |
| `verify_unchanged` mismatch               | tested (`verify_unchanged_refuses_a_swapped_dir`)          |
| G2 refusal before bind                    | tested (G2 table)                                          |

### F4. [wording] Doc fixes for the task doc and the register have no exact text (checklist item 7)

The plan's _Doc fixes_ row for the task doc only gives a summary. Exact replacements (file `docs/03-backlog/tasks/p01-mvp/002-install-the-helper-as-a-root-launchdaemon-in-development.md` unless noted):

- §2 line 29–31, old: "`make helper-install` / `make helper-uninstall` (human-run; they use `sudo`), backed by `packaging/helper-install.sh`. Install:" + " - builds the Helper (release) and copies it to"
  new: "`make helper-install` / `make helper-uninstall` (human-run; they use `sudo`), backed by `packaging/helper-install.sh`. `make helper-install` builds the Helper (release) as the invoking user, then runs the script under `sudo`, which:" + " - copies it to"
- §2 line 41–42, old: "Helper changes: at start, create `/var/run/dev.ofsazib.openconnect-ui/` (root:wheel 0755, refusing an existing path that isn't a root-owned directory)"
  new: "Helper changes: at start, when no `--socket` is given, create `/var/run/dev.ofsazib.openconnect-ui/` (root:wheel 0755, refusing an existing path that isn't a directory owned by the Helper's effective uid, which is root under launchd)"
- §2 line 44, old: "The script's `--prefix <dir>` and `--dry-run` options, so the logic is tested without root."
  new: "The script's options: `--bundle-id <id>` (both subcommands; `make` passes `[workspace.metadata.app] bundle-id`), `--helper-bin <absolute path>` (install; `make` passes `target/release/helper`), and `--prefix <dir>` and `--dry-run`, so the logic is tested without root."
- AC4 (line ~95), old: "The Helper refuses to start (exit 1, nothing bound) when the socket directory path exists as a symlink, a file, or a directory not owned by root (NFR-SEC-002)."
  new: "On the default socket path (no `--socket`), the Helper refuses to start (exit 1, nothing bound) when the socket directory path exists as a symlink, a file, or a directory not owned by root (the Helper's effective uid; root under launchd) (NFR-SEC-002)."
- AC7, old: "(closed list in the script, each path a literal built from the bundle id)"
  new: "(closed list in the script, each path built by one function from the validated `--bundle-id` and `--prefix`)"
- §8b Guard 2, old: "- Guard 2, socket directory. Threat model: a pre-planted path under `/var/run` redirecting the socket. Refused:"
  new: "- Guard 2, socket directory (default socket path only; an explicit `--socket` keeps the 000.01 rules, Known limit 4). Threat model: a pre-planted path under `/var/run` redirecting the socket. Allow-list: absent (then created 0755) or a directory owned by the Helper's effective uid (root under launchd; its mode is set to 0755). Refused:"
- §8 Known limits, append after item 3:
  " 4. Guard 2 covers the default socket path only; with an explicit `--socket` the directory is neither created, checked nor chmod'ed (000.01 rules)."
  " 5. `/var/run` is `root:daemon 0775`: a `daemon`-group process could rename `/var/run/<id>` after the post-bind check; not covered."
  " 6. The bootout wait is bounded at 20 × 0.25 s; a job slower to exit makes install exit 1 (rerun)."
  " 7. Two installs running at once are not serialized."
  " 8. The bundle id is read by both `bundle.sh` and `bundle-id.sh` (same `cargo metadata` query)."
  " 9. `make helper-install` copies `target/release/helper`; a `CARGO_TARGET_DIR` override is not followed."
  " 10. Uninstall leaves the log directory and file; the log is not rotated (task 003)."
- `docs/00-requirements/03-requirements/requirements.md:109`, old: "Helper socket root-owned with restricted mode/group; peer UID (and code signature in release builds) checked on every connection"
  new: "Helper socket owned by the allowed user with mode 0600, in a root-owned 0755 directory; peer UID (and code signature in release builds) checked on every connection"
- Plan `002-log-plan.md` _Known limits_: drop KL8 (F3) and renumber, to match the list above.

## Non-blocking notes

- N1 (accept, flag guard): G2 checks owner, type and mode, but not ACLs or file flags (`chmod +a`, `uchg`) on `/var/run/<id>`. Only root can plant those on a root-owned directory, so this is outside the threat model. Add to the plan's Known limits: "G2 does not inspect ACLs or file flags on the socket directory (setting them needs root)."
- N2 (accept): a root run with `--prefix` (`sudo … --prefix /tmp/x`) calls the real `launchctl` against the real label, which boots out an installed job and bootstraps the prefixed plist. This is a sudoer's choice. Suggest a Known limits line, or refuse `--prefix` when the euid is 0 and `launchctl` is not a stub. The plan's tests use stub `id`→0 together with `--prefix`, so refusing outright would need a test-only escape. Defer to the developer.
- N3 (accept): G3 test rows unlink a symlink-to-file at BIN and a symlink-to-dir at SOCK_DIR, but have no row for a symlink-to-dir at BIN or PLIST. There is no `rm -r` anywhere, so no data-loss path. Adding `uninstall_unlinks_a_symlink_to_dir_at_plist` is cheap.
- N4 (accept, for the human): interface spec line 91 says "helper socket `0600`/root-owned group". The task doc (§2, §3) reads this as "socket owned by the allowed user, mode 0600, in a root-owned directory", because a root-owned 0600 socket can't be opened by the user on macOS. The register text in F4 records that reading, and the interface spec is left as is (locked).

## Commands run

| command                                                                                           | exit |
| ------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin -q`                                                                             | 0    |
| `git rev-parse HEAD; git log --oneline origin/dev..HEAD; git status --short`                      | 0    |
| `ls -ld /var/run /Library/PrivilegedHelperTools /Library/LaunchDaemons /Library/Logs` (read-only) | 0    |
| `grep` over the interface spec, the tech spec, app.md, requirements.md and docs                   | 0    |
