# 048 — review round 1

verdict: FAIL
mode: normal
pass_sha: f2e93dd0f1ec43a8f58aafab20499d6a422430fc

Full gate not run, by policy; `run: quick`, so no preflight, baseline or test-related. Homebrew
facts come from the installed Homebrew 7.0.19 source and from real `brew` runs in a scratch tap
(`ocuirev/probe`, removed afterwards).

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## New tests (4.1)

- `node --test` release-cask, release-cask-sudo, release-workflow, release-install-test,
  release-local-cask, release-tap: 447 pass, 0 fail.
- `cargo fmt --all --check && cargo clippy -p helper --all-targets --all-features -D warnings &&
cargo test -p helper --test install_script`: 53 pass.
- shellcheck on install-test.sh and app-helper-install.sh: 2 warnings, both already on `origin/dev`
  (SC2337 line 45, SC2034 line 79).
- 4.2 `test-related`: not run (`run: quick`).
- `make security`: not run. `make security-db` stops with "cannot update the lock file
  crates/it/Cargo.lock because --locked was passed". The branch doesn't touch that file, so the
  problem is on `dev`. Ran instead: `gitleaks git --log-opts=origin/dev..HEAD` → no leaks (20 commits).

## Plan review finding F4 (by id)

**Fixed.** `cask-sudo-check.mjs` checks a closed artifact list (app, postflight_steps, uninstall,
zap), a closed directive list per artifact with pinned values, and the exact uninstall.sh path
built from the app target. It walks `artifacts` and every `variations.*.artifacts`, and it refuses
`language_variations`. T16 has a red row for every F4 shape. I also confirmed the fix on real
`brew info --json=v2 --variations` output (rows R5 to R9 below).

## Findings (most severe first)

### F5 — G1's "whole cask" claim misses root actions that Homebrew's JSON form does not carry (Ruby blocks, top-level Ruby, `depends_on cask:`)

