---
task: "049"
title: "[Desktop] Faster CI checks and release pipeline"
type: Task
priority: P1
status: Merged to dev
epic: "none — CI and release tooling"
parent: ""
depends_on: []
spec_refs:
  [§Non-functional (Packaging), app.md _Packaging and release_, docs/release.md]
adr_refs: [ADR 0013, ADR 0019]
fr_refs: [NFR-PKG-001]
security_sensitive: true # changes release.yml (the job chain that holds TAP_TOKEN) and adds third-party actions to CI
data_loss: false
estimate: 5
risk: high # security_sensitive; CI supply chain and the release workflow
created: 2026-12-08
---

# 049 — [Desktop] Faster CI checks and release pipeline

## 1. Objective

The `check` workflow's `app` job no longer fits its 45-minute limit (keel seed default,
59190dcb): with no cache, `make host-tools` compiles five cargo tools from source (12–15 min)
and `make check` compiles the whole workspace from scratch (~30 min). It is cancelled on every
PR, which blocks release PR #102 (v0.1.5). The release run's Intel build also took 1 h 50 min,
1 h 36 min of it Homebrew building openconnect from source because the keg cache was gone. Make
PR checks finish well inside their limit and a release take about 30–40 minutes of CI.

## 2. Scope

1. **Prebuilt host tools in CI.** `check.yml` (both jobs) installs cargo-nextest, cargo-llvm-cov,
   cargo-audit, cargo-deny (and bacon only where a job uses it) at the exact versions `tools.versions`
   pins (included by the Makefile), as prebuilt binaries — `taiki-e/install-action` pinned to a full commit SHA, or a
   `~/.cargo/bin` cache keyed by the pinned versions (implementer's choice). `make host-tools` stays
   as the local path; the versions have one source (`tools.versions`, which the Makefile includes), checked by a test.
2. **Rust build cache in `check.yml`.** `Swatinem/rust-cache` (the same pinned SHA `release.yml`
   uses) in `app` and `coverage`, keyed so the two jobs don't evict each other. PR runs restore
   from `dev`'s scope; `dev` pushes save.
3. **Timeouts.** `app` and `coverage` get a limit with headroom over a cold-cache run measured in
   this task (target 60 min); the measured warm and cold times go in the PR.
4. **Node 24 actions.** Every action in `.github/workflows/*.yml` that runs on Node 20
   (`actions/checkout@11d5960…` v4.4.0 and any other) moves to its Node 24 release, pinned by full
   SHA; `scripts/release/workflow-lint.mjs` pins move with them. No "Node.js 20 is deprecated"
   annotation in a check or release dry run.
5. **Intel keg cache kept warm.** The Homebrew keg cache (and Rust cache) in `main`'s scope must
   survive between releases (GitHub evicts after 7 days unused): a scheduled run (at least weekly; task 049: Monday and Thursday, so no cache goes 7 days unused) that
   restores them in `main`'s scope without publishing anything (e.g. a schedule on the release
   dry run, or a dedicated read-only job). It never reaches `cask`, `publish`, `install-test` or
   `tap`. workflow-lint is extended for it.
6. **Release procedure.** `docs/release.md`: drop step 2 (dry run on `dev`) when the `dev` → `main`
   PR already runs the same `verify`/`build`/`scan` path, or keep it optional; whichever is
   chosen, the release path still builds and install-tests both architectures before a tag
   publishes. Update the doc's step list and times. Also fix `scripts/bump-version.sh` to update
   the workspace members' entries in `crates/it/Cargo.lock` too (missed in 0.1.5, PR #102).

## 3. Out of Scope

- Splitting the test suite across runners / sharding nextest (only if 1–3 still miss the target;
  then a follow-up).
- Cross-compiling x86_64 on arm64 runners (the bundled openconnect needs x86_64 kegs).
- Changing what `make check` runs.

## 4c. Technical Requirements — Desktop

- UI / platform code / stored data: none.
- Processes: GitHub Actions only. Every new or changed `uses:` is pinned to a full commit SHA with
  a version comment; jobs keep `permissions: contents: read` unless they had more; no new secret;
  no job outside `tap` sees `TAP_TOKEN`.
- Caches: a PR never writes a cache `main` or a tag restores (cache scope rules as in check.yml's
  header comment and 034.05).

## 5. Functional Requirements

- NFR-PKG-001 — the release build path (CI part): both architectures built and checked within the
  workflow limits.

