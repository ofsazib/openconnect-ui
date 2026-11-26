verdict: FAIL
mode: security
pass_sha: 776006472d367c007f99f72232db1a6be799b7cb

# 033 — security pass, round 1

Scope: the security surface of the diff (G1 XML parser, G2 command-line parser, G3 boundary
checks, the worker's import logs, the file and Cisco-folder reads, `PastedText`). Steps 1–2,
4b, checks h, i, k (reviewer-rare _Security pass_). Not run, by policy: 4.0–4.2 (the normal
review runs them; run: quick, no test-related, no preflight), checks a–g. Full gate not run, by
policy. Probes ran as a temporary test file in `crates/core/tests/` (deleted afterwards), debug
and release builds.

Plan-review F6 (P2 checks a whole token, not only its ends): **fixed in code** —
`cmdline.rs:191-196` `is_shell_syntax` uses `contains(['|', ';', '<', '>'])`, `contains("&&")`,
`&` at either end; T24/T34 hold the F6 shapes. The two findings below are siblings F6 did not
cover.

## Findings

### F1 — P2 does not see every shell separator: an unescaped newline is a command separator but splits as whitespace, so a secret on the next line becomes a stored username, auth group or URL path; and P2 skips the command token, so `x|/usr/bin/openconnect …` is accepted (`cmdline.rs:296-303`, `:311-323`, `:466`)

- What: `tokens_of` keeps `\n` (and turns `\r\n` into `\n`) and `shell_words::split` treats it
  as whitespace. In sh a bare newline ends the command (like `;`), so the line after it is a new
  command — typically what a user pastes under the command (a password, a token). When line 1
  ends with a value-taking mapped option, line 2 becomes its value, is shown in the preview and
  saved to `profiles.toml`. Separately, P2 runs only over the tokens after the `openconnect`
  token (`:466` on `args`), and P1 accepts any token whose last `/`-segment is `openconnect`, so
  a pipe, `;`, `>` or `&&` glued to the command token is never checked (§2: "a line … holding a
  pipe, redirection or command separator token, is refused as a whole"). The second half leaks
  nothing (the token is dropped) but is the same guard rule failing.
- Branch that let it through: `tokens_of` has no rule for `\n` (fail-open default: an
  unlisted separator is whitespace); `parse_command_line:466` checks `args`, not the command
  token.
- Class: a shell command separator or operator anywhere in the pasted line, including newline
  and the command token itself.
- Fixed looks like: after `\r\n` → `\n` and stripping trailing whitespace, any `\n` not
  preceded by `\` (a line continuation, which T21's multi-line form needs) → `ShellSyntax`; P2
  also applied to the `openconnect` token (and `sudo` slot) → `ShellSyntax`. Task doc §8 KL3 adds
  "a line break that is not a `\` continuation". Tests: the rows below in T24/T34, S absent from
  the report, view and `capture_logs()`.
- Needs permanent test (S = `PLANTED-SECRET-033`; each must be `Err(ShellSyntax)`):

```rust
for l in [
    format!("openconnect vpn.example.com -u\n{S}"),
    format!("openconnect -u\n{S} vpn.example.com"),
    format!("openconnect vpn.example.com --authgroup\n{S}"),
    format!("openconnect vpn.example.com --authgroup\r\n{S}"),
    format!("openconnect vpn.example.com -g\n{S}"),
    format!("{S}|/usr/bin/openconnect vpn.example.com"),
    "x;/usr/local/bin/openconnect vpn.example.com".to_owned(),
    "x>/tmp/openconnect vpn.example.com".to_owned(),
    "x&&/opt/openconnect vpn.example.com".to_owned(),
] { assert_eq!(parse_command_line(&l).map(drop), Err(ImportError::ShellSyntax), "{l:?}"); }
// still accepted: "openconnect -u alice \\\n  vpn.example.com", "openconnect vpn.example.com\n"
```

| shape                                                                             | result                                               |
| --------------------------------------------------------------------------------- | ---------------------------------------------------- |
| `openconnect vpn.example.com -u\nS`                                               | candidate, username = S (LEAK)                       |
| `openconnect -u\nS vpn.example.com`                                               | candidate, username = S (LEAK)                       |
| `openconnect vpn.example.com --authgroup\nS` (and `\r\n`, and `\n\nS\n`)          | candidate, auth group = S (LEAK)                     |
| `openconnect vpn.example.com -g\nS` / `--usergroup\nS`                            | candidate, server `https://vpn.example.com/S` (LEAK) |
| `openconnect --user=alice vpn.example.com\nS`                                     | `MoreThanOneServer` (safe by luck)                   |
| `S\|/usr/bin/openconnect vpn.example.com`                                         | candidate accepted, S dropped (rule broken, no leak) |
| `x;/usr/local/bin/openconnect …`, `x>/tmp/openconnect …`, `x&&/opt/openconnect …` | candidate accepted (rule broken)                     |
| `openconnect -u alice \\\n  vpn.example.com` (continuation)                       | candidate (correct)                                  |
| `openconnect -u 'alice\nS' vpn.example.com`                                       | 001 refuses the username (safe)                      |

### F2 — The 1 MiB cap does not bound XML parse time: `Not imported` de-duplication is quadratic, so a 0.9 MiB profile with 100 000 distinct unmapped elements takes 12 s (in `ServerList`) or 30 s (in one `HostEntry`) in a release build, blocking the Settings worker (`mod.rs:303-308`, `xml.rs:146-148`, `:160-165`, `:177-180`, `:233-241`, `files.rs:76-85`)

- What: `ImportReport::skip` does `not_imported.contains(&row)` over every row so far, and
  `Entry::unmapped.contains` does the same per host entry; rows are capped only in `finish()`,
  after parsing. Each distinct element name adds a row, so n elements cost O(n²) compares. G1's
  threat line claims protection against resource exhaustion, and the Settings worker is serial,
  so Save/Delete/Import queue behind the read (Cancel only hides the stale result). `Find
AnyConnect profiles` makes it worse: `find_cisco_in` merges up to 64 unfinished reports
  through the same `skip`, so the merge itself is quadratic over all files' rows.
- Branch: no bound on rows during the parse (the cap is applied after).
- Class: per-row work that grows with the input inside a bounded-size input (rows, unmapped
  list, merge).
- Fixed looks like: `skip` stops storing after `MAX_NOT_IMPORTED` rows and only counts the rest
  (or de-duplicates through a `HashSet`), `Entry::unmapped` bounded the same way, `merge` goes
  through the bounded `skip`; a test with 100 000 distinct unmapped elements (in `ServerList`,
  and in one `HostEntry`) and a `find_cisco_in` over several such files asserts the row cap and
  a linear bound (e.g. an internal row vector never above `MAX_NOT_IMPORTED + 1`, or a generous
  time bound).
- Needs permanent test (probe; release timings in the table):

```rust
let body: String = (0..100_000).map(|i| format!("<e{i}/>")).collect();
let xml = format!("<AnyConnectProfile><ServerList><HostEntry><HostName>a</HostName>\
  <HostAddress>vpn.example.com</HostAddress>{body}</HostEntry></ServerList></AnyConnectProfile>");
let t = std::time::Instant::now();
let r = parse_anyconnect(xml.as_bytes()).unwrap();
assert_eq!(r.not_imported().len(), 201);
assert!(t.elapsed() < std::time::Duration::from_secs(2)); // 29.7 s release today
```

| shape                                            | result (release / debug)                           |
| ------------------------------------------------ | -------------------------------------------------- |
| 10 000 distinct unmapped in `ServerList` (79 KB) | 0.11 s / 0.46 s                                    |
| 40 000 in `ServerList` (349 KB)                  | 1.5 s / 7.1 s                                      |
| 100 000 in `ServerList` (889 KB)                 | 12.0 s / 45 s                                      |
| 10 000 in one `HostEntry`                        | 0.32 s / 1.0 s                                     |
| 100 000 in one `HostEntry` (889 KB)              | 29.7 s / 101 s                                     |
| same name repeated (dedup hit)                   | not slow (one row) — the cost needs distinct names |

## Probes (new or differing from the impl log)

| probe                                                                             | result                                                                                    |
| --------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| F6 shapes `-u alice<<<S`, `'alice\|S'`, `alice\ \<\<\<S`                          | `ShellSyntax` (F6 fixed)                                                                  |
| `-u alice&S`                                                                      | username `alice&S` stored — per task §8 KL3 (mid-token `&` allowed for `R&D`); note N1    |
| `--authgroup R&D`                                                                 | auth group `R&D` (intended)                                                               |
| `vpn.example.com # --cookie S`                                                    | comment dropped, S nowhere                                                                |
| `-u alice#S`                                                                      | username `alice#S` (literal in sh too; fine)                                              |
| `-u -- vpn.example.com`                                                           | username `--` refused by 001 (no candidate)                                               |
| `--passwd-on-stdin=S`, `--form-entry=main:password=S`, `--PASSWD=S`, `--Cookie S` | value dropped, listed by name                                                             |
| `-Cs S vpn`, `--script-tun S vpn`, `-u alice ( S ) vpn`                           | `MoreThanOneServer`                                                                       |
| `--no-passwd S`                                                                   | S becomes the server — outside G2's threat line ("a secret the user typed as the server") |
| `-u '$(cat ~/.pw)'`                                                               | literal username (task §8b: kept as literal)                                              |
| `--usergroup=a/../S`                                                              | path kept (KL13)                                                                          |
| `U+2028`, `U+0085`                                                                | 001 refusal / `ControlChar`                                                               |
| `sudo -E …`, `sudo sudo …`, `SUDO …`                                              | `NotOpenconnectCommand`                                                                   |
| XML attribute `&xxe;` without DTD                                                 | attributes never read; candidate ok                                                       |
| XML `&#x1b;` in `HostName`; `&#xD800;`                                            | 001 refuses the entry; `Entity`                                                           |
| DOCTYPE after root; PI after root; text after root; two roots; two decls          | `Dtd` / `ExternalReference` / `Malformed` ×3                                              |
| DOCTYPE inside a comment                                                          | ignored (comment), nothing read                                                           |
| namespace-prefixed root and children                                              | read (namespaces ignored, as specified)                                                   |
| `HostAddress` with userinfo `user:S@…`; CDATA `http://evil`                       | 001 refuses the entry                                                                     |
| encoding="UTF-16" decl with UTF-8 bytes                                           | accepted as UTF-8 (KL5)                                                                   |
| import logs (`read_import`, `import`)                                             | tags, counts, ids only; `StoreError` Display carries no input                             |

## Checks h, i, k

- h: `make security` exit 0 at deff305 (impl log); HEAD 7760064 differs from it only in docs
  (`git diff deff305 HEAD --stat`). No secret in argv/env/logs from the diff; no `unsafe`;
  `PastedText`/`ImportSource`/`Shown` Debug redacted. Two baseline items broken: F1 (secret
  stored in `profiles.toml`, "Secure storage on device" / Validate at the boundary) and F2
  (resource bound).
- i: §2 "holding a pipe, redirection or command separator token, is refused as a whole" and
  G2/G1 threat lines ("protects against … secret values stored", "resource exhaustion") are
  broken by F1/F2 probes; cleared once F1/F2 are fixed (KL3 text change in F1).
- k: both findings are on security guards (input filter, `security_sensitive`) → blocking.

## Notes (non-blocking)

- N1 accept: mid-token `&` (`alice&S`) is a sh background separator but stays allowed by the
  ruled task §8 KL3 (legit `R&D` auth groups); a human may tighten it.
- N2 accept: `files.rs` `xml_files` checks `symlink_metadata` then `read_report` opens the path
  (TOCTOU to a FIFO would hang the worker); needs write access to the root-owned Cisco folders.
- N3: the parallel normal reviewer's probe file `crates/core/tests/zz_rev033_r1_normal_probe.rs`
  was untracked in the tree during this pass (not mine; left alone).

## Commands run

| command                                                                                                    | exit |
| ---------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`; `git rev-parse HEAD`; `git status --short`                                             | 0    |
| `git diff origin/dev...HEAD --stat` and per-path diffs                                                     | 0    |
| `git diff deff305 HEAD --stat`                                                                             | 0    |
| `make x CMD="cargo test -p ocui-core --test zz_rev033_probe -- --nocapture --test-threads=1"`              | 0    |
| `make x CMD="cargo test -p ocui-core --test zz_rev033_probe probe_cmdline -- --nocapture"`                 | 0    |
| `make x CMD="cargo test --release -p ocui-core --test zz_rev033_probe probe_xml_quadratic -- --nocapture"` | 0    |
| `rm crates/core/tests/zz_rev033_probe.rs`                                                                  | 0    |
