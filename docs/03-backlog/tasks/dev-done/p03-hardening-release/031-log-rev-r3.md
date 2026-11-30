verdict: FAIL
mode: scoped
pass_sha: 92b0e43

# 031 — review, round 3 (scoped)

run: quick · branch `task/031-bundle-openconnect-and-its-libraries-in-the-signed-app-verified-before-use` at 92b0e43 · base `origin/dev`

Full gate not run, by policy; scoped to the diff via test-related. Not run: preflight, test-related: run level quick. Scope: round-2 F1 class (path guard, detector) and F2 (install-mode flags), the 22 new `keep` rows, and the orchestrator-requested `cargo nextest run -p helper --lib tunnel::`.

Not reviewed: anything outside that scope (rest of the task as reviewed in r2 at 067d19e).

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## Tests run (orchestrator request)

| command                                                                     | result                                                                                                                                                                                                                                                                                                                                                                                         |
| --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `make x CMD="cargo build --workspace --all-targets"`                        | 0                                                                                                                                                                                                                                                                                                                                                                                              |
| `make x CMD="cargo nextest run -p helper --lib tunnel::"` (load 7.8 / 12.7) | 72/72 pass (1 slow: `each_failure_line_sets_the_exit_reason` 37.6 s, KF-007). The four tunnel failures in impl r3 (load 58) do not reproduce, `ten_concurrent_probes_one_runs` included (3.0 s). `tunnel/` is unchanged since r2. One thing to know: since task 031, every `FakeDir` test runs the copy check, which hashes and has a 5 s bound, so tests take longer under load. See note N1. |

## Round-2 findings re-checked

| finding                         | status                                                                                                                                                                                                                            |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r2 F1 `system_path` `/System/*` | fixed: `SEALED_PREFIXES` = `/usr/lib/`, `/System/Library/Frameworks/`, component charset. Load-graph probes below. Permanent tests: T60b `check_load_graph_refuses_data_volume_dependency`, T61 rows, T72/T74/T82 rows (present). |
| r2 F1 detector, four shapes     | fixed: each now refused (probes below). The `/.vol` sibling still gets through (F1 below).                                                                                                                                        |
| r2 F2 install-mode flags        | fixed: `install_mode_conflict` loops over clap's own argument table (`get_arguments()`). Default refuses (T44b). Probes below.                                                                                                    |

## Findings

### F1: `WRITABLE_ROOTS` has no `/.vol`, so a compiled-in volfs path (`/.vol/<fsid>/<inode>`, which reaches any Data-volume file, user-writable ones included) passes G9 when it is not at the start of a string (security, blocking, same class as r2 F1 / r1 F1, needs permanent test)

- Where: `packaging/lib.sh:461-465` `WRITABLE_ROOTS`, used by `path_strings` rule (d) and `writable_root`. The claim at `lib.sh:459-462` is "Roots of locations a process running as the user can write … (closed list)". The plan's KL18 says none exists outside the list, but `/.vol` is one.
- Reproduced: `echo hi > /private/tmp/f; cat /.vol/$(stat -f %d /private/tmp/f)/$(stat -f %i /private/tmp/f)` prints `hi`, so `/.vol` reaches a user-written file by inode. A test-defined `lib/libgmp.10.dylib` with cstring `module: /.vol/16777233/130372979` passes `check_paths` (exit 0). So does a `__TEXT,__const` array `x=/.vol/1/2`. A string that starts with `/.vol/…` is refused (rule (a)/(b), no row). `check_load_graph` refuses a `/.vol/…` load command.
- Branch that let it through: detection. The string matches neither (a) nor (b) and holds no `WRITABLE_ROOTS` entry, so it is never presented to the row lookup.
- Fixed: add `/.vol` to `WRITABLE_ROOTS` and say so in the comment. Add T74 rows: cstring `module: /.vol/1/2`, const `x=/.vol/1/2`, `__TEXT,__text` `/.vol/1/2` → each exit 1. It is cheap to also add `/.nofollow` and `/.resolve` (both are already caught today when followed by a listed root).

| shape                                      | result                    |
| ------------------------------------------ | ------------------------- |
| cstring `module: /.vol/16777233/130372979` | exit 0 (bypass)           |
| const `x=/.vol/1/2`                        | exit 0 (bypass)           |
| cstring `/.vol/16777233/130372979`         | exit 1 (refused, no row)  |
| `LC_LOAD_DYLIB /.vol/16777233/1`           | `check_load_graph` exit 1 |
| cstring `/.nofollow/Users/Shared/x`        | exit 1                    |
| cstring `/Network/x/y`                     | exit 1                    |
| cstring `/dev/fd/3`                        | exit 1                    |
| cstring `/TMP/x` (case)                    | exit 1                    |

