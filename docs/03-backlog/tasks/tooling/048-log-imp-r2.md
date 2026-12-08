# 048 — implementation round 2 (fix)

run: quick · risk: high · mode: fix · size: full · approach: change (closed list plus stated limits, at the Ruby source; plan _Fix Round 2_)

## Commands run

| command                                                                                                                                                                                                                                            | exit                                                                     | SHA      |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | -------- |
| `make x CMD="node --test scripts/tests/release-cask-source.test.mjs release-cask-sudo release-cask release-workflow release-install-test release-local-cask release-tap readme oss-files"` (full paths)                                            | 0 (612 pass)                                                             | dca6a748 |
| `make x CMD="node scripts/release/workflow-lint.mjs .github/workflows && bash -n scripts/release/install-test.sh && brew ruby -e '…compile_file' cask-source-check.rb && node --check cask-sudo-check.mjs && prettier --check docs/user-guide.md"` | 0                                                                        | dca6a748 |
| `make security-db` then `make security`                                                                                                                                                                                                            | 0 / 0 (all scanners passed)                                              | dca6a748 |
| red check: T16 against fb7a60b1's `cask-sudo-check.mjs` (temp copy)                                                                                                                                                                                | 1 (33 new rows fail)                                                     | fb7a60b1 |
| real-brew probe: scratch tap `ocui048/probe` (`XDG_CONFIG_HOME` temp, `HOMEBREW_NO_AUTOREMOVE=1`), golden + `caveats "probe text"` / `depends_on cask:`; `brew info --json=v2 --variations`; both checks; `brew untap`                             | source 1/1, JSON 1/1, golden JSON 0; untapped (no install, no uninstall) | dca6a748 |
| `/usr/bin/ruby cask-source-check.rb x` (no Prism)                                                                                                                                                                                                  | 2                                                                        | dca6a748 |
| shellcheck install-test.sh                                                                                                                                                                                                                         | 1 (SC2337, SC2034 only, both on origin/dev)                              | dca6a748 |
| `node scripts/merge-recheck.mjs --pre-review`                                                                                                                                                                                                      | 0 `continue`                                                             | dca6a748 |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                     | 0 (list below)                                                           | dca6a748 |

Files edited: `scripts/release/cask-source-check.rb` (new), `scripts/tests/release-cask-source.test.mjs` (new), `scripts/release/cask-sudo-check.mjs`, `scripts/tests/release-cask-sudo.test.mjs`, `.github/workflows/release.yml`, `scripts/tests/release-workflow.test.mjs`, `scripts/release/install-test.sh`, `README.md`, `docs/user-guide.md`, `docs/release.md`, `docs/01-technical-specs/05-security/threat-model.md`, `048-log-plan.md`.

## Not run

| what                            | why                                                   |
| ------------------------------- | ----------------------------------------------------- |
| preflight, test-related         | run level quick                                       |
| `make test` writing run         | run level quick (run-level guard)                     |
| install-test.sh (T13–T15, T18i) | refuses off GitHub Actions; workflow_dispatch dry run |
| `brew audit --cask --strict`    | host CLT too old (round 1); runs in the CI cask job   |
| hand checks H1–H4               | human, on a Mac                                       |

## Class sweep

| finding           | class                                                              | siblings checked                                                                                                                                                                                                                                   | fixed / tested                                                               |
| ----------------- | ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| F5                | allow-list over a derived form (JSON) dropping root-capable inputs | every Ruby construct kind: stanzas, flight blocks, on_* blocks, receivers, bare Kernel calls, send/eval, backticks, assignments, def, if, BEGIN, interpolation, splats, block args, keyword keys per call, nested hash keys, file-level statements | G1a closed list at the source; T18 (63 rows + test-defined `ocui_test_call`) |
| sec F1 zap        | allow-list entry too wide                                          | uninstall (already pinned), postflight (pinned), app (pinned), zap (now pinned)                                                                                                                                                                    | T16 zap ×20                                                                  |
| sec F1 depends_on | unchecked place in the structure                                   | casks[0] keys read by G1b: artifacts, variations, language_variations, caveats, depends_on; variation keys now closed                                                                                                                              | T16 ×13; other casks[0] keys not read → K9                                   |
| G1 wiring         | a check after brew already loaded the cask                         | cask, dry-cask, install-test.sh, tap job (pushes the checked artifact), local-cask.mjs                                                                                                                                                             | T18w, T18i                                                                   |

