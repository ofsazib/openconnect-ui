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
