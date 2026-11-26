run: quick

# 009: implementation log, round 2 (run: quick, mode: fix, size: full, approach: change)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` (origin/dev not moved) | 0 | 8c8fae6 + uncommitted |
| `make x CMD="cargo fmt --all --check"` | 0 | 89efd8d |
| `make x CMD="cargo clippy --workspace --all-targets -- -D warnings"` | 0 | 89efd8d |
| `make typecheck` | 0 | 89efd8d |
| `make x CMD="cargo nextest run -p ocui-core ui_model"` (25: T1–T19, T46, T50–T52, 3 helpers) | 0 | 89efd8d |
| `make x CMD="cargo nextest run -p agent -E 'binary(menu_flow) \| binary(off_main_thread) \| binary(tray_quit) \| test(/^runtime::/) \| test(/^ui::/)'"` (42: T28–T41, T46, T53–T55, T42, T43, T56, runtime/ui unit tests) | 0 | 89efd8d |
| earlier the same session: `make x CMD="cargo nextest run -p agent --no-fail-fast"` (90 out of 90) | 0 | 2246acf − uncommitted (same code as 2246acf) |
| mutation: `self.pending = None` put back in `on_state` and `on_helper_down` → T5, T50, T51, T52, T53 (`Idle` row, item enabled), T55 fail; file restored | 100 (expected) | 2246acf − uncommitted |
| mutation: own `Sent` ends the click at once (no `Started`) → T54 fails (item enabled after `Sent`); file restored | 100 (expected) | 2246acf − uncommitted |
| `node scripts/claims-scan.mjs` (142 lines: 137 in 009 logs/plan, 5 task-doc lines from round 1) | 0 | 89efd8d |

Files edited: `crates/core/src/ui_model/{mod,tests}.rs`, `crates/agent/src/runtime/{connect,mod}.rs`, `crates/agent/src/ui/controller.rs`, `crates/agent/tests/menu_flow.rs`, `009-log-plan.md` (_Fix Round 2_, Architecture bullets D19). Commits: 2246acf (fix + plan), 89efd8d (T50–T52 as a message table for clippy `too_many_lines`).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r1 F1 | the in-flight click guard is released by events that are not that click's result | `grep -n "self.pending" crates/core/src/ui_model/mod.rs`: 5 writers (`start_click`, `pending_on_state`, `on_helper_down` (`Started` only), `on_connect_outcome`, `on_disconnect_done`), each a row of the module table; `grep -rn pending crates/agent/src`: doc comments only; pending `Disconnect` (sibling); the Quit path's `Disconnect` (own id); a worker that ends without a result (panic or drop); the controller's no-spawn branch; the Quit wait (`quitting`, which is meant to end on `Idle`/`Exited`; not a fan-out guard) | T50 (20 rows), T51 (4 + 5 rows + stale id), T52 (8 rows + Quit id), T53 (5 shapes, F1 probe), T54, T55, T56 (4 rows + planted panic); no-spawn branch: Known limit 16 |

## Notes

| item | note |
| --- | --- |
| approach pick | **safe by construction**: a `ClickId` that only `UiModel` makes; the worker's `ClickResult` sends the click's one result (`send` consumes it; `Drop` sends `Failed` / `DisconnectDone` when unsent); `on_state` / `on_helper_down` no longer clear a pending `Connect` / `Disconnect`. Default branch: a result whose id is not the pending click's is ignored (`on_connect_outcome` / `on_disconnect_done` early return), tested with the test-made `ClickId(u64::MAX)` (T50 row 10, T52 row 7). |
| new state `Pending::Started(p)` | after the click's own `Sent` with no state of its Tunnel yet: items stay disabled until the next stream state or `HelperDown` (T54). Without it, a click between the reply and the stream's `Connecting` would send a second `Connect` (mutation 2). |
| r1 F1 probe | made permanent as T53, from the review's `guard3_probe`. It keeps the reviewer's 4 shapes plus the plain double click, and asserts (1 read, 1 frame) plus the disabled item. A gate opened on drop (declared after the harness) makes a failure fail at once instead of hanging the runtime shutdown on the held read. |
| behaviour change (T5 row in the round-1 Threat matrix) | the stream's `Connecting` alone no longer ends the click; the item becomes `Disconnect <name>` after the click's own `Sent` (normally milliseconds later). Plan _Fix Round 2_ replaces the round-1 row. |
| security review | `009-log-rev-r1-sec.md` PASS, non-blocking notes only; no action. |
| for the orchestrator | task-doc edits: D17 (§8b Guard 3 wording), D18 (§8 Known limits 14–16), both in plan _Fix Round 2_ → _Doc fixes_. |
| claims list: new code-doc lines | `ui_model/mod.rs` module table (the pending click's 6 rows) → T50, T51, T52; `ClickId` "only `UiModel` makes one" → private field (a `ClickId` cannot be built outside `ui_model`; the agent's T56 gets one from a model's `Connect` effect); `connect.rs` "each task sends its click's result exactly once" → T56; `on_helper_down` "a pending `Connect` or `Disconnect` stays; a `Started` one ends" → T50 rows 3–4, T51, T52 rows 4–5; controller "`false` when none was spawned" → by code, Known limit 16 |
| claims list: plan lines | _Fix Round 2_ lines → the Test table row each one names; round-1 lines as in `009-log-imp-r1.md`; task-doc lines 39/55/127/141 as in round 1; line 148 (limit 12, from the round-1 sec review) → reviewer text, unchanged by this round |
| hostile top 3 | (1) a click after `Sent` and before the stream's state → T54 holds; (2) a worker panic leaving the menu frozen → T56 (`Drop` sends `Failed`); (3) a stale `Exited` of the same Profile re-sent before `Sent` ends the click early → Known limit 14 (the Helper refuses the second `Connect` with `AlreadyConnected`; 007 test `connect_while_running_is_already_connected`) |
| Test table | plan _Fix Round 2_ rows T50–T56 and the changed rows: all `pass` at 89efd8d |
