# 021 — implementation log, round 1

run: quick · mode: build · branch `task/021-open-at-login-from-settings` · last code commit
`f0f076a`

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`, origin/dev not moved) | 7acaa1d |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo clippy --workspace --all-targets --no-default-features -- -D warnings && cargo nextest run -p ocui-core -E 'test(/login/) \| test(/settings_model/)' && cargo nextest run -p agent --lib --test login_item_worker --test settings_flow --test menu_flow --test off_main_thread --test settings_worker --test profiles_startup --test logging_cli --test ping_helper_cli --test keychain_store --test keychain_locked --test keychain_main_thread --test bundle_check --test tray_quit"` (final, clean tree; core 45/45, agent 138/138) | 0 | f0f076a |
| `make security-db` (fresh worktree setup) | 0 | 7acaa1d |
| `make security` (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep: all passed) | 0 | f0f076a |
| T31 lint probes `bash /tmp/t31.sh` via `make x` (temporary `#[allow(unsafe_code)] fn t31_probe() { unsafe {} }` appended, `cargo check -p <pkg> --all-targets`, file restored; results in _Notes_) | 0 | 3d5c91a |
| red probe: `general.rs` result filter disabled → `cargo nextest run -p ocui-core -E 'test(/login/)'` | 100 (`stale_results_ignored` FAIL), file restored | 3d5c91a + uncommitted |
| `node scripts/claims-scan.mjs` | 0 (65 lines) | 7acaa1d |

Files edited: `Cargo.toml`, `Cargo.lock`, `crates/agent/Cargo.toml`, `crates/agent/src/{lib.rs,main.rs}`,
`crates/agent/src/platform/{mod.rs,login_item.rs}`, `crates/agent/src/runtime/{mod.rs,login_item_worker.rs}`,
`crates/agent/src/ui/{controller.rs,settings_view.rs,tray.rs}`, `crates/agent/tests/*.rs` (13 roots),
`crates/agent/tests/support/login_fake.rs`, `crates/core/src/{lib.rs,login_item.rs}`,
`crates/core/src/settings_model/{mod.rs,general.rs,login_tests.rs,tests.rs,text.rs}`,
`docs/01-technical-specs/07-coding-standards/app.md`, `docs/01-technical-specs/01-architecture/architecture.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| real `register()` / `unregister()` / `openSystemSettingsLoginItems()` | would change the developer's login items (Known limit 5); QA §11 |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| `→` (U+2192) has no glyph in egui's bundled font (T17 red) | fixed UI text with a glyph outside the font | every new fixed text and every error text of `text.rs` (`GENERAL`, `OPEN_AT_LOGIN`, `NEEDS_APPROVAL`, `INSTALLED_ONLY`, `OPEN_LOGIN_ITEMS`, `login_item_error_text` ×5, `unknown_status_text`) | `→` → `>` in `NEEDS_APPROVAL` and the `LaunchDeniedByUser` text; `general_texts_have_glyphs` renders all of them; `…` has a glyph |
| semgrep `unsafe-usage` on the five SMAppService calls | scanner flag on reviewed `unsafe` | `grep -rn "unsafe {" crates` → only `platform/login_item.rs` (5) | `// nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage` on each of the five lines, after its SAFETY comment; `make security` 0 |
| `unsafe_code` lint boundary (G6) | allow under a lint level that can be lifted | agent `main.rs`, 13 `tests/*.rs` roots, `lib.rs` modules `cli`/`profiles`/`runtime`/`ui`/`tests`, `platform/{egui_window,keychain,macos}`; core/helper/test-support stay on the workspace `forbid` | T31 probes below |
| result applied to the wrong window (G3) | stale async result | the Settings worker's own results (`SettingsDone`) are per state already (011); the login worker is the only new async source | T11, T25 |

## Notes

| item | detail |
| --- | --- |
| T31 probes | `ui/controller.rs` E0453 · `platform/keychain.rs` E0453 · agent `main.rs` E0453 · `tests/settings_flow.rs` E0453 · `tests/login_item_worker.rs` E0453 · `core/tests/boundaries.rs` E0453 · `helper/tests/hostile.rs` E0453 · `core/build.rs` E0453 · `platform/login_item.rs` compiles (exit 0). `grep -L 'forbid(unsafe_code)' crates/agent/src/main.rs crates/agent/tests/*.rs` prints nothing. |
| Agent lint table | `crates/agent/Cargo.toml` `[lints.rust]` / `[lints.clippy]`: the workspace's entries verbatim (`missing_docs = "warn"`; `pedantic` warn priority -1, `unwrap_used`, `expect_used`, `panic`, `todo`, `dbg_macro`, `print_stdout`, `undocumented_unsafe_blocks` deny) except `unsafe_code = "deny"`. |
| Text deviation (orchestrator: task doc §2) | task doc §2 writes `Needs approval in System Settings → Login Items`; the app shows `Needs approval in System Settings > Login Items` (egui's font has no U+2192; same approach as 011's `ACTIVE_MARK`). Doc fix row for the orchestrator: task doc §2 `→ Login Items` → `> Login Items` (the button text `Open Login Items…` is unchanged). |
| Test names vs plan | T17 is a new test `general_texts_have_glyphs` (adding to `fixed_texts_have_glyphs` hit `too_many_lines`); T21 is `check_and_uncheck_call_the_login_item`; T5–T13 live in `crates/core/src/settings_model/login_tests.rs`; T3 adds `run_reports_unknown_status`, T6 adds `same_value_sends_nothing`. |
| Red/green | T17 red on `→`; T11 red with the filter disabled; T31 red at each forbidden site. The other new tests were written with the code in the same step and not each seen red. |
| Claims list (code/doc lines of this round) | `crates/agent/Cargo.toml:30` "the only unsafe calls in the workspace" — cleared by T31 (G6) · `crates/agent/Cargo.toml:56–59` — reworded to the closed list of roots/modules plus Known limit 8 · `app.md:172` — the agent's own table, verified in `crates/agent/Cargo.toml` · `app.md:175` "every other Agent module forbids it" — T31 + Known limit 8 (bodies of `lib.rs` / `platform/mod.rs` are `deny`) · ADR 0006 lines (orchestrator's) — T31 · `021-log-plan.md` / review / orch / task-doc lines — plan text, cleared in plan review. Rust doc comments (not listed by the scan): `login_item.rs` "only module of the workspace that allows unsafe" — T31; "each call panics on the main thread … before any OS call" — T28 (status) and code order (`off_main()` first in each method); `login_item_worker.rs` "two calls never overlap" — T20, T22 (`max_running == 1`); `general.rs` filter rules — T9–T12. |
| Probes run | Threat & Probe Matrix rows: all covered by T7–T12, T20, T22, T25, T28 (pass at f0f076a). |
| Top-FAIL check | (1) closed lists in new docs: yes; (2) every §13 line and §8 case has its test (Test table all `pass`); (3) default branches: `from_raw` `other => Err` (T1, values made in the test), `on_result` filter (T11, epoch from `WindowEpoch::next()` in the test), `on_set` / `on_open_login_items` (T8, T9), message filters (T12); (4) hostile-reviewer guesses probed: stale result after reopen (T25), error with a queued intent (T10), toggle during the first read (T9). |
