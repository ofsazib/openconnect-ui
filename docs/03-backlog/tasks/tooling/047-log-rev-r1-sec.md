verdict: FAIL
mode: security
pass_sha: 0982c632c736d08881507310d7a9d63aa04bd398

# 047 — review round 1, security pass

Scope: the security surface only (`.claude/reviewer-rare.md` → _Security pass_): steps 1–2, 4b probes, checks h, i, k on
the outbound path (check.yml `coverage` → Codecov), the guards (G1 workflow-lint, coverage-merge-check, the
library-validation probe gate, `flags_of`), AC 7 content, and the lock bumps. 4.0–4.2 and checks a–g are the normal
review's. Full gate not run, by policy (run: quick; no test-related, no baseline).

4.0: skipped in security mode (no 4.1/4.2 run here).

## Findings

### F1 — check.yml now runs third-party code fetched at run time in main's cache scope, which the release build restores from; the "no other job can write a release cache" claim no longer holds

- Where: `.github/workflows/check.yml:11-14` (push to `main` turned on, R1) + `:32-50` (job `coverage`);
  claims at `scripts/release/workflow-lint.mjs:53` ("so no workflow but release.yml's `build` job can write a cache
  the release build restores (task 034.04)") and the plan's G1 threat line ("Protects against: … a cache it could poison
  for the release build"). `release.yml:3-4` says main's push run "fills main's keg and Rust caches, which the tag run reads";
  `Swatinem/rust-cache` (release.yml:98) also restores by key prefix.
- What: on every push to `main` the `coverage` job runs in `refs/heads/main` cache scope with cache write access, and its
  pinned codecov action downloads and runs `https://cli.codecov.io/latest/macos/codecov` (action input `version` default
  `latest`, `dist/codecov.sh:41,109-113`), checked only against a GPG key that is itself fetched at run time from
  keybase.io (`codecov.sh:128-131`, logged as `[unknown]` trust). G1 pins the action commit, not this binary; Known limit 1
  covers only "the code of codecov/codecov-action at the pinned commit". The same class applies to `make host-tools`
  (`brew install gitleaks osv-scanner` unpinned, `pipx install semgrep==X` with unpinned transitive deps) in both jobs,
  newly run on every main push by R1 (before: hand-started only).
- Reproduced (read and run evidence, no cache write attempted): F1 run 47901890407 coverage log: `Cache mode: write`,
  `Downloading https://cli.codecov.io/latest/macos/codecov`, `gpg: Good signature … [unknown]`; action.yml/codecov.sh fetched
  at 303a32d7 and read. Fork PRs are fine (PR-ref cache scope, read-only token, no secrets: probes below).
- Fixed looks like (human ruling needed, one of): (a) the upload never runs in main's scope (e.g. `push: branches: [dev]`
  only, main covered by the dev→main PR run; changes AC 5 and the CI badge's `branch=main`); or (b) the release build does
  not restore caches any non-release job in main's scope could write (e.g. release caches only from tag scope / keys salted
  with a value only release.yml knows); or (c) explicit acceptance: a new Known limit naming the run-time CLI download,
  the unpinned host-tools installs and main's shared cache scope, and the workflow-lint.mjs:53 sentence and G1 threat line
  narrowed to what the YAML check proves (it proves no cache step is declared, not that no code in the job can write one).
- Class: release-cache integrity — unpinned run-time code in a job sharing the release build's cache scope.

| shape | result |
| --- | --- |
| coverage job on push to main: codecov CLI `latest` fetched at run time | runs, cache mode write (run log) |
| CLI integrity key fetched at run time (keybase) | yes, `[unknown]` trust (run log) |
| `make host-tools` unpinned brew formulae (gitleaks, osv-scanner) on main push, both jobs | runs (Makefile:123) |
| `pipx install semgrep==X` transitive deps unpinned on main push | runs (Makefile:125) |
| same jobs on a fork `pull_request` | PR-ref scope; release does not read it — not affected |
| release.yml restore by prefix (`Swatinem/rust-cache`) | restores best prefix match from main scope (release.yml:98) |

## Probes (G1 workflow-lint; each a temp workflows dir with release.yml and brew-drift.yml copied, check.yml varied)

| shape | result |
| --- | --- |
| baseline | exit 0, 3 files ok |
| codecov `token: ${{ secrets.CODECOV_TOKEN }}` | refused (expression + COVERAGE) |
| codecov `token: abc` literal | refused |
| job `env: CODECOV_TOKEN` | refused |
| step `env` on codecov step | refused |
| `use_oidc: true` | refused |
| job `id-token: write` | refused (permission + COVERAGE) |
| `skip_validation: true` | refused |
| codecov pinned by tag `@v7` | refused |
| job `if: always()` | refused |
| job `continue-on-error: true` | refused |
| job `container:` | refused |
| `runs-on: self-hosted` | refused |
| `actions/cache/save` step inserted in coverage | refused |
| `pull_request_target` trigger | refused |
| `workflow_run` trigger | refused |
| top-level `env` / `defaults` | refused (unknown top-level key) |
| top-level `permissions: write-all` | refused |
| extra job `Coverage` (case) with codecov | refused (OTHER_ACTIONS) |
| `check.yaml` sibling file with codecov job | refused (OTHER_ACTIONS) |
| coverage job removed | refused (missing) |
| `${{ secrets.X }}` in a coverage run step | refused |
| YAML alias in check.yml | refused (does not parse) |
| `disable_search: "true"` (string) | refused |
| key order shuffled in `with` | passes (same object; benign) |
| inline merge key `<<: {runs-on: …}` | passes (Psych merges to the same object; GitHub sees the same or rejects) |
| duplicate `uses:` in codecov step (evil first) | passes lint (Psych last-wins); GitHub reports duplicate keys as errors, so the workflow is invalid — note N2 |
| `app` job `needs: coverage` | passes lint — note N4 |
| codecov SHA 303a32d7 = `v7.1.1^{}`; checkout 11d5960a = `v4.4.0` | confirmed by `git ls-remote` |
| codecov action.yml at the pin: no `actions/cache`; github-script pinned; `skip_validation` default false | confirmed (read) |

