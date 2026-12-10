verdict: FAIL
mode: normal
pass_sha: 69edaac32e771f898ce30dee00c473be5187f424

# 051 — review, round 1

run: quick · risk: high · security_sensitive: true. Full gate not run, by policy; `test-related`
not run (run: quick, orchestrator instruction). Scoped to the diff: the new tests, lint and types,
`make security`, `make linux-check` on Kiri, the §8b refusal suites as a probe, guard probes.
Known failures KF-025 / KF-026 not run (host environment, also red at origin/dev).

## 4.0 reuse check (app)

- reuse: no
- reason: HEAD changes docs/03-backlog/known-failures.md since the report's head, not only the task's own log files (condition 3)
- retried: (none)

## New tests (4.1) and 4.2

- New tests all green: `platform_gating` 6/6, core `platform::tests` 3/3, `port_contracts` 4/4
  (C1, C1 scoping, secrets Debug, C2 over XPC), agent `platform::linux` + `contract_tests` 10/10,
  helper `platform::linux` 7/7, `node --test scripts/tests/linux-check.test.mjs` 4/4.
- `cargo fmt --check` + `cargo clippy --workspace --all-targets --all-features -D warnings`: 0.
- 4.2 `test-related`: not run (run: quick).

## Plan-review findings, by id

| id                         | result | evidence                                                                                    |
| -------------------------- | ------ | ------------------------------------------------------------------------------------------- |
| F1 G1 guards AC1           | closed | probes s01–s05, s12, s16, s21–s24 all refused by the real-tree G1 test                      |
| F2 pf etc. gated           | closed | 5 `mod` lines `cfg(target_os = "macos")`; module files unchanged (`git diff --name-status`) |
| F3 entry points            | closed | `make linux-check` on Kiri: all 12 smoke rows `ok`, no `panicked`                           |
| F4 C1 scoping              | closed | `contract_touches_only_its_keychain_file` passes (B keeps 4 items byte for byte)            |
| F5 / R2 Kiri only          | closed | exact `kiri` allow-list; probes below                                                       |
| R1 no real docker in tests | closed | `LINUX_CHECK_DOCKER` seam resolved before `PATH` reset; trap docker asserted never called   |
| F6 task doc wording        | closed | §1, §2, §8, §13 match                                                                       |
| F7 cask source             | closed | `git diff --stat` over release.yml, packaging/, scripts/release/ empty                      |
| R3 app.md limits           | closed | app.md sentence carries the limits                                                          |

## Findings (most severe first)

### 1. G1 rule (b) "no runtime OS detection" fails open for an aliased or glob-imported `consts`

- `crates/core/tests/platform_gating.rs:262-263, 268-276`: `use_tree` sends a `Rename` to
  `use_leaf` with the original ident and ignores `Glob`. `use_leaf` flags only an `OS` / `FAMILY`
  leaf under `consts`, and `visit_path` flags only a path ending `consts::OS|FAMILY`. So a `use`
  that binds the `consts` module itself under another name, or glob-imports it, passes, and later
  `k::OS` / bare `OS` is not seen. This is the **fail-open default** of rule (b) (no match means
  pass).
- Task §4c says "selection by `cfg`, never by runtime OS detection". G1 is that claim's guard.
  The threat line leaves out only _other_ detection (uname, file probes), not this mechanism.
  The task is `security_sensitive`, so this is a security-class guard (reviewer-rare _Guard probes_).
- Reproduced: untracked `crates/agent/src/zzprobe051/sNN.rs` files (deleted afterwards), then
  `cargo nextest run -p ocui-core --test platform_gating -E 'test(os_selection_only_in_platform_files)'`.
- Fixed looks like: outside platform files, refuse any `use` that names `std::env::consts`
  (or `core::…`) as a module: a `Name` / `Rename` leaf `consts` under `env`, `self` / `self as _`
  inside `…::consts::{…}`, and any `Glob` under `…::consts`. Add these T2 rows:
  `use std::env::consts as k; fn a()->bool{k::OS=="macos"}`, `use std::env::consts::*;`,
  `use std::env::consts::{self as k};`, each giving its violation line. Class: a deny-detector
  for a module path with no rule for binding the module itself.

| shape                                            | result     |
| ------------------------------------------------ | ---------- |
| `std::env::consts::OS` (s08)                     | refused    |
| `use std::env::consts::OS as WHICH;` (s18)       | refused    |
| `use std::env::consts::{self}; consts::OS` (s11) | refused    |
| `use std::env as e; e::consts::OS` (s26)         | refused    |
| `std::env::consts::FAMILY` (s19)                 | refused    |
| `use std::env::consts as k; k::OS` (s09)         | **passes** |
| `use std::env::consts::*; OS` (s10)              | **passes** |
| `use std::env::consts::{self as k}; k::OS` (s25) | **passes** |

Probe (needs permanent test, as T2 rows of `cfg_check_refuses_each_unknown_construct`):

```rust
("use std::env::consts as k; fn a()->bool{ k::OS == \"macos\" }", &["runtime OS detection consts"]),
("use std::env::consts::*; fn a()->bool{ OS == \"macos\" }", &["runtime OS detection consts"]),
("use std::env::consts::{self as k}; fn a()->bool{ k::OS == \"macos\" }", &["runtime OS detection consts"]),
```

## Probes (new or different from the impl log)

