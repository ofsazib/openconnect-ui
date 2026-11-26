---
task: 008
title: [Desktop] Capture, store and reuse the Session cookie
type: Story
priority: P1
status: Changes Requested
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [004, 007]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Vocabulary (Session cookie), §F5, §Architecture (secrets path); tech §6; architecture.md _Data_; AGENTS.md _VPN credentials only in the Keychain_
adr_refs: [0001]
fr_refs: [FR-RECON-002, NFR-SEC-001]
security_sensitive: true # credentials: a reusable session secret crosses the Helper → Agent socket and is stored in the Keychain
data_loss: false
estimate: 5
created: 2026-11-25
---

# 008 — [Desktop] Capture, store and reuse the Session cookie

## 1. Objective

Keep the Session cookie from a password login so a reconnect after an unexpected exit can skip
full authentication (and MFA): the Helper captures it, the Agent stores it only in the Keychain,
and a `Connect` can present it on openconnect's stdin. This settles spec gap 4.

## 2. Scope

- 005's argv list gains one flag: `--printcookie`, added only for `AuthInput::Password`;
  openconnect's environment gains `STDBUF1=L` (line-buffered stdout) so the cookie line arrives at once.
  `AuthInput::Cookie` uses `--cookie-on-stdin` (already in the list).
- 007's parser gains a mode: for a password run (`--printcookie`) the first stdout line, ending in
  `\n` and not cut, → `SessionCookie` (openconnect 9.21 prints the bare cookie), and `Configured as`
  / `Connected as` is matched on stderr (where `--printcookie` sends progress). The value is held as
  `SecretString` from the moment it is read. Value rule: 1–4096 bytes, each 0x20–0x7E except `'`
  and `"`, not starting or ending with a space; otherwise dropped (counted).
- Helper: on `SessionCookie`, send `CookieIssued { profile_id, cookie }` on the `Subscribe`
  stream (subscribers are the allowed UID only), then drop it. The Helper never stores it.
- IPC v2: `Secret::Cookie(SecretString)` accepted in `Connect`; the Helper writes it plus `\n` to
  stdin and uses `--cookie-on-stdin`. `Exited { reason: CookieRejected }` (007) is the failure
  signal.
- `ocui-core::credentials` (004) gains `get_cookie / set_cookie / delete_cookie(profile_id)`;
  account `<profile-id>:-session-cookie` (a leading `-` no Username can have), service = bundle id; `delete_all_for_profile` already
  removes it (account prefix).
- Agent: on `CookieIssued`, store it (replacing any old one). Delete it on: the user's
  `Disconnect`, `Exited { CookieRejected }`, Forget password and Profile delete (via 004's calls,
  wired in 011), and when a new cookie replaces it.
- `ocui-core` helper `next_auth(profile_id, store) -> NextAuth` (`Cookie(SessionCookie)` or `Password`; `.input()` → `AuthInput`): cookie if one is stored, else
  password — the rule 010's Reconnect policy uses.

## 3. Out of Scope

- When to reconnect, backoff, give-up (010). Prompting for a password (012).
- Cookie expiry prediction: the gateway decides; rejection is the only signal (Known limit 1).
- TOTP / MFA secrets (P2).

## 4c. Technical Requirements — Desktop

- Design reference: none; no window or menu.
- Menus / windows: [N/A]
- Platform code: Keychain adapter (004) gains the cookie account; nothing else platform-specific.
- Threads: Keychain writes on an Agent worker thread; the event reader task hands the cookie to it
  through a channel, never through the UI thread.
- Stored data: Keychain generic-password item, service `dev.ofsazib.openconnect-ui`, account
  `<profile-id>:-session-cookie` (a leading `-` no Username can have), label `OpenConnect UI session — <profile id>`. Never in files,
  argv, env, logs, replies other than `CookieIssued`, or errors.
- Processes and IPC: `CookieIssued { profile_id, cookie }` event; `Secret::Cookie` in `Connect`;
  `--printcookie` / `--cookie-on-stdin` in argv (flags only, the value is never an argument).
  Peer UID check unchanged.
- OS states: Agent not running when the cookie is issued → it's lost (the Agent resubscribes and
  the next full login issues a new one); Agent restarts → the stored cookie is still there.
- Accessibility: [N/A]

