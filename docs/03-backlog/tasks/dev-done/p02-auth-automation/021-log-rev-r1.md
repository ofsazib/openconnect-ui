verdict: FAIL
mode: normal
pass_sha: 686f3a03c8b84ed2a44e2b7282d7e05b73a2be6c

# 021 — review, round 1

run: quick · branch `task/021-open-at-login-from-settings` · base `origin/dev` · full gate not
run, by policy; run level quick: the reviewer runs no tests (AGENT-RULES _Run level_), so the
evidence is the implementer's final run at f0f076a (HEAD differs from it only in the task doc
note and task logs).

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## Tests

| what                                               | result                                                                                             |
| -------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| new and changed tests (core T1–T13, agent T15–T32) | not run (quick); implementer's final run at f0f076a exit 0 (core 45/45, agent 138/138), clean tree |
| race / concurrency tests (T20, T22, T25)           | not run (quick); same evidence                                                                     |
| preflight, test-related                            | not run: run level quick                                                                           |
| `make security`                                    | not run (quick); implementer row exit 0 at f0f076a                                                 |

## Findings

### F1 [wording] two absolute claims about the `unsafe` boundary are broader than G6 and not cleared where they are written

- `docs/01-technical-specs/07-coding-standards/app.md:175` "every other Agent module forbids it"
  and `docs/01-technical-specs/01-architecture/decisions/0006-unsafe-for-smappservice.md:14`
  "every other module and target keeps `forbid(unsafe_code)`" are false as written: the agent
  library target's root module (`lib.rs` body) and the `platform` module (`platform/mod.rs`
  body) are at the agent's `deny`, not `forbid` (`crates/agent/Cargo.toml` `[lints.rust]`;
  no `forbid` on `mod platform;` at `lib.rs:11`). An `#[allow(unsafe_code)]` item there compiles
  (task doc Known limit 8). The impl log clears them with "T31 + Known limit 8" / "T31", but T31
  never probes those two bodies, and `general.md` _Claims_ says a limit written elsewhere does
  not clear a claim.
- Reproduced by reading the lint levels: `crates/agent/Cargo.toml:61` `unsafe_code = "deny"`;
  `lib.rs:10–17,62` and `platform/mod.rs:4–12` put `forbid` on the declared submodules only.
