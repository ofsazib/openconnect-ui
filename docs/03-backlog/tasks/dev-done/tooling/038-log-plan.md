# 038 — plan

run: quick

## Architecture & Design

Test-only change in the `agent` crate; no product code, thread or IPC change.

| file                                                                                              | change                                                                                                                                 |
| ------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/agent/src/profiles.rs` (`tests::menu_profiles_outcomes`)                                  | oversize file = `ocui_core::profile::MAX_FILE_BYTES + 1` bytes; unsupported version row = `SCHEMA_VERSION + 1` (was literal `99`)      |
| `crates/agent/tests/profiles_startup.rs` (`agent_start_logs_profile_load_failure_without_values`) | unsupported-version row = `SCHEMA_VERSION + 1` (was literal `5`), plus a `const` assertion that `SCHEMA_VERSION + 1` does not overflow |

## Guards

None added or changed.

## Test Table

| source                                                                                                                                           | test                                                                                  | status             |
| ------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------- | ------------------ |
| AC1 / §13 line 1: file of `MAX_FILE_BYTES + 1` bytes → `(0, true)`                                                                               | `profiles::tests::menu_profiles_outcomes` (`with_file(MAX+1 '#' bytes) == (0, true)`) | pass (e56f152)     |
| AC2 boundary: file of exactly `MAX_FILE_BYTES` `#` bytes (a comments-only document decodes to no Profiles, `codec.rs:303`) → `(0, false)`        | `menu_profiles_outcomes` (`with_file(MAX '#' bytes) == (0, false)`)                   | pass (fix round 2) |
| F1 (review r1): at-limit file not refused in the Agent                                                                                           | `menu_profiles_outcomes` (same assertion as the row above)                            | pass (fix round 2) |
| AC1 / §13 line 2: `schema_version = SCHEMA_VERSION + 1` → `profiles_load_failed`, `line 1: field \`schema_version\``, no markers, file unchanged | `agent_start_logs_profile_load_failure_without_values` (row 2)                        | pass (e56f152)     |
| AC1: unsupported version in the menu outcome                                                                                                     | `menu_profiles_outcomes` (`SCHEMA_VERSION + 1` → `(0, true)`)                         | pass (e56f152)     |
| AC1: current version still loads                                                                                                                 | `menu_profiles_outcomes` (`schema_version = 1` file → `(3, false)`, existing)         | pass (e56f152)     |
| §8 overflow of `SCHEMA_VERSION + 1`                                                                                                              | `const _: () = assert!(SCHEMA_VERSION < i64::MAX)` in both files (compile-time)       | pass (e56f152)     |
| §13 (state, event), concurrency, secret types                                                                                                    | N/A — none touched                                                                    | N/A — test-only    |

## Threat & Probe Matrix

| probe                                                                                               | expected                                                                       |
| --------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| grep the two files for other literal copies of the cap / version (`1024`, `schema_version = [2-9]`) | none left except `schema_version = 1` (a valid, migrated version, not a limit) |

## Siblings

`grep -rn "1024 \* 1024\|schema_version = [0-9]" crates/agent` — every hit checked; see round log _Class sweep_.

## Outbound order

N/A — no outbound calls.

## Known limits

- `agent_start_logs_profile_load_failure_without_values` runs the real menu-bar loop and needs a GUI session.

## Doc fixes

None.

## Step-by-Step Instructions

1. `profiles.rs` tests: `use ocui_core::profile::{FILE_NAME, MAX_FILE_BYTES, ProfileInput, SCHEMA_VERSION};`; replace `b"schema_version = 99\n"` with `format!("schema_version = {}\n", SCHEMA_VERSION + 1)`; replace `1024 * 1024 + 1` with `usize::try_from(MAX_FILE_BYTES).unwrap() + 1`; add the const overflow assertion.
2. `profiles_startup.rs`: `use ocui_core::profile::SCHEMA_VERSION;`, row 2 uses `SCHEMA_VERSION + 1`; const assertion.
3. Run the two tests, fmt/clippy/check on the agent crate, `make security`.

## Self-review

See round log.

## Fix Round 2

| finding | rule it breaks                                                                                 | siblings checked                                                                                                                                                                                                         | change                                          | test                                                                                                                         |
| ------- | ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| F1      | general.md test checklist: both sides of each boundary; a Test-table N/A must hold of the code | other N/A rows in this Test table: only §13 state / concurrency / secret types (none touched, hold); other boundary rows in `menu_profiles_outcomes`: version (`SCHEMA_VERSION + 1` refused, `schema_version = 1` loads) | add the at-limit assertion; correct plan row 23 | `profiles::tests::menu_profiles_outcomes`: `#` × `MAX_FILE_BYTES` → `(0, false)`, `#` × (`MAX_FILE_BYTES` + 1) → `(0, true)` |
