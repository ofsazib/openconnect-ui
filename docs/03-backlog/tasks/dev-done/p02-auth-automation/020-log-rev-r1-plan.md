verdict: FAIL
mode: plan
pass_sha: b7581e55c29b9a90e0043d64e09d7282eab16574

# 020 — plan review, round 1

Scope: the task doc, `020-log-plan.md`, the `spec_refs` / `fr_refs` rows, `general.md` → _Claims and
guards_ and _Guards_, and 009 / 018's merged task docs (siblings). No source, tests, `make` or
probes (plan mode). 4.0 / 4.1 / 4.2: N/A — plan mode, nothing built; full gate not run, by policy.

## Rulings on D1–D14

| #   | ruling | note                                                                                                            |
| --- | ------ | --------------------------------------------------------------------------------------------------------------- |
| D1  | accept | std-only `FileMeta::from_std` + `lstat` callback keeps OS crates out of core; `exacl` stays in each `platform/` |
| D2  | accept | Known limit 4                                                                                                   |
| D3  | accept | needs a Doc fixes row (finding 3)                                                                               |
| D4  | accept | —                                                                                                               |
| D5  | accept | `deny_unknown_fields` keeps the Helper command set unchanged                                                    |
| D6  | accept | matches §8b Guard 2's "shell metacharacters"; needs a Known limit and the right doc sites (findings 3, 4)       |
| D7  | accept | Known limit 5                                                                                                   |
| D8  | accept | needs a Doc fixes row (finding 3)                                                                               |
| D9  | accept | matches §2 last bullet and §11                                                                                  |
| D10 | accept | needs a Doc fixes row (finding 3)                                                                               |
| D11 | accept | needs a Doc fixes row (finding 3)                                                                               |
| D12 | accept | Known limit 6                                                                                                   |
| D13 | accept | —                                                                                                               |
| D14 | accept | 018 adds no Settings rows; 019 not merged                                                                       |

## Checklist

| item                      | result                                                                                  |
| ------------------------- | --------------------------------------------------------------------------------------- |
| 1 Threat model / refusals | pass, except G4's default branch (finding 5)                                            |
| 2 Kinds                   | pass (Auth 2, versions 1/2/else, line kinds, SignInEnd 4, LaunchError 2, attempt table) |
| 3 Locks                   | N/A — no lock added; the slot is main-thread state, the keeper is 008's thread          |
| 4 AC → test row           | FAIL (findings 1, 2, 6)                                                                 |
| 5 Known limits            | FAIL (findings 1, 4)                                                                    |
| 6 Siblings                | FAIL (findings 1, 7)                                                                    |
| 7 Doc fixes               | FAIL (finding 3)                                                                        |
| 8 Outbound order          | pass (encode before keeper and socket; one deadline from launch; T13b frame bound)      |
| 9 Stale text              | pass, except the `(Dn)` refs that would be copied into the task doc (finding 4)         |

Self-review rows marked pass that fail: 4 (Tests), 5 (Known limits), 6 (Siblings), 7 (Doc fixes).

## Findings (most severe first)

### 1. Quit during sign-in: no mechanism tied to the Quit path, no test (§4c)

- Where: plan _Threat & Probe Matrix_ row "Quit / runtime shutdown mid sign-in" (T23, T24);
  `platform/sso.rs` `process_group(0)`. Task doc §4c: "Agent quits during sign-in → the child is
  killed; … the child is killed on Quit".
- What's wrong: the plan relies on `Drop for SignInChild` + `kill_on_drop`. T23 drops the child
  and T24 shuts the runtime down; neither runs the Agent's Quit. 009's Quit with no Tunnel (the
  sign-in state: no Tunnel) "exits 0" at once; if that exit does not drop the tokio runtime first
  (e.g. `std::process::exit`), no `Drop` runs. Because the child is put in its **own process group**,
  nothing else reaches it: an orphan `openconnect --authenticate` keeps running with no deadline
  (the deadline lived in the dead Agent). The plan names no Quit-path step.
- Fixed looks like: the controller's Quit handling (every exit kind below) sends on the sign-in
  slot's cancel and waits for that click's outcome (bounded, e.g. 2 s) before the exit effect, or
  the plan shows the exit path drops the runtime; a new row T44 `controller` test
  `quit_during_sign_in_kills_the_child`: fake launcher blocked in sign-in, `Menu("quit")` → fake
  child kill count 1 before the exit effect, zero frames. Add Known limit: "If the Agent is killed
  (SIGKILL, crash) during a sign-in, the `--authenticate` child, in its own process group, is not
  killed and runs until openconnect exits by itself."
