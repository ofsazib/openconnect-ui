verdict: PASS
mode: normal
pass_sha: 0644503c76b8fc54d35031c404a0c9e82df13d12

# 005 — review, round 2 (normal)

run: quick · code commit ca7e153 (HEAD 0644503 adds docs only) · full gate not run, by policy;
run level quick: no preflight, no baseline, no `test-related` (spawn prompt). Scoped to the diff's
own tests.

## 4.0 reuse check (app)

```text
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests (4.1)

| run                                                                                                                                              | result                                                                                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                                                        | clean                                                                                     |
| `cargo clippy -p ocui-core -p helper -p ocui-test-support --all-targets --all-features -- -D warnings`                                           | clean                                                                                     |
| `cargo nextest run -p ocui-core -p helper -p ocui-test-support -E 'test(/openconnect/) \| binary(install_script) \| package(ocui-test-support)'` | 58/58 pass (incl. T9, T29, T30, T31, T24, T32)                                            |
| `cargo test --doc -p helper -p ocui-core`                                                                                                        | pass, incl. T17 `Verified` `compile_fail`                                                 |
| `make security`                                                                                                                                  | not rerun: orchestrator ran it at 318246e (all passed); code tree identical since ca7e153 |

4.2 not run: run level quick.

## r1 findings

- F1 (ACL bypass of G2): fixed. `verify()` refuses any extended ACL entry or an unreadable ACL on
  either pinned file or the parent (`pin.rs` `Acl`/`ParentAcl`, `has_acl` default refuses); install
  strips ACLs (`chmod -N`) on every path it writes. Every row of r1 F1's sibling table has a
  permanent test (T29 rows 1, 8, 11-15; T31 rows 1, 3), run and green. Class sweep present in
  impl log.
- F2 [wording]: applied (8038fd6), text matches.

## Findings

None blocking.

## Probes (new or differing from the impl log)

Helper probes: `/tmp` crate with a verbatim copy of `platform/openconnect.rs` (diffed: identical),
`verify_with` with `root_uid = me`. Install probes: `/tmp` harness running
`packaging/helper-install.sh install --prefix` with stub `launchctl`/`chown`/`id`, then the verify probe on the installed copies.

| probe                                                                                      | result                                                                                               |
| ------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| `has_acl` real `/Library/PrivilegedHelperTools`, `/Library`, `/`, an installed root helper | `false` (no false refusal on a stock Mac)                                                            |
| `has_acl` `~/Library`, `~/Desktop` (system deny-only ACLs)                                 | `true` (read correctly)                                                                              |
| parent ACL `allow add_file,file_inherit,only_inherit` (inherit-only entry)                 | `parent_acl`, not run                                                                                |
| file ACL `user:<me> allow write`                                                           | `acl`, not run                                                                                       |
| file ACL added then the entry removed (empty ACL object)                                   | `Ok(v9.21)` (correct: no entry)                                                                      |
| vpnc-script ACL `allow writeattr,writeextattr,writesecurity,chown`                         | `vpnc_script:acl`, not run                                                                           |
| parent ACL `allow write` / `allow add_subdirectory`                                        | `parent_acl`, not run                                                                                |
| file ACL `allow delete`                                                                    | `acl`, not run                                                                                       |
| ACL set through a hard link elsewhere (same inode)                                         | `acl`, not run                                                                                       |
| `uchg` flag, no ACL                                                                        | `Ok` (flags restrict, grant nothing)                                                                 |
| install, clean                                                                             | exit 0, verify `Ok(v9.21)`                                                                           |
| install, inheritable ACL on existing `PrivilegedHelperTools`                               | exit 0; copies carry no ACL; verify `parent_acl` (fail closed)                                       |
| install, inheritable ACL on `<P>/Library`, PHT created                                     | exit 0; PHT and copies no ACL; verify `Ok`                                                           |
| install, stale `.new` carrying an ACL                                                      | exit 0; verify `Ok` (replaced)                                                                       |
| reinstall over a copy with an ACL                                                          | before `vpnc_script:acl`; after exit 0, `Ok`                                                         |
| `--dry-run`                                                                                | 7 `+ chmod -N` lines (LaunchDaemons, Logs, log dir, both `.new` copies, Helper `.new`, plist `.new`) |

## Notes (non-blocking)

- accept (flag: guard, root-only plant) — KL 10 says an ACL on an existing
  `/Library/PrivilegedHelperTools` is refused by `verify()`; that covers the pinned copies only.
  The Helper binary in the same dir (002) is started by launchd with no such check, and between
  `cp` and `chmod -N` on `<id>.helper.new` an inheritable write ACL lets a user open the file and
  keep the fd. Needs root to plant the parent ACL; 002 scope. Defer to a follow-up Bug together
  with KL 7 (install hardening), or widen KL 10's wording: "…refused by `verify()` for the pinned
  copies (PrivilegedHelperTools; the Helper binary there is not checked) or not checked…".
- accept — `exacl` 0.13.0 (MIT, lock-pinned with checksum) logs through the `log` crate; the
  Helper's `tracing-subscriber` has no `tracing-log` bridge, so nothing reaches the Helper log.

## Commands run

| command                                                                                                                                                       | exit                                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| `git fetch origin`                                                                                                                                            | 0                                       |
| `node scripts/test-evidence.mjs check --app app --task-doc …/005-openconnect-….md`                                                                            | 1 (reuse: no)                           |
| `make tools-up` (combined with the gate commands; denied by the permission classifier, then run one by one; tools-up is a no-op)                              | —                                       |
| `make x CMD="cargo fmt --all --check"`                                                                                                                        | 0                                       |
| `make x CMD="cargo clippy -p ocui-core -p helper -p ocui-test-support --all-targets --all-features -- -D warnings"`                                           | 0                                       |
| `make x CMD="cargo nextest run -p ocui-core -p helper -p ocui-test-support -E 'test(/openconnect/) \| binary(install_script) \| package(ocui-test-support)'"` | 0                                       |
| `make x CMD="cargo test --doc -p helper -p ocui-core"`                                                                                                        | 0                                       |
| `node scripts/claims-scan.mjs`                                                                                                                                | 0 (task lines cleared as impl log says) |
| `/tmp` verify probe crate (verbatim `openconnect.rs`), 14 shapes                                                                                              | see Probes                              |
| `/tmp` install harness, 6 shapes                                                                                                                              | see Probes                              |
| `rm -rf` of all `/tmp` probe dirs                                                                                                                             | 0                                       |
