# 031 — implementation log, round 3

run: quick · mode: fix · size: full · approach: change · inputs: 031-log-rev-r2.md (F1, F2), human ruling 2026-11-30 (guard default refuses), plan _Fix Round 3_

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `git pull --rebase` | 0 (up to date) | 6ec96b9 |
| probes P1-P5 (`/usr/share/firmlinks`, `mount`, symlinks, `macho_commands` / `file_path_strings` of the shipped tree, root scan incl. code sections) | 0 | 6ec96b9 |
| red run: `cargo nextest run -p helper --test openconnect_bundle -E 'test(check_load_graph_refuses_data_volume_dependency) \| test(bundle_openconnect_refuses_outside_paths) \| test(bundle_openconnect_compiled_in_paths) \| test(bundled_paths_rows_and_tokens) \| test(install_cli_exit_codes)'` | 100 (5/5 fail: `check_load_graph` exit 0; `module: /tmp/x/evil.dylib` exit 0; `--test-mach-service` reached `source layout refused`; `/System/Volumes/Data<tmp>` bundled; `/System/Library/x` passed) | 36e3580 + uncommitted tests |
| `bash -n packaging/{lib.sh,bundle-openconnect.sh,check-release.sh}` | 0 | 571780d |
| `make x CMD="cargo fmt --all --check && cargo clippy -p helper -p agent --all-targets --all-features --locked -- -D warnings"` | 0 | 571780d |
| `make x CMD="cargo build --workspace --all-targets && cargo nextest run -p helper --test openconnect_bundle --test install_script --test signature --test vpnc_wrapper --run-ignored all --no-fail-fast -j 2"` | 2: 61/63 pass incl. T71 (28.6 s), T60b, T61, T72, T74, T44; 2 TIMEOUT `vpnc_wrapper` (`refused_dns_env_never_runs_vpnc_script`, `refused_env_never_runs_vpnc_script`) at load 31 | 571780d |
| `make x CMD="cargo nextest run -p helper --test vpnc_wrapper -j 1"` | 0 (11/11) | 571780d |
| `make x CMD="cargo nextest run -p helper --lib"` | 100 at load 58: 206/210; `tunnel::tests` `ten_concurrent_probes_one_runs`, `spawn_failure_is_spawn_failed_and_idle`, `shutdown_during_probe` FAIL, `each_failure_line_sets_the_exit_reason` TIMEOUT; cli 13/13 pass | 571780d |
| `make x CMD="cargo nextest run -p helper --lib -j 1 -E '<the four tunnel tests>'"` | 0 (4/4) at load 20-47 | 571780d |
| `make x CMD="cargo nextest run -p agent --test release_check --no-fail-fast -j 2"` | 0 (30/30 incl. T82 ×3 new) | 571780d |
| T83 `make release-adhoc` | 0; `check-release: ok` ×2 (app, DMG), warnings only (archs, minos 26.0) | 571780d |
| `check_paths` / `check_load_graph` on `target/release/openconnect-bundle` (after T83) | 0 / 0 | 571780d |
| `node scripts/merge-recheck.mjs --pre-review` | 0 `continue` (dev +2, docs only) | 571780d |
| `node scripts/claims-scan.mjs` | 0 | 571780d |

