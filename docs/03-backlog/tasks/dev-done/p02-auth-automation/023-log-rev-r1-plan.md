verdict: FAIL
mode: plan
pass_sha: ad49582

# 023 — plan review, round 1

Read: task doc, `023-log-plan.md` (ad49582), spec §Vocabulary / §F12, FR-AUTO-003 row, tech spec §4,
`general.md` → _Test checklist_, _Claims and guards_, _Guards_; `app.md` _unsafe_ / _Packaging_ lines;
`packaging/agent.entitlements`, entitlement/plist greps in `packaging/*.sh` (sibling check for D9/D10).
Plan mode: no code, tests, probes, `make` targets. Full gate not run, by policy.

## Rulings asked for

| #                                                       | ruling                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D10 entitlement                                         | **Accept.** `com.apple.security.personal-information.location` is the hardened-runtime resource-access entitlement for Location; `sign.sh:90` signs the app (so the main executable) with `agent.entitlements`, so the key reaches the signed Agent. Needs a task-doc doc fix (F6) and exact DF9 text (F6). Note: T27 reads the source file only; a `codesign -d --entitlements` row in `check-release.sh` is a possible follow-up (non-blocking). |
| D11 ADR 0009                                            | **Accept.** Same pattern as ADR 0006/0007; `app.md:189` names each module allowed `unsafe`, so DF6 + DF10 + the ADR are required. Flag `unsafe` in the PR description.                                                                                                                                                                                                                                                                             |
| D9 second plist key                                     | **Accept.** Writing both keys with the same text is harmless and covers `requestWhenInUseAuthorization`. Task doc §2/§6 AC7/§9b/§13 name one key: doc fix needed (F6).                                                                                                                                                                                                                                                                             |
| D5 NotDetermined / DF13                                 | **Accept**, with DF13's AC5 text. Missing known limit for the reachable "list non-empty + NotDetermined" state (F6, KL11).                                                                                                                                                                                                                                                                                                                         |
| 022 fix (`without_default`, `AppSettings` loses `Copy`) | **Accept.** Required, else the dangling-default clean-up wipes the list; T28 covers it.                                                                                                                                                                                                                                                                                                                                                            |

## Findings (most severe first)

### F1 — D3 join baseline: a failed read or an authorization change looks like a join and disconnects a manual Tunnel

- Plan D2 driver table: a read timeout / join error / read-in-flight yields `{ auth: last, ssid: None }`; D3: join = trusted reading whose SSID differs from the previous reading's (none → A). So on trusted `A` with a manually connected Tunnel and `disconnect_on_trusted` on, one stalled CoreWLAN read followed by a good read of `A` is "none → A" → join → Disconnect (cookie deleted). It also flips the verdict to untrusted in between (hold lifted, `TrustedNetwork{on:false}`), so a drop during that window auto-reconnects.
- D3 also says "an authorization change is never a join", but a reading taken while not `Authorized` (or with an empty list, `want_ssid` false) has `ssid: None` too, so `Denied → Authorized` on `A` is "none → A" by the stated rule. The plan names no mechanism that tells these `None`s apart, and T16 has no row for the auth clause.
- Fixed looks like: `WifiReading`/`TrustWatch` tell apart "SSID read, none" (Authorized, list non-empty, read succeeded) from "not read" (failed, not authorized, list empty). A failed read keeps the previous verdict and join baseline (warn only; at start it counts as untrusted: state as a known limit, launch connects). Join = previous _read_ SSID ≠ current, both from successful authorized reads. Test rows in T16 / T25 for every shape below.
- Class: join baseline = only a successful, authorized SSID read.

| shape                                               | result under the plan                                                    |
| --------------------------------------------------- | ------------------------------------------------------------------------ |
| A → timeout → A, Tunnel up, flag on                 | Disconnect (wrong)                                                       |
| A → read in flight (stuck) → A                      | Disconnect (wrong)                                                       |
| A(Denied) → Authorized on A                         | join by D3's rule; D3 prose says no; no test                             |
| list empty on A → add B (not A) → later read A      | `on_settings` path unspecified for a non-current add                     |
| A → `NetEvent::Lost` → `Back` on A                  | join (intended: QA §11 Wi-Fi off/on), T16 covers                         |
| A → `Wake` read returns none (Wi-Fi not yet up) → A | join → Disconnect after every wake with a Tunnel up; not in KL3, no test |

### F2 — G4 clamp is a deny-list: drops `Attempt` only, keeps every other effect of a clamped step

