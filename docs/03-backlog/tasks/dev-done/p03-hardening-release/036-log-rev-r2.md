# 036 — review, round 2

verdict: FAIL
mode: normal
pass_sha: f8c804217f5d5d9c33a2e55fe816dc91a2404b8c

run: quick · branch `task/036-command-line-companion-ocui` · base `origin/dev` · round 2 (blocking rules of _Round 2 and later_; changed since r1 `pass_sha` 3b1731c: `control/schema_tests.rs`, `control/mod.rs`, `control_flow.rs`, controller.rs doc line, app.md, task doc KL14).

Full gate not run, by policy; scoped to the diff via test-related — and `test-related` itself not run (run: quick forbids it).

## 4.0 reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests (4.1)

| set                                                                                                                               | result    |
| --------------------------------------------------------------------------------------------------------------------------------- | --------- |
| `cargo nextest run -p ocui-core control::` (T-SC1..T-SC6 + control tests)                                                         | 20 passed |
| `cargo nextest run -p agent --test control_flow` (incl. `disconnect_closes_the_otp_dialog`, `disconnect_closes_the_trust_dialog`) | 14 passed |
| `cargo nextest run -p agent --test control_socket`                                                                                | 15 passed |
| `cargo nextest run -p cli`                                                                                                        | 28 passed |
| `cargo nextest run -p ocui-core ui_model::cli`                                                                                    | 14 passed |
| `cargo clippy -p ocui-core -p agent --all-targets --all-features -D warnings`; `cargo fmt --all --check`                          | 0 / 0     |

4.2: not run (run: quick).

## Findings

### 1. G1-6 schema guard: three more shapes leave an enum variant unserialized while T-SC3 passes (same class as r1-sec F1; fail-open default at `schema_tests.rs:581` and the Deserialize-only variant source at `:101`)

