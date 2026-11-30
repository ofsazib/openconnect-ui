---
task: 016
title: [Desktop] ocserv integration test target (make it)
type: Task
priority: P1
status: Merged to dev
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [013, 014]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Build and test (ocserv integration test); tech §8 Testing; ADR 0003
adr_refs: [0003]
fr_refs: [NFR-TEST-002]
security_sensitive: false # test-only: a throwaway ocserv and fixture credentials; no product guard, secret store or outbound call changes
data_loss: false
estimate: 5
created: 2026-11-25
---

# 016 — [Desktop] ocserv integration test target (make it)

## 1. Objective

Prove the real thing works end to end — the installed root Helper running openconnect against a
real gateway — for connect, reconnect and Session cookie reuse, in a separate `make it` target
that stays out of `make check` (ADR 0003).

## 2. Scope

- `tests/it/ocserv/Dockerfile`: ocserv on a Debian base pinned by digest, the ocserv package
  version pinned; a self-signed server certificate generated at image build; one test user
  `it-user` with a fixture password; `ocserv.conf` with password auth, a /24 pool on a private
  range, no default route pushed (split routes only, so the Mac's own traffic isn't captured).
- `make it` (human/CI-run, never in `check`):
  1. checks prerequisites: Docker running, the pinned openconnect present (005), the Agent not
     running, the Helper installed, answering `Ping` (002) and `Idle`, and `sudo -v` granted; each
     missing one stops with exit 2 and the fix (start Docker, `make helper-install`, quit
     OpenConnect UI, disconnect the Tunnel);
  2. builds the image and starts the container on `127.0.0.1:<random port>` with
     `--cap-add NET_ADMIN --device /dev/net/tun`;
  3. runs `crates/it` (a test-only crate, not built by `check`): a Rust test client that speaks
     IPC v2 to the installed Helper and runs the scenarios below;
  4. stops and removes the container (also on failure / Ctrl-C).
- Scenarios (each a named test; the fixture gateway asks no one-time code, so an OtpRequested event or an AwaitingOtp state fails the scenario, and an own AwaitingOtp Tunnel is disconnected by the after-hook):
  - `probe_then_pin`: `ProbeFingerprint` returns the container's pin (013);
  - `connect_with_password`: `Connect` with the pin and password → `Connected` with an IP in
    the pool; `CookieIssued` received (008);
  - `disconnect_clean`: `Disconnect` → `Clean`, the utun interface is gone;
  - `reconnect_with_cookie`: kill the openconnect child with `sudo pkill -KILL -f <pinned
openconnect path>` (SIGKILL: SIGTERM would log the session off; a step `make it` runs) → `Exited`; `Connect` with the cookie → `Connected` without
    the password;
  - `cookie_rejected_then_password`: restart ocserv (sessions dropped) → cookie `Connect` →
    `CookieRejected`; password `Connect` → `Connected`;
  - `wrong_password`: → `Exited { AuthFailed }`;
  - `pin_mismatch`: a wrong stored pin → `Exited { CertMismatch }` with the real pin;
  - `suspend_and_kick`: `Suspend` → `Suspended { Hangup }`; cookie `Connect` → `Connected`;
    `Kick` → still `Connected` afterwards.
- README: how to run `make it`, prerequisites, what it touches (a utun interface while running).
- Fixture credentials live only in `tests/it/` and are allow-listed for gitleaks by path.

## 3. Out of Scope

- Running in CI (no macOS runner with Docker and root yet — ADR 0003 revisit trigger).
- Protocols other than AnyConnect/ocserv; MFA/TOTP (P2).
- UI automation of the menu or windows (the test drives the Helper, as the Agent would).

## 4c. Technical Requirements — Desktop

- Design reference: none.
- Menus / windows: [N/A]
- Platform code: none in the product; the test client reuses `ocui-core::ipc`.
- Threads: the test client is a tokio test; scenarios run sequentially (one Tunnel at a time).
- Stored data: none in the user's Keychain or `profiles.toml` (the client sends Profiles and
  secrets directly over IPC); the container and image are removed after the run (the image may
  stay cached).
