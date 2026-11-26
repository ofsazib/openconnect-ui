verdict: PASS
mode: plan
pass_sha: e47a90ee24907e37302f037751025f5cd9eb8b73

# 021 — plan review, round 1 re-check (scope F1, F2, F3)

Scope: F1 (implementer, e47a90e, option A), F2 and F3 (orchestrator, 4198b89). Checked the plan's
_Plan fix_ section, D1, Guards G6, T30/T31, the Siblings lint rows, Known limit 8, Step 1, the
Doc fixes rows, ADR 0006 and the task doc `adr_refs`. Plan mode, run quick: no tests or probes.

## Re-check

| finding                   | result | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| ------------------------- | ------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 lint boundary          | fixed  | Workspace stays `forbid`, so every `core`/`helper`/`test-support` target (their tests, `core/build.rs`) is unchanged by construction. Agent: own `[lints]` copy with `deny`; crate-root `forbid` at `main.rs` and all 12 existing `tests/*.rs` plus the new `login_item_worker.rs` (list matches `git ls-files`); module `forbid` on `cli`, `profiles`, `runtime`, `ui`, `tests` (matches `lib.rs:6–10,54`) and `egui_window`, `keychain`, `macos` (matches `platform/mod.rs:4–8`). G6 row has an invariant, a threat line, an allow-list (five methods), a default (build error) and T31 compiler evidence in 8 places, each with a probe written by the test. Gaps that remain (items in the `lib.rs` / `platform/mod.rs` bodies; a future agent test root) are Known limit 8 and a Siblings row. |
| F2 ADR                    | fixed  | `decisions/0006-unsafe-for-smappservice.md` matches the r1 text; ADR 0005 untouched; task doc `adr_refs: [0005, 0006]`; `app.md:175` row uses the agreed text, which G6 now backs. New `app.md:172` row covers the agent's lint-table exception.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| F3 Doc fixes text         | fixed  | The `settings_model/mod.rs`, `controller.rs`, `settings_view.rs` and agent `lib.rs` rows carry the exact text.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| anything the change broke | none   | Step 1 is consistent with D1/G6 (the workspace `Cargo.toml` lint row is dropped, correctly). The self-review rows 1, 6, 7 are updated.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |

## Non-blocking notes

- accept: the agent's copied `[lints.clippy]` table can drift from the workspace one; only a
  comment ("keep in step") guards it. That is a lint-config drift, not a security guard. The
  reviewer of the build checks that the eight entries match verbatim.
- accept: T31's `grep -L 'forbid(unsafe_code)'` is a presence check only. The rustc compiler
  does the refusal, so this is not a text guard under general.md _Guards_ rule 2.

## Commands run

| command                                                                                | exit |
| -------------------------------------------------------------------------------------- | ---- |
| `git pull --ff-only`                                                                   | 0    |
| `git log --oneline -5`, `git show --stat HEAD~1 HEAD`                                  | 0    |
| `git diff 958584c e47a90e -- 021-log-plan.md 021-open-at-login-from-settings.md`       | 0    |
| `grep` over the plan, ADR 0006, task doc, agent `lib.rs` / `platform/mod.rs` mod lines | 0    |
