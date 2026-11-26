# 016 — review log, round 2

verdict: FAIL
mode: normal
pass_sha: 4d3f700b8a94ace68f719255f14dc63071d7e806
run: quick

Full gate not run, by policy; scoped to the diff via test-related. Run level quick: the reviewer runs no tests;
evidence = the implementer's _Commands run_ in `016-log-imp-r2.md` at f4ef6c6 (`git diff --name-only f4ef6c6..HEAD`:
task docs and logs only, so that evidence covers HEAD's code). Probes ran (4b), including real `docker build`s.

## 4.0 reuse check (app)

- reuse: no
- reason: HEAD changes README.md since the report's head, not only the task's own log files (condition 3)
- retried: (none)

## New tests and 4.2

- New / changed tests (it-script locale + sweep + sudo -k rows, it-dockerfile gap / EOF / trailing / charset / CMD rows):
  not run (quick); present (`it-script.test.mjs:455-560`, `it-dockerfile.test.mjs:185-270`); implementer evidence at f4ef6c6:
  184 pass, 0 skipped; `make security` exit 0.
- 4.2 test-related: not run (quick).
- Not run: preflight, test-related: run level quick. `make it` rows human-only (ADR 0003, Known limit 1). KF-003 known on dev.

## Findings (most severe first)

### F1. G6 still passes Dockerfiles Docker reads differently: continuation join inserts a word break Docker doesn't (same class as r1-sec F1)

