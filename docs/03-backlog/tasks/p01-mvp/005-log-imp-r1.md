# 005 — implementation log, round 1

run: quick · mode: build · plan review: passed `005-log-rev-r1-plan2.md` · code commit b6812a0

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | b6812a0 |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p helper -p ocui-test-support --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core -p helper -p ocui-test-support -E 'test(/openconnect/) \| binary(install_script) \| package(ocui-test-support)' && cargo test --doc -p helper -p ocui-core"` (54 tests passed; 3 doctest groups ok, incl. the `Verified` `compile_fail`) | 0 | b6812a0 (clean tree) |
| `node scripts/claims-scan.mjs` | 0 | b6812a0 |

| files edited |
| --- |
| `crates/core/src/openconnect/{mod,paths,args,version,pin}.rs` (new), `crates/core/src/lib.rs`, `crates/core/Cargo.toml` |
| `crates/helper/src/platform/openconnect.rs`, `crates/helper/src/platform/openconnect_tests.rs` (new), `crates/helper/src/platform/mod.rs`, `crates/helper/src/lib.rs` |
| `crates/test-support/src/lib.rs`, `crates/test-support/Cargo.toml` |
| `packaging/helper-install.sh`, `crates/helper/tests/install_script.rs` |
| `Makefile` (help text), `README.md`, `docs/01-technical-specs/07-coding-standards/app.md` |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| T26–T28 | N/A rows: structural (T26), no UI (T27), root-only QA step (T28, task §11) |
| red runs before green | tests and code were written in the same step per module; no separate failing run was recorded |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| argv token builder (`valued`) | value joined to its flag as one token | `grep -rn "Command::new\|process::Command" crates/*/src` → only `platform/openconnect.rs` (`--version`, fixed argv) | T1, T6 |
| pinned-file owner/mode check | lstat-based ownership guard | `server/socket_dir.rs` (002, checks owner + symlink of the socket dir; mode is fixed, not refused) — different invariant, unchanged | T9–T12 |
| root resolving a program via `PATH` | `PATH` lookup under sudo | `helper-install.sh`: new calls use absolute paths (`/bin/realpath`, `/usr/bin/mktemp`, `/bin/cp`, `/bin/rm`, `/usr/bin/env`, `/usr/bin/head`, `/usr/bin/wc`, `/bin/sleep`); 002's `cp`/`chmod`/`mv`/`plutil`/`launchctl`/`chown` unchanged | Known limit 7 (follow-up Bug) |
| first-line version rule | Rust/bash duplicated parser | one shared table `OPENCONNECT_VERSION_SHAPES` + flood rows | T8, T21 (all 21 rows incl. `\r` and `\xff`, plus 6 flood rows) |

## Notes

| item | detail |
| --- | --- |
| claims: `README.md:78` (install refuses, exit 2, before any install path changes) | cleared by T20 (`install_refuses_missing_or_wrong_openconnect`: snapshot, launchctl, chown, stage dir per row, with and without `--dry-run`) |
| claims: `README.md:81` (the Helper runs only the pinned copy) | cleared by construction: `Verified` private fields + `verify()` reads `paths::OPENCONNECT` (T17 doctest, `production_verify_reads_the_pinned_paths`); 006 must spawn through it |
| claims: `app.md:108` (Helper runs openconnect only from the root-owned copies) | same as above; spawning is 006 |
| deviation (narrower) | `VerifyError` `Display` carries the file label and reason only (no uid/mode numbers); an `lstat` error other than not-found is `Pin { reason: Stat }` without the `io::ErrorKind`; a parent `lstat` error is `ParentNotDirectory` |
| deviation (T11) | the hard-linked user file with another required owner is reported against `openconnect` at both paths (the openconnect copy is checked first and fails the same owner rule); `vpnc_script_refusal_is_reported_against_it` proves the vpnc-script is checked and named once openconnect passes; the vpnc-script owner row is in the pure table (T9) |
| deviation (T20) | "openconnect dir with a space" is refused by the allow-list (`is not a Homebrew install`), before `valid_abs_path` |
| deviation (T21) | the `\r` and invalid-UTF-8 rows run in bash too (fake prints a data file with `cat`), so the parity covers the whole table |
| deviation (T15) | grandchild death checked by its pid file + `kill(pid, 0)` polling (2 s), not `pgrep -g` |
| known limit for the orchestrator | `run_version` sends `killpg(SIGKILL)` to the child's pgid after it has been reaped on the success path; when the group is already empty and its id reused within that window, another group gets the signal. Window: microseconds after `try_wait`; not reproduced. Candidate §8 row or 006 follow-up (reap with `WNOWAIT` first) |
| hostile-reviewer top 3 probed | (1) flood / no-newline / 4095–4097 → T14, T21 pass; (2) a `PATH` entry ahead of Homebrew, MacPorts, relative entry, symlink outside `Cellar/openconnect/` → T20 pass; (3) grandchild holding stdout after the parent exits → `exited_parent_with_a_child_holding_stdout_times_out` (added) pass |
| tests added beyond the plan | `exited_parent_with_a_child_holding_stdout_times_out`, `reason_labels`, `production_verify_reads_the_pinned_paths`, `vpnc_script_refusal_is_reported_against_it`, `uninstall_handles_odd_shapes_at_the_pinned_copies`, `pin::tests::labels`, `version::tests::deadline_and_cap`, `--version` killed by a signal → `VersionExit` (in T14) |
| test duration | `install_refuses_missing_or_wrong_openconnect` ~36 s and `version_rule_matches_core` ~35 s on this host: each row runs the whole script (two 5 s timeout rows; new-file exec cost on macOS) |
