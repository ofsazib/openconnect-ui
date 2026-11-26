# 012 — review r2 merge re-check

verdict: PASS (scoped)
mode: merge
pass_sha: 0c5d138

run: quick. Full gate not run, by policy; not run: preflight, test-related: run level quick.
Scope: merge commit 889abcb (origin/dev cd7c9ed, task 033 Profile import) into the task branch
after the PASS at 9f30080 (pre-merge HEAD fe91c36). HEAD 0c5d138 adds only task logs.

## 4.0 Reuse check (app)

- reuse: no
- reason: security_sensitive; no `.test-evidence.json`
- retried: (none)

## Merge diff against the task

| file                                                              | resolution                                                                                                           | result                                                                                                                                                                                |
| ----------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `runtime/settings_worker.rs`                                      | module doc: 012's `StorePassword`/`Probe` bullet and 033's `ReadImport`/`Import` bullet both kept; imports both kept | ok: 033's jobs go through `WorkerMsg::Job` unchanged; the prompt's `set` still checks the repo for the Profile and its username (G2)                                                  |
| `ui/controller.rs`                                                | doc paragraphs of 033 (file picker) and 012 (prompt) both kept; `ImportMsg` + `Secret` imports merged                | ok: no logic conflict; `on_settings_done` still runs `prompt.on_profiles` for every job result, import results included (import only adds Profiles, so the prompt never closes on it) |
| `ui/settings_view.rs`                                             | keeps `pub use super::secret_text::SecretText` instead of 033's inline copy                                          | ok: 033's copy was the same as `ui/secret_text.rs` line for line. The import paste box (`TextEdit::multiline(&mut SecretText(buffer))`) now uses the shared type                      |
| `tests/password_prompt_flow.rs`                                   | `FakeDesktop::choose_xml_file → None`                                                                                | ok: these tests don't use it                                                                                                                                                          |
| `tests/settings_worker.rs`                                        | `ListOnly::add_many → Err(ReadOnly)`                                                                                 | ok: T57's test repo still refuses every write                                                                                                                                         |
| `tests/menu_flow.rs`, `tests/support/recording.rs`, core `lib.rs` | 033's additions (`pub mod import`, Desktop stub, recording helper) taken as is                                       | ok                                                                                                                                                                                    |

No conflict resolution changed 012's behaviour (store gate, menu freeze, trigger list, probe
and store run on the worker thread).

## Runs (quick Runs list)

- Lint, format and tests for the changed files: clippy `-D warnings`, fmt check, and nextest on agent and core over the
  lib tests plus the binaries `menu_flow`, `settings_flow`, `settings_worker`, `reconnect_flow`,
  `password_prompt_flow`, `off_main_thread`, `import_cmdline`, `import_files`, `import_xml`,
  `profile_store`. 534 passed, exit 0.
- `make security`: all scanners passed, exit 0.
- Claims list: 147 lines (task, plan and review logs of 012 and 033). Nothing new from 012 in the
  merge; 033's lines were cleared in its own reviews.

## Findings

None.

## Not re-reviewed

033's own code (import parsing, XML hardening, the sheet UI). It was reviewed in its own task and is
checked here only where it meets 012's files.

## Commands run

| command                                                                                                                                                                                                                                                                                                                                                                                                                                                           | exit |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| `git pull`                                                                                                                                                                                                                                                                                                                                                                                                                                                        | 0    |
| `git diff 889abcb^1...889abcb^2 --stat`                                                                                                                                                                                                                                                                                                                                                                                                                           | 0    |
| `git show 889abcb --cc -- crates`                                                                                                                                                                                                                                                                                                                                                                                                                                 | 0    |
| `make x CMD="cargo clippy -p agent -p ocui-core --all-targets -- -D warnings && cargo fmt --all -- --check && cargo nextest run -p agent -p ocui-core -E 'kind(lib) \| binary(menu_flow) \| binary(settings_flow) \| binary(settings_worker) \| binary(reconnect_flow) \| binary(password_prompt_flow) \| binary(off_main_thread) \| binary(import_cmdline) \| binary(import_files) \| binary(import_xml) \| binary(profile_store)' --no-fail-fast"` (534 passed) | 0    |
| `make security`                                                                                                                                                                                                                                                                                                                                                                                                                                                   | 0    |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                                                                                                                                                                                                                                    | 0    |
