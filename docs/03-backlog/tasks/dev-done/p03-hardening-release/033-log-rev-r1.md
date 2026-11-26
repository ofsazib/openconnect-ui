verdict: FAIL
mode: normal
pass_sha: 7760064

# 033 — code review, round 1 (normal)

run: quick. Full gate not run, by policy; `test-related` not run (run level quick); scoped to the
diff's new and changed tests. Branch is level with origin/dev (merge-base = origin/dev 007e9b7).
A concurrent security-pass reviewer had an untracked probe (`crates/core/tests/zz_rev033_probe.rs`)
in this worktree during the review; it was not mine and was removed by its owner; clippy errors
from it were filtered out (all other targets clean).

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests and lint (4.1)

| set                                                                                                          | result     |
| ------------------------------------------------------------------------------------------------------------ | ---------- |
| `ocui-core` `import_cmdline`, `import_xml`, `import_files`                                                   | 32/32 pass |
| `ocui-core` lib `import`, `settings_model`, `profile::store`, `check_candidate`, `user_group`, `clash_names` | 63/63 pass |
| `ocui-core` `profile_store`                                                                                  | 17/17 pass |
| `agent` `settings_flow`, `settings_worker`, `off_main_thread`                                                | 33/33 pass |
| `agent` lib `settings_view`, `ui::controller`                                                                | 15/15 pass |
| clippy `-D warnings` (`agent --all-targets`; `ocui-core --all-targets`, foreign probe filtered)              | clean      |
| rustfmt `--check` on every changed `.rs`                                                                     | clean      |

4.2 `test-related`: not run (run: quick).

## F6 (plan review) by id

Built as stated: `cmdline.rs:191-196` `is_shell_syntax` = contains `| ; < >`, contains `&&`,
starts/ends with `&`; checked over every argument before any option is read (`:466`). Probed:
all 18 shell-operator shapes below refused `ShellSyntax`. T24/T34 carry the stated rows. Q1, Q2
(`with_user_group`, shared by both parsers), Q3 (`Kind::Server` counted in P6) built as ruled.

## Merge resolution (deff305)

