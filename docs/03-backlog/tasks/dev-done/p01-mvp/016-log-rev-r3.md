# 016 — review log, round 3

verdict: PASS (scoped)
mode: scoped
pass_sha: 6e11b48df93526ec8ab580d70ee790265f76ba11
run: quick

Full gate not run, by policy. Run level quick: no preflight, baseline or test-related. Scope: r2 F1 (G6 join
differential), r2 N1 (sourced it-user.env), the post-merge fix (crates/it `ProfileInput`, `crates/it/Cargo.lock`,
merge list unions). Code unchanged since 1b3e100 (`git diff --name-only 1b3e100..HEAD`: task docs and logs only).

## 4.0 reuse check (app)

- reuse: no
- reason: HEAD changes .cargo/config.toml since the report's head, not only the task's own log files (condition 3)
- retried: (none)

## New tests and 4.2

- `node --test scripts/tests/it-dockerfile.test.mjs`: 165 pass, 0 fail, 0 skipped (GLUED 7 × 4, passing joins 4,
  `\\` row, BAD_ENV 11 + 3, ENV_WRITERS 15, no-file row, real-context and CRLF rows).
- crates/it: `cargo fmt --check`, `clippy --locked --all-targets -D warnings`, `test --locked --lib` (29 pass,
  incl. `the_profile_is_password_server_routing_server_dns`), `test --locked --test scenarios --no-run`: exit 0.
- 4.2 test-related: not run (run: quick). `make security`: implementer's run at 1b3e100 (exit 0); no code change since.
- Not run: `make it` / scenarios run (human-only, ADR 0003, Known limit 1). KF-003 known on dev.

## Findings

None blocking.

## Probes (new)

| probe                                                                                                                               | result                                                                                                                                                      |
| ----------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r2 F1 probe verbatim (`.\` + `/tmp/it-user.env`), with and without a preceding COPY                                                 | refused (line 3 before `\`, line 4 leading)                                                                                                                 |
| `RUN . \` + `/tmp/...` (space before only); `RUN .\` + ` /tmp/...` (lead only)                                                      | refused                                                                                                                                                     |
| `RU\` + `N rm -f /x` (keyword glued); `RU \` + ` N …`                                                                               | refused                                                                                                                                                     |
| `CMD ["a",\` + `"b"]`; `COPY it-user.env\` + `/tmp/it-user.env`; `COPY other.sh /tmp/it-user\` + `.env`                             | refused                                                                                                                                                     |
| CRLF glued `/x\␍` + `/y`; three-line mix (2nd ok, 3rd glued); `\\\` at end; `/x \ \` + ` /y`                                        | refused                                                                                                                                                     |
| line `\` alone in a continuation (no leading)                                                                                       | refused                                                                                                                                                     |
| passing shapes: space+tab, indented first line, tab before `\`, ` \` alone line, CRLF, COPY continued, `. \` + `  /tmp/it-user.env` | checker `[]` text = real `docker build --network none` history text for all 7 (`mkdir` dirs /m/a1-5, /m/b1-5 all separate; sourcing ran, `/m/it-user` made) |
| N1: openssl `-out ./tmp//it-user.env`; COPY dest `/tmp/it-user.env/.`, `/.`                                                         | refused                                                                                                                                                     |
| N1: exact COPY + sourcing twice; `chmod 777 /tmp` after the sourcing                                                                | pass (same checked file re-copied; chmod writes no content) — not a gap                                                                                     |
| `scripts/it.sh:150` builds `tests/it/ocserv`, the dir `checkBuildContext` reads                                                     | same context                                                                                                                                                |
| `crates/it/Cargo.lock` vs root `Cargo.lock` (name@version, checksum)                                                                | 132 entries, only `ocui-it` not in root, 0 checksum diffs                                                                                                   |
| merge 7e1da26 unions: lines of each parent missing from Makefile / README.md / app.md                                               | each replaced by a merged line holding both sides (`perf` + `it`, check-x86 + it.sh, crates/it target)                                                      |

## Class (r2 F1: parser differential in the continuation join)

| shape                               | result                    |
| ----------------------------------- | ------------------------- |
| glued `.\` + `/path` (r2 probe)     | refused                   |
| keyword split across `\`            | refused                   |
| COPY / CMD split, glued             | refused                   |
| CRLF variant glued                  | refused                   |
| 3-line chain, last glued            | refused                   |
| whitespace on both sides (7 shapes) | pass; Docker-proven equal |

## Notes (non-blocking)

- accept: the impl log's real `docker build` gap is closed by this review's builds above.

## Not reviewed (scoped)

Everything outside the three scope items; Threat & Probe Matrix not re-run; check a2 and f skipped.

## Commands run

| command                                                                                                                                          | exit          |
| ------------------------------------------------------------------------------------------------------------------------------------------------ | ------------- |
| `git fetch origin`; `git diff 4d3f700..HEAD -- scripts/lib tests/it/ocserv crates/it/src scripts/tests`                                          | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc …016-ocserv-integration-test-target-make-it.md`                                       | 1 (reuse: no) |
| `node --test scripts/tests/it-dockerfile.test.mjs`                                                                                               | 0             |
| `node /tmp/rev016/probe.mjs` (26 shapes)                                                                                                         | 0             |
| `docker build --network none` of the passing-shape probe context; `docker run … find /m`; `docker history`                                       | 0             |
| `make x CMD="cd crates/it && cargo fmt --check && cargo clippy … && cargo test --locked --lib && cargo test --locked --test scenarios --no-run"` | 0             |
| `node /tmp/rev016/lock.mjs Cargo.lock crates/it/Cargo.lock`                                                                                      | 0             |
| `git show 7e1da26^1/^2:<file>` diffs for Makefile, README.md, app.md                                                                             | 0             |
| `node scripts/claims-scan.mjs`                                                                                                                   | 0             |
