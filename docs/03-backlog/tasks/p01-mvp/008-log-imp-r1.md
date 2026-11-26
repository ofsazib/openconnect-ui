# 008 — implementer log, round 1

run: quick · mode: build · plan review: passed (`008-log-rev-r1-plan2.md`) · branch `task/008-capture-store-and-reuse-the-session-cookie`

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 623051a |
| `make x CMD="cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 | 623051a (the tree committed as it) |
| `make x CMD="cargo fmt --all"` | 0 | 623051a |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(/credentials::\|openconnect::args\|openconnect::parser\|tunnel::tests\|ipc::secret\|ipc::message\|ipc::frame\|redact\|fixture_lines/) or binary(openconnect_output)'"` (93 tests) | 0 | 623051a |
| `make x CMD="cargo build -p helper -p agent -p ocui-test-support --bins"` | 0 | 623051a |
| `make x CMD="cargo nextest run -p helper --lib -E 'test(/tunnel::tests\|platform::process\|tunnel::start/)'"` (37 tests) | 0 | 623051a |
| `make x CMD="cargo nextest run -p helper --test subscribe_e2e --test hostile --test tunnel_e2e"` (32 tests) | 0 | 623051a |
| `make x CMD="cargo nextest run -p agent --test keychain_store --test keychain_main_thread --lib -E 'test(/runtime::cookies\|cookie\|delete_all_for_profile\|main_thread_check/)'"` (12 tests) | 0 | 623051a |
| `node scripts/claims-scan.mjs` | 0 | 623051a |
| `node scripts/merge-recheck.mjs --pre-review` → `merge-dev` | 0 | 6091f75 |