Other probes:

| probe | result |
| --- | --- |
| coverage-merge-check: 1 exact partial / 2 partial / reason+suffix | ok / refused / refused |
| coverage-merge-check: CRLF warning, ANSI-coloured warning, `.profdata` warning, `error:` line | all ignored → ok (N1) |
| coverage-merge-check: lcov empty / SF without end_of_record | refused |
| library-validation probe replicated on host (cc + ad-hoc dylib) | control exit 0; runtime-signed exit 134, dyld "different Team IDs" → enforced, refusal half runs locally |
| `flags_of`: one CD line / two (first wins) / none / CD without flags then with / uppercase hex / flags on non-CD line / `xflags=` | 0x10002 / 0x2 / exit 1 / 0x10000 / 0xABCD / exit 1 / exit 1 (same first-match semantics as before) |
| `flags_of` slow writer (20 000 lines after CD) under pipefail | exit 0, PIPESTATUS 0 0 |
| `flags_of` on real `codesign -d` of Calculator.app | 0x0, exit 0 |
| lock bumps: serde_json 1.0.157, pin-project-lite 0.2.19 checksums vs crates.io sparse index | match, not yanked (both locks) |
| crates/it/Cargo.lock diff | only agent, ocui-core 0.1.3→0.1.4, serde_json, pin-project-lite |
| new Cargo.lock packages (eframe, gpu-allocator, pollster, …) in the shipped Agent graph | `cargo tree -e normal -p agent --target aarch64-apple-darwin -i gpu-allocator` / `-i eframe`: nothing (dev-only) |
| AC 7 grep of added/modified files (emails, IPs, hosts) | email: only `x@host.tld` test fixture; IPs: 10.0.0.7 (demo), 127.0.0.1 (tests); hosts: crate/tool repos, apple.com, infradead.org, conventionalcommits.org, `group.com.apple.controlcenter` / `com.apple/250.dev…` (identifiers) |
| 4 PNGs: chunks | IHDR/IDAT/IEND only, no text metadata; viewed: Example VPN / vpn.example.com / demo / 10.0.0.7 |
| README Security model "checked against a hash manifest before each run" | holds (`crates/helper/src/platform/copy_check.rs` header, used by openconnect.rs) |
| `make security` | exit 0 |

## Notes (non-blocking)

- N1 accept/defer (convention guard): `scripts/coverage-merge-check.mjs:17-27` ignores every stderr line that is not exactly
  `warning: <…>.profraw: <reason>` (fail-open default for CRLF, ANSI colour, non-.profraw or `error:` lines). Not produced
  by llvm-profdata writing to a file today; fixed would be: any `warning:`/`error:` line (ANSI stripped) that does not parse → refuse.
- N2 accept: workflow-lint parses with Psych (duplicate keys last-wins); GitHub rejects duplicate keys, so no runnable bypass. Not verified on GitHub.
- N3 defer to the normal review: THIRD_PARTY_NOTICES.md lists `gpu-allocator` 0.28.0 although it is not in the Agent's
  normal graph (cargo metadata unifies the dev-only `egui_kittest/wgpu` features); over-listing, not a security issue.
- N4 accept: the lint does not refuse `jobs.app.needs: coverage`; the real-file test in release-workflow.test.mjs covers AC 5.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin && git pull` | 0 |
| `git diff origin/dev...HEAD` (stat, security files, lockfiles, helper test) | 0 |
| `git ls-remote` codecov-action, checkout | 0 |
| `curl` action.yml and dist/codecov.sh at 303a32d7 | 0 |
| `node /tmp/rev047-probe/lint-probe.mjs <repo>` (29 shapes) | 0 |
| `node /tmp/rev047-probe/cov-probe.mjs <check script>` (11 shapes) | 0 |
| library-validation replica (cc, codesign, run) | 0 |
| `flags_of` probe under `set -o pipefail` | 0 |
| `make security` | 0 |
| AC 7 greps (bash), PNG chunk listing, image view | 0 |
| `curl` crates.io sparse index (serde_json, pin-project-lite) | 0 |
| `cargo tree --locked --offline -p agent -e normal --target aarch64-apple-darwin -i gpu-allocator` / `-i eframe` | 0 |
| `gh run view 47901890407 --log` (grep) | 0 |
| `gh repo view` (default branch main, public) | 0 |
