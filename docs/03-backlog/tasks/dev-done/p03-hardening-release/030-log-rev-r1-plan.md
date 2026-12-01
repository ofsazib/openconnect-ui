verdict: FAIL
mode: plan
pass_sha: e049772c97219a4512a59d128e20c8d8f43c6d15

# 030 — plan review, round 1

Read: the task doc, `030-log-plan.md`, spec `spec_refs` lines (interface spec §Architecture l.32,
§Non-functional l.91; NFR-SEC-002 row), `app.md` _Privileged helper and IPC_, `general.md` →
_Claims and guards_ / _Guards_, the 029, 031 and 036 task docs (for the 9b siblings), and the
`security-framework 3.7.0` / `tokio 1.54.1` API surface the plan names. No source code under
review, no tests, probes or `make` targets (plan mode; run: quick).

## Checklist

| item                              | result                                                                                                             |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| 1 Threat model and refusal shapes | FAIL — G3 default branch is fail-open (F2); G1 threat line incomplete (F3)                                         |
| 2 Kinds                           | pass — `SignatureFailure` closed with `Invalid{status}` default; G4 line shapes closed; identifier map closed      |
| 3 Locks                           | FAIL — "N/A, no shared state" misses the shared tokio blocking pool the check occupies (F1)                        |
| 4 Each AC/behaviour → test row    | FAIL — D6 real `--version` line, `make_verifier` error path, T1 queued `Subscribe`/`Connect` rows (F4)             |
| 5 Known limits                    | FAIL — confused deputy, Developer-ID/hardened-runtime not pinned by the requirement (F3); limit 4 understates (F1) |
| 6 Siblings                        | FAIL — blocking-pool users (F1); pid/path lookup APIs beyond the two banned (F2)                                   |
| 7 Doc fixes exact                 | FAIL [wording] — F6                                                                                                |
| 8 Outbound order                  | N/A — no outbound call or job; Security framework calls are local and read-only                                    |
| 9 Known traps / stale text        | FAIL [wording] — open decisions left "decided at build" (F5)                                                       |

Self-review rows 3, 4, 6, 7 and 9 marked pass/N/A but fail as above.

## Findings (most severe first)

### F1 — Hung signature checks share tokio's blocking pool with the Tunnel's Connect/Probe; no bound, siblings not listed

- Where: plan l.20 (D3), l.65-67, l.151, l.178-180 (Known limit 4), Self-review row 3.
- What: each check runs `spawn_blocking` and is abandoned (not cancelled) at 2 s. A same-uid peer
  (the G1 threat actor) can open many connections; any Security call that hangs (e.g. a peer
  executable on a user-mounted network/FUSE volume whose pages never arrive) pins a blocking
  thread per connection, unbounded up to 512. The same pool runs the Helper's
  `tunnel/start.rs:52` (`spawn_blocking(verify)` on every Connect) and `tunnel/probe.rs:32`
  (ProbeFingerprint). Known limit 4 says only "delays later checks"; the Tunnel siblings are not
  in the Siblings table. The guard added for this task becomes a lever for an unauthenticated
  (signature-wise) peer to stall the legitimate Agent's Connect.
- Fixed looks like: a `tokio::sync::Semaphore` (small, e.g. 4 permits) for signature checks;
  the permit is acquired inside the same 2 s `timeout` and moved into the blocking closure, so
  checks can never hold more than N blocking threads (a peer waiting for a permit is refused at
  2 s, fail closed). New Test rows: (a) N fakes hung + one more connection → refused at timeout
  with `kind="timeout"`, fake call count == N; (b) with N hung checks, a `spawn_blocking` task of
  the Tunnel path (stub `verify`) still completes. Siblings table gains the two Tunnel rows;
  Known limit 4 rewritten to "at most N checks hold blocking threads; while N are hung, every
  further peer (the Agent included) is refused at 2 s until one returns".
- Class: unbounded shared resource consumed by a pre-authentication path.

| shape / sibling                                        | plan covers?           |
| ------------------------------------------------------ | ---------------------- |
| `tunnel/start.rs:52` Connect verify (`spawn_blocking`) | no                     |
| `tunnel/probe.rs:32` ProbeFingerprint verify           | no                     |
| `tunnel/start.rs:70` `before_stdin` hook               | n/a (`#[cfg(test)]`)   |
| later signature checks                                 | yes (limit 4)          |
| accept loop                                            | yes (not blocked; T12) |

