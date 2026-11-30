# Task 032 — implementer round 3b (after the 027 merge 9a220a1)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo check --workspace --all-targets --locked"` (merged tree, before the fix: E0004 at `settings_model/mod.rs:879`) | 101 | 40638d3 |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --locked -- -D warnings"` | 0 | fdfb4ea |
| `make x CMD="cargo nextest run --locked --no-fail-fast -p ocui-core -p agent -E 'package(ocui-core) \| (package(agent) & (kind(lib) \| binary(menu_flow) \| binary(settings_flow) \| binary(history_worker) \| binary(reconnect_flow) \| binary(settings_worker)))'"` | 100 (1055/1057; the 2 failures are KF-003 and KF-005, both on `origin/dev`) | fdfb4ea |
| `make x CMD="cargo nextest run --locked --no-fail-fast -p helper -E 'test(/killswitch/) \| binary(killswitch_e2e)'"` | 0 (24/24) | fdfb4ea |

Files edited: `crates/core/src/settings_model/mod.rs`, `crates/core/src/settings_model/kill_switch_tests.rs`, `crates/core/src/ui_model/mod.rs`, `crates/core/src/ui_model/kill_switch_tests.rs`, `crates/core/src/notify/tests.rs`, `docs/03-backlog/known-failures.md`.

## Not run

| what | why |
| --- | --- |
| `make test` (writing run), full helper / agent suites | run: quick; the orchestrator named the set above |
| `agent profiles::tests::menu_profiles_outcomes` green | KF-005: fails on `origin/dev` (1 MiB + 1 file is under the 2 MiB cap of task 026); file untouched by 032 |
| `ocui-core::boundaries core_has_no_os_or_runtime_dependency` green | KF-003: fails on `origin/dev` (`quick-xml`, task 033); 032 adds no core dependency (`crates/core/Cargo.toml` equal to `origin/dev`) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| E0004: `sheet_passes` lacked `SetKillSwitch` / `SetAllowLan` (027 added the arm lists, 032 the variants) | exhaustive allow-list of `SettingsMsg` | `busy_passes`, `read_only_passes`, `prompt_passes`, `sheet_passes`, `confirm_passes`, `update` | both refused like the other Profile edits (sheet arm added); `kill_switch_toggles_refused_by_every_filter` (5 filters × 2 messages, plus sheet-open behaviour) |
| clippy `too_many_lines` (101/100) in `SettingsState::update` and `UiModel::view` after the keep-both merge | merged arms push a function over the line cap | both functions | `on_close_requested` and `head_items` extracted (no behaviour change; existing tests pass) |
| menu head: 027's `Traffic` and 032's `Turn Off Kill Switch` both "follow the status line" | closed list of head items | `MenuId` parse/Display (both ids present), `on_click` arm, `head_items` order | `kill_switch_item_and_traffic_line_exclusive` (Active/Degraded × 5 states: exactly one at `items[1]`, the other absent) |
| `notify::tests::refused_connect_table` / `refused_connect_sign_in_rows` failed: `UiNotice::ALL` has 11 since 032's `KillSwitchFailed` (pre-merge defect, file untouched by the merge) | tests enumerating `UiNotice::ALL` | `grep -rn "ALL.len()" crates` | row `KillSwitchFailed → "kill switch could not be set up"` added, count 10 → 11 |
| `known-failures.md` KF-011 said "Same run and pattern as KF-009" after the renumbering (KF-009 is now the `hostile` BrokenPipe row) | stale cross-reference after renumber | all KF rows of 032 (KF-007..KF-012) | KF-011 now points to KF-010 |

## Notes

| item | detail |
| --- | --- |
| merge resolutions checked | controller.rs (`UiMsg::KillSwitch` arm, `Effect::KillSwitchOff`), `SettingsView` fields, `UiModel` fields, `MenuId` parse/Display/doc list, architecture.md (`history.jsonl` + `killswitch.toml` both kept), settings view (kill-switch section stays in the Profiles-tab editor; History tab renders without it): correct |
| claims list | `head_items` docstring "status line, then `Traffic`, the note, `Cancel sign-in` and `Turn Off Kill Switch`, each only while its condition holds" \| cleared by `kill_switch_item_and_traffic_line_exclusive`, `traffic_line_only_while_connected`; `on_close_requested` docstring \| cleared by existing close/prompt tests |
| for the orchestrator | historic logs (r1–r3, plan r2 note) keep the pre-renumber KF ids; the orch log records the mapping |
