---
task: "047"
title: "[Desktop] Open-source readiness: README, badges, license and community files"
type: Task
priority: P2
status: Merged to dev
epic: "none — open-source project hygiene"
parent: ""
depends_on: []
spec_refs: [§Non-functional (packaging), tech §Build and test]
adr_refs: [ADR 0013]
fr_refs: [] # docs, repo metadata and one CI coverage job; no product requirement row
security_sensitive: false # no guard/secret in app code; CI uploads coverage tokenless (public repo) — see 8
data_loss: false
estimate: 5
risk: normal # adds a CI workflow job; no high trigger
created: 2026-12-07
---

# 047 — [Desktop] Open-source readiness: README, badges, license and community files

## 1. Objective

The repo has no LICENSE, no community files and a README that still describes the walking
skeleton. Make it a standard open-source project: a clear README with status badges, an MIT
license, contribution and conduct rules, a security policy, and issue/PR templates.

## 2. Scope

- `LICENSE` — MIT, `Copyright (c) 2026 Omar Faruk Sazib`; `license = "MIT"` in every crate's
  `Cargo.toml` (workspace `package.license`).
- `THIRD_PARTY_NOTICES.md` — openconnect (LGPL-2.1) and its bundled libraries (GnuTLS, etc.) as
  shipped in the .app, with source links; Rust dependency licences rendered by
  scripts/third-party-notices.mjs from cargo metadata (--check fails when stale), checked by `cargo deny check licenses` already in
  `make security` if present.
- `README.md` rewrite, sections in order: title + one-line pitch; badges; screenshots of the
  popover and Settings (dark/light) under `docs/assets/`, rendered from the real view code by the
  ignored test crates/agent/src/ui/screenshots.rs (egui_kittest wgpu, dev-dependency only; R2); Features; Install (Homebrew, first
  launch, Gatekeeper note per ADR 0013); Usage (menu bar, Profiles, `ocui` CLI); Uninstall;
  Build from source (host tools, `make check`, `make bundle`); Architecture (short, link to
  `docs/01-technical-specs/`); Security model (Helper, Keychain, stdin-only secrets — summary of
  AGENTS invariants); Contributing; License. Existing operational detail (Open at login, Helper
  install, troubleshooting) moved to `docs/user-guide.md` and linked, not lost.
- Badges (shields.io, top of README): CI (`check.yml` status), latest release version, total
  downloads (GitHub release assets), Homebrew (tap): the latest GitHub release version, labelled "homebrew tap", linking to
  ofsazib/homebrew-tap (shields.io has no third-party-tap cask badge; R4), license MIT, platform
  `macOS 13+`, Rust MSRV from `rust-toolchain.toml`/`rust-version`, coverage (Codecov), and
  "PRs welcome".
- Coverage: a `coverage` job in `.github/workflows/check.yml` (macOS runner) running
  `cargo llvm-cov --workspace --lcov` on the unit tests (no Helper/root e2e) and uploading with
  `codecov/codecov-action` pinned by commit SHA; `codecov.yml` with `informational: true` (never
  fails the build).
  The job sits in check.yml, whose triggers this task turns on (pull_request, push to dev; never main;
  workflow_dispatch kept; R1). scripts/release/workflow-lint.mjs allows exactly this job (guard G1,
  R5); scripts/app-test.sh gains --lcov <path>; codecov.yml added.
- `CODE_OF_CONDUCT.md` — Contributor Covenant 2.1, contact = a project email/GitHub private
  reporting (no personal email in the file unless the owner supplies one on acceptance).
- `CONTRIBUTING.md` — dev setup, branch flow (`task/*` → `dev` → `main`), Conventional Commits,
  `make check` gate, task docs under `docs/03-backlog/tasks/`, how to file a bug, the
  non-negotiable invariants (link `AGENTS.md`), coding standards links.
- `SECURITY.md` — supported versions (latest release), report via GitHub private vulnerability
  reporting, response timeline, scope (Helper, Keychain, IPC).
- `.github/ISSUE_TEMPLATE/bug_report.yml`, `feature_request.yml`, `config.yml` (security link);
  `.github/pull_request_template.md` (task id, test checklist, `make check` passed).
