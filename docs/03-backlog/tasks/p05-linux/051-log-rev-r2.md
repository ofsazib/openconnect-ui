verdict: FAIL
mode: normal
pass_sha: 3c2d456646f1942ed0bde76f7ab53deb5abbb98f

# 051 — review, round 2

run: quick · risk: high · security_sensitive: true. Full gate not run, by policy; `test-related`
not run (run: quick, orchestrator instruction). Scoped to the diff: the new tests, the §8b refusal
suites, lint and types, Linux `cargo check`, G1 guard probes. `make security`: orchestrator ran it
at 3e4ba733 (exit 0); no code or dependency change after it apart from docs. Code delta since round
1's pass_sha 69edaac3: only `crates/core/tests/platform_gating.rs` (checked with `git diff --stat`), so
round 1's evidence on the rest of the code still holds, and the key suites were run again below.

## 4.0 reuse check (app)

- reuse: no
- reason: HEAD changes crates/core/tests/platform_gating.rs since the report's head, not only the task's own log files (condition 3)
- retried: (none)

## New tests (4.1) and 4.2

- `platform_gating` 7/7 (T2c 18 + 7 rows), `port_contracts` 4/4, agent `platform::` + `contract_tests` 54/54,
  helper `platform::` 69/69, helper `--test hostile --test xpc_e2e` 29/29 (§8b refusals unchanged).
- `cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features -D warnings`,
  `cargo check --target x86_64-unknown-linux-gnu` (helper, core, test-support): 0.
- 4.2 `test-related`: not run (run: quick).
- Round 1 F1 rows (s09 `consts as k`, s10 `consts::*`, s25 `{self as k}`): refused by T2c. F1's literal shapes are closed.

## Findings (most severe first)

### 1. G1 rule (b) allow-list is matched by spelling, so a locally rebound `std` / `core` reaches `std::env::consts` through the allowed `std::f64::consts`

- `crates/core/tests/platform_gating.rs:181-185` (`consts_allowed`) passes any path whose segments
  read `std|core`, `f32|f64`, `consts`. Nothing refuses a checked file that rebinds `std` or `core`
  (a local `mod std`, `use m as core`, `use m as std`), so `std::f64::consts::OS` can resolve to
  `std::env::consts::OS`. This is the same class as round-1 F1: a name-keyed rule with no rule for
  binding the name it trusts. The fail-open branch is the allow-list.
- It breaks the absolute claims added this round: app.md:85-87 "so `std::env::consts` is refused
  however it is imported", the module docstring (`platform_gating.rs:10-11`) "reachable only through a path or `use` that
  names `consts`", and plan Fix Round 2 "every way of binding the module in a checked file is
  refused". None of the stated limits cover it: no `consts` item is renamed, and it is all in one checked file.
- Reproduced: each shape compiles with `rustc --edition 2024` and prints the host OS. Copied as
  untracked `crates/agent/src/zzrev051/{a,b,c,d,e}.rs` and ran
  `cargo nextest run -p ocui-core --test platform_gating -E 'test(os_selection_only_in_platform_files)'`:
  only `d.rs` listed. Files deleted.
- Fixed looks like: outside platform files, refuse any binding of `std` or `core` that is not the
  extern prelude: `mod std|core`, `use … as std|core`, a `use` leaf `std|core` with a non-empty
  prefix (`use m::std;`), `extern crate x as std|core`. Each gets its own violation and T2c row.
  Alternatively allow only `::std::f64::consts` with a leading `::`, which only reaches the extern
  crate (the real tree's `ui/icon.rs:11` and `ui/settings_view.rs:1096` change to match). Then
  state the remaining limit (a glob that imports a `std` module from a platform file or another crate)
  in app.md, §8 and the docstring.

| shape                                                                                         | result     |
| --------------------------------------------------------------------------------------------- | ---------- |
| a `mod std { pub use ::std::env as f64; }` + `std::f64::consts::OS`                           | **passes** |
| b `mod m { pub use std::env as f64; } use m as core;` + `core::f64::consts::OS`               | **passes** |
| c `mod m { pub mod f64 { pub use std::env::*; } } use m as std;` + `std::f64::consts::FAMILY` | **passes** |
| e `mod core { pub mod f32 { pub use ::std::env::*; } }` + `core::f32::consts::ARCH`           | **passes** |
| d `use ::std::env as f64;` + `self::f64::consts::OS`                                          | refused    |
| `use std::env::consts as k` / `::*` / `{self as k}` (r1 F1)                                   | refused    |

Probe (needs permanent test, as T2c rows; each must give a non-empty violation list):

```rust
"mod std { pub use ::std::env as f64; } fn a()->&'static str{ std::f64::consts::OS }",
"mod m { pub use std::env as f64; } use m as core; fn a()->&'static str{ core::f64::consts::OS }",
"mod m { pub mod f64 { pub use std::env::*; } } use m as std; fn a()->&'static str{ std::f64::consts::FAMILY }",
"mod core { pub mod f32 { pub use ::std::env::*; } } fn a()->&'static str{ core::f32::consts::ARCH }",
```

## Probes (new or different from the impl log)

| probe                                 | shape                                                            | result                        |
| ------------------------------------- | ---------------------------------------------------------------- | ----------------------------- |
| G1 b allow-list rebinding (real tree) | a, b, c, e above                                                 | **pass: finding 1**           |
| G1 b `self::` prefix                  | d above                                                          | refused                       |
| AC2 test files                        | `git diff --name-status origin/dev...HEAD` on tests              | new files only (unchanged r1) |
| AC6                                   | `git diff --stat` release.yml, packaging/, Cargo.lock, deny.toml | empty                         |
| §8b                                   | helper hostile + xpc_e2e                                         | 29/29 pass                    |

## Non-blocking notes

- accept: round-1 notes (`is_platform_file` breadth, now a §8 limit; `NoAlert` vs `PlatformAlert`; unused `HelperLink` alias) still hold.
- AC7 manual macOS smoke: human QA (task §11), not run.

## Commands run

| command                                                                                                                                                                                                                                    | exit                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------- |
| `git fetch origin && git pull`                                                                                                                                                                                                             | 0                       |
| `node scripts/test-evidence.mjs check --app app --task-doc …/051-platform-ports-cfg-gating.md`                                                                                                                                             | 1 (reuse: no)           |
| `rustc --edition 2024 {a,b,c,d}.rs` in /tmp (probes)                                                                                                                                                                                       | 0 (each prints host OS) |
| G1 probe files + `make x CMD="cargo nextest run -p ocui-core --test platform_gating -E 'test(os_selection_only_in_platform_files)'"`                                                                                                       | 100 (lists only d.rs)   |
| `make x CMD="cargo nextest run … platform_gating; port_contracts; agent platform/contract_tests; helper platform; helper hostile+xpc_e2e; cargo fmt --check; cargo clippy … -D warnings; cargo check --target x86_64-unknown-linux-gnu …"` | 0                       |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                             | 0                       |
| `git diff --stat / --name-status origin/dev...HEAD …`, `git diff --stat 69edaac3..HEAD -- crates scripts …`                                                                                                                                | 0                       |
