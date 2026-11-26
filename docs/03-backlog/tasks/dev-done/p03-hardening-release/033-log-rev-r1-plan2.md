verdict: FAIL
mode: plan
pass_sha: e4873c6

# 033 — plan review, round 1 re-check

Scope (re-check): the r1-plan findings F1, F2 and F3 (implementer's _Plan fix_, 95b2abd) and F4
and F5 (wording, applied at b773363 and e4873c6), plus the plan lines those changes touched. Not
reviewed again: the parts of the plan unchanged since f51fe04 (passed in r1). No source, tests or
make targets (plan mode, run: quick). Full gate not run, by policy.

## Re-check of r1 findings

| r1 finding                    | result                                                            | evidence                                                                                                                                                                  |
| ----------------------------- | ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 Q2 user group → URL path   | fixed                                                             | Q2 row ruled; one rule `with_user_group` for both parsers (plan line 77); `Kind::UserGroup`; T01, T03, T05, T20 changed, T37 new; KL11, KL13; task doc §2 lines 32 and 37 |
| F2 `--server` counted         | fixed                                                             | `Kind::Server`, P6; T23 has all five shapes plus `--server` with no value; old KL11 dropped                                                                               |
| F3(a) repeated mapped options | fixed                                                             | P5 last wins, earlier listed `Overridden`; T33 parametrized over every mapped kind, with the overridden values asserted absent; task KL12                                 |
| F3(b) prefix tokens           | fixed for the spaced forms; **a sibling gets through** (F6)       | P1 `NotOpenconnectCommand`, P2 `ShellSyntax`; T34 covers the four lines                                                                                                   |
| F3(c) T24 operators           | fixed, but the `2>/dev/null` row doesn't follow P2 as worded (F6) | T24                                                                                                                                                                       |
| F4.1–F4.4                     | applied                                                           | task doc lines 32, 36–39, the new sub-bullet, line 79                                                                                                                     |
| F4.5                          | applied                                                           | task doc §8 KL3–13                                                                                                                                                        |
| F5 bullets 1–3                | applied                                                           | no "dirty-free", "unverified" or "needs a ruling" left (grep, only the self-review's own mention at line 369)                                                             |

## Findings

### F6 — P2 checks only the first and last character of a token, so a here-string or redirection inside a token gets through, and a secret ends up in a stored field (plan line 71, G2, T24, T34; task doc §8 KL3)

- What: P2 refuses a token only when it starts or ends with `| & ; < >`. shell-words splits on whitespace only, so the shell forms below come through as one token each. G2's threat line says G2 "protects against … here-strings, redirections". Traced through the plan's rules:

| shape (S = `PLANTED-SECRET-033`)                    | plan result                                                                                                                                                          |
| --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `openconnect -u alice<<<S vpn.example.com`          | token `alice<<<S` is the `-u` value → username `alice<<<S`, shown in the preview and saved to `profiles.toml` (a VPN secret outside the Keychain)                    |
| `openconnect -ualice<<<S vpn.example.com`           | the same, in cluster form                                                                                                                                            |
| `openconnect --user=alice<<<S vpn.example.com`      | the same (P2 sees the `--user=…` token, which starts with `-` and ends with `S`)                                                                                     |
| `openconnect --authgroup=Staff<<<S vpn.example.com` | auth group holds S, shown and saved                                                                                                                                  |
| `openconnect vpn.example.com<<<S`                   | one positional → 001 refuses it (`Invalid(server_url, …)`, no value shown); safe only because of 001                                                                 |
| `openconnect vpn.example.com 2>/dev/null`           | P2's "is digits followed by `<`/`>`" doesn't match `2>/dev/null` (more follows the `>`), so it is a second positional → `MoreThanOneServer`, not T24's `ShellSyntax` |

- Class: a shell operator anywhere in a token, not only at its ends. `<`, `>`, `|` and `;` can't appear in a valid host, protocol, timeout or pin, and in a username or auth group they appear only by accident.
- Fix (needs a test change, so not `wording`):
  - Plan line 71–72 (P2) and the G2 default column. Old: `any remaining token that starts or ends with \`|\`, \`&\`, \`;\`, \`<\`, \`>\`, or is digits followed by \`<\`/\`>\`,`. New: `any remaining token that contains \`|\`, \`;\`, \`<\` or \`>\` anywhere, contains \`&&\`, or starts or ends with \`&\`,`.
  - T34 adds the first four shapes in the table above → `Err(ShellSyntax)`, with S absent from the report, view and logs. T24 adds `vpn.example.com<<<S` and `2>&1` → `ShellSyntax`, and its `2>/dev/null` row then holds as written.
  - Task doc line 97–99 (KL3). Old: ``assignments, `sudo`'s own options, `echo … |`) refuses the line, and so does a token that`` / ``starts or ends with `|`, `&`, `;`, `<` or `>` (pipes, redirections, here-strings,`` / `separators), even inside a quoted value.` New: ``assignments, `sudo`'s own options, `echo … |`) refuses the line, and so does a token that`` / ``contains `|`, `;`, `<`, `>` or `&&`, or starts or ends with `&` (pipes, redirections,`` / `here-strings, separators), even inside a quoted value (so a username or auth group can't hold those characters).`
  - The plan's KL1 (line 262) and §8 text copy (line 301) get the same wording.

## Checklist (re-check, changed lines only)

| item                              | result                                                                                                   |
| --------------------------------- | -------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | FAIL: F6. G2's threat line claims here-strings and redirections, and P2 lets the mid-token forms through |
| 2 Kinds                           | pass apart from F6: the token kinds of a pasted line are a closed list (self-review item 2)              |
| 3 Locks                           | N/A: no lock added                                                                                       |
| 4 AC → test row                   | pass: T33, T34, T37 new; T23, T24 rewritten (T24's `2>` row is consistent once F6 lands)                 |
| 5 Known limits                    | pass: task §8 KL3–13                                                                                     |
| 6 Siblings                        | pass: no new writer                                                                                      |
| 7 Doc fixes                       | pass: F4 applied in full; F6 carries its own text                                                        |
| 8 Outbound order                  | N/A                                                                                                      |
| 9 Known traps                     | pass                                                                                                     |

## Commands run

| command                                                                                       | exit |
| --------------------------------------------------------------------------------------------- | ---- |
| `git pull --ff-only origin task/033-…` (already up to date)                                   | 0    |
| `git log --oneline -6`; `git diff f51fe04 HEAD --stat`; `git diff f51fe04 HEAD -- <task doc>` | 0    |
| `grep`/`sed` over `033-log-plan.md` and the task doc                                          | 0    |
| `git status --short`                                                                          | 0    |
