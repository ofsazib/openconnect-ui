# 036 — review, round 4

verdict: FAIL
mode: scoped
pass_sha: a4d978df37c1779144f07f41add43712295c7faf

run: quick · branch `task/036-command-line-companion-ocui` · base `origin/dev` · round 4. Scope: r3 F1 and its class, checked against the human decision (option 2: narrow the claim). Round-4 code is cd83db5, on top of b9ea605 (Known limit 14). The merge 6dcbb5a was glanced at.

The full gate was not run, by policy. `test-related` was not run either, because run: quick forbids it.

## 4.0 reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests (4.1)

| set                                                                              | result                                                                       |
| -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `cargo nextest run -p ocui-core control::`                                       | 27 passed, including T-SC7, T-SC7b and T-SC7c `file_check_limit_shapes_pass` |
| `cargo nextest run -p agent --test control_flow`                                 | 14 passed (`helper_setup: None`)                                             |
| `cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings` | 0                                                                            |
| `cargo fmt --all --check`                                                        | 0                                                                            |

4.2: not run (run: quick).

## r3 F1 re-check (option 2)

| requirement                                                                                                   | result                                                                                                                                                                                                                                                                                                                                                              |
| ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| No stricter refusals in `file_problems` (code unchanged)                                                      | holds. The diff b9ea605..cd83db5 touches only docstrings in `file_problems`                                                                                                                                                                                                                                                                                         |
| The three r3-false claims (`mod.rs` doc, `schema_tests.rs` doc step 3, plan G1-6 row) narrowed                | narrowed, but still false as written for shapes outside the five listed (finding 1)                                                                                                                                                                                                                                                                                 |
| The `file_problems`, T-SC7 and T-SC7b docstrings                                                              | `file_problems` and T-SC7b are true. T-SC7 is false for a `cfg_attr` derive (finding 1)                                                                                                                                                                                                                                                                             |
| The five r3 shapes are stated in KL14 (:115), the threat model, the plan G1-6 row and the T&P row (:197)      | stated                                                                                                                                                                                                                                                                                                                                                              |
| T-SC7c pins A1, A2, A3, A5 and A6 (each returns `[]`)                                                         | holds. The test was run, and its assertions match the r3 probe                                                                                                                                                                                                                                                                                                      |
| Runtime boundary: strict serde, `deny_unknown_fields`, unknown fields and messages refused, 1..=64 KiB frames | true. Probe R1–R20 below; `FrameLen::from_header` is used by both `control.rs:436` and `cli/app_link.rs:178`                                                                                                                                                                                                                                                        |
| Merge 6dcbb5a: no 036 lines lost                                                                              | holds. Every 036-added line is present in HEAD verbatim (controller.rs 304, runtime/mod.rs 6, README 15, bundle.sh 7, …) or is merged into a combined line that keeps the 036 text (platform/mod.rs:76, lib.rs:20, architecture.md:5, app.md:31/182, check-bundle.sh:11). KF-018 was removed (it passes now via the task 039 allow-lists; impl-r4 `boundaries` 5/5) |

## Findings

### 1. The narrowed `file_problems` claims still say more than the check does: a `cfg_attr` derive, a derive through another path to the `derive` attribute, and impls nested in `static`, trait or impl bodies or in other macro input all pass it but are not listed (same class as r3 F1 and r2 F1: a claim wider than a guard over an open set)

- **Where:** `file_problems` reads two shapes only:
  - attributes whose path is the bare ident `derive` (`schema_tests.rs:873`, `derives()`: `is_ident("derive")`)
  - trait `impl`s at the top level and in inline `mod`s
  - Everything else passes (the `_ => continue` at :1052).
- **The docs still state a closed set:**
  - `crates/core/src/control/mod.rs:17-24`:
    - "refuses a … struct, enum or union whose `derive` names `Serialize`…"
    - "these pass it (T-SC7c): [the five]"
    - "Not checked (Known limit 14): …, and the shapes above"
  - `schema_tests.rs:1252-1255` (T-SC7 docstring): "every top-level struct or enum there whose `derive` names a serde trait is a [`TYPES`] row …"
  - KL14 (task doc :115), threat-model.md:104-107, plan G1-6 row (:95) and T&P row (:197): "matches … by last path segment without walking nested items, so [the five shapes] pass it"
- **Why they are false:** each shape below passes without being on that list. Some are not explained by "last segment / nested" at all: S1 and S2 are top-level and spelled `Serialize`.
- **Reproduced:** a temporary integration test, deleted. It held a copy of `derives`, `attr_problems`, `item_problems`, `item_ident`, `path_text` and `file_problems` (schema_tests.rs:195-209, 765-956, 1013-1073) and called `file_problems("m", items, &[], &["Name"])`.
- **Impact:** same bound as r3. A key that is written is still caught by the recorder; values are not. The gap itself is accepted. Only the stated set is wrong.
- **Fixed looks like (doc only; the code is right per the human decision):** describe what the check reads, and say everything else passes, with the list given as examples. Replacements:
  - `mod.rs:17-18`: "whose `derive` names" → "whose `#[derive(…)]` attribute (path spelled `derive`) names"
  - `mod.rs:20-21`: "It does not resolve names or walk nested items, so these pass it (T-SC7c):" → "It reads nothing else (no name resolution, no nested items, no `cfg_attr`), so everything else passes it, for example (T-SC7c):"
  - `mod.rs:23-24`: "and the shapes above" → "and every shape that source check does not read"
  - `schema_tests.rs:36`: "names `Serialize`" → "names, in a `#[derive(…)]` attribute, `Serialize`"
  - `schema_tests.rs:39`: "so these shapes pass" → "so these shapes, among others, pass"
  - T-SC7 docstring `:1253`: "whose `derive` names a serde trait" → "whose `#[derive(…)]` attribute names a serde trait"
  - KL14, threat-model.md:105-107, plan :95 and :197:
    - "so these shapes pass it:" / "so … pass it" → "and reads nothing else, so everything else passes it, for example:"
    - and append "a derive inside `cfg_attr`; an impl inside a `static`, a trait or impl body, or another macro's input"
  - Optionally add S1 to T-SC7c.
