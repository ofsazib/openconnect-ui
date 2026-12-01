verdict: FAIL
mode: normal
pass_sha: 5051f9917d302d4b7f0e75875f438e8f36cda509

# 022 — review round 1

run: quick · task 022 · branch `task/022-default-profile-and-connect-on-launch` · base origin/dev (0 commits behind; `merge-recheck --pre-review` → `continue`)

Full gate not run, by policy; scoped to the diff via test-related → at run level quick, test-related is not run either.
Not run: preflight, test-related: run level quick. The reviewer ran no tests (AGENT-RULES → Run level, quick); test evidence is the implementer's _Commands run_ (022-log-imp-r1.md, f732685: 392 passed over every new and changed 022 binary/module) and the final-runs row at d6ef4e1 (022-log-orch.md:24: fmt, clippy, make security 0; scoped nextest 417/418, the one failure `menu_profiles_outcomes` = known (KF-005); KF-003 known). HEAD 5051f99 differs from d6ef4e1 only in docs/log files; merge 45b9089 brought no `crates/agent` / `crates/core` change.

## 4.0 reuse check (app)

```
reuse: no
reason: HEAD changes docs/03-backlog/known-failures.md since the report's head, not only the task's own log files (condition 3)
retried:
```

New-test and 4.2 runs: not run (quick). No race/concurrency test is retried (none listed under `retried`).

## Findings (most severe first)

All findings are `[wording]` or `[process]`: code and tests were read against the plan, every AC, §8, §13 line and Guard G1–G5 has a named test with matching assertions, and no code defect was found.

### F1 [wording] The closed list of "policy resuming" / "Tunnel running" states in two code comments and task doc §2 is stale after the 014/018 merges

- What's wrong: the driver (`crates/agent/src/runtime/reconnect.rs` `first_taken`) reports `policy_active = true` for `Waiting`, `Attempting`, `Suspended`, `Resuming`, `Offline`, and `LaunchRule::on_first_state` treats `AwaitingOtp` as a running Tunnel (implementer's logged decisions, tested by `first_state_taken_reports_policy`, `launch_rule_table`, `no_connect_when_tunnel_running`, `suspended_at_start_resumed_by_policy`). Three texts still state the older two-item / three-item lists.
- Replacements:
  - `crates/core/src/launch.rs:6-7`: `` `policy_active` is `true` while the policy is //! `Waiting` or `Attempting`) `` → `` `policy_active` is `true` while the policy has a run for a Profile: `Waiting`, `Attempting`, or task 014's `Suspended`, `Resuming`, `Offline`) ``
  - `crates/agent/src/runtime/mod.rs:87`: `` /// while the policy is `Waiting` or `Attempting` after it. `` → `` /// while the policy is `Waiting`, `Attempting`, `Suspended`, `Resuming` or `Offline` after it. ``
  - `docs/03-backlog/tasks/p02-auth-automation/022-default-profile-and-connect-on-launch.md:45-46` (orchestrator): `(first state Connecting, Connected or Disconnecting)` → `(first state Connecting, AwaitingOtp, Connected or Disconnecting)`; `(010: the Reconnect policy is Waiting or Attempting after it took the first state)` → `(010/014: the Reconnect policy is Waiting, Attempting, Suspended, Resuming or Offline after it took the first state)`.
- Class: closed lists in prose that a merged task widened. Siblings checked:

| shape | result |
| --- | --- |
| `launch.rs` module table rows 17-18 | current (lists AwaitingOtp, Suspended) |
| `reconnect.rs` module docs (task 022 paragraph) | current (lists the five states) |
| `controller.rs` task 022 paragraph | no state list; ok |
| `ui_model/mod.rs` `on_launch_connect` docs | current (`Idle`/`Exited`/`Suspended`, view none/`GaveUp`) |
| `Skip::TunnelRunning` / `Skip::PolicyResuming` docs | TunnelRunning current; PolicyResuming says "(task 010)" only — acceptable, no list |
| `launch.rs:6-7`, `runtime/mod.rs:87`, task doc §2 | stale (this finding) |

