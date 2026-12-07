# 045 — review r1 (plan)

verdict: FAIL
mode: plan
pass_sha: c879eb8bf93e3eb5c4e02a968bc36bc6912ee322

Reviewed: `045-log-plan.md` at c879eb8b (unchanged at HEAD ddceb8e5), the task doc, spec A3, A5,
§F1, §Non-functional, NFR-UX-002, ADR 0004 / 0017, `general.md` → _Claims and guards_, the 043 plan
(T20, item table row 1) for the labels 043 shipped, and the three canvas artboards. Plan mode: no
code, tests, probes or `make`; full gate not run, by policy.

## Checklist

| item                            | result                                                                                                                                                           |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model / refusal shapes | N/A — no guard added or changed; §8b N/A holds (look only); the no-secret rule holds by construction (`SecretRow::InKeychain` unit variant) and has render tests |
| 2 Kinds                         | pass — `TextRole`, `Surface`, `TypeScale::ALL`, `card_tint` over `IconKind` (exhaustive), `Dot` closed                                                           |
| 3 Locks                         | N/A — no lock, UI thread only                                                                                                                                    |
| 4 AC → test rows                | FAIL — F1 (AC6 popover label list drops 043's card-switch label), F2 (final run selects no agent tests)                                                          |
| 5 Known limits                  | FAIL — F4                                                                                                                                                        |
| 6 Siblings                      | pass — prompt, OTP, trust, uninstall, helper row, Trusted, History, sheets, 7 toggles listed                                                                     |
| 7 Doc fixes                     | FAIL — F3 [wording], F5                                                                                                                                          |
| 8 Outbound order                | N/A — no outbound call or job                                                                                                                                    |
| 9 Known traps                   | see F2                                                                                                                                                           |

Self-review items 4, 5 and 7 are marked pass but fail (F1, F2, F4, F3, F5).

## Clarifications Q1–Q9: ruling per default

| #                            | stands?                   | ruling / reason                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ---------------------------- | ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Q1 font                      | stands, with F5           | §2 allows a bundled font when the licence allows it and it is in THIRD-PARTY.md; OFL-1.1 allows it; ADR 0004 rejects the system font, so the fallback is egui's default face (§2's "else the system font" needs the F3 reword). F5: ship the full OFL text, check there is no Reserved Font Name                                                                                                                                                                                                                                                                                                                                                               |
| Q2 Edit                      | stands                    | §2 names an Edit button; moving focus adds no message or state (§3 "no new action"); the canvas detail is a read-only summary but an edit mode would be a new state                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Q3 detail Connect/Disconnect | stands                    | 043 plan item table row 1: a checked `Profile(p)` item is `Disconnect <name>` and its click targets `Profile(p)`, so the same command disconnects; §4c "restyled existing ones"                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Q4 popover card button       | does NOT stand as written | It replaces 043's `CheckBox` labelled `Connected` / `Disconnected` (043 T20) with a Button labelled `Connect` / `Disconnect`: an accessibility label is lost, against A3/A5 and AC6, and the AC6 test row skips it (F1). Recommended ruling (needs a recorded domain ruling, since the canvas, A5's design reference, itself replaces the switch with this button): label `Disconnect` / `Connect` (the visible text, so label-in-name holds), description = the title; record it as an explicit replacement in AC6 and a Known limit, and assert it in `labels_from_043_present`. If the domain holds to A3's letter instead: AccessKit label stays the title |
| Q5 Kill switch row           | stands                    | a switch that can turn the kill switch on would be a new action (§3); keeps `Turn Off Kill Switch` (043). F3 rewords §2                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Q6 wording                   | stands                    | A3/A5: no label is lost; §F1 names `Settings…`. F3 covers the §2/AC3 sites that still use the canvas wording                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Q7 uptime                    | stands                    | per-second redraw for HH:MM:SS goes against §Non-functional "~0% CPU" idle; monospace still applies                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Q8 structural render tests   | stands, with F3           | asserts the AC's values (size, colour) exactly; AC1's "snapshot tests" wording needs the F3 reword                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Q9 Reconnect policy card     | stands                    | spec §F5: retry with backoff, give up after N failures, so the canvas's `Always` would be false; `Automatic` plus the per-Profile timeout is accurate                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |

## Findings (most severe first)

### F1 — AC6 popover label list drops 043's card-switch label; Q4 loses it without a ruling

