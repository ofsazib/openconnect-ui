# 016 — implementation log, round 1

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node --test scripts/tests/it-script.test.mjs scripts/tests/it-dockerfile.test.mjs scripts/tests/it-workspace.test.mjs scripts/tests/app-security.test.mjs` (104 tests: 97 pass, 7 skipped = the pre-existing cargo deny probes that need `.security-db`) | 0 | fd98422 |
| `cargo fmt --manifest-path crates/it/Cargo.toml --check` | 0 | fd98422 |
| `cargo clippy --locked --offline --manifest-path crates/it/Cargo.toml --target-dir target/it --all-targets -- -D warnings` | 0 | fd98422 |
| `cargo test --locked --offline --manifest-path crates/it/Cargo.toml --target-dir target/it --lib --test preflight_cli` (25 + 5) | 0 | fd98422 |
| `cargo test … --test scenarios --no-run` (the eight scenarios compile) | 0 | fd98422 |
| `cargo run … --bin it-preflight` with no Helper installed → `the Helper is not reachable (NotRunning)` | 3 | fd98422 |
| `cargo deny --manifest-path crates/it/Cargo.toml --locked --offline check licenses bans sources` (advisories need `.security-db`) | 0 | a4466e6 + uncommitted docs |
| `gitleaks git --log-opts=origin/dev..HEAD .` / `bash scripts/app-security.sh worktree` | 0 / 0 | fd98422 |
| `docker build -t ocui-it-ocserv:local tests/it/ocserv` + `docker run … -p 127.0.0.1:34567:443/tcp`: ocserv listens TCP only; `dpkg-query -W ocserv` = `1.1.6-3`; `openconnect --authenticate --passwd-on-stdin` with the pin: fixture password → `COOKIE=…`, wrong password → `Failed to complete authentication`; container removed | 0 | pre-commit (same Dockerfile) |
| red seen: it-dockerfile (real Dockerfile refused before the tag+digest form was allowed), it-workspace (crates/it as a member), gitleaks fixture (old `.gitleaks.toml`), R2 shim (before the script change), G2 (a mutated `docker rm`), `after_hook_action` + `poll_then_own_exited_is_done` (Exited{own} mutated to Disconnect) | 1 | — |
| `node scripts/merge-recheck.mjs --pre-review` → `merge-dev` (task 015 merged into dev) | 0 | fd98422 |

Files edited: `Cargo.toml`, `Makefile`, `.gitignore`, `.gitleaks.toml`, `README.md`,
`docs/01-technical-specs/07-coding-standards/app.md`, `scripts/app-security.sh`, `scripts/it.sh`,
`scripts/lib/dockerfile-pins.mjs`, `scripts/tests/{app-security,it-dockerfile,it-script,it-workspace}.test.mjs`,
`tests/it/kill-openconnect.sh`, `tests/it/ocserv/{Dockerfile,ocserv.conf,it-user.env}`,
`crates/it/{Cargo.toml,Cargo.lock,src/*,src/bin/it-preflight.rs,tests/preflight_cli.rs,tests/scenarios.rs}`,
`016-log-plan.md` (Test table status).

## Not run

| what | why |
| --- | --- |
| the eight scenarios / `make it` end to end (AC1, AC7, §13 l1) | needs the installed Helper (`make helper-install`, sudo) and the kill step's sudo: human-run (ADR 0003, Known limit 1); the Helper is not installed on this host |
| `make test` writing run, check-log row (AC4 "by the check log") | `merge-recheck` said `merge-dev`: final runs go to a Final runs spawn on the merged HEAD; run level quick also blocks `make test` here |
| `make security` (cargo audit, cargo deny advisories, osv-scanner, semgrep incl. the Dockerfile) | no `.security-db` in this worktree (`make security-db` is the network step); final runs |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| plan R1 | a crate a `--workspace` gate command would build | `grep -n -e "--workspace" Makefile scripts/*.sh` → lint, typecheck ×2, build, app-test.sh nextest/llvm-cov/doctests: all root-workspace only | `it-workspace` metadata test (root members never include crates/it) |
| plan R2 | a lock file the scanners don't read | app-security.sh `run` (audit, deny, osv) and `fetch` (cargo fetch) | R2 shim test asserts each scanner's argv |
| G2 | a removal not scoped to the run's label | every `docker rm` in scripts/it.sh (one: `remove_containers`) | `assertRmOnlyLabelled` replays every `ps` output against the next `rm` in 8 cases; mutation red |
| G6 | an image or package pulled unpinned | Dockerfile instructions FROM / COPY --from / RUN --mount / ADD / parser directive `# syntax=` (a frontend image pull) | 42 refused shapes incl. `# syntax=docker/dockerfile:1` (added beyond the plan) |
| G4 | a teardown sent to a Tunnel not started by the run | `scenario::run` after-hook and `it-preflight --disconnect-own` (both call `teardown::teardown`) | `after_hook_action` table + 6 fake-Helper exchange tests |

## Notes

| item | detail |
| --- | --- |
| deviation: run-profiles path | per-run `mktemp -d "$TMPDIR/ocui-it.XXXXXX"/run-profiles`, removed at cleanup, instead of `target/it/run-profiles`: keeps the script tests out of the repo's `target/` and is equivalent (the plan empties the file before step 3 anyway) |
| deviation: cargo deny flags | `cargo deny --manifest-path crates/it/Cargo.toml --locked --offline check` (no `check --config deny.toml`: `--config` is not a `check` option and the default `<cwd>/deny.toml` is the root one) |
| deviation: FROM form | `FROM debian:bookworm-slim@sha256:e67eeead…` (tag + index digest) passes G6: the digest decides; the plan's grammar had no tag |
| addition | `/crates/it/target/` in `.gitignore` (a plain cargo run inside crates/it) and app.md Ignore rules; ocserv.conf `max-ban-score = 0`, `min-reauth-time = 1` (wrong_password must not ban 127.0.0.1 for the next scenarios) |
| addition | `src/fake_helper.rs` (test-only scripted Helper on a temp socket) for the teardown exchange tests, incl. the W1 cell `Poll` then `Exited{A}` → `Ok` (exit 0) |
| pins | base `debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e`, `ocserv=1.1.6-3`, `openssl=3.0.22-1~deb12u2` |
| crates/it/Cargo.lock | made from the root Cargo.lock, pruned by cargo (same versions as the root graph) |
| origin/dev moved | task 015 merged: root `Cargo.toml` (+ `objc2-user-notifications`), `Cargo.lock`, `crates/core/Cargo.toml` (description only), app.md (one line). No overlap with this diff's hunks expected; crates/it/Cargo.lock does not depend on the core description |
| claims list | `README.md:95` never part of check → Makefile `check` recipe unchanged + it-workspace test; `README.md:99`, `scripts/it.sh:10` exit 2 before any container → it-script prerequisite rows (each asserts no `docker run`); `README.md:100` sudo prompts → happy-order row (two `sudo -v`); `README.md:111`, `scripts/it.sh:22` exit codes → it-script rows 0/1/2/130/143; `crates/it/Cargo.toml:2`, `scripts/tests/it-workspace.test.mjs:2` → it-workspace metadata test; `scripts/app-security.sh:13` → R2 shim test; `scripts/it.sh:14` → busy / unknown-status rows; `scripts/it.sh:16-18` → G2 replay + disconnect-own rows; `scripts/it.sh:24` → Known limit 15 (stated where the claim is); `scripts/lib/dockerfile-pins.mjs:21-22`, `tests/it/ocserv/Dockerfile:4`, `scripts/tests/it-dockerfile.test.mjs:4` → refused-shapes rows; `scripts/tests/app-security.test.mjs:419` → gitleaks fixture row; `scripts/tests/it-script.test.mjs:125-126,378` → test comments describing their own assertions; `tests/it/kill-openconnect.sh:7,10` → G5 rows; `tests/it/ocserv/Dockerfile:2` → ocserv.conf (one `route`, no `dns`) + AC7 asserts (human run) |
| top-FAIL three | (1) scenarios never run here → listed under Not run, result partial; (2) G6 parser directive shape (a `# syntax=` frontend pull) → added and tested; (3) a G2 "every rm" claim first checked only ordering → strengthened to equality with the preceding `ps` output, mutation red |
