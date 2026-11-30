# 027 — plan review, round 1

verdict: FAIL
mode: plan
pass_sha: 68a1c73
reviewed_head: 20054b6 (68a1c73..20054b6 touches only 027-log-orch.md and 027-log-usage.md; 027-log-plan.md unchanged)
run: quick (no tests, probes, make targets or source reads: plan mode)

Read: task doc (full), 027-log-plan.md (full), 027-log-orch.md, spec §F14 (requirements-v1 l.79),
tech spec §4, architecture.md _Data_ and layout, requirements row FR-STAT-001, general.md _Claims and
guards_, reviewer-rare _Plan review_ / _Process findings_.

## Checklist

| item                              | result                                                                                                                 |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | pass — G1–G5 each have threat line, invariant, allow-list, default branch, unknown-construct test                      |
| 2 Kinds                           | FAIL — F1 (teardown in progress + `Exited`)                                                                            |
| 3 Locks                           | N/A — no lock: tracker main-thread only, one worker thread / one channel (T49)                                         |
| 4 AC → test row                   | FAIL — F2 (user-step sites other than the menu's Connect have no controller-level row)                                 |
| 5 Known limits                    | FAIL — F3 (exit paths other than `Effect::Exit`)                                                                       |
| 6 Siblings                        | FAIL — F2, F3                                                                                                          |
| 7 Doc fixes                       | FAIL (wording) — F4, F5, F6; DF2, DF3, DF4 checked right (below)                                                       |
| 8 Outbound order                  | N/A — no outbound call or job                                                                                          |
| 9 Known traps                     | pass — no stale text found; T09 numbers checked by hand (999 950 → 1.0 MB, u64::MAX → 18446744073.7 GB, 1050 → 1.1 KB) |

Self-review rows 2, 4, 5, 6 marked pass fail here (F1–F3).

## Orchestrator doc fixes DF2–DF4, DF8b

| row              | judgement                                                                                                                                   |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| DF2 (§10 :114)   | right: macOS `getifaddrs` AF_LINK `ifa_data` is `struct if_data` (u_int32_t `ifi_ibytes`/`ifi_obytes`); line ref exact                      |
| DF3 (§2 :32-33)  | right; line ref exact                                                                                                                       |
| DF4 (§8 :88-92)  | right; text is by reference to plan Known limits 4–14 — copy them verbatim as items 4–14 under §8 _Known limits_ (plus any limit F1/F3 add) |
| DF8b (§2 :41-42) | wrong label — F6                                                                                                                            |

## Findings (most severe first)

### F1 — Tracker: an `Exited` (or `Connecting`) during a teardown the Agent started is classed as a drop

- Plan tracker table rows `Open, Closing + Exited{was_connected: true} → AwaitDecision`,
  `Open, Closing + Exited{false} → Write(Dropped)` (T34), while `Closing + Connecting / Connected
→ Disconnected`. `Closing` is entered by `Disconnecting` from three causes: a user Disconnect,
  a sleep (014) and Disconnect-and-Quit; the tracker does not record which (`User(Disconnect)`
  in `Open` "changes nothing").
- architecture.md layout: the Helper's machine is `Running → Stopping → Exited/Idle/Suspended`, so
  `Stopping → Exited` is a listed transition. A user Disconnect whose openconnect exits non-zero
  would be recorded `Dropped` (or `Reconnected` if the policy runs), contradicting AC3/§4c
  (user disconnect → `Disconnected`); a sleep teardown ending `Exited` would be `Dropped`/
  `Reconnected` instead of §4c's `Suspended`. The plan never says when `Stopping → Exited` happens.
- Fixed looks like: the plan states (citing the Helper tunnel machine) when `Exited` follows
  `Disconnecting`; the tracker keeps the teardown's cause (`Closing(cause: User | Suspend | Quit)`,
  fed by `user_step(Disconnect)` / the sleep path), and `Closing + Exited{any}` /
  `Closing + Connecting` / `Closing + Connected` end with that cause's kind (`Disconnected`,
  `Suspended`); T20/T34 rows per cause; or a Known limit if a case is kept as `Dropped`.
- Class: kinds of "session end" the classification must cover — every (teardown cause × terminal
  state) pair.

| shape                                                        | plan result                                                                    |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------ |
| user Disconnect → `Disconnecting` → `Exited{true}`           | `AwaitDecision` → `Dropped`/`Reconnected` (should be `Disconnected`)           |
| user Disconnect → `Disconnecting` → `Exited{false}`          | `Dropped` (T34 asserts it)                                                     |
| sleep → `Disconnecting` → `Exited{true}`                     | `AwaitDecision` → `RunPending` → `Reconnected` on wake (should be `Suspended`) |
| sleep → `Disconnecting` → (Lagged) `Connecting` on wake      | `Disconnected` (should be `Suspended`)                                         |
| Disconnect-and-Quit → `Disconnecting` → `Exited` before Quit | `AwaitDecision` → Quit → `Dropped`                                             |
| user Disconnect → `Disconnecting` → `Idle`                   | `Disconnected` (right)                                                         |

### F2 — D1's ordering rests on "`DriverMsg::UserConnect | UserDisconnect | Cancel` are built nowhere else", with no mechanism and only one of its call sites tested

