# 033 — implementation log, round 1

run: quick · mode: build · result: partial (origin/dev moved) · code commit e51c8e7

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check"` | 0 | e51c8e7 (uncommitted tree; the commit adds a `lib.rs` doc comment after the clippy run) |
| `make x CMD="cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 | e51c8e7 (same tree) |
| `make x CMD="cargo clippy -p ocui-core --all-targets -- -D warnings"` (after the `lib.rs` doc edit) | 0 | e51c8e7 (same tree) |
| `make x CMD="cargo nextest run -p ocui-core -p agent -E '<import, settings_model, profile::store, settings_view tests> \| binary(/import_xml\|import_cmdline\|import_files\|profile_store\|settings_flow\|settings_worker\|menu_flow\|off_main_thread/)'"` | 100 (155/156 pass; the one failure is the flake in _Notes_) | e51c8e7 (same tree) |
| `make x CMD="cargo nextest run -p agent --test menu_flow -E 'test(disconnect_then_connect_stores_next_cookie)'"` (rerun alone) | 0 | e51c8e7 (same tree) |
| mutation red checks (`/tmp` script: DocType refusal off, P2 off, unknown-option value drop off, sheet filter off, last-wins off; each reverted) | each 2 (the guard's test fails) | e51c8e7 (same tree) |
| `node scripts/merge-recheck.mjs --pre-review` | 0, `merge-dev` | e51c8e7 |
| `node scripts/claims-scan.mjs` | 0 (74 lines, all docs; none in `crates/`) | e51c8e7 |

Files edited: `Cargo.toml`, `Cargo.lock`, `crates/core/Cargo.toml`, `crates/agent/Cargo.toml`,
`crates/core/src/{lib.rs, import/{mod,check,usergroup,names,xml,cmdline,files}.rs,
profile/{mod,store}.rs, settings_model/{mod,form,text,import,import_tests,tests}.rs}`,
`crates/core/tests/{import_xml,import_cmdline,import_files,profile_store}.rs`,
`crates/core/tests/fixtures/import/*.xml`,
`crates/agent/src/{platform/macos.rs, runtime/settings_worker.rs, ui/{controller,settings_view}.rs}`,
`crates/agent/tests/{settings_flow,settings_worker,menu_flow,off_main_thread}.rs`,
`crates/agent/tests/support/recording.rs`, the plan's Test table status.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| the final runs (clean-tree lint + tests at the last code commit) and `make security` (T80) | `merge-recheck --pre-review` said `merge-dev`: origin/dev moved and touches files this task changes (`Cargo.toml`, `Cargo.lock`, `crates/agent/Cargo.toml`, `crates/agent/src/ui/{controller,settings_view}.rs`, `crates/agent/tests/{menu_flow,off_main_thread,settings_flow,settings_worker}.rs`, `crates/core/{Cargo.toml,src/lib.rs}`, `crates/core/src/settings_model/{mod,tests,text}.rs`) plus other app code; the orchestrator merges and a _Final runs_ spawn runs them on the merged HEAD |
| T75 `MacDesktop::choose_xml_file` | N/A — app-modal `NSOpenPanel` needs a person (plan T75); QA §11 |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| G1 XML event allow-list | an XML construct outside the closed event list | every `quick_xml::events::Event` variant (exhaustive `match`, no wildcard) | T09, T10; mutation (DocType off) → T09 red |
| G2 P2 shell syntax | a shell operator anywhere in a token (F6) | `\|`, `;`, `<`, `>`, `&&`, leading/trailing `&`, in positionals, option values, attached short values, `--opt=` values | T24, T34 (`alice<<<S`, `-ualice<<<S`, `--user=…<<<S`, `--authgroup=…<<<S`, `vpn<<<S`, `2>&1`, `2>/dev/null`, `&`); mutation (P2 off) → red |
| G2 option table | an option not mapped | every `OPTIONS` row of kind `Secret` / `Other`, each value form (`--x v`, `--x=v`, `-c v`, `-cv`) | T21 loops the whole table; T22 secret forms; T28 unknown long/short |
| P5 last wins | a mapped option repeated | every mapped kind (`--protocol`, `--user`, `--authgroup`, `--usergroup`/`-g`, `--servercert`, `--reconnect-timeout`); `--server` counts instead (P6) | T33 parametrized; T23; mutation → red |
| G4 sheet filter | a message reaching the window while the sheet is open | every `SettingsMsg` variant × sheet states idle / reading / preview / importing / closed; 011's three filter `match`es got the two new variants explicitly | T56; mutation (filter off) → red |
| one save | a Profile write path | 001 `add` / `update` / `delete` / `duplicate` / new `add_many`; `ProfileRepo` impls `StoreRepo`, `UnavailableRepo`, `TempRepo`, `KeepsListing` | T40, T60; off-main check of `add_many` (T61) |
| new egui texts | a fixed text without a glyph in egui's font | every `import_error_text`, `import_why_text`, sheet label and header (`…`) | `fixed_texts_have_glyphs` extended (`import_texts`) |
| `Desktop` trait method | a fake missing the picker | `MacDesktop`, `settings_flow` and `menu_flow` fakes | built; T65/T67 |

## Notes

| line | cleared by |
| --- | --- |
| `import/mod.rs`: "Neither parser opens a file, a socket or a process" | by construction: `xml.rs`, `cmdline.rs`, `usergroup.rs`, `check.rs` import no `std::fs`, `std::net` or `std::process`; T24 (`$(touch …)` file absent) |
| `import/mod.rs`: "No type here prints an input value through `Debug`" | T22/T21/T28 (`Debug` of reports holds no planted value), `debug_prints_no_value`, `shown_replaces_controls_and_cuts` |
| `settings_worker.rs` docs: `ReadImport` "no store write and no Keychain call"; `Import` "no Keychain call" | T60 (repo log empty after reads; Keychain log empty) |
| `store.rs` `add_many`: "All or nothing; an empty slice writes nothing" | T40 (`saves` counter, `fail_at` Rename, cap, clash, invalid, `[]`) |
| `settings_model/import.rs`: "`Cancel` sends nothing"; "nothing is written before it" | T53, T56, T65 |
| `files.rs`: "Called on the Settings worker thread, never the UI thread" | narrowed by the caller: `settings_worker::read_import` asserts off-main (T61 `off_main_thread` harness) |
| claims-scan doc lines (task doc, plan, review and orch logs) | the plan's Test table rows each cites (T01–T71); no code line listed |

| note | detail |
| --- | --- |
| flake | `agent::menu_flow disconnect_then_connect_stores_next_cookie` failed once in the combined run (fake Helper wait, 10 s) and passed alone; existing 009 test, only its `FakeDesktop` gained `choose_xml_file`; not a race test of this diff; not in `known-failures.md` |
| plan deviation | `SheetStatus` has `Read` (plan wrote `Done`); `FormEdit` carries the sheet's buffers (`import: Option<ImportEdit>`) so the window draws editor and sheet from one `edit()` borrow; `import_names` takes `&[&str]` |
| Find through the worker | the `Cisco` source reads the fixed `/opt/cisco/...` folders, so it is tested through `find_cisco_in` with temp folders (T46), not through the worker (host-dependent) |
| T22 logs | the parser itself logs nothing; log absence of planted secrets through the worker is T60 and through the controller T66 |
| for the orchestrator | merge origin/dev (overlaps listed under _Not run_), then a _Final runs_ spawn: lint + the test set above on the merged HEAD, and `make security` (new crates `quick-xml` 0.41.0, `shell-words` 1.1.1) |

## Merge with origin/dev

run: quick · merge commit deff305 (origin/dev: tasks 021 open-at-login, 010 reconnect policy)

### Commands run

| command | exit | SHA |
| --- | --- | --- |
| `git merge origin/dev` (10 files in conflict, resolved by hand) | 1 → committed | deff305 |
| `make x CMD="cargo fmt --all --check"` | 0 | deff305 |
| `make x CMD="cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 | deff305 |
| `make x CMD="cargo nextest run -p ocui-core -p agent --no-fail-fast -E 'test(/import\|settings_model\|profile::store\|add_many\|check_candidate\|user_group\|clash_names\|shown_\|push_candidate\|finish_caps\|debug_prints_no_value\|settings_view\|ui::controller/) \| binary(/import_xml\|import_cmdline\|import_files\|profile_store\|settings_flow\|settings_worker\|menu_flow\|off_main_thread\|reconnect_flow/)'"` | 0 (195/195) | deff305 |
| mutation probes (`/tmp/mut.py`: DocType refusal, P2, unknown-option value drop, sheet filter, last-wins; each reverted) | each 2 (its guard test fails) | deff305 |
| `make security-db` (fresh worktree) | 0 | deff305 |
| `make security` (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep) | 0 | deff305 |
| `node scripts/claims-scan.mjs` | 0 (83 lines, all in task docs / logs; none in `crates/`) | deff305 |

Files edited in the merge: `crates/agent/Cargo.toml` (both feature sets + 021's `objc2-service-management`), `crates/agent/src/ui/{controller,settings_view}.rs`, `crates/agent/tests/{off_main_thread,settings_flow,reconnect_flow}.rs`, `crates/core/{Cargo.toml,src/lib.rs}`, `crates/core/src/settings_model/{mod,text,tests,import_tests}.rs`; the plan (T56b row, G4 allow-list, T80 status).

### Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

### Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| 021's new `SettingsMsg` variants (`SetOpenAtLogin`, `OpenLoginItems`, `LoginItemDone`) | a message variant the sheet filter must place | all four filters (`busy_passes`, `read_only_passes`, `prompt_passes`, `sheet_passes`), exhaustive `match`es | sheet: `LoginItemDone` passes (a worker result, as in 021's prompt filter), the other two ignored; T56 lists them; T56b |
| 021's `SettingsEffect::LoginItem` | an effect the import code matches | controller `run_settings`, `settings_view` test harness, `settings_model/tests.rs` `jobs` | both arms kept |
| `Desktop` trait method | a fake missing `choose_xml_file` | `MacDesktop`, `settings_flow`, `menu_flow`, 010's new `reconnect_flow` `NoDesktop` | added to `NoDesktop` |

### Notes

| line | cleared by |
| --- | --- |
| `settings_model/mod.rs` filter table row "the import sheet is open \| `Import(_)`, `Worker`, `Active`, `LoginItemDone(_)`" | T56 (every other variant ignored), T56b |
| `controller.rs` module doc: picker on the main thread; login items on their own worker | T65/T67 (fake picker); 021's own tests |

| note | detail |
| --- | --- |
| resolution choices | kept both sides everywhere; `SettingsState::new` keeps 021's login `Read` effect; `#[cfg(test)]` restored on `mod login_tests` (the union dropped it); the closing brace of `import_refused_text` restored after the `text.rs` union; `off_main_thread::check` got `#[allow(clippy::too_many_lines)]` (021 + 033 cases) and the import case moved to `check_import_read` |
| view | T70's checkbox list now starts with 021's `Open at login` |
| flake | none in this run (the `menu_flow` flake of the first run passed here) |
| uncommitted | `033-log-orch.md` and `033-log-usage.md` carry the orchestrator's own edits; left as they are, not committed by me |
