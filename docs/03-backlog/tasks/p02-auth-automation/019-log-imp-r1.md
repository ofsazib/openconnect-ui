run: quick

# 019 — implementation round 1

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 2312f9d+ |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo check --workspace --all-targets --no-default-features --locked && cargo nextest run -p ocui-core -p agent --no-fail-fast -E '<totp, otp_auto, credentials::, settings_model::, ui_model::text, settings_view, lazy_store, cookies, runtime::reconnect, runtime::connect; binaries settings_worker, settings_flow, otp_flow, totp_flow, keychain_store, keychain_locked, menu_flow, password_prompt_flow, reconnect_flow, trust_flow, boundaries>'"` | 100 (342 run, 341 pass; the 1 fail is `boundaries core_has_no_os_or_runtime_dependency` = KF-003, `quick-xml` only) | 228d220 |
| `make security-db` | 0 | 228d220 |
| `make security` | 2 (cargo audit, cargo deny, osv-scanner, semgrep, gitleaks working tree: clean; gitleaks commits: one finding, KF-004, outside the diff) | 228d220 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 → `merge-dev` | 94f7acb |
| `node scripts/claims-scan.mjs` | 0 | 228d220 |
| mutation check: token check in `totp.rs` disabled → `totp_flow` T40, T44, T45 fail; restored | 100 → 0 | dd92bc5 (uncommitted) |

Files edited: `Cargo.toml`, `Cargo.lock`, `crates/core/Cargo.toml`, `crates/core/src/{lib.rs, ipc/frame.rs, totp/{mod,input,record,tests}.rs, otp_auto/{mod,tests}.rs, credentials/{mod,account,memory}.rs, settings_model/{mod,form,text,tests,import_tests,login_tests,totp_tests}.rs, ui_model/text.rs}`, `crates/core/tests/boundaries.rs`, `crates/agent/src/{platform/keychain.rs, runtime/{mod,totp,settings_worker,lazy_store,cookies,connect,reconnect,reconnect_tests}.rs, ui/{controller,settings_view,tray}.rs}`, `crates/agent/tests/{totp_flow (new),settings_worker,keychain_store,keychain_locked,otp_flow,menu_flow,password_prompt_flow,reconnect_flow,settings_flow,trust_flow,support/recording}.rs`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/03-backlog/known-failures.md`.

## Not run

| what | why |
| --- | --- |
| final writing run (`make test` / evidence report) | `merge-recheck --pre-review` → `merge-dev`: origin/dev moved (paths below); a _Final runs_ spawn runs it on the merged HEAD |
| preflight, test-related | run level quick |
| `boundaries core_has_no_os_or_runtime_dependency` green | known (KF-003): fails on `quick-xml` only; the TOTP crates were added to its allow-list |
| gitleaks (commits) green | known (KF-004, added in 94f7acb): `tests/it/ocserv/it-user.env` on the task/016 branch |

origin/dev paths reported by `merge-recheck`: `.cargo/config.toml`, `Cargo.lock`*, `Makefile`, `crates/agent/Cargo.toml`, `crates/agent/src/{cli,lib,main,perf_selftest}.rs`, `crates/agent/src/ui/tray.rs`*, `crates/agent/tests/{build_config,bundle_check,perf_check}.rs`, `docs/01-technical-specs/07-coding-standards/app.md`*, `packaging/{bundle,check-bundle}.sh`, `rust-toolchain.toml`, `scripts/{app-perf,check-x86}.sh` (* = a file this task changes).

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| new `CredentialError::InvalidTotp` | closed error tables | `grep -rn "InvalidCookie(_)" crates` → 7 tables (keychain outcome, settings_worker kind, cookies kind, connect, reconnect, settings_model/text, ui_model/text) | all placed (exhaustive `match`); T12 + `invalid_totp_texts` |
| new trait methods | every `CredentialStore` impl | 11 impls | all implemented, no default bodies |
| send gate (`LiveToken`) | late send after the request ended | Exited (every reason), Idle, Disconnecting, Suspended, other Profile's AwaitingOtp/Connecting, Helper down, Quit (Exit + AskQuit + shutdown) | T13 rows, T40, T44, T45 |
| masked field undo history | egui keeps a copy of secret text | password, TOTP, import paste fields | shared `clear_undo`; T47 |
| gitleaks on test keys | test literals shaped like keys | `let key = "<base32>"`, JSON `"secret":"…"` | RFC key via `concat!` const, JSON via `format!` |

## Notes

| line | cleared by |
| --- | --- |
| `settings_worker.rs` docs: "No job reads a stored TOTP secret" | T31 (`no_job_reads_totp`, every `Job` kind) |
| `totp/input.rs`: "Every buffer that holds key chars is zeroizing; an error names the rule, never the input" | `clean`/`key` are `Zeroizing`; T5 (texts hold no input window) |
| `totp/mod.rs`: "The HMAC state and its output are zeroized on drop by the `RustCrypto` crates' `zeroize` feature" | `hmac`, `sha1`, `sha2` with `features = ["zeroize"]` in `Cargo.toml` |
| `TotpSecret`: "Its only constructors are `parse_input` and `record::decode`" | `new` is `pub(crate)`; called only from those two (and `totp::tests`) |
| `otp_auto` docs: "every row that ends it disarms the token" | `set_pending` is the only writer of `pending` and of the cell; T13 asserts `is_live()` after each row |
| `credentials/mod.rs`: "`<profile id>:-totp`, which no username can produce either" | T9 + proptest |
| `controller.rs` docs: "Every Tunnel state reaches the auto-answer state before the Reconnect policy driver" | `on_tunnel_state` calls `auto.on_state` first (one call site) |

| for the orchestrator | |
| --- | --- |
| KL 7 (plan and task doc §8) | now partly stale: the build turns on `hmac`/`sha1`/`sha2` `zeroize`, so the HMAC state and output are zeroized on drop; suggested text: "The transient copies serde_json and security-framework make inside one encode, decode or Keychain read are not zeroized by this code; each lives for one call." |
| plan Test table file names | T16–T22 live in `settings_model/totp_tests.rs` (not `tests.rs`); T12 also `settings_model::totp_tests::invalid_totp_texts` |
| plan step 2 | `NoGrow` made `pub(crate)` and reused by `totp::record` (as planned) |
| KF-004 | added to `docs/03-backlog/known-failures.md` (tracking task needed) |
| merge | origin/dev moved; `tray.rs` (ControllerDeps literal) and `app.md` overlap |

## Final runs (merged HEAD 6f20024)

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 → continue | 6f20024 |
| `cargo fmt --all --check`, `clippy --workspace --all-targets --all-features -D warnings`, `cargo check --no-default-features` (via `make x`) | 0 | 6f20024 |
| `cargo nextest run -p ocui-core -p agent` (same filter as above) | 100 (342 run, 341 pass; the 1 fail is `boundaries core_has_no_os_or_runtime_dependency` = KF-003) | 6f20024 |
| `make test` (writing run) | not run: run level quick | n/a |
