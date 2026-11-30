# 036 — implementation, round 3 (fix, full)

run: quick · mode: fix · approach: change · branch `task/036-command-line-companion-ocui` · code SHA `447b8d2`

Plan: `036-log-plan.md` → _Fix Round 3_ (approach pick, sibling table, Test table additions, KL14, Doc fixes, Self-review).

## Commands run

| command | exit | SHA |
| ------- | ---- | --- |
| red: the reviewer's probe as 4 temporary tests (`zz_red_probe*`: (a) internal, (a) external, (b) struct row, (c) other-module `StopKind` + real table) → `make x CMD="cargo nextest run -p ocui-core control::schema_tests::zz_red --no-fail-fast"` (file restored after) | 100 (4 of 4 FAIL: `problems` returned `[]`) | 90b228f + uncommitted (reverted) |
| mutation: `#[serde(skip_deserializing)]` on `ControlReply::NotConnected` → `cargo nextest run -p ocui-core control::schema_tests` (reverted) | 100 (T-SC3: attribute refused + list mismatch + `variants serde does not list`; T-SC4: reply list 10) | a119ed4 + uncommitted (reverted) |
| mutation: `#[cfg_attr(not(test), serde(skip_deserializing))]` on `NotConnected` (reverted) | 100 (T-SC3: `attribute \`cfg_attr\` not allowed`) | a119ed4 + uncommitted (reverted) |
| mutation: `#[serde(rename_all = "lowercase")]` on `StopKind` (reverted) | 100 (T-SC3: attribute refused + list mismatch) | a119ed4 + uncommitted (reverted) |
| mutation: new `#[derive(Serialize, Deserialize)] pub enum Extra` in `control/mod.rs` (reverted) | 100 (T-SC7: `ocui_core::control::Extra: derives serde but is neither a table row nor a string newtype`) | a119ed4 + uncommitted (reverted) |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`; origin/dev +2 docs-only commits) | a119ed4 |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core control::"` (clean tree) | 0 (26 passed) | 447b8d2 |
| `make security` | 2: only `gitleaks (commits)` → 847d4e6 (`031-log-plan.md`) and 0884923 (`packaging/bundled-paths.txt`), neither on this branch (`git merge-base --is-ancestor` false), KF-017; cargo audit, cargo deny, osv-scanner, semgrep clean | 447b8d2 |
| `gitleaks git . --log-opts=origin/dev..HEAD --no-banner` | 0 (no leaks) | 447b8d2 |
| `node scripts/claims-scan.mjs` | 0 (168 lines; this round's cleared under _Notes_) | 447b8d2 |

| file edited | what |
| ----------- | ---- |
| `crates/core/Cargo.toml`, `Cargo.lock` | `syn.workspace = true` dev-dependency |
| `crates/core/src/control/schema_tests.rs` | path-keyed rows and recorder, `serde_struct_name`, both-way variant check, serde-name check, `source_problems` / `item_problems` / `attr_problems` / `file_problems` / `guard`, allow-lists, T-SC7, T-SC7b, T-SC8, T-SC8b, T-SC9, T-SC9b; T-SC3..T-SC5e updated; module doc |
| `crates/core/src/control/schema_tests/made.rs` (new) | test-made types moved from the inline `mod made`, plus `SkipDe`, `Ext`, `Kindy`, `other::StopKind`, `Rep`, `Renamed`, `RepRenamed`, `Untagged`, `Adjacent` |
| `crates/core/src/control/mod.rs` | module doc lines 11–19 |
| `036-log-plan.md` | G1-6 Guards row, AC7 Test row, _Fix Round 3_ |

## Not run

| what | why |
| ---- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| ------- | ----- | ---------------- | -------------- |
| r2 F1 (a) skip variant | guard completeness from a source that can disagree with what is serialized | every serde key on item / variant / field × enum / struct / newtype (`skip*`, `rename*`, `alias`, `other`, `untagged`, `tag`, `content`, `from`/`into`/`try_from`, `remote`, `bound`, `transparent`, `default`, `flatten`, `with`, `serialize_with`, `skip_serializing_if`), `cfg`, `cfg_attr`, made-up attribute and key | T-SC8 (closed allow-list, 39 + 3 rows), T-SC9 |
| r2 F1 (b) wrong-kind row | same | `tag = "kind"`, untagged, adjacently tagged, tuple struct, struct as enum / newtype | T-SC5e, T-SC9, T-SC9b, T-SC8 kind rows |
| r2 F1 (c) name collision | same | other-module same name, `rename` to a listed name (unlisted and as a row), `&T` / `Option<T>` / `Vec<T>` paths, `<map>` | T-SC9, T-SC3 (real paths), T-SC5c |
| file-level | same | new serde item, `Deserialize`-only item, bad newtype, hand-written `Serialize` / `Deserialize` impl, inline module | T-SC7, T-SC7b |
| app-wide | same | `grep -rln -e "fn problems" -e serde_variants -e ALLOWED_KEYS crates` → `control/schema_tests.rs` only | — |

## Notes

| line | cleared by |
| ---- | ---------- |
| `schema_tests.rs:8-45` module doc (4 steps, every default refuses, KL14, `type_name` fail-closed) | step 1–2: T-SC3, T-SC5a..e, T-SC9; step 3: T-SC8, T-SC8b, T-SC9, T-SC9b; file check: T-SC7, T-SC7b; "two impls do not compile": Rust coherence (E0119) given the derive T-SC8 requires; `type_name` line: `sources()` resolution refuses an unresolvable path (T-SC8b `no module path` / `no parsed source`) |
| `schema_tests.rs` "an adjacently tagged enum does [call `deserialize_struct`]" | T-SC9b `serde_struct_name::<Adjacent>() == Ok("Adjacent")` |
| `control/mod.rs:11-19` | T-SC1, T-SC3, T-SC7; KL14 in the same sentence |
| `036-log-plan.md:95` G1-6 row | the tests named in its default-branch column |
| `036-log-plan.md:535` approach pick | as the G1-6 row; `&` stripping: `rust_path` (T-SC3 reaches `ListedProfile` through `Vec`) |
| `036-log-plan.md:539`, `:600` sibling grep | the `grep` in the Class sweep row |
| `036-log-plan.md:554` T-SC8 row count | 39 `ATTR_ROWS` + 3 derive rows |
| `036-log-plan.md:596` "8 rows + 3 = every serde-deriving item" | T-SC7 on the real file |
| `036-log-plan.md:601` doc-fix grep | `grep -rn -e untagged -e "Known limit 14" docs crates` |

| for the orchestrator | |
| -------------------- | - |
| Doc fix (task doc, not edited by the implementer) | replace line 115 of `036-command-line-companion-ocui.md` (Known limit 14) with: `  14. The schema test (G1-6, ocui_core::control schema_tests) checks the shape of the control messages: the Rust types they reach (a closed table, by full path), every enum variant (serde's derived Deserialize list, equal to the parsed source's), the serde attributes on those types (a closed allow-list, parsed) and the JSON keys. It does not check values: a name, reason text, host, Profile id, IP address or version a message holds is data, not a key; and a type outside control/mod.rs that serializes as a string or number (ProfileId, IpAddr today) is not parsed (review r1-sec F1, r2 F1).` (also in plan _Fix Round 3_ → _Doc fixes_ row 1) |
| Approach pick | closed lists with refusing defaults: rows and record keyed by full Rust path; `syn`-parsed serde attribute allow-list (item / variant / field); parsed item kind proves a struct row; closed-world check of `control/mod.rs`; no new third-party crate (`syn` already a workspace dependency) |
| Hostile-review probes run | (1) the struct probe alone passes an adjacently tagged enum → the parsed item kind is the proof, asserted in T-SC9b and stated in the doc; (2) KL14 first named only types outside `control/mod.rs`, but the three `String` newtypes' values are not checked either → narrowed to "values" (commit 447b8d2); (3) `Vec<T>` hands serde `&T` → `rust_path` strips `&`, else T-SC3 failed on `&ListedProfile` (fail-closed, fixed) |
| Residual (not a claim) | derives are matched by last path segment (`Serialize`, `Deserialize`); `control/mod.rs` imports them from `serde` |
| KF-017 | `make security` red only on `gitleaks (commits)`: 847d4e6 and 0884923, neither on this branch; branch-scoped gitleaks exit 0 |
| `app.md:161` | cites "task 036 Known limit 14" only; still true with the new text |
