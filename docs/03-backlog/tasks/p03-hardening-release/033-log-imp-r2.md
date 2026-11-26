# 033 — implementation log, round 2

run: quick · mode: fix (full) · approach: change (sec F1) · result: green · last code commit 0eec67b

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run -p ocui-core --no-fail-fast --test import_cmdline --test import_xml --test import_files --test profile_store && cargo nextest run -p ocui-core --no-fail-fast --lib -E 'test(/import\|settings_model\|profile::\|check_candidate\|user_group\|clash_names/)' && cargo nextest run -p agent --no-fail-fast --lib -E 'test(/settings_view\|ui::controller/)' && cargo nextest run -p agent --no-fail-fast --test settings_flow --test settings_worker --test off_main_thread --test menu_flow --test reconnect_flow"` (clean tree) | 0 (54 + 98 + 15 + 68 pass) | 0eec67b |
| `make security` (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep) | 0 | 0eec67b |
| mutation red checks (each reverted with `git checkout`): line break as a blank → T38; lexer `_` arm accepts → T39, T39b; per-sheet `seq += 1` → T53b; no cap while adding → `skip_keeps_…`, `merge_keeps_…` | each 100 (the named tests fail) | 30829ea |
| `node scripts/merge-recheck.mjs --pre-review` | 0, `continue` | 0eec67b |
| `node scripts/claims-scan.mjs` | 0 (117 lines, all under `docs/03-backlog/`; none in `crates/`) | 0eec67b + plan/log edits |

Files edited: `Cargo.toml`, `Cargo.lock`, `crates/core/Cargo.toml` (`shell-words` removed);
`crates/core/src/import/{mod,cmdline,xml}.rs`; `crates/core/src/profile/field.rs` (`Hash`);
`crates/core/src/settings_model/{import,mod,text,import_tests}.rs`;
`crates/core/tests/{import_cmdline,import_xml,import_files}.rs`;
`crates/agent/src/ui/settings_view.rs` (test helper); `033-log-plan.md` (_Fix Round 2_, Test
table rows, stale text).

## Not run

| what | why |
| --- | --- |
| preflight, test-related, `make test` | run level quick |
| T75 `MacDesktop::choose_xml_file` | N/A — app-modal `NSOpenPanel` (plan T75); unchanged this round |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r1 F1 = sec F2 | per-item work growing with items already seen, input bounded only by bytes | `ImportReport::skip`, `merge`, `finish`; `Entry::unmapped`; root and `ServerList` unmapped names; `Entry::problems`; `push_candidate` (≤ 100); `by_long`/`by_short`/`SECRET_PREFIXES` (fixed table); `import_names` (hash set); `xml_files` sort | fixed: `skip`, `merge`, `Entry::unmapped`, root/`ServerList` set; tested T15 (3 positions), T47 (Find, 4 files), `skip_keeps_…`, `merge_keeps_…`; rest bounded (plan _Fix Round 2_ → _Siblings_) |
| r1 F2 | a worker result matched by a counter that restarts with the requester | File / Find / paste × File / Find / paste; closed window (new `SettingsState`); 021 `WindowEpoch`; 010 `AttemptId`; 009 `ClickId`; other Settings `Outcome`s (`busy`) | fixed: process-wide `NEXT_READ`; T53b 3 × 3 + closed window; others process-lived or `busy`-matched |
| sec F1 | a shell separator or operator anywhere in the pasted text, incl. line break and the command token | line break after `-u`, `--authgroup`, `-g`, `--usergroup`, after the server, after a comment, at the start, CRLF, inside quotes, after `\\`; operators in the `openconnect` token and `sudo`; mid-token `&`; `(`, `)`; every printable ASCII char unquoted / quoted / escaped | approach change: closed-list lexer (`lex`), `shell-words` and the token check removed; T38, T39 (table over all ASCII), T39b; T20, T24, T34 changed |

## Notes

| line | cleared by |
| --- | --- |
| `cmdline.rs` module doc P2: closed list of what passes, "every other character refuses the whole line" | T39 (every printable ASCII char, unquoted / quoted / escaped, test-defined lists), T38, T39b; `lex`'s `_` arm |
| `cmdline.rs`: "in the `openconnect` token, the `sudo` before it and every argument alike" | by construction (`lex` runs over the whole text before P1); T39b |
| `mod.rs` `ImportReport` doc: rows bounded while added; "Adding a row costs the same however many came before"; repeated rows past the cap counted each time | `skip_keeps_…` (≤ 200 after every call; repeat counted), T15, T47 |
| `mod.rs` `ImportError::ShellSyntax` doc (closed list of causes) | T38, T39, T39b |
| `settings_model/import.rs`: read number "no earlier read in this process got", a cancelled sheet's or closed window's result "never matches" | by construction (`AtomicU64::fetch_add` from 1; sheet starts at 0); T53b |
| `text.rs` `ShellSyntax` message | T58 (exact text) |

| note | detail |
| --- | --- |
| approach pick (sec F1) | closed list + stated limits, enforced by the module's own lexer (plan _Fix Round 2_ → _Approach pick_) |
| behaviour changes for the orchestrator | unquoted `&` anywhere now refuses (task KL14 / r1 N1 reversed: `R&D` must be quoted); `echo … \| openconnect` and `a && openconnect b` now `shell syntax` (were `not an openconnect command`); unquoted `$(…)` and `( )` now refuse; a bare line break between words (incl. CRLF) now refuses; `\\`+CRLF continuation accepted |
| doc fixes | task doc §2 (lines 35–36), §8 KL3, KL8, KL14, §8b, §10: exact rows and KL3 text in plan _Fix Round 2_ → _Doc fixes (round 2)_ |
| dependency | `shell-words` 1.1.1 removed from the workspace (`Cargo.lock` −7 lines); `make security` green after |
| N3 (r1 normal) | unchanged: worker logs `import_refused` with the error's `Display` (no value) |
