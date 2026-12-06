# 045 — implementer round 1 (build)

run: quick · risk: normal · plan review: passed (`045-log-rev-r1-plan2.md`)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo nextest run -p ocui-core theme:: settings_model:: popover:: ui_model::"` (283 tests) | 0 | d838230f |
| `make x CMD="cargo nextest run -p agent --lib ui::"` (120 tests) | 0 | d838230f |
| `make x CMD="cargo nextest run -p agent --test build_config bundled_fonts_have_notices"` | 0 | d838230f |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings"` | 0 | d838230f + uncommitted (module docs only, committed as afe161d9) |
| `make security-db` | 0 | d838230f |
| `node scripts/merge-recheck.mjs --pre-review` | `merge-dev` | afe161d9 |
| `node scripts/claims-scan.mjs` | 0 (84 lines, see Notes) | afe161d9 |
| `curl` Inter 4.1 release zip + `LICENSE.txt` at v4.1; `fontTools.subset` 4.60.2 (temp venv) | 0 | — |

| files edited |
| --- |
| `crates/core/src/theme/{mod,tests}.rs` |
| `crates/core/src/settings_model/{mod,text,tests}.rs`, `live.rs`, `live_tests.rs` (new) |
| `crates/core/src/popover/{mod,tests}.rs` |
| `crates/agent/src/ui/{theme,popover_view,settings_view,tray,mod,prompt_view,otp_view,trust_view,uninstall_view}.rs`, `render_tests.rs` (new) |
| `crates/agent/assets/inter-regular.ttf`, `inter-semibold.ttf`, `inter.txt`, `Inter-OFL.txt` (new) |
| `crates/agent/tests/build_config.rs` |
| `packaging/third-party-header.md` |
| `docs/01-technical-specs/01-architecture/decisions/0019-bundle-the-inter-font.md` (new), `docs/01-technical-specs/07-coding-standards/app.md` |

## Not run

| what | why |
| --- | --- |
| final runs (lint + types + the changed-file tests on a clean tree at the last code commit, `make security`) | `merge-recheck --pre-review` said `merge-dev`: origin/dev moved (paths in Notes); a _Final runs_ spawn runs them on the merged HEAD |
| preflight, test-related | run level quick |
| `make bundle` (the `## Fonts` section in the shipped `THIRD-PARTY.md`) | needs `make bundle-openconnect` (Homebrew); the header text is checked by `bundled_fonts_have_notices` |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| toggles become `Role::Switch` | a11y role of boolean controls | `grep -rn "Toggle::new" crates/agent/src/ui` → 7 toggles; uninstall's `Also remove…` and import preview rows are check boxes (not toggles) | `toggle_is_a_switch_row`, `toggles_flip_settings`, `kill_switch_toggles_are_labelled`, `show_in_dock_toggle`, `labels_from_042_present` |
| theme not installed on a window | window without tokens | `grep -n "EguiWindow::open" crates/agent/src/ui/tray.rs` → settings, uninstall, popover (had it), prompt, OTP, trust (added) | `*_fits_at_body_size` (4 views, harness now installs the theme) |
| appearance change not routed | `ThemeChanged` per window | settings, popover (had it); prompt, OTP, trust → `dialog_theme_event` | mapping `appearance_event_reaches_dispatch_and_redraws` (kept); routing read-checked (event loop, no unit seam) |
| text colour not from the palette | stray colour / pair | every text of Profiles, General, popover × dark, light | `frame_text_contrast` (pair ∈ `TEXT_PAIRS`, ratio) |
| `interact_size.y = 28` broke check-box clicks | global spacing change | reverted; import preview check box | `import_sheet_clicks_send_messages` |

## Notes

