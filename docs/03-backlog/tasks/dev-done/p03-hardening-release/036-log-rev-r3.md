# 036 — review, round 3

verdict: FAIL
mode: scoped
pass_sha: ad47b740c2a192342c99de825af070dcd8254359

run: quick · branch `task/036-command-line-companion-ocui` · base `origin/dev` · round 3, scoped to r2 F1 (G1-6 schema guard fail-open) and its class, checked against the human decision (option 1). Round-3 code: a119ed4, 447b8d2; merge 60efcc7 (packaging and docs glanced).

Full gate not run, by policy; scoped to the diff via test-related. `test-related` itself was also not run, because run: quick forbids it.

## 4.0 reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests (4.1)

| set                                                                     | result                                                                                                                   |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `cargo nextest run -p ocui-core control::schema_tests` (T-SC1..T-SC9b)  | 16 passed                                                                                                                |
| `cargo nextest run -p ocui-core control::`                              | 26 passed                                                                                                                |
| `cargo clippy -p ocui-core --all-targets --all-features -- -D warnings` | 0 (only warning: the existing `clippy.toml:21` `LocalPeerPid` entry, not from this diff)                                 |
| `cargo fmt --all --check`                                               | 0                                                                                                                        |
| `cargo nextest run -p ocui-core --test boundaries`                      | 2 failed: KF-003 (quick-xml) and KF-018. The new `syn` dev-dependency is not in the normal dependency set the test reads |

4.2: not run (run: quick).

## r2 F1 re-check (human decision, option 1)

| requirement                                                                                                             | result                                                                                                                                   |
| ----------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| closed allow-list of serde attributes on control types (item / variant / field)                                         | holds: `attr_problems` refuses everything not listed. T-SC8 has 39 rows plus 3 derive rows. Probes B2 and B3 were refused                |
| a struct row proves its type is a struct                                                                                | holds: the parsed item kind (`item_problems` `_ =>`) plus `serde_struct_name`. T-SC5e, T-SC9 (b), T-SC9b. Probe B4 was refused           |
| rows keyed by full type path                                                                                            | holds: T-SC9 (c). Probes B5, B6, B7 and B8 were refused (fail-closed)                                                                    |
| r2 shapes (a) internal / external, (b), (c) other module / `rename` as permanent tests, red before                      | T-SC9 asserts exact lines. They were red before the fix: the r2 probe returned `[]`, and impl-r3 ran a temporary red with 4 of 4 failing |
| "any construct outside the list fails the test" (general.md _Guards_ rule 5)                                            | **does not hold for `file_problems`** (finding 1)                                                                                        |
| KL14 (task doc :115)                                                                                                    | true. It claims nothing about closing the file                                                                                           |
| `control/mod.rs` doc :15-19, `schema_tests.rs` doc :33-36, plan G1-6 row (:95)                                          | false in the closing-the-file clauses (finding 1)                                                                                        |
| merge 60efcc7: `packaging/bundle.sh`, `check-bundle.sh`, `app.md` ocui/control lines; `known-failures.md` KF-003/KF-018 | survived                                                                                                                                 |

## Findings

### 1. G1-6 `file_problems`: the default lets through every construct it does not classify, so hidden serde impls and hidden serde-deriving items pass (same class as r2 F1 and r1-sec F1; fail-open default at `crates/core/src/control/schema_tests.rs:1025-1043`)

- **Where:** `file_problems` (`schema_tests.rs:1006-1058`).
  - It flags an `impl` only when the trait's last path segment is the literal `Serialize` or `Deserialize` (:1025-1033).
  - It skips every other item kind with `_ => continue` (:1038), so `const` / `fn` / `static` bodies and `macro_rules!` invocations are never walked.
  - It counts an item as serde-deriving only when a derive's last segment is spelled `Serialize` or `Deserialize` (:1040-1043).
