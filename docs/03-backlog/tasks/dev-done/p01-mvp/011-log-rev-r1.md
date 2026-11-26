verdict: FAIL
mode: normal
pass_sha: bd4b6c2cb38dbbd018f1e2f5d209687d8d47e6ce

# 011 — code review round 1

run: quick. Full gate not run, by policy; scoped to the diff. Not run: preflight, test-related:
run level quick. The implementer's new tests were not rerun (quick: the reviewer reads the
_Commands run_ evidence, f53f0de final runs on the merged HEAD; HEAD bd4b6c2 adds only task log
files). Only my own probes were run (temporary file `crates/agent/tests/zz_rev011_probe.rs`, deleted after).

## 4.0 reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

Reason for no rerun: run level quick (closed list), not the checker; implementer evidence = `make x` core 54 / agent 51 pass, `make security` 0, `app-security.test.mjs` 30/30 at f08c7fd/f53f0de.

## Findings (most severe first)

### F1 — A failed old-username delete, retried later, deletes the Profile's current saved password

- `crates/agent/src/runtime/settings_worker.rs:226` (`retry`) with `:384` (`drop_old` → `StaleItem::Password(id, old)`).
- What: `Password(id, alice)` stays in the retry list after a failed `delete(old)`. If the username is changed back to `alice`, the Save stores the password under `(id, alice)`. That happens by a move or by a `Set`. Nothing takes the entry off the list. The next Save, Delete or Forget of **any** Profile then deletes the current password. The window still shows `••••••••` and Remember on. G2's invariant breaks: "a stored item is deleted without a move only when Remember was turned off … or NotStored". Known limit 13 accepts this only for the Session cookie.
- Reproduced (probe PR3/PR3b, `WorkerCore` + `Recording` + real `TempRepo`): `delete` fails with `Other(-1)`. Save alice→bob (`Move{None}`). Save bob→alice. Heal. Save the unrelated Profile `Home` (`Keep`). The item under the current username `alice` goes from `Some("secret-2")` to `None`.
- Fixed: a Save that writes `(id, u)` takes `StaleItem::Password(id, u)` off the list. That covers `Set`, and the `set` of `Move{Some}` and of `Move{None}`. Or `retry` skips `Password(id, u)` when `u` is that Profile's saved username. Add a permanent worker test with the rows below.
- Class: a deferred delete that is keyed by an account name the user can reuse.

| shape                                                                       | result                                 |
| --------------------------------------------------------------------------- | -------------------------------------- |
| back via `Move{Some(p)}`, retry fails in the same job, unrelated Save later | current password deleted (FAIL)        |
| back via `Move{None}`                                                       | current password deleted (FAIL)        |
| back via `DropOld`, then Remember on + `Set`                                | current password deleted (FAIL)        |
| retry succeeds in the "back" job itself (delete healed before)              | safe: orphan deleted before the set    |
| `StaleItem::AllOf(id)` after Delete                                         | safe: ids are never reused             |
| `StaleItem::Cookie(id)`                                                     | same class; accepted as Known limit 13 |

needs permanent test (probe body, condensed):

```rust
let p = repo.seed("Work", "alice"); let other = repo.seed("Home", "zed");
creds.inner.set(p, &u("alice"), &pw("secret-1")).unwrap();
creds.fail("delete", CredentialError::Other(-1));
core.run(save(p, "bob", KeychainPlan::Move { old: u("alice"), password: None }), &mut repo, &*creds);
core.run(save(p, "alice", KeychainPlan::Move { old: u("bob"), password: Some(pw("secret-2")) }), &mut repo, &*creds);
creds.heal();
core.run(save(other, "zed", KeychainPlan::Keep), &mut repo, &*creds);
assert!(creds.inner.get(p, &u("alice")).is_ok()); // fails today: NotFound
```

### F2 — Read-only / busy / prompt guard (G4) bypassed: disabled text fields accept AccessKit `SetValue`

