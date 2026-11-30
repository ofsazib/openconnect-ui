verdict: FAIL
mode: plan
pass_sha: aeeae54f0b77b199e63a00b4e3d02d2b9449b54c

# 024 — plan review, round 1

Reviewed: `024-log-plan.md` at aeeae54, task doc in full, FR-AUTO-004, interface spec §F15,
`general.md` → _Claims and guards_, app.md _Stack_ / ADR rule, ADR README. The plan's claims about
`global-hotkey` 0.10.0 and winit 0.30.13 were checked against the crate sources in the local cargo
registry (third-party code; no project source was read). No tests, probes or `make` targets (plan mode).

## Rulings asked for

| item                                                         | ruling                                                | reason                                                                                                                                                                                                                                                                                                                                                         |
| ------------------------------------------------------------ | ----------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D2a closed `RESERVED` list, `Used by macOS — choose another` | **accepted**                                          | §11's "⌘Q-like combos → refused" and §2's shape rule disagree; a closed list stated as Known limit 8 settles it without an open "like" set. global-hotkey 0.10.0 registers with `kEventHotKeyExclusive` (macos/mod.rs ~l.118), so a registered ⌘C/⌘V/⌘Q really would be taken from every app: the refusal is warranted. Non-blocking note N1 on list contents. |
| D2b `with_default_menu(false)`                               | **accepted**                                          | Checked winit 0.30.13 `platform_impl/macos/menu.rs`: the default menu holds only `hide:` (⌘H), Hide Others (⌥⌘H), `terminate:` (⌘Q) and no Edit menu, so egui copy/paste is unaffected. It also removes the existing ⌘Q path that quits without the Quit question. The test for it is F2.                                                                      |
| DF1                                                          | accepted as written                                   |                                                                                                                                                                                                                                                                                                                                                                |
| DF2                                                          | accepted, with the ⌘Q-while-recording QA line from F2 |                                                                                                                                                                                                                                                                                                                                                                |
| DF3                                                          | accepted as written                                   |                                                                                                                                                                                                                                                                                                                                                                |
| DF4                                                          | accepted, after F5 rewords Known limits 2 and 4       |                                                                                                                                                                                                                                                                                                                                                                |
| D11 / DF8 ADR 0011                                           | accepted                                              | app.md l.4–5: "a new library … needs an ADR". Use the README format (Status, Date, Context, Decision, Consequences) and give a revisit trigger (e.g. the crate drops Carbon, or Apple removes `RegisterEventHotKey`).                                                                                                                                          |

