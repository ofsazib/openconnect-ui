verdict: FAIL
mode: plan
pass_sha: ade3b53

# 018 — plan review, round 1

Reviewed: task doc, `018-log-plan.md` (ade3b53; HEAD e0041b4 adds only the plan-stop note), spec §F9,
FR-AUTH-001 row, `general.md` → _Claims and guards_. No source, tests, make targets or probes (plan mode).
Full gate not run, by policy. run: quick: no preflight, baseline or test-related.

## Rulings on the flagged decisions

| #               | ruling                                                                                                                                                                                                                         |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| D1              | accept: `AwaitingOtp` without the label, late subscriber gets no dialog; KL6 states it, the 60 s timeout limits it (Keep V1 simple).                                                                                           |
| D2              | accept stderr only: stdout carries the `--printcookie` Session cookie, so keeping stdout out of the tracker also keeps the cookie out of any label. KL4 states that the constant is unverified. Doc fix sites incomplete (F3). |
| D3              | accept the rule (the certificate question is never answered). The mechanism does not fail closed (F1).                                                                                                                         |
| D15–D17         | accept N/A: 013, 014 and 015 are `status: Ready` in `p01-mvp/` (not merged), and `depends_on` is only [012]. Doc fix text not exact (F3).                                                                                      |
| Doc fixes table | incomplete and inexact (F3).                                                                                                                                                                                                   |

## Checklist

| item                              | result                                                                                                                                               |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | FAIL: G1 fails open for non-code first prompts it cannot classify (F1); the §8b before-password refusal's mechanism is not what the plan claims (F2) |
| 2 Kinds                           | FAIL: prompt kinds a password run can see are not a closed list (F1)                                                                                 |
| 3 Locks                           | N/A: single actor task and main thread; `GatedStdin`'s `AtomicBool` is not a lock                                                                    |
| 4 AC → test rows                  | pass: AC1–AC9, §8, §8b, §9b, §13 each have a row, and each row has red and green assertions                                                          |
| 5 Known limits                    | FAIL: F1 and F2 limits not stated                                                                                                                    |
| 6 Siblings                        | pass, apart from the prompt-kind siblings in F1                                                                                                      |
| 7 Doc fixes                       | FAIL [wording]: F3                                                                                                                                   |
| 8 Outbound order                  | pass: the code is parsed at decode, the G4 gate runs before the one stdin write, and the frame is encoded before the socket opens                    |
| 9 Known traps                     | pass                                                                                                                                                 |

Self-review rows 1, 2, 5 and 7 were marked pass but fail (F1, F2, F3).

## Findings (most severe first)

### F1 — G1 fails open: an unclassified first prompt (certificate question, `Password:` re-prompt) opens the code dialog

- Where: plan D3, G1, item 2; task doc §8b Guard 1.
- What's wrong: G1 lets a prompt through when it is the first prompt of a password run and no
  failure signal has been recorded. It refuses only the prompts that come after a signal 007's
  parser recognised. That is the fail-open shape `general.md` → _Guards_ rule 5 forbids. When the
  hint or failure line is not one the parser knows (localised openconnect output, i.e. a gettext
  `LANG` in the child's env; changed wording; a gateway-specific error text), two things happen:
  - The certificate question `Enter 'yes' to accept, 'no' to abort; anything else to view: ` is
    accepted as the code prompt. The dialog shows it, and a user typing `yes` accepts an untrusted
    certificate. D3 says this must never happen.
  - A `Password:` re-prompt is accepted as the code prompt. The user types the VPN password into
    an **unmasked** field.
- The plan has no closed list of the prompt kinds a password run can see (item 2), and states
  neither case as a known limit (item 5).
- How found: reading D3 and G1 against openconnect's interactive flow (§14: without `--non-inter`,
  every extra form field and the cert question are asked on stdin). Not probed (plan mode).
- What "fixed" looks like:
  - The plan lists the prompt kinds as a closed list, with what each yields and what an unlisted
    kind gets.
  - It names the mechanism that keeps the certificate question unanswered when the hint is not
    recognised. For example, the child's locale is pinned (`LC_ALL=C` / no `LANG` in the
    openconnect env), stated as an invariant with a test asserting the spawned env. Or another
    fail-closed rule.
  - It decides the unmasked-`Password:` case: refuse it, mask the field, or a task-doc §8 known
    limit naming the consequence. Escalate to the orchestrator for a ruling if needed.
- Class: classification guard whose default accepts.

| shape                                            | result in the plan                                |
| ------------------------------------------------ | ------------------------------------------------- |
| cert question after the English `TRUST_HINT`     | refused (T48)                                     |
| cert question with localised / changed hint text | accepted → dialog, `yes` answerable; not listed   |
| `Login failed` + `Password:`                     | refused, AuthFailed (T25)                         |
| gateway-specific error text + `Password:`        | accepted → password typed unmasked; not listed    |
| `Username:` re-prompt                            | accepted → dialog; covered only generally by KL11 |
| `GROUP: [a\|b]:` choice                          | accepted → dialog; KL1/KL11 generally             |
| `Response:` RADIUS challenge (a real code)       | accepted (intended)                               |

