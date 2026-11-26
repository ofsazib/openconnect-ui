# 013 — implementer log, round 2 (fix, full, approach change)

run: quick · mode fix · size full · reviews `013-log-rev-r1.md`, `013-log-rev-r1-sec.md`

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 0adb41a + merge in progress |
| `git merge origin/dev` resolution → `chore(merge): merge origin/dev (task 012) into task 013`, pushed | 0 | 6c308b1 |
| `make x CMD="cargo fmt --all --check && cargo nextest run -p ocui-core -p agent --lib --test trust_flow --test password_prompt_flow --test reconnect_flow --test menu_flow --test settings_flow --test settings_worker --test off_main_thread --no-fail-fast"` (merge tree, before commit; 529 passed) | 0 | 6c308b1 (uncommitted then) |
| `node scripts/merge-recheck.mjs --pre-review` (→ `continue`) | 0 | 6c308b1 + uncommitted |
| red check of T52b with the round-1 filter (`ctrl Enter first use, trust focused` → `[Trust]`), then restored | 101 (expected) | 6c308b1 + uncommitted |
| `make x CMD="sh -c 'cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core -p agent --lib --test trust_flow --test password_prompt_flow --test reconnect_flow --test menu_flow --test settings_flow --test settings_worker --test off_main_thread && cargo test -p ocui-core --doc'"` (clean tree, last code commit; 535 passed, doctests 3 passed) | 0 | 2fc5f58 |
| `make security` | 0 | 2fc5f58 |
| `node scripts/claims-scan.mjs` (114 lines; cleared below) | 0 | 711c8b1 |

| files edited | |
| --- | --- |
| merge (6c308b1) | agent `platform/macos.rs`, `runtime/{connect,mod}.rs`, `ui/{controller,tray}.rs`, `tests/{off_main_thread,settings_worker,password_prompt_flow,trust_flow}.rs`; core `lib.rs`, `password_prompt/mod.rs`, `profile/mod.rs`, `settings_model/mod.rs` (`on_pinned` split: clippy line limit), `ui_model/{mod,text}.rs` |
| fix (2fc5f58) | core `trust_model/{mod,tests}.rs`; agent `runtime/{connect,mod,probe,reconnect,reconnect_tests}.rs`, `ui/{controller,trust_view}.rs`, `tests/trust_flow.rs` |
| docs (711c8b1, this log) | `013-log-plan.md` (T55 row, `## Fix Round 2`) |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `NSAlert` mismatch alert, trust window on screen (T54) | `platform/` adapter and tray wiring: checked by reading; QA §11 |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F1 probe path | trust decision bound to the Profile id, not the presenting server | `grep -rn "Subject::\|Subject {" crates/core/src/trust_model` → one constructor `presented_by`; `grep -rn "ProbePin\|ProbeOutcome::Pin" crates` → probe.rs, connect.rs `send_pin`, controller `on_probe_done`, trust_model | `presented_by` (by construction); T13b rows 1–5, T48b, T35 |
| F1 `Exited` path | same | every `Connect` builder: `grep -rn "connect_frame\|Request::Connect" crates/agent/src` → `connect_task` (menu, prompt, trusted connect) and `attempt_task` (reconnect) → both announce; `Exited` consumers: trust_model only | closed list + Known limits 17–18; T13b rows 6–17, T48c, T61, T64 |
| F2 | key filter narrower than egui's keyboard press | `grep -rn "consume_key\|key_pressed\|Key::Enter\|Key::Escape" crates/agent/src` → `prompt_view.rs` (012, plain keys by its own closed rule; never trusts), `settings_view.rs:141,342,494` (text commit; prompt answers use `key_pressed`, the same any-modifier rule as egui) | trust window fixed by `take_default_keys`; T52b (9 modifier sets × 2 keys × 3 focus cases, repeat, release, raw filter) |
| merge: 012 dialog connect | connect entry points | `grep -rn "connect_task\|probe_task" crates/agent/src/ui` → only `Controller::connect` | T55 |

## Notes

| item | detail |
| --- | --- |
| approach pick | F1 probe path and F2: safe by construction; F1 `Exited` path: closed list + stated limits (plan `## Fix Round 2` → _Approach pick_) |
| F1 notice on a stale probe pin | `Notice(PinNotSaved)` (`Error: the server fingerprint could not be saved`), as the review suggested |
| behaviour change | a certificate `Exited` with no `Connect` built this Agent run (restart replay) now opens nothing (was: alert / first-use); plan Known limit 9 and Doc fixes rows |
| changed tests | T16 notes frames first; T41 connects again before its second exit (pins `[S, S, P]`), `at` = wall clock; T42 connects, then clears the pin in Settings, then the `CertUntrusted` exit |
| for the orchestrator | Doc fixes rows for the task doc §2, §4c, §8 limits 7, 9, 17–19 and §8b list (plan `## Fix Round 2`); Settings prompts' Enter on a focused non-default button (011 `settings_view.rs:342`) is the same egui keyboard press — not a trust decision, not changed here |
| merge resolution choices | `Controller::connect(id, click, source)` replaces 012's `spawn_connect`; `Notice::text` stays `&'static str` (012's form) with 013's three texts; `Desktop` has both `mismatch_alert` and `choose_xml_file` |

| claims line | cleared by |
| --- | --- |
| `trust_model/mod.rs` _Presenters_ (only constructor; probe server; one server of frames since last `Exited`/`Disconnect`; ≤ 2 kept; listed Profiles only; `ConnectBuilt`/`UserDisconnect` no state change) | T13b `pin_is_paired_with_its_presenter` rows 1–17, `resent_exit_keeps_the_next_frame` |
| `connect.rs` `connect_frame` doc (announce before return, nothing on encode error, FIFO) | T61 (announce once with id and server); encode error: by reading (no reachable over-limit frame with 001-validated fields); FIFO: the one `UiSink` (proxy / test channel) |
| `probe.rs` module doc (`server` read from the same Profile value) | T35 `probe_task_sends_no_secret_and_returns_the_pin` (server = the request Profile's) |
| `trust_view.rs` module doc and `take_default_keys` doc (every Return/Escape event, any modifiers, pressed/released, repeat) | T52b both tests |
| `controller.rs` module doc (prompt `Connect` through `Controller::connect`; presenter inputs) | T55, T48b, T48c |
| plan `## Fix Round 2` rows and Known limits 7, 9, 17–19 | the named tests; Known-limit entries where the claim is |
| review / orchestrator log lines in the scan | not written by me |

