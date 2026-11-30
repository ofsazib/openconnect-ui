# 016 — review log, round 1

verdict: FAIL
mode: normal
pass_sha: e336562b581d8eb887601deebed9f02c7169522f
run: quick

Full gate not run, by policy; scoped to the diff via test-related. Run level quick: the reviewer runs no tests;
evidence = the implementer's _Commands run_ at 765c4c1 (HEAD differs only by task log files since).

## 4.0 reuse check (app)

- reuse: no
- reason: HEAD changes README.md since the report's head, not only the task's own log files (condition 3)
- retried: (none)

## New tests and 4.2

- New / changed tests (it-script, it-dockerfile, it-workspace, app-security node tests; crates/it lib + preflight_cli):
  not run (quick); implementer evidence at 765c4c1: node 114 pass / 0 skipped, crates/it lib + preflight_cli 28 + 6 pass, scenarios compile (`--no-run`), `make security` exit 0.
- Lint on touched files (reviewer): `cargo fmt --check` + `cargo clippy --all-targets -D warnings` on crates/it → clean. shellcheck not installed (not a gate tool).
- 4.2 test-related: not run (quick).
- The 12 Test-table rows needing a real `make it` / Final runs (8 scenarios, `make it` run, check-log row, AC6 `make security` row, AC7 route asserts): not run by design (ADR 0003, Known limit 1), not counted as missing.
- Known failure: `ocui-core::boundaries core_has_no_os_or_runtime_dependency` — known (KF-003), not this diff.

## Findings (most severe first)

### F1. G5 kill-pattern charset check admits non-ASCII letters in UTF-8 locales (guard claim false)

