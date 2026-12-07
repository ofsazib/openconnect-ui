# 046 — review, round 2

verdict: PASS
mode: normal
pass_sha: 057005d817be23ca33f51a8dfad278a47902492a

Full gate not run, by policy. Run level quick: `test-related` not run (spawn prompt). Scope is the diff: the new and changed tests, lint and types.

## 4.0 reuse check (app)

- reuse: no
- reason: HEAD changes crates/agent/src/platform/dock.rs since the report's head, not only the task's own log files (condition 3)
- retried: (none)

## Tests

- 4.1: `cargo fmt --all --check` and `cargo clippy -p ocui-core -p agent --all-targets --all-features -D warnings` are clean.
  - agent lib (`platform::dock`, `platform::macos`, `ui::tray::tests`, `keys::tests`, `settings_view::tests`): 78/78 pass, T42 `quit_reason_on_real_descriptors` among them.
  - agent `app_settings_worker` + `settings_flow` + `menu_flow`: 76/76 pass.
  - ocui-core `dock`, `settings::`, `settings_model::` + `app_settings_store`: 172/172 pass.
- 4.2: not run (run level quick).
- r1 F1 (needs permanent test): every row of its sibling table is a T42 row on a real `NSAppleEventDescriptor`. The rows cover the parameter and the attribute, each as typeType and as typeEnumerated, for all four system codes, plus no reason. T42 also adds `logo`/`zzzz`, the typeSInt32 and text default-branch rows, attribute-wins and refused-attribute fallback. The Test table rows have `source` = F1. The impl log's red check shows the attribute row failing on the old read. Class sweep present (F1 → rule → siblings: only `platform/dock.rs` parses Apple event fields; `reopen.rs` reads none).
- `make security`: exit 1, only `gitleaks (commits)`: the 2 known findings on `origin/task/034.05-*` (orch log Decisions). semgrep reports `No issues found`; cargo-audit, cargo-deny and osv are clean. `gitleaks git --log-opts=origin/dev..HEAD .` finds no leaks.
- Task doc §11 has the QA logout row (Q5); plan `## Fix Round 2` is consistent with the code.

## Findings

None.

## Probes (new or differing from the impl log)

| probe                                                                                                                                    | result                                                                                                                                                                                                                                                              |
| ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P-r2a Swift mirror of `quit_reason`/`reason_code` on real descriptors, attribute and parameter each: typeKeyword `'keyw'` holding `rlgo` | nil → User (default branch)                                                                                                                                                                                                                                         |
| P-r2b typeType with 2-byte data / empty data                                                                                             | `00006c72` / `0` → User (no crash)                                                                                                                                                                                                                                  |
| P-r2c typeEnumerated with 8-byte data                                                                                                    | `6f676c72` → User (no crash)                                                                                                                                                                                                                                        |
| P-r2d list `[rlgo]`                                                                                                                      | nil → User                                                                                                                                                                                                                                                          |
| P-r2e null descriptor                                                                                                                    | nil → User                                                                                                                                                                                                                                                          |
| P-r2f attribute null + parameter typeType `rlgo`                                                                                         | `rlgo` → System (refused attribute falls back)                                                                                                                                                                                                                      |
| `unsafe` in `platform/dock.rs` (G1 delta: 4 new blocks in `quit_reason`/`reason_code`, test helpers)                                     | Each has a SAFETY comment, makes one call, and returns `u32` (`DescType`/`OSType`, encoding `I`, checked by objc2 debug verification in T42). Descriptors are retained `Option<Retained<_>>` from +0 getters. Other blocks are unchanged since r1 (reviewed there). |
| G1 class siblings (`git grep paramDescriptorForKeyword\|attributeDescriptorForKeyword\|descriptorType` in crates)                        | only `platform/dock.rs`                                                                                                                                                                                                                                             |

## Non-blocking notes

- accept: a `'why?'` sent as any descriptor type other than typeType or typeEnumerated, for example typeKeyword, is read as a User quit. A logout with a Tunnel up would then show the Quit question. This fails toward asking, the guard's safe side, and QA Q5 checks the real logout. The SDK header (AERegistry.h:613) names no type.
- accept: a forged system reason in either slot still ends the Agent without asking (Known limit 11, unchanged).

## Commands run

| command                                                                                                                                                                                                                                                                                                                                                                                                                                     | exit                                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| `git fetch origin`                                                                                                                                                                                                                                                                                                                                                                                                                          | 0                                       |
| `git diff --stat origin/dev...HEAD`, `git diff 4163617 HEAD -- crates`                                                                                                                                                                                                                                                                                                                                                                      | 0                                       |
| `node scripts/test-evidence.mjs check --app app --task-doc …046-….md`                                                                                                                                                                                                                                                                                                                                                                       | 1 (reuse: no)                           |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-core -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p agent --lib -E '<dock/macos/tray/keys/settings_view tests>' && cargo nextest run -p agent --test app_settings_worker --test settings_flow --test menu_flow && cargo nextest run -p ocui-core -E 'test(dock) \| test(settings::) \| test(settings_model::)' --lib --test app_settings_store"` | 0                                       |
| `swiftc -O /tmp/rev046r2/probe.swift && ./probe` (P-r2a–f; deleted)                                                                                                                                                                                                                                                                                                                                                                         | 0                                       |
| `make security`                                                                                                                                                                                                                                                                                                                                                                                                                             | 1 (gitleaks commits only, other branch) |
| `gitleaks git --log-opts=origin/dev..HEAD .`                                                                                                                                                                                                                                                                                                                                                                                                | 0                                       |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                                                                                                                                                                                                              | 0                                       |
