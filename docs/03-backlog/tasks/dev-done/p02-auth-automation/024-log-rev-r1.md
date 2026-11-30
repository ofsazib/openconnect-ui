verdict: FAIL
mode: normal
pass_sha: c554a24
run: quick

# 024 — review, round 1

Full gate not run, by policy; scoped to the diff via test-related. Run level quick: the reviewer
runs no tests (AGENT-RULES _Run level_). The evidence is the implementer's _Commands run_ rows at
d71d344 (code unchanged since; later commits are docs only) and the reads below.

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## New tests and 4.2

- 4.1 / 4.2: not run (quick). Implementer evidence at d71d344: `cargo nextest run -p agent --test hotkey_flow` 15/15,
  `-p ocui-core` 833/834 (the one failure is KF-003, not in this diff), `-p agent` 490/496 (KF-005, KF-016, and
  the 4 sso tests that pass with `--workspace`), clippy and fmt clean, `make security` exit 2 only on KF-015.
- Not run: preflight, test-related: run level quick.

## Spawn-prompt checks

| item                                                             | result                                                                                                                                                                                                                                                                                                                                                                  |
| ---------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Plan re-check G1 (`024-log-rev-r1-plan2.md`)                     | fixed. `HotkeySection::on_tried` (`settings_model/hotkey.rs`) returns `[]` with the state unchanged when `!recording` or `tried != Some(s)`, before `allowed(Save)` runs. `refused_in_model` has the `Tried(other, Ok)` row (still recording, no `App(SetHotkey)`, message the same as before the Tried).                                                               |
| Plan re-check G2                                                 | fixed. `syn` is in `[workspace.dependencies]`, and the agent has `syn.workspace = true`.                                                                                                                                                                                                                                                                                |
| PF1: the code dialog (018) sets no menu freeze                   | holds. `frozen_by` (ui_model/mod.rs l.561) has 5 kinds. `prompt_open` is set only from `self.prompt` (`PromptState`, the password prompt; controller.rs l.799, l.928). `OtpState` never calls a `UiModel` freeze setter; it reaches the model only through `otp_cancel`. T11a `press_during_code_dialog_disconnects` asserts a `Disconnect` frame with the dialog open. |
| Deviation: modifiers as words in the egui field (Known limit 12) | accepted. Checked against the crates: epaint 0.37 is built with `default_fonts` only (no `monochrome_emoji_fonts`; `cargo tree -e features -i epaint`), so Proportional is Ubuntu-Light + egui-icons, and neither has U+2303, U+2325, U+21E7 or U+2318 (fontTools cmap read). §2/§4c only require the words for VoiceOver, and `accessible_value` keeps them.           |
| Deviation: Clear's AccessKit label `Clear shortcut`              | accepted. The visible text is still `Clear` (§2). The fingerprint row already has an AccessKit `Clear`, and a distinct label keeps `get_by_label` unambiguous.                                                                                                                                                                                                          |

## Findings

### F1 — Test table row T11f (PF1) is marked `pass` but two of its cells are missing; `CancelReconnect` × `QuitWaiting` is reachable and untested

`crates/core/src/ui_model/hotkey_tests.rs` l.124–133. The PF1 row T11f in `024-log-plan.md` is
"`Idle` / `Connected(a)` / policy `Waiting(p)` / sign-in, each with a Quit waiting → `[]`,
`quit_waiting`", status `pass (d71d344)`. The test builds only `Connected(A)` and
`Connecting(A)`. The impl log explains why `Idle` is left out (a Quit wait needs a busy Tunnel).
It says nothing about the policy cell or the sign-in cell. The PF1 table cell
`CancelReconnect(p)` blocked by `QuitWaiting` is reachable: policy `Attempting(p)` with Tunnel
`Connecting(p)`, which is T11g's own setup, then `Quit` → `DisconnectAndQuit`. No test asserts
it. The code is right by construction (`on_click` returns `[]` first when `quitting` is set,
ui_model/mod.rs l.1040), so this gap is in the tests only.
How found: read T11f against PF1's table (quick: not run).
Fixed looks like: add a `blocked_table` row: `model(Connecting{A})`,
`on_reconnect(Attempting{A})`, `on_quit_answer(DisconnectAndQuit)` → `on_hotkey` ==
`(CancelReconnect(A), [])`. Then either build sign-in + Quit, or mark that cell in the plan's
Test table as `N/A — unreachable: a sign-in runs with the Tunnel idle, so Quit exits at once
(no Quit wait)`. Do the same for the policy `Waiting(p)` cell (Tunnel idle).
Class: a matrix row claimed `pass` with some cells not built.