- **Not closed:** this check is the "closed world of `control/mod.rs`" step. The human decision asked that any construct outside the list fail (rule 5). Here it recognises two names and passes everything else.
- **Reproduced:** a temporary integration test (a copy of `schema_tests.rs` plus `made.rs`, deleted) called `file_problems("m", items, &[], &["Name"])`. It returned `[]` for:
  - A1: `use serde::Serialize as Ser; struct S(String); impl Ser for S {}`
  - A2: `const _: () = { impl serde::Serialize for S {} };`
  - A3: an impl inside a `fn` body
  - A5: a `macro_rules!` that defines a `#[derive(Serialize, Deserialize)]` enum with a `cookie` field, then invokes it
  - A6: `use serde::{Serialize as Ser, Deserialize as De}; #[derive(Ser, De)] #[serde(into = "String")] struct Hidden(String);`
  - End to end (C0): `file_problems` on a parsed file holding an aliased-trait `Sneaky` and a const-block `SneakyObj` impl reported neither.
- **Impact, bounded:**
  - A hidden impl that writes a key is still caught. It reaches `serialize_struct`, so the recorder keys it by path and `unlisted type` fires (C2).
  - What escapes is a value written as a string by a type inside `control/mod.rs` (C1: recorder saw only the enclosing type).
  - So the key invariant holds. The guard's stated check and the claims built on it are false:
    - `control/mod.rs:15-18`: "every serde-deriving item in this file is a table row or one of three `String` newtypes … no serde impl here is hand-written"
    - `schema_tests.rs:33-36`: "[`file_problems`] refuses … a serde-deriving item … and any hand-written `Serialize` or `Deserialize` impl"
    - plan G1-6 row (:95): "`file_problems()` refuses any other serde-deriving item in `control/mod.rs` and any hand-written serde impl there"
  - KL14 names values only for types _outside_ `control/mod.rs`.
- **What "fixed" looks like:** the default refuses. For example, walk every item, nested ones included (`syn::visit`, or refuse `Item::Const` / `Item::Fn` / `Item::Static` bodies that hold items), and add these closed lists, each with a refusing default:
  - item kinds allowed in `control/mod.rs` (`Item::Macro` refused or allow-listed by name)
  - trait impls allowed, by trait path: `From`, `TryFrom`, `fmt::Debug`, `fmt::Display`, … plus inherent impls; anything else, `Ser` included, refused
  - `use` items: no `as` rename of serde items, and no glob import of serde modules
  - derive names (`Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Serialize`, `Deserialize`, `thiserror::Error`, …), so `Ser` / `De` is refused
  - add T-SC7b rows A1, A2, A3, A5, A6 and a made-in-test unknown construct
  - Or, if the human prefers, narrow the three claims and extend KL14. That conflicts with option 1 ("any construct outside the list fails").
- **Class:** a guard over an open set that recognises named bad shapes and passes the rest (rule 5). **Same class as r2 F1** (orchestrator: the change-the-approach rule applies).
- `needs permanent test` (wording guard on a `security_sensitive` task). Probe, as T-SC7b rows:

```rust
for src in [
  "use serde::Serialize as Ser; struct S(String); impl Ser for S {}",
  "struct S(String); const _: () = { impl serde::Serialize for S {} };",
  "struct S(String); fn f() { impl serde::Serialize for S {} }",
  "macro_rules! m { () => { #[derive(Serialize, Deserialize)] pub enum Leak { A { cookie: String } } } } m!();",
  "use serde::{Serialize as Ser, Deserialize as De}; #[derive(Ser, De)] #[serde(into = \"String\")] struct Hidden(String);",
] {
  let f = syn::parse_file(src).unwrap();
  assert!(!file_problems("m", &f.items, &[], &["Name"]).is_empty(), "{src}"); // today: [] for all five
}
```

| shape                                                         | result                                              |
| ------------------------------------------------------------- | --------------------------------------------------- |
| A1 impl of a `use … as` alias of `serde::Serialize`           | **not caught** (`[]`)                               |
| A2 impl inside `const _: () = { … }`                          | **not caught** (`[]`)                               |
| A3 impl inside a `fn` body                                    | **not caught** (`[]`)                               |
| A5 serde-deriving enum defined by `macro_rules!`              | **not caught** (`[]`)                               |
| A6 derives by alias (`Ser`, `De`) on a non-row item           | **not caught** (`[]`)                               |
| A4 `impl ::serde::ser::Serialize`                             | caught                                              |
| A7 `#[derive(serde::Serialize, serde::Deserialize)]` unlisted | caught                                              |
| A8 impl in an inline `mod`                                    | caught                                              |
| A9 `extern crate serde as s; impl s::Serialize`               | caught (last segment)                               |
| A10 `use serde::ser::*; impl Serialize`                       | caught (last segment)                               |
| C2 hidden const-block impl that writes a `cookie` struct      | caught by the recorder (`unlisted type …SneakyObj`) |

