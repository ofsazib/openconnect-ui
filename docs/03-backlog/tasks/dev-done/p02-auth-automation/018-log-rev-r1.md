run: quick
verdict: FAIL
mode: normal
pass_sha: 96f26585015426b88118ad87b9593d36a84881e4

# 018 — review, round 1 (normal)

Full gate not run, by policy. Run level quick: the reviewer runs no tests, no probes through a test
runner and no `make` test/check target; evidence is the implementer's _Commands run_ (81a4af3; HEAD
96f2658 differs from it only in `docs/03-backlog/**` files: `git diff --stat 81a4af3..HEAD`).

## 4.0 reuse check (app)

| line    | value                                                   |
| ------- | ------------------------------------------------------- |
| reuse   | no                                                      |
| reason  | no report: .test-evidence.json is missing (condition 1) |
| retried | (empty)                                                 |

## Tests

| item                         | result                                                                                                                                                                                                                                                                                                                  |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| new tests (4.1)              | not run (quick); implementer evidence: final nextest over core, test-support, helper, agent at 81a4af3, 928 passed, exit 0; fmt + clippy exit 0; `make security` exit 0                                                                                                                                                 |
| test-related (4.2)           | not run (quick)                                                                                                                                                                                                                                                                                                         |
| every plan test name present | yes, 11 under merged names (e.g. T40+T42 `one_prompt_one_event_then_code_written`, T48+T94–T96 `non_code_prompts_never_asked`, T92 in T27, T84 `provide_otp_runs_off_the_ui_thread`, T55 in `otp_flow.rs`)                                                                                                              |
| merge 8e81790 resolutions    | kept 013/014: `tunnel.rs` (only the `ProbeFinished` catch-all moved into the final ignore arm; Disconnect/Suspend/Shutdown rows rebuilt with `CancelOtpTimer` first), `tray.rs` (one import line), `fake_helper.rs` (reformat; 013 probe default and 014 Suspend/Kick hold kept), agent `reconnect.rs` (additions only) |
| plan-review F4               | fixed as ruled: K2 pairs every `password` token after `second`/`time`, K4 has `onetimepassword` and both pairs, T90 rows `One-time password:` / `One Time Password:` / `OneTimePassword:` → Code, `Time-based password or Password:` → SecretField; task doc KL14 has F4's text                                         |

Not run: preflight, test-related: run level quick.

## Findings (most severe first)

### F1 — The prompt kind is read from the label after its 80-char cut. A password, passphrase or identity field named past char 80 is answered as a code.

- Where: `crates/core/src/openconnect/prompt.rs:216-223` (`take` → `PromptKind::of(&label)`), with
  `crates/core/src/ipc/otp.rs:156-180` (`from_line` keeps the first 1024 bytes, then stops at 80 kept chars).
