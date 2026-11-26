verdict: PASS
mode: security
pass_sha: cd74785b1d81bcfc066f7248f519021cef9a715a

# 008 — review round 1, security pass

Task 008, branch `task/008-capture-store-and-reuse-the-session-cookie`, round 1, base `origin/dev` (93359ae; `git fetch` timed out offline, local ref used), run `quick`.
Scope: the security surface only (`.claude/reviewer-rare.md` → _Security pass_). Covered: steps 1–2, the 4b probes, the state matrix, and checks h, i and k on the cookie capture, the IPC, the Keychain storage and guards G1–G4. 4.0–4.2 were skipped (the normal review runs them, and run `quick` forbids `test-related`). Checks a–g were not reviewed. The full gate was not run, by policy.

## Findings

None blocking.

## Probes (all run against the working tree at pass_sha; temporary files, deleted)

| #   | probe                                                                                                                                                                                                                                                                        | result                                                                                             |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| P01 | `Secret` siblings in a whole `Connect`: `cookie`/`COOKIE` tag, duplicate `Cookie` key, array, object, `true`, escaped `\n` `\r` `\u0000` `'` `\"` `é` `\u007f` ` v`, seq form, unit, `{"Cookie","Password"}` reversed, `{"Session"}`, `"Cookie "` key, extra top-level field | every one `Malformed`; escaped valid `v; a=b` accepted as `v; a=b`                                 |
| P02 | `CookieIssued` reply siblings: duplicate `cookie`, escaped LF, `null`, 4097 bytes, lower-case type, bad uuid, upper-case uuid                                                                                                                                                | all refused; error Debug has no value                                                              |
| P03 | Parser: `v\r\n` line 1; empty line 1 then valid; cut line 1 then valid; valid on stderr (PrintCookie); Plain stdout; byte-at-a-time feed of two lines; 4096 bytes no `\n` at EOF; Debug of a parsed signal                                                                   | none / none / none / no cookie / none / exactly 1 / none / redacted                                |
| P04 | Account siblings `-session-cookie`, ` -session-cookie`, `-session-cookie `, U+2010 prefix → never the cookie account; password `delete` for user `session-cookie` leaves the cookie; `Reply`/`Secret` Debug and `{:#?}`                                                      | hold                                                                                               |
| S1  | Real Helper, cookie `Connect`, fake prints a valid cookie shape on stdout line 1                                                                                                                                                                                             | 0 `CookieIssued`; Helper trace stderr has neither the line nor the stdin cookie                    |
| S2  | Real Helper, password run, valid cookie shape on stderr                                                                                                                                                                                                                      | 0 `CookieIssued`; not logged                                                                       |
| S3  | Real Helper, password run, stdout line 1 ` PROBE`, `PROBE'q`, `PROBE\r`, ANSI, `é`                                                                                                                                                                                           | 0 `CookieIssued`; not in trace log                                                                 |
| S4  | Two real subscribers on separate sockets plus a command connection, one password run                                                                                                                                                                                         | each subscriber gets exactly 1; the command connection gets 0; `Status` holds no value; not in log |
| S5  | A subscriber that connects after the cookie was issued                                                                                                                                                                                                                       | 0 (not replayed; no copy kept)                                                                     |
| K1  | Keeper cross-Profile: `Rejected(P2)` / `UserDisconnect(P2)` leave P1's cookie; P2 marked drops only P2; `UserConnect` unmarks; `capture_logs` and `KeeperCore` Debug                                                                                                         | hold; no value in logs                                                                             |
| K2  | `keeper_msg`: `AuthFailed`/`Exited{Code(0)}` in `StateChanged` and `Status` → `None`; `CookieRejected` maps to its own `profile_id`                                                                                                                                          | holds                                                                                              |
| SEC | `make security` (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep), with `.security-db` symlinked from the main checkout and then removed                                                                                                                             | all scanners passed                                                                                |

### State matrix (real Helper binary): `Connect{Cookie}` × phase, and `SessionCookie` × Stopping

