# 039 — implementer round 1

run: quick · mode: build · SHA e7c6288

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all -- --check && cargo clippy -p ocui-core -p ocui-test-support --all-targets --offline -- -D warnings && cargo nextest run -p ocui-core --test boundaries --offline"` (5/5 pass) | 0 | e7c6288 |
| `make x CMD="cargo nextest run --workspace --offline -E 'package(helper) & binary(xpc_e2e)'"` (12/12 pass) | 0 | e7c6288 |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` | 0 | e7c6288 |
| `make security-db` | 0 | e7c6288 |
| `make security`: gitleaks, osv-scanner and semgrep clean; cargo audit and cargo deny fail on `error[yanked]: sha2 0.11.2` in `Cargo.lock` and `crates/it/Cargo.lock` | 2 | e7c6288 |
| `node scripts/claims-scan.mjs` (14 lines) | 0 | e7c6288 |

Files edited: `crates/core/tests/boundaries.rs`, `crates/test-support/Cargo.toml`, `docs/03-backlog/tasks/tooling/039-log-plan.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `make security` green | sha2 0.11.2 is yanked on crates.io. Both lockfiles are unchanged from origin/dev (`git diff origin/dev -- Cargo.lock crates/it/Cargo.lock` is empty), so dev has the same failure. Bumping the lockfiles (`cargo update -p sha2`, a network step) is outside Section 2 of this task |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| stale closed list (quick-xml) | boundary test's closed list misses a merged dependency | both closed-list tests, read against `cargo metadata` | core: quick-xml added; test-support: nix and sha2 (task 031) were also missing and are added; both tests pass |
| Apple-only crate untargeted in test-support | Apple-only dependency outside a macOS target table | `grep -n block2 crates/*/Cargo.toml`: agent (already in the macOS table), helper (untargeted; helper is not OS-neutral, out of scope), test-support (moved) | `closed_list_check_refuses_each_unlisted_shape`, 8 rows covering every target kind |

## Notes

| line | cleared by |
| --- | --- |
| test-support/Cargo.toml:32 "allows block2 only under this target" | `test_support_depends_only_on_its_closed_list` and the (block2, None) and (block2, cfg(unix)) rows of `closed_list_check_refuses_each_unlisted_shape` |
| plan:10–12 target rules | `closed_list_check_refuses_each_unlisted_shape`, all 8 rows |
| plan:13 "quick-xml's only normal dependency is memchr" | `cargo tree -p ocui-core -e normal` output. The check is one-off, so it is listed under the plan's Known limits |
| plan:15 "xpc-probe is dev-only and never bundled" | the crate's own docstring and app.md's layout row. The rewording is the plan's rationale, not a code claim |
| plan:21–22 guard rows | the two boundary tests |
| plan:32, 34, 35 test rows | the named tests (pass) |
| plan:62–63 Known limits | written as Known limits |
| plan:82 "every AC, §8 and §13 line has a row" | the Test table |

| for the orchestrator | |
| --- | --- |
| doc issue | §1 and §2 name only block2 for test-support. On dev, nix and sha2 (task 031, `0fbe052`) also fail `test_support_depends_only_on_its_closed_list`. I added both with a reason naming 031 |
| design choice | block2 stays in test-support as a `cfg(target_os = "macos")` dependency (AC 2's exception). I did not move it into helper: xpc-probe would become a `[[bin]]` of the shipped helper package |
| blocker | `make security` fails on a yanked sha2 0.11.2 in both lockfiles. This comes from origin/dev and needs a lockfile bump task (or an orchestrator ruling to bump it here) |
| xpc_e2e invocation | `-p helper --test xpc_e2e` alone fails with "fake-openconnect missing … run the tests with --workspace". Use the `--workspace` form above |