- Plan G4 / D1: "`Attempt` effects dropped; `RememberCancel` kept". The allow-list column says `Idle` (state) but effects pass unless they are `Attempt`. `general.md` _Guards_ rule 5: the allow-list names what passes; an unknown or other variant is refused. A clamped step that would have gone to `GaveUp{AuthFailed}` (P13) keeps whatever effects that row emits (e.g. a password-prompt or notice effect), and a future `Effect` variant passes silently. T12 asserts only "no `Attempt`".
- Fixed looks like: the clamp keeps effects through an exhaustive `match` (no `_`) over a closed list (e.g. `CancelAttempt`, `RememberCancel`, the log/view effects the plan names); every other variant is dropped; T12 asserts effects ⊆ that list, with an effect built in the test where possible.
- Class: guard default branch refuses.

| shape                                             | result                                       |
| ------------------------------------------------- | -------------------------------------------- |
| `Attempting` + `Exited{AuthFailed}` while trusted | non-`Attempt` effects of the GaveUp row kept |
| `Waiting` + `Tick`                                | `Attempt` dropped (ok)                       |
| `Offline` + `NetworkBack`                         | `Attempt` dropped (ok)                       |
| step emitting a notice/prompt effect              | kept (not listed)                            |
| new `Effect` variant                              | kept; compiles                               |

### F3 — G6 SSID privacy allow-list enforced by a grep over source

- Plan G6: "the only `as_str()` callers outside `trust`/codec: checked by `grep` in self-review". `general.md` _Guards_ rule 2: never a grep over source. `Ssid::as_str()` is public, so any agent code can log the text; T17 covers only the listed paths.
- Fixed looks like: `Ssid::as_str` `pub(crate)` in `ocui-core` (compiler-enforced allow-list: codec, `ui_model::text::trusted_status`, the `TrustedView` row builder); the agent only builds `Ssid` via `parse`; a known limit that the view's rendered `String`s (menu status, Settings rows) are plain text the agent could log, covered for the listed paths by T17. State the allow-list as that closed module list.
- Class: privacy guard by construction (No personal data in logs).

| shape                                        | result                             |
| -------------------------------------------- | ---------------------------------- |
| `info!(ssid = s.as_str())` in `crates/agent` | compiles; only a grep would see it |
| `format!("{}", s.as_str())` into an error    | same                               |
| `Debug` of `Ssid`/`TrustReport`              | redacted (ok, T17)                 |
| `Display` of `Ssid`                          | absent (ok)                        |
| view `String` logged                         | not covered; needs known limit     |

### F4 — Launch rule `WaitingTrust` underspecified; can regress 022 Connect on launch

- `launch`: `WaitingTrust { deadline }` → `Skip(TrustLate)` at the deadline, but the deadline value is not given, nor its relation to `WIFI_READ_TIMEOUT` (2 s; a failed start read already reports untrusted within ≈2 s). With an empty list nothing says `trust` starts `Some(false)`: a user with no trusted networks can get `Skip(TrustLate)` (no connect on launch) if the start report is late, against 022's AC.
- Also unstated: a failed start read reports untrusted → launch connects on a trusted network (needs a known limit).
- Fixed looks like: name the deadline (> `WIFI_READ_TIMEOUT`, e.g. 2 s + margin, one constant); `LaunchRule::new` sets `trust = Some(false)` when the list is empty (or the rule says why not); T10 rows for empty list (no wait), deadline exactly, failed start read; known limit for the failed-start-read case.

| shape                                       | result                                  |
| ------------------------------------------- | --------------------------------------- |
| empty list, start report late               | `Skip(TrustLate)` possible (regression) |
| list non-empty, start read times out at 2 s | depends on unstated deadline            |
| report at deadline − 1 ms / + 1 ms          | no row                                  |
| `on_trust` before `new`                     | T10 (ok)                                |
| failed start read on trusted SSID           | connects; no known limit                |

### F5 — Test table gaps (check 4)

- `CurrentSsid(Err(NotAuthorized | NoSsid | Failed))` → texts, and `CurrentSsid(Ok(s))` duplicate / at 50 → refusal: no row (T31 covers typed `Add` only).
- T36 (D4): no row for Tunnel `Connecting` / `Reconnecting` / `Disconnecting` (AC4 "with a Tunnel up", KL4); the `trusted_disconnect_skipped` log `reason` values (`no_tunnel`, `not_enabled`) are not asserted (P5 expects them).
- T6 codec: v2 file missing `trusted_ssids` / `disconnect_on_trusted` (outcome not stated anywhere) and an unknown key in a v2 file: no row; state the outcome per kind (check 2).
- F1's and F4's shapes need rows (T16, T25, T10).

### F6 — Doc fixes not exact / sites missing (check 7)

Normal part (needs text only the implementer can write from the source): DF2, DF11 ("each gains the task 023 rows above") and DF14 give no exact old → new text; write it.
`[wording]` parts, exact replacements:

- Task doc §2 (line "- Bundle (017's `bundle.sh`): `NSLocationUsageDescription` = …"): old `- Bundle (017's `bundle.sh`): `NSLocationUsageDescription`=`OpenConnect UI reads the Wi-Fi`→ new`- Bundle (017's `bundle.sh`): `NSLocationUsageDescription` and `NSLocationWhenInUseUsageDescription` = `OpenConnect UI reads the Wi-Fi`, and after `…your trusted networks.`` add `; `packaging/agent.entitlements`: `com.apple.security.personal-information.location` = true (hardened runtime).`
- Task doc §6 AC7: old `- The bundle's Info.plist has the `NSLocationUsageDescription` text (FR-AUTO-003).` → new `- The bundle's Info.plist has the `NSLocationUsageDescription`and`NSLocationWhenInUseUsageDescription`text, and`packaging/agent.entitlements`has`com.apple.security.personal-information.location` = true (FR-AUTO-003).`
- Task doc §9b: old `- 017's `bundle.sh`/`check-bundle.sh`: the Info.plist key and a check for it.` → new `- 017's `bundle.sh`/`check-bundle.sh`: the two Info.plist keys and a check for each; 028's `sign.sh`signs the app with`agent.entitlements`, which gains the Location entitlement.`
- Task doc §13: old `- [ ] Info.plist key checked by `check-bundle.sh`.` → new `- [ ] Info.plist keys checked by `check-bundle.sh`; the Location entitlement read from `agent.entitlements`.`
- DF9 `packaging/agent.entitlements`: old lines 3–6 → new: comment `Entitlements of the agent binary under the hardened runtime (make sign); each one has a comment saying why (app.md → Security).` and `<dict>` with `<!-- Location (task 023): macOS 14+ gives CoreWLAN the Wi-Fi name only to an app with Location access; under the hardened runtime that needs this entitlement. -->` `<key>com.apple.security.personal-information.location</key><true/>` `</dict>`.
- DF8 `packaging/check-bundle.sh` Items: add `#   NSLocationUsageDescription and NSLocationWhenInUseUsageDescription are each the string "OpenConnect UI reads the Wi-Fi network name to recognise your trusted networks." (task 023).`
- Plan KL8: old `8. (new) A stuck CoreWLAN read keeps one blocking-pool thread; at most one read is in flight.` → new `8. (new) A stuck CoreWLAN read keeps a blocking-pool thread: the driver has at most one read in flight; each `Add current network` press while CoreWLAN is stuck holds one more until it returns.` (sibling the plan's "one in flight" limit misses: the controller's `ReadCurrentSsid` read; sharing the in-flight flag is the alternative).
- Plan + DF13 new KL11: `11. (new) A non-empty list with Location `NotDetermined`(permission reset with`tccutil`, or a build with another signature) trusts nothing and shows no note; `+`doesn't ask (the list isn't empty);`Add current network` asks.`
- Plan D10 stale text: old `Plan review: accept or drop.` → new `Plan review r1: accepted.`
- Self-review item 7 marked pass; it missed the task-doc sites above. Item 1 marked pass; G4 (F2) and G6 (F3) fail rule 5 / rule 2.

## Checklist

| item                            | result                                                              |
| ------------------------------- | ------------------------------------------------------------------- |
| 1 threat model / refusal shapes | FAIL — F2, F3                                                       |
| 2 kinds                         | FAIL — F1 (reading kinds), F4, F5 codec missing-key kinds           |
| 3 locks                         | N/A — no lock; one `settings-worker` queue (by construction, 022)   |
| 4 AC → test row                 | FAIL — F5                                                           |
| 5 known limits                  | FAIL — KL11, failed-start-read (F4), wake-none join (F1)            |
| 6 siblings                      | FAIL — controller `ReadCurrentSsid` for KL8 (F6)                    |
| 7 doc fixes                     | FAIL — F6                                                           |
| 8 outbound order                | N/A — no outbound call or job; Disconnect is 009's existing command |
| 9 stale text                    | wording — D10 "accept or drop" (F6)                                 |

## Non-blocking notes

- accept: `needs_note()` also disables `Remove` (task §2 only says greyed); the user can't delete SSIDs while Denied — fine for V1, say so in §4c via DF13 if kept.
- accept: an SSID CoreWLAN returns that fails `Ssid::parse` reads as "no SSID", and `Add current network` then says `Not connected to a Wi-Fi network`; fail-closed, text slightly misleading.
- defer (p03 release task): `check-release.sh` asserts the signed Agent's entitlements (`codesign -d --entitlements`) include the Location key.
- accept: the driver awaits each read inline (≤ 2 s per trigger); queued `DriverMsg`s wait behind it; the in-flight flag stops repeats.

## Commands run

| command                                               | exit |
| ----------------------------------------------------- | ---- |
| `git fetch origin`                                    | 0    |
| `git log --oneline -1 ad49582`                        | 0    |
| `git status --short`                                  | 0    |
| `grep -n … packaging/*.sh` (entitlement / plist keys) | 0    |
