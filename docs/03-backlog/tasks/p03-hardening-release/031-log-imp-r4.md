# 031 — implementation log, round 4

run: quick · mode: fix · size: full · approach: change · inputs: 031-log-rev-r3.md (F1; F2 applied in ed4f676), human ruling 2026-12-01 (option A, allow-list absolute paths), plan _Fix Round 4_

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `git pull --ff-only` | 0 (up to date) | 6af881e |
| probes P6 / P7 (every run holding a `/` in every section of `target/release/openconnect-bundle`; P6 claim per run) | 0: 2772 runs, 2623 P6, 98 P7 | 6af881e |
| red probe: old `check_paths` on cstring `module: /.vol/16777233/130372979`, const `x=/.vol/1/2`, `__TEXT,__text` `/.vol/1/2` | 0, 0, 0 (bypass) | 6af881e + uncommitted tests |
| red run: `cargo nextest run -p helper --test openconnect_bundle -E 'test(bundled_paths_rows_and_tokens) \| test(bundle_openconnect_compiled_in_paths) \| test(bundled_paths_rows_are_justified)'` | 100 (3/3 fail) | e85bde1 + uncommitted tests |
| `bash -n packaging/{lib.sh,check-release.sh,bundle-openconnect.sh}` | 0 | 594a345 |
| `make x CMD="cargo fmt --all --check && cargo clippy -p helper -p agent --all-targets --all-features --locked -- -D warnings && cargo build --workspace --all-targets && cargo nextest run -p helper --test openconnect_bundle --run-ignored all --no-fail-fast -j 4 && cargo nextest run -p helper --lib cli::"` | 0: 20/20 (T71 35 s, T72, T74, T84, T60b, T61, T73) ; cli 13/13 | d19ac6d |
| `make x CMD="cargo nextest run -p agent --test release_check --no-fail-fast -j 2"` | 0 (30/30, T82 with the volfs row) | d19ac6d |
| T83 `make release-adhoc` (fresh bundle step from Homebrew) | 0; `check-release: ok` ×2, warnings only (archs, minos 26.0) | d19ac6d |
| `make security` | 0 (`all scanners passed`; first run at 594a345: gitleaks 3 × private-key on gnutls self-test EC keys in P6 rows, semgrep args-os at `cli.rs:195` from round 3) | d19ac6d |
| limit probes (KL18): const `/tmp\x01evil` in libopenconnect; `L"/Users/Shared/x"`; const `/Users/Sh\x01ared/x` | 0 (keep row `/tmp`), 0 (UTF-32: runs `/` pass by the `/` row), 1 (both runs refused) | d19ac6d |
| `node scripts/merge-recheck.mjs --pre-review` | 0 `continue` (dev +2, docs only) | d19ac6d |
| `node scripts/claims-scan.mjs` | 0 | d19ac6d |

Files edited: `packaging/lib.sh`, `packaging/bundled-paths.txt`, `packaging/bundle-openconnect.sh`, `packaging/check-release.sh`, `.gitleaks.toml`, `crates/helper/src/cli.rs` (nosemgrep comment), `crates/helper/tests/openconnect_bundle.rs`, `crates/agent/tests/release_check.rs`, `docs/01-technical-specs/05-security/threat-model.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `031-log-plan.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related: run level quick | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r3 F1 `/.vol` | detector presents a string to the row lookup only for shapes it knows (root deny-list) | every root entry (`ls -a /`: `.vol`, `.nofollow`, `.resolve`, `.file`, the firmlinks); case; text before the `/`; non-printable byte before; code, const, cstring, data sections; relative word before `/`; sealed prefix mid-run; `/System/ocui-none/x` | rule replaced: every run holding a `/` is a path string; passes only whole-run sealed or by a `keep` row; default `*)` refuses. T74 ×14 new rows (3 review shapes, `\x01`, 3 test-defined default-arm rows, `/ocui1` const, `/TMP/x`, `/.NOFOLLOW/x`, `/.resolve/1/2` in code, `module: /usr/lib/…`, `/System/ocui-none/x`, `/USR/LIB/…`), T72 ×3 (2 review shapes, `/ocui1` const now refused), T82 ×1; `WRITABLE_ROOTS`, `writable_root`, rules (a)-(d) removed (`git grep` clean outside the backlog) |
| two `system_path` definitions | drift between load graph and G9 | `system_path` callers: `check_load_graph`, `path_classify` | one awk function `SEALED_AWK` used by both; T74 `system_path` ×18, T60b, T61 unchanged and pass |
| row lookup at 2776 rows | bash loop per string (would be minutes) | `path_kind` callers: `patch_paths`, `check_paths` | `path_classify` (awk, rows read once, first match wins); T74 token rows unchanged and pass |
| `make security` | secret scanner on committed binary text | every P6/P7 row (gitleaks over the file) | 3 gnutls self-test EC keys allow-listed by an anchored regex in `.gitleaks.toml`; semgrep args-os on round 3's `parse_checked` (argv[0] decides nothing) annotated |