## 5. Functional Requirements

- FR-RECON-002 — cookie part: reuse the Session cookie first, then fall back to full
  authentication. (The retry loop, backoff and jitter are 010.)
- NFR-SEC-001 — cookie part: the Session cookie flows openconnect → Helper → socket → Agent →
  Keychain and back via stdin only; never argv, env, logs or files.

## 6. Acceptance Criteria

- A password `Connect` runs openconnect with `--printcookie` and `--passwd-on-stdin`; a cookie
  `Connect` runs it with `--cookie-on-stdin` and without `--printcookie` or `--passwd-on-stdin`
  (FR-RECON-002).
- A password run's first stdout line `<v>` produces exactly one `CookieIssued { profile_id, cookie }`
  event; a value breaking the rule (empty, 4097 bytes, a quote, a leading or trailing space, CR,
  NUL, DEL, non-ASCII), a later stdout line, a stderr line or a cookie run's line produces none
  (FR-RECON-002).
- On `CookieIssued` the Agent stores it under account `<profile-id>:-session-cookie` (a leading `-` no Username can have), replacing the
  previous one (one item) (NFR-SEC-001).
- `next_auth` returns `Cookie` when one is stored and `Password` otherwise (FR-RECON-002).
- The stored cookie is deleted on the user's Disconnect, on `Exited { CookieRejected }`, and on
  `delete_all_for_profile` (FR-RECON-002).
