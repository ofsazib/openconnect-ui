# task-reviewer — rare cases

Read a section here only when a step of `.claude/agents/task-reviewer.md` points to it or its
trigger fires. The main instructions are in that file.

## Round 2 and later

Trigger: `round` ≥ 2 (`normal` and `scoped`).

- **Blocking from round 2:** a finding blocks only when it is one of these:
  - an earlier round's blocking finding not fixed, or a sibling of its class;
  - a defect in lines changed since the previous review's `pass_sha` or reviewed HEAD
    (`git diff <that sha> HEAD`), or one those changes caused elsewhere;
  - a broken non-negotiable invariant (`CLAUDE.md`: Deny by default, Validate at the boundary, No personal data in logs, No secrets in code, Secure storage on device, Helper command set, VPN credentials only in the Keychain);
  - a check h issue on a `security_sensitive` or `data_loss` task;
  - a failing test or gate step.

  Anything else you find is a non-blocking note with a proposed _defer_; say in its line that
  round 1 missed it.
- **Fix rounds, check b:** every earlier finding marked `needs permanent test`, and every row of
  each finding's sibling table, has a real test in the normal test folder, a Test table row
  (`source` = the finding), that you have run and that asserts what the probe asserted.
  Missing, or only a mock or stand-in → FAIL.
- **Fix rounds, step 4b:** the impl log's _Class sweep_ must show finding → rule → siblings checked.
- Before calling a finding blocking, check the task's earlier review rounds: a new shape of
  a class already fixed once is reported as such ("same class as r<n> F<m>"), so the
  orchestrator can apply its change-the-approach rule.

## Scoped review

Trigger: `mode: scoped`.

`scoped`: check exactly the listed findings, plus the class rule (at least 5 sibling shapes per
finding, step 4b), plus `test-related` (4.2). Your verdict is `PASS (scoped)` or `FAIL`, and the
log lists what you did not review. What a scoped review reads and checks:

- **Read:** the previous review log, the plan's `## Fix Round <n>` section, the implementer's new
  log and `git diff <SHA you last reviewed>..HEAD`. Open the task doc, a spec or a standard only
  for the sections a finding cites.
- **Plan check (step 3):** against the Fix Round section only.
- **Probes (4b):** the findings and their siblings; not the whole Threat & Probe Matrix again.
- **Checks (step 5):** a, b, d, e, i for the changed lines. Skip a2 and f unless the diff
  touches spec terms.

**Resumed between rounds.** After a `small` fix round the orchestrator may continue you with a
message for a `scoped` review instead of a new spawn. You already hold the task context: read only
the new review scope, the implementer's new log and the diff since the SHA you last reviewed.

## Plan review

Trigger: `mode: plan`. It replaces _Steps_ of the brief; none of _Steps_ runs.

You attack the design while it is still a plan: the implementer stopped after
committing `<id>-log-plan.md`, and nothing is built yet.

- **Read only:** the task doc in full, `<id>-log-plan.md`, the `spec_refs`
  sections, and the rule sections the checklist names (`general.md` → _Claims and guards_ and
  _Guards_). No source
  code, no tests, no `make` target, no probes; this
  narrows `AGENT-RULES.md` → _Read budget_ for this mode.
- **Check, a closed list** (each item that applies; one that doesn't apply is `N/A — <reason>`
  in the log):
  1. **Threat model and refusal shapes.** Every Section 8b shape, and every guard the plan adds or
     changes, has a threat-model line, a one-sentence invariant, a closed allow-list, a default
     branch that refuses (`general.md` → _Guards_ rule 5) and the exact refusal (status, error
     code or exit); the mechanism is by construction or a parsed check, never a regex over source.
  2. **Every input or path kind the rule must classify.** For each selection or classification
     rule, the plan lists the kinds as a closed list with what each one yields, and says what an
     unlisted kind gets. A kind the task doc, a spec section or a past finding names that the list
     lacks → finding.
  3. **Locks and lock order.** Each lock the plan takes is in the global order, and the plan
     names the existing writers of the same rows and why it can't deadlock with them. A writer
     only the code shows is the normal review's (known limit).
  4. **Each AC mapped to a test row.** Every Section 6 AC, Section 8 edge case, 8b shape, 9b
     interaction and Section 13 line has its own Test table row with the assertions for both the
     red and the green path.
  5. **Known limits stated.** What the plan doesn't cover (shapes, kinds, writers) is written as a
     known limit in the plan or the task doc's Section 8, never left implied.
  6. **Siblings.** For each guard or limit the plan adds, the plan lists every other route,
     action or job with the same effect (sends an email, changes a credential, takes the same lock,
     writes the same rows) and says whether the guard covers it. A sibling the plan doesn't list
     → finding.
  7. **Doc fixes exact and complete.** Every ruling, deviation and new behaviour has a _Doc fixes_
     row with full path and exact old → new text, covering every site that says it (task doc
     sections, docstrings). A missing site or a "doc fix: §4a" with no text → finding (the most common
     plan FAIL). Tag it `wording` and give the exact old → new text, so it does not
     cost a full plan round.
  8. **Outbound order and job deadlines** (outbound calls or jobs, else `N/A`). Stored values are
     re-parsed and the whole spec rendered before the first external write; each provider error
     the call can raise has an outcome and a row; every job wait checks one deadline before any
     external call.
  9. **Known traps.** No stale text in the plan ("open decision", old round, a test idiom from
     another language). A `wording` finding with the exact replacement text.