- Processes and IPC: IPC v2 to the installed Helper at the production socket path; Docker CLI;
  the kill step is `tests/it/kill-openconnect.sh` (`sudo -n pkill -KILL -f` on the pinned path,
  after `make it`'s `sudo -v` at the prerequisite check and again before the scenarios), the
  only sudo step.
- OS states: the Mac's own network must keep working during the run (no default route pushed).
- Accessibility: [N/A]

## 5. Functional Requirements

- NFR-TEST-002 — full: an integration test against a local ocserv (Docker) for connect,
  reconnect and Session cookie reuse, as a separate make target outside `check`.

## 6. Acceptance Criteria

- `make it` with the prerequisites met runs all eight scenarios and exits 0 on the current code
  (NFR-TEST-002).
- Each missing prerequisite (Docker down, Helper not installed or not answering, pinned
  openconnect missing, the Agent running, sudo refused) stops `make it` before any container starts, exit 2, with the fix named
  (NFR-TEST-002).
- The container is removed after a pass, a failure and an interrupt (NFR-TEST-002).
- `make check` doesn't build `crates/it` or run any of these tests (it stays host-only per ADR
  0003); `make help` lists `it` (NFR-TEST-002).
- The ocserv image's base is pinned by digest and its package by version; nothing is pulled by a
  floating tag (NFR-TEST-002).
- The fixture password exists only under `tests/it/`; `make security` (gitleaks) passes with the
  path allow-list and still fails on the same string planted elsewhere (NFR-TEST-002).
- During the run, `route -n get default` still points at the Mac's normal gateway (no default
  route pushed) (NFR-TEST-002).

## 8. Edge Cases

- Port already in use → a new random port.
- Docker Desktop not running → prerequisite failure, no hang (5 s timeout on `docker info`).
- A previous run's container left behind → removed by label before starting.
- The Helper busy with a real user Tunnel → `make it` refuses to start (`Status` not `Idle`) so
  it never tears down the user's VPN.
- Known limits:
  1. Needs a human (sudo for the kill step, the installed Helper); agents and `make check` don't
     run it (ADR 0003).
  2. Covers ocserv/AnyConnect only.
  3. openconnect's message table (007) is only verified for the lines these scenarios produce.
  4. A pinned Debian package version that the mirror no longer carries fails `docker build` (exit
     1); bump the `ARG` and the round log.
  5. DTLS is off (TCP-only CSTP); DTLS paths are not covered.
  6. The Agent check is `pgrep -x agent`: any process named `agent` makes `make it` refuse.
  7. `crates/it` is linted and unit-tested by `make it` (step 1e), not by `make check`.
  8. The kill relies on the `sudo -v` timestamp (default 5 min, per tty), refreshed by a second
     `sudo -v` just before the scenarios (R4 note); a scenario run longer than sudo's timeout
     fails the kill step (`sudo -n` exit 1) instead of prompting. On every exit after the first `sudo -v`,
     `make it` runs `sudo -k`, which also ends a timestamp the terminal held before the run.
  9. A user connecting during the run is detected (G4: the scenario fails) but not prevented; no
     test reproduces it.
  10. `scripts/app-related.mjs` treats `crates/it/` changes as "any other path" (every member's
      tests run).
  11. The kill step is SIGKILL: vpnc-script's disconnect phase does not run for that Tunnel (the
      kernel removes the utun and its routes).
  12. Only ocserv and openssl are pinned by version; their Debian dependencies come from the
      bookworm mirror at build time.
  13. An installed Helper older than tasks 013/014 answers Ping and Status but refuses
      ProbeFingerprint, Suspend and Kick; those scenarios fail: run `make helper-install`.
  14. The test client is an unsigned binary checked by uid only; when the Helper adds the release
      code-signature peer check, `make it` needs a matching dev-signing path.
  15. A SIGTERM sent to `scripts/it.sh` alone (not its process group) runs the cleanup only after
      the foreground `cargo test` ends.
  16. A SIGKILL to `scripts/it.sh`, or a cleanup whose `it-preflight --disconnect-own` fails
      (Helper unreachable, a foreign state), leaves the test Tunnel up; the script names it and the
      fix (start OpenConnect UI and Disconnect, or `make helper-install`).
  17. The after-hook reads `Status`, then sends a `Disconnect` that names no Profile; a user who
      connects in that gap loses their Tunnel (the class of limit 9; review r1-sec N2).
  18. `kill-openconnect.sh` accepts `/` and `/.` as a path; harmless because `make it` always
      passes the pinned constant (review r1-sec N3).
  19. The gitleaks path allow-list exempts the whole `tests/it/ocserv/it-user.env` from every rule;
      `fixture::parse` (at scenario time) and G6's `fixtureErrors` (in `make test`, also refusing
      a CR) limit what that file may hold (review r1-sec N4, r2 N1).
  20. The Dockerfile pin check (G6) allows `openssl s_client`: outbound traffic during the build,
      not a package install (review r1-sec N5).
  21. G6 runs in `make test` (node tests), not inside `make it` before `docker build`; a local edit
      that fails G6 still builds under `make it` until `make test` / `make check` runs.
  22. G6 reads `it-user.env` through the filesystem (a symlink is followed); git tracks it as a
      regular file (mode 100644).
  23. G6 does not read `ocserv.conf`: it is config read when the container starts, not run during
      the build.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]. Safety rule instead: `make it` never touches a
  running user Tunnel (refuses unless `Idle`) and removes only containers carrying its own label.

