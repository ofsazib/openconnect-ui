verdict: FAIL
mode: normal
pass_sha: 067d19e3b21ec7520734742875c0339a0a40b19c

# 031 — review, round 2 (normal)

run: quick · branch `task/031-bundle-openconnect-and-its-libraries-in-the-signed-app-verified-before-use` at 067d19e · base `origin/dev` (0 commits behind)

Full gate not run, by policy; scoped to the diff via test-related. Run level quick: the reviewer runs no tests and no test-related; the implementer's _Commands run_ rows (031-log-imp-r2.md, final runs on merged HEAD 7e97572; later commits are task logs only) are the test evidence. My probes drove the real bundled tree, the debug Helper and `packaging/lib.sh` directly.

Not run: preflight, test-related: run level quick.

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests and 4.2

| what                                                        | result                                                                                                                                                                                    |
| ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| round-2 tests T71 (rewritten), T72, T73, T74, T82 rows, T83 | not run (quick); present in the tree (`openconnect_bundle.rs:982, 1157, 1277, 1663`, `release_check.rs:2009-2054`); evidence: impl r2 62/62 incl. T71 at 7e97572, red check of T71 logged |
| test-related                                                | not run (quick)                                                                                                                                                                           |

## Round-1 findings re-checked

| finding                                                                          | status                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| r1 F1 / r1-sec F1 (bundled p11-kit loads user-writable Homebrew modules as root) | fixed for the shipped tree: bundled `libp11-kit` holds `/System/ocui-none` 6 times and no `<brew>/etc/pkcs11` string; gnutls `pkcs11.conf` patched; under the Helper's env with `DYLD_PRINT_LIBRARIES`, `--version`, a gp probe argv and an anyconnect password argv load 13 images from the tree and nothing outside the tree, `/usr/lib/`, `/System/`, while Homebrew's own openconnect (control) still loads `p11-kit-trust.dylib` from the module dir that exists on this Mac. `/System/ocui-none` absent, `mkdir` → Operation not permitted, not a firmlink. Permanent test T71 exists. But the guard closing the class app-wide has a too-wide allow-list entry: F1 below (same class as r1 F1). |
| r1 F2 [wording] ADR 0014                                                         | fixed (ADR 0014:16-19)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

## Findings (most severe first)

### F1 — `system_path` allows `/System/Volumes/Data/…` (the user-writable Data volume), so G9 and the load-graph guard pass compiled-in paths and load commands into `/tmp`, `/Users/Shared`, `/opt/homebrew`; and the path detector misses embedded paths outside Known limit 18 (security, blocking, same class as r1 F1, needs permanent test)

