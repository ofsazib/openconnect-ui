# 034 — review log, round 1

verdict: FAIL
mode: normal
pass_sha: eb59203

run: quick · risk: high · security_sensitive: true. Full gate not run, by policy; scoped to the diff. Run level quick: no preflight, no test baseline, no `test-related`.

## 4.0 reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests (4.1)

| run | result |
| --- | --- |
| `node --test scripts/tests/release-{assets,bump,cask,install-test,publish,scan,tag,tap,workflow}.test.mjs scripts/tests/app-make.test.mjs` | 204 / 204 pass |
| `cargo fmt --all --check && cargo clippy -p agent -p helper --all-targets --all-features --locked -D warnings` | pass |
| `cargo nextest run -E 'binary(bundle_check) \| binary(release_check) \| binary(install_script)'` | 83 / 87 pass, 4 nextest 120 s timeouts (host load 42): `check_release_checks_signing_identifiers`, `check_release_item_15`, `check_release_refuses_a_release_helper_without_a_matching_team_id`, `socket_dir_shapes_on_install_and_uninstall` |
| 4.3 rerun of those 4 alone, once | 4 / 4 pass (43–69 s): load timeouts, not failures |

4.2 `test-related`: not run (run level quick).

CI-only rows (AC 1–4, 6, 7): each Test table row names a local stand-in, and each stand-in exists and passed: `release_check.rs::check_zip_accepts_each_arch` / `check_zip_refusals`, `release-assets.test.mjs`, `release-cask.test.mjs` goldens, `release-install-test.test.mjs` (off-CI refusal, no tool run), `release-scan.test.mjs`, `install_script.rs::uninstall_wrapper_clears_the_environment`. The plan review accepted AC 4 / AC 7 as first-tag checks. I found no stand-in that is a mock of the code it tests.

## Findings (most severe first)

### F1 — G6 bypass: the root `uninstall.sh` resolves `dirname` through brew's inherited `PATH`

- `packaging/app-helper-uninstall.sh:12` `HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)` runs before the `env -i` on line 16. Under the cask's `uninstall script: { sudo: true }`, Homebrew runs `/usr/bin/sudo -E -- <script>`, so root keeps brew's `PATH`. On this Mac, brew's Ruby `PATH` is `/opt/homebrew/Library/Homebrew/shims/shared:/usr/bin:/bin:/usr/sbin:/sbin`, and that first directory is owned by the user and writable by them. A `dirname` planted there runs as root on every `brew uninstall` and `brew upgrade`. G6's invariant ("the root uninstall resolves launchctl, pfctl, rm… only in the system directories") and the impl log's class sweep ("privileged script resolving programs through an inherited PATH") both miss it. The test only plants `launchctl`.
- Reproduced (probe P1 below): a planted `dirname` first on `PATH` printed `PLANTED-dirname-ran`. `helper-install.sh` then ran with the clean `PATH`.
- Fixed looks like: no PATH lookup before the `exec` (`${BASH_SOURCE[0]%/*}`, or `/usr/bin/dirname`), and `uninstall_wrapper_clears_the_environment` also plants `dirname` (and any other external the wrapper calls) and asserts none ran.
- Class: every external program the root wrapper runs before `env -i`.

| shape | result |
| --- | --- |
| planted `launchctl` (reached through helper-install.sh) | blocked (existing test) |
| planted `dirname` (wrapper line 12) | **runs** |
| `plutil` | absolute `/usr/bin/plutil`: blocked |
| `env` | absolute `/usr/bin/env`: blocked |
| `bash` (the shebang) | `#!/bin/bash`, absolute: blocked |
| `BASH_ENV` | relies on sudo `env_delete` (G6 "doesn't", accepted) |

needs permanent test. Probe code:
```sh
d=$(mktemp -d); mkdir -p "$d/A.app/Contents/Resources/helper" "$d/bin"
cp packaging/app-helper-uninstall.sh "$d/A.app/Contents/Resources/helper/uninstall.sh"
printf 'echo helper-install-ran PATH=$PATH\n' > "$d/A.app/Contents/Resources/helper/helper-install.sh"
/usr/bin/plutil -create xml1 "$d/A.app/Contents/Info.plist"; /usr/bin/plutil -insert CFBundleIdentifier -string a.b "$d/A.app/Contents/Info.plist"
printf '#!/bin/sh\necho PLANTED-dirname-ran >&2\n/usr/bin/dirname "$@"\n' > "$d/bin/dirname"; chmod +x "$d/bin/dirname" "$d/A.app/Contents/Resources/helper/uninstall.sh"
PATH="$d/bin:/usr/bin:/bin:/usr/sbin:/sbin" "$d/A.app/Contents/Resources/helper/uninstall.sh"   # prints PLANTED-dirname-ran
```

### F2 — G2 token rule is a regex over expression text: `github['token']`, `toJSON(github)` and `${{ github }}` pass the lint in any job

