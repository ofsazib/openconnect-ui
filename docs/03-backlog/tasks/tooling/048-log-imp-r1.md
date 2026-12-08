# 048 — implementation round 1

## Commands run

| command                                                                                                                                                                                        | exit | SHA                    |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | ---------------------- |
| `make x CMD="cargo test -p helper --test install_script wrapper"` (red before install.sh: 7 failed)                                                                                            | 101  | 0179ca7d + uncommitted |
| `node --test scripts/tests/release-cask.test.mjs` (red before the template: 4 failed)                                                                                                          | 1    | 10809df2 + uncommitted |
| `node --test scripts/tests/release-cask-sudo.test.mjs` (red before the checker: 74 failed)                                                                                                     | 1    | 91bd5fce + uncommitted |
| `node --test scripts/tests/release-workflow.test.mjs` (T17 red before the workflow edit)                                                                                                       | 1    | 95a40140 + uncommitted |
| `brew style` on both rendered goldens, scratch tap `ocui-test/tap`, `XDG_CONFIG_HOME` temp dir                                                                                                 | 0    | 10809df2 + uncommitted |
| `brew info --cask --json=v2 --variations` on both goldens (fixtures `cask-info-*.json`)                                                                                                        | 0    | 10809df2 + uncommitted |
| `cask-sudo-check.mjs` on both captured JSONs → `ok`                                                                                                                                            | 0    | 95a40140               |
| `cask-sudo-check.mjs` on real `brew info` of three test-defined casks: golden + `on_intel` sudo `preflight_steps`; golden + `on_arm` `pkg`; golden + uninstall `delete:` → each refused, named | 1    | 95a40140               |
| `bash -n scripts/release/install-test.sh`; `bash -n packaging/app-helper-install.sh`                                                                                                           | 0    | e21eba26               |
| `shellcheck` install-test.sh, app-helper-install.sh (2 warnings, both pre-existing at the same lines in the old file)                                                                          | 1    | ff60b4b5               |
| `node --test` release-cask, release-cask-sudo, release-workflow, release-install-test, release-local-cask, release-tap (447 pass)                                                              | 0    | e21eba26               |
| `make x CMD="cargo fmt --all --check && cargo clippy -p helper --all-targets --all-features -- -D warnings && cargo test -p helper --test install_script"` (53 pass)                           | 0    | e21eba26               |
| `make x CMD="cargo test -p agent --lib helper_install"` (10 pass)                                                                                                                              | 0    | e21eba26               |
| `make x CMD="cargo test -p agent --test helper_setup_flow"` (18 pass)                                                                                                                          | 0    | 10809df2               |
| `node scripts/release/workflow-lint.mjs .github/workflows`                                                                                                                                     | 0    | e21eba26               |
| `node scripts/merge-recheck.mjs --pre-review` → `continue`                                                                                                                                     | 0    | e21eba26               |
| `node scripts/claims-scan.mjs`                                                                                                                                                                 | 0    | e21eba26               |

| files edited                                                                                                                                          |
| ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `packaging/app-helper-install.sh`                                                                                                                     |
| `packaging/homebrew/openconnect-ui.rb.in`                                                                                                             |
| `scripts/release/cask-sudo-check.mjs` (new)                                                                                                           |
| `scripts/release/install-test.sh`                                                                                                                     |
| `.github/workflows/release.yml`                                                                                                                       |
| `crates/helper/tests/install_script.rs`                                                                                                               |
| `scripts/tests/release-cask.test.mjs`, `release-cask-sudo.test.mjs` (new), `release-workflow.test.mjs`                                                |
| `scripts/tests/fixtures/cask-sonoma.rb`, `cask-sonoma-sequoia.rb`, `cask-info-sonoma.json` (new), `cask-info-sonoma-sequoia.json` (new)               |
| `README.md`, `docs/release.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/01-technical-specs/05-security/threat-model.md`, ADR 0013 |
| `docs/03-backlog/tasks/tooling/048-log-plan.md` (F4 fix, Test table status)                                                                           |

## Not run

| what                                         | why                                                                                                                              |
| -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `make test` (writing run, evidence report)   | run level quick: blocked by the run-level guard                                                                                  |
| `brew audit --cask --strict` locally         | host Command Line Tools too old (brew refuses: "Your Command Line Tools are too outdated"); the CI `cask`/`dry-cask` job runs it |
| `install-test.sh` checks T13, T14, T15, AC 6 | refuses to run off GitHub Actions; first run is the next release dry run (`dry-install-test`)                                    |
| Hand checks H1–H4                            | human, on a Mac (QA notes)                                                                                                       |

