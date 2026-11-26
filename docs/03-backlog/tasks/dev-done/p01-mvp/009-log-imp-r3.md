run: quick

# 009: implementation log, round 3 (run: quick, mode: fix, size: full, human option A)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p agent -p ocui-core -E 'test(/ui_model::/) \| binary(menu_flow) \| binary(off_main_thread) \| binary(tray_quit) \| test(/^runtime::/) \| test(/^ui::/)'"` (69 tests: T1–T19, T46, T50–T52, T57, T28–T43, T53–T56, T58, runtime/ui unit tests) | 0 | bc74c2a |
| mutation 1: `is_fresh` returns `true` for every state of a pending Connect → T50 ("Idle re-sent, own Sent"), T51 ("Idle from Idle"), T57, T58 (row 1, the reviewer's probe: item `(true, false, "Work")`) fail; restored | 100 (expected) | bc74c2a − uncommitted |
| mutation 2: `is_fresh` returns `true` for every state of a pending Disconnect → T52 ("own done, no state yet"), T57, T55 (item enabled after `DisconnectDone`) fail; restored | 100 (expected) | bc74c2a − uncommitted |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` (dev moved only in docs/process paths) | 0 | bc74c2a − uncommitted |
| `make security` | 2 (`.security-db/advisory-db/.git` missing in this worktree, as in r2) | bc74c2a |
| `gitleaks dir crates` | 0 (no leaks) | bc74c2a |
| `node scripts/claims-scan.mjs` (163 lines, all in `docs/03-backlog`) | 0 | bc74c2a − uncommitted |

Files edited: `crates/core/src/ui_model/{mod,tests}.rs`, `crates/agent/tests/menu_flow.rs`, `crates/agent/src/ui/controller.rs` (2 docstrings), `009-log-plan.md` (_Fix Round 3_). Commit: bc74c2a.

## Not run

| what | why |
| --- | --- |
| preflight, test-related, `make test` (writing run) | run level quick (closed list) |
| `make security` past gitleaks (cargo audit, deny, osv, semgrep) | `.security-db` missing in the worktree (needs `make security-db`, network); `Cargo.toml` / `Cargo.lock` unchanged this round |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r2 F1 | the in-flight click guard is released by events that are not that click's result (a stale, re-sent or resubscribed state) | every r2 sibling-table shape, plus `TooManySubscribers`/`Lagged` after `Sent`, `Disconnecting`, other Profile `Connecting`/`Connected`, test-made id states, a foreign-id `Sent` after a fresh state, the Disconnect path (pre- and post-`DisconnectDone`), Quit path id, controller no-spawn branch; `grep -n "self.pending\|Pending::" crates/core/src/ui_model/mod.rs` (5 writers); `grep -rn "Pending\|pending()" crates` outside `ui_model`: none | T50 (34 rows × 3 starts), T51 (8 stale × 3 enders × 3 starts), T52 (22 rows × 3 starts), T57 (4 × 11, default branch), T58 (11 rows end to end, incl. the reviewer's probe), T55 extended, T6; no-spawn branch: Known limit 16 |

## Notes

| item | note |
| --- | --- |
| approach | human option A, built by construction: `is_fresh(Pending, &TunnelState)` is the closed list (Connect of `p`: `Connecting`/`Connected` of `p`; Disconnect of `a`: `Idle`/`Exited` of `a`); none of them can be a click's start state (view rule). Default branch `_ => false` → T57 with the test-made `UNKNOWN` id |
| reading of the brief (for the scoped reviewer) | (1) `Connected(p)` counts on its own: it can't be the start state, and after a lost `Connecting` the brief's cost ("until the next state") needs it. Otherwise the user could not disconnect from the menu; (2) Disconnect: new `Pending::Stopping(a)` after `DisconnectDone` until `Idle`/`Exited(a)` or `HelperDown`; this closes old limit 15; (3) `HelperDown` ends only `Started`/`Stopping` (it is applied after the own result, so the resubscription is newer than the Helper's answer); (4) `AlreadyConnected`/`Notice`/`Failed` still end a Connect at once: no state follows a `Notice` |
| for the orchestrator: doc fixes | plan _Fix Round 3_ → _Doc fixes_ D20 (§8b Guard 3, line 165, replaces D17), D21–D23 (§8 Known limits 14–16, lines 150–152, exact new text in the rows) |
| for the orchestrator: residual (new limit 15) | `Failed` after a written frame (30 s `COMMAND_DEADLINE`, or the connection closed without a reply) ends the click at once. If the Helper did start the Tunnel and its `Connecting` hasn't arrived, a second `Connect` can follow; the Helper answers `AlreadyConnected`. This is an ambiguous own result, not a stream state, so it is outside option A's class. Closing it would mean an `Unanswered` outcome that waits like `Sent`. On a hung Helper with no `HelperDown` (limit 10) that freezes the menu. Your call: accept as limit 15, or file a task |
| behaviour change | the Disconnect item no longer re-enables on `DisconnectDone` while the stream still shows the Tunnel (T55, T6) |
| test harness note | T58 waits for each resubscription's own `Subscribe` stream (`wait_subscribers(n)`) before the next publish; the fake registers a subscriber after writing its first event |
| claims list: new code-doc lines | `ui_model/mod.rs` fresh-state table → T57; "can never be the state the click started from" + "A Connect is enabled only while … `Idle` or `Exited`, … Disconnect only while … `Connecting`, `Connected` or `Disconnecting`" → view rule, T3 menu table, T52 start states; module table 9 rows → T50/T51/T52; "If a lost update hides every fresh state … until the next fresh state or `HelperDown`" → T51 (stale states keep, enders end), limit 14; `on_helper_down` "a `Started` or `Stopping` one ends" → T51 enders, T52 "own done, HelperDown"; `on_disconnect_done` "id not the pending `Disconnect`'s is ignored" → T52 "a never-issued id's done"; `is_fresh` docstring "every other state … is not fresh" → T57; controller "applies the click's `Failed` / `DisconnectDone` itself" → by code, limit 16 |
| claims list: plan/doc lines | _Fix Round 3_ lines → the Test table row each one names; earlier rounds as in `009-log-imp-r1.md` / `-r2.md`; D20–D23 texts → T50–T52, T57, T58, T55 |
| hostile top 3 | (1) a stale `Exited(p)` after `Sent` re-enables → T51, T58 rows 5–7 hold; (2) a lost `Connecting` freezes the menu forever → the resubscription's `Connected(P1)` ends it (T51 ender), else `HelperDown`; stated as limit 14; (3) a second `Connect` by another path → `Failed` after write, stated as limit 15 and raised above |
| Test table | plan _Fix Round 3_ rows: all `pass` at bc74c2a |
