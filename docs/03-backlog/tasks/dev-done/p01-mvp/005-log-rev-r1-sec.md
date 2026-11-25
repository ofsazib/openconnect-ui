# 005 — review round 1, security pass

verdict: PASS
mode: security
pass_sha: b69c35a12e19b0ffd77f00a5ded08ad502861f4d (code commit b6812a0)

run: quick. Full gate not run, by policy. Security mode: steps 1–2, 4b, checks h, i, k only.
Steps 4.0–4.2 and checks a–g belong to the normal review running alongside. test-related was not
run (run level quick).

Surface reviewed: G1 (the closed argv list, `ocui-core::openconnect::args`), G2 (the pinned-file
rule `pin.rs` and `verify()` / `run_version` in `helper/platform/openconnect.rs`), G3
(`packaging/helper-install.sh`: source resolution, staging, the root `--version` run, uninstall
closed list).

## Findings

None blocking.

## Probes (new or different from the impl log)

| probe                                                                                                                                                                                                                                     | result                                                                                                                                            |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Matrix-backing tests (T1–T25): `nextest -p ocui-core -p helper -E 'test(/openconnect/) \| binary(install_script)'`                                                                                                                        | 52/52 pass                                                                                                                                        |
| Helper `--version` env cleared: test run with `BASH_FUNC_echo%%='() { printf "OpenConnect version v8.0\n"; }'` and `LANG=de_DE.UTF-8` in the environment. Control: the same env reaches a `/bin/sh` script under `make x` and prints v8.0 | `v9_fake_returns_the_handle` still passes, so the child gets none of the parent's environment                                                     |
| Helper `--version` process group and cwd (ps/lsof during `slow_version_times_out_and_is_killed`)                                                                                                                                          | child sh pgid = its own pid (69041), separate from the test runner (69040); cwd `/`; grandchild in the same pgid; killed at 5 s (the test passes) |
| Pin rule vs ACL write grants (temp `crates/core/tests` probe, deleted): root_uid = me, file 0755 with `everyone allow write,append`; parent 0755 with `everyone allow add_file,delete_child`                                              | both `Ok(())`: mode bits only (see note N2)                                                                                                       |
| `/bin/cp` (no `-p`) carries ACLs? src with `everyone allow write` → cp → cp                                                                                                                                                               | no ACL on either copy, so install can't give the pinned copy a source ACL                                                                         |
| install `--prefix --dry-run`: baseline                                                                                                                                                                                                    | exit 0                                                                                                                                            |
| vpnc-script = hard link to a root-owned file (`/etc/hosts`)                                                                                                                                                                               | exit 0, accepted (see note N1)                                                                                                                    |
| vpnc-script = symlink to `/etc/hosts`                                                                                                                                                                                                     | exit 2                                                                                                                                            |
| `Cellar/openconnect` symlinked outside the prefix                                                                                                                                                                                         | exit 2                                                                                                                                            |
| `bin/openconnect` → `Cellar/openconnect-evil/…`                                                                                                                                                                                           | exit 2                                                                                                                                            |
| `bin/openconnect` → `Cellar/openconnect/../other/openconnect`                                                                                                                                                                             | exit 2                                                                                                                                            |
| Cellar file not executable (0644)                                                                                                                                                                                                         | exit 2                                                                                                                                            |
| `bin/openconnect` a regular file, not into Cellar                                                                                                                                                                                         | exit 2                                                                                                                                            |
| PATH entry is a symlinked dir pointing at Homebrew `bin`                                                                                                                                                                                  | exit 2 (string allow-list)                                                                                                                        |
| user dir ahead of Homebrew on PATH                                                                                                                                                                                                        | exit 2                                                                                                                                            |
| vpnc-script a fifo                                                                                                                                                                                                                        | exit 2                                                                                                                                            |
| PATH entry `<brew>/bin/` (trailing slash)                                                                                                                                                                                                 | exit 0: bash `command -v` gave the allow-listed string (plan2 log expected refused; either way the source is Homebrew)                            |
| install `--version` environment (fake dumps `env`; `DYLD_INSERT_LIBRARIES`, `LANG` set by the caller)                                                                                                                                     | `PATH=/usr/bin:/bin PWD SHLVL _` only                                                                                                             |
| install `--version` fake forks `sleep 30 &` and exits 0                                                                                                                                                                                   | install exit 0; grandchild still alive afterwards (already accepted in plan review 2)                                                             |
| user can hard-link a root-only file (`/private/etc/sudoers` 0440) into a world-writable dir on the Data volume                                                                                                                            | yes (link count went to 2); `/opt/homebrew` is on the same volume (dev 16777233)                                                                  |
| argv secret via URL userinfo                                                                                                                                                                                                              | refused at 001 (`server_url.rs:78`, `@` in authority)                                                                                             |
| `make security`                                                                                                                                                                                                                           | all scanners passed                                                                                                                               |