Files edited: `packaging/lib.sh`, `packaging/bundle-openconnect.sh`, `packaging/check-release.sh`, `packaging/bundled-paths.txt`, `crates/helper/src/cli.rs`, `crates/helper/src/main.rs`, `crates/helper/tests/openconnect_bundle.rs`, `crates/agent/tests/release_check.rs`, `docs/01-technical-specs/05-security/threat-model.md`, `docs/01-technical-specs/07-coding-standards/app.md`, ADR 0015, `031-log-plan.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related, test baseline | run level quick |
| `make test` (full workspace, coverage; evidence report) | run level quick: targeted runs of every changed test file, as round 2; the reviewer cannot reuse a report (`reuse: no`) |
| shellcheck / shfmt | not installed on this host, not part of `make check`; `bash -n` only |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F1 `system_path` `/System/*` | allow-list entry wider than the sealed system volume | every caller of `system_path` (`git grep`): `check_load_graph`, `check_paths`, `bundle-openconnect.sh` dep split; every firmlink of `/usr/share/firmlinks` and mount under `/System/Volumes` (P1); absolute symlinks under the two prefixes (P2); letter case; `:` / space in a component | `SEALED_PREFIXES` closed list + component charset; T60b (review probe), T61 ×5, T72 ×4, T74 `system_path` ×18, T82 ×3 |
| F1 detector misses | fail-open detection (a run skipped or a shape unrecognised) | the four review shapes; a non-printable byte inside a run (old code skipped the whole run); letter case; code sections (old code skipped them); UTF-16 (`__ustring` read as bytes; UTF-16 text itself: KL18) | split at every non-printable byte; `WRITABLE_ROOTS` substring rule in every section incl. code; root-holding strings pass only by a `keep` row; T72 ×4, T74 ×15 (incl. `\x01` prefix, `x=/USERS/…`, `__TEXT,__text`) |
| F1 doc claims | sentence wider than the code | `git grep` `/usr/lib.*/System`, `` /System/` ``, `under /System/` over repo (excl. backlog) | `check-release.sh:31`, `bundle-openconnect.sh:18,38`, `bundled-paths.txt` header, `lib.sh` headers, threat-model ×3, `app.md`, ADR 0015, T71 docstring + assertion (`/System/Library/`); task doc rows below |
| F2 install flag accepts ignored flags | a flag list that is not closed (explicit `conflicts_with_all`) | every argument of `Cli::command()` (13 in debug, `flag_set_is_closed`); `parse` callers (`main.rs` only; tests use `try_parse_from` for daemon rows) | `INSTALL_MODE_FLAGS` + `install_mode_conflict` over `get_arguments()`; T44 unit ×9, T44b (test-defined `Command`), T44 integration ×4 |

## Notes