- Where: `crates/core/src/control/schema_tests.rs` — `problems` `Some((_, Kind::Struct)) => {}` (:581) accepts any type that recorded no variant; `serde_variants` (:101) reads variants only from the derived `Deserialize`; the table lookup (:576) matches by serde's bare name string, not by type.
- What: the guard's claim (module doc :14-19, plan G1-6 row, KL14) is that every enum reached is read from serde and the only gaps are a hand-written `Serialize` and `#[serde(untagged)]`. Three derived shapes outside KL14 pass with a `Leak { cookie }` variant never serialized (so its keys are never checked):
  - **(a) a variant marked `#[serde(skip_deserializing)]`**: absent from the Deserialize list, so `met == all` with it unsampled. `ControlReply` is only serialized by the Agent, so a serialize-only reply variant is exactly the shape that would carry data out over the socket.
  - **(b) an enum internally tagged by a key other than `type` (`#[serde(tag = "kind")]`) given a `struct_row`**: `enum_row` refuses it ("names no serde variant list", T-SC4 even asserts that), which pushes a maintainer to `struct_row`. The `struct_row` check only notices variants recorded through a `type` field, so it accepts the enum.
  - **(c) a second type whose serde name equals a table row** (another module's `StopKind`/`Target`, or `#[serde(rename = "StopKind")]`): its met variants merge into the real row's set, which is complete, so its unsampled `Leak` passes. Not hypothetical naming: `crates/core/src/killswitch/controller.rs:131` and `crates/agent/src/platform/keychain.rs:57` already define other `enum Target`s.
- Reproduced: a temporary integration test (copy of `schema_tests.rs` + the types below, deleted). `problems(...)` returned `[]` for (a) tagged and externally tagged, (b) and (c, real `record_all()` + `TYPES()` plus a `Rep { Stopping { what: other::StopKind } }` row). Sibling table below.
- Fixed looks like: the default refuses these shapes, or they are named limits that a check enforces. For example: (a)/(b) a `syn`-parsed check over `control/mod.rs` (a parsed check, not a regex) with a closed allow-list of serde attributes on control types (`tag = "type"`, `deny_unknown_fields`, `try_from`/`into` on the listed string newtypes; anything else, including `skip_*`, `untagged`, another `tag`, `content`, `serialize_with`, `rename`, `flatten`, refused). Or have `struct_row` prove that the type is a struct, using a recording `Deserializer` that must see `deserialize_struct` with the fields serialized and no `deserialize_any`/`deserialize_enum`. (c) Table rows keyed so that a same-named foreign type is caught (e.g. check that every recorded name maps to exactly one reached Rust type through the parsed check), or KL14 extended to name it. Then KL14, the `schema_tests.rs` doc (:14-25), `control/mod.rs:10-15` and the plan's G1-6 row should say exactly what remains. Add permanent T-SC5 rows for (a), (b) and (c).
- Class: guard over an open set whose completeness comes from a source that can disagree with what is serialized (r1-sec F1: hand list → now the Deserialize side / a name string). **Same class as r1-sec F1** (orchestrator: change-the-approach rule).
- `needs permanent test`. Probe (types added to `schema_tests.rs`' `made`-style module, each asserted to give a non-empty `problems`):

```rust
#[derive(Serialize, Deserialize)] #[serde(tag = "type")]
enum SkipDe { Ok { v: u32 }, #[serde(skip_deserializing)] Leak { cookie: String } }
#[derive(Serialize, Deserialize)]
enum Ext { Ok, #[serde(skip_deserializing)] Leak { cookie: String } }
#[derive(Serialize, Deserialize)] #[serde(tag = "kind")]
enum Kindy { Ok { v: u32 }, Leak { cookie: String } }
mod other { #[derive(serde::Serialize, serde::Deserialize)] pub enum StopKind { Disconnect, Leak { cookie: String } } }
#[derive(Serialize, Deserialize)] #[serde(tag = "type")]
enum Rep { Stopping { what: other::StopKind } }
// today all return [] (should be non-empty):
problems(&record(&[SkipDe::Ok { v: 1 }]), &[enum_row::<SkipDe>()]);
problems(&record(&[Ext::Ok]), &[enum_row::<Ext>()]);
problems(&record(&[Kindy::Ok { v: 1 }]), &[struct_row::<Kindy>()]);
// record_all() merged with record(&[Rep::Stopping { what: other::StopKind::Disconnect }]),
// table TYPES() + enum_row::<Rep>()
```

| shape                                                                                                                    | result                                                             |
| ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------ |
| r1 rows 1–6 (new field; unsampled `ControlReply`/`ControlRequest`/`Target` variant; `ListedProfile` field; `None` field) | caught (T-SC1..T-SC6 pass; T-SC5a/b/d assert the refusals)         |
| internally tagged (`type`) variant `skip_deserializing`, unsampled                                                       | **not caught** (`[]`)                                              |
| externally tagged variant `skip_deserializing`, unsampled                                                                | **not caught** (`[]`)                                              |
| `tag = "kind"` enum as `struct_row`, `Leak` unsampled                                                                    | **not caught** (`[]`)                                              |
| `tag = "kind"` enum as `enum_row`                                                                                        | caught (`names no serde variant list`)                             |
| other-module `StopKind` with `Leak`, merged with the real table                                                          | **not caught** (`[]`)                                              |
| adjacently tagged (`tag`, `content`) as `struct_row` / `enum_row`                                                        | caught (`struct Adj met variants`, `unlisted type Ok`) / caught    |
| variant with `#[serde(alias)]`, full samples                                                                             | caught (false positive: `unsampled variants ["Old"]`; fail-closed) |
| `#[serde(transparent)]` newtype over a struct with `cookie`                                                              | caught (`unlisted type Sec`)                                       |
| `#[serde(untagged)]` as `struct_row`                                                                                     | not caught (KL14, stated)                                          |

## Earlier findings and notes, re-checked by id

| item                                                           | result                                                                                                                                                                                                                                                                  |
| -------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r1-sec F1 row 1 (new field on a variant)                       | caught: T-SC1, T-SC2 run, pass                                                                                                                                                                                                                                          |
| r1-sec F1 row 2 (new `ControlReply` variant unsampled)         | caught: T-SC3 on real types, T-SC5a (`Msg: unsampled variants ["Leak"]`)                                                                                                                                                                                                |
| r1-sec F1 row 3 (new `ControlRequest` variant)                 | caught: T-SC3, T-SC4 (`== KNOWN_CONTROL_REQUESTS`)                                                                                                                                                                                                                      |
| r1-sec F1 row 4 (new `Target` variant)                         | caught: T-SC5b                                                                                                                                                                                                                                                          |
| r1-sec F1 row 5 (`ListedProfile` field)                        | caught: T-SC1, T-SC6                                                                                                                                                                                                                                                    |
| r1-sec F1 row 6 (`None` field)                                 | caught: T-SC6, T-SC5d                                                                                                                                                                                                                                                   |
| r1-sec F1 class (other shapes)                                 | **open**: finding 1                                                                                                                                                                                                                                                     |
| r1 accepted note: `close_user_prompts` OTP / trust branches    | done: `disconnect_closes_the_otp_dialog`, `disconnect_closes_the_trust_dialog` run, pass; assertions (`otp_view` None, `take_otp_wish == Close`, 0 `ProvideOtp`; `trust_view` None, wish `Close`, menu re-enabled, 0 `Connect`, re-probe) fail if the branch is removed |
| r1 wording 1 (controller.rs doc line), 2 (app.md `control.rs`) | applied (diff 3b1731c..HEAD)                                                                                                                                                                                                                                            |
| plan _Fix Round 2_ steps 1–3, Test table additions             | built as planned; status `pass` true for the rows run. The G1-6 row's "refuses … a struct row that met a variant" holds only for `type`-tagged / externally tagged enums (finding 1 b)                                                                                  |
| Class sweep (impl log)                                         | present: finding → rule → siblings checked                                                                                                                                                                                                                              |

## Probes (new)

| probe                                               | result                                                                                 |
| --------------------------------------------------- | -------------------------------------------------------------------------------------- |
| schema-guard bypass matrix (12 shapes, table above) | 4 bypasses outside KL14 (finding 1)                                                    |
| `rg` for other types sharing a table row's name     | `Target` ×2 elsewhere (killswitch, keychain)                                           |
| `make security`                                     | exit 2 only on `gitleaks (commits)` (KF-017, `031-log-plan.md` on another branch)      |
| `gitleaks git . --log-opts=origin/dev..HEAD`        | 18 commits, no leaks                                                                   |
| `node scripts/claims-scan.mjs`                      | 148 lines; round-2 lines cleared per impl log except the guard claims finding 1 breaks |

## Non-blocking notes

- accept: T-SC4 asserts `ControlReply`/`CliRefusal`/`ControlError` list sizes only (11/7/9); T-SC3 compares the full sets, so that is enough.

## Commands run

| command                                                                                                                       | exit                                                    |
| ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| `git fetch origin`                                                                                                            | 0                                                       |
| `git diff --stat origin/dev...HEAD`; `git diff 3b1731c HEAD -- <changed paths>`                                               | 0                                                       |
| `node scripts/test-evidence.mjs check --app app --task-doc …036-command-line-companion-ocui.md`                               | 0 (reuse: no)                                           |
| `make x CMD="cargo nextest run -p ocui-core control::"`                                                                       | 0 (20 passed)                                           |
| `make x CMD="cargo nextest run -p agent --test control_flow"`                                                                 | 0 (14 passed)                                           |
| `make x CMD="cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings"`                                 | 0                                                       |
| `make x CMD="cargo fmt --all --check"`                                                                                        | 0                                                       |
| `make x CMD="cargo nextest run -p ocui-core --test zz_rev2_probe_036 rv_probes --no-capture"` (temporary probe file, deleted) | 0 (probe output above; first build 101 on a probe typo) |
| `make x CMD="cargo nextest run -p cli"`                                                                                       | 0 (28 passed)                                           |
| `make x CMD="cargo nextest run -p agent --test control_socket"`                                                               | 0 (15 passed)                                           |
| `make x CMD="cargo nextest run -p ocui-core ui_model::cli"`                                                                   | 0 (14 passed)                                           |
| `node scripts/claims-scan.mjs`                                                                                                | 0                                                       |
| `gitleaks git . --log-opts="origin/dev..HEAD" --no-banner`                                                                    | 0                                                       |
| `make security`                                                                                                               | 2 (gitleaks commits, KF-017)                            |
