# 051 — implementation log, round 1

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo test -p ocui-core --test platform_gating"` (before the agent and test-support changes: red with the expected `objc2` (tray.rs), `nix`/`libc`/`accesskit_winit` (then macOS-only deps), xpc-probe `block2` + `extern block` rows; then green) | 101 → 0 | ea817336 |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --no-default-features"` | 0 | ea817336 |
| `make x CMD="cargo clippy -p agent --all-targets --all-features -- -D warnings"` (after the tray-icon fix) | 0 | 894a3c46 |
| `make x CMD="cargo build -p helper && cargo nextest run -p agent --test port_contracts"` (C1, C1 scoping, secrets, C2 over XPC) | 0 (4/4) | ea817336 + uncommitted (fmt only) |
| `make x CMD="cargo nextest run -p agent --lib -E 'test(platform::linux) \| test(platform::contract_tests)'"` | 0 (10/10) | ea817336 |
| `make x CMD="cargo test -p helper --lib platform::linux"` | 0 (7/7) | ea817336 |
| `cargo check --target x86_64-unknown-linux-gnu -p helper -p ocui-core -p ocui-test-support --bins` (macOS host) | 0, no warning | ea817336 |
| `docker --context kiri run … cargo check --workspace --locked --target x86_64-unknown-linux-gnu` (ubuntu:24.04, libgtk-3-dev) | 0, no warning | 894a3c46 |
| `DOCKER_CONTEXT=kiri make linux-check` (T14: check + 12 smoke rows, all `ok`) | 0 | 59259e01 + uncommitted (the libacl1-dev line, committed as 59259e01) |
| `node --test scripts/tests/linux-check.test.mjs scripts/tests/app-make.test.mjs` (T16) | 0 (41/41) | 59259e01 |
| T15 `cargo tree --workspace --locked -e normal,build,dev --prefix none --target {aarch64,x86_64}-apple-darwin` at eefdd2b3 (git archive) vs HEAD, repo path normalised | identical | 59259e01 |
| T15 same with `-e features`, `(*)` markers stripped | identical feature sets (one extra `agent → accesskit_winit feature "rwh_06"` edge; the feature was already on through egui-winit) | 59259e01 |
| `git diff --quiet origin/dev...HEAD -- Cargo.lock` | 0 (unchanged) | 59259e01 |
| `git diff --stat origin/dev...HEAD -- .github/workflows/release.yml packaging/ scripts/release/ crates/{agent,helper}/src/platform/{xpc,codesign,instance,dock,reopen,pf,state_file,installed_by,removal,copy_install,ifaces}.rs crates/helper/src/server crates/core/src/popover crates/agent/src/runtime/link.rs` | empty | 59259e01 |
| `git diff --stat origin/dev...HEAD -- '*tests*' '*_tests.rs' 'crates/*/tests/**'` | new files only (no existing test file changed) | 59259e01 |
| `node scripts/merge-recheck.mjs --pre-review` | `continue` | 894a3c46 |
| `make test` (final writing run, clean tree) | 2: 2457 passed, 3 failed (Notes N1, N2), node 1690/1690 | 59259e01 |
| `./target/debug/ocui status` (diagnosis of N1) | 0: `Connected · Viva VPN · …` | 59259e01 |

Files edited: `Makefile`; `crates/agent/{Cargo.toml, src/lib.rs, src/main.rs, src/uninstall.rs, src/ui/tray.rs, src/runtime/mod.rs, src/platform/mod.rs}`, new `crates/agent/src/platform/{adapters,linux,linux_tests,contract_tests}.rs`, new `crates/agent/tests/port_contracts.rs`; `crates/core/src/{lib.rs, credentials/mod.rs}`, new `crates/core/src/platform.rs`, new `crates/core/tests/platform_gating.rs`; `crates/helper/{Cargo.toml, src/lib.rs, src/platform/{mod,macos}.rs}`, new `crates/helper/src/platform/{linux,linux_tests}.rs`; `crates/test-support/Cargo.toml`, `src/bin/xpc-probe.rs` → `src/platform/xpc_probe/macos.rs` (one line: `pub(super) fn main`), new `src/platform/xpc_probe/main.rs`; new `scripts/linux-check.sh`, `scripts/tests/linux-check.test.mjs`; `docs/01-technical-specs/07-coding-standards/app.md`, `docs/01-technical-specs/01-architecture/architecture.md`.

## Not run

| what | why |
| --- | --- |
| manual macOS smoke on a `make bundle` build (AC7) | human QA step (task §11) |
| `make check` (full gate, `make security`, `make helper-imports`) | reviewer's run; implementer runs only the final writing `make test` |
| `agent::profiles_startup` (2 tests) green on this host | N1: environment, not fixable in the task |
| `ocui-test-support::helper_imports helper_imports_cli_rows` green on this host | N2: environment, unchanged code |
| a Linux link for x86_64 | Known limit 3: the smoke links natively (aarch64 Kiri) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| `objc2::MainThreadMarker` in `ui/tray.rs` `resumed` | OS binding outside `platform/` | G1 real-tree run over every `crates/*/src` file | moved to `platform::install_app_handlers`; G1 green |
| `nix`/`libc`/`accesskit_winit` macOS-only deps used by shared code | dependency table vs use site | G1 rule (c) per crate + G3 closed lists | moved to `[dependencies]`; G3, T15 |
| `TrayIconBuilder::with_icon_templated`, `TrayIcon::set_icon_templated` (tray-icon's own `#[cfg(target_os = "macos")]` methods) used in `ui/tray.rs` | macOS-only method of an untargeted crate | Linux workspace check (the only detector: G1 reads paths, not a crate's cfg'd methods) found exactly these two | moved behind `platform::{with_tray_icon, set_tray_icon}`; Known limit 5 extended (N4) |
| `accesskit_winit` needs `rwh_06` without egui-winit | feature unification hides a Linux-only failure | Linux workspace check | `features = ["rwh_06"]`; T15 feature set unchanged |
| exacl links `libacl` | host lib missing in container | smoke native build | `libacl1-dev` in the script; app.md, Makefile help |
| Helper `ifaces` and `fchown_root_wheel` unused on Linux after F2's gating | dead code left by gating | Linux helper check warnings | `ifaces` macOS-gated, `fchown_root_wheel` not in the Linux stub (N3) |

## Notes

| item | note |
| --- | --- |
| result | `partial`: every planned test passes; the final writing `make test` exits 2 only on N1 and N2 (unchanged tests, host environment) |
| N1 | `agent::profiles_startup` runs the real Agent with `--self-test-quit` and no `--test-mach-service`, so it reaches this host's installed Helper, which has a live Tunnel (`ocui status` → `Connected · Viva VPN`); the Quit path then shows the Quit question (`NSAlert`) and the test times out at 30 s. `tray_quit.rs` (same `--self-test-quit`, with `--test-mach-service`) passes. The test file, the Quit path and the controller are unchanged by 051; a run on a host without a connected Helper is needed |
| N2 | `helper_imports_cli_rows` expects `unknown: architecture outside the list`; this host's tools print `unknown(16777343,0)`. `crates/test-support/src/helper_imports.rs`, `src/bin/helper-imports.rs` and the test are unchanged by 051 (`git diff origin/dev...HEAD` empty for them) |
| N3 | deviations from the plan's tables: `fchown_root_wheel` has no Linux stub (its only callers, `installed_by` and `state_file`, are macOS-gated by F2); `ifaces` is macOS-gated (its only caller is `pf`); the Linux `UnsupportedStore` has 13 methods (the trait's count), not 16; violation lines carry `path: …` without a line number (`syn` spans have no line numbers without proc-macro2's `span-locations`) |
| N4 | Known limit 5 addition: G1 does not see a cross-platform crate's own `#[cfg(target_os = "macos")]` methods (`with_icon_templated` was one); only `make linux-check` does (Known limit 2) |
| N5 | added items not in the plan: `platform::{with_tray_icon, set_tray_icon}` (both OSes), Linux `EguiWindow::repaint_at` |
| Test table status | every row `pass` at 59259e01 except AC7 and §13 manual smoke (`N/A — human QA step`) and AC6 macOS gate (`make check`: reviewer; N1, N2 expected red on this host) |
| claims list | `crates/test-support/Cargo.toml:49` only … allows it → closed list, the file has the only `#[allow(unsafe_code)]` items | `app.md:22` any other context is refused → T16 rows `orbstack`, `OrbStack`, `default`, `desktop-linux`, `made-up-ctx` | `app.md:80-86` cfg names only … no path … no extern → G1 tests T2 rows, limits written in the same sentence | `app.md:257` unsafe paragraph (path change only) → unchanged rule | `scripts/linux-check.sh:10,12-13,22` resolved once / every other name refused / exit 2 before any docker call → T16 | `scripts/linux-check.sh:21,68` no `panicked` in any stderr → `row()` greps every stderr | `scripts/tests/linux-check.test.mjs:3` each case asserts the trap was never called → each test asserts `calls(trap) == []` |
| security note (PR) | no `unsafe` added; Helper start gate on Linux; G7 test unchanged and green; `platform/xpc.rs` (both) and `server/` untouched |