## Probes (new)

| probe                                                           | result                                                                                                                 |
| --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| B1 `tag = "type"` newtype variant over a struct row             | refused (`serialized as serde type ["Inner"]`, `never reached`)                                                        |
| B2 struct row field `#[serde(skip_deserializing)]`              | refused (attribute)                                                                                                    |
| B3 `#[cfg_attr(all(), serde(skip_deserializing))]` on a variant | refused (`cfg_attr`, variant-list mismatch)                                                                            |
| B4 unit struct as a struct row                                  | refused (`not a struct to serde`, `not a Struct item`)                                                                 |
| B5 generic struct row `Wrap<u32>`                               | refused (fail-closed: name, `0 items`)                                                                                 |
| B6 `Box<row>` field                                             | refused (fail-closed: `unlisted type alloc::boxed::Box<…>`)                                                            |
| B7 foreign `StopKind` sampled against the real `StopKind` row   | refused (`unlisted type …other::StopKind`, `never reached`)                                                            |
| B8 `rename = "StopKind"` type as its own row, sampled in full   | refused (`serialized as serde type`, `rename` attribute)                                                               |
| real record + `TYPES()` through the probe copy                  | `[]` (matches T-SC3)                                                                                                   |
| A1–A10, C0–C2                                                   | finding 1                                                                                                              |
| `gitleaks git . --log-opts=origin/dev..HEAD`                    | no leaks                                                                                                               |
| `node scripts/claims-scan.mjs`                                  | 179 lines. The round-3 lines are cleared per impl-r3 _Notes_ except the three closing-the-file claims finding 1 breaks |

## Not reviewed (scoped)

- Everything outside r2 F1 and its class: the CLI, the Agent control socket, the Helper paths, and the rest of the Threat & Probe Matrix.
- `test-related` (run: quick).
- `make security`: not rerun. impl-r3-final shows exit 0 at 60efcc7; ad47b74 is docs-only on top.

## Non-blocking notes

- accept: the derive check matches by last path segment (impl-r3 residual). An aliased non-serde `Serialize` derive on a row is refused by "derive does not name both" only when it is spelled differently. This is a sibling of finding 1, and the same fix (closed derive and `use` lists) covers it.
- accept: `origin/dev` is 11 commits ahead (task 038: `crates/agent/src/profiles.rs`, docs). That is outside this task's paths, so not a finding.

## Commands run

| command                                                                                                      | exit                                                |
| ------------------------------------------------------------------------------------------------------------ | --------------------------------------------------- |
| `git fetch origin`                                                                                           | 0                                                   |
| `node scripts/test-evidence.mjs check --app app --task-doc …036-command-line-companion-ocui.md`              | 1 (reuse: no)                                       |
| `make x CMD="cargo nextest run -p ocui-core control::"` / the same through plain `cargo`                     | denied by the permission classifier (not run)       |
| `cargo nextest run -p ocui-core control::schema_tests`                                                       | 0 (16 passed)                                       |
| `cargo nextest run -p ocui-core control::`                                                                   | 0 (26 passed)                                       |
| `cargo clippy -p ocui-core --all-targets --all-features -- -D warnings`                                      | 0                                                   |
| `cargo fmt --all --check`                                                                                    | 0                                                   |
| `cargo nextest run -p ocui-core --test boundaries`                                                           | 100 (KF-003, KF-018 only)                           |
| `cargo nextest run -p ocui-core --test zz_rev3_probe --no-capture` (temporary probe, deleted)                | 0 (first two builds 101 on probe visibility errors) |
| `node scripts/claims-scan.mjs`                                                                               | 0                                                   |
| `gitleaks git . --log-opts="origin/dev..HEAD" --no-banner`                                                   | 0                                                   |
| `git diff origin/dev...HEAD -- packaging/ app.md known-failures.md`; `git rev-list --count HEAD..origin/dev` | 0                                                   |
