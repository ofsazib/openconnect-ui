# 047 — review round 1 (plan)

verdict: FAIL
mode: plan
pass_sha: 4b75bb55

Plan review: no code, tests, probes or make targets (run: quick, mode: plan). Full gate not run, by policy.
The facts the plan's rulings depend on were checked with read-only commands: check.yml, workflow-lint.mjs,
app-test.sh, gh run history, and the codecov-action tag.

## Rulings R1–R5

| ruling | judgement |
| --- | --- |
| R1 turn on check.yml triggers | Conditional (F1). This undoes the human commit 1a877aaf "ci: run the check workflow only by hand for now", which the plan doesn't cite. `check` last ran on 2026-11-25 (gh run list), so nothing shows today's `make check` or the new coverage job passing on `macos-latest`. The repo is public (verified), so the minutes are free. |
| R2 rendered screenshots | Accept. `wgpu` 30 / `egui-wgpu` are already workspace deps the Agent draws with (Cargo.toml:32-34, 82), so a dev-only `egui_kittest/wgpu` adds little. Note N2. |
| R3 host-only lychee/actionlint | Accept, with the §6 AC 3 doc fix (F6). |
| R4 Homebrew badge substitute | Accept, with the §2 doc fix (F6). |
| R5 workflow-lint exception | Accept. G1 is a security guard (supply chain, tokens, cache), built by construction: it deep-equals the parsed job, and its refused rows are complete. Workflow-level `env` / `defaults` siblings are already refused by TOP_KEYS (workflow-lint.mjs:66), and secret expressions by line 281. The SHA was verified: the v7.1.1 annotated tag 23209167… points to commit 303a32d7a59b442fa8d48b6a1cc6825c09c847a5, which matches the plan. |

## Checklist

| item | result |
| --- | --- |
| 1 Threat model / refusal shapes | pass: G1 and G2 have an invariant, a threat line, an allow-list, a default refusal and messages |
| 2 Kinds | FAIL: F3 (the link-target kinds) |
| 3 Locks | N/A: no lock |
| 4 AC → test rows | FAIL: F1 (the whole coverage job and AC 5 run only "QA", with no dispatched-run row), F4 (AC 2 section contents) |
| 5 Known limits | FAIL: F5 (the Codecov tokenless setting) |
| 6 Siblings | pass (with note N3) |
| 7 Doc fixes | FAIL: F6 (no task-doc text for R1, R2, R4, R5, AC 3, §8, §11) |
| 8 Outbound / jobs | N/A: no app outbound call; the CI upload is non-fatal |
| 9 Known traps | pass |

Self-review claims that fail: item 4 "pass" (F1, F4), item 5 "pass" (F5), item 7 "pass" (F6).

## Findings (most severe first)

### F1 — R1 turns on CI with no proof that the jobs pass on the runner

- **Where:** plan R1, Test table rows "AC 5 (uploads lcov…)", "§8 fork PRs" and "§13 Error path".
- **What's wrong:** the plan switches `check.yml` on for every PR and push. It defers the first real
  run of both `app` (`make check`) and `coverage` to QA. The last runs were on 2026-11-25, before
  most tasks landed. Turning CI on without a green run risks a red check on every PR, and a red CI
  badge at the top of the new README.
- **Fixed looks like:**
  - Cite 1a877aaf in R1 so the owner can confirm the reversal knowingly.
  - Add a step after the CI push, with a Test-table row:
    `gh workflow run check.yml --ref task/047-open-source-readiness`, then `gh run watch <id>`.
    Both jobs must be green and the upload step must pass, with at most a warning. Log the run id.
  - If `app` is red on the runner for reasons outside this task, stop and ask the orchestrator.
- **Class:** CI enablement without evidence.

| shape | result |
| --- | --- |
| `app` job on PR | no run since 2026-11-25 |
| `app` job on push to dev | no run since 2026-11-25 |
| `coverage` job, whole suite | the plan smokes `ocui-test-support` only; the rest is "QA" |
| tokenless upload, same-repo branch | not tried (see F5) |
| fork PR upload | "QA" |

### F2 — the coverage job skips `make host-tools`, which the suite may need

