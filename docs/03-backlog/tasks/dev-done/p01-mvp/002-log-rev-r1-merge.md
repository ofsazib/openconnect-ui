verdict: PASS (scoped)
mode: merge
pass_sha: 90221c00bc720f42aa529153ebbfa96e3a6f6122

# Task 002 — review round 1, merge re-check

Scope: merge commit 90221c0 (parents 41cee51 task, 4abdaf4 origin/dev = tasks 001 + 003). Earlier
PASS at a845b90 (normal + security).

4.0 reuse: not run (run: quick; no test-related, no baseline, by the spawn prompt). Full gate not
run, by policy. Test evidence: the orchestrator's run at 90221c0 (fmt, clippy -D warnings, agent
build, `cargo nextest run -p helper` 74 passed; `make security` passed). My one attempt to rerun
the helper's start/logging tests was refused by the session permission policy; no test was run by
me.

## Checks

| check                                                                                                                                   | result                                                                                                                                                                                                      |
| --------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Task delta preserved: sorted +/- lines of `diff merge-base..41cee51` vs `diff 4abdaf4..90221c0` (excluding docs/03-backlog, Cargo.lock) | identical except `is_root` added to platform/mod.rs re-export and compile_error text (the union)                                                                                                            |
| crates/helper/src/lib.rs                                                                                                                | 002's `resolve_allowed_uid`, `start`/`start_with` (socket dir ensure, verify_unchanged, discard) and tests unchanged; 003's `is_root`, `log_sink`, `log_startup` added beside them; imports a correct union |
| platform/macos.rs                                                                                                                       | 002's `euid`, `open_dir_nofollow`, `lchown`, `fchown_root_wheel` + 003's `is_root`; both kept                                                                                                               |
| cli.rs                                                                                                                                  | 003's `--log-level` plus 002's `--socket` doc comment; both kept                                                                                                                                            |
| main.rs (003 only)                                                                                                                      | logging init (sink by `is_root`) runs before `helper::start`; start errors still go to stderr and exit 1; 002's start path unchanged                                                                        |
| Log dir interplay                                                                                                                       | installer creates `/Library/Logs/<id>` root:wheel 0755; 003's `FileSpec::helper_root` expects dir 0755 owner (0,0), files 0644: consistent, no mode/owner fight                                             |
| plist `helper.log` vs rolling `helper.log.<date>`                                                                                       | `prune` only touches regular files named exactly `helper.log.<YYYY-MM-DD>` (`dated_name`); launchd's `helper.log` is never pruned or written by the rolling writer                                          |
| 003's helper integration tests                                                                                                          | all pass `--socket <tmp>`, so 002's default-path directory creation is never hit by them                                                                                                                    |
| Cargo.toml / Cargo.lock                                                                                                                 | helper drops tracing-subscriber (moved to core by 003), keeps 002's thiserror and dev serde_json, adds 003's ocui-test-support: consistent                                                                  |
| README                                                                                                                                  | 003's logging paragraph then 002's install section; install table's log dir root:wheel 0755 matches the logging paragraph's 0755                                                                            |
| requirements.md, app.md, process-metrics.md                                                                                             | 002's NFR-SEC-002 and socket wording kept; dev's rows (001 Implemented, 018-027 Planned) kept; 002 metrics row kept                                                                                         |

## Findings

None blocking.

## Notes (non-blocking)

- accept: `platform::euid()` (002) and `platform::is_root()` (003) both read `geteuid`; a small
  duplication from the parallel tasks, harmless. Could be folded later (no task needed).

## Not re-reviewed

Tasks 001 and 003 code itself (reviewed in their own tasks); 002's installer script and socket-dir
module (unchanged by the merge, PASS at a845b90); no test-related run (run: quick).

## Commands run

| command                                                                          | exit                        |
| -------------------------------------------------------------------------------- | --------------------------- |
| git fetch origin; git rev-parse HEAD origin/dev                                  | 0                           |
| git diff 90221c0^1...90221c0^2 --stat                                            | 0                           |
| node scripts/merge-recheck.mjs a845b90 41cee51 90221c0                           | 0                           |
| git show 90221c0 --cc (code, README, docs, Cargo.lock)                           | 0                           |
| grep/sed on logging dir.rs, spec.rs, rolling.rs, helper-install.sh, helper tests | 0                           |
| sorted delta comparison merge-base..41cee51 vs 4abdaf4..90221c0                  | 0                           |
| make x CMD="cargo nextest run -p helper ... start_/log"                          | denied by permission policy |
