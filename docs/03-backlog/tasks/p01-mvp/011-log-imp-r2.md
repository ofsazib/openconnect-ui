run: quick

# 011 — implementation round 2 (fix, size full)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core -E 'test(/settings_model\|ui_model\|has_password\|next_auth\|credentials/)' && cargo nextest run -p agent -E 'binary(settings_flow) \| binary(settings_worker) \| binary(off_main_thread) \| binary(tray_quit) \| binary(menu_flow) \| test(/settings_view\|lazy_store\|poll_ready_once\|settings_window_attributes\|has_password_items\|cookies/)'"` (core 88 pass, agent 62 pass) | 0 | fac6f1f |
| red check T32b/T32c: `written` and `is_live` disabled → both fail (`a written account stays on the retry list`, `retry_kinds_live_table`); restored | 100 (expected) | fac6f1f + uncommitted (temporary) |
| red check T49b: r1 renderer shape (mutable buffer + `add_enabled(view.fields)`, `FormEdit` forced `Edit`) → `read-only Name: edited while disabled` (`"ZZ-AX-EDIT-011"` vs `"Work"`); restored | 100 (expected) | fac6f1f + uncommitted (temporary) |
| `make security` (gitleaks, cargo audit/deny, osv-scanner, semgrep: all passed; code tree clean, HEAD e12be12 = fac6f1f code + task logs; only the orchestrator's `011-log-usage.md` dirty) | 0 | e12be12 |
| `node scripts/claims-scan.mjs` | 0 | e12be12 |
| `node scripts/merge-recheck.mjs --pre-review` → `continue` (origin/dev not moved) | 0 | fac6f1f + uncommitted |

| files edited |
| --- |
| `crates/core/src/settings_model/{mod,form,tests}.rs`, `crates/core/src/credentials/{mod,memory}.rs` |
| `crates/agent/src/runtime/{settings_worker,cookies}.rs`, `crates/agent/src/ui/{settings_view,controller}.rs` |
| `crates/agent/tests/{settings_worker,settings_flow,menu_flow}.rs` |
| `docs/03-backlog/tasks/p01-mvp/011-log-plan.md` (Fix Round 2; G4 row, `edit()` API line, Stale-retries sibling row, Known limits 14–15) |

## Not run

| what | why |
| --- | --- |
| `make test` (final writing run, evidence report) | run level quick (blocked by the run-level guard) |
| real window on screen with VoiceOver | needs a person at the Mac (§11 QA); kittest drives the same AccessKit `SetValue` path |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F1 | deferred Keychain delete keyed by an account that can become live again | `StaleItem::{Password, AllOf, Cookie}`; every password writer (`grep -rn '\.set(' crates/agent/src` → only the worker's `Set` and `Move` sets) | `written` after each successful `set`; `is_live` exhaustive over `StaleItem` in `retry`; `Cookie` stays Known limit 13; T32b (6 back shapes × 4 later jobs), T32c (every kind, live and gone) |
| F2 | in-place edits bypassing the reducer's state filters | every in-place edit of the window (5 text fields + password); `grep -rn 'form_mut\|buffers_mut\|&mut FormBuffers' crates` → none left; checkbox, drop-down, buttons, rows, prompt buttons are messages (T12/T18) | `FormEdit` only (no `&mut FormBuffers` accessor); `Show` drawn from an immutable `&str`, disabled, `.interactive(false)`; T58 (12 states), T49b (8 states × 6 fields, parametrized) |
| F3 | form-replacing action while dirty without the prompt | `Select`, `Add`, `Duplicate`, `CloseRequested`; results `Deleted`/`Forgot`/`Loaded`/`Duplicated` (follow a confirm, the open, or a clean Duplicate) | `After::Duplicate`; T11b (3 dirt shapes × 4 triggers), T11c (each answer, refused Save, clean, cap) |
| sec note | trait default that loads a secret | every `impl CredentialStore` (`grep -rn 'impl CredentialStore for' crates` → 8) | default body removed; each impl states `has_password` (Keychain: attribute search; others: `has_password_by_get`) |

## Notes

| item | note |
| --- | --- |
| approach: change | F1 and F2 safe by construction (plan Fix Round 2): the retry list can't hold a just-written account, and the renderer never gets a mutable buffer for a field the view disables |
| guard default branch (top-FAIL 3) | G4: `Text::of(_, false)` → `Show`, `Secret::Show` (`form.rs`), tested by T58 / T49b over test-built states; F1: `is_live` `Cookie(_) => false` (always retried) and the retry's delete arm for non-live entries; T32c's `KeepsListing` is a test-defined repo |
| hostile-reviewer probes | (1) `Duplicate` at the cap while dirty → no prompt, no job (T11c); (2) `DropOld` back to the stale username with no write → kept and shown Stored, written as Known limit 15 (T32b `DropOldOnly` rows); (3) AX `SetValue` on the password with Remember off → unchanged (T49b `Remember off` row) |
| Doc fix for the orchestrator | task doc §8: add Known limit 15 (exact text in plan Fix Round 2 → Doc fixes) |
| has_password default | removed (security note): trait method required; `has_password_by_get` for `MemoryCredentialStore` and fakes |
| test rename | none; T39 `has_password_default_table` now tests `has_password_by_get` through the fake (doc comment updated) |
| claims `settings_worker.rs` module doc "never deletes a live account's password …" | T32b, T32c |
| claims `settings_worker.rs` `is_live` closed table | T32c (each arm) |
| claims `credentials/mod.rs` "no default body: every store states its lookup" | by construction (compiler: a store without `has_password` doesn't build) |
| claims `credentials/mod.rs` `has_password_by_get` "for in-memory stores and fakes only" | `grep -rn has_password_by_get crates` → `MemoryCredentialStore` (test/dev store) and test fakes only |
| claims `form.rs` `FormEdit` "only way the window edits text in place" / `Edit` only while the flag | by construction (`draw` takes `FormEdit`; no `&mut FormBuffers` accessor) + T58 |
| claims `settings_model/mod.rs` "No other method returns the buffers mutably" | `grep -n '&mut FormBuffers\|-> &mut' crates/core/src/settings_model/mod.rs` → none |
| claims `settings_model/mod.rs` dirty-prompt list (`Select`, `Add`, `Duplicate`, `CloseRequested`) | T11b |
| claims `settings_view.rs` module doc (`Show`: not mutable, not interactive, no `SetValue`) | T49b; `.interactive(false)` + immutable `&str` (egui `builder.rs:640`, `:1127` gate on both) |
