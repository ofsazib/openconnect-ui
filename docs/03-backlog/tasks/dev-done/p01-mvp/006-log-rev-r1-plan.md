verdict: FAIL
mode: plan
pass_sha: 8f8c524

# 006 — plan review, round 1

Reviewed: `006-log-plan.md` at 8f8c524, the task doc, spec §F4 / §Architecture / §Non-functional, tech spec §3, register rows FR-CONN-001, NFR-SEC-001, NFR-SEC-003, NFR-REL-001, `general.md` → _Test checklist_, _Claims and guards_. Plan mode: no code, tests, probes or `make`. The full gate was not run (by policy). Section 4.0 reuse does not apply in plan mode.

## Checklist

| item                              | result                                                                                                                                                      |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | FAIL: F1 (G2's threat line and Known limit 4 leave out a non-zeroized password copy the plan's own design makes)                                            |
| 2 Kinds                           | pass (request types, secret kinds, VerifyError→reason, ExitKind and Stage are closed lists, each with a refusing default); duplicate-key shapes: note N1    |
| 3 Locks                           | N/A: no lock is added. The single-owner actor plus mpsc (G3) checks out                                                                                     |
| 4 AC → test row                   | FAIL: F2 (§9b items 2–4 have no rows; the self-review marked item 4 as pass)                                                                                |
| 5 Known limits                    | FAIL: F1; F4 [wording]                                                                                                                                      |
| 6 Siblings                        | FAIL: F2 (helper tests running `fake-openconnect` from another member is a sibling of the helper→agent `test-uses-bins` edge, and the plan doesn't list it) |
| 7 Doc fixes                       | FAIL [wording]: F3 (task doc §4c state-machine line)                                                                                                        |
| 8 Outbound order                  | pass (parse → phase → verify → spawn → stdin. Each error has an outcome and a row: T30/T35/T32)                                                             |
| 9 Stale text                      | FAIL [wording]: F5 (Stopping phase has no `since`), F6 (T46 "died by SIGINT" with `slow-int`)                                                               |

## Findings (most severe first)

### F1 — G2 / Known limit 4: refused `Connect` frames leave a non-zeroized copy of the password (security claim)

- Where: plan l.152 (G1 "`classify_refused` reads the parsed JSON object"), l.153 (G2 threat line), l.272-275 (Known limit 4: "The frame body and the `SecretString` are zeroized"). Task doc §8b Guard 2 names "a core dump of the frame buffer" as a threat.
- What's wrong: `classify_refused` splits `Malformed` from `UnknownCommand` by parsing the refused body into a JSON object. That object owns a heap `String` for every string value, including `secret.Password`. It is dropped without zeroing on every refused `Connect`, and refused frames are exactly the hostile path (T08's "refused Connect holding the planted password"). A second gap: `Request` is internally tagged (`type`). For a string that holds a JSON escape, serde's tagged-content buffering stores an owned `Content::String` copy. That is separate from serde_json's scratch buffer, the only copy Known limit 4 names. The plan claims more zeroization than its design delivers.
- Fixed looks like one of these two:
  - (a) Avoid the copies. `classify_refused` reads only the `type` key through a map visitor that skips every other value with `serde::de::IgnoredAny` (no owned strings). Add a test that a refused `Connect` with a planted password allocates no `String` holding it, or at least the structural rule "classify never builds a `Value`".
  - (b) List every copy as a known limit, with exact text in the plan's _Known limits_ 4 and a task doc §8 doc-fix row: "serde_json's scratch buffer and serde's tagged-content buffer for a password holding a JSON escape, and the parsed JSON object `classify_refused` builds for a refused frame; all three are freed without zeroing." Also reword G2's threat line to say the same.
- Class: secret copies outside the zeroizing types on the decode path.

| shape                                                 | result (by design reading)                                                          |
| ----------------------------------------------------- | ----------------------------------------------------------------------------------- |
| valid Connect, password without escapes, `from_slice` | borrowed; only the `WirePassword` `String` (zeroized)                               |
| valid Connect, password with `\"` or `é` escapes      | serde_json scratch + tagged `Content::String`: the limit names only the first       |
| refused Connect (bad username), any password          | `classify_refused` JSON object holds the password: not named                        |
| refused Connect, extra top-level key                  | same as above: not named                                                            |
| refused Connect, password rule refusal (LF inside)    | `WirePassword` zeroizes its `String`; the classify object still holds it: not named |
| `secret:{"Cookie":"x"}` (unknown kind)                | classify object holds `x`: not named                                                |

### F2 — §9b and cross-member test binary: rows and mechanism missing (self-review item 4 and 6 marked pass)