- Plan _Agent_ `ui/controller.rs` bullet and D1: the `Dropped`-after-user-step result depends on every
  user step reaching the tracker through `user_step`. The four sites (`prompt_connect`,
  `run`'s `Effect::Connect` — menu, trust flow `TrustEffect::Connect`, SSO Connect —,
  `Effect::Disconnect`, `Effect::CancelReconnect`) are kept by convention and a grep in the
  self-review (general.md _Guards_ rules 1–2: by construction or a parsed check, never a grep).
  A later call site building `DriverMsg::UserConnect` directly silently turns the domain's case
  back into `Reconnected`. Through the app only the menu Connect is tested (T60b); T39 feeds
  `User(_)` straight into the tracker.
- Fixed looks like: by construction — the controller holds the driver sender only inside a small
  type whose user-step method takes `&mut Tracker` (raw sender private to that module), or
  `DriverMsg`'s user variants built only by that method; plus T60b as a table over each site:
  menu Connect, prompt Connect (password prompt), trust-flow Connect, SSO Profile Connect, menu
  Disconnect, `Cancel reconnect` (menu), Disconnect-and-Quit → dropped session `Dropped`.
- Class: siblings of a by-construction ordering claim (every producer of the same driver message).

| shape                                                      | plan coverage               |
| ---------------------------------------------------------- | --------------------------- |
| menu Connect same Profile while `Waiting`                  | T60b                        |
| password-prompt Connect (`prompt_connect`)                 | none through the controller |
| trust-flow `TrustEffect::Connect`                          | none                        |
| SSO Profile Connect (020)                                  | none                        |
| menu Disconnect / `Cancel reconnect` while `Waiting`       | T39 (tracker only)          |
| a new call site building `DriverMsg::UserConnect` directly | nothing refuses it          |

### F3 — `AgentQuit` written only on `Effect::Exit`; other Agent exit paths not listed

- Plan: `Effect::Exit → tracker.on_quit` and `shutdown` joins the worker. Known limit 7 covers
  "crash or kill" only. The Agent runs as a login item (SMAppService), so at logout/restart/
  shutdown launchd sends SIGTERM / AppKit terminates the app — a normal quit, not a crash. §2:
  "on Agent quit for an open session, marked `AgentQuit`".
- Fixed looks like: the Siblings table lists every exit path (menu Quit variants, Disconnect-and-
  Quit, Quit and Keep VPN Running, app terminate at logout/shutdown, SIGTERM, any Helper-version
  or fatal-error exit) and says whether `on_quit` + worker drain runs on each; each one either has
  a test row or a Known limit in the plan and DF4.
- Class: siblings with the same effect (Agent process ends with a session open).

| shape                                        | plan coverage |
| -------------------------------------------- | ------------- |
| menu Quit (`Effect::Exit`)                   | T27, T60      |
| Quit and Keep VPN Running                    | KL6           |
| SIGTERM from launchd at logout               | not listed    |
| AppKit terminate (system shutdown / restart) | not listed    |
| fatal-error / Helper-mismatch exit           | not listed    |

### F4 — [wording] AC5 says Clear History "empties the file"; with D4 the header stays

- `docs/03-backlog/tasks/p02-auth-automation/027-live-traffic-counters-and-connection-history.md:77`
  (AC5): old `` `Clear History` (after confirm) empties the file (FR-STAT-001). `` → new
  `` `Clear History` (after confirm) removes every record from the file (only its `{"version":1}` header line stays) (FR-STAT-001). ``
- Also §2 `:38` old `one JSON object per line, append-only;` → new
  `one JSON object per line (a first `{"version":1}` header line, then one session per line), append-only;`
- Add both as Doc fix rows (orchestrator's).

### F5 — [wording] §4c (the full window spec) lacks the new Settings UI D5/D7 add

- Task doc `:52` §4c old `- Menus / windows: the counter line; the History tab with its table and button.` → new
  ``- Menus / windows: the counter line; the Settings window gains a tab bar `Profiles` (everything it shows today) / `History`; the History tab: the table (columns and texts as D7 of 027-log-plan.md), `Clear History`, its confirm (`Clear all <n> sessions? This can't be undone.`, buttons `Clear History` / `Cancel`; Return and Escape cancel) and the notes `No sessions yet` / `History could not be read`.``
- Add as a Doc fix row (orchestrator's).

### F6 — [wording] DF8b's fallback headers differ from the AccessKit labels T58 asserts

- Plan DF8b new `In, Out` vs plan `ui/settings_view.rs` bullet / T58 labels `Received` / `Sent`:
  VoiceOver would read a name that isn't the visible text. DF8b new → `` `Received, Sent` (headers; the menu line keeps the arrows: AppKit draws it) ``.

### F7 — [process] orch-log decision "security pass: no — … no guard added" is wrong: the plan adds G1–G5

- `027-log-orch.md` _Decisions_ 2026-11-27 01:55 row: the plan's Guards table adds five guards
  (record schema, interface selection, file open, stale reading, Settings filters); the brief's
  trigger "adds or changes a guard" holds. Orchestrator re-decides the security pass and
  records it (new _Decisions_ row).

## Notes (non-blocking)

- accept: DF4 by reference is acceptable as long as the text is copied verbatim.
- accept: D4 "missing header → `skipped = 1`": T43 should also assert whether a record on line 1 is
  read (plan text says "records read"); the implementer states it in the round log.
- accept: `Closing + Quit → AgentQuit` (Disconnect-and-Quit) matches §2's wording; F1's cause field
  may change it — decide in the plan fix.

## Commands run

| command                                  | exit |
| ---------------------------------------- | ---- |
| git fetch origin                         | 0    |
| git log --oneline -3 origin/dev          | 0    |
| git diff 68a1c73 HEAD --stat             | 0    |
| git log --oneline -1; git status --short | 0    |