### F2: [wording] two comment and doc claims are wider than the probes support

- `docs/03-backlog/tasks/p03-hardening-release/031-bundle-…-verified-before-use.md:164` (KL18), and `docs/01-technical-specs/05-security/threat-model.md:55`: old "UTF-16 text" → new "UTF-16 or UTF-32 (`wchar_t`) text". A wide literal `L"/Users/Shared/x"` (4-byte `wchar_t` on macOS) passes `check_paths` with exit 0. The code is as KL18 intends.
- `packaging/lib.sh:351-352`: old "no firmlink, mount point or Data-volume directory is under either (/usr/share/firmlinks)." → new "no firmlink (/usr/share/firmlinks) and no user-writable directory is under either; two kinds of symlink lead off the system volume: /usr/lib/cron → /private/var/at (root and daemon owned) and some /System/Library/Frameworks/*.framework → /System/Volumes/Preboot/Cryptexes/OS (sealed cryptex)." Probe: `LC_LOAD_DYLIB /usr/lib/cron/libevil.dylib` passes `check_load_graph` (exit 0) and dyld resolves it into `/private/var/at`. Nothing there can be written by the user (`jobs`, `spool` daemon 0755; `tabs`, `tmp` root 0700), so the threat line holds.

## Probes

Load graph, `check_load_graph` run under bash (test-defined libgmp linking a libevil at each install name):

| `LC_LOAD_DYLIB`                                                          | result                                        |
| ------------------------------------------------------------------------ | --------------------------------------------- |
| `/System/Volumes/Data/private/tmp/…/libevil.dylib` (r2 probe)            | exit 1 `(outside the bundle)`                 |
| `/System/Library/Caches/libevil.dylib` (firmlink)                        | exit 1                                        |
| `/System/Library/PrivateFrameworks/X.framework/X`                        | exit 1 (KL21)                                 |
| `/System/Library/Frameworks/../../../tmp/libevil.dylib`                  | exit 1                                        |
| `/.vol/16777233/1`                                                       | exit 1                                        |
| `/usr/lib/cron/libevil.dylib`                                            | exit 0 (root/daemon-owned target; F2 wording) |
| `/System/Library/Frameworks/WebKit.framework/WebKit` (→ Preboot cryptex) | exit 0 (sealed)                               |

G9 `check_paths` (test-defined tree, bash):