- Where: plan Test table l.163-212, _Siblings_ l.239-249, Step 5 l.329-332 (`current_exe()/../fake-openconnect`).
- What's wrong:
  1. §9b item 2: "the `test-uses-bins` edge (000.01) keeps the Helper's e2e test selected on Agent-only changes" has no row.
  2. §9b item 3: "002's root socket and launchd job: unchanged; `Status` works through the installed Helper (QA)" has no row, not even an N/A/QA row.
  3. §9b item 4: "005's `Verified` handle is the only way to spawn" has no row. It is by construction (`spawn(verified: &Verified, …)`), but the plan doesn't say it and doesn't state that `Verified` has no public constructor outside `verify`/`verify_with`/`verify_in`.
  4. The new sibling isn't listed. Helper unit tests and e2e tests run a binary of another workspace member (`ocui-test-support`'s `[[bin]] fake-openconnect`), the same kind of edge as helper→agent in 000.01. A cargo dev-dependency on the test-support lib doesn't build its `[[bin]]` targets, so a `-p ocui-helper` / `test-related` selection can run a stale `target/debug/fake-openconnect` or have none at all. The plan names no mechanism (a `test-uses-bins` entry, an explicit build step, or the fake living in the helper crate with `CARGO_BIN_EXE_*`). It also names no fail-closed check if the binary is missing or stale.
- Fixed looks like this: Test table rows for 1–3 (3 may be `N/A — QA §11, needs root + launchd`). One sentence plus a row for 4. A _Siblings_ row, a design line naming how `fake-openconnect` is built and selected whenever helper tests run, and a Fixture that panics with a clear message when the binary is absent.

| shape                                      | result                                          |
| ------------------------------------------ | ----------------------------------------------- |
| §9b item 1 (hostile table on v2)           | row T40                                         |
| §9b item 2 (`test-uses-bins` edge)         | no row                                          |
| §9b item 3 (002 launchd, installed Helper) | no row                                          |
| §9b item 4 (`Verified` only way to spawn)  | no row / statement                              |
| helper tests use test-support bin          | not in _Siblings_, no build/selection mechanism |
| agent `ping_helper_cli`, `agent_e2e`       | T52                                             |

### F3 — [wording] task doc §4c state-machine line not in Doc fixes

- `docs/03-backlog/tasks/p01-mvp/006-helper-connect-disconnect-and-status-commands.md:62`. Old: "the Tunnel state machine (`Idle → Running → Exited/Idle`)". New: "the Tunnel state machine (`Idle → Starting → Running → Stopping → Exited/Idle`; `Status` reports `Starting` while verify, spawn and the stdin write run, and `Running` while `Stopping`)". Add as a Doc fixes row (orchestrator applies).

### F4 — [wording] Known limit 9 omits the `Starting` wait at shutdown

- Plan l.286-287 and the matching task doc §8 doc-fix row. Old: "Teardown time at Helper shutdown is up to 15 s plus the reap; launchd's default `ExitTimeOut` is 20 s (the plist from 002 does not set one)." New: "Teardown time at Helper shutdown is up to 15 s plus the reap, plus, when SIGTERM arrives in `Starting`, the rest of `verify()` (005's `--version` deadline) and the stdin write; launchd's default `ExitTimeOut` is 20 s (the plist from 002 does not set one), so a shutdown that overruns it is Known limit 2."

### F5 — [wording] `Stopping` phase has no `since`, but `Status` in `Stopping` returns it

- Plan l.76-77. Old: "`Stopping { profile_id, stage: Stage, waiters: Vec<Ticket>, shutdown: bool }`". New: "`Stopping { profile_id, since, stage: Stage, waiters: Vec<Ticket>, shutdown: bool }`". Lines 105 and 112 already rely on it.

### F6 — [wording] T46 says the fake "died by SIGINT", but `slow-int` exits 0

- Plan l.200. Old: "before that exit the fake was gone (its pid no longer exists when `wait` returns, and the fake died by SIGINT, recorded via `slow-int` `signals == INT`)". New: "before that exit the fake was gone (its pid no longer exists when `wait` returns; the `slow-int` fake recorded `signals == INT\n` and exited 0, so no SIGTERM was sent)".

## Notes (non-blocking)

- N1 (defer to the build, add rows to T04/T41): add duplicate-key shapes to the G1 table: two `username` keys (valid then `--script=x`), two `secret` keys, `secret:{"Password":"x","Cookie":"y"}`, a duplicate `type`. Serde should refuse each; a row pins it.
- N2 (accept, flag: guard): G5's release-build absence rests on `cfg(debug_assertions)` with an N/A test row. Impact is limited: owner = euid, so under launchd it still needs root-owned files. Consider a build-level check that the release `helper --test-openconnect-dir /x` exits 2, if `make check` ever builds release.
- N3 (accept): `WirePassword::PartialEq` compares lengths first (early exit on length). It is test-only by the plan's statement. Keep it out of any Helper decision path.

## Commands run

| command                                                         | exit |
| --------------------------------------------------------------- | ---- |
| `git fetch origin`                                              | 0    |
| `git rev-parse --short HEAD` / `git log --oneline -1 -- <plan>` | 0    |
| `git ls-files`, `git grep` over docs                            | 0    |
