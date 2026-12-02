# 034 — review round 1, security pass

verdict: FAIL
mode: security
pass_sha: eb592036f2e3f5979c4ed7191d936236dd7007c4

Scope: the security surface of the diff (release workflow and its token placement, the G1–G7 guards, the outbound calls in publish / tap / scan, the cask's root uninstall path through 029's `uninstall.sh`). Run: quick. Steps 4.0–4.2 and checks a–g skipped by the security-pass rule (the normal review runs them); the full gate was not run, by policy. Probes and checks h, i, k only.

## Findings (most severe first)

### F1 — G6 bypass: the root `uninstall.sh` runs `dirname` from the caller's PATH before `env -i`

- `packaging/app-helper-uninstall.sh:12`: `HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)` resolves `dirname` through the inherited `PATH`. Homebrew runs this script as `sudo -E` (plan P2), so with no `secure_path` root gets brew's `PATH`, including `<brew>/bin`, which the user can write. `env -i` (line 16) protects only `helper-install.sh`, which starts after `dirname` has already run.
- Guard broken: G6's invariant says "the root uninstall resolves launchctl, pfctl, rm… only in the system directories". Its threat line says it protects against "brew's `sudo -E` handing a user-writable `PATH` … to root". The branch that let it through is the wrapper's own pre-`exec` code: G6 covers only the `exec` line.
- Reproduced (not as root, same lookup): a fake app with this `uninstall.sh` and a recording `helper-install.sh`, run with a planted `dirname` first on `PATH`. Result: `PLANTED-DIRNAME-RAN uid=501`, and then `helper-install.sh` ran.
- The test `install_script.rs::uninstall_wrapper_clears_the_environment` plants only `launchctl`, which `helper-install.sh` resolves, so it misses this.
- Impact: a planted `dirname` runs as root on every `brew uninstall` or `brew upgrade` of the cask. The real uplift is limited, because a user-level attacker who can write `<brew>/bin` can also patch brew itself. The guard still claims this protection, and it is a security guard (root, `security_sensitive`).
- Fixed means: no external command is looked up through `PATH` before the `exec`. Use `/usr/bin/dirname`, or `${BASH_SOURCE[0]%/*}`, or set `PATH=/usr/bin:/bin:/usr/sbin:/sbin` as the first statement. The G6 test plants `dirname` (and every other external name the wrapper uses) beside `launchctl` and asserts that none of them runs.
- Class: "nothing in the root uninstall path resolves a program through the caller's environment".