## Class sweep

| finding                                                                 | class                                                                               | siblings checked                                                                                                                                                                                                               | fixed / tested                                                                     |
| ----------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------- |
| C2 (root script trusts the caller's environment under `sudo -E`)        | root wrapper run as a program with an inherited environment                         | `uninstall.sh` (already `-p` + `env -i`, task 034); `install.sh` (both modes); `make helper-install` (`sudo bash`, no `-E`, human-run)                                                                                         | install.sh fixed; T5, T6 and `wrappers_run_no_program_from_the_callers_path` row 4 |
| F1, F4 (allow-list keyed on a `sudo` flag, read over one artifact list) | closed allow-list over a structure with several places and implicit root directives | every artifact kind; uninstall directives (`delete`, `rmdir`, `kext`, `pkgutil`, `launchctl`, `quit`, `script`, `early_script`); zap directives; `variations.*.artifacts`; `language_variations`; top-level `casks`/`formulae` | closed shape with pinned values; T16 table (60 refused rows + 3 real-brew probes)  |
| G2 (`$#` and `SUDO_UID` values)                                         | argument and uid source                                                             | `$#` ∈ {0, 1, 2, 3}; `SUDO_UID` unset, empty, 0, abc, -1, 0501, +501, `501 502`, `501\n502`, 4294967295, 99999999999, own uid                                                                                                  | T3, T4, T7                                                                         |

## Notes

| line                                                                                                                                                        | cleared by                                                                                                         |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `app-helper-install.sh` header: "Exit 2 when the argument count is not 0 or 1, when it is 0 and SUDO_UID is unset or empty, or when the script is not in …" | T3, T4, T9                                                                                                         |
| `app-helper-install.sh` header: helper-install.sh's own SUDO_UID branch "is never reached from here" (env -i removes SUDO_UID; --allowed-uid always passed) | T6 (env.log holds no `SUDO_UID`), T3/T8 argv holds `--allowed-uid`                                                 |
| `app-helper-install.sh` header: `-p` ignores BASH_ENV, SHELLOPTS, exported functions run as a program; `/bin/bash <script>` reads BASH_ENV                  | T5 both sides                                                                                                      |
| `cask-sudo-check.mjs` header: the closed lists per artifact and directive, `variations`, `language_variations`, exit codes                                  | T16 rows (one per list member and per refusal), usage rows                                                         |
| `docs/release.md:89` closed list of the cask check                                                                                                          | T16, T17                                                                                                           |
| `docs/release.md:182-185`, README Install/Upgrade: fallback on failed sudo or install step; no-TTY upgrade rolled back; no sudo rights → can't install      | K1, K2, K5 (Homebrew source, reviewer-confirmed); the fallback path itself: T14 (CI)                               |
| `install-test.sh` header: helper-install.sh "fails (exit 1) before it writes any Helper file" with a file at `/Library/Logs/<id>`                           | `helper-install.sh do_install` (only `ensure_dir` on existing system dirs before the `$LOG_DIR` refusal); T14 (CI) |
| threat-model addition (cask path, `-p`, `env -i`, closed-list check)                                                                                        | T5, T6, T16, T17                                                                                                   |
| ADR 0013 consequence line, app.md helper bullet                                                                                                             | descriptive of the template (T1) and install.sh (T3)                                                               |

| note for the orchestrator                                                                                                                                                                                                      |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `brew info --json=v2` includes `variations` only with `--variations` (Homebrew `cmd/info.rb`); the check requires the key, so a CI line without the flag fails (row "no variations"). The CI line and plan use `--variations`. |
| Fixtures `cask-info-*.json` are captures (pretty-printed) of real brew output; they carry `tap: ocui-test/tap` and an `installed_time`, which the check ignores.                                                               |
| Plan Test table rows for install-test.sh checks are `N/A — CI dry run only`; they run first in the next release dry run.                                                                                                       |
| Wording fix: the earlier plan text said `cask-info.json` / two workflow lines; the build uses two fixtures and three lines (`read -r id`, `brew info … --variations`, the check).                                              |
