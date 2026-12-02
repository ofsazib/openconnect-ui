# 034 — review log, round 2, merge re-check

verdict: FAIL
mode: merge
pass_sha: a527c7bc6a8a2bc8c3f3509ce3425b15bf93802d

Scope: merge commit a527c7b (origin/dev f306382, task 029.01, merged into c0947ec after the round-2 PASS at 16b9c0b). `review` paths: README.md, crates/helper/tests/install_script.rs, requirements.md, app.md, lessons.md, packaging/app-helper-install.sh. run: quick: no preflight, no baseline, no `test-related`; full gate not run, by policy.

## Tests

| run | result |
| --- | --- |
| `cargo fmt --all --check` | **fails**: `crates/helper/tests/install_script.rs:2980` unclosed delimiter (F1) |
| `cargo clippy -p agent -p ocui-core --all-targets … -D warnings` | pass |
| `cargo clippy -p helper --lib --bins --tests …` | **fails**: `could not compile helper (test "install_script")` (F1) |
| `cargo nextest run -p helper --test install_script` | **cannot build** (F1): neither 034's G6 tests nor 029.01's IS-* tests run |
| `cargo nextest run -p helper --lib --test self_removal_e2e` (after `cargo build -p ocui-test-support --bins`) | 214 / 214 pass |
| `cargo nextest run -p ocui-core --lib -E 'test(/self_removal\|uninstall\|helper_setup\|ui_model::helper/)'` | 65 / 65 pass |
| `cargo nextest run -p agent --lib --test helper_setup_flow --test keychain_store` | 262 / 262 pass |

## Findings (most severe first)

### F1 — the conflict resolution in `install_script.rs` dropped a closing brace, so the test binary does not compile

- `crates/helper/tests/install_script.rs`: `fn uninstall_wrapper_as_a_program_ignores_shell_startup_variables()` (line 2766) has lost its final `}`. After `"the other side: /bin/bash <script> reads BASH_ENV"\n    );` (≈ line 2799), the file goes straight on to `// ---- Task 029.01 IS-*: …` and `impl Env {`. At the merged HEAD, `cargo fmt --check` fails with `unclosed delimiter` (2980:3), and `install_script` does not compile. So the merged tree's `make check` is red. Neither 034's G6 permanent tests (round-1 F1) nor 029.01's `installed-by.toml` tests (IS-*) can run.
- Reproduced: `make x CMD="cargo fmt --all --check"` → `error: this file contains an unclosed delimiter --> crates/helper/tests/install_script.rs:2980:3 … 2766 | fn uninstall_wrapper_as_a_program_ignores_shell_startup_variables() { - unclosed delimiter`.
- Fixed looks like: a `}` line after that `);`. Then `cargo fmt --all --check`, `cargo clippy -p helper --all-targets … -D warnings` and `cargo nextest run -p helper --test install_script` all green. That run includes `wrappers_run_no_program_from_the_callers_path`, whose 034 `expected_argv` now carries `--app-path <canonical app>`. That merged `expected_argv` change looks right but could not be run.
- Class: a conflict resolution that keeps "both sides appended at the end of a file". Siblings checked:

| shape | result |
| --- | --- |
| `install_script.rs` end-of-file append | **brace lost** |
| conflict markers anywhere in the merged tree (`git grep`) | none |
| `bash -n` on every `packaging/*.sh`, `scripts/*.sh`, `scripts/release/*.sh` | pass |
| `packaging/app-helper-install.sh` (header conflict) | body intact; probe below |
| README.md, app.md, requirements.md, lessons.md, helper-install.sh: every line dev added survives the merge | yes (sorted added-line compare) |

### F2 — [wording] Known limit 10 is stale: merged 029.01 removes `installed-by.toml` on uninstall

- `docs/03-backlog/tasks/dev-done/p03-hardening-release/034-homebrew-release-ci-builds-ad-hoc-apps-publishes-a-github-release-and-updates-the-tap.md:157-158`. Merged `helper-install.sh uninstall` (`release_kill_switch`) runs `remove_file "$INSTALLED_BY"`. Probe: `helper-install.sh uninstall --bundle-id dev.ofsazib.openconnect-ui --prefix <tmp> --dry-run` with a record present prints `+ rm -f …/installed-by.toml`.
- old → new: `  10. 029.01's \`installed-by.toml\` is not merged; the uninstall removes it once 029.01 adds it to\n     \`helper-install.sh uninstall\`.` → `  10. (Resolved by 029.01, merged: \`helper-install.sh uninstall\`, run by the cask's \`uninstall.sh\`, removes \`installed-by.toml\`.)`
- Also `README.md:32`: `openconnect copy, the kill switch's pf anchor rules and state file) and removes the app.` → `openconnect copy, the kill switch's pf anchor rules and state file, and the installing app's record \`installed-by.toml\`) and removes the app.`

