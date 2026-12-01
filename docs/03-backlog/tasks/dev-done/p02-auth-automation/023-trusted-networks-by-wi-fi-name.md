---
task: 023
title: [Desktop] Trusted networks by Wi-Fi name
type: Story
priority: P2
status: Merged to dev
epic: MFA, SSO, launch at login, Trusted networks, split tunnel
parent:
depends_on: [014, 022]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F12, §Vocabulary (Trusted network); tech §4 Data; app.md _Platform code_; AGENTS.md _No personal data in logs_
adr_refs: []
fr_refs: [FR-AUTO-003]
security_sensitive: false # no guard, secret or outbound call; privacy (Location permission, SSIDs as personal data) is covered in §4c and §6
data_loss: false
estimate: 5
created: 2026-11-25
---

# 023 — [Desktop] Trusted networks by Wi-Fi name

## 1. Objective

Let the user list Wi-Fi networks where the VPN isn't needed (home, office): on those networks the
app never connects on its own, and — if the user wants — it disconnects when they join one.

## 2. Scope

- `settings.toml` (022) `schema_version` 2 with a v1 → v2 migration; new fields:
  `trusted_ssids` (list, at most 50, each 1–32 bytes UTF-8, no control characters, unique) and
  `disconnect_on_trusted` (bool, default false).
