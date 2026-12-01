verdict: FAIL
mode: plan
pass_sha: e2c51c9

# 018 — plan re-check, round 1

Scope: F1 and F2 (plan fix e2c51c9) and F3 (wording, 73c5e72), plus whatever the changes broke.
Read: the plan's _Plan fix_ section and the amended D3, D4 and G1 cells; the 73c5e72 task-doc, 014
and 015 edits; the current task doc §2, AC6, §8, §8b and §9b; app.md:112-115. No source, tests or
probes (plan mode). Full gate not run, by policy. run: quick.

## Re-check of earlier findings

| finding | result                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1      | fixed in design. G1a is a closed, ordered kind list K1–K5 in which only `Code` (K4) is answered and every other kind, plus unknown ones, takes the refusing arm. That holds guards rule 5. The certificate question tokenises to no K4 token, so it is refused even without K1 or the hint, which is a real fail-closed rule. G1b pins `LC_ALL=C` by construction in `apply_tunnel_env`, and T93 tests it. A `Password:` re-prompt is refused (K2, T95). The review's 7 shapes are each a T90/T94–T96 row. One new gap follows from K2's ordering (F4). |
| F2      | fixed. D4 is rescoped to read time, KL13 states the losing order, and T13b/T49f2 assert the stated outcome. Accepted.                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| F3      | applied as given (§2 policy bullet, AC8, §2/§9b 015, §4c 014, the 014/015 doc lines, the stderr sites, §8 D3 line, plan KL row).                                                                                                                                                                                                                                                                                                                                                                                                                        |

## Rulings asked for

- **(a) The K4 code-word allow-list (fail-closed, KL12): accepted, with one amendment (F4).**
  Refusing a real code prompt is the same outcome as before 018 (`--non-inter` made openconnect
  exit), so a missing word fails closed, never open. Non-English labels with no K4 token are
  accepted as KL12. The amendment: K2 must not refuse the literal expansion of `otp`, which K4
  itself lists.
- **(b) "Doc fixes added" rows:**

| row                                         | ruling                                               |
| ------------------------------------------- | ---------------------------------------------------- |
| task doc §8 last bullet (l.112) replacement | accept, with F4's text (one-time password exception) |
| task doc §8 KL 12–14 verbatim               | accept, KL14 replaced by F4's text                   |
| task doc §2 sub-bullet 1 (l.33)             | accept verbatim                                      |
| task doc §2 sub-bullet 2 (l.35)             | accept verbatim                                      |
| task doc §8b Guard 1 (l.118)                | accept verbatim                                      |
| app.md:114 (`STDBUF1=L` → `+ LC_ALL=C`)     | accept verbatim (old text spans l.114-115)           |
| process.rs:4-5, :39-41                      | accept (code docs, checked in the build review)      |
| plan D4 cell unchanged                      | accept                                               |
| missing rows                                | F5                                                   |

Still pending from the round-1 plan (accepted verbatim, not yet in the task doc; the orchestrator
applies them):

- §2 bullet 2: `partial output line` → `partial stderr line`.
- AC1 (D17).
- KL 4–11.

## Findings

### F4 — K2 refuses the commonest code label, `One-time password:`, which K4 accepts as `otp`

- Where: plan _Plan fix_ D22, rows K2 and K4; T90; KL14.
- What's wrong:
  - `One-time password:` and `One Time Password:` tokenise to `one`, `time`, `password`. K2
    matches `password`, and the only exception is the `second password` pair. So the run ends
    `UnexpectedPrompt` for the literal expansion of `otp`, a K4 token.
  - `OneTimePassword:` tokenises to `onetimepassword`, which matches no rule (K5 `Other`).
  - Both fail closed, so this is no security issue. It is a self-contradiction in the closed list,
    and it loses FR-AUTH-001 on a very common gateway label.
  - Separately, the `second password` pair answers AnyConnect's secondary-password field
    unmasked. On some gateways that field is a second static password, and no known limit says so.
- What "fixed" looks like (exact text):
  - D22 K2 rule: `except where `password`follows`second`directly (AnyConnect's second-factor
field`Second Password:`)` → `except where `password`directly follows`second`or`time`
(`Second Password:`, `One-time password:`, `One Time Password:`)`.
  - D22 K4 rule: `or the pair `second password`` → `the token `onetimepassword`, or the pairs
`second password` and `time password``.
  - T90 adds rows `One-time password:`, `One Time Password:`, `OneTimePassword:` → `Code`, and
    `Time-based password or Password:` → `SecretField` (a second, unpaired `password` still
    refuses). For that the K2 exception must apply to **every** `password` token (each one paired).
    State that in D22.
  - KL14 → `14. A gateway field whose label holds a K4 token or the pair `second password`/`time
    password`but is not a code (for example`Enter the code word of your PIN letter:`, or an
AnyConnect `Second Password:` field that holds a second static password) is answered through
the dialog, unmasked; the label is shown.`
- Class: closed allow-list with an exception narrower than its own token list.

| shape                | plan result                                    |
| -------------------- | ---------------------------------------------- |
| `One-time password:` | refused (K2), should be Code                   |
| `One Time Password:` | refused (K2), should be Code                   |
| `OneTimePassword:`   | refused (K5), should be Code                   |
| `OTP:`               | Code                                           |
| `Second Password:`   | Code (KL14 silent on a static second password) |
| `Password or code:`  | refused (K2), correct                          |

### F5 — [wording] Doc fixes missing for the new kind rule and `LC_ALL=C`

Task doc = `docs/03-backlog/tasks/p02-auth-automation/018-ask-for-a-one-time-code-when-the-gateway-prompts-for-it.md`.

| file:line                           | old                                                                           | new                                                                                                                                           |
| ----------------------------------- | ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| task doc AC6 (l.85)                 | `- A second prompt, or a prompt during a cookie `Connect` → teardown and`     | `- A second prompt, a first prompt whose label names no code (closed kinds, D22), or a prompt during a cookie `Connect` → teardown and`       |
| task doc §2 Helper bullet (l.29-31) | `stdin stays open after the password` / `line.`                               | `stdin stays open after the password` / `line; openconnect's environment gains `LC_ALL=C` (its messages in the C locale the parser matches).` |
| task doc §9b 006 line (l.133-134)   | `secret" assertion changes to "closed after the last answer or on teardown".` | ``secret" assertion changes to "closed after the last answer or on teardown"; its exact-environment assertions gain `LC_ALL=C`.``             |

## Non-blocking notes

- accept: T93 filters "the coverage runtime's own variables". The build must name the filtered
  variables as a closed list in the test, not a prefix match, so that an unexpected variable still
  fails.
- accept: K1 is redundant with K5's default; it is kept for a precise refusal reason. No action.

## Commands run

| command                                                                | exit |
| ---------------------------------------------------------------------- | ---- |
| `git pull --ff-only`                                                   | 0    |
| `git log --oneline -5`                                                 | 0    |
| `git show e2c51c9 -- <plan>` / `git show 73c5e72 -- <task docs, plan>` | 0    |
