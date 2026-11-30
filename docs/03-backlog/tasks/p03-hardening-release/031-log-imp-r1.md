# 031 — implementation log, round 1

run: quick · mode: build · plan review: passed (031-log-rev-r1-plan-b2.md) · first spawn: blocked (D9 / N1); resumed below after the rulings

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `git pull --rebase origin task/031-…` | 0 | f5b53eb |
| `curl -sSfL -o oc.tgz https://www.infradead.org/openconnect/download/openconnect-9.21.tar.gz` (own temp dir; sha256 `5b32369467db6e5f317aa1ed12cfcbb81ed00bdbc765450b6bfcbdc300944a58`, the Homebrew formula's URL) | 0 | f5b53eb |
| `grep -n "execl\|execv\|posix_spawn\|system(\|popen" *.c` and `sed -n` of each hit's caller | 0 | f5b53eb |
| `strings -a …/libopenconnect.5.dylib \| grep /usr/bin/open` (Homebrew build) | 0 | f5b53eb |
| files edited: this log only | — | — |

## Not run

| what | why |
| --- | --- |
| every Test table row, the build, `make security`, T83 | stopped before code by N1: two exec call sites need a human ruling (Notes) |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| hpke.c:71 spawns a compiled-in default program on a server-chosen trigger | root openconnect exec whose target is not only from a flag `args::build` never emits | every `exec*`/`posix_spawn`/`system`/`popen` call in openconnect 9.21 `*.c` (table below) | not fixed: ruling needed |

## Notes

Exec call sites in openconnect 9.21 (`libopenconnect.5.dylib`, P11), as N1 asks:

| file:line | target source | flag |
| --- | --- | --- |
| `script.c:680` `execl("/bin/sh", "/bin/sh", "-c", script)` | `vpninfo->vpnc_script` = `--script` | `--script`: emitted by `args::build`, always the constant `paths::VPNC_WRAPPER` (pinned, in the manifest) — passes D9 |
| `tun.c:492` `execl("/bin/sh", …, vpninfo->vpnc_script)` | `--script` value, path only taken with `--script-tun` | `--script-tun`: never emitted — passes |
| `auth.c:1351` `execv(csd_argv[0], …)` | `--csd-wrapper`, else a server-downloaded CSD binary, which `auth.c:1183` refuses unless `--csd-user` was given | `--csd-wrapper` / `--csd-user`: never emitted — passes |
| `auth-juniper.c:240` `execl(vpninfo->csd_wrapper, …)` | `--csd-wrapper` | never emitted — passes |
| `gpst.c:1047` `execv(hip_argv[0], …)` | `--csd-wrapper` (`gpst.c:921` returns without it) | never emitted — passes |
| `hpke.c:71` `posix_spawn(vpninfo->external_browser, [browser, sso_login])` | `--external-browser`, **else the compile-time default `DEFAULT_EXTERNAL_BROWSER` (`library.c:99-100`), `/usr/bin/open` in Homebrew's build (string present in the bottle)**; reached from `library.c:1867` when the **server's** auth reply sets `sso-v2-browser-mode` = `external` (`auth.c:449`); argv[1] = the server-chosen login URL | **not only from a flag: STOP (N1)**. The Helper's password run (no `--non-inter`) can reach it, so a malicious or compromised gateway can make the root openconnect run `/usr/bin/open <server URL>` as root |
| `ntlm.c:210` `execv("/usr/bin/ntlm_auth", …)` | a constant system path (SIP-protected `/usr/bin`, absent on stock macOS); reached on NTLM proxy or HTTP auth (`try_http_auth` is on by default, `library.c`) | **not from a flag: needs a ruling (N1)**; the target is root-owned and absent, so no user-writable code runs |

Options for the human ruling (orchestrator):

| site | option | effect |
| --- | --- | --- |
| hpke.c:71 | (a) `args::build` always emits a constant `--external-browser=/usr/bin/false` for the Helper's runs (like `--script=`); D9 row: target = that constant | a server-forced external SSO spawns `/usr/bin/false`, root runs nothing else; test: argv contains it for every `AuthInput` |
| hpke.c:71 | (b) accept `/usr/bin/open` as root with a server URL as a Known limit | rejected by N1 (no Known limit) unless the human rules otherwise |
| hpke.c:71 | (c) refuse the Connect when the gateway asks for external SSO (parse openconnect's "Spawning external browser" line) | after the spawn; too late |
| ntlm.c:210 | (a) allow-list with target source "constant SIP-protected `/usr/bin/ntlm_auth`" | no user-writable code; still a root exec of a fixed system program on a server's NTLM challenge |

Recommended: hpke.c:71 → (a) (a small change to `args::build`, task 005's argv; core tests T-argv); ntlm.c:210 → (a). Either is a scope change to the plan (D9 rows and an `args.rs` row) and needs the ruling before the build continues.

## Round 1 build (resumed after the human rulings)

run: quick · mode: build · plan review: passed (031-log-rev-r1-plan-b2.md) · rulings: hpke.c:71 pinned, ntlm.c:210 allow-listed (031-log-orch.md 20:43)

### Commands run

| command | exit | SHA |
| --- | --- | --- |
| `git commit` plan D9 / args / KL17 / Doc fixes row 29 (rulings) | 0 | 17e40f8 |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --no-default-features --locked && bash scripts/check-x86.sh && cargo nextest run --workspace --no-fail-fast -j 3 -E '<core openconnect::, ipc::, tunnel; helper (all); test-support (all); agent sso, probe, reconnect, menu_flow, release_check, bundle_check>' && cargo nextest run --workspace -E 'binary(openconnect_bundle) & test(real_homebrew)' --run-ignored only && node --test scripts/tests/app-make.test.mjs"` (final run, clean tree) | 0 | 54755ed |
| T83 `make release-adhoc` (bundle with Homebrew openconnect 9.21, sign --adhoc, precheck `check-release.sh adhoc --app`, DMG, `check-release.sh adhoc <dmg>`): `check-release: ok` twice, warnings only (archs arm64 vs arm64 x86_64; bundled files need macOS 26.0 vs 13.0, H1 default a); DMG `target/release/bundle/OpenConnect-UI-0.1.0-adhoc.dmg` | 0 | ae755c1 + d424731 (tests only after it) |
| `make security` | 2 (gitleaks commits only: KF-017, pre-existing, not this diff; gitleaks working tree, cargo audit, cargo deny, osv-scanner, semgrep pass) | 54755ed |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | 99d763f |
| `node scripts/claims-scan.mjs` | 0 | 54755ed |
| files edited (code): `crates/core/src/openconnect/{copy.rs,copy_tests.rs,paths.rs,args.rs,mod.rs,pin.rs}`, `crates/core/src/ipc/{tunnel.rs,message.rs}`, `crates/core/src/tunnel.rs`, `crates/helper/src/platform/{copy_check.rs,copy_check_tests.rs,copy_install.rs,copy_install_tests.rs,openconnect.rs,openconnect_tests.rs,mod.rs}`, `crates/helper/src/{cli.rs,lib.rs,main.rs}`, `crates/helper/src/tunnel/{mod.rs,start.rs,tests.rs}`, `crates/helper/Cargo.toml`, `crates/helper/tests/{install_script.rs,tunnel_e2e.rs,openconnect_bundle.rs}`, `crates/test-support/{Cargo.toml,src/fake.rs,src/bin/fake-openconnect.rs}`, `crates/agent/src/platform/{sso.rs,sso_tests.rs}`, `crates/agent/src/runtime/{probe.rs,reconnect_tests.rs}`, `crates/agent/tests/{menu_flow.rs,release_check.rs,bundle_check.rs,support/packaging.rs}`, `Cargo.lock` | — | — |
| files edited (packaging, docs): `packaging/{bundle-openconnect.sh,bundled-imports.txt,bundled-licences.txt,third-party-header.md,openconnect.entitlements,lib.sh,bundle.sh,sign.sh,check-bundle.sh,check-release.sh,helper-install.sh}`, `Makefile`, `scripts/it.sh`, `scripts/tests/app-make.test.mjs`, `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/01-technical-specs/05-security/threat-model.md`, `decisions/0008-…md`, `decisions/0014-ship-lgpl-openconnect-dynamically-linked.md`, `decisions/0015-disable-library-validation-for-bundled-openconnect.md`, `031-log-plan.md` | — | — |

### Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| §11 QA (`brew uninstall openconnect`, `sudo` append a byte, pkcs11 module marker) | human-run QA (plan Test table N/A rows) |
| `make helper-install` as root on this Mac | human-run (sudo); its script is covered by `install_script.rs` under `--prefix` and the real debug Helper |
| `make security` → gitleaks (commits) | known (KF-017): a commit on `origin/task/030.01-…`, not this diff; the same scan fails at an `origin/dev` checkout (scratch worktree); row added to `docs/03-backlog/known-failures.md` |

### Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| hpke.c:71 external browser (ruling) | root openconnect exec whose target is not set by a flag `args::build` emits | every `exec*`/`posix_spawn`/`system`/`popen` site of openconnect 9.21 (table above); `nm -u` of every bundled Mach-O (P11, rerun: same imports) | `--external-browser=/usr/bin/false` in every argv (T8 `external_browser_pinned_for_every_auth_input`, e2e `valid_connect_through_the_socket` argv); allow-list rows in `packaging/bundled-imports.txt` (T66 table: listed pair passes, unlisted `_execve`/`_dlopen*`/`_posix_spawn`/`_system`/`_popen` refused, `$variant` suffix stripped) |
| root reads of a user-writable tree | fd-based read of a path the user can swap | install source walk (`copy_install.rs`), destination states, copy check (`copy_check.rs`), legacy removal and uninstall (`helper-install.sh`) | T41 (15 source shapes), T43 (9 destination states), T11–T17, T53 |
| ACL read by path after an fd open | path-based ACL read | `copy_check.rs` `has_acl` (only call site in the Helper since 031; `exacl` has no fd call) | safe by order: the parent passed the chain/dir rule first (module docs); rows `root ACL`, `etc ACL`, `file ACL`, `manifest ACL` in T15 |
| a check whose rule list has a default arm | default branch refuses | `check_file_meta` (`_ => FileKind`), `check_manifest_meta`, `dir_rule`, `check_listing`, `CopyPath::parse`, lib.sh `check_load_graph` (`*)` not allowed), `check_imports`, `bundle-openconnect.sh` dep kinds (`*) die`) | T16 (fake kind `Other`, test-defined `zz-test-defined.dylib`), T3 (`tools/evil`), T61 (`LC_DYLD_ENVIRONMENT`), T66 |

### Notes

Deviations from the plan (none changes an AC or a guard's allow-list):

| plan item | built | why |
| --- | --- | --- |
| T60–T71 in `crates/agent/tests/openconnect_bundle.rs` | `crates/helper/tests/openconnect_bundle.rs` | T70/T71 install with the debug Helper (`CARGO_BIN_EXE_helper` exists only in the helper crate's tests) |
| `check_copy` returns `(CopyArea, CopyReason)` | returns `CopyReason`; `CopyReason::area()` gives the area (one closed list, each reason in one area) | no reason belongs to two areas; tests assert both |
| D8 version from `versions.stable`, source from a URL template in the map | version = the Cellar directory, which must equal `versions.stable` without a `_<revision>` suffix (else exit 1); source = `urls.stable.url` from `brew info`; the map holds a source only for vpnc-script and openconnect-ui | the Cellar directory is what is bundled; brew's own URL is the archive it was built from |
| T42 "copy has no xattr" | the named xattrs (`com.apple.quarantine`, test-defined `org.test.x`) are absent, flags 0, no ACL | macOS may add its own provenance xattr to new files; the claim is narrowed to "none carried from the source" |
| T82 "extra entitlement on another file" | a test-defined executable Mach-O under a dylib name | probed: `codesign` stores no entitlements for a dylib or a `#!` script, so those kinds can't carry any |
| T40b CLI end to end | `openconnect_bundle.rs` `install()` (stdout line, exit 0) + `install_script.rs` `assert_installed_tree` (modes, manifest lines) + T44 `install_cli_exit_codes` | same assertions, split across the two test files |
| T16 socket kind on real files | fake kind `Other` (T16) and a real FIFO (T15) | a socket path does not fit `sun_path` under the temp copy |

005 tests (plan §9b row): old `openconnect_tests.rs` → new home.

| old | new |
| --- | --- |
| `missing_file_is_refused`, `refused_wrapper_shapes_run_nothing`, `vpnc_script_refusal_is_reported_against_it` | `copy_check_tests.rs` `listed_file_missing_refused` (T13), `flipped_byte_refused` (T11) |
| `guard2_shapes_refused_without_running`, `acl_and_sibling_shapes_refused_without_running`, `fifo_and_socket_are_not_regular` | `mode_link_and_acl_shapes_refused`, `symlink_shapes_refused`, `ownership_shapes_refused`, `unknown_constructs_refused` (T14–T16) |
| `production_verify_reads_the_pinned_paths` | `production_verify_reads_copy_dir` (T21) |
| `refusal_logs_reason_not_contents`, `reason_labels`, `has_acl_reads_the_paths_own_acl`, `v9_fake_returns_the_handle`, `bad_versions_refused`, `flood_and_first_line_boundaries`, `slow_version_times_out_and_is_killed`, `exited_parent_with_a_child_holding_stdout_times_out`, `version_child_gets_a_cleared_environment` | kept in `openconnect_tests.rs` on a `FakeDir` copy (labels now `area` + `reason`) |
| `install_script.rs` Homebrew staging: `install_refuses_missing_or_wrong_openconnect` (KF-011), `install_version_deadline_refuses_and_kills_the_fake` (KF-010), `slow_version_within_test_wait_installs`, `test_version_wait_bounds`, `version_rule_matches_core`, `install_resolves_a_usr_local_layout`, `reinstall_replaces_the_pinned_copy`, `install_copies_openconnect_and_vpnc_script`, `install_refuses_a_bad_wrapper_source`, `uninstall_handles_odd_shapes_at_the_pinned_copies` | deleted with the staging (Doc fixes row 25: KF-010, KF-011 rows go); replaced by `legacy_flat_copies_are_removed` (T52), `uninstall_removes_the_copy_dir` (T53), `install_calls_helper_install_openconnect` (T40c, T51), refused-table rows T50 / T54 |

For the orchestrator:

| item | detail |
| --- | --- |
| Doc fixes applied here | rows 10, 11, 13, 14, 14f, 15, 16, 17, 18, 19 (Makefile), 20 (helper-install.sh header), 21, 22, 23, 24, 27, 29 (app.md part) |
| Doc fixes left for the orchestrator | rows 1–4, 6–9, 12, 14b–14e, 14g, 25, 26, 28, 29 (task §8 item 17) |
| T83 warnings | every bundled file needs macOS 26.0 (H1, plan default a: warning) and the bundle is arm64 only (KL1): a release built on this Mac cannot run openconnect below macOS 26 or on Intel |
| pending human decisions | H1–H6 as in the plan (H2 licence map as probed is committed in `packaging/bundled-licences.txt`; H3 offer text in `packaging/third-party-header.md`; H4 entitlement, ADR 0015) |
| open question | none new |

Claims list (`node scripts/claims-scan.mjs`; the task's own log files are task logs, cleared by the plan review):

| line | cleared by |
| --- | --- |
| README.md:78 | `install_leaves_no_acl_on_any_path_it_writes` (Helper, plist, log dir) |
| README.md:79 | same test, copy rows (`oc_root`, `copy`, files, manifest) + T15 ACL rows (the check refuses an ACL) |
| README.md:82 | `make_helper_install_builds_only_the_helper` (bundle-openconnect before sudo) + `install_twice_is_idempotent` |
| README.md:83 | `refused_inputs_exit_2_and_change_nothing` rows `--openconnect-dir missing / relative / a symlink / missing dir / a file` (snapshot unchanged) |
| README.md:85 | T21 `production_verify_reads_copy_dir`, T7 `pinned_paths` |
| 0008:14 | T8 / `every_field_combination_matches_the_token_list` (`--script=` the wrapper path) |
| 0014:9 | reworded to "every library its load commands name" (T60 graph) |
| 0014:12 | P2 probe (licences in `bundled-licences.txt`), T65 |
| 0014:17 | T60 (only `install_name_tool` + `codesign` change a file); our binaries link none of them (Cargo graph) |
| 0014:19 | T65 (licence outside the map, formula without a row → exit 1) |
| 0014:24 | rejected-options list (no claim on code) |
| 0014:28 | Known limit 12 (task doc) |
| 0015:8 | `sign_signs_every_nested_code_file_with_the_runtime` (RC-S2, now with the 3 bundled files) |
| 0015:9 | `runtime_signed_copy_needs_library_validation_off` (red side: refused without the entitlement) |
| 0015:17 | T82 row `entitlement on another bundled file`, T80 |
| 0015:18 | T11 `flipped_byte_refused` (dylib row) |
| 0015:20 | rejected option (no claim on code) |
| 0015:25 | consequence under ADR 0013's revisit trigger (no claim on code) |
| threat-model.md:46 | T41 (source kinds, nlink, mode 0444), KL14 |
| threat-model.md:50 | Known limits 5–7, 15 (plan; task §8 rows 6/7 for the orchestrator) |
| threat-model.md:51 | T8 |
| threat-model.md:64 | T11–T17, T31, T66 |
| app.md:125 | T21, T7 |
| app.md:130 | T8 |
| app.md:131–132 | T11–T17 (each rule a row), T18 (5 s) |
| app.md:155 | T81, `make_help…`/T55, T80, T82 |
| app.md:165 | ADR 0015, T80 |
| app.md:172 | T24, sso_tests `refused_binary_shapes_start_nothing` |
| app.md:192 | `test_flags_exist_only_in_debug_builds`, `flag_set_is_closed` (now 4 debug flags) |
| bundle-openconnect.sh:2 | T60 (recursive chain of 4), T61 |
| bundle-openconnect.sh:34 | T60 (zero `LC_RPATH`, `codesign --verify` each) |
| check-release.sh:2, :32 | T82, T83 |
| lib.sh:35, :43, :49, :53 | T61 (unlisted cmd, outside paths), T66 (imports), T82 |
| lib.sh:259 | T82 `minos 14.0` row |
| lib.sh:272–273 | T82 rows (entitlements, THIRD-PARTY row and offer, warnings) |
| third-party-header.md:6 | T60 |
| third-party-header.md:8 | T65 (one row per file, else exit 1) |
| third-party-header.md:13 | ADR 0014; T60 (separate files in `lib/`) |
| third-party-header.md:24 | the written offer (H3, human) |

Top-FAIL check (step 6):

| # | check | result |
| --- | --- | --- |
| 1 | each added sentence states a closed list and mechanism | claims table above; two lines reworded (0014:9, bundle-openconnect.sh header) |
| 2 | every §13 line and §8 / §8b case has its own asserting test | plan Test table status line (every row pass or N/A) |
| 3 | default branch refuses, tested with a test-defined construct | `check_file_meta` `_ =>` arm ← T16 fake kind `Other`; `CopyPath::parse` ← T3 `tools/evil`; listings ← `zz-test-defined.dylib`; load cmds ← `LC_DYLD_ENVIRONMENT`; imports ← test-defined `libex.dylib` importing `_execve` (T82) |
| 4a | hostile probe: a manifest rewritten by the user to match a planted dylib | T15 `ownership_shapes_refused` (manifest owner first; planted dylib never opened) |
| 4b | hostile probe: install reads a FIFO / hard link / sparse 64 MiB+1 file | T41 (no hang, < 5 s) |
| 4c | hostile probe: external SSO through the root Helper | T8 (every AuthInput), KL17 |