- **Where:** plan Step 6, the `COVERAGE` YAML.
- **What's wrong:** the job installs only the toolchain, nextest and llvm-cov. The Rust tests spawn
  `make` (5 sites), `node` (2), and `bash` scripts (34). Some of these may call `check-tools.sh` or
  other host tools, which the `app` job only has after `make host-tools`. The plan gives no evidence
  that the whole suite passes without them.
- **Fixed looks like:** either (a) the coverage job's first run step is `make host-tools`, as in
  `app`, with the `COVERAGE` constant and the G1 rows updated to match; or (b) the plan lists every
  tool the suite needs, proven by the F1 dispatched run.
- **Class:** CI job environment parity.

| shape | result |
| --- | --- |
| tests spawning `make` | not covered |
| tests spawning `node` | not covered |
| scripts calling `check-tools.sh` | not covered |
| `/usr/bin/security` keychain tests on the runner | covered by an earlier app-job green run (Nov) |
| doctests | excluded, by design |

### F3 — the link checker's target kinds are not a closed list

- **Where:** Test table row "AC 3, §13 Desktop (links)".
- **What's wrong:** the rule classifies `http(s):`, `mailto:` and `#…`, and treats everything else
  as `](target)` paths. Kinds it never sees are not reported, so the check fails open on them:
  - reference definitions `[x]: docs/missing.md`;
  - inline HTML `<img src="…">` and `<a href="…">`;
  - `](path "title")`, where the title must be stripped;
  - `](<path with space>)`;
  - other schemes (`ftp:`, `//host`).
- **Fixed looks like:** a closed list of kinds, each with its outcome (resolve the path, skip, or
  fail). An unknown scheme or construct fails the test, and each kind has a fixture row.
- **Class:** classification rule with an open default.

| shape | result |
| --- | --- |
| `[x]: docs/missing.md` | not matched |
| `<img src="docs/assets/x.png">` | not matched |
| `](docs/a.md "t")` | the title is not stripped, so a false failure |
| `](<docs/a b.md>)` | unlisted |
| `](ftp://x)` | unlisted |

### F4 — AC 2's per-section contents have no test

- **Where:** Test table rows for AC 2.
- **What's wrong:** the rows check the h2 names and their order, the head and the badges. They don't
  check what §2 lists inside each section:
  - Install: a `brew install` line, first launch, and the Gatekeeper / ADR 0013 note;
  - Usage: `ocui`;
  - Uninstall: `brew uninstall`;
  - Build from source: `make check` and `make bundle`;
  - Architecture: a link to `docs/01-technical-specs/`;
  - Security model: links to `AGENTS.md` and `SECURITY.md`;
  - License: links to `LICENSE` and `THIRD_PARTY_NOTICES.md`;
  - a link to `CHANGELOG.md` (§2).
- **Fixed looks like:** one table-driven `readme.test.mjs` row, mapping each section to the strings
  or links it must contain. Red is today's README, or a fixture missing one item.

| shape | result |
| --- | --- |
| Install without the Gatekeeper note | passes today's planned tests |
| no CHANGELOG link | passes |
| Architecture without a spec link | passes |
| Security model without AGENTS.md | passes |
| License without THIRD_PARTY_NOTICES | passes |

### F5 — [wording] the Codecov tokenless setting is not a known limit

- **Source:** docs.codecov.com/docs/codecov-tokens, fetched through ctx7.
- **What's wrong:** on a public repo, a tokenless upload for a commit on a real branch (`dev`, `main`,
  or a same-repo `task/*` PR) is accepted only when the org's "Global Upload Token" setting is "Not
  required". Otherwise only fork-PR uploads land, and the coverage badge stays "unknown". G1 forbids
  a token, so the design depends on that setting.
- **Fix:** add to plan _Known limits_ as item 8:
  `8. Tokenless uploads from dev, main and same-repo branches are accepted only when the Codecov org setting Global Upload Token is "Not required" (human, §11); otherwise only fork-PR uploads land and the coverage badge shows unknown. G1 keeps the job tokenless on purpose.`
- The task doc §11 change is in F6.

### F6 — [wording] the task-doc Doc-fix rows are missing their text

All edits are in `docs/03-backlog/tasks/tooling/047-open-source-readiness.md`; the orchestrator applies them.