| item | detail |
| --- | --- |
| approach (change) | F1: closed lists (sealed prefixes; writable roots, default refuses) plus stated limits (KL18); F2: closed list over clap's own argument table |
| guard default branches | `system_path`: `[ "$ok" = 0 ] \|\| return 1` and the component test (T74 `/System/ocui-test-defined/x/y` → 1); `check_paths` `else` arm `not in bundled-paths.txt` (T74 `ocui-test-defined /private/ocui` → 1); `install_mode_conflict` `Some(flag) => Err(ArgumentConflict)` (T44b `--ocui-test-defined`) |
| red before fix | T60b, T61, T72, T74, T44 integration all failed at 36e3580 + tests; output in _Commands run_. T44 unit rows and T44b need the new API to compile (red = compile error); the same argv were exit 0 in the review's probe |
| new `keep` rows (P5) | openconnect `Can't open ~/.stokenrc file` (message; reviewer accepted); 21 runs of table / instruction bytes (each between non-printable bytes; hex context logged in the round) |
| `conflicts_with` on `--test-openconnect-dir` / `--test-killswitch-dir` | kept (same answer, clap's own message); `conflicts_with_all` on the install flag removed |
| tunnel lib-test failures | only under host load 58 (another worktree); `tunnel/` untouched this round (round-3 diff: cli.rs, main.rs, packaging, tests); all four pass serially; round 2 had 209/209. Flagged for the orchestrator: `ten_concurrent_probes_one_runs` is a concurrency test, so reported here, not called a flake |
| hostile-reviewer top 3 | (1) path text in a code section → now read for roots (T74 row), rule (b) not (T74 row, KL18); (2) root split by a non-printable byte, UTF-16 → KL18; (3) a `keep` row lets the same string pass anywhere in its file → KL18 |

Claims list (sentences this round added or changed):

| line | cleared by |
| --- | --- |
| `lib.sh` `SEALED_PREFIXES` comment, `system_path` header | P1, P2; T74 `system_path` rows |
| `lib.sh` `WRITABLE_ROOTS` comment, `writable_root` | P1; T74 rows (case, anywhere) |
| `lib.sh` `macho_sections`, `path_strings` (a)-(d), code included | T74 rows (`__TEXT,__text`, `\x01`), T72 rows (const, cstring) |
| `lib.sh` `check_paths` header | T74 rows (keep passes root string; `/System/ocui-none`, `/usr/lib/…` pass; `/System/Library/Frameworks/…` text refused without row) |
| `bundle-openconnect.sh:18`, `:38-40` | T61 rows, T72 rows |
| `check-release.sh:31-33` | T82 rows |
| `bundled-paths.txt` header and P5 rows | `check_paths` on the shipped tree exit 0; T83 |
| `threat-model.md` copy-install bullet, Elevation row | T60b, T61, T72, T74, T82, T71 (images under copy, `/usr/lib/`, `/System/Library/`) |
| `app.md` openconnect bullet | T72, T74, T82 |
| ADR 0015:20 | T61 |
| `cli.rs` `Cli` doc, `INSTALL_MODE_FLAGS`, `install_mode_conflict`, `parse_checked` | T44, T44b |

Task doc rows (orchestrator-owned; exact old → new):

| where | old | new |
| --- | --- | --- |
| §1 (line 31) | "… and that openconnect maps code only from the copy, `/usr/lib` and `/System`: the bundle step overwrites … with `/System/ocui-none` and refuses any other compiled-in path outside `packaging/bundled-paths.txt`; …" | "… and that openconnect maps code only from the copy, `/usr/lib/` and `/System/Library/`: the bundle step overwrites … with `/System/ocui-none`, accepts as system dependencies only `/usr/lib/` and `/System/Library/Frameworks/`, and refuses any other compiled-in string that names a user-writable root (Known limit 18) unless a `keep` row of `packaging/bundled-paths.txt` names it; …" |
| §2 (lines 37-38) | "system = `/usr/lib` and `/System`" | "system = `/usr/lib/` and `/System/Library/Frameworks/` (sealed system volume; round 3)" |
| §2 (line 44) | "… fails when any other compiled-in path string of a bundled Mach-O is outside `/usr/lib/`, `/System/` and that file's `keep` rows (round 2, human ruling; Known limit 18)." | "… fails when any other compiled-in path string of a bundled Mach-O is not a `keep` row of its file, except, when it holds no user-writable root, `/System/ocui-none` and paths under `/usr/lib/` or `/System/Library/Frameworks/` (rounds 2-3, human rulings; Known limit 18)." |
| §8 KL18 (line 165) | "18. G9 sees compiled-in strings only: a path built at run time (format strings such as `/dev/%s`), in UTF-16, single-component outside a cstring section, or with non-ASCII bytes is not checked; T71 (loaded images, planted module) is the runtime backstop on the build Mac." | "18. G9 reads every section of each bundled Mach-O that holds file bytes as single-byte text split at each non-printable byte, and refuses a run containing a user-writable root (`lib.sh WRITABLE_ROOTS`, any letter case, anywhere, code sections included) unless a `keep` row of its file names it. Not seen: a path built at run time (`getenv(\"HOME\")` + a suffix, format strings such as `/dev/%s`), UTF-16 text, a root split by a non-printable byte, a user-writable location outside `WRITABLE_ROOTS`, and, outside code sections only, root-free paths of one component outside a cstring section (code sections: root-free paths are not read). A `keep` row lets its string pass anywhere in its file. T71 (loaded images, planted modules) is the runtime backstop on the build Mac." |
| §8 new KL21 | — | "21. `system_path` allows only `/usr/lib/` and `/System/Library/Frameworks/`: a Homebrew dylib linking another system location fails the bundle step until the list grows (fails closed)." |
| §8 new KL22 | — | "22. The `keep` rows for runs of table and instruction bytes (Fix Round 3 probe P5) belong to these bottle builds; another build may hold other such runs and fail the bundle step until rows are added (fails closed)." |
| §8b (line 185) | "- a compiled-in path string of a bundled Mach-O outside `/usr/lib/`, `/System/` and its `keep` rows, or a `patch` string left in place (T72, T74, T82)." | "- a compiled-in string of a bundled Mach-O holding a user-writable root without a `keep` row, a root-free path string outside `/System/ocui-none`, `/usr/lib/`, `/System/Library/Frameworks/` and its `keep` rows, a dependency outside the copy and those two prefixes, or a `patch` string left in place (T60b, T61, T72, T74, T82)." |
| §8b new bullet | — | "- `--install-openconnect` with any flag but `--test-install-root` (exit 2; T44, T44b)." |
