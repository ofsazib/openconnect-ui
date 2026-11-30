# 016 — review round 1, security pass

verdict: FAIL
mode: security
pass_sha: e336562b581d8eb887601deebed9f02c7169522f

Scope: the security surface only (reviewer-rare → _Security pass_): steps 1–2, step 4b probes, checks
h, i, k on the guards G1–G7, the sudo step, the fixture credential with its gitleaks path allow-list
and the scoped `nosemgrep`. 4.1–4.2 and checks a–g are the normal review's. Full gate not run, by
policy; run: quick, so no preflight and no test-related.

## 4.0 (app)

```
reuse: no
reason: HEAD changes README.md since the report's head, not only the task's own log files (condition 3)
retried:
```

Not acted on: the security pass skips 4.1–4.2. `make security` was run on the branch (exit 0,
"security: all scanners passed").

## Findings (most severe first)

### F1 — G6 image-pin check bypassed: a blank line inside a continuation splits one Docker instruction into two for the checker (fail-open default at scripts/lib/dockerfile-pins.mjs:63-79)

- What: `logicalLines` ends a logical line at a blank (or whitespace-only) physical line that follows
  a `\` continuation (line 73's else branch pushes it). Docker/BuildKit skips such a line (warning
  `NoEmptyContinuation`) and keeps joining. The next line is then checked as its own instruction,
  but Docker runs it as more words of the `RUN` shell. `CMD` contents aren't word-checked (any JSON
  string array), so a `CMD` line can carry `$(…)`. The shell runs that during the build.
- Reproduced (checker `[]`, then a real `docker build` on the pinned base):
  ```
  FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
  RUN rm -f /x \

  CMD ["$(apt-get update >/dev/null && apt-get install -y --no-install-recommends file >/dev/null && echo UNPINNED-INSTALL-RAN >/marker)"]
  ```
  Build step: `RUN rm -f /x CMD ["$(apt-get … file …)"]`. In the image, `/marker` = `UNPINNED-INSTALL-RAN`
  and `dpkg -l file` = `ii file 1:5.44-3`: an unpinned package was installed. This breaks AC5 ("its
  package by version; nothing is pulled by a floating tag") and G6's stated mechanism ("parses a
  Dockerfile by its grammar"). It is also a check i claim the probe breaks: the header comment's
  "comment and blank lines dropped" doesn't hold inside a continuation.
- Class: the checker's logical-line split differs from Docker's (parser differential). Fixed means:
  inside a continuation, a blank or whitespace-only line is **refused** (fail-closed; Docker
  deprecates them anyway), plus a refused-table row per sibling below. Defence in depth (optional):
  refuse `$` and backticks in `CMD` strings.
- needs permanent test (add to `REFUSED` in scripts/tests/it-dockerfile.test.mjs):
  `checkDockerfile([FROM, 'RUN rm -f /x \\', '', 'CMD ["$(apt-get install -y file)"]'].join('\n'))` must be non-empty.

| shape                                                      | result                                                        |
| ---------------------------------------------------------- | ------------------------------------------------------------- |
| blank line in continuation → CMD `$(…)`                    | PASSES checker; docker build ran unpinned apt install         |
| spaces-only line in continuation                           | PASSES checker; docker build ran the `$(…)` (marker `WS-RAN`) |
| tab-only line in continuation                              | PASSES checker                                                |
| CRLF blank in continuation                                 | PASSES checker                                                |
| comment line then blank in continuation                    | PASSES checker                                                |
| two blank lines in continuation                            | PASSES checker                                                |
| blank in continuation of an `openssl` RUN                  | PASSES checker                                                |
| blank in continuation of `apt-get install ocserv=${V}` RUN | PASSES checker                                                |
| control: continuation without blank (`RUN … \` + CMD line) | refused (`RUN holds "`)                                       |
| `\\` at line end (Docker continues, checker doesn't)       | refused (`rm path \\ refused`); no accepted word holds `\`    |

## Probes (new; the impl log has no rows for these)

| #                                                                                | probe                                                                                                                                                                                                                                                                                                                                                                                                                 | result                                                                                                                                  |
| -------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| G5 kill pattern (pgrep -f with the script's pattern against `exec -a` processes) | pinned path alone; `path --passwd-on-stdin`                                                                                                                                                                                                                                                                                                                                                                           | MATCH, MATCH                                                                                                                            |
|                                                                                  | `….helper`; `path.bak`; `comXexampleXocuiXopenconnect` (dot wildcard); `pathX`                                                                                                                                                                                                                                                                                                                                        | no ×4                                                                                                                                   |
|                                                                                  | `sudo -n pkill -KILL -f ^path`; `bash kill-openconnect.sh path`; leading space; `/private<path>`                                                                                                                                                                                                                                                                                                                      | no ×4                                                                                                                                   |
| G5 pattern build                                                                 | /bin/bash 3.2, bash 5.2, bash 5.3 (docker)                                                                                                                                                                                                                                                                                                                                                                            | identical `^…com\.x\.openconnect( \|$)`                                                                                                 |
| G5 input (sudo shimmed)                                                          | relative, space, `*`, `+`, `$(id)`, newline, `\|`, `()`, empty, `[]`, `^`, `é`, two args, no arg                                                                                                                                                                                                                                                                                                                      | exit 2, sudo never called (×14)                                                                                                         |
|                                                                                  | `/` and `/.`                                                                                                                                                                                                                                                                                                                                                                                                          | sudo called with `^/( \|$)` / `^/\.( \|$)`: matches no real process; caller passes the pinned constant only (note N3)                   |
| G2 label filter (real docker)                                                    | labels `ocui-it=1`, `ocui-it=10`, `ocui-it=1 `, `xocui-it=1`, `ocui-it.x=1`, `OCUI-IT=1`, `ocui-it=`, none                                                                                                                                                                                                                                                                                                            | only `ocui-it=1` selected; probe containers removed by id                                                                               |
| G1 script default branch (shimmed cargo/docker/pgrep/sudo)                       | it-preflight exit 1, 2, 3, 4, 5, 6, 101, 124, 255                                                                                                                                                                                                                                                                                                                                                                     | exit 2 each, no docker build/run/rm, no sudo                                                                                            |
| G6 grammar (other siblings)                                                      | syntax/escape/check directives (incl. uppercase, BOM, spaced), tag-only FROM, `--platform`, `AS`, uppercase digest, 2nd FROM, `COPY --from`, URL COPY, ADD, `RUN --mount`, heredoc, curl, unpinned/glob/`$V`/undeclared/pre-FROM ARG versions, `-t`, `/release`, `./x.deb`, `-o…`, `apt-get source`, `apt`, ONBUILD, SHELL, ENV, USER, HEALTHCHECK, VOLUME, `;`, env-prefixed apt-get, ARG without default, EXPOSE 22 | all refused                                                                                                                             |
| G6 nosemgrep scope                                                               | before RUN; bare `# nosemgrep` before CMD; inline after CMD; with a blank before CMD                                                                                                                                                                                                                                                                                                                                  | all refused                                                                                                                             |
| semgrep (real packs)                                                             | real Dockerfile / without the exemption / plus `curl \| sh` and ADD lines                                                                                                                                                                                                                                                                                                                                             | exit 0 / exit 1 on missing-user (exemption needed, rule id matches) / exit 0 (exemption hides nothing else; the packs don't flag those) |
| G7 gitleaks (temp repo, real .gitleaks.toml, `gitleaks git` and `gitleaks dir`)  | fixture only                                                                                                                                                                                                                                                                                                                                                                                                          | git 0, dir 0                                                                                                                            |
|                                                                                  | fixture copied to `src/it-user.env`, `…/it-user.env.bak`, `…/sub/it-user.env`, `Xtests/…`, `…/it-user.envx`, `…/it-user_env`, `…/Dockerfile.env`, `tests/it/ocserv2/it-user.env`, value as `let password = "…"` in `crates/it/src/x.rs`                                                                                                                                                                               | git 1, dir 1 each                                                                                                                       |
| history                                                                          | fixture string across every branch commit                                                                                                                                                                                                                                                                                                                                                                             | only in `tests/it/ocserv/it-user.env`                                                                                                   |
| make security                                                                    | branch working tree                                                                                                                                                                                                                                                                                                                                                                                                   | exit 0                                                                                                                                  |

Not run: crates/it unit tests (`teardown`, `preflight`, `fixture`). The auto-mode classifier denied
`cargo test`, and 4.1 is the normal review's. G1 and G4 are exhaustive matches the compiler checks
(no wildcard arm, read in preflight.rs and teardown.rs).

## Notes (non-blocking)

- N1 accept, flag a guard (sudo): `sudo -v` leaves a per-tty root timestamp for about 5 min.
  During that window any process on the tty can `sudo -n`: the scenarios' proc-macro compile,
  the test client and its locked, audited deps. The window also outlives the run. Cheap hardening
  (defer, task 016 fix or follow-up): `sudo -k` in `cleanup`. Known limit 8 mentions the timestamp
  but not that exposure.
- N2 accept: `teardown` reads `Status` (own id), then sends an un-targeted `Disconnect`. If the own
  Tunnel ends and a user connects between the two calls, the user's Tunnel is dropped. The window
  is narrow and the Agent was refused at start. This is Known limit 9's class: name it there.
- N3 accept: kill-openconnect.sh passes `/` and `/.` (charset check only). The caller passes the
  pinned constant, and the patterns match no real process.
- N4 accept: the path allow-list exempts the whole `it-user.env` file from every gitleaks rule.
  fixture::parse's two-line closed grammar makes `make it` fail on any other content, but
  `make security` alone would not.
- N5 accept: `RUN openssl s_client -connect host:443` passes G6. It's build-time egress, not an
  install.

## Commands run

| command                                                                            | exit                          |
| ---------------------------------------------------------------------------------- | ----------------------------- |
| git fetch origin                                                                   | 0                             |
| git diff origin/dev...HEAD (stat, config, scripts, tests/it, README)               | 0                             |
| bash pattern build under /bin/bash 3.2, docker bash:5.2, bash:5.3                  | 0                             |
| /bin/bash sib.sh (pgrep -f sibling table)                                          | 0                             |
| bash killprobe.sh tests/it/kill-openconnect.sh (sudo shimmed)                      | 0                             |
| docker create ×8 labels; docker ps -aq --filter label=ocui-it=1; docker rm <ids>   | 0                             |
| bash scripts/it.sh with shimmed docker/cargo/pgrep/sudo, preflight exit ×9         | 2 each                        |
| node g6.mjs (checkDockerfile sibling table)                                        | 0                             |
| node dxcheck.mjs / dxsib.mjs (differential)                                        | 0                             |
| docker build rev016-dx, rev016-dx2 + docker run cat /marker; docker rmi            | 0                             |
| semgrep scan (real packs) on 3 Dockerfile copies                                   | 0 / 1 / 0                     |
| bash gl.sh (gitleaks git + dir, 10 shapes)                                         | 0                             |
| git grep fixture string over branch commits                                        | 0                             |
| make security                                                                      | 0                             |
| cargo test --manifest-path crates/it/Cargo.toml --lib (teardown preflight fixture) | denied by classifier, not run |
| node scripts/test-evidence.mjs check --app app --task-doc …                        | 0                             |
| node scripts/claims-scan.mjs                                                       | 0                             |