| shape                                                                                                                                                                      | result                                                                                                                                                                                |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| cstrings `/System/Volumes/Data/opt/homebrew/etc/pkcs11/modules`, `…/Users/Shared/evil.module`, `…/private/tmp/x`                                                           | exit 1 each, `not in bundled-paths.txt`                                                                                                                                               |
| cstring `module: /tmp/x/evil.dylib`, cstring `file:///Users/Shared/evil.dylib`, const `/Library/Application Support/x/evil.dylib`, const `/Users/Shared/a:/Users/Shared/b` | exit 1 each                                                                                                                                                                           |
| `~/t` in libgmp (the keep row is libgnutls's)                                                                                                                              | exit 1                                                                                                                                                                                |
| `~/t` in libgnutls (keep row)                                                                                                                                              | exit 0 (exact match)                                                                                                                                                                  |
| `~/t/evil.dylib` in libgnutls                                                                                                                                              | exit 1                                                                                                                                                                                |
| `/.vol` shapes, wide literal                                                                                                                                               | F1, F2                                                                                                                                                                                |
| shipped tree `target/release/openconnect-bundle`                                                                                                                           | `check_paths` 0, `check_load_graph` 0, `check_imports` 0; `--version` under `DYLD_PRINT_LIBRARIES` with Helper env loads nothing outside the tree, `/usr/lib/` and `/System/Library/` |

Install mode (`target/debug/helper --install-openconnect <bundle> --test-install-root <tmp>` plus the flag):

| extra                                                                                                                 | exit                      |
| --------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| `--test-mach-service a.b`, `--test-peer-requirement x`, `--test-version-deadline-secs 5`                              | 2 each                    |
| `--log-level=info`, `--allowed-uid 501`, `--read-timeout-ms 100`, `--socket /tmp/x.sock`                              | 2 each                    |
| `--test-openconnect-dir /tmp`, `--test-killswitch-dir /tmp`                                                           | 2 each                    |
| `--install-openconnect` twice; `--log-level info --log-level warn`; a flag before `--install-openconnect`; `-- extra` | 2 each                    |
| `--install-openconnect=<src> --test-install-root=<root>` (equals form)                                                | 0 (installed)             |
| `RUST_LOG=debug` in env                                                                                               | 0 (env ignored by design) |

## The 22 new `keep` rows

Matches are exact (`path_template_match` with no `<brew>` or `<v>` token = string equality) and per file. No row lets a user-writable path through:

- The `/x`-style rows (`/l/n`, `/1`, `//`, `/K`, `/c8(g`, `/{`, `/`, `/ `) are one or two components on the sealed root volume. Nobody, root included, can create them.
- The rows holding `~/` (`~/`, `~/t`, `%%@%~/`, `R~/`, `Y~/`, `l~/`, the `__ustring` run) are not expanded by `open()`. As relative paths from the Helper's cwd `/` they land on the sealed volume. Of the bundled libraries only p11-kit does `~/` expansion, and none of these rows is a p11-kit row.
- `Can't open ~/.stokenrc file` is a message; r2 accepted it.
- A longer string that contains a row's text is refused (the `~/t/evil.dylib` probe).

## Checks (changed lines)

| check | result                                                                                                                   |
| ----- | ------------------------------------------------------------------------------------------------------------------------ |
| a     | AC4 guard holds except for F1's shape                                                                                    |
| b     | r2 F1 permanent tests present (T60b, T61, T72, T74, T82); r2 F2 rows in T44 / T44b / integration; F1 here needs T74 rows |
| d     | Validate at the boundary (Helper CLI): F2 of r2 closed                                                                   |
| e     | N/A, no provisioning in the diff                                                                                         |
| i     | `claims-scan` exit 0. `lib.sh:351-352`, `:459-462`, KL18 / threat-model "UTF-16": F1, F2                                 |

## Non-blocking notes

- N1 defer (Bug task via create-task): the three `tunnel::tests` failures at load 58 besides KF-007 (`ten_concurrent_probes_one_runs`, `spawn_failure_is_spawn_failed_and_idle`, `shutdown_during_probe`) do not reproduce here (72/72). Measure how long `FakeDir`'s copy check takes under load: the 5 s `CopyCheckTimeout` bound now runs in every tunnel test, and a concurrency test should not depend on host load (flag: wait).
- N2 accept: `/private/tmp/ocui-r3c` (created 23:39, not by this review) is left in `/tmp`.

## Commands run

| command                                                                                                                                                                                                                                      | exit            |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| `git pull`; `git log`; `git diff --stat 067d19e HEAD`; `git diff 067d19e HEAD -- packaging/lib.sh packaging/bundled-paths.txt crates/helper/src/cli.rs crates/helper/src/main.rs`; `git diff origin/dev...HEAD -- crates/helper/src/tunnel/` | 0               |
| `node scripts/test-evidence.mjs check --app app --task-doc <031 doc>` (r2 run; tree unchanged in app code since)                                                                                                                             | 1 (`reuse: no`) |
| `make tools-up`                                                                                                                                                                                                                              | 0               |
| `make x CMD="cargo build --workspace --all-targets"`                                                                                                                                                                                         | 0               |
| `make x CMD="cargo nextest run -p helper --lib tunnel::"`                                                                                                                                                                                    | 0 (72/72)       |
| `cc` test-defined dylibs + `bash -c '. packaging/lib.sh; check_paths …'` (19 shapes)                                                                                                                                                         | as tables       |
| `cc` + `install_name_tool` + `bash -c '. packaging/lib.sh; check_load_graph …'` (8 shapes)                                                                                                                                                   | as table        |
| `/.vol/<fsid>/<inode>` read of a user file                                                                                                                                                                                                   | 0               |
| `ls -l` `/usr/lib/cron`, `/private/var/at`; symlink scan of `/usr/lib`, `/System/Library/Frameworks`                                                                                                                                         | 0               |
| `check_paths` / `check_load_graph` / `check_imports` on the shipped tree; `DYLD_PRINT_LIBRARIES` `--version`                                                                                                                                 | 0               |
| `target/debug/helper --install-openconnect …` (16 flag shapes)                                                                                                                                                                               | as table        |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                               | 0               |