| shape | result |
| --- | --- |
| `dirname` in uninstall.sh (before `exec`), planted first on `PATH` | **runs** (bypass) |
| `plutil` in uninstall.sh | absolute `/usr/bin/plutil`: not reachable |
| `env` / `bash` in the `exec` line | absolute: not reachable |
| `launchctl` in helper-install.sh | `env -i` gives `/bin/launchctl` (the existing test plus my probe's env dump) |
| `pfctl` / `rm` in helper-install.sh | `env -i` gives `PATH=/usr/bin:/bin:/usr/sbin:/sbin` only (probe env dump) |
| `BASH_ENV` into the outer bash | honoured by bash (the existing test shows it sourced); stripped only by sudo's `env_delete` (G6 "Doesn't" line, accepted) |
| `CDPATH` affecting `cd` | the path is absolute under brew, and `CDPATH` is in sudo's `env_delete`: not reachable |

Probe (needs permanent test):

```sh
d=$(mktemp -d); mkdir -p "$d/X.app/Contents/Resources/helper" "$d/bin"
cp packaging/app-helper-uninstall.sh "$d/X.app/Contents/Resources/helper/uninstall.sh"
printf '#!/bin/bash\nexit 0\n' > "$d/X.app/Contents/Resources/helper/helper-install.sh"
/usr/bin/plutil -create xml1 "$d/X.app/Contents/Info.plist"; /usr/bin/plutil -insert CFBundleIdentifier -string com.example.x "$d/X.app/Contents/Info.plist"
printf '#!/bin/bash\ntouch "%s/marker"\n/usr/bin/dirname "$@"\n' "$d" > "$d/bin/dirname"; chmod +x "$d/bin/dirname"
env -i PATH="$d/bin:/usr/bin:/bin" /bin/bash "$d/X.app/Contents/Resources/helper/uninstall.sh"
test ! -e "$d/marker"   # fails today: the planted dirname ran
```

### F2 — G2 bypass: the `github.token` allow-list is a word match that `github['token']` / `toJSON(github)` slip past

- `scripts/release/workflow-lint.mjs:57`: `TOKEN_WORD = /secrets|github\.token/i` is a substring test on each parsed string. The plan's G2 allow-list says `${{ github.token }}` may appear only at `jobs.{publish,scan}.env.GH_TOKEN`, and that every other workflow file holds no `github.token`. An index or whole-context expression reads the same token without that substring.
- This is a fail-open default at `workflow-lint.mjs:91–100` (`checkTokens`): an expression the word list doesn't recognise passes.
- Reproduced: each shape below was added to a copy of `.github/workflows/`, and `workflow-lint` printed `2 files ok` (exit 0).
- Impact: the job's token permissions are still fixed by the strictly linted `permissions` maps, so in `build` (third-party Homebrew and cargo code) the token is `contents: read`. TAP_TOKEN is not reachable this way, because every `secrets` access has to name the `secrets` context and that is caught (rows below). The guard's closed allow-list for token placement still does not hold.
- Fixed means: inside every `${{ … }}`, each reference to the `github` context is `github.<field>` with `<field>` from a closed list (`ref`, `run_number`, `repository`, and `token` only at the allowed sites). Index forms and whole-context uses (`github[`, `toJSON(github)`, a bare `github`) are refused. The test table adds the shapes below.
- Class: "a token context reached by any expression form other than the allowed sites".

| shape | result |
| --- | --- |
| `env: T: ${{ github['token'] }}` in `build` | **passes lint** (bypass) |
| `env: T: ${{ toJSON(github) }}` in `build` | **passes lint** (bypass) |
| `env: T: ${{ github[format('{0}en','tok')] }}` in `build` | **passes lint** (bypass) |
| `strategy.matrix.include[].t: ${{ github['token'] }}` | **passes lint** (bypass) |
| `env: T: ${{ toJSON(github) }}` in `check.yml` | **passes lint** (bypass) |
| `${{ github.TOKEN }}` in `build` | refused |
| `${{ SeCrEtS.TAP_TOKEN }}` in `build` | refused |
| `"${{ s\x65crets.TAP_TOKEN }}"` (YAML escape) | refused (parsed value) |
| checkout of `ofsazib/homebrew-tap` with `${{ secrets.TAP_TOKEN }}` in `build` | refused |

Probe (needs permanent test): copy `.github/workflows/` to a temp dir, add `      T: ${{ github['token'] }}` under `jobs.build.env`, run `node scripts/release/workflow-lint.mjs <dir>`, and expect exit 1 with a `jobs.build.env.T` line. It exits 0 today.

## Probes (4b)

| # | probe | result |
| --- | --- | --- |
| T3 | tag-check `--ref` shapes `v1.2.3$(id)`, `v1.2.3\n`, `v1.2.3 `, full-width digit, `V1.2.3`, `v1.2.3^{}`, `v1.2.3/x`, `refs/tags/--upload-pack=x` | each refused with exit 1 `is not a release tag` before any git or cargo call |
| T3 | `refs/heads/v1.2.3` | exit 2 `not a tag ref` |
| T4 | TAP_TOKEN in `build` (env, YAML-escaped, mixed case, a tap checkout in `build`) | refused by G2 |
| T4' | a third-party step (`brew install x`) or a `shell:` override added to the `tap` job after the token checkout | lint passes: G2 doesn't constrain the `tap` job's steps (the threat line excludes a reviewed change merged to main). Note N1 |
| F2 | `github` context via index or `toJSON` | bypass (F2) |
| F1 | planted `dirname` under the uninstall wrapper | bypass (F1) |
| pins | `actions/checkout@11d5960a…`, `upload-artifact@cf430e03…`, `download-artifact@9000827c…` against `git ls-remote` tags v4.4.0 / v7.0.2 / v8.0.2 | the SHAs equal the tags |
| G3 | bundle id interpolated into the zap `/bin/sh -c` string | `render-cask.mjs` regex `^[a-z0-9]+(\.[a-z0-9-]+)+$` leaves no shell metacharacters; the real id `dev.ofsazib.openconnect-ui` matches |
| h | `make security` | exit 0, all scanners passed |
| i | `node scripts/claims-scan.mjs` | 220 lines. The impl log's `line | cleared by` covers the security lines. `app-helper-uninstall.sh:7-8` ("env -i drops all of it") is literally true for helper-install.sh, but the plan's G6 claim is broken (F1) |

## Notes (non-blocking)

- N1 (accept, guard): G2 does not limit which steps the `tap` job runs after its token checkout (`persist-credentials` defaults on, so the token is in `tap/.git/config`). This is in line with the threat line, which leaves out a change merged to `main` and tagged by the developer. Consider a closed step list for `tap` later.
- N2 (accept): `scan` matches only raw token shapes. It does not look inside a base64 basic-auth header (checkout's persisted credential, masked by Actions) or inside zip-in-zip artifacts (documented). No job uploads the tap checkout.
- N3 (accept, secret): `install-test.sh` passes `-w ci-probe-placeholder` in argv. It is a test placeholder on a CI keychain, not a credential.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin`; `git diff --stat origin/dev...HEAD`; `git log origin/dev..HEAD` | 0 |
| fake-app probe: `uninstall.sh` with a planted `dirname` on `PATH` | 0 (planted ran) |
| `node scripts/release/workflow-lint.mjs <copy>` × 11 shapes (release.yml, check.yml) | see tables |
| `node scripts/release/tag-check.mjs --ref <shape> --main origin/main` × 9 | 1 / 2 as listed |
| `git ls-remote https://github.com/actions/{checkout,upload-artifact,download-artifact} refs/tags/<v>` | 0 |
| `make security` | 0 |
| `node scripts/claims-scan.mjs` | 0 |
