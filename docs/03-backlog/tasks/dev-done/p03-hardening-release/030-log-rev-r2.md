verdict: FAIL
mode: normal
pass_sha: 54dafd6ac572629cb115b3c15edf878ac8fdc5b9

# 030 — review, round 2 (normal, run: quick)

Full gate not run, by policy; scoped to the diff via test-related. Run level quick: no
test-related, no preflight, no baseline (spawn prompt). Read: task doc, plan (incl. `## Fix Round
2`), impl r2 log, both r1 review logs, orch log, `git diff origin/dev...HEAD` (round-2 code:
603a410).

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests (4.1) and 4.2

| run                                                                                             | result                   |
| ----------------------------------------------------------------------------------------------- | ------------------------ |
| `ocui-core` `ipc::peer` + `helper` `signature_tests` (incl. `binding::` T41–T47)                | 32/32 pass               |
| `helper --test signature --test manifest`; helper lib codesign/cli/listener/start/given/resolve | 6/6, 19/19 pass          |
| `agent --test release_check`                                                                    | 28/28 pass               |
| `cargo fmt --check`; `cargo clippy -p ocui-core -p helper --all-targets -D warnings`            | 0                        |
| `make security`                                                                                 | 0                        |
| 4.2 test-related                                                                                | not run: run level quick |

## Round-1 findings by id

| id                         | result                                                                                                                                                                                                                                                                                                 |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| rev-r1 F1 (order untested) | fixed: T41 pins token-before-permit (reads == 1, verifier 0); T44 real exec after the read → `NoGuest`; remaining window is Known limit 10 (a) in task §8, README, app.md, G1 threat line                                                                                                              |
| rev-r1-sec F1 (exec/fork)  | fixed per the human's pick (closed list + stated limits): `PeerBinding::recheck` before each frame and subscriber write; T45 (exec after a passed check), T46 (4 `KShape` rows), T47 (blocked reader) pass; the stated limits are not all true as written (F1 below); 3 of 4 write kinds untested (F2) |

## Findings

### F1 — Known limit 10 (c) and the README understate what a read-only holder gets, and README says 030.01 closes all of it

- Where: task doc `030-code-signature-…md:134-140` (§8 Known limit 10 (c) and its last sentence),
  plan `030-log-plan.md:221-226` (same text), `README.md:152-154`.
- What: (c) says a read-only holder reads "a reply to the checked process's frame, or the one event
  that read let through", and "(b) and (c) need the checked process … to use the socket in step
  with the holder". `select`/`poll`/`FIONREAD` on the socket do not make the caller the socket's
  last user, so a holder that waits with them is invisible to every re-read: each write's recheck
  passes and the holder then reads **every** buffered event in one read, Session cookies included
  (`issue_cookie` clones each cookie into every subscriber queue). P only has to send `Subscribe`
  once; nothing "in step". With (a) open, the exec'd image does not even do that (A's queued
  `Subscribe` is served). README:152-154 lists (a), (b), (c) and then "Follow-up task 030.01 …
  closes this", while the task doc says 030.01 closes (a) only. The orchestrator's 16:45 decision
  cites "(c) a read-only holder reading one reply/event".
- Reproduced: perl probe (P connects, forks K; server writes twice, reading `LOCAL_PEERTOKEN`
  before each): select / poll / FIONREAD → every token names P, K reads `AAAABBBB`; MSG_PEEK → K is
  last user. End to end (real `connection::handle`, `TunnelConfig::production()`, always-Ok
  verifier, P = Hello+Subscribe, K = `select` then read; 3 `Connect`s from other peers): K read
  **6 `StateChanged` frames** in one read, no `PeerRejected`.
