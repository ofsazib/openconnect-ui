verdict: FAIL
mode: normal
pass_sha: 566825a31dfaf1901f370b91f4cdfe7f2ed5a5f6

# 033 — code review, round 2 (normal)

run: quick. Full gate not run, by policy; preflight and test-related: not run, run level quick.
Per AGENT-RULES _Run level_ (quick), the implementer's test runs are taken from
`033-log-imp-r2.md` _Commands run_ (exit 0 at 0eec67b; HEAD differs from it only in task docs and
logs, `git diff --stat 0eec67b HEAD`). The reviewer ran only temporary probes (a test file in
`crates/core/tests/`, release build, deleted afterwards). Branch is level with origin/dev (0 behind).
Round 1 findings (normal F1, F2; sec F1, F2) all re-checked.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1) (also: `security_sensitive`, no reuse; the tree held my probe file when it ran)
- retried: (none)

## New tests (4.1) and 4.2

- 4.1: not rerun (quick); implementer evidence: `import_cmdline`, `import_xml`, `import_files`,
  `profile_store`, core lib filter, agent lib filter, agent `settings_flow`/`settings_worker`/
  `off_main_thread`/`menu_flow`/`reconnect_flow`, fmt, clippy `-D warnings`: exit 0 at 0eec67b.
  Read every new/changed round-2 test's assertions (T15, T47, T38, T39, T39b, T53b,
  `skip_keeps_…`, `merge_keeps_…`, T20/T24/T34/T51/T58 changes).
- 4.2 test-related: not run (run level quick).

## Round 1 findings, by id

| finding                                       | status                                       | evidence                                                                                                                                                                                                                                                                                                                                                                                    |
| --------------------------------------------- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r1 F1 = sec F2 (quadratic `Not imported`)     | fixed                                        | `ImportReport` caps while adding (`mod.rs:316-327`), hash-set dedupe, `merge` sums counts; `xml.rs` `unmapped_seen` and one `unmapped_elements` set. Probes (release): 110k distinct in `ServerList` 15 ms, one `HostEntry` 21 ms, root 14 ms (r1: 12 s / 30-33 s); Find over 64 files x 65k distinct 0.66 s; T15/T47/`skip_keeps_…`/`merge_keeps_…` assert the r1 probe (201 rows, bound)  |
| r1 F2 (cancelled sheet's read shown)          | fixed                                        | process-wide `NEXT_READ` (`settings_model/import.rs:175-180`), new sheet `seq` 0 never handed out; probe: read → Cancel → reopen (no read) → old result ignored (Idle, 0 rows); two reads in one sheet, older result late → ignored; stale read with no sheet → view unchanged, not busy; stale read during an Import write → still busy, rows unchanged. T53b covers 3 x 3 + closed window |
| sec F1 (line break / command token bypass P2) | fixed (behaviour); see F1 for the test table | closed-list lexer `lex` (`cmdline.rs:327-385`) over the whole text before P1; default `_` arm refuses; every shape of the r1 sec table refused (T38, T39b assert them); probes below                                                                                                                                                                                                        |

## Findings

### F1 — G2's guard table omits the `"…"` context: no test refuses a double-quoted `|`, `;`, `<` or `>` (or a `\`-escaped one inside `"…"`), so the lexer's double-quote arm (`cmdline.rs:356-374`) is unguarded by tests; KL3 / the module doc's `"…"` claim is uncleared

- Where: `crates/core/tests/import_cmdline.rs:759-818` T39 loops every printable ASCII char
  unquoted, single-quoted and `\`-escaped, but not inside `"…"`; no other test has a
  double-quoted `| ; < >` (`grep` over the test file: none). The `"` arm is its own branch with
  its own `\` rule (`\` + other char → `\` kept, then `value_char`); T38's `"alice\nS"` is the only
  double-quoted refusal row.
- Why it blocks: round 2, a defect in lines changed since r1 (new lexer, new T39) on a security
  guard: _Guard probes_ — "the tests aren't one table over every combination" (quoting context
  is a dimension the lexer branches on). A regression of line 370 (`value_char` → `push`) or of
  line 366 would pass every test except the line-break row. The impl log's claims row cites T39
  for "unquoted / quoted / escaped": "quoted" there is single quotes only, so KL3's "`'…'` and
  `"…"` quoted text … that hold no `|`, `;`, `<`, `>`" and the module doc P2 bullet are not cleared
  for `"…"`.
- Behaviour today is correct (probe, every printable ASCII char except `"` and `\`, in `"a<c>b"`
  and `"a\<c>b"`: exactly `; < > |` refuse `ShellSyntax` in both forms; all 176 others kept, e.g.
  `"a$b"` → `a$b`).
