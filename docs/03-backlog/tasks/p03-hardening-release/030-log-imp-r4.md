# 030 — implementer round 4

run: quick · mode: fix · size: full · approach: change (safe by construction) · code SHA b42424f

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo nextest run --no-fail-fast -p helper -E 'test(/signature_tests\|cli::tests\|connection/) \| binary(subscribe_e2e) \| binary(hostile)'"` | 0 (68/68, incl. T36, T41–T49, T13) | b42424f code (run on the tree committed as b42424f) |
| red T50: temp `impl AsRef<UnixStream> for Reader` → `make x CMD="cargo check -p helper"` (reverted) | 101: E0283, build fails | uncommitted, reverted |
| sanity T50: temp `assert_not_impl!(OwnedReadHalf: AsRef<UnixStream>)` (the round-3 type) (reverted) | 101: E0283 | uncommitted, reverted |
| S1–S8 temp probe fn against `Reader` (`cargo check -p helper --message-format short`) (removed) | 101: 9 errors (E0599 ×6, E0277 ×3), one per shape | uncommitted, removed |
| `node scripts/merge-recheck.mjs --pre-review` | `continue` (origin/dev not moved) | b42424f |
| `make x CMD="cargo fmt --all -- --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings"` | 0 | b42424f |
| `make security` | 0 (gitleaks, semgrep, cargo audit, cargo deny, osv-scanner: no issues) | b42424f |
| `node scripts/claims-scan.mjs` | 0 (243 lines, whole branch; round-4 lines cleared below) | b42424f |

Files edited: `crates/helper/src/server/connection.rs` (`subscriber::split`, `Reader`, `assert_not_impl!`, `serve_subscriber` signature, docs), `crates/helper/src/server/signature.rs` (module doc), `crates/helper/src/server/signature_tests/binding.rs` (module doc), `README.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `030-log-plan.md` (G1 row, KL10, Fix Round 3 row correction, `## Fix Round 4`).

## Not run

| what | why |
| --- | --- |
| `make test` (writing run), preflight, test-related, baselines | run level quick (spawn prompt) |
| agent, core, ui tests | untouched |
| permanent compile-fail test (trybuild) | needs a new dependency; T50's `const _` assertion is the permanent check, its red run is logged above |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r3 F1 | by-construction single-writer claim where another held value reaches the socket fd | S1–S8 (review's 5 + `AsyncWriteExt`, `io::Write`, `Deref`), S9 private halves / `reunite`, S10 stream after split (accept → `handle` → `split`, no `try_clone`/`into_std`/`from_raw_fd`), S11 `Writer` traits, S12 main loop of `handle`, S13 fd by number, S14 Agent/CLI/listener/openconnect stdin | S1–S11 closed by construction (T50 + compile errors); S12 claim narrowed to "frames read before `Subscribe`" (T42–T46); S13 Known limit 11; S14 N/A (not a served peer) |
| r3 non-blocking note | claim wider than the code ("before each frame it handles") | `handle` doc, `serve_subscriber` doc, `signature.rs`, `binding.rs`, README, app.md, plan G1/KL10, task §8 KL10 | narrowed everywhere; subscribed-frame path stated (T36, T46 `SubscribedFrame`) |

## Notes

| line | cleared by |
| --- | --- |
| `subscriber` module doc: `Reader` implements only `AsyncRead` + auto traits; no `AsRef`/`AsFd`/`AsRawFd`/`Deref`/write trait | the module has one `impl` for `Reader` (`AsyncRead`); T50 assertion over the closed list; S1–S8 |
| `subscriber` doc: `split` is the only way to build them | private fields, no other constructor in the module |
| `serve_subscriber` doc: holds only `Reader` and `Writer`, so every write goes through `Writer::write` | signature takes `(Reader, Writer)`; 5 writes, all `writer.write` |
| `serve_subscriber` doc: frame after `Subscribe` reaches `session` with no re-check; session answers every frame with `Error` | `ocui_core::ipc::session` arms `(Subscribed, Ok(_))` → `Malformed`, `(_, Err)` → `Error`; T36 |
| `handle` doc / signature.rs / binding.rs / README / app.md: re-check before each frame read before `Subscribe` and before each write to a subscribed connection | T42–T47 |
| plan KL11: no by-number fd call in `crates/helper/src` | `grep -rn "sys::socket::send\|/dev/fd\|RawFd\|from_raw_fd" crates/helper/src` → none |

| note for the orchestrator |
| --- |
| Task doc edits (plan `## Fix Round 4` → Doc fixes): §8 KL10 sentence at lines 129-131 replaced; Known limit 11 added after KL10. |
| Main loop (`handle`, before `Subscribe`) still holds the `UnixStream`: its claim is re-check before handling, not single writer; the reply after `tunnel.call` is not re-checked at write time (who reads it is KL10). Plan S12. Moving the main loop onto the same `Writer` would add a write deadline to replies (behaviour change); not done here. |
