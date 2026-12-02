# 034 — review log, round 2

verdict: PASS
mode: normal
pass_sha: 16b9c0b3c2c5288e6290e61c034b22852aa0a15f

run: quick · risk: high · security_sensitive: true. Full gate not run, by policy; scoped to the diff. Run level quick: no preflight, no test baseline, no `test-related`.

## 4.0 reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## New tests (4.1)

| run | result |
| --- | --- |
| `node --test scripts/tests/release-{assets,bump,cask,install-test,publish,scan,tag,tap,workflow}.test.mjs scripts/tests/app-make.test.mjs` | 375 / 375 pass |
| `cargo fmt --all --check && cargo clippy -p helper … -D warnings && cargo nextest run -p helper --test install_script` | pass, 42 / 42 (both new G6 tests included) |
| `cargo clippy -p agent … -D warnings && cargo nextest run -p agent --test bundle_check --test release_check` | clippy pass; 45 / 47, 2 nextest 120 s timeouts under host load 35 (`check_release_item_15`, `check_release_refuses_a_release_helper_without_a_matching_team_id`; the same two as round 1) |
| 4.3 rerun of those 2 alone, once | 2 / 2 pass (35 s, 48 s): load timeouts, not failures |

4.2 `test-related`: not run (run level quick).

Round-2 Test table rows (F1 wrappers test, F1 startup-variables test, F2 31 × 4 refused / 10 × 4 allowed, `if`, site and key rows) exist, assert what they claim, and pass. The round-1 AC → test mapping is unchanged by round 2 (round-2 diff: wrappers, lint, their tests, one header comment); its tests were rerun above.

## Findings

None blocking.

### Round-1 findings re-checked

- F1 / G6 (both logs): closed by construction. `PATH` is the first statement; the directory comes from `${BASH_SOURCE[0]%/*}` with a `./` prefix for relative paths; every other program is absolute; `#!/bin/bash -p`. Probes R1–R14 below (13 hostile environments run as a program, each with every helper name planted): nothing planted ran, and the child's environment was `PATH=/usr/bin:/bin:/usr/sbin:/sbin` only. The sibling `install.sh` got the same fix and is covered by the test.
- F2 / G2 (both logs): closed. Every round-1 shape (`github['token']`, `toJSON(github)`, bare `github`, `github[format(…)]`, the matrix row, check.yml) is now refused, and so are the 18 new sibling shapes below. The grammar refuses by default (unknown char / function / context / field).
- Security-pass notes N1–N3 are recorded as Known limits 16–18 (accepted / deferred), plus the N3 placeholder accept. Nothing new.

## Probes (new or differing from the impl log)

| # | probe | result |
| --- | --- | --- |
| R1 | uninstall.sh as a program, `dirname plutil env bash cd pwd sh` planted first on PATH | none ran; argv exact |
| R2 | + `BASH_ENV` | ignored |
| R3 | + `ENV` | ignored |
| R4 | `SHELLOPTS=xtrace` + command-substitution `PS4` | ignored |
| R5 | `IFS=0`, `IFS=/` | argv exact (bash does not import IFS) |
| R6 | `BASH_FUNC_cd%%` and old-style `cd=() {…}` exported function | ignored (`-p`) |
| R7 | `CDPATH=/tmp` | no effect |
| R8 | `GLOBIGNORE='*'`, `POSIXLY_CORRECT=1` | no effect |
| R9 | no PATH at all | works (PATH set first) |
| R10 | `BASH_XTRACEFD=1` + `PS4` | no effect |
| R11 | odd `TMPDIR` / `HOME` | no effect |
| R12 | child environment dump | `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, `PWD`, `SHLVL`, `_` only |
| R13 | a symlink to uninstall.sh outside the app, run relatively | exit 2 `not inside an app's…` (fails closed) |
| G2a | `format('{0}', github)`, `contains(github,'x')`, `join(github, ',')`, `!github`, `github.ref \|\| github`, `(github).ref` | refused (`github must be read as github.<field>`) |
| G2b | `${{ github.ref_name }}${{ github['token'] }}` (two expressions) | refused |
| G2c | NBSP between `github` and `.token` | refused (unknown char) |
| G2d | YAML `"${{ github['token'] }}"`, `"${{ github.token }}"`, `"${{ github\ttoken }}"` | refused (lint reads parsed values) |
| G2e | `!!binary` base64 of an index expression, `!!str` tag | refused |
| G2f | folded multi-line `${{ github\n['token'] }}`, single-quoted YAML `''token''` | refused |
| G2g | `toJSON(steps)`, `${{ secrets }}`, `inputs.x`, `github.event_name` | refused |
| G2h | check.yml `run-name: ${{ github["token"] }}`; a new `x.yaml` with `toJSON(github)`; a `y.yml` step `if: github['token'] != ''` | refused |
| G2i | `${{ 1.github.token }}`, `${{ github.ref.token }}` | **lint passes**: a name after `.` is treated as a property (note N1); neither reads the token |
| G2j | control `${{ github.sha }}` | passes |

## Notes (non-blocking)

- N1 accept: the lint accepts `${{ 1.github.token }}` because `github` after `.` is treated as a property name. GitHub's lexer reads `1.github.token` (and a leading `.github` after an operator) as a malformed number and rejects the workflow. Even if it were parsed, it would be a property of a number (null). `github.ref.token` is a property of a string (null). Neither reads the token, so this is not a G2 bypass. A stricter rule (`.` must follow a name, `)` or a property) would also close the lint-acceptance gap.
- N2 accept: the 2 nextest timeouts under host load 35 pass alone; neither is a race test.
- §3 Out of Scope untouched. `make security` passed. `claims-scan` was run (276 lines). The round-2 claims `release.yml:4-6`, `workflow-lint.mjs:16-27` and `app-helper-{un,}install.sh` headers hold under the probes above.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin`; `git pull --ff-only` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc …034-…md` | 1 (`reuse: no`) |
| `make tools-up` | 0 |
| `make x CMD="node --test scripts/tests/release-*.test.mjs scripts/tests/app-make.test.mjs"` | 0 (375 / 375) |
| `make x CMD="cargo fmt --all --check && cargo clippy -p helper … && cargo nextest run -p helper --test install_script"` | 0 (42 / 42) |
| `make x CMD="cargo clippy -p agent … && cargo nextest run -p agent --test bundle_check --test release_check"` | 100 (45 / 47, 2 timeouts) |
| `make x CMD="cargo nextest run -p agent --test release_check -E '<the 2 tests>'"` | 0 (2 / 2) |
| G6 probes R1–R13 (fake app in a temp dir, removed) | as above |
| G2 probes (copies of `.github/workflows` in temp dirs, removed) | as above |
| `node scripts/claims-scan.mjs` | 0 |
| `make security` | 0 |
