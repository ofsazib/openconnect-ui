run: quick
verdict: FAIL
mode: normal
pass_sha: c0530dd04dfea1301d9d5ef43b687c4e5db2539d

# 018 — review, round 2 (normal)

Full gate not run, by policy. Run level quick: the reviewer runs no tests, no `make` test or check
target; evidence is the implementer's r2 _Commands run_ at 502dacb (HEAD c0530dd differs from it in
`docs/03-backlog/**` only: `git diff --stat 502dacb..HEAD`). `HEAD..origin/dev` = 0 commits.

## 4.0 reuse check (app)

| line    | value                                                   |
| ------- | ------------------------------------------------------- |
| reuse   | no                                                      |
| reason  | no report: .test-evidence.json is missing (condition 1) |
| retried | (empty)                                                 |

## Tests

| item                  | result                                                                                                                                                                                                                                                                                                                                        |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| new tests (4.1)       | not run (quick); implementer evidence at 502dacb: nextest filter incl. `openconnect::`, `notify::`, `otp_tests::`, `otp_flow`, `menu_flow`, `password_prompt_flow`, `reconnect_flow`, `settings_flow`, `trust_flow` — 351 passed, exit 0; fmt + clippy `-D warnings` + `cargo check --workspace --all-targets` exit 0; `make security` exit 0 |
| test-related (4.2)    | not run (quick)                                                                                                                                                                                                                                                                                                                               |
| r1 F1 permanent test  | `openconnect::prompt::tests::kind_reads_the_whole_line` present, reviewer's probe as written; red check logged (cut-label `take` → 2 FAIL); inside the green filter                                                                                                                                                                           |
| r1 F1 sibling table   | `kind_whole_line_siblings`: 14 rows × (`of_line`, tracker in 1/7/whole reads), incl. 1024/1025 boundary, U+200B and CSI prefixes, cert question; e2e rows in `non_code_prompts_never_asked`                                                                                                                                                   |
| r1 F1 closed app-wide | yes for the cut-label class: `PromptKind::of` removed; only classifier `of_line(&[u8])`; callers: `PromptTracker::take` (head = 1025 bytes, so >1024 is seen as >1024) and `tunnel_otp_tests::prompt_of`; Agent classifies nothing                                                                                                            |
| r1 F3 claims list     | impl r2 _Notes_ has `line \| cleared by` for every non-log claims-scan line except KL18 (task doc l.126, added by the orchestrator after the log); KL18, l.36 and KL12 are broken by F1 below                                                                                                                                                 |
| merge d1ab2bb (015)   | 015 kept: every `-` line vs `origin/dev` in `controller.rs` is a move (`on_tunnel_state`, `on_helper_down`, `post_event`) or an extension (`next_deadline` min with OTP deadline; Quit comment); `notify` only gains arms; `fake_helper.rs` reformat; workspace `--all-targets` compiles                                                      |
| D15                   | `Event::CodeNeeded`, table T row, table W `AwaitingOtp` = `Connecting`, `Desktop::app_in_front` (6 test impls + `MacDesktop`), `on_otp_requested` posts before the dialog; tests `code_needed_notice`, `awaiting_otp_watch_rows`, `otp_episodes_with_the_real_policy`, `code_needed_notice_only_when_not_in_front` in the green filter        |

Not run: preflight, test-related, every runnable probe: run level quick.

## Findings (most severe first)

### F1 — An armed prompt line whose first 1024 bytes filter to nothing is dropped silently: no `Prompt`, no `UnexpectedPrompt`; KL18 ("refused whatever it names"), l.36 and KL12 are false for it.

- Where: `crates/core/src/openconnect/prompt.rs:231-244` (`take`: `self.reset()` then `label: label?`),
  with `crates/core/src/ipc/otp.rs:153-176` (`filter_line` reads only the first 1024 bytes) and
  `:185-191` (`from_line` → `None` when empty); `parser.rs:516-520` `take_prompt` then sends nothing.
- What's wrong: G1 must refuse every non-code prompt (task doc l.36: "a prompt of any other kind …
  → teardown with `UnexpectedPrompt`"; KL12 l.120 "… is refused: the run ends `UnexpectedPrompt`";
  KL18 l.126 "A prompt line longer than 1024 bytes is refused (`UnexpectedPrompt`) whatever it
  names"). When the line is armed but its label is empty, `take` consumes the line and returns
  `None`: the kind (`Other` for >1024 bytes, `SecretField` for `…Password:`) is computed and
  discarded. The run stays `Connecting` (policy: `Attempting`) with openconnect blocked on stdin,
  until the user disconnects. The gateway controls the label: XML allows tabs/CR, and every
  non-alphanumeric non-ASCII char (U+200B, `—`, `★`) is dropped by the filter.
- Impact (honest): nothing is written to stdin, no code is sent; it fails safe as a hang, like KL5.
  The gap is the guard's stated refusal and three absolute doc claims; not in any KL.
- How reproduced: by reading (quick). Trace for `"\t"×1100 + "Password:"`: tracker head = 1025
  bytes, `armed()` true (last byte `:`), `from_line(head)` = `filter_line` of 1024 tabs = `""` →
  `None`; `take` already reset → `take_prompt` returns `None` → drain sends nothing.
