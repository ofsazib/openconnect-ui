run: quick

# 001 — implementer log, round 1 (build)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 58238c6 |
| `node scripts/merge-recheck.mjs --pre-review` (`continue`: origin/dev not moved) | 0 | c38d74b |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --no-default-features --locked && cargo nextest run --workspace --all-features --locked -E 'package(ocui-core) \| binary(profiles_startup) \| binary(tray_quit) \| test(/profiles::/) \| test(/app_support/)'"` (81 passed, clean tree) | 0 | 58238c6 |
| probe P14: `make x CMD="cargo deny check licenses bans sources"` (licenses ok, bans ok, sources ok) | 0 | c38d74b |
| probe P13: `git diff --stat origin/dev -- crates/core/src/ipc` (empty) | 0 | c38d74b |
| mutation red checks (each restored after): ReadOnly arm → `Ok(&[])`; `Some(SCHEMA_VERSION)` → `Some(_)`; `safe_key` → always `Some`; temp file `create(true).truncate(true)` without the remove | red: T47/T48; T21/T47/T48; T22; T51 | uncommitted, before 1542245 |
| `node scripts/claims-scan.mjs` | 0 | 58238c6 |

| files edited |
| --- |
| `Cargo.toml`, `Cargo.lock`, `crates/core/Cargo.toml`, `crates/core/src/lib.rs` |
| `crates/core/src/profile/{mod,field,text,protocol,options,server_url,model,codec,codec_tests,store}.rs` (new) |
| `crates/core/tests/boundaries.rs`, `crates/core/tests/profile_store.rs` (new) |
| `crates/agent/src/{lib,main}.rs`, `crates/agent/src/platform/{mod,macos}.rs`, `crates/agent/src/profiles.rs` (new) |
| `crates/agent/tests/tray_quit.rs`, `crates/agent/tests/profiles_startup.rs` (new) |
| `docs/01-technical-specs/07-coding-standards/app.md` (DF3), `docs/01-technical-specs/01-architecture/architecture.md` (DF4) |
| `docs/03-backlog/tasks/p01-mvp/001-log-plan.md` (Test table status) |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `make test` (writing run, evidence report) | run level quick (`check`/`test` are on the never-run list); no `.test-evidence*` written, so no reuse for the reviewer (none for a `security_sensitive` task anyway) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| plan F2 integer literal kinds | TOML integer → i64 conversion | `schema_version`, `reconnect_timeout_secs` (the only integer keys; `grep -n "integer(" crates/core/src/profile/codec.rs`) | both go through `integer()` → `Int::{Other, Fits, TooBig}`; T21, T23 tables (`0x1`, `0o`, `0b`, `_`, `+`, ±overflow) |
| pattern: value-free errors | error/Debug text carrying input | `LoadError`, `StoreError`, `FieldError`, `EncodeError`, `OpenError`, `HomeError`, `ProfileStore` Debug, `ProfileInput`/`Profile`/newtype Debug (`grep -rn "thiserror::Error\|impl fmt::Debug" crates/core/src/profile crates/agent/src/profiles.rs crates/agent/src/platform`) | T12, T30, `store_errors_carry_no_values`, T64, T65 |
| pattern: path in errors/logs (home holds the user name) | `io::Error` with path, `Debug` of a `PathBuf` | `StoreError::Io(ErrorKind)`, `LoadError::Io(ErrorKind)`, `OpenError::Dir(ErrorKind)`, hand `Debug` of `ProfileStore` | T64 asserts the temp base path is absent from the log |
| pattern: default branch refuses | closed-list guards | `Protocol::try_from` (`find` → `NotInList`), `migrate` (`_` arm), profile key lookup (`find` → `UnknownKey`), URL grammar steps, `check_path` (`_` arm), `ensure_private_dir` (`Ok(_)` arm) | test-defined `zz-test-proto`, version 999, `zz_test_key`, `zzq-test-scheme://h`, `zz_test_host`, regular file / symlink rows |

## Notes

| line | cleared by |
| --- | --- |
| `codec.rs` //! "Any other key fails with `LoadError::UnknownKey`" | T22 (test-defined `zz_test_key`), by construction (`find` over `PROFILE_KEYS`) |
| `codec.rs` //! "no value from the file … an unknown key's name is kept only under the rule on `LoadError`" | T22 (`key: None` rows), T30 |
| `codec.rs` `migrate` "every other version is refused" | `_` arm; T21 |
| `codec.rs` `encode` "holding only the keys of `PROFILE_KEYS`" | by construction (`Record` fields); T31 |
| `field.rs` "closed enums, so an error never carries a field's value" | by construction; T30 |
| `model.rs` `ProfileId` "update never changes it" | T44 |
| `model.rs` `ProfileId::parse` "canonical form only" | `ids_are_canonical_v4`, T26 |
| `server_url.rs` "the only way to get one" / "Every input outside that grammar is refused" / "always `https://…`" | private field + `TryFrom` only; T08–T11 |
| `text.rs` "a value never reaches a log through `{:?}`" | hand `Debug`; T12 |
| `store.rs` "In `ReadOnly` every write returns `ReadOnly` before any I/O" / `open` "Never writes." | T47, T48 (bytes and listing unchanged) |
| `store.rs` "only the directory fsync failed" | T49 `dir_sync_failure_keeps_new_list` |
| `ProfileStore` Debug "Prints the state and count only" | `store_errors_carry_no_values` |
| `profiles_startup.rs` //! "with line and field only" | T65 |
| `lib.rs` "its tests need no macOS API" | narrowed (was "run on any machine"); core tests use only std, `mkfifo`/`id` commands |
| `model.rs` `ProfileInput` Debug | narrowed from "every text value" to the four personal fields (protocol and fingerprint print) |
| `mod.rs` field-type sentence | narrowed: newtypes + closed `Protocol` enum |
| claims-scan (71 lines) | all in task-doc lines the orchestrator applied (DF1, DF2, F1 a–g) and in the plan; none in code or spec docs (`claims-scan -- crates docs/01-technical-specs`: 0) |

| top-FAIL probe (hostile reviewer) | result |
| --- | --- |
| whitespace-only `name` (`" "`) | accepted; the AC is silent (plan-review note, accepted) |
| `profiles.toml` symlinked to a regular file elsewhere | read through the link (bounded, parsed); a save replaces the link with a regular file (rename); KL7 covers the swap |
| `~/Library/Application Support` missing | `OpenError::Dir(NotFound)` logged as `profiles_open_failed`, the Agent keeps running (T62 missing-parent row, `loaded_store_logs_its_count`) |

| item for the orchestrator | detail |
| --- | --- |
| plan-review optional note (RFC 4122 variant) | done: `ProfileId::parse` also checks `Variant::RFC4122`; rows in `ids_are_canonical_v4` (NCS, Microsoft) and T26 (NCS) |
| D2 consequence | `encode` returns `Result<_, EncodeError>` (no empty-file fallback); `StoreError::Encode` added to the closed list (plan listed 5 variants, now 6) |
| GUI tests | T65/T66 ran in this session (WindowServer available) |