- `CHANGELOG.md` kept; README links it.
- **Scope change (2026-12-07 15:46, human decision "Fix inside 047"):** two pre-existing `dev` failures that
  keep the CI run (R1/F1) red are fixed in this task:
  - KF-018 — regenerate `crates/it/Cargo.lock` so it matches the 0.1.4 workspace (`agent`,
    `ocui-core` 0.1.3 → 0.1.4); no other version in that lock changes.
  - KF-017 — bump `serde_json` to a version that clears RUSTSEC-2026-0649, in every lock file that
    has it; `make security` exits 0.
  - KF-019 (added 2026-12-07 17:57, human decision "Fix inside 047") — bump the yanked `pin-project-lite`
    0.2.18 to 0.2.19 in `Cargo.lock` and `crates/it/Cargo.lock`; no other lock line changes.
  - KF-020 (added 2026-12-07 23:15, human decision "Fix both inside 047") — the Helper tests
    `round_trip client_session_gets_pong_with_helper_version` and
    `agent_e2e agent_ping_helper_over_xpc_prints_version` compare against the crate's own version
    (`env!("CARGO_PKG_VERSION")`), not the literal `0.1.0`.
  - KF-021 (added 2026-12-07 23:15, same decision) — investigate and fix each GitHub macOS-runner failure of
    `check.yml`: `build_config perf_selftest_is_off_in_the_product` (`make -n bundle`),
    `perf_check perf_idle_debug_agent_cpu_within_budget`,
    `openconnect_bundle runtime_signed_copy_needs_library_validation_off`, and
    `release_check check_release_fails_on_each_planted_adhoc_defect` (dmg.sh). No test is weakened
    to pass; a real runner limitation is gated with a documented reason (Known limits).
  - `helper::xpc_e2e commands_over_xpc` race (added 2026-12-08 01:37, human decision "Fix inside 047") — the
    test reads the Helper's stderr before `envelope_refused` is written (`xpc_e2e.rs:482`); it waits
    for the line before asserting (as `common::Helper::stderr_with` does), with the same assertion.
    (ids as `origin/dev` numbers them, filed by 045.01.) Each fixed row is deleted from `known-failures.md` (that file's rule); acceptance: the dispatched
    `check.yml` run on the task branch is green in `app` and `coverage`.

## 3. Out of Scope

- Repo settings (enabling private vulnerability reporting, Codecov signup, branch protection,
  topics, social preview) — human, listed in QA notes.
- Notarization, website, translations.

## 4c. Technical Requirements — Desktop

- Design reference: none (docs).
- UI description: N/A — no window or menu change.
- Platform code / Threads / Processes and IPC / OS states / Accessibility: N/A — docs, CI and a test-only screenshot renderer (#[cfg(test)], R2).
- Stored data: none. Screenshots contain no real server host or username (use a demo Profile
  `Example VPN`, `vpn.example.com`).

## 5. Functional Requirements

- None (no register row); delivers project hygiene only.

## 6. Acceptance Criteria

- `LICENSE` exists with the MIT text; `cargo metadata` shows `license: MIT` for every workspace
  crate.
- README contains every section listed in Scope in that order, every badge listed, and each badge
  URL points to this repo (`ofsazib/openconnect-ui`) or its tap.
- Every README relative link and image path resolves to a file in the repo (checked by
  scripts/tests/readme.test.mjs, plus a one-off lychee --offline run logged in the PR; R3).
- `CODE_OF_CONDUCT.md`, `CONTRIBUTING.md`, `SECURITY.md`, `THIRD_PARTY_NOTICES.md`, issue
  templates and PR template exist; GitHub's Community Standards checklist would be complete once
  repo settings are applied.
- CI: the coverage job runs on PRs and pushes to `dev` (never on a push to `main`, and a
  hand-started run on any ref but `dev` or a `task/` branch skips it, so no check.yml job runs in
  `main`'s or a tag's cache scope; security F1 ruling (a)), uploads lcov, and its failure does not
  fail `make check`.
- No README/doc content removed without a new home (diff check: every removed README section
  appears in `docs/user-guide.md`).
- No secret, personal email or real VPN host in any added file or screenshot.

## 8. Edge Cases

- Fork PRs: Codecov upload without token must not fail the job (`fail_ci_if_error: false`).
- Downloads badge counts only release assets (Homebrew installs fetch them, so counted).
- Known limits: coverage excludes privileged Helper e2e and AppKit paths; badge % is a lower
  bound — say so in CONTRIBUTING.
- Known limits (plan): G1 checks the coverage job's YAML, not the code of codecov/codecov-action
  at the pinned commit; the Homebrew badge equals the tap's cask only when that release's tap job
  succeeded; THIRD_PARTY_NOTICES.md lists bundled components, not per-release versions (those are
  in the app's Contents/Resources/THIRD-PARTY.md); screenshots are rendered, not captured, and go
  stale until rerun by hand; lychee and actionlint run once, not in make check; until private
  vulnerability reporting is on, the advisories link shows GitHub's "not enabled" page; tokenless
  Codecov uploads from dev and same-repo branches need Global Upload Token = Not required.
- Known limits (scope change KF-021): on GitHub's macOS runners dyld does not enforce library
  validation, so `runtime_signed_copy_needs_library_validation_off` checks only the entitled copy
  there; its refusal half runs where a probe (a cc-built program and dylib) shows enforcement, as
  on a Mac with default security settings. The idle-CPU test waits `make perf`'s 30 s settle (about
  40 s per run). `make -n bundle` prints the targets of `RELEASE_ARCH` filtered to `arm64` /
  `x86_64`; any other value prints both triples there, while a real `make bundle` refuses it before
  cargo.
- Known limits (round 2): scripts/release/workflow-lint.mjs parses YAML with Ruby's Psych, which
  keeps the last of duplicate mapping keys, so a workflow file with a duplicate key is checked as
  its last value; GitHub rejects such a file and does not run it (not verified on GitHub). G1's
  trigger and job-if rules (CHECK_ON, CHECK_IF) hold for check.yml only: another workflow file
  outside release.yml may still run on main with actions/checkout and run steps, whose commands are
  not checked. A hand-started check.yml run on a ref other than dev or a task/ branch shows both
  jobs as skipped.

## 8b. Hostile shapes

- N/A — not security_sensitive or data_loss. Third-party action pinned by full commit SHA, with
  `permissions: contents: read`.

## 9. Dependencies

- None.

## 9b. Interactions with merged work

- `.github/workflows/check.yml` and `release.yml` (034.x): add a job and turn on the
  pull_request / push triggers (R1); don't change existing steps; the release dry-run and workflow lint (`actionlint`) must still pass.
- `make security` (cargo-deny/audit) — license policy must allow the deps in use.
- Tests in `crates/agent/tests/release_check.rs` / `build_config.rs` that read README or
  workflow files — run them; update expectations only where the test checks moved text.

## 10. Implementation Notes (optional)

- Non-binding: shields.io endpoints — `github/actions/workflow/status`, `github/v/release`,
  `github/downloads/<owner>/<repo>/total`, `codecov/c/github`, `badge/macOS-13%2B`.

## 11. QA Notes

- View README on GitHub: badges render, images load, links work.
- Human follow-ups: enable private vulnerability reporting; add Codecov app; set repo
  description, topics (`openconnect`, `vpn`, `macos`, `rust`, `menu-bar`), social preview.
- Codecov → Settings → Global Upload Token: set token authentication for public repositories to
  "Not required" (else only fork-PR uploads are accepted and the coverage badge stays unknown).

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Negative and concurrency

- [ ] Refusals: N/A — no guard.
- [ ] State transitions: N/A — no state.
- [ ] Races: N/A — no shared state.
- [ ] Secrets: Given the added files and screenshots, When `make security` secret scan / grep for
      emails and hosts runs, Then none found beyond the copyright name and example.com.
- [ ] Error paths: Given Codecov unreachable, When the coverage job runs, Then it passes with a
      warning and `check` is green.

### Desktop

- [ ] Given the PR, When `lychee --offline README.md CONTRIBUTING.md docs/user-guide.md` runs,
      Then zero broken links.
- [ ] Given `cargo metadata`, Then every workspace package has license MIT.
- [ ] Given a one-off `actionlint` run and `scripts/release/workflow-lint.mjs`, Then the workflows pass (R3).
- [ ] `make check` green; existing README-reading tests pass.

## 14. Spec Reference Summaries (Pre-fetched)

- ADR 0013: releases are ad-hoc signed, not notarized; the cask removes quarantine.
- §Non-functional (packaging): Homebrew cask per architecture from a version tag.
- AGENTS.md invariants: Helper fixed command set, Keychain-only secrets, stdin-only to openconnect.
