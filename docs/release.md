# Releasing OpenConnect UI

A release is a `v<X.Y.Z>` tag on `main`. The tag starts `.github/workflows/release.yml`, which
builds one ad-hoc signed app per architecture, publishes a GitHub release and updates the cask in
[`ofsazib/homebrew-tap`](https://github.com/ofsazib/homebrew-tap) (task 034, ADR 0013). The same
workflow runs as a dry run on any branch (`gh workflow run release.yml --ref <branch>`, task
034.04): it builds both apps, renders and audits the cask and install-tests both zips, and
publishes nothing. Users get it
with `brew install --cask ofsazib/tap/openconnect-ui` and `brew upgrade` (README, _Install with
Homebrew_).

## One-time setup (done)

Both steps were done by the developer on 2026-12-01; nothing is left to do:

- the public tap repository `ofsazib/homebrew-tap` (default branch `main`); the first release adds
  `Casks/openconnect-ui.rb`;
- the Actions secret `TAP_TOKEN` in `ofsazib/openconnect-ui`: a fine-grained token with Contents
  read and write on `ofsazib/homebrew-tap` only.

## Procedure

1. **Bump (agent).** The developer asks for "release X.Y.Z". The agent runs a small task on
   `task/release-X.Y.Z`, cut from `dev`:
   - `scripts/bump-version.sh X.Y.Z` sets `[workspace.package] version` in `Cargo.toml` and the
     workspace members' entries in `Cargo.lock`. It refuses a version that is not `X.Y.Z` (`1.2`,
     `v1.2.3`, `1.2.3-rc1`, a leading zero: exit 2) or not greater than the current one (exit 1),
     and changes nothing then.
   - It adds the `## X.Y.Z — <date>` section to `CHANGELOG.md`: the PRs merged into `dev` since the
     last tag.
   - PR → `dev`, auto-merged after the usual checks.
2. **Dry run on `dev`.** Before the release PR:

   ```sh
   gh workflow run release.yml --ref dev
   gh run watch "$(gh run list --workflow release.yml --branch dev --event workflow_dispatch --limit 1 --json databaseId -q '.[0].databaseId')"
   ```

   Go on only when it is green. A dry run never reaches `cask`, `publish`, `install-test` or `tap`
   (their `if` requires a `v*` tag push; `scripts/release/workflow-lint.mjs` checks it), so it
   may run on any branch and at any version, one equal to a published release included.
3. **Release PR (agent, developer merges).** The agent opens the `dev` → `main` PR titled
   `Release vX.Y.Z`. The developer reviews and merges it (humans merge `dev` → `main`).
4. **Dry run on `main` (developer).** After that merge, the same two commands with `--ref main`
   and `--branch main`. Tag only when it is green. It also fills the Homebrew keg cache in
   `main`'s cache scope, the only branch scope a tag run reads, so the tag's Intel build skips the
   source builds (_Timings_).
5. **Tag (developer).** After the green dry run on `main`, on any machine:

   ```sh
   git fetch origin && git tag vX.Y.Z origin/main && git push origin vX.Y.Z
   ```

   Agents never push tags.
6. **Workflow.** The tag runs the release workflow. It refuses (and publishes nothing) when the
   tag is not `v<X.Y.Z>`, when `X.Y.Z` is not the workspace version, when the tag's commit is not
   on `main`, or when either build fails.

## What the workflow does

