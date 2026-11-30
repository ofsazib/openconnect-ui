verdict: FAIL
mode: normal
pass_sha: ef73b1461bc47219e7eae8723c9a7565136489fc

run: quick

# 019 — code review, round 2

Read: task doc, `019-log-plan.md` (Test table, G3 row, KL, _Fix Round 2_), `019-log-rev-r1.md`,
`019-log-rev-r1-sec.md`, `019-log-imp-r2.md`, `AGENT-RULES.md` (_Run level_), `reviewer-rare.md`
(_Round 2 and later_, _Guard probes_, _Process findings_), the diff `origin/dev...HEAD` and the
round-2 delta `git diff ae356c6..HEAD` (code commit 1dc80ba).
Full gate not run, by policy; scoped to the diff via test-related. Run level quick: preflight and
test-related not run (run level quick); the reviewer runs no tests. Branch is 0 commits behind
`origin/dev`.

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## New tests / 4.2

- New and changed tests (T7 extended, T52, T53, T54): not run (quick). Implementer evidence at
  1dc80ba: fmt, clippy exit 0; nextest filter (totp, otp_auto, settings_model::, credentials::,
  totp_flow, keychain_store, keychain_locked, settings_worker) 175 run, 175 pass. Mutation runs
  (canonical check off, zeroize removed) turn T7 / T53 red. HEAD after 1dc80ba changes docs only.
- test-related: not run (run level quick).
- `make security`: implementer at 1dc80ba exit 2, gitleaks commits only = KF-004 (known).
- Claims list: `node scripts/claims-scan.mjs` 153 lines. The round-2 lines are cleared as the
  impl log says (record.rs module and `decode` docs: probes below; `same_bytes` doc: fold with no
  early exit; `totp/mod.rs` doc: `truncate_and_wipe` + T53; `totp_text(TooLong)`: T54). One
  exception: the plan _Fix Round 2_ row claims "T7 rows (both logs' shapes + siblings)", which is
  false (F1).

## Round-1 findings re-checked

| finding                                    | status                                                                                                      |
| ------------------------------------------ | ----------------------------------------------------------------------------------------------------------- |
| normal F1 / sec F2 (HMAC output not wiped) | fixed: `truncate_and_wipe` zeroizes the `into_bytes` copy; module doc + task-doc / plan KL 7 = r1 text; T53 |
| normal F2 / sec F1 (G3 too wide)           | code fixed (canonical re-encode compare, `record.rs:84-86`); probes: no bypass. Tests: partial (F1)         |
| normal F3 (no proptest)                    | fixed: T52 `prop_record_round_trip` (10–80 bytes × 3 alg × 2 digits × any counter), Test table row          |
| normal F4 [wording] KL 4                   | applied in task doc :100 and plan :334                                                                      |
| normal F5 [wording] TooLong text           | fixed: "At most 1024 bytes"; T54                                                                            |

## Findings (most severe first)

### F1 — The round-1 G3 sibling-table rows have no permanent tests (fix round, check b; security guard)

- `crates/core/src/totp/tests.rs:319-366` (`record_roundtrip_and_refusals`) and `:383-414`
  (`record_refuses_non_canonical_forms`) cover the bypass rows and some siblings, but 15 rows of
  the two round-1 sibling tables (normal F2, sec F1) have no test. `_Round 2 and later_` → _Fix
  rounds, check b_: every row of each finding's sibling table needs a real test with a Test table
  row. The plan's _Fix Round 2_ row ("T7 rows (both logs' shapes + siblings)") claims it does.
- Today each row is refused (probe below), so this is a test gap, not a bypass; but G3 is a
  security guard and its refusals rest on the canonical check plus serde, which a later change
  can loosen with no red test.
- Missing rows (each → `Err(InvalidTotp)`): `[1,K,"SHA1",6,7]`, `[1,K,"SHA1"]`, `[2,K,"SHA1",6]`,
  `"v":"1"`, `"digits":"6"`, `"v":true`, `"v":257`, `"v":1.0`, `"secret":null`, `"secret":["K"]`,
  duplicate `secret`, `"digits":262`, a space inside `secret`, two canonical records back to back,
  empty bytes.
- Fixed means: add these rows to T7 (`record_refuses_non_canonical_forms` or the refusal table),
  and list them in the plan's T7 row.
