# 048 — review round 2

verdict: FAIL
mode: normal
pass_sha: 83cbb26737327aabb3975af93b906af920935241

run: quick · risk: high · size: full · base: origin/dev. Full gate not run, by policy. Per run level quick, test-related was not run either: the review covers the diff's own tests and probes.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests (4.1)

- `node --test` release-cask-source, release-cask-sudo, release-cask, release-workflow, release-install-test, release-local-cask, release-tap: 535 pass, 0 fail.
- `make security`: exit 0, all scanners passed.
- 4.2 test-related: not run (run level quick).

## Round-1 findings re-checked

- r1 F5 (Ruby that the JSON form does not carry): fixed. G1a `cask-source-check.rb` (Prism, closed CALLS/HASH_KEYS/INTERPOLATED) refuses every shape I tried at the source (table P1). The shapes that pass the source check (duplicate stanzas, words arrays, a hash under `depends_on`) are refused by G1b or by Homebrew itself (P2). Wiring: the check is the first brew command after the render in `cask` and `dry-cask` (T18 plus the parity rows), and install-test.sh runs it before `tap-new`. The tap job pushes the same `cask` artifact.
- r1-sec F1 (zap unpinned, depends_on not read): fixed. Every sibling is refused in `casks[0]` and in a variation (P3).

## Findings

### F1 — [wording] release.md and threat-model.md "Not covered" lists leave out the unpinned values. release.md's "any other value fails the job" is broken by a probe.

- Where: `docs/release.md:88` (`cask` row, the end of the cell) and `docs/01-technical-specs/05-security/threat-model.md:100-102`.
- What's wrong: neither layer checks the values of sha256, url, version, arch, name, desc, homepage or livecheck. Task doc §8 and the `cask-sudo-check.mjs` header say so ("Not read …"). The two security docs do not: their "Not covered" lists name only a Homebrew change, parser parity (threat-model only) and local tap edits. release.md also says "any other value fails the job".
- Reproduced: in a scratch tap (XDG_CONFIG_HOME temp, no install), I took the golden `cask-sonoma-sequoia.rb` and set `sha256 arm: :no_check, intel: :no_check` and `url "https://example.invalid/x/v#{version}/…"`. Results: `cask-source-check: ok` (exit 0), `brew info` exit 0, `cask-sudo-check: ok` (exit 0). A cask that passes both checks can therefore download another zip, whose install.sh the postflight runs as root. Only `release-cask.test.mjs`'s golden render comparison and review hold these values.
- Class: a guard's documented limits narrower than the code's real scope.
- Fix (exact text):
  - `docs/release.md:88`. Old: `any other value fails the job). Not covered: what Homebrew does with an allowed call's pinned value (a Homebrew change), and a user editing their local tap.` New: `any other value of these four artifacts, of caveats or of depends_on fails the job). Not covered: the values neither check pins (arch, version, sha256 including :no_check, url, name, desc, homepage, livecheck: a template edit can point the cask at another zip, whose install.sh the postflight then runs as root; only release-cask.test.mjs's golden casks and review hold them), what Homebrew does with an allowed call's pinned value (a Homebrew change), a Ruby other than Homebrew's parsing the file differently from Prism, and a user editing their local tap.`
  - `threat-model.md:100-102`. Old: `Not covered: a Homebrew change to what an allowed call does with its pinned value, a Ruby other than Homebrew's parsing the file differently from Prism, and a user editing their local tap (they already have sudo).` New: `Not covered: the values neither check pins (arch, version, sha256 including :no_check, url, name, desc, homepage, livecheck), so a template edit can point the cask at another zip whose install.sh the postflight runs as root (held only by release-cask.test.mjs's golden casks and review); a Homebrew change to what an allowed call does with its pinned value; a Ruby other than Homebrew's parsing the file differently from Prism; and a user editing their local tap (they already have sudo).`

| shape (both layers, real brew)    | result                         |
| --------------------------------- | ------------------------------ |
| sha256 `:no_check` both arches    | source ok, JSON ok             |
| url host changed                  | source ok, JSON ok             |
| version string changed            | not pinned (header "Not read") |
| desc/name/homepage changed        | not pinned (header "Not read") |
| livecheck strategy symbol changed | not pinned (header "Not read") |

## Probes

P1: source check, one shape inserted after `app` (or whole-file), `brew ruby cask-source-check.rb`. Refused (exit 1) with a named reason:

| shape                                                                                                                                                               | result                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| `&&`, `if` mod, `rescue` mod, `def`, `super`, `yield`                                                                                                               | refused                   |
| `BEGIN {}` before, `END {}` after the cask                                                                                                                          | refused (statement count) |
| `&:to_s` block arg, `app("x") { }` brace block                                                                                                                      | refused                   |
| a nested `cask "x" do end`, `send(:system)`, a top-level `run`                                                                                                      | refused                   |
| `caveats "x"`, `preflight_steps`, `on_macos`, `on_arm { app }`, `on_arm { postflight_steps }`                                                                       | refused                   |
| interpolations: nested `"#{"#{version}"}"`, `#{version; \`id\`}`, `#{(\`id\`)}`, `#@x`, `#$0`, `#{version { }}`, `#{version&.to_s}`, `"a" "#{\`id\`}"`, `%W[a#{…}]` | refused                   |
| `:"#{…}"`, `%x()`, backtick heredoc, interpolated regexp, lambda, range, constant, `__FILE__`, `defined?`, parenthesised assignment                                 | refused                   |
| `"macos" =>` string key, `**{}` splat                                                                                                                               | refused                   |
| `env:` on run, `base:` on if_path_exists, a nested guard                                                                                                            | refused                   |
| `cask` token interpolated, `cask "…", x: 1`                                                                                                                         | refused                   |
| livecheck `_1` / `it` (implicit block params)                                                                                                                       | refused                   |

