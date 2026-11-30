# 029 — review round 1 (plan re-check)

verdict: PASS
mode: plan
pass_sha: 4ee24f6
round: 1 · run: quick · base: origin/dev · scope: F1 (plan fix 3bc338e, task doc §8 KL 10 in 4ee24f6), F2 (wording applied in 49bd9fd)

Full gate not run, by policy; plan mode re-check: only the _Plan fix_ section, the lines it changed and the
wording applied, against `029-log-rev-r1-plan.md` F1 and F2. 4.0 reuse check: N/A — plan mode, nothing built.

## Re-check

| finding                                        | result     | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ---------------------------------------------- | ---------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 — Connect siblings                          | fixed      | D4 now names one predicate `UiModel::connect_allowed()` behind the Profile-item view rule and `begin_prompt_connect` (plan :17, :55). Verified in code: `controller.rs:1108` `prompt_connect` → `begin_prompt_connect` (now gated; refusal → existing `on_start_refused`), `controller.rs:1350–1352` `TrustEffect::Connect` → `on_click(MenuId::Profile)` (view-checked, so covered). Siblings rows added for password prompt, trust flow, launch during `Checking` (KL 10), SSO (:197–201). Test rows: UM-connect-entries-gated (5 entries × 6 blocking states, red control rows `Ok` / `Checking` / `NotResponding`), CF-prompt-submit-while-remove, CF-trust-accept-while-missing (:156–158) |
| F1 — launch connect during `Checking`          | fixed      | plan KL 10 (:220) and task doc §8 item 10 (4ee24f6) state it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| F1 — doc fixes                                 | fixed      | two `ui_model` docstring rows with exact old → new (:232–233)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| F2 — §4c, AC 4, AC 6, §2, §8 KL 5–9, plan KL 7 | applied    | task doc §4c lists every new tray item, Settings status and button set; AC 6 says tray item + Settings note, no dialog; §8 items 5–9 match the plan's KL 3, 4, 6, 7 (corrected `/bin/sh` → `/bin/bash`), 9                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Anything the change broke                      | none found | 900-byte limit now the same on both sides (D7, G1, AS-control-refused 900/901); D4's `Checking` / `NotResponding` no-rule unchanged, so existing menu tests (health `Checking`) still hold; self-review rows 4–7 match the plan                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

## Findings

None.

## Non-blocking notes

- accept — the task doc's spec_refs front matter was reflowed to a multi-line list (49bd9fd); still a valid YAML list.

## Commands run

| command                                                                                                            | exit |
| ------------------------------------------------------------------------------------------------------------------ | ---- |
| `git pull --ff-only origin task/029-install-and-update-the-helper-from-the-app-with-an-admin-prompt`               | 0    |
| `git log --oneline -6`                                                                                             | 0    |
| `git show 3bc338e --stat`                                                                                          | 0    |
| `git diff 8a7e43b 4ee24f6 -- <plan> <task doc>`                                                                    | 0    |
| `grep -rn "TrustEffect::Connect\|PromptEffect::Connect\|fn prompt_connect\|begin_prompt_connect" crates/agent/src` | 0    |