- `scripts/lib/dockerfile-pins.mjs:107-108` (rewritten this round): a continued line is joined as
  `raw.replace(CONTINUATION,'').trim() + ' '` + the next line trimmed. Docker/BuildKit drops only the `\` and
  concatenates the next physical line as is (no space added, its leading whitespace kept). So `a\` + `b` is two
  words to the checker and one word (`ab`) to Docker.
- Reproduced (checker `[]`, then a real `docker build --network none` on the pinned base):
  ```
  FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
  COPY it-user.env /tmp/it-user.env
  RUN mkdir -p /tmp/a\
  /b
  RUN chmod 755 /tmp/it-user.env && .\
  /tmp/it-user.env
  CMD ["sleep", "1"]
  ```
  Image history: `RUN /bin/sh -c chmod 755 /tmp/it-user.env && ./tmp/it-user.env` and `mkdir -p /tmp/a/b`;
  `/tmp/a/b` exists, `/b` doesn't; a marker file written only when the env file is _executed_ (`$0` =
  `./tmp/it-user.env`) is present. The checker approved `. /tmp/it-user.env` (the allow-listed source segment);
  Docker ran a program `./tmp/it-user.env`, a command outside G6's closed segment list.
- Claims broken: `dockerfile-pins.mjs:4` "The split into logical lines follows Docker's rules below" (added this
  round); `tests/it/ocserv/Dockerfile:4` "refuses any other form".
- Fixed: join exactly as Docker does (drop the `\`, append the next physical line unchanged, no added space, then
  split words), or refuse a continuation whose `\` is not preceded by a space/tab or whose next line does not start
  with a space/tab; plus permanent rows for the shapes below. Class: checker's logical-line construction differs
  from Docker's (parser differential), same class as r1-sec F1 — the orchestrator's change-the-approach rule applies.
- needs permanent test (`it-dockerfile.test.mjs`, refused):
  `checkDockerfile([FROM, 'RUN chmod 755 /tmp/it-user.env && .\\', '/tmp/it-user.env'].join('\n'))` non-empty;
  `checkDockerfile([FROM, 'RUN mkdir -p /tmp/a\\', '/b'].join('\n'))` non-empty (or, if joined like Docker, its word list is `mkdir -p /tmp/a/b`).

| shape (checker result at HEAD)                              | Docker reads                   | result                                               |
| ----------------------------------------------------------- | ------------------------------ | ---------------------------------------------------- |
| `RUN chmod 755 /tmp/it-user.env && .\` + `/tmp/it-user.env` | `./tmp/it-user.env` (exec)     | PASSES — **bypass** (docker-proven)                  |
| `RUN mkdir -p /tmp/a\` + `/b`                               | `mkdir -p /tmp/a/b`            | PASSES — differential (docker-proven)                |
| `RUN rm -f /x\` + `/y`                                      | `rm -f /x/y`                   | PASSES — differential                                |
| `RUN openssl version\` + `-a`                               | `openssl version-a`            | PASSES — differential                                |
| `RUN apt-get install -y ocserv=${OCSERV_VERSION}\` + `x=1`  | `ocserv=1.1.6-3x=1` (one word) | PASSES — differential (apt then fails; not unpinned) |
| `RUN apt-get install -y\` + `o=1 ocserv=1`                  | `-yo=1` (`-o` option)          | PASSES — differential                                |
| `RUN chmod 75\` + `5 /x`                                    | `chmod 755 /x`                 | refused (`chmod needs an octal mode`)                |
| `RUN rm -f /x \` + `  /y` (space before `\`)                | `rm -f /x   /y`                | passes, same words — no differential                 |

## Re-check of round 1 findings

| finding                            | probe                                                                                                                                                                                                                                                                          | result                                                                                                                                 |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------- |
| r1 F1 (G5 locale)                  | r1 probe verbatim: `LC_ALL=en_US.UTF-8 LANG=en_US.UTF-8`, fake sudo, `/Library/é.openconnect`                                                                                                                                                                                  | exit 2, sudo not called — fixed                                                                                                        |
|                                    | 17 shapes (`é À ß ǅ ａ ٣`, NBSP, `\xff`, lone `\xc3`, `\n`, space, `* [ \ + $`, relative) × 8 envs (none, en_US/de_DE UTF-8 via LC_ALL / LANG / LC_CTYPE / LC_COLLATE, C.UTF-8, ja_JP.SJIS), /bin/bash 3.2                                                                     | all exit 2, sudo never called                                                                                                          |
|                                    | printable sweep 0x20-0x7e, C and en_US.UTF-8                                                                                                                                                                                                                                   | pass set exactly `-./0-9A-Z_a-z`, identical                                                                                            |
|                                    | bash 5.2 (pinned Debian image), C and C.UTF-8, 6 bad shapes + 1 good                                                                                                                                                                                                           | bad exit 2 no sudo; good → `-n pkill -KILL -f ^/x\.openconnect( \|$)`                                                                  |
|                                    | `BASHOPTS=nocasematch:extglob`; direct exec via shebang                                                                                                                                                                                                                        | exit 2                                                                                                                                 |
| r1 F1 sibling (`--docker-timeout`) | 25 values × C / en_US.UTF-8 (`08 09 010 0 00 61 100 '' ' 5' ٣ ５ 1٣ \xff \xc3 1e1 0x5 -1 +5 10#5 5] 5\n`)                                                                                                                                                                      | `08`/`09`/`1`/`60` accepted (base 10); all others usage exit 2                                                                         |
| r1-sec F1 (G6 gap)                 | verbatim probe in checker                                                                                                                                                                                                                                                      | refused (line 3 gap) — fixed                                                                                                           |
|                                    | real `docker build` of the gap shape (marker variant, `--network none`)                                                                                                                                                                                                        | Docker still runs `rm -f /x CMD ["$(…)"]` (marker present); checker refuses it                                                         |
|                                    | spaces / tab / CRLF / comment+blank / two blanks / openssl and apt heads / exact nosemgrep inside continuation / `#x` / NBSP / U+2028 / U+3000 / `\v` / `\f` / lone CR / CR-only ends / `\ ` / `\<tab>` / `\\` / EOF (with and without final LF) / BOM / 5 directive spellings | all refused                                                                                                                            |
|                                    | `\ ` trailing space in Docker (real build)                                                                                                                                                                                                                                     | Docker joins (`echo e   f`); checker refuses — fail-closed                                                                             |
| r1-sec N1 (`sudo -k`)              | fakes: happy, scenario fail, 2nd `sudo -v` fail, build fail, 5× run fail, TMPDIR missing, SIGINT / SIGTERM to the process group, 1st `sudo -v` fail                                                                                                                            | one `sudo -k` after the last `sudo -v`, before cleanup's `docker ps`; none when the first `sudo -v` fails; exits 0/1/1/1/1/1/130/143/2 |

## Probes (new; not in the impl log)

| probe                                                                                                                                                   | result                                                                             |
| ------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| G6 join differential (F1 table)                                                                                                                         | 6 of 8 pass the checker; 2 confirmed by `docker build`                             |
| G6 CMD: shell form, `$X`, `$(` JSON escape, ` `                                                                                                         | refused                                                                            |
| G6 others: ENTRYPOINT, lowercase `run curl`, heredoc, `RUN --network`, `${X:-1}`, `-oAPT…`, `=1/bookworm`, `./x.deb=1`, printf without pipe, pipe to rm | refused                                                                            |
| G6 source entry: `COPY it-user.env /tmp/it-user.env` + `RUN . /tmp/it-user.env`, env file holding a command                                             | checker passes; `docker build` ran the command (`SOURCED-RAN-ARBITRARY`) — note N1 |
| G6 source entry: `COPY other.sh /tmp/it-user.env` + `RUN . /tmp/it-user.env`                                                                            | checker passes — note N1                                                           |

## Notes (non-blocking)

- N1 (round 1 missed it; flag a guard): G6 allow-list entry `. /tmp/it-user.env` (`dockerfile-pins.mjs:32,160-161`)
  sources a build-context file whose content the checker never reads, and `COPY <any relative> /tmp/it-user.env`
  is allowed. A command in `it-user.env` (or any copied file) runs during `docker build` (docker-proven above),
  so an unpinned `apt-get install` can pass G6; `fixture::parse` refuses it only at scenario time, after the
  build. Proposed: fix with F1 in round 3 (checker also parses `it-user.env` by `fixture::parse`'s two-line rule
  and requires `COPY it-user.env /tmp/it-user.env` as the only writer of that path), else defer to a named
  follow-up and add a Known limit.

## Commands run

| command                                                                                                                     | exit          |
| --------------------------------------------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`; `git diff --stat origin/dev...HEAD`; `git diff 7d237e7..HEAD`; `git diff --name-only f4ef6c6..HEAD`     | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc …016-ocserv-integration-test-target-make-it.md`                  | 1 (reuse: no) |
| `node scripts/claims-scan.mjs` (193 lines)                                                                                  | 0             |
| G5 probes: `env -i … bash tests/it/kill-openconnect.sh <shape>` with fake sudo, 136 shape×env cells + sweep ×2              | 0             |
| G5 bash 5.2: `docker run --rm --network none <pinned debian> bash /in.sh`                                                   | 0             |
| it.sh `--docker-timeout` probes (50 cells)                                                                                  | 0             |
| it.sh `sudo -k` probes with fake docker / cargo / pgrep / sudo (9 paths)                                                    | 0             |
| G6 probes: `node <tmp>/g6.mjs`, `node <tmp>/j.mjs` importing `scripts/lib/dockerfile-pins.mjs`                              | 0             |
| `docker build --network none` ×3 (gap + join + trailing-space; join exec; sourced file) and `docker run` / `docker history` | 0             |
| `docker rmi` of the probe images; temp dir removed                                                                          | 0             |