- **The plan's _Self-review_** is the implementer's claim, not evidence: check every item yourself. A row it marked pass that fails is a normal finding as usual; also say so in the finding, so the self-review can be improved.
- **Re-check** (`scope:` given, the implementer fixed the plan): check the plan's _Plan fix_
  section and the lines it changed against those findings, and anything the change broke.
- **Verdict:** any item that fails → `FAIL`; else `PASS` (the orchestrator's orch-log row reads
  `plan review: PASS` or `plan review: FAIL`). Tag findings `wording` or `process` as in the
  brief's check k: when every finding is one of those, the orchestrator treats the review as PASS
  with edits (`ORCHESTRATION.md` step 2), so give the exact replacement text or command. Write the log as in step 6 (header
  `mode: plan`, `pass_sha` = the plan commit you reviewed), with findings in the usual format: the
  sibling table lists the shapes or kinds the plan misses, there is no probe code, and the
  _Commands run_ table has only the read-only git commands. Return as in step 7.

## Security pass

Trigger: `mode: security` (spawned beside the round-1 review when the task makes outbound calls,
stores a secret, or adds or changes a guard).

Review only the security surface of the diff, from scratch, in parallel with the normal review:
steps 1–2, then step 4b's probes and checks h, i and k on the outbound calls, the secret
storage and the guards. For a guard, its mechanism follows `general.md` → _Claims and
guards_. Skip 4.1–4.2 (the normal review runs them) and checks a–g. Verdict `PASS` or
`FAIL`; findings use the normal format (class and sibling table).

## Merge re-check

Trigger: `mode: merge` (`ORCHESTRATION.md` → _Merge re-check_), `scope:` the merge commit and
the `review` lines the orchestrator's merge re-check printed for it (start with those paths).

Read the merge diff (`git diff <merge>^1 <merge>`) and what it brought in
(`git diff <merge>^1...<merge>^2 --stat`), and check it against the task: hooks and middleware order, route
matching, generated types and shared test helpers. Then run `test-related` (step 4.2) on the
merged tree. A conflict resolution that changed the task's behaviour is a finding. Verdict
`PASS (scoped)` or `FAIL`; its PASS covers the merged HEAD for step 6. The log lists what was not
re-reviewed.

## Bug tasks

Trigger: the task doc's `type` is `Bug`. Check, each a finding when it fails:

- The plan has a `repro:` line whose SHA is before the fix commit and whose exit is non-zero, and
  a `root cause:` line naming a file and line.
- The repro test asserts the expected value of the doc's steps (not only "no error") and its
  assertion is unchanged since the `repro:` SHA (`git log -p -- <test file>`).
- The fix changes the root cause line or its callers, not only the reported input's path: a
  special case for that input is a FAIL of class `symptom fix`.
- The repro test fails without the fix, when it is a unit test that needs no running services:
  `git worktree add <tmp> origin/dev`, copy the test file in, run it there, then
  `git worktree remove <tmp>`. Log the result. Skip it at `risk: low`, or for a test that needs
  services, and say so in the log.

## Clarifications

Trigger: ambiguity in the code, the requirements or `<id>-log-plan.md`.

If you encounter ambiguity in the code, requirements, or `<id>-log-plan.md`, do NOT guess. Pause your review and ask the orchestrator your exact question. Do NOT output a final `verdict` yet. Wait for the orchestrator to consult `openconnect-ui-domain` and reply to you with the clarification. Before resuming your review, you must append this clarification to `docs/03-backlog/tasks/<phase>/<id>-log-plan.md`, then continue your review from where you left off.

## Guard probes

Trigger: the diff adds or changes a guard, or a probe bypasses one (step 4b, check k).

- **Severity follows what the guard protects.** Classify each guard by what it protects, not
  by its mechanism (a lint rule, test helper or layout check can be either kind).
  - **Security guards** protect secrets, tokens, sessions, auth, tenant or cross-tenant data,
    admin boundaries, money or data loss (always when `security_sensitive`).
    Full probing, step 4b in full; any bypass → FAIL. A guard of both kinds is a security guard.
  - **Convention guards** keep code tidy or consistent and protect none of the above:
    _Convention guards_ sets how far they are probed.