## Notes

### Claims list (diff lines of this round)

| line                                                                    | cleared by                                                                    |
| ----------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| threat-model.md:95-102 two layers, "Not covered: …"                     | T18, T16; limits written there (K10–K12)                                      |
| release.md:88 `cask` row (source closed list; JSON pins; "Not covered") | T18, T18w, T16; limit in the row                                              |
| release.md:182, 184 (round 1)                                           | unchanged; round 1                                                            |
| user-guide.md:26-31, 36-40, 66-67 (Install, Upgrade, fallback prompt)   | round 1 D7/D10 text re-applied (T13/T14 CI, H1–H3); limits K1, K2 in the text |
| README.md:55-57                                                         | same                                                                          |
| cask-sudo-check.mjs:1-27 header                                         | T16 rows per pin; "Not read" list = K9                                        |
| cask-source-check.rb header ("Any other node … is refused")             | T18 default-branch row `ocui_test_call` + 62 rows                             |
| install-test.sh:12-13                                                   | T18i (CI)                                                                     |
| app-helper-install.sh lines                                             | round 1 (unchanged)                                                           |
| test-file comments                                                      | describe their own rows                                                       |

### For the orchestrator — proposed task doc text

- §8 Known limits, append: "The release jobs check the rendered cask in two layers: its Ruby source (Prism, `cask-source-check.rb`: a closed list of DSL calls with literal arguments) before brew loads it, and Homebrew's JSON form (`cask-sudo-check.mjs`: app, postflight, uninstall, zap pinned; no caveats; depends_on only macos). Not covered: a Homebrew release giving an allowed call or pinned value a new root effect; a Ruby other than Homebrew's parsing the file differently from Prism; JSON keys other than those pinned (values of arch, version, sha256, url, name, desc, homepage, livecheck); a user editing their local tap."
- §8b Allow-list, replace "the cask test fails on any other `sudo: true` command in postflight" with "…; `cask-source-check.rb` refuses any call, key or node outside its closed list, and `cask-sudo-check.mjs` any root-capable value other than the template's".
- §13 Desktop 1, append: "`cask-source-check.rb` on the rendered cask passes; each refused construct row fails."

### PR human-review notes (security_sensitive)

- Review `CALLS`, `HASH_KEYS`, `INTERPOLATED` in `scripts/release/cask-source-check.rb`: each entry widens what Ruby the cask may hold; a template change that needs a new call must edit this table.
- Review `POSTFLIGHT`, the uninstall pin and `zapOf` in `cask-sudo-check.mjs` against the template.
- Remaining risk (accepted by design): K10 Homebrew semantics of allowed calls; K11 parser parity (Prism on Homebrew's Ruby 4.0); K12 local tap edits, same-user swap of install.sh before sudo; `HOMEBREW_SUDO_THROUGH_SUDO_USER` (round 1).
- G1a needs `brew` (Prism ships with Homebrew's Ruby); the new test spawns `brew ruby` (≈0.7 s per run, 5 runs).

### Other

- architecture.md:5 "(the Helper installed through the administrator prompt, task 029)" left as is: still true for the app path; the orchestrator may add "or the cask's postflight (task 048)".
- README, release.md, threat-model.md were already not prettier-clean on origin/dev; user-guide.md is clean.
- No brew install/uninstall run this round; the probe only tapped, ran `brew info`, untapped.
