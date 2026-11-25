verdict: FAIL
mode: normal
pass_sha: b69c35a12e19b0ffd77f00a5ded08ad502861f4d

# 005 — review, round 1 (normal)

run: quick · code commit b6812a0 · full gate not run, by policy; run level quick: no preflight, no
baseline, no `test-related` (spawn prompt). Scoped to the diff's own tests.

## 4.0 reuse check (app)

```text
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests (4.1)

| run                                                                                                                               | result                                    |
| --------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `cargo fmt --all --check && cargo clippy -p ocui-core -p helper -p ocui-test-support --all-targets --all-features -- -D warnings` | clean                                     |
| `cargo nextest run -p ocui-core -p helper -p ocui-test-support -E 'test(/openconnect/) \| package(ocui-test-support)'`            | 28/28 pass (T1–T16, T18)                  |
| `cargo nextest run -p helper --test install_script`                                                                               | 28/28 pass (T18–T25, 002 rows)            |
| `cargo test --doc -p helper -p ocui-core`                                                                                         | pass, incl. T17 `Verified` `compile_fail` |
| `make security` (offline DB copied from the main checkout into the ignored `.security-db/`, removed after)                        | exit 0, all scanners passed               |

4.2 not run: run level quick.

## Findings (most severe first)

### F1 — G2 pin rule accepts a pinned file or parent that is world-writable through an ACL (blocking, security guard)

`crates/core/src/openconnect/pin.rs:120-139` (`check_pinned`) and `crates/helper/src/platform/openconnect.rs:183-207`
(`lstat`/`to_meta`) read only `uid` and the `st_mode` bits. A macOS extended ACL entry
`group:everyone allow write` on the file, or `allow add_file,delete_child` on the parent, makes the
copy user-writable / user-swappable while `mode & 0o022 == 0`, and `verify()` returns `Verified`.
G2's invariant ("a user-writable openconnect or vpnc-script is never run as root") and AC6
("group- or world-writable file … refused") are broken for this shape. `helper-install.sh` makes it
reachable: an inheritable ACL on `/Library/PrivilegedHelperTools` is passed to every copy it
installs (`cp` → `.new` inherits), and `chmod 0755` / `chown` keep it. Branch that let it through:
the pass branch's write test is mode-only (`pin.rs:130`, `:137`); ACLs are not a dimension of the
rule. Planting needs root (or the owner), like every mode shape the guard already refuses.

Reproduced (probe binary built from a verbatim copy of `platform/openconnect.rs`, `verify_with`
with `root_uid = me`): `chmod +a "everyone allow write" <pins>/openconnect` → `Ok(21)`;
`chmod +a "everyone allow add_file,delete_child" <pins>` → `Ok(21)`; install with `--prefix` and
`chmod +a "everyone allow write,append,file_inherit" <P>/Library/PrivilegedHelperTools` → exit 0,
`ls -le` shows `group:everyone inherited allow write,append` on `.openconnect` and `.vpnc-script`,
and `verify_with` on them → `Ok(21)`.

Fixed looks like: `verify()` refuses any extended ACL on either pinned file or the parent (new
closed `PinReason`s, e.g. `Acl` / `ParentAcl`; read via `acl_get_link_np(ACL_TYPE_EXTENDED)` in
`platform/` or a workspace crate), and install either strips ACLs from the `.new` copies
(`chmod -N`) or refuses a `HELPER_DIR` that carries one; Guard table gains the ACL dimension.
Class: "writable by a non-root user" encoded outside the mode bits.

| shape                                                        | result                                      |
| ------------------------------------------------------------ | ------------------------------------------- |
| file ACL `everyone allow write`, mode 0755                   | **accepted** (`Ok(21)`)                     |
| parent ACL `everyone allow add_file,delete_child`, mode 0755 | **accepted** (`Ok(21)`)                     |
| inheritable ACL on `HELPER_DIR` through install → copies     | **accepted** by install (exit 0) and verify |
| mode 0775 / 0757                                             | refused `Writable`                          |
| parent reached through a symlinked dir                       | refused `ParentNotDirectory`                |
| file ACL on the Homebrew source, then `/bin/cp`              | ACL not copied (cp without `-p` drops it)   |

needs permanent test (non-root can plant both shapes on its own temp files):

```rust
// in platform/openconnect_tests.rs
let f = Fixture::new();
assert!(Command::new("/bin/chmod").args(["+a", "everyone allow write"]).arg(f.oc()).status().unwrap().success());
assert_eq!(refused(f.verify()), pin(PinnedFile::Openconnect, /* new */ PinReason::Acl));
assert!(!f.ran());
let g = Fixture::new();
assert!(Command::new("/bin/chmod").args(["+a", "everyone allow add_file,delete_child"]).arg(&g.dir).status().unwrap().success());
assert_eq!(refused(g.verify()), pin(PinnedFile::Openconnect, /* new */ PinReason::ParentAcl));
// install_script.rs: chmod +a "everyone allow write,append,file_inherit" <P>/Library/PrivilegedHelperTools
// before install → copies carry no ACL (`ls -le` shows no entry) or install exits 2, tree unchanged.
```

### F2 — [wording] `run_version` comment claims no process outlives `verify()`

`crates/helper/src/platform/openconnect.rs:227-228`: a `--version` child whose own child calls
`setsid()` leaves the process group; `killpg` doesn't reach it and it outlives `verify()` (probe:
fake runs `perl -MPOSIX -e 'POSIX::setsid(); exec "/bin/sleep","12"' &`, prints v9.21, exits 0 →
`Err(VersionTimeout)` at 5.0 s, grandchild alive afterwards). The code is right for the trust
model (the file passed the pin rule first); the absolute claim is not.
Replacement, `openconnect.rs:227-228`:
old `// The child is its own group leader (process_group(0)); kill the whole group so no process`
`// it started outlives verify(). ESRCH (group already gone) is the normal case.`
→ new `// The child is its own group leader (process_group(0)); kill the whole group so no process`
`// left in it outlives verify() (one that leaves the group, e.g. by setsid, is not reached).`
`// ESRCH (group already gone) is the normal case.`

