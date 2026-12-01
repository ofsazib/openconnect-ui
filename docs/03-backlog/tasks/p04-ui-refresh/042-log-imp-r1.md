# 042 — implementation, round 1

run: quick · mode: build · plan: `042-log-plan.md` (Test table statuses updated to `pass (85338cf)`)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy --all-targets --all-features -p agent -p ocui-core -- -D warnings"` | 0 | 4c48aac |
| `make x CMD="cargo nextest run -p ocui-core -p agent --no-fail-fast -E 'package(ocui-core) \| (package(agent) & (kind(lib) \| binary(settings_flow) \| binary(trusted_flow) \| binary(history_worker))) - test(/platform::sso::tests/)'"` (1197 passed) | 0 | 4c48aac |
| `node scripts/merge-recheck.mjs --pre-review` | continue | 4c48aac |
| `make test` | not run (run level quick) | — |
| `python3 -m fontTools.subset emoji-icon-font.ttf --unicodes=1F464,1F6E1,1F553,2699,1F511 --no-hinting --desubroutinize --output-file=crates/agent/assets/icons.ttf` (fontTools 4.60.2) | 0 | — |

| files edited |
| --- |
| `crates/core/src/theme/mod.rs`, `crates/core/src/theme/tests.rs` (new), `crates/core/src/lib.rs`, `crates/core/Cargo.toml` |
| `crates/core/src/settings_model/{mod.rs, form.rs, history.rs, text.rs, general.rs, launch.rs, trusted.rs, tests.rs, totp_tests.rs}`, `ui_refresh_tests.rs` (new) |
| `crates/agent/src/ui/theme.rs` (new), `crates/agent/src/ui/{mod.rs, settings_view.rs, tray.rs, controller.rs}`, `crates/agent/src/runtime/mod.rs`, `crates/agent/src/platform/egui_window.rs` |
| `crates/agent/assets/icons.ttf`, `icons.txt`, `emoji-icon-font-mit-license.txt` (new) |
| `crates/agent/tests/settings_flow.rs`, `docs/01-technical-specs/07-coding-standards/app.md` |

## Not run

| what | why |
| --- | --- |
| final writing run `make test` | `merge-recheck --pre-review` → `merge-dev` (origin/dev moved: 037.01 touched `crates/agent/src/{instance.rs, main.rs, runtime/handover.rs}`, `crates/agent/tests/single_instance.rs`, `crates/core/src/instance.rs`, `app.md`, `requirements.md`, `roadmap.md`); a _Final runs_ spawn runs it on the merged HEAD |
| `agent platform::sso::tests` (4) | they need the `fake-openconnect` binary that only a `--workspace` build makes ("run the tests with --workspace"); code not touched by this task; in `make test` |
| `crates/agent/tests/reconnect_flow.rs` | heavy binary; its only link to this task is `Tab(SettingsTab::History)` (variant kept); in `make test` |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| boolean drawn as checkbox | the window's booleans | `grep -n "Checkbox::" settings_view.rs` → only the import preview's `Checkbox::without_text` (D10) left | 6 toggles in `toggles_flip_settings` |
| typed secret cleared without its `Change` flag | writers of `form.password` / `form.totp` | `grep -rn "\.password\.clear()\|\.totp\.clear()" crates/core/src/settings_model/mod.rs` → 0 left (all via `clear_password` / `clear_totp`; `FormBuffers` replacements carry `change_*: false`) | `secret_change_resets_where_buffer_clears` (9 steps × kinds) |
| removed placeholder (`STORED_HINT`, `password_hint`, `totp_hint`) | readers of the old fields | `grep -rn "STORED_HINT\|password_hint\|totp_hint" crates/` → 0 | D6 rows + the build deviation below |
| modal drawn only on one section | modals in `draw` | `prompt`, `clear_confirm`, `import_sheet` all after the section match | `prompt_drawn_in_every_section`, `sheet_rethemes_and_stays` |
| row overflowing the editor at the minimum width | horizontal rows of radio choices | `auth_row`, Routing and DNS choices → `horizontal_wrapped`; other `ui.horizontal` rows (18) measured | `min_size_nothing_overlaps` (4 sections) |

## Notes

| item | detail |
| --- | --- |
| D6 build deviation 1 | `settings_view.rs::import_sheet_controls_labelled` — setup: none — expected value: the window's check-box list drops `Open at login`, `Connect on launch` (now in the General section; section navigation kind) |
| D6 build deviation 2 | `settings_view.rs::read_only_nodes_disabled` — setup: none — expected value: `seen >= 3` → `seen >= 2`, plus `Add Profile` and `Import…` asserted disabled: the read-only state's list is empty, so the empty state (D4) draws `+` and `Import…` only. D4 kind; the plan's "no existing test draws an empty list" missed this `Worker { list: [] }` setup |
| D6 build deviation 3 | `crates/agent/tests/settings_flow.rs::add_fill_save_refreshes_menu` — setup: none — expected value: `password_hint == Some("••••••••")` → `password_row == SecretRow::InKeychain` (In Keychain kind). The plan's AC 2 integration row said no integration test read `password_hint`; it did (line 285) |
| D6 setup-only additions | `launch_controls_follow_view`, `star_label_default_and_controls_labelled`, `hotkey_recorder_accessible` use the new test helper `general()` (= `Tab(General)`); `open_trusted` also clears `sent` after its sidebar click (navigation message, not the test's subject) |
| Test row narrowed | §13 line 3 controller test covers sheet and prompt; the History confirm can't open in `settings_flow.rs` (`HistoryDeps::none()`: no data directory, `Clear History` disabled), so its re-theme case is in `sheet_rethemes_and_stays` (sheet, prompt, confirm) |
| layout fix | auth, Routing and DNS radio rows wrap (`horizontal_wrapped`); found red by `min_size_nothing_overlaps` (`Authentication: Single sign-on (browser)` past 640 px) |
| red seen | `header_follows_form`, `secret_change_resets_where_buffer_clears`, `min_size_nothing_overlaps`, `sheet_rethemes_and_stays`, `icons_have_glyphs`, `change_messages_refused_by_filters` failed before their fix in this round |
| claims: `settings_view.rs` module docs "The modals are drawn in every section" | `prompt_drawn_in_every_section`, `sheet_rethemes_and_stays` |
| claims: toggles "(closed list)" of 6 | `toggles_flip_settings`; sweep row 1 |
| claims: `theme.rs` "outside the text fallback chains, so no text glyph changes" | `icons_have_glyphs` (body font has no U+1F6E1 after install), glyph tests after install |
| claims: `theme.rs` "so egui-winit's own `system_theme` … never decides it" | `apply_within_one_frame` (system Light + apply Dark → dark) |
| claims: `controller.rs` `on_appearance` "touches no window state, so an open sheet, prompt or confirm stays" | `appearance_change_keeps_sheet_prompt_confirm` (sheet, prompt); the arm reads only `self.theme` (by construction) |
| claims: `form.rs` / `mod.rs` "`Change` … acts only as `change_password` / `change_totp` say" | one fn `can_change` for both; `change_secret_allow_list` |
| claims: `text.rs` `IN_KEYCHAIN` "no field and nothing of the secret is drawn" | `in_keychain_change_cancel`, `assert_in_keychain` (no `PasswordInput`, no `•`) |
| claims-scan | `node scripts/claims-scan.mjs` lists doc lines only (task docs, spec, register: none added by this round's code commit besides `app.md`'s two layout lines, cleared by the module list being literal) |
| for the orchestrator | `result: partial — origin/dev moved`; merge `origin/dev`, then a _Final runs_ spawn |
