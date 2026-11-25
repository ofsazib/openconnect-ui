# 002 — reviewer round 1, security pass

verdict: PASS
mode: security
pass_sha: a845b90b3d98113b262f12e0e3e808de8cc86600

run: quick · round 1 · base origin/dev · scope: the security surface of the diff (`packaging/helper-install.sh`, `packaging/bundle-id.sh`, Makefile targets, Helper `socket_dir.rs`, `listener.rs` bind/chown, `lib.rs` start path, `platform/macos.rs`), §8b Guards 1–4, checks h, i, k.

Full gate not run, by policy; scoped to the diff via test-related. Run level quick: 4.0 reuse check, 4.1 and 4.2 (`test-related`) not run here (security pass skips them; the normal reviewer runs them). `make security`: passed at a845b90 (orchestrator run, all scanners).

## Findings

None blocking.

## Probes (all new; none in the impl log)

| probe                                                                                                                                                         | result                                                                                                                |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| G4 `SUDO_UID` = `+501`, ` 501`, `501 `, `0501`, `0x1f5`, `4294967296`, `99999999999`, `-1`, `501;id`, `501\n2`, empty (stub `id -u` = 0)                      | each exit 2, tree unchanged, launchctl log empty                                                                      |
| G4 `SUDO_UID=4294967294`                                                                                                                                      | exit 0 (upper bound accepted, as specified)                                                                           |
| options `--bundle-id=x`, `--`, unknown subcommand `remove`, `--helper-bin` on uninstall                                                                       | exit 2, nothing changed                                                                                               |
| `--bundle-id` `dev..x`, `.dev.x`, `Dev.X`, `dev`, `dev.x/y`, with newline                                                                                     | exit 2, nothing changed                                                                                               |
| `--helper-bin` a directory, relative                                                                                                                          | exit 2                                                                                                                |
| `--prefix` `<p>/.`, with newline, empty                                                                                                                       | exit 2                                                                                                                |
| user run, no `--prefix`/`--dry-run`                                                                                                                           | exit 2                                                                                                                |
| G3 uninstall: sock dir holding `.hidden`; `helper.sock` a dir with content                                                                                    | left, exit 1, nothing else removed                                                                                    |
| G3 uninstall: `helper.sock` symlink to an outside file; sock dir symlink to an outside dir; BIN symlink to an outside dir; PLIST hard link to an outside file | link unlinked, outside target content kept, exit 0                                                                    |
| G3 uninstall: siblings `com.other.plist`, `<id>.helper.plist.bak`, `<id>.helper2`, log dir                                                                    | all kept                                                                                                              |
| G3 uninstall through a symlinked parent (`<prefix>/var/run` → outside, `<prefix>/Library/LaunchDaemons` → outside)                                            | removes `<outside>/<id>` / `<outside>/<id>.helper.plist` (the listed names, resolved through the parent); see note N1 |
| install: `<id>.helper.new` pre-planted symlink to an outside file                                                                                             | unlinked, target unchanged, exit 0                                                                                    |
| install: `<id>.helper.plist.new` a directory                                                                                                                  | exit 1, left                                                                                                          |
| install: `LaunchDaemons` parent a symlink                                                                                                                     | exit 1 (ensure_dir refuses)                                                                                           |
| install: `<prefix>/Library` (grandparent) a symlink                                                                                                           | followed, writes land in the target; see note N1                                                                      |
| install: `Logs/<id>/helper.log` pre-planted symlink                                                                                                           | kept; see note N2                                                                                                     |
| G2 (`socket_dir::ensure`, temp integration probe, deleted): dangling symlink, symlink to own dir, symlink to file, Unix socket at the path                    | refused (Symlink / NotADirectory)                                                                                     |
| G2: own dir 0700 with a planted file; own dir 06777                                                                                                           | accepted, mode fixed to 0755                                                                                          |
| Helper binary, default socket path, non-root                                                                                                                  | exit 1 "cannot be created: PermissionDenied", nothing created under `/var/run`                                        |
| Helper `--allowed-uid 4294967295`                                                                                                                             | exit 1, nothing bound; `-1`, `4294967296` → clap exit 2                                                               |
| G1 Helper `--allowed-uid 502` and `0`, agent as 501 on separate connection                                                                                    | PeerRejected, `peer_rejected` logged; `--allowed-uid 501` → Pong; socket 0600, removed on SIGTERM                     |

## Checks

- h: no secret anywhere in the diff (plist carries only path + uid; `assert_plist` checks it); new log events carry event names and booleans only; error messages carry paths and uids only. No `unsafe` added. No new third-party dependency (`thiserror` workspace, `serde_json` dev). No `rm -r` in the script; every `rm` target is one of the closed list or a `.new` temp.
- i: README install section, app.md _Privileged helper and IPC_, register NFR-SEC-002 row and the script header claims (lines 4, 21, 25, 39–40, 207) match the code and the probes above.
- k: G1–G3 are security guards (G3 data_loss); all by construction or a parsed check of input (no regex over source); default branches refuse (`ensure_refuses_unlisted_open_errors`, `classify` → Open, script `refuse`/`fail`).

## Notes (non-blocking)

- N1 accept: the script checks only the last component for symlinks (parents of `--prefix` paths, and `<prefix>/Library`, are followed). On a real install the parents are root-owned system paths (`/var` itself is a system symlink, so a "no symlink anywhere" rule can't apply); a symlinked parent is reachable only with a `--prefix` the caller chose (KL12 territory). Guard 3's "never removes outside the three paths" holds for the real paths.
- N2 accept (flag: guard): a pre-existing `/Library/Logs/<id>/helper.log` symlink is kept and launchd (root) follows it. Planting it needs root (`/Library/Logs` is root:wheel 0755; the script makes LOG_DIR root:wheel 0755), so outside the threat model.
- N3 accept (flag: guard): `bind` sets the socket mode with `fs::set_permissions` (chmod, follows a symlink) by path. Inside the root-owned 0755 directory nobody else can swap `helper.sock`; only the `/var/run` rename case of KL5 (daemon group) reaches it.
- N4 accept: `cp "$HELPER_BIN"` follows a source symlink swapped in after the `-L` check; the source is the invoking sudoer's own `target/release/helper`, so no cross-user gain.
- N5 defer (QA/README, any later task): a checkout path with a space or other character outside `A-Za-z0-9._-` makes `make helper-install` exit 2 (`--helper-bin` validation); README does not say so.

## Commands run

| command                                                                                                    | exit      |
| ---------------------------------------------------------------------------------------------------------- | --------- |
| `git fetch origin`                                                                                         | 0         |
| `git diff --stat origin/dev...HEAD`, `git diff origin/dev...HEAD -- <files>`                               | 0         |
| script probes (bash, `--prefix` temp root, stub `launchctl`/`chown`/`id` on PATH; temp dir deleted)        | as tabled |
| `make x CMD="cargo test --locked -p helper --test zz_probe_rev -- --nocapture"` (temp probe file, deleted) | 0         |
| `target/debug/helper` start probes; helper + `target/debug/agent --ping-helper --socket` per allowed uid   | as tabled |
| `node scripts/claims-scan.mjs`                                                                             | 0         |
| `git status --short` (clean before log)                                                                    | 0         |