Checked `git diff origin/dev HEAD`: every removed dev line is a line this task extends (filter
tables, `editable`, `list`, `FormEdit::new` call, Cargo features); 021's login `Read` effect in
`SettingsState::new`, its three filters and `SettingsEffect::LoginItem` arms intact; 010's
`reconnect_flow` gets `choose_xml_file` only. `sheet_passes` (`settings_model/mod.rs:602`) passes
`LoginItemDone(_)` (a worker result, as 021's prompt filter does) and refuses `SetOpenAtLogin`,
`OpenLoginItems`; T56b asserts both. Correct.

## Findings

### F1 — `Not imported` rows are deduplicated by a linear scan, so a sub-1 MiB XML file pins the Settings worker for 12–33 s (release), Find up to 64× that (G1 resource exhaustion)

- Where: `import/mod.rs:303-308` `ImportReport::skip` (`self.not_imported.contains(&row)` over
  an uncapped Vec; the 200-row cap is applied only in `finish`, after parsing); `import/xml.rs:178`
  (`entry.unmapped.contains(&shown)`, same shape per host entry); `ImportReport::merge`
  (`mod.rs:323`) re-runs `skip` over every row of every Cisco file.
- Reproduced (probe below, `cargo nextest --release`): 110 000 distinct empty elements
  (`<e0/>…`, 989 KB, under `MAX_XML_BYTES`) under `ServerList` → 12.1 s; the same under one
  `HostEntry` → 32.9 s. Debug: 60 000 → 17 s / 38 s. All on `settings-worker`, so every later
  Settings job (Save, Delete, Load at window reopen) waits behind it; Cancel closes the sheet but
  does not stop the read. G1's threat line claims protection against resource exhaustion; the
  limits (bytes, depth, entries) don't bound row count.
- Fixed looks like: rows deduplicated through a `HashSet` (or the cap applied while parsing:
  stop storing after `MAX_NOT_IMPORTED`, count the rest into `More(n)`), same for
  `entry.unmapped`; a permanent test that a 1 MiB file of distinct unmapped elements (both
  positions, and `find_cisco_in` over several such files) parses within a bound.
- Class: a per-item cost that grows with items already seen, over input sized only by bytes.

| shape                                                      | result                      |
| ---------------------------------------------------------- | --------------------------- |
| 110k distinct unmapped children of `ServerList` (989 KB)   | 12.1 s release              |
| 110k distinct unmapped children of one `HostEntry`         | 32.9 s release              |
| 60k / 20k of each (debug)                                  | 17 s, 38 s / 1.9 s, 4.0 s   |
| unmapped children of root (`unmapped_root` is a `HashSet`) | linear by code (not timed)  |
| Find over two folders × 32 such files (`merge` → `skip`)   | ≥ 64 × 12 s by construction |
| command line (4 KiB cap)                                   | bounded                     |

needs permanent test:

```rust
let body: String = (0..110_000).map(|i| format!("<e{i}/>")).collect();
let xml = format!("<AnyConnectProfile><ServerList>{body}</ServerList></AnyConnectProfile>");
let t = std::time::Instant::now();
let r = parse_anyconnect(xml.as_bytes()).unwrap();
assert_eq!(r.not_imported().len(), 201);
assert!(t.elapsed() < std::time::Duration::from_secs(2)); // was 12 s release
// and the same body inside one <HostEntry> (was 33 s)
```

### F2 — A read of a cancelled sheet is shown as the result of the next sheet's read (per-sheet `seq` restarts at 1)

- Where: `settings_model/import.rs:183` (`seq: 0` in `ImportSheet::new`), `:298` (`on_read`
  matches only `seq` and `Reading`); `mod.rs:834` `OpenImport` makes a new sheet.
- Reproduced (model probe below): `OpenImport` → `FileChosen(/cancelled.xml)` (seq 1) →
  `Cancel` → `OpenImport` → paste `openconnect new.example.com` → `Read` (seq 1 again). The worker
  answers in job order, so the cancelled file's `ImportRead{seq:1}` arrives first and is accepted:
  rows `[("Old", "https://cancelled.example.com")]`; the paste's own result then arrives and is
  dropped (status no longer `Reading`). The user sees, and can `Import`, Profiles from the source
  they cancelled, while the preview implies it is their paste. Reachable whenever the first read
  is still running at reopen (F1 makes that seconds).
- Fixed looks like: the read counter lives in `SettingsState` (monotonic across sheets) or a
  sheet generation is part of the match; T53 gains this row.
- Class: a worker result matched by a counter that restarts with the requester.

| shape                                         | result                                                                                    |
| --------------------------------------------- | ----------------------------------------------------------------------------------------- |
| File → Cancel → reopen → Read paste (run)     | stale file rows shown, paste dropped                                                      |
| Find → Cancel → reopen → Find                 | same seq 1 match, by code (`ImportSheet::new`)                                            |
| paste → Cancel → reopen → paste               | same, by code                                                                             |
| File → Cancel → reopen → Read → Read (seq 2)  | stale seq 1 ignored (T53's existing row)                                                  |
| Cancel → close window → reopen window → sheet | old result arrives while `Load` keeps the new state busy, sheet closed → ignored, by code |

needs permanent test:

```rust
let mut s = ready(&list);
s.update(SettingsMsg::OpenImport);
let old = read_seq(s.update(imp(ImportMsg::FileChosen(Some("/c.xml".into())))));
s.update(imp(ImportMsg::Cancel));
s.update(SettingsMsg::OpenImport);
let new = paste_read(&mut s, "openconnect new.example.com");
s.update(result(&list, Outcome::ImportRead { seq: old, result: parse_anyconnect(OLD_XML) }));
assert!(view(&s).reading, "cancelled sheet's read ignored");
s.update(result(&list, Outcome::ImportRead { seq: new, result: parse_command_line("openconnect new.example.com") }));
assert_eq!(view(&s).rows[0].name, "new.example.com");
```

## Probes (new or differing from the impl log)

| probe                                                                                   | result                                                           |
| --------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| `-u alice<<<S`, `-ualice<<<S`, `--user=alice<<<S`, `--authgroup=Staff<<<S`, `vpn<<<S`   | `ShellSyntax`                                                    |
| `2>&1`, `2>/dev/null`, `&>/dev/null`, `>\|log`                                          | `ShellSyntax`                                                    |
| `-g Staff\|S`, `--usergroup=Staff;S`, `--protocol=gp&&S`, `--servercert=pin-sha256:x>S` | `ShellSyntax`                                                    |
| quoted `'alice<<<S'`, escaped `alice\<\<\<S`, `sudo … -u alice<S`                       | `ShellSyntax`                                                    |
| `vpn.example.com&`, `&vpn.example.com`                                                  | `ShellSyntax`                                                    |
| `-u alice&S vpn`                                                                        | accepted, username `alice&S` (KL3 allows mid-token `&`; note N1) |
| `--authgroup R&D`                                                                       | accepted (intended)                                              |
| `-u alice --authgroup\nS vpn`                                                           | accepted, auth group `S` (note N2)                               |
| `-u alice vpn\nS`, `vpn $( S )`                                                         | `MoreThanOneServer`                                              |
| `-u alice vpn # S`                                                                      | comment dropped, S nowhere                                       |
| server with userinfo                                                                    | 001 `UserInfo` refusal (by `server_url.rs:78`)                   |
| large XML, distinct unmapped elements                                                   | F1                                                               |
| cancel + reopen + read                                                                  | F2                                                               |

## Checks

- a/a2 ACs and Test table: rows present and passing; F2 is a missing T53 row; F1 a missing §8b
  resource-exhaustion shape (row count).
- b §13: covered apart from F1. c Out of scope untouched. d invariants: no credential reaches a
  log, argv or stored field through a secret option (T22/T34/T66; probes); Helper set untouched.
- f spec terms OK. g clippy/fmt clean; `#[allow]`s carry reasons; no new non-test `unwrap`.
- h `make security`: implementer ran it green at deff305; only docs changed since
  (`git diff --stat deff305 HEAD`). Not re-run here.
- i claims-scan: 86 lines, all in task docs/logs; none in `crates/`. The `import/mod.rs` and
  worker doc claims hold, except G1's "resource exhaustion" (F1).

## Notes (non-blocking)

- N1 accept (flag: guard): mid-token `&` passes P2 by the plan-review F6 ruling and task KL3
  (`R&D` auth groups), so `-u alice&S` stores `alice&S`; documented limit.
- N2 defer (task: none yet, human): an unescaped newline is a shell command separator but P2
  does not refuse it; only a line ending in a value-taking option followed by a secret on the
  next line lands the secret in a field. Consider refusing a bare newline outside quotes.
- N3 accept: worker logs `import_refused` with `error = %e` (Display) rather than the kind tag the
  plan named; `StoreError`/`FieldError` Display carries no value.

## Commands run

| command                                                                                                                                           | exit                                               |
| ------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| `git fetch origin`; `git diff origin/dev...HEAD`; `git diff origin/dev HEAD`; `git merge-base`                                                    | 0                                                  |
| `node scripts/test-evidence.mjs check --app app --task-doc <033>`                                                                                 | 1 (reuse: no)                                      |
| `make x CMD="cargo nextest run -p ocui-core --test import_cmdline --test import_xml --test import_files"`                                         | 0                                                  |
| `make x CMD="cargo nextest run -p ocui-core --lib -E 'test(/import\|settings_model\|profile::store\|check_candidate\|user_group\|clash_names/)'"` | 0                                                  |
| `make x CMD="cargo nextest run -p ocui-core --test profile_store"`                                                                                | 0                                                  |
| `make x CMD="cargo nextest run -p agent --test settings_flow --test settings_worker --test off_main_thread"`                                      | 0                                                  |
| `make x CMD="cargo nextest run -p agent --lib -E 'test(/settings_view\|ui::controller/)'"`                                                        | 0                                                  |
| `make x CMD="cargo fmt --all --check"`                                                                                                            | 1 (foreign probe file only)                        |
| `rustfmt --edition 2024 --check <changed .rs>`                                                                                                    | 0                                                  |
| `make x CMD="cargo clippy -p agent --all-targets -- -D warnings"`                                                                                 | 0                                                  |
| `make x CMD="cargo clippy -p ocui-core --all-targets -- -D warnings"`                                                                             | 101 (foreign probe file only; filtered: none else) |
| `make x CMD="cargo nextest run -p ocui-core --test zz_rev033_r1_normal_probe --no-capture"` (temp probe)                                          | 100 (quadratic probe timed out at 120 s, debug)    |
| `make x CMD="cargo nextest run --release -p ocui-core --test zz_rev033_r1_normal_probe -E 'test(xml_quadratic_rows)'"`                            | 0                                                  |
| `node scripts/claims-scan.mjs`                                                                                                                    | 0                                                  |
