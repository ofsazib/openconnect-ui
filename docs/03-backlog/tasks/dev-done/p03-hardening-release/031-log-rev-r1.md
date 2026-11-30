verdict: FAIL
mode: normal
pass_sha: 80e2f01

# 031 — review, round 1 (normal)

run: quick · branch `task/031-bundle-openconnect-and-its-libraries-in-the-signed-app-verified-before-use` at 80e2f01 · base `origin/dev` (0 commits behind)

Full gate not run, by policy. Run level quick: the reviewer runs no tests, no `test-related`, no preflight; the implementer's _Commands run_ rows are the test evidence. My own probes (below) drove the real debug Helper, the real bundled tree and `packaging/lib.sh` directly, outside any test harness.

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

(`security_sensitive: true`: no reuse in any case.)

## New tests and 4.2

| what                                                | result                                                                                                                     |
| --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| tests the diff adds or changes (T1–T83 per plan)    | not run (quick); evidence: impl log final run at 54755ed exit 0, T71 `--run-ignored only`, T83 `make release-adhoc` exit 0 |
| every plan Test-table test name present in the tree | yes (T44 is `install_cli_exit_codes` + `cli.rs` T44 rows, as the impl log's deviation table says)                          |
| test-related                                        | not run (quick)                                                                                                            |

## Findings (most severe first)

### F1 — the bundled openconnect loads user-writable Homebrew code (p11-kit trust module) on every run, including the Helper's own `--version`; the copy check does not cover it (security, blocking, needs permanent test)

- Where: `packaging/bundled-imports.txt:10` (`libp11-kit.0.dylib _dlopen` allow-listed as "reached only for pkcs11: URLs args::build never emits"); task doc §8 Known limit 7 and 16; `threat-model.md:50`, `:64`; `app.md:125`; `README.md:85`; ADR 0015:18 and `packaging/openconnect.entitlements` comment ("which is what pins the libraries it may load"); `third-party-header.md:3-4` ("ships its own copy of OpenConnect and the libraries it loads"); task §1 objective and NFR-SEC-003 ("openconnect and its libraries run only from a root-owned copy").
- What: the bundled gnutls is built with the default trust store `pkcs11:` and libp11-kit's compiled-in module paths are `/opt/homebrew/etc/pkcs11/modules` and `/opt/homebrew/Cellar/p11-kit/0.26.6/lib/pkcs11` (`strings` of the bundled dylibs). Running the installed copy with the Helper's environment (`env -i PATH=/usr/bin:/bin`) dlopens `/opt/homebrew/Cellar/p11-kit/0.26.6/lib/pkcs11/p11-kit-trust.dylib`, which then loads `/opt/homebrew/Cellar/libtasn1/4.21.0/lib/libtasn1.6.dylib`. Both are owned by the user (`omarfaruksazib:admin`), as is `/opt/homebrew/etc/pkcs11/modules/`. This happens for `--version` alone (the run `verify()` makes as root before every Connect and probe) and for every argv shape `args::build` emits; no `pkcs11:` URL is needed. So any process running as the user can replace that module (or drop a `.module` file naming its own dylib) and get code run as root on the next Connect: the exact user-to-root path §1 closes. The hash check passes (the module is not in the copy); `disable-library-validation` (ADR 0015) lets a release-adhoc build load it.
- Branch that let it through: G5 is a correct parsed check, but its allow-list row for `libp11-kit.0.dylib _dlopen` is too wide: its "target source" column is false (default path, no flag). Plan D9 says such a call site "stops the build … for a human ruling; it does not become a Known limit by default". T71 (`real_homebrew_openconnect_runs_hidden`) runs under `sandbox-exec` denying reads of `/opt/homebrew` and `/usr/local`, so the dlopen fails silently and the AC5 test passes while hiding the load.
- Class: a root openconnect run that maps code from outside the manifest without any flag the Helper passes (runtime loader whose target is a compiled-in user-writable default).
- Fixed looks like: a human ruling (D9 stop rule) and then no image outside the copy, `/usr/lib` and `/System` is loaded by the root openconnect for `--version`, the probe argv and a password / cookie Connect; plus a permanent test that runs the installed copy **without** a sandbox that hides the failure (e.g. `DYLD_PRINT_LIBRARIES=1`, asserting every loaded image path is under the copy root, `/usr/lib/` or `/System/`), for `--version` and a TLS handshake to a local test server. Then correct every doc line listed under "Where". Options for the ruling (not prescribed): run the root openconnect under a sandbox profile that denies `file-read*` / `file-map-executable` outside the copy and system paths; bundle a p11-kit configuration the bundled p11-kit actually reads (compiled-in paths make this hard); drop p11-kit / PKCS#11 from the bundled build (out of scope §3 "building from source" today).

| shape                                                                                                                  | result                                                                      |
| ---------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| installed copy `--version`, env `-i PATH=/usr/bin:/bin`                                                                | loads Homebrew `p11-kit-trust.dylib` + `libtasn1.6.dylib`                   |
| probe argv (`--non-inter --servercert=PROBE_PIN --external-browser=/usr/bin/false`), TLS to a local `openssl s_server` | loads both                                                                  |
| `--passwd-on-stdin --printcookie`, protocol anyconnect                                                                 | loads both                                                                  |
| same, protocol gp                                                                                                      | loads both                                                                  |
| `--cookie-on-stdin --non-inter`                                                                                        | loads both                                                                  |
| `--no-system-trust` added                                                                                              | loads both (not a fix)                                                      |
| `--authenticate` (the Agent's SSO shape, as the user)                                                                  | loads both (user-level, no escalation; listed for the fix's scope)          |
| same `--version` under T71's sandbox (deny `/opt/homebrew`, `/usr/local`)                                              | exit 0, `OpenConnect version v9.21`: the load fails silently, so T71 passes |

Probe (needs permanent test), from the worktree root:

```sh
W=$(mktemp -d /tmp/ocui031s.XXXX); mkdir -p $W/root/Library/PrivilegedHelperTools
target/debug/helper --install-openconnect "$PWD/target/release/openconnect-bundle" --test-install-root $W/root
B=$W/root/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/bin/openconnect
/usr/bin/env -i PATH=/usr/bin:/bin DYLD_PRINT_LIBRARIES=1 "$B" --version </dev/null 2>&1 \
  | grep 'dyld\[' | grep -v "$W" | grep -v ' /usr/lib/\| /System/\|move loaded'
# prints: .../opt/homebrew/Cellar/p11-kit/0.26.6/lib/pkcs11/p11-kit-trust.dylib
#         .../opt/homebrew/Cellar/libtasn1/4.21.0/lib/libtasn1.6.dylib   (want: nothing)
```

### F2 — [wording] ADR 0014 says only install names change

- `docs/01-technical-specs/01-architecture/decisions/0014-ship-lgpl-openconnect-dynamically-linked.md:17`: old "(only install names rewritten to `@loader_path`)" → new "(only install names and load commands rewritten to `@loader_path`, and each file re-signed ad-hoc)". (`bundle-openconnect.sh` runs `codesign --force` on each file; `third-party-header.md:6-7` already says so.)

## Probes (new; none in the impl log ran the real Helper on the real bundle)

Install step (`target/debug/helper --install-openconnect <src> --test-install-root <tmp>`, real bundle tree):

| probe                                                                                                                                            | expected                                                                                 | result                                 |
| ------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------- | -------------------------------------- |
| baseline install; `shasum -a 256 -c manifest.sha256`                                                                                             | exit 0, 16 files; shasum ok; modes 0755 dirs/bin/etc, 0644 lib/manifest, owner euid:egid | as expected                            |
| reinstall                                                                                                                                        | exit 0, no `.new` / `.old` left                                                          | as expected                            |
| src `lib/evil.dylib` symlink → `/etc/hosts`                                                                                                      | 1                                                                                        | 1 `source file lib/evil.dylib refused` |
| src `lib/.hidden.dylib`, `lib/sub/`, `lib/libgmp 10.dylib`, `lib/x.DYLIB`                                                                        | 1                                                                                        | 1 each (not a dylib name)              |
| src root extra file; `bin/openconnect2`; `etc/vpnc-wrapper` missing                                                                              | 1                                                                                        | 1 each (layout)                        |
| src mode 0600; hard link (nlink 2); FIFO `lib/fifo.dylib` (no hang)                                                                              | 1                                                                                        | 1 each                                 |
| src `lib` a symlink to a valid dir                                                                                                               | 1                                                                                        | 1 `source directory lib refused`       |
| src `bin/openconnect` 04755                                                                                                                      | installed as 0755                                                                        | 0755 (setuid not carried)              |
| src quarantine xattr                                                                                                                             | not carried                                                                              | only `com.apple.provenance` (OS-added) |
| dest `<id>` a symlink to a dir / a file; `PrivilegedHelperTools` a symlink                                                                       | 1, target untouched                                                                      | 1 each, target empty                   |
| dest `openconnect` a symlink                                                                                                                     | 1                                                                                        | 1                                      |
| dest leftover `openconnect.new` symlink to a dir; `.old` dir holding a symlink out                                                               | removed, target untouched                                                                | exit 0, `elsewhere/keep` kept          |
| CLI: relative src; non-root without test root; with `--socket` / `--test-openconnect-dir` / `--test-killswitch-dir`; test root alone; flag twice | 2                                                                                        | 2 each                                 |
| CLI: src with trailing `/`, with `..`                                                                                                            | —                                                                                        | exit 0 (note N2)                       |

Copy check through the full app (real debug Helper, `--test-openconnect-dir` on an installed copy of the real bundle, one `ProbeFingerprint` per shape; owner = test user):

| shape                                                                                                                            | reply / log                                                                      |
| -------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| baseline valid copy                                                                                                              | real openconnect ran: `ProbeFailed{Network}` (127.0.0.1:1)                       |
| byte flipped in `bin/openconnect`, `lib/libgnutls.30.dylib`, `etc/vpnc-script`, `etc/vpnc-wrapper`; byte appended to vpnc-script | `Refused{OpenconnectUnavailable{CopyInvalid}}`, `area=file reason=hash_mismatch` |
| extra `lib/evil.dylib`, `etc/extra`, root `.DS_Store`, `lib/sub/`, case-variant `lib/LIBGMP.10.dylib`                            | CopyInvalid, `dir unlisted`                                                      |
| lib file → symlink to identical bytes                                                                                            | CopyInvalid, `file file_symlink`                                                 |
| `lib` dir → symlink to identical dir                                                                                             | CopyInvalid, `dir dir_open`                                                      |
| listed dylib missing                                                                                                             | CopyInvalid, `file file_missing`                                                 |
| dylib 0755 / 0664; binary 0775 / 04755; wrapper 0700                                                                             | CopyInvalid, `file file_mode`                                                    |
| manifest 0664                                                                                                                    | CopyInvalid, `manifest manifest_mode`                                            |
| `lib/` 0775; copy root 0757                                                                                                      | CopyInvalid, `dir_writable` / `chain_writable`                                   |
| hard link to a dylib / to the manifest                                                                                           | CopyInvalid, `file_links` / `manifest_links`                                     |
| ACL on dylib (allow write; deny-only delete), on `bin/`, on manifest                                                             | CopyInvalid, `file_acl` / `dir_acl` / `manifest_acl`                             |
| manifest CRLF; `lib/../bin/openconnect` path                                                                                     | CopyInvalid, `manifest_malformed`                                                |
| manifest line removed, file kept                                                                                                 | CopyInvalid, `dir unlisted`                                                      |
| FIFO in place of a dylib                                                                                                         | CopyInvalid, `file file_kind`                                                    |
| manifest rewritten consistently by the expected owner                                                                            | passes (by design: in production the owner is root; the hash binds)              |

Production chain on this Mac: `/`, `/Library` root:wheel 0755, `/Library/PrivilegedHelperTools` root:wheel 01755, no ACLs (`ls -led`): passes the chain rule.

Load graph / imports (`packaging/lib.sh` `check_load_graph` / `check_imports` on the real tree and test-defined Mach-Os):

| shape                                                                                                                                                                                          | result                                                |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| baseline graph, imports                                                                                                                                                                        | 0, 0                                                  |
| `LC_RPATH` added (absolute, `@loader_path`); `LC_DYLD_ENVIRONMENT` (cc `-dyld_env`)                                                                                                            | refused                                               |
| dep → `/opt/homebrew/lib`, `/usr/local/lib`, `@executable_path/..`, `@rpath/…`, missing lib, `/usr/lib/../../tmp`, `/usr/lib//x`, `/System/./x`, `/usr/libx/…`, `@loader_path/../lib/../lib/x` | refused each                                          |
| dylib id → `/tmp/…`                                                                                                                                                                            | refused                                               |
| test-defined dylib importing `_dlopen` / `_execve` (as libopenconnect) / `_NSCreateObjectFileImageFromFile` / `_system`+`_popen` / `_execvp`+`_vfork`                                          | refused each                                          |
| `_dlopen` importer named `libp11-kit.0.dylib`                                                                                                                                                  | passes (by-name allow-list, as designed)              |
| `_vfork` importer named `libp11-kit.0.dylib`                                                                                                                                                   | refused                                               |
| `lib/.hidden.dylib` importing `_dlopen`                                                                                                                                                        | passes `check_imports` (glob skips dotfiles; note N1) |

Release artefacts (from T83, built 21:36 after d424731): `codesign --verify --strict --deep` exit 0; `bin/openconnect` entitlements exactly `disable-library-validation`; dylib and script flags `adhoc,runtime`; `check-release.sh adhoc --app` → `check-release: ok` with the arch and minos 26.0 warnings (H1 a); THIRD-PARTY.md one row per file with version, licence, source.

AC5 probe: installed copy `--version` under T71's sandbox (deny `/opt/homebrew`, `/usr/local`) → `OpenConnect version v9.21`; `DYLD_PRINT_LIBRARIES` shows the 13 bundled dylibs load from the copy. Without the sandbox: F1.

State matrix (security_sensitive): Connect / probe × copy state. The probe column is the table above (34 shapes, real Helper). Connect shares `verify()`; its rows are T30/T31 (not run, quick). Concurrency: T20 (two checks at a barrier; read) — not run (quick).

## Checks

| check           | result                                                                                                                                                                                                                                                                                                                  |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| a ACs           | AC1, AC2, AC3, AC6 met (tests named, probes above). AC4 shapes all refused (probes); but the AC4 guard ("what the root Helper runs") is broken by F1. AC5 test T71 masks F1.                                                                                                                                            |
| a2 Test table   | complete against §6, §8, §8b, §9b, §13 (names checked); T71 asserts under a sandbox that hides F1                                                                                                                                                                                                                       |
| b §13           | every line has a test or N/A; ≥ 10 probes in the matrix (10 rows + mine)                                                                                                                                                                                                                                                |
| c Out of scope  | untouched (no signature checks, no source build, no 029 installer)                                                                                                                                                                                                                                                      |
| d invariants    | Helper command set: no command added (reply reason only); VPN credentials: no new secret path; security baseline: new entry point `--install-openconnect` is root-only (exit 2 otherwise), input validated (absolute path, closed layout); log lines carry labels only (T23). F1 breaks NFR-SEC-003's openconnect part. |
| e provisioning  | install reads destination state (`fstatat NOFOLLOW`) before writing; probes above                                                                                                                                                                                                                                       |
| f spec          | names (Helper, Tunnel, Server fingerprint) kept; `CopyInvalid` / `CopyCheckTimeout` as §4c; NFR-SEC-003 broken by F1                                                                                                                                                                                                    |
| g standards     | no new `unwrap`/`expect`/`unsafe` outside tests in the new modules; `#[allow]` has a reason; deps from workspace (`sha2`)                                                                                                                                                                                               |
| h security      | `make security`: exit 2 only on KF-017 (gitleaks all-refs scan of 2542320, not an ancestor of HEAD: `git merge-base --is-ancestor` → 1); `gitleaks git --log-opts=origin/dev..HEAD` → no leaks (29 commits). F1 is a real issue → FAIL.                                                                                 |
| i docs / claims | claims list walked against the impl log's `line \| cleared by`; broken by probe: README.md:85, app.md:125, threat-model.md:50 and :64, ADR 0015:18, third-party-header.md:3-4, task §1 and KL7/KL16 (all F1); ADR 0014:17 (F2)                                                                                          |
| k tags          | F1 normal (security guard); F2 `[wording]`                                                                                                                                                                                                                                                                              |

## Non-blocking notes

- N1 accept: `check_imports` / `check_load_graph` iterate `lib/*`, which skips dotfiles. Not a bypass end to end: `check_bundled_openconnect` still fails such a file (no THIRD-PARTY row, `find` includes dotfiles), and the install step and the copy check both refuse a non-`LibName`. Could iterate with `find` for symmetry (defer: next touch of lib.sh).
- N2 accept: the install source path is opened by path with `O_NOFOLLOW` on the last component only; a trailing `/` or a `..` component is accepted, so a symlinked source root is followed through a trailing slash. The source is trusted by design (Known limit 14) and only world-readable single-link regular files are read; `helper-install.sh` refuses a symlink.
- N3 pending human decisions H1–H6 unchanged (H5: CA file and gnutls config read from user-writable Homebrew paths, data not code).

## Commands run

| command                                                                                                                                                                                                         | exit                      |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| `git fetch origin`; `git status --short`; `git diff --stat origin/dev...HEAD`; `git diff origin/dev...HEAD -- <files>`; `git log`; `git rev-list --count HEAD..origin/dev` (0)                                  | 0                         |
| `node scripts/test-evidence.mjs check --app app --task-doc <031 doc>`                                                                                                                                           | 1 (`reuse: no`)           |
| `make tools-up`                                                                                                                                                                                                 | 0                         |
| `make x CMD="cargo build -p helper --locked"` (debug Helper for probes; not a test run)                                                                                                                         | 0                         |
| `bash /tmp/ocui031-probe/install_probe.sh <helper> target/release/openconnect-bundle`                                                                                                                           | 0                         |
| `python3 -I /tmp/ocui031-probe/check_probe.py <helper> <bundle>` (two runs; first stopped at cleanup after 28 rows by my own deny-ACL row, rest rerun with `SKIP=28`)                                           | 1 / 0 (rows all recorded) |
| `bash /tmp/ocui031-probe/graph_probe.sh <repo> <bundle>`                                                                                                                                                        | 0                         |
| `sandbox-exec … openconnect --version`; `env -i … DYLD_PRINT_LIBRARIES=1 openconnect` (`--version`, probe argv, password, cookie, gp, `--no-system-trust`, `--authenticate`) against a local `openssl s_server` | 0                         |
| `strings -a` of bundled libp11-kit / libgnutls; `ls -led` of chain and Homebrew paths; `nm -u`, `otool -l` of the bundle                                                                                        | 0                         |
| `codesign --verify --strict --deep` and `codesign -d` on the T83 app; `bash packaging/check-release.sh adhoc --app …`                                                                                           | 0 / 0                     |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                  | 0                         |
| `gitleaks git --log-opts=origin/dev..HEAD .`; `git merge-base --is-ancestor 2542320 HEAD`                                                                                                                       | 0 / 1                     |
