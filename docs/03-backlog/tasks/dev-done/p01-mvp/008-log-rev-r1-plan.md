# 008 — plan review, round 1

verdict: FAIL
mode: plan
pass_sha: e9ed47417d905ec0863141730f8d0b25c8131d2e

Scope: task doc, `008-log-plan.md`, spec_refs rows, register gap 4, app.md _Privileged helper and IPC_,
sibling task docs 009–014 (cookie wiring), 007/004 task docs (parser table, account rule). No source
code, tests, make targets or probes (plan mode). Q1 facts were checked against upstream sources
(openconnect v9.21 `main.c`, `f5.c`, `auth-juniper.c`, `auth-globalprotect.c`, `fortinet.c`,
`array.c`, `pulse.c`, `auth.c`; Apple Libc `stdio/FreeBSD/makebuf.c` at three tags).

## Rulings on Q1–Q5

| Q   | ruling                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | human decision?                                                                                                                                                                                                                                                                                                                                              |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Q1  | **P accepted** (with findings 1, 2, 4 fixed). F1, F2, F3 confirmed in v9.21 `main.c` (2403–2433: `COOKIE='%s'` only for `cookieonly == 3`, bare `printf("%s\n", cookie)` for 2 with no `fflush(stdout)`; 2562: `if (cookieonly) outf = stderr;`). F4 is verified, not open: Apple Libc-1439.40.11 (macOS 12) and Libc-1534.40.2 (macOS 13) `makebuf.c` call `__loadevp("STDBUF1", __stdout_evp)`; Libc-1244.1.7 (10.15) doesn't. The bundle floor (macOS 13) is covered. 007's table puts only `Configured as` / `Connected as` on stdout, so T06's stderr row is the complete F2 fix. A is rejected (changes 006/007's process model, needs an ADR, grows the estimate). The pty route is not needed. | No. P keeps register gap 4's settled decision ("captured with `--printcookie`") and the spec's stdin-only rule. The locked spec §Vocabulary ("token from `openconnect --authenticate`") is imprecise under P. Flag it to the human as a note only, with no edit and no block. The app.md env line change is a standards doc row in this task's build commit. |
| Q2  | **`<profile-id>:-session-cookie` accepted.** Built by construction, no 001 change, and 004's prefix delete still covers it. The alternative (have 001 refuse `session-cookie`) changes 001's behaviour and is rejected.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | No                                                                                                                                                                                                                                                                                                                                                           |
| Q3  | **`NextAuth` accepted.** 010's doc only names `next_auth (008)`, so it needs no change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | No                                                                                                                                                                                                                                                                                                                                                           |
| Q4  | **Accepted** as the plan's _Doc fixes_ row words it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | No                                                                                                                                                                                                                                                                                                                                                           |
| Q5  | **Keep `PROTOCOL_VERSION = 2`.** This matches 007, 009, 010 and 014 ("IPC v2 unreleased, no bump").                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | No                                                                                                                                                                                                                                                                                                                                                           |

## Findings (most severe first)

### 1. R1 refuses a space, so f5 and nc Profiles never get a Session cookie (FR-RECON-002 gap)

- `008-log-plan.md` R1, Known limit 4, T03/T09/T30, Doc fixes AC2 / §8b rows. R1's "Why" says the known
  formats have no space and lists `MRHSession=`. That is false. openconnect v9.21 `f5.c:105`
  builds `"MRHSession=%s; F5_ST=%s"`, and `auth-juniper.c:154-160` builds `"DSID=%s; DSFirst=%s; DSLast=%s; DSSignInUrl=%s"`. Both have
  a space. NFR-PLAT-002 lists `f5` and `nc` as supported, so cookie reuse would silently never
  happen for them, and Known limit 4 hides the gap. Self-review item 2 marked this pass.
- Class: the value rule must accept every cookie shape openconnect emits for a supported protocol.
- Under P a space is not needed to tell the cookie from script output. Line 1 plus `STDBUF1=L`
  (verified, see Q1) already does that.
- Fixed looks like this. R1: 1–4096 bytes, each in `0x20..=0x7E` except `'` and `"`, first and last byte not
  `0x20`. `CookieRule` keeps `{Empty, TooLong, ForbiddenByte}` (add `EdgeSpace` or fold it into
  `ForbiddenByte`).
  - T03/T09 accepted rows: `MRHSession=a; F5_ST=b`, `DSID=a; DSFirst=b; DSLast=c`, and `v trailing` (move it out of the refused list).
  - Refused rows: ` v`, `v `.
  - T30 refused: `" v"` (drop `"a b"`).
  - Known limit 4 → `Cookies with a quote, a control byte, a non-ASCII byte or a leading/trailing space are refused (R1), so that gateway always uses full auth.`
  - Doc fixes AC2 `(empty, 4097 bytes, a quote, a space, CR, NUL, DEL, non-ASCII)` → `(empty, 4097 bytes, a quote, a leading or trailing space, CR, NUL, DEL, non-ASCII)`.
  - §2 rule `each 0x21–0x7E except ' and "` → `each 0x20–0x7E except ' and ", not starting or ending with a space`.
  - §8b refused list: drop `v trailing`, add ` v` and `v `.