- What's wrong: G1a (a security guard: task `security_sensitive`) classifies only the cut label.
  `Enter the verification code <60×x> or your Password:` gives the label
  `Enter the verification code xxxx…` (80 chars, no `password` token), so the kind is `Code` and the
  D3 cell sends `OtpRequested`. These docs make absolute claims that this breaks: task doc l.122
  ("any password or passphrase field … and username / login / group / realm / domain fields are
  refused") and KL12 l.119 ("… or also has a K1–K3 token, is refused"). Any line past
  `LABEL_SOURCE_MAX` (1024 bytes) is never classified on its tail at all.
- Impact (honest): the dialog shows the cut label, so the user is not asked for a password in
  words. The gap is the guard's stated invariant and the doc claims. No password-leak path was
  shown. Cheap to close.
- How reproduced: by reading, because run level quick allows no test run. The cut is exercised by the
  passing `hostile_labels_filtered` row 1: a 10 KiB line answered with label =
  `Verification code ` + 62 `a`. `PromptKind::of` is a pure function of that label.
- What "fixed" looks like: G1a classifies the whole line. Either (a) the tracker keeps K1–K3 hits as a
  running token scan over every byte of the line (the 10 KiB §8b row stays answered when it names
  no K1–K3 token), or (b) `of` runs on the filtered, uncut first 1024 bytes and a line longer than
  `LABEL_SOURCE_MAX` is `Other` (refused). Option (b) needs the §8b 10 KiB row changed by the
  orchestrator. Add a T90/T91 row for each sibling below.
- Class: guard decides on a truncated view of its input (fail-open default for the unseen tail).

| shape                                                                      | result (by reading; not run, quick) |
| -------------------------------------------------------------------------- | ----------------------------------- |
| `Enter the verification code <60×x> or your Password:`                     | `Code`: answered (bypass)           |
| same, tail `or your Username:`                                             | `Code`: answered (bypass of K3)     |
| same, tail `Passphrase:`                                                   | `Code`: answered (bypass of K2)     |
| `Verification code ` + 1100×`a` + ` Password:` (past 1024 bytes)           | `Code`: answered (bypass)           |
| `\u{200B}`×100 + `Password or code:` (dropped chars don't count toward 80) | `SecretField`: refused              |
| `Password or code:`                                                        | `SecretField`: refused              |
| cert question + 40 chars of padding (prefix match)                         | `CertQuestion`: refused             |

Probe, `needs permanent test` (in `prompt.rs` tests):

```rust
#[test]
fn kind_reads_the_whole_line() {
    for tail in ["or your Password:", "or your Username:", "Passphrase:"] {
        let line = format!("Enter the verification code {} {tail}", "x".repeat(60));
        let mut t = PromptTracker::new();
        t.feed(line.as_bytes(), true);
        assert_ne!(t.take().unwrap().kind, PromptKind::Code, "{tail}");
    }
}
```

### F2 — [process] The plan's Test table `status` is still `planned` on every row.

- Where: `docs/03-backlog/tasks/p02-auth-automation/018-log-plan.md` Test table (l.191-268) and
  _Test Table additions_ (l.460-468). The impl log says "every row `pass` at 81a4af3", and
  `task-implementer.md` step 8 says "update its Test table `status`".
- Closes it: each built row `planned` → `pass` (81a4af3), and the N/A rows as already written.
  Closed list item (5).

### F3 — [process] The impl log's claims list leaves out the task-doc lines that `claims-scan` lists.

- Where: `018-log-imp-r1.md` _Notes_ "claims list" says "the only non-log hit: `app.md:115`". But
  `node scripts/claims-scan.mjs` at 81a4af3 and HEAD also lists task doc l.36, 111, 118, 119, 120,
  122 and 154 (in the doc since the orchestrator's 23:16/23:21 edits).
- Closes it: run `node scripts/claims-scan.mjs` and add `line | cleared by` for each. l.119 and
  l.122 can be cleared only once F1 is fixed. Closed list item (4).

## Claims walk (non-log lines of `node scripts/claims-scan.mjs`)

| line                                                               | cleared?                                                                     |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------- |
| app.md:115 (stdin closed after the answer, at teardown or at exit) | yes: `write_answer` drops; actor drops on `Effect::Signal` and reap; T42/T43 |
| task doc l.36 (second / other-kind / cookie prompt → teardown)     | yes: T27, T46, T47, `non_code_prompts_never_asked`                           |
| l.111 KL4, l.118 KL11, l.120 KL13                                  | stated limits; KL13 tested by `drain_reads_gate_at_read_time`                |
| l.119 KL12, l.122 (refused kinds)                                  | no: F1                                                                       |
| l.154 (stall timer resets on every byte)                           | yes: reset on every read (every read is ≥ 1 byte); `drain_stall_timer`       |

## Probes (by reading; every runnable probe not run, quick)

| probe                                                                       | result                                                                                                      |
| --------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| P1–P19 of the plan matrix                                                   | each maps to a present test in the implementer's green run (names checked)                                  |
| F1 shapes                                                                   | see F1 table                                                                                                |
| K4-token + `password` (`OTP Password:`, `Token password:`, `MFA password:`) | `SecretField`, refused: fails closed, covered by KL12 (note N1)                                             |
| `ESC [` swallowing a char (`code \x1b[ password:` → `code assword:`)        | `Code`, but the dialog shows the same text that is classified: not a bypass                                 |
| `Starting` + prompt + a `Disconnect` waiter                                 | ends `Exited{UnexpectedPrompt}`, not `Idle` (note N2)                                                       |
| `LC_ALL=C` vs earlier env                                                   | the env was already cleared (C locale by default), so no behaviour change for non-ASCII usernames (note N3) |
| unwrap/expect/panic in non-test code of touched files                       | none                                                                                                        |
| `make security` at 81a4af3                                                  | exit 0 (implementer evidence); HEAD changes docs only                                                       |

## Non-blocking notes

- N1 defer (019 or a follow-up): add the pairs `otp password`, `token password`, `mfa password` / `2fa password` to K2's exception and K4. Today they fail closed under KL12.
- N2 accept: a prompt read in `Starting` while the user's `Disconnect` waits ends `Exited{UnexpectedPrompt}` instead of `Idle`. The waiter still gets `Disconnected`. The status line then shows "server asked for more than a code".
- N3 accept: G1b (`LC_ALL=C`) pins what the cleared env already gave. It is harmless and keeps the guard explicit.

## Commands run

| command                                                                      | exit                                      |
| ---------------------------------------------------------------------------- | ----------------------------------------- |
| `git fetch origin`                                                           | 0                                         |
| `git diff --stat origin/dev...HEAD`, `git diff origin/dev...HEAD -- <files>` | 0                                         |
| `git diff --stat 81a4af3..HEAD`; `git rev-list --count HEAD..origin/dev` (0) | 0                                         |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`       | 1 (`reuse: no`)                           |
| `node scripts/claims-scan.mjs`                                               | 0 (111 lines; non-log lines walked above) |
| `grep` for each plan test name in `crates/`                                  | 0                                         |
