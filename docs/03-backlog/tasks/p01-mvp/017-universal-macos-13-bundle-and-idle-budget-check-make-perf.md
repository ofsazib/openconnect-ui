---
task: 017
title: [Desktop] Universal macOS 13+ bundle and idle budget check (make perf)
type: Task
priority: P1
status: Changes Requested
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [011, 015]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Users and scope (macOS 13+, Apple Silicon and Intel), §Non-functional (Performance, Packaging); tech §7; app.md _Packaging and release_
adr_refs: []
fr_refs: [NFR-PLAT-001, NFR-PERF-001]
security_sensitive: false # build settings and a measurement target; no guard, secret or outbound call
data_loss: false
estimate: 3
created: 2026-11-25
---

# 017 — [Desktop] Universal macOS 13+ bundle and idle budget check (make perf)

## 1. Objective

Make the app run on every Mac the spec promises — macOS 13 or later, Apple Silicon and Intel —
from one bundle, and give the team a repeatable way to prove the idle Agent stays under 30 MB and
near 0 % CPU.

## 2. Scope

- Deployment target macOS 13.0: `MACOSX_DEPLOYMENT_TARGET=13.0` in `.cargo/config.toml` (both
  macOS targets) and `LSMinimumSystemVersion = 13.0` in the bundle's Info.plist (`bundle.sh`).
- `rust-toolchain.toml` adds the `x86_64-apple-darwin` and `aarch64-apple-darwin` targets.
- `make bundle` builds the Agent and the Helper for both targets (release) and joins each pair
  with `lipo -create` into universal binaries in the `.app`.
- `packaging/check-bundle.sh` additionally checks, for both binaries: `lipo -archs` lists exactly
  `x86_64 arm64`, and every Mach-O's `LC_BUILD_VERSION` `minos` is 13.0 (`vtool -show-build`);
  Info.plist `LSMinimumSystemVersion` is `13.0`.
- `make check` adds a build-only step for `x86_64-apple-darwin` (`cargo check --target …`), so an
  Intel-only compile error fails the gate; tests still run on the host only.