- Class: a guard dimension (quoting context) without its row in the guard's test table.
- Fixed looks like: T39 gains the `"…"` context, `"a<c>b"` and `"a\<c>b"` for every printable
  ASCII char other than `"` and `\` (plus `"a\"b"`, `"a\\b"`), against the test's own
  `T39_QUOTED_REFUSED` list; the Test table row T39 and the impl-log claims row name it.
- needs permanent test:

```rust
for b in 0x21_u8..=0x7e {
    let c = char::from(b);
    if matches!(c, '"' | '\\') { continue; }
    for line in [format!("openconnect -u \"a{c}b\" vpn.example.com"),
                 format!("openconnect -u \"a\\{c}b\" vpn.example.com")] {
        let got = parse_command_line(&line);
        if T39_QUOTED_REFUSED.contains(c) {
            assert_eq!(got.map(drop), Err(ImportError::ShellSyntax), "{line}");
        } else {
            assert!(got.unwrap().candidates()[0].input().username.ends_with(&format!("{c}b")), "{line}");
        }
    }
}
```

| shape                                                          | result                                          |
| -------------------------------------------------------------- | ----------------------------------------------- |
| `-u "a\|b"`, `"a;b"`, `"a<b"`, `"a>b"`                         | `ShellSyntax` (correct, untested)               |
| `-u "a\\\|b"` (escaped in `"…"`), `"a\;b"`, `"a\<b"`, `"a\>b"` | `ShellSyntax` (correct, untested)               |
| `openconnect "vpn.example.com;"`                               | `ShellSyntax` (correct, untested)               |
| `-u "a$b"`, ``"a`b"``, `"a&b"`                                 | kept literal (correct, untested except `"R&D"`) |
| `-u "a\nS"` (line break in `"…"`)                              | `ShellSyntax` (tested, T38)                     |
| `-u "ali\\\nce"` (continuation in `"…"`)                       | `alice` (tested, T38)                           |

## Probes (new or differing from the impl log)