| shape (openconnect v9.21 cookie) | under R1 as planned   |
| -------------------------------- | --------------------- |
| f5 `MRHSession=…; F5_ST=…`       | refused (space) — gap |
| nc `DSID=…; DSFirst=…; …`        | refused (space) — gap |
| anyconnect (`auth.c` cookie_buf) | accepted              |
| gp `append_opt` URL-encoded      | accepted              |
| fortinet `SVPNCOOKIE=…`          | accepted              |
| array `<opt>=<value>`            | accepted              |
| pulse raw AVP (`strndup`)        | accepted if printable |

### 2. T38 is a stand-in: it can't go red for F3/F4

- `008-log-plan.md` T38 (`cookie_arrives_before_exit`, fake `output-gate`). The fake is
  `crates/test-support/src/bin/fake-openconnect.rs`, a Rust binary. Rust std's stdout is always a
  `LineWriter`, so the line arrives at once with or without `STDBUF1=L`. The test passes on the
  current code and doesn't prove the cookie arrives while the child runs. The whole of option P
  rests on that.
- Class: a claim about libc buffering must be tested with a libc-stdio child under the production
  environment builder.
- Fixed looks like this. Add T38b `process::tests::tunnel_env_line_buffers_libc_stdout`:
  - Build the child's env with the same function `spawn` uses (one `fn` applies `env_clear` + R14; T27 asserts spawn calls it).
  - Run `/usr/bin/sed -e ''` with stdin a held-open pipe and write `c\n`.
  - Green: `c\n` is read from stdout within 2 s while sed is alive.
  - Red row: the same child without `STDBUF1` gives nothing within 2 s (fully buffered on a pipe).
  - Keep T38 for the fan-out timing only, and say so in its row.

| shape                                    | proves F4?                                 |
| ---------------------------------------- | ------------------------------------------ |
| Rust fake, env with STDBUF1              | no (LineWriter)                            |
| Rust fake, env without STDBUF1           | passes too — no red                        |
| libc-stdio child (`sed`), production env | yes                                        |
| libc-stdio child, env without STDBUF1    | red control                                |
| T27 env equality only                    | proves the variable is set, not its effect |

### 3. Siblings missing: 009's user Connect must send `UserConnect`, and 009/011/012 wiring isn't in their docs

- `008-log-plan.md` _Siblings_, Known limit 8, R11. R11 marks a Profile on `UserDisconnect` and
  drops every later `Issued` until `UserConnect`.
- The plan says 010 sends `UserConnect`. But 010 only runs after an unexpected exit, and a
  user Disconnect cancels it. The path that must clear the mark is the user's Connect: 009's menu
  Connect, and 012's prompt Connect ("sends `Connect { Secret::Password }` (009's path)"). Neither is
  listed. As written, the first user Disconnect stops cookie capture for that Profile until the Agent
  restarts.
- 009's doc (lines 46–47, 103, 160, 191) says "008's cookie deletion". A 009 that calls
  `delete_cookie` directly doesn't set the mark, so R11's race stays open. 009's `Disconnect and
Quit` is a second user-Disconnect site.
- 011's Forget password and username change call `delete_cookie` directly. A late `Issued` can
  store the cookie again (same class as R11). It isn't listed as covered or as a known limit.
- Who feeds the reader's replies into `keeper_msg` isn't in any task doc either.
- Self-review item 6 marked this pass.
- Class: every user action that ends or restarts a session must reach the keeper.
- Fixed looks like this:
  - Siblings rows:
    - `009 Connect menu action | must send KeeperMsg::UserConnect before Connect | wiring in 009 | Known limit 8`
    - `012 prompt Connect | same, via 009's path | wiring in 009/012 | Known limit 8`
    - `009 Disconnect and Quit | must send KeeperMsg::UserDisconnect | wiring in 009 | Known limit 8`
    - `009 event reader | forwards keeper_msg(&reply) to the keeper | wiring in 009 | Known limit 8`
    - `011 Forget password / username change | delete_cookie directly; a CookieIssued in flight may store it again | not covered | Known limit 10`
    - Change the 010 row to `not needed (010 runs only after an unexpected exit; the mark is cleared by the user's Connect)`.
  - Known limit 8 new text: `009 does the wiring: every user Connect sends UserConnect first, the Disconnect menu item and Disconnect and Quit send UserDisconnect (not delete_cookie), and the subscription reader forwards keeper_msg(&reply); 011 calls delete_cookie for Forget password and a username change. This task provides the keeper, the mapping and the store calls, all tested here.`
  - Add Known limit 10: `011's Forget password or username change while a password connect is in flight: a CookieIssued arriving after the delete is stored; it is deleted on the next Disconnect or CookieRejected.`
  - Doc fixes rows, 009 task doc:
    - line 46–47: `Disconnect →\n  \`Disconnect {}\` and 008's cookie deletion.`→`Disconnect →\n \`Disconnect {}\` and 008's \`KeeperMsg::UserDisconnect\` (the keeper deletes the cookie). Every user Connect first sends \`KeeperMsg::UserConnect\`; the subscription reader forwards \`keeper_msg(&reply)\` to 008's keeper.`
    - line 103: `sends \`Disconnect\` and deletes the stored cookie (008)`→`sends \`Disconnect\` and 008's \`KeeperMsg::UserDisconnect\` (the stored cookie is deleted)`
    - line 160: `008's \`delete_cookie\` on Disconnect`→`008's keeper: \`UserDisconnect\` on Disconnect, \`UserConnect\` on Connect, \`keeper_msg\` for replies`
    - add a §13 line: `- [ ] Given a user Disconnect then a user Connect, then the keeper got UserDisconnect then UserConnect and the next CookieIssued is stored.`