- `tests/it/kill-openconnect.sh:20-22` (`case "$path" in *[!A-Za-z0-9/._-]*)`): bash bracket ranges follow
  the locale's collation. With `LC_ALL=en_US.UTF-8` (the user's locale is en_US; Terminal sets a UTF-8 LANG),
  `A-Za-z` also matches `é`, `À`, `ß`, `ǅ`, so a path holding them reaches `sudo -n pkill -KILL -f …`.
  `kill-openconnect.sh:7-8` ("anything else exits 2 before sudo runs") and plan G5 ("refusing any byte
  outside A-Za-z0-9/._-") are false there. The G5 test row passes only because node spawns the script with no
  LANG (C locale). Real-world impact is low: the caller passes the build-time constant `OPENCONNECT` (charset
  checked by core/build.rs), and no non-ASCII char is an ERE metacharacter, so the anchored pattern still
  matches only that path (probe P3). But the guard's stated rule is broken by a sibling shape.
- Reproduce: `LC_ALL=en_US.UTF-8 PATH=<fake sudo>:/usr/bin:/bin bash tests/it/kill-openconnect.sh /Library/é.openconnect` → exit 0, fake sudo logged `-n pkill -KILL -f ^/Library/é\.openconnect( |$)`.
- Fixed: `export LC_ALL=C` near the top of `kill-openconnect.sh` (before the `case`), or an explicit byte
  check that does not depend on the locale; plus a permanent it-script case running the script with
  `LC_ALL=en_US.UTF-8` (and `LANG`) and a non-ASCII path → exit 2, fake sudo not called.
- Class: a shell charset guard written as bracket ranges, evaluated under the caller's locale. Siblings in
  the diff checked: `scripts/it.sh:57-59` (`--openconnect` `/*`, `--docker-timeout` `*[!0-9]*`) — non-ASCII
  digits fall through to `[ -ge ]`, which refuses → fail-closed; Rust validators (`fixture`, `env`) use
  `is_ascii_*` → not affected.

| shape (LC_ALL)                                                                                         | result                                       |
| ------------------------------------------------------------------------------------------------------ | -------------------------------------------- |
| `/é` (en_US.UTF-8)                                                                                     | exit 0, sudo called — **bypass**             |
| `/aÀb` (en_US.UTF-8)                                                                                   | exit 0 — **bypass**                          |
| `/ß` (en_US.UTF-8, en_GB.UTF-8, de_DE.UTF-8)                                                           | exit 0 — **bypass**                          |
| `/ǅ` (en_US.UTF-8)                                                                                     | exit 0 — **bypass**                          |
| same four (C, C.UTF-8)                                                                                 | exit 2                                       |
| every printable ASCII byte 0x20-0x7e as `/a<c>b` (C and en_US.UTF-8)                                   | only `-./0-9A-Z_a-z` pass, identical in both |
| `/a b`, `/a;b`, `/a$b`, `/a\nb`, `''`, `/a*b`, `/a(b`, `/a\|b`, `/a[b]`, `/a\b`, relative, 0 or 2 args | exit 2, sudo not called                      |

Probe code (`needs permanent test`):

```sh
d=$(mktemp -d); printf '#!/bin/sh\necho "$*" >> %s/sudo.log\n' "$d" > "$d/sudo"; chmod +x "$d/sudo"
LC_ALL=en_US.UTF-8 LANG=en_US.UTF-8 PATH="$d:/usr/bin:/bin" bash tests/it/kill-openconnect.sh /Library/é.openconnect
echo "exit $? (want 2)"; test ! -s "$d/sudo.log" && echo "sudo not called (want)"
```

### F2. [process] Test table status stale and the task-018 rows not in it

- `docs/03-backlog/tasks/p01-mvp/016-log-plan.md:231` (AC6 `make security` row): status `not run — needs make it …`
  while _Commands run_ in `016-log-imp-r1.md` has `make security` → exit 0 at 25e124b and 765c4c1. Value should be `pass (765c4c1)`.
- The three post-merge task-018 tests (`scenario::tests::otp_events_fail_the_scenario`,
  `teardown::tests::own_awaiting_otp_is_disconnected_then_idle`, `teardown::tests::the_fake_helper_refuses_provide_otp`)
  exist and are listed only in the plan's _Doc fixes_ table (`016-log-plan.md:338`), not as Test-table rows
  with a status. Add one row each (source `§2 post-merge 018`, status `pass (765c4c1)`).

## Probes (new or differing from the impl log)

| #   | probe                                                                                                                                                                                                                                                                                                                                                                                | result                                                                                                                                                                                                          |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1  | G5 anchored ERE via `/usr/bin/pgrep -f` on argv0-spoofed sleeps: exact path + args, exact path no args, `xXopenconnect`, `x.openconnectZ`, `x.openconnect.helper`, relative `x.openconnect`, `/prefix<path>`, `x.openconnect-`                                                                                                                                                       | only the two exact-path processes match — holds                                                                                                                                                                 |
| P2  | kill-openconnect.sh charset, 12 bad shapes + arg counts (C locale)                                                                                                                                                                                                                                                                                                                   | all exit 2, sudo not called — holds                                                                                                                                                                             |
| P3  | same under en_US/en_GB/de_DE UTF-8 with non-ASCII letters                                                                                                                                                                                                                                                                                                                            | sudo called — F1                                                                                                                                                                                                |
| P4  | it.sh SIGINT during `docker build` (fake build sleeps; one leftover labelled container)                                                                                                                                                                                                                                                                                              | exit 130, leftover removed before build, label `ps` after; temp state dir removed — holds                                                                                                                       |
| P5  | it.sh SIGTERM during `docker build`                                                                                                                                                                                                                                                                                                                                                  | exit 143, same cleanup — holds                                                                                                                                                                                  |
| P6  | `--docker-timeout` siblings `08`, `09`, `010`, `1e1`, `' 5'`, `+5`, `0x5`                                                                                                                                                                                                                                                                                                            | `1e1`/`' 5'`/`+5`/`0x5` → usage exit 2; `08`/`09` pass the range check, then `((…))` errors ("value too great for base") → immediate exit 2 "did not answer" (fail-closed); `010` read as octal (8 s) — note N1 |
| P7  | G6 `checkDockerfile` siblings: `FROM … AS x`, ONBUILD, `COPY --chown`, local `.deb`, `apt-get -y install`, `--allow-unauthenticated`, `-o`, `=V/release`, `/release`, `:amd64=`, ENV, lowercase `run curl`, ARG before FROM, `${V}x`, `. /tmp/other.env`, single `&`, RUN heredoc, `apt-get source`, empty ARG default, `# escape=`, tab-separated FROM, continuation into a comment | all refused; passes: the real file, CRLF copy of it, `rm -rf /*`, `chmod 4755`, `openssl s_client -connect` — all on the plan's reviewed allow-list and none pulls an image or package — holds                  |
| P8  | AC4 class: `cargo fmt --all --check -v` file list                                                                                                                                                                                                                                                                                                                                    | no `crates/it/` file (core/agent/helper/test-support only) — holds                                                                                                                                              |
| P9  | G2 class: every `docker` rm/kill/stop/prune/restart call in it.sh and crates/it                                                                                                                                                                                                                                                                                                      | one `rm -f` fed by the label `ps`; `docker restart` only on the env-validated container id — holds                                                                                                              |
| P10 | P2/R5 sibling: the Agent's process name in dev and bundle                                                                                                                                                                                                                                                                                                                            | `crates/agent` bin `agent`; bundle `CFBundleExecutable agent` → `pgrep -x agent` sees both — holds                                                                                                              |
| P11 | `Status` read-once of `Exited` (teardown `Exited{own}` → Done)                                                                                                                                                                                                                                                                                                                       | `crates/core/src/tunnel.rs:948-950` moves `Exited` → `Idle` on `Status` — holds                                                                                                                                 |
| P12 | fixture password location                                                                                                                                                                                                                                                                                                                                                            | only `tests/it/ocserv/it-user.env` in HEAD's tree; one commit in history; matches `[A-Za-z0-9]{24}` — holds                                                                                                     |
| P13 | `make help` count / product crates untouched                                                                                                                                                                                                                                                                                                                                         | 22 targets; no diff under crates/core, agent, helper, test-support — holds                                                                                                                                      |

## Checks

- a / a2 / b: ACs 2–6 met by passing tests (impl evidence); AC1, AC7, §13 l1 and the check-log half of §13 l5 are
  the human-only rows (not run by design). Test table complete apart from F2. §8 l1–l4 each have a row.
- c: §3 untouched (no CI, no UI automation, product code unchanged).
- d: Helper command set and VPN-credential invariants not touched (no Helper/Agent change; password sent over
  IPC as `WirePassword`, `Fixture` Debug redacted, failure messages print `Reply` Debug only).
- e: N/A — no provisioning.
- f: spec terms used (Profile, Helper, Agent, Tunnel, Session cookie).
- g: fmt + clippy clean on crates/it; `nosemgrep` exemption names its rule and reason.
- h: `make security` exit 0 at 765c4c1 (impl evidence); `cargo deny --manifest-path crates/it/Cargo.toml` from the
  repo root uses `<cwd>/deny.toml` (cargo-deny 0.22.1 `check --help`).
- i: claims-scan 126 lines; the impl log's `line | cleared by` holds except `tests/it/kill-openconnect.sh:7-8` (F1).
- k: G5 classed as a convention guard (protects other processes from a root SIGKILL, input is a build-time constant);
  its doc claim is broken → FAIL under check i, fix preferably in code (F1).

## Notes (non-blocking)

- N1 accept: `--docker-timeout 08`/`09` fail closed with a misleading message and `010` means 8 s (bash octal in
  `((…))`); the Makefile never passes the flag. Cheap fix if F1 is touched anyway: `docker_timeout=$((10#$docker_timeout))` after the digit check.
- N2 accept: `fixture::load` (`std::fs::read_to_string`) and `env` (`is_file`) are blocking calls inside async
  `scenario::run`; tiny reads in a test harness.
- N3 accept: `cookie_rejected_then_password` sends a clean `Disconnect` before the restart; if the Helper's clean
  Disconnect makes openconnect log the session off, `CookieRejected` would follow from the logoff, not only the
  restart. The scenario still follows §2's steps; worth a look at the first human `make it` run.
- N4 accept: impl log note "`--config` is not a `check` option" is inaccurate (`cargo deny check --help` lists it);
  behaviour is right because the default is `<cwd>/deny.toml` = the root file.

## Commands run

| command                                                                                                                                                                                                           | exit                                       |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| `git fetch origin`; `git diff --stat origin/dev...HEAD`; `git log 765c4c1..HEAD --stat`; `git merge-base --is-ancestor origin/dev HEAD`                                                                           | 0                                          |
| `node scripts/test-evidence.mjs check --app app --task-doc …/016-ocserv-integration-test-target-make-it.md`                                                                                                       | 1 (reuse: no)                              |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                    | 0                                          |
| `make tools-up`                                                                                                                                                                                                   | 0                                          |
| `make x CMD="cargo fmt --manifest-path crates/it/Cargo.toml --check && cargo clippy --locked --offline --manifest-path crates/it/Cargo.toml --target-dir target/it --all-targets -- -D warnings && shellcheck …"` | 127 (fmt, clippy clean; shellcheck absent) |
| P1 `/usr/bin/pgrep -f "^<escaped>( \|$)"` against argv0-spoofed sleeps                                                                                                                                            | 0                                          |
| P2/P3 `bash tests/it/kill-openconnect.sh <shape>` with fake sudo, LC_ALL C / C.UTF-8 / en_US / en_GB / de_DE UTF-8                                                                                                | 0 / 2 per shape                            |
| P4/P5 `bash scripts/it.sh --openconnect <fake>` with fake docker/cargo/pgrep/sudo, SIGINT / SIGTERM to the group during build                                                                                     | 130 / 143                                  |
| P6 `bash scripts/it.sh … --docker-timeout <t>` (7 shapes)                                                                                                                                                         | 2 / 0                                      |
| P7 `node g6probe.mjs` (checkDockerfile over 27 shapes)                                                                                                                                                            | 0                                          |
| P8 `cargo fmt --all --check -v`                                                                                                                                                                                   | 0                                          |
| P12 `git grep -lF <fixture>` / `git log --all -S`                                                                                                                                                                 | 0                                          |
| `make -s help \| wc -l`                                                                                                                                                                                           | 0 (22)                                     |
| `cargo deny check --help`                                                                                                                                                                                         | 0                                          |
