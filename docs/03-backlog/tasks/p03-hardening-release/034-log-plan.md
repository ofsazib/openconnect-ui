# 034 — development plan

run: quick · risk: high · security_sensitive: true · round 1 · mode: build · plan review: yes

Scope checked against the task doc (§2, ACs 1–9, §8, §8b, §9b, §13), ADR 0013, `app.md` _Packaging and
release_, `general.md`, `lessons.md`, the coordinator's message of 2026-12-01 (tap repo and
`TAP_TOKEN` already exist; the tap has no `Casks/` yet). Lessons applied: _lint-claimed-green_
(final `make lint` after the last test edit). The other two lessons (window placement, menu-bar
launch) don't apply (no UI).

## 0. Findings from planning probes (they shape the design)

| # | Probe | Result | Consequence |
| --- | --- | --- | --- |
| P1 | `formulae.brew.sh/api/formula/<f>.json` bottle tags for openconnect and its 12 runtime deps (2026-12-01) | Only Apple Silicon bottles for Sonoma and later; `gnutls`, `p11-kit`, `libunistring`, `gettext` have no `arm64_sonoma`; **no formula in the tree has an x86_64 macOS bottle newer than `sonoma`, and `gnutls`, `gmp`, `p11-kit`, `libunistring`, `gettext` have none at all** | On `macos-14` (arm64) Homebrew builds 4 formulae from source; on `macos-15-intel` it builds most of the tree from source. Every bundled binary's `minos` is then the runner's macOS (14.0 / 15.0). The minimum is above 13 on both architectures (§2's "if above 13" branch fires) |
| P2 | Homebrew `system_command.rb` (7.0.16): how `uninstall script: { sudo: true }` runs | `/usr/bin/sudo -E -- <script>`: root inherits brew's environment, `PATH` included (with `<brew>/bin`, user-writable) | The bundled `uninstall.sh` must not resolve programs through the inherited `PATH`: it re-execs `helper-install.sh` under `env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin` (G6) |
| P3 | Homebrew `abstract_uninstall.rb`: which `uninstall` directives run on `brew upgrade` | All but `signal` (`UPGRADE_REINSTALL_SKIP_DIRECTIVES = [:signal]`) | `brew upgrade` runs `quit`, `launchctl` and the uninstall script: the Helper is removed and the upgraded app's first launch installs it again (one admin prompt, 029's flow). Known limit 4 |
| P4 | `/usr/bin/ruby -ryaml` on this Mac (macOS 26.5) | Ruby 2.6.10, Psych parses YAML; an unquoted `on:` key parses as the boolean `true` (YAML 1.1) | The workflow lint reads parsed YAML through `/usr/bin/ruby` (Psych `safe_load`, no aliases) and gets JSON; the workflow writes `"on":` quoted. An unquoted `on` reaches the lint as key `true`, which is not in its allow-list → refused |

## Architecture & Design

No Rust code changes; no thread, IPC message or state machine is added. Everything is CI, packaging
shell and Node scripts (zero dependencies, Node ≥ 20, like `scripts/*.mjs`).

### Release workflow `.github/workflows/release.yml`

Trigger: `push` of tags `v*` only. Top-level `permissions: {}`, `concurrency: { group: release-${{ github.ref }}, cancel-in-progress: false }`. All jobs on macOS runners (one host assumption: system `/usr/bin/ruby`, `node`, `shasum`, `ditto`, `gh`).