Passed the source check (expected or harmless; second-layer result in P2): `cask(...)` in parens, a BOM, CRLF, `# encoding: binary`, `__END__` plus data, `%s(sonoma)`, `?a`, `#{version()}`, a duplicate `postflight_steps` (do or brace), a duplicate `uninstall`, `zap trash: [{sudo: true}]`, `zap trash: %w[]`, `depends_on macos: {executable:…}`.

P2: real brew (scratch tap `rev048/probe`, XDG_CONFIG_HOME temp, `brew info --json=v2 --variations`, then cask-sudo-check):

| shape                                                               | result                                     |
| ------------------------------------------------------------------- | ------------------------------------------ |
| golden, cask_paren, bom, crlf, encoding_magic, end_data, sym_dsym   | info 0, JSON ok (same artifacts as golden) |
| duplicate postflight_steps / brace postflight / duplicate uninstall | JSON exit 1 "appears more than once"       |
| `zap trash: [{sudo: true}]`, `zap trash: %w[a b]`                   | JSON exit 1 (zap twice)                    |
| `depends_on macos: {executable…}`                                   | brew refuses the cask (invalid macos)      |
| `desc ?a` (second desc)                                             | brew refuses the cask                      |

P3: JSON check, golden `brew info` JSON with one edit:

| shape                                                                                                             | result           |
| ----------------------------------------------------------------------------------------------------------------- | ---------------- |
| zap executable `/usr/bin/sudo`; `sh -c "sudo …"`; `script.sudo: true`; an extra trash path; an extra `delete` key | exit 1           |
| a variation's zap executable `/usr/bin/sudo`                                                                      | exit 1           |
| depends_on cask / formula / arch, top level and in a variation                                                    | exit 1           |
| caveats `"x"`, caveats missing, a variation with a caveats key                                                    | exit 1           |
| depends_on missing or an array; variations missing                                                                | exit 1           |
| sudo on the xattr step; an extra `delete` in uninstall                                                            | exit 1           |
| `variations: {}`                                                                                                  | exit 0 (note N1) |

P4: install.sh (unchanged since r1) on a fake bundle with a stub helper-install.sh. `SUDO_UID` 501, 0 or `abc` is passed on as `--allowed-uid` under `env -i` (BASH_ENV dropped; the real helper-install.sh refuses 0 and non-decimal values, r1 P1–P10). An empty or unset `SUDO_UID`: exit 2. Two arguments: exit 2.

P5: Homebrew source. `stdout_path` is written by the unprivileged brew process (`output_path.write`, install_steps.rb:1302) into `cask.temp` (`Dir.mktmpdir`), so the root step writes no marker file. The cask loader is `instance_eval(path.read(encoding: "UTF-8"))` under Ruby 4.0.10, whose parser is Prism (gem 1.9.0 for the check).

## Notes (non-blocking)

- N1 accept: `variations: {}` passes cask-sudo-check. Homebrew always emits the OS variations with `--variations`, and the source check refuses artifacts inside `on_*`, so an empty object cannot hide a root step.
- N2 accept: install-test.sh (AC 2, AC 3, the CI half of AC 4) refuses to run off GitHub Actions. It needs the `workflow_dispatch` dry run plus hand checks H1–H4, as in round 1. The orchestrator must see that run green before merge.
- N3 accept: the cask-source-check header says interpolations are only `#{version}`/`#{arch}`/`#{appdir}`; `#{version()}` also passes. It is the same reader call, so harmless.

## Commands run

| command                                                                                                                                                   | exit                                      |
| --------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `git fetch origin`; `git diff origin/dev...HEAD`                                                                                                          | 0                                         |
| `node scripts/test-evidence.mjs check --app app --task-doc …048…md`                                                                                       | 1 (reuse: no)                             |
| `make x CMD="node --test …7 release test files"`                                                                                                          | 0 (535 pass)                              |
| `make security`                                                                                                                                           | 0                                         |
| `node scripts/claims-scan.mjs`                                                                                                                            | 0                                         |
| P1: `brew ruby cask-source-check.rb` × 62 shapes                                                                                                          | per table                                 |
| P2: `brew tap-new --no-git rev048/probe`, `brew trust --cask`, `brew info --cask --json=v2 --variations`, cask-sudo-check × 15; `brew untap rev048/probe` | per table; untapped, no install/uninstall |
| P3: cask-sudo-check × 20 edited JSON                                                                                                                      | per table                                 |
| P4: fake-bundle install.sh × 7                                                                                                                            | per text                                  |
| Homebrew source reads (install_steps.rb, cask_loader.rb, cask.rb)                                                                                         | 0                                         |
