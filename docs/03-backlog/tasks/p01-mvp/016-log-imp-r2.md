# 016 — implementation log, round 2

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| red: `node --test scripts/tests/it-script.test.mjs` with the new rows, old scripts (non-ASCII path under 4 UTF-8 envs, `--docker-timeout 08`, the non-ASCII digit row, happy order with `sudo -k`, 8 `sudo -k` rows) | 1 (17 fail) | 7d237e7 + uncommitted tests |
| red: `node --test scripts/tests/it-dockerfile.test.mjs` with the new rows, old checker (27 gap rows, probe, EOF, `\\`, 7 character rows, 5 CMD rows) | 1 (42 fail) | 7d237e7 + uncommitted tests |
| `make tools-up` | 0 | f4ef6c6 |
| `make x CMD="bash -n scripts/it.sh && bash -n tests/it/kill-openconnect.sh && node --check scripts/lib/dockerfile-pins.mjs && node --test scripts/tests/it-script.test.mjs scripts/tests/it-dockerfile.test.mjs scripts/tests/it-workspace.test.mjs scripts/tests/app-security.test.mjs"` (184 pass, 0 skipped) | 0 | f4ef6c6 (run on the tree committed as f4ef6c6) |
| `make security` → `security: all scanners passed` | 0 | f4ef6c6 (same tree) |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` | 0 | f4ef6c6 (same tree) |
| `node scripts/claims-scan.mjs` | 0 | f4ef6c6 (same tree) |
| probe: `/bin/bash` 3.2 range vs enumerated bracket vs `=~` ERE vs `*[!0-9]*` over `é ß ǅ ٣ ａ`, LC_ALL C / en_US.UTF-8 | 0 | — |
| probe: enumerated bracket over `\377`, lone `\303`, NBSP, under C / en_US.UTF-8; runtime `export LC_ALL=C` in bash 3.2 | 0 | — |
| `npx ctx7 docs /docker/docs` (NoEmptyContinuation; escape directive: `\\` at line end continues) | 0 | — |

Files edited: `tests/it/kill-openconnect.sh`, `scripts/it.sh`, `scripts/lib/dockerfile-pins.mjs`, `scripts/tests/it-script.test.mjs`, `scripts/tests/it-dockerfile.test.mjs`, `README.md`, `016-log-plan.md` (Fix Round 2, G5/G6 guard rows, Self-review R2 rows, Test table statuses).

## Not run

| what | why |
| --- | --- |
| `make test` (final writing run) | run: quick (closed list: no `test`, `check`, `preflight`, `test-related`) |
| crates/it fmt / clippy / tests | crates/it not touched this round |
| shellcheck | not installed (not a gate tool) |
| a real `docker build` of the gap shapes | Docker not running here; the checker now refuses them, so the build result does not decide the guard |
| `make it` | human-only (ADR 0003, Known limit 1) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| rev r1 F1 | shell charset guard as a bracket range, evaluated under the caller's locale | `git ls-files '*.sh' Makefile \| xargs grep -n '\[!\|\[[A-Za-z0-9]-'`: `tests/it/kill-openconnect.sh` (G5), `scripts/it.sh` `--docker-timeout` `*[!0-9]*`, `packaging/helper-install.sh:69,82,89,141` (`=~` ERE, outside the diff), `.keel/base/scripts/worktree-env.sh:204,402`, `scripts/heavy-lock.sh` (`=~`, outside the diff) | kill: 65 bytes enumerated + `LC_ALL=C`, tested 8 non-ASCII shapes × 6 envs, raw `\377` × 6, printable sweep × 2, control bytes `\t \x01 \x7f \n`; it.sh: digits enumerated, ≤ 2, `10#`, tested 12 shapes × 2 envs + `08 09 60 1` accepted; helper-install `=~` probe: `/é` refused under bash 3.2 en_US.UTF-8 (not in this task) |
| sec r1 F1 | checker's logical-line split differs from Docker's (parser differential) | gap lines (blank, spaces, tab, CRLF blank, comment, comment+blank, two blanks, indented comment, bare `#`) × heads (rm, openssl, apt-get install); `\\` at line end; `\` + trailing whitespace; EOF in a continuation; Unicode whitespace JS `trim` strips but Docker may not (NBSP after `\` → found a second bypass: `RUN openssl version \<NBSP>` + `ADD http://x.y/z /z` passed the old checker); `\v`, `\f`, BOM, non-ASCII, mid-line CR (old checker threw a TypeError), NUL; CMD `$(` / backtick / space / `;` / empty; `crates/it/src/fixture.rs::parse` (`lines()` strips CRLF, the shell `.` does not → wrong user/password, fails closed) | all refused; 27 + 1 + 1 + 1 + 6 + 1 + 7 + 5 parametrized rows in `it-dockerfile.test.mjs`; fixture: no change (fail-closed, crates/it untouched) |
| sec r1 N1 | privilege grant with no revoke on exit | every exit after the first `sudo -v`: happy, failing scenario, second `sudo -v` fails, build fails, 5 failed runs, mktemp fails, SIGINT, SIGTERM; exits before it (first `sudo -v` fails, Helper busy) | `sudo -k` first in `cleanup` + interim `trap 'sudo -k' EXIT` after the first `sudo -v`; 8 + 2 rows |

## Notes

| item | detail |
| --- | --- |
| claims: `tests/it/kill-openconnect.sh:7-10` (65 bytes, any other byte exits 2 before sudo) | cleared by the enumerated `case` + `LC_ALL=C`; rows: non-ASCII × 6 envs, raw byte × 6, printable sweep × 2, control bytes |
| claims: `scripts/lib/dockerfile-pins.mjs:4-15` (split rules, refusals) | cleared by `charsetErrors`, `TRAILING_AFTER_ESCAPE`, the in-continuation gap branch, the EOF check; rows listed in the plan's round-2 Test table |
| claims: `scripts/lib/dockerfile-pins.mjs:23` (CMD words) | `CMD_WORD`; 5 CMD rows |
| claims: `scripts/it.sh:7-8` (timeout 1–2 digits, base 10, 1..60) | usage row + base-10 row |
| claims: `scripts/it.sh:16-18` (every exit but SIGKILL after the first granted `sudo -v` runs `sudo -k`) | 8 `sudo -k` rows; SIGKILL cannot be trapped (stated) |
| claims: `README.md:106-109` (`sudo -k` on exit) | same rows |
| wording | "refuses every place where they could differ" narrowed to "where Docker would skip a line inside a continuation, the checker refuses it"; refusal text says "character" (code point), not "byte" |
| decision | `\` followed by trailing spaces/tabs is refused instead of joined: Docker's handling was not verifiable here (no Docker, ctx7 source search off), and joining more than Docker would let the next line run as its own instruction |
| test harness | `runIt` default `--docker-timeout` 1 → 5 (a fresh fake's first exec took > 1 s once on this Mac: "a failed docker run retries" failed with "did not answer"); the hang row passes its own 1 s; the kill sweeps share one fake dir |
| for the orchestrator (Doc fixes, task doc §8 limit 8) | append: "On every exit after the first `sudo -v`, `make it` runs `sudo -k`, which also ends a timestamp the terminal held before the run." |
| for the orchestrator (normal r1 N1) | fixed as the it.sh sibling of F1: `08`/`09` accepted as 8/9, `010` as 10 |
