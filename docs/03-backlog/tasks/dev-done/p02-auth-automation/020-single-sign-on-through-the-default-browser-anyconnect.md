---
task: 020
title: [Desktop] Single sign-on through the default browser (AnyConnect)
type: Story
priority: P2
status: Merged to dev
epic: MFA, SSO, launch at login, Trusted networks, split tunnel
parent:
depends_on: [012, 013]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F10, §Vocabulary (Session cookie), §Architecture; tech §3, §4; app.md _Processes_, _Privileged helper and IPC_
adr_refs: [0001]
fr_refs: [FR-AUTH-002, NFR-PLAT-002]
security_sensitive: true # credentials: obtains a Session cookie through a new Agent-side process; Profile schema change
data_loss: false
estimate: 5
created: 2026-11-25
---

# 020 — [Desktop] Single sign-on through the default browser (AnyConnect)

## 1. Objective

Connect to gateways that require a web login (SAML/SSO): the user signs in in their own default
browser, the Agent gets the Session cookie from openconnect running as the user, and the root
Helper connects with that cookie. No browser or web view ever runs as root. This settles spec
gap 9.

## 2. Scope

- Profile (001) gains `auth = "password" | "sso"` (default `password`): `profiles.toml`
  `schema_version` 2, with a v1 → v2 migration (every Profile gets `password`); `sso` is valid
  only with `protocol = "anyconnect"` (refused otherwise).
- Settings (011): an `Authentication` choice (Password / Single sign-on (browser)); SSO disabled
  for non-AnyConnect Profiles with the note `Single sign-on is supported for AnyConnect only`;
  changing the protocol away from AnyConnect while Single sign-on is chosen sets the choice back
  to Password;
  password, Remember password and TOTP rows hidden for SSO Profiles.