| shape                                    | result                            |
| ---------------------------------------- | --------------------------------- |
| grandchild in group holding stdout (T15) | killed                            |
| exited leader, grandchild holding stdout | killed (test)                     |
| grandchild `setsid` holding stdout       | survives; `VersionTimeout` at 5 s |
| stopped child (`kill -STOP $$`)          | `VersionTimeout` at 5 s, killed   |
| v9 then `SIGTERM` self                   | `VersionExit`                     |

## Probes (new or differing from the impl log)

| probe                                                                       | result                                                                                                                                      |
| --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| real Homebrew openconnect 9.21: `otool -L`                                  | absolute `/opt/homebrew/...` dylib paths; a copied binary prints `OpenConnect version v9.21` (install source rule works on the real layout) |
| real `/Library/PrivilegedHelperTools`                                       | `drwxr-xr-t root wheel` (1755), no ACL → passes `ParentWritable`                                                                            |
| `--version` child environment                                               | `PATH=/usr/bin:/bin PWD=/` only (a parent `SECRET_X`/`LANG` not passed)                                                                     |
| PATH entry `<P>/opt/homebrew/bin/` (trailing slash)                         | install exit 0 (bash normalises; differs from plan-review note, which predicted a refusal)                                                  |
| PATH entry `<P>/opt/homebrew//bin`                                          | exit 2, "not a Homebrew install" (fail-closed)                                                                                              |
| `bin/openconnect` → `../Cellar/openconnect/../../../../../evil/openconnect` | exit 2, "does not resolve into"                                                                                                             |
| `bin/openconnect` → `Cellar/openconnect-evil/oc`                            | exit 2                                                                                                                                      |
| Cellar file a symlink out of the prefix                                     | exit 2                                                                                                                                      |
| `bin/openconnect` → a Cellar directory                                      | exit 2 ("not found on PATH": `command -v` skips it)                                                                                         |
| vpnc-script symlink to another file inside `<brew>`                         | exit 0 (allowed: realpath under `<brew real>/`, by design)                                                                                  |
| vpnc-script a fifo                                                          | exit 2                                                                                                                                      |
| `TMPDIR` missing                                                            | exit 1 "cannot create a temp dir", nothing changed                                                                                          |
| `TMPDIR` with a space                                                       | exit 0, stage removed                                                                                                                       |
| first line `OpenConnect\0 version v9.21`                                    | install exit 2 (Rust also refuses)                                                                                                          |
| `v9.21 \xff` with no `LANG`                                                 | install exit 0 (Rust accepts)                                                                                                               |
| staged `--version` forks a background grandchild                            | install exit 0; grandchild alive after install (accepted at plan review; same trust as KL 8)                                                |

## Notes (non-blocking)

- accept (guard: signal sent as root) — `run_version` calls `killpg(SIGKILL)` after `try_wait`
  reaped the leader on the exit paths (`openconnect.rs:224-231`). While any group member lives,
  the pgid stays reserved, so the signal is correct; when the group is empty the pid could only be
  hit if it were reallocated _and_ the new process made itself a group leader in the microseconds
  before `killpg`; macOS allocates pids incrementally, so that needs a full pid wrap in that window.
  Not reproducible. Defer the clean form to 006 (long-lived openconnect, same pattern): kill the
  group before reaping (`waitid(..., WEXITED | WNOWAIT)` to detect exit, then `killpg`, then reap).
- accept — `production_verify_reads_the_pinned_paths` asserts nothing on a host where the pinned
  copy exists (and then runs it); fine for CI hosts, note for QA machines.
- accept — Rust/bash parity diverges on NUL bytes (bash `read` drops them) and, under a UTF-8
  `LANG`, possibly on invalid bytes after the minor; each divergence found makes install stricter
  or equal, never looser than `verify()`.

## Commands run

| command                                                                                                                                        | exit                                                  |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| `git fetch origin`                                                                                                                             | 0                                                     |
| `node scripts/test-evidence.mjs check --app app --task-doc …/005-openconnect-….md`                                                             | 1 (reuse: no)                                         |
| `make tools-up`                                                                                                                                | 0                                                     |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p helper -p ocui-test-support --all-targets --all-features -- -D warnings"` | 0                                                     |
| `make x CMD="cargo nextest run -p ocui-core -p helper -p ocui-test-support -E 'test(/openconnect/) \| package(ocui-test-support)'"`            | 0                                                     |
| `make x CMD="cargo nextest run -p helper --test install_script"`                                                                               | 0                                                     |
| `make x CMD="cargo test --doc -p helper -p ocui-core"`                                                                                         | 0                                                     |
| `make security` (offline DB copied into ignored `.security-db/`, removed after)                                                                | 0                                                     |
| `node scripts/claims-scan.mjs`                                                                                                                 | 0 (85 lines; task lines cleared as the impl log says) |
| install probes: `/tmp` harness running `packaging/helper-install.sh install --prefix` with stub `launchctl`/`chown` (16 shapes)                | see Probes                                            |
| Helper probes: `/tmp` crate with a verbatim copy of `platform/openconnect.rs` calling `verify_with` (12 shapes)                                | see F1, F2, Probes                                    |