| Job | runs-on | needs | permissions | secrets / tokens | What it does |
| --- | --- | --- | --- | --- | --- |
| `verify` | `macos-15` | — | `contents: read` | none | `if: github.repository == 'ofsazib/openconnect-ui'` (forks don't run). Checkout (`fetch-depth: 0`); `node scripts/release/workflow-lint.mjs .github/workflows` (G2: lists the directory itself; every entry must be a regular `*.yml` / `*.yaml` file, each parsed); `node scripts/release/tag-check.mjs --ref "$GITHUB_REF" --main origin/main` (G1) → output `version` |
| `build` (matrix `arm64` → `macos-14`, `x86_64` → `macos-15-intel`) | as left | `verify` | `contents: read` | none | Checkout the tag; `brew install openconnect`; `rustup toolchain install` (rust-toolchain.toml); `make release-adhoc RELEASE_ARCH=<arch> BUILD_NUMBER=<run_number>`; `bash packaging/release-zip.sh <app>` → `OpenConnect-UI-<v>-<arch>.zip` + `.sha256`; `bash packaging/check-zip.sh <zip> <arch> <v>` (AC 1); output `min_macos` (the app's `LSMinimumSystemVersion`); upload artifact `zip-<arch>` |
| `cask` | `macos-15` | `verify`, `build` | `contents: read` | none | Download both zip artifacts; `node scripts/release/assets.mjs sums <dir>` (recompute each SHA-256, compare to the build's `.sha256`, write `SHA256SUMS`); `node scripts/release/render-cask.mjs` → `openconnect-ui.rb` (G3); local tap `ofsazib/tap` (`brew tap-new --no-git`), `brew style` + `brew audit --cask --strict` on it (AC 3); upload artifacts `release-assets` (2 zips + `SHA256SUMS`) and `cask` |
| `publish` | `macos-15` | `verify`, `build`, `cask` | `contents: write` | `GH_TOKEN: ${{ github.token }}` | `bash scripts/release/publish.sh <tag> <dir>`: no release → create it with the 3 assets; a release holding all 3 asset names → exit 1 `release vX.Y.Z already published; delete it to rebuild` (no upload: a live cask may pin those hashes); a release holding 0–2 of them (an earlier run stopped mid-upload; no cask can point at it, since `tap` runs only after `verify` of all 3) → upload the 3 with `--clobber` (§8, F2); then `node scripts/release/assets.mjs verify` on a fresh `gh release download` (AC 2) |
| `install-test` (matrix the two runners of `build`) | as `build` | `publish`, `cask` | `contents: read` | none | `bash scripts/release/install-test.sh <cask file>`: AC 4 and AC 7 on a clean runner through a local tap named `ofsazib/tap` holding the rendered cask (real release URLs), before the real tap changes |
| `tap` | `macos-15` | `verify`, `cask`, `install-test` | `contents: read` | `TAP_TOKEN` (only here, only as `actions/checkout`'s `with.token` of `ofsazib/homebrew-tap`) | `concurrency: { group: homebrew-tap, cancel-in-progress: false }`. Checkout this repo (`fetch-depth: 0`, tags) and the tap (`path: tap`); `node scripts/release/tag-check.mjs newest --ref "$GITHUB_REF"` (refuses an older tag than the newest `v<semver>` tag: no cask downgrade); `bash scripts/release/tap-push.sh tap <cask> <version>` |
| `scan` | `macos-15` | all six above | `actions: read` | `GH_TOKEN: ${{ github.token }}` | `if: always()`. Downloads every other job's log (`gh api …/actions/runs/<id>/jobs`, `…/jobs/<id>/logs`) and every artifact of the run (`gh run download`) into a fresh dir; `node scripts/release/scan-logs.mjs <dir>` fails on any GitHub token shape (`github_pat_`, `ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_` + ≥ 20 of `[A-Za-z0-9_]`) (AC 6) |

"Publishing nothing" (AC 5) holds by construction: only `publish` (release) and `tap` (cask) write
outside the run; both `needs` `verify` and (transitively) both `build` legs and carry no `if`, so a
failed or skipped dependency skips them (GitHub's default `success()`); no step anywhere has
`continue-on-error` or `if` (G2 refuses them).

Third-party actions: `actions/checkout`, `actions/upload-artifact`, `actions/download-artifact`,
each pinned to a 40-hex commit SHA (G2). Release creation uses the runner's `gh` CLI, not an action.
No `run:` string contains `${{` (no expression injection; every value reaches a script through
`env:`).

### Per-architecture app (`RELEASE_ARCH`)

- Makefile: `RELEASE_ARCH ?=` and `export RELEASE_ARCH`. `make bundle` still builds both targets
  and runs `helper-imports.sh --no-build` on both Helper slices (G5 unchanged).
- `packaging/lib.sh` gains `release_archs` (G4): reads `RELEASE_ARCH`: unset or empty → prints
  `arm64 x86_64` (today's universal bundle); `arm64` → `arm64`; `x86_64` → `x86_64`; any other
  value → `release_archs: RELEASE_ARCH=<v> is not arm64 or x86_64` on stderr, exit 2.
- `bundle.sh`: universal → `lipo -create` as today; one arch → `cp` of
  `target/<triple>/release/<bin>` (`arm64` → `aarch64-apple-darwin`, `x86_64` →
  `x86_64-apple-darwin`; the triple table is a `case` whose `*)` exits 2).
- `check-bundle.sh` (sources `lib.sh`): Rust binaries' archs must equal `release_archs` exactly;
  with `RELEASE_ARCH` set, every Mach-O **including** `Contents/Helpers/openconnect/` must be
  exactly that arch (AC 1: "names its architecture only"); the minos rule for the Rust binaries
  stays `13.0`.

### Minimum macOS (AC 8)

- `lib.sh` gains `required_min_macos <app>`: the highest of `13.0` and every `minos` (`minos_of`)
  of every regular file under `<app>/Contents/Helpers/openconnect/`; a `minos` not of the form
  `<digits>.<digits>` → exit 1 (`required_min_macos: <rel> has minos '<m>'`).
- `bundle.sh` writes `LSMinimumSystemVersion` = `required_min_macos` (no longer the constant
  `13.0`); `check-bundle.sh` refuses `LSMinimumSystemVersion` ≠ `required_min_macos`
  (`LSMinimumSystemVersion is '<x>', not <y> (the highest minos of the bundled openconnect)`).
- `check-release.sh` item 15: "a bundled file's minos above `LSMinimumSystemVersion`" becomes a
  **failure** in every mode (was a warning); "bundled openconnect archs differ from the Agent's"
  stays a warning for the universal bundle and is a failure with `RELEASE_ARCH` set (through
  check-bundle's arch rule). So the CI build fails on a mismatch; the doc's "error in CI" is met by
  "error everywhere" (Doc fixes row D1), which keeps one code path and needs no CI flag.
- `render-cask.mjs` maps each arch's minimum through a closed table (`13.0` → `:ventura`, `14.0` →
  `:sonoma`, `15.0` → `:sequoia`, `26.0` → `:tahoe`); anything else → exit 2. Equal minimums →
  one top-level `depends_on macos: :<name>`; different → `on_arm do depends_on macos: … end` /
  `on_intel do … end` (Cask Cookbook's per-arch form). The published cask's minimum therefore
  equals each app's `LSMinimumSystemVersion` by construction (the value comes from the build's
  `min_macos` output, read from the app's plist with `plutil`).

### Cask template `packaging/homebrew/openconnect-ui.rb.in`

Placeholders (closed list): `@VERSION@`, `@SHA256_ARM64@`, `@SHA256_X86_64@`, `@BUNDLE_ID@`,
`@DEPENDS_ON@`. Content: `arch arm: "arm64", intel: "x86_64"`; `version`; `sha256 arm:, intel:`;
`url "https://github.com/ofsazib/openconnect-ui/releases/download/v#{version}/OpenConnect-UI-#{version}-#{arch}.zip"`;
`name`, `desc`, `homepage`; `livecheck` (`:github_latest`); depends_on block; `app "OpenConnect UI.app"`;
`postflight` → `system_command "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "#{appdir}/OpenConnect UI.app"]`;
`uninstall launchctl: "@BUNDLE_ID@.helper", quit: "@BUNDLE_ID@", script: { executable: "#{appdir}/OpenConnect UI.app/Contents/Resources/helper/uninstall.sh", sudo: true }`;
`zap trash: [~/Library/Application Support/@BUNDLE_ID@, ~/Library/Logs/@BUNDLE_ID@, ~/Library/Preferences/@BUNDLE_ID@.plist, ~/Library/Caches/@BUNDLE_ID@, ~/Library/HTTPStorages/@BUNDLE_ID@, ~/Library/Saved Application State/@BUNDLE_ID@.savedState]`
and `script: { executable: "/bin/sh", args: ["-c", "<fixed loop: up to 500 × /usr/bin/security delete-generic-password -s @BUNDLE_ID@ until it fails>"] }` (Keychain items, service = bundle id).

### Release procedure tooling

- `scripts/lib/semver.mjs`: `parseVersion(s)` → `{major, minor, patch}` only for
  `(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})` (no `v`, no pre-release, no
  build, ≤ 9 digits per part), else `null`; `compare(a, b)`.
- `scripts/bump-version.sh X.Y.Z` → `exec node scripts/release/bump-version.mjs "$@"`: exactly one
  argument; `parseVersion` (else exit 2 `not a version X.Y.Z`); current version from
  `cargo metadata --no-deps --format-version 1` of the workspace found by
  `cargo locate-project --workspace` from the cwd (the agent package's version); new ≤ current →
  exit 1 `X.Y.Z is not greater than <current>`; rewrites the single `version = "<current>"` line of
  the `[workspace.package]` table of the root `Cargo.toml` (refuses with exit 1 when that table
  does not hold exactly one such line); `cargo update --workspace --offline`; then re-reads
  `cargo metadata --locked` and fails unless every workspace member inheriting the version reports
  X.Y.Z (the parsed check that the text edit did what it says).
- `CHANGELOG.md` (new): heading and the entry format the release task adds to.
- `docs/release.md` (new): §2's four steps, the developer's one-time setup (done 2026-12-01: tap
  repo, `TAP_TOKEN`), what each job does, re-running a tag, what to do when `install-test` fails
  after `publish` (Known limit 5), the minimum-macOS rule. Linked from the README.

### Hardening of 029's bundled `uninstall.sh` (G6)

`packaging/app-helper-uninstall.sh`: `exec /usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/bash "$HERE/helper-install.sh" uninstall --bundle-id "$ID"`. The admin-prompt path (029) already runs with `PATH` only; behaviour there is unchanged. Fix round 2: nothing before that `exec` resolves through `PATH` either (see _Fix Round 2_).

## Guards

| Guard | Mechanism | Invariant | Threat line (protects / doesn't) | Closed allow-list (what passes) | Default branch → refusal |
| --- | --- | --- | --- | --- | --- |
| G1 tag check (`tag-check.mjs`) | parsed: `parseVersion` on the ref's name; `cargo metadata` JSON; `git merge-base --is-ancestor`; `git rev-parse <tag>^{commit}` = `HEAD` | A release is built only for a `v<X.Y.Z>` tag whose version equals the workspace version and whose commit is on `origin/main` | Protects: a mistyped tag, a tag on a branch commit, a version drift. Doesn't: a tag the developer pushes on a wrong-but-merged commit (out of scope per §8b) | ref `refs/tags/v` + a `parseVersion` match; version == cargo's; commit ancestor of `origin/main` | each failing condition → exit 1 with its line (`not a release tag`, `tag v1.2.4 ≠ workspace 1.2.3`, `commit <sha> is not on origin/main`); any other `--ref` shape (`refs/heads/…`, missing) → exit 2 |
| G2 workflow lint (`workflow-lint.mjs`) | parsed: YAML → JSON through `/usr/bin/ruby` Psych `safe_load` (aliases refused), then exact-structure checks in Node | `release.yml` can only run on a `v*` tag push in this repo, only `publish` can write to the repo, only `tap` sees `TAP_TOKEN`, nothing publishes after a failure | Protects: PR / fork / dispatch triggers, a secret in another job, `continue-on-error` or `if` that publishes after a failure, unpinned actions, `${{ }}` in `run:`. Doesn't: a malicious change merged to `main` and tagged by the developer; GitHub-side settings | directory entries of `.github/workflows/` (read with `readdir` + `lstat`, not a glob): only regular files named `*.yml` or `*.yaml` (both parsed under the rules below; GitHub runs both); top-level keys {`name`, `on`, `permissions`, `concurrency`, `jobs`}; `on` deep-equals `{push: {tags: ["v*"]}}`; `permissions` = `{}`; jobs = exactly the 7 names with the `needs` sets, `permissions` maps and `if` values of the table above; job keys ⊆ {`name`, `runs-on`, `needs`, `permissions`, `timeout-minutes`, `strategy`, `outputs`, `steps`, `concurrency`, `if`, `env`}; step keys ⊆ {`name`, `id`, `uses`, `with`, `run`, `env`, `shell`, `working-directory`}; `uses` ∈ {actions/checkout, actions/upload-artifact, actions/download-artifact} `@<40 hex>`; expressions (fix round 2, replaces the round-1 word match): the exact strings `${{ secrets.TAP_TOKEN }}` at `jobs.tap.steps[<checkout of ofsazib/homebrew-tap>].with.token` and `${{ github.token }}` at `jobs.{publish,scan}.env.GH_TOKEN` pass unparsed (release.yml only); every other `${{ … }}` and every `if` value is tokenized and passes only under the closed grammar of _Fix Round 2_ (contexts {github, matrix, needs, steps}; `github` only as `github.<field>`, field ∈ {ref, ref_name, repository, run_number, run_id, sha}; functions {always, success, failure, cancelled, contains, startsWith, endsWith, format, join, hashFiles}; no `[`, no `*`); no key holds `${{` or is named `secrets`; no `run` holds `${{`; every other workflow file: the same grammar with no sites, and no `write` permission | any other entry → exit 1 `workflow-lint: <name>: not a known workflow file` (another extension such as `x.yml.bak`, a subdirectory such as `sub/` — GitHub does not run files under it, refused anyway so the list stays closed —, a symlink even when it ends in `.yml`, a fifo or socket); anything not matched in a parsed file → one line `workflow-lint: <file>: <json path>: <what>` and exit 1 (unknown key, unknown job, unknown action, a key `true` from an unquoted `on`, an alias); in an expression, `tokenize`'s last branch (a character not in the grammar), `checkExpression`'s unknown function / unknown context / `github` not followed by `.<field>` / field outside the list, and an unterminated `${{` or string → `expression refused: <reason>` (tested with `ocuiTestContext`, `ocuiTestFn`, `github.ocui_test_field`, `~`, all defined in the test); unreadable / non-mapping YAML → exit 1 |
| G3 cask render (`render-cask.mjs`) | parsed inputs: `parseVersion`; `^[0-9a-f]{64}$` per sha; minimum through the closed table; bundle id from `cargo metadata` checked `^[a-z0-9]+(\.[a-z0-9-]+)+$` | The cask holds only validated values; every placeholder of the template is known and filled | Protects: a malformed value producing a broken or injected Ruby string. Doesn't: a wrong but well-formed hash (caught by AC 2's verify and brew's download check) | the 5 placeholders; versions/shas/minimums of the forms above | unknown flag, missing flag, bad value, unknown minimum, a template placeholder outside the 5 or one left unfilled → exit 2 naming it |
| G4 `release_archs` (lib.sh) | by construction: a `case` over `RELEASE_ARCH` | Only universal, `arm64` or `x86_64` bundles exist | Protects: a typo (`aarch64`, `x86-64`, `ARM64`) silently building universal | ``, `arm64`, `x86_64` | `*)` → exit 2 `RELEASE_ARCH=<v> is not arm64 or x86_64` |
| G5 asset set (`assets.mjs verify`) | parsed: directory listing + `SHA256SUMS` lines parsed as `<64 hex>␠␠<name>` | The release holds exactly the two zips and `SHA256SUMS`, and every hash matches | Protects: a missing, extra or altered asset. Doesn't: an asset replaced between verify and a user's download (brew's sha256 check covers that) | names exactly {`OpenConnect-UI-<v>-arm64.zip`, `OpenConnect-UI-<v>-x86_64.zip`, `SHA256SUMS`}; `SHA256SUMS` exactly those 2 lines, sorted | any other name, line or hash → exit 1 naming it |
| G6 bundled `uninstall.sh` environment | by construction (fix round 2): `uninstall.sh` (and its sibling `install.sh`) first sets `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, finds its directory by parameter expansion of `BASH_SOURCE` (no `dirname`; a relative directory gets a `./` prefix so `CDPATH` can't apply), names every other program by absolute path, and execs `helper-install.sh` under `env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin`; `uninstall.sh`'s shebang is `#!/bin/bash -p` | No program in the root uninstall (wrapper or `helper-install.sh`) is resolved through the caller's `PATH`; run as a program, the wrapper's bash ignores `BASH_ENV`, `SHELLOPTS` and exported functions | Protects: brew's `sudo -E` handing a user-writable `PATH` (and any other variable) to root (P2). Doesn't: a modified app bundle (029 Known limit 1); `-p` applies only when the script is run as a program (Homebrew); run as `/bin/bash <script>` (the Agent, whose environment is `PATH` only) `BASH_ENV` is read (test shows both sides) | the one `PATH` value; programs only from the four system directories | no lookup happens before `PATH` is replaced, and `env -i` replaces the child's environment (test: every program name of the four system directories plus `ocui-test-tool`, defined in the test, planted first on `PATH`; none runs) |
| G7 tap newest check (`tag-check.mjs newest`) | parsed: `git tag -l 'v*'` → `parseVersion` each (non-matching tags ignored), `compare` | The cask never moves to an older version | Protects: re-running an old tag's workflow downgrading users. Doesn't: two tags pushed so close that the older one's tap job runs last *and* the newer tag is missing from its checkout (tags are fetched at the job's start: Known limit 6) | the tag's version ≥ every parsed `v*` tag | lower → exit 1 `v0.1.9 is older than v0.2.0: the cask is not changed` |

## Test Table

Status updated after the round-1 build (impl log `034-log-imp-r1.md`, SHA df4e0b1): `pass`, or `N/A — CI on the first tag` with the local stand-in named (accepted by the plan review). CI-only rows run in the
release workflow on the developer's first tag (agents never push tags); their local proof is the
script tests named beside them.

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| AC 1 | `crates/agent/tests/release_check.rs::check_zip_*` (new): `release-zip.sh` + `check-zip.sh` on a signed fixture app per arch (fixtures `Macho::Arm64Only` / `Macho::X86Only` everywhere) | zip named `OpenConnect-UI-<VERSION>-arm64.zip`, `.sha256` = `shasum -a 256` of it; `check-zip.sh` exit 0, prints `check-zip: ok`; refused rows (one per shape, exit 1 + exact line): a universal agent in an `arm64` zip (`Contents/MacOS/agent: archs are 'x86_64 arm64', not arm64`), an x86_64 openconnect in an `arm64` zip, a file changed after signing (`codesign --verify --strict --deep failed`), two top-level entries, version mismatch, `RELEASE_ARCH=aarch64` (exit 2) | pass |
| AC 1 (CI) | `release.yml` `build` step `check-zip.sh` on the real zip | CI step exit 0 on both runners | N/A — CI on the first tag (agents never push tags); local stand-in: `release_check.rs::check_zip_accepts_each_arch`, `check_zip_refusals` (pass) |
| AC 1, G4 | `crates/agent/tests/bundle_check.rs::release_arch_*` (new) | `RELEASE_ARCH=arm64`: an all-arm64 fixture passes; universal agent → `archs are 'x86_64 arm64', not arm64`; x86_64 openconnect → fails; `RELEASE_ARCH` unset: universal passes, arm64-only agent fails (today's rule); `RELEASE_ARCH` ∈ {`aarch64`, `ARM64`, `x86-64`, `arm64 `, a test-defined `ocui-test-arch`} → exit 2 with the G4 line | pass |
| AC 2 | `scripts/tests/release-assets.test.mjs` | `sums`: two zips + matching `.sha256` → `SHA256SUMS` byte-exact (2 lines, sorted, two spaces); a `.sha256` that differs → exit 1 naming the zip; `verify`: good dir exit 0; extra file, missing zip, missing `SHA256SUMS`, a flipped byte in a zip, a third line, a malformed line, a test-defined name `OpenConnect-UI-<v>-ocui.zip` → each exit 1 with its line | pass |
| AC 2 (CI) | `publish` job's `assets.mjs verify` on a fresh `gh release download` | exit 0 | N/A — CI on the first tag; local stand-in: `release-assets.test.mjs` verify rows (pass) |
| AC 3 | `scripts/tests/release-cask.test.mjs` | the rendered cask equals a golden string (equal minimums) and a second golden (14.0 / 15.0 → `on_arm` / `on_intel`); every G3 refusal (bad version `1.2`, `v1.2.3`, sha of 63 chars, upper-case hex, minimum `14.2`, `27.0`, unknown flag, missing flag, a template with a test-defined `@OCUI_TEST@` placeholder, a template missing `@VERSION@`) → exit 2 naming it | pass |
| AC 3 (CI) | `cask` job `brew style` + `brew audit --cask --strict` on the rendered cask in local tap `ofsazib/tap` | exit 0 | N/A — CI on the first tag; local stand-in: `release-cask.test.mjs` goldens (rendered, then `brew style` + `brew audit --cask --strict` passed on both in a local tap, Homebrew 7.0.16) (pass) |
| AC 4 | `scripts/release/install-test.sh` steps 1–3 (install from local tap `ofsazib/tap`; app in `/Applications`; `find "$APP" -xattrname com.apple.quarantine` prints nothing; Helper installed by the bundled `install.sh` under `sudo`; then `brew uninstall --cask` → app and Helper gone) | each assertion prints `install-test: <check>: ok`, else exits 1 naming it | N/A — CI on the first tag (needs sudo and /Applications); local stand-in: `release-install-test.test.mjs` (off-CI refusal, pass) + `release-cask.test.mjs` (postflight_steps xattr, pass) |
| AC 5 tag shapes | `scripts/tests/release-tag.test.mjs` (a temp git repo with a fixture workspace `Cargo.toml` at version 1.2.3, branches `main` and `side`) | exit 0 + `version=1.2.3` for `refs/tags/v1.2.3` on `main`; exit 1 with its line for `refs/tags/1.2.3` (no `v`), `v1.2`, `v1.2.3-rc1`, `v01.2.3`, `v1.2.3+b`, `v1.2.4` (mismatch), `v1.2.3` on `side` (not on main), an annotated tag on `side`; exit 2 for `refs/heads/main` and a missing `--ref` | pass |
| AC 5 nothing published | `scripts/tests/release-workflow.test.mjs::real_workflow_passes` + per-shape refusals | the real `release.yml` passes G2, whose allow-list fixes `publish` / `tap` `needs` ⊇ {`verify`, `build`} transitively, no `if` on them, no `continue-on-error`; refusals: `if: always()` on `publish`, `continue-on-error: true` on a `build` step, `publish` without `build` in `needs`, `tap` without `install-test` | pass |
| AC 6 / §8b triggers | `release-workflow.test.mjs` refusal table (each a copy of the real file with one edit) | exit 1 and the exact `<json path>` for: `pull_request`, `pull_request_target`, `workflow_dispatch`, `workflow_run`, `schedule`, `push.branches`, `tags: ["*"]`, an unquoted `on:` (key `true`), a YAML alias/anchor | pass |
| AC 6 / §8b workflow files (F3) | `release-workflow.test.mjs` (lint run on a temp copy of `.github/workflows/` plus one planted entry each) | exit 1 with the exact line: `evil.yaml` holding `pull_request_target` and `${{ secrets.TAP_TOKEN }}` → its `on` and `secrets` paths (parsed and refused like a `.yml`); a test-defined `ocui-test.yml.bak` → `workflow-lint: ocui-test.yml.bak: not a known workflow file`; a directory `sub/` holding `x.yml` → `workflow-lint: sub: not a known workflow file`; a symlink `link.yml` → `release.yml` → `workflow-lint: link.yml: not a known workflow file`; the unchanged copy → exit 0 | pass |
| AC 6 / §8b token | same file | exit 1 for: `${{ secrets.TAP_TOKEN }}` in `build` env; `${{ secrets['TAP_TOKEN'] }}` in `cask`; `${{ toJSON(secrets) }}` in `scan`; `TAP_TOKEN` in `tap` job-level `env` (wrong path); `secrets: inherit` / job-level `uses`; `secrets` in `check.yml`; `permissions: write-all`; `contents: write` on `tap`; top-level `permissions` not `{}`; an action pinned by tag (`@v4`); an action outside the list (test-defined `ocui-test/evil@<sha>`); `${{ github.ref_name }}` inside a `run:` | pass (fix round 2 rows: _Fix Round 2_ → Test Table) |
| AC 6 logs | `scripts/tests/release-scan.test.mjs` | a fixture dir with `***` masked lines → exit 0; a planted `github_pat_` + 82 chars in a nested log → exit 1 naming file and line number (not the value); the same in a file inside a sub-dir artifact; `ghs_…`; 19 chars after the prefix → exit 0 (boundary); the value is never printed (stdout/stderr don't contain it) | pass |
| AC 6 (CI) | `scan` job on the run's logs and artifacts | exit 0 | N/A — CI on the first tag; local stand-in: `release-scan.test.mjs` (pass) |
| AC 7 | `install-test.sh` steps 4–9: before uninstall plant pf rules in `com.apple/250.<id>`, `killswitch.toml`, settings file, log file, Keychain item (`security add-generic-password -s <id> -a ci-probe`); launch the Agent; `brew uninstall --cask` → no Helper path (closed list: Helper binary, plist, copy dir, kill-switch state file), `launchctl print system/<id>.helper` fails, anchor rules empty, no Agent process; settings, log and Keychain item present; reinstall, `brew uninstall --zap --cask` → those three gone | each check prints `ok`, else exit 1 naming it | N/A — CI on the first tag (needs sudo, /Applications, the login keychain); local stand-in: `install_script.rs::uninstall_wrapper_clears_the_environment`, `release-cask.test.mjs` uninstall/zap stanza rows (pass) |
| AC 7, G6 | `crates/helper/tests/install_script.rs::uninstall_wrapper_clears_the_environment` (new) + `wrappers_forward_exact_arguments` (recorder moved from `$ARGS_LOG` to a file beside it, since `env -i` drops the variable) | the recorded environment of `helper-install.sh` is exactly `PATH=/usr/bin:/bin:/usr/sbin:/sbin` (plus bash's own `PWD`, `SHLVL`, `_`): a planted `launchctl` first on the caller's `PATH` is not run, a planted `OCUI_TEST_VAR` and `BASH_ENV` are absent; argv unchanged | pass (fix round 2 rows: _Fix Round 2_ → Test Table) |
| AC 8 | `release_check.rs::check_release_item_15` (changed): the `minos 14.0` row moves from _warns_ to _fails_ | an app with `LSMinimumSystemVersion 13.0` and a `Universal14` `bin/openconnect` → exit 1, `check-release: 15 bundled openconnect: bin/openconnect needs macOS 14.0; the app says 13.0`; same app with `LSMinimumSystemVersion 14.0` → exit 0; boundary: a `Universal13` openconnect with plist `13.0` → exit 0 | pass |
| AC 8 | `bundle_check.rs::min_macos_*` (new) and `release_check.rs::required_min_macos_*` (new, `bash -c '. packaging/lib.sh; required_min_macos <app>'`) | prints `13.0` for a 13.0 tree and for a tree with a `Universal12` file; `14.0` for one 14.0 file among 13.0 files; `14.0` for `Mixed13And14`; exit 1 for a test-defined minos `14` (no dot, written with `vtool -set-build-version`); check-bundle refuses plist `13.0` with a 14.0 tree and plist `15.0` with a 14.0 tree (equality, both sides) | pass |
| AC 8 (cask side) | `release-cask.test.mjs` golden strings | `14.0`/`14.0` → top-level `depends_on macos: :sonoma`; `14.0`/`15.0` → `on_arm … :sonoma` / `on_intel … :sequoia` | pass |
| AC 9 | `scripts/tests/release-bump.test.mjs` (fixture workspace in a temp dir: root `Cargo.toml` with `[workspace.package] version = "0.1.0"`, one member `version.workspace = true`, `Cargo.lock`) | `0.1.1` → exit 0, `cargo metadata` reports 0.1.1, `Cargo.lock` member entry `version = "0.1.1"`, only `Cargo.toml` and `Cargo.lock` changed; refused, files byte-unchanged: `1.2` / `v1.2.3` / `1.2.3-x` / `01.2.3` / no argument / two arguments (exit 2), `0.1.0` (equal) and `0.0.9` (lower) (exit 1); a test-defined manifest with two `version =` lines in `[workspace.package]` → exit 1 | pass |
| AC 9 | `docs/release.md` exists, linked from README | reviewer reading (docs) | pass |
| §8 re-run (F2) | `scripts/tests/release-publish.test.mjs` (stub `gh` on `PATH`, records argv; `gh release view --json assets` answers from a test table) | release absent → `gh release create v1.2.3 <3 files> --title v1.2.3 --notes-file …` once, no `upload`; release with all 3 assets → exit 1 `release v1.2.3 already published; delete it to rebuild`, no `create`, no `upload` (recorded calls = the one `view`); release with 1 asset (one zip) and with 2 → `gh release upload v1.2.3 <3 files> --clobber` once, no `create`; release with the 3 names plus a test-defined extra `ocui-test.txt` → exit 1 (all 3 present → refused); `gh` failing → exit 1, nothing after it called | pass |
| §8 re-run (cask) / first release | `scripts/tests/release-tap.test.mjs` (bare repo as the tap, `main` with only `README.md`) | first run: creates `Casks/openconnect-ui.rb`, one commit `openconnect-ui 1.2.3`, pushed; second identical run → `tap-push: unchanged`, exit 0, remote `main` unchanged | pass |
| §8 conflict | `release-tap.test.mjs` | remote moved (another file) before push → one rebase, push ok, remote has both commits; a `pre-receive` hook that always rejects → exactly 2 push attempts (hook counter), exit 1; upstream edited `Casks/openconnect-ui.rb` differently → rebase conflict → `git rebase --abort`, exit 1, remote unchanged | pass |
| §13 concurrency | `release-tap.test.mjs::overlapping_pushes` + G2 structure | two `tap-push.sh` runs against one bare repo truly overlap: run A's push is held in a `pre-receive` hook until a marker file appears; run B pushes and completes and the test then writes the marker; A's ref update fails (stale old value), A rebases once and pushes; the remote ends with both commits, linear. G2 requires `jobs.tap.concurrency` = `{group: homebrew-tap, cancel-in-progress: false}` (refusal row: `cancel-in-progress: true`) | pass |
| §13 not on main | `release-tag.test.mjs` row `v1.2.3` on `side` | exit 1 `is not on origin/main` | pass |
| G7 | `release-tag.test.mjs` `newest` rows | tags `v0.2.0`, `v0.1.9`, `vbad` present: `newest --ref refs/tags/v0.2.0` exit 0; `v0.1.9` → exit 1 with the G7 line; equal re-run of the newest → exit 0 | pass |
| §8b / §13 hostile | covered by the AC 5 / AC 6 rows above | — | pass |
| §13 (state, event) | — | N/A — no state machine | N/A — no state machine (task doc §13) |
| §13 secret-holding types | — | N/A — no secret type in code; the token lives only in Actions | N/A — none in code (task doc §13) |
| §9b 028 release-adhoc | existing `release_check.rs` / `bundle_check.rs` suites for the changed files, run unchanged except the rows above | green | pass |
| §9b 031 bundle-openconnect | unchanged script; CI `build` exercises it on both runners | — | N/A — CI on the first tag (`build` runs it on both runners); script unchanged |
| §9b 029 uninstall script | AC 7 / G6 rows | — | pass |
| Invariant: No secrets in code | `make security` (gitleaks) | exit 0 | pass |
| Invariant: Validate at the boundary | G1, G3, G4, G5 rows (each input parsed, unknown refused) | — | pass |
| Invariant: Helper command set | N/A — no Helper command changes | — | N/A — no Helper command or message added |
| Claims | `node scripts/claims-scan.mjs`, each line cleared in the impl log | — | pass |

## Threat & Probe Matrix

| # | Probe (test first) | Expected |
| --- | --- | --- |
| T1 | A pull request (or a fork) changes `release.yml` to add `pull_request` | G2 in `verify` of that change's own run never runs (no trigger); the repo tests refuse it; the developer reviews `dev → main` |
| T2 | A forked repo pushes a `v*` tag | `verify` has `if: github.repository == 'ofsazib/openconnect-ui'`: skipped, so every job after it is skipped; no secret exists in a fork |
| T3 | Expression injection via a tag name (`v1.2.3$(id)`) | the tag fails `parseVersion` in G1 (exit 1) before any build; no `run:` holds `${{` (G2), the ref reaches scripts only through `env` |
| T4 | `TAP_TOKEN` reaching `build` (runs Homebrew formulae and `cargo` build scripts: third-party code) | G2 allows the secret at one path in `tap` only |
| T5 | Token in a log or artifact | GitHub masks it; `scan` checks every finished job's log and every artifact for token shapes (AC 6) |
| T6 | Root `uninstall.sh` running a planted `launchctl` through brew's `sudo -E` `PATH` | G6 `env -i`; test plants one |
| T7 | Re-run of a published tag (newest or older) | `publish` refuses a release that already holds its 3 assets (exit 1): the hashes a cask pins never change; an older tag never moves the cask down (G7) |
| T8 | Two tags pushed close together | `tap` jobs serialised by `homebrew-tap` concurrency; a push race resolved by one rebase (overlap test) |
| T9 | Build of one arch fails | `cask`, `publish`, `install-test`, `tap` skipped (needs); nothing published |
| T10 | A bundled file built for a newer macOS than the plist says | check-bundle (plist ≠ computed) and item 15 fail the build |
| T11 | Install test fails after the release is published | `tap` skipped: users don't get the cask; the GitHub release stays (Known limit 5; `docs/release.md` says how to remove it) |
| T12 | First release: tap has no `Casks/` | `tap-push.sh` creates `Casks/` (test row) |

### State matrix (security_sensitive): event × job → what runs

| Event | verify | build | cask | publish | install-test | tap | scan |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `v1.2.3` tag on `main`, version 1.2.3, repo `ofsazib/openconnect-ui` | runs | runs | runs | writes release | runs | writes cask (if newest) | runs |
| same, a build leg fails | ok | fails | skipped | skipped | skipped | skipped | runs (always) |
| bad tag shape / version mismatch / off-main commit | fails | skipped | skipped | skipped | skipped | skipped | runs |
| tag in a fork | skipped (`if`) | skipped | skipped | skipped | skipped | skipped | runs, reads only that fork's run |
| pull request, branch push, dispatch, schedule | no run (no trigger; G2) | — | — | — | — | — | — |
| re-run of a published tag (release holds all 3 assets) | runs | runs | runs | fails (already published), nothing written | skipped | skipped | runs |
| older tag whose release is incomplete (`v0.1.9` after `v0.2.0`) | runs | runs | runs | completes its own release | runs | fails G7, cask unchanged | runs |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `.github/workflows/check.yml` | a workflow with a token | yes: G2 lints every workflow file (no `secrets` / `github.token` strings, no `write`) | AC 6 row (`secrets` in `check.yml`) |
| `make release` (Developer ID path) | builds and checks a release | yes: it uses the same `check-bundle.sh` / item 15, so the minos rule and `RELEASE_ARCH` apply; not used by CI (ADR 0013) | AC 8 rows run in both modes where the stubs allow (`check_release_release_mode` unchanged) |
| `make bundle` / `make perf` (local universal build) | writes `LSMinimumSystemVersion` | yes: same `required_min_macos`; on the dev Mac (macOS 26 bottles) the local bundle now says 26.0 | Known limit 3; Doc fixes D4 |
| 029 Settings → Helper → Remove… | runs the same `uninstall.sh` as root | yes: G6 applies; its environment was already `PATH` only | G6 row |
| `make helper-uninstall` | runs `helper-install.sh uninstall` directly under `sudo` (developer only) | not changed (not on the cask path; `sudo`'s own `env_reset` applies without `-E`) | none needed |
| 029.01 `installed-by.toml` | a Helper-side file `uninstall.sh` should remove | not merged (no such file in `dev`): nothing to remove yet | Known limit 7 |
| GitHub release assets made by hand | the release for a tag | `publish` refuses a release holding its 3 names, clobbers only a partial one; any other asset makes `verify` fail | AC 2 extra-file row |

## Outbound order

1. Every value is parsed before the first external write: tag and version (G1, `verify`); zips
   checked (AC 1) and hashed (`build`); `SHA256SUMS` recomputed and compared, cask rendered (G3)
   and audited (`cask`) — all before `publish`, the first job with write access.
2. `publish` writes the release; then `install-test`; only then `tap` (the second and last
   external write).
3. Provider errors and outcomes:

| Call | Error | Outcome | Row |
| --- | --- | --- | --- |
| `gh release view` | not found | create path | §8 re-run row |
| `gh release view` | found with all 3 assets | exit 1 `already published`, zero writes | §8 re-run row (all 3) |
| `gh release view` | found with 0–2 assets | upload the 3 with `--clobber` | §8 re-run row (1, 2 assets) |
| `gh release create` / `upload` | any non-zero | job fails, `install-test` and `tap` skipped; a re-run completes a partial release | §8 re-run row (`gh` failing) |
| `gh release download` (verify) | missing / extra asset | job fails (G5) | AC 2 rows |
| `git push` (tap) | non-fast-forward | one `pull --rebase`, one more push, else exit 1 | §8 conflict rows |
| `git push` (tap) | rejected by the server (hook, auth) | same path: 2 attempts, exit 1 | §8 conflict row (always-reject) |
| `git pull --rebase` | conflict on the cask | `rebase --abort`, exit 1, remote unchanged | §8 conflict row |
| job logs / artifacts API (`scan`) | API error | `scan` fails (a check that can't run is not a pass) | release-scan row (missing dir → exit 2) |

4. No job waits or requeues; each job has `timeout-minutes` (verify 15, build 120, cask 30, publish
   15, install-test 45, tap 15, scan 15).

## Known limits

1. Runner labels `macos-14` (arm64, oldest Apple Silicon) and `macos-15-intel` (the only Intel
   image) are unverified constants for December 2026: GitHub retires images; a retired label fails
   the `build` job (nothing published). Fix: change the label in `release.yml`.
2. Homebrew has no x86_64 bottles for most of openconnect's tree (P1): the Intel build compiles
   them from source (slow; may break when Homebrew stops building on Intel). The Intel release
   lasts as long as Homebrew builds there.
3. The minimum macOS comes from the runner (P1): expected Apple Silicon 14.0 (Sonoma), Intel 15.0
   (Sequoia), not 13. The local universal `make bundle` on the dev Mac says 26.0. The exact values
   are checked only when the first tag builds.
4. `brew upgrade` runs the uninstall script (P3): the Helper is removed and the upgraded app asks
   for the administrator password on its next launch to install it again; a Tunnel up during
   `brew upgrade` stops, and the kill switch's pf rules and state file are removed, so traffic is
   not blocked until the upgraded app reinstalls the Helper and the user turns the kill switch on
   again (or the Agent re-applies it on its next Connect).
5. `install-test` runs after `publish` (it needs the real download URLs): a failure leaves a GitHub
   release with no cask update; `docs/release.md` says to delete that release and tag a fix.
   Re-running a tag whose release holds all 3 assets fails at `publish` by design (F2); to rebuild
   the same version, delete the release first (`docs/release.md`). GitHub's "Re-run failed jobs"
   after an `install-test` failure keeps the finished `publish` and does not hit that refusal.
6. GitHub keeps one running and one pending run per concurrency group: a third tag pushed while
   two are queued cancels the pending one (re-run it). G7 reads the tags fetched at the `tap`
   job's start.
7. 029.01's `installed-by.toml` is not merged; the uninstall removes it once 029.01 adds it to
   `helper-install.sh uninstall`.
8. The `quit` stanza needs the Agent to handle the AppleScript quit event; checked only by
   `install-test` (AC 7 "no running Agent").
9. `brew audit --cask --strict` audits that apply only to some taps (signing, notarization) are
   checked only in CI; a failure there stops the release before `publish`.
10. The workflow lint needs `/usr/bin/ruby` (Psych); present on macOS 26 and the runners, but Apple
    may remove it: the lint then exits 1 (refuses), it never passes without parsing.
11. `scan` cannot read its own log (still running); it has no token.
12. Homebrew `zap trash:` moves the listed paths to the Trash; the Keychain loop deletes at most
    500 items.

## Doc fixes

Applied in the build commits, except rows marked _orchestrator_ (task doc, spec) or _human_.

| file:line | old | new |
| --- | --- | --- |
| D1 `docs/03-backlog/tasks/p03-hardening-release/034-…md` §2 (_orchestrator_) | "`check-release` treats that warning as an **error** in CI" | "`check-release` treats a bundled `minos` above `LSMinimumSystemVersion` as an error in every mode (and `bundle.sh` sets the plist to the highest bundled `minos`)" |
| D2 same doc §8 _Known limits_ (_orchestrator_) | 3 items | append the plan's _Known limits_ 1–12 verbatim as §8 Known limits 4–15 (plan n → doc n+3), and inside them change `(P1)` / `(P3)` to `(task 034 plan P1)` / `(task 034 plan P3)` and drop `(F2)` |
| D3 same doc §2 last bullet (_orchestrator_) | "Creating the `ofsazib/homebrew-tap` repository and the `TAP_TOKEN` secret are the developer's steps, listed in the PR's human section." | "The developer created the `ofsazib/homebrew-tap` repository and the `TAP_TOKEN` secret on 2026-12-01; the PR's human section records them as done." |
| D4 `docs/01-technical-specs/07-coding-standards/app.md:181` | "the deployment target is macOS 13.0 (`.cargo/config.toml` `[env]`, Info.plist `LSMinimumSystemVersion`) and `check-bundle.sh` checks … that the archs are exactly `x86_64 arm64` and each slice has one `LC_BUILD_VERSION` with `minos 13.0`" | "the Rust binaries' deployment target is macOS 13.0 (`.cargo/config.toml` `[env]`); `LSMinimumSystemVersion` is the highest of 13.0 and every `minos` under `Contents/Helpers/openconnect/` (`lib.sh required_min_macos`, task 034); `RELEASE_ARCH=arm64|x86_64` builds a one-architecture app; `check-bundle.sh` checks … that the archs are exactly `release_archs` (`x86_64 arm64` when `RELEASE_ARCH` is unset) and each Rust slice has one `LC_BUILD_VERSION` with `minos 13.0`, and that `LSMinimumSystemVersion` equals `required_min_macos`" + a sentence on the release workflow and `docs/release.md` |
| D5 `app.md:181` (same paragraph) | "`check-release.sh` item 15 checks the bundled tree" | "… checks the bundled tree; a bundled `minos` above `LSMinimumSystemVersion` fails it (task 034)" |
| D6 `app.md` _Layout_ `packaging/` and `scripts/` lines | lists | add `homebrew/openconnect-ui.rb.in`, `release-zip.sh`, `check-zip.sh`; `scripts/release/`, `scripts/bump-version.sh` |
| D7 `README.md:179` | "universal (arm64 + x86_64), macOS 13+, ad-hoc signed" | "universal (arm64 + x86_64; `RELEASE_ARCH=arm64` or `x86_64` for one), ad-hoc signed; its minimum macOS is the bundled openconnect's (see _Supported Macs_)" |
| D8 `README.md:215` | "The app runs on macOS 13 or later, on Apple Silicon and Intel, from one universal bundle:" | "Releases are one app per architecture (Homebrew, below); the Rust binaries target macOS 13.0, and the app's minimum is the highest `minos` of the bundled openconnect: the cask states it per architecture (expected macOS 14 on Apple Silicon and 15 on Intel; the first release build sets the actual values; spec A4). `make bundle` builds one universal bundle:" |
| D9 `README.md` new section _Install with Homebrew_ (after _Host needs_) | — | install, upgrade (Known limit 4), uninstall, `--zap`, first-launch Helper prompt, manual zip + "Open Anyway", unidentified developer, link to `docs/release.md` |
| D10 `packaging/bundle.sh` header | "Info.plist … " (no minimum) / `plutil -insert LSMinimumSystemVersion -string 13.0` | header names `required_min_macos` and `RELEASE_ARCH` |
| D11 `packaging/check-bundle.sh` header | "LSMinimumSystemVersion is the string 13.0" / "its archs are exactly x86_64 and arm64" / "except the files under Contents/Helpers/openconnect/" | "LSMinimumSystemVersion is the string `required_min_macos`" / "exactly `release_archs`" / "except, when `RELEASE_ARCH` is unset, the files under …" |
| D12 `packaging/check-release.sh:41` and `packaging/lib.sh:283-285` | "Warnings, not failures: archs differ from the Agent's; a minos above LSMinimumSystemVersion." | "A minos above LSMinimumSystemVersion fails (task 034). Warning, not failure: archs differ from the Agent's (a universal bundle; with RELEASE_ARCH set check-bundle.sh fails it)." |
| D13 `Makefile` `bundle:` help | "Info.plist with LSUIElement and LSMinimumSystemVersion 13.0 … joined with lipo into universal binaries" | "… LSMinimumSystemVersion = the bundled openconnect's highest minos (at least 13.0) … universal, or one arch with RELEASE_ARCH=arm64\|x86_64" |
| D14 `packaging/app-helper-uninstall.sh` header | "execs the bundled helper-install.sh beside it with `uninstall --bundle-id <id>`" | "… under `env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin` (task 034: Homebrew runs it with `sudo -E`)" |
| D15 `docs/00-requirements/03-requirements/requirements.md:106` + _Change log_ (register change path, after spec A4) | "Runs on macOS 13+, Apple Silicon and Intel; single user on their own Mac" | "Runs on macOS 13+ (the Rust binaries); a release's minimum is the highest minos of its bundled openconnect (cask `depends_on macos`, per architecture), Apple Silicon and Intel; single user on their own Mac" + change-log row `2026-12-01 \| NFR-PLAT-001 \| Changed: a release's minimum macOS follows the bundled openconnect's highest minos, stated per architecture in the cask \| spec A4 \| 034` |
| D16 `docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md:9` + _Amendments to v1_ row A4, `docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md:44` | "macOS 13+" | done (a24518f): amendment A4 approved by the developer 2026-12-01; line 9 and tech spec line 44 cite A4 |
| D17 `crates/agent/src/platform/{macos.rs:35,100,125,163, instance.rs:88, login_item.rs:26}` comments "the app supports macOS 13" | — | none: the Rust binaries still target 13.0 and the comments explain an API-availability `allow`; left as is (recorded so the reviewer sees it was checked) |
| D22 `docs/03-backlog/tasks/p03-hardening-release/034-…md` §8 first bullet (_orchestrator_) | "Re-running a tag's workflow → the release is updated, not duplicated; the cask commit is idempotent." | "Re-running a tag's workflow → a release that already holds its two zips and `SHA256SUMS` is refused (delete it to rebuild: a live cask pins those hashes); a release missing any of them is completed; never duplicated; the cask commit is idempotent." |
| D24 `docs/03-backlog/tasks/p03-hardening-release/034-…md` §13 AC 8 line (_orchestrator_, plan review W1) | "- [ ] AC 8: a fixture binary with a higher `minos` makes `check-release` fail in CI mode." | "- [ ] AC 8: a fixture binary with a higher `minos` makes `check-release` fail (in every mode, so in CI too)." |
| D25 same doc §4c OS states (_orchestrator_, plan review W4) | "- OS states: `brew upgrade` while the app runs → the cask's `quit` stanza stops it; the next launch updates the Helper (029)." | "- OS states: `brew upgrade` while the app runs → the cask's `quit` stanza stops it and the uninstall script removes the Helper (with the kill switch's pf rules); the next launch installs the Helper again through the administrator prompt (029; Known limit 7)." |
| D18 task doc line 41 (cask `depends_on`) (_orchestrator_, F4) | "`depends_on macos: \">= :ventura\"`" | done (ac9631d) |
| D19 task doc line 100 §5 NFR-PLAT-001 (_orchestrator_, F4) | "macOS 13+" | done (ac9631d): cites spec A4 |
| D20 task doc line 197 §14 (_orchestrator_, F4) | "macOS 13+, Apple Silicon and Intel" | done (ac9631d): cites A4 |
| D21 task doc §13 AC 6 line (_orchestrator_, F4) | "logs scanned for the token value in CI" | done (ac9631d): token shapes, the scan job has no token |
| D23 `docs/release.md` (new, F2) | — | a "Rebuilding a published version" step: delete the release (and revert the tap's cask commit if it moved) before re-running; `publish` refuses otherwise |

## Step-by-Step Instructions

Checkpoint commit after each green slice (`chore(checkpoint): <rows> (task 034)`).

1. **Semver lib + bump (AC 9).** `scripts/lib/semver.mjs`; `scripts/release/bump-version.mjs`;
   `scripts/bump-version.sh` (0755, `exec node …`); test `scripts/tests/release-bump.test.mjs`
   (red first). `CHANGELOG.md`.
2. **Tag check (AC 5, G1, G7).** `scripts/release/tag-check.mjs` (`check` default, `newest`
   subcommand; `--ref`, `--main`, `--manifest-dir` only for the workspace location, default cwd);
   test `release-tag.test.mjs` with temp repos.
3. **lib.sh + check-bundle + bundle + check-release (AC 1, AC 8, G4).** `release_archs`,
   `required_min_macos` in `lib.sh`; `check-bundle.sh` sources `lib.sh`; `bundle.sh` thin copy +
   computed plist minimum; item 15 minos → `fail`; Makefile `RELEASE_ARCH`. Tests:
   `bundle_check.rs` new rows, `release_check.rs` item 15 change + `required_min_macos` rows.
   Fixture support (`support/packaging.rs`): `bundle()` takes the plist minimum and the
   Mach-O kind for agent/helper/ocui/openconnect (an `Arch` parameter), fixture helper compiled
   per arch.
4. **Zip (AC 1).** `packaging/release-zip.sh <app>` (RELEASE_ARCH required; arch = agent's
   `lipo -archs` must equal it; `ditto -c -k --keepParent`; `.sha256` = `shasum -a 256` line;
   output dir `target/release/dist/`; prints `release-zip: <zip>`); `packaging/check-zip.sh <zip>
   <arch> <version>`; tests in `release_check.rs`.
5. **Assets + publish (AC 2, §8).** `scripts/release/assets.mjs` (`sums`, `verify`);
   `scripts/release/publish.sh <tag> <dir>`; tests `release-assets.test.mjs`,
   `release-publish.test.mjs` (stub `gh`).
6. **Cask (AC 3, AC 8, G3).** `packaging/homebrew/openconnect-ui.rb.in`;
   `scripts/release/render-cask.mjs --version --sha-arm64 --sha-x86_64 --min-arm64 --min-x86_64
   --template --out`; test `release-cask.test.mjs` (goldens). Local hand check: `brew style` on a
   rendered sample in a scratch local tap (logged in _Commands run_; not a gate).
7. **Tap push (§8, §13 concurrency, first release).** `scripts/release/tap-push.sh <tap dir>
   <cask file> <version>`; test `release-tap.test.mjs` (bare repos, hooks, overlap).
8. **Log scan (AC 6).** `scripts/release/scan-logs.mjs <dir>`; test `release-scan.test.mjs`.
9. **Uninstall env (G6).** `packaging/app-helper-uninstall.sh`; tests in
   `crates/helper/tests/install_script.rs`.
10. **Install test script (AC 4, AC 7).** `scripts/release/install-test.sh <cask file>` (CI only;
    `bash -n` + shellcheck-free style; refuses to run unless `CI=true` and `GITHUB_ACTIONS=true`,
    exit 2, so it never touches a developer's `/Applications`); unit row: that refusal.
11. **Workflow + lint (AC 5, AC 6, §8b).** `.github/workflows/release.yml`;
    `scripts/release/workflow-lint.mjs`; test `release-workflow.test.mjs` (real file passes; one
    edited copy per refused shape; a construct defined in the test — job `ocui-test-job`, action
    `ocui-test/evil` — refused). `workflow-lint.mjs <dir>` takes the workflows directory, lists it
    with `readdir` + `lstat` and refuses every entry that is not a regular `*.yml` / `*.yaml` file
    (F3 rows: `evil.yaml`, `ocui-test.yml.bak`, `sub/`, symlink `link.yml`).
5b. **Publish refusal (F2).** In step 5, `publish.sh` reads `gh release view <tag> --json assets`
    (parsed with `node -e` / `JSON.parse`) before any upload: all 3 names → exit 1; 0–2 → upload with
    `--clobber`; absent → `create`. `docs/release.md` gets "Rebuilding a published version: delete
    the GitHub release (and, if the tap already moved, revert the tap's cask commit), then re-run".
12. **Docs.** `docs/release.md`, README (D7–D9), `app.md` (D4–D6), headers (D10–D14), register
    (D15).
13. **Final runs (quick).** `make tools-up`; one `make x CMD="cargo fmt --all --check && cargo
    clippy -p agent -p helper --all-targets --all-features --locked -- -D warnings && cargo nextest
    run -p agent --test bundle_check --test release_check -p helper --test install_script && node
    --test scripts/tests/release-*.test.mjs"` on a clean tree at the last code commit; `make
    security`; `node scripts/claims-scan.mjs`; `node scripts/merge-recheck.mjs --pre-review` first.

## Self-review

Redone in full after plan review round 1 (F1–F5).

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G7 each have invariant, threat line, closed allow-list, default-branch refusal with exit code and text; G2 now closes its input set (directory entries: regular `*.yml` / `*.yaml` only; others refused with `not a known workflow file`); G6's "doesn't" names its reliance on sudo's `env_delete`; §8b's four refused shapes map to G2 (triggers, token), G1 (semver, version) |
| 2 Kinds | pass | closed lists: `RELEASE_ARCH` {``, arm64, x86_64}; minimum table {13.0, 14.0, 15.0, 26.0}; asset names (3); publish's release states {absent, 0–2 assets, all 3}; workflow directory entries {regular `.yml`, regular `.yaml`} (subdirectory, symlink, other extension, fifo → refused); workflow top keys, job names (7), job keys, step keys, actions (3); token shapes (6 prefixes); unlisted → refused. Searched `grep -n 'minos\|LSMinimum' packaging/*.sh` (bundle.sh:59, check-bundle.sh:49-50, lib.sh:270-336); GitHub runs `.yml` and `.yaml` (F3) — both in the list |
| 3 Locks | N/A — no lock; the only serialisation is the `homebrew-tap` concurrency group and git's ref update (tested by the overlap row) | — |
| 4 Tests | pass | every AC (1–9), §8 (re-run in its three release states, conflict), §8b (incl. F3's four entry shapes), §9b (028, 029, 031), §13 line (incl. concurrency, not-on-main, N/A lines) has a row; CI-only rows named as such with their local script tests |
| 5 Known limits | pass | 12 limits; 4 now names the kill switch's pf rules and state file on `brew upgrade` (F5); 5 names the published-tag re-run refusal and how to rebuild (F2); each unverified constant (runner labels, bottle availability, Homebrew audit set, `/usr/bin/ruby`, the expected 14 / 15 minimums) listed; D2 copies them to §8 |
| 6 Siblings | pass | `grep -rn 'uninstall.sh' crates packaging` (029 Settings path, FakeApp tests), `grep -rn 'LSMinimumSystemVersion' packaging crates/agent/tests`, `ls -la .github/workflows` (check.yml only; a future `.yaml` is linted, F3); release assets made by hand row updated for F2 |
| 7 Doc fixes | pass | `grep -rn 'macOS 13\|ventura\|Ventura\|13+' docs/00-requirements docs/01-technical-specs README.md packaging Makefile docs/03-backlog/tasks/p03-hardening-release/034-*.md crates/*/src` → D4, D7, D8 (14 / 15 marked expected), D15 (source spec A4), D16 (done a24518f), D17, D18–D21 (done ac9631d); `grep -n 'release is updated' 034 doc` → D22; `grep -n 'Warnings, not failures' packaging` → D12; `grep -n "developer.s steps" 034 doc` → D3; `grep -n 'LSMinimumSystemVersion 13.0' Makefile` → D13 |
| 8 Outbound order | pass | all parsing and rendering in `verify` / `build` / `cask` before `publish`; `publish` reads the release's asset list before its first write and refuses a complete release (zero writes); error table has rows for absent / partial / complete releases |
| 9 Stale text | pass | no open decision (A4 approved, D16 done); round 1 plan fix; T7 and the state matrix no longer say "replaced"; JS/bash/Rust test idioms only where those files live |

## Plan fix

Plan review round 1 (`034-log-rev-r1-plan.md`).

| finding | what changed |
| --- | --- |
| F1 | D15 cites `spec A4` and uses the reviewer's row text; D16 → done (a24518f); D8 marks 14 / 15 "expected; set by the first release build (Known limit 3)" |
| F2 | option (a): `publish` refuses a release that already holds all 3 assets (exit 1, zero writes), completes a partial one with `--clobber`, creates an absent one; §8 re-run test row rewritten (absent / 1 / 2 / all 3 / all 3 + extra / `gh` failing); T7, state matrix, Siblings, Outbound order rows updated; Known limit 5 extended; step 5b; Doc fixes D22 (task doc §8) and D23 (`docs/release.md`) |
| F3 | G2 lists `.github/workflows/` with `readdir` + `lstat`; regular `*.yml` and `*.yaml` are parsed; any other entry (another extension, a subdirectory, a symlink, a fifo) → exit 1 `workflow-lint: <name>: not a known workflow file`; `verify` passes the directory; test row "AC 6 / §8b workflow files (F3)" with `evil.yaml`, `ocui-test.yml.bak`, `sub/`, symlink `link.yml`; step 11 |
| F4 | applied by the orchestrator (ac9631d); recorded as D18–D21 |
| F5 | applied by the orchestrator (Known limit 4) |
| note (G6) | G6's "doesn't" now says it relies on sudo's `env_delete` for `BASH_ENV` / `SHELLOPTS` |

## Fix Round 2

Review round 1 (`034-log-rev-r1.md`, `034-log-rev-r1-sec.md`), `size: full`, `approach: change`. Both findings are the same two guard bypasses; both `needs permanent test`.

### Approach picks

| finding | guard | pick | why |
| --- | --- | --- | --- |
| F1 | G6 | **safe by construction** | the wrapper does no `PATH` lookup at all before the `exec`: its first statement replaces `PATH`, `dirname` is replaced by `${BASH_SOURCE[0]%/*}`, every other program is absolute; `#!/bin/bash -p` removes `BASH_ENV` / `SHELLOPTS` / exported functions when run as a program |
| F2 | G2 | **closed list plus stated limits** | the word regex `TOKEN_WORD` is deleted (not extended); each `${{ … }}` and each `if` value is tokenized and checked against a closed grammar whose every default branch refuses |

### F2: the expression grammar (`scripts/release/workflow-lint.mjs`)

| piece | closed list | default branch (refuses) |
| --- | --- | --- |
| `expressionsOf` | `${{` … the first `}}` outside a `'…'` string | no `}}` → `an unterminated ${{` |
| `tokenize` | whitespace; `'…'` strings (`''` escape); numbers (decimal, `0x`); names `[A-Za-z_][A-Za-z0-9_-]*`; `OPERATORS` = `== != <= >= && \|\| < > ! . ( ) ,` | any other character (`[`, `]`, `*`, `"`, `~`, `-` …) → `'<c>' is not part of the allowed grammar` |
| `checkExpression`, a name after `.` | any (a property of the value before it) | — (its owner was checked) |
| a name followed by `(` | `FUNCTIONS` (lower-cased) | `function <name>() is not allowed` (`toJSON`, `fromJSON` …) |
| any other leading name | `LITERALS` {true, false, null}, `CONTEXTS` {github, matrix, needs, steps} | `context <name> is not allowed` (`secrets`, `env`, `vars`, `inputs`, `runner`, `job`, `jobs`, `strategy` …) |
| `github` | exactly `.` then a name in `GITHUB_FIELDS` {ref, ref_name, repository, run_number, run_id, sha} | `github must be read as github.<field>` (bare, `(github)`, `toJSON(github)` is caught earlier by the function rule); a field outside the list → `github.<field> is not allowed here` (`token`, `event` …) |
| keys | — | a key holding `${{` or named `secrets` (any case) → `a key holding an expression or named secrets` |
| token sites | release.yml only: the two exact strings at the two paths (unchanged) | any other value there is parsed, so `${{ github.TOKEN }}` at `jobs.publish.env.GH_TOKEN` is refused |

Stated limits (in the lint's header): text that names `github.token` or `secrets` outside `${{ }}` and outside an `if` is not an expression and passes (round 1 refused it; it reads nothing); a property chain after an allowed context (`needs.x.outputs.y`, `steps.x.outputs.y`) is not checked further (those values are set by linted `outputs:` or by scripts, never by a context holding a token); GitHub's implicit token (the default `token` input of `actions/checkout`) is GitHub's design, bounded by each job's linted `permissions`.

### F1: the wrappers (`packaging/app-helper-uninstall.sh`, sibling `packaging/app-helper-install.sh`)

```bash
PATH=/usr/bin:/bin:/usr/sbin:/sbin          # first statement
SRC=${BASH_SOURCE[0]}
case $SRC in */*) DIR=${SRC%/*}; DIR=${DIR:-/} ;; *) DIR=. ;; esac
case $DIR in /*) ;; *) DIR=./$DIR ;; esac   # CDPATH never applies
HERE=$(cd -P -- "$DIR" && pwd -P)
```

`uninstall.sh`'s shebang becomes `#!/bin/bash -p`. Builtins used before the `exec`: `set`, `[`, `echo`, `exit`, `cd`, `pwd`, `case`; programs: `/usr/bin/plutil`, `/usr/bin/env`, `/bin/bash` (absolute).

### Test Table (fix round 2)

| source | test | red / green assertion | status |
| --- | --- | --- | --- |
| F1 (needs permanent test) | `crates/helper/tests/install_script.rs::wrappers_run_no_program_from_the_callers_path` | every name in `/usr/bin`, `/bin`, `/usr/sbin`, `/sbin` plus `ocui-test-tool` is a stub first on `PATH` that logs its name; `uninstall.sh` as `/bin/bash <script>` and as a program, `install.sh` as `/bin/bash <script>`, then `uninstall.sh` from a relative path with no slash and from `OpenConnect UI.app/Contents/Resources/helper/uninstall.sh` with `CDPATH` pointing at a same-named decoy app: exit 0, exact argv, `ran.log` absent, child `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, the decoy records nothing. Red on the round-1 wrapper: `a planted program ran: dirname`; red without the `./` prefix (CDPATH) | pass |
| F1 sibling (shell startup) | `install_script.rs::uninstall_wrapper_as_a_program_ignores_shell_startup_variables` | run as a program with `BASH_ENV` (touches a marker), `SHELLOPTS=xtrace`, `BASH_FUNC_cd%%` (touches a marker): exit 0, argv exact, no marker, no `+` trace line; the other side: as `/bin/bash <script>` the same `BASH_ENV` runs (marker exists). Red on the round-1 shebang | pass |
| F1 (existing) | `uninstall_wrapper_clears_the_environment`, `wrappers_forward_exact_arguments`, `wrappers_refuse_outside_an_app` | unchanged assertions | pass |
| F2 (needs permanent test) | `scripts/tests/release-workflow.test.mjs` `refused (<site>): <shape>` | 31 shapes × 4 sites (release.yml `build` env, `tap` step env, `build` matrix row; check.yml step env): exit 1, empty stdout, stderr holds `<file>: <path>: expression refused: <reason>`. Shapes: `github.token`, `github.TOKEN`, `${{github.token}}` (no spaces), `GitHub.Token`, `github . token`, `github .token`, `github.token.x`, `(github).token`, `github['token']`, `github["token"]`, `github[format('{0}{1}', 'tok', 'en')]`, bare `github`, `toJSON(github)`, `ToJson(github)`, `fromJSON(toJSON(github)).token`, `format('{0}', github.token)`, `github.event`, `github.*`, `secrets.TAP_TOKEN`, `SeCrEtS.TAP_TOKEN`, `secrets['TAP_TOKEN']`, `toJSON(secrets)`, `env.GH_TOKEN`, a second expression in one string, `'}}'` inside a string then `github.token`, two unterminated forms, and the test-defined `ocuiTestContext.x`, `ocuiTestFn(1)`, `github.ocui_test_field`, `1 ~ 2` | pass |
| F2 other side | `allowed (<site>): <shape>` | 10 shapes × 4 sites pass (exit 0): `github.ref`, `GITHUB.REF_NAME`, two expressions in one string, `format` over allowed fields, `contains(...) && !cancelled()`, the literal `'github.token'`, `'it''s }}'`, plain text naming `github.token` / `secrets`, `needs.verify.outputs.version`, `1 == 0x1` | pass |
| F2 `if` | `refused: a bare if reading the token / dumping github in check.yml`, `allowed: a bare if on github.ref` | a step `if:` without `${{` is parsed whole | pass |
| F2 sites stay exact | `refused: github.TOKEN at the publish GH_TOKEN site` | exit 1, `jobs.publish.env.GH_TOKEN: expression refused: github.TOKEN is not allowed here` | pass |
| F2 keys | `refused: an expression key / secrets: inherit / SECRETS key in check.yml` | exit 1, `a key holding an expression or named secrets` | pass |
| round-1 token rows | the 8 rows of `REFUSED` / `OTHER` that expected `a string naming a token` | now expect `expression refused` | pass |

### Threat & Probe Matrix (fix round 2)

| # | probe | expected |
| --- | --- | --- |
| R1 | reviewer P1 probe (planted `dirname`) | covered by the F1 test; no planted program runs |
| R2 | reviewer P2 shapes in `jobs.build.env`, a `tap` step env, a matrix row, check.yml | each refused (F2 test table) |
| R3 | GitHub reads names case-insensitively | names lower-cased before every list check (`GitHub.Token`, `ToJson`, `SeCrEtS` rows) |
| R4 | `}}` inside a string literal hides a second expression | `expressionsOf` skips `'…'`; row `'}}'` then `github.token` refused |
| R5 | relative invocation and `CDPATH` | test rows; `./` prefix |

### Class sweep (fix round 2)

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F1 | a privileged script runs a program found through the caller's environment | `packaging/app-helper-uninstall.sh` (fixed), `packaging/app-helper-install.sh` (same `dirname`; run by the Agent with `PATH` only, fixed anyway), `packaging/helper-install.sh` (runs under the wrappers' `PATH` / `env -i`), the cask's `zap` (`/bin/sh` absolute, runs as the user), `postflight` (`/usr/bin/xattr`, user) | both wrappers in the parametrized test |
| F2 | a token context reached by an expression form the lint does not parse | every string and key of every workflow file, `if` values without `${{` | the 4-site × 31-shape table |

### Step-by-step (done)

1. `workflow-lint.mjs`: delete `TOKEN_WORD`; add `CONTEXTS`, `GITHUB_FIELDS`, `FUNCTIONS`, `LITERALS`, `OPERATORS`, `tokenize`, `checkExpression`, `expressionsOf`, `checkExpressions` (replaces `checkTokens`); header rewritten.
2. `release-workflow.test.mjs`: old fragments → `expression refused`; append the site × shape tables, the `if`, site and key rows.
3. Both wrappers: the five lines above; `uninstall.sh` shebang `-p`; headers.
4. `install_script.rs`: `FakeApp::exec_env`, `FakeApp::expected_argv`, `plant_every_program`, the two tests.
5. `release.yml` header line 4 narrowed to the parsed grammar.
