# 039 — reviewer round 1

verdict: PASS
mode: normal
pass_sha: 888d4a3

run: quick. Full gate not run, by policy. test-related not run (run: quick). Scoped to the diff.

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## New tests

- `cargo fmt --check`, `cargo clippy -p ocui-core -p ocui-test-support --all-targets -D warnings`, `cargo nextest run -p ocui-core --test boundaries`: 5/5 pass (incl. `closed_list_check_refuses_each_unlisted_shape`, `core_has_no_os_or_runtime_dependency`, `test_support_depends_only_on_its_closed_list`).
- xpc_e2e (§13 line 2): my run of `cargo nextest run --workspace -E 'package(helper) & binary(xpc_e2e)'` was refused by the session's permission classifier. Instead: `cargo build -p ocui-test-support --bins` (xpc-probe builds with block2 from the macOS table) and `cargo metadata` shows the resolved dependency set unchanged on macOS. The implementer logged 12/12 at e7c6288; the source is unchanged since.
- 4.2 test-related: not run (run: quick).

## Findings

None blocking.

## Probes

| probe                                                                   | result                                                                                                                 |
| ----------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `cargo metadata` target string for `cfg(target_os="macos")` (no spaces) | normalized to `cfg(target_os = "macos")`, matches `MACOS`, so it is allowed as intended                                |
| target triple table `aarch64-apple-darwin`                              | target `"aarch64-apple-darwin"`, hits the `Some(_) => true` arm: refused (fails closed)                                |
| `cfg(all(target_os = "macos"))`                                         | kept verbatim, refused (fails closed)                                                                                  |
| `cfg(unix)` table                                                       | refused (default arm)                                                                                                  |
| real metadata, ocui-test-support                                        | block2 only with target `cfg(target_os = "macos")`; nix, sha2, tempfile, tokio, tracing, tracing-subscriber untargeted |
| real metadata, ocui-core                                                | all untargeted; quick-xml is listed; build dep toml is not checked by the normal-kind filter (same as before)          |
| `cargo tree -p quick-xml -e normal`                                     | memchr only (plan claim holds)                                                                                         |
| block2 used outside xpc-probe in test-support                           | no, only `src/bin/xpc-probe.rs:40`                                                                                     |
| Cargo.lock / crates/it/Cargo.lock in diff                               | untouched (KF-019 applies)                                                                                             |

## Notes (non-blocking)

- accept: §2 prefers moving the block2 helper out of test-support. The plan takes AC 2's stated exception (macOS target table plus closed-list entry) and gives a reason (an xpc-probe `[[bin]]` would sit in the shipped helper package). The deviation is justified.
- accept: nix and sha2 (task 031) were added to test-support's list beyond the task doc's scope. Without them AC 1 fails. The reason comment names 031.
- accept: §8 marked N/A. The boundary test checks direct dependencies only (`--no-deps`, as before this diff), and the Known limits section records it. quick-xml → memchr was checked by hand.
- note: the plan's Test table line 35 names `cargo nextest run -p helper --test xpc_e2e`, which the impl log says fails without `--workspace`. This is a log, not a product doc, so it is not a finding.
- note: clippy reports an existing config warning (`clippy.toml:21` `nix::sys::socket::sockopt::LocalPeerPid` not reachable). It does not come from this diff.
- defer: helper's untargeted block2 is out of scope (plan Siblings).
- `make security`: not re-run by me. The impl log shows gitleaks, osv-scanner and semgrep clean, with cargo audit and deny failing only on KF-019. The lockfiles are unchanged by this diff.

## Commands run

| command                                                                                                                                                                                          | exit                                       |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------ |
| `git fetch origin`                                                                                                                                                                               | 0                                          |
| `git diff origin/dev...HEAD`                                                                                                                                                                     | 0                                          |
| `node scripts/test-evidence.mjs check --app app --task-doc …039-….md`                                                                                                                            | 1 (reuse: no)                              |
| `make x CMD="cargo fmt --all -- --check && cargo clippy -p ocui-core -p ocui-test-support --all-targets --offline -- -D warnings && cargo nextest run -p ocui-core --test boundaries --offline"` | 0                                          |
| `cargo metadata` probe crate in /tmp (target-string shapes)                                                                                                                                      | 0                                          |
| `cargo metadata --no-deps` (repo) + `cargo tree` quick-xml                                                                                                                                       | 0                                          |
| `make x CMD="cargo nextest run --workspace --offline -E 'package(helper) & binary(xpc_e2e)'"`                                                                                                    | refused by permission classifier (not run) |
| `make x CMD="cargo build -p ocui-test-support --bins --offline"`                                                                                                                                 | 0                                          |
| `node scripts/claims-scan.mjs`                                                                                                                                                                   | 0                                          |