| files edited |
| --- |
| `crates/core/Cargo.toml`, `crates/core/src/credentials/{cookie.rs (new),mod.rs,account.rs,memory.rs}`, `crates/core/src/openconnect/{args.rs,parser.rs,mod.rs}`, `crates/core/src/tunnel.rs`, `crates/core/src/ipc/{secret.rs,message.rs,frame.rs,mod.rs}`, `crates/core/src/redact.rs` |
| `crates/helper/Cargo.toml`, `crates/helper/src/platform/process.rs`, `crates/helper/src/tunnel/{mod.rs,start.rs,tests.rs}`, `crates/helper/src/server/connection.rs`, `crates/helper/tests/{common/mod.rs,hostile.rs,subscribe_e2e.rs,tunnel_e2e.rs}` |
| `crates/agent/src/platform/keychain.rs`, `crates/agent/src/runtime/{cookies.rs (new),mod.rs,helper_client.rs}`, `crates/agent/tests/{keychain_store.rs,keychain_main_thread.rs}` |
| `docs/01-technical-specs/07-coding-standards/app.md` (_Privileged helper and IPC_: `CookieIssued` events, `STDBUF1=L`, password or Session cookie on stdin) |
| `docs/03-backlog/tasks/p01-mvp/008-log-plan.md` (Test table `status`) |

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| final writing run on a clean tree at the last code commit | `merge-recheck --pre-review` said `merge-dev` (origin/dev moved: task 006.01 touched `crates/helper/src/tunnel/tests.rs`, `crates/helper/tests/tunnel_e2e.rs`, `crates/test-support/src/fake.rs`); the orchestrator merges, a _Final runs_ spawn runs them on the merged HEAD |
| §11 QA (ocserv, Keychain Access, `kill -9`) | human-run; needs a real gateway |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F2: `--printcookie` moves progress to stderr | the output-table tests that print `Configured as` on stdout for a password run | `grep -rn "set_output\|Configured as" crates/helper`: tunnel tests T22, T25, T28, T29, T31; subscribe_e2e T32–T35, T37, T38 | each switched to a cookie `Connect` (007's Plain table); password runs tested with stderr `Configured as` (T06, T24) |
| 006 refused-shape row `{"Cookie":"x"}` now valid | refused-shape tables that listed the cookie kind | `grep -rn '"secret Cookie"' crates`: `ipc/message.rs`, `helper/tests/tunnel_e2e.rs` | both rows now a cookie refused by the rule (` x`) plus a `Totp` row |
| exact-env assertions | tests asserting openconnect's env | `grep -rn "PATH=/usr/bin:/bin:/usr/sbin:/sbin" crates/helper`: `tunnel/tests.rs`, `tests/tunnel_e2e.rs` | both now `PATH` + `STDBUF1=L`; T38b proves its effect |
| new `Reply` variant | exhaustive matches on `Reply` | `log_reply` (connection.rs), `keeper_msg` (agent), `ClientSession::on_reply` (wildcard) | `log_reply` arm logs `profile_id` only; T22 table over every variant |
| new `CredentialError` variant | exhaustive matches on `CredentialError` | `keychain.rs::outcome`, `cookies.rs::kind` | both arms added (`invalid_cookie`) |
| secret buffers | buffers our code fills with a cookie | parser `LineReader`, drain read buffer, Helper `send` frame, Agent `read_reply` body, Keychain `from_vec` refusal | zeroized (T07; `encode_zeroizing` T33; `Zeroizing` body; `from_vec` zeroizes refused bytes) |

## Notes

| item | detail |
| --- | --- |
| claims list | `crates/core/Cargo.toml:27-29` "Only the Helper's [dev-dependencies] turn it on; resolver 3 doesn't apply dev-dependency features to a build of the binaries" \| cleared by construction (`resolver = "3"` in the root `Cargo.toml`; the feature is named only in `crates/helper/Cargo.toml` `[dev-dependencies]`) |
| claims list | `app.md:111-114` "`CookieIssued` events … `STDBUF1=L` … password or Session cookie on stdin" \| T28 (CookieIssued on the subscribed socket), T02/T27 (exact env), T02/T35 (cookie on stdin) |
| claims list | `cookie.rs` module docs: the rule's closed byte set \| T09 `rule_table` (all 256 bytes × 3 positions) + `prop_rule_matches_definition` |
| claims list | `parser.rs` module docs: PrintCookie table (line 1, `\n`, rule; `Connected` on stderr) \| T03–T07 |
| claims list | `tunnel/mod.rs` module docs: cookies never on the broadcast; no live queue / full queue counted, not logged \| T24, T25, T26 |
| claims list | `process.rs` module docs: env exactly `PATH` + `STDBUF1=L`; read chunk zeroized \| T02, T27 (env), T38b (effect); zeroize by code (`Zeroizing` + `zeroize` after `feed`) |
| claims list | `credentials/mod.rs` docs: no username produces the cookie account \| T13 + `prop_no_username_is_the_cookie_account` |
| claims list | `cookies.rs` module docs: keeper closed table; logs carry ids and kinds only \| T18–T22, `store_errors_log_kind_and_id_only` |
| claims list | `frame.rs` `encode_zeroizing`: one allocation, never grows \| T33 (capacity == `HEADER_LEN + MAX_FRAME_LEN` after encode) |
| claims list | `start.rs` docs: any other `Secret` kind spawns nothing \| default arm `_ => SpawnFailed` (Secret is `#[non_exhaustive]`; no third variant exists to build in a test) |
| test names vs plan | T02 is one test `password_and_cookie_connects_record_their_argv`; T08 is `cookie_signal_debug_redacts`; T29 is `cookie::tests::debug_redacts_and_errors_hold_no_value` + T27's reply scan; T40 is folded into `hostile.rs::cookie_connect_hostile_shapes` |
| test helper | `H::wait_new` (tunnel tests) waits for a run not seen before: `wait_for` takes the last pid in `spawned()`, which isn't always the newest run |
| merge note | the two exact-env assertions this task changed conflict with 006.01's `env_without_coverage()`; the merged line should be `r.env_without_coverage()` == `[PATH=…, STDBUF1=L]` |
| for the orchestrator | the task doc _Doc fixes_ rows (§2, §4c, AC2, AC3, §8, §8b, §9b, §10, §11) and the 009 rows are orchestrator edits; app.md is done here |
| for the human | spec §Vocabulary says "token from `openconnect --authenticate`"; under P it comes from `--printcookie` (locked spec, not edited) |
