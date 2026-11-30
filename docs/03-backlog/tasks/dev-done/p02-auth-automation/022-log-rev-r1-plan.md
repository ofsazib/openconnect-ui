# 022 — review r1 (plan)

verdict: FAIL
mode: plan
pass_sha: 15e676d9e3a850708a4f49e8ae88b8d2fb360d70

Plan reviewed: `022-log-plan.md` (commit 3083d65; HEAD 15e676d adds only the orch log). Plan mode:
no code, tests, probes, `make` targets or 4.0 reuse check (nothing built). Full gate not run, by
policy. Read: task doc, plan, spec §F11/§F15, register FR-AUTO-002/004 and gap 8, tech spec §4,
architecture.md _Data_, app.md _Config and data_, general.md _Claims and guards_ / _Guards_, the
010 policy table (module docs on `origin/dev`, to rule on D1).

## Rulings on D1–D7

| # | ruling |
| --- | --- |
| D1 | **Change** (F1): `policy_active` = policy `Waiting` or `Attempting` only. `GaveUp` is not "resuming"; AC4 then requires the launch connect. |
| D2 | Accept. Write it into task §2 (F5). |
| D3 | Accept. Write it into task §2 (F5). |
| D4 | Accept, with the read-only `settings.toml` case stated and tested (F4). |
| D5 | Accept. |
| D6 | Accept. |
| D7 | Accept as Known limit 3; task §4c must be amended, it currently claims the menu `★` is labelled `default` (F5). |

## Checklist

| item | result |
| --- | --- |
| 1 Threat model / refusal shapes | pass — G1–G5 each have invariant, threat line, allow-list, refusing default, exact error variant; §8b N/A holds (not security_sensitive), its 64 KiB / unknown-key lines are T3/T6 |
| 2 Kinds | FAIL — F1 (policy states), F2 (`WaitingPolicy` inputs) |
| 3 Locks | N/A — no lock; ordering by the single worker channel |
| 4 AC → test rows | FAIL — F3 (§13 l.3 off/no-default cases not through the fake Helper), F4 (AC3 with read-only `settings.toml`), F1 (T31 lacks `GaveUp`) |
| 5 Known limits | FAIL — F4, F6 |
| 6 Siblings | FAIL — F6 (second Agent instance writes `settings.toml`) |
| 7 Doc fixes | FAIL [wording] — F5 |
| 8 Outbound order | N/A — no outbound call or job |
| 9 Known traps | pass — no stale text |

Self-review rows that failed my check: 2 (Kinds; F1, F2), 4 (Tests; F3, F4), 5 (Known limits; F4, F6), 6 (Siblings: "other writers of `settings.toml`: none"; F6), 7 (Doc fixes; F5).

## Findings (most severe first)

### F1 — D1 counts `GaveUp` as "a policy resuming"; AC4 then forbids nothing but the plan skips the connect

- Plan D1, `runtime/reconnect.rs` bullet, T31. `policy_active: !matches!(policy.state(), State::Idle)`
  makes `GaveUp` skip the launch connect. 010's start row (crates/core/src/reconnect/mod.rs:25, :36, :44)
  puts the policy in `GaveUp(r, 0)` for a recent drop with `AuthFailed` / `CertUntrusted` /
  `CertMismatch`: nothing resumes, no Tunnel runs. AC4: "with `connect_on_launch` on and no Tunnel
  running at start, exactly one user connect ... starts; with a Tunnel running or a policy resuming,
  none". The plan's reason ("would repeat the same failure") contradicts task §2: the launch connect
  is the click path, which brings 012's password prompt and 013's pin dialog — exactly what fixes
  those three reasons.
- Fixed: `policy_active = matches!(state, State::Waiting{..} | State::Attempting{..})`; D1 text
  updated; T31 rows: `Idle` → false; recent `Exited{was_connected, Failed}` → true; recent
  `Exited{AuthFailed}` (→ `GaveUp`) → false; sent once. New agent row
  `launch_flow.rs :: connects_after_policy_gave_up_at_start` → exactly one launch `Connect` frame.
- Class: every 010 policy state must be classified for the launch rule.