- **Class:** a stated limit enumerated by hand over an open set. Rule: state the closed set the check reads and admit the rest, never the open complement.

| shape                                                                                                | result                                               |
| ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| S1 `#[cfg_attr(all(), derive(serde::Serialize, serde::Deserialize))] struct Leak { cookie: String }` | **passes** (`[]`), not listed                        |
| S2 `#[core::prelude::v1::derive(serde::Serialize)] struct Leak { … }`                                | **passes** (`[]`), not listed                        |
| S4 impl inside a `static X: () = { … }` initializer                                                  | **passes**, not listed (only `const _` / `fn` named) |
| S5 impl inside a trait's default `fn` body                                                           | **passes**, not listed                               |
| S7 `some_macro! { #[derive(Serialize)] struct L { cookie: String } }` (not `macro_rules!`)           | **passes**, not listed                               |
| S8 impl inside an inherent impl's associated `const`                                                 | **passes**, not listed                               |
| S6 `use serde::Serialize as Serialize2; #[derive(Serialize2)]`                                       | passes (listed: aliased derive)                      |
| S3 impl in `mod a { mod b { … } }`                                                                   | refused                                              |
| S9 `extern crate serde as s; #[derive(s::Serialize)]`                                                | refused (last segment)                               |
| S10 `impl ::serde::ser::Serialize`                                                                   | refused                                              |
| S11 inline-mod `#[derive(Deserialize)]`                                                              | refused                                              |
| S12 `#[derive(Serialize)] union`                                                                     | refused                                              |

## Probes (new)

| probe                                                                              | result                                                                                               |
| ---------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| R1 `decode_request` `Hello` + extra key `x`                                        | `Malformed`                                                                                          |
| R2 `List` + `password`; R3 `Disconnect` + `cookie`                                 | `Malformed`                                                                                          |
| R4 `Connect` `"Default"` + `pin`                                                   | `Malformed`                                                                                          |
| R5 `Connect` `{"Name":"work","cookie":"c"}` (2-key externally tagged)              | `Malformed`                                                                                          |
| R6 `Connect` `{"Cookie":"c"}` (unknown `Target` variant)                           | `Malformed`                                                                                          |
| R7 `Connect` `{"Default":null,"x":1}`                                              | `Malformed`                                                                                          |
| R8 `{"type":"Status"}`                                                             | `UnknownMessage`                                                                                     |
| R9 duplicate `version`; R10 duplicate `type`; R11 JSON array                       | `Malformed`                                                                                          |
| R12–R14 valid `Hello`, `List`, `Connect` Default / Name                            | `Ok`                                                                                                 |
| R15 `decode_reply` `Hello` + extra key                                             | `Malformed`                                                                                          |
| R16 `Profiles` with `ListedProfile` + `cookie`                                     | `Malformed`                                                                                          |
| R17 `Profiles` + top-level `password`                                              | `Malformed`                                                                                          |
| R18 `helper: "Sideways"`                                                           | `Malformed`                                                                                          |
| R19 reply `{"type":"Secret","cookie":"c"}`                                         | `Malformed` (refused; reported as Malformed, not UnknownMessage, which matches `decode_reply`'s doc) |
| S1–S12 `file_problems` siblings                                                    | finding 1                                                                                            |
| merge 6dcbb5a line-survival check (036 `+` lines at merge-base..6dcbb5a^1 vs HEAD) | no loss                                                                                              |

## Not reviewed (scoped)

- Everything outside r3 F1 and its class: CLI behaviour, control-socket concurrency and peer checks, Helper paths, and the rest of the Threat & Probe Matrix.
- The behaviour that tasks 029/038/039 brought in (only checked that 036 lines survived).
- `test-related` and the full gate (run: quick).
- `make security`: not rerun. impl-r4 shows red only on KF-019 (yanked `sha2`, on origin/dev too) and branch-scoped gitleaks clean.

## Non-blocking notes

- accept: plan :597 (Fix Round 3 self-review, "= every serde-deriving item of `control/mod.rs` (T-SC7 asserts it)") is round-3 history. :608 supersedes it.
- accept: `decode_reply` reports an unknown reply `type` as `Malformed`. It is still refused, so "unknown messages refused" holds.

## Commands run

| command                                                                                                        | exit          |
| -------------------------------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`                                                                                             | 0             |
| `make x CMD="cargo nextest run -p ocui-core --test zz_rev4_probe --no-capture"` (temporary probe, deleted)     | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc …036-command-line-companion-ocui.md`                | 1 (reuse: no) |
| `make x CMD="cargo nextest run -p ocui-core control::"`                                                        | 0 (27 passed) |
| `make x CMD="cargo nextest run -p agent --test control_flow"`                                                  | 0 (14 passed) |
| `make x CMD="cargo fmt --all --check"`                                                                         | 0             |
| `make x CMD="cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings"`                  | 0             |
| `node scripts/claims-scan.mjs`                                                                                 | 0             |
| `git diff b9ea605..cd83db5`; `git diff --word-diff 6dcbb5a^1 HEAD -- <merged files>`; merge-line survival loop | 0             |
