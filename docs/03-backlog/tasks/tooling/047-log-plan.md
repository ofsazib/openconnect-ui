# 047 — development plan

run: quick · risk: normal · round 1 · plan review: yes

## Rulings taken in this plan (orchestrator to confirm at plan review)

| # | Question | Ruling in this plan | Alternative |
| --- | --- | --- | --- |
| R1 | `check.yml` runs only on `workflow_dispatch` ("Disabled for now"), so a coverage job there cannot meet AC 5 (runs on PRs and pushes to `dev`/`main`), and the CI badge would show only hand-started runs. | Turn on the triggers the file's own comment names: `pull_request` and `push: branches [dev, main]` (keep `workflow_dispatch`). This also runs the existing `app` job (`make check`) on every PR and push; its steps are unchanged (§9b). The repo is public, so macOS runner minutes are free. | Put the coverage job in a new `coverage.yml` with those triggers and leave `check.yml` dispatch-only (deviates from §2 "a `coverage` job in check.yml"; the CI badge then reflects hand-started runs only). |
| R2 | §2 needs popover and Settings screenshots (dark/light) under `docs/assets/`; an agent-launched app hides its menu-bar icon (lesson `menubar-launch-attribution`), so `screencapture` of the real app is not reliable from here. | Render them from the real view code: an `#[ignore]`d unit test in the Agent (`ui/screenshots.rs`) draws `popover_view::draw` and `settings_view::draw_window` through `egui_kittest` with its `wgpu` feature (dev-dependency only), at 2× pixels per point, with one demo Profile `Example VPN` / `vpn.example.com` / username `demo`, and writes 4 PNGs. Run once by hand; output committed. | A human captures the 4 PNGs from a Finder-launched app and commits them (README image paths fixed in advance). |
| R3 | `lychee` and `actionlint` (named in §6 / §13) are not pinned host tools. | One-off runs on the host (`brew install lychee actionlint`), logged in _Commands run_; not pinned in `tools.versions`, not added to `make check`. The permanent checks are the node tests below (README relative links, sections, badges) and the project's own `workflow-lint.mjs`. | Pin both in `tools.versions` / `check-tools.sh` and add a `make docs-links` target. |
| R4 | shields.io has no version badge for a cask in a third-party tap. | The "Homebrew" badge shows `github/v/release/ofsazib/openconnect-ui` labelled `homebrew tap` and links to `https://github.com/ofsazib/homebrew-tap`: the release workflow's `tap` job writes the cask from the same tag. Known limit 3. | Drop the badge. |
| R5 | `workflow-lint.mjs` refuses every non-checkout action outside `release.yml` (OTHER_ACTIONS), so `codecov/codecov-action` fails the lint (§9b requires it to pass); the file is outside §2's list. | Change the lint as guard G1 below (one exact job object allowed), plus its tests. Also `scripts/app-test.sh` gains an `--lcov <path>` mode so the CI job and `make test` share one coverage argument list. | — |

## Architecture & Design

No product code changes. Pieces:

