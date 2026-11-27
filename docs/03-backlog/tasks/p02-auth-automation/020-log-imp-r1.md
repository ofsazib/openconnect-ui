run: quick

# 020 — implementation log, round 1

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --no-default-features"` | 0 | 73e0db8 (before the commit: same tree) |
| `make x CMD="cargo build -p ocui-test-support --bin fake-openconnect && cargo nextest run -p ocui-core --no-fail-fast -E 'test(/profile::\|settings_model::\|ui_model::\|notify::\|reconnect::\|ipc::\|openconnect::\|password_prompt::\|import::\|trust_model::\|otp_prompt::/) \| binary(profile_store) \| binary(import_cmdline) \| binary(import_xml)'"` (426 tests) | 0 | 73e0db8 |
| `make x CMD="cargo nextest run -p agent --no-fail-fast -E 'test(/runtime::\|platform::sso\|ui::settings_view\|ui::controller/) \| binary(reconnect_flow) \| binary(menu_flow) \| binary(settings_flow) \| binary(trust_flow) \| binary(otp_flow) \| binary(password_prompt_flow) \| binary(settings_worker)'"` (232 tests) | 0 | 73e0db8 |
| `make x CMD="cargo test -p agent --test off_main_thread"` | 0 | 73e0db8 |
| `make x CMD="cargo nextest run -p helper --no-fail-fast -E 'test(/platform::openconnect\|tunnel::/)'"` (79 tests) | 0 | 73e0db8 |
| mutation checks: `close_sign_in` removed from `Effect::Exit` → T44 fails; SSO arm of `read_secret` removed → T26 fails; `SHELL_BYTES` check off → T12 fails (each restored) | 1 (as expected) | 73e0db8 + mutation |
| `make security-db` | 0 | 73e0db8 |
| `make security` | 2 | 73e0db8 |
| `gitleaks git --no-banner --redact --exit-code 1 --log-opts="HEAD" .` (this branch's history only) | 0 | 73e0db8 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`merge-dev`) | 73e0db8 |
| `node scripts/claims-scan.mjs` | 0 (68 lines) | 73e0db8 |

Files edited (73e0db8): `Cargo.lock`; `crates/core/Cargo.toml`, `crates/agent/Cargo.toml`;
core: `profile/{auth.rs (new),field.rs,mod.rs,model.rs,codec.rs,codec_tests.rs}`,
`openconnect/{sso.rs (new),pin.rs,mod.rs,args.rs}`, `ipc/{wire.rs,message.rs,test_fixtures.rs}`,
`reconnect/{mod.rs,tests.rs}`, `notify/{mod.rs,tests.rs}`,
`ui_model/{mod.rs,action.rs,text.rs,tests.rs,prompt_tests.rs,reconnect_tests.rs}`,
`settings_model/{mod.rs,form.rs,text.rs,tests.rs,import_tests.rs}`, `password_prompt/mod.rs`,
`import/cmdline.rs`, `trust_model/tests.rs`, `tests/profile_store.rs`; agent:
`runtime/{sso.rs (new),sso_tests.rs (new),mod.rs,connect.rs,cookies.rs,probe.rs,reconnect.rs,reconnect_tests.rs,settings_worker.rs}`,
`platform/{sso.rs (new),sso_tests.rs (new),mod.rs}`, `lib.rs`,
`ui/{controller.rs,settings_view.rs,tray.rs}`, `tests/support/launcher.rs (new)`,
`tests/{reconnect_flow,menu_flow,settings_flow,trust_flow,otp_flow,password_prompt_flow,off_main_thread,settings_worker}.rs`;
helper: `platform/openconnect.rs`, `tunnel/tests.rs`; docs:
`01-architecture/architecture.md`, `05-security/threat-model.md`, `07-coding-standards/app.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| final runs on the merged HEAD | `merge-recheck --pre-review` said `merge-dev` (origin/dev at 7c21004, 019 merged); the orchestrator merges, a _Final runs_ spawn runs them |
| `make security` exit 0 | its `gitleaks (commits)` step scans every local ref and finds `generic-api-key` in `tests/it/ocserv/it-user.env` of commit a4466e6, which is only on `task/016-ocserv-integration-test-target-make-it` (not an ancestor of this branch); every other step passes (cargo audit, cargo deny, osv-scanner, semgrep, gitleaks working tree), and gitleaks over this branch's history is clean |
| T35 continuation after `Pinned` (trust flow → sign-in) | not driven end to end; `TrustEffect::Connect` runs the same `model.on_click` → `Controller::connect` path T35 drives (plan _Build notes_) |
| QA §11 (real SSO gateway) | human-run |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| Agent-side spawn with a pin check (G1) | processes the Agent spawns | `grep -rn 'Command::new' crates/agent/src` → only `platform/sso.rs` | T21, T22 |
| SSO never reads a password (G4) | password reads | `grep -rn 'store.get(id, &username)' crates/agent/src` → `connect.rs:255` (not reached for SSO: routed by `connect_kind`), `reconnect.rs:751` (after the `Sso` arm) | T26, T35, T35 refused row |
| new `ConnectOutcome` / `Notice` kinds | every `match` on them | compiler exhaustiveness: `connect::outcome_kind`, `password_prompt::on_connect_outcome`, `ui_model::on_connect_outcome`, `notify::refused_connect`; `probe::kind` has a `Notice(_)` arm (probe never yields sign-in kinds) | T30, T34, `refused_connect_table` |
| new `GiveUpReason` / `AttemptOutcome` kind | every `match` on them | compiler; `notify::rule` R2 | T25, T28, T29 |
| `ProfileInput.auth` field | every `ProfileInput` literal and `to_input` | compiler (all literals; `..Default` ones take `None`); `RawProfileWire` (D5) | T5, T7, T43 |
| `Field::Auth` / `Reason::NotSupported` | every `match` on them | compiler: `FormField::of`, `field_text` | T4, T6 |
| Quit kills the child (G6) | every Agent exit path | `grep -rn 'Control::Exit\|controller.shutdown\|fn finish' crates/agent/src` → `Effect::Exit`, tray `finish` (2 calls), end of `run_app` | T44 (a, b, c, held launch) |
| `KillCell` spawn window (brief addition) | spawn vs `close` | `spawn_with` holds the lock across the spawn; `register` re-checks | T44c, `closed_cell_spawns_nothing`, T44 held-launch row |

## Notes

| line | cleared by |
| --- | --- |
| `crates/core/Cargo.toml:33` "Only the Agent's [dev-dependencies] turn it on" | `grep -rn test-builders crates/*/Cargo.toml` → `crates/agent/Cargo.toml` `[dev-dependencies]` only |
| `threat-model.md:23` "stdout only" | `platform/sso.rs`: stdin and stderr `Stdio::null()`; T21 reads stdout |
| `app.md:155` "The Agent runs one" | class sweep row 1 (`Command::new` in the agent) |
| `app.md:157` "`PATH` as its only environment variable" | T21 (`env_without_coverage == [PATH=…]`) |
| `app.md` "killed … on Quit (…), not when the Agent itself is SIGKILLed" | T44, T15, T16, T23; Known limit 15 |
| `app.md:175` "enabled only in the Agent's [dev-dependencies]" | as the Cargo.toml row |
| plan lines (D table, Architecture, Guards, Test table, Known limits, Plan fix, Self-review) | plan text reviewed in plan review; build differences in plan _Build notes_ |
| `020-log-rev-r1-plan*.md` lines | reviewer logs, not this diff's claims |

| note for the orchestrator | detail |
| --- | --- |
| origin/dev moved | 019 (TOTP) merged at 7c21004; overlapping paths include `crates/core/src/settings_model/*`, `crates/agent/src/ui/settings_view.rs`, `crates/agent/src/runtime/{connect,cookies,reconnect,mod}.rs`, `crates/core/src/profile/*`, `Cargo.lock` (63 paths in `merge-recheck`) |
| D14 is stale after the merge | 019's TOTP rows now exist: task §2 / AC8 ("password, Remember password and TOTP rows hidden for SSO Profiles"; "No … TOTP is asked for or stored") need the merged TOTP rows hidden for SSO and a TOTP delete on the Password → SSO switch; that is new work for a fix round after the merge |
| `make security` | blocked only by the task/016 commit a4466e6 reachable from a local ref (see _Not run_); not caused by this branch |
| task doc rows (orchestrator-owned) | as planned in the plan's _Doc fixes_: §2 step 2 `(8 tokens)`; §2 step 4 (D6, D7, D8); §8b Guard 2 allow-list; AC1 (no write at load); AC5 (no notice); §2 Settings (D11); §2 Reconnect (D9); §9b (019 rows; now merged); §8 Known limits 4–15 |
| red → green | tests were written in the same pass as the code; the three mutation rows in _Commands run_ show T12, T26 and T44 failing without their mechanism |
| state-matrix rows changed | sign-in row wins over `Down` (T30); `Cancel sign-in` disabled while a Quit waits (T30) |

## Build after the 019 merge (round 1, continued)

run: quick

### Commands run

| command | exit | SHA |
| --- | --- | --- |
| `git fetch origin && git merge origin/dev` (16 conflicted files resolved, both behaviours kept) | 0 after resolution | merge commit 2b7f4c1 |
| `make x CMD="cargo nextest run -p agent --test totp_flow"` (T50 before the code: red at the "dialog opens at once" assert) | 100 (as expected) | a778ca8 + T50 uncommitted |
| mutation: `StaleItem::Totp` `is_live` → `Password => false` → T48 fails (restored) | 100 (as expected) | f84e110 + mutation |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --no-default-features && cargo build -p ocui-test-support --bin fake-openconnect && cargo nextest run -p ocui-core … (488 tests) && cargo nextest run -p agent … + binary(totp_flow) (257 tests) && cargo test -p agent --test off_main_thread && cargo nextest run -p helper … (79 tests)"` (filters as in the first table, plus `otp_auto::`, `totp::`, `credentials::` and `binary(totp_flow)`), clean tree | 0 | f84e110 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`, origin/dev not moved) | f84e110 |
| `make security` | 2 | f84e110 |
| `gitleaks git --no-banner --redact --exit-code 1 --log-opts="HEAD" .` (this branch's history only, 548 commits) | 0 (no leaks found) | f84e110 |
| `node scripts/claims-scan.mjs` | 0 (93 lines) | f84e110 |

Files edited. Merge 2b7f4c1 (conflict resolution and fixes the merge needed):
`crates/{agent,core}/Cargo.toml`, `runtime/mod.rs` (`SignInStarted` + `TotpDone`),
`ui/controller.rs` (`ControllerDeps` has `totp_clock`, `launcher`, `sso_deadline`; `probe_ended` pulled out
for the line limit), `ui/tray.rs`, `ui/settings_view.rs` (019's TOTP rows moved into
`password_rows`), `runtime/reconnect.rs` + `reconnect_tests.rs` (`InvalidTotp` in
`sso_outcome_of_read` and its table), `runtime/settings_worker.rs` (`WorkerMsg::Job(Box<Job>)`,
for clippy `large_enum_variant`), `settings_model/{form.rs,text.rs,mod.rs}` (Forget and Remove TOTP
click handlers pulled out for the line limit), `app.md`, agent tests (`ControllerDeps` fields;
`totp: None` on Job::Save; `totp_flow` gets the fake launcher). f84e110:
`settings_model/{mod.rs,form.rs,totp_tests.rs}`, `runtime/settings_worker.rs`,
`ui/{controller.rs,settings_view.rs}`, `tests/{settings_worker,totp_flow,otp_flow}.rs`. Plan:
a778ca8 (plan fix) plus this commit (statuses).

### Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `make security` exit 0 | only `gitleaks (commits)` fails: it scans every local ref and flags `generic-api-key` in `tests/it/ocserv/it-user.env` of commit a4466e6 (only on `task/016-…`, not in this branch's history). cargo audit, cargo deny, osv-scanner, semgrep and the gitleaks working-tree scan pass, and gitleaks over this branch's history finds nothing |
| QA §11 (real SSO gateway) | human-run |

### Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| TOTP rows shown for SSO (D14) | Settings flags that depend on the Authentication choice | `grep -n "password_rows()\|fields_enabled()" crates/core/src/settings_model/mod.rs`: `remember`, `password`, `forget`, `totp`, `remove_totp`, `FormEdit` password and TOTP, `ForgetClicked`, `RemoveTotpClicked` all now use the `Password` choice | T39, T45, kittest T41 |
| TOTP stored for SSO | every write of a TOTP secret | `grep -rn "set_totp" crates/agent/src` → only `settings_worker` `save`, fed by `validate` (`Password` arm only) | T46 |
| TOTP left after the switch to SSO | `KeychainPlan::Forget` steps and the retry list | `StaleItem` `match`es (compiler: `retry`, `is_live`); `KeychainOp` `match` (compiler: `keychain_banner`) | T47, T48, T49 |
| automatic TOTP answer for SSO (D15) | every TOTP read | `grep -rn "get_totp\|totp_task(" crates/agent/src` → only `totp_task`, spawned only from `run_auto`'s `ReadTotp`, which only `AutoOtp::on_requested` emits, which only `on_otp_request`'s `Some(Auth::Password)` arm calls (`on_done` emits only `Dialog`) | T50 (Password / SSO / not-listed rows) |
| new `CredentialError::InvalidTotp` (019) | every `match` on `CredentialError` in 020 code | compiler: `sso_outcome_of_read` (the only one that failed to build); `cookies.rs` and `connect.rs` came from 019 | T26 row |

### Notes

| line | cleared by |
| --- | --- |
| `settings_worker.rs` module docs: `Forget { old }` → `delete(id, old)`, `delete_totp(id)`, the cookie stays | T47 (exact call log) |
| `settings_worker.rs`: "the worker's TOTP calls are `has_totp`, `set_totp`, `delete_totp` (…) and `delete_all_for_profile`" | class sweep row 2 + `grep -n "creds\.\w*totp\|delete_all_for_profile" settings_worker.rs`; T31 `no_job_reads_totp` |
| `settings_worker.rs`: `Totp(id)` is live while Profile `id` is listed with `Auth::Password`, "so a TOTP secret stored after a switch back to Password is never deleted" | T48 (second part: no `delete_totp` call once the Profile is Password; the Save that switches back runs its retry first, before its `set_totp`) + the mutation row |
| `controller.rs` module and `on_otp_request` docs: automatic answer only for `Auth::Password`; SSO or not listed → dialog, no Keychain read | T50 |
| `form.rs` `validate` docs: "An SSO form never yields a password or a TOTP secret" | T39, T46 |
| `form.rs` `KeychainPlan::Forget` / `sso_keychain_plan` docs: password and TOTP go, cookie stays | T40, T47 |
| `mod.rs` `password_rows` docs: five rows shown only for `Password` | T39, T45, T41 kittest |
| `reconnect.rs` closed table row `InvalidInput` / `InvalidTotp` / `Other` → `Failed(KeychainError)` | T26 row |

| note for the orchestrator | detail |
| --- | --- |
| behaviour change in 019's code | `otp_flow::code_needed_notice_only_when_not_in_front`: an `OtpRequested` for an id not in the list no longer runs an automatic answer (`TotpDone`) first; it goes straight to the dialog path (D15, deny by default). The test's assertion (no notice for that id) is unchanged; the `TotpDone` pump line is gone |
| tab order test | `settings_view::tests::tab_order` now presses Tab 15 times (two Authentication radios from 020 plus 019's two TOTP rows); the expected list is unchanged |
| task-doc fixes (orchestrator-owned) | as in the first _Notes_ table; plus §9b "018/019's rows are hidden for SSO Profiles": 018 has no Settings rows, so this is 019's TOTP rows only; §8 "(011's Forget path)": the switch uses `KeychainPlan::Forget { old }` (password of the old username + `delete_totp`), not 011's `Forget` job, which would also delete the cookie |
| state-matrix / probe rows added | plan _Plan fix (019 merged)_ → _Threat & Probe (added rows)_ (3 rows, each with its test) |
