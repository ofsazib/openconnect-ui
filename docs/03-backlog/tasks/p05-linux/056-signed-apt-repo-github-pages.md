---
task: 056
title: "[Desktop] Signed apt repository on GitHub Pages"
type: Task
priority: P3
status: Ready
epic: Linux support
parent:
depends_on: [055]
spec_refs: [A8, §Non-functional (Packaging)]
adr_refs: [ADR from task 050]
fr_refs: [NFR-PKG-003, NFR-PLAT-004]
security_sensitive: true # signing key management
data_loss: false
estimate: 3
risk: high # secret (GPG signing key)
created: 2026-12-10
---

# 056 — [Desktop] Signed apt repository on GitHub Pages

## 1. Objective

Publish each release's `.deb` into a signed apt repository on GitHub Pages so Ubuntu users get
updates through `apt upgrade`.

## 2. Scope

- A `apt-repo` job after `linux-deb` in `release.yml` that uses `reprepro` (or `aptly`) to add the
  `.deb` to suite `stable`, component `main`, arch `amd64`, signs `InRelease`/`Release.gpg`, and
  pushes to the `gh-pages` branch (only `gh-pages`; task-branch push rule unaffected as CI pushes it).
- Public key published at `<pages>/openconnect-ui.gpg` (binary keyring).
- GPG private key and passphrase only in GitHub Secrets (`APT_SIGNING_KEY`, `APT_SIGNING_PASSPHRASE`),
  imported into a temp `GNUPGHOME` that is deleted at job end; never echoed, never in artifacts.
- README install steps using `signed-by=/usr/share/keyrings/openconnect-ui.gpg` (no `apt-key`).
- Key creation and rotation documented for the human (key generation is human-only).

## 3. Out of Scope

- Launchpad PPA, Debian archive, arm64, other suites. The `.deb` build itself (055).

## 4c. Technical Requirements — Desktop

- Design reference: none (no UI).
- Stored data: repo metadata on `gh-pages`; no secret.
- Processes and IPC: CI only.
- OS states: N/A.
- Accessibility: N/A.

## 5. Functional Requirements

- NFR-PKG-003 — full.
- NFR-PLAT-004 — no-regression part.

## 6. Acceptance Criteria

- After a release, on a clean Ubuntu 24.04, the README steps add the repo and `sudo apt install openconnect-ui` installs that version; a newer release is picked up by `apt upgrade` (NFR-PKG-003).
- `apt update` verifies the signature; a tampered `Release` file makes `apt update` fail (NFR-PKG-003).
- The private key never appears in logs, artifacts or the repo: job uses masked secrets, `set +x` around import, and `GNUPGHOME` removed in an `always()` step (NFR-PKG-003).
- An `apt-repo` failure does not block the macOS publish or the `.deb` upload (NFR-PKG-003, NFR-PLAT-004).
- macOS no-regression: macOS jobs, `packaging/*.sh`, brew-lock, cask unchanged; macOS `make check` green (NFR-PLAT-004).

## 8. Edge Cases

- Re-running the job for the same version: idempotent (reprepro refuses duplicates; job treats "already included, same checksum" as success).
- Pages branch history grows: keep only the last N versions in the pool (N = 5) per plan.
- Known limits: the key holder can sign anything; rotation is manual.

## 8b. Hostile shapes

- Guard: signing step. Threat: key leak via logs/artifacts or a PR workflow. Allow-list: the
  job runs only on `release` events from the default repo (not forks, not `pull_request`).
  Refused: `pull_request` / fork runs (secrets unavailable; job skipped); a run with `ACTIONS_STEP_DEBUG`
  still masks the key; an artifact upload of `GNUPGHOME`. Each maps to a test or workflow-lint check.

## 9. Dependencies

- 055.

## 9b. Interactions with merged work

- 055 `linux-deb` job output; 049 release pipeline; `.claude/hooks/git-guardrails.mjs` (agents never push `gh-pages`; only CI does).

## 10. Implementation Notes (optional)

- `reprepro -b repo includedeb stable openconnect-ui_*.deb`. Non-binding.

## 11. QA Notes

- Clean VM: follow README, install, release a patch version, `apt upgrade` picks it up; tamper test.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Negative and concurrency

- [ ] Refusals: workflow on `pull_request` / fork → `apt-repo` job skipped (workflow condition test / actionlint check).
- [ ] State transitions: first release (empty repo) → second release (upgrade); rerun same version → success, no change.
- [ ] Races: two releases close together → `concurrency:` group serialises pushes to `gh-pages`.
- [ ] Secrets: job log contains no key material (grep the log for the key fingerprint's private parts / `BEGIN PGP PRIVATE`); no artifact contains `GNUPGHOME`.
- [ ] Error paths: bad passphrase → job fails, macOS publish and `.deb` upload unaffected; tampered Release → `apt update` fails.

### Desktop

- [ ] Given a test key in a scratch repo, Then install + upgrade via apt succeed in CI.
- [ ] Given `git diff origin/dev`, Then no macOS release file changed; macOS `make check` green.

## 14. Spec Reference Summaries (Pre-fetched)

- A8 / NFR-PKG-003: signed apt repository on GitHub Pages, signing key only in GitHub Secrets.
- Invariant: no secrets in code, logs, artifacts or job arguments.
