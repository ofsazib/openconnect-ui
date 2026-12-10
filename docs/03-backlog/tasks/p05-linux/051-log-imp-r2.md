# 051 — implementation log, round 2

## Commands run

| command | exit | SHA |
| ------- | ---- | --- |
| T2c rows against round 1's checker (temp copy of HEAD's file + T2c appended), `make x CMD="cargo nextest run -p ocui-core --test platform_gating -E 'test(os_detection_check)'"` | 100 (red: `use std::env::consts as k; …` → `left: []`) | 37e3cbe6 + uncommitted |
| real-tree probes s09, s10, s25, `r#objc2::f()` as untracked `crates/agent/src/zzprobe051/*.rs`, `cargo nextest run -p ocui-core --test platform_gating -E 'test(os_selection_only)'` | 100 (all 4 listed; files deleted) | 37e3cbe6 + uncommitted |
| `make x CMD="cargo fmt --all && cargo nextest run -p ocui-core --test platform_gating && cargo clippy -p ocui-core --all-targets --all-features -- -D warnings && cargo fmt --all --check"` | 0 (7/7) | afebfde6 (code unchanged at fe89b61b) |
| `node scripts/claims-scan.mjs` | 0 | fe89b61b |
| `node scripts/merge-recheck.mjs --pre-review` | `continue` | fe89b61b |

Files edited: `crates/core/tests/platform_gating.rs`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/03-backlog/tasks/p05-linux/051-log-plan.md` (`## Fix Round 2`).

## Not run

| what | why |
| ---- | --- |
| `make test` (final writing run) | run level quick (run-level guard refused it) |
| `make security` | `.security-db/advisory-db` missing (needs `make security-db`, network); no dependency or Cargo.lock change this round |
| AC7 manual macOS smoke | human QA step (task §11) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| ------- | ----- | ---------------- | -------------- |
| F1 aliased / glob `consts` | deny detector for a module path with no rule for binding the module | `as k`, `{self as k}`, `{self}`, `*`, `{consts as k}`, `{consts::{OS as W}}`, `env as e`, `env::*`, `::std::…`, `r#consts` (path and `use`), attribute argument path, test-defined `mod consts`, `f64` alias, `crate::f64`, index 3, `f128` | rule (b) is now a closed allow-list (4 prefixes, index 2); T2c `consts` table 18 rows + 6 passing controls |
| (sweep) raw identifier `r#` | name compared by `to_string` | rule (c) roots (`r#test_os_crate::f()`, `use r#test_os_crate`), `#[r#cfg]`, `core::r#cfg!`, `#[r#link_name]`; cfg leaves / `feature` with `r#` already refused (fail closed) | `name()` / `segments()` unraw everywhere; T2c `spelled` rows |
| (sweep) qualified macro / attribute path | `is_ident` matches only the one-segment spelling | `std::cfg!`, `#[cfg_attr(test, std::cfg(…))]`, `link`, `link_name`, `cfg_attr` | `last_is` on the last segment; T2c `spelled` rows |
| real tree `consts` uses | allow-list false positives | `rg consts crates/*/src` outside platform: `ui/icon.rs:11 std::f64::consts::TAU`, `ui/settings_view.rs:1096 std::f32::consts::{FRAC_PI_2, PI}` | both on the allow-list; G1 real tree green |

## Notes

| item | note |
| ---- | ---- |
| result | `partial`: every T2c / T2 row passes; the final writing `make test` is blocked by run level quick (reviewer reruns the scoped tests) |
| approach | closed list plus stated limits (plan `## Fix Round 2`); refusing branch: `Checker::consts`, `use_tree` `UseTree::Path` arm, `use_leaf` |
| task doc (orchestrator) | §8 line 71: add the rule (b) limit sentence from the plan's Fix Round 2 doc-fix row; §4c line 46 "never by runtime OS detection" is wider than G1 (limits now in app.md) |
| Test table | AC1 guard rule 5 row: `pass` at afebfde6 with T2c added; other rows unchanged from round 1 |
| claims list | `platform_gating.rs` module docstring rule (b) → T2c `consts` table + controls | docstring "Names are compared after removing `r#` … last path segment" → T2c `spelled` | `consts_allowed` docstring "every other position or prefix is refused" → rows index 3, `crate::f64`, `f128`, `e::consts` | `app.md:83-89` "no path or `use` names a `consts` module other than …" → T2c; limits written in the same sentence |
| top-FAIL (3 likely findings) | (1) re-export from a platform file (`crate::platform::k::OS`): stated limit; (2) macro argument `println!("{}", std::env::consts::OS)`: stated limit (unchanged); (3) false positive on a local `let consts` / field: field passes (control), a local binding named `consts` used as a path is refused (fails closed, no real-tree hit) |