- Agent `runtime/sso`: for an SSO connect,
  1. verify the pinned openconnect (005's checks, run by the Agent: root-owned, not writable);
  2. run it **as the user**, no shell, `env_clear()` + fixed `PATH`, argv (closed list):
     `--protocol=anyconnect --authenticate --external-browser=/usr/bin/open --non-inter`
     `--servercert=<pin>` (013's pin; probe first if none) `--useragent=<fixed app string>`
     `-- <server URL>` (8 tokens);
  3. the browser opens the gateway's sign-in page; the menu shows `Signing in to <name> in your
browser…` and a `Cancel sign-in` item; 5-minute deadline;
  4. parse its stdout for `COOKIE='<v>'` (008's value rule, and the value also refuses space and
     `` ` $ ; | & < > ( ) \ ``; the first line that passes wins; the child is then killed) — other lines (`HOST=`,
     `FINGERPRINT=`, `CONNECT_URL=`, `RESOLVE=`) are ignored and never logged;
  5. `Connect { Secret::Cookie }` to the Helper (008's path). The cookie is stored in the
     Keychain as in 008.
- Reconnect policy (010): SSO Profiles try the stored cookie; on `CookieRejected` (or no
  cookie) the policy gives up with `GaveUp(SignInNeeded)` — it never opens a browser by itself;
  015 notifies `Sign in again to <name>`, and clicking the Profile in the menu starts the browser
  flow (a menu click always runs the browser flow; only the Reconnect policy uses the stored
  cookie).

## 3. Out of Scope

- SSO for `gp`, `pulse`, `nc`, `f5`, `fortinet`, `array` (Known limit 1).
- An embedded web view; client certificates; `--token-mode=oidc`.

## 4c. Technical Requirements — Desktop

- Design reference: 009's status line and menu items.
- Menus / windows: status `Signing in to <name> in your browser…`; menu item
  `Cancel sign-in`; Settings choice as above.
- Platform code: process spawn as the user in the Agent's `platform/`; `/usr/bin/open` launches
  the default browser (openconnect calls it with the login URL).
- Threads: the `--authenticate` process runs on the tokio runtime; its stdout is read line by
  line; the 5-minute deadline is an async timer.
- Stored data: `profiles.toml` schema v2 (`auth`); the cookie in the Keychain (008). Nothing else.
- Processes and IPC: a user-level `openconnect --authenticate` process (Agent-side, the first
  process the Agent spawns); then `Connect { Secret::Cookie }` as in 008.
- OS states: user closes the browser tab → the deadline ends it (`SignInTimedOut`); Agent quits
  during sign-in → the child is killed; sleep during sign-in → 014 doesn't apply (no Tunnel);
  the child is killed on Quit.
- Accessibility: menu texts; Settings choice labelled.

## 5. Functional Requirements

- FR-AUTH-002 — full for AnyConnect: SAML/SSO login through `--external-browser` for gateways
  that need web login.
- NFR-PLAT-002 — SSO part: the AnyConnect protocol is the one SSO supports (gap 9).

## 6. Acceptance Criteria

- A v1 `profiles.toml` loads (no write at load) and is saved back as v2 on the next save with `auth = "password"` on every Profile;
  a v3 file is refused (read-only, as 001) (FR-AUTH-002).
- `auth = "sso"` with a protocol other than `anyconnect` is refused by validation; Settings
  disables the choice for those Profiles (NFR-PLAT-002).
- An SSO connect runs exactly the argv in §2 (as the user, not through the Helper), after the
  Agent's own check of the pinned binary; a check failure → `Error: openconnect unavailable`, no
  process (FR-AUTH-002).
- A `COOKIE='<v>'` line within 5 minutes → `Connect { Secret::Cookie }` and the cookie stored;
  no cookie line and exit, or the deadline → `Error: sign-in failed` / `sign-in timed out`, the
  child killed (FR-AUTH-002).
- `Cancel sign-in` kills the child; nothing is sent; no notice and no `Couldn't connect` notification (FR-AUTH-002).
- The cookie never appears in argv, logs, errors or `Debug`; the other `--authenticate` lines are
  never logged (FR-AUTH-002).
- For an SSO Profile, the Reconnect policy never starts the browser; on `CookieRejected` or no
  cookie it gives up with `SignInNeeded` and 015 notifies (FR-AUTH-002).
- No password, Remember password or TOTP is asked for or stored for SSO Profiles (FR-AUTH-002).

## 8. Edge Cases

- No pin yet → 013's probe and trust dialog run first, then the browser flow.
- The gateway's sign-in page needs MFA → handled in the browser.
- Two SSO connects clicked quickly → one sign-in process (the item disables while signing in).
- A `COOKIE=` line breaking 008's value rule → ignored; the process eventually exits → sign-in
  failed.
- Switching a Profile from password to SSO → its stored password and TOTP are deleted (the
  Save's `KeychainPlan::Forget { old }`: the old username's password and the TOTP secret; not
  011's Forget job, which would also delete the cookie), the cookie kept.
- Known limits:
  1. Only AnyConnect is supported for SSO (gap 9 decision); other protocols' SSO is a later task
     after testing.
  2. The browser runs as the user, so anything that can read the user's browser session can see
     the gateway's login; the cookie itself is handled as in 008.
  3. A background reconnect can't sign in for the user; an expired SSO session needs a click.
  4. The Agent doesn't run `--version`; the pinned copy is the one `make helper-install` made,
     which the Helper version-checks on every Connect.
  5. The first cookie that passes the rule is used; a well-formed cookie a gateway prints in a
     message line on stdout before the real one would be taken; the Helper's Connect then gets
     `CookieRejected` from that gateway.
  6. `username` stays required for SSO Profiles.
  7. A `Cancel sign-in` during the `Connect` frame write doesn't stop that Connect.
  8. A Profile edited or deleted while its sign-in runs: the sign-in uses the Profile as it was
     at the click.
  9. A cookie value longer than 4087 bytes in the `--authenticate` line is refused (the line
     reader's 4096-byte cap).
  10. `/usr/bin/open` runs with an environment holding only `PATH`; that it opens the default
      browser with no `HOME` is unverified here (QA §11).
  11. openconnect's stderr is not read (null); its messages during sign-in are not logged.
  12. A gateway cookie whose value holds a space or one of `` ` $ ; | & < > ( ) \ `` is refused;
      that sign-in ends as `sign-in failed`. Other shell characters (`* ? ! { } ~ #`) pass: the
      cookie never reaches a shell (it goes to openconnect on stdin).
  13. The `HOST=` and `CONNECT_URL=` lines are ignored: the Connect goes to the Profile's server
      URL, so a gateway that load-balances the sign-in to another host may reject the cookie
      (`CookieRejected`).
  14. The cookie is stored before the Helper answers the Connect; when that Connect fails, the
      cookie stays in the Keychain until the next sign-in, Disconnect or `CookieRejected`
      replaces or deletes it.
  15. If the Agent is killed (SIGKILL, crash) during a sign-in, the `--authenticate` child, in its
      own process group, is not killed and runs until openconnect exits by itself.
  16. The gateway chooses the login URL that openconnect hands to `/usr/bin/open` as the user, so
      it can open any URL `open` accepts. A sign-in runs only after the Server fingerprint is
      pinned, so only a gateway the user trusted chooses it; an `https:`-only external-browser
      wrapper is deferred (accepted risk, threat model).
  17. While a sign-in runs, openconnect listens on `127.0.0.1:29786`; any local process can
      connect to it or hold the port first, which may end that sign-in (a denial of service);
      that it cannot take the token when another process holds the port on all addresses is
      unverified (accepted risk, threat model; QA §11).
  18. The sign-in's kill cell holds its lock across the child's spawn (`fork`/`exec`), so a Quit
      on the main thread can wait for one spawn in progress (bounded by one spawn).
  19. The pinned-path check works out the parent folder from the path text
      (`symlinked-dir/sub/../openconnect` would pass); production uses a fixed absolute path with
      no `..`.

## 8b. Hostile shapes

- Guard 1, the Agent-side process. Threat model: the Agent running a swapped binary, a shell, or
  arguments from Profile text. Allow-list: the pinned path (checked as in 005) and the closed
  argv in §2 built from validated types. Refused, each a §13 test: a pinned path that's a symlink
  / user-owned / group-writable; a server URL `-x` (001 refuses; `--` keeps it positional); any
  attempt to add another flag (exhaustive token test).
- Guard 2, the output. Threat model: the gateway (through openconnect's output) injecting a fake
  cookie or making the Agent log secrets. Allow-list: 008's `COOKIE='<v>'` rule minus the bytes space `` ` $ ; | & < > ( ) \ ``; every
  other line dropped. Refused: 008's Guard 1 shapes; `COOKIE=` lines with shell metacharacters;
  a 1 MiB line.
- Guard 3, the schema migration (no data loss): v1 → v2 adds a field only; a failing migration
  leaves the v1 file untouched and the store read-only.

## 9. Dependencies

- 012 (connect flow and dialogs), 013 (pin probe before any connect; through them 008's cookie
  path, 010's policy, 011's Settings, 001's store).

## 9b. Interactions with merged work

- 001's store: schema v2 and the first real migration (001's hook); its round-trip and read-only
  tests gain rows.
- 005's pinned binary and checks: reused by the Agent (the check function moves to `ocui-core`
  or a shared module so both use one implementation).
- 008's cookie value rule and Keychain storage; 010's policy gains `SignInNeeded`; 015's notice
  table gains `Sign in again to <name>`.
- 011's Settings gains the Authentication choice; the password, Remember password and Forget password rows and 019's TOTP rows are hidden for
  SSO Profiles (018 has no Settings rows).

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `--useragent` set to a fixed `OpenConnect UI/<version>` so gateways that block unknown agents
  can be configured; it carries no user data.

## 11. QA Notes

- With an AnyConnect gateway that uses SSO: set the Profile to Single sign-on, connect → the
  default browser opens the sign-in page; sign in → connected. Kill openconnect → reconnects with
  the cookie; after the gateway session expires → notification "Sign in again".

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] v1 → v2 migration round trip; v3 refused; a failing migration leaves the file unchanged.
- [ ] `sso` with each non-AnyConnect protocol → refused; Settings choice disabled.
- [ ] Given a fake pinned openconnect, then the SSO argv matches exactly, runs as the test user,
      env holds only `PATH`.
- [ ] Given each Guard 1 binary shape, then no process and the error.
- [ ] Given the fake prints a valid `COOKIE=` line → one cookie `Connect` and the cookie stored;
      prints none and exits / never exits (5 min injected) → the errors, child killed.
- [ ] Given `Cancel sign-in`, then the child is killed and nothing sent.
- [ ] Given the policy with an SSO Profile and `CookieRejected`, then `GaveUp(SignInNeeded)`, no
      process started, and 015's notice.
- [ ] Given a planted cookie, then absent from logs, errors, `Debug`; `HOST=`/`FINGERPRINT=`
      lines never logged.
- [ ] Core: argv builder, schema migration and output rule in `ocui-core`; process I/O behind a
      trait fake. UI thread: the process runs on the runtime.

## 14. Spec Reference Summaries (Pre-fetched)

- §F10: SAML/SSO — `--external-browser` flow for gateways that require web login.
- §Vocabulary: Session cookie, from `openconnect --authenticate`, reused to reconnect without
  re-entering MFA.
- §Architecture: the Helper is the only component that runs openconnect for the Tunnel; this task
  adds an Agent-side `--authenticate` run as the user (it creates no Tunnel and needs no root).
- openconnect `--authenticate` prints `COOKIE=`, `HOST=`, `CONNECT_URL=`, `FINGERPRINT=`,
  `RESOLVE=` shell-style lines, then exits.
- Register gap 9 is settled here: SSO is promised for AnyConnect only.