- Plan rows `labels_from_043_present` (line 186) and Q4 (line 21). 043 shipped (043 plan T20): the
  card switch, `CheckBox` labelled `Connected` (on) / `Disconnected` (off), plus rows `★ Work`,
  `Disconnect ★ Work`, `Settings…`, `View logs`, `Quit`, `Turn Off Kill Switch`. The plan's list
  has no `Connected`/`Disconnected` entry and lists a bare `Disconnect` "row", which 043 never had
  (the active row is `Disconnect ★ Work`). Under Q4 a bare `Disconnect` _is_ the new card button,
  so the test would pass on the replacement and hide the lost label.
- Breaks A3/A5 ("no accessibility label is lost") and AC6, and the test that should catch it can't.
- Fixed: Q4 ruled as above (Clarifications table) and recorded; `labels_from_043_present`
  enumerates 043 T20's list exactly (`★ Work`, `Disconnect ★ Work`, `Settings…`, `View logs`,
  `Quit`, `Turn Off Kill Switch`, `Cancel sign-in`, Helper action, `Add Profile…`), plus one
  explicit row for the ruled card control (label, role, description = title, toggled or not).
- Class: a replaced control's old label left out of the "still present" list.

| shape                                                    | result                                                  |
| -------------------------------------------------------- | ------------------------------------------------------- |
| card switch `Connected` / `Disconnected` (043 T20)       | missing from the list                                   |
| active Profile row `Disconnect ★ Work`                   | listed as `Disconnect`: would match the new card button |
| idle Profile row `★ Work`                                | covered ("each Profile row label")                      |
| `Turn Off Kill Switch`, `Settings…`, `View logs`, `Quit` | listed                                                  |
| Settings toggles CheckBox → Switch (042)                 | label kept, role change §4c-mandated: fine              |

### F2 — [wording] Final-run command selects no agent `ui::` tests

- Plan Step 11 (line 323): `cargo nextest run -p agent ui:: --test build_config`. `--test
build_config` limits the run to that integration-test binary (the lib's unit tests are not
  built), and the `ui::` filter then matches nothing there (`bundled_fonts_have_notices`), so no
  agent test runs (nextest exits "no tests to run").
- Replace: `cargo nextest run -p agent ui:: --test build_config` →
  `cargo nextest run -p agent --lib ui:: && cargo nextest run -p agent --test build_config bundled_fonts_have_notices`.

| shape                                             | result                                                            |
| ------------------------------------------------- | ----------------------------------------------------------------- |
| `--test X` + lib filter                           | lib excluded                                                      |
| `ui::` filter on build_config names               | 0 matches                                                         |
| `-p ocui-core theme:: settings_model:: popover::` | fine (crate name `ocui-core` checked in `crates/core/Cargo.toml`) |
| tray tests (`ui::tray::tests`)                    | covered once `--lib` is added                                     |
| render tests `ui::render_tests`                   | covered once `--lib` is added                                     |

### F3 — [wording] Doc fixes miss task-doc sites for the Q1, Q2/Q3, Q5, Q6 and Q8 defaults

The plan's task-doc row (line 283) covers two phrases, and the §8 row says "add Known limits 2–5
above" without the text. Exact rows to add (task doc
`docs/03-backlog/tasks/p04-ui-refresh/045-visual-refresh-of-settings-window-and-popover.md`):

| site               | old                                                                                                                 | new                                                                                                                                                      |
| ------------------ | ------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §2 Type            | `(bundled font only if its licence allows and it is added to THIRD-PARTY.md, else the system font)`                 | `(Inter, OFL-1.1, bundled as a subset with its notice and licence in THIRD-PARTY.md (ADR 0019); if it can't be bundled, egui's default face (ADR 0004))` |
| §2 Settings window | `sections Profiles / Trusted networks / History / General with counts`                                              | `sections Profiles / Trusted / History / General with counts`                                                                                            |
| §2 Settings window | `"Add profile" button pinned at the list's bottom`                                                                  | `"Add Profile" button pinned at the list's bottom`                                                                                                       |
| §2 Settings window | `Edit and Connect/Disconnect buttons`                                                                               | `Edit (moves focus to the editor's Name field) and Connect/Disconnect (the selected Profile's menu-item click) buttons`                                  |
| §2 General         | `(Open at login, Connect on launch, and the 046 Dock row once it exists), shortcut and CLI rows, Uninstall… button` | `(Open at login, Show in Dock (046), Connect on launch), shortcut and CLI rows, Uninstall OpenConnect UI… button`                                        |
| §2 Popover         | `Kill switch switch row, footer with "Open OpenConnect UI" and an icon Quit button`                                 | `Kill switch row while the kill switch is active (its Turn Off Kill Switch button), footer with Settings…, View logs and an icon Quit button`            |
| §6 AC1             | `snapshot tests of the Profiles, General and popover views`                                                         | `structural render tests (size and colour of every text shape) of the Profiles, General and popover views, dark and light`                               |
| §6 AC3             | `pinned Add profile`                                                                                                | `pinned Add Profile`                                                                                                                                     |
| §13 line 2         | `Snapshot/render tests: Profiles, General, popover in dark and light.`                                              | `Structural render tests (no PNG snapshots): Profiles, General, popover in dark and light.`                                                              |
| §8 Known limits    | `- Known limits: font fallback to the system face if a bundled font is not licensable.`                             | the plan's Known limits 1–5 copied word for word (limit 1 reads "egui's default face", not "system face"), plus F4's additions and the Q4 ruling         |

