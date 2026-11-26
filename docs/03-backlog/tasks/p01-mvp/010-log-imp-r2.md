run: quick

# 010 — implementer round 2 (fix, full, approach: change)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`, origin/dev not moved) | 68bd83a |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core --no-fail-fast -E 'test(reconnect) \| test(tunnel) \| test(ipc::) \| test(ui_model::)'"` | 0 (91 passed) | 68bd83a (clean tree) |
| `make x CMD="cargo nextest run -p agent --no-fail-fast --lib --test menu_flow --test reconnect_flow --test profiles_startup"` | 0 (76 passed) | 68bd83a (clean tree) |
| `make security` | 0 (all scanners passed) | 68bd83a |
| `node scripts/claims-scan.mjs` | 0 (90 lines, all under `docs/03-backlog/`) | 68bd83a |
| red check: trigger marker condition disabled, `cargo nextest run -p ocui-core -E 'test(cancelled_drop)'` | 100 (T32, T33 fail), restored | 68bd83a + uncommitted (reverted) |
| red check: driver builds `Policy::new(None)`, `cargo nextest run -p agent --test reconnect_flow -E 'test(restart_after) \| test(marker_read)'` | 100 (T34, T35 fail), restored | 68bd83a + uncommitted (reverted) |

Files edited: `crates/core/src/reconnect/{mod.rs,marker.rs,marker_tests.rs,tests.rs}`, `crates/agent/src/runtime/{reconnect.rs,reconnect_tests.rs}`, `crates/agent/src/ui/{controller.rs,tray.rs}`, `crates/agent/src/{main.rs,profiles.rs}`, `crates/agent/tests/{menu_flow.rs,reconnect_flow.rs}`, `docs/03-backlog/tasks/p01-mvp/010-log-plan.md` (_Fix Round 2_, G1 row, G5 row, Known limits 10–11).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F1 | a user stop intent that the Helper's state doesn't carry, seen by the resume rule after an Agent restart | `Cancel` × {`Waiting`, `Attempting` unsent, `Attempting` sent, `Idle`, `GaveUp`}; `Quit` while `Waiting`; user Disconnect racing the drop; `UserConnect` then a new drop; same state re-sent; resubscription re-delivering the cancelled drop after another state; `grep -rn 'Input::Cancel\|DriverMsg::Cancel\|CancelReconnect' crates` (controller `run` is the only sender) | Cancel rows fixed (marker); Quit / race resume by design (§4c, Known limit 9); T32, T33, T34 (parametrized tables) |
| pattern added: a file read at start (marker `load`) | external input read from the data directory | `grep -rn 'fs::read\|File::open\|symlink_metadata' crates/core/src crates/agent/src`: Profile store `read_file` (unchanged; `fs::metadata` + `is_file` + size cap), logging dir code (unchanged), marker `load` (new: `symlink_metadata`, regular file, 1024-byte cap, `deny_unknown_fields`) | T30 (16 refusal rows + non-UTF-8 + size boundary), T31, T35 (each read case through the driver) |
| pattern added: error mapping of marker outcomes | closed table in `runtime/reconnect.rs` docs | every `MarkerError` variant (`TooLarge`, `NotRegularFile`, `Malformed`, `UnsupportedVersion`, `Io`), `Ok(None)`, no dir, failed blocking task | T35 (load), T36 (save failure) |

## Notes

| item | detail |
| --- | --- |
| approach | safe by construction in the core: `Policy::new(cancelled)` is the only constructor (`Default` and the no-argument `new` removed); the trigger arm refuses `(p, at) == cancelled`; the `Cancel` arm is the only writer and emits `Effect::RememberCancel` in the same step. Persistence: guard G5 (parsed check) with Known limit 11 |
| marker location | `reconnect.toml` next to `profiles.toml` (`~/Library/Application Support/<bundle id>/`), versioned (`schema_version = 1`), atomic write, mode 0600 (app.md _Config and data_) |
| read cases | valid marker for this drop → no resume; missing file, no dir, another drop's or another Profile's marker → resume; unreadable, symlink, directory, oversize, malformed, other version → read as none (warning), resume; nothing crashes or stops the driver (T35) |
| for the orchestrator | Doc fixes D14–D18 in the plan's _Fix Round 2_: task doc §8 Known limit 11, §4c Stored data (file name), front-matter `security_sensitive` comment (also security N2), architecture.md _Data_ line 43 and tech spec §4 line 28 (new data file) |
| security N1 | task doc Known limit 10; plan Known limit 10; no code change |
| claim: `marker.rs` "`decode` refuses (closed list) …" | cleared by T30 rows |
| claim: `marker.rs` "`load` reads the file without following a symlink at the file's path" | cleared by T31 and T35 symlink rows |
| claim: `reconnect/mod.rs` "`Policy::new` … (its only constructor)" | by construction: private fields, no `Default`, no other `pub fn` returning `Self` |
| claim: `reconnect/mod.rs` "`Cancel` in `Waiting` / `Attempting` replaces it with the drop of the current run" | T8a, T27, T33 |
| claim: `runtime/reconnect.rs` load table "none stops the driver" | T35 (driver resumes and sends a frame after each refused marker) |
| claim: `runtime/reconnect.rs` "awaited before the driver takes its next message" | by construction (`save_marker(..).await` inside the effect loop); T34 reads the file right after the view's `None` |
| claim: `runtime/reconnect.rs` "a failed write logs … the policy still holds the Cancel for this run" | T36 |
| claim: plan limit 11 "the app's runtime shutdown waits up to 1 s for running blocking tasks" | `RUNTIME_SHUTDOWN` = 1 s in `controller.rs` (`shutdown_timeout`); beyond it the limit is stated |
| claims-scan docs lines | the 90 lines are plan / log prose under `docs/03-backlog/` (round-1 lines cleared in `010-log-imp-r1.md`; the round-2 plan lines are table cells naming searches and limits, each cleared by the test or limit in the same row) |
| changed probe rows | T32–T36 added; T27 `Cancel` rows now `R` / `CR`; T8a `Cancel` expects `RememberCancel` |