## 6. Acceptance Criteria

- (NFR-PKG-001) On a PR with a warm cache, `app` and `coverage` pass; with a cold cache they pass
  inside their limit (times in the PR).
- (NFR-PKG-001) `check.yml` runs no `cargo install`; the tool versions it installs equal the
  `tools.versions` pins (test in `scripts/release/*.test.mjs` or workflow-lint).
- (NFR-PKG-001) No Node 20 deprecation annotation in a check run or a release dry run.
- (NFR-PKG-001) The scheduled keep-warm run restores the keg and Rust caches in `main`'s scope and
  cannot reach `cask`, `publish`, `install-test` or `tap` (workflow-lint refuses it).
- (NFR-PKG-001) `scripts/bump-version.sh X.Y.Z` also updates `crates/it/Cargo.lock`; after it,
  `cargo metadata --locked` succeeds in both workspaces (test).
- `docs/release.md` lists the new steps; every existing workflow-lint / release test passes.

## 8. Edge Cases

- Cache miss (evicted, new lock): jobs still pass inside the limit.
- A third-party installer action unavailable: the job fails loudly (no silent fallback to an
  unpinned version).
- Known limits: GitHub runner speed varies; the limits keep ≥ 30 % headroom over the measured
  cold time.
- Known limit (review r1, concurrency): the scheduled run shares the `release-refs/heads/main`
  concurrency group, so it can replace a pending main push run and with it that commit's pre-tag
  `dry-install-test`; docs/release.md step 4 then dispatches the dry run on `main` before tagging.
- Known limit (plan KL 11, secret): the `tap` job's `TAP_TOKEN` checkout on actions/checkout
  v7.0.1 and its `git push` are first exercised on the next `v*` tag; no dry, main or scheduled
  run reaches `tap`.

## 8b. Hostile shapes

- Threat model: CI must not run an unpinned or mutable third-party action, widen a job's token
  permissions, let a PR poison a cache that a release restores, or let the keep-warm schedule
  publish. Not covered: a compromised pinned commit upstream.
- Refused (workflow-lint, each a test): a `uses:` without a 40-hex SHA; a new action not on the
  lint's allow-list; `permissions` wider than before on any job; a scheduled run whose job graph
  reaches `cask`/`publish`/`install-test`/`tap`; a cache save step reachable from
  `pull_request`; `TAP_TOKEN` referenced outside `tap`.
- Allow-list: the lint's closed list of actions and SHAs; anything else refused.

## 9. Dependencies

- None. Release PR #102 (v0.1.5) waits for this task.

## 9b. Interactions with merged work

- `scripts/release/workflow-lint.mjs` (CHECK_ON, CHECK_IF, COVERAGE, DRIFT, release job rules) and
  its tests — extend.
- `release.yml` caches from 034.05 (keg cache keyed by brew-lock sha256).
- `scripts/bump-version.sh` and its tests (task 034).

## 11. QA Notes

- Open a PR: both checks green; read their times. Re-run with caches deleted: still green.
- Dispatch the release dry run on `dev`: no Node 20 annotation; Intel build uses the keg cache.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Negative and concurrency

- [ ] Refusals: each 8b shape → workflow-lint exits non-zero with a message naming it.
- [ ] State transitions: cache cold → run saves (dev push) → next PR run restores; scheduled run →
      no publish job runs.
- [ ] Races: N/A — `concurrency` groups unchanged; caches are keyed, not shared-written by PRs.
- [ ] Secrets: `TAP_TOKEN` only in `tap` (lint test); no new secret.
- [ ] Error paths: tool install fails → job fails (no fallback); bump-version on a stale
      `crates/it` lock → updated, `--locked` metadata succeeds.

### Desktop

- [ ] workflow-lint tests for pins, allow-list, permissions, schedule reach, cache scope.
- [ ] Test: check.yml tool versions == `tools.versions` pins.
- [ ] bump-version test covers `crates/it/Cargo.lock`.
- [ ] CI evidence in the PR: warm and cold `app`/`coverage` times; a dry-run link without Node 20
      annotations.

## 14. Spec Reference Summaries (Pre-fetched)

- ADR 0013: ad-hoc signed releases via GitHub release + Homebrew tap. ADR 0019: Homebrew formula
  version lock, keg cache keyed by the lock.
- docs/release.md: bump → dry run → release PR → main cache run → tag → workflow.