Checked true: D1's 77 keys all have a Carbon scancode in global-hotkey's `key_to_scancode`; media
keys go through `CGEventTapCreate` (D1's reason holds); the error enum is `#[non_exhaustive]` with
`OsError`, `HotKeyParseError`, `FailedToRegister`, `FailedToUnRegister`, `AlreadyRegistered`,
`FailedToWatchMediaKeyEvent`; licence `Apache-2.0 OR MIT`.

## Checklist

| #   | item                            | result                                                                                                                                         |
| --- | ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Threat model and refusal shapes | FAIL: F3 (G5 has no test of its refusing default); F4 (disabled Record/Clear refused only in the view). §8b N/A holds (not security_sensitive) |
| 2   | Kinds                           | FAIL: F1 (code dialog during `AwaitingOtp`: P5 and G6 contradict)                                                                              |
| 3   | Locks                           | N/A: no lock added; the main thread plus the existing settings-worker queue                                                                    |
| 4   | AC → test row                   | FAIL: F2 (T30 cannot be built as written and does not test D2b); otherwise every AC, §8, §9b, §13 and §4c line has a row                       |
| 5   | Known limits                    | FAIL (wording): F5                                                                                                                             |
| 6   | Siblings                        | pass (settings writers, connect starters, exit paths listed)                                                                                   |
| 7   | Doc fixes                       | FAIL (wording): F6 (§2 toggle rule has no doc-fix row)                                                                                         |
| 8   | Outbound order                  | N/A: no network call or job; the OS probe runs before the file write (T22)                                                                     |
| 9   | Stale text                      | wording: F7                                                                                                                                    |

Self-review rows 1, 2, 4, 5 and 7 are marked pass but fail (F1–F6).

## Findings (most severe first)

### F1 — P5 and G6 disagree on a press while the code dialog is open (`AwaitingOtp`)

`024-log-plan.md` l.201 (P5) expects `Disconnect(a)` for a press during `AwaitingOtp` with the code
dialog open. G6 (l.154) and T11 (l.170) say that while a prompt is open (`frozen_by` = `PromptOpen`)
`on_click` returns `[]`, so `on_hotkey` gives `[]` and logs `hotkey_skipped`. The plan does not say
whether the code dialog counts as `PromptOpen`. T11 tests `PromptOpen` only with an Idle Tunnel, and
T10 is the pure rule, which never reaches `on_click`. So nothing decides the case. §2 says
"awaiting a code → user Disconnect".
Fixed looks like: the plan states which `frozen_by` kind (if any) the code dialog sets, and so
whether the press disconnects or is skipped. If skipped, it adds a known limit and a §2 doc fix
("…except while the code dialog is open"). T11 gets a row `AwaitingOtp(a)` + code dialog open →
the stated effect.
Class: a classification kind the rule table and the menu path both decide, but differently.

| shape                                     | result                                              |
| ----------------------------------------- | --------------------------------------------------- |
| AwaitingOtp + code dialog open            | undecided (P5: Disconnect; G6: `[]`)                |
| AwaitingOtp, dialog dismissed             | T10/T11 cover Disconnect only via the rule          |
| Connecting + password prompt (012) open   | T11 tests PromptOpen only with Idle                 |
| SSO sign-in + browser prompt (020)        | row 2 CancelSignIn; frozen state not stated         |
| Policy Attempting + trust flow (013) open | row 3 CancelReconnect vs TrustBusy `[]`: not stated |

### F2 — T30 cannot be built as written and does not prove D2b

T30 (l.189) is in `tests/build_config.rs` (an integration test) and reads a
`pub(crate) const DEFAULT_MENU`. An integration test cannot see `pub(crate)` items. Asserting
that a const is `false` does not show that `event_loop` passes it to `with_default_menu`. P14
(l.210) claims "⌘Q while recording reaches the recorder → Reserved" through T1 + T30, but no test
can show AppKit's key-equivalent routing.
Fixed looks like: either a `#[cfg(test)]` unit test in `platform/macos.rs`, or a `syn` parse of
`platform/macos.rs` (the language's own parser, not a regex) that asserts the builder chain calls
`with_default_menu(false)` (or `DEFAULT_MENU` with its value `false`). Plus a known limit and a QA
line for what remains. Add to DF2's new §11 text: `While recording, press ⌘Q → "Used by macOS — choose another", the Agent keeps running.`
Add this known limit: `9. That ⌘Q, ⌘H and ⌥⌘H reach the recorder (no default app menu) is checked by the §11 QA only; the automated test checks the event-loop setting.`
Class: a test row whose assertion cannot fail when the behaviour breaks.

| shape                                                     | result                          |
| --------------------------------------------------------- | ------------------------------- |
| const `false` but `event_loop` passes `true`              | T30 still passes                |
| const `false` but builder never calls `with_default_menu` | T30 still passes                |
| `pub(crate)` read from `tests/*.rs`                       | does not compile                |
| ⌘H while recording                                        | covered only by QA (not stated) |
| ⌥⌘H while recording                                       | covered only by QA (not stated) |

### F3 — G5 (platform error map) has no test of its refusing default

G5 (l.153) is "read by review" because the platform is outside coverage. But T26 already
unit-tests `is_press` in the same `platform/hotkey.rs`. The crate's `Error` variants can be built
from outside the crate (`#[non_exhaustive]` is on the enum, not on the variants). So a pure
`map_error(&global_hotkey::Error) -> HotkeyError` can be tested. general.md _Guards_ rule 3 asks
for a test that an unlisted construct is refused.
Fixed looks like: a new T row `platform::hotkey::tests::error_map`. `AlreadyRegistered(hk)` →
`Unavailable`; `FailedToRegister(String::new())` → `Unavailable`; `OsError(io::Error::other(""))`
from manager start → `ManagerFailed`; `FailedToUnRegister(hk)`, `FailedToWatchMediaKeyEvent`,
`HotKeyParseError(..)` → `Unavailable` (the default arm). The plan also states what
`Hotkeys::unregister` does when the crate returns `FailedToUnRegister`: log it, and still mark
the slot empty or keep it.
Class: a guard whose default branch is untested because its home module is "platform".

| shape                               | result                     |
| ----------------------------------- | -------------------------- |
| `FailedToUnRegister`                | no row; mapping not stated |
| `FailedToWatchMediaKeyEvent`        | no row (default arm)       |
| `HotKeyParseError`                  | no row (default arm)       |
| `OsError` outside `new()`           | no row                     |
| unregister failure in `sync_hotkey` | outcome not stated         |

### F4 — disabled Record / Clear are refused only in the view (Deny by default)

DF13 / the plan's filter rows let `Hotkey(_)` through busy and read-only. T19 (l.178) asserts that
Record and Clear are _disabled_ (view flags) when read-only, without a snapshot or with a job in
flight. It does not assert that the `Hotkey(Record)` / `Hotkey(Clear)` messages are refused in
the model in those states. AGENTS.md _Deny by default_: a screen action is refused in its
handler, not only in the UI. The worker's `ReadOnly` (T29) covers the file but not the
in-flight and no-snapshot states.
Fixed looks like: T19 also asserts, for each of the read-only, no-snapshot and job-in-flight
states, that `update(Hotkey(Clear))` → `[]` and that `update(Hotkey(Record))` → not recording
and `[]`. Also that `Tried(s, Ok)` while read-only → no `App(SetHotkey)`.
Class: an action gated by `*_enabled` view flags only.

| shape                                                          | result              |
| -------------------------------------------------------------- | ------------------- |
| Clear, read-only                                               | view-only assertion |
| Clear, job in flight                                           | view-only assertion |
| Record, no snapshot                                            | view-only assertion |
| Tried(s, Ok) after the snapshot turned read-only mid-recording | not stated          |
| Clear with nothing stored                                      | view-only assertion |

### F5 — [wording] Known limits 2 and 4 state unverified OS behaviour as fact

`024-log-plan.md` l.234–236, Known limit 2: old `A shortcut another app reads by other means (an event tap, app menus), and system shortcuts outside RESERVED, are accepted. Both then fire.`
→ new `A shortcut another app reads by other means (an event tap, app menus), and system shortcuts outside RESERVED, are accepted; which of the two then receives the key is decided by macOS and is not tested.`
l.240–242, Known limit 4: old `The registered Carbon hotkey takes the combination first, so the hint never fires on its own while the shortcut is registered.`
→ new `Whether the registered Carbon hotkey or the open menu's key equivalent receives the combination first is macOS behaviour and is not tested.`
(DF4 copies these to §8, so it copies the new text.)

### F6 — [wording] §2's toggle rule changes with no doc-fix row

D6 adds an order (sign-in before policy, policy before Tunnel), `Offline`, `Suspended`,
`Disconnecting`, Helper link `Starting`/`Down`, and Disconnect of any Profile. D7/G6 add "a frozen
menu → nothing". Task doc §2 still has the five-line unordered list. Add DF20:
`docs/03-backlog/tasks/p02-auth-automation/024-global-hotkey-to-toggle-the-default-profile.md` §2, old:

```
- `ocui-core::hotkey`: the pure toggle rule (Tunnel state, policy state, default set) →
  action:
  - no Default Profile → nothing; menu status note `No default Profile` for 5 s;
  - idle / exited / gave up → user connect of the Default Profile (009's path);
  - connecting / connected / awaiting a code → user Disconnect;
  - policy waiting/attempting → cancel the policy (as `Cancel reconnect`);
  - signing in (020) → cancel sign-in.
```

new:

```
- `ocui-core::hotkey`: the pure toggle rule (Tunnel state, policy state, default set) →
  action; rows are checked in this order, first match wins:
  1. no Default Profile → nothing; menu status note `No default Profile` for 5 s;
  2. signing in (020) → cancel sign-in;
  3. policy waiting, offline or attempting → cancel the policy (as `Cancel reconnect`);
  4. Helper link starting or down → nothing;
  5. connecting / awaiting a code / connected, of any Profile → user Disconnect of that Tunnel;
  6. disconnecting → nothing;
  7. idle / exited / suspended (policy none, suspended or gave up) → user connect of the
     Default Profile (009's path).
  The action runs as the matching menu click: while the menu is frozen (a click pending, a
  prompt or the trust flow open, Quit waiting) the press does nothing.
```

(adjust row 5 / the last sentence to F1's outcome).

### F7 — [wording] D2 still marked proposed

`024-log-plan.md` l.16: old `**Proposed; to be confirmed.**` → new `**Ruled in plan review r1: (a) and (b) accepted.**`. Drop the
two "If plan review rejects …" sentences at the end of the D2 cell. Self-review row 9 (l.316):
old `D2 is the only item marked "proposed; to be confirmed", for plan review, as in 023's D-table;`
→ new `D2 ruled in plan review r1;`.

## Non-blocking notes

- N1 accept: `RESERVED` is a closed list and Known limit 8 says so. Consider also `cmd+Comma`
  (Settings in every app) and `cmd+Backquote` (next window, all apps), which are in D1's key list.
  An exclusive registration would take them from every app, as with the listed ones. Product
  choice; not required.
- N2 accept: `RESERVED` is part of the `Shortcut` invariant (G1), so a later build that adds an
  entry makes an existing `settings.toml` holding it `InvalidHotkey` → read-only (P10's path).
  Worth one sentence in Known limit 7 or 8.
- N3 accept: D1's `Delete` is the forward-delete key (W3C `Delete`, Carbon 0x75). The key labelled
  delete on Mac keyboards is `Backspace`, which is refused. `words()` should say `Forward Delete`,
  or the plan states it.
- N4 accept: D3 and Known limit 5 say "while the recorder is open"; D5 says "while recording". Use
  "while recording" in both.

## Commands run

| command                                                                                                                | exit |
| ---------------------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                                     | 0    |
| `git rev-parse HEAD aeeae54`                                                                                           | 0    |
| `grep`/`sed` over task doc, plan, requirements, spec, general.md, app.md, ADR README                                   | 0    |
| `grep`/`sed` over `~/.cargo/registry/.../global-hotkey-0.10.0/src` and `winit-0.30.13/src/platform*/macos` (read-only) | 0    |
