# 036 — review, round 5

verdict: FAIL
mode: scoped
pass_sha: 5105a5454d7b2c75745f8c4282cae282c6877dcf

run: quick · branch `task/036-command-line-companion-ocui` · base `origin/dev` · round 5 (MAX_ROUNDS). Scope: r4 F1 and its class, against the human decision (apply the r4 reviewer's old → new text, doc only, `file_problems` logic unchanged). Round-5 commit 2e93c76; diff reviewed `a4d978d..HEAD` (the 031.01 merge 962e43b only checked for overlap with the scope: none).

The full gate was not run, by policy. `test-related` was not run either, because run: quick forbids it.

## 4.0 reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests (4.1)

| set                                                                     | result                                                                                            |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `cargo nextest run -p ocui-core control::`                              | 27 passed, incl. T-SC7, T-SC7b, T-SC7c (with the new S1 row)                                      |
| `cargo fmt --all --check`                                               | 0                                                                                                 |
| `cargo clippy -p ocui-core --all-targets --all-features -- -D warnings` | 0 (only the existing `clippy.toml` `LocalPeerPid` unreachable-path config warning, not this diff) |

4.2: not run (run: quick).

## r4 F1 re-check

| requirement                                                                                                                                                                                    | result                                                                                                                    |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `file_problems` logic unchanged                                                                                                                                                                | holds: 2e93c76 touches only comments in `schema_tests.rs` plus one T-SC7c table row                                       |
| `mod.rs` module doc: r4 replacements (`#[derive(…)]` attribute, path spelled `derive`; "reads nothing else … for example"; "every shape that source check does not read")                      | applied verbatim, plus the r4 shapes as examples                                                                          |
| `schema_tests.rs` step 3 ("names, in a `#[derive(…)]` attribute"; "among others")                                                                                                              | applied                                                                                                                   |
| `schema_tests.rs` threat line                                                                                                                                                                  | "every shape [`file_problems`] does not read passes it unseen (step 3 names examples)": open, true                        |
| T-SC7 docstring                                                                                                                                                                                | r4 text applied                                                                                                           |
| T-SC7c docstring                                                                                                                                                                               | "some shapes … does not read pass it": not a closed list; true                                                            |
| T-SC7c S1 row                                                                                                                                                                                  | present, run, returns `[]` (matches r4 S1 exactly)                                                                        |
| KL14 (task doc :115), threat-model.md:104-109, plan T&P row :197                                                                                                                               | "reads nothing else, so everything else passes it, for example: …" + r4 shapes: holds                                     |
| plan G1-6 row :95                                                                                                                                                                              | "so everything else passes it, for example" applied, but the refusal clause still says "whose `derive` names" (finding 1) |
| `file_problems` docstring `schema_tests.rs:1015-1020`                                                                                                                                          | not updated; still "whose `derive` names … must be a row" (finding 1)                                                     |
| grep for other closed-list lines (`five shapes`, `shapes above`, `these pass`, `shapes pass`, `aliased derives`, `derive` names, `file_problems`, `T-SC7c`, excluding rev/imp/orch/usage logs) | only the two lines of finding 1, plus history in plan Fix Round 3/4 sections (note)                                       |

## Findings

### 1. [wording] Two siblings of the r4 `derive` replacement were missed: the `file_problems` docstring and the plan G1-6 row still say "whose `derive` names", which a derive written through another path to the `derive` attribute breaks

- **Where:**
  - `crates/core/src/control/schema_tests.rs:1016` (the `file_problems` docstring, the check's own definition): "names matched by last path segment: a struct, enum or union whose `derive` names `Serialize` or `Deserialize` must be a row of `table` …"
  - `docs/03-backlog/tasks/p03-hardening-release/036-log-plan.md:95` (G1-6 row): "refuses a struct/enum/union whose `derive` names `Serialize`/`Deserialize` that is neither a row nor a string newtype"
- **Why false:** `derives()` (`schema_tests.rs:874`) reads only attributes whose path `is_ident("derive")`. Probe P1 `#[core::prelude::v1::derive(serde::Serialize)] struct Leak { cookie: String }` has a derive that names `Serialize` and returns `[]`, so "must be a row" / "refuses" do not hold for it. P6 (nested `cfg_attr`) is the same. `mod.rs:18` already states the exact condition, so the docs now disagree with each other.
- **Code is right** (human decision: logic unchanged); only these two lines are wrong. Replacements:
  - `schema_tests.rs:1016`: "a struct, enum or union whose `derive` names" → "a struct, enum or union whose `#[derive(…)]` attribute (path spelled `derive`) names"
  - `036-log-plan.md:95`: "refuses a struct/enum/union whose `derive` names `Serialize`/`Deserialize`" → "refuses a struct/enum/union whose `#[derive(…)]` attribute (path spelled `derive`) names `Serialize`/`Deserialize`"
- **Class:** r4 F1 (a claim wider than the check); the r4 replacement list named `mod.rs:17-18` but not these two siblings, and the r5 grep patterns did not include "`derive` names".

| shape (temporary copy of `derives`, `path_text`, `item_ident`, `file_problems`; `file_problems("m", items, &[], &[])`) | result                                                   |
| ---------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| P1 `#[core::prelude::v1::derive(serde::Serialize)] struct Leak { cookie: String }`                                     | `[]`: breaks the two lines above                         |
| P6 `#[cfg_attr(all(), cfg_attr(all(), derive(Serialize)))] struct L;`                                                  | `[]`: passes (covered by "no `cfg_attr`" in `mod.rs`)    |
| P2 `#[derive(serde::Serialize)] struct Leak`                                                                           | refused                                                  |
| P3 `mod a { mod b { #[derive(Deserialize)] struct L; } }`                                                              | refused (inline modules, recursive)                      |
| P4 `mod a { impl<'de> serde::Deserialize<'de> for X {} }`                                                              | refused                                                  |
| P5 `#[derive(Serialize)] union U`                                                                                      | refused                                                  |
| P7 impl in `static`; P8 impl in a trait default `fn`; P9 `some_macro! { … }`; P10 impl in an inherent impl's `const`   | `[]` each, all listed as examples now                    |
| P12 `#[path = "x.rs"] mod x;` (out-of-line)                                                                            | `[]`: covered by "inline modules" / "reads nothing else" |

## Probes (new)

| probe               | result                                                   |
| ------------------- | -------------------------------------------------------- |
| P1–P12 above        | finding 1 for P1; every other result matches the r5 text |
| T-SC7c S1 (in-tree) | `[]`, pass                                               |

## Not reviewed (scoped)

- Everything outside r4 F1 and its class: CLI behaviour, control socket, Helper paths, the rest of the Threat & Probe Matrix, the 031.01 merge content.
- `test-related` and the full gate (run: quick).
- `make security`: not rerun; impl-r5 shows red only on KF-019 (yanked `sha2`, same on origin/dev) and branch gitleaks clean.

## Non-blocking notes

- accept: plan :536 (Fix Round 3 design, "`file_problems` closes `control/mod.rs` itself … any hand-written impl is refused") and :615-617 are round history, superseded by Fix Round 4/5 (same as r4's note on :597).
- accept: KL14 and the threat model say "recognises a serde impl or derive only by its last path segment … and reads nothing else" without "path spelled `derive`"; "only" plus "reads nothing else" keeps them true (orchestrator text per the human decision).
- note: `schema_tests.rs:51` is 113 columns (the reflowed threat line); no tool enforces comment width (fmt 0). Reflow if touched again.

## Commands run

| command                                                                                                    | exit                                      |
| ---------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `git fetch origin`                                                                                         | 0                                         |
| `node scripts/test-evidence.mjs check --app app --task-doc …036-command-line-companion-ocui.md`            | 1 (reuse: no)                             |
| `make x CMD="cargo nextest run -p ocui-core control::"`                                                    | 0 (27 passed)                             |
| `make x CMD="cargo fmt --all --check"`                                                                     | 0                                         |
| `make x CMD="cargo clippy -p ocui-core --all-targets --all-features -- -D warnings"`                       | 0                                         |
| `make x CMD="cargo nextest run -p ocui-core --test zz_rev5_probe --no-capture"` (temporary probe, deleted) | 101 (first write, bad line range), then 0 |
| `node scripts/claims-scan.mjs`                                                                             | 0                                         |
| `git diff 2e93c76^..2e93c76`; `git grep` closed-list sweep                                                 | 0                                         |
