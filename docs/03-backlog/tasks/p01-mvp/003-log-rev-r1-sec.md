# 003 — review round 1, security pass

verdict: FAIL
mode: security
pass_sha: e4f426c9c8de8ce82f4f5febe5e03ca7bb3c98e0

run: quick. Full gate not run, by policy. Security pass: steps 1–2, 4b, checks h, i, k only. 4.0–4.2 skipped (the normal review runs them; run level quick, no test-related).

## Findings (most severe first)

### 1. [wording] README claims a stderr warning whenever the Agent log dir "can't be used"; a dir that exists but can't be written drops every line with no warning

- `README.md:46`: "stderr with one `log_dir_unusable` warning when that directory can't be used or `HOME` is unset,". "Can't be used" is an open set. `prepare_dir` (`crates/core/src/logging/dir.rs:29`) only refuses a symlink, a non-directory, or a failed create/chmod/chown. A real directory that already has mode `0700` but can't be written (an ACL deny, or a root-owned dir left by `sudo agent`, which keeps `HOME` on macOS) passes. Every open in `RollingFile::open_day` then fails and the lines are dropped silently. You get no warning and no stderr. The code matches task §8 (symlink, non-directory) and the `logging/mod.rs` doc ("symlink or not a directory, or can't be created"). Only the README sentence is false.
- Reproduced by this probe (exit 1, no `log_dir_unusable` on stderr, dir empty):
  `H=$(mktemp -d); D="$H/Library/Logs/dev.ofsazib.openconnect-ui"; mkdir -p "$D"; chmod 700 "$D"; chmod +a "user:$(id -un) deny add_file,write" "$D"; HOME="$H" ./target/debug/agent --ping-helper --socket "$H/absent.sock"; ls -la "$D"`
- Fixed: `README.md:46-47`, old → new:
  `stderr with one `log_dir_unusable`warning when that directory can't be used or`HOME` is unset,` / `empty or relative)` →
  `stderr with one `log_dir_unusable`warning when that directory is a symlink or not a directory, can't be created or given its mode, or`HOME` is unset,` / `empty or relative; a directory that exists but can't be written drops lines silently)`
- Class: a doc claim over an open set ("can't be used") about the fallback trigger.

| shape                                                      | result                                                                                                                  |
| ---------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| dir is a symlink                                           | warning, stderr (T23)                                                                                                   |
| dir is a file / socket                                     | warning, stderr (T24)                                                                                                   |
| `HOME` unset / empty / relative                            | warning, stderr (I7)                                                                                                    |
| dir `0700` + ACL deny add_file                             | no warning, lines dropped (breaks claim)                                                                                |
| dir `0700` owned by another uid (root, after `sudo agent`) | passes `prepare_dir` (no owner check, mode already equal), so opens fail silently. Read from code, not run (needs root) |
| parent is a file                                           | `Io`, warning (dir test)                                                                                                |

## Probes (new or differing from the impl log)

| #   | probe                                                                                                                                                                     | result                                                                          |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| R1  | `Redacted<String>` with `{:>40}`, `{:#}`, `{:<5?}`, `{:#?}`, inside `Option`/`Vec`, `Redacted<SecretString>`                                                              | `[redacted]`, no planted value                                                  |
| R2  | `SecretBox<Vec<u8>>` `{:?}` / `{:#?}`                                                                                                                                     | no secret bytes                                                                 |
| R3  | `Redacted`/`SecretString` as span fields (`?`, `%`), entered span + event, capture_logs                                                                                   | no planted values; control line present                                         |
| R4  | `Box<dyn Error>` whose message holds a `SecretString`: `%err`, `?err`, `{err:#?}`                                                                                         | `[REDACTED]` only                                                               |
| R5  | FIFO at today's file name                                                                                                                                                 | not opened (lstat), write returns at once, worker never blocks                  |
| R6  | Unix socket at today's file name                                                                                                                                          | dropped, no panic                                                               |
| R7  | hard link at today's name to a same-user file outside the dir                                                                                                             | written and chmod 0600 (see note N1)                                            |
| R8  | prune siblings: trailing/leading space, trailing `\n`, `+026`, month 00/13, day 32, 1900-02-29, `..`, `logx`, `Agent.` (case), `~` suffix, leading `.`, full-width digits | all survive byte-identical                                                      |
| R9  | prune: hard link with a dated name to an outside file                                                                                                                     | only the link name is removed; outside data kept                                |
| R10 | prune: FIFO with a dated name                                                                                                                                             | kept (not a regular file)                                                       |
| R11 | existing file mode `04666` in a `01777` dir                                                                                                                               | narrowed to exactly `0600`                                                      |
| R12 | Agent dir `0700` + ACL deny write                                                                                                                                         | finding 1                                                                       |
| R13 | `/Library/Logs` on this host                                                                                                                                              | `root:wheel 0755`, so no non-root user can plant the Helper dir or its contents |
| R14 | `make security` (after `make security-db`)                                                                                                                                | exit 0: advisories, bans, licences, sources ok, osv no issues, gitleaks clean   |
| R15 | `claims-scan`                                                                                                                                                             | 1 line (README:46), finding 1                                                   |

Guards G1–G6 classified security. No bypass of G1 (by construction, R1–R4), G3, G4 (R8–R10) or G5 within its threat line (symlink/dir/FIFO/socket refused).

## Notes (non-blocking)

- N1, accept: `open_log_file` (`rolling.rs:197`) follows a hard link at today's name. It appends to the link and chmods it. Today only an actor already able to write the dir can do that: the Agent dir is user `0700`, and the Helper dir is root-owned under a root-owned `/Library/Logs`. Hardening option for a later task: `O_NOFOLLOW` plus `nlink == 1` plus `uid == euid` on the opened fd. That would also close the lstat→open race (Known limit 6).
- N2, defer to a later task (no owner named; suggest folding into 009 "View logs" or a logging follow-up): `prepare_dir` doesn't check the Agent dir's owner. After a `sudo agent` run leaves a root-owned `0700` dir, the Agent logs nothing, forever, with no warning. Fix: refuse a dir with `uid != euid` (fallback warning) on the Agent spec.
- N3, defer to 007 (openconnect output parser): the `tracing-subscriber` fmt output doesn't escape `\n` in `%` fields, so a logged server-provided string can forge log lines. No call site in this diff logs external text.

## Commands run

| command                                                                                                       | exit                        |
| ------------------------------------------------------------------------------------------------------------- | --------------------------- |
| `git fetch origin`                                                                                            | 0                           |
| `git diff origin/dev...HEAD --stat` / per-path diffs                                                          | 0                           |
| `make x CMD="cargo test -p ocui-core --test zz_review_probe_003 -- --nocapture"` (temp probe R1–R11, deleted) | 0                           |
| `make security` (first, db missing)                                                                           | 2                           |
| `make security-db`                                                                                            | 0                           |
| `make security`                                                                                               | 0                           |
| `node scripts/claims-scan.mjs -- crates README.md docs/01-technical-specs`                                    | 0                           |
| `make x CMD="cargo build -p agent -q"` + ACL probe R12                                                        | 0 / agent exit 1 (expected) |
| `ls -ld /Library/Logs`                                                                                        | 0                           |