| Piece | Where | What |
| --- | --- | --- |
| Licence | `LICENSE` (new) | MIT text, `Copyright (c) 2026 Omar Faruk Sazib`. `Cargo.toml` already has `[workspace.package] license = "MIT"` and every member has `license.workspace = true`; `crates/it` (own workspace) has `license = "MIT"`: no change, only a test. |
| Third-party notices | `THIRD_PARTY_NOTICES.md` (new), `scripts/third-party-notices.mjs` (new) | Hand-written: bundled openconnect section (points to the app's `Contents/Resources/THIRD-PARTY.md`, written by `make bundle-openconnect`, and ADR 0014), fonts section (points to `packaging/third-party-header.md`). Generated between `<!-- rust-crates:start -->` / `<!-- rust-crates:end -->`: (a) the bundled components table rendered from `packaging/bundled-licences.txt` (component, licence, source: the row's URL or `https://formulae.brew.sh/formula/<component>`); (b) the Rust crates table rendered from `cargo metadata --format-version 1 --locked --offline --filter-platform <triple>` for `aarch64-apple-darwin` and `x86_64-apple-darwin`: the closure of normal (`kind: null`) dependency edges from the shipped packages `agent`, `helper`, `cli`, `ocui-core`, minus workspace packages, union of both triples, sorted by name then version; columns crate, version, licence, source (`repository`, else `https://crates.io/crates/<name>`). Licence column, closed list: `license` set → that expression; `license` null and `license_file` set → `see <license_file> in the crate`; both null → exit 1 `third-party-notices: <name> <version>: no licence`. `--check` renders and compares the marked section byte for byte (exit 1 `third-party-notices: THIRD_PARTY_NOTICES.md is stale: run node scripts/third-party-notices.mjs`); no flag rewrites it. Exit 2 usage. Zero dependencies, Node ≥ 20. |
| README | `README.md` (rewrite) | Sections in §2's order; content in _Step 4_. |
| User guide | `docs/user-guide.md` (new) | Every README section removed by the rewrite, verbatim (headings demoted one level under two parts: _Using the app_, _Development and release reference_). |
| Screenshots | `docs/assets/popover-dark.png`, `popover-light.png`, `settings-dark.png`, `settings-light.png`; `crates/agent/src/ui/screenshots.rs` (new, `#[cfg(test)]`) | R2. Reuses `render_tests`' harness builders, generalised to take the Profile list (`settings_harness_of(list, tab, appearance)`, `popover_harness_of(list, appearance)`; the existing builders call them with today's `profiles()`, so the render tests are unchanged). `Harness::render()` (egui_kittest `wgpu`) → RGBA → `png` crate encoder → `docs/assets/<name>.png`. Only when `OCUI_WRITE_SCREENSHOTS=1`; `#[ignore]` so `make test` never runs it. |
| Community files | `CODE_OF_CONDUCT.md`, `CONTRIBUTING.md`, `SECURITY.md`, `.github/ISSUE_TEMPLATE/{bug_report.yml,feature_request.yml,config.yml}`, `.github/pull_request_template.md` (all new) | Contents in _Step 5_. CoC = Contributor Covenant 2.1 text (fetched from contributor-covenant.org at build time), contact = `https://github.com/ofsazib/openconnect-ui/security/advisories/new` (GitHub private reporting); no email. |
| CI coverage | `.github/workflows/check.yml`, `codecov.yml` (new), `scripts/app-test.sh` | New job `coverage` (exact YAML in _Step 6_). `codecov.yml`: `coverage.status.project.default.informational: true`, `coverage.status.patch.default.informational: true`, `comment: false`. `app-test.sh --lcov <path>`: `cargo llvm-cov nextest` with the same `coverage` array minus `--fail-under-lines 80`, plus `--lcov --output-path <path>`; no doctests, no node tests, no evidence report. |
| Workflow lint | `scripts/release/workflow-lint.mjs` | G1. |

