verdict: PASS (scoped)
mode: scoped
pass_sha: 62f954a

# 008 — review, round 2 (scoped)

run: quick · scope: r1 F1, r1 F2, r1 F3/F4 wording (e15ac9f), security note 1 (9766d9c) · diff `cd74785..62f954a`

Full gate not run, by policy. Run level quick: no preflight and no `test-related`.

## 4.0 test evidence (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

(The task is `security_sensitive`, so it gets no reuse anyway.)

## New tests (run by me at 62f954a)

| test                                                                                                                             | result              |
| -------------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| helper `tunnel::tests::connect_while_running_is_already_connected` (4 rows: {password, cookie} Connect × {password, cookie} run) | pass                |
| core `tunnel::tests::issue_cookie_debug_redacts` (`Effect::IssueCookie`, `Input::Signal`)                                        | pass                |
| core `credentials::tests::next_auth_debug_redacts`                                                                               | pass                |
| core `openconnect::parser::tests::reader_and_parser_debug_hide_buffered_bytes`                                                   | pass                |
| helper `tunnel::tests::cookie_issued_debug_redacts` (`CookieIssued`, cookie `TunnelCommand`)                                     | pass                |
| agent `runtime::cookies::tests::keeper_msg_debug_redacts`                                                                        | pass                |
| core `ipc::frame::tests::encode_zeroizing_matches_encode_and_never_grows`                                                        | pass                |
| agent `--test ping_helper_cli` (4; touches the Agent's `send`)                                                                   | pass, 4/4 first run |
| fmt check; clippy core/helper/agent `-D warnings`                                                                                | 0 / 0               |

## Findings

None blocking.

- **r1 F1:** closed. The tested rows match my r1 probe (`Refused{AlreadyConnected}`, 1 spawn, 1 version run) and add the reverse and same-kind cells. Sibling cells: Idle (T02, T28), other UID (T32), subscribed connection (`Malformed`, r1 probe; T31 covers command connections), Running × each kind (T41).
- **r1 F2:** closed. Every type from my r1 probe table now has a `{:?}`/`{:#?}` assertion: `KeeperMsg`, `NextAuth`, `Effect::IssueCookie`, `CookieIssued`, `LineReader`/`OutputParser`. The fix also covers `Input::Signal` and `TunnelCommand`. Each assertion checks for no planted value and, where one applies, for the `[REDACTED]` marker.
- **r1 F3/F4 wording:** applied exactly as given (`message.rs:56`; task doc Known limit 5).
- **Security note 1:** closed. The Agent's `helper_client::send` now uses `encode_zeroizing`. My sweep (`grep encode( crates/helper/src crates/agent/src`) finds the only other caller at `crates/helper/src/tunnel/start.rs:121`, which is inside `#[cfg(test)]`. Every production IPC frame now goes through a zeroizing buffer.

## Notes

- The new Known limits 11 (cookie length on stdin unverified) and 12 (a server URL, protocol or authgroup edit doesn't delete the cookie: follow-up task) record r1's defer note. The follow-up task still has to be created (011 or a new task).

## Not reviewed (scoped)

Everything outside the scope above: the rest of the r1 surface wasn't re-reviewed, and neither were the `008-log-rev-r1-sec.md` findings other than note 1. No `test-related` and no preflight (quick). `make security` not rerun: no dependency change since r1.

## Commands run

| command                                                                                                 | exit            |
| ------------------------------------------------------------------------------------------------------- | --------------- |
| `git log` / `git diff cd74785..HEAD`                                                                    | 0               |
| `make x CMD="cargo build -p helper -p agent -p ocui-test-support --bins"`                               | 0               |
| `make x CMD="cargo nextest run -p ocui-core -p helper -p agent --lib -E 'test(/connect_while_running…   | …debug_redacts… | encode_zeroizing/)'"` (7) | 0   |
| `make x CMD="cargo nextest run -p agent --test ping_helper_cli"` (4)                                    | 0               |
| `grep -rn "encode(" crates/*/src`                                                                       | 0               |
| `node scripts/test-evidence.mjs check --app app --task-doc …`                                           | 0 (`reuse: no`) |
| `make x CMD="cargo fmt --all --check"`                                                                  | 0               |
| `make x CMD="cargo clippy -p ocui-core -p helper -p agent --all-targets --all-features -- -D warnings"` | 0               |
