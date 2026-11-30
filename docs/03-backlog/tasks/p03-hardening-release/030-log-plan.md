# 030 — development plan

run: quick · round 1 · mode: build · plan review: yes

Probed on this Mac (arm64, macOS 26) before writing, nothing committed: `csreq -r '=<text>' -t`
parses the §2 requirement with team `ABCDE12345` unchanged; `/usr/bin/nc -U -z <sock>` connects
and exits at once (the connection stays queued until accepted); `codesign -dv /bin/ls` prints
`TeamIdentifier=not set`; `nix 0.32` has `sockopt::LocalPeerToken` (`SOL_LOCAL`,
`LOCAL_PEERTOKEN`, returns `audit_token_t { val: [u32; 8] }`, safe `getsockopt`);
`security-framework 3.7` `os::macos::code_signing` has safe `GuestAttributes::set_audit_token`,
`SecCode::copy_guest_with_attribues`, `SecCode::check_validity`, `SecRequirement: FromStr`. So the
Helper needs no `unsafe` (its `forbid(unsafe_code)` stays).

## Decisions for the plan reviewer

| id | decision | why | rejected |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------- |
| D1 | The build's policy is a `const` in core: `pub const BUILD_SIGNATURE_POLICY: SignaturePolicy = SignaturePolicy::from_build(TEAM_ID)` (a `const fn`; an invalid team id is a compile error by const panic, after `build.rs` already refused it). `helper::start` passes that const; nothing else picks the policy. | A `const fn` evaluated at compile time cannot read a flag, env var or file: AC4 "no runtime way" holds by construction (guard rule 1). | Reading the policy in `main` from `cfg!`/env; a cargo feature (features are additive and `--all-features` runs in `lint`/`typecheck`). |
| D2 | `TeamId` is `[u8; 10]` of `A-Z0-9` only (Apple's team id shape), checked by `const fn TeamId::parse`; the requirement text is `format!` of `TeamId` + `BUNDLE_ID` + the two identifiers, nothing else. | The requirement can't be injected (no `"`, space or `)` can reach it); AC6 by construction. | Escaping a free string. |
| D3 | The verifier is a sync trait `PeerVerifier { fn verify(&self, token: &AuditToken) -> Result<(), SignatureFailure> }`, run by the connection task in `spawn_blocking` under `tokio::time::timeout(settings.signature_timeout)` (production `SIGNATURE_CHECK_TIMEOUT` = 2 s). A `tokio::sync::Semaphore` of `SIGNATURE_CHECK_PERMITS` (4) permits bounds the checks: the permit is acquired inside the same 2 s `timeout` and moved into the blocking closure (dropped when the Security call returns, even after the timeout), so at most 4 blocking threads ever run checks; a peer still waiting for a permit at 2 s is refused (`Timeout`, fail closed). Only `Ok(Ok(Ok(())))` passes; a timeout, a join error (panic) or any `Err` → `PeerRejected`. | The Security calls block; the 2 s bound is §4c; the decision logic is tested with fakes (§2). | An async trait (the SecCode calls are blocking anyway). |
| D4 | `AuditToken` (helper, `server::signature`) wraps `[u32; 8]`; its only constructors are `platform::codesign::peer_audit_token(&UnixStream)` (getsockopt `LOCAL_PEERTOKEN`) and a `#[cfg(test)] from_raw`. The trait takes no pid. `clippy.toml` `disallowed-methods` bans `GuestAttributes::set_pid` and `disallowed-types` bans `nix::sys::socket::sockopt::LocalPeerPid` workspace-wide. | AC3 "never the pid": by construction (no pid parameter, no pid constructor) plus a lint on the two pid APIs (rule 1: a lint, not a grep). | A code-review-only claim. |
| D5 | Dev build (empty team id): `start` logs `signature check disabled: dev build` once (warn, `event="signature_check_disabled"`) and sets `SignatureCheck::Disabled`; the verifier is never built. | AC4 first half. | Logging per connection. |
| D6 | `helper --version` prints `helper <version> (team-id <T>)`, `<T>` the compiled team id or `none`. `check-release.sh` runs `Contents/MacOS/helper --version` and parses that one line exactly. | The artifact itself says what it was compiled with; no text scan of a binary. | Grepping the Mach-O for a marker (a text guard); reading Cargo.toml (checks the source, not the release). |
| D7 | `check-release.sh` items 13–14 (in `check_app`, so the `--app` precheck runs them too): 13 identifiers — the app's `Identifier=` is `<id>`; `Contents/MacOS/ocui`, when present, is `<id>.cli`; every other code file's identifier is neither `<id>` nor `<id>.cli`. 14 Helper team — release: the helper line's team is 10 `A-Z0-9` and equals the app's `TeamIdentifier=`; adhoc: it is `none`. | 13 makes the set of bundle binaries that can pass the Helper's requirement exactly the Agent and the CLI; 14 is AC5 plus a mismatch check, and an ad-hoc release with a team id would refuse its own ad-hoc Agent. | Requiring `<id>.helper` on the helper (fixtures and `make bundle` sign without `-i`; the "not an allowed id" rule is the security property). |
| D8 | `sign.sh` passes `--identifier` from a closed map: `Contents/MacOS/helper` → `<id>.helper`, `Contents/MacOS/ocui` → `<id>.cli` (036's binary); other nested code keeps codesign's default. `<id>` from the app's `CFBundleIdentifier`. | 036 needs `<id>.cli`; §8b names `<id>.helper` as the Helper's own, not-allowed id. | Leaving it to 036. |
| D9 | Failure kinds (core, closed enum `SignatureFailure`): `TokenUnavailable`, `NoGuest{status}` (copy-guest failed: peer gone, not found), `Unsigned` (check status −67062 `errSecCSUnsigned`), `RequirementNotMet` (−67050 `errSecCSReqFailed`), `Invalid{status}` (every other check status), `Timeout`, `VerifierFailed` (join error). `classify_check_status(i32)` maps the two named codes; its default arm is `Invalid`. Log: `warn event="peer_rejected" check="signature" kind=<kind> [status=<n>]`, plus `peer_uid` as today; no path, no pid. The uid refusal gains `check="uid"`. | §2 "a log line with the failure kind (no path, no pid)". | Logging the SecCode path. |

## Architecture & Design

### Files and items

| file | change |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `Cargo.toml` | `[workspace.metadata.app] team-id = ""` with its comment; `security-framework` and `core-foundation` already in `[workspace.dependencies]`. |
| `crates/core/build.rs` | also reads `team-id` (required key, a string): empty, or exactly 10 of `A-Z0-9`, else the build fails naming the rule; emits `cargo:rustc-env=OCUI_TEAM_ID=<value>`. |
| `crates/core/src/lib.rs` | `pub const TEAM_ID: &str = env!("OCUI_TEAM_ID");` beside `BUNDLE_ID`. |
| `crates/core/src/ipc/peer.rs` | `TeamId` (`const fn parse(&str) -> Result<TeamId, TeamIdError>`, `as_str`), `SignaturePolicy { DevBuild, Enforced(TeamId) }` + `const fn from_build(&str)` (panics in const eval on an invalid id), `BUILD_SIGNATURE_POLICY`, `ALLOWED_IDENTIFIERS: [&str; 2]` (`concat!` of `OCUI_BUNDLE_ID` and `OCUI_BUNDLE_ID ".cli"`), `fn requirement(TeamId) -> String`, `SIGNATURE_CHECK_TIMEOUT` (2 s), `SIGNATURE_CHECK_PERMITS` (4), `SignatureFailure` (D9) + `kind() -> &'static str` + `status() -> Option<i32>`, `classify_check_status`. Re-exported from `ipc`. OS-neutral, unit-tested on any OS. |
| `crates/core/src/ipc/mod.rs` | `PeerRejected` doc names the signature refusal. |
| `crates/helper/Cargo.toml` | deps `security-framework` (workspace, `default-features = false`), `core-foundation`; `nix` gains feature `socket` for the helper. |
| `crates/helper/src/server/signature.rs` (new) | `AuditToken`, `PeerVerifier`, `SignatureCheck { Disabled, Enforced { verifier: Arc<dyn PeerVerifier>, timeout: Duration, permits: Arc<Semaphore> } }`, `async fn check_signature(check: &SignatureCheck, token: impl FnOnce() -> io::Result<AuditToken>) -> Result<(), SignatureFailure>` (the decision logic: `Disabled` → `Ok` without reading the token; `Enforced` → token error → `TokenUnavailable`; `timeout(acquire_owned permit, then spawn_blocking(move || { let _permit = permit; verify }))`; only `Ok(Ok(Ok(())))` passes). |
| `crates/helper/src/server/signature_tests.rs` (new) | fake verifiers + in-process tests (Test table T1–T12, T19–T22). |
| `crates/helper/src/server/mod.rs` | `Settings` gains `signature: SignatureCheck`, `signature_timeout` lives inside `Enforced`; `Settings` becomes `Clone` (not `Copy`); `serve` clones it per connection. |
| `crates/helper/src/server/listener.rs` | `bind` takes `signature: SignatureCheck` into `Settings`. |
| `crates/helper/src/server/connection.rs` | `handle`: peer_cred → uid policy (unchanged, log gains `check="uid"`) → `check_signature(&settings.signature, | | platform::peer_audit_token(&stream))`→ on`Err(f)`: log (D9), send `Error{PeerRejected}`, return → then the read loop (unchanged). Docstring updated. |
| `crates/helper/src/platform/codesign.rs` (new, macOS) | `peer_audit_token(&impl AsFd) -> io::Result<AuditToken>` (nix getsockopt `LocalPeerToken`); `SecVerifier { requirement: SecRequirement }`: `new(TeamId) -> Result<Self, SignatureFailure>` (parses `requirement(team)` once), `impl PeerVerifier`: `CFData` of the 32 token bytes → `GuestAttributes::set_audit_token` → `SecCode::copy_guest_with_attribues(None, &attrs, Flags::NONE)` (Err → `NoGuest{status}`) → `check_validity(Flags::NONE, &requirement)` (Err → `classify_check_status`). `SecRequirement` and `SecCode` are not `Send`/`Sync` in security-framework 3.7.0 (`declare_TCFType!` without `unsafe impl`), so `SecVerifier` holds the requirement text, `new` parses it once to fail start early (`Err(SignatureFailure::Invalid{status})`), and `verify` parses it again per call on the blocking thread. |
| `crates/helper/src/platform/mod.rs` | `pub mod codesign` (macOS) + re-export; the `compile_error!` text lists it. |
| `crates/helper/src/lib.rs` | `start` → `start_with(cli, console_uid, euid, socket, BUILD_SIGNATURE_POLICY, platform::codesign::shared_verifier)`; `start_with` gains `policy: SignaturePolicy` and `make_verifier: impl FnOnce(TeamId) -> Result<Arc<dyn PeerVerifier>>` and builds the `SignatureCheck` (D5 log for `DevBuild`; `make_verifier` error → start fails `cannot build the code requirement`, nothing bound) before binding. Crate doc updated. |
| `crates/helper/src/cli.rs` | `#[command(version = VERSION_LINE.as_str())]` with a `LazyLock<String>` = `version_line_for(BUILD_SIGNATURE_POLICY)`: `helper <ver> (team-id <T or none>)` (from the policy, not a second read of `TEAM_ID`). |
| `clippy.toml` | `disallowed-methods` closed list {`security_framework::os::macos::code_signing::GuestAttributes::set_pid`, `…::GuestAttributes::set_other`, `tokio::net::unix::UCred::pid`, `…::code_signing::SecStaticCode::from_path`, `…::code_signing::SecCode::path`} and `disallowed-types` {`nix::sys::socket::sockopt::LocalPeerPid`}, each with its reason (`git grep` found no current use of any of them in `crates/`). |
| `packaging/sign.sh` | the D8 identifier map; header. |
| `packaging/lib.sh` | `check_app` items 13–14 (D7); item 14's line parser is its own function `helper_team_line <line> <version>` (prints the team or `none`, exit 1 on any other shape) so T40 runs it on the real line; helper `team_of <codesign -d output>` (the `TeamIdentifier=` value) and `identifier_of`; header. |
| `packaging/check-release.sh` | header item list gains 13–14; the `--app` line names them. |
| `crates/agent/tests/support/packaging.rs` | the fixture `helper` becomes a compiled C program that prints `helper <VERSION> (team-id <getenv OCUI_FIXTURE_TEAM or none>)` for `--version` (else exit 0); the codesign stub rewrites `TeamIdentifier=not set` → `TeamIdentifier=${OCUI_STUB_TEAM:-TESTTEAM01}` in release display mode; `OCUI_STUB_IDENT_<file>`-style override is not needed: identifier cases are signed for real with `-i`. |
| `crates/agent/tests/release_check.rs` | release-stub runs set `OCUI_FIXTURE_TEAM=TESTTEAM01`; new tests T23–T28. |
| `crates/helper/tests/manifest.rs` | T16 (team-id key), T17 (clippy.toml bans). |
| new `crates/helper/tests/signature.rs` | T13 and T18's binary half (binary-level); T14–T15 live in `src/server/signature_tests.rs`. |
| `README.md`, `docs/01-technical-specs/07-coding-standards/app.md` | Doc fixes. |

### Core vs platform, threads, IPC

- OS-neutral core (`ocui_core::ipc::peer`): team id, policy, requirement text, failure kinds,
  status classification, timeout constant. Helper `server::signature`: the decision (OS-neutral,
  fakes). Helper `platform::codesign`: the only code calling `getsockopt(LOCAL_PEERTOKEN)` and
  `SecCode*`.
- Threads: the connection's tokio task awaits the check; the SecCode calls run on tokio's blocking
  pool (`spawn_blocking`) and are abandoned (not cancelled) on the 2 s timeout. At most
  `SIGNATURE_CHECK_PERMITS` (4) of them hold blocking threads at once (the permit lives in the
  blocking closure), so the pool the Tunnel shares (`tunnel/start.rs:52` Connect verify,
  `tunnel/probe.rs:32` probe verify) always has threads left. The accept loop never waits on a
  check (each connection is its own task, as today).
- IPC: no new message. `Reply::Error { code: PeerRejected }` is the one refusal for uid and
  signature failures; then the connection closes. Nothing is read from the socket before both
  checks pass.

### Connection order (every connection)

1. `peer_cred()` error → close, no reply (unchanged).
2. uid ≠ allowed → `PeerRejected`, close; the verifier is not called.
3. `SignatureCheck::Disabled` → go to 4. `Enforced` → token → verify (≤ timeout); anything but
   `Ok(())` → `PeerRejected`, close.
4. Frame loop (unchanged).

## Guards

| guard | mechanism | invariant | threat line | allow-list (closed) | default branch |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| G1 signature peer check (connection.rs + signature.rs) | by construction: the only path from accept to the frame loop goes through `check_signature`; its result is matched as `Ok(Ok(Ok(())))` → serve, `_` → refuse | In a team-id build, no byte is read from a peer whose audit-token SecCode is not valid for `requirement(team)` | Protects against a process running as the allowed uid (malware, another app, an ad-hoc or re-signed copy of the Agent) driving the root Helper; pid-reuse races (audit token carries the pid version). Does not protect against code injected into the validly signed Agent (hardened runtime, 028; Known limit 2), a same-uid process running the signed Agent or `ocui` with its own arguments (Known limit 7), a binary our team signed with an allowed identifier outside `make release` (Apple Development certificate, older release; Known limit 8), a same-uid peer holding all 4 check permits with hung checks (Known limit 4), nor anything in a dev build | the peer's SecCode passes `SecCodeCheckValidity` against `anchor apple generic and certificate leaf[subject.OU] = "<team>" and (identifier "<id>" or identifier "<id>.cli")` within 2 s | every other outcome → `PeerRejected`: each `SignatureFailure`, a timeout, a panicking verifier (join error); tested with test-defined fakes (T5, T6) |
| G2 build policy (core peer.rs) | by construction: `const` from `const fn` over the build-time `OCUI_TEAM_ID`; `TeamId` alphabet | The policy is fixed at compile time; nothing at runtime changes it | Protects against a runtime switch (flag, env, file) disabling the check in a release; does not protect against someone building with an empty team id (G4 catches that release) | `""` → `DevBuild`; exactly 10 of `A-Z0-9` → `Enforced` | any other value → build fails (`build.rs` exit 1; const panic as a second line); T9, T10 |
| G3 no pid or path lookup (clippy.toml) | lint: `disallowed-methods` {`GuestAttributes::set_pid`, `GuestAttributes::set_other`, `tokio::net::unix::UCred::pid`, `SecStaticCode::from_path`, `SecCode::path`} + `disallowed-types` {`sockopt::LocalPeerPid`}; `AuditToken` has no pid constructor; the raw FFI equivalents need `unsafe`, which the Helper forbids | These six APIs are refused by clippy; the token reaches `copy_guest_with_attribues` only through `set_audit_token` in `platform/codesign.rs` | Pid-reuse substitution and path-based (TOCTOU) lookup of the peer; does not cover a crate other than the six APIs' owners exposing the same lookup (new dependency → review), nor `unsafe` FFI (forbidden in the Helper) | `GuestAttributes::set_audit_token` → `SecCode::copy_guest_with_attribues` → `SecCode::check_validity` | any of the six APIs anywhere in the workspace → clippy error (`-D warnings`, `make lint`); T17 parses clippy.toml for each entry (the lint itself runs in `make lint`, the gate) |
| G4 check-release items 13–14 (lib.sh) | parsed: `codesign -d --verbose=2` fields `Identifier=` / `TeamIdentifier=`, and the helper's own `--version` line matched as one exact shape | A release's Helper enforces the check with the app's team, and only the Agent and CLI carry an allowed identifier | Shipping a dev-build Helper in a release; a third bundled binary signed with an allowed identifier | 13: app = `<id>`; `MacOS/ocui` = `<id>.cli`; other code ∉ {`<id>`, `<id>.cli`}. 14: release: line `helper <version> (team-id <T>)`, `T` 10 `A-Z0-9` = app team; adhoc: `(team-id none)` | any other line (empty, garbage, a non-running helper, extra text, wrong version) → `fail "Helper: …"`; any other identifier mapping → `fail`; T23–T28 with test-defined shapes |

## Test Table

All `planned`. Helper unit tests: in-process via a temp `UnixListener` in a tempdir (all rows) driving
`connection::handle` with a stub Tunnel (`TunnelConfig::new(Arc::new(|| Err(..)), FAST)`).
"Refused before read" = the client wrote a valid `Hello` + `Ping` before the verifier returned
(the fake is gated on a channel the test releases after writing), and the only reply is
`Error{PeerRejected}` followed by EOF.

| id | source | test | red / green assertion |
| --- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| T1 | AC1, §13.1, §8b | `signature_tests::each_refused_result_is_peer_rejected_before_read` (table) | queued frames per row: `Hello`+`Ping`; plus two extra rows with `RequirementNotMet`: queued `Hello`+`Subscribe` and queued `Hello`+`Connect` (password body) — each gets only `Error{PeerRejected}` then EOF, the stub Tunnel's call count stays 0. Rows `Unsigned` (not signed), `RequirementNotMet` ×3 (ad-hoc; other team; our team, id not listed: `<id>.helper`), `Invalid{-67030}` (check errors), `NoGuest{-67065}`, `TokenUnavailable`: reply == `Error{PeerRejected}`, then EOF, no `Hello` reply; log has `event="peer_rejected" check="signature" kind="<kind>"`. Red: with the check removed the reply is `Hello`. |
| T2 | AC1 timeout, §4c, §8b | `verifier_timeout_is_peer_rejected` | fake blocks on a channel; `Enforced{timeout: 100 ms}`: reply `PeerRejected`, `kind="timeout"`; then the fake is released. Plus `SIGNATURE_CHECK_TIMEOUT == Duration::from_secs(2)` and `start_with` builds `Enforced` with that value. |
| T3 | AC2, §13.1 | `valid_peer_is_served` | fake `Ok`: `Hello` → `Hello{..}`, `Ping` → `Pong{version}`; fake called once. |
| T4 | AC3, §13.2 | `verifier_gets_the_peer_audit_token` | recording fake. (a) socketpair from this process: recorded `val[5]` == `std::process::id()`, `val[1]` == `geteuid()`. (b) temp listener + child `/usr/bin/nc -U <sock>` (kept open on a pipe): recorded `val[5]` == child pid ≠ own pid. Red: a token of the server side gives own pid in (b). |
| T5 | G1 default branch (rule 5) | `panicking_verifier_is_peer_rejected` | a verifier type defined in the test that panics: `PeerRejected`, `kind="verifier_failed"`; the Helper's next connection is served (fake `Ok`). |
| T6 | G1 default branch | `unknown_status_is_refused` | test-defined fake returns `Invalid{status: 123456}` (a status no table knows): `PeerRejected`, log `status=123456`. |
| T7 | order, §9b 000.01 | `wrong_uid_never_reaches_the_verifier` | `PeerPolicy{allowed_uid: me+1}`, counting fake: reply `PeerRejected`, `check="uid"`, fake calls == 0. |
| T8 | §8 peer exits (fake) | `peer_gone_is_rejected` | fake `NoGuest`: `PeerRejected` (covered as a T1 row; listed for §8). Real side: T19. |
| T9 | AC6, G2 | core `team_id_parse_table` | `ABCDE12345`, `0123456789`, `TESTTEAM01` → Ok; `""`, 9 and 11 chars, lowercase, `ABCDE1234"`, `ABCDE 1234`, `ABCDE)1234`, non-ASCII (`ÄBCDE12345`), `ABCDE-1234` → Err. |
| T10 | AC6, G2 | core `requirement_text_is_built_from_constants` | `requirement(TeamId::parse("ABCDE12345"))` == exact §2 text with `BUNDLE_ID`; `ALLOWED_IDENTIFIERS == [BUNDLE_ID, BUNDLE_ID + ".cli"]`; `SignaturePolicy::from_build("")` == `DevBuild`, `from_build("ABCDE12345")` == `Enforced(..)`; `BUILD_SIGNATURE_POLICY == from_build(TEAM_ID)`. The signature of `requirement` takes only a `TeamId` (type-level: no peer input). |
| T11 | D9 | core `classify_check_status_table` | −67062 → `Unsigned`, −67050 → `RequirementNotMet`, 0, −1, −67030, `i32::MIN`, `i32::MAX` → `Invalid{status}`; each `kind()` string; `status()`. |
| T12 | concurrency (general.md) | `hung_check_does_not_block_other_peers` | through the in-process server (`serve` on a temp socket, `start_with` with a fake): fake's 1st call blocks on a barrier, 2nd returns `Ok`; connection A waits; B (opened after A's call started, gated) gets `Hello` served while A is pending; A then gets `PeerRejected` at its timeout (1 s). |
| T13 | AC4 flag, §8b, §13.3 | `tests/signature.rs::runtime_disable_flags_are_refused` | the `helper` binary with each of `--no-codesign`, `--no-signature-check`, `--codesign=off`, `--skip-codesign`, `--dev-build` → exit 2, stderr `unexpected argument`, no socket bound. Plus `cli::tests::flag_set_is_closed`: `Cli::command().get_arguments()` ids == the closed list (`socket`, `allowed_uid`, `read_timeout_ms`, `log_level`, debug-only `test_openconnect_dir`, `test_version_deadline_secs`) — a new flag fails it. |
| T14 | AC4 env, §8b, §13.3 | `signature_tests::runtime_disable_env_has_no_effect` | re-runs this test binary (`current_exe`) as a child with `OCUI_NO_CODESIGN=1`, `OCUI_CODESIGN=0`, `OCUI_DEV_BUILD=1` set, running the ignored test `child_enforced_server_refuses_this_process` (`--exact --ignored`): it builds the in-process server via `start_with(.., Enforced(TESTTEAM01), real SecVerifier)` and connects from itself (linker-signed ad hoc) → `PeerRejected`. Parent asserts child exit 0 and `1 passed`. |
| T15 | AC4 file, §13.3 | `signature_tests::runtime_disable_files_have_no_effect` | files `no-codesign`, `.no-codesign`, `codesign.disabled`, `helper.toml` (`codesign = false`) planted in the socket's dir and in a temp `HOME` passed to the child of T14's mechanism → still `PeerRejected`. |
| T16 | AC4, D1 | `tests/manifest.rs::team_id_is_empty_and_compiled_in` | Cargo.toml `[workspace.metadata.app] team-id` parsed with `toml` == `ocui_core::TEAM_ID` == `""`; `BUILD_SIGNATURE_POLICY == DevBuild`. |
| T17 | AC3, G3 | `tests/manifest.rs::clippy_bans_pid_lookups` | clippy.toml parsed: `disallowed-methods` paths == exactly {`security_framework::os::macos::code_signing::GuestAttributes::set_pid`, `security_framework::os::macos::code_signing::GuestAttributes::set_other`, `tokio::net::unix::UCred::pid`, `security_framework::os::macos::code_signing::SecStaticCode::from_path`, `security_framework::os::macos::code_signing::SecCode::path`}, `disallowed-types` == {`nix::sys::socket::sockopt::LocalPeerPid`}, each with a non-empty reason. (The lint itself is FAIL-level in `make lint`.) |
| T18 | AC4 dev build, §13.4 | `lib::tests::dev_build_logs_once_and_checks_uid_only` + `tests/signature.rs::dev_binary_logs_disabled_once` | in-process: `start_with(.., DevBuild, make_verifier = panic)` → log contains `signature check disabled: dev build` exactly once after two served connections; other uid still `PeerRejected`. Binary: the `helper` binary (this checkout's dev build) → stderr holds the line once after two `Ping`s. |
| T19 | §8 peer exits, §8b, §13.6 | `signature_tests::real_verifier_refuses_a_peer_that_exited` | temp std listener; child `nc -U -z <sock>` connects and exits; parent waits for it, then accepts → `check_signature(Enforced(TESTTEAM01), real)` == `Err(NoGuest{..} or Invalid{..})` (exact kind recorded at build); never `Ok`. |
| T20 | §13.6, §8b ad-hoc copy | `signature_tests::real_verifier_refuses_ad_hoc_peers` | real `SecVerifier` for `TESTTEAM01`: (a) this test process (linker-signed ad hoc) → `RequirementNotMet`; (b) a copy of a compiled tiny C client (`cc`, connects, waits for EOF) ad-hoc signed with `codesign -s - -i dev.ofsazib.openconnect-ui` (our identifier) → `PeerRejected` to the child, `RequirementNotMet`; (c) the same with `-i dev.ofsazib.openconnect-ui.helper` → refused. |
| T21 | §8b other signer (real) | `real_verifier_refuses_an_apple_signed_peer` | child `/usr/bin/nc -U <sock>` (Apple platform signature, no team OU) → refused. |
| T22 | §13.6 requirement parses | `platform::codesign::tests::requirement_parses` | `SecVerifier::new(TESTTEAM01)` Ok (the §2 text compiles with `SecRequirementCreateWithString`). |
| T23 | AC5, §13.5 | `release_check.rs::check_release_refuses_a_release_helper_without_a_team_id` | stub release run, `OCUI_FIXTURE_TEAM` unset (fixture prints `team-id none`): exit 1, `check-release: Helper: built without a team id (a dev build) in a release`. Green: `OCUI_FIXTURE_TEAM=TESTTEAM01` → passes (the RC-C0 release twin). |
| T24 | G4 item 14 | `check_release_refuses_a_team_mismatch` | fixture `TESTTEAM02`, stub team `TESTTEAM01` → `Helper: team id TESTTEAM02 is not the app's TESTTEAM01`. |
| T25 | G4 default branch | `check_release_refuses_unknown_helper_version_lines` | fixture variants (test-defined C sources): prints nothing; `helper 0.1.0`; `helper 0.1.0 (team-id abc)`; extra second line; wrong version; exits 1 → each `Helper: --version line is not …`. |
| T26 | G4 item 14 adhoc | `check_release_adhoc_needs_a_dev_build_helper` | real ad-hoc run, fixture `TESTTEAM01` → `Helper: an ad-hoc release's Helper must be a dev build (team-id none)`; `none` → passes (existing RC-C0). |
| T27 | G4 item 13 | `check_release_checks_signing_identifiers` | real ad-hoc signing with `-i`: app id ≠ `<id>` → refused; `MacOS/ocui` signed `<id>.ocui` → refused, `<id>.cli` → passes; `Contents/Helpers/tool` signed `-i <id>` → refused (`carries an allowed identifier`); `-i <id>.cli` → refused. |
| T28 | D8 | `sign_signs_helper_and_cli_with_their_identifiers` | `sign.sh --adhoc` on a fixture with `MacOS/ocui`: `codesign -d` Identifier of helper == `<id>.helper`, ocui == `<id>.cli`, `Helpers/tool` == codesign's default (`tool`). |
| T29 | invariants: no personal data in logs | `signature_tests::rejection_log_has_no_path_or_pid` | T4(b)'s child pid and the socket path do not appear in the captured log; the line has `kind=`. |
| T30 | §13.6 real accept (QA) | N/A — Known limit 1: needs a Developer ID; QA notes §11. |
| T31 | §8 translocation | N/A — needs a Developer-ID-signed Agent run translocated (QA); the verifier looks up the running SecCode by token, so the path is not an input (code review). |
| T32 | §8b unsigned binary (real) | N/A on arm64 — an unsigned Mach-O doesn't execute; fake row T1 `Unsigned`. |
| T33 | §8b other team / our id other team (real) | N/A — needs a second Developer ID (QA); fake rows T1. |
| T34 | §9b 029 claim / 036 CLI | N/A — not merged (029 depends on 030; 036 on 030); the identifier list already holds `<id>.cli` (T10), sign.sh maps `ocui` (T28). |
| T35 | Helper command set invariant (malformed / oversize / unknown version / wrong peer) | existing `tests/hostile.rs` rows unchanged (no new command); wrong peer gains T1. |
| T37 | F1 (a), D3 | `signature_tests::at_most_four_checks_run_at_once` | fake blocks every call on a channel and counts calls; `Enforced{timeout: 500 ms}`; open 5 connections (gated: each opened after the previous call started, the 5th after 4 calls are in): connections 1–5 all get `PeerRejected` `kind="timeout"`; the fake's call count == 4 (the 5th never got a permit). Red: without the semaphore the count is 5. Then the fake is released; a 6th connection with a passing fake is served (permits came back). Plus `SIGNATURE_CHECK_PERMITS == 4`. |
| T38 | F1 (b), Siblings tunnel rows | `signature_tests::hung_checks_leave_the_tunnel_blocking_path_running` | with 4 checks hung (T37 setup) on the in-process server, `tunnel.call(Connect)` on the stub-verify `TunnelConfig` (its `spawn_blocking(verify)` runs) returns `Refused{OpenconnectUnavailable}` within `WAIT`. |
| T39 | F4 (b) | `lib::tests::verifier_build_error_fails_start` | `start_with(.., Enforced(TESTTEAM01), |_| Err(anyhow!("x")))` → `Err` whose text is `cannot build the code requirement: x`; the socket path and its managed dir are not created (`sockets_under(tmp) == 0`). |
| T40 | F4 (a), D6 | `tests/signature.rs::version_line_names_the_team` | the built `helper --version` stdout == `helper <CARGO_PKG_VERSION> (team-id none)\n`, exit 0; the same stdout fed to `packaging/lib.sh`'s item-14 parser (`helper_team_line <line> <version>`, sourced in `bash -c`) prints `none`; `cli::VERSION_LINE` is built from `BUILD_SIGNATURE_POLICY` (unit test: `version_line_for(SignaturePolicy::Enforced(TESTTEAM01))` == `helper <v> (team-id TESTTEAM01)`, `for(DevBuild)` == `… (team-id none)`). |

## Threat & Probe Matrix

| probe | expected | test |
| --------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| bytes queued before the check (Hello, Subscribe, Connect) | not read; only `PeerRejected` | T1 (Hello+Ping, Hello+Subscribe, Hello+Connect rows) |
| peer exits after connect, before check | refused (token's process gone) | T19, T8 |
| pid reuse between connect and check | the token carries the pid version; SecCode lookup is by token only, so a reused pid doesn't match | by construction (D4, G3); not reproducible deterministically → Known limit 3 |
| hung Security call | 2 s timeout → refused; other connections served | T2, T12 |
| verifier panic | refused, Helper keeps serving | T5 |
| unknown OSStatus | refused, status logged | T6 |
| wrong uid | verifier never runs | T7 |
| env / flag / file disable | no effect | T13–T15 |
| team-id injection into requirement | impossible: alphabet | T9, T10 |
| dev Helper shipped in a release | check-release refuses | T23 |
| third bundle binary with the Agent's id | check-release refuses | T27 |
| many hung checks exhaust blocking threads | at most 4 checks hold blocking threads (semaphore); a 5th peer is refused at 2 s; the Tunnel's `spawn_blocking` verify still runs | T37, T38, Known limit 4 |
| signed Agent / `ocui` run by another same-uid process | served (binary authenticated, not the caller) | Known limit 7 |
| our team's Apple Development build or an older release with an allowed id | served (requirement pins team + id only) | Known limit 8 |
| verifier cannot be built at start (requirement doesn't parse) | Helper refuses to start, nothing bound | T39 |
| real `helper --version` line drifts from the item-14 parser | the real line is parsed by lib.sh in a test | T40 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| ----------------------------------------------------------------------------------------------- | ---------------------------------------------- | -------------------------------------------------- | ----------------------- |
| `server::serve` accept loop (`git grep "accept()" crates/helper/src` → only `server/mod.rs:79`) | every stream goes to `connection::handle` | yes | T12 |
| `connection::handle` subscriber path (`serve_subscriber`) | entered only after the loop, after the check | yes (order) | T1 `Subscribe` row |
| `PeerPolicy` users (`git grep PeerPolicy` → core peer.rs, helper listener.rs/mod.rs) | uid check | unchanged | T7 |
| `crates/it` test client (`make it`, unsigned) | talks to an installed Helper | dev build: unaffected; a team-id Helper refuses it | Known limit 5 |
| `make helper-install` Helper + debug Agent | team-id build refuses an unsigned/ad-hoc Agent | README line | Known limit 5 |
| `agent --ping-helper` (the Agent binary itself) | a peer | signed as the app's main executable → `<id>` | QA (Known limit 1) |
| `crates/it/src/fake_helper.rs`, `crates/agent/tests/support/fake_helper.rs` | test servers, not the product | N/A | — |
| `tunnel/start.rs:52` Connect `spawn_blocking(verify)` | shares tokio's blocking pool with the checks | yes: checks hold at most 4 threads (semaphore) | T38 |
| `tunnel/probe.rs:32` ProbeFingerprint `spawn_blocking(verify)` | shares the blocking pool | yes: same bound | T38 (same pool path) |
| `tunnel/start.rs:70` `before_stdin` hook | — | N/A — `#[cfg(test)]` only | — |
| 029 claim, 036 CLI | future users of the check | N/A — not merged | T34 |

## Outbound order

N/A — no outbound call or job; the Security framework calls are local, read-only, and nothing is
written before or after them.

## Known limits

1. Without a Developer ID, the real verifier's accept path (and other-team rows) is QA-only; all
   builds are dev builds (uid check only) until `team-id` is set.
2. Code injected into the validly signed Agent passes; the hardened runtime without
   `get-task-allow` / library-validation exceptions (028) blocks that.
3. Pid reuse is closed by the audit token (pid version) by construction; no deterministic test.
4. At most 4 (`SIGNATURE_CHECK_PERMITS`) signature checks hold blocking threads; while 4 are hung,
   every further peer (the Agent included) is refused at 2 s until one returns.
5. A team-id build refuses unsigned/ad-hoc peers: the `make it` client (016 Known limit 14) and a
   debug Agent against a `make helper-install` Helper built with a team id. Keep `team-id` empty
   for development (README).
6. `check-release.sh` item 14 runs the bundled Helper (`--version`); a host that can't run the
   Helper's architecture fails the item (fail closed).
7. The check authenticates the peer's binary, not who launched it: any process of the allowed
   user can run the signed Agent or `ocui` (036) and drive the Helper through their own commands.
8. The requirement pins the team and the identifier only (task §2), not the Developer ID
   certificate type or the hardened-runtime flag: a binary the team signs with an allowed
   identifier under an Apple Development certificate, or an older signed release, passes; Known
   limit 2 holds for `make release` artifacts only.
9. G3's lint covers the six named APIs; a lookup by pid or path through another crate's API is
   not linted (a new dependency is reviewed); raw FFI needs `unsafe`, which the Helper forbids.

Items 3–8 are in the task doc §8 (orchestrator, commit 6b0162e); its limit 4 says "N": the Doc fixes row below names 4. Item 9 goes to §8 through the orchestrator (implementers don't edit the task doc).

## Doc fixes

| file:line | old | new |
| ---------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `docs/01-technical-specs/07-coding-standards/app.md:104-106` | "…checks the peer with `getpeereid` / `LOCAL_PEERCRED` (uid) and, for release builds, the peer's code signature (team id and bundle id through the Security framework's code-signing APIs)." | "…checks the peer with `getpeereid` / `LOCAL_PEERCRED` (uid) and then, in a Helper built with `[workspace.metadata.app] team-id` set (task 030), the peer's code signature: its audit token (`LOCAL_PEERTOKEN`) → `SecCodeCopyGuestWithAttributes` → `SecCodeCheckValidity` against `anchor apple generic and certificate leaf[subject.OU] = "<team id>" and (identifier "<bundle id>" or identifier "<bundle id>.cli")`, within 2 s, at most 4 checks at once (a peer still waiting for one at 2 s is refused); a Helper built with an empty team id logs `signature check disabled: dev build` once and checks the uid only." |
| `docs/01-technical-specs/07-coding-standards/app.md:109` | "a peer of another UID gets `PeerRejected` before anything is read." | "a peer of another UID, or (team-id build) one whose signature check fails or times out, gets `PeerRejected` before anything is read." |
| `docs/01-technical-specs/07-coding-standards/app.md` Layout `crates/helper/` line | "`platform/`" | "`platform/` (incl. `codesign`: audit token and SecCode check, task 030)" |
| `crates/helper/src/lib.rs:3` | "checks each peer's UID" | "checks each peer's UID and, in a team-id build, its code signature" |
| `crates/helper/src/server/connection.rs:15-16` | "A peer of another UID gets `Error{PeerRejected}` before anything is read;" | "A peer of another UID, or one the signature check refuses (`settings.signature`), gets `Error{PeerRejected}` before anything is read;" |
| `crates/core/src/ipc/mod.rs:73` | "The connecting process's UID is not the allowed one." | "The connecting process's UID is not the allowed one, or (team-id build) its code signature failed the check." |
| `crates/core/src/ipc/peer.rs:1` | "The Helper's peer check." | "The Helper's peer checks: the uid policy and the code-signature policy (team id, requirement text, failure kinds)." |
| `crates/core/build.rs:1-2` | "Reads the bundle id … as `OCUI_BUNDLE_ID`." | "Reads the bundle id and the team id … as `OCUI_BUNDLE_ID` and `OCUI_TEAM_ID`." |
| `Cargo.toml:13` | "# The one place the bundle id lives: core/build.rs and packaging/bundle.sh read it." | "+ `# team-id: the Developer ID team; empty = dev build (no signature check). core/build.rs reads it.`" |
| `packaging/check-release.sh:7-22` | item list 1–12; "the --app form runs 1 and 6–9" | "13. signing identifiers: the app is `<id>`, `Contents/MacOS/ocui` (when present) is `<id>.cli`, no other code file is `<id>` or `<id>.cli`; 14. Helper team id: `Contents/MacOS/helper --version` is exactly `helper <version> (team-id <T>)`; release: `T` is 10 of A-Z0-9 and equals the app's TeamIdentifier; adhoc: `T` is `none`." and "the --app form runs 1, 6–9, 13 and 14" |
| `packaging/lib.sh:25-27` | "check_app … the app items of check-release.sh (6–9)" | "check_app … the app items of check-release.sh (6–9, 13–14); team_of prints the `TeamIdentifier=` value of `codesign -d --verbose=2` output; identifier_of prints its `Identifier=` value." |
| `packaging/sign.sh:10-16` | "sign each Mach-O and script except the main executable with `--force --options runtime`…" | "sign each Mach-O and script except the main executable with `--force --options runtime`; Contents/MacOS/helper with `--identifier <bundle id>.helper` and Contents/MacOS/ocui with `--identifier <bundle id>.cli` (a closed map; other code keeps codesign's default)" |
| `README.md:131-137` (after the release paragraph) | — | new paragraph: "`[workspace.metadata.app] team-id` in `Cargo.toml` is the Developer ID team (10 characters, A-Z and 0-9). A Helper built with it set serves only peers signed by that team as the app (`<bundle id>`) or the `ocui` CLI (`<bundle id>.cli`): after updating to such a Helper, an older unsigned or ad-hoc signed Agent is refused. A release needs it set (`check-release.sh` refuses a Helper built without it); an ad-hoc build needs it empty. Keep it empty for development (the Helper then logs `signature check disabled: dev build` and checks the uid only)." |
| `docs/03-backlog/tasks/p03-hardening-release/030-*.md` §8 | Known limits 1–2 | add Known limits 3–8 (4 as rewritten for plan review F1; 7–8 from F3) (orchestrator) |
| `docs/03-backlog/tasks/p03-hardening-release/030-*.md` §2, after the `check-release.sh` bullet | — | "`helper --version` prints `helper <version> (team-id <T or none>)`; `check-release.sh` reads that line; an ad-hoc release needs a dev-build Helper (`none`); `sign.sh` signs `Contents/MacOS/helper` as `<id>.helper` and `Contents/MacOS/ocui` as `<id>.cli`." (orchestrator) |
| `docs/03-backlog/tasks/p03-hardening-release/030-*.md` §8 Known limit 4 (orchestrator) | "At most N signature checks hold blocking threads; while N are hung," | "At most 4 (`SIGNATURE_CHECK_PERMITS`) signature checks hold blocking threads; while 4 are hung," |
| `docs/03-backlog/tasks/p03-hardening-release/030-*.md` §8 Known limits (orchestrator) | — (after limit 8) | "9. The no-pid lint (`clippy.toml`) covers six named APIs (`GuestAttributes::set_pid`, `GuestAttributes::set_other`, `tokio` `UCred::pid`, `SecStaticCode::from_path`, `SecCode::path`, `sockopt::LocalPeerPid`); a pid or path lookup through another crate's API is not linted (a new dependency is reviewed); raw FFI needs `unsafe`, which the Helper forbids." |
| `crates/helper/src/server/signature.rs` module doc (new) | — | "The Helper's code-signature peer check: the peer's audit token, verified on the blocking pool within `timeout`, at most `SIGNATURE_CHECK_PERMITS` (4) checks at once; only a verifier `Ok` passes, every other outcome (each `SignatureFailure`, a timeout, a panic) refuses." |

## Step-by-Step Instructions

1. Core: `build.rs` team-id read/validate/emit; `lib.rs` `TEAM_ID`; `ipc/peer.rs` items + tests
   T9–T11, T10; `ipc/mod.rs` re-exports and doc. Cargo.toml `team-id = ""`.
2. Helper deps (`security-framework`, `core-foundation`, nix `socket`); `clippy.toml` bans.
3. `platform/codesign.rs`: `peer_audit_token`, `SecVerifier`, `shared_verifier`; T22.
4. `server/signature.rs` + `signature_tests.rs` (fakes first: T1–T8, T29, T37, T38, then T12,
   T19–T21, T14–T15 child mechanism); `clippy.toml` six-API ban list + T17.
5. `Settings`/`bind`/`serve`/`connection::handle` wiring; `lib.rs` `start_with` params and D5;
   T18, T39; existing lib/listener tests updated for the new `bind`/`start_with` parameters.
6. `cli.rs` version line (`version_line_for`), T40; T13 (binary test file `tests/signature.rs`), `flag_set_is_closed`; T16,
   T17 in `tests/manifest.rs`.
7. Packaging: `sign.sh` map; `lib.sh` items 13–14; `check-release.sh` header; support fixture
   helper C program + stub `TeamIdentifier`; T23–T28; existing release-mode tests set
   `OCUI_FIXTURE_TEAM=TESTTEAM01`.
8. Docs (Doc fixes table). Self-review, claims scan, class sweep, round log.

## Self-review

Redone in full after the plan fix.

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1 (threat line now names Known limits 4, 7, 8), G2, G3 (six-API closed list, default: any listed API → clippy error; unlisted crates and FFI → Known limit 9), G4; each has invariant, threat line, closed allow-list, default branch and exact refusal (`Error{PeerRejected}` + close; build exit 1; clippy error; `check-release: Helper: …` exit 1). §8b shapes → T1, T2, T13–T15, T19–T21, T32–T33. |
| 2 Kinds | pass | `SignatureFailure` closed (D9), unlisted status → `Invalid{status}` (T6, T11); version-line shapes closed (T25, T40); identifier map closed (T27, T28); flag set closed (T13); queued-frame kinds Hello+Ping / Hello+Subscribe / Hello+Connect in T1. |
| 3 Locks | pass | one new shared resource: the check semaphore (4 permits), taken only by `check_signature`, never held with another lock; the shared blocking pool's other users are the Tunnel's `spawn_blocking` verifies (`git grep -n "spawn_blocking\|block_in_place" crates/helper` → `tunnel/start.rs:52`, `tunnel/probe.rs:32`), which take no permit; T37, T38. |
| 4 Tests | pass | AC1→T1,T2,T37; AC2→T3; AC3→T4,T17; AC4→T13–T16,T18; AC5→T23; AC6→T9,T10; D6 real line→T40; `make_verifier` error→T39; §8→T8,T19,T31; §8b→T1,T2,T13,T14,T20,T21,T32,T33; §9b→T7,T34,T35,T38; §13.1–6→T1,T4,T13–T15,T18,T23,T20/T30. |
| 5 Known limits | pass | limits 1–9: real other-team / unsigned / translocation (QA, N/A rows), pid reuse (3), bounded pool (4, rewritten), dev peers (5), cross-arch check-release (6), confused deputy (7), requirement pins team+id only (8), lint scope (9); 3–8 already in task §8, 4's "N" and 9 via Doc fixes. |
| 6 Siblings | pass | `git grep -n "accept()" crates/helper/src` → server/mod.rs:79 only; `git grep -n "spawn_blocking\|block_in_place" crates/helper` → tunnel/start.rs:52, tunnel/probe.rs:32 (rows), start.rs:70 hook `#[cfg(test)]` (row); `git grep -n "PeerPolicy"` → core peer.rs, helper listener.rs, server/mod.rs; `git grep -n "peer_cred\|UCred\|\.pid()\|set_other\|from_path\|SecCode::path" crates` → connection.rs:24 `peer_cred` only (no pid/path API in use). |
| 7 Doc fixes | pass | `git grep -n -i -E "uid-only\|until P3\|code signature\|signature check\|team id\|team-id"` outside tasks: AGENTS.md:42, architecture.md:64, threat-model.md:51, requirements.md:110 (true as written), app.md:105 (row, now with the 4-permit bound), README.md:123/127 and release.sh/sign.sh identity text (unchanged); `git grep -n "PeerRejected"` docs → app.md:109, core ipc/mod.rs:73 (rows); new rows: task §8 limit 4 "N"→4, limit 9, signature.rs module doc. |
| 8 Outbound order | N/A — no outbound call or job; the Security calls are local and read-only. |
| 9 Stale text | pass | round 1; no open decision left (F5 closed by the orchestrator: `SecVerifier` re-parses per call; one temp-listener fixture); no other-language idiom; no contract in this project. |

## Plan fix

Plan review round 1 (`030-log-rev-r1-plan.md`), normal findings F1–F4 (F5, F6 applied by the
orchestrator in 6b0162e).

| finding | what changed |
| --- | --- |
| F1 shared blocking pool | D3: a 4-permit `Semaphore` (`SIGNATURE_CHECK_PERMITS`, core) acquired inside the 2 s timeout and moved into the blocking closure; `SignatureCheck::Enforced` gains `permits`; Threads bullet names the Tunnel's `spawn_blocking` users; Siblings gain `tunnel/start.rs:52`, `tunnel/probe.rs:32`, `start.rs:70` (N/A, test-only); Known limit 4 rewritten; probe row; tests T37 (at most 4 calls, 5th refused at timeout, permits return), T38 (Tunnel blocking path still runs with 4 hung); Self-review row 3; Doc fixes: app.md row names the bound, task §8 limit 4 "N"→4, signature.rs module doc. |
| F2 G3 fail-open | clippy.toml ban list is the closed six-API list (`set_pid`, `set_other`, `UCred::pid`, `SecStaticCode::from_path`, `SecCode::path`, `LocalPeerPid`); G3 restated (invariant, threat line, allow-list, default); T17 asserts the exact sets; Known limit 9 (other crates, FFI) + task §8 Doc fixes row. |
| F3 threat line / limits | G1 threat line names the confused deputy, Apple Development / older-release binaries and the permit-holding peer; Known limits 7 and 8 (text as in the task doc §8); probe rows. |
| F4 untested behaviour | T40 (real `helper --version` line, parsed by lib.sh's `helper_team_line`; `VERSION_LINE` derived from `BUILD_SIGNATURE_POLICY` via `version_line_for`); T39 (`make_verifier` error → start fails, nothing bound); T1 gains queued `Hello`+`Subscribe` and `Hello`+`Connect` rows with the Tunnel call count 0; probe matrix updated. |