Threads / IPC / OS states: N/A — docs, CI and a test-only renderer.

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list | Default branch |
| --- | --- | --- | --- | --- | --- |
| G1 workflow-lint, coverage job | By construction where possible: `check.yml`'s `jobs.coverage` must deep-equal the lint constant `COVERAGE` (the parsed YAML, `isDeepStrictEqual`; `firstDiff` names the first differing path, as `checkDrift` does). Every other step in every non-release file still goes through OTHER_ACTIONS (actions/checkout only). | The only action other than `actions/checkout` outside `release.yml` is `codecov/codecov-action@303a32d7a59b442fa8d48b6a1cc6825c09c847a5` (v7.1.1), in `check.yml` job `coverage`, whose whole job equals `COVERAGE` (`permissions: {contents: read}`, checkout with `persist-credentials: false`, upload `with` exactly `{files: lcov.info, disable_search: true, fail_ci_if_error: false}`, no `token`, no `use_oidc`, no `needs`, no `env`, no `continue-on-error`). `check.yml` must have that job. | Protects against: a third-party action given a token, a write or `id-token` permission, a cache it could poison for the release build, a tag-pinned (movable) ref, or a failing upload turning CI red. Does not cover: what the action's code at that commit does (inspected once: a composite of shell steps and `actions/github-script@ed597411…` pinned by its authors, no `actions/cache`; Known limit 1) or the Codecov service. | Exactly the one `COVERAGE` object at `check.yml` → `jobs.coverage`. | Any difference → `workflow-lint: check.yml: jobs.coverage<path>: the coverage job must equal the lint's COVERAGE (…)`, exit 1; job missing → `check.yml: jobs.coverage: the coverage job is missing`; codecov (or any other action) in any other job or file → the existing `not an allowed action pinned to a commit`. Unknown-construct test: a test-defined action `ocui-test/action@<40 a>` swapped in for codecov inside `coverage`. |
| G2 third-party notices drift | Generated text compared byte for byte (`--check`), source = `cargo metadata` JSON and the TSV `bundled-licences.txt` (parsed by field, comment lines `#` skipped). | The marked section equals the render of the current dependency graph. | Protects against a stale licence list after a dependency change. Not: licences of crates outside the shipped closure (dev/build deps; `cargo deny check licenses` covers the whole graph against `deny.toml`'s allow-list). | Equal bytes. | Any difference, missing or duplicated markers, a package with no licence → exit 1. |

## Test Table

| source | test | red / green assertion | status |
| --- | --- | --- | --- |
| AC 1 (LICENSE) | `scripts/tests/oss-files.test.mjs` › `LICENSE is the MIT licence with the 2026 copyright` | red: file absent. green: line 1 `MIT License`, line 3 `Copyright (c) 2026 Omar Faruk Sazib`, contains the MIT permission sentence `Permission is hereby granted, free of charge, to any person obtaining a copy` and the `THE SOFTWARE IS PROVIDED "AS IS"` paragraph | planned |
| AC 1, §13 Desktop (cargo metadata) | oss-files › `every workspace package is MIT (cargo metadata)` and › `nonMit flags a package that is not MIT` | real repo: `cargo metadata --no-deps --format-version 1 --locked --offline` package names exactly {agent, cli, helper, ocui-core, ocui-test-support}, each `license === 'MIT'`; same for `--manifest-path crates/it/Cargo.toml` → {ocui-it}. Red side: the helper `nonMit(meta)` on a fixture with one `Apache-2.0` and one `null` package returns both names | planned |
| AC 2 (sections, order) | `scripts/tests/readme.test.mjs` › `README h2 sections are exactly §2's list, in order` | the `## ` lines outside fenced code equal `[Features, Install, Usage, Uninstall, Build from source, Architecture, Security model, Contributing, License]`; red: today's README | planned |
| AC 2 (head: title, pitch, badges, screenshots) | readme › `README opens with the title, one pitch line, the badge block, then the screenshots` | line 1 `# OpenConnect UI`; next non-blank block is one paragraph; then the badge block; then a block of `docs/assets/{popover,settings}-{dark,light}.png` images; then `## Features` | planned |
| AC 2, §8 downloads (badges) | readme › `badges are exactly BADGES, in order, each naming this repo or its tap` | the badge lines parse as `[![alt](image)](link)`; the image URLs equal the closed list `BADGES` (CI `github/actions/workflow/status/ofsazib/openconnect-ui/check.yml?branch=main`, release `github/v/release/ofsazib/openconnect-ui`, downloads `github/downloads/ofsazib/openconnect-ui/total`, homebrew R4, licence `badge/license-MIT-blue`, platform `badge/macOS-13%2B-lightgrey`, MSRV `badge/dynamic/toml?url=https://raw.githubusercontent.com/ofsazib/openconnect-ui/main/Cargo.toml&query=$.workspace.package['rust-version']…`, coverage `codecov/c/github/ofsazib/openconnect-ui`, PRs welcome `badge/PRs-welcome-brightgreen`); each image URL or link contains `ofsazib/openconnect-ui` or `ofsazib/homebrew-tap`, or the link is a repo file (`LICENSE`, `CONTRIBUTING.md`); red: an extra badge line / a badge pointing to `other/repo` (fixture strings run through the same parser) | planned |
| AC 3, §13 Desktop (links) | readme › `every relative link and image in README.md, CONTRIBUTING.md, docs/user-guide.md, SECURITY.md, THIRD_PARTY_NOTICES.md resolves to a file` + one-off `lychee --offline --no-progress README.md CONTRIBUTING.md docs/user-guide.md SECURITY.md CODE_OF_CONDUCT.md THIRD_PARTY_NOTICES.md .github/pull_request_template.md` | node: every `](target)` outside fenced code whose target is not `http(s):`, `mailto:` or `#…` resolves (path part, relative to the file) to an existing path; red: fixture text with `](docs/missing.md)` is reported. lychee: exit 0, `0 Errors` | planned |
| AC 4 (files exist; Community Standards) | oss-files › `community files exist` | each of `CODE_OF_CONDUCT.md`, `CONTRIBUTING.md`, `SECURITY.md`, `THIRD_PARTY_NOTICES.md`, `LICENSE`, `.github/pull_request_template.md`, `.github/ISSUE_TEMPLATE/{bug_report,feature_request,config}.yml` is a non-empty regular file; red: before they exist | planned |
| AC 4 (contents) | oss-files › `code of conduct is Contributor Covenant 2.1 with the private-report contact`, › `security policy names private vulnerability reporting, the supported version, timeline and scope`, › `contributing names the flow, commits, gate, task docs, invariants and coverage limits`, › `issue templates parse and config links the security policy`, › `PR template asks for the task id, tests and make check` | CoC contains `Contributor Covenant` + `version 2.1` + the advisories URL, and no `@` followed by a domain; SECURITY contains the advisories URL, `Supported versions`, `latest release`, the timeline days, `Helper`, `Keychain`, `IPC`; CONTRIBUTING contains `task/<id>-<slug>`, `dev`, `main`, `Conventional Commits`, `make check`, `docs/03-backlog/tasks/`, a link to `AGENTS.md`, `general.md`, `app.md`, and `lower bound`; YAML parsed by `/usr/bin/ruby` Psych (as workflow-lint): forms have `name`, `description`, `body` (array); `config.yml` `blank_issues_enabled === false`, `contact_links` has the advisories URL; PR template has `Task:`, `- [ ] make check` | planned |
| AC 5, §8b (coverage job, SHA pin, contents read) | `scripts/tests/release-workflow.test.mjs` › `the real workflows pass` (still `3 files ok`), new block `COVERAGE (G1)`: refused rows `fail_ci_if_error: true`, `token: x` added, `use_oidc: true`, codecov pinned by tag `@v7`, codecov SHA changed, `permissions: contents: write`, `permissions: id-token: write`, `needs: [app]`, `continue-on-error: true`, `persist-credentials` removed, a test-defined `ocui-test/action@<40 a>` in place of codecov, the coverage job removed, codecov step copied into job `app`, codecov in a new `other.yml`; allowed: unchanged copy | each refused row: exit 1 and the stderr names `check.yml: jobs.coverage…` (or `jobs.app.steps[n].uses` / `other.yml: …` / `the coverage job is missing`); red: before the lint change, the real check.yml with the coverage job fails with `not an allowed action pinned to a commit` | planned |
| AC 5 (runs on PRs and pushes) | release-workflow › `check.yml triggers are workflow_dispatch, pull_request and push to dev and main` | parsed `on` deep-equals `{workflow_dispatch: null, pull_request: null, push: {branches: [dev, main]}}`; red: today's dispatch-only file (R1) | planned |
| AC 5 (uploads lcov; failure doesn't fail make check) | G1 deep-equal (`files: lcov.info`, `fail_ci_if_error: false`, no `needs` either way) + release-workflow › `the app job neither needs nor is needed by coverage` | `jobs.app.needs` absent and `COVERAGE` has no `needs`; the coverage run itself: QA (first CI run) | planned |
| AC 5 (lcov mode) | `scripts/tests/app-test.test.mjs` (new) › `--lcov without a path is a usage error`, › `--lcov passes the coverage arguments without the 80 % gate` | usage: exit 2 and the usage line. Arguments: run with `PATH` holding a test-defined fake `cargo` that prints its argv: argv = `llvm-cov nextest --workspace --all-features --locked --ignore-filename-regex (/platform/|/main\.rs$) --lcov --output-path <path>`, no `--fail-under-lines`; red: before the mode exists (exit 2 usage) | planned |
| AC 6 (no content lost) | one-off: `node` inline over `git diff origin/dev -- README.md`: every removed non-blank line appears as a line of `docs/user-guide.md` (after trimming, heading levels `#` stripped), except the closed list E1 (the 3 walking-skeleton intro lines, README lines 3–5: replaced by the pitch and _Architecture_) | exit 0, 0 missing lines, logged with its output | planned |
| AC 7, §13 Secrets | `make security` (gitleaks) + one-off `git diff origin/dev --name-only --diff-filter=A` files grepped for `[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}` and for host names not ending in `example.com` / `github.com` / `githubusercontent.com` / `shields.io` / `codecov.io` / `contributor-covenant.org` / `brew.sh` / `rustup.rs` / `formulae.brew.sh` / `crates.io` / the crate repository hosts of the generated table | security exit 0; email grep: 0 hits; host grep: hits listed in _Notes_ and each one cleared | planned |
| AC 7 (screenshots) | `crates/agent/src/ui/screenshots.rs` › `screenshot_data_is_the_demo_profile_only` (not ignored) | the drawn texts of the 4 harnesses contain `Example VPN` and `vpn.example.com`, and no drawn text contains `alice`, `Work`, `Home`, `vpn.home.example` (the render tests' data); red: before the builders take a list | planned |
| §2 screenshots written | screenshots › `write_readme_screenshots` (`#[ignore]`, `OCUI_WRITE_SCREENSHOTS=1`) run once | 4 PNGs written, each decodes (png crate) with width = 2 × the window's logical width; logged | planned |
| §2 THIRD_PARTY_NOTICES generated | `scripts/tests/third-party-notices.test.mjs` › `the real notices are current`, › `a changed row is stale`, › `missing markers refuse`, › `a package without a licence refuses`, › `licence_file only renders "see <file> in the crate"` | `--check` on the repo: exit 0. On a temp copy with one licence cell edited: exit 1 + the stale line. Markers removed: exit 1. The renderer (exported `render(meta, tsv)`) on fixture metadata: no licence → throws `no licence`; `license_file` only → that cell text | planned |
| §8 fork PRs | G1 (`fail_ci_if_error: false`, tokenless) | covered by the AC 5 rows; real fork run: QA | planned |
| §8 known limits in CONTRIBUTING | oss-files contributing row (`lower bound`, `platform/`, `make it`) | as above | planned |
| §9b workflows and release dry run | release-workflow › `the real workflows pass` (release.yml unchanged, lint passes as `verify` runs it) | release dry run itself: N/A — `release.yml` is not changed and the dry run needs GitHub (`gh workflow run`), human | planned |
| §9b make security licence policy | `make security` (`cargo deny check` incl. licences; egui_kittest `wgpu` adds `image`, `pollster`) | exit 0 | planned |
| §9b README-reading tests | `crates/agent/tests/tray_quit.rs` (doc comment and `#[ignore]` reason name `docs/user-guide.md`) | compiles (`cargo clippy -p agent --all-targets`); no test asserts README text (grep: only that comment) | planned |
| §13 Refusals / State / Races | N/A — no guard in app code, no state, no shared state (task doc) | — | N/A — no app guard, state or shared state |
| §13 Error path (Codecov unreachable) | G1 deep-equal holds `fail_ci_if_error: false` (refused row `fail_ci_if_error: true`) | the real unreachable-Codecov run: QA | planned |
| §13 actionlint | one-off `actionlint .github/workflows/*.yml` + the project lint test | exit 0 | planned |
| §13 make check | N/A — run quick: the implementer never runs `make check`; lint, types, the changed tests and `make security` run instead (AGENT-RULES _Run level_) | — | N/A — run quick |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| Codecov step gets a secret (`token: ${{ secrets.CODECOV_TOKEN }}`) | refused (expression rule and G1) | G1 `token` row |
| `id-token: write` / `contents: write` on coverage | refused | G1 rows |
| codecov pinned by a movable tag | refused | G1 tag row |
| codecov in `app` job / another workflow | refused (OTHER_ACTIONS) | G1 rows |
| unknown action inside coverage | refused | G1 unknown-construct row |
| `pull_request_target` added to check.yml | refused (existing) | existing test |
| fork PR, no token, Codecov down | upload step passes (`fail_ci_if_error: false`) | G1 + QA |
| a badge pointing to another repo | test fails | readme badge red fixture |
| a README link to a moved section file that doesn't exist | test fails, lychee fails | readme link red fixture |
| personal email / real host in new files or PNGs | none | AC 7 rows |
| bug-report form asking users to paste logs with hosts/usernames | the form tells them to replace server hosts and usernames (logs carry ids only, but a pasted profile would not) | oss-files issue-template row asserts the redaction note |
| dependency added without regenerating notices | `make test` fails | third-party-notices stale row |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `release.yml` (workflow-lint `checkRelease`) | other actions allowed there by ACTIONS | unchanged | real-workflows test |
| `brew-drift.yml` (`checkDrift`) | deep-equal | unchanged | real-workflows test |
| any new workflow file (`checkOther`) | OTHER_ACTIONS | codecov refused there | G1 `other.yml` row |
| `make test` coverage (`app-test.sh` whole suite) | same llvm-cov args | shared array | app-test lcov row |
| `packaging/third-party-header.md` + `make bundle-openconnect` THIRD-PARTY.md | notices of the bundled files | linked, not duplicated | Known limit 4 |
| `deny.toml` licence allow-list | licence policy | unchanged; new dev deps checked | `make security` row |

## Outbound order

N/A — no app outbound call. CI's upload is the last step of its job and its failure is non-fatal (G1).

## Known limits

1. G1 checks the coverage job's YAML, not the code of `codecov/codecov-action` at the pinned commit (or of the `actions/github-script` commit it pins); the commit was read once at plan time (composite steps, no `actions/cache`).
2. The coverage badge is a lower bound: `platform/` and `main.rs` are excluded (as in `make test`), doctests are not counted, and the privileged Helper e2e (`make it`) and AppKit paths do not run in CI. Written in CONTRIBUTING.
3. The Homebrew badge shows the latest GitHub release, which equals the tap's cask version only when that release's `tap` job succeeded (R4). Written next to the badge as an HTML comment and in this list.
4. `THIRD_PARTY_NOTICES.md` lists bundled openconnect components and licences, not their per-release versions; the exact files and versions of a build are in the app's `Contents/Resources/THIRD-PARTY.md`. Written in the file.
5. Screenshots are rendered by egui through wgpu, not captured from the screen: no window shadow or menu-bar context; re-rendered only by hand (`OCUI_WRITE_SCREENSHOTS=1 cargo nextest run -p agent --all-features --run-ignored only -E 'test(write_readme_screenshots)'`), so a later UI change leaves them stale until rerun. Written in CONTRIBUTING.
6. lychee and actionlint run once, not in `make check` (R3).
7. Repo settings (private vulnerability reporting, Codecov app, description, topics, social preview) are human follow-ups (§3, §11); until private reporting is on, the advisories link in SECURITY, CoC and `config.yml` shows GitHub's "not enabled" page.
8. Tokenless uploads from dev, main and same-repo branches are accepted only when the Codecov org setting Global Upload Token is "Not required" (human, §11); otherwise only fork-PR uploads land and the coverage badge shows unknown. G1 keeps the job tokenless on purpose.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `docs/release.md:10-11` | `(README, _Install with`↵`Homebrew_)` | `(README, _Install_)` |
| `crates/agent/tests/tray_quit.rs:174` | `after the README's Troubleshooting reset.` | `after the Troubleshooting reset in docs/user-guide.md.` |
| `crates/agent/tests/tray_quit.rs:176` | `see README"]` | `see docs/user-guide.md"]` |
| `docs/README.md` (table, after the `docs/ai-development-guide.md` row) | — | rows `docs/user-guide.md` (install, Helper, uninstall, CLI reference, troubleshooting, development and release reference moved out of the README, task 047) and `docs/assets/` (images the README shows; the README screenshots are rendered by `crates/agent/src/ui/screenshots.rs`) |
| `.github/workflows/check.yml:3-4,8-10` | `# Disabled for now: runs only when started by hand …` and the commented triggers | `# Runs on PRs, pushes to dev and main, and by hand (task 047). Job coverage (task 047): …` with the uncommented triggers |
| `scripts/release/workflow-lint.mjs:46-53` (header) | `every step uses an action of OTHER_ACTIONS (actions/checkout) …` | adds: `check.yml must have job coverage, deep-equal to COVERAGE (task 047: the one codecov/codecov-action step, pinned, tokenless, contents: read, fail_ci_if_error false); every other step …` |
| `docs/01-technical-specs/07-coding-standards/app.md:194` (`scripts/release/workflow-lint.mjs holds the workflow files to a closed structure (…)`) | `(trigger, permissions, which job sees TAP_TOKEN, and the runner images: …)` | adds `, and check.yml's coverage job, the one Codecov upload, task 047` |
| `scripts/app-test.sh:5-8` (usage header) | two usage lines | adds `bash scripts/app-test.sh --lcov <path>   whole suite under cargo llvm-cov, lcov to <path>, no 80 % gate (CI coverage job, task 047)` |
| task doc §2 (orchestrator: I don't edit it) | `license = "MIT" in every crate's Cargo.toml (workspace package.license)` | already true before this task; nothing to add |
| task doc §6/§13 (orchestrator) | `actionlint` | one-off actionlint plus the project's `workflow-lint.mjs` (R3) |

Searches run: `grep -rn "README" crates packaging scripts .github Makefile` (hits: tray_quit.rs:174/176; others are a tap fixture's README.md and an actions/runner-images reference), `grep -n README docs/*.md docs/01-technical-specs/**/*.md` (docs/release.md:10, ai-development-guide.md:55 "as its README says" — still true: README _Build from source_ names `make host-tools`), `grep -rn "OTHER_ACTIONS\|closed structure" docs scripts` (workflow-lint header, app.md:194), `grep -rn "Disabled for now" .github` (check.yml:3).

## Step-by-Step Instructions

1. **Tests first (red).** Write `scripts/tests/oss-files.test.mjs`, `scripts/tests/readme.test.mjs`, `scripts/tests/third-party-notices.test.mjs`, `scripts/tests/app-test.test.mjs`, the new `COVERAGE (G1)` and trigger tests in `scripts/tests/release-workflow.test.mjs`; run them by path (`make x CMD="node --test scripts/tests/oss-files.test.mjs …"`), see each fail.
2. **LICENSE**, then oss-files licence rows green. Checkpoint commit.
3. **THIRD_PARTY_NOTICES.md + `scripts/third-party-notices.mjs`** (export `render`, CLI with `--check`); generate; notices tests green. Checkpoint.
4. **README + docs/user-guide.md.** README content:
   - Title, one-line pitch: "A native macOS menu-bar app, written in Rust, for OpenConnect VPN connections: Profiles, Keychain-stored passwords, auto-reconnect and a privileged Helper that runs openconnect."
   - Badges (BADGES order), screenshots (two-column HTML-free markdown: popover dark/light, Settings dark/light).
   - Features: a closed list taken from `CHANGELOG.md` and the interface spec's feature headings (Profiles with password / TOTP / SSO, Keychain storage, auto-reconnect and Reconnect policy, Trusted networks, kill switch, Server fingerprint pinning, AnyConnect profile import, global shortcut, `ocui` CLI, Open at login, notifications, dark/light theme); each item checked against `node scripts/codemap.mjs <term>` before it is written.
   - Install: Homebrew commands (kept), first launch (Helper prompt, one line + link to user guide), Gatekeeper note (ADR 0013), by-hand zip, link to `CHANGELOG.md`.
   - Usage: menu bar popover, Profiles in Settings, `ocui` commands summary (link to the full reference in the user guide).
   - Uninstall: Settings button and `brew uninstall [--zap]`, link to user guide.
   - Build from source: host needs (short), `make host-tools`, `make check`, `make bundle`; link to the user guide's development reference.
   - Architecture: Agent / Helper / core / cli in 4 lines, XPC, link to `docs/01-technical-specs/`.
   - Security model: worded as the project's rules with their mechanism (Helper fixed command set over its XPC Mach service with a peer check, Keychain-only VPN credentials, stdin-only to openconnect, pinned openconnect path), link `AGENTS.md` and `SECURITY.md`.
   - Contributing: link CONTRIBUTING, CoC. License: MIT, link LICENSE and THIRD_PARTY_NOTICES.
   - `docs/user-guide.md`: the removed sections verbatim. Run the AC 6 diff check. readme tests green. Doc fixes `docs/release.md`, `docs/README.md`, `tray_quit.rs`. Checkpoint.
5. **Community files.** CoC (fetched 2.1 text, contact replaced), CONTRIBUTING (setup, flow, commits, gate, task docs, filing a bug, invariants link, standards links, coverage Known limit 2, screenshot regeneration Known limit 5, notices regeneration), SECURITY (supported: latest release; report via private vulnerability reporting; acknowledge within 7 days, assessment within 14 days, fix or mitigation target 90 days; scope: Helper, Keychain storage, Agent ⇄ Helper IPC, bundled openconnect packaging; out of scope: openconnect upstream bugs → upstream), issue forms (bug: version, macOS, arch, install method, steps, expected, actual, log excerpt with the redaction note; feature: problem, proposal, alternatives), `config.yml` (`blank_issues_enabled: false`, security link), PR template. oss-files tests green. Checkpoint.
6. **CI.** `check.yml`: R1 triggers and header; job appended after `app`:
   ```yaml
     coverage:
       runs-on: macos-latest
       timeout-minutes: 45
       permissions:
         contents: read
       steps:
         - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0
           with:
             persist-credentials: false
         - name: install the pinned Rust toolchain, cargo-nextest and cargo-llvm-cov
           run: rustup toolchain install && source tools.versions && cargo install --locked "cargo-nextest@$CARGO_NEXTEST_VERSION" "cargo-llvm-cov@$CARGO_LLVM_COV_VERSION"
         - name: unit and integration tests under cargo llvm-cov (lcov; no 80 % gate)
           run: bash scripts/app-test.sh --lcov lcov.info
         - name: upload to Codecov (tokenless; never fails the job)
           uses: codecov/codecov-action@303a32d7a59b442fa8d48b6a1cc6825c09c847a5 # v7.1.1
           with:
             files: lcov.info
             disable_search: true
             fail_ci_if_error: false
   ```
   `codecov.yml`; `app-test.sh --lcov`; workflow-lint G1 (`COVERAGE` constant equal to the parsed job above). Workflow and app-test tests green; one-off `actionlint`; smoke `make x CMD="cargo llvm-cov nextest -p ocui-test-support --all-features --locked --lcov --output-path /tmp/ocui-047.lcov"` (the flag set on one small crate; the whole-suite run is QA). Checkpoint.
7. **Screenshots.** `egui_kittest = { workspace = true, features = ["wgpu"] }` in `crates/agent/Cargo.toml` `[dev-dependencies]`; generalise the two harness builders in `render_tests.rs`; `ui/screenshots.rs` (`mod screenshots;` under `#[cfg(test)]` in `ui/mod.rs`) with `demo_profiles()`, the demo-data test, the ignored writer. Run the writer once; commit PNGs. Checkpoint.
8. **Final runs (quick):** on a clean tree at the last code commit — `make x CMD="cargo fmt --all --check && cargo clippy -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p agent --all-features -E 'test(/screenshots::|render_tests::/)' && node --test scripts/tests/oss-files.test.mjs scripts/tests/readme.test.mjs scripts/tests/third-party-notices.test.mjs scripts/tests/app-test.test.mjs scripts/tests/release-workflow.test.mjs"`, `make security`, one-off lychee, actionlint, AC 6 diff check, AC 7 greps, `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1, G2: threat line, closed allow-list, default refusal and its message in _Guards_; unknown-construct row (`ocui-test/action@<40 a>`) in the Test table. §8b: SHA pin + `contents: read` rows. |
| 2 Kinds | pass | Closed lists: licence cell kinds (license / license_file / none → refuse); BADGES list; README sections list; AC 6 exception list E1 (3 lines); trigger set R1; files the link test reads (5). Counted at plan time over `cargo metadata --locked --offline --filter-platform aarch64-apple-darwin`: 283 packages with `license` set, 0 `license_file`-only, 0 with neither; the two unseen kinds are still handled (render / refuse) and tested on fixtures. |
| 3 Locks | N/A — no lock | — |
| 4 Tests | pass | Every AC (1–7), §8 (3 items), §8b, §9b (3 items) and §13 line (8) has a row; human-only items (real Codecov/fork run, release dry run) named as QA in their rows. |
| 5 Known limits | pass | 7 entries; each also written where the claim is (CONTRIBUTING for 2 and 5, notices file for 4, README comment for 3, SECURITY for 7). Task doc §8 already names limit 2; limits 1, 3–7 are new — listed for the orchestrator to copy into §8 (I don't edit the task doc). |
| 6 Siblings | pass | `grep -n "checkOther\|checkDrift\|checkRelease" scripts/release/workflow-lint.mjs` → the three file kinds, each a row; `grep -rn "llvm-cov" scripts Makefile` → app-test.sh, check-tools.sh, Makefile (`test`, `host-tools`): the shared argument array row; `grep -rn "THIRD-PARTY\|third-party" packaging Makefile` → header + bundle-openconnect row. |
| 7 Doc fixes | pass | Searches listed under _Doc fixes_; 8 file rows + 2 orchestrator rows. |
| 8 Outbound order | N/A — no app outbound call | — |
| 9 Stale text | pass | No "open decision"; rulings R1–R5 are taken, for confirmation; round 1; Node test idioms only (`node:test`), Rust tests in `#[cfg(test)]`. |
| Lessons applied | — | `menubar-launch-attribution` (R2: render, don't launch), `regex-guard-over-text` (G1 deep-equal over parsed YAML, G2 byte compare of a render; the README/link checks are tests of our own docs, not guards), `scanner-allowlist-scope` (no gitleaks allow-list added), `test-row-overclaims` (each row names its exact assertions), `lint-claimed-green` (clippy on the final tree in step 8). |