### F3 — [wording] after 029.01's in-app Uninstall (or dragging the app to the Trash), `brew uninstall` / `brew upgrade` fail unless `--force`

- 029.01 moves the app itself to the Trash. The cask's `uninstall script:` executable is `#{appdir}/OpenConnect UI.app/Contents/Resources/helper/uninstall.sh`. Homebrew 7.0.16 (`cask/artifact/abstract_uninstall.rb:649-652`) raises `CaskError` when that file is missing, unless `force`. So the README claim at line 30 (`brew uninstall --cask` "quits the app … and removes the app") and the `--zap` line fail in that state. The fix needs no code: the Helper is already gone (029.01's uninstall and self-removal), and only Homebrew's record is left. Note: I did not check what `brew upgrade` passes as `force`; I am inferring that it fails too.
- Reproduced (probe, no brew state changed): `brew ruby` with a content-loaded cask whose uninstall script path is missing, calling `uninstall_phase(command: SystemCommand, force:)`. With `force=false`: `Cask::CaskError: uninstall script /Applications/…/uninstall.sh does not exist.`; with `force=true`: `Warning: … does not exist; skipping.`, no error.
- old → new, `README.md:35`: `  items of the service \`dev.ofsazib.openconnect-ui\` (at most 500).` → `  items of the service \`dev.ofsazib.openconnect-ui\` (at most 500). For an app installed with Homebrew, uninstall with \`brew uninstall --cask\`: after Settings → \`Uninstall OpenConnect UI…\` or moving the app to the Trash, Homebrew still lists the cask, and \`brew uninstall\` / \`brew upgrade\` stop with "uninstall script … does not exist"; run \`brew uninstall --force --cask openconnect-ui\` (add \`--zap\` to also remove settings, logs and Keychain items) to clear it.`
- Siblings: in-app Uninstall → brew uninstall (fails); app dragged to the Trash → brew uninstall (fails, same check); `--zap` (runs after `uninstall`: blocked by the same error); `brew uninstall --force` (skips, ok); Helper self-removal after the app is gone (029.01, removes the Helper; no conflict with the cask).
- Possible defer (not required here): the in-app Uninstall could detect a Caskroom install and point the user to `brew uninstall`.

## Requested checks

| check | result |
| --- | --- |
| G6 on merged `install.sh`: no PATH lookup before the exec | holds. `RECORD=(…)`, `case`, `${RECORD[@]+…}` are builtins / expansions. Probe: `dirname plutil bash env cd pwd` planted first on PATH → none ran; argv `… --allowed-uid 501 --app-path <real app>`; under `…/AppTranslocation/…` no `--app-path` |
| merged `uninstall.sh` (unchanged by the merge), planted PATH | none ran; argv `uninstall --bundle-id a.b` |
| in-app uninstall (029.01) through 034's `uninstall.sh` | works. The Agent runs `/bin/bash '<uninstall.sh>'` (`applescript.rs:172`), so the shebang's `-p` does not apply and `env -i` gives helper-install.sh `PATH` only. helper-install.sh `uninstall` reads no environment variable (`SUDO_UID` is install-only, line 265). The 029.01 agent / core / helper lib tests pass. The wrapper tests themselves are blocked by F1 |
| cask `zap` vs `installed-by.toml` | the record is root's, under `/Library/Application Support/<id>`, and `uninstall.sh` removes it. `zap trash:` covers `~/Library/…` only, so the cask needs no new path |
| §3 Out of Scope; other 034 claims | unchanged by the merge |

## Not re-reviewed

029.01's own code (agent / core / helper src): merge-recheck verdict `scripted`. Only its tests were run (above).

## Commands run

| command | exit |
| --- | --- |
| `git pull --ff-only origin task/034-…` | 0 |
| `make x CMD="cargo fmt --all --check"` | 1 (F1) |
| `make x CMD="cargo clippy -p agent -p ocui-core --all-targets … && cargo clippy -p helper --lib --bins --tests …"` | 101 (install_script does not compile) |
| `make x CMD="cargo nextest run -p helper --lib --test self_removal_e2e …"` (first try, without the fake binary) | 100 (`fake-openconnect missing`: environment, not the code) |
| `make x CMD="cargo build -p ocui-test-support --bins && cargo nextest run -p helper --lib --test self_removal_e2e && cargo nextest run -p ocui-core --lib -E … && cargo nextest run -p agent --lib --test helper_setup_flow --test keychain_store"` | 0 (214, 65, 262 pass) |
| `bash -n` on the packaging and release scripts; `git grep` conflict markers | 0 / none |
| G6 probes on the merged wrappers (temp dir, removed) | as above |
| `helper-install.sh uninstall --prefix <tmp> --dry-run` (record present) | prints `rm -f …/installed-by.toml` |
| `brew ruby` uninstall-script probe (content-loaded cask, no install) | `CaskError` without force; skip with force |