- The cookie value never appears in argv, the child's env, any log line at any level, any error,
  `Debug` output or reply other than `CookieIssued` (checked with `capture_logs()`, the fake
  openconnect's recorded argv/env, and a frame dump of every non-`CookieIssued` message)
  (NFR-SEC-001).
- The Helper holds no copy after sending: the `SecretString` is dropped (zeroized) after the
  event is broadcast (NFR-SEC-001).

## 8. Edge Cases

- Two password runs → two `CookieIssued`; the second replaces the first (one item). A second
  stdout line in one run is not a cookie.
- `CookieIssued` with no subscriber connected → dropped; counted, not logged.
- A cookie `Connect` whose child exits without `CookieRejected` (network error) → cookie kept;
  010 decides what next.
- Profile renamed or username changed → the cookie account uses the id, so the item is neither moved nor orphaned; 011 deletes it on a username change.
- Known limits:
  1. There is no expiry signal before use: a stale cookie costs one failed attempt
     (`CookieRejected`), then full auth.
  2. Any process running as the allowed user can subscribe and receive `CookieIssued` with no
     macOS prompt — weaker than reading the Keychain item, which prompts; the code-signature peer
     check (P3) narrows it.
  3. A cookie issued while no Agent is subscribed is lost.
  4. Cookies with a quote, a control byte, a non-ASCII byte or a leading/trailing space are
     refused (value rule), so that gateway always uses full auth.
  5. `STDBUF1=L` is honoured by Apple Libc from macOS 12 (Libc-1439) on, so on the supported range
     (macOS 13+) the cookie arrives as stdout line 1 at once. A pinned openconnect not linked
     against libSystem stdio would ignore it; then stdout line 1 may be other output (the vpnc-script's), which can pass the value rule and be stored; the gateway rejects it (one failed attempt, then full auth).
  6. The cookie is reused against the Profile's server URL. Where the gateway's connect URL
     differs (GP portal → gateway, load-balanced AnyConnect), reuse fails and costs one attempt
     before full auth. openconnect's `CONNECT_URL` isn't captured.
  7. Copies outside our buffers aren't zeroized: kernel pipe and socket buffers, openconnect's own
     memory, and serde_json's internal scratch while (de)serializing.
  8. 009 does the wiring: every user Connect sends `UserConnect` first, the Disconnect menu item
     and Disconnect and Quit send `UserDisconnect` (not `delete_cookie`), and the subscription
     reader forwards `keeper_msg(&reply)`; 011 calls `delete_cookie` for Forget password and a
     username change. This task provides the keeper, the mapping and the store calls, all tested
     here.
  9. A `CookieIssued` from an earlier run that arrives after a new `UserConnect` can be stored.
     That stale cookie costs one attempt (limit 1).
  10. 011's Forget password or username change while a password connect is in flight: a
      `CookieIssued` arriving after the delete is stored; it is deleted on the next Disconnect or
      `CookieRejected`.
  11. Not verified: openconnect may read at most 1024 bytes on `--cookie-on-stdin` (as for the
      password); a cookie of 1025–4096 bytes would then be cut and cost one rejected attempt
      before full auth.
  12. A Profile edit that changes the server URL, protocol or authgroup doesn't delete the stored
      cookie (only a username change does, 011); a reconnect could present the old gateway's
      cookie to the new server once. Needs a follow-up task.

## 8b. Hostile shapes

- Guard 1, cookie capture. Threat model: a gateway or openconnect output crafted to inject a
  fake or oversized cookie, or to make the Helper log one. Allow-list: exactly stdout line 1 of a
  password run, `\n`-terminated, uncut, value rule. Refused, each a §13 test: empty, a leading
  space (` v`), a trailing space (`v `), `a'b`, `"v"`, `COOKIE='v'`, 4097 bytes, `v\r`, `v\0`,
  `vé`, an ANSI escape, `v\x7f`, a valid value on line 2, on stderr, in a cookie run, without `\n`
  at EOF.
- Guard 2, cookie on the wire. Threat model: the secret leaking through argv, env, logs, errors,
  `Debug`, or a non-`CookieIssued` frame. Tested with a planted cookie on every path.
- Guard 3, `Connect` with a cookie. Refused: an empty cookie, one breaking the value rule, a
  `Secret` with both kinds, an unknown secret kind (`Totp`) → `Malformed`.

## 9. Dependencies

- 004 (Keychain store), 007 (parser table, Subscribe stream; through it 005, 006).

## 9b. Interactions with merged work

- 005's argv closed list: widened by `--printcookie` (password only); its exhaustive token test
  gains the rows; nothing else changes.
- 007's parser table and "no line text in logs" rule: in password runs the first stdout line is the
  cookie candidate and `Configured as` is also matched on stderr; cookie runs keep 007's table;
  007's privacy tests still pass.
- 004's `delete_all_for_profile` removes the cookie account by prefix; its test gains a row.
- 006's stdin write path takes `Secret::Cookie` the same way as `Password`.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- Check the bare line with the byte rule; no regex.

## 11. QA Notes

- With ocserv (or 016): connect with a password, check Keychain Access has the
  `<id>:-session-cookie` item; kill openconnect (`sudo kill -9`), reconnect via a cookie `Connect`
  → no password prompt, Connected. Disconnect from the menu (009) → the item is gone.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Given a password `Connect`, then the fake records `--printcookie --passwd-on-stdin`; given a
      cookie `Connect`, then `--cookie-on-stdin` only, and stdin holds the cookie line.
- [ ] Given each Guard 1 line, then no `CookieIssued`; given a valid line, then exactly one.
- [ ] Given `CookieIssued`, then the fake credential store holds it under the cookie account; a
      second replaces it.
- [ ] Given a stored cookie / none, then `next_auth` → `Cookie` / `Password`.
- [ ] Given the user's Disconnect / `CookieRejected` / `delete_all_for_profile`, then the cookie is
      gone.
- [ ] Given a planted cookie, then it is absent from argv, env, every log line at trace, every
      error and every frame except `CookieIssued`.
- [ ] Given each Guard 3 shape, then `Malformed` and nothing spawned.
- [ ] Core logic (`next_auth`, value rule, parser row) tested in `ocui-core`; Keychain adapter
      row tested against a throwaway keychain (as 004).
- [ ] UI thread: the Keychain write happens on a worker (debug check as in 004).

## 14. Spec Reference Summaries (Pre-fetched)

- §Vocabulary: Session cookie — token from `openconnect --authenticate`, reused to reconnect
  without re-entering MFA.
- §F5: on unexpected exit, retry with backoff + jitter, reusing the Session cookie first, then
  full authentication.
- §Architecture: secrets path Keychain → Agent → socket → Helper → openconnect stdin
  (`--cookie-on-stdin`); never argv, env, logs or files.
- AGENTS.md: the Session cookie is one of the only secrets stored reversibly, only in the
  Keychain (service = bundle id); read just in time, held as SecretString.
- Register gap 4 is settled here: the cookie is captured with `--printcookie`, kept in the
  Keychain until it's rejected or the user disconnects, and tried first on reconnect.
