verdict: FAIL
mode: plan
pass_sha: 8eea07c79ec33f7e402eb9f089d71cfc985948da

# 004 — plan review, round 1

Reviewed: task doc (in full), `004-log-plan.md` @ 8eea07c, spec §Architecture and §F3, architecture.md _Layout_ / _Data_,
app.md _Rules_ / _Tests_, general.md _Claims and guards_. No code, tests, make targets or probes (plan mode).
To check feasibility, read the public API of `security-framework` 3.7.0 and `-sys` 2.17.0 in the cargo registry,
and the nextest docs on custom test harnesses (ctx7).

## Decisions D1–D8

| #   | ruling                                  | reason                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| --- | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| D1  | confirmed                               | `Password` wraps `SecretString`; `into_secret()` keeps AC 2's intent. DF1 is exact.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| D2  | **confirmed, with doc fixes F2 and F3** | No safe way exists to check whether the keychain is locked before the call: security-framework 3.7.0 has no `SecKeychainGetStatus` wrapper (only `unlock`, `disable_user_interaction`), `-sys` 2.17 doesn't declare it, and both crates are `#![forbid(unsafe_code)]`. `disable_user_interaction` is process-wide and would also turn the unsigned dev build's ACL prompt (§8 limit 1) into `-25308` → `Locked`, so it would report the wrong state. The spec (§F3) and FR-CRED-001 say nothing about a locked keychain, so this changes the task-doc contract, not a requirement. Remaining gaps: one more task-doc site (F2), and the "no prompt loop" intent has to move to the callers (F3). |
| D3  | confirmed                               | `SecKeychain` is `Send + Sync` (keychain.rs:24-25), so `CredentialStore: Send + Sync` holds. `keychains(&[..])` and `set_location` exist. KL2 covers "default ≠ login".                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| D4  | confirmed                               | —                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| D5  | confirmed                               | KL8 covers the copy inside `CFData`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| D6  | confirmed                               | —                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| D7  | confirmed                               | Bounded at three calls; T24 overlaps them for real.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| D8  | confirmed                               | ids and codes only; T22 has a positive control.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

## Checklist

| item                            | result                                                                                                                                                                 |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model / refusal shapes | pass: G1–G4 each have a threat line, an invariant, an allow-list and a refusing default. G3's unknown construct is defined in the test (`TEST_ONLY = -4242`).          |
| 2 Kinds                         | pass: `PasswordRule` 5, `CredentialError` 5, status map 4 codes plus a default, `SearchResult` shapes plus a default.                                                  |
| 3 Locks                         | pass: one `Mutex` (fake), held only inside each method. KL9 covers the process-wide interaction flag in tests.                                                         |
| 4 AC → test rows                | **fail (F1)**: T25 (§13-8) is planned as a `harness = false` binary that cannot run under the repo's nextest runner, so the row can't go green and `make test` breaks. |
| 5 Known limits                  | fail (F3, wording).                                                                                                                                                    |
| 6 Siblings                      | pass: `ProfileStore::delete` (KL6), 008/TOTP items (KL7). The caller-retry sibling is F3.                                                                              |
| 7 Doc fixes                     | fail (F2, wording).                                                                                                                                                    |
| 8 Outbound order                | pass: inputs are typed before the first OS call, and each status code has an outcome. No jobs.                                                                         |
| 9 Stale text                    | pass.                                                                                                                                                                  |

Self-review row 4 ("Tests: pass") missed F1. Rows 5 and 7 missed F3 and F2.

## Findings (most severe first)

### F1 — T25 `harness = false` binary is not runnable by nextest; breaks `make test` / `make check`

- Where: plan T25, _Step-by-Step_ 1 (`[[test]] name = "keychain_main_thread" harness = false`), step 6
  (`cargo nextest run ... --test keychain_main_thread`).
- What's wrong: `make test` and `test-related` run nextest (`Makefile:55-69`, `.config/nextest.toml`). nextest lists tests by
  running each test binary with `--list --format terse`. A custom harness MUST print exactly `<name>: test` lines there,
  MUST print nothing for `--list --format terse --ignored`, and MUST accept `<name> --nocapture --exact`
  (nextest docs, _Custom test harnesses_). A plain `fn main()` would run the panicking checks during listing and print
  no list, so nextest fails on the whole workspace run.
