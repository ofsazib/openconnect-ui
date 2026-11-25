# 006 — implementer, round 1

run: quick · mode: build · branch `task/006-helper-connect-disconnect-and-status-commands` · code commits 358aec0, d8db98b, dc67438 (after the orchestrator's dev merge ea19f76)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 99c0afd |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run --workspace --all-features -E 'package(ocui-core) \| package(helper) \| package(ocui-test-support) \| (package(agent) & (binary(ping_helper_cli) \| test(/helper_client/)))'"` | 1 (276 run: 274 passed; 2 failed: `boundaries::test_support_depends_only_on_tracing` (fixed in d8db98b), `ping_helper_cli::ping_refuses_bad_replies` (KF-001)) | 358aec0 |
| `make x CMD="cargo fmt --all --check && cargo clippy … -D warnings && cargo nextest run --workspace --all-features -E 'binary(boundaries)'"` | 0 (4 passed) | d8db98b + uncommitted app.md layout line |
| `cargo nextest run -p agent --test ping_helper_cli -E 'test(ping_refuses_bad_replies)'` ×10 at `origin/dev` (scratch worktree) / ×10 on the branch | 2/10 failed / 2/10 failed | 1bb3ecc / 358aec0 |
| `cargo clippy --release -p helper -- -D warnings`; `target/release/helper --test-openconnect-dir /tmp/x` | 0; clap "unexpected argument" (exit 2) | 358aec0 + uncommitted |
| `node --test scripts/tests/app-related.test.mjs` | 0 (20 pass) | uncommitted, then 358aec0 |
| `node scripts/merge-recheck.mjs --pre-review` | 0: `merge-dev` (paths below) | 358aec0 |
| `node scripts/claims-scan.mjs` | 0 | 358aec0 |
| `node scripts/merge-recheck.mjs --pre-review` | 0: `continue` (origin/dev not moved since the merge base) | 5617e4b |
| **final:** `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run --workspace --all-features -E 'package(ocui-core) \| package(helper) \| package(ocui-test-support) \| (package(agent) & (binary(ping_helper_cli) \| test(/helper_client/)))'"` | 1: 292 run, 291 passed, 1 failed = `ping_refuses_bad_replies` (known, KF-001); rerun alone: failed again (known) | 5617e4b (last code commit dc67438; only the plan log after it) |
| **final:** `node --test scripts/tests/app-related.test.mjs` | 0 (20 pass) | 5617e4b |

Files edited: `Cargo.toml`, `Cargo.lock`, `README.md`; `crates/core/src/{lib.rs,redact.rs,tunnel.rs}`, `crates/core/src/ipc/{mod,message,session,secret,wire,tunnel,test_fixtures}.rs`, `crates/core/src/profile/{mod,model}.rs`, `crates/core/tests/boundaries.rs`; `crates/helper/Cargo.toml`, `crates/helper/src/{lib,cli}.rs`, `crates/helper/src/platform/{mod,openconnect,process}.rs`, `crates/helper/src/server/{mod,connection,listener}.rs`, `crates/helper/src/tunnel/{mod,start,tests}.rs`, `crates/helper/tests/{common/mod,hostile,tunnel_e2e,manifest}.rs`; `crates/agent/tests/ping_helper_cli.rs`; `crates/test-support/{Cargo.toml,src/lib.rs,src/fake.rs,src/bin/fake-openconnect.rs}`; `scripts/tests/app-related.test.mjs`; `docs/01-technical-specs/07-coding-standards/app.md`, `docs/01-technical-specs/01-architecture/architecture.md`, `docs/03-backlog/known-failures.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| (first pass, superseded) final writing run | `merge-recheck --pre-review` → `merge-dev`: origin/dev moved (004 merged). Paths: Cargo.lock, Cargo.toml, README.md, crates/agent/{Cargo.toml,src/lib.rs,src/platform/keychain.rs,src/platform/mod.rs,tests/keychain_locked.rs,tests/keychain_main_thread.rs,tests/keychain_store.rs,tests/support/throwaway.rs}, crates/core/{Cargo.toml,src/credentials/{account,memory,mod,password}.rs,src/lib.rs}, docs/01-technical-specs/01-architecture/architecture.md, docs/01-technical-specs/07-coding-standards/app.md. Expected conflicts: Cargo.lock, crates/core/src/lib.rs (module list + doc), app.md, architecture.md |
| `ping_refuses_bad_replies` | known (KF-001): fails 2/10 at origin/dev too; failed in the final run and its single rerun |
| clean tree | the orchestrator's uncommitted edits to `006-log-orch.md` and `006-log-usage.md` were in the worktree during the final run (task log files only; not staged by me) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| `TunnelError::OpenconnectUnavailable { reason }` accepted an extra field (T06 red) | struct variant in an enum without `deny_unknown_fields` | `grep -n "enum\|deny_unknown_fields" crates/core/src/ipc/*.rs`: `TunnelState` (has it), `ExitKind`/`Teardown`/`UnavailableReason` (no struct variants), `Secret` (newtype), `Reply`/`Version` (have it) | fixed; T06 extra-field rows for every new reply and nested type |
| hard-coded protocol version in tests | literal `protocol_version` values | `grep -rnE 'protocol_version: [0-9]\|protocol_version":[0-9]' crates` → session/message tables (updated to v2/v1/v3), hostile.rs (v1, v3 rows added), `ping_helper_cli.rs:178` (now `PROTOCOL_VERSION - 1`), `tunnel_e2e.rs` v1 (intended) | fixed |
| fake binary located under `target/debug/build/…` (Rust 1.100 build-dir layout) | path discovery of another member's bin | `agent_e2e.rs`/`common::helper_bin` use `CARGO_BIN_EXE_helper` (not affected) | `fake_bin()` searches `current_exe()` ancestors; fails closed (T58) |
| duplicate password rule (Known limit 6, orchestrator) | a validation rule kept in two places | `grep -rn "PasswordRule\|MAX_WIRE_PASSWORD_BYTES\|WirePassword::parse" crates` → `ipc/mod.rs` re-export (removed), test fixtures and helper tests (use `parse`, unchanged API) | `WirePassword(Password)` calls `Password::parse`; T05 equivalence test (dc67438) |
| test-support allow-list guard | closed dependency list for a dev-only crate | `boundaries.rs`: core list unchanged; dev-only guard still holds | list extended with `tempfile`, `tokio` and a reason |

## Notes

| item | detail |
| --- | --- |
| claims | `app.md:111` "teardown … to that child only" → cleared by G4 construction (`RunningChild::signal` reads the stored child's `id()`) + T31 |
| claims | `app.md:162` "in debug builds only … compiled out of release builds" → cleared by `#[cfg(debug_assertions)]` on the field/parser + release run in _Commands run_ (clap refuses the flag) |
| claims (Rust docs, not listed by the scan) | `process.rs` "reaches only this child, and only while it is unreaped" → T31; `secret.rs` "the error holds no part of it" → T08; `message.rs` "builds no `serde_json::Value` and no serde `Content` buffer" → construction (seed + derived body structs) + T56; `start.rs` "`secret` is dropped (zeroized) … on every branch" → construction (owned argument); `tunnel.rs` "A `Effect::Signal` names no process" → type (unit `Stage`) + T11 |
| deviation | `decode_request`: a well-formed object whose first key is `type` with an unknown name is `UnknownCommand` even when the rest of the body is not read past the object (trailing bytes after it → `Malformed` via `de.end()`) |
| added fail-closed | actor: `Effect::Start` with no parked request feeds `SpawnFailed` (unreachable today) |
| test-support | gained `fake` module, `[[bin]] fake-openconnect`, deps `tempfile`, `tokio`; app.md layout line updated |
| task doc text (orchestrator edits) | §8 KL6 → "6. Closed: `WirePassword` wraps 004's `Password` and calls `Password::parse`, so the IPC and the Keychain apply one rule." §8b Guard 1 → "(refused by 004's `Password` rule: `WirePassword` calls `credentials::Password::parse`)" |
| orchestrator | `006-log-orch.md` has an uncommitted orchestrator edit in this worktree; not staged by me. KF-001 needs a tracking task. 004 `Password` switch: follow-up task (Known limit 6) |
