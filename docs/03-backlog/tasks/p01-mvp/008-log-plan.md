# 008 — development plan

run: quick · round 1 · mode: build · plan review: yes · branch `task/008-capture-store-and-reuse-the-session-cookie`

No new crate. One new workspace dependency feature at most: none planned (`secrecy`/`zeroize`
are already re-exported by `ocui_core::redact`). No `unsafe`. No ADR unless the plan review picks
option A of Q1 (that one changes the Tunnel's process model and needs one).

## Clarifications needed (blocking: rule on these before the build)

The task doc's capture mechanism doesn't match openconnect 9.21. I read this from source (tag `v9.21`,
`gitlab.com/openconnect/openconnect`, `main.c`) and from a test on this host (macOS 26.5):

| # | Fact | Evidence |
| --- | --- | --- |
| F1 | `--printcookie` sets `cookieonly = 2`; after auth openconnect runs `printf("%s\n", vpninfo->cookie)`: a **bare** cookie line on stdout, **not** `COOKIE='<v>'`. `COOKIE='%s'` is printed only by `--authenticate` (`cookieonly = 3`), together with `HOST=`, `CONNECT_URL=`, `FINGERPRINT=` and `RESOLVE=`, and openconnect then exits. | `main.c:2011-2016`, `2403-2433` |
| F2 | While `cookieonly != 0`, `write_progress` sends **every** progress line to stderr. With `--printcookie`, `Configured as …` therefore goes to **stderr**, and 007's parser only matches it on stdout. As written, the task would break `Connected` detection for every password connect. | `main.c:2556-2563` (`if (cookieonly) outf = stderr;`) |
| F3 | stdout is a pipe, so it is fully buffered, and openconnect never flushes stdout (`fflush(outf)` only reaches stderr under `cookieonly`). The cookie line reaches the Helper only when openconnect calls `exit()`. A SIGKILL or crash loses it, and so does the §11 QA step (`kill -9`). | `main.c:2577`; `setbuf(3)`; host test: a pipe reader saw the line 2 s late, at exit |
| F4 | macOS libc honours `STDBUF1=L` (or `_STDBUF_O=L`) in the environment and makes stdout line-buffered. With it the same host test saw the line at +0 s. Earliest macOS version that honours it: **not verified** (only 26.5 was tested; the bundle targets macOS 13, task 017). | `setbuf(3)` on this host; host test |
| F5 | The vpnc-script (a child of openconnect) inherits openconnect's stdout. BSD `route add` prints lines like `add net 10.0.0.0: gateway …` there. The script runs after the cookie is printed (`openconnect_make_cstp_connection` comes after the print). | `main.c:2425-2436`, `script.c:660-690` |
| F6 | Account `<profile-id>:session-cookie` collides with 004's password account `<profile-id>:<username>` for the valid username `session-cookie`. 001's `Username` accepts it, and refuses only empty, too long, control characters, whitespace and a leading `-`. | `crates/core/src/profile/field.rs`, `credentials/account.rs` |

**Q1: capture mechanism.** Options:

- **P (recommended, planned below):** keep `--printcookie`, add `STDBUF1=L` to openconnect's
  environment (closed list: `PATH`, `STDBUF1`; neither holds a secret), and give the parser a
  mode chosen from the `AuthInput`. In `PrintCookie` mode, the **first stdout line**, when it ends
  with `\n`, wasn't cut by the 4096-byte cap and passes the value rule, becomes
  `SessionCookie`. Every later stdout line is unrecognized (vpnc-script output, F5). The stderr
  table also gets the `Configured as` / `Connected as` shape (F2). In `Plain` mode (cookie
  `Connect`) the table is 007's, unchanged. Cost: small and local. Risk: F4 on older macOS
  (Known limit 5).
- **A:** two-phase. `openconnect --authenticate --passwd-on-stdin …` prints `COOKIE='<v>'` (the
  shape the task doc wrote; spec §Vocabulary also says "token from `openconnect --authenticate`")
  and exits, which flushes stdout. Then the Helper runs `--cookie-on-stdin` itself. This is robust
  to F3 and F4 and leaves 007 untouched. Cost: the Tunnel machine and actor gain an auth child and
  phase (teardown, signals and Disconnect during phase 1), the Helper holds the cookie between
  the phases, and 005's argv needs `CONNECT_URL` (a gateway-supplied URL, re-parsed as a 001
  `ServerUrl`) or GP portal Profiles regress. Needs an ADR. Estimate grows well past 5.
- **pty:** `--printcookie` with stdout on a raw-mode pty, which line-buffers on every macOS. Platform
  code (`openpty`, `cfmakeraw`, EIO-as-EOF on the master) is added to the Helper's `platform/process.rs`. F2 and
  F5 still apply.