### F2 — G3 "looked up by audit token only": the lint bans 2 APIs, the default lets every other pid/path lookup through

- Where: plan l.21 (D4), l.86 (G3), l.116 (T17).
- What: G3's invariant is "the guest is looked up by audit token only", allow-list
  `set_audit_token`, but the mechanism bans only `GuestAttributes::set_pid` and
  `nix::sys::socket::sockopt::LocalPeerPid`. Without `unsafe` (the Helper keeps
  `forbid(unsafe_code)`), these reach the same effect and are not banned:
  `GuestAttributes::set_other(CFString::from_static_string("pid").as_concrete_TypeRef(), CFNumber)`
  (security-framework 3.7.0 `code_signing.rs:151`, public, safe);
  `tokio::net::unix::UCred::pid()` (tokio 1.54.1 `ucred.rs:31`; `connection.rs:23` already
  holds the `UCred`); `SecStaticCode::from_path` / `SecCode::path` (path-based lookup: the
  TOCTOU class the audit token exists to close). That is a fail-open default
  (`general.md` → _Guards_ rule 5): the lint recognises two bad shapes and passes the rest.
- Fixed looks like: `clippy.toml` `disallowed-methods` = closed list {`GuestAttributes::set_pid`,
  `GuestAttributes::set_other`, `tokio::net::unix::UCred::pid`, `SecStaticCode::from_path`,
  `SecCode::path`} + `disallowed-types` {`LocalPeerPid`}, each with a reason; G3 restated as
  "these six APIs are refused by clippy; the token reaches `copy_guest_with_attribues` only
  through `set_audit_token` in `platform/codesign.rs`"; T17 asserts every entry; the remaining
  unlisted shapes (raw FFI, needs `unsafe`, forbidden) named as the limit.

| shape                                                     | banned by plan?                 |
| --------------------------------------------------------- | ------------------------------- |
| `GuestAttributes::set_pid`                                | yes                             |
| `sockopt::LocalPeerPid`                                   | yes                             |
| `GuestAttributes::set_other` with key `"pid"`             | no                              |
| `tokio::net::unix::UCred::pid()`                          | no                              |
| `SecStaticCode::from_path` (+ `SecCode::path`)            | no                              |
| raw `SecCodeCopyGuestWithAttributes` / `libc::getsockopt` | yes (needs `unsafe`, forbidden) |

### F3 — G1 threat line and Known limits omit what the requirement does not authenticate

- Where: plan l.84 (G1 threat line), l.171-185; task doc §8 Known limit 2.
- What: (a) Confused deputy: the allowed binaries are runnable by any same-uid process with
  attacker-chosen arguments — 036's signed `ocui` falls back to the Helper for `disconnect` and
  `status` (036 l.40), the Agent has `--ping-helper`. The check authenticates the binary, not the
  caller's intent; the threat line says it protects against "malware … driving the root
  Helper" without this limit. (b) The §2 requirement pins team + identifier only, not the
  Developer ID certificate type nor the hardened-runtime flag: a binary our team signs with
  `<id>` under an Apple Development certificate (typically `get-task-allow`, so injectable by a
  same-uid process) passes, as would any older signed release (downgrade). Known limit 2's
  "the hardened runtime (028) blocks that" holds only for `make release` artifacts.