### 4. [wording] F4 and Known limit 5 say "not verified", but it is verified

- `008-log-plan.md` F4 row: `Earliest macOS version that honours it: **not verified** (only 26.5 was tested; the bundle targets macOS 13, task 017).` → `Honoured since macOS 12: Apple Libc-1439.40.11 and Libc-1534.40.2 (macOS 13) \`stdio/FreeBSD/makebuf.c\` read \`STDBUF1\` (\`__loadevp("STDBUF1", __stdout_evp)\`); Libc-1244.1.7 (10.15) doesn't. The bundle floor is macOS 13 (017).`
- Known limit 5 → `5. (P) \`STDBUF1=L\` is honoured by Apple Libc from macOS 12 (Libc-1439) on, so on the supported range (macOS 13+) the cookie arrives as stdout line 1 at once. A pinned openconnect not linked against libSystem stdio would ignore it; then no cookie is captured (full auth each time).`
- Same text goes in the task doc §8 Known limits row.

### 5. [wording] app.md stdin sentence not in Doc fixes

- `docs/01-technical-specs/07-coding-standards/app.md:113`: `its own process group, the password on stdin then stdin\n  closed` → `its own process group, the password or Session cookie on stdin then stdin\n  closed`. Add it as a _Doc fixes_ row.

### 6. [wording] Task doc §8 "unaffected" conflicts with 011

- `008-…md` §8 bullet 4: `Profile renamed or username changed → the cookie account uses the id, so it is unaffected.` → `Profile renamed or username changed → the cookie account uses the id, so the item is neither moved nor orphaned; 011 deletes it on a username change.`

### 7. [wording] Stale open-decision text after the rulings

- `008-log-plan.md` heading `## Clarifications needed (blocking: rule on these before the build)` → `## Clarifications (ruled by plan review r1: Q1 = P, Q2 = \`<id>:-session-cookie\`, Q3 = NextAuth, Q4 as worded, Q5 = keep 2)`.
- Line 6–7 `No ADR unless the plan review picks option A of Q1 (that one changes the Tunnel's process model and needs one).` → `No ADR (Q1 ruled P).`

## Plan-review checklist

| item                      | result                                                                                                                               |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| 1 Threat model / refusals | pass for G1–G4 (threat line, allow-list, default branch, test-defined construct). R1's allow-list content fails (finding 1)          |
| 2 Kinds                   | fail: R1 lacks the f5/nc cookie kinds (finding 1). OutputMode, LineEnd, KeeperMsg, Secret and the R13 table are closed with defaults |
| 3 Locks                   | N/A — no new lock; the keeper serializes on one thread; 004's Keychain lock unchanged                                                |
| 4 AC → test rows          | fail: T38 has no red path (finding 2). Every AC, §8, §8b, §9b and §13 line otherwise has a row                                       |
| 5 Known limits            | fail in part: limit 4 hides a FR gap, limit 5 is stale (findings 1, 4); limit 10 is missing (finding 3)                              |
| 6 Siblings                | fail (finding 3)                                                                                                                     |
| 7 Doc fixes               | fail: missing 009 and app.md rows (findings 3, 5); §8 wording (finding 6)                                                            |
| 8 Outbound order          | N/A — no network call; the Keychain write takes an R1-parsed value; store errors have outcomes (R11)                                 |
| 9 Known traps             | stale text (finding 7)                                                                                                               |

## Notes (non-blocking)

- accept: spec §Vocabulary "token from `openconnect --authenticate`" stays (locked spec). Flag it to the human for the next spec revision: "token printed by `openconnect --printcookie` (or `--authenticate`)".
- accept: `STDBUF1` in openconnect's env is not a secret; the credentials invariant holds (R14 closed list, T27 exact-env assert).
- note: task 020 (SSO, Agent runs `--authenticate`) will need the `COOKIE='…'` shape later; R1 must stay reusable for it.

## Commands run

| command                                                                                                         | exit |
| --------------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                              | 0    |
| `git log --oneline -3`                                                                                          | 0    |
| `git rev-parse HEAD`                                                                                            | 0    |
| `git diff --stat origin/dev...HEAD`                                                                             | 0    |
| `git ls-files \| grep -i fake`                                                                                  | 0    |
| `curl` openconnect v9.21 sources (gitlab raw) + Apple Libc makebuf.c at 3 tags (github raw), into /tmp, deleted | 0    |
| `man setbuf` (STDBUF section)                                                                                   | 0    |