**Q2: cookie account name (F6).** Proposed: `<profile-id>:-session-cookie`. 001 refuses a
leading `-` in a `Username`, so `AccountName::new(id, username)` can never produce it
(by construction). It still starts with `<id>:`, so 004's `delete_all_for_profile` removes it.
Alternative: keep `<id>:session-cookie` and have 001 refuse the username `session-cookie`
(this widens 001's rule).

**Q3: `next_auth` shape.** The doc gives `next_auth(profile_id, store) -> AuthInput`. The caller
then has to read the cookie a second time, and it can be deleted in between. Proposed:
`next_auth(id, store) -> NextAuth` (`Cookie(SessionCookie)` | `Password`), with
`NextAuth::input() -> AuthInput`.

**Q4: §8 "two `COOKIE=` lines in one session → two events".** Under P, openconnect prints the
cookie once per process (F1). Only the first stdout line can be a cookie, so a second line yields
none. "The second replaces the first" holds across two password connects (two runs → two
`CookieIssued` → one item). _Doc fixes_ has the row.

**Q5: protocol version.** The doc says "IPC v2". `PROTOCOL_VERSION` is already `2` and nothing has
shipped, so the plan keeps `2` (no bump). A bump would be a one-line change plus 006's
version tests.

## Design rulings (for the plan review)

| # | Ruling | Why |
| --- | --- | --- |
| R1 | Cookie value rule (`SessionCookie::parse`): 1–4096 bytes, each byte in `0x21..=0x7E` except `'` (0x27) and `"` (0x22). Closed refusal list `CookieRule::{Empty, TooLong, ForbiddenByte}`. Space (0x20), DEL, every control byte and every non-ASCII byte are refused. | The doc's rule ("printable ASCII, no quote, CR, LF, NUL"), narrowed by **space**. A bare-line shape (F1) can't otherwise tell a cookie from script output (F5), which usually has spaces. Known openconnect cookie formats (`webvpn=…`, GP `authcookie=…&portal=…` URL-encoded, `DSID=`, `SVPNCOOKIE=`, `MRHSession=`) have none. |
| R2 | `LineReader` passes each line with its end: `LineEnd::{Newline, Cut, Eof}`. Only the cookie shape checks it (`Newline` only). 007's shapes ignore it, so their behaviour doesn't change. | A 4097-byte line is cut to 4096 bytes and handed on (007 T06). Without the end kind a cut cookie would be accepted truncated, and a line with no `\n` at EOF may be partial. |
| R3 | `LineReader` zeroizes its buffer (whole capacity) instead of `clear()` after each line, and the drain zeroizes its 8 KiB read buffer after each `feed`. | The cookie bytes would otherwise stay in reused buffers. Capacity stays 4096 (007's bound is unchanged). |
| R4 | The Tunnel machine gets `Input::Signal { SessionCookie }`. In `Running` it returns `Effect::IssueCookie { profile_id, cookie }` and changes nothing else (no state change, no failure reason). In every other phase it is ignored and counted, and the cookie is dropped. | Pure and testable over the state matrix. `Stopping` covers a user `Disconnect` already in progress. |
| R5 | Cookies don't go on the state `broadcast` (its ring buffer keeps each value until 64 later sends overwrite it, so the Helper would hold a copy). Each `Subscription` gets its own `mpsc::Receiver<CookieIssued>` (capacity 4). The actor keeps the senders, prunes closed ones, `try_send`s one clone per live sender and then drops its own copy. No live sender, or a full queue, → `cookies_undelivered += 1` (saturating), no log line. | AC "Helper holds no copy after sending"; §8 "no subscriber → dropped; counted, not logged". |
| R6 | A subscribed connection's task `select!`s on state events and cookies. A cookie is sent as `Reply::CookieIssued { profile_id, cookie }` with the same write deadline as state events (007 R9). It logs `cookie_sent` (debug) with `peer_uid` and `profile_id` only. | Same rules as `StateChanged`. |
| R7 | Every frame the Helper writes, and the frames the Agent reads, go through buffers zeroized on drop. `frame::encode_zeroizing` serializes into one pre-sized `Zeroizing<Vec<u8>>` (capacity `HEADER_LEN + MAX_FRAME_LEN`, a writer that refuses to grow it → `FrameTooLarge`), so no reallocation leaves a copy. | Guard 2; no stray cookie bytes in freed memory that our code owns. serde_json's own internals are a Known limit. |
| R8 | `Secret` is `Password(WirePassword)` \| `Cookie(SessionCookie)` (externally tagged: `{"Cookie":"<v>"}`). A refused value, both keys at once, an unknown kind (`Totp`, a test-defined `TestOnlyKind`), a non-string or `null` → `IpcError::Malformed`, and nothing is spawned. | §8b Guard 3. |
| R9 | `start()`: `Secret::Password` → `AuthInput::Password` (`--passwd-on-stdin --printcookie`, mode `PrintCookie`). `Secret::Cookie` → `AuthInput::Cookie` (`--cookie-on-stdin`, mode `Plain`). The default arm stays `SpawnFailed` (`Secret` is `#[non_exhaustive]`). `write_secret` writes the cookie bytes + `\n` the same way as the password. | §2, §9b (006). |
| R10 | Agent: `runtime::cookies::CookieKeeper` runs on its own named std thread (`cookie-keeper`). It is fed by an unbounded `std::sync::mpsc` channel with a closed message list `KeeperMsg::{Issued{profile_id, cookie}, Rejected{profile_id}, UserConnect{profile_id}, UserDisconnect{profile_id}}`. `keeper_msg(&Reply) -> Option<KeeperMsg>` maps `CookieIssued` → `Issued`, and `StateChanged`/`Status` with `Exited { reason: CookieRejected }` → `Rejected`. Every other reply → `None` (the default branch maps to nothing). | §4c "Keychain writes on an Agent worker thread; the event reader task hands the cookie to it through a channel". 009 wires the reader and the menu actions to it. |
| R11 | The keeper's rules (closed table): `Issued(p)` → `set_cookie(p)` unless `p` is marked user-disconnected (then dropped, counted). `UserDisconnect(p)` → mark `p`, `delete_cookie(p)` (`NotFound` is fine). `UserConnect(p)` → unmark `p`. `Rejected(p)` → `delete_cookie(p)`. A store error is logged as `cookie_store_failed` with `profile_id` and the error **variant** only. | Closes the race where a `CookieIssued` frame arrives after the user's Disconnect. A Disconnect makes openconnect log the session off (SIGINT), so that cookie is dead. |
| R12 | `CredentialStore` gains `get_cookie(id) -> Result<SessionCookie, _>`, `set_cookie(id, &SessionCookie)` and `delete_cookie(id)`. `CredentialError` gains `InvalidCookie(CookieRule)`, returned when stored bytes fail R1. Keychain item: service bundle id, account per Q2, label `OpenConnect UI session — <id>`, data = cookie bytes. | §2, §4c. |
| R13 | `next_auth` closed table: `get_cookie` `Ok(c)` → `Cookie(c)`; every `Err` (`NotFound`, `InvalidCookie`, `Locked`, `AccessDenied`, `Other`) → `Password`. | FR-RECON-002: cookie first, then full auth. A cookie that can't be read is never used. |
| R14 | openconnect's environment is exactly `PATH=/usr/bin:/bin:/usr/sbin:/sbin` and `STDBUF1=L` for both auth kinds. | F3/F4 (option P). One environment means one test. |

## Architecture & Design

| Piece | Crate / module | OS-neutral? | Thread / task |
| --- | --- | --- | --- |
| `SessionCookie`, `CookieRule`, `MAX_COOKIE_BYTES` (R1): `Debug` → `SessionCookie([REDACTED])`, no `Display`, `Clone`, constant-time-ish `PartialEq`, `Serialize`, rule-applying `Deserialize` visitor (as `WirePassword`). Test-only live counter (`cfg(any(test, feature = "test-counters"))`) | `ocui-core::credentials::cookie` | yes | any |
| `AccountName::session_cookie(id)`, `cookie_label(id)` | `ocui-core::credentials::{account, mod}` | yes | any |
| `CredentialStore` cookie methods; `MemoryCredentialStore` impl; `next_auth` / `NextAuth` (R13) | `ocui-core::credentials` | yes | caller's (a worker) |
| `Flag::PrintCookie`; `build` adds it after `--passwd-on-stdin` for `Password` only | `ocui-core::openconnect::args` | yes | any |
| `OutputMode::{PrintCookie, Plain}` (`OutputMode::of(AuthInput)`), `LineEnd`, `Signal::SessionCookie(SessionCookie)`, mode-dependent tables | `ocui-core::openconnect::parser` | yes | the Helper's drain tasks |
| `Input::Signal{SessionCookie}` → `Effect::IssueCookie` (R4) | `ocui-core::tunnel` | yes | the Tunnel actor |
| `Secret::Cookie`, `Reply::CookieIssued`, `frame::encode_zeroizing` | `ocui-core::ipc` | yes | both binaries |
| `spawn(verified, argv, mode)`, the `STDBUF1=L` env, drain buffer zeroize, `write_secret` cookie arm | `helper::platform::process` | macOS/unix | the Helper's tokio tasks |
| `start()` auth mapping (R9) | `helper::tunnel::start` | — | start task |
| Cookie senders, `IssueCookie` fan-out, `cookies_undelivered`; `Subscription.cookies` | `helper::tunnel` | — | the actor |
| `serve_subscriber` cookie arm, `log_reply` arm, zeroizing `send` | `helper::server::connection` | — | the connection task |
| Keychain adapter cookie methods | `agent::platform::keychain` | macOS | caller's worker (debug panic on main, 004) |
| `CookieKeeper`, `KeeperMsg`, `keeper_msg` (R10, R11) | `agent::runtime::cookies` | logic yes (fake store) | own thread `cookie-keeper` |
| `read_reply` zeroizing body | `agent::runtime::helper_client` | — | tokio worker |

IPC messages added: `Secret::Cookie` (inside `Request::Connect`) and `Reply::CookieIssued
{ profile_id, cookie }`, sent only on a subscribed connection.

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list | Default branch |
| --- | --- | --- | --- | --- | --- |
| G1 cookie capture | Typed. The cookie shape applies only in `OutputMode::PrintCookie`, only on `Stream::Stdout`, only to stdout line #1 with `LineEnd::Newline`; the bytes go through `SessionCookie::parse` (byte loop, no regex) | A `SessionCookie` signal exists only for a value passing R1 that was stdout line 1 of a password run | Protects against gateway or script output faking, truncating or oversizing a cookie. Doesn't protect against a gateway sending a valid-looking but wrong cookie (rejected on use: Known limit 1) | Line 1 of stdout, ends `\n`, not cut, R1 bytes | Every other line/stream/mode/end → `None` + `unrecognized_lines += 1`. Test: a `TestOnly-\x7f` line built in the test |
| G2 cookie on the wire | By construction. `SessionCookie` has no `Display`, a redacted `Debug` and no field access except `expose_secret`. `CookieIssued` is the only `Reply` holding one. Argv takes `AuthInput` (no value). Env is a fixed list (R14). Logs take `kind()` / ids only | The value reaches only openconnect's stdin, the `CookieIssued` frame and the Keychain item | Protects against leaks through argv, env, logs, errors, `Debug` and other frames. Doesn't cover kernel pipe buffers or serde_json internals (Known limit 7) | stdin write; `CookieIssued` frame; Keychain data | — (no branch: the types offer no other path; tested with a planted cookie on each path) |
| G3 `Connect` with a cookie | Typed decode (`Secret` serde + R1 visitor) | Only a `Secret` with exactly one of `Password`/`Cookie` and a value passing its rule reaches the actor | Protects against a local peer sending an oversized or malformed cookie, or an unknown secret kind | `{"Password":<rule-ok>}`, `{"Cookie":<R1-ok>}` | `Malformed`, nothing spawned. Test: `{"TestOnlyKind":"x"}` |
| G4 keeper mapping | `match` on `Reply` | Only `CookieIssued` stores. Only `Exited{CookieRejected}` and the user's Disconnect delete | Protects against a different event deleting or storing a cookie | `CookieIssued`; `StateChanged`/`Status` + `Exited{CookieRejected}` | `None`. Test: every other `Reply` variant and `Exited` reason |

## Test Table

Ids T01–T40. `status` is `planned` for all. Red is what each test asserts against the current code.

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| AC1, §13.1, §9b 005 | T01 `args::tests::every_field_combination_matches_the_token_list` (updated) + `printcookie_only_for_password` | red: no `--printcookie`. green: Password argv has `--passwd-on-stdin`,`--printcookie`,`--non-inter` in that order; Cookie argv has `--cookie-on-stdin` and neither `--printcookie` nor `--passwd-on-stdin`; 112 cases; `BARE` allow-list gains `--printcookie` | planned |
| AC1, §13.1 | T02 `tunnel/tests.rs::password_connect_records_printcookie` and `cookie_connect_records_cookie_on_stdin_only` (fake) | green: the fake's recorded argv equals `args::build(…, auth)` for each; cookie run: stdin record == `<cookie>\n`, argv has no `--printcookie`/`--passwd-on-stdin` | planned |
| AC2, §13.2, G1 | T03 `parser::tests::cookie_line_shapes` | green: `PrintCookie`/stdout line 1 `v` (1 byte), `a`×4096, all 92 allowed bytes → exactly one `SessionCookie` with that value; refused (each `None`, counter +1): empty, `a'b`, `"v"`, `COOKIE='v'`, `v trailing`, `xCOOKIE='v'`, `v\r` (CRLF), `v\0`, `vé`, `\x1b[0mv`, `v\x7f`, `TestOnly-\x7f` | planned |
| AC2, G1, R2 | T04 `parser::tests::cookie_boundaries_and_line_end` | green: 4096-byte value + `\n` → cookie; 4097-byte → cut → none (and `Cut` reported); a valid value with no `\n` then EOF (`finish`) → none; split across chunks at every offset of a 64-byte cookie → one cookie (proptest) | planned |
| AC2, G1, Q4 | T05 `parser::tests::only_first_stdout_line_in_printcookie_mode` | green: line 1 invalid then line 2 valid → none; line 1 valid, line 2 valid → one (line 2 counted); the valid line on stderr → none; in `Plain` mode on stdout → none | planned |
| F2, §9b 007 | T06 `parser::tests::connected_on_stderr_in_printcookie_mode` | red: stderr `Configured as` → none. green: `PrintCookie` stderr → `Connected{ip}`; `Plain` stderr → none (007 unchanged); all 007 tests pass in `Plain` | planned |
| §9b 007, R3 | T07 `parser::tests::buffer_zeroized_after_line` + 007 T05–T08 rerun | green: after a cookie line the reader's spare capacity is all zero; capacity == 4096 | planned |
| G2, T09-of-007 | T08 `parser::tests::signal_debug_redacts` (extended) | green: `{:?}`/`{:#?}` of `SessionCookie` signal == `SessionCookie([REDACTED])`, has no planted value | planned |
| R1 | T09 `credentials::cookie::tests::rule_table` + `serde_applies_rule` + proptest round trip | green: every byte 0..=255 at position 0 of a 3-byte value: accepted iff `0x21..=0x7E` minus `'` `"`; `Empty`/`TooLong` at 0/4097; JSON round trip of any R1 value; Debug redacted; `PartialEq` by value | planned |
| AC4, §13.4, R13 | T10 `credentials::tests::next_auth_table` (fake store with an error injector) | green: stored → `Cookie(v)` (value equal); none → `Password`; each of `InvalidCookie`, `Locked`, `AccessDenied`, `Other(-1)` → `Password` | planned |
| AC3, §13.3 | T11 `credentials::memory::tests::cookie_set_get_replace_delete` | green: set A then B → one item under `<id>:-session-cookie`, `get_cookie` == B; delete → `NotFound`; delete again → `NotFound` | planned |
| AC5, §13.5, §9b 004 | T12 `memory::tests::delete_all_removes_cookie` + `agent/tests/keychain_store.rs::delete_all_for_profile_removes_only_that_profile` (row added) | green: password + cookie of p1 and p2; `delete_all_for_profile(p1)` → `2`, p2's two items left | planned |
| §8 rename / Q2 | T13 `account::tests::cookie_account_unreachable_from_usernames` | green: `session_cookie(id)` == `<id>:-session-cookie`; `belongs_to` it; `Username::try_from("-session-cookie")` is `LeadingDash`; for usernames `session-cookie`, `x`, `-x`-refused: `AccountName::new` ≠ cookie account; password delete for any user leaves the cookie | planned |
| AC3, §13.8 | T14 `agent/tests/keychain_store.rs::cookie_set_twice_one_item_exact_attributes` (throwaway keychain) | green: one item, service bundle id, account `<id>:-session-cookie`, label `OpenConnect UI session — <id>`, data == B | planned |
| §4c OS state | T15 `keychain_store.rs::cookie_survives_a_new_store` | green: a second `KeychainStore::in_file` on the same file reads the cookie | planned |
| R12 | T16 `keychain_store.rs::stored_bad_cookie_bytes_are_invalid_cookie` | green: raw item with `a b` / invalid UTF-8 → `InvalidCookie(_)`, the error text has no value | planned |
| §13.9 | T17 `agent/tests/keychain_main_thread.rs` (cookie calls added) + `runtime::cookies::tests::keeper_writes_off_the_calling_thread` | green: in debug each cookie call on the main thread panics; the keeper's store calls run on a thread named `cookie-keeper` ≠ the sender's thread | planned |
| AC3, R11 | T18 `runtime::cookies::tests::issued_is_stored_and_replaced` | green: Issued(A), Issued(B) → fake store one item == B | planned |
| AC5, §13.5, R11 | T19 `runtime::cookies::tests::disconnect_and_rejected_delete` | green: stored + UserDisconnect → `NotFound`; stored + Rejected → `NotFound`; absent + either → no error logged | planned |
| R11 race | T20 `runtime::cookies::tests::issued_after_user_disconnect_is_dropped` | green: UserDisconnect(p), Issued(p) → none stored; UserConnect(p), Issued(p) → stored; other Profile unaffected | planned |
| §8 network error | T21 `runtime::cookies::tests::exit_without_cookie_rejected_keeps_cookie` | green: `keeper_msg` of `Exited{Exited{Code(1)}}`, `AuthFailed`, `CertMismatch`, `CertUntrusted` → `None`; the cookie stays | planned |
| G4 | T22 `runtime::cookies::tests::keeper_msg_closed_table` | green: one row per `Reply` variant (Hello, Pong, Connecting, Disconnected, Status, StateChanged×each `TunnelState`, Refused, Error, CookieIssued); only the two listed shapes map | planned |
| R4, state matrix | T23 `tunnel::tests::session_cookie_only_in_running` | green: per phase Idle, Starting, Running(no link), Running(link), Running(failure set), Stopping, Exited: only the Running rows → `[IssueCookie{id, c}]`, no Publish, state unchanged; others → `[]`, `ignored_signals + 1` | planned |
| R5, AC7 | T24 `helper tunnel/tests.rs::cookie_fans_out_then_helper_holds_none` | green: 2 subscribers each get `CookieIssued` with the value; after both drop it, the live-cookie counter == 0 (nextest: one process per test) | planned |
| §8 no subscriber | T25 `tunnel/tests.rs::cookie_without_subscriber_is_counted_not_logged` | green: no subscriber → `cookies_undelivered == 1` (test probe), live counter 0, `capture_logs` (trace) has no `cookie` event line and no value | planned |
| R5 full queue | T26 `tunnel/tests.rs::full_cookie_queue_drops_and_counts` | green: a subscriber that doesn't read, 5 cookies (5 password runs) → 4 queued, `cookies_undelivered == 1` | planned |
| AC6, §13.6, G2 | T27 `tunnel/tests.rs::planted_cookie_absent_from_argv_env_logs` | green: password run printing the planted cookie, then a cookie `Connect` with it: fake argv/env records lack it; env == exactly `PATH=…`,`STDBUF1=L`; `capture_logs` at TRACE lacks it; every `Reply` the actor produced except `CookieIssued` lacks it (`serde_json` + `{:?}`) | planned |
| AC6, §13.6, G2 | T28 `helper/tests/subscribe_e2e.rs::cookie_frame_dump` (real Helper binary, fake) | green: a byte dump of all frames on the subscribed socket and the command socket. The planted value is in exactly one frame, of type `CookieIssued` with the right `profile_id`. The Helper's stderr/log file lacks it | planned |
| AC6 errors | T29 `cookie::tests::errors_hold_no_value` + `start` error paths | green: `CookieRule`/`CredentialError::InvalidCookie` Display and Debug lack the value; `SpawnFailed`/`StdinFailed` replies lack it | planned |
| §13.7, G3 | T30 `ipc::message::tests::connect_secret_shapes` (core) | green: `{"Cookie":"v"}` decodes; `""`, 4097 bytes, `"a b"`, `"a'b"`, `"é"`, `1`, `null`, `{"Password":"x","Cookie":"y"}`, `{"Totp":"x"}`, `{"TestOnlyKind":"x"}` → `Malformed` | planned |
| §13.7, G3 | T31 `helper/tests/hostile.rs::cookie_connect_hostile_shapes` | green: each T30 bad shape over the socket → `Error{Malformed}`, `fake.spawned()` empty, the Helper still serves `Ping` | planned |
| G3 peer | T32 `hostile.rs::other_uid_cookie_connect_is_peer_rejected` | green: a cookie `Connect` from another UID → `PeerRejected`, nothing spawned | planned |
| R7 | T33 `ipc::frame::tests::encode_zeroizing_matches_encode_and_never_grows` | green: same bytes as `encode` for every `Reply` variant; capacity unchanged after encode; `> MAX_FRAME_LEN` → `FrameTooLarge` | planned |
| Reply decode | T34 `message::tests::cookie_issued_reply_shapes` | green: round trip; an extra field, a bad cookie, a missing `profile_id` → `Malformed` | planned |
| R9 | T35 `process::tests::write_secret_cookie_arm` | green: the fake's stdin record == `v\n` | planned |
| §8 two runs / Q4 | T36 `tunnel/tests.rs::two_password_runs_two_events` + T18 | green: two runs → two `CookieIssued` (A then B); keeper → one item == B | planned |
| §8 Agent not running | T37 = T25 (Helper side); Agent restart = T15 | as T25 / T15 | planned |
| F3/F4 | T38 `tunnel/tests.rs::cookie_arrives_before_exit` (fake `output-gate` keeps the child running) | green: `CookieIssued` received while the child is still alive (pid alive, not reaped) | planned |
| Claims | T39 claims list (`node scripts/claims-scan.mjs`), each line cleared in the impl log | — | planned |
| Invariant: Helper command set | T40 = T31 + T32 + 006's oversize/unknown-version tests rerun with a cookie `Connect` body | green: oversize cookie frame → `FrameTooLarge`; `Hello{1}` → `UnsupportedVersion`; nothing spawned | planned |
| §11 QA (human) | N/A — ocserv / manual. Human-run per §11 on macOS ≥ 13 (also checks F4 on the lowest supported version) | — | N/A — needs a real gateway |
| general: concurrency | T24 (two subscribers overlap on real sockets in T28's variant), T20 (ordering race made deterministic by message order) | as listed | planned |

## Threat & Probe Matrix

| Probe | Expected | Test |
| --- | --- | --- |
| Cookie line arrives while `Stopping` (user Disconnect in flight) | dropped, counted, no frame | T23 |
| `CookieIssued` frame reaches the Agent after its Disconnect | keeper drops it | T20 |
| Script output first on stdout (F4 not honoured) | not a cookie (space) or not line 1 → none | T03, T05 |
| 4097-byte cookie truncated to 4096 | none | T04 |
| Partial cookie at EOF (process killed mid-write) | none | T04 |
| Cookie on stderr, or in a cookie-auth run | none | T05 |
| `{"Password":…,"Cookie":…}`, unknown kind | `Malformed`, nothing spawned | T30, T31 |
| Planted cookie in argv/env/logs/Debug/other frames | absent | T27, T28, T08, T29 |
| No subscriber / full queue | counted, nothing logged, no copy kept | T25, T26, T24 |
| Username `session-cookie` reads/deletes the cookie item | impossible (distinct account) | T13 |
| Keychain write on the main thread | debug panic; keeper uses its own thread | T17 |

State matrix (security_sensitive): `Connect{Password|Cookie}` × Tunnel phase {Idle, Starting,
Running, Stopping, Exited} × peer {allowed UID, other UID}. The Connect rows reuse 006's
phase tests with a `Cookie` body added to the parametrized table: T02, T31, T32, and
`connect_while_running_is_already_connected` gets a cookie row. `SessionCookie` × phase is T23.
Keeper messages × {marked, unmarked} is T18–T20.

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| 004 `delete_all_for_profile` (Profile delete, 011) | removes the cookie item | yes, by prefix | T12 |
| 004 `delete(id, username)` (Forget password, username change in 011) | must not touch the cookie (011 deletes it with `delete_cookie` itself) | yes | T13 |
| 007 `Exited{CookieRejected}` publish | triggers the deletion | yes | T19, T22 |
| 009 Disconnect menu action | must send `KeeperMsg::UserDisconnect` | wiring in 009 | Known limit 8 |
| 010 Reconnect policy | uses `next_auth`, sends `UserConnect` before each Connect | wiring in 010 | Known limit 8 |
| 011 Forget password / username change | calls `delete_cookie` | wiring in 011 (its §13 names it) | Known limit 8 |
| 006 `Status` read-once `Exited` | a `Status` reply with `CookieRejected` also maps to `Rejected` | yes | T22 |

Search run: `grep -rn "delete_all_for_profile\|fn delete\b\|CookieRejected\|Secret::" crates docs/03-backlog/tasks/p01-mvp`.

## Outbound order

N/A for network calls: none are added. The only external write is the Keychain `set_cookie`, and
it gets a value already parsed by R1 (`SessionCookie` can't be built otherwise). Each store error
has an outcome (R11: logged by variant, nothing retried; 010 owns retries).

## Known limits

1. No expiry signal before use: a stale cookie costs one `CookieRejected` attempt (task doc 1).
2. Any same-UID process can subscribe and get `CookieIssued` (task doc 2).
3. A cookie issued while no Agent subscribes is lost (task doc 3).
4. Cookies with a space, a quote or a non-ASCII byte are refused (R1), so that gateway always
   uses full auth.
5. (P) The earliest macOS that honours `STDBUF1=L` is **unverified** (tested on 26.5). Where it is
   ignored, the cookie arrives only at a normal exit, after any vpnc-script stdout output, so line 1
   is not the cookie and no cookie is captured. A SIGKILL/crash loses it either way. §11 QA checks
   it on the lowest supported macOS.
6. The cookie is reused against the Profile's server URL. Where the gateway's connect URL differs
   (GP portal → gateway, load-balanced AnyConnect), reuse fails and costs one attempt before
   full auth. openconnect's `CONNECT_URL` isn't captured.
7. Copies outside our buffers aren't zeroized: kernel pipe and socket buffers, openconnect's own
   memory, and serde_json's internal scratch while (de)serializing.
8. 009, 010 and 011 do the wiring: the Disconnect menu sends `UserDisconnect`, a Connect sends
   `UserConnect`, Forget password calls `delete_cookie`. This task provides the keeper, the mapping
   and the store calls, all tested here.
9. A `CookieIssued` from an earlier run that arrives after a new `UserConnect` can be stored. That
   stale cookie costs one attempt (limit 1).

## Doc fixes

Applied by the orchestrator (task doc) or in the build commit (code docs, app.md). Rows assume Q1 = P and Q2 as proposed.

| file:line | old | new |
| --- | --- | --- |
| `docs/03-backlog/tasks/p01-mvp/008-…md` §2 bullet 2 | `007's parser table gains one shape: COOKIE='<value>' → SessionCookie { value }, … printable ASCII, no quote, CR, LF or NUL` | `007's parser gains a mode: for a password run (--printcookie) the first stdout line, ending in \n and not cut, → SessionCookie (openconnect 9.21 prints the bare cookie), and Configured as / Connected as is matched on stderr (where --printcookie sends progress). Value rule: 1–4096 bytes, each 0x21–0x7E except ' and "; otherwise dropped (counted).` |
| same §2 bullet 1 | `005's argv list gains one flag: --printcookie, added only for AuthInput::Password.` | `… only for AuthInput::Password; openconnect's environment gains STDBUF1=L (line-buffered stdout) so the cookie line arrives at once.` |
| same §2 bullet 5, §4c Stored data, AC3, §11 | `<profile-id>:session-cookie` | `<profile-id>:-session-cookie` (a leading - no Username can have) |
| same §2 last bullet | `next_auth(profile_id, store) -> AuthInput` | `next_auth(profile_id, store) -> NextAuth (Cookie(SessionCookie) or Password; .input() → AuthInput)` |
| same AC2 | `A COOKIE='<v>' line produces exactly one CookieIssued …; a line with a value breaking the rule (empty, 4097 bytes, a quote, CR, LF, NUL, non-ASCII) produces none` | `A password run's first stdout line <v> produces exactly one CookieIssued …; a value breaking the rule (empty, 4097 bytes, a quote, a space, CR, NUL, DEL, non-ASCII), a later stdout line, a stderr line or a cookie run's line produces none` |
| same §8 bullet 1 | `Two COOKIE= lines in one session → the second replaces the first (two events, one item).` | `Two password runs → two CookieIssued; the second replaces the first (one item). A second stdout line in one run is not a cookie.` |
| same §8 Known limits | (3 items) | add items 4–9 of this plan's _Known limits_ |
| same §8b Guard 1 allow-list and refused list | `exactly COOKIE='<v>' … COOKIE='' … ANSI escape` | `exactly stdout line 1 of a password run, \n-terminated, uncut, value rule. Refused: empty, a'b, "v", COOKIE='v', v trailing, 4097 bytes, v\r, v\0, vé, an ANSI escape, v\x7f, a valid value on line 2, on stderr, in a cookie run, without \n at EOF` |
| same §9b 007 bullet | `the cookie line is matched, the value cut into a SecretString, and the rest of the line discarded` | `in password runs the first stdout line is the cookie candidate and Configured as is also matched on stderr; cookie runs keep 007's table; 007's privacy tests still pass` |
| same §10 | `Cut the value with a fixed prefix/suffix check (COOKIE=' … ')` | `Check the bare line with the byte rule; no regex` |
| same §13 line 2 | `Given each Guard 1 line` | unchanged text; the Guard 1 list above is the new one |
| `docs/01-technical-specs/07-coding-standards/app.md` _Privileged helper and IPC_ | `openconnect runs with an empty environment plus PATH=/usr/bin:/bin:/usr/sbin:/sbin` | `… an empty environment plus PATH=/usr/bin:/bin:/usr/sbin:/sbin and STDBUF1=L` |
| app.md same section | `Subscribe turns the connection into a one-way stream of StateChanged events (the current state first)` | `… of StateChanged events (the current state first) and CookieIssued events (task 008)` |
| `crates/core/src/ipc/mod.rs` module docs | `a one-way stream of [Reply::StateChanged] events` | `… of [Reply::StateChanged] and [Reply::CookieIssued] events` |
| `crates/core/src/ipc/secret.rs` module docs | `task 008 adds the Session cookie` | `Cookie([SessionCookie]) (task 008)` |
| `crates/core/src/openconnect/args.rs` module docs | token list line 1 `--passwd-on-stdin \| --cookie-on-stdin` | `--passwd-on-stdin --printcookie \| --cookie-on-stdin` |
| `crates/core/src/openconnect/parser.rs` module docs | `stdout: Configured as … → Signal::Connected` (stream-only tables) | mode table: Plain = 007; PrintCookie = stdout line 1 → `SessionCookie`, `Connected` on stderr |
| `crates/helper/src/platform/process.rs` module docs | `an empty environment plus PATH=TUNNEL_PATH` | `… plus PATH=TUNNEL_PATH and STDBUF1=L` |
| `crates/core/src/credentials/mod.rs` module docs | `where a Profile's VPN password is stored … One item per Profile and username` | adds the cookie item (account, label) |
| `crates/core/src/tunnel.rs` module docs | `Only Running takes them: Connected … failure signal …` | adds `SessionCookie` → `IssueCookie` in Running, ignored elsewhere |

Searches: `grep -rn "COOKIE='\|session-cookie\|printcookie\|empty environment\|stream of .StateChanged\|task 008 adds" docs crates`.
Spec §Vocabulary ("token from `openconnect --authenticate`") is in the locked interface spec and
isn't edited. Under P it is imprecise (the token comes from `--printcookie`), so I flag it for the
orchestrator.

## Step-by-Step Instructions

1. `crates/core/src/credentials/cookie.rs`: `SessionCookie`, `CookieRule`, `MAX_COOKIE_BYTES`,
   serde, test counter. Write T09 first. Export from `credentials/mod.rs`.
2. `credentials/account.rs`: `AccountName::session_cookie`. In `mod.rs`: `cookie_label`, trait
   methods, `CredentialError::InvalidCookie`, `next_auth`/`NextAuth`. In `memory.rs`: the impl.
   T10–T13.
3. `openconnect/args.rs`: `Flag::PrintCookie`. T01.
4. `openconnect/parser.rs`: `LineEnd`, zeroizing buffer, `OutputMode`, `Signal::SessionCookie`,
   mode tables. T03–T08. Rerun 007's parser tests and `crates/core/tests/openconnect_output.rs`.
5. `tunnel.rs`: `Effect::IssueCookie`, the `SessionCookie` arm, `reason_of` arm (`None`). T23.
6. `ipc/secret.rs` `Secret::Cookie`; `ipc/message.rs` `Reply::CookieIssued`; `ipc/frame.rs`
   `encode_zeroizing`. T30, T33, T34.
7. Helper `platform/process.rs` (`spawn(…, mode)`, env, zeroize, `write_secret`). `tunnel/start.rs`
   (R9). `tunnel/mod.rs` (senders, fan-out, counter, `Subscription.cookies`, test probe).
   `server/connection.rs` (cookie arm, `log_reply`, zeroizing `send`). T02, T24–T27, T35, T36, T38.
8. Helper integration: `tests/subscribe_e2e.rs` T28; `tests/hostile.rs` T31, T32, T40.
9. Agent `platform/keychain.rs` cookie methods. `tests/keychain_store.rs` T12, T14–T16;
   `tests/keychain_main_thread.rs` T17.
10. Agent `runtime/cookies.rs` (keeper, `KeeperMsg`, `keeper_msg`); `runtime/mod.rs` export;
    `helper_client.rs` zeroizing body. T17–T22.
11. Docs of _Doc fixes_ (code docs, app.md). Claims list.
12. Quick-run: lint + format + clippy + nextest filtered to the changed files' tests via
    `make x CMD="…"`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G4 each have a threat line, an allow-list and a default branch (`None`/`Malformed`) with a test-defined construct (T03 `TestOnly-\x7f`, T30 `TestOnlyKind`, T22 every other variant) |
| 2 Kinds | pass | Closed lists: `CookieRule` (3), `OutputMode` (2), `LineEnd` (3), `KeeperMsg` (4), `NextAuth` (2), `Secret` (2), R13 error table (5 variants → Password), R14 env (2). An unlisted kind gets the default branch. `grep -n "enum " crates/core/src/ipc/secret.rs crates/core/src/openconnect/parser.rs` checked the existing enums |
| 3 Locks | N/A — no new lock. The Keychain's process-wide lock (004) is unchanged. The keeper serializes its own writes on one thread | — |
| 4 Tests | pass | Every AC (7), §8 bullet (4 + limits), §8b guard (3), §9b bullet (4) and §13 line (9) has a row: AC1 T01/T02, AC2 T03–T05, AC3 T11/T14/T18, AC4 T10, AC5 T12/T19, AC6 T27–T29, AC7 T24 |
| 5 Known limits | pass | 9 items. Items 4–9 are new and have a _Doc fixes_ row for task doc §8. The unverified constant (F4) is limit 5 |
| 6 Siblings | pass | `grep -rn "delete_all_for_profile\|CookieRejected\|Secret::\|fn delete" crates docs/03-backlog/tasks/p01-mvp` found 004 store calls, 007 machine, 006 start/write_secret, 009/010/011 docs. All are in _Siblings_ |
| 7 Doc fixes | pass | `grep -rn "COOKIE='\|session-cookie\|printcookie\|empty environment\|StateChanged. events\|task 008 adds" docs crates` hits are rows above. The spec vocabulary is flagged, not edited (locked) |
| 8 Outbound order | N/A — no network call. The Keychain write takes a pre-parsed value (see _Outbound order_) | — |
| 9 Stale text | pass | No old round numbers. The open decisions are labelled Q1–Q5 and block the build until ruled |