## 9. Dependencies

- 013 (`ProbeFingerprint`), 014 (`Suspend`/`Kick`); through them every Helper and IPC task.

## 9b. Interactions with merged work

- 000.01's Makefile: adds `it` to the target list; `check` and its heavy-run lock unchanged; `make
help` lists 23 targets (22 before, with dev's `perf`; no automated count test exists).
- 000.01's gitleaks allow-list: one path added for `tests/it/`.
- `deny.toml`: `crates/it` is a separate workspace (root `exclude`); `make security` scans its
  `Cargo.lock`, so its dependencies still pass `make security`.
- 020 / 025 / 026 (`ProfileInput.auth`, `routing`, `dns`): the scenarios' Profile is
  `auth = password`, `server` routing (the gateway's one route) and `server` DNS (unchanged).

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `crates/it` is a separate workspace (root `exclude`); `make security` scans its `Cargo.lock`;
  `make it` runs `scripts/it.sh`.

## 11. QA Notes

- `make helper-install`, start Docker, quit OpenConnect UI, `make it` (a sudo prompt; a second one only when the image build outlasts sudo's timeout) → eight passes; `docker ps -a` shows no leftover
  container; your normal internet works throughout.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] The eight scenarios in §2, each a named test asserting the stated events.
- [ ] Given each missing prerequisite (faked: `docker` not on PATH, Helper ping fails, pinned
      binary absent), then exit 2 with the named fix and no container started.
- [ ] Given a failing scenario / Ctrl-C (trap), then the container is removed.
- [ ] Given the Helper reports `Connected`, then `make it` refuses to start.
- [ ] Given `make check`, then `crates/it` is not compiled (asserted by `cargo metadata`
      workspace_members and by the check log).
- [ ] Given the fixture password planted outside `tests/it/`, then gitleaks fails.
- [ ] Core / UI thread / OS states: N/A — test harness; the product code is unchanged.

## 14. Spec Reference Summaries (Pre-fetched)

- §Build and test: integration test against a local ocserv (Docker) for connect / reconnect /
  cookie reuse.
- ADR 0003: `make it` runs the ocserv integration test separately; `make check` stays host-only
  with fakes; tasks touching Tunnel, IPC or the Reconnect policy list `make it` as a human or CI
  step.
- tech §8: testing strategy (host gate plus the separate integration target).