| probe                                                                                                   | shape                                                                                                                                                                                                        | result                                                         |
| ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------- |
| G1 c                                                                                                    | `use objc2::…`, `objc2_app_kit::…::f()`, `security_framework::…`, `use block2 as b`, `use {objc2::X}`, `pub use objc2;`, `<X as objc2::Foo>::Bar`, `Option<objc2::rc::Retained<()>>`, `::core_foundation::…` | all refused                                                    |
| G1 d                                                                                                    | `extern "C" { fn f(); }`, `#[cfg_attr(test, link(name="x"))]`                                                                                                                                                | refused                                                        |
| G1 a                                                                                                    | `#[cfg(target_os)]`, `cfg!(target_os)`, `#[cfg_attr(target_os = "macos", path = …)]`, `#[cfg(target_family = "unix")]`                                                                                       | refused                                                        |
| G1 limits                                                                                               | path in `macro_rules!` body (s14), path in `tracing::info!` argument (s15)                                                                                                                                   | pass (documented limit: app.md, plan threat line)              |
| G1 b                                                                                                    | aliased / glob `consts` (s09, s10, s25)                                                                                                                                                                      | **pass: finding 1**                                            |
| R2 context                                                                                              | `" kiri"`, `"kiri "`, `KIRI`, `Kiri`, `kiri/`, `kiri;orbstack`, `kiri\n`                                                                                                                                     | exit 2, stub never called                                      |
| R2                                                                                                      | `make linux-check DOCKER_CONTEXT=orbstack` (make variable)                                                                                                                                                   | exit 2, no call                                                |
| R2                                                                                                      | `DOCKER_CONTEXT=kiri DOCKER_HOST=unix:///var/run/docker.sock`                                                                                                                                                | call recorded with `DOCKER_HOST` unset                         |
| R1                                                                                                      | no seam, trap docker first on PATH                                                                                                                                                                           | the PATH docker used (production path, as designed)            |
| AC5 / F3                                                                                                | `DOCKER_CONTEXT=kiri make linux-check`                                                                                                                                                                       | exit 0: x86_64 check ok, 12/12 smoke rows ok                   |
| P1 / §8b                                                                                                | `helper --test hostile --test xpc_e2e` (29), `server::xpc` unit (20), agent `build_config` (16)                                                                                                              | all pass; `platform/xpc.rs` (both), `server/` no diff          |
| P2                                                                                                      | controller `control_signature() == None` branch (`controller.rs:1140`)                                                                                                                                       | refuses, removes socket                                        |
| AC1 grep                                                                                                | reviewer `rg` outside platform/                                                                                                                                                                              | doc comments, string data and names only                       |
| AC2                                                                                                     | `git diff --name-status`: modified test files                                                                                                                                                                | none (new files only; xpc-probe a non-test move)               |
| AC6                                                                                                     | `cargo tree … --target {aarch64,x86_64}-apple-darwin`                                                                                                                                                        | 270 crates each, no zbus/accesskit_unix/gtk/wayland/x11rb/sctk |
| AC6                                                                                                     | Cargo.lock, deny.toml, release.yml, packaging/, scripts/release/ diff                                                                                                                                        | empty                                                          |
| macOS-only methods of untargeted crates outside platform/ (`_templated`, `ExtMacOS`, `platform::macos`) | rg                                                                                                                                                                                                           | none                                                           |

## Non-blocking notes

- accept: `is_platform_file` (`platform_gating.rs:139`) skips any path with a `platform`
  component or any file named `platform.rs` at any depth (e.g. a future `ui/platform/x.rs`).
  T3 pins this on purpose. Worth tightening when a Linux adapter lands (054), not a bypass of
  AC1's "a `platform/` module".
- accept: plan stub table names the Linux alert `NoAlert`; the code calls it `PlatformAlert` (same behaviour).
- accept: `HelperLink` is a `pub use` alias of `link::Connector` nobody uses yet. That matches
  the plan (it keeps link.rs and the G7 pin byte-identical).
- AC7 manual macOS smoke: human QA item (task §11), not run.

## Commands run

| command                                                                                                                                                                                   | exit                                   |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| `git fetch origin && git pull`                                                                                                                                                            | 0                                      |
| `node scripts/test-evidence.mjs check --app app --task-doc …/051-platform-ports-cfg-gating.md`                                                                                            | 1 (reuse: no)                          |
| `make x CMD="cargo build -p helper && cargo nextest run -p ocui-core --test platform_gating … && … port_contracts && … agent platform::linux/contract_tests && … helper platform::linux"` | 0                                      |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings"`                                                                            | 0                                      |
| `node --test scripts/tests/linux-check.test.mjs`                                                                                                                                          | 0                                      |
| `make x CMD="cargo check --target x86_64-unknown-linux-gnu -p helper -p ocui-core -p ocui-test-support --bins --lib"`                                                                     | 0                                      |
| `DOCKER_CONTEXT=kiri make linux-check`                                                                                                                                                    | 0                                      |
| `make security`                                                                                                                                                                           | 0                                      |
| `node scripts/claims-scan.mjs`                                                                                                                                                            | 0                                      |
| G1 probe files + `cargo nextest run -p ocui-core --test platform_gating -E 'test(os_selection_only_in_platform_files)'` (×3)                                                              | 100 (expected: lists probe violations) |
| linux-check.sh context probes with a stub docker                                                                                                                                          | 2 / 0 as tabled                        |
| `make x CMD="cargo nextest run -p helper --test hostile --test xpc_e2e && … server::xpc && … agent --test build_config"`                                                                  | 0                                      |
| `cargo tree --workspace --locked -e normal,build,dev --prefix none --target {aarch64,x86_64}-apple-darwin`                                                                                | 0                                      |
| `git diff --name-status / --stat origin/dev...HEAD …`                                                                                                                                     | 0                                      |
