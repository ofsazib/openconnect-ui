verdict: FAIL
mode: plan
pass_sha: dac39cc

# 009 — plan review, round 1

Scope: the task doc, `009-log-plan.md`, the spec sections `spec_refs` names (spec §Vocabulary, §Architecture, §F1/F4/F8, §Non-functional; tech §6–§7; app.md _Rules_ and _Privileged helper and IPC_), the `fr_refs` rows, and general.md _Test checklist (Desktop, app)_ and _Claims and guards_. No source, no tests, no probes (plan mode). Full gate not run, by policy. Test-evidence reuse check: N/A, plan mode (nothing built).

## Rulings R1–R9

| # | verdict | note |
| --- | --- | --- |
| R1 | accept | `Helper not running` → `Error` icon. |
| R2 | accept | `Disconnecting…` → `Disconnected` icon, static. |
| R3 | accept | Uses the spec's terms (Server fingerprint, Session cookie); text keyed by variant, so no event string can reach the UI. |
| R4 | accept | |
| R5 | **change**, F1 | Nothing puts a deadline on the first `StateChanged`, so the 5 s bound doesn't hold. |
| R6 | accept, with a doc fix (F8) | It adds a menu item that §2's closed menu list doesn't have. |
| R7 | accept | Takes §2 literally. |
| R8 | **change**, F2 | A release-build `--socket` for the tray sends the Keychain password to a socket the caller picks. |
| R9 | accept | Fine by app.md: "asks for the current state" is met because the first `Subscribe` event is the current state. D1 accepted as written. |

## Doc edits D1–D3

| # | verdict |
| --- | --- |
| D1 | accept as written. |
| D2 | **reject as written**: it has placeholders (`<R3 table>`), not exact text. Replace with F8's text. |
| D3 | **reject as written**: "add Known limits 4–9 above" is not exact text. Replace with F8's text. |

## Findings (most severe first)

### F1 — R5: the tray can stay hidden forever; the "at the latest after 5 s" claim isn't held (plan:18, :105-110)
`HANDSHAKE_DEADLINE` covers connect + `Hello` + ack only. If the peer acks `Hello`, takes `Subscribe` and then sends nothing, no link message reaches the main thread. The tray item is never created: no icon, no `Quit`. That breaks app.md _Menu-bar app_ ("Quit always present") and the plan's own R5 sentence. Item 2 also fails: `Link::Starting` is in T1's table, but the plan never says what it renders.
Fixed looks like: a main-thread timer that creates the tray at start + 5 s if no link message has come yet, rendering `Starting` (state its exact view, e.g. icon `Disconnected`, status `Starting…`, every Profile item disabled, `View logs` and `Quit` enabled). Or a deadline on the first `StateChanged` that counts as a failed attempt (`HelperDown`). Add a row: a fake Helper that acks `Hello` and `Subscribe` and then stays silent → the tray is created with the stated view by +5 s (injected time), and `Quit` exits 0. Class: liveness bound held by a mechanism that doesn't cover every phase.
| shape | result |
| --- | --- |
| socket missing | covered (`HelperDown` right away) |
| connect accepted, no `Hello` ack | covered (5 s handshake) |
| `Hello` ack, `Subscribe` accepted, silent | **not covered** |
| `Hello` ack, `Subscribe` reply never written, socket open | **not covered** |
| first frame is a partial length prefix, then silence | **not covered** (`read_exact` has no deadline) |
| first `StateChanged` arrives | covered |