- Where: `packaging/lib.sh:349-359` (`system_path`: any `/System/*` with clean components), used by `check_paths` (`lib.sh` `if system_path "$s"; then continue; fi`, before any row lookup), `check_load_graph` (round-1 guard) and `bundle-openconnect.sh:196` (a dep under `/System/` is kept, not bundled). Detector: `lib.sh:472-487` `path_strings` rules (a)-(c).
- What: `/System/Volumes/Data` is the Data volume (firmlinks `/private`, `/Users`, `/opt`, `/usr/local`): `/System/Volumes/Data/private/tmp` and `/System/Volumes/Data/Users/Shared` are 1777, `/System/Volumes/Data/opt/homebrew/etc/pkcs11/modules` is owned by the user. A test-defined `libp11-kit.0.dylib` holding `/System/Volumes/Data/opt/homebrew/etc/pkcs11/modules` (the exact F1 module dir) passes `check_paths` (exit 0): the string is detected, then `system_path` waves it through before the `patch` row is consulted. A test-defined `lib/libgmp.10.dylib` with `LC_LOAD_DYLIB /System/Volumes/Data/private/tmp/…/libevil.dylib` passes `check_load_graph` (exit 0) and the tree's `bin/openconnect`, run with `env -i PATH=/usr/bin:/bin`, runs libevil's constructor (marker written). The Helper's hash check cannot see it (the dylib is outside the copy). So the claims "maps code only from the copy, `/usr/lib` and `/System`" (task §1), "every compiled-in path string is under /usr/lib/ or /System/ or a keep row" (`check-release.sh:31`), "neutralises or refuses every compiled-in path outside `/usr/lib/`, `/System/`" (`threat-model.md` Elevation row, `app.md:134-138`) rest on an allow-list that includes user-writable directories.
- Detector misses (G9 default never reached; not in Known limit 18's list): a cstring with a path after a prefix (`module: /tmp/x/evil.dylib`, `file:///Users/Shared/evil.dylib`); a `__TEXT,__const` array with a space (`/Library/Application Support/x/evil.dylib`) or a `:`-joined list (`/Users/Shared/a:/Users/Shared/b`). Each passes `check_paths` with exit 0. The shipped tree has none of these today (`strings` scan: only the message `Can't open ~/.stokenrc file`), so this half is the guard's claim over an open set.
- Branch that let it through: `system_path`'s `/System/*` arm (allow-list entry too wide); for the misses, `path_strings` not recognising the string (fail-open detection).
- Class: a bundled Mach-O naming, as a compiled-in path or load command, a location a process running as the user can write, accepted by the bundle-time guards (r1 F1's class).
- Fixed looks like: `system_path` refuses `/System/Volumes/` (better: allows only sealed-volume prefixes, so any firmlinked or Data-volume path is refused), applied to G9, the load graph and the bundle step's "system" split; rows in T60/T61 (load command) and T72/T82 (string) for `/System/Volumes/Data/private/tmp/x`, `/System/Volumes/Data/Users/Shared/x`, `/System/Volumes/Data/opt/homebrew/etc/pkcs11/modules`. For the detector: refuse any printable run, in any section, that contains a user-writable root (`~/`, `/tmp`, `/private/`, `/var/`, `/Users/`, `/Library/`, `/opt/`, `/usr/local`, `/System/Volumes/`, `/Volumes/`) anywhere in it unless a `keep` row matches, with test rows for the four shapes above; or, if that is not wanted, a human ruling that adds them to Known limit 18 and narrows the claims above to "path strings that start with `/` or `~/`".

| shape                                                                                     | result                                                           |
| ----------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| cstring `/System/Volumes/Data/opt/homebrew/etc/pkcs11/modules` in `libp11-kit.0.dylib`    | `check_paths` exit 0 (bypass)                                    |
| cstring `/System/Volumes/Data/Users/Shared/evil.module` in `libgnutls.30.dylib`           | exit 0 (bypass)                                                  |
| cstring `/System/Volumes/Data/private/tmp/x` in `libintl.8.dylib`                         | exit 0 (bypass)                                                  |
| `LC_LOAD_DYLIB /System/Volumes/Data/private/tmp/…/libevil.dylib` in `lib/libgmp.10.dylib` | `check_load_graph` exit 0; constructor ran (bypass)              |
| cstring `module: /tmp/x/evil.dylib`                                                       | not detected, exit 0                                             |
| cstring `file:///Users/Shared/evil.dylib`                                                 | not detected, exit 0                                             |
| `__TEXT,__const` `/Library/Application Support/x/evil.dylib`                              | not detected, exit 0                                             |
| `__TEXT,__const` `/Users/Shared/a:/Users/Shared/b`                                        | not detected, exit 0                                             |
| real shipped tree, `/System/ocui-none`                                                    | absent, cannot be created, not in `/usr/share/firmlinks` (holds) |

Probe (needs permanent test), test-defined tree:

```sh
W=$(mktemp -d /private/tmp/ocui-r2.XXXX); mkdir -p $W/tree/bin $W/tree/lib $W/dep
printf "#include <stdio.h>\n__attribute__((constructor)) static void c(void){FILE*f=fopen(\"%s/MARKER\",\"a\");if(f)fclose(f);}\nint evil(void){return 1;}\n" "$W" > $W/evil.c
cc -dynamiclib -install_name /System/Volumes/Data$W/dep/libevil.dylib -o $W/dep/libevil.dylib $W/evil.c
printf 'int evil(void); int g(void){return evil();}\n' > $W/g.c
cc -dynamiclib -install_name @loader_path/libgmp.10.dylib -o $W/tree/lib/libgmp.10.dylib $W/g.c $W/dep/libevil.dylib
printf 'int g(void); int main(void){return g()-1;}\n' > $W/m.c
cc -o $W/tree/bin/openconnect $W/m.c $W/tree/lib/libgmp.10.dylib
install_name_tool -change @loader_path/libgmp.10.dylib @loader_path/../lib/libgmp.10.dylib $W/tree/bin/openconnect; codesign -f -s - $W/tree/bin/openconnect
bash -c '. packaging/lib.sh; check_load_graph "$1"; echo exit $?' _ $W/tree     # want: exit 1 naming /System/Volumes/Data/…
# check_paths: a lib/libp11-kit.0.dylib with const char *a="/System/Volumes/Data/opt/homebrew/etc/pkcs11/modules"  → want exit 1
```

### F2 — the merge left `--install-openconnect` accepting 030.01's debug flags (and `--test-version-deadline-secs`), which it then ignores; `cli.rs:32` says it conflicts with every daemon flag (low, blocking: lines changed by the merge 230d605)

- Where: `crates/helper/src/cli.rs:44-48` `conflicts_with_all = ["socket", "allowed_uid", "read_timeout_ms", "log_level"]`; `cli.rs:101-113` (`test_mach_service`, `test_peer_requirement`, merged from 030.01), `cli.rs:84-92` (`test_version_deadline_secs`).
- How: `target/debug/helper --install-openconnect <bundle> --test-install-root <tmp> --test-mach-service a.b` → exit 0 `openconnect copy installed (16 files)`; same with `--test-peer-requirement 'identifier "x"'` and with `--test-version-deadline-secs 5` → exit 0; `--socket` → exit 2 (as designed).
- Fixed: add the three to the install flag's conflicts (or `conflicts_with = "install_openconnect"` on each, as `test_openconnect_dir` / `test_killswitch_dir` have) and rows in T44 `install_flag_parse_debug_rows`. Debug builds only, nothing started; Validate at the boundary for the Helper CLI.

| shape                                             | result            |
| ------------------------------------------------- | ----------------- |
| `--test-mach-service a.b`                         | exit 0, ignored   |
| `--test-peer-requirement 'identifier "x"'`        | exit 0, ignored   |
| `--test-version-deadline-secs 5`                  | exit 0, ignored   |
| `--socket /tmp/x.sock`                            | exit 2 (refused)  |
| `--test-openconnect-dir`, `--test-killswitch-dir` | exit 2 (T44 rows) |

## Probes (new)

| probe                                                                                                                                                                                                                                                       | result                                                                                                                                  |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| bundled tree under the Helper's tunnel env (`PATH=/usr/bin:/bin:/usr/sbin:/sbin STDBUF1=L LC_ALL=C`, cwd `/`), `DYLD_PRINT_LIBRARIES`: `--version`; gp probe argv with `--servercert` + `--external-browser=/usr/bin/false`; anyconnect `--passwd-on-stdin` | no image outside the tree, `/usr/lib/`, `/System/`; 13 tree images each                                                                 |
| control: Homebrew `openconnect --version`, same env                                                                                                                                                                                                         | loads `pkcs11/p11-kit-trust.dylib` (plant path live)                                                                                    |
| `strings` of bundled `libp11-kit` / `libgnutls`                                                                                                                                                                                                             | `/System/ocui-none` ×6 / ×1; no `<brew>/etc/pkcs11`, `pkcs11.conf`                                                                      |
| `nm -u` loader / exec imports of the tree                                                                                                                                                                                                                   | exactly the `bundled-imports.txt` rows                                                                                                  |
| embedded writable-root strings in the shipped tree                                                                                                                                                                                                          | only openconnect's message `Can't open ~/.stokenrc file`; libstoken reads `$HOME/.stokenrc` only when HOME is set (Helper env has none) |
| planted constructor module in `<brew>/etc/pkcs11/modules`                                                                                                                                                                                                   | not run: the permission classifier denied writing into Homebrew; T71 does it (evidence)                                                 |
| `--install-openconnect` + debug flags                                                                                                                                                                                                                       | F2                                                                                                                                      |
| merge 230d605 resolutions: `.gitleaks.toml`, `cli.rs`, `platform/mod.rs` (`forbid(unsafe_code)` on `copy_check`, `copy_install`), test-support `Cargo.toml`, README, threat-model, app.md, known-failures                                                   | consistent with both sides except F2                                                                                                    |

## Checks

| check                  | result                                                                                                                                                                                                |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| a ACs                  | AC1-AC6 as round 1 (tests named, evidence); AC4's guard holds for the shipped tree, but G9/load-graph accept Data-volume paths (F1)                                                                   |
| a2 / b Test table, §13 | r1 F1 permanent test = T71 (no sandbox, planted modules, DYLD_PRINT_LIBRARIES); r1 sibling-table rows covered by T71's protocol and argv runs; Class sweep present in impl r2; F1 here needs new rows |
| c Out of scope         | untouched                                                                                                                                                                                             |
| d invariants           | Helper command set unchanged; no new secret path; F2 touches Validate at the boundary (debug CLI)                                                                                                     |
| f spec                 | NFR-SEC-003 claim weakened by F1                                                                                                                                                                      |
| g standards            | `bash -n`, clippy, fmt in impl evidence                                                                                                                                                               |
| h security             | `make security` exit 0 at 7e97572 (impl evidence; later commits are task logs); F1 is a security guard bypass → FAIL                                                                                  |
| i claims               | `claims-scan` exit 0; broken by F1: task §1, `check-release.sh:31`, threat-model Elevation row, `app.md:134-138` (paths under `/System/`)                                                             |
| k tags                 | F1 security guard; F2 normal (code fix)                                                                                                                                                               |

## Non-blocking notes

- accept: `keep` rows `/bin/sh`, `/usr/bin/open`, `/usr/bin/ntlm_auth`: SIP-protected, not writable by the user or root; already ruled in `bundled-imports.txt` (2026-11-30); G9's threat line is user-writable locations. Human nod still recorded as pending by the orchestrator (flag: guard).
- accept: `.gitleaks.toml` `^libtomcrypt\.1\.dylib$` with `regexTarget = "secret"`: whole-secret exact match of a library file name, no wider than the one false positive.
- accept: libstoken `~/.stokenrc` (data, read only with HOME set; the Helper sets none).
- note: impl r2 reports `release_check` timeouts only under host load; pass serially (evidence); not a code race.

## Commands run

| command                                                                                                                                                                                                                          | exit                                          |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------- |
| `git fetch origin`; `git pull`; `git status`; `git log`; `git diff --stat origin/dev...HEAD`; `git diff 80e2f01 HEAD -- packaging/…`; `git show --cc 230d605 -- <conflicted files>`; `git rev-list --count HEAD..origin/dev` (0) | 0                                             |
| `node scripts/test-evidence.mjs check --app app --task-doc <031 doc>`                                                                                                                                                            | 1 (`reuse: no`)                               |
| `env -i … DYLD_PRINT_LIBRARIES=1 target/release/openconnect-bundle/bin/openconnect` (`--version`, gp probe argv, anyconnect password argv); Homebrew control                                                                     | 0                                             |
| `strings -a`, `nm -u` on the bundled tree                                                                                                                                                                                        | 0                                             |
| planted Homebrew module probe                                                                                                                                                                                                    | denied by the permission classifier (not run) |
| `ls -ld` Data-volume paths; `/usr/share/firmlinks`; `mkdir /System/ocui-none`                                                                                                                                                    | 0 / 0 / 1 (Operation not permitted)           |
| `cc` test-defined dylibs + `bash -c '. packaging/lib.sh; check_paths …'`                                                                                                                                                         | 0 (F1 bypass)                                 |
| `cc` + `install_name_tool` + `check_load_graph` + run of the test tree                                                                                                                                                           | 0, constructor ran (F1 bypass)                |
| `target/debug/helper --install-openconnect … --test-install-root … --test-mach-service / --test-peer-requirement / --test-version-deadline-secs / --socket`                                                                      | 0 / 0 / 0 / 2                                 |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                   | 0                                             |
