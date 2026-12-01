# 034 — implementation log, round 2 (fix, size full, approach change)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`, origin/dev not moved) | 3a628d9 |
| `make x CMD="cargo fmt --all --check && cargo clippy -p helper --all-targets --all-features --locked -- -D warnings && cargo nextest run -p helper --test install_script && node --test scripts/tests/release-workflow.test.mjs"` | 0 (nextest 42 / 42; node 220 / 220) | 3a628d9 (clean) |
| `make x CMD="node --test scripts/tests/release-workflow.test.mjs"` (after the header-only commit) | 0 (220 / 220) | 243cafa (clean) |
| `make security` | 0 (`security: all scanners passed`) | 243cafa (clean) |
| `node scripts/claims-scan.mjs` | 0 (270 lines) | 243cafa |
| red check: new Rust tests against the round-1 wrappers (`git show HEAD:…` copies, restored) | 100 (`a planted program ran: dirname`; startup-variables test failed) | 8805961 + uncommitted |
| red check: `uninstall.sh` without the `./` prefix line, `CDPATH` row | 100 (restored) | 8805961 + uncommitted |
| `node scripts/release/workflow-lint.mjs .github/workflows` | 0 (`2 files ok`) | 243cafa |

Files edited: `scripts/release/workflow-lint.mjs`, `scripts/tests/release-workflow.test.mjs`, `packaging/app-helper-uninstall.sh`, `packaging/app-helper-install.sh`, `crates/helper/tests/install_script.rs`, `.github/workflows/release.yml` (header comment), `034-log-plan.md` (G2 / G6 rows, two Test table statuses, `## Fix Round 2`).

## Not run

| what | why |
| --- | --- |
| `test-related`, `test`, preflight, `check` | run level quick |
| `crates/agent/tests/bundle_check.rs` | the wrappers are copied byte for byte and compared with `cmp` against their sources; no assertion on their content; no Rust or shell change touches it |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F1 | a privileged script runs a program found through the caller's environment (PATH, BASH_ENV, SHELLOPTS, exported functions, CDPATH) | `app-helper-uninstall.sh`, `app-helper-install.sh`, `helper-install.sh` (under the wrappers' PATH / `env -i`), cask `zap` (`/bin/sh`, user), `postflight` (`/usr/bin/xattr`, user) | both wrappers fixed; `wrappers_run_no_program_from_the_callers_path` (every system program name + `ocui-test-tool` planted; `/bin/bash <script>`, as a program, relative, `CDPATH`), `uninstall_wrapper_as_a_program_ignores_shell_startup_variables` |
| F2 | a token context reached by an expression form the lint does not parse | every string and key of every workflow file; `if` values without `${{` | `TOKEN_WORD` deleted; closed grammar; 31 refused × 4 sites, 10 allowed × 4 sites, `if`, site and key rows |

## Notes

| item | detail |
| --- | --- |
| approach picks | F1 / G6: safe by construction. F2 / G2: closed list plus stated limits (plan _Fix Round 2_) |
| G2 default branches | `tokenize` last branch (`'<c>' is not part of the allowed grammar`), `checkExpression` function / context / `github.<field>` branches, `expressionsOf` unterminated; tested with `ocuiTestContext`, `ocuiTestFn`, `github.ocui_test_field`, `~` |
| G6 default | no lookup before `PATH` is replaced; tested with every name of the four system dirs plus `ocui-test-tool` |
| behaviour change | plain text naming `github.token` / `secrets` outside an expression now passes (round 1 refused it; it reads nothing); stated in the lint header and the plan |
| stated limit (G6) | `-p` applies only when run as a program (Homebrew); as `/bin/bash <script>` (the Agent, env PATH only) `BASH_ENV` is read: the test asserts both sides |
| top-FAIL 1: hostile `${{github.token}}` without spaces | refused (row added) |
| top-FAIL 2: `}}` inside a string literal hiding a second expression | refused (row) |
| top-FAIL 3: same-named app reached through `CDPATH` | refused by `./` prefix (row; red without it) |
| claim `release.yml:4-6` ("named only at the lint's TOKEN_SITES") | cleared by the 4-site refusal table + `refused: github.TOKEN at the publish GH_TOKEN site` |
| claim `workflow-lint.mjs:16-30` (grammar, limits) | cleared by the refused / allowed tables, key rows, `if` rows |
| claim `app-helper-uninstall.sh:9-14` (no PATH program before exec; `-p`) | cleared by the two new Rust tests |
| claim `app-helper-install.sh:10-12` | cleared by `wrappers_run_no_program_from_the_callers_path` (install.sh row) |
| claim `app.md:182` ("which job sees `TAP_TOKEN`") | unchanged; holds: `secrets` is not in CONTEXTS, so only the tap site names it |
| 243cafa | comment-only reflow of the lint header after the Rust run at 3a628d9; node tests rerun there |