## Merge with task 014 (844e4c0)

### Commands run

| command | exit | SHA |
| --- | --- | --- |
| `git merge origin/dev` (task 014) resolution → `chore(merge): merge origin/dev (task 014) into task 013` | 0 | 844e4c0 |
| `make x CMD="sh -c 'cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo build -p ocui-test-support --bins && cargo nextest run -p ocui-test-support -p ocui-core -p agent -p helper --lib --bins --test trust_flow --test password_prompt_flow --test reconnect_flow --test menu_flow --test settings_flow --test settings_worker --test off_main_thread --test tunnel_e2e --test hostile && cargo test -p ocui-core --doc'"` (clean tree; 739 passed, doctests 3) | 0 | 844e4c0 |
| `make security` | 0 | 844e4c0 |
| `node scripts/merge-recheck.mjs --pre-review` (→ `continue`) | 0 | 844e4c0 |
| `node scripts/claims-scan.mjs` (136 lines; new lines cleared below, the rest as above) | 0 | 844e4c0 |

### Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

### Interactions (013 × 014) and their tests

| interaction | resolution | test |
| --- | --- | --- |
| `TunnelError::Busy` added by both | one variant, two causes (probe holds the slot; `Kick` within `KICK_INTERVAL`); `Display` `busy`; Agent `Connect` → `Notice(HelperBusy)` (only a probe refuses `Connect` with it), `kick_task` → `kick_busy` | `ipc::tunnel::tests::busy_and_probe_failure_wire_names` (changed text) |
| `Probe` in `Suspended` | `Idle` / `Exited` / `Suspended` + `Probe` → `Probing` (a parked session is left as by a `Connect`; wire `Idle`); the click's `UserConnect` has already cancelled the policy | `tunnel_suspend_tests::probe_and_suspend_share_the_slot` (10-phase matrix incl. `Probing`) |
| `Suspend` / `Kick` / `Disconnect` in `Probing` | `NotConnected`, no change; `Connect` → `Busy` | same test; `suspend_and_kick_state_matrix` gains the `Probing` row; `every_input` gains `Suspend`, `Kick`, `Deadline(Hup)` so the one-slot proptests cover them |
| wake / network resume and `PinnedProfile` | the driver's refactored `start` calls 013's `start_attempt` (`PinnedProfile::try_from`; pinless → `NoFingerprint`, no task, no Keychain read); `run_attempt` builds through `connect_frame` (014's direct `Request::Connect` dropped) | `reconnect_flow::wake_resume_needs_a_stored_pin` (pinned: one `Connect` with the pin and a `ConnectBuilt` for its server; pinless: `GaveUp` `no server fingerprint stored`, no `Connect`, 0 reads) |
| `ConnectBuilt` presenter record and `Suspended` | a `Suspended{p}` state ends `p`'s record like an `Exited` (its Tunnel ended; the wake's attempt announces its own), so a server edited during sleep pairs with the wake's server, not with both | `trust_model::tests::pin_is_paired_with_its_presenter` rows "suspended for sleep, server edited, the wake's frame" (alert, store for B) and "suspended, no frame since" (nothing) |
| `Kick` | no new frame, no record change; a key change inside the same openconnect run is Known limit 6 | — (by reading) |
| union docs | README command list, architecture.md tunnel line, app.md Helper line merged; requirements, process-metrics, roadmap: no doubled rows (`uniq -d` empty) | — |
| test fixture | `trust_flow.rs` harness gains `monitors: Vec::new()`, `suspend_wait` | — |

### Notes

| claims line | cleared by |
| --- | --- |
| `tunnel.rs` module doc (probe from `Suspended`; `Suspend`/`Kick`/`Disconnect` in `Probing` → `NotConnected`) | `probe_and_suspend_share_the_slot` |
| `ipc/tunnel.rs` `Busy` doc (closed list of two causes) | `grep -rn "TunnelError::Busy" crates/core/src` → `tunnel.rs` probe arm and kick arm only; T09 |
| `trust_model/mod.rs` presenter list gains `Suspended` | T13b rows above |
| `app.md` Helper line (`Suspend`, `Kick`, `Disconnect` during a probe → `NotConnected`) | `probe_and_suspend_share_the_slot` |
| for the orchestrator | the task doc's §8 limits 17/18 text says "since `p`'s last `Exited` or user `Disconnect`": add "or `Suspended`" |
