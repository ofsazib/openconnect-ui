# 043 — implementation log, round 1

run: quick · mode: build · plan review: passed (`043-log-rev-r1-plan2.md`)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo check --workspace --all-targets --all-features && cargo nextest run -p ocui-core popover ui_model theme control && cargo nextest run -p agent --lib ui:: keys runtime::system && cargo nextest run -p agent --test menu_flow --test control_flow --test reconnect_flow --test hotkey_flow --test app_icon --test launch_flow && cargo nextest run -p helper --test manifest"` (185 + 82 + 149 + 4 tests, all pass) | 0 | 0465e3e |
| `make security-db` (fresh worktree, setup) | 0 | 0465e3e |
| `make security` | 0 | 0465e3e |
| `make bundle` (T2: release builds, `app-icon.sh`, `check-bundle.sh`) | 0 (`check-bundle: ok`; `Contents/Resources/AppIcon.icns` written) | 0465e3e |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` | 0 | 0465e3e |
| `node scripts/claims-scan.mjs` (76 lines) | 0 | 0465e3e |
| red: `cargo nextest run -p agent sleep_and_wake_reach` with `start_monitors` passing no tap (reverted) | 100 (timeout: no `Power`) | ae07e50 + uncommitted |
| red T27 (a)–(d): scratch `with_menu`, `TrayIcon::new(TrayIconAttributes{menu})`, `TrayIcon::with_id`, `SubmenuBuilder::build` in `tray.rs` → `make x CMD="cargo clippy -p agent --lib -- -D warnings"`: 10 errors (`disallowed_methods` on `TrayIcon::new`, `TrayIcon::with_id`, `TrayIconBuilder::with_menu`, `Menu::new` ×2, `SubmenuBuilder::build`; `disallowed_types` on `TrayIconAttributes`, `Menu` ×2, `SubmenuBuilder`) (reverted) | 101 | e18bad6 + uncommitted |
| red T27 (e): scratch `struct FakeMenu; impl tray_icon::menu::ContextMenu for FakeMenu {}` → `E0277 the trait bound FakeMenu: muda::sealed::Sealed is not satisfied` (reverted) | 101 | e18bad6 + uncommitted |

Files edited: `Cargo.toml`, `Cargo.lock`, `clippy.toml`, `crates/helper/clippy.toml`, `crates/helper/tests/manifest.rs`, `crates/core/src/lib.rs`, `crates/core/src/popover/{mod,tests}.rs` (new), `crates/core/src/ui_model/{mod,view,action,card_tests}.rs` (`card_tests` new), `crates/core/src/control/mod.rs`, `crates/core/src/theme/{mod,tests}.rs`, `crates/agent/Cargo.toml`, `crates/agent/assets/{icons.ttf,icons.txt}`, `crates/agent/src/keys.rs`, `crates/agent/src/platform/egui_window.rs`, `crates/agent/src/runtime/{mod,system}.rs`, `crates/agent/src/ui/{controller,icon,mod,popover_view,theme,tray}.rs` (`popover_view` new), `crates/agent/tests/{app_icon,menu_flow,reconnect_flow}.rs` (`app_icon` new), `packaging/app-icon.sh` (new), `packaging/bundle.sh`, `packaging/icon-1024.png` (deleted), `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/01-technical-specs/01-architecture/architecture.md`, `docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md`, `043-log-plan.md` (Test table status).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| glyph missing from egui's text fonts (`★` in Profile labels panicked epaint in tests) | text drawn in the body font with a character the bundled fonts lack | `grep -rn "★\|⌘\|⌃\|⌥\|⇧" crates/agent/src crates/core/src/ui_model crates/core/src/popover`: `DEFAULT_MARK` (★, Profile labels), the footer shortcuts (⌘); the hotkey label is words already (`Shortcut::label`, task 024) | `★` and `⌘` added to the icon font subset (`Icon::Star`, `Icon::Command`) and drawn through the icon family by `popover_view::text_galley` (closed list of the two); `icons_have_glyphs` asserts both glyphs in the icon family and neither in the body font; `rows_keep_labels_and_switch_exposes_state` draws `Disconnect ★ P00` and `⌘,` / `⌘Q` |
| row focused by the arrow keys stayed outside the scroll list | focus moved by keyboard into a clipped area | the only `ScrollArea` the popover draws (the Profile list); action rows and footer are not in a scroll area | `row_ui` scrolls a focused row whose rect is outside the clip; `twelve_profiles_scroll_inside_max_height` |
| switch looked up by label matched the status line too | two AccessKit nodes with one label (title and status both `Disconnected`) | `rows_keep_labels…`, `switch_flip…` (the two switch lookups) | `switch_node` filters by `Role::CheckBox` and asserts one match |
| menu-path fence (G3) | deny-list lint over a sealed trait | every tray-icon 0.26.1 menu input and every muda 0.21 `ContextMenu` value route (plan G3) | 4 types, 15 methods in both `clippy.toml`; `manifest.rs` pins both lists; T27 red runs (a)–(e) |
| monitors compared in winit's order | list compared by position | `display_input` (the one comparison) | sorted before compare; `monitor_list_change_is_display_changed` (reordered → none) |

## Notes

| item | note |
| --- | --- |
| Test table | every row `pass` at 0465e3e (T2 per the `make bundle` row; T27 by the red runs above) |
| deviation 1 | the fence names `tray_icon::menu::SubmenuBuilder` (and `…::SubmenuBuilder::build`): muda's `builders` module is private, so the plan's `tray_icon::menu::builders::SubmenuBuilder` is not a path; the re-export is the only public path to the type |
| deviation 2 | the icon font subset grows from 5 to 7 glyphs (`U+2605 ★`, `U+2318 ⌘`; `assets/icons.txt` regenerate line updated); the icon family stays outside the text fallback chains (042's rule kept, tested) |
| deviation 3 | `PopoverWin.focused_once` is not needed: `EguiWindow::frame` shows and focuses the window after its first frame (existing) |
| deviation 4 | the `Disconnect` row (active Profile not listed) takes the card's marked dot (`Up` / `Busy`), like the Profile row it stands for |
| T6 / T7 | `REOPEN_GRACE` boundary asserted at 299 ms (stays closed) and 300 ms (opens) |
| T4 | glyph match: IoU of each drawn glyph with its own `@2x` asset ≥ 0.80 and above the other two assets |
| claims list | `clippy.toml:14` "takes a menu only as a `Box<dyn ContextMenu>`" → cleared by tray-icon 0.26.1 source (`lib.rs:184`, `with_menu`, `set_menu` signatures) and T27 (a)–(c); `clippy.toml:17` "implemented only for `Menu` and `Submenu`" → cleared by T27 (e) (sealed) and muda 0.21.2 `items/menu.rs:562`, `items/submenu.rs:458`; `app.md:77` "created and touched only there" → existing rule, reworded (menus → popover window), mechanism `MainThreadMarker` / main-thread loop unchanged; ADR 0017 line 8 → not in this round's diff (orchestrator); plan, review and task-doc lines → task logs, not product docs |
| for the orchestrator | the task doc's §2 / §4c "UiCommand" is `UiMsg::Menu(<MenuId>)` in the code; `★`/`⌘` glyphs: see deviation 2 |