### F2 — R8: in a release build, `--socket` on the tray points the password path at any socket (plan:21, :144; Known limit 5)
R8 lets the tray in **every** build take `--socket`. Anything that can start the signed Agent with arguments (same user, a LaunchAgent plist, `open --args`) can set `--socket ~/x.sock`. On the next Profile click, the Agent reads the password from the Keychain without a prompt (the item's ACL trusts the Agent) and writes it to that listener. Known limit 5 relies on "the root-owned `0755` socket directory", and `--socket` removes that. app.md says `--socket` "overrides it in development and tests". This is a security_sensitive task, and the plan's threat lines and _Siblings_ don't mention it.
Fixed looks like: the tray takes `--socket` only in debug builds (`cfg(debug_assertions)`). A release build given `--socket` without `--ping-helper` exits 2 before anything connects. T44 gets the release row, or the doc says the check is debug-only, with the test under `cfg`. Rewrite Known limit 5 to say the production path is fixed in release builds. Optional, stronger: the Agent checks the peer uid is 0 with `getpeereid` before writing `Connect`. Class: a test-only override reaching a secret-sending path.
| shape | result |
| --- | --- |
| `--socket` + `--ping-helper` (no secret) | fine |
| `--socket` alone, debug build | fine (dev/test) |
| `--socket` alone, release build, Profile click | **password goes to the chosen socket** |
| `open -a … --args --socket …`, release | **same** |
| LaunchAgent plist `ProgramArguments` with `--socket`, release | **same** |
| 010 auto-reconnect later (no click) through the same override | **same, without user action** (sibling to list) |

### F3 — Stream reply table: does a dropped subscription send `HelperDown`? The plan contradicts itself (plan:111-118, :174, :210-211)
G1's default branch says "drop and reconnect after backoff, **no `UiMsg`**". T24 expects `State(Idle), HelperDown, State(Connected)` after the Helper closes, so a drop does send `HelperDown`. T25 asserts only "no `UiMsg::State`". The closed list (item 2) has to say per entry what the UI gets. As T24 implies, `Error{Lagged}` and `Error{TooManySubscribers}` from a **running** Helper would show `Helper not running`, which isn't true.
Fixed looks like: one table, `reply/condition | UiMsg sent | reconnect`, covering `StateChanged`, `CookieIssued`, `Error{Lagged}`, `Error{TooManySubscribers}`, other `Error`, `Hello`/`Pong`/`Connecting`/`Disconnected`/`Status`/`Refused`, decode error, EOF, connect failure. G1's default-branch text then matches it. Decide whether `Lagged` (resubscribe, no `HelperDown`) is kept apart from EOF and connect failure. T24 and T25 assert the exact `UiMsg` sequence per row. Class: closed list without an outcome per kind.
| shape | result |
| --- | --- |
| EOF after `Idle` | `HelperDown` (T24), contradicts G1 |
| `Error{Lagged}` | undefined in G1 terms; T24 logic gives a false `Helper not running` |
| `Error{TooManySubscribers}` | not listed |
| decode error (T25) | `HelperDown`? not asserted |
| `Hello{1}` ack (T27) | `HelperDown`? not asserted |
| connect refused, no socket | `HelperDown` (T23) |

### F4 — AC10, Keychain half: no test row; `LazyStore`'s Keychain open has no debug check (plan:133-135, :179, :228)
AC10: "The main thread never calls the Keychain **or** the socket (debug check that panics in tests)". T42 covers the socket only. G5 points at "the existing adapter check (Keychain)" but names no test that panics on the main thread. The new `LazyStore` opener (`SecKeychainCopyDefault`) has no check of its own. Self-review item 4 says pass; it fails.
Fixed looks like: `platform::debug_assert_off_main("keychain")` at the entry of every `LazyStore` `CredentialStore` method. Add a row (same `harness = false` file, or a second one) proving `LazyStore::get` on the real main thread panics with `keychain on the main thread` in debug. Or name the existing 004 test that proves it for the adapter, and add the `LazyStore` row. Class: half of an AC mapped.
| shape | result |
| --- | --- |
| `helper_client` socket on main | T42 |
| `LazyStore` opener on main | **no check, no row** |
| `CredentialStore::get` on main | "existing check", no test named |
| `delete_cookie` (keeper thread) | off main by construction (keeper thread) |
| `--ping-helper` socket | see F5 |

### F5 — `--ping-helper` against the new socket assert: the plan doesn't say which thread it runs on (plan:105, :228, :230, :276)
T42 asserts that "`helper_client::ping` under a current-thread runtime" on the main thread **panics**. The _Siblings_ row says `--ping-helper` uses "same `connect_stream`", and T44 / §9b say `ping_helper_cli.rs` stays "unchanged and passing". If `--ping-helper` runs `ping` on the main thread (the shape T42 describes), a debug `--ping-helper` panics and §9b ("ping still works") breaks. No step moves it off the main thread.
Fixed looks like: the plan says where `--ping-helper`'s `ping` runs. If it runs on main today, add a step that moves it to a worker or runtime thread (`spawn` + join), and make `ping_helper_cli.rs` the evidence for that step. Class: a new guard tripping an existing caller.
| shape | result |
| --- | --- |
| `--ping-helper` (debug) | unknown, possible panic |
| `--ping-helper --socket` (debug) | same |
| tray `subscribe_loop` | runtime thread, fine |
| `connect_task` / `disconnect_task` | runtime thread, fine |
| `tray_quit` self-test | `subscribe_loop` only, fine |

### F6 — AC7 "(and 008's `KeeperMsg::UserDisconnect`)" on Disconnect and Quit: not asserted, and nothing guarantees it at exit (plan:85-87, :221)
T35 asserts frames and exit codes only. `UserDisconnect` (the cookie delete) is handled on the keeper thread. On `Exit(0)` (and on the 20 s timeout path), the plan doesn't say whether the keeper and the runtime are shut down and joined before the process ends. Without that, the cookie delete can be lost. app.md: Quit "stops workers".
Fixed looks like: `Exit` shuts down the keeper (drains its channel, joins it) and the runtime before it returns. T35's `DisconnectAndQuit` row and timeout row assert the planted cookie is gone. Class: half of an AC asserted.
| shape | result |
| --- | --- |
| user Disconnect (T32) | cookie gone, asserted |
| R6 `Disconnect` item (T41) | asserted |
| Disconnect and Quit, `Idle` arrives | **not asserted** |
| Disconnect and Quit, 20 s timeout | **not asserted** |
| `Quit and Keep VPN Running` | cookie must **stay**, not asserted |

### F7 — Item 2: `ProfileStore` load outcomes at start aren't classified (plan:77, :144; task §9b)
The menu is built from the start-up `ProfileStore` load. The plan doesn't list the load outcomes (file missing; loaded; parse or validation error; newer schema version) or what the menu shows for each. A corrupt `profiles.toml` silently showing `No Profiles — open Settings…` should be a stated choice. §9b names "001's `ProfileStore` read on start", and no Test table row covers it.
Fixed looks like: a closed list `outcome → profiles passed to the model → status/notice`. Each outcome not listed is treated as a load error, which gives zero Profiles plus a stated status text (e.g. `Profiles could not be read`). Add a row per outcome (through the function `main.rs` calls, since `main.rs` is excluded from coverage). Class: classification without its kinds.
| shape | result |
| --- | --- |
| file missing | unlisted |
| valid file, 3 Profiles | implied |
| TOML parse error | unlisted |
| validation error (bad server URL) | unlisted |
| newer schema version | unlisted |

### F8 — [wording] Doc fixes missing or not exact: D2, D3, R6, R1/R2, AC7 `Exited` (item 7)
Self-review item 7 says pass, but D2/D3 have no exact text, and R6, R1/R2 and the AC7 `Exited` early exit (plan:67-69, "`Idle`, `Exited` → `[Exit(0)]`") have no doc row. The orchestrator applies these edits to `docs/03-backlog/tasks/p01-mvp/009-tray-menu-with-connection-state-per-profile-connect-and-reattach.md`:

- §2, after the line `    \`Helper not running\` (socket unreachable).`, insert:
  `  - Reason texts (closed, by \`ExitReason\` kind, never from event strings): \`AuthFailed\` → \`authentication failed\`; \`CertUntrusted\` → \`server certificate not trusted\`; \`CertMismatch\` → \`server fingerprint mismatch\`; \`CookieRejected\` → \`session cookie rejected\`; \`Exited\` → \`openconnect exited\`. Notices (closed): Keychain \`Other\` / \`InvalidInput\` / \`InvalidCookie\` → \`Keychain error\`; \`Refused{OpenconnectUnavailable}\` → \`Error: openconnect unavailable\`; \`Refused{SpawnFailed}\` → \`Error: openconnect could not start\`. Unknown Profile id: \`Connecting (unknown Profile)…\` / \`Connected (unknown Profile)\` (no IP, no uptime), plus an enabled \`Disconnect\` item after the Profile items while the active id matches no Profile.`
- §2 Icon bullet: old `error (ring with a slash).` → new `error (ring with a slash). \`Helper not running\` uses the error icon; \`Disconnecting…\` uses the disconnected icon (static).`
- §6 AC7: old `waits for \`Idle\` (up to 20 s) and exits 0` → new `waits for \`Idle\` or \`Exited\` (up to 20 s) and exits 0`
- §8, after `  3. Until 012, a missing or wrong password can't be entered from the menu.`, insert:
  ```
    4. The `Reconnecting` icon is drawn and tested, but no input in 009 produces it; 010 adds it.
    5. The Agent does not check the Helper's identity (peer uid or code signature); release builds use only the production socket in the root-owned `0755` directory, and Guard 1 bounds what any peer can make the menu show.
    6. `HANDSHAKE_DEADLINE` (5 s) and `COMMAND_DEADLINE` (30 s) are chosen constants, not measured against a real gateway; a `Connect` whose Helper-side start takes longer reports `Failed` while the stream still shows the real state.
    7. A structural menu change (enablement, labels) while the menu is open replaces the `NSMenu`; what AppKit does with an open menu then is not verified (status-only changes use `set_text`).
    8. Profiles are read once at start; edits by another process are not seen until 011 calls `set_profiles`.
    9. While the Quit alert is open (modal), Helper events queue and are applied after it closes.
  ```
  (Limit 5's wording assumes F2's debug-only fix. If F2 is fixed another way, the plan fix gives the matching text.)
- After F1 is fixed, §2 Reattach bullet: append ` The tray item appears on the first Helper answer (first \`StateChanged\` or first failed attempt), or 5 s after start with status \`Starting…\` if neither has come.` (adjust the status text to whatever F1's plan fix chooses).

Class: a ruling or deviation without an exact doc site. Sites checked: §2 (menu list, status line, Icon, Reattach), §4c (D1), §6 AC7, §8.

## Non-blocking notes

- accept: G3 says "until a state event or outcome". An unrelated state event (e.g. someone's `Status` re-broadcasting `Idle`) clears `pending` while a `Connect` is in flight, so a second click can send a second `Connect`. The Helper answers `AlreadyConnected` (T18), so this is benign. The guard's wording already scopes it.
- accept: `MenuId::parse` takes whatever forms `ProfileId::parse` takes (braced, URN, unhyphenated UUID, if the uuid crate allows them). Menu ids only come from muda and the click is re-checked against the current view, so no harm.
- defer (010): a subscription that stalls mid-life (the peer keeps the socket open, sends nothing) shows a stale state forever. There is no read deadline after the first event. Worth a Known limit or a heartbeat in 010.
- Self-review items 2, 4 and 7 were marked pass but fail (F7, F4/F6, F8). Item 1 too: G1's default branch contradicts T24 (F3).
- Stale text (item 9): once ruled, the "Proposed rulings (for the plan reviewer to confirm or change)" heading should record the outcome (e.g. "Rulings (plan review r1)").

## Checklist (plan review)

| item | result |
| --- | --- |
| 1 Threat model / refusal shapes | FAIL: F2 (R8 threat missing), F3 (G1 default branch inconsistent) |
| 2 Kinds | FAIL: F1 (`Starting` view), F3 (stream outcomes), F7 (ProfileStore outcomes) |
| 3 Locks | N/A: no new lock; model mutated on main only; keeper ordering (UserConnect before the command) holds by sequence |
| 4 AC → test row | FAIL: F4 (AC10 Keychain), F6 (AC7 cookie); others mapped |
| 5 Known limits | pass after F8 (D3 text) |
| 6 Siblings | FAIL: F2 (socket override → secret path; 010 auto-reconnect sibling), F5 (`--ping-helper` under the new assert) |
| 7 Doc fixes | FAIL [wording]: F8 |
| 8 Outbound order | pass: request built and encoded before the socket opens; each reply and `ClientError` kind has an outcome |
| 9 Known traps | note only (rulings heading) |

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git log --oneline -3` | 0 |
| `git diff origin/dev...HEAD --stat` | 0 |
