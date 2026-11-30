# 029 — review round 1 (plan)

verdict: FAIL
mode: plan
pass_sha: 8a7e43b
round: 1 · run: quick · base: origin/dev · plan commit reviewed: 7e6b945 (`029-log-plan.md`, unchanged at HEAD 8a7e43b)

Full gate not run, by policy; plan mode: no code, tests, probes or `make` targets (reviewer-rare _Plan review_).
4.0 reuse check: N/A — plan mode, nothing built.

## Checklist (reviewer-rare _Plan review_)

| item                              | result                                                                                                                                                                                                                                                                                                                                                                                                  |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | pass — G1–G5 each have an invariant, threat line, closed allow-list, refusing default and exact refusal; G1 is by construction (`CheckedScript` single constructor, `AllowedUid` with no text parser, `AdminArgv` private); every §8b shape (outside bundle, symlink out, `..`, `'` `"` `\` `$(` newline, non-numeric UID) has a row; unknown-construct row AS-default-refuses uses a test-defined path |
| 2 Kinds                           | pass — `HelperHealth`, `HelperOp`, `ScriptKind`, `InstallOutcome`, `Refusal`, `CheckError` closed with default arms; path kinds (outside, sibling app, `..`, `.`, relative, extra component, wrong kind, control byte, non-UTF-8, too long, symlink file, symlink dir, symlinked app) listed; hardlink / swap = Known limit 1. Case-differing on-disk name fails closed (exact component compare)       |
| 3 Locks                           | N/A — no lock; one op at a time is UI-thread state (G3)                                                                                                                                                                                                                                                                                                                                                 |
| 4 AC → test rows                  | pass — AC 1–7, §8 (3 cases), §8b (5 shapes), §9b 002/032, §13 (11 lines) each have a red/green row                                                                                                                                                                                                                                                                                                      |
| 5 Known limits                    | pass on content (9 entries); exact task-doc text missing → F2                                                                                                                                                                                                                                                                                                                                           |
| 6 Siblings                        | **FAIL** → F1                                                                                                                                                                                                                                                                                                                                                                                           |
| 7 Doc fixes                       | **FAIL (wording)** → F2                                                                                                                                                                                                                                                                                                                                                                                 |
| 8 Outbound order                  | pass — every check before the single spawn; 4 outcomes each with a row; no job deadline (KL 3)                                                                                                                                                                                                                                                                                                          |
| 9 Known traps                     | wording → F2 (KL 7 says `do shell script` runs `/bin/bash`)                                                                                                                                                                                                                                                                                                                                             |

Self-review item 6 was marked `pass` but fails (F1); item 7 marked `pass` but misses §4c and AC 6 (F2).

## Findings

### F1 — Siblings: two Connect paths outside the menu's enabled check are not listed or gated (check 6)

Plan `029-log-plan.md` _Siblings_ and D4. D4's rule ("Profile items that would connect are disabled while
health is `Missing` / `Outdated` or an op runs") is enforced only through the menu view (`UiModel::on_click`
checks `view().item(id)` enabled, `crates/core/src/ui_model/mod.rs:1045`). Two other core state machines emit a
Connect without that check and are absent from the Siblings table, although self-review item 6 says it grepped
`Effect::Connect` and "each hit is a Siblings row":

- `crates/core/src/password_prompt/mod.rs:431` `PromptEffect::Connect` — the password prompt's submit.
- `crates/core/src/trust_model/mod.rs:555` `TrustEffect::Connect` — the Server fingerprint trust flow after the pin is stored.

Reproduction (design walk): Helper `Ok`, user clicks a Profile → password prompt open → in Settings click
`Remove…` (allowed from `Ok`) → removal runs → user submits the prompt → `PromptEffect::Connect` reaches the
Helper during `bootout`/uninstall (or after, against a `Missing` Helper). Same with the trust dialog's Accept,
and with a check turning `Outdated` while either dialog is open. Also the launch connect (022/024) during the
`Checking` window (D4 adds no rule for `Checking`) has no row stating it.

Fixed looks like: a Siblings row for each of `PromptEffect::Connect`, `TrustEffect::Connect` and launch
connect during `Checking`, each either gated (the controller drops the connect while `helper.blocks_connect()`,
with a UM-/CF- row: prompt submit and trust accept while `Missing`, `Outdated` and an op running → no Connect
sent, the prompt shows the D9 status) or a numbered Known limit plus its task §8 doc-fix text. Class: a guard
enforced in one view, siblings that reach the same effect through another state machine.

| shape                                                                       | result in plan            |
| --------------------------------------------------------------------------- | ------------------------- |
| menu Profile click while Missing                                            | gated (UM-missing-menu)   |
| global hotkey while Missing                                                 | gated (UM-hotkey-blocked) |
| password prompt submit while Remove runs / Missing / Outdated               | not listed, not gated     |
| trust (fingerprint) accept → Connect while Remove runs / Missing / Outdated | not listed, not gated     |
| launch connect during `Checking` with an Outdated Helper                    | not listed                |
| Reconnect policy driver                                                     | listed, Known limit 6     |

### F2 — [wording] Doc fixes miss §4c, AC 6, exact §8 text; KL 7 is inaccurate (checks 7, 9)

The plan adds tray items, Settings statuses and a failure display that §4c (the full spec of menus and windows)
and AC 6 don't say, and the §8 row gives no text. Exact rows to add to _Doc fixes_ (task doc
`docs/03-backlog/tasks/p03-hardening-release/029-install-and-update-the-helper-from-the-app-with-an-admin-prompt.md`):

- §4c "Menus / windows" — old: `tray: "Install the Helper to connect" (disabled label) + "Install Helper…" (missing), "Update Helper…" (outdated); Settings → Helper row: status text ("Installed, version x", "Not installed", "Outdated (x, app y)"), buttons "Install…" / "Update…" / "Remove…".`
  new: `tray: status line "Install the Helper to connect" (disabled) + "Install Helper…" (missing), "Update Helper…" (outdated), "Installing…" / "Updating…" / "Removing…" (disabled, while an op runs), "Helper install failed (exit n)" / "Helper removal failed (exit n)" (disabled, after a failed op, cleared by the next request or a healthy check); not responding adds no tray item. Settings → Helper row, above the tabs: "Helper: " + status text ("Installed, version x", "Not installed", "Outdated (x, app y)", "Outdated (unknown, app y)", "Not responding", "Checking…", "Installing…", "Updating…", "Removing…"), buttons "Install…" (not installed, not responding) / "Update…" (outdated) / "Remove…" (installed, outdated, not responding), all disabled while an op runs; a failed op shows the same note as the tray.`
  (SV-helper-row-states then lists `Updating…` / `Removing…` too.)
- AC 6 — old: `a failed script shows "Helper install failed" with the exit code, no stderr text with paths of other users.`
  new: `a failed script shows the disabled tray item and Settings note "Helper install failed (exit <n>)" ("Helper removal failed (exit <n>)" for Remove), no dialog and no stderr text.`
- §8 Known limits — old: `(none)` / "add plan Known limits 3, 4, 6, 7, 9" → new: append items 5–9 with the plan's KL 3, 4, 6, 9 text verbatim and KL 7 as corrected below.
- Plan KL 7 (and its §8 copy) — old: `` `do shell script` runs `/bin/bash` (3.2 on macOS); `` new: `` `do shell script` runs its command with `/bin/sh`; that command is `/bin/bash <script> [uid]`, so `helper-install.sh` and the wrappers keep to bash 3.2 syntax (macOS `/bin/bash`); ``

## Probe / matrix rows

None run (plan mode). Plan's Threat & Probe Matrix has 15 rows (≥ 10 for `security_sensitive`): ok.

## Non-blocking notes

- accept — length limits differ: `CheckedScript` ≤ 1024 bytes, `valid_src_path` ≤ 900; an app path between them fails closed in the script as `Failed(2)`. Consider one limit (900) on both sides.
- accept (flag: env) — `env_clear()` drops `HOME`, `LANG`, `__CF_USER_TEXT_ENCODING` for osascript; run PI-osascript-real-quoting with the same cleared env so the real child is proven to work with it.
- accept — App Translocation / a DMG-mounted app: install copies the bytes to root paths, so it works; worth one README sentence.
- defer to build — step 10's quick-run command chain (`… && -p agent …`) is not a valid command; write it as separate `cargo nextest run` calls.

## Commands run

| command                                                                                  | exit |
| ---------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                       | 0    |
| `git log --oneline -1 7e6b945`                                                           | 0    |
| `git diff origin/dev...HEAD --stat`                                                      | 0    |
| `grep -rn "Effect::Connect" crates/core/src/` (verify self-review item 6)                | 0    |
| `sed -n` on `ui_model/mod.rs`, `trust_model/mod.rs`, `password_prompt/mod.rs` (emitters) | 0    |
| `grep -n version crates/*/Cargo.toml` (D2: shared workspace version)                     | 0    |