| phase                                          | `Connect{Cookie}`                                                                                      | extra                                                                                          |
| ---------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------- |
| Idle                                           | `Connecting`; argv has `--cookie-on-stdin` and no `--printcookie`/`--passwd-on-stdin`; stdin == `ck\n` | —                                                                                              |
| Starting (`version-gate`)                      | `Refused{AlreadyConnected}`; 1 spawn, stdin is the first run's password                                | —                                                                                              |
| Running                                        | `Refused{AlreadyConnected}`; 1 spawn                                                                   | —                                                                                              |
| Stopping (`ignore-int` + Disconnect in flight) | `Refused`                                                                                              | cookie printed while `Disconnecting` (fake `printed` confirmed) → 0 `CookieIssued`, not logged |
| Exited (`exit-early`)                          | `Connecting`; second spawn                                                                             | —                                                                                              |
| other UID                                      | `PeerRejected` (T32 and 006's `other_uid_gets_peer_rejected_before_any_read`)                          | —                                                                                              |

The actor clears `parked` after every `feed` (`tunnel/mod.rs:428-435`), so a refused cookie `Connect` leaves no copy behind. `Input::Connect` carries no secret kind, so the phase table is the same for both kinds by construction.

## Checks h, i, k

- h: VPN credentials only in the Keychain. The cookie appears only on openconnect's stdin, in the `CookieIssued` frame and in the Keychain item. argv takes `AuthInput` (no value), and the env is exactly `PATH` and `STDBUF1=L` (T02, T27). Every log line carries ids and kinds only. Debug is redacted on `SessionCookie`, `Signal`, `Secret`, `Reply`, `KeeperMsg` and `CookieIssued`. Helper command set: the peer check is unchanged, and a cookie `Connect` is tested for malformed, oversize and wrong-version frames and a wrong peer (T31, T32, T40). No `unsafe` and no new dependency. The `PartialEq` used only by tests exits early on length, and no decision compares cookies.
- i: the security-surface claims I checked hold: `secret.rs` (any other key or two keys fails), `frame.rs` (never grows), `tunnel/mod.rs` (never on the broadcast) and `process.rs` (env, chunk zeroized). The impl log clears each claim.
- k: G1–G4 are security guards. Each has a fail-closed default: parser `None`, decode `Malformed`, `keeper_msg` `_ => None`, `start` `_ => SpawnFailed`. Each is typed or a byte loop; none uses a regex over source. No bypass was found.

## Notes (non-blocking)

- defer → 009: `crates/agent/src/runtime/helper_client.rs:81` encodes requests with `encode`, not `encode_zeroizing`. Once 009/010 send a cookie (or password) `Connect`, the Agent's freed frame `Vec` keeps a copy. Known limit 7 doesn't list it. Fix: one line, `encode_zeroizing`. Flag: secret.
- accept: Known limit 2. Any process with the allowed UID can `Subscribe` and receive `CookieIssued` with no macOS prompt. That is weaker than a Keychain read, which prompts, so the task doc's "same trust level … after the macOS prompt" wording is generous. The P3 code-signature peer check narrows it. Flag: secret.
- for the normal reviewer (unverified offline): openconnect's `read_stdin` may read at most 1024 bytes (`fgets(buf, 1025)`, the same bound as `MAX_PASSWORD_BYTES`). If so, a 1025–4096-byte cookie is cut on `--cookie-on-stdin` and costs one `CookieRejected` attempt. That is a correctness issue, not a leak.
- for the normal reviewer: the plan's state-matrix line says `connect_while_running_is_already_connected` gets a cookie row. It wasn't added. The behaviour holds by construction and in the probes above.

## Commands run

| command                                                                                                      | exit                                           |
| ------------------------------------------------------------------------------------------------------------ | ---------------------------------------------- |
| `git fetch origin`                                                                                           | 0 (timed out offline; used local `origin/dev`) |
| `git diff origin/dev...HEAD` (stat, crates)                                                                  | 0                                              |
| `make x CMD="cargo nextest run -p ocui-core --test zz_secprobe_008 --no-fail-fast"`                          | 0                                              |
| `make x CMD="cargo nextest run -p helper --test zz_secprobe_008 --no-fail-fast"` (S1–S5)                     | 0                                              |
| `make x CMD="cargo nextest run -p agent --test zz_secprobe_008 --no-fail-fast"`                              | 0                                              |
| `make security` (without DB)                                                                                 | 2 (DB missing in worktree)                     |
| `make security` (DB symlinked from main checkout)                                                            | 0                                              |
| `node scripts/claims-scan.mjs`                                                                               | 0                                              |
| `make x CMD="cargo nextest run -p helper --test zz_secprobe_008 --no-fail-fast --no-capture"` (state matrix) | 0                                              |
| `make x CMD="cargo nextest run -p helper --test zz_secprobe_008 --no-capture -E 'test(m_stopping)'"`         | 0                                              |
