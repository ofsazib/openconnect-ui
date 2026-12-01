verdict: PASS
mode: security
pass_sha: 192821c08696de217e6136c79cd598079d3db2c5

# 042 — review round 1, security pass

Scope (reviewer-rare → _Security pass_): steps 1–2, 4b probes, checks h, i, k on the secret rows
(`In Keychain` / `Change` / `Cancel`), the new guards (filters for `ChangeSecret` / `CancelChange`,
`can_change` allow-list), the appearance path and the new asset. 4.1–4.2 and checks a–g are the
normal reviewer's. Full gate not run, by policy; run: quick, so no test-related.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## Findings

None blocking.

## Probes

| probe                                                                                                                                                                                                                                                                                                                                                | result                                                                                                                                                           |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Type a secret while status `Unknown`, then `Status{Stored}` arrives (would hide a typed buffer under `In Keychain`), both kinds                                                                                                                                                                                                                      | not reachable: `select` sets `busy` until `Status`, `edit()` gives `Secret::Show`; buffer 0, row `InKeychain`, `Change` → `Field{cancel:true}` with empty buffer |
| `CancelChange(Password)` without `Change` (Stored/Stored)                                                                                                                                                                                                                                                                                            | ignored, both rows `InKeychain`                                                                                                                                  |
| `Change(Password)`, type "abc", `CancelChange(Totp)`                                                                                                                                                                                                                                                                                                 | ignored; password row `Field{cancel:true}`, buffer kept                                                                                                          |
| `ChangeSecret(Password)` twice                                                                                                                                                                                                                                                                                                                       | no-op second time                                                                                                                                                |
| `Status` for the other Profile id while changing                                                                                                                                                                                                                                                                                                     | ignored                                                                                                                                                          |
| Same-id `Status{Stored}` refresh while changing                                                                                                                                                                                                                                                                                                      | row stays `Field{cancel:true}`, buffer kept (no hidden buffer)                                                                                                   |
| `format!("{:?} {:?}", view, form)` after typing                                                                                                                                                                                                                                                                                                      | typed secret absent; `HeaderView` Debug omits name/server                                                                                                        |
| Filters: wildcard arm in `busy/read_only/prompt/sheet/confirm_passes`, `ends_recording`                                                                                                                                                                                                                                                              | none (exhaustive match, by construction); both new variants in each refusing arm                                                                                 |
| InKeychain branch of `secret_row` (settings_view.rs)                                                                                                                                                                                                                                                                                                 | draws label, icon, `In Keychain`, `Change` only; `Secret` unused, no field node; Field branch hint is `""` (no placeholder, no length)                           |
| Existing/new secret tests: `secret_row_in_keychain_change_cancel`, `change_secret_allow_list`, `change_messages_refused_by_filters`, `secret_change_resets_where_buffer_clears`, `totp_never_in_state_text`, `totp_buffer_cleared`, `in_keychain_change_cancel`, `password_masked_undo_cleared`, `totp_masked_undo_cleared`, `tab_order_in_keychain` | all pass                                                                                                                                                         |
| New `unsafe`, log lines, env, `Command`, fs in diff                                                                                                                                                                                                                                                                                                  | none; platform appearance via winit `Window::theme` / `ThemeChanged` only                                                                                        |
| New asset `crates/agent/assets/icons.ttf`                                                                                                                                                                                                                                                                                                            | subset of egui's emoji-icon-font, MIT licence file and build recipe committed; no new crate (Cargo.lock unchanged)                                               |
| `make security`                                                                                                                                                                                                                                                                                                                                      | all scanners passed                                                                                                                                              |

Sibling table (guard class "a secret row reveals or keeps a buffer only under a Stored secret after an explicit Change"):

| shape                                                                                | result                    |
| ------------------------------------------------------------------------------------ | ------------------------- |
| Cancel without Change                                                                | refused                   |
| Cancel of the other kind                                                             | refused                   |
| Change outside `can_change` (allow-list rows, covered by `change_secret_allow_list`) | refused                   |
| Status → Stored over a typed buffer                                                  | unreachable (busy)        |
| Foreign-id Status                                                                    | ignored                   |
| Change during busy / read-only / prompt / sheet / confirm                            | refused (filters, tested) |

## Notes (non-blocking)

- accept: task doc frontmatter comment (`security_sensitive: false # … no guard …`) while the plan
  adds two guards; both are UI-state guards the plan marks "not a security boundary", and no
  probe shows they protect a secret. Wording only; the orchestrator may reword to "no security guard".
- accept: `claims-scan` lists 104 doc lines; the secret-related claims (AC 4 "never a masked value
  of its length", module docs "no field and nothing of the secret") are backed by
  `assert_in_keychain` (no `•` in any node label/value/placeholder) and the probes above.

## Commands run

| command                                                                                                  | exit |
| -------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                       | 0    |
| `make x CMD="cargo test -p ocui-core --test zz_probe_042_sec -- --nocapture"` (temporary probe, deleted) | 0    |
| `make x CMD="cargo test -p ocui-core --lib -- <6 secret/filter tests>"`                                  | 0    |
| `make x CMD="cargo test -p agent --bins --lib -- <4 secret view tests>"`                                 | 0    |
| `make security`                                                                                          | 0    |
| `node scripts/claims-scan.mjs`                                                                           | 0    |
| `node scripts/test-evidence.mjs check --app app --task-doc …`                                            | 0    |
