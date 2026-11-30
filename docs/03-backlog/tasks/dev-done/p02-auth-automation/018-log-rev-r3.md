run: quick
verdict: PASS
mode: normal
pass_sha: 7e4dbca6c3668a94220784521262b6316e54bb0d

# 018 — review, round 3 (normal)

The full gate was not run, by policy. Run level quick: the reviewer ran no tests and no `make` test or check target. The evidence is the implementer's r3 _Commands run_ at 07784e7. HEAD 7e4dbca differs from 07784e7 only in `docs/03-backlog/**`. The code changes since r2's pass_sha c0530dd are in commit aeb0064: `prompt.rs`, `parser.rs`, `tunnel.rs`, `tunnel_otp_tests.rs`, `process.rs` and `helper/src/tunnel/otp_tests.rs`.

## 4.0 reuse check (app)

| line    | value                                                   |
| ------- | ------------------------------------------------------- |
| reuse   | no                                                      |
| reason  | no report: .test-evidence.json is missing (condition 1) |
| retried | (empty)                                                 |

## Tests

| item                   | result                                                                                                                                                                                                                                                                                                                                                                                           |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| new tests (4.1)        | Not run (quick). Implementer evidence at 07784e7: the nextest filter covers `openconnect::`, `tunnel::otp_tests`, `otp_tests::`, `platform::process`, `otp_e2e` and others. 362 passed, exit 0. fmt, clippy `-D warnings` and `check --all-targets` exit 0.                                                                                                                                      |
| test-related (4.2)     | not run (quick)                                                                                                                                                                                                                                                                                                                                                                                  |
| r2 F1 permanent test   | `openconnect::prompt::tests::armed_line_with_empty_label_still_refused` is the reviewer's probe as written. Its red check is logged (old drop → FAIL on `unwrap`). It is inside the green filter.                                                                                                                                                                                                |
| r2 F1 sibling table    | Each of the 7 rows is covered. Five empty-label rows are in `armed_line_empty_label_siblings` (9 shapes × 1/7/whole reads) and in the actor test `empty_label_prompts_refused` (the real fake, stdin = password line only). `\t`×1000+`Password:` is a "beside" row (→ `SecretField`, label kept). The long `Verification code … :` row is covered in `kind_whole_line_siblings` (padding rows). |
| machine default branch | `tunnel_otp_tests::prompt_without_label_refused`: label `None` × all 5 kinds, including a hand-built `Code`, gives a teardown with no `RequestOtp` and ends `UnexpectedPrompt`. After `AuthFailed` the run ends `AuthFailed`.                                                                                                                                                                    |

Not run: preflight, test-related: run level quick.

## Class check (r2 F1: a guard drops input it can't render instead of refusing it)

| path armed line → refusal      | result (by reading)                                                                                                                                             |
| ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `PromptTracker::take`          | Returns `None` only when the line is not armed. An empty label → `label: None`, kind `Other` (set in `take`, not by `of_line`).                                 |
| `OutputParser::take_prompt`    | `prompts.as_mut()?`: `None` only on stdout, which is never armed. `take()?` is `None` only when the line is not armed.                                          |
| `process.rs` drain             | The stall timer is re-armed after every read while `prompt_armed()`, and `take_prompt` runs on expiry. There is no other drop.                                  |
| machine `Running`              | Only `(Code, Some(label)) if first_code_prompt` answers. `_` → `self_teardown` (the recorded failure, else `UnexpectedPrompt`).                                 |
| machine `Starting`             | Any `Signal::Prompt(_)` marks the run (label ignored), then it is torn down.                                                                                    |
| Helper `unexpected_prompt` log | Carries `kind` only. `Prompt` Debug prints `Option<OtpLabel>`, whose Debug is redacted (char count).                                                            |
| other `Prompt` producers       | None outside tests (`grep` for `Prompt {`, `.label`, `from_line`). The Agent never sees a `Prompt`; only `RequestOtp` carries a label, and it is always `Some`. |

The class is closed: no armed line reaches the machine without a `Prompt`, and every prompt without a label is refused.

## Findings

None blocking.

## Claims walk (non-log lines of `node scripts/claims-scan.mjs`)

| line                                                                                   | cleared?                                                                                                                                                            |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| task doc l.36 (other-kind prompt → teardown)                                           | Yes. Empty label → `Other` → refused (`empty_label_prompts_refused`, `prompt_without_label_refused`).                                                               |
| l.120 KL12                                                                             | Yes. An empty label has no K4 token → `Other` (`armed_line_empty_label_siblings`).                                                                                  |
| l.126 KL18 (>1024 bytes refused whatever it names)                                     | Yes. The >1024 rows with an empty label (`\t`, U+200B, `0xFF`, CSI) → `Other` / `UnexpectedPrompt`. A label that survives → `of_line` on the whole line (r2 check). |
| app.md:115, l.112, l.119, l.121, l.123–125, l.159                                      | unchanged since r2; cleared there                                                                                                                                   |
| `prompt.rs` / `tunnel.rs` module docs and the `Prompt.label` / `take` docs (new in r3) | match the code (`take`'s `None => Other`; the `(Code, Some(label))` arm)                                                                                            |

## Probes (by reading; no runnable probe run, quick)

| probe                                                            | result                                                                                                                                                                                                                               |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `\x1b[1:` and `\x1b[1: ` (≤1024, empty label)                    | prompt `Other`, refused (tested)                                                                                                                                                                                                     |
| `Code` kind with `None` label hand-built into the answering cell | refused (tested)                                                                                                                                                                                                                     |
| empty-label prompt after `AuthFailed`                            | ends `AuthFailed`, not `UnexpectedPrompt` (tested)                                                                                                                                                                                   |
| empty-label prompt in `Starting`                                 | marks the run, torn down once started (an existing arm, label-agnostic)                                                                                                                                                              |
| label leak on refusal                                            | none: the `_` arm drops it, and the log has the kind only                                                                                                                                                                            |
| `make security` at 07784e7                                       | Exit 2, only on `gitleaks (commits)`: commit a4466e6 is on task 016's ref, not an ancestor of this branch. `gitleaks git --log-opts=HEAD` and the worktree scan exit 0 (implementer and orchestrator evidence). Not a branch defect. |

## Non-blocking notes

- N1 defer (019 or a follow-up, carried from r1 N1 / r2 N2): the `otp password`, `token password` and `mfa password` pairs fail closed under KL12.
- N2 accept: a prompt line drip-fed faster than `PROMPT_STALL` with no `\n` never fires the stall timer. This is the stated limit at task doc l.159, not this round's class.

## Commands run

| command                                                                                                 | exit                                      |
| ------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| `git fetch origin`                                                                                      | 0                                         |
| `git diff --stat origin/dev...HEAD`; `git diff --stat c0530dd HEAD`; `git diff c0530dd HEAD -- crates/` | 0                                         |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`                                  | 1 (`reuse: no`)                           |
| `node scripts/claims-scan.mjs`                                                                          | 0 (217 lines; non-log lines walked above) |
| `grep` for `Prompt {`, `.label`, `from_line`, `take_prompt`, `unexpected_prompt`, `prompt_armed`        | 0                                         |