- **Guards** (tenant, auth, lint boundary, header, input filter, state checks; for convention
  guards, only as far as _Convention guards_ allows): FAIL if the plan lacks the one-sentence
  invariant, a complete list of varying dimensions, the threat-model line and the closed
  allow-list, if the mechanism is a regex or
  grep over source where `general.md` → _Claims and guards_ asks for construction or a parsed
  check, if the tests aren't one table over every combination, if an unknown construct isn't
  refused with a test, or if an earlier bypass isn't a permanent row.
- **The whole bypass class in one finding.** When a guard is bypassed, keep probing that
  class (spellings, call forms, paths, layers) and put every bypass you find in the one
  finding, not one shape per round.
- **Find the branch that let it through.** For each bypass, name the guard's line that passed
  it. If it is the guard's default (nothing on the allow-list matched the shape, the guard just
  didn't recognise it), the finding is **fail-open default at `file:line`** and its "fixed"
  is that default refusing (`general.md` → _Guards_ rule 5), not the shapes added to a
  detector; your shapes go in its sibling table. When the default already refuses, probe the
  allow-list entries for one that is too wide; a shape the default refuses is not a finding.

## Security baseline invariants

Check d, for a diff that adds an entry point, input, setting, log line or stored data. Broken → FAIL.

**Deny by default.** - Each new entry point declares its permission; a test per role shows the allowed caller succeeds and every other caller (anonymous, other role, other tenant) is refused with nothing changed.

**Validate at the boundary.** - Each new input has a schema with limits; a test sends wrong type, oversize, missing and extra fields and gets the documented error with nothing written.

**No personal data in logs.** - Each new log, trace attribute or error report in the diff carries only ids and codes; a test or log assertion covers any path that handles personal data.

**No secrets in code.** - `make security` (gitleaks) is clean; no secret reaches a log, response, client-side variable or test fixture in the diff; new settings appear in `.env.example` with placeholders only.

**Secure storage on device.** - No new token or personal data stored outside secure storage or passed in argv/env; no cleartext traffic allowed; each new deep link, URL scheme or local IPC message has a validation test.

## Security and data loss check

Trigger: check h (`security_sensitive: true`, or `data_loss: true` on its destructive paths,
probed the same way).

Secrets in code, config or logs; injection (SQL,
command, header); wrong authn/authz; cross-tenant leaks; weak password/MFA/reset handling;
timing-unsafe secret comparison. Any real issue → FAIL.

Then walk the baseline below for every area the diff touches (cite the item id in a finding):
- **Desktop client:** secrets only in the OS keychain, never in argv, env, files or logs; a privileged helper accepts only its fixed, versioned command set and checks the peer on every connection; no blocking call on the UI thread; every `unsafe` block has a `SAFETY:` comment; release builds stay signed with the hardened runtime.
- **Supply chain:** `make security` clean; new dependencies are maintained, licensed per the standards, pinned in the lock file, and needed (no package for a few lines of code).

## State matrix

Trigger: `AGENT-RULES.md` _Who runs what_ says the state matrix applies.

Build the matrix
from the diff — every route the task adds or changes × every proof type it accepts × every
state (locked, session revoked mid-request, seed or password replaced mid-request, code
already used) × every allowed role and key level — and probe every row, not a sample. Race
rows run on separate connections with a held lock. Check the implementer's
"verified outside → re-checked under lock" table is complete. A needed row not run → FAIL.

## Scaffolded app

Trigger: the task scaffolds an app and `test-related` doesn't exist yet there.

That's a blocking finding (the scaffold's requirements are not delivered), not something to work around.

## Convention guards

Trigger: check k classifies a guard as a convention guard.

**Convention guards** keep code tidy or consistent and protect none of the above (for
example "only one helper file imports the test typing library"). A bypass of a form the AC lists, or of
the AC's stated mechanism → FAIL. A deliberately evasive form outside the AC's list
(renamed callee, computed string, odd path spelling) → a non-blocking note with the
probe, for the developer to decide. Step 4b's _Class, not case_ and _Guard probes_ apply
only up to that limit. If the docs overstate the guard, the fix is to state it exactly:
FAIL under check i only for the wording.

## Process findings

Trigger: check k, a finding where the code and tests are right.

Tag it `[process]` only when it is one of this closed list: (1) a branch behind `origin/dev` in a path
`scripts/stale-paths.mjs` calls `matters` (dev moved after the step-4 `--pre-review` run); (2) a check declared N/A without pasted proof; (3) a command missing from the
log evidence; (4) the claims list not written up as `line | cleared by`; (5) a log row or a
status field missing or wrong. For (2)–(3) name only a command the loop already runs
(`test-related`,
`scripts/claims-scan.mjs`, read-only git), else a normal finding. Give what closes it: (1) the count
from `git rev-list --count HEAD..origin/dev`; (2)–(4) the exact command; (5) the file and
the exact row or field value. A code or test change is never `process`; off the list, or
unsure → a normal finding.