- **§2 Coverage bullet.** Append:
  `The job sits in check.yml, whose triggers this task turns on (pull_request, push to dev/main; workflow_dispatch kept; R1). scripts/release/workflow-lint.mjs allows exactly this job (guard G1, R5); scripts/app-test.sh gains --lcov <path>; codecov.yml added.`
- **§2 Badges.**
  - old: `Homebrew cask version (tap)`
  - new: `Homebrew (tap): the latest GitHub release version, labelled "homebrew tap", linking to ofsazib/homebrew-tap (shields.io has no third-party-tap cask badge; R4)`
- **§2 README screenshots.**
  - old: `screenshot(s) of the popover and Settings (dark/light) under \`docs/assets/\``
  - new: `screenshots of the popover and Settings (dark/light) under \`docs/assets/\`, rendered from the real view code by the ignored test crates/agent/src/ui/screenshots.rs (egui_kittest wgpu, dev-dependency only; R2)`
- **§2 THIRD_PARTY_NOTICES.**
  - old: `generated Rust dependency licenses via \`cargo about\` or a listed manual table (implementer's choice)`
  - new: `Rust dependency licences rendered by scripts/third-party-notices.mjs from cargo metadata (--check fails when stale)`
- **§4c.**
  - old: `N/A — docs and CI only.`
  - new: `N/A — docs, CI and a test-only screenshot renderer (#[cfg(test)], R2).`
- **§6 AC 3.**
  - old: `(checked by a link check run in the PR, e.g. \`lychee --offline\`)`
  - new: `(checked by scripts/tests/readme.test.mjs, plus a one-off lychee --offline run logged in the PR; R3)`
- **§8.** Append:
  `- Known limits (plan): G1 checks the coverage job's YAML, not the code of codecov/codecov-action at the pinned commit; the Homebrew badge equals the tap's cask only when that release's tap job succeeded; THIRD_PARTY_NOTICES.md lists bundled components, not per-release versions (those are in the app's Contents/Resources/THIRD-PARTY.md); screenshots are rendered, not captured, and go stale until rerun by hand; lychee and actionlint run once, not in make check; until private vulnerability reporting is on, the advisories link shows GitHub's "not enabled" page; tokenless Codecov uploads from dev/main and same-repo branches need Global Upload Token = Not required.`
- **§9b first bullet.**
  - old: `add a job, don't change existing steps`
  - new: `add a job and turn on the pull_request / push triggers (R1); don't change existing steps`
- **§11.** Append:
  `- Codecov → Settings → Global Upload Token: set token authentication for public repositories to "Not required" (else only fork-PR uploads are accepted and the coverage badge stays unknown).`

## Notes (non-blocking)

- **N1 (accept, with a suggestion).** `screenshot_data_is_the_demo_profile_only` checks drawn text
  against a list of forbidden strings (`alice`, `Work`, …). A stronger check is positive: assert the
  harness Profile list equals `demo_profiles()`, and that no drawn text contains `/Users/` or the
  current `$USER`.
- **N2 (accept).** Step 7 names only the `egui_kittest` `wgpu` feature. The plan uses a png encoder,
  so the implementer should name the exact `[dev-dependencies]` addition (`png`, or `image` with
  png). `make security` covers its licence.
- **N3 (accept).** Add to the Siblings table a row for workflow-level `env` / `defaults` reaching
  the coverage job. TOP_KEYS (workflow-lint.mjs:66) and the secrets-expression rule (line 281)
  already refuse it.

## Commands run

| command | exit |
| --- | --- |
| git fetch origin | 0 |
| git log --oneline -1 / git status --short | 0 |
| cat .github/workflows/check.yml; grep Cargo.toml; cat rust-toolchain.toml | 0 |
| git log -- .github/workflows/check.yml; git show 1a877aaf --stat | 0 |
| grep / sed scripts/release/workflow-lint.mjs | 0 |
| gh run list --workflow check.yml --limit 10 | 0 |
| gh repo view --json visibility,isPrivate | 0 |
| npx ctx7 library Codecov / docs /websites/codecov (tokenless) | 0 |
| gh api repos/codecov/codecov-action/git/ref/tags/v7.1.1 and git/tags/23209167… | 0 |
| grep Command::new crates; sed scripts/app-test.sh; grep Makefile features | 0 |
