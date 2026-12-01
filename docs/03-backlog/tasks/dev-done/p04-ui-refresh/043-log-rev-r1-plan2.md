# 043 — review r1 (plan re-check)

verdict: FAIL
mode: plan
pass_sha: ed1dd7a

Scope: F1, F2 (the implementer's `## Plan fix`, ed1dd7a), F3, F4 (the orchestrator's wording edits, eb847d9) and the deferred `height()` note (T35).
Nothing was built or run (plan mode). The full gate was not run, by policy.
To check the G3 claims I read the dependency sources: tray-icon 0.26.1 and muda 0.21.2 (the version in `Cargo.lock`).

## Re-check

| finding     | result                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1          | Fixed. Three pure steppers are now tested: `popover_on_msg`, `popover_on_wish` and `display_input`. T24 has a red path: `popover_on_wish` is absent and today's code calls `show_menu`. T25 covers the `Power` → Close join and adds a `reconnect_flow` controller test, red when `start_monitors` passes no tap. T26 covers the monitor list equal, reordered, added, removed, moved, resized and rescaled. Step 12's run now includes `reconnect_flow`.                                                                    |
| F2          | Fixed in G3 and _Siblings_, but the Architecture section is stale (F5). Verified against the dependency sources: `ContextMenu: sealed::Sealed` (`muda-0.21.2/src/context_menu.rs:11`), implemented only for `Menu` (`items/menu.rs:562`) and `Submenu` (`items/submenu.rs:458`). `TrayIconAttributes.menu`, `TrayIcon::new` and `TrayIcon::with_id` are now in the fence and in _Siblings_. T27 red runs (a)–(e) include the attributes path and a sealed-trait impl defined in the scratch edit. Known limit 8 is restated. |
| F3          | Fixed. Task doc §8 has the six Known-limit bullets as given.                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| F4          | Fixed. The Doc-fix rows `README.md:49-50`, `:56`, `:67` and `app.md:75-76` are present with exact text. The new rows `README.md:97`, `system.rs:43`, `view.rs:96` and the `tray.rs` / `ui/mod.rs` / `icon.rs` rows have exact text.                                                                                                                                                                                                                                                                                          |
| height note | Fixed. `height()` says where the `Disconnect` row and the empty row count. `list_height(window_h)` shrinks only the Profile list, not below `ROW_H`. T35 covers this in core and in kittest (`Quit` stays inside a clamped window).                                                                                                                                                                                                                                                                                          |

## Findings

### F5 — [wording] The Architecture "Lint fence" bullet contradicts the rewritten G3

- `docs/03-backlog/tasks/p04-ui-refresh/043-log-plan.md:215-219` still lists the round-1 fence: two types and four methods. G3, T27 and the `app.md:46` doc-fix row now list four types, plus more methods. A builder who follows the Architecture section would commit a fence that T27 (b)–(d) cannot fail.
- Replace lines 215-219 with this text (old → new):
  - Old: "- **Lint fence** (`clippy.toml`, copied into `crates/helper/clippy.toml`): `disallowed-types` `tray_icon::menu::Menu`, `tray_icon::menu::Submenu`; `disallowed-methods` `tray_icon::TrayIconBuilder::with_menu`, `tray_icon::TrayIcon::set_menu`, `tray_icon::TrayIcon::show_menu`, `tray_icon::menu::ContextMenu::show_context_menu_for_nsview`."
  - New: "- **Lint fence** (`clippy.toml`, copied into `crates/helper/clippy.toml`), as G3: `disallowed-types` `tray_icon::menu::Menu`, `tray_icon::menu::Submenu`, `tray_icon::menu::builders::SubmenuBuilder`, `tray_icon::TrayIconAttributes`; `disallowed-methods` `tray_icon::TrayIconBuilder::with_menu`, `tray_icon::TrayIcon::{new, with_id, set_menu, show_menu}`, `tray_icon::menu::ContextMenu::show_context_menu_for_nsview`, `tray_icon::menu::Menu::{new, with_id, with_items, with_id_and_items}`, `tray_icon::menu::Submenu::{new, with_id, with_items, with_id_and_items}`, `tray_icon::menu::builders::SubmenuBuilder::build` (one entry per method)."
- Class: a plan section left behind when a guard was rewritten. Other places that state the fence contents:

| site                                       | result  |
| ------------------------------------------ | ------- |
| G3 row                                     | current |
| T27 red runs                               | current |
| _Siblings_ rows                            | current |
| `app.md:46` doc-fix row                    | current |
| Architecture "Lint fence" bullet (215-219) | stale   |

## Non-blocking notes

- accept: `Menu::default()` is not in the method list. The type ban catches it because the call names `Menu`.

## Commands run

| command                                                           | exit |
| ----------------------------------------------------------------- | ---- |
| `git pull --ff-only`                                              | 0    |
| `git log --oneline -4` / `git diff 28e18aa HEAD` (task doc, plan) | 0    |
| `grep`/`sed` over the plan                                        | 0    |
| `grep`/`sed` over `muda-0.21.2/src` (sealed trait, impls)         | 0    |