- Code is as planned and accepted (G6, Known limit 8); only the two sentences are wrong.
- Fixed:
  - `app.md:175` old `the Agent library allows it only in `platform/login_item.rs` for the
SMAppService calls (ADR 0006), every other Agent module forbids it.` → new `the Agent
library allows it only in `platform/login_item.rs`for the SMAppService calls (ADR 0006):`main.rs`, each `tests/*.rs`root and the modules declared in`lib.rs`and`platform/mod.rs`(other than`platform`and`login_item`) forbid it; the bodies of
`lib.rs`and`platform/mod.rs`get the agent's`deny`.`
  - ADR 0006:14 old `every other module and target keeps `forbid(unsafe_code)`.` → new `every
other workspace member keeps the workspace `forbid(unsafe_code)`; in the agent, `main.rs`,
each `tests/*.rs`root and the modules declared in`lib.rs`/`platform/mod.rs`other than`platform`and`login_item`forbid it, and the bodies of`lib.rs`and`platform/mod.rs`get
the agent's`deny`.`
- Class: a doc claim over an open set ("every other module") wider than its mechanism.

| shape (claim line in the diff)                                           | result                                                                        |
| ------------------------------------------------------------------------ | ----------------------------------------------------------------------------- |
| app.md:175 "every other Agent module forbids it"                         | false (lib.rs, platform/mod.rs bodies: deny)                                  |
| ADR 0006:14 "every other module and target keeps forbid"                 | false (agent lib target root: deny)                                           |
| `crates/agent/Cargo.toml:30` "the only unsafe calls in the workspace"    | holds (`grep -rn unsafe crates --include=*.rs`: blocks only in login_item.rs) |
| `crates/agent/Cargo.toml:55–59` comment                                  | holds (states the bodies' deny inline)                                        |
| `lib.rs:7–8` crate docs                                                  | holds ("every module below … except platform")                                |
| `platform/mod.rs:1–2` "Every submodule forbids unsafe except login_item" | holds (egui_window, keychain, macos forbid)                                   |
| `login_item.rs:3` "only module of the workspace that allows unsafe"      | holds (deny is not allow)                                                     |

## Points the orchestrator asked to check

| point                                                   | result                                                                                                                                                                                                                                                                                                                                      |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| agent lint table = workspace table except `unsafe_code` | holds: `[lints.rust]` `missing_docs = "warn"`; `[lints.clippy]` the eight entries verbatim (pedantic warn priority -1, unwrap_used, expect_used, panic, todo, dbg_macro, print_stdout, undocumented_unsafe_blocks deny); only `unsafe_code = "deny"` differs                                                                                |
| `// nosemgrep` on the five unsafe blocks                | acceptable: `stack-checks.md` _app_ asks each `nosemgrep` to name the rule and a reason; each names `rust.lang.security.unsafe-usage.unsafe-usage` and sits under its `// SAFETY:` comment plus "Reviewed per ADR 0006"; the suppression is limited to the five lines ADR 0006 allows; the `unsafe_code` lint (not semgrep) is the boundary |
| task doc §2 `→` changed to `>`                          | consistent: `text::NEEDS_APPROVAL` and the `LaunchDeniedByUser` text use `>`; T4, T15, T21, T26 assert the `>` text; `general_texts_have_glyphs` covers the glyph reason                                                                                                                                                                    |

## Probes (static, quick)

| probe                                                                            | result                                                                        |
| -------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| `forbid(unsafe_code)` at main.rs and all 13 agent `tests/*.rs` roots (`grep -L`) | none missing                                                                  |
| agent targets other than lib/bin/tests (benches, examples, build.rs)             | none exist                                                                    |
| login-item results with no window open                                           | dropped in `settings_update` (controller.rs:284–289)                          |
| a window opened at start (AC6)                                                   | only `Effect::OpenSettings` from the menu sets `WindowWish::Show`             |
| `on_set` / `on_result` / `view` state table vs plan                              | matches the plan's status → view table and D2/D4/D5                           |
| new log line fields                                                              | `event`, `job` tag, `status` tag, `error` code only (T32 asserts)             |
| requirement FR-AUTO-001 / spec §F11                                              | `SMAppService.mainApp` used; register row status update is the orchestrator's |

## Non-blocking notes

- accept: `register` / `unregister` / `open_login_items` main-thread panic is checked by code
  order only (T28 covers `status`); testing them on the main thread risks changing the
  developer's login items if the check were missing. Reason stated in `off_main_thread.rs`.
- accept: `#[allow(unsafe_code, reason = …)]` could be `#[expect(…)]` (warns when no longer
  needed); style only.
- accept: the `unsafe` lint boundary (G6) is a convention guard, not a security guard: it
  protects no secret, session or data.
- process: the PR description must flag the `unsafe` (app.md _`unsafe`_; stack-checks _app_).

## Commands run

| command                                                                                          | exit          |
| ------------------------------------------------------------------------------------------------ | ------------- |
| `git fetch origin`                                                                               | 0             |
| `git diff origin/dev...HEAD` (stat, code, docs, tests)                                           | 0             |
| `git diff --stat f0f076a HEAD`                                                                   | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc …/021-open-at-login-from-settings.md` | 1 (reuse: no) |
| `node scripts/claims-scan.mjs`                                                                   | 0 (71 lines)  |
| `grep` over `crates`, `docs`, `.claude` (unsafe, forbid, nosemgrep, window wish, FR-AUTO-001)    | 0             |
