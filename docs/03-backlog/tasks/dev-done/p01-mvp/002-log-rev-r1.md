# 002 — review round 1

verdict: PASS
mode: normal
pass_sha: a845b90b3d98113b262f12e0e3e808de8cc86600

run: quick · round 1 · normal. The full gate was not run, by policy. Run level quick, so no `test-related` and no preflight. The review is scoped to the diff: the new tests and probes. The code is unchanged since a10a25e: `git diff --stat a10a25e..HEAD` shows docs only.

## 4.0 Reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests (4.1)

| set                                                                                                                                              | result                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo nextest run -p helper --lib` (socket_dir, listener, lib units: 19)                                                                        | 19/19 pass                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `cargo nextest run -p helper --test lifecycle --test hostile` (incl. new `allowed_uid_u32_max_exits_1_and_binds_nothing`, AC3 PeerRejected rows) | 20/20 pass                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `cargo fmt --all --check`, `cargo clippy -p helper --all-targets --all-features --locked -D warnings`                                            | clean                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `--test install_script` (30 tests)                                                                                                               | **not run by me**: the Bash permission classifier refused all three attempts (`make x …`, `cargo nextest … --test install_script`). Each row's behaviour was re-run as an independent probe against the real script with stub `launchctl`/`chown`/`id`/`sudo` (table below). The implementer ran it green at a10a25e (105 tests), and the code is identical. **The orchestrator should run `make x CMD="cargo nextest run -p helper --locked --test install_script"` before the merge.** |
| 4.2 `test-related`                                                                                                                               | not run: run level quick                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

## Findings

None blocking.

## Probes (new; the implementer log has no probe table)

| probe                                                                                                                                                                            | result                                                                                                                                                                  |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| root-stub install (`SUDO_UID=501`, umask 077) under a temp prefix                                                                                                                | exit 0; tree has exactly the 3 parents, the log dir, BIN 0755 and PLIST 0644; the chown log has exactly the 6 `root:wheel` paths (parents, log dir, BIN.new, PLIST.new) |
| plist via `plutil -convert json`                                                                                                                                                 | exactly 6 keys; ProgramArguments `[BIN, --allowed-uid, 501]`; real `plutil` accepts `--allowed-uid` as a value                                                          |
| install twice                                                                                                                                                                    | snapshot identical; launchctl `print, bootout, print, bootstrap` on the second run                                                                                      |
| `BIN.new` a symlink to an outside file                                                                                                                                           | unlinked; the target keeps its bytes                                                                                                                                    |
| `PLIST.new` a directory                                                                                                                                                          | exit 1 "is a directory; left in place"                                                                                                                                  |
| log dir set to 0777 → reinstall                                                                                                                                                  | 0755                                                                                                                                                                    |
| log dir a symlink; `Library/Logs` a symlink                                                                                                                                      | exit 1, nothing written into the target                                                                                                                                 |
| uninstall: `helper.sock` a dir / `.hidden` in the sock dir / the sock dir a regular file / a fifo at PLIST                                                                       | each left in place, exit 1                                                                                                                                              |
| uninstall twice (nothing installed)                                                                                                                                              | exit 0; only `print` was called                                                                                                                                         |
| dry-run install and uninstall                                                                                                                                                    | nothing written; every write printed as `+ …`; launchctl gets `print` only                                                                                              |
| G4 siblings: bundle id with a trailing `\n`, `dev.-a`, 201 bytes, `--bundle-id --prefix`, `--prefix=x`, prefix with `\n`, `--helper-bin …/.`, empty subcommand                   | all exit 2; launchctl and chown logs empty                                                                                                                              |
| G4 SUDO_UID siblings: `' 501'`, `$'501\n'`, `9999999999`, `0x1F5`; `id -u` → `abc`                                                                                               | all exit 2                                                                                                                                                              |
| root uninstall without SUDO_UID (dry-run)                                                                                                                                        | exit 0 (SUDO_UID is needed only for install, as stated)                                                                                                                 |
| `--helper-bin` through a symlinked parent dir                                                                                                                                    | accepted (only the last component is checked); the bytes are copied, so this is not a hazard                                                                            |
| G2 open outcomes (python `O_RDONLY\|O_DIRECTORY\|O_NOFOLLOW\|O_NONBLOCK`): dangling symlink, symlink → file, symlink → dir, symlink → /dev/null, unix socket, fifo, regular file | each fails with ENOTDIR (macOS gives no ELOOP here); after the `lstat` in `classify`: Symlink ×4, NotADirectory ×3. None opened                                         |
| real binary, default path, non-root (`helper --allowed-uid $(id -u)`)                                                                                                            | exit 1 "socket directory /var/run/dev.ofsazib.openconnect-ui cannot be created: PermissionDenied"; nothing created                                                      |
| two Helpers started together on one `--socket`                                                                                                                                   | one serves (ping exit 0); the other exits "cannot bind: AlreadyExists" and leaves the winner's socket alone                                                             |
| `bash packaging/bundle-id.sh`; `make -n helper-install helper-uninstall`                                                                                                         | `dev.ofsazib.openconnect-ui`; the release build runs as the user, then `sudo bash packaging/helper-install.sh …`; no bundle step                                        |

## Checks

- 5a/a2: Every AC (1–9), §8, §8b G1–G4, §9b and §13 line maps to a Test-table row. The assertions were read. Only the QA parts (AC1, AC5, root e2e) are human, under Known limit 1.
- b: §13 has 10 lines covered. The matrix has 12 probes, plus mine.
- c: Out of Scope is untouched: no SMAppService, no Agent install, no new IPC.
- d: Helper command set is unchanged. Security baseline: the new inputs are the script arguments and the on-disk dir shape, both under closed validation. The new log events carry only booleans, paths and uids. No secrets.
- f: The socket mode, owner and directory match the register row and the app.md text.
- g: fmt and clippy are clean. No `unsafe`.
- h: `make security` passed at a845b90 (orchestrator).
- i: The README, app.md, cli.rs and script header claims were checked against the code and probes. `claims-scan`: the lines the diff adds are cleared in the implementer log.

## Non-blocking notes

- N1 (accept, guard G1): the socket inode is owned by the allowed uid, so that user can `chmod` it wider. The peer-UID check still refuses every other uid, and code running as the allowed uid is outside the threat model (P3).
- N2 (accept): the `--helper-bin`/`--prefix` charset `[A-Za-z0-9._-]` makes `make helper-install` exit 2 when the checkout path has a space or another character outside that set. The refusal message names the rule. Optional README line: "the checkout path may contain only A-Z a-z 0-9 . _ -".
- N3 (accept): plan G2 table maps symlink → `ELOOP`. On macOS the open returns `ENOTDIR`, and `classify` tells the cases apart by `lstat`, so the result is right (probe above).
- N4 (accept, guard G2): on a `verify_unchanged` mismatch, `discard` removes only a socket the path still names. A socket bound in a swapped-away dir stays there. This is the Known limit 5 class.

## Commands run

| command                                                                                                  | exit                           |
| -------------------------------------------------------------------------------------------------------- | ------------------------------ |
| `git fetch origin`; `git diff origin/dev...HEAD` (stat, code, docs); `git diff --stat a10a25e..HEAD`     | 0                              |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`                                   | 1 (reuse: no)                  |
| `make x CMD="cargo fmt … && cargo clippy … && cargo nextest run -p helper -p agent …"`                   | denied (permission classifier) |
| `make x CMD="cargo nextest run -p helper …"`                                                             | denied                         |
| `cargo nextest run -p helper --lib --locked`                                                             | 0                              |
| `cargo nextest run -p helper --locked --test install_script --test lifecycle --test hostile`             | denied                         |
| `cargo nextest run -p helper --locked --test lifecycle --test hostile`                                   | 0                              |
| `cargo fmt --all --check && cargo clippy -p helper --all-targets --all-features --locked -- -D warnings` | 0                              |
| installer probes (temp prefix, stub launchctl/chown/id/sudo, `env -i`)                                   | 0 (per-row results above)      |
| python O_NOFOLLOW open probe; `target/debug/helper` default-path probe; concurrent Helpers probe         | as logged                      |
| `bash packaging/bundle-id.sh`; `make -n helper-install helper-uninstall`                                 | 0                              |
| `node scripts/claims-scan.mjs`                                                                           | 0                              |