| policy state after first state | plan | should |
| --- | --- | --- |
| `Idle` | connect | connect |
| `Waiting` | skip | skip |
| `Attempting` | skip | skip |
| `GaveUp(AuthFailed / CertUntrusted / CertMismatch, 0)` | skip | connect |
| `Idle` after a `cancelled` drop marker | connect | connect (note N2) |

### F2 — `WaitingPolicy` has no deadline; probe row 2 and the state table disagree

- Plan state table: `tick ≥ deadline → HelperLate` exists only in `WaitingFirst`;
  `WaitingPolicy{p}` holds no deadline and its tick is "not in the table → Nothing". The Threat &
  Probe row "`FirstStateTaken` never comes (driver gone) → tick at deadline → `Skip(HelperLate)`,
  T11" is false: after the first state the rule waits forever, and a `FirstStateTaken` that
  arrives at any later time (minutes, hours) still yields `Connect(p)`, against §4c "attempted once
  the Helper answers, within 60 s, then dropped". `deadline()` for `WaitingPolicy` is unspecified,
  so `next_deadline` is undefined there.
- Fixed: `WaitingPolicy { profile, deadline }` keeps the start deadline; row
  `WaitingPolicy | tick at now ≥ deadline | Done | Skip(HelperLate)` (or a new tag
  `PolicyLate`, added to the closed `Skip` list); `deadline()` returns it in both waiting states.
  T11 adds: first state at `start + 10 s`, no verdict, tick at `start + 59.999 s` → `None`, at
  `start + 60 s` → skip, then `on_policy(false)` → `Nothing`.

| state × input | plan | should |
| --- | --- | --- |
| `WaitingFirst` × tick ≥ deadline | skip | skip |
| `WaitingPolicy` × tick ≥ deadline | Nothing (stuck) | skip |
| `WaitingPolicy` × `on_policy(false)` after 60 s | `Connect` | `Nothing` (already `Done`) |
| `WaitingFirst` × `on_policy(_)` | Nothing | Nothing |
| `deadline()` in `WaitingPolicy` | unspecified | `Some(start + 60 s)` |

### F3 — §13 l.3 asks each case "fake Helper, injected start"; off / no default / dangling only in core

- §13 l.3 lists the cases (connect_on_launch, default set, Tunnel running, policy resuming) through
  the fake Helper. T21–T23 cover on+default only; off, no default and dangling are in core T10/T13
  only, so the controller's build-time skip (`LaunchRule::new` in `Controller::new`) is never run
  with a real first state.
- Fixed: row `launch_flow.rs :: no_connect_when_off_or_no_default` (table: default + off; on with no
  `default_profile` (D3 file); dangling default id) → 0 `Connect` frames within `QUIET` after
  `FirstStateTaken`, and the `launch_connect_skipped` tag per row.

| case through fake Helper | plan row |
| --- | --- |
| on + default + Idle | T21 |
| Tunnel running | T22 |
| policy resuming | T23 |
| off + default | none |
| no default / D3 file | none |
| dangling default | none (T13 core, T20 save only) |

### F4 — Deleting the Default Profile while `settings.toml` is read-only: AC3 can't hold, no limit, no test

- D4 runs the reconcile "only while `profiles.toml` is writable", but says nothing when
  `settings.toml` itself is read-only (unknown key, bad type, too large) or the reconcile `save`
  fails with `Io`: AC3 "deleting the Default Profile clears both settings" can't hold, and the plan
  neither states it nor says what the Profile job's result and the `AppSnapshot` carry then.
- Fixed: Known limit 8 "With `settings.toml` read-only (or its write failing), deleting the Default
  Profile leaves `settings.toml` unchanged; the dangling id is read as unset (AC5) and cleared at
  the first save after the file is fixed." D4 says the Profile job still reports `Deleted` and the
  window keeps the settings error. Row `app_settings_worker.rs :: delete_default_settings_read_only`
  (unknown-key file; and a forced `Io` fail stage) → Profile deleted, settings bytes unchanged,
  snapshot `read_only` / error set, no star in the menu (id now dangling).

| reconcile precondition | plan |
| --- | --- |
| `profiles.toml` read-only | stated (no write) |
| `settings.toml` read-only | missing |
| `settings.toml` write `Io` failure | missing |
| default deleted, settings writable | T19 |
| other Profile deleted | T19 |

### F5 — [wording] Doc fixes rows without exact text; rulings not carried into the task doc

