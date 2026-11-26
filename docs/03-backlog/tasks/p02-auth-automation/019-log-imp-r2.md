run: quick

# 019 — implementation round 2 (fix, full)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make tools-up` | 0 | 55af43d+ |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo nextest run -p ocui-core -p agent --no-fail-fast -E 'test(totp) \| test(otp_auto) \| test(settings_model::) \| test(credentials::) \| binary(totp_flow) \| binary(keychain_store) \| binary(keychain_locked) \| binary(settings_worker)'"` | 0 (175 run, 175 pass) | 1dc80ba |
| mutation: `same_bytes` check disabled + `zeroize(out)` removed → `cargo nextest … -E 'test(totp::tests)'` | 100 (T7 `record_refuses_non_canonical_forms`, T53 `truncation_wipes_the_output` fail); restored | 1dc80ba- (uncommitted, reverted) |
| `make security` | 2 (cargo audit, cargo deny, osv-scanner, semgrep, gitleaks working tree clean; gitleaks commits: KF-004 only, `tests/it/ocserv/it-user.env` a4466e6) | 1dc80ba |
| `node scripts/merge-recheck.mjs --pre-review` | 0 → `continue` | 1dc80ba |
| `node scripts/claims-scan.mjs` | 0 | 1dc80ba |

Files edited: `crates/core/src/totp/{mod,record,tests}.rs`, `crates/core/src/settings_model/{text,totp_tests}.rs`, `docs/03-backlog/tasks/p02-auth-automation/019-log-plan.md` (G3 row, T7 row, T52–T54, KL 7, `## Fix Round 2`).

## Not run

| what | why |
| --- | --- |
| preflight, test-related, `make test` | run level quick |
| `make security` exit 0 | KF-004 (known, outside the diff; commit only on the local task/016 branch) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| F2 / sec F1 | serde-derived decoder accepts more syntaxes than the declared shape (seq form, escapes, case, whitespace, order) | `grep -rn deny_unknown_fields crates`: `totp/record.rs`, `reconnect/marker.rs:82`, `ipc/tunnel.rs:27,93,234`, `ipc/message.rs` (`decode_request` hand-written seed), `ipc/wire.rs:47` | `totp/record.rs` fixed (canonical re-encode compare), T7 table of 17 shapes + T52; the other decoders are outside this task's diff (not 019 code) — for the orchestrator below |
| F1 / sec F2 | zeroization claim over a copy made by a library accessor | `grep -rn "into_bytes()" crates/core/src crates/agent/src` with `finalize\|mac\|hash`: only `totp/mod.rs:196`; `digits` array in `code_at` (already zeroized); `value`/`rest` u32 (accepted by both reviewers) | `truncate_and_wipe` zeroizes the copy; T53 |
| F3 | checklist line with no Test table row | other encode/decode pairs in the diff: `totp::record` only (`AccountName::totp` has T9 proptest) | T52 |
| F5 | production text naming the wrong unit | `settings_model/text.rs` TooLong rows: password "At most 1024 bytes", fields (`Reason::TooLong`, char caps, 001) | T54 |

## Notes

| line | cleared by |
| --- | --- |
| `record.rs` module doc: "[`decode`] accepts only the exact bytes [`encode`] writes … no array form, escape, lower-case secret, whitespace or key order other than [`encode`]'s passes" | `if !same_bytes(&encode(&secret)?, bytes)` at the end of `decode`; T7 `record_refuses_non_canonical_forms`; T52 |
| `record::decode` doc: "or bytes other than what [`encode`] writes for the decoded secret" | same |
| `same_bytes` doc: "in time that depends only on their lengths" | `fold` over every byte pair, no early exit; `&&` short-circuits on length only |
| `totp/mod.rs` module doc (reviewer's exact text): hash states zeroized by `zeroize` feature; `code_at` zeroizes the HMAC output; pad key blocks and inner hash not (KL 7) | `truncate_and_wipe` (called from `truncated`, called only from `code_at`); T53; `hmac`/`sha1`/`sha2` `features = ["zeroize"]` |
| `truncate_and_wipe` doc: "`out` is zeroized before it returns" | T53 (all-zero buffer after) |
| `totp_text(TooLong)` = "At most 1024 bytes" | T54; `parse_input` checks `input.len()` (bytes) |

| for the orchestrator | |
| --- | --- |
| Doc fixes: task doc §8 KL 7 (:108) | old `7. The HMAC crate's internal key-derived state (inner / outer pads), and the transient copies serde_json and security-framework make inside one encode, decode or Keychain read, are not zeroized by this code; each lives for one call.` → new `7. Inside the \`hmac\` crate, the key blocks XORed with the inner / outer pads (built in \`new_from_slice\`) and the inner hash are not zeroized (the hash states are, through the \`zeroize\` feature of \`hmac\` / \`sha1\` / \`sha2\`; \`code_at\` zeroizes the HMAC output); nor are the transient copies serde_json and security-framework make inside one encode, decode or Keychain read. Each lives for one call.` (plan KL 7 already updated) |
| Behaviour change vs r1 | a lower-case `secret` in a stored record is now refused (`InvalidTotp`, then the dialog), per the orchestrator's note; `encode` always wrote upper case, so no record this app wrote is affected |
| Sibling class outside the diff | `reconnect/marker.rs`, `ipc/tunnel.rs`, `ipc/wire.rs` derive `Deserialize` with `deny_unknown_fields`; serde's derive also accepts the JSON array form for plain structs. Not 019 code; a follow-up task may check each |
| Plan Test table | T52 (proptest round trip), T53 (HMAC output wipe), T54 (TooLong text) added, all `pass` at 1dc80ba; T7 extended |