- What "fixed" looks like: an armed line always yields a refusal when it isn't an answerable code:
  e.g. `take` returns a `Prompt` whose kind is `Other` when the label is empty (the machine refuses
  every non-`Code` kind; the label is shown only for `Code`, and `Code` with an empty label is
  impossible only if made so — make empty label ⇒ `Other`). Add rows to `kind_whole_line_siblings`
  / `non_code_prompts_never_asked` for the shapes below. Or, if the hang is accepted, the
  orchestrator words it as a KL and narrows KL18/l.36/KL12 (decision for the orchestrator; a
  guard gap, so not tagged `wording`).
- Class: guard drops input it can't render instead of refusing it (fail-open default to "ignore").

| shape                                                               | result (by reading; not run, quick)                |
| ------------------------------------------------------------------- | -------------------------------------------------- |
| `"\t"×1100 + "Password:"` (>1024, gateway-plausible)                | label empty → no signal, hang (claim KL18 broken)  |
| `"\u{200B}"×400 + "Password:"` (1200 bytes)                         | label empty → no signal, hang                      |
| `0xFF`×1100 + `"code:"` (invalid UTF-8 → U+FFFD, dropped)           | no signal, hang                                    |
| `"\x1b[" + "0"×1100 + "Password:"` (CSI spans the first 1024 bytes) | no signal, hang                                    |
| `"\x1b[1:"` (≤1024, the `:` inside the CSI)                         | label empty → no signal, hang (l.36 broken)        |
| `"\t"×1000 + "Password:"` (≤1024)                                   | label `Password:` → `SecretField`, refused (holds) |
| `"Verification code " + "a"×1100 + ":"`                             | label non-empty → `Other`, refused (holds)         |

Probe, `needs permanent test` (in `prompt.rs` tests; expected to fail today on `unwrap`):

```rust
#[test]
fn armed_line_with_empty_label_still_refused() {
    for line in [
        [vec![b'\t'; 1100], b"Password:".to_vec()].concat(),
        [vec![0xFF; 1100], b"code:".to_vec()].concat(),
        b"\x1b[1:".to_vec(),
    ] {
        let mut t = PromptTracker::new();
        t.feed(&line, true);
        assert!(t.armed());
        assert_ne!(t.take().unwrap().kind, PromptKind::Code);
    }
}
```

## Claims walk (non-log lines of `node scripts/claims-scan.mjs`, HEAD line numbers)

| line                                                                  | cleared?                                                  |
| --------------------------------------------------------------------- | --------------------------------------------------------- |
| app.md:115                                                            | yes (impl r2 _Notes_; T42/T43)                            |
| task doc l.36 (other-kind prompt → teardown)                          | no: F1 (`"\x1b[1:"`)                                      |
| l.112 KL4, l.119 KL11, l.121 KL13, l.123 KL15, l.124 KL16, l.125 KL17 | yes, stated limits with the tests impl r2 names           |
| l.120 KL12 (no K4 token → refused, `UnexpectedPrompt`)                | no: F1                                                    |
| l.126 KL18 (>1024 bytes refused whatever it names)                    | no: F1; also missing from impl r2's list (added after it) |
| l.159 (stall timer resets on every byte)                              | yes: `drain` rebuilds the timer on every read             |

## Probes (by reading; every runnable probe not run, quick)

| probe                                                                                         | result                                                                                |
| --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| r1 F1 shapes (past char 80, >1024, U+200B/CSI prefixes, cert + padding)                       | closed: `of_line` on the uncut filtered line; matches `kind_whole_line_siblings` rows |
| other cut views (`MAX_LINE` 4096 parser cut, `CERT_QUESTION` prefix, `OtpLabel::Deserialize`) | not this class (prefix/exact shapes; refusal, no cut)                                 |
| `\r` inside a prompt line (`Verification code\rPassword:`)                                    | CR dropped, both tokens seen → `SecretField`, refused                                 |
| armed line with empty label                                                                   | F1                                                                                    |
| 015 merge: controller `-` lines vs dev                                                        | moves / extensions only; no 015 behaviour dropped                                     |
| `CodeNeeded` for a Profile not in the list                                                    | nothing posted (`render_notice`); tested (stranger row)                               |
| `app_in_front` thread                                                                         | read on the main thread in the controller; `MacDesktop` uses its `mtm`                |
| `CodeNeeded` notice text                                                                      | title holds only the Profile name, empty body, no label (test asserts no `PLANTED`)   |
| `make security` at 502dacb                                                                    | exit 0 (implementer evidence)                                                         |

## Non-blocking notes

- N1 accept: `kind_reads_the_whole_line` asserts `!= Code` only; `kind_whole_line_siblings` pins the exact kinds, so no gap.
- N2 defer (019 or follow-up, carried from r1 N1): `otp password` / `token password` / `mfa password` pairs fail closed under KL12.

## Commands run

| command                                                                                                                                    | exit                                      |
| ------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------- |
| `git fetch origin`                                                                                                                         | 0                                         |
| `git diff --stat origin/dev...HEAD`; `git diff origin/dev HEAD -- <files>`; `git show 502dacb -- <files>`; `git diff --stat 502dacb..HEAD` | 0                                         |
| `git rev-list --count HEAD..origin/dev` (0)                                                                                                | 0                                         |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`                                                                     | 1 (`reuse: no`)                           |
| `node scripts/claims-scan.mjs`                                                                                                             | 0 (182 lines; non-log lines walked above) |
| `grep` for classifier callers, `impl Desktop for`, `app_in_front`, tracker use                                                             | 0                                         |