- Class: every way the Agent ends while a sign-in child runs.

| shape                                                     | result                      |
| --------------------------------------------------------- | --------------------------- |
| Quit, no Tunnel (009: exit 0 at once)                     | not covered                 |
| Quit, another Profile's Tunnel up → `Disconnect and Quit` | not covered                 |
| `Quit and Keep VPN Running`                               | not covered                 |
| `--self-test-quit` path                                   | not covered                 |
| runtime shutdown                                          | covered (T24)               |
| Agent SIGKILL / panic=abort                               | not covered, no Known limit |

### 2. T27 does not assert "no process started"; G5 claims it does

- Where: plan Test Table T27 ("no launcher (by construction)") vs _Guards_ G5 ("T27 asserts no
  `Launcher` call (the controller's fake launcher count stays 0 across the driver run)"). §13:
  "then `GaveUp(SignInNeeded)`, no process started, and 015's notice".
- What's wrong: the two rows contradict each other; T27 as written has no assertion for the §13
  "no process started" clause. "By construction" is the guard's mechanism, not a test of the
  §13 line, and the class (no browser from a background path) also includes 014's wake path.
- Fixed looks like: T27 red → green column replaced by: "driver with an SSO Profile run inside a
  controller harness whose `ControllerDeps.launcher` is a counting fake: `Exited{p, CookieRejected,
was_connected: true}` → view `GaveUp(SignInNeeded, 1)`; one `UiMsg::Notice` titled `Sign in again
to Work`; zero `Connect` frames with a password; fake launcher `launch` count 0. Same with a 014
  wake → reconnect for the SSO Profile and no stored cookie: launch count 0."
- Class: background reconnect sources that could reach a launcher.

| shape                            | result                                                             |
| -------------------------------- | ------------------------------------------------------------------ |
| `CookieRejected` after Connected | asserted only by construction                                      |
| no stored cookie (T27b)          | no launcher assertion                                              |
| 014 wake → resume                | no row                                                             |
| 014 network change → reconnect   | no row                                                             |
| 015 notification click           | no row (user action; state it opens nothing or runs the menu path) |

### 3. [wording] Doc fixes: missing rulings and wrong / missing sites

Exact rows to add or replace in the plan's _Doc fixes_ (task doc =
`docs/03-backlog/tasks/p02-auth-automation/020-single-sign-on-through-the-default-browser-anyconnect.md`):

| file:line                                | old → new                                                                                                                                                                                                                                                                                                                 |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| task doc §2 step 2 (plan row 1)          | drop the plan's appended D6 sentence here (it is about stdout, not argv); append only `(8 tokens)`                                                                                                                                                                                                                        |
| task doc :44 (§2 step 4)                 | `parse its stdout for \`COOKIE='<v>'\` (008's value rule)`→`parse its stdout for \`COOKIE='<v>'\` (008's value rule, and the value also refuses space and \`` ` $ ; \| & < > ( ) \ ``; the first line that passes wins; the child is then killed)` (D6, D7, D8)                                                           |
| task doc :124 (§8b Guard 2)              | `Allow-list: exactly 008's \`COOKIE='<v>'\` rule;`→`Allow-list: 008's \`COOKIE='<v>'\` rule minus the bytes space \`` ` $ ; \| & < > ( ) \ ``;` (D6)                                                                                                                                                                      |
| task doc :83 (§6 AC1)                    | `A v1 \`profiles.toml\` loads and is saved back as v2`→`A v1 \`profiles.toml\` loads (no write at load) and is saved back as v2 on the next save` (D3)                                                                                                                                                                    |
| task doc :93 (§6 AC5)                    | `` `Cancel sign-in` kills the child; nothing is sent (FR-AUTH-002). `` → `` `Cancel sign-in` kills the child; nothing is sent; no notice and no `Couldn't connect` notification (FR-AUTH-002). `` (D10)                                                                                                                   |
| task doc :33-34 (§2 Settings)            | `SSO disabled for non-AnyConnect Profiles with the note \`Single sign-on is supported for AnyConnect only\`;`→ same, then` changing the protocol away from AnyConnect while Single sign-on is chosen sets the choice back to Password;` (D11)                                                                             |
| task doc :49 (§2 Reconnect)              | after `clicking the Profile in the menu starts the browser flow` add ` (a menu click always runs the browser flow; only the Reconnect policy uses the stored cookie)` (D9)                                                                                                                                                |
| `crates/agent/src/ui/controller.rs` docs | `add: SSO routing, the sign-in slot, Cancel sign-in` → exact text: `An SSO Profile's Connect (SsoProfile) runs sso_task instead of connect_task and never reads a password; one sign-in runs at a time (the slot refuses a second, logged sso_busy); Cancel sign-in sends on the slot's cancel for its click (task 020).` |

### 4. [wording] Known limits missing or not copyable into the task doc

Add to the plan's _Known limits_ (and so to the task doc §8 via the existing Doc fixes row):

- `12. A gateway cookie whose value holds a space or one of \`` ` $ ; | & < > ( ) \ `` is refused; that sign-in ends as \`sign-in failed\`.`
- `13. The \`HOST=\` and \`CONNECT_URL=\` lines are ignored: the Connect goes to the Profile's server URL, so a gateway that load-balances the sign-in to another host may reject the cookie (\`CookieRejected\`).`
- `14. The cookie is stored before the Helper answers the Connect; when that Connect fails, the cookie stays in the Keychain until the next sign-in, Disconnect or \`CookieRejected\` replaces or deletes it.`
- plus finding 1's SIGKILL limit.

And in the Doc fixes row "add items 4–11": `add items 4–14 of _Known limits_ above, with the \`(Dn)\` references removed` (D-numbers mean nothing in the task doc).

### 5. Controller routing default branch sends a password for an `Sso` Profile that fails `SsoProfile::try_from`

- Where: plan _Agent_ `ui/controller.rs`: "`SsoProfile::try_from(pinned)`: `Ok` → `sso_task`, `Err(pinned)` → `connect_task` as today"; G4 claims "exhaustive `match` on `Auth`".
- What's wrong: the route is decided by `try_from`, not by `auth`; an `auth == Sso` Profile that
  fails `try_from` (protocol ≠ anyconnect) falls into the password path. Parse makes it unreachable
  today, but the default branch doesn't refuse (`general.md` → _Guards_ rule 5) and G4's claim
  isn't how the controller is built.
- Fixed looks like: `match pinned.fields().auth() { Password => connect_task, Sso => match SsoProfile::try_from(pinned) { Ok => sso_task, Err(_) => outcome Failed, logged sso_refused, no password read } }`; T35 gains the row "an `Sso` Profile that fails `try_from` (built in-test via the private constructor path or a test-only builder) → no `connect_task`, password `get` count 0".

| shape                                        | result                  |
| -------------------------------------------- | ----------------------- |
| Sso + anyconnect + pin                       | sso_task                |
| Sso + anyconnect, no pin                     | probe first (T35)       |
| Sso + non-anyconnect (unreachable via parse) | password path (finding) |
| Password + anyconnect                        | connect_task            |
| prompt `Connect` for Sso (T37)               | refused                 |

### 6. [wording] §8 "MFA in the browser" has no Test-table row

Add the row: `| §8 MFA in the browser | N/A — happens in the user's browser; the Agent only reads stdout (T11, T13) | — | N/A — browser-side |`.

### 7. [wording] Siblings: 018's one-time code dialog missing

AC8 "No … TOTP is asked for"; 018's OTP dialog asks for a code. Add the Siblings row:
`| 018 OTP dialog (\`OtpRequested\`) | asks the user for a code | yes: every SSO Connect is a cookie Connect, and 018 tears down any prompt in a cookie Connect (\`UnexpectedPrompt\`) | existing 018 tests |`.

## Non-blocking notes

- accept: name clash `profile::Auth` vs the reconnect attempt's `Auth::{CookieFirst, Password}`; use full paths or rename the new type (`AuthMethod`) — implementer's choice.
- accept: the Helper's cookie `Connect` sends its own user agent, not `OpenConnect UI/<version>`; a gateway binding the cookie to the UA would reject it — QA §11 will show it; add to Known limits if seen.
- accept: openconnect's AnyConnect external-browser mode receives the sign-in result through a local listener (unverified here: ctx7 had no page on it); QA §11 should try a second app holding that port.

## Commands run

| command                | exit |
| ---------------------- | ---- |
| `git fetch origin`     | 0    |
| `git log --oneline -3` | 0    |
| `git rev-parse HEAD`   | 0    |
| `git status --short`   | 0    |