- Fixed looks like (code unchanged; the stated limit made true; the human/orchestrator re-confirm
  the pick with it):
  - task §8 KL10 + plan KL10, old "(c) a holder that only reads can read what the Helper writes
    after its last token read (a reply to the checked process's frame, or the one event that read
    let through);" → new "(c) a holder that only reads, waiting with `select`/`poll` (which do not
    make it the socket's last user), reads everything the Helper wrote since its last use of the
    socket in one read, every reply and event (Session cookies included) up to the first token read
    after that read;"; old "(b) and (c) need the checked process (by then the allowed binary) to use
    the socket in step with the holder, and 030.01 does not change them." → new "(b) needs the
    checked process to use the socket between the holder's frame and the Helper's token read; (c)
    needs the checked process to have subscribed (today a queued `Subscribe` under (a) is enough);
    030.01 does not change (b) or (c)."; and in (a) add after "are served": "(a queued `Subscribe`
    then streams every event, Session cookies included, to any holder of the socket)".
  - `README.md:152-154` old "a holder that only reads can read what the Helper writes before that
    next token read. Follow-up task 030.01 (the Helper speaks first, with a nonce) closes this" →
    new "a holder that only reads (waiting with `select` or `poll`) reads everything written since
    its last use of the socket, Session cookies included. Follow-up task 030.01 (the Helper speaks
    first, with a nonce) closes the first case only".
- Class: a stated limit narrower than what the probe shows (`general.md` → _Claims and guards_),
  on a security guard; not tagged `[wording]` (a security claim the human's decision rests on).
- needs permanent test: no (doc fix; the behaviour is the accepted limit). Probe, condensed:
  P `connect; write Hello+Subscribe; read 2; fork K`; K `IO::Select->can_read(); sleep 3; read all`;
  test publishes 3 `Connect`s from other peers → K prints 6 frames.

| shape                                                      | result                                      |
| ---------------------------------------------------------- | ------------------------------------------- |
| K waits with `select`, then reads (socket level, 2 writes) | tokens all P; K reads both writes           |
| K waits with `poll`                                        | same                                        |
| K polls `FIONREAD`                                         | same                                        |
| K `recv(MSG_PEEK)` blocking                                | K is last user (caught)                     |
| e2e Helper, subscriber, K `select` then read, 3 Connects   | K reads 6 `StateChanged`, no `PeerRejected` |
| T47 shape (K blocked in `recv`)                            | `PeerRejected` (as tested)                  |

### F2 — The recheck before `CookieIssued`, `OtpRequested`, `Lagged` and the first event has no test; the plan calls it "by construction" from a `git grep`

- Where: `crates/helper/src/server/connection.rs:200,217,231,246` (call sites); plan G1 mechanism
  (`030-log-plan.md:87`, "by construction … `PeerBinding::recheck` runs before … each subscriber
  write") and Fix Round 2 sibling row 8 ("by construction (one helper before each write, `git grep
…`)").
- What: each write kind calls `subscriber_still_bound` by hand before its own `send*` function;
  `send` stays directly callable. Only the `StateChanged` loop branch (T47) and the subscriber frame
  path (T46 `SubscribedFrame`) are driven. Deleting the call before `send_cookie` (the Session
  cookie, a VPN credential), before `OtpRequested`, before `Lagged`, or before the first
  `StateChanged` leaves every test green (read: no test subscribes a holder-shared socket and
  issues a cookie, an OTP request, a lag, or checks the first write). The evidence offered is a
  regex over source, which step 3 rules out for a guard; README / app.md / task §1 claim "each
  event written".
- Fixed looks like: either (1) one subscriber write function that rechecks then writes, used by
  every subscriber write (first event, State, Otp, Lagged, Cookie), so T47 covers the single path
  by construction, plus a row asserting `send` is not called elsewhere in `serve_subscriber`
  through a parsed check, not a grep; or (2) T47 rows per write kind (`CookieIssued` via an
  in-crate `TunnelConfig::new` whose verify/fixture issues a cookie, `OtpRequested`, the first
  `StateChanged`; `Lagged` with a full queue), each: K blocked reading → K reads `PeerRejected`,
  never the cookie/OTP/state frame.
- Class: guard applied per call site and claimed "by construction" without a construction.
- needs permanent test (the rows in (2), or the single-path construction in (1) with T47).

| shape (subscriber write)            | test driving the recheck |
| ----------------------------------- | ------------------------ |
| `StateChanged` in the loop          | T47                      |
| frame sent on the subscribed socket | T46 `SubscribedFrame`    |
| first `StateChanged`                | none                     |
| `OtpRequested`                      | none                     |
| `CookieIssued` (Session cookie)     | none                     |
| `Lagged`                            | none                     |

## Probes (new or differing from the impl log)

| probe                                                                                               | result                                                                          |
| --------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| read-only holder via `select`/`poll`/`FIONREAD`/`MSG_PEEK` (socket level)                           | F1 (only `MSG_PEEK` makes K the last user)                                      |
| e2e read-only holder through `connection::handle`                                                   | F1 (6 events read)                                                              |
| `SO_DELEGATED` (0x1107) on the peer socket to another pid, unprivileged                             | `EACCES` (no way to pin `LOCAL_PEERTOKEN` to another pid); to self: OK (clears) |
| K writes, then SIGSTOP/SIGCONT the checked P blocked in `read` (can K force P's socket use for (b)) | token stays K's: a signal does not make P the last user                         |
| T41–T47, T42 table (8 words × 3 values, 5 error kinds)                                              | pass                                                                            |

## Non-blocking notes

- accept: `app.md:105` names only (a) and says "closed by follow-up task 030.01"; it reads as about
  (a) only, true as written once F1's README fix lands.
- accept: main-loop replies after a long `tunnel.call` (e.g. `Connect`) are written without a
  second re-read; that is Known limit 10 (c) ("a reply").
- accept: Test table names T2, T23–T25, T40 now match the code (r1 process note closed).
- note: `crates/helper/tests/zz_rev2s_030.rs` is the parallel security reviewer's untracked probe;
  left untouched.

## Commands run

| command                                                                                                                                                                    | exit          |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`; `git diff origin/dev...HEAD`; `git show 603a410`                                                                                                       | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc <030>`                                                                                                          | 1 (reuse: no) |
| `make x CMD="cargo nextest run --no-fail-fast -p ocui-core -p helper -E 'test(/ipc::peer/) \| test(/signature_tests/)'"`                                                   | 0 (32/32)     |
| `make x CMD="cargo fmt --all -- --check && cargo clippy -p ocui-core -p helper --all-targets --locked -- -D warnings"`                                                     | 0             |
| `/usr/bin/perl /tmp/rev2n/rev2n_probe.pl {select,poll,fionread,peek,stopcont,delegate}` (temp, deleted)                                                                    | 0             |
| `make x CMD="cargo test -p helper --test zz_rev2n_holder -- --nocapture"` (temp probe, deleted)                                                                            | 0             |
| `make x CMD="cargo nextest run -p helper --test signature --test manifest && cargo nextest run -p helper --lib -E '…' && cargo nextest run -p agent --test release_check"` | 0 (6, 19, 28) |
| `make security`                                                                                                                                                            | 0             |
| `node scripts/claims-scan.mjs`                                                                                                                                             | 0 (144 lines) |