## Notes

| item | detail |
| --- | --- |
| approach (change) | closed list plus stated limits (human ruling A): `NEUTRAL_PATH`, `SEALED_PREFIXES` via `system_path`, `keep` rows; default refuses |
| guard default branch | `lib.sh check_paths` `*) echo "$rel: compiled-in path $s is not in bundled-paths.txt"`; `path_classify` prints `none` when no row matches; test: T74 `/ocui-test-defined-r4/x`, `a/ocui-test-defined-r4`, `x=/ocui-test-defined-r4` (no list names them) → exit 1 |
| sealed exemption | whole run only (narrower than "starts with"): `module: /usr/lib/libz.1.dylib` needs a row (T74); no shipped run needs mid-run |
| `keep` row count (asked by the ruling) | 2776 rows (was 55): 2623 P6 (generated; reason `P6 <sections>`; claim checked by T84 on this Mac), 98 P7 (hand reasons: 64 printf formats — 5 build a path at run time, KL18; 5 `__FILE__` names; 2 `/dev/crypto` messages; 27 table / instruction runs naming `/` or nothing from cwd `/`). This is the smallest the rule allows: one row per distinct (file, run) that is not whole-run sealed |
| for the human (option B, not built) | the P6 claim as the gate instead of P6 rows would leave ~153 rows; it is an existence check on `/` at check time, so not option A's "unknown path refused by default" |
| KL18 accuracy | a path split by a non-printable byte is seen in both runs (probe: `/Users/Sh\x01ared/x` refused twice); unseen is what follows a run that passes (`/tmp\x01evil` by libopenconnect's `/tmp` row) |
| N1 (review r3) | not touched (tunnel tests, deferred by the review) |
| hostile-reviewer top 3 | (1) a `keep` row followed by non-printable bytes (`/tmp\x01evil`) → probed, KL18; (2) wide text `L"…"` → probed, KL18; (3) a P6 row hiding a path → T84 checks the P6 claim on every P6 row |

Claims list (sentences this round added or changed):

| line | cleared by |
| --- | --- |
| `lib.sh` header (G9 functions), `SEALED_AWK` comment, `system_path` | T74 `system_path` rows, T60b, T61 |
| `lib.sh` `macho_sections`, `path_strings` (every section with bytes, every run with a `/`) | T74 code / const / cstring / `\x01` rows, T72 data row |
| `lib.sh` `path_classify` (kinds, first row wins, tokens) | T74 token rows, `unknown kind`, `comment row`, `row of another file` |
| `lib.sh` `check_paths`, `patch_paths` | T74 default-arm rows, `patch row left in place`, patch rows; T73 |
| `bundled-paths.txt` header (rule, P6 claim, P7) | T84, T83, T72, T74 |
| `bundle-openconnect.sh:39-41`, `check-release.sh:31-34` | T72, T82, T83 |
| `threat-model.md:50-57`, Elevation row; `app.md:139-143` | T72, T74, T82, T71; limit probes above |
| `.gitleaks.toml` header and regex | `make security` exit 0 |
| `cli.rs` `parse_checked` comment | `main.rs` is the only caller; T44 |

Task doc rows (orchestrator-owned; exact old → new):

| where | old | new |
| --- | --- | --- |
| §1 (line 31) | "…, accepts as system dependencies only `/usr/lib/` and `/System/Library/Frameworks/`, and refuses any other compiled-in string that names a user-writable root (Known limit 18) unless a `keep` row of `packaging/bundled-paths.txt` names it; …" | "…, accepts as system dependencies only `/usr/lib/` and `/System/Library/Frameworks/`, and refuses every other run holding a `/` in any section of a bundled Mach-O unless, as a whole, it is `/System/ocui-none` or under those two prefixes, or a `keep` row of `packaging/bundled-paths.txt` names it (Known limit 18); …" |
| §2 (line 43) | "… fails when any other compiled-in path string of a bundled Mach-O is not a `keep` row of its file, except, when it holds no user-writable root, `/System/ocui-none` and paths under `/usr/lib/` or `/System/Library/Frameworks/` (rounds 2-3, human rulings; Known limit 18)." | "… fails when any other run holding a `/` in any section of a bundled Mach-O (split at bytes outside 0x20-0x7e) is not a `keep` row of its file and not, as a whole, `/System/ocui-none` or a path under `/usr/lib/` or `/System/Library/Frameworks/` (rounds 2-4, human rulings; Known limit 18)." |
| §8 KL18 (line 164) | "18. G9 reads every section … refuses a run containing a user-writable root (`lib.sh WRITABLE_ROOTS`, …) unless a `keep` row of its file names it. Not seen: …, a root split by a non-printable byte, a user-writable location outside `WRITABLE_ROOTS`, and, outside code sections only, root-free paths of one component outside a cstring section (code sections: root-free paths are not read). A `keep` row lets its string pass anywhere in its file. T71 …" | "18. G9 reads every section of each bundled Mach-O that holds file bytes, code included, as single-byte text split at each byte outside 0x20-0x7e; every run holding a `/` must be, as a whole, `/System/ocui-none` or a `system_path`, or a `keep` row of its file. Not seen: a path built at run time (`getenv(\"HOME\")` + a suffix, printf formats such as `/dev/%s`, `%s/%s`), UTF-16 or UTF-32 (`wchar_t`) text, the bytes after a run that passes (`/tmp\\x01evil` passes by libopenconnect's `/tmp` row), bytes outside sections (header and load commands, which `check_load_graph` reads; padding; `__LINKEDIT`), a relative path without a `/`. A `keep` row lets its string pass anywhere in its file. T71 (loaded images, planted modules) is the runtime backstop on the build Mac." |
| §8 KL22 (line 168) | "22. The `keep` rows for runs of table and instruction bytes (Fix Round 3 probe P5) belong to these bottle builds; another build may hold other such runs and fail the bundle step until rows are added (fails closed)." | "22. The `keep` rows of Fix Round 3 P5 and Fix Round 4 P6 / P7 (2776 rows) belong to these bottle builds; another build holds other runs and fails the bundle step until rows are added (fails closed); a new `P6` row must meet the P6 claim (T84)." |
| §8b (line 186) | "- a compiled-in string of a bundled Mach-O holding a user-writable root without a `keep` row, a root-free path string outside `/System/ocui-none`, `/usr/lib/`, `/System/Library/Frameworks/` and its `keep` rows, a dependency outside the copy and those two prefixes, or a `patch` string left in place (T60b, T61, T72, T74, T82);" | "- a run holding a `/` in any section of a bundled Mach-O that is not a `keep` row of its file and not, as a whole, `/System/ocui-none`, a path under `/usr/lib/` or `/System/Library/Frameworks/` (volfs `/.vol/…` after a prefix, in a const array or in code included); a dependency outside the copy and those two prefixes; or a `patch` string left in place (T60b, T61, T72, T74, T82, T84);" |