### F2 — §8b "prompt before the password was written": `before_secret` is decided by when the drain reads the bytes, not when openconnect wrote them

- Where: plan D4, T13, T49, Self-review row 1.
- What's wrong:
  - The drain stamps a line `before_secret` from the gate's value when it reads the line's first
    byte. Bytes openconnect wrote before the secret write, but read by the drain after
    `write_secret` set the gate, are classified "after" and pass G1.
  - D4's "by construction" covers only the other direction (gate set before openconnect can read
    the password).
  - T49 holds the write for 600 ms until the drain has read the prompt, so it tests only the
    winning order. The losing order is untested and unstated.
- What "fixed" looks like: one of two.
  - A mechanism that fixes write order. For example, the Helper reads and discards, or refuses
    on, any stderr partial line present before the gate, after draining the pipe once.
  - D4 reworded to the real scope ("a line whose first byte the stderr drain read before the gate
    was set"), plus a known limit in the plan and task doc §8: "a prompt openconnect wrote before
    the password but the drain read after the write began is taken as after it; the pinned
    openconnect reads `--passwd-on-stdin` before it connects, so only a non-openconnect binary
    shows this". Add a T13/T49 row for the read-after-gate order asserting the stated outcome.
- Class: ordering claim decided at observation time.

| shape                                         | result in the plan            |
| --------------------------------------------- | ----------------------------- |
| prompt written and read before the write      | refused (T49)                 |
| prompt written before, read after the gate    | accepted; unstated            |
| prompt split, first half read before the gate | refused (T13 first-byte rule) |
| prompt while the machine is `Starting`        | refused (T28)                 |
| prompt after the write                        | accepted (intended)           |

### F3 — [wording] Doc fixes rows missing or not exact old → new

Task doc = `docs/03-backlog/tasks/p02-auth-automation/018-ask-for-a-one-time-code-when-the-gateway-prompts-for-it.md`.

| file:line                                  | old                                                                                                   | new                                                                                                                                                                          |
| ------------------------------------------ | ----------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| task doc §2 Reconnect policy bullet (l.34) | ``; `OtpTimeout`/`Cancel` → `GaveUp(OtpNeeded)`.``                                                    | ``; `OtpTimeout`/`UnexpectedPrompt`/`Cancel` → `GaveUp(OtpNeeded)`, also for a drop from `Connected` (D13).``                                                                |
| task doc AC8 (l.86)                        | `timeout or cancel → `GaveUp(OtpNeeded)``                                                             | `timeout, an unexpected prompt or cancel → `GaveUp(OtpNeeded)``                                                                                                              |
| task doc §2 l.35-36                        | `- Notifications (015): `OtpRequested`while the app isn't in front → notice`Code needed for <name>`.` | delete the bullet                                                                                                                                                            |
| task doc §9b (l.126)                       | `- 015's notice table gains `Code needed for <name>`.`                                                | `- 015 (not merged): its notice table gains `Code needed for <name>` in 015's own task.`                                                                                     |
| 015 task doc §2 (append)                   | —                                                                                                     | `- `OtpRequested`(task 018) while the app isn't in front → notice`Code needed for <name>`.`                                                                                  |
| task doc §4c OS states (l.67)              | `; sleep while `AwaitingOtp`→ 014's`Suspend` ends it.`                                                | `; sleep while `AwaitingOtp`→ handled by 014's`Suspend` when 014 lands (not merged).`                                                                                        |
| 014 task doc §2 (append)                   | —                                                                                                     | `- Sleep while `AwaitingOtp`(task 018) →`Suspend` ends the run.`                                                                                                             |
| task doc §4c Threads (l.62)                | `the Helper's drain task runs the 500 ms stall timer`                                                 | `the Helper's stderr drain task runs the 500 ms stall timer`                                                                                                                 |
| task doc §10 (l.145)                       | `only a partial line ending in `:`/`: ` arms it.`                                                     | `only a partial stderr line ending in `:`/`: ` arms it.`                                                                                                                     |
| task doc §14 (l.180-181)                   | `printing the field's label without a newline.`                                                       | `printing the field's label on stderr without a newline.`                                                                                                                    |
| task doc §8 (append)                       | —                                                                                                     | `- The untrusted-certificate question is never answered: the run ends `Exited { CertUntrusted }`; a prompt after any recorded failure ends with that failure's reason (D3).` |
| plan _Doc fixes_ KL row                    | `adds this plan's items 4–11`                                                                         | `appends items 4–11 of 018-log-plan.md _Known limits_ verbatim as items 4–11 (plus F1/F2 limits as ruled)`                                                                   |

## Non-blocking notes

- accept: D19 (unknown-Profile title) and D20 (Helper-down rows) are documented in the new `otp_prompt` module docs. No task-doc row needed.
- accept: P17's expected text "`otp_write_failed`/skipped" should name one log kind. Settle it in the build.

## Commands run

| command                             | exit |
| ----------------------------------- | ---- |
| `git fetch origin`                  | 0    |
| `git rev-parse HEAD origin/dev`     | 0    |
| `git log --oneline -1 ade3b53`      | 0    |
| `git diff origin/dev...HEAD --stat` | 0    |
