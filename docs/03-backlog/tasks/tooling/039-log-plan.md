# 039 — development plan

run: quick · round 1 · mode: build · plan review: no

## Architecture & Design

- Test-only change in `crates/core/tests/boundaries.rs` and `crates/test-support/Cargo.toml`. No product module, thread, IPC message or platform code changes.
- `cargo metadata --no-deps` gives each dependency's `name`, `kind` and `target` (`null` or the cfg string, e.g. `cfg(target_os = "macos")`). The boundary tests now read `(name, target)` pairs, not names alone.
- New helper `outside_closed_list(deps, any, macos_only)`: returns the pairs outside the two closed lists. Rules:
  - `target == None`: allowed only if the name is in `any`.
  - `target == Some("cfg(target_os = \"macos\")")`: allowed only if the name is in `macos_only`.
  - Any other target: refused (default branch).
- Core: `any` gets `quick-xml` (task 033, AnyConnect XML import; pure Rust, its only normal dependency is `memchr`, from `cargo tree -p ocui-core -e normal`). `macos_only` is empty.
- test-support: `any` gets `nix` (task 031: FakeDir's `getegid`; a Unix binding, not Apple-only) and `sha2` (task 031: the FakeDir manifest's SHA-256; pure Rust). These two also fail the test on `dev`, but the task doc does not name them (see _Notes for the orchestrator_). `block2` moves to `[target.'cfg(target_os = "macos")'.dependencies]` in `crates/test-support/Cargo.toml` and goes into `macos_only` (task 030.01: xpc-probe's libxpc handlers).
- I did not move xpc-probe into `helper` (the option the task doc prefers). A `[[bin]]` in the `helper` package sits next to the shipped Helper binary, and xpc-probe is dev-only and never bundled. Keeping it in the dev-only test-support crate, with the macOS-only target table, meets AC 2's stated exception.

## Guards

| guard | mechanism | invariant | threat line | closed allow-list |
| --- | --- | --- | --- | --- |
| `core_has_no_os_or_runtime_dependency` | parsed check: `cargo metadata` JSON → `outside_closed_list` | core's normal dependencies are the listed pure-Rust crates, with no target-specific dependency | an OS or runtime crate entering the OS-neutral core | any: data-encoding, hmac, idna, quick-xml, secrecy, serde, serde_json, sha1, sha2, thiserror, toml, tracing, tracing-appender, tracing-subscriber, uuid, zeroize; macos_only: none |
| `test_support_depends_only_on_its_closed_list` | the same check | test-support's normal dependencies are the listed crates, and the Apple-only one (block2) sits only in the macOS target table | an Apple-only crate as an untargeted dependency of test-support | any: nix, sha2, tempfile, tokio, tracing, tracing-subscriber; macos_only: block2 |

Default branch: a target other than `None` or the macOS cfg is refused (the `Some(_) => true` arm). Test: `closed_list_check_refuses_each_unlisted_shape` with the `cfg(windows)` and `cfg(unix)` rows.

## Test Table

| source | test | status |
| --- | --- | --- |
| AC 1, §13 line 1 (core) | `core_has_no_os_or_runtime_dependency`. Red on dev: `core depends on {("quick-xml", None)}`. Green: an empty set outside the list | planned |
| AC 1, §13 line 1 (test-support) | `test_support_depends_only_on_its_closed_list`. Red on dev: `{block2, nix, sha2}` outside the list. Green: an empty set | planned |
| AC 2 | `test_support_depends_only_on_its_closed_list` checks block2 only under `cfg(target_os = "macos")`, plus the shape rows (`block2`/None refused, `block2`/MACOS allowed) in `closed_list_check_refuses_each_unlisted_shape` | planned |
| AC 3 | review of the reason comments in boundaries.rs (quick-xml → 033; block2 → 030.01; nix, sha2 → 031) and in the Cargo.toml comment | planned |
| §8 transitive dependency of quick-xml | `cargo tree -p ocui-core -e normal`: quick-xml → memchr only. The test reads direct dependencies (`--no-deps`), so a transitive one is not on its list. Known limit | N/A — the boundary test checks direct dependencies only; recorded under Known limits |
| §13 line 2: XPC e2e still pass | `cargo nextest run -p helper --test xpc_e2e` (the probe source is unchanged; only its block2 dependency moves to the macOS table, which applies on this host) | planned |
| §13 state / concurrency / secret lines | — | N/A — the task doc marks them N/A: no state machine, shared state or secret type |
| guard default branch | `closed_list_check_refuses_each_unlisted_shape`: rows (block2, None) ✗, (block2, cfg(unix)) ✗, (block2, MACOS) ✓, (tokio, None) ✓, (tokio, MACOS) ✗, (tokio, cfg(windows)) ✗, (unknown, None) ✗, (unknown, MACOS) ✗ | planned |
| §9b | the two named tests plus the xpc_e2e row | planned |

## Threat & Probe Matrix

| probe | expected |
| --- | --- |
| block2 left untargeted in test-support | test fails, naming `("block2", None)` |
| an unlisted crate added under the macOS table | refused (not in macos_only) |
| a crate added under `cfg(unix)` | refused (default branch) |
| non-macOS build of test-support | xpc-probe does not compile (it already links libxpc). Known limit |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `agent_and_helper_never_depend_on_each_other`, `test_support_is_only_a_dev_dependency` | read the same metadata | unchanged, still use `deps` by name | existing tests |
| helper's untargeted `block2` | Apple-only crate without a target table | no: out of scope, and helper is not OS-neutral | Known limits |

## Outbound order

N/A — no outbound call.

## Known limits

- The boundary tests check direct dependencies only (`--no-deps`). quick-xml's transitive dependency (memchr) is not on a list. I checked it once with `cargo tree`.
- xpc-probe builds only on macOS: it links libxpc, and block2 is now macOS-only. This was already true before the change, because of libxpc. The helper crate has the same limit.

## Doc fixes

none. The searches `grep -rn "boundaries.rs" docs crates` and `grep -rn "closed list" docs/01-technical-specs | grep -i "test-support|boundar"` found no doc that restates these lists.

## Step-by-Step Instructions

1. `crates/test-support/Cargo.toml`: move `block2.workspace = true` (with its comment) to a new `[target.'cfg(target_os = "macos")'.dependencies]` table after `[dependencies]`.
2. `crates/core/tests/boundaries.rs`: add `MACOS`, `deps_by_target` and `outside_closed_list`. Rewrite the two closed-list tests on top of them and add `closed_list_check_refuses_each_unlisted_shape`.
3. Run fmt, clippy and the boundaries and xpc_e2e tests through `make x`, then `make security`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards | pass | both guards have a threat line and a closed list. Default arm `Some(_) => true` is tested by the cfg(unix) and cfg(windows) rows |
| 2 Kinds | pass | target kinds: None, MACOS, other (refused) |
| 3 Locks | N/A — none | — |
| 4 Tests | pass | every AC, §8 and §13 line has a row |
| 5 Known limits | pass | direct-only check; macOS-only probe |
| 6 Siblings | pass | `grep -rn block2 crates/*/Cargo.toml` → agent (target table), helper (untargeted, not OS-neutral), test-support |
| 7 Doc fixes | pass | searches listed under Doc fixes |
| 8 Outbound | N/A — none | — |
| 9 Stale text | pass | — |