- Class: sibling rows of a fixed guard bypass not kept as permanent rows (same class as r1 F2 /
  sec F1's "earlier bypass isn't a permanent row" rule).

| shape                                          | result today | test? |
| ---------------------------------------------- | ------------ | ----- |
| `[1,K,"SHA1",6,7]` / `[1,K,"SHA1"]`            | InvalidTotp  | no    |
| `[2,K,"SHA1",6]`                               | InvalidTotp  | no    |
| `"v":"1"` / `"v":true` / `"v":257` / `"v":1.0` | InvalidTotp  | no    |
| `"digits":"6"` / `"digits":262`                | InvalidTotp  | no    |
| `"secret":null` / `"secret":["K"]`             | InvalidTotp  | no    |
| duplicate `secret`                             | InvalidTotp  | no    |
| space inside `secret`                          | InvalidTotp  | no    |
| two records / empty bytes                      | InvalidTotp  | no    |

Probe (needs permanent test):

```rust
let k = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
let c = format!(r#"{{"v":1,"secret":"{k}","algorithm":"SHA1","digits":6}}"#);
for raw in [
    format!(r#"[1,"{k}","SHA1",6,7]"#), format!(r#"[1,"{k}","SHA1"]"#), format!(r#"[2,"{k}","SHA1",6]"#),
    format!(r#"{{"v":"1","secret":"{k}","algorithm":"SHA1","digits":6}}"#),
    format!(r#"{{"v":1,"secret":"{k}","algorithm":"SHA1","digits":"6"}}"#),
    format!(r#"{{"v":true,"secret":"{k}","algorithm":"SHA1","digits":6}}"#),
    format!(r#"{{"v":257,"secret":"{k}","algorithm":"SHA1","digits":6}}"#),
    format!(r#"{{"v":1.0,"secret":"{k}","algorithm":"SHA1","digits":6}}"#),
    r#"{"v":1,"secret":null,"algorithm":"SHA1","digits":6}"#.to_owned(),
    format!(r#"{{"v":1,"secret":["{k}"],"algorithm":"SHA1","digits":6}}"#),
    format!(r#"{{"v":1,"secret":"{k}","secret":"{k}","algorithm":"SHA1","digits":6}}"#),
    format!(r#"{{"v":1,"secret":"{k}","algorithm":"SHA1","digits":262}}"#),
    format!(r#"{{"v":1,"secret":"{} {}","algorithm":"SHA1","digits":6}}"#, &k[..16], &k[16..]),
    format!("{c}{c}"), String::new(),
] { assert_eq!(record::decode(raw.as_bytes()).map(drop), Err(CredentialError::InvalidTotp), "{raw}"); }
```

## Probes (new; run through `make x CMD="cargo run -q -p ocui-core --example …"`, file deleted)

| probe                                                                      | result                                                             |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| canonical record, each of SHA1/SHA256/SHA512 × 6/8                         | Ok (no regression from the new check)                              |
| 15 r1 sibling rows (F1 table)                                              | InvalidTotp                                                        |
| `"v":1e0`, `"secret":"…-…"` (dash), trailing `x`, BOM prefix, trailing NUL | InvalidTotp                                                        |
| `1` escape in `algorithm`, CRLF tail, tab between fields                   | InvalidTotp                                                        |
| 18-char secret with non-zero trailing bits (non-canonical base32)          | InvalidTotp (canonical form only)                                  |
| same with zero trailing bits                                               | Ok                                                                 |
| `parse_input` of a key with non-zero trailing bits → encode → decode       | Ok (encode writes the canonical form; no stored-then-refused loop) |
| 128-char key (80 bytes): encode 177 bytes, decode                          | Ok                                                                 |
| 16-char key round trip                                                     | Ok                                                                 |
| RFC 6238 SHA1 8 digits, counter 1                                          | 94287082 (matches the RFC)                                         |

## Checks

- a / a2: ACs map as in round 1; T52–T54 added for r1 F1/F3/F5. Gap: F1.
- b: §13 lines map. Fix-round check b: F1.
- c: Out of Scope untouched. d: invariants hold (round-2 delta touches only `totp` core and a
  text). e: none. f: spec terms unchanged. g: no new `unsafe`, no `unwrap` outside tests.
- h: `same_bytes` compares the record in time that depends only on lengths; the HMAC output copy
  is wiped. `make security` per implementer evidence (KF-004 only).
- i: task doc KL 4 and KL 7 updated as r1 asked; module docs true (probes). The plan's _Fix
  Round 2_ "+ siblings" claim is false (F1).

## Notes (non-blocking)

- accept: a stored record with non-zero base32 trailing bits is now refused (InvalidTotp → dialog);
  `encode` never writes one, so no record this app wrote is affected.
- accept: the plan's D14 row still describes decode without the canonical compare; the G3 row
  carries it.
- defer (KF-003 tracking task): `boundaries` stays red on `quick-xml`.

## Commands run

| command                                                                                  | exit          |
| ---------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`                                                                       | 0             |
| `git diff origin/dev...HEAD` (stat), `git diff ae356c6..HEAD -- crates`                  | 0             |
| `git rev-list --count HEAD..origin/dev`                                                  | 0 (0 behind)  |
| `node scripts/test-evidence.mjs check --app app --task-doc …019-….md`                    | 1 (reuse: no) |
| `make tools-up`                                                                          | 0             |
| `make x CMD="cargo run -q -p ocui-core --example zz_review_probe_019r2"` (deleted after) | 0             |
| `node scripts/claims-scan.mjs`                                                           | 0 (153 lines) |