- `make perf` (human-run, outside `check`): build the bundle, launch the Agent from it (no
  Tunnel, no window), wait 30 s, then sample `ps -o rss=,%cpu=` every second for 60 s; pass if peak
  RSS < 30 MB and mean CPU ≤ 0.5 %; print a report (peak/mean RSS, mean/max CPU); quit the Agent
  through Quit (no Tunnel → immediate). `scripts/app-perf.sh` exits 1 on a budget miss and 2 on a setup error; `make perf` exits 2 on either (make's rule: `Error 1` / `Error 2`).
- README: supported Macs, `make perf`.

## 3. Out of Scope

- Signing/notarizing the universal bundle (P3).
- A universal openconnect (the pinned copy is the host's Homebrew build, 005).
- CPU/RSS while connected or with the Settings window open (not in the spec's budget).
- Running `make perf` in CI.

## 4c. Technical Requirements — Desktop

- Design reference: none.
- Menus / windows: [N/A]
- Platform code: none in `platform/`; the Agent gains the hidden `--perf-quit-after-secs` flag (the Quit path) and the `perf-selftest` feature (off in the product).
- Threads: [N/A]
- Stored data: none.
- Processes and IPC: `make perf` launches the bundled Agent and reads its stats with `ps`; it
  doesn't need the Helper (the menu shows `Helper not running` if it's absent, which is part of
  idle).
- OS states: measured in a logged-in GUI session; over SSH `make perf` exits 2 with a message.
- Accessibility: [N/A]

## 5. Functional Requirements

- NFR-PLAT-001 — full: runs on macOS 13+, Apple Silicon and Intel (one universal bundle).
- NFR-PERF-001 — check part: a repeatable measurement that the idle Agent stays under 30 MB RSS
  and ~0 % CPU (≤ 0.5 % mean over 60 s); fixing any miss it finds is a separate Bug task.

## 6. Acceptance Criteria

- The bundle's Agent and Helper are universal (`x86_64 arm64`) and every Mach-O in the bundle has
  `minos 13.0`; `check-bundle.sh` fails on a single-arch binary or a higher `minos` (planted in a
  test) (NFR-PLAT-001).
- Info.plist has `LSMinimumSystemVersion` `13.0` (NFR-PLAT-001).
- `make check` fails on code that compiles on arm64 but not on x86_64 (planted `#[cfg(target_arch
= "aarch64")]`-only item used unconditionally) (NFR-PLAT-001).
- `scripts/app-perf.sh` prints the report and exits 0 when the budget holds (stub `ps` in `make test`;
  the release bundle's real numbers come from a human-run `make perf`, §3); on an Agent built with
  the test-only `perf-selftest` feature and `OCUI_PERF_SELFTEST_BUSY=1` it exits 1 with CPU over
  budget (NFR-PERF-001).
- `make perf` over SSH (no GUI session) exits 2 with `needs a logged-in GUI session`
  (NFR-PERF-001).
- `make help` lists `perf`; `check` doesn't run it (NFR-PERF-001).

## 8. Edge Cases

- The x86_64 target not installed → `scripts/check-x86.sh` exits 2 naming `make host-tools` (which
  installs both targets listed in `rust-toolchain.toml`).
- A crate with a build script that fails cross-compiling to x86_64 → fails the new check step
  (that's the point).
- RSS spikes during the 30 s settle → ignored; only the 60 s window counts.
- Known limits:
  1. Intel is only compiled, not tested, on this Apple Silicon setup; Intel behaviour is a QA
     step on an Intel Mac (or under Rosetta: `arch -x86_64`).
  2. `make perf` measures one idle scenario (no Tunnel, no window).
  3. The budget numbers come from the spec; `make perf` reports them, and a miss becomes a Bug.
  4. `make perf` with a Tunnel already up through the installed Helper ends with `the agent did
not quit through Quit` (Quit asks about the Tunnel); measure with no Tunnel up. A second
     Agent already running shows a second menu-bar item during the run.
  5. `make perf` exits 2 on any failure (make's rule); the script's own 1 / 2 show as `Error 1` /
     `Error 2`.
  6. `check-bundle.sh` checks regular files only: a symlinked Mach-O is not followed, and a file
     `lipo` can't read is treated as not Mach-O (`Contents/MacOS/agent` and `helper` are always
     checked).
  7. `make test` checks the script's budget arithmetic and report against a stub `ps`; the release
     Agent's real numbers come from a human-run `make perf`, not from `make test`.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]

## 9. Dependencies

- 011 (the egui window code is in the binary, so idle RSS is measured with it linked), 015
  (notifications linked); through them every Agent task.

## 9b. Interactions with merged work

- 000.01's `bundle.sh` and `check-bundle.sh`: extended with `lipo` and the architecture/`minos`
  checks; their existing checks (bundle id, version, embedded Helper) still pass.
- 000.01's Makefile: `perf` added (target count +1), `check` gains the x86_64 build step; the
  heavy-run lock and the `make help` test update.
- 002's `helper-install` copies the Helper from the release build: it now picks the host slice
  (or the universal binary — both run).
- 005's pinned openconnect stays host-arch (Known limit 1 of this task, out of scope 2).

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `vtool -show-build <binary>` (Xcode CLT) prints `minos`; `lipo -archs` prints the slices.

## 11. QA Notes

- On an Intel Mac (or `arch -x86_64 open …/OpenConnect UI.app` under Rosetta): the app launches,
  the menu works, connect works with the Helper installed.
- On macOS 13: the app launches (if a macOS 13 machine is available).
- `make perf` on a dev Mac: report shows RSS < 30 MB and CPU ~0 %.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] Given the bundle, then `check-bundle.sh` reports both archs and `minos 13.0` for each
      binary; given a planted single-arch binary or `minos 14.0`, then it fails.
- [ ] Given the planted arm64-only code, then `make check`'s x86_64 step fails.
- [ ] Given `scripts/app-perf.sh` on the `perf-selftest` Agent with `OCUI_PERF_SELFTEST_BUSY=1`, then
      exit 1 (CPU over budget); given samples within the budget (stub `ps`), exit 0 and the report.
- [ ] Given no GUI session (faked `launchctl managername` ≠ Aqua), then exit 2 with the message.
- [ ] `make help` lists `perf`; `check`'s target list doesn't include it.
- [ ] Core / UI thread / OS states / IPC: N/A — build and measurement only.

## 14. Spec Reference Summaries (Pre-fetched)

- §Users and scope: macOS 13+, Apple Silicon and Intel; single user on their own Mac.
- §Non-functional: idle Agent < 30 MB RSS, ~0 % CPU; `.app` bundle with embedded Helper;
  Developer ID signing + notarization for release builds (P3).
- app.md _Packaging and release_: `make bundle` builds the `.app`; signing and notarizing are
  human-only.
