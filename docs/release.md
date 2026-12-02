# Releasing OpenConnect UI

A release is a `v<X.Y.Z>` tag on `main`. The tag starts `.github/workflows/release.yml`, which
builds one ad-hoc signed app per architecture, publishes a GitHub release and updates the cask in
[`ofsazib/homebrew-tap`](https://github.com/ofsazib/homebrew-tap) (task 034, ADR 0013). Users get it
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
2. **Release PR (agent, developer merges).** The agent opens the `dev` → `main` PR titled
   `Release vX.Y.Z`. The developer reviews and merges it (humans merge `dev` → `main`).
3. **Tag (developer).** After that merge, on any machine:

   ```sh
   git fetch origin && git tag vX.Y.Z origin/main && git push origin vX.Y.Z
   ```

   Agents never push tags.
4. **Workflow.** The tag runs the release workflow. It refuses (and publishes nothing) when the
   tag is not `v<X.Y.Z>`, when `X.Y.Z` is not the workspace version, when the tag's commit is not
   on `main`, or when either build fails.

## What the workflow does

| Job | Runs on | Does |
| --- | --- | --- |
| `verify` | `macos-15` | Only in `ofsazib/openconnect-ui`: in a fork it is skipped, so every job after it is skipped too (only `scan` runs, which reads that fork's own run). Lints every file in `.github/workflows/` (`scripts/release/workflow-lint.mjs`), then checks the tag (`scripts/release/tag-check.mjs`). |
| `build` | `macos-15` (Apple Silicon), `macos-15-intel` (Intel): the oldest image of each architecture in `RUNNERS` (`scripts/release/workflow-lint.mjs`) | `scripts/release/brew-current.mjs openconnect` (`brew update`, `brew install openconnect`, then every outdated formula of its dependency closure upgraded, built from source where the runner has no bottle) and writes the formula data it checked to `$RUNNER_TEMP/brew-snapshot.json` (`OCUI_BREW_SNAPSHOT`), from which `make bundle-openconnect` takes each formula's stable version, licence and source URL (task 034.03: a formula Homebrew publishes mid-run no longer fails the build), `make release-adhoc RELEASE_ARCH=<arch>`, then `packaging/release-zip.sh` and `packaging/check-zip.sh`: `OpenConnect-UI-X.Y.Z-<arch>.zip` and its SHA-256. A bundled file built for a newer macOS than the app's `LSMinimumSystemVersion` fails the build. |
| `cask` | `macos-15` | Writes `SHA256SUMS` (each zip checked against its build's hash), renders the cask from `packaging/homebrew/openconnect-ui.rb.in` with each architecture's minimum macOS, runs `brew style` and `brew audit --cask --strict` on it. |
| `publish` | `macos-15` | Creates the GitHub release with the two zips and `SHA256SUMS`, then downloads them again and checks every hash. The only job that can write to this repository. |
| `install-test` | both build runners | Installs the cask from a local tap, checks the app has no quarantine attribute, installs the Helper, uninstalls and zaps, and checks what is left (`scripts/release/install-test.sh`). |
| `tap` | `macos-15` | Commits `Casks/openconnect-ui.rb` to the tap and pushes it. The only job that sees `TAP_TOKEN`. Refuses to move the cask to an older version than the newest tag. One at a time (concurrency group `homebrew-tap`). |
| `scan` | `macos-15` | After every other job, even a failed or cancelled one: fetches each job's log (`scripts/release/fetch-run-logs.mjs`; a cancelled or skipped job without a log is listed by name; any other fetch failure, or an unfinished job other than the scan itself, fails the job) and every artifact, and searches them for GitHub token shapes. |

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

- GitHub retires runner images: GitHub cancels a job on a retired image before its first step
  (nothing is published). The images a release may use are the closed list `RUNNERS` in
  `scripts/release/workflow-lint.mjs`, oldest first per architecture; delete the retired row, and
  the lint names each job of `release.yml` to move (build and install-test take the oldest
  remaining image of each architecture).
- On the Intel runner Homebrew builds gnutls, p11-kit and libunistring (no Intel bottle of their
  stable version) from source (`scripts/release/brew-current.mjs`), so that build is slow and
  lasts only while Homebrew still builds on Intel. A new build of a bundled library can hold a
  path string (a run with a Homebrew prefix or a path word, `lib.sh PLAIN_AWK`) that
  `packaging/bundled-paths.txt` does not list yet: `make bundle-openconnect` then fails naming it
  (nothing is published); add the row and release a new patch version.
- The release build takes each bundled formula's stable version, licence and source URL from the snapshot that `scripts/release/brew-current.mjs` writes at the start of the job (`$RUNNER_TEMP/brew-snapshot.json`, task 034.03), so a release can ship a formula one Homebrew version behind a release Homebrew published minutes earlier; the next tag picks it up.
- `brew upgrade` removes the Helper (and the kill switch's pf rules); the upgraded app asks for the
  administrator password at its next launch to install it again.
- A third tag pushed while two runs wait cancels the waiting one (GitHub keeps one running and one
  pending run per concurrency group); re-run it.