| shape (action × QuitWaiting)                      | result                                                            |
| ------------------------------------------------- | ----------------------------------------------------------------- |
| Connect(d), Tunnel Connected/Connecting           | tested (T11f)                                                     |
| Disconnect(a), Connected(a)                       | tested (T11f)                                                     |
| CancelReconnect(p), Attempting(p) + Connecting(p) | reachable, no test                                                |
| CancelReconnect(p), Waiting(p) + Tunnel idle      | unreachable (no Quit wait without a busy Tunnel), N/A not written |
| CancelSignIn, sign-in + Tunnel idle               | unreachable by the same reason, N/A not written                   |
| Idle                                              | unreachable; the impl log notes it                                |

### F2 — [wording] a moved doc line: `ends_recording` starts with `confirm_passes`'s doc, and `confirm_passes` has none

`crates/core/src/settings_model/mod.rs` l.990: the line
`/// `true`when`msg` passes the History confirm's allow-list (task 027).` now sits above the
new `ends_recording` doc block (l.991–994). So `ends_recording`'s doc opens with a false
sentence, and `confirm_passes` (l.1042) has lost its doc.
Replacement: delete l.990, and insert the same line
`/// `true`when`msg` passes the History confirm's allow-list (task 027).` directly above
l.1042 `const fn confirm_passes(msg: &SettingsMsg) -> bool {`.

## Probes (4b)

Not run (quick): the reviewer runs no tests or probe programs at this run level. The plan's
Threat & Probe Matrix rows P1–P14 map to tests the implementer ran green (T10, T11, T11a–j, T16,
T21, `close_while_recording_reregisters`, `retry_after_recording`,
`default_deleted_keeps_registration`, T3/T5, T1 + T30). Rows checked by reading the code:

| probe                                                                            | result                                                                                                                               |
| -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| P5 code dialog freezes nothing                                                   | holds (see the spawn-prompt checks)                                                                                                  |
| G1 `Tried(other, _)` while recording                                             | ignored before `allowed(Save)`; the code matches the plan                                                                            |
| muda key equivalents for all 77 keys (a `None` or `Err` would fail `build_menu`) | muda 0.21.2 `code_key_equivalent` maps every `Key` (letters, digits, F1–F20, punctuation, Space, arrows, Home/End/PgUp/PgDn, Delete) |
| global-hotkey ⌘ mapping                                                          | `register` takes `SUPER \| META` → cmdKey; `accel_mods` sends `META`                                                                 |
| hand-edited `toggle_hotkey` written back                                         | `encode` writes `"{s}"` without escaping; safe by construction (canonical text is `[A-Za-z0-9+]` only)                               |

## Non-blocking notes

- N1 accept, or defer to a follow-up: muda 0.21.2 maps `Code::Delete` to U+007F (AppKit shows ⌫), not
  U+F728 (⌦). For a shortcut on `Delete` (forward delete), the menu's key-equivalent hint
  therefore shows ⌫. This is display only. Known limit 12's "shows the symbols" is a little
  wide for this one key. A sentence in Known limit 10 would cover it.
- N2 accept: `crates/core/src/ui_model/mod.rs` l.42–43. The task 024 paragraph has no blank `//!`
  line before it, so rustdoc joins it to the paragraph that ends "never by name.". Cosmetic.
- N3 accept (§11 QA): when the keyboard starts recording (Space on the focused field), Space's
  release arrives while recording, and the tray does not pass it to egui. egui may keep Space in
  `keys_down` until focus changes. No functional effect was found by reading.
- N4 accept: T26's "core has no global-hotkey dependency" reads the direct dependency tables of
  `crates/core/Cargo.toml`, not `cargo metadata` as the plan said. The existing `boundaries`
  test covers the transitive case (it currently fails as KF-003 on `quick-xml`).

## Claims

`node scripts/claims-scan.mjs`: 98 lines. All are task-log lines except ADR 0011 l.22–23. Both
ADR lines are cleared as the impl log says. l.22: by construction, because `hot_key` builds only
from `Shortcut` → `Key` through the exhaustive `code_of`. l.23: Known limit 2 is referenced in
the same sentence.

## Commands run

| command                                                                                                                          | exit          |
| -------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`; `git status --short`; `git log --oneline origin/dev..HEAD`; `git diff origin/dev...HEAD` (stat and per path) | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`                                                           | 1 (reuse: no) |
| `node scripts/claims-scan.mjs`                                                                                                   | 0             |
| `cargo tree -p agent -e features -i epaint --offline`                                                                            | 0             |
| fontTools cmap read of the epaint_default_fonts 0.37.0 TTFs                                                                      | 0             |
| `grep`/`sed` over muda 0.21.2, global-hotkey 0.10.0 and epaint 0.37.0 sources in the cargo registry                              | 0             |
