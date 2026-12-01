---
task: 030
title: [Desktop] Code-signature check of every Helper peer (release builds)
type: Story
priority: P3
status: Merged to dev
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [028]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Architecture (Helper verifies the peer's UID/code signature), §Non-functional (Security); app.md _Privileged helper and IPC_; AGENTS.md _Helper command set_
adr_refs: [0001]
fr_refs: [NFR-SEC-002]
security_sensitive: true # guard: the Helper's peer authentication
data_loss: false
estimate: 5
created: 2026-11-25
---

# 030 — [Desktop] Code-signature check of every Helper peer (release builds)

## 1. Objective

Close the gap every earlier Helper task left open ("UID-only until P3"): in release builds, the
Helper serves a connection only if the process its audit token names at accept is our own signed
Agent or CLI, checked on every connection before anything is read; after that check it cannot tell
which client-side process sends or reads a frame (Known limit 10), which follow-up 030.01 must fix
before any release with a team id.

## 2. Scope

- Build setting `[workspace.metadata.app] team-id` (empty now); `ocui-core/build.rs` exposes it
  (as the bundle id). A Helper built with a non-empty team id **always** enforces the check; one
  built without logs `signature check disabled: dev build` once and keeps only the uid check.
  No flag or environment variable changes this.
- Helper `platform/codesign`: on accept, read the peer's audit token (`getsockopt(LOCAL_PEERTOKEN)`),
  get its `SecCode` (`SecCodeCopyGuestWithAttributes` with `kSecGuestAttributeAudit`), and check
  it with `SecCodeCheckValidity` against the requirement
  `anchor apple generic and certificate leaf[subject.OU] = "<team id>" and
(identifier "dev.ofsazib.openconnect-ui" or identifier "dev.ofsazib.openconnect-ui.cli")`
  (closed list of identifiers; 036 adds the CLI binary with that identifier).
- Order on every connection: uid check (000.01 / 029 claim) → signature check → read. Any failure
  → `PeerRejected`, close, a log line with the failure kind (no path, no pid).
- `check-release.sh` (028): refuses a release whose Helper was built without a team id, and checks
  the Agent's and CLI's signing identifiers match the list.
- `helper --version` prints `helper <version> (team-id <T or none>)`; `check-release.sh` reads that
  line; an ad-hoc release needs a dev-build Helper (`none`); `sign.sh` signs `Contents/MacOS/helper`
  as `<id>.helper` and `Contents/MacOS/ocui` as `<id>.cli`.
- Verifier behind a `PeerVerifier` trait so the decision logic is tested with fakes; the real
  verifier is exercised in QA with a Developer ID.

## 3. Out of Scope

- The claim (029) and bundling openconnect (031); the Agent verifying the Helper (the socket's
  root-owned directory already authenticates it).

## 4c. Technical Requirements — Desktop

- Design reference: none.
- Menus / windows: [N/A]
- Platform code: Security framework (`SecCode*`) via objc2/`security-framework` in the Helper's
  `platform/codesign`.
- Threads: the check runs in the connection task before the first read; it's bounded by a 2 s
  timeout (a hung check → `PeerRejected`).
- Stored data: none.
- Processes and IPC: no new message; `PeerRejected` now also covers signature failures.
- OS states: Agent updated (new signature, same team/id) → passes; an old unsigned Agent after
  updating the Helper → refused (README).
- Accessibility: [N/A]

## 5. Functional Requirements

- NFR-SEC-002 — code-signature part: the peer's code signature is checked on every connection
  in release builds.

## 6. Acceptance Criteria

- A Helper built with a team id refuses (before any read) a peer whose verifier result is: not
  signed, ad-hoc signed, signed by another team, signed by our team with an identifier not in the
  list, or a check that errors or times out (fake verifier table) (NFR-SEC-002).
- It serves a peer whose result is "valid for the requirement" (NFR-SEC-002).
- The check uses the audit token, never the pid (code review + a test that the verifier is called
  with the token from `LOCAL_PEERTOKEN`) (NFR-SEC-002).
- A Helper built without a team id logs `signature check disabled: dev build` once and applies
  only the uid check; there is no runtime way to disable the check in a team-id build (no flag,
  env var or file — tested by trying each) (NFR-SEC-002).
- `check-release.sh` fails a release built without a team id (NFR-SEC-002).
- The requirement string is built from the build-time constants only (no input from the peer)
  (NFR-SEC-002).

## 8. Edge Cases

- Peer exits between accept and check → the check fails → `PeerRejected`.
- Agent running from a translocated path (Gatekeeper App Translocation) → its signature is still
  valid → served.
- Known limits:
  1. Without a Developer ID (none yet), the real verifier can only be QA'd later; until then all
     builds are dev builds (uid check only).
  2. A process running as the allowed user that injects into the signed Agent (if the hardened
     runtime allowed it) would pass; the hardened runtime (028) without the
     `get-task-allow`/library-validation exceptions blocks that.
  3. Closed by 030.01 / 030.02: The audit token carries the pid version, so a token read before the peer's pid is reused
     names no code afterwards (`NoGuest`), and a token re-read after a reuse differs from the
     checked one (`PeerChanged`, Fix Round 2). The token itself is looked up by pid when the
     Helper reads it (`LOCAL_PEERTOKEN` names the socket's last user): if the connecting process
     exits while another process keeps the socket and its pid is reused by an allowed binary
     before the accept-time read, that binary is checked (the window of Known limit 10 a); no
     deterministic test (needs a pid wrap).
  4. Closed by 030.02: At most 4 (`SIGNATURE_CHECK_PERMITS`) signature checks hold blocking threads; while 4 are hung, every further peer (the
     Agent included) is refused at 2 s until one returns.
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
  9. Closed by 030.02 (the four security-framework bans stay in the root clippy.toml (Agent), the two socket bans are removed): The no-pid lint (`clippy.toml`) covers six named APIs (`GuestAttributes::set_pid`,
     `GuestAttributes::set_other`, `tokio` `UCred::pid`, `SecStaticCode::from_path`, `SecCode::path`,
     `sockopt::LocalPeerPid`, caught in imports and type positions only, not a fully qualified
     value use); a pid or path lookup through another crate's API is not linted (a new
     dependency is reviewed); raw FFI needs `unsafe`, which the Helper forbids.
  10. Closed by 030.01 / 030.02: After the accept-time check the Helper cannot tell which process on the client side sends
      or reads a frame: the audit token names the socket's last user, looked up by pid when the
      Helper reads it, not the process that connected, wrote the bytes or reads the replies. The
      Helper reads it at accept, before the wait for a check permit (T41), and again before it
      handles each frame read before `Subscribe` and before each write to a subscribed
      connection (`serve_subscriber` holds only a read-only `subscriber::Reader` and the
      `subscriber::Writer` whose one write re-checks; a frame after `Subscribe` is answered only
      with an `Error`, by that write); another token → `PeerRejected`, the connection closes
      (T42, T45–T47). That catches only a holder of the socket that uses a write/send-family or
      recv- family call on it. Still open: (a) a peer that execs an allowed binary after
      connecting but before the accept-time read is checked as that binary, and the frames it
      queued before the exec are served (a queued `Subscribe` then streams every event, Session
      cookies included, to any holder of the socket) (review r1: 4/60 under load, 0/40 on an
      idle host); (b) a holder that writes with `sendfile(2)` never becomes the socket's last
      user, so its frames pass every re-read at any time after the check, with nothing done by
      the checked process (T48); a frame another holder writes with `write`/`send` is also
      missed when the checked process uses the socket between that frame and the Helper's token
      read; (c) a holder that only reads, waiting with `select`/`poll` (which do not make it the
      socket's last user), reads everything the Helper wrote since its last use of the socket in
      one read, every reply and event (Session cookies included) up to the first token read
      after that read (T49); (d) a dev build reads no token. (b) and (c) need a socket whose
      accept- time check passed: (a), Known limit 3, or a checked process that shares its
      socket. Follow-up task 030.01 (a redesign: the peer's identity is not taken from the
      socket's last user; the Helper speaks first with a nonce; the `sendfile` writer and the
      `select`/`poll` reader shapes are in its scope; ADR) must land before any release with a
      team id.
  11. Closed by 030.02: The construction removes every handle to the subscribed socket from `serve_subscriber`
      except `Reader` (reads only) and `Writer` (re-checked write). Its compile-time check fails
      the build if either type gains one of the named traits (`AsRef`, `AsMut`, `Borrow`,
      `BorrowMut` or `Into` of the tokio or std `UnixStream`, `OwnedReadHalf`, `OwnedWriteHalf`
      or `OwnedFd`; `AsFd`, `AsRawFd`, `IntoRawFd`, `Deref`, `AsyncWrite`, `io::Write`) and
      checks nothing else: an inherent accessor, an impl on `&Reader` or `&Writer` (such as
      `From<&Reader> for BorrowedFd`), or any other way back to the socket written inside the
      `subscriber` module is caught only in review. Safe code anywhere in the Helper can also
      name a descriptor by its number (`nix::sys::socket::send` takes a `RawFd`; opening
      `/dev/fd/<n>`); no such call exists in `crates/helper/src` today, and a new one is caught
      only in review.

## 8b. Hostile shapes

- Guard: peer authentication. Threat model: a process running as the allowed user (malware,
  another app) talking to the root Helper; pid-reuse races. Allow-list: a peer valid for the
  requirement in §2. Refused, each a §13 test (fake verifier + real calls where possible): an
  unsigned binary, an ad-hoc signed copy of the Agent, our Agent re-signed by another team, a
  binary with our identifier but another team, `dev.ofsazib.openconnect-ui.helper` (not in the
  list), a verifier timeout, a peer that exits mid-check, a runtime attempt to disable the check
  (`OCUI_NO_CODESIGN=1`, `--no-codesign`) in a team-id build.

## 9. Dependencies

- 028 (release signing; the identifiers and team id it signs with).

## 9b. Interactions with merged work

- 000.01's peer uid check and its hostile table: the signature check is added after it; the table
  gains rows.
- 029's claim uses this check for the first claim.
- 036's CLI must be signed with `dev.ofsazib.openconnect-ui.cli`.
- Every earlier task's "UID-only until P3" known limit is closed by this task for release builds.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `LOCAL_PEERTOKEN` (`SOL_LOCAL`, value 6) gives the 32-byte `audit_token_t`.

## 11. QA Notes

- With a Developer ID build: the signed Agent connects; an ad-hoc signed copy of the same Agent →
  refused; `ocui` CLI (036) signed → works.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Fake verifier table: each refused result → `PeerRejected` before read; valid → served.
- [ ] Audit token passed to the verifier (not the pid).
- [ ] Team-id build: each runtime-disable attempt has no effect.
- [ ] No-team-id build: one log line, uid check only.
- [ ] `check-release.sh` refuses a no-team-id release.
- [ ] Real verifier with real signatures: QA (Known limit 1); a local test with an ad-hoc signed
      peer confirms it is refused by the real verifier when a test team id is compiled in.

## 14. Spec Reference Summaries (Pre-fetched)

- §Architecture: the Helper verifies the peer's UID/code signature.
- §Non-functional: peer check on every connection.
- AGENTS.md _Helper command set_: checks the peer (uid, and code signature in release builds) on
  every connection.