- Fixed looks like: the plan states how T25's binary meets the protocol. Either (a) `main` handles `--list` (prints
  `keychain_main_thread::main_thread_check: test`, or nothing with `--ignored`) and otherwise runs the check on the
  process's main thread whatever arguments follow, or (b) `libtest-mimic` with one test thread (runs on the calling
  thread; a new dev-dependency, so a _Versions_ row and `make security`). Step 6 and T25 say which one, and T25 asserts
  `MainThreadMarker::new().is_some()` before the check, as planned.
- Class: test-runner protocol of a custom harness.

| shape                                                         | result                                              |
| ------------------------------------------------------------- | --------------------------------------------------- |
| `cargo nextest run` (make test)                               | listing fails: no protocol                          |
| `cargo nextest run --test keychain_main_thread` (plan step 6) | same                                                |
| `make test-related` selecting the agent crate                 | same                                                |
| `cargo llvm-cov nextest` (coverage in `make test`)            | same, through nextest                               |
| `cargo test` fallback (no nextest)                            | runs (cargo test runs harness=false binaries as-is) |

### F2 — [wording] D2 doc fixes miss the task doc §4c _OS states_ line

- `docs/03-backlog/tasks/p01-mvp/004-keychain-password-store-per-profile.md:58-59`
  old: ``- OS states: login keychain locked → typed `Locked` error; user denies the access prompt →`` / `` `AccessDenied`; item deleted outside the app → `NotFound`. ``
  new: ``- OS states: keychain locked and no prompt possible (`errSecInteractionNotAllowed`) → typed `Locked` error; login keychain locked with the prompt possible → macOS's unlock prompt once per call, Cancel → `AccessDenied` (§8 Known limit 4); user denies the access prompt → `AccessDenied`; item deleted outside the app → `NotFound`.``
- Same file:52, old: `- Threads: Keychain calls can block (and can show a macOS access prompt); callers run them on a`
  new: `- Threads: Keychain calls can block (and can show a macOS access or unlock prompt); callers run them on a`
- Add both as DF rows (DF2c, DF2d) in the plan's _Doc fixes_.

### F3 — [wording] "no prompt loop" now depends on the callers; not stated as a known limit

- Under D2, every `get` on a locked login keychain shows the unlock prompt. The adapter doesn't retry, but the Reconnect
  policy (spec §F5: retry with backoff) calls `get` again on each attempt. If 009 treats `AccessDenied` as retryable,
  the user gets a prompt on every backoff step, which is the "prompt loop" task §8-4 rules out.
- Add to the plan's _Known limits_ as KL10, and to the task doc §8 _Known limits_ after DF2's item 4 as item 5
  (orchestrator-applied DF row):
  ``5. The adapter calls the OS once per operation and never retries; a caller that retries on `AccessDenied` or `Locked` re-shows the macOS prompt each time. The connect flow and Reconnect policy (009) treat both as needing user action (no automatic retry).``
- Add a _Siblings_ row: `009 connect / Reconnect policy | calls get on each attempt | no (009) | KL10`.

## Non-blocking notes

- note (accept, a test-environment guard): T26 assumes that `SecKeychainCreate` (`CreateOptions::create`) leaves the
  user's search list unchanged. `security create-keychain`'s man page says it adds the keychain to the search list. If
  T26 goes red in the build, the support helper has to snapshot the list and restore it on drop. DF11's README sentence
  then has to name that mechanism and the crash case (a leftover entry), not claim "never".
- note (accept): AC 7 "no test calls `login()`" is checked by reading. That's acceptable for a test-only rule, but the
  build review will check that every adapter test gets its store from the support helper only.
- note (accept): DF4 moves the Keychain trait from `ports/` to `credentials/` in architecture.md. Task §2 requires that
  module, and it isn't a layering change, so no ADR is needed.

## Commands run

| command                                                                             | exit |
| ----------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                  | 0    |
| `git rev-parse 8eea07c HEAD`                                                        | 0    |
| `git status --short` / `git log --oneline -1 8eea07c`                               | 0    |
| `grep` over task doc, architecture.md, app.md, requirements.md, spec                | 0    |
| `grep` over `security-framework-3.7.0` / `-sys-2.17.0` registry sources (API check) | 0    |
| `npx ctx7 docs /nextest-rs/nextest "custom test harness ..."`                       | 0    |
