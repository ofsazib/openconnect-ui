verdict: PASS
mode: security
pass_sha: a679ca6b3c6720156667eca5835be91c8345aaae

# 012 — review round 1, security pass

Run: quick. Full gate not run, by policy; test-related not run (run: quick); scoped to the
diff's security surface (typed password → `Connect` frame, Keychain `set` after `Connected`,
guards G1–G7, new log lines, Debug output). Checks a–g left to the parallel normal review.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## Tests run (security-relevant, targeted)

`password_prompt_flow` (T40–T55, T59), `settings_worker` (T57 + 011's), core
`password_prompt::tests` (T01–T13, T04b), `ui_model::prompt_tests` (T20–T26), `prompt_view`
kittests (T32–T36), `connect::read_errors_and_typed_source` (T30): 58 passed, 0 failed.
`make security` at a679ca6: exit 0 (gitleaks, cargo audit, cargo deny, osv-scanner, semgrep).

## Findings

None blocking.

## Probes (temporary test `crates/core/tests/zz_probe_012_sec.rs`, deleted)

| #    | probe                                                                                                                                                 | result                                                                       |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| S1   | `Connecting(P1)` Remember on, click started, no `Sent`, no `Connecting{P1}` seen, then `Connected{P1}`                                                | `Store` emitted (by design: `Connected{p}` needs no `seen`/`Sent`) — note N1 |
| S2   | own outcome `AlreadyConnected`, then `Connected{P1}`                                                                                                  | `Close`, no `Store`                                                          |
| S2b  | `Connecting{P1}`, `Connected{P1}` (another route), then own refusal `AlreadyConnected`                                                                | `Store` emitted before the refusal — note N1                                 |
| S3   | open (probe id 1), Connect with Remember untouched (off), `Connecting{P1}` → `Exited{AuthFailed}` reopen, then late `on_probe(1, Ok(true))`           | Remember flips to on after the reopen — note N2                              |
| S4   | reopen with Remember on, user unchecks, Connect, `Connected{P1}`                                                                                      | no `Store`                                                                   |
| S5   | `Editing(P1)` Remember on + `Connected{P1}` from another route                                                                                        | `Close`, no `Store`                                                          |
| S7   | `{:?}`/`{:#?}` of state (Editing typed, Connecting), view, `Show/Probe/Connect/Store/Close` effects                                                   | no PW, `alice`, `Work`, `vpn.example.com`                                    |
| S8   | `a\rb`, `a\nb`, `ab\r\n`, `a\0b`, `\n`, 1025 ASCII, 1026-byte multibyte, empty                                                                        | inline error, 0 `Connect` effects each                                       |
| S8   | 1024-byte multibyte, `a\u{2028}b`, `a\tb`                                                                                                             | 1 `Connect` with the exact text (004 rule; not stdin line breaks)            |
| S9   | `Connecting(P1)` + `open(P1, NoPassword)` / `open(P2, AuthFailed)`                                                                                    | ignored; later `Connected{P1}` stores P1's own                               |
| S10  | reopen after AuthFailed, then a stray `Connected{P1}` while `Editing`                                                                                 | `Close`, no `Store`                                                          |
| S11  | `Connecting(P1)` + `Connected{P2}` / `Connecting{P2}` / `Exited{P2}` / `Disconnecting`, then `Connected{P1}`                                          | `Close`, no `Store` (each)                                                   |
| S13  | second `Connect` / `SetRemember` mid-flight; `on_quit`, `on_helper_down`, `on_profiles([])` then `Connected{P1}`                                      | no effect / no `Store` (each)                                                |
| read | `PasswordBuffer` edits build exact-capacity strings, old `SecretString` zeroized; `parse_copy` `to_owned` exact capacity                              | holds                                                                        |
| read | Keychain `set`/`has_password` only on `settings-worker` (`WorkerMsg`), `Typed` source skips `get`; frame encoded before socket open (009 path, stdin) | holds; T49, T30                                                              |
| read | new log lines: fields `event`, `profile_id`, `cause`, `reused`, `reason`, `outcome`, `error` (kind)                                                   | ids and codes only; T48                                                      |

## Notes (non-blocking)

- N1 (defer, task: a G1 hardening follow-up or 014's state work): `PromptEffect::Store` fires on
  `Connected{p}` of the dialog's Profile in `Connecting(p)` without the dialog's own click having
  returned `Sent` (S1, S2b), so a Tunnel of the same Profile started by another route (another
  same-uid Helper client) racing the dialog's refused `Connect` would store an untested typed
  password. G1's stated invariant ("after `Connected` of the Profile it was sent for") holds
  literally; reachability needs the other route's `Connected` to beat the Helper's immediate
  `AlreadyConnected` reply; impact: the user's own typed password in the Keychain. Hardening:
  store only when the click's outcome was `Sent` (and `Connecting{p}` seen).
- N2 (accept, or fold into a fix round if the normal review fails): `reopen_failed` keeps the
  open's probe id, so a probe answer delayed past a full connect + AuthFailed round trip flips
  an untouched Remember to on after the reopen (S3), against §2/T43 "Remember kept". Needs the
  worker queue to stall for seconds; the checkbox is visible before the next `Connect`. Fix:
  issue a new probe id (or set `touched`) on reopen.

## Commands run

| command                                                                                                                                                                                                            | exit          |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------- |
| `git fetch origin && git pull`                                                                                                                                                                                     | 0             |
| `git diff origin/dev...HEAD` (stat, runtime, controller, tray, ui_model)                                                                                                                                           | 0             |
| `make security`                                                                                                                                                                                                    | 0             |
| `make x CMD="cargo test -p ocui-core --test zz_probe_012_sec -- --nocapture --test-threads=1"` (12 probes)                                                                                                         | 0             |
| `make x CMD="cargo nextest run -p agent -p ocui-core -E 'binary(password_prompt_flow) \| binary(settings_worker) \| test(/password_prompt\|prompt_tests\|prompt_view\|typed_source/)' --no-fail-fast"` (58 passed) | 0             |
| `node scripts/claims-scan.mjs` (125 lines; security claims in code cleared by T04/T04b, T11, T48, T57 and probes S7, S11)                                                                                          | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc …012-…md`                                                                                                                                               | 0 (reuse: no) |
| `rm crates/core/tests/zz_probe_012_sec.rs`                                                                                                                                                                         | 0             |