### F4 — Known limits miss canvas items the plan doesn't build; the detail state line has no defined content

- Plan Known limit 3 (line 251) lists the traffic card, title-bar buttons, the idle `Connect`
  hint, HH:MM:SS and six labels. Canvas items missing from both the build and the list:
  - detail state line `Connected since 09:12 · Tunnel utun4 · 10.20.4.17`: the plan says only
    "state line 14" and no test row asserts its text (`detail_cards_and_keychain_rows` checks
    `Not connected` only);
  - the list row `SSO` badge (auth-type badge; the plan's badge is the card title on the marked
    row only);
  - the popover card's `vpn.example.com · 10.20.4.17` line (the plan shows the IP or the status);
  - the Kill switch secondary line `Block traffic if the Tunnel drops` (the plan shows `On`);
  - the shortcut row hint `Works from any app`;
  - `View logs` in the popover footer, which the canvas doesn't have (kept per §F1: a deviation
    to state).
- Fixed: the plan defines the connected and idle state-line text from existing view data and adds
  that text to `detail_cards_and_keychain_rows`; each item above is either built (with a row) or
  added to Known limit 3 and to the §8 Doc fixes text.

| shape                              | result                       |
| ---------------------------------- | ---------------------------- |
| detail state line content          | unspecified, untested        |
| `SSO` list badge                   | not built, not listed        |
| popover host · IP line             | not built, not listed        |
| Kill switch hint text              | replaced by `On`, not listed |
| shortcut hint `Works from any app` | not listed                   |
| traffic card (§3)                  | listed                       |

### F5 — Q1: the shipped notice lacks the OFL text; the font notice test checks only a table row

- Plan Q1 / Step 4 / Doc fixes rows 280-281 / test row 204. OFL-1.1 condition 2 requires the
  copyright notice and the licence with every copy. `Inter-OFL.txt` stays in
  `crates/agent/assets/` (not in the .app), the `## Fonts` section has one table row, and the kept
  name table holds a licence _description_ and URL, not the licence text. The test
  `bundled_fonts_have_notices` asserts only the row.
- Also: a subset is a Modified Version under OFL; keeping the family name is allowed only when
  the licence names no Reserved Font Name. The plan should check Inter's `OFL.txt` header and log
  the result (rename the subset if an RFN exists).
- Fixed: `packaging/third-party-header.md` `## Fonts` carries Inter's copyright line and the full
  OFL-1.1 text; `bundled_fonts_have_notices` also asserts that text for each `OFL-1.1` row; Step 4
  records the RFN check.

| shape                            | result                                                |
| -------------------------------- | ----------------------------------------------------- |
| inter-regular.ttf notice in .app | table row only                                        |
| inter-semibold.ttf               | same                                                  |
| icons.ttf (MIT)                  | row; MIT text presence not asserted either            |
| egui default fonts (ADR 0004)    | out of this task's diff; listed in the table only     |
| an unknown .ttf                  | refused by the planned test (fail-closed row present) |

## Non-blocking notes

- accept: `SettingsMsg::Search` is a new UI state, but §2 lists search and it sends no command;
  the plan states it leaves selection, form and prompt unchanged and tests that.
- accept: ADR 0019 is borderline on the "hard to reverse" bar but records a licence exception
  next to ADR 0004, so keeping it is reasonable.
- note: Step 4 fetches a release zip; check the recorded SHA-256 against the upstream release's
  published checksum when there is one.

## Commands run

| command                                                                     | exit           |
| --------------------------------------------------------------------------- | -------------- |
| `git fetch origin`                                                          | 0              |
| `git rev-parse HEAD` / `git rev-parse c879eb8b`                             | 0              |
| `git log --oneline c879eb8b..HEAD -- 045-log-plan.md`                       | 0 (no changes) |
| `git status --short`                                                        | 0 (clean)      |
| `grep` over the spec, requirements, 043 plan, README, `crates/*/Cargo.toml` | 0              |
