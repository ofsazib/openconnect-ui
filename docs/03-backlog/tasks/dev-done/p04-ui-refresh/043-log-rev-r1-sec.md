verdict: PASS
mode: security
pass_sha: 3401213

# 043 — security pass, round 1

Run: quick. Full gate not run, by policy. Security mode skips 4.0–4.2 and checks a–g; the normal review runs them. Scope: guard G3 (tray-menu lint fence), the Activate path into the popover, the sleep/wake UI tap, new log lines, deps, packaging scripts, and whether `security_sensitive: false` holds.

## Classification

- G3 (tray-menu fence) is a **convention guard**. It protects UI consistency: no native menu, per ADR 0017. It does not protect a secret, auth, session or data loss. All five forms the AC/plan lists are refused (impl red runs (a)–(e)), and the probes below found no bypass.
- `security_sensitive: false` holds. The diff adds no `unsafe`. No new secret type or Keychain access. No outbound call. No change to the control socket (036) or Helper IPC: `ActivateTarget` changed only in a doc comment, and `UiMsg::Power` is an in-process enum sent only by the monitors' tap. Profile names, IP and uptime show only in the popover UI and AccessKit labels, the same as in the old menu, and never in logs.

## Findings

None blocking.

## Probes (scratch crate /tmp/g3probe: tray-icon 0.26.1, muda 0.21.2, root clippy.toml, workspace Cargo.lock)

| #   | shape                                                                                  | result                                                                                                                                                       |
| --- | -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| a   | `use tray_icon::menu::Menu as M; M::default()` (renamed import + Default)              | refused: disallowed_types ×2                                                                                                                                 |
| b   | `muda::Menu::new()` (direct crate path, same DefId)                                    | refused: disallowed_methods + disallowed_types                                                                                                               |
| c   | `<muda::Menu as Default>::default()` (UFCS)                                            | refused: disallowed_types                                                                                                                                    |
| d   | `&muda::Menu` in a signature                                                           | refused: disallowed_types                                                                                                                                    |
| e   | `let f = TrayIconBuilder::with_menu;` (fn pointer)                                     | refused: disallowed_methods                                                                                                                                  |
| f   | `x.clone()` of a `&tray_icon::menu::Menu` param                                        | refused: disallowed_types (signature)                                                                                                                        |
| g   | `&dyn ContextMenu` → `ns_menu()` (no type named)                                       | not flagged. Needs an existing ContextMenu value; only Menu and Submenu implement it (muda `items/menu.rs:562`, `items/submenu.rs:458`, sealed). Not a route |
| h   | `MenuItemKind::as_submenu().cloned()` (Submenu without naming it)                      | not flagged. A MenuItemKind::Submenu comes only from an existing Menu/Submenu. Not a route                                                                   |
| i   | `TrayIconBuilder::with_menu_on_left_click(true)`                                       | not flagged. A bool, not a menu value. Allowed                                                                                                               |
| j   | generic `M: ContextMenu` boxed                                                         | not flagged. Needs a value; same as g                                                                                                                        |
| k   | method-call form `t.set_menu(None); t.show_menu()`                                     | refused: disallowed_methods ×2                                                                                                                               |
| l   | `TrayIconBuilder::new().with_tooltip().build()` (allow-list route)                     | clean, as expected                                                                                                                                           |
| m   | `TrayIcon::new(Default::default())` (attrs type inferred, not named)                   | refused: disallowed_methods `TrayIcon::new`                                                                                                                  |
| n   | tray-icon 0.26.1 menu inputs (`grep ContextMenu src/`)                                 | only `TrayIconAttributes.menu` (lib.rs:184), `with_menu` (:327), `set_menu` (:574): matches the clippy.toml claim                                            |
| o   | crate-local clippy.toml overriding the root in crates/agent                            | none. Only crates/helper has one, and it copies the fence (manifest.rs pins both lists, a parsed TOML check)                                                 |
| p   | T15 `stale_popover_click_does_nothing` (deny-by-default on a stale popover row)        | PASS                                                                                                                                                         |
| q   | T25 `sink_taps_sleep_and_wake_to_ui` (tap sends only Power; Path/Wifi stay off the UI) | PASS                                                                                                                                                         |

## Checks

- h: `make security` exit 0 at 3401213 (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep: "all scanners passed"). New dev-dependency `png` 0.18.1 was already in the lock graph through tray-icon (Cargo.lock adds only the edge), and its licence passes cargo deny. The diff adds no `unsafe`. Its one new log line, `popover_window_failed` with the window-creation error, carries no personal data. `packaging/app-icon.sh` uses a fixed source path, `mktemp -d` and an EXIT trap, and quotes its arguments.
- i: the clippy.toml claims (lines 14–19) were checked against the tray-icon and muda sources (probe n, impls at muda menu.rs:562 and submenu.rs:458). The app.md:47 fence line matches the lists in both clippy.toml files.
- k: G3 is a convention guard (see Classification). Its mechanism is by construction: a sealed trait plus a type ban resolved by the compiler. There is no regex. The red runs are manual (plan Known limit 8).

## Notes (non-blocking)

- accept: G3 does not cover an `NSMenu` set through objc2 or a menu from another crate (plan Known limit 8). That route needs `unsafe`, which the Agent allows only in the ADR-listed platform modules. Convention guard.

## Commands run

| command                                                                                                                                           | exit                   |
| ------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| `git fetch origin`; `git diff origin/dev...HEAD` (stat, clippy/cargo/manifest/packaging, runtime/controller/platform/keys, tray.rs)               | 0                      |
| `make security`                                                                                                                                   | 0                      |
| `cargo clippy --offline` in /tmp/g3probe (probes a–m, two runs)                                                                                   | 0 (warnings as listed) |
| `grep -rn ContextMenu` tray-icon 0.26.1 / muda 0.21.2 sources                                                                                     | 0                      |
| `make x CMD="cargo nextest run -p ocui-core stale_popover_click_does_nothing && cargo nextest run -p agent --lib sink_taps_sleep_and_wake_to_ui"` | 0                      |