- Agent `platform/wifi`: the current SSID via CoreWLAN (`CWWiFiClient.shared().interface()?.ssid()`)
  and change events (`CWEventDelegate` SSID change, plus 014's network monitor); Location
  authorization via `CLLocationManager` (`requestWhenInUseAuthorization`), requested only when
  the user adds the first trusted network or presses `Add current network`.
- Bundle (017's `bundle.sh`): `NSLocationUsageDescription` and `NSLocationWhenInUseUsageDescription` = `OpenConnect UI reads the Wi-Fi
network name to recognise your trusted networks.`; `packaging/agent.entitlements`: `com.apple.security.personal-information.location` = true (hardened runtime).
- Settings (011): a `Trusted networks` section: list with `+` (type a name), `Add current
network`, `Remove`; checkbox `Disconnect when I join a trusted network`; when Location isn't
  authorized: `Needs Location access to see Wi-Fi names` + `Open Privacy Settings…`, and the list
  greyed (kept, not deleted).
- `ocui-core::trust`: a pure rule `on_trusted(current_ssid, settings, authorized) -> bool`
  (false when not authorized or no SSID).
- Behaviour when `on_trusted`:
  - 022's connect on launch, 010's policy and 014's wake/network resume don't start a connect
    (the policy goes to `Idle` with status `On trusted network — <ssid>`);
  - manual connects from the menu still work;
  - joining a trusted network with a Tunnel up and `disconnect_on_trusted` on → a normal user
    Disconnect (the cookie is deleted, as for any user Disconnect, 008).

## 3. Out of Scope

- Per-Profile trusted lists; trusting wired networks, BSSIDs or gateway MACs.
- Auto-connect when leaving a trusted network (no such spec item).

## 4c. Technical Requirements — Desktop

- Design reference: 011's Settings sections.
- Menus / windows: Settings section above; menu status `On trusted network — <ssid>` while the
  policy is held.
- Platform code: CoreWLAN and CoreLocation via objc2 in `platform/wifi`, behind a `WifiInfo`
  trait (fake in tests).
- Threads: CoreWLAN/CoreLocation callbacks on the main run loop are forwarded to the runtime; SSID
  reads on a worker.
- Stored data: `settings.toml` v2 (SSIDs are personal data: stored only there, mode 0600).
- Processes and IPC: none new (Disconnect through 009's path).
- OS states: Location revoked while running → the rule returns false, the Settings note appears;
  Wi-Fi off / Ethernet only → no SSID → not trusted; joining a trusted network while `Waiting` →
  the policy stops.
- Accessibility: list, buttons and checkbox labelled; the note readable.

## 5. Functional Requirements

- FR-AUTO-003 — full: Trusted networks — no auto-connect, and optionally disconnect, on listed
  SSIDs.

## 6. Acceptance Criteria

- `settings.toml` v1 → v2 migration round-trips; invalid SSIDs (empty, 33 bytes, control
  characters, duplicate, 51 entries) are refused with a field error (FR-AUTO-003).
- Location permission is requested only on the first add or `Add current network`, never at
  launch (FR-AUTO-003).
- With Location authorized and the current SSID listed: connect on launch, the policy and the wake
  resume start no connect, and the status says so; a manual connect works (FR-AUTO-003).
- Joining a listed SSID with a Tunnel up disconnects it only when `disconnect_on_trusted` is on
  (FR-AUTO-003).
- With no SSID nothing is treated as trusted; without Location authorization (denied, restricted,
  revoked) nothing is treated as trusted and the Settings note shows; the list is kept (FR-AUTO-003).
- SSIDs never appear in logs, errors or notifications other than the menu status line and Settings
  (`capture_logs()`) (FR-AUTO-003).
- The bundle's Info.plist has the `NSLocationUsageDescription` and `NSLocationWhenInUseUsageDescription` text, and `packaging/agent.entitlements` has `com.apple.security.personal-information.location` = true (FR-AUTO-003).

## 8. Edge Cases

- Two networks with the same SSID (a café named like home) → treated as trusted (Known limit 1).
- SSID with emoji or non-Latin text → stored as UTF-8 and matched exactly (case-sensitive).
- Rapid Wi-Fi switching → decisions debounce with 014's 2 s rule.
- Known limits:
  1. SSIDs can be spoofed: a network named like a trusted one stops auto-connect there (manual
     connect still works). The setting is a convenience, not a security control.
  2. Needs Location permission on macOS 14+.
  3. The trust verdict survives sleep: a wake resume is decided on the pre-sleep verdict; the reading ≈2 s after wake applies from then on (moving between networks while asleep).
  4. A Connect the policy already sent before a trusted verdict lands is not undone, nor one in flight to the Helper when the join lands (the trusted Disconnect is skipped `no_tunnel`, task 023.01 Known limit 3); the Tunnel is ended only when the join rule (023-log-plan.md D3, PF1) and `disconnect_on_trusted` say so.
  5. The first reading after start is never a join: launching with a Tunnel up on a trusted network doesn't disconnect.
  6. SSIDs match by exact bytes: no Unicode normalization (NFC ≠ NFD), case-sensitive.
  7. After granting Location from `Add current network`, the user presses it again (the first read ran before the answer).
  8. A stuck CoreWLAN read keeps one blocking-pool thread: the Reconnect policy driver and the Settings window's `Add current network` read each have at most one read in flight; a press while CoreWLAN is stuck fails at once with `Not connected to a Wi-Fi network`.
  9. The trusted Disconnect is skipped while a click is pending, a Quit waits, or the password prompt or the trust flow is open (logged `trusted_disconnect_skipped` with that reason); a Tunnel a reconnect attempt started is ended like any other, except one whose Connect was in flight to the Helper when the join landed (Known limit 4).
  10. Unverified constants: the Info.plist keys and the Location entitlement are checked by `check-bundle.sh` / plutil, but their effect only by §11 QA on a signed build; the CLAuthorizationStatus raw values 0–4 come from the SDK header.
  11. A non-empty list with Location `NotDetermined` (permission reset with `tccutil`, or a build with another signature) trusts nothing and shows no note; `+` doesn't ask (the list isn't empty); `Add current network` asks.
  12. The `String`s `trust::status_text` / `trust::row_text` return (menu status, Settings rows) and the file text `settings::encode` returns (public; its only caller is `SettingsStore::save`) are plain text; the Agent code that gets them logs neither (T17), but the type does not stop it.
  13. A failed start read counts as untrusted: with Connect on launch on, on a trusted network, a CoreWLAN read that fails or takes over 2 s at start lets the launch connect run.
  14. For 10 s after wake (`WAKE_GRACE`) a "no Wi-Fi name" read and a `NetEvent::Lost` keep the pre-sleep verdict; Wi-Fi really off after wake is seen at the read at the grace's end.
  15. A failed read keeps the previous verdict: leaving a trusted network while reads fail keeps the hold until a read succeeds.
  16. Settings rows draw a Wi-Fi name with characters outside egui's bundled font (CJK, emoji) as boxes ("tofu"); the name is stored and matched exactly, and the menu status line shows it.

## 8b. Hostile shapes

- [N/A — not security_sensitive or data_loss]. Input validation of SSIDs is in §6; privacy is
  covered by the no-logging AC.

## 9. Dependencies

- 014 (network monitor, wake resume), 022 (`settings.toml`, connect on launch; through them 010,
  011, 021).

## 9b. Interactions with merged work

- 022's `settings.toml`: v2 and its first migration; 022's tests gain rows.
- 010's policy and 014's resume get a "trusted → hold" input; their tables gain rows.
- 017's `bundle.sh`/`check-bundle.sh`: the two Info.plist keys and a check for each; 028's `sign.sh` signs the app with `agent.entitlements`, which gains the Location entitlement.
- 015's notices: none added (the hold is shown in the menu only).

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `objc2-core-wlan` and `objc2-core-location` provide the bindings.

## 11. QA Notes

- Add your home Wi-Fi as trusted (accept the Location prompt) → with Connect on launch on,
  relaunch at home → no connect, status shows the trusted network. Turn on "Disconnect when I
  join…", connect manually, toggle Wi-Fi off/on → disconnected. Deny Location → the note shows and
  auto-connect works again.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Migration v1 → v2; each invalid SSID shape refused.
- [ ] Permission requested only on first add / Add current network (fake).
- [ ] Given each (authorized, ssid, listed, disconnect_on_trusted, Tunnel state) case, then the
      launch / policy / resume / disconnect behaviour (table test of `on_trusted` + runtime).
- [ ] Manual connect on a trusted network works.
- [ ] Planted SSID absent from `capture_logs()` and notices.
- [ ] Info.plist keys checked by `check-bundle.sh`; the Location entitlement read from `agent.entitlements`.
- [ ] Core rule tested in `ocui-core`; CoreWLAN/CoreLocation behind trait fakes; UI thread:
      callbacks forwarded, reads on a worker.

## 14. Spec Reference Summaries (Pre-fetched)

- §F12: Trusted networks — don't auto-connect (or disconnect) on listed SSIDs.
- §Vocabulary: Trusted network — a Wi-Fi SSID / network on which the app auto-disconnects or
  never auto-connects.
- macOS 14+: CoreWLAN returns the SSID only to apps with Location Services authorization.
