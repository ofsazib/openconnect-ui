# 034 — review log, round 3 (scoped)

verdict: PASS (scoped)
mode: scoped
pass_sha: 63f7987f299d7a0633e3c883cd8f0004ef5663c1

Scope: `034-log-rev-r2-merge.md` F1 (fixed in 1bec337), plus F2 / F3 wording (9b857f2) and the Prettier pass on README.md in 1bec337. run: quick; full gate not run, by policy; no `test-related`.

## Tests

| run | result |
| --- | --- |
| `cargo build -p ocui-test-support --bins && cargo fmt --all --check && cargo clippy -p helper --all-targets --all-features --locked -- -D warnings && cargo nextest run -p helper --test install_script` | 0; fmt and clippy clean; install_script 48 / 48 pass (034's G6 tests and 029.01's IS-* tests included) |

## Scoped findings

| item | check | result |
| --- | --- | --- |
| F1 | 1bec337 adds one `}` line at install_script.rs:2801, closing `uninstall_wrapper_as_a_program_ignores_shell_startup_variables` | fixed; file compiles; tests above pass |
| F2 | task doc Known limit 10 and README:32 | text as given in the merge log; true (uninstall removes `installed-by.toml`, merge-log probe) |
| F3 | README:35-40 Homebrew-after-in-app-uninstall paragraph | text as given; matches the `brew ruby` probe (CaskError without `--force`, skip with it) |
| Prettier on README.md | `diff` of 1bec337^ vs 1bec337 README with runs of spaces / dashes squeezed | identical: only the Helper paths table's cell and separator padding changed (6 rows) |

No blocking findings.

## Not reviewed

Everything outside the scope above (covered by the round-2 PASS at 16b9c0b and the merge re-check at a527c7b).

## Commands run

| command | exit |
| --- | --- |
| `git pull --ff-only origin task/034-…` | 0 |
| `git show 1bec337 9b857f2` (diffs) | 0 |
| `diff <(git show 1bec337^:README.md \| tr -s ' -') <(git show 1bec337:README.md \| tr -s ' -')` | 0 |
| `make x CMD="cargo build -p ocui-test-support --bins --locked && cargo fmt --all --check && cargo clippy -p helper --all-targets … -D warnings && cargo nextest run -p helper --test install_script"` | 0 (48 / 48) |