- Where: `docs/01-technical-specs/05-security/threat-model.md` (added line "The release jobs hold
  the rendered cask's root actions to a closed list"). `docs/release.md:89` ("… anything else fails
  the job"). The `scripts/release/cask-sudo-check.mjs` header. Plan G1 (invariant "In the whole
  rendered cask … the only root actions are …", whose threat line names "any stanza") and K9.
- What's wrong: the check reads only the JSON that `brew info` produces. Three kinds of template
  edit run commands (as root, or as the user) during `brew install`, and none of them shows up
  as an artifact:
  - a `caveats do … end` block, which Homebrew evaluates on install and on `brew info`;
  - top-level Ruby in the cask body, which runs when the cask loads;
  - `depends_on cask:`, which pulls in another cask together with its own root artifacts.
    Each of these passed `cask-sudo-check` in my probes. A caveats block calling
    `system_command …, sudo: true` also passes `brew style` with no offense. On the CI runner,
    sudo needs no password, so in CI that command would run as root inside the `brew info` step
    itself and still pass. K9's "Not covered" names only a Homebrew change to the JSON form, not
    these shapes.
- Reproduced: in a scratch tap, take golden `cask-sonoma-sequoia.rb`, insert the shape after the
  `app` line, run `brew info --cask --json=v2 --variations`, then
  `cask-sudo-check.mjs … --bundle-id dev.ofsazib.openconnect-ui`. See R1 to R3.
- What fixed looks like: both of the following.
  - (a) Pin what the JSON does carry: `caveats` must be `null` (the template has none) and the
    `depends_on` keys must be within {`macos`, `arch`} in `casks[0]` and in every variation.
    Add a T16 red row for each.
  - (b) For arbitrary Ruby, either add a parsed allow-list of the rendered cask's top-level
    stanzas (for example a Prism/Ripper AST walk run through `brew ruby`: a closed list of
    top-level calls, and blocks only for `livecheck`, `postflight_steps` and `on_arm`/`on_intel`),
    or narrow the claims. Narrowing means changing the threat-model line, `release.md:89`, the
    check's header, G1 and K9 to "artifacts and directives in Homebrew's JSON form", and listing
    Ruby blocks and top-level code as not covered (left to PR review of the template).
- Class: an allow-list over a derived form (Homebrew's JSON) that drops some of the root-capable
  inputs (evaluated Ruby, dependencies). This is a residual of F1/F4 that moved from "flag" to
  "representation".
- Sibling table (real brew 7.0.19, arm runner):

| shape                                                                       | result                                                                                                  |
| --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| R1 `caveats do system_command "/bin/echo", sudo: true, must_succeed: false` | check exit 0 `ok`; brew style: no offenses (when placed in order) — **gets through**                    |
| R2 top-level `Kernel.system("/usr/bin/touch", "/tmp/…")`                    | check exit 0; the command ran during `brew info`; style: one blank-line offense only — **gets through** |
| R3 `depends_on cask: "ocuirev/probe/other-tool"`                            | check exit 0; style: order offenses only — **gets through**                                             |
| R4 `installer manual: "x.app"`                                              | exit 1, `artifact installer is not allowed`                                                             |
| R5 `on_linux do preflight_steps … sudo: true`                               | exit 1, `variations.x86_64_linux.artifacts: artifact preflight_steps …`                                 |
| R6 `on_sonoma :or_older do pkg "x.pkg"`                                     | exit 1, `variations.sonoma.artifacts: artifact pkg …`                                                   |
| R7 `on_tahoe :or_newer do uninstall delete: "/Library/X"`                   | exit 1, `artifact uninstall appears more than once`                                                     |
| R8 legacy `uninstall_preflight do … end`                                    | exit 1, `artifact uninstall_preflight is not allowed`                                                   |
| R9 `on_intel do postflight do system_command …, sudo: true`                 | exit 1, `variations.golden_gate.artifacts: artifact postflight …`                                       |

needs permanent test (for (a)): T16 rows that set `casks[0].caveats = "x"` and
`casks[0].depends_on.cask = ["x"]`, plus the same two in `variations.tahoe` → exit 1.

## Probes (new or different from the impl log)

| probe                                                                                                                                                                        | result                                                                                                                        |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| AC 4 for real: a scratch cask with the template's exact `postflight_steps` block, a fake app, `brew install --cask --appdir=<tmp>` with no TTY (sudo needs a password)       | exit 0; sudo "a terminal is required"; the fallback line printed and the success line absent; the fake install.sh did not run |
| the same, `brew reinstall` (uninstall, then postflight; marker freshness)                                                                                                    | exit 0; fallback line only (no stale marker)                                                                                  |
| `--appdir` outside /Applications, with a space in the path                                                                                                                   | the guard's install.sh path matched (sudo was tried on the appdir copy)                                                       |
| Homebrew source: `stdout_path` is written only when `result.success?` (install_steps.rb:1299-1304); guards are lazy per step; the parent re-evaluates privileged step guards | K4 holds                                                                                                                      |
| install.sh no-arg `SUDO_UID` ∈ {` 501`, `501 `, `501\n`, `0x1f5`, `00`, `--`}; arg `''`; arg `0` with `SUDO_UID=501`; `SUDO_UID=0` with `BASH_ENV`                           | each exit 2, `invalid --allowed-uid`                                                                                          |
| install.sh arg `501` with `SUDO_UID=0`                                                                                                                                       | the argument wins (passes the uid check and stops at the non-root refusal)                                                    |
| install.sh with no `SUDO_UID` or an empty one; 3 arguments                                                                                                                   | exit 2 `no argument and no SUDO_UID`; exit 2 usage                                                                            |
| install.sh copied out of the app, or symlinked from outside it                                                                                                               | exit 2 `not inside an app's Contents/Resources/helper`                                                                        |
| bundle copies install.sh with `cp`, and the git mode is 0755 (the cask runs it as a program)                                                                                 | executable bit kept                                                                                                           |

## Not run

| what                                                                  | why                                                                                                                                                                                                       |
| --------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `install-test.sh` T13/T14/T15 and AC 6 (CI `dry-install-test`)        | refuses to run off GitHub Actions; the dry run is `workflow_dispatch` only. Until it runs, AC 2, AC 3 and the CI half of AC 4 have no passing run. AC 4's non-interactive path was probed locally (above) |
| CI wiring of `brew info --variations` + `cask-sudo-check` on macos-15 | `workflow_dispatch` dry run                                                                                                                                                                               |
| `brew audit --cask --strict`                                          | outdated CLT on the host (impl log); runs in CI                                                                                                                                                           |
| hand checks H1–H4                                                     | human, on a Mac                                                                                                                                                                                           |
| `make security`                                                       | `security-db` fails on `crates/it/Cargo.lock --locked` (a `dev` issue); ran gitleaks instead                                                                                                              |

## Notes (non-blocking)

- N7 accept: README says "one sudo prompt" for `brew upgrade`. Uninstall and postflight both run
  in Homebrew's parent process, so one sudo ticket normally covers both. H2 confirms it on a Mac.
- N8 defer (to a `dev` fix task): `make security-db` fails on `crates/it/Cargo.lock` under
  `--locked`. It is unrelated to 048, but it blocks `make security` in fresh worktrees.
- N9 accept: the interface spec's tables were re-padded by prettier (plan review N4).
- N10 accept: `valid_uid` lets `4294967294` through (macOS's `nobody`). This is behaviour of
  `helper-install.sh` from before this task, and that script is out of scope (§3).
- Side effect of this review: removing the scratch probe cask with `brew uninstall --cask` made
  Homebrew autoremove orphaned dependency formulae on this Mac (at least onnx, onnxruntime,
  protobuf, re2). This was not the project's state. The user may want to check with `brew leaves`
  or reinstall them.

## Commands run

| command                                                                                                                                                                | exit                              |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| git fetch origin; git log/diff origin/dev...HEAD                                                                                                                       | 0                                 |
| node scripts/test-evidence.mjs check --app app --task-doc …                                                                                                            | 1 (reuse: no)                     |
| node --test scripts/tests/release-{cask,cask-sudo,workflow,install-test,local-cask,tap}.test.mjs                                                                       | 0                                 |
| make x CMD="cargo fmt --all --check && cargo clippy -p helper … -D warnings && cargo test -p helper --test install_script"                                             | 0                                 |
| shellcheck packaging/app-helper-install.sh scripts/release/install-test.sh (+ origin/dev copies)                                                                       | 1 (pre-existing only)             |
| make security                                                                                                                                                          | 2 (db missing)                    |
| make security-db && make security                                                                                                                                      | 2 (crates/it/Cargo.lock --locked) |
| gitleaks git --log-opts=origin/dev..HEAD                                                                                                                               | 0                                 |
| node scripts/claims-scan.mjs                                                                                                                                           | 0                                 |
| brew tap-new / trust / info --json=v2 --variations / style on probe casks (R1–R9); brew untap ocuirev/probe                                                            | 0                                 |
| brew install / reinstall / uninstall --cask --appdir=<tmp> ocuirev/probe/ocui-probe (no TTY)                                                                           | 0                                 |
| install.sh uid probes in a temp fake app                                                                                                                               | 2 (each, as expected)             |
| grep/sed over /opt/homebrew/Library/Homebrew (install_steps.rb, cask/artifact/install_steps.rb, cask_artifact.rb, system_command.rb, utils/sudo.sh, cask/installer.rb) | 0                                 |
