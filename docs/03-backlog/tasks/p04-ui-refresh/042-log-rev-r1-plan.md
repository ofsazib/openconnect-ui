# 042 — plan review, round 1

verdict: FAIL
mode: plan
pass_sha: e92614c9edebc6d4604ffd1e4378a8a560d6c8bd

Read: task doc, `042-log-plan.md`, spec A3 and NFR-UX-001, `app.md` (layout, rules, unsafe, licences),
`general.md` → Desktop, _Claims and guards_, _Guards_. No source, tests, make or probes (plan mode).

## Checklist

| item                              | result                                                                                                                                                                         |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1 Threat model and refusal shapes | pass: 3 guards, each with an invariant, threat line, allow-list and a refusing default (exhaustive match, ignored message, no write); §8b N/A holds (security_sensitive false) |
| 2 Kinds                           | pass, except the allow-list dimensions of guard 2 are not all tested (F4)                                                                                                      |
| 3 Locks                           | N/A: no lock, UI thread only                                                                                                                                                   |
| 4 Each AC has a test row          | FAIL: F1 (AC 5 "within one frame" not proven; the ThemeChanged → redraw glue has no row and no limit), F4                                                                      |
| 5 Known limits                    | FAIL: F5 (limits 2 and 3 have no exact §8 text; D4 has no limit line)                                                                                                          |
| 6 Siblings                        | FAIL: F2 (existing writers of the Settings context's fonts and style not listed)                                                                                               |
| 7 Doc fixes                       | FAIL: F3, F5, F6 (AC 2 contradicts D6; §8 and §13 rows say "orchestrator: add" with no exact text). Self-review item 7 marked this pass.                                       |
| 8 Outbound order                  | N/A: no outbound call or job                                                                                                                                                   |
| 9 Stale text                      | pass                                                                                                                                                                           |

## Findings (most severe first)

### F1 — AC 5 "within one frame" is not proven end to end

- Plan, Test Table rows "AC 5 within one frame", "AC 5 platform message", "AC 5 controller"; Architecture `ui/tray.rs`.
- `apply_within_one_frame` says "**one** `run()`". A kittest `Harness::run()` keeps stepping until no
  repaint is requested, so it can take several passes and doesn't prove one frame. Use `step()`
  (one pass) and assert `panel_fill == DARK.window_bg` right after it.
- The chain ThemeChanged → `appearance_change` → `UiMsg::Appearance` → redraw request → `theme::apply`
  before `frame` is in `tray.rs` glue. Each piece has a row, but the joins don't: "`dispatch` already
  requests a Settings redraw for every non-`Tick` message" is an existing-behaviour claim with no test row.
- Fixed: (a) the row uses `step()`; (b) a row whose test sends `UiMsg::Appearance(Dark)` through the
  same `dispatch` path and checks that a Settings redraw is requested (or the redraw flag is set). If the
  `tray.rs` event-match lines can't be reached from a test, add a Known limit to the plan and task doc §8:
  "The `tray.rs` lines that turn a Settings-window `ThemeChanged` into `UiMsg::Appearance` are glue
  checked by QA note 1; each side of them has a test."
- Class: a timing AC proven by pieces, never by their joins.

| shape                            | result                                             |
| -------------------------------- | -------------------------------------------------- |
| one-frame assertion with `run()` | not proven (several passes)                        |
| event → `UiMsg` mapping          | row exists (`appearance_change_maps_theme_events`) |
| `UiMsg` → controller state       | row exists                                         |
| controller → redraw request      | no row                                             |
| tray event match → dispatch      | no row, no limit                                   |

### F2 — Siblings miss the existing writers of the Settings egui context's fonts and style

- Plan, Siblings table; Architecture `ui/theme.rs` `install`.
- `install` registers a font family and calls `set_style_of(Theme::Light|Dark, …)` with a whole style.
  The plan doesn't list what already writes that context's fonts, style or visuals (font setup in
  `EguiWindow` open or `settings_view`, the fonts that `fixed_texts_have_glyphs` depends on, spacing and
  text-style tweaks). It also doesn't say whether `install` adds (`ctx.add_font`) or replaces
  (`set_fonts`), or whether `set_style_of` starts from the current style or a fresh one. A replace drops
  earlier fonts or tweaks without any error.
- Fixed: a Siblings row per existing writer (file, what it sets), and the statement that `install` adds
  the font family and builds each theme's style from the context's current style (keeping the earlier
  settings). The a11y row's `fixed_texts_have_glyphs` (and the new `icons_have_glyphs`) run **after**
  `theme::install`, in both themes.
- Class: a new writer of shared state with no list of the existing writers.

| shape                                                       | result                                                                          |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------- |
| `ctx.set_fonts` / `add_font` callers today                  | not listed                                                                      |
| `ctx.set_style` / `set_visuals` / `style_mut` callers today | not listed                                                                      |
| text glyph fallback after install                           | not tested (glyph test not run after install)                                   |
| other `EguiWindow` contexts (prompt, OTP, trust)            | listed (limit 2)                                                                |
| egui-winit's own `system_theme` writes on `ThemeChanged`    | not listed; it doesn't matter while the preference is set explicitly, so say so |

### F3 — D6 changes existing tests, but AC 2 says they pass unchanged, and the D6 list isn't closed

- Plan, Test Table row "AC 2 (every control …)" ends in "…"; D6; task doc §6 AC 2.
- **Ruling on D6:** accepted. Navigation-only setup changes (a `Tab(t)` click in place of the
  collapsing-header click, `ChangeSecret` before a `Stored` field assertion) and the new expected values
  that D1 and AC 4 force are allowed. They must be a closed list, though, and AC 2 must say so.
- Missing from the list: whether the 4 sidebar buttons and the `Change` buttons now join the
  `tab_order` / `general_tab_order` expected sequences (§4c says Tab reaches them); the existing test at
  `tray.rs:898` (found by the self-review's `640` grep, but in no row); any existing test that checks
  `Duplicate` / `Delete` with no Profiles (D4 hides them).
- Fixed: one row per changed existing test, `file::test | setup change | expected-value change`, with
  no "…". All the others are listed as unchanged. Plus the AC 2 wording from F6.
- Class: an open list in a claim (`general.md` → Claims).

| shape                                                     | result                        |
| --------------------------------------------------------- | ----------------------------- |
| `tab_order` gains the sidebar items                       | not stated                    |
| `tab_order` gains the `Change` buttons                    | not stated (only `Cancel` is) |
| `tray.rs:898` size assertion                              | not listed                    |
| empty-list tests that check `Delete`/`Duplicate`          | not listed                    |
| core hint tests (`tests.rs:565-580`, `totp_tests.rs:269`) | listed                        |

### F4 — Some test rows test one case of a class

- Plan, Test Table rows "D5 modals", "Guard row 1", "AC 4"; Guards row 2.
- `prompt_drawn_in_every_section` only checks `Tab(General)`. Make it a table over Trusted, History
  and General, since the History tab is the one that drew no prompt before.
- Guard 2's allow-list is `(Stored, editable, Password choice)`. The rows check status
  (`NotStored`/`Unknown`) and editable (busy, read-only) but not the choice: add `ChangeSecret` while
  auth is `Sso` (and with `Remember password` off, if `password_rows()` reads it) → ignored, view
  unchanged.
- D8 needs a reachability check: the 200-char header name has to arrive by the same message the Name
  field sends (no `char_limit` below 200 on that field). If the field caps it, the row uses a 200-char
  server and a 64-char name, and §13 line 7 follows (F6).
- Class: one cell of a matrix tested.

| shape                                     | result     |
| ----------------------------------------- | ---------- |
| prompt from Trusted                       | no row     |
| prompt from History                       | no row     |
| `ChangeSecret` with `Sso` choice          | no row     |
| `ChangeSecret` with remember off          | no row     |
| 200-char name via the field's own message | not stated |

### F5 — [wording] Task doc §8 Known limits have no exact text (limits 2, 3 and D4)

- Doc fixes row "task doc §8 | — | orchestrator: add Known limits 2 and 3" gives no text. Plan Known
  limit 2's parenthetical "(still following `ThemeChanged` through egui-winit)" is a claim about
  behaviour with no test, and this task doesn't change those windows.
- Replace in `docs/03-backlog/tasks/p04-ui-refresh/042-restyle-the-settings-window-with-a-sidebar-and-system-theme.md` §8:
  - old: `- Known limits: no vibrancy or translucent material (egui draws flat).`
  - new:
    `- Known limits: (1) no vibrancy or translucent material (egui draws flat); (2) only the Settings window is themed: the password prompt, OTP and trust windows keep egui's default visuals, unchanged by this task; (3) toggles are AccessKit CheckBox nodes (egui has no switch role), so VoiceOver reads "checkbox, checked/unchecked"; (4) with no Profiles, Duplicate and Delete are not drawn (both disabled today).`
- Plan, Known limits 2: old `keep egui's default look (still following \`ThemeChanged\` through egui-winit)`→ new`keep egui's default visuals, unchanged by this task`.

### F6 — [wording] AC 2 and §13 line 7 rewordings

- Task doc §6 AC 2, old: `Open Privacy) is still present and works; the existing settings tests pass (NFR-UX-001).`
  new: `Open Privacy) is still present and works; the existing settings tests pass, with only the setup and expected-value changes listed in the plan's D6 table (section navigation, the In Keychain row, the new window size) (NFR-UX-001).`
- Task doc §13 line 7, old: `- [ ] Given a 200-character Profile name, then it is truncated and the hover shows it in full.`
  new: `- [ ] Given a 200-character Profile name typed in the editor (unsaved; saved names are capped at 64 characters) and a 200-character server, then the header truncates both and the hover shows each in full; given a 64-character saved name, then its list row is truncated and the hover shows it in full.`
  (If F4's reachability check shows the Name field caps at 64: `Given a 200-character server and a 64-character Profile name, then the header and list row truncate them and the hover shows each in full.`)

## Rulings on D1–D10 and the proposed task-doc fixes

| id                     | ruling                                                                                                                                                                                                                                                                                                                        |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1                     | accepted: the window size is not a setting (§3), and the sidebar needs the width. Doc-fix rows exist; add `tray.rs:898` (F3).                                                                                                                                                                                                 |
| D2                     | accepted: the licence is MIT (on the app.md allow-list), no new crate, and `icons.txt` makes it reproducible. Note: if egui's `default_fonts` feature is on, these code points already ship in the binary; the plan should say in one line why a separate subset is still needed (its own family, outside the text fallback). |
| D3                     | accepted: egui's `WidgetType` has no switch, and `toggled` exposes on/off as §4c asks. Known limit text in F5.                                                                                                                                                                                                                |
| D4                     | accepted: no action is lost (both buttons are disabled with no Profile). Limit text in F5; tests in F3.                                                                                                                                                                                                                       |
| D5                     | accepted and required: once General and Trusted move out of the Profiles tab they would lose the prompt otherwise. The test is a table over the sections (F4).                                                                                                                                                                |
| D6                     | accepted, but needs a closed list and the AC 2 rewording (F3, F6).                                                                                                                                                                                                                                                            |
| D7                     | accepted.                                                                                                                                                                                                                                                                                                                     |
| D8                     | accepted, subject to the reachability check (F4); §13 wording in F6.                                                                                                                                                                                                                                                          |
| D9                     | accepted.                                                                                                                                                                                                                                                                                                                     |
| D10                    | accepted: row selection, not a setting.                                                                                                                                                                                                                                                                                       |
| Known limits 2–3 to §8 | accepted with the exact text in F5 (2 reworded).                                                                                                                                                                                                                                                                              |
| §13 line 7 reword      | accepted with the exact text in F6.                                                                                                                                                                                                                                                                                           |

## Notes (non-blocking)

- accept: Known limit 5 (the icon font's MIT notice sits beside the asset, not in `THIRD-PARTY.md`). This matches how crate licences are handled today.
- accept: the plan writes `Role::CheckBox`; the egui call is `WidgetType::Checkbox`, and the AccessKit node role is CheckBox. Naming only.

## Commands run

| command                              | exit |
| ------------------------------------ | ---- |
| `git fetch origin`                   | 0    |
| `git rev-parse HEAD`                 | 0    |
| `git status --short`                 | 0    |
| `git log --oneline origin/dev..HEAD` | 0    |