### F2 [process] The final runs at d6ef4e1 are missing from the impl log (list item 5)

- `022-log-imp-r1.md` ends with "Not run — after merge 86e06fa: … `make security` … a _Final runs_ spawn runs them"; its latest `make security` row is at b2efb6f (before the 013/015/018/019/020/025/026 merge). The final-runs result exists only in `022-log-orch.md:24`.
- Closes it: append to `022-log-imp-r1.md` a `## Commands run — final runs` table with the rows `make x CMD="cargo fmt --all --check"` | 0 | d6ef4e1; `make x CMD="cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 | d6ef4e1; the scoped `cargo nextest run …` | 100 (417/418; the one failure `profiles::tests::menu_profiles_outcomes` = KF-005) | d6ef4e1; `make security` | 0 | d6ef4e1.

### F3 [process] Claims list not written up as `line | cleared by` (list item 4)

- The impl log's "claims list" Notes rows summarise the scan; `node scripts/claims-scan.mjs` now lists 85 lines. Closes it: run `node scripts/claims-scan.mjs` and add the table; the three non-log lines and how they clear (checked by this review):

| line | cleared by |
| --- | --- |
| `threat-model.md:52` (Tampering row, adds `settings.toml`) | G1 decoder; `app_settings_store.rs` T3–T6, `codec_tests.rs::refused_shapes` |
| `known-failures.md:13` (KF-005, "022 changes only a doc comment in that file") | `git diff origin/dev...HEAD -- crates/agent/src/profiles.rs` → 1 doc-comment line |
| task doc `:110` (Known limit 4, "Writes never follow a link") | by construction: `store.rs` `write_atomic` removes the temp name, creates it `create_new` (O_EXCL, does not follow a link), renames over `settings.toml` (replaces a link) |

### F4 [process] Plan Test table rows T19b and T27 describe assertions the tests don't make (list item 5)

- T19b row 1 (`022-log-plan.md:217`) says the snapshot after the delete has `read_only == Some(UnknownKey{..})`; the code sends no snapshot while `settings.toml` is read-only (`AppCore::after_job` → `None`, module docs) and `delete_default_settings_read_only` asserts `None`. The window still shows the error (the start / `Load` snapshot already carries `read_only`).
- T27 (`022-log-plan.md:228`) says "while gated, `Controller::handle(Tick)` returns"; `app_job_runs_on_worker_and_ui_stays_responsive` asserts the save's thread name is `settings-worker` and that the sender queues a second job while the save is stalled (no Controller).
- Closes it: row text → T19b row 1: "`after_job` → `None` (nothing to clear while read-only), `settings.toml` bytes unchanged"; T27: "save runs on `settings-worker` (thread name); `send`/`send_app` return while the save is gated; replies in queue order".

## Plan diff (step 3)

Steps 1–9 followed; design matches with the logged deviations (no `Encode` variant, `answered: Option<AppSeq>`, painted `★`, `Decision` return types, `Make Default` after `Save`/`Revert`). The Settings `★` is drawn before the name (plan: "after the name"); `settings_view.rs` module docs say "before" — cosmetic, accepted. Guards G1–G5: G1 parsed `DeTable` walk with unknown-key test (`zz_test_key`), G2 closed state table + `done_ignores_every_input`, G3 `matches!` closed list + 17-row `launch_connect_only_when_idle`, G4 exhaustive matches (compile) + `new_messages_in_the_filters`, G5 `AppCore::run` + `set_default_and_refusals` / `read_only_file_refuses_app_jobs`. None is a regex over source.

## Checks (step 5)

| check | result |
| --- | --- |
| a ACs | AC1 T1–T7 (+`refused_shapes`, `cap_64_kib_both_sides`); AC2 T15/T16/T18; AC3 T17/T19/T19b; AC4 T10/T21/T21b/T21c/T22/T23 (+Suspended rows); AC5 T13/T20/T21b; AC6 T11/T11b/T24. FR-AUTO-002, FR-AUTO-004 each have ACs. |
| a2 Test table | sources listed first (§6 ×6, §8 SSO / two instances / KL5, §13 ×6, §9b ×4, G1–G5); differences only F4 (row text) |
| b §13 | every line has tests; T34 / T36 N/A hold (not security_sensitive; no secret in the diff) |
| c Out of scope | no hotkey, no Trusted network check, no wake/network-join connect |
| d Invariants | Helper command set: no IPC change. VPN credentials: none read/stored/logged by the diff (`settings.toml` = id + bool, T1 exact text). Baseline: new stored data validated (G1, 64 KiB cap), log lines carry ids/tags only (T30) |
| e Provisioning | N/A — no external provisioning |
| f Spec match | Default Profile, Connect on launch, Profile, Tunnel, Reconnect policy, Helper used as in the spec; labels `★ Work`, `Disconnect ★ Work`, `Cancel reconnect ★ Work`, `Connects <name> when the app starts` match §2 |
| g Standards | no new `unwrap`/`expect` outside tests; `#[allow]`s name rule + reason; file I/O on `settings-worker` after start-up (start-up read on main before the loop, 001's rule); no new dependency |
| h Security | `make security` 0 at d6ef4e1 (orch log; see F2); not security_sensitive / data_loss |
| i Docs | architecture.md, tech spec §4, threat model, crate docs updated; claims see F3; stale lists F1 |
| k Tags | F1 code right, exact replacements given → `[wording]`; F2–F4 closed-list items 4/5 → `[process]` |