- `crates/agent/src/ui/tray.rs:228` passes `controller.settings_form()`. That is `SettingsState::form_mut`, always `&mut` (`crates/core/src/settings_model/mod.rs:575`). The plan's `buffers_mut()` is not used (`mod.rs:579-581`), so the plan's G4 "by construction: `buffers_mut()` returns `None`" is not the production path. `settings_view.rs:103` and `:236` build `TextEdit` without `.interactive(view.fields)`. egui 0.37 applies an AccessKit `SetValue` request when `interactive` is set, without focus and whatever `add_enabled(false)` says (`egui-0.37.0/src/widgets/text_edit/builder.rs:636-650`). The field also still advertises `SetValue` (`:1127`).
- Reproduced (kittest probe; `draw` over a `SettingsState`, `Event::AccessKitActionRequest{SetValue}` to the node):

| shape                                   | node disabled | buffer after                               |
| --------------------------------------- | ------------- | ------------------------------------------ |
| read-only store, Name                   | true          | `"EDITED-RO"`, `is_dirty() == true` (FAIL) |
| busy (Status job in flight), Server     | yes           | `"evil.example.com"` (FAIL)                |
| Remember off, Password                  | true          | 10 bytes typed in (FAIL)                   |
| Delete confirm prompt open, Username    | yes           | `"mallory"` (FAIL)                         |
| enabled Name (control)                  | false         | `"Renamed"` (expected)                     |
| `SetProtocol` / `SetRemember` / buttons | —             | safe: the reducer filters these messages   |

- Impact: §4c and AC10 say "edit controls disabled in read-only mode", and G4 says "No edit … while the store is read-only". Any AX client edits the buffers: VoiceOver, or a process with Accessibility permission. Under Remember off, the password buffer is filled, and a later Remember tick plus Save stores that text. Busy-time edits survive into the next Save.
- Fixed: the renderer can't edit when the state says no. Either pass `buffers_mut()` (`Option`) and draw disabled fields from a copy, or add `.interactive(view.fields)` (password: `view.password`) to every `TextEdit`, and keep the plan's G4 text true. Add a permanent kittest row per shape above that asserts the buffer is unchanged.
- Class: in-place text edits that bypass the reducer's state filters.

needs permanent test (probe core):

```rust
let (node, _) = h.get_by_label("Name").accesskit_node().locate();
h.event(egui::Event::AccessKitActionRequest(ActionRequest { action: Action::SetValue,
    target_tree: TreeId::ROOT, target_node: node, data: Some(ActionData::Value("EDITED-RO".into())) }));
h.run();
assert_eq!(h.state_mut().form_mut().fields.name, "Work"); // fails today
```

### F3 — `Duplicate` with unsaved edits drops them without the Save/Discard/Cancel prompt

- `crates/core/src/settings_model/mod.rs:704` (`on_duplicate`) has no `is_dirty()` check. `:1047` enables `duplicate` while dirty. `Outcome::Duplicated` then calls `select(copy)`, which replaces the form.
- AC9 / §2: "switching Profile with unsaved changes → `Save` / `Discard` / `Cancel` prompt". Duplicate switches the selection to the copy.
- Reproduced (probe PR2): Server edited, dirty. `Duplicate` → `[Run(Duplicate(P1))]`, prompt `None`. After `Duplicated(P2)` the selection is P2, the edit is gone and `dirty == false`.
- Fixed: Duplicate while dirty opens `Unsaved { then: After::Duplicate }` (or Duplicate is disabled while dirty). Add a T11 matrix row for it.

| shape                                         | result                                       |
| --------------------------------------------- | -------------------------------------------- |
| `Select(other)` while dirty                   | prompt (ok)                                  |
| `Add` while dirty                             | prompt (ok)                                  |
| `CloseRequested` while dirty                  | prompt (ok)                                  |
| `Duplicate` while dirty                       | edits dropped, no prompt (FAIL)              |
| `ForgetClicked` while dirty                   | edits kept (ok, T10)                         |
| `DeleteClicked` of the dirty selected Profile | deselects after a confirm the user gave (ok) |

### W1 — [wording] Active-row mark: the task doc and two comments still say `● connected`

The code is right (`ACTIVE_MARK = "• connected"`, U+2022). egui's bundled font has no U+25CF; `fixed_texts_have_glyphs` proves it. The deviation is accepted. Replacements:

- `docs/03-backlog/tasks/p01-mvp/011-settings-window-to-manage-profiles-and-saved-passwords.md:31`: ``the active one marked `● connected`)`` → ``the active one marked `• connected` (U+2022: egui's bundled font has no U+25CF))``
- `crates/core/src/settings_model/mod.rs:286`: ``/// Whether it is the active Profile (`● connected`).`` → ``/// Whether it is the active Profile (`• connected`).``
- `crates/agent/src/ui/settings_view.rs:611`: ``/// §2: the active Profile's row is marked `● connected` (r1 note N3).`` → ``/// §2: the active Profile's row is marked `• connected` (r1 note N3).``

### W2 — [wording] Add the new Known limit for glyphs outside the bundled fonts (task doc §8)

The deviation is accepted. After line 147 (Known limit 13) of the task doc, add:
`  14. Profile names with characters outside egui's bundled fonts (for example CJK) are drawn as boxes in the Settings window (egui's default missing-glyph policy); the menu (AppKit) shows them.`

## Rulings on the implementer's deviations

| item                                                         | ruling                                                                                                                                                                                                          |
| ------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `• connected` instead of `● connected`                       | accept; W1 gives the text                                                                                                                                                                                       |
| Known limit for non-Latin names                              | accept; W2 gives the text                                                                                                                                                                                       |
| `Outcome::Forgot` carries `status`                           | accept: the checkbox shows what is stored; T36 asserts it                                                                                                                                                       |
| a busy-time `[Discard, Cancel]` prompt doesn't regain `Save` | accept (Cancel and close again offers Save). Note: when the busy job is a Save, `Discard` closes the window but that Save still completes. defer: make the busy-time prompt text say so, in a follow-up UX task |

## Probes (new; the implementer's matrix rows P1–P20 rest on its evidence, not rerun at quick)

| probe                                                                                                    | result                                                                                               |
| -------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| PR1–PR1e AccessKit `SetValue` on disabled fields                                                         | bypass, F2                                                                                           |
| PR2 Duplicate while dirty                                                                                | edits dropped, F3                                                                                    |
| PR3, PR3b stale password retry after the username is changed back                                        | current password deleted, F1                                                                         |
| PR4 a stale `Saved` from a closed window reaches a reopened state before its `Load`                      | `busy` is cleared early; an edit typed before `Load` lands is replaced. Window is one job long: note |
| Delete during a pending Connect click (`active_profile` is `None` until the Helper reports `Connecting`) | read: Delete is allowed; covered by Known limit 7 (Connect chosen before the worker runs)            |
| Return/Escape, labels, masked AccessKit value, undo cleared                                              | read the tests (T47–T51); not rerun (quick)                                                          |

## Notes (non-blocking)

- PR4 stale results after close/reopen: _defer_ (follow-up task: tag jobs with a window generation and drop older results).
- `EguiWindow` is a concrete platform type, not behind a trait. _accept_: the tray already uses winit directly, and the file is coverage-excluded and review-by-reading like the rest of `platform/`.
- Claims: `deny.toml:21` and `0004…md:14` are cleared by `make security` exit 0 (impl evidence). `0005…md:22` is a revisit trigger. The code claim at `settings_model/mod.rs:579-581` (`buffers_mut` … `None`) is true of the function but unused in production, so it is covered by F2's fix.

## Commands run

| command                                                                                     | exit                             |
| ------------------------------------------------------------------------------------------- | -------------------------------- |
| `git fetch origin`                                                                          | 0                                |
| `git diff origin/dev...HEAD` (stat, per path)                                               | 0                                |
| `node scripts/test-evidence.mjs check --app app --task-doc …011-settings-window….md`        | 0 (reuse: no)                    |
| `node scripts/claims-scan.mjs`                                                              | 0                                |
| `make x CMD="cargo nextest run -p agent --test zz_rev011_probe --no-capture"` (first build) | 101 (probe compile error, fixed) |
| `make x CMD="cargo nextest run -p agent --test zz_rev011_probe --no-capture"`               | 0                                |
| `make x CMD="… -E 'test(/pr1/)'"`                                                           | 0                                |
| `make x CMD="… -E 'test(/pr1d\|pr1e/)'"`                                                    | 0                                |
| `make x CMD="… -E 'test(/pr3b/)'"`                                                          | 0                                |