## Check h (security and data loss)

No secret enters `build` (`AuthInput` has no fields). No secret or path in the `verify()` log
line or in `VerifyError` `Display`. Every spawn runs without a shell. The `--version` env is cleared
in both the Helper and the install (probed). No new dependency. `make security` is clean.
ASVS/MASVS desktop baseline: no `unsafe` added. The privileged Helper's command set is unchanged.

## Check i (claims)

`node scripts/claims-scan.mjs`: four lines outside the task logs. `README.md:78`, `README.md:81`
and `app.md:108` are cleared as the impl log says. `packaging/helper-install.sh:395` ("Every
refusal exits 2 before any change") is not in the impl log's `line | cleared by` list. It holds:
T20 checks the snapshot, the launchctl log and the stage dir for each refusal row. Non-blocking
process note for the normal review.

## Notes (non-blocking)

- N1 accept, flag (guard G3): the install takes any regular file at `<brew>/etc/vpnc/vpnc-script`
  as the source, including a hard link to a root-only file. A user process can plant one, and the
  root `cp` then installs it world-readable (0755) at the pinned path. That is a read of root-only
  files. The capability is weaker than the root execution the threat line already accepts: a
  malicious Homebrew tree runs as root through the vpnc-script, the dylibs (Known limit 1) and the
  install's own `--version` run (Known limit 8). Defer to the Known-limit-7 follow-up Bug. Fix
  there: refuse a source with `nlink > 1` or an owner other than `SUDO_UID` or root, or read the
  source as `SUDO_UID`. Optional wording: add it to §8 Known limits.
- N2 accept, flag (guard G2): `check_pinned` reads mode bits only. A root-owned file, or a parent,
  with an ACL that grants write, add_file or delete_child passes (probed). Only the owner (root)
  can set those ACLs, and `cp` doesn't copy them (probed), so a user process can't reach this.
  Today `/Library/PrivilegedHelperTools` has no ACL. Defer: check `acl_get_link_np` and refuse
  any ACL when 006 or a later Helper task touches `verify()`.
- N3 accept, flag (process group): after `try_wait` reaps the child, `run_version` sends
  `killpg(SIGKILL)` to that pid. This is the impl log's known limit. It matters only once the
  group is empty and the pid has been reused by a new group leader within microseconds. macOS
  hands out pids in sequence, so that needs a full pid wrap. Defer to 006, which owns the real
  spawn: reap with `WNOWAIT`, or only `killpg` while the leader is unreaped.
- N4 accept: no permanent test asserts the Helper's `--version` environment is cleared. The probe
  above shows it is. A dropped `env_clear()` would go unnoticed. Suggested test: a fake that dumps
  `env` to a file and asserts only `PATH=/usr/bin:/bin`.
- N5 accept: under sudo, the stage dir is `${TMPDIR:-/tmp}`. The default macOS sudoers `env_reset`
  drops `TMPDIR`, so it is `/tmp` (sticky, root-owned). With `sudo -E`, the stage would sit in the
  user's 0700 `TMPDIR` and could be renamed. That gives nothing beyond the trusted Homebrew source.
  A fixed `/private/tmp` would remove the dependency.
- Probe side effect: `/private/tmp/ocui-hl-probe` is a hard link to `/etc/sudoers`, made by the
  feasibility probe. It is root:wheel 0440, so no one else can read its contents. The sticky
  `/tmp` stops a non-root user from deleting it. Remove it with
  `sudo rm /private/tmp/ocui-hl-probe` (macOS also clears `/tmp` at boot).

## Commands run

| command                                                                                                                  | exit            |
| ------------------------------------------------------------------------------------------------------------------------ | --------------- |
| `git fetch origin`                                                                                                       | 0               |
| `make x CMD="cargo nextest run -p helper --no-run"`                                                                      | 0               |
| `make x CMD="cargo nextest run -p helper -E 'test(slow_version_times_out_and_is_killed)'"` + ps/lsof (pgid, cwd)         | 0               |
| `make x CMD="cargo nextest run -p ocui-core -p helper -E 'test(/openconnect/) \| binary(install_script)'"`               | 0 (52 passed)   |
| `env BASH_FUNC_echo%%=… LANG=de_DE.UTF-8 make x CMD="cargo nextest run -p helper -E 'test(v9_fake_returns_the_handle)'"` | 0               |
| `env BASH_FUNC_echo%%=… make x CMD="<probe sh script>"` (control)                                                        | 0 (prints v8.0) |
| `make x CMD="cargo test -p ocui-core --test zz_sec_probe_005"` (temp probe, deleted)                                     | 0               |
| `bash probe.sh` (install `--prefix --dry-run` source probes, 14 rows)                                                    | 0               |
| `node scripts/claims-scan.mjs`                                                                                           | 0               |
| `make security`                                                                                                          | 0               |
