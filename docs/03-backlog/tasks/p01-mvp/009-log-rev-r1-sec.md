verdict: PASS
mode: security
pass_sha: aca4829ce6ff9833da215aeea195187cfae7a598

# 009 — review round 1, security pass (run: quick)

Scope: the security surface of the diff only (Keychain password read → `Connect` frame, the
Helper client / `Subscribe` stream (Guard 1), the password path (Guard 2), the `--socket` override
(Guard 6, `cli::check_socket_flag`), new log lines, new `unsafe`/deps). Steps 1–2, 4b, checks h, i, k.
4.0–4.2 and checks a–g are the normal review's (not run here). Full gate not run, by policy;
run: quick, so no preflight / baseline / test-related.

## 4.0 reuse check

Not run: security mode skips 4.1–4.2 (`reviewer-rare.md` → _Security pass_). Only probes ran.

## Findings

None blocking.

## Probes (4b)

| #   | probe                                                                                                                                                                          | result                                                                                                |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------- |
| P1  | plan matrix: T25, T47, T46 (silent helper), T44 + `flag_combinations`, T35, T14 + T41, T31, T19, T5, T28, T29, T30, T37, T38, T16, T13, T27, T24b, T26, T15 (22 tests by name) | 22/22 pass                                                                                            |
| P2  | release binary (`cargo build --release`, newer than HEAD) `agent --socket <listening sock>`                                                                                    | exit 2, `--socket requires --ping-helper in release builds`, no connection accepted                   |
| P3  | release binary `--socket=<sock>`                                                                                                                                               | exit 2, no connection                                                                                 |
| P4  | release binary `--socket <sock> --self-test-quit`                                                                                                                              | exit 2, no connection                                                                                 |
| P5  | release binary `--log-level debug --socket <sock>`                                                                                                                             | exit 2, no connection                                                                                 |
| P6  | `check_socket_flag(release=true)`: `--socket=/tmp/a`, `--self-test-quit --socket=…`, `--socket /var/run/<bundle>/helper.sock`                                                  | all `Err`                                                                                             |
| P7  | bypass-by-parse shapes: `--sock` (abbrev), repeated `--socket`, `--ping-helper=false --socket`, `--socket … --timeout-ms`                                                      | clap refuses each (Unknown / Conflict / TooManyValues / MissingRequired); no env var maps to `socket` |
| P8  | `connect_task` vs peer acking `Hello{1}`                                                                                                                                       | no frame after `Hello`; password not sent; `Failed`                                                   |
| P9  | peer answering `Hello` with `Error{Malformed}` then close                                                                                                                      | password not sent; `Failed`                                                                           |
| P10 | peer acking with a non-`Hello` reply (`Disconnected`)                                                                                                                          | password not sent; `Failed`                                                                           |
| P11 | peer acks `Hello{2}` then closes without reading                                                                                                                               | password not received; `Failed` (`io`)                                                                |
| P12 | peer acks v2, takes `Connect`, replies `Refused{SpawnFailed}` / `Error{Malformed}` / non-JSON                                                                                  | password only in the `Connect` frame; outcomes `spawn_failed` / `failed` / `failed`                   |
| P13 | P8–P12 logs at TRACE (`capture_logs`) with planted password, username, server, Profile name                                                                                    | none present in any row; fields are `profile_id`, `outcome`, `error` kind only                        |
| P14 | `UiMsg` / `TunnelState` `Debug` (IP)                                                                                                                                           | `Connected` prints `ip: <redacted>` (tunnel.rs:127)                                                   |
| P15 | new `unsafe` blocks in diff                                                                                                                                                    | none                                                                                                  |
| P16 | `make security` (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep; new deps `objc2-app-kit`, `objc2-foundation` 0.3.2, MIT, pinned)                                     | exit 0, all scanners passed                                                                           |

Guard 6 class ("a caller-chosen socket receives the Keychain password"): siblings tried —
flag spellings (P2–P7), production path given explicitly (P6), 010's reconnect path (by
construction: same controller socket), `--ping-helper` path (returns before the tray, no secret),
env override (none). The check is a parsed check on the typed `Cli`, default branch passes only
the closed allow-list; holds.

Guard 2 class ("password reaches a peer or sink other than an accepted v2 Helper's `Connect`"):
P8–P13; `open_session` requires `Hello{2}` before the pre-encoded frame is written; holds.

## Notes (non-blocking)

- accept: `connect.rs` logs `connect_sent` before `command_frame` opens the socket, so it is logged even when nothing was sent (P8–P11). Ids only, no leak; misleading for a reader. Could be renamed `connect_sending` or moved after the write; no secret involved.
- accept: a peer at the socket can push `CookieIssued` before the first `StateChanged` and the keeper stores it (008's keeper policy decides); integrity-only, bounded by Known limit 5 (release uses only the root-owned production socket dir). Flag: guard — no peer identity check in the Agent (Known limit 5, accepted in plan review).
- note: `make security` needed a temporary symlink to the main checkout's `.security-db` (this worktree has none); removed after the run.

## Commands run

| command                                                                                              | exit |
| ---------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                   | 0    |
| `git diff --stat origin/dev...HEAD`; `git diff origin/dev...HEAD -- <security files>`                | 0    |
| `make x CMD="cargo nextest run -p agent -p ocui-core -E '<22 matrix tests>'"`                        | 0    |
| `make x CMD="cargo nextest run -p agent --test zz_rev_probe_009 --no-capture"` (temp probe, deleted) | 0    |
| `make x CMD="cargo build --release -p agent --locked"`                                               | 0    |
| release-binary `--socket` probe (python listener, 4 shapes)                                          | 0    |
| `make security` (temp `.security-db` symlink, removed)                                               | 0    |
| `node scripts/claims-scan.mjs`                                                                       | 0    |