- `scripts/release/workflow-lint.mjs:52` `TOKEN_WORD = /secrets|github\.token/i` matches text inside `${{ }}` strings. It does not parse expressions. Index syntax and whole-context dumps reach the same token, and the lint accepts them in `build`, which runs third-party code (Homebrew formula builds from source, cargo build scripts). It accepts them in `tap` and in every other workflow file too. The plan's G2 line ("a string holding `secrets` or `github.token` … is allowed only as the exact values at the exact paths") and `release.yml:4` ("which job sees which token") over-claim. Impact is bounded: each non-`publish` job's token is `contents: read` (`scan`: `actions: read`), and job `permissions` are pinned. `TAP_TOKEN` is not reachable this way, because every route to it names `secrets`.
- Reproduced (probe P2): `X: ${{ github['token'] }}` added to `jobs.build.env` → `workflow-lint: 2 files ok`, exit 0.
- Fixed looks like: parse each `${{ … }}` and refuse any use of the `github` context other than `github.<name>`, with `<name>` from a closed list (`ref`, `repository`, `run_number`, …). That refuses bare `github`, `github[…]` and `toJSON(github)`. The only exception is `github.token` at the TOKEN_SITES. Add refusal rows for each shape below, in `release.yml` and in `check.yml`.

| shape (in `jobs.build.env`) | result |
| --- | --- |
| `${{ github.token }}` / `${{ github.TOKEN }}` | refused |
| `${{ secrets.TAP_TOKEN }}` / `secrets['TAP_TOKEN']` / `toJSON(secrets)` | refused |
| `${{ github['token'] }}` | **passes** |
| `${{ toJSON(github) }}` | **passes** |
| `${{ github }}` | **passes** |
| `${{ github[format('{0}{1}', 'tok', 'en')] }}` | **passes** |
| `${{ github['token'] }}` in a `tap` step env | **passes** |

needs permanent test (refusal rows in `release-workflow.test.mjs`).

## Probes (new or differing from the impl log)

| # | probe | result |
| --- | --- | --- |
| P1 | planted `dirname` first on the caller's `PATH`, bundled `uninstall.sh` | planted program ran (F1) |
| P1b | `brew ruby -e 'puts ENV["PATH"]'` (Homebrew 7.0.16) | `/opt/homebrew/Library/Homebrew/shims/shared:/usr/bin:/bin:/usr/sbin:/sbin`; the first directory is owned by the user |
| P2 | token reference shapes in `jobs.build.env` | 4 shapes pass (F2) |
| P3 | `if: ${{ always() }}` on `cask` | refused (`jobs.cask.if: not allowed`) |
| P4 | `strategy.fail-fast: false` on `build` | passes; `cask` / `publish` still `needs: build`, so a failed leg still publishes nothing (ok) |
| P5 | a second checkout of `ofsazib/homebrew-tap` with `TAP_TOKEN` in `build` | refused |
| P6 | `runs-on: self-hosted` added to `tap` (duplicate key) | passes: lint doesn't constrain `runs-on`, and Psych keeps the last duplicate key (note N2) |
| P7 | Homebrew 7.0.16 source: `postflight_steps` and `{{appdir}}` are real install-step DSL (`install_steps.rb:65`, `cask/artifact/install_steps.rb:181`) | ok |
| P8 | Homebrew `uninstall_script` → `SystemCommand` sudo prefix `/usr/bin/sudo … -E --` (`system_command.rb:381`) | confirms plan P2 |
| P9 | `helper-install.sh uninstall` after brew's `launchctl` directive has already removed the job and plist | idempotent (`unload` returns when not loaded; `remove_file` tolerates absent) |

## Notes (non-blocking)

- N1 accept: the `verify` job runs `cargo metadata` without `rustup toolchain install`, so it relies on rustup auto-installing 1.100.0 on the runner. If that fails, `verify` fails and nothing is published (fail-closed). Checked on the first tag.
- N2 defer (follow-up hardening task): G2 does not pin `runs-on`. A self-hosted label on `build` and `tap` would put third-party build code on the same machine as `TAP_TOKEN`. Psych last-wins duplicate keys are also accepted (GitHub's own handling is unverified).
- N3 accept: the Helper's root log dir `/Library/Logs/<id>` and the `/Library/Application Support/<id>` dir survive `uninstall` and `--zap`. They are not on AC 7's list. Flag for the human reviewer: logs.
- N4 accept: 4 nextest timeouts under host load 42 (one more than the impl log's 3). All passed alone. None is a race test.
- Out of scope (§3) untouched; `make security` passed; claims-scan run (236 lines). The impl log clears every line it lists, except `release.yml:4` (F2) and the G6 claim in the plan (F1).

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc …034-…md` | 1 (`reuse: no`) |
| `make tools-up` | 0 |
| `make x CMD="node --test scripts/tests/release-*.test.mjs scripts/tests/app-make.test.mjs"` (10 files) | 0 (204 / 204) |
| `make x CMD="cargo fmt --all --check && cargo clippy … -D warnings && cargo nextest run … bundle_check \| release_check \| install_script"` | 100 (83 / 87, 4 timeouts) |
| `make x CMD="cargo nextest run … the 4 timed-out tests"` | 0 (4 / 4) |
| probes P1–P9 (temp dirs, removed) | as above |
| `node scripts/claims-scan.mjs` | 0 |
| `make security` | 0 (`security: all scanners passed`) |