| probe                                                                                                                             | result                                                                                         |
| --------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `-u $'a\nS'` (ANSI-C quote)                                                                                                       | literal `$a\nS` (no line break; nothing expanded)                                              |
| `vpn #x \` + LF + `S` (backslash inside a comment)                                                                                | `ShellSyntax` (as sh: no continuation in a comment)                                            |
| `\|&`, `<(cat x)`, `$((1+2))`, `1>&2`, `;` alone, `` `id;S` ``                                                                    | `ShellSyntax`                                                                                  |
| `-u a\` (final backslash)                                                                                                         | `MissingQuote`                                                                                 |
| leading spaces; trailing `\t\n\t`; trailing `\`+LF, `\`+LF`\`+LF                                                                  | accepted                                                                                       |
| `"open"connect`, `s"udo" openconnect`                                                                                             | accepted (sh joins quotes the same way)                                                        |
| `#S` + LF + `openconnect …`; `openconnect … ` + LF + `#S`                                                                         | `ShellSyntax` (a line before / after the command)                                              |
| U+0085, VT, FF, lone CR                                                                                                           | `ControlChar`                                                                                  |
| `-u \`+LF+LF+` S`                                                                                                                 | `ShellSyntax`                                                                                  |
| `--authgroup=\`+LF+`S`, `-u a\`+LF+`\`+LF+`S`                                                                                     | joined (explicit continuation, as sh)                                                          |
| `vpn \`+CRLF+`S`                                                                                                                  | `MoreThanOneServer` (continuation joins S as a second word)                                    |
| `-u ''#S`, `-u 'S\'`                                                                                                              | `#S`, `S\` (as sh)                                                                             |
| `vpn{1,2}.example.com`, fullwidth `；`, U+00A0                                                                                    | 001 refusal (`BadHost` / `Whitespace`)                                                         |
| `-u alice` U+2028 `S`                                                                                                             | candidate, username holds U+2028 (001's `Username` accepts it; not a shell separator; note N3) |
| `sudo -u root openconnect …`                                                                                                      | `NotOpenconnectCommand`                                                                        |
| XML: 90k repeated `<HostName/>`; 200k children inside one `HostName`; 100 entries x 900 distinct; 200k `&amp;`; 2k 400-char names | 7 ms / 15 ms / 16 ms / 1.4 ms / 1.5 ms (release); rows ≤ 201                                   |
| T39 vacuity: every unquoted/single-quoted/escaped line that is `Ok` has a candidate                                               | yes (the `if let Some(cand)` never skips)                                                      |

State matrix (security_sensitive): T56 (round 1, unchanged) plus the four stale-read rows
above; no row differs.

## Checks

- a/a2: each AC has its named passing test (implementer evidence); every round-1
  `needs permanent test` probe and sibling row has a Test-table row (T15, T47, `skip_keeps_…`,
  `merge_keeps_…`, T53b, T38, T39, T39b); missing: the `"…"` rows (F1).
- b §13: covered apart from F1; guard table G2 has the fail-closed default (`_` arm) and keeps
  every r1 bypass as a row.
- c out of scope untouched. d invariants: no secret reaches argv, env, a log or a stored field
  through a separator (T38/T66 and probes); Helper set untouched; logs carry tags, counts, ids.
- e N/A (no provisioning). f spec terms OK (Profile, Helper, …). g no new non-test
  `unwrap`/`expect`; `shell-words` removed (`Cargo.lock`, no reference left); fmt/clippy clean per
  impl log at 0eec67b.
- h `make security`: exit 0 at 0eec67b (impl log); HEAD changes only docs since.
- i claims-scan: 141 lines, all under `docs/03-backlog/` (task doc, logs); code claims walked:
  module doc P2 and KL3 `"…"` part uncleared (F1); `ImportReport` doc (probe + unit tests), read
  number doc (by construction + probe), `ShellSyntax` doc and text: hold.
- k F1 is on a security guard (input filter, `security_sensitive`) → blocking.

## Notes (non-blocking)

- N1 defer (task: none yet; round 1 missed it): §13 "hostile shapes through the full app"
  (general.md) — T66 drives two shapes (billion laughs, secret flags) through the controller;
  the paste-side refusals (`ShellSyntax` incl. a line break, NUL, 5 KiB) run only at unit level.
  Same pipeline (`read_source` → `parse_command_line`), so low risk; a parametrized T66 row set
  would close it.
- N2 accept (flag: secret; round 1 missed it): KL6 lists what is not zeroized ("the split
  tokens and egui's input events"); `tokens_of` (`cmdline.rs:391`) also makes an unzeroized
  CRLF-normalized copy of the whole pasted text. Same exposure as the tokens; suggest KL6 adds
  "the read's working copy of the text".
- N3 accept: a username can hold U+2028 (001's `Username` rule, task 001's scope); not a
  shell separator, so outside G2.

## Commands run

| command                                                                                                                                                           | exit                                                             |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| `git fetch origin`; `git diff --stat origin/dev...HEAD`; `git diff --stat 7760064..HEAD`; `git diff --stat 0eec67b HEAD`; `git rev-list --count HEAD..origin/dev` | 0                                                                |
| `git diff origin/dev...HEAD -- crates/…` (per path)                                                                                                               | 0                                                                |
| `node scripts/test-evidence.mjs check --app app --task-doc <033 task doc>`                                                                                        | 1 (reuse: no)                                                    |
| `node scripts/claims-scan.mjs`                                                                                                                                    | 0 (141 lines)                                                    |
| `make tools-up`                                                                                                                                                   | 0                                                                |
| `make x CMD="cargo test --release -p ocui-core --test zz_rev033_r2_probe -- --nocapture --test-threads=1"` (temp probe)                                           | 101 (Find probe's own fixture over 1 MiB; fixed and rerun below) |
| `make x CMD="cargo test --release -p ocui-core --test zz_rev033_r2_probe probe_find -- --nocapture"`                                                              | 0                                                                |
| `make x CMD="cargo test --release -p ocui-core --test zz_rev033_r2_probe probe_t39 -- --nocapture"`                                                               | 0                                                                |
| `make x CMD="cargo test --release -p ocui-core --test zz_rev033_r2_probe probe_double -- --nocapture"`                                                            | 0                                                                |
| `rm crates/core/tests/zz_rev033_r2_probe.rs`                                                                                                                      | 0                                                                |
