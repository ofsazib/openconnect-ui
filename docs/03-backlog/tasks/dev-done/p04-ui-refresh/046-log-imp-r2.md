# 046 — implementation, round 2

run: quick · mode: fix · size: full · review log: `046-log-rev-r1.md`

## Commands run

| command                                                                                                                                                                                                                                    | exit                                                                                                                                                                                  | SHA                     |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------- |
| red check: attribute branch disabled (`return Some(code)` → `let _ = code`) → `make x CMD="cargo nextest run -p agent --lib -E 'test(quit_reason_on_real)'"`                                                                               | 1 (`[(Attribute, TypeCode('rlgo'))]`: left `None`), restored                                                                                                                          | 0d009ff4 (working tree) |
| `node scripts/merge-recheck.mjs --pre-review`                                                                                                                                                                                              | 0 (`continue`, origin/dev not moved)                                                                                                                                                  | 0d009ff4                |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent -p ocui-core --all-targets --all-features -- -D warnings && cargo nextest run -p agent --lib -E 'test(platform::dock)' && cargo nextest run -p ocui-core -E 'test(dock::)'"` | 0 (agent 3/3, ocui-core 12/12)                                                                                                                                                        | 91572768                |
| `make security`                                                                                                                                                                                                                            | 2: semgrep `No issues found`; cargo-audit, cargo-deny, osv clean; only `gitleaks (commits)` (the 2 known findings on `origin/task/034.05-*`, outside this branch; orch log Decisions) | 91572768                |
| `gitleaks git --log-opts=origin/dev..HEAD .`                                                                                                                                                                                               | 0 (23 commits, no leaks)                                                                                                                                                              | 91572768                |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                             | 0                                                                                                                                                                                     | 91572768                |

| files edited                                                                                                                                                    |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/agent/src/platform/dock.rs` (`quit_reason`, new `reason_code`, `TYPE_TYPE`, `TYPE_ENUMERATED`, module docs, test T42 `quit_reason_on_real_descriptors`) |
| `docs/03-backlog/tasks/p04-ui-refresh/046-log-plan.md` (`## Fix Round 2`; Architecture row for `platform/dock.rs`)                                              |

## Not run

| what                                                               | why                                                     |
| ------------------------------------------------------------------ | ------------------------------------------------------- |
| preflight, test-related                                            | run level quick                                         |
| Q5 human QA (logout / restart with a Tunnel up → no Quit question) | AppKit-only, human QA; needs a task doc §11 row (Notes) |

## Class sweep

| finding | class                                                              | siblings checked                                                                                                                                                                                                      | fixed / tested                                                                                                                                                                                                               |
| ------- | ------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1      | boundary parse of a local-process message, untested at the OS type | `git grep -n "paramDescriptorForKeyword\|attributeDescriptorForKeyword\|descriptorType\|enumCodeValue\|typeCodeValue" crates` → only `platform/dock.rs`; `platform/reopen.rs:59` `handle_reopen` reads no event field | fixed in `quit_reason` / `reason_code`; T42 table: 4 system reasons × 2 slots × 2 types, `logo` / `zzzz` × 2 × 2, no reason, `typeSInt32` and text × 2 slots (default branch), attribute-wins and refused-attribute fallback |

## Notes

| line                                                                                                                                                      | cleared by                                                                                              |
| --------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `dock.rs` module docs: the `'why?'` code "read from the event's attribute, else its parameter, and only from a `typeType` or `typeEnumerated` descriptor" | T42 (both slots, both types, attribute-wins and fallback rows, `typeSInt32` / text → `None`)            |
| `dock.rs` `reason_code` doc: "`None` for any other type (closed list: the default branch refuses)"                                                        | `_ => None` arm; T42 rows with `descriptorWithInt32:` and `descriptorWithString:` (test-defined shapes) |
| ADR 0018:12, `app.md:89` ("the `'why?'` reason is a logout, restart, shutdown or quit-all")                                                               | unchanged text; now backed by T42 on real descriptors                                                   |

| for the orchestrator                                                                                                                                  |
| ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| Task doc §11 (plan Doc fixes row 24): add QA row Q5 "logout with a Tunnel up → no Quit question, the Agent ends".                                     |
| `make security` exit 2 is only the known `gitleaks (commits)` hit on another branch (accepted in the orch log Decisions); not a finding of this diff. |
