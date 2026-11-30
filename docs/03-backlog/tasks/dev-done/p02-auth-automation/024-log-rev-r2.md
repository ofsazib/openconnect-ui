verdict: PASS (scoped)
mode: scoped
pass_sha: 8b56279
run: quick

# 024 — review, round 2 (scoped)

Full gate not run, by policy; scoped to the diff via test-related. Run level quick: the reviewer
runs no tests (AGENT-RULES _Run level_). Evidence: the implementer's round 2 _Commands run_ at
00922c0. Since 00922c0, HEAD changes only the task's own log files (`git diff --stat 00922c0 HEAD`).

Scope: r1 F1, r1 F2 and r1 N2. Read: `024-log-rev-r1.md`, the plan's `## Fix Round 2`,
`024-log-imp-r2.md`, and `git diff c554a24 HEAD`.

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## Tests

- 4.1 / 4.2: not run (quick). Implementer evidence at 00922c0: `cargo nextest run -p ocui-core hotkey` 20/20, including
  `ui_model::hotkey_tests::blocked_table`. Clippy and fmt exit 0. `make security` exit 2 on
  KF-015 only.
- Not run: preflight, test-related: run level quick.

## Findings re-check

| finding          | result                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r1 F1 T11f cells | fixed. `blocked_table` gains the row Connecting(A) + `Attempting{A}` + `on_quit_answer(DisconnectAndQuit)`. It asserts `frozen_by == QuitWaiting` and `on_hotkey == (CancelReconnect(A), [])`, which matches PF1's table cell. The plan's _Fix Round 2_ marks the Idle, Waiting(p) and sign-in cells N/A (unreachable), and they are. `on_quit_answer` (ui_model/mod.rs l.1103–1117) sets a Quit wait only while `busy()`. A Waiting policy or a running sign-in has no busy Tunnel, so Quit exits at once there. |
| r1 F2 doc line   | fixed. The line is back above `confirm_passes`, and `ends_recording`'s doc opens with its own sentence.                                                                                                                                                                                                                                                                                                                                                                                                           |
| r1 N2            | applied. There is now a blank `//!` line before the task 024 paragraph.                                                                                                                                                                                                                                                                                                                                                                                                                                           |

## Sibling table (class: a matrix row claimed `pass` with cells not built; action × QuitWaiting)

| shape                                                         | result                                   |
| ------------------------------------------------------------- | ---------------------------------------- |
| Connect(d), Connected/Connecting + Quit wait                  | tested (r1)                              |
| Disconnect(a), Connected(a) + Quit wait                       | tested (r1)                              |
| CancelReconnect(p), Attempting(p) + Connecting(p) + Quit wait | tested (r2)                              |
| CancelReconnect(p), Waiting(p), Tunnel idle                   | N/A holds: no Quit wait without `busy()` |
| CancelSignIn, sign-in, Tunnel idle                            | N/A holds: same reason                   |
| Idle + Quit wait                                              | N/A holds: same reason                   |

Class sweep for F2 (the other filter functions' doc lines): `busy_passes`, `read_only_passes`, `prompt_passes`,
`sheet_passes` and `ends_recording` each start with their own doc line (read).

## Checks a, b, d, e, i (changed lines)

The new test row asserts the PF1 cell (a, b). The changed lines touch no invariant, no
provisioning and no config key (d, e). Claims scan (i): no new code or doc claim lines; ADR 0011
l.22–23 are unchanged and cleared as in r1.

## Not reviewed (scoped)

Everything outside r1 F1, F2 and N2. r1 notes N1, N3 and N4 stay as accept notes; N1 (muda shows ⌫
for `Delete`) is a follow-up candidate.

## Non-blocking notes

- N5 accept: the Fix Round 2 N/A reasons say "with the Tunnel idle, Quit exits at once". A Quit
  wait can also start while the Tunnel is Disconnecting, if the answer comes after a disconnect
  began. None of those cells (Waiting(p), a sign-in) can occur then either, and `on_click`
  returns `[]` first while a Quit waits (l.1040). Round 1 did not raise this.

## Commands run

| command                                                                      | exit          |
| ---------------------------------------------------------------------------- | ------------- |
| `git fetch origin`; `git pull`; `git status --short`; `git log --oneline -4` | 0             |
| `git diff c554a24 HEAD -- crates`; `git diff --stat 00922c0 HEAD`            | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`       | 1 (reuse: no) |
| `node scripts/claims-scan.mjs`                                               | 0             |