- Fixed looks like: G1 threat line gains "Does not protect against … a same-uid process running
  the signed Agent or `ocui` with its own arguments, nor a binary our team signed with an allowed
  identifier outside `make release` (Apple Development certificate, older release)"; Known limits
  (plan + orchestrator's task-doc §8 row) gain:
  "7. The check authenticates the peer's binary, not who launched it: any process of the allowed
  user can run the signed Agent or `ocui` (036) and drive the Helper through their own commands."
  "8. The requirement pins the team and the identifier only (task §2), not the Developer ID
  certificate type or the hardened-runtime flag: a binary the team signs with an allowed
  identifier under an Apple Development certificate, or an older signed release, passes; Known
  limit 2 holds for `make release` artifacts only."
  (Or a clarification asking to add the Developer ID OIDs to the §2 requirement; either closes it.)

| shape                                                       | in threat line / limits? |
| ----------------------------------------------------------- | ------------------------ |
| signed `ocui disconnect` run by malware                     | no                       |
| Agent `--ping-helper` run by malware                        | no                       |
| Apple Development-signed `<id>` build with `get-task-allow` | no                       |
| older signed release (downgrade)                            | no                       |
| injection into hardened Developer ID Agent                  | yes (limit 2)            |

### F4 — New behaviour without a Test table row

- Where: plan l.23 (D6), l.47 (`make_verifier` error), l.100 (T1), l.140, l.158.
- What: (a) D6: the real `helper --version` line is the one thing check-release item 14 trusts,
  but only the C fixture (T23–T26) prints it; no row runs the real binary, so the fixture and
  the real output can drift and item 14 would refuse every real release (or accept a wrong
  shape). (b) `start_with` with a failing `make_verifier` → "start fails `cannot build the code
requirement`, nothing bound": a fail-closed branch of G1 with no row. (c) The probe matrix
  (l.140) and Siblings (l.158) cite "T1 row with `Subscribe`", and the probe matrix lists
  `Connect` (the secret-bearing frame); T1's row list (l.100) has neither.
- Fixed looks like: (a) `tests/signature.rs::version_line_names_the_team`: the built `helper
--version` stdout == `helper <CARGO_PKG_VERSION> (team-id none)\n`, and the same line passes
  lib.sh's item-14 parser in adhoc mode; `VERSION_LINE` derived from `BUILD_SIGNATURE_POLICY`
  (not a second read of `TEAM_ID`). (b) `lib::tests::verifier_build_error_fails_start`:
  `start_with(.., Enforced(TESTTEAM01), |_| Err(..))` → `Err` with that text, socket path not
  created. (c) T1 rows: queued `Hello`+`Subscribe`, queued `Hello`+`Connect` → only
  `Error{PeerRejected}` then EOF.

| shape                             | row?                       |
| --------------------------------- | -------------------------- |
| real helper `--version` line      | no                         |
| `make_verifier` Err at start      | no                         |
| queued `Subscribe` before verdict | cited, not in T1           |
| queued `Connect` before verdict   | cited in matrix, not in T1 |
| queued `Hello`+`Ping`             | yes (T1)                   |

### F5 — [wording] Open decisions left for build time

- `030-log-plan.md:45`: old "`SecVerifier` is `Send + Sync` via a `Mutex`-free design only if the
  crate marks them so; otherwise hold the requirement text and parse per call (decided at build,
  logged)." → new "`SecRequirement` and `SecCode` are not `Send`/`Sync` in security-framework 3.7.0
  (`declare_TCFType!` without `unsafe impl`), so `SecVerifier` holds the requirement text, `new`
  parses it once to fail start early (`Err(SignatureFailure::Invalid{status})`), and `verify`
  parses it again per call on the blocking thread."
  (also l.45 "`Result<Self, SignatureFailure-ish error>`" → "`Result<Self, SignatureFailure>`").
- `030-log-plan.md:56`: old "`crates/helper/tests/hostile.rs` / new `tests/signature.rs` | T13–T15
  (binary-level)." → new "new `crates/helper/tests/signature.rs` | T13 and T18's binary half
  (binary-level); T14–T15 live in `src/server/signature_tests.rs`."
- `030-log-plan.md:91-92`: "(or a temp listener if `LOCAL_PEERTOKEN` is not served on a
  socketpair — checked first, logged)" → state the one fixture chosen (T4(b) already needs a temp
  listener: use "a temp `UnixListener` in a tempdir" for all rows).
- `030-log-plan.md:238`: Self-review row 9 "no \"open decision\"" → re-mark after the three fixes.

### F6 — [wording] Doc fixes rows without exact new text, and task-doc rows missing

- `030-log-plan.md:203` check-release.sh new text: "13. signing identifiers: the app is `<id>`,
  `Contents/MacOS/ocui` (when present) is `<id>.cli`, no other code file is `<id>` or `<id>.cli`; 14. Helper team id: `Contents/MacOS/helper --version` is exactly `helper <version> (team-id <T>)`;
  release: `T` is 10 of A-Z0-9 and equals the app's TeamIdentifier; adhoc: `T` is `none`." and
  "the --app form runs 1, 6–9, 13 and 14".
- `:204` lib.sh: "check_app … the app items of check-release.sh (6–9, 13–14); team_of prints the
  `TeamIdentifier=` value of `codesign -d --verbose=2` output; identifier_of prints its
  `Identifier=` value."
- `:205` sign.sh: "sign each Mach-O and script except the main executable with `--force --options
runtime`; Contents/MacOS/helper with `--identifier <bundle id>.helper` and Contents/MacOS/ocui
  with `--identifier <bundle id>.cli` (a closed map; other code keeps codesign's default)".
- `:206` README new paragraph: "`[workspace.metadata.app] team-id` in `Cargo.toml` is the
  Developer ID team (10 characters, A-Z and 0-9). A Helper built with it set serves only peers
  signed by that team as the app (`<bundle id>`) or the `ocui` CLI (`<bundle id>.cli`): after
  updating to such a Helper, an older unsigned or ad-hoc signed Agent is refused. A release needs
  it set (`check-release.sh` refuses a Helper built without it); an ad-hoc build needs it empty.
  Keep it empty for development (the Helper then logs `signature check disabled: dev build` and
  checks the uid only)."
- Add row: task doc §2, after the `check-release.sh` bullet: "`helper --version` prints `helper
<version> (team-id <T or none>)`; `check-release.sh` reads that line; an ad-hoc release needs a
  dev-build Helper (`none`); `sign.sh` signs `Contents/MacOS/helper` as `<id>.helper` and
  `Contents/MacOS/ocui` as `<id>.cli`." (D6, D7, D8 are new behaviour beyond §2.)
- Add row: task doc §8 Known limits 7–8 (F3 text) and limit 4 as rewritten in F1.

## Rulings on the items the implementer flagged

- D7 (ad-hoc release needs a dev-build Helper): accept — an ad-hoc artifact whose Helper enforces
  a team would refuse its own Agent; needs the task-doc §2 doc fix (F6).
- D8 (`ocui` → `<id>.cli`, `helper` → `<id>.helper`): accept — matches 036 l.30
  (`Contents/MacOS/ocui`, `…cli`) and 029 l.29 (label `<id>.helper`); 031's
  `<id>.openconnect*` prefix ids stay allowed by item 13.
- T14/T15 child re-run: accept as the "tried each" evidence; it passes the policy explicitly, so
  it does not exercise `start`'s pick — that stays by construction (D1, one call site, T16).
- C fixture + `OCUI_FIXTURE_TEAM=TESTTEAM01`: accept (`cc` comes with the Xcode CLT, README l.9).
- `start_with` new params: accept (it is already private, `crates/helper/src/lib.rs:79`).
- Known limits 3, 5, 6: accept; 4: rewrite per F1.

## Non-blocking notes

- defer (029): with no claim yet, 029 lets the first signature-valid peer claim the Helper; a
  signed `ocui` run by another local user passes 030's check (it authenticates the binary, not
  the user) — 029's plan should list it.
- accept (QA): `SecCodeCheckValidity` with default flags may validate the bundle's static
  resources; measure a real check against the Developer ID Agent in QA against the 2 s timeout
  (wait/timeout flag).

## Commands run

| command                                                                                                   | exit |
| --------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                        | 0    |
| `git grep -n -i -E "uid-only\|until P3\|code.signature\|signature check\|team.id" -- ':!docs/03-backlog'` | 0    |
| `git grep -n "spawn_blocking\|block_in_place" -- crates/helper`                                           | 0    |
| `git grep -n "fn start_with\|start_with(" -- crates/helper`                                               | 0    |
| `git grep -n -E "UnixListener\|\.accept\(" -- crates/helper/src`                                          | 0    |
| `git grep -n "peer_cred\|\.pid()" -- crates/helper/src/server`                                            | 0    |
| `git show HEAD:crates/core/build.rs`, `git show HEAD:crates/helper/src/tunnel/start.rs`                   | 0    |
| `git rev-parse HEAD`                                                                                      | 0    |
