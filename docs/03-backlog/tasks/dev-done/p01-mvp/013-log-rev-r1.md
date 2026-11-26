# 013 — review, round 1

verdict: FAIL
mode: normal
pass_sha: d3bd2296d66283ef214b5636172e151af95b24ad

run: quick · round 1 · security_sensitive: true (the security pass runs separately: 013-log-rev-r1-sec.md)

Full gate not run, by policy. At run level quick the reviewer runs no tests and no make test or
check target (AGENT-RULES _Run level_). The implementer's _Commands run_ rows at 8c2b274 are the
test evidence: fmt, clippy, nextest -p core/agent/helper/test-support with 694 passed, doctests,
`make security` exit 0. Probes below are traced through the source and the egui 0.37.0 source.
Each one is marked "not run (quick)".

## 4.0 reuse check (app)

| line | value |
| --- | --- |
| reuse | no |
| reason | no report: .test-evidence.json is missing (condition 1) |
| retried | (empty) |

Tree dirty at review time: the orchestrator's `013-log-orch.md` and `013-log-usage.md` are modified.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Findings (most severe first)

### F1 — The probe pin is bound to the Profile id, not the server that presented it. A server edited during the probe or the run gets the old server's pin (Guard 2)

- Where: `crates/agent/src/runtime/probe.rs:36-41,47` (`ProbeOutcome::Pin(ProfileId, Fingerprint)`, no server). `crates/core/src/trust_model/mod.rs` `step`, the `(Idle, ProbePin{id, pin})` arm and the `Exited{CertMismatch|CertUntrusted}` arm. Both arms build the `Subject` and its `server` from the **current** Profile list. `TrustEffect::StorePin.server` is that current server, so the worker's compare-and-set (`settings_worker.rs` `pin_job`) compares the current server with itself.
- What's wrong: the plan's G2 invariant is "a pin is stored only … for the server it was presented by", and AC3 is "the trust dialog shows the Profile name, host and the exact pin". The path that breaks both:
  1. Click a pinless Profile X with server A. The probe runs (up to 20 s).
  2. Settings stays editable while the probe runs (`fields_enabled` does not look at the menu's pending click). Change X's server to B and Save.
  3. `ProbeDone(Pin(X, pinA))` arrives. The dialog shows `X · B` with pinA. Trust stores `Pin{server: B, expected: None, pin: pinA}`, and the CAS passes.
  T48 covers only an edit made **after** the dialog opened.
- Exited sibling: X is connected to A with pin S and its server is edited to B in Settings (`Keep` keeps S). The run ends with `CertMismatch{P}` (P comes from A). The alert opens. Trust New Key stores P for B.
- Effect: fails closed (the next connect to B gets the loud alert), not a silent accept. But the user is asked to trust host B with a key B never presented, and the guard's absolute claim is false.
- Reproduced: by reading only, not run (quick). The trace is above. `needs permanent test`.
- Fixed looks like:
  - Probe path: `ProbeOutcome::Pin` and `TrustInput::ProbePin` carry the `ServerUrl` that was probed.
  - The trust model ignores the pin, or gives `Notice(PinNotSaved)` or a re-probe, when the current Profile's server differs. The `StorePin.server` is the probed one, so the CAS refuses with `Changed`.
  - Exited path: either the Agent remembers the `ServerUrl` of the last `Connect` it sent per Profile (in `connect_frame`'s callers) and uses it the same way, or the G2 claim is reworded and the case gets a Known limit in the plan and in task doc §8.
- Class: a trust decision bound to an identifier (Profile id) instead of the subject it is about (the server that presented the key).

| shape | result (by reading) |
| --- | --- |
| server edited in Settings after the dialog opened (T48) | refused: `Changed`, `PinNotSaved` |
| Profile deleted after the dialog opened (T48) | refused: `Gone` |
| server edited during the probe, before `ProbeDone` | **gets through**: dialog shows the new host, and the old server's pin is stored |
| server edited while connected, then `Exited{CertMismatch}` → Trust New Key | **gets through**: the old server's pin is stored for the new server |
| server edited while connected, then `Exited{CertUntrusted}` with no stored pin | **gets through**: first-use dialog for the new host with the old server's pin |
| pin set by another flow during the probe | refused: `find(..).filter(no pin)` → Idle |
| Profile deleted during the probe | refused: `find` → None → Idle |

Probe to add as a permanent test (agent `tests/trust_flow.rs`, using the existing harness):

```rust
#[test]
fn server_edited_during_the_probe_is_not_trusted_for_the_new_server() {
    let (mut h, ids) = harness(&[("Work", "alice", None)]);
    let work = ids[0];
    // hold the fake Helper's ProbeFingerprint reply (gate) while Settings edits the server
    h.click(work);
    h.handle(UiMsg::Menu("settings".into())); settle(&mut h);
    h.handle(UiMsg::Settings(SettingsMsg::Select(work))); settle(&mut h);
    match h.ctl().settings_form().unwrap().server { Text::Edit(s) => *s = "other.example.com".into(), _ => panic!() }
    h.handle(UiMsg::Settings(SettingsMsg::Save));
    h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_)));
    // release the probe reply carrying P (presented by vpn.example.com)
    h.pump_until(|m| matches!(m, UiMsg::ProbeDone(..)));
    if h.ctl().trust_view().is_some() { h.trust(TrustMsg::Trust); h.pump_until(|m| matches!(m, UiMsg::SettingsDone(_))); }
    assert_eq!(h.stored_pin(work), None, "old server's pin stored for the new server");
}
```

### F2 — Cmd+Return and Ctrl+Return press a focused `Trust and Connect` / `Trust New Key` (Guard 2, §4c keys)

- Where: `crates/agent/src/ui/trust_view.rs:34-41`. It runs `i.consume_key(Modifiers::NONE, Key::Enter)` and the same for Escape.
- What's wrong: egui 0.37.0 matches the modifiers with `Modifiers::matches_logically`, which calls `cmd_ctrl_matches` (`egui-0.37.0/src/data/input/modifiers.rs:211-219,312-315`). A `NONE` pattern consumes an event only when `!ctrl && !command`. Shift and Alt are ignored, so they are consumed. Cmd+Return and Ctrl+Return are **not** consumed and stay in the frame's events. Then `context.rs:1758-1764` sets `FAKE_PRIMARY_CLICKED` on the focused widget when `input.key_pressed(Key::Enter)`. `key_pressed` (`input_state/mod.rs:767-785`) ignores modifiers.
- Bypass: Tab to `Trust and Connect`, then Cmd+Return, gives `[Trust]`. The same works on `Trust New Key` once the box is ticked. §4c and §8b Guard 2 say Return never trusts, and that trusting needs a click or Tab then Space.
- Reproduced: by reading the egui source, not run (quick). `needs permanent test`.
- Fixed looks like:
  - Remove every pressed `Event::Key { key: Enter | Escape, .. }` whatever its modifiers, for example `i.events.retain(..)` or a loop over `count_and_consume_key` with each modifier set, and send `Cancel`.
  - Add T52 rows: focus on the trust button, then Cmd+Return, Ctrl+Return, Shift+Return, Alt+Return and Cmd+Shift+Return each give `[Cancel]` and never `Trust`. Do the same on the Replace view with the box ticked.
- Class: a key filter matched with a wider modifier rule than the widget's own key handling (allow-list `NONE` vs `key_pressed` with any modifiers). The guard's line that let it through is the `consume_key(Modifiers::NONE, …)` pattern at `trust_view.rs:36-37`.

| shape (button focused) | result (by reading egui 0.37.0) |
| --- | --- |
| Return | consumed → `Cancel` (T52) |
| Shift+Return | consumed (shift ignored) → `Cancel` |
| Alt+Return | consumed (alt ignored) → `Cancel` |
| Cmd+Return (mac `command`) | **not consumed → fake click → `Trust`** |
| Ctrl+Return | **not consumed → fake click → `Trust`** |
| Cmd+Shift+Return | **not consumed → `Trust`** |
| Escape with any modifier | not consumed when Cmd or Ctrl is held, but Escape never fake-clicks: no trust |

Probe to add as a permanent test (in `trust_view.rs` tests):

```rust
for m in [Modifiers::COMMAND, Modifiers::CTRL, Modifiers::MAC_CMD | Modifiers::COMMAND, Modifiers::COMMAND | Modifiers::SHIFT] {
    let mut h = harness(first_use());
    h.get_by_label("Trust and Connect").focus(); h.run();
    h.key_press_modifiers(m, Key::Enter); h.run();
    assert!(!h.state().sent.contains(&TrustMsg::Trust), "{m:?}");
}
```

## Guard 4 deviation (asked by the orchestrator)

The derived rule holds Guard 4. The rule: `FingerprintPlan::Clear` iff the form has no fingerprint and the baseline has one (`settings_model/mod.rs:936-942`). Only these code paths write `form.fields.fingerprint` or `baseline.fingerprint`:

- `ClearFingerprint` sets the form to `None` (`:725`).
- `select`, `add` and `deselect` set both (`:851,870,885`). `on_saved` calls `select`.
- `revert` copies the baseline into the form.
- `Pinned` for the selected Profile sets both (`:1045-1046`).

So "form None over baseline Some" happens only after `Clear` with no reset since. The only difference from the plan's flag is a refused Save (`on_save_refused` resets nothing): `Clear` stays in force, which matches what the form still shows. That is no weaker. Pin-then-stale-Save holds by `Keep` reading the stored pin at run time (`settings_worker.rs:323-331`). T62 core covers Keep (pinned and pinless), Clear, Clear+Revert, Clear+Pinned and New. accept.

## Probe table (traced, not run: quick)

| # | probe | expected | result |
| --- | --- | --- | --- |
| P1–P3 | concurrency / Busy / hostile frames | per plan | read `tunnel.rs` probe rows, `message.rs` `ProbeBody` `deny_unknown_fields`, `hostile.rs` T33: hold by construction; implementer's run green |
| P4 | Return / Escape / Tab+Return on trust window | Cancel | holds for unmodified keys; **Cmd/Ctrl+Return bypass → F2** |
| P5 | `TrustNewKey` unconfirmed, `Trust` in Details | nothing | holds: only two arms emit `StorePin` |
| P6 | spoof after TLS line | ignored | holds: latch checked first in `Parser::line` / `stderr_shape` |
| P7 | Profile edited between dialog and store | `PinRefused` | holds after the dialog opens; **edit before `ProbeDone` / during the run → F1** |
| P8 | re-sent `Exited` | one alert | holds: `last_exit` set before the state match |
| P9 | `Exited{CertMismatch}` then 010 | no attempt | unchanged 010 give-up; driver also `NoFingerprint` for pinless |
| P10 | shutdown mid-probe / quit mid-dialog | reaped / nothing stored | holds: `StopProbe` cancel → SIGKILL + reap; `Quit` → Idle |
| P11 | `PROBE_PIN` reply, bad pin | no dialog | holds: `Fingerprint` type on decode; `PROBE_PIN` arms in Helper, probe.rs, trust model |
| P12 | planted password near probe | absent | holds by construction: `ProbeBody`/`TunnelCommand::Probe` have no `Secret`; `AuthInput::None` no stdin flag; stdin dropped unwritten |
| R1 | new direct `Request::Connect` in agent src (Known limit 14) | only `connect_frame` | holds: `grep -rn "Request::Connect" crates/agent/src` → `connect.rs:89` only (others are test decodes) |
| R2 | Settings editable while probing | — | yes (`fields_enabled` ignores the menu): the precondition of F1 |

## Notes (non-blocking)

- accept: the `Exited{CertMismatch}` row with **no** stored pin opens the first-use dialog, not the loud alert. Example: the user cleared the pin and then restarted the Agent while the Helper still holds that `Exited`. The user still has to click Trust.
- accept: `TrustState`/`Subject` derive `Debug` with name, host and pins. Nothing logs them (`grep tracing crates/agent/src/ui/controller.rs` trust events carry ids and kinds only).
- note: `Exited` → `Probing` publishes `Idle`. A reconnect `Waiting` for another Profile can't overlap a probe click because the items are frozen while a click is pending. Not probed further.
- claims-scan: 84 lines (implementer listed 77; the difference is orchestrator-applied task doc §8 limits, cleared as Known limits where written).

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git log --oneline origin/dev..HEAD`, `git diff --stat origin/dev...HEAD`, `git diff origin/dev...HEAD -- <files>` | 0 |
| `git rev-parse HEAD` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc docs/03-backlog/tasks/p01-mvp/013-server-fingerprint-pinning-on-first-connect-with-a-loud-mismatch-warning.md` | 1 (reuse: no) |
| `node scripts/claims-scan.mjs` | 0 |
| `grep` over egui-0.37.0 source (`context.rs`, `input_state/mod.rs`, `data/input/modifiers.rs`) | 0 |