Replace the plan's row "task doc §8 (orchestrator) | — | add Known limits 3, 4, 7" and the
threat-model row with these exact rows (task doc = `docs/03-backlog/tasks/p02-auth-automation/022-default-profile-and-connect-on-launch.md`):

| file:line | old | new |
| --- | --- | --- |
| task doc §2, bullet "On Agent start" | `a Tunnel already running or a policy resuming (010) → do nothing;` | `a Tunnel already running (first state Connecting, Connected or Disconnecting) or a policy resuming (010: the Reconnect policy is Waiting or Attempting after it took the first state) → do nothing;` |
| task doc §2, Menu bullet | `` Menu (009): the Default Profile's item shows `★ <name>`. `` | `` Menu (009): the Default Profile's item writes its name `★ <name>` in each label form (`★ Work`, `Disconnect ★ Work`, `Cancel reconnect ★ Work`). `` |
| task doc §2, `ocui-core::settings` bullet, after "a missing file → defaults." | — | `` `connect_on_launch = true` with no `default_profile` is read as off and written `false` on the next save; a `default_profile` that matches no Profile is cleared after the next write of `profiles.toml` or `settings.toml`. `` |
| task doc §4c Accessibility | `` the `★` has the accessible label `default`; checkbox and button labelled. `` | `` the Settings list's `★` has the accessible label `default`; the menu's `★` is part of the muda item text (Known limit 3); checkbox and button labelled. `` |
| task doc §8 Known limits, after 2 | — | `3. The menu's ★ has no separate accessible label (muda item text, no platform code); VoiceOver reads the glyph's name.` / `4. The settings.toml read checks symlink_metadata, then the opened handle; a swap between the two is followed once (the user's own 0700 folder). Writes never follow a link.` / `5. Prompts of 012/013/018/020 at launch arrive when those tasks hook the connect path.` / `6. With settings.toml read-only or its write failing, deleting the Default Profile leaves settings.toml unchanged; the id is read as unset and cleared at the first save after the file is fixed.` / `7. Two Agent instances both write settings.toml; each write is a whole-file rename, the last one wins.` |
| `docs/01-technical-specs/05-security/threat-model.md:23` | `` Agent ⇄ `profiles.toml`. `` | `` Agent ⇄ `profiles.toml` and `settings.toml`. `` |
| `threat-model.md:29` | `` - `profiles.toml` (and later, imported AnyConnect XML / command lines). `` | `` - `profiles.toml`, `settings.toml` (and later, imported AnyConnect XML / command lines). `` |
| `threat-model.md:39` | `` `profiles.toml`, openconnect output `` | `` `profiles.toml`, `settings.toml`, openconnect output `` |

### F6 — [wording] Sibling writer of `settings.toml` missing

The Siblings row "other writers of `settings.toml` | — | none" ignores task §8's two Agent
instances. Replace with: `| a second Agent instance (task §8) | writes settings.toml | atomic rename, last write wins; no lock | Known limit 7 (F5 text) |`.

| writer of `settings.toml` | listed |
| --- | --- |
| `AppCore::run` (app jobs) | yes |
| `AppCore::reconcile` | yes |
| hand edit by the user | yes (G1) |
| second Agent instance | no |
| a future 024 hotkey | read only (limit 6) |

## Notes (non-blocking)

- N1 accept: G3 refusal (`on_launch_connect` → `[]`, e.g. a user click pending) logs nothing; consider a `Skip::NotIdle` tag so every launch outcome logs one line.
- N2 accept: a drop the user cancelled (010 `cancelled` marker) leaves the policy `Idle`, so connect on launch still connects the default at the next start — the user's explicit setting; worth one line in D1.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git log --oneline -3` | 0 |
| `git rev-parse HEAD origin/dev` | 0 |
| `git diff --stat origin/dev...HEAD` | 0 |
| `git grep -n "settings.toml" origin/dev -- crates` | 1 (no hits) |
| `git grep -n "profiles.toml\|reconnect.toml" origin/dev -- README.md docs/01-technical-specs` | 0 |
| `git grep -n -A8 "pub enum TunnelState" origin/dev -- crates/core/src/ipc` | 0 |
| `git grep -n "GaveUp" origin/dev -- crates/core/src` | 0 |