## Probes (4b)

Plan matrix probes: each maps to an implementer test that ran green (f732685 / d6ef4e1); not rerun (quick). Own probes: read against the code, not run (quick).

| probe | expected | result |
| --- | --- | --- |
| user click between first state and verdict | one Connect (the click), `not_idle` | `launch_refused_logs_not_idle` (evidence) |
| verdict never / late | `helper_late`, later verdict → nothing | T11b (evidence) |
| Helper up at 5 s | one launch Connect | `connects_when_helper_comes_up_within_60s` (evidence) |
| `settings.toml` symlink / dir | `NotRegularFile`, read-only | `non_regular_paths_are_refused` (evidence) |
| Quit before verdict | no Connect | `quit_before_verdict_no_connect` (evidence) |
| own: `Suspended` link → `on_click` toggles a Disconnect? | no: `busy()` false for `Suspended`, `active()` None | read; `suspended_unknown_profile_launch_connects` (evidence) |
| own: `[default_profile]` table / `default_profile.x = 1` / `schema_version = 1.0` | `WrongType` | read (`as_str` / `integer` → `Other`), not run |
| own: temp name pre-created as a symlink | `remove_file` drops the link, `create_new` O_EXCL never follows | read, by construction |
| own: settings snapshot with failed write → `self.app` | old settings kept (store state unchanged before rename) | read; `interrupted_save_keeps_old_file` (evidence) |
| own: window open between start and verdict, file turned unreadable | `Load` snapshot = defaults → re-check `settings_changed`, no connect | read; consistent with "read-only → defaults" |

## Notes (non-blocking)

- accept (flag: wait): Known limit 4 — a FIFO swapped in between `symlink_metadata` and `File::open` would block the start-up read on the main thread; user's own 0700 folder, limit documented.
- accept: an external edit that makes `settings.toml` invalid while the app runs is overwritten by the next save (the store re-reads only on `Load`), same as 001's `profiles.toml` pattern.
- accept: architecture.md says `settings.toml` is "versioned serde"; the codec is a `toml::de::DeTable` walk with a hand-written encoder (same phrasing as the `reconnect.toml` line).
- known: KF-005 (`menu_profiles_outcomes`), KF-003 — not triaged.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git diff --stat origin/dev...HEAD` / `git diff origin/dev...HEAD -- <files>` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc docs/03-backlog/tasks/p02-auth-automation/022-default-profile-and-connect-on-launch.md` | 1 (reuse: no) |
| `git rev-list --count HEAD..origin/dev` | 0 (0) |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) |
| `git diff --stat f732685 45b9089`; `git diff d6ef4e1 HEAD --stat` | 0 |
| `node scripts/claims-scan.mjs` | 0 (85 lines) |