| item | note |
| --- | --- |
| origin/dev moved | `merge-dev`: `.github/workflows/brew-drift.yml`, `.github/workflows/release.yml`, `.gitleaks.toml`, `crates/helper/tests/openconnect_bundle.rs`, `docs/00-requirements/03-requirements/requirements.md`, `docs/01-technical-specs/07-coding-standards/app.md` (this task edits it too), `docs/03-backlog/roadmap.md`, `packaging/brew-lock.txt`, `packaging/bundle-openconnect.sh` (it builds `THIRD-PARTY.md` from `packaging/third-party-header.md`: the new `## Fonts` rows start with `i`/`U`, so its `^\| [be]` and `^\| lib/` counts are unchanged — re-check after the merge) |
| plan deviations | `Palette::text()`/`surface()` named `text_of()`/`surface_of()`; Busy state line = the menu status line (not the card title: `Disconnecting`'s title is `Disconnected`); the header's tab order is Connect/Disconnect then `Edit` (right-to-left layout); the light tints and `ok`/`warn`/`error` values were tuned until `state_colours_differ_in_lightness` and `text_pairs_meet_contrast` passed (light ok `#137A3E`, warn `#5E4200`, error `#A8231A`; dark busy tint `#30270A`, error tint `#1F0B0E`); `Ok` text is not drawn on `TintOk` (the card title uses `text`); `long_name_and_host_truncate` uses a 64-char name (Profile name cap), not 120; `prompt_windows_theme_events_route` became `settings_live_card_change_redraws` + `dialog_theme_event` (routing has no unit seam) |
| state-line rows | `state_line_table` covers `Connected`, `Connecting`, `AwaitingOtp`, `Disconnecting`, idle, other Profile (plan re-check note) |
| red seen | theme tests red before the token change (contrast, lightness); render contrast red on disabled/listed pairs before the fade detection; popover/settings tests red on role `CheckBox` before `Switch`; the four `*_fits_at_body_size` tests and `settings_live_card_change_redraws` passed at first run (guards, not seen red) |
| claims list | 84 lines, all in task docs/logs and spec A5 (`docs/03-backlog/…`, `openconnect-ui-requirements-v1.md:127`); no code, docstring or ADR line listed. Cleared by: plan rows (reviewed in plan review); A5 is the spec, not this diff |
| disabled text | render contrast exempts faded text (vertex alpha < 255: a disabled control, WCAG 1.4.3) and the icon family (closed list, `assert_scale_and_contrast`) |

## Final runs fix (merged HEAD)

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo nextest run -p agent --no-fail-fast --lib --test build_config --test settings_flow --test menu_flow --test launch_flow --test trust_flow --test trusted_flow --test otp_flow --test password_prompt_flow --test hotkey_flow --test helper_setup_flow --test tray_quit --test settings_worker --test app_settings_worker --test single_instance --test control_flow"` | 100 (7 failed, 529 passed) | 40e50127 |
| `make x CMD="cargo nextest run -p agent --test reconnect_flow --test otp_flow --test password_prompt_flow"` | 0 (91) | 40e50127 |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core theme:: settings_model:: popover:: ui_model:: && cargo nextest run -p agent --lib ui:: && cargo nextest run -p agent --test build_config bundled_fonts_have_notices && cargo nextest run -p agent --test settings_flow --test menu_flow --test launch_flow --test trusted_flow --test hotkey_flow --test control_flow --test reconnect_flow"` (283 + 120 + 1 + 194) | 0 | 24f6b675 (clean tree) |
| `make security` | 0 | 24f6b675 |

| failing test | cause | outcome |
| --- | --- | --- |
| `agent::settings_flow stalled_store_and_keychain_keep_frames`, `stalled_worker_keeps_sheet_responsive` | this task: their bare `egui::Context` had no theme, so the named text style `ocui-subtitle` was missing (egui panics) | fixed in `crates/agent/tests/settings_flow.rs` (24f6b675): the context runs `theme::install`, as `tray` does for every window |
| `agent::build_config perf_selftest_is_off_in_the_product` | from dev (task 034.04): `make -n bundle` with GNU Make 3.81 prints the cargo line's `$(for t in …)` unexpanded, so the `--target` words aren't there; the Makefile and that test's code are the same as origin/dev's (this task only adds `bundled_fonts_have_notices` in the file) | not fixed (outside this task's diff) |
| `agent platform::sso::tests::{closed_cell_spawns_nothing, dropping_the_child_or_closing_the_cell_kills_it, fake_records_exact_argv_env_and_user, refused_binary_shapes_start_nothing}` | the run's setup: `fake-openconnect missing … run the tests with --workspace` (the fake binary is built only by a workspace run); `platform/sso` isn't in this task's diff | not a regression; not run with `--workspace` (quick) |

| not run | why |
| --- | --- |
| `bash packaging/bundle-openconnect.sh` | it copies Homebrew's openconnect (9.21 is installed here); the coordinator allowed it only without Homebrew openconnect |