| Job | Runs on | Does |
| --- | --- | --- |
| `verify` | `macos-15` | Only in `ofsazib/openconnect-ui`: in a fork it is skipped, so every job after it is skipped too (only `scan` runs, which reads that fork's own run). Lints every file in `.github/workflows/` (`scripts/release/workflow-lint.mjs`; outside `release.yml` only a pinned `actions/checkout` may be used, so only the release `build` job writes caches), then `scripts/release/tag-check.mjs verify`: on a tag push the tag check; on a dry run only that the workspace has one `X.Y.Z` version. |
| `build` | `macos-15` (Apple Silicon), `macos-15-intel` (Intel): the oldest image of each architecture in `RUNNERS` (`scripts/release/workflow-lint.mjs`) | `scripts/release/brew-cache.mjs key openconnect` (`brew update`, then the cache key: salt, ref class, runner image, architecture and every formula version of openconnect's closure, below); `actions/cache/restore` of exactly that key; `brew-cache.mjs restore` (on a hit: only the planned kegs, copied into the Cellar and linked, then `brew postinstall` for each copied keg, which puts its `etc` files such as openconnect's `vpnc-script` back under the Homebrew prefix); `scripts/release/brew-current.mjs --no-update openconnect` (`brew install openconnect`, then every formula of its closure whose installed version, without its `_<revision>`, differs from `versions.stable` in `brew info --json=v2` upgraded (`brew outdated` is not used: it exits 1 when a named formula is outdated), built from source where the runner has no bottle and the cache had no keg; the closure, `scripts/release/brew-closure.mjs`, is the union of `brew deps --formula openconnect`, `brew deps --formula --installed openconnect` and the formula of every file `packaging/bundle-openconnect.sh --formulae` walks, so a library openconnect loads is checked even when `brew deps` omits its formula; a loaded dylib that is neither a system path nor inside a formula's Cellar keg fails the walk and the build) and writes the formula data it checked to `$RUNNER_TEMP/brew-snapshot.json` (`OCUI_BREW_SNAPSHOT`), from which `make bundle-openconnect` takes each formula's stable version, licence and source URL (task 034.03: a formula Homebrew publishes mid-run no longer fails the build); the Rust dependency cache (`Swatinem/rust-cache`, keyed by architecture and ref class); `make release-adhoc RELEASE_ARCH=<arch>` (only this architecture's Rust target), `packaging/check-targets.sh`, then `packaging/release-zip.sh` and `packaging/check-zip.sh`: `OpenConnect-UI-X.Y.Z-<arch>.zip` and its SHA-256; last, on a miss, `brew-cache.mjs stage` and `actions/cache/save`. A bundled file built for a newer macOS than the app's `LSMinimumSystemVersion` fails the build. |
| `cask` | `macos-15` | Tag push only. Writes `SHA256SUMS` (each zip checked against its build's hash), renders the cask from `packaging/homebrew/openconnect-ui.rb.in` with each architecture's minimum macOS, runs `brew style` and `brew audit --cask --strict` on it. |
| `publish` | `macos-15` | Tag push only. Creates the GitHub release with the two zips and `SHA256SUMS`, then downloads them again and checks every hash. The only job that can write to this repository. |
| `install-test` | both build runners | Tag push only. Installs the cask from a local tap, checks the app has no quarantine attribute, installs the Helper, uninstalls and zaps, and checks what is left (`scripts/release/install-test.sh`). |
| `tap` | `macos-15` | Tag push only. Commits `Casks/openconnect-ui.rb` to the tap and pushes it. The only job that sees `TAP_TOKEN`. Refuses to move the cask to an older version than the newest tag. One at a time (concurrency group `homebrew-tap`). |
| `dry-cask` | `macos-15` | Dry run only: the steps of `cask` (the lint holds them equal), uploading workflow artifacts only. |
| `dry-install-test` | both build runners | Dry run only: `scripts/release/local-cask.mjs` points the cask's `url` at this run's own zips (`file://`; the `sha256` lines are kept), then `scripts/release/install-test.sh` as in `install-test`. |
| `scan` | `macos-15` | After every other job, even a failed or cancelled one: fetches each job's log (`scripts/release/fetch-run-logs.mjs`; a cancelled or skipped job without a log is listed by name; any other fetch failure, or an unfinished job other than the scan itself, fails the job) and every artifact, and searches them for GitHub token shapes. |

## Timings

Per job, from GitHub's job and step times (GitHub-hosted runners; minutes). Before: the v0.1.2
tag run 46863736116. Cache miss: the dry run 47056601040 (task 034.04; Intel builds gnutls, p11-kit
and libunistring from source). Cache hit: the dry run 47081647263, one hour later (Intel restores
the kegs; arm64 was a Homebrew miss that run, because a formula version changed between the two
runs, so its row shows the warm Rust cache). Homebrew steps are the key, the cache restore, the keg
restore and `brew-current.mjs`.

| Job / step | Before 034.04 | Dry run, cache miss | Dry run, cache hit |
| --- | --- | --- | --- |
| `build` arm64, whole job | 9.8 | 2.2 (Homebrew hit, Rust warm) | 2.6 |
| `build` arm64, `make release-adhoc` (one target) | — | 1.3 | 1.2 |
| `build` x86_64, whole job | — | 73.0 | 8.8 |
| `build` x86_64, Homebrew steps | 40.6 | 62.5 | 3.7 |
| `build` x86_64, `make release-adhoc` (one target) | — | 8.6 | 3.7 |

A Homebrew release of any formula of openconnect's closure changes the key: the next run is a miss.

## Minimum macOS

The app's own binaries target macOS 13. The bundled openconnect and its libraries come from
Homebrew on the build runner and need that runner's macOS (spec A4): the app's
`LSMinimumSystemVersion` is the highest of 13.0 and every bundled `minos`, and the cask's
`depends_on macos` names it per architecture. A minimum outside the renderer's table (13.0, 14.0,
15.0, 26.0) fails the `cask` job: add the macOS name to `MACOS_NAMES` in
`scripts/release/render-cask.mjs`.

## When something fails

- **Before `publish`** (`verify`, `build`, `cask`): nothing was published. Fix the cause, then tag
  again (a new patch version if the fix needs a commit; the tag must point at `main`).
- **`install-test` fails after `publish`:** the GitHub release exists but the tap was not changed,
  so Homebrew users don't get it. Delete the release (`gh release delete vX.Y.Z`), fix the cause and
  release a new patch version.
- **`tap` fails** (a push conflict that one rebase did not solve, or the token): use GitHub's
  _Re-run failed jobs_. It keeps the finished `publish`.
- **Rebuilding a published version:** `publish` refuses a release that already holds both zips and
  `SHA256SUMS` (`release vX.Y.Z already published; delete it to rebuild`), because a live cask pins
  their hashes and a rebuild changes them. To rebuild anyway, delete the GitHub release first and,
  if the tap already points at it, revert the tap's `openconnect-ui X.Y.Z` commit; then re-run the
  workflow. A release missing any of the three files (an earlier run stopped mid-upload) is
  completed by a re-run without that step.
- **Re-running an older tag:** its release is handled as above; the `tap` job refuses to move the
  cask back to it.

## Known limits

- Homebrew on macOS Intel is Tier 3 (unsupported since September 2026; its warnings in the build
  log do not fail the step, a non-zero exit of a brew command does), and GitHub removes its Intel
  runners in 2027. A later task decides the long-term Intel path.
- GitHub retires runner images: GitHub cancels a job on a retired image before its first step
  (nothing is published). The images a release may use are the closed list `RUNNERS` in
  `scripts/release/workflow-lint.mjs`, oldest first per architecture; delete the retired row, and
  the lint names each job of `release.yml` to move (build and install-test take the oldest
  remaining image of each architecture).
- On the Intel runner Homebrew builds gnutls, p11-kit and libunistring (no Intel bottle of their
  stable version) from source (`scripts/release/brew-current.mjs`) on a cache miss, so that build
  is slow then and lasts only while Homebrew still builds on Intel. `scripts/release/brew-cache.mjs`
  caches the kegs of openconnect's dependency closure under a key of salt, ref class, runner image
  (`ImageOS`, `ImageVersion`), architecture and formula versions: a new runner image or a new
  formula version is a miss (one source build). GitHub evicts caches after 7 days unused or above
  10 GB: a miss as well.
- Cache scope: a run restores only caches written on its own ref or on `main` (GitHub's rule). A
  tag run therefore reads the caches of `main` and of its own tag, never `dev`'s or a task
  branch's; the dry run on `main` (procedure step 4) is what makes the tag's build hit. The key's
  class segment (`trusted` for `main`, `dev` and `v<X.Y.Z>` tags, `untrusted` for every other ref)
  keeps the two kinds apart within a scope.
- A cache hit trusts the kegs and Rust dependency artifacts an earlier run of this repository
  wrote under that key (there is no content hash of them); every build guard still runs on them
  (the stable-version checks, the bundled-path scan, the notices). A compromised GitHub cache
  service is not covered. `brew-cache.mjs stage` fails the run when the snapshot names a formula the
  cache plan does not or a version other than the plan's, rather than saving a cache its key does
  not describe.
- The key's `class` segment and the workflow-lint (Guard A, `CACHE_STEPS`) are computed by the dispatched ref's own `release.yml` and scripts: a branch that edits them is not stopped by them on its own run. The boundaries are GitHub's cache ref scope (a tag run reads only its tag's and `main`'s caches) and review before `main`; `TAP_TOKEN` is a repository secret any workflow file on any pushed ref could read (unchanged by this task). A new build of a bundled library can hold a
  path string (a run with a Homebrew prefix or a path word, `lib.sh PLAIN_AWK`) that
  `packaging/bundled-paths.txt` does not list yet: `make bundle-openconnect` then fails naming it
  (nothing is published); add the row and release a new patch version.
- The release build takes each bundled formula's stable version, licence and source URL from the snapshot that `scripts/release/brew-current.mjs` writes at the start of the job (`$RUNNER_TEMP/brew-snapshot.json`, task 034.03), so a release can ship a formula one Homebrew version behind a release Homebrew published minutes earlier; the next tag picks it up.
- `brew upgrade` removes the Helper (and the kill switch's pf rules); the upgraded app asks for the
  administrator password at its next launch to install it again.
- A third tag pushed while two runs wait cancels the waiting one (GitHub keeps one running and one
  pending run per concurrency group); re-run it.
