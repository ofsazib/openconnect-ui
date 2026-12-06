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
