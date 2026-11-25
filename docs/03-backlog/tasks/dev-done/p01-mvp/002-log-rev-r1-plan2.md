# 002 — review round 1 (plan re-check)

verdict: FAIL
mode: plan
pass_sha: 8c61085476ee2e14cb55bdc4e43cd4e449c12426

run: quick · round 1 · plan re-check. Scope: F1, F2, F3 (the plan fix in d7f4542, from the plan's `## Plan fix` table) and F4 (wording applied in 65989ca and 8c61085). Reviewed: `git diff b809788..8c61085` of the plan, the task doc and `requirements.md`. Only finding: R1 `[wording]`. Every other scoped finding is closed.

## Re-check of earlier findings

| finding               | result          | evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------------------- | --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 socket dir group   | closed          | `dir_fix(euid, st_uid, st_gid, mode)` covers uid × gid × mode as a closed table. Under euid 0, gid ≠ 0 (including a new directory that inherits `daemon`) → `fchown(fd, 0, 0)`. The fchown runs before fchmod, so the clearing of setgid is undone by the 0755 chmod. A failure → `Io` (exit 1, nothing bound). `dir_fix_table` asserts both sides of every row. The root case is QA §11 `ls -ld` → `root wheel` (task doc §11 updated). AC3 is unchanged and now matches. |
| F2 `(uid_t)-1`        | closed, with R1 | The script accepts `1..=4294967294`, and `4294967295` has its own AC8 refusal row. The green boundary is 4294967294. `resolve_allowed_uid` refuses `u32::MAX` from both the flag and the console lookup, before any socket work. A unit row and a binary row (`allowed_uid_u32_max_exits_1_and_binds_nothing`) cover it. The task doc §8b Guard 4 text is updated.                                                                                                         |
| F3 cleanup after bind | closed          | `bind_removes_socket_when_chown_fails` uses euid stand-in 0 and allowed = own + 1 → EPERM. It asserts `Err`, `NotFound` at the path, and the exact message (path and kind only). One cleanup branch wraps chmod, lchown and stat. The old KL8 is dropped and the plan's Known limits are renumbered to match task doc §8 (1–12).                                                                                                                                           |
| F4 [wording]          | closed          | Task doc §2 (build in `make`, the `--socket` condition, effective-uid owner, the four options), AC4, AC7, §8 KL4–12, §8b Guard 2 and Guard 4, and §11 all carry the given text. Register NFR-SEC-002 row = given text. The plan's Doc fixes rows now point at the applied commits.                                                                                                                                                                                         |
| N3 (optional)         | done            | `uninstall_unlinks_a_symlink_to_dir_at_plist` row added.                                                                                                                                                                                                                                                                                                                                                                                                                   |

## Findings

### R1. [wording] `socket_owner`'s closed list no longer says what euid 0 gets for allowed uid 0 or `u32::MAX`

- File: `docs/03-backlog/tasks/p01-mvp/002-log-plan.md:90` (the `socket_owner` table). The F2 fix narrowed the euid-0 row to `1..=u32::MAX-1`. As a result `(0, 0)` and `(0, u32::MAX)` match no row and the table states no default (general.md _Guards_ rule 5; plan check item 2). Neither case is reachable as harmful: the installer refuses 0, and `resolve_allowed_uid` refuses `u32::MAX`. The table still needs a stated, refusing default, asserted in the existing `socket_owner_table` test.
- Fixed: in `002-log-plan.md`, after line 92 (the `≠ 0 | != euid` row), add the row:
  `| 0 | 0 or `u32::MAX`(unlisted) |`None`— no chown: uid 0 already owns the file;`u32::MAX`is refused earlier by`resolve_allowed_uid` |`
  At line 197 (`§8 allowed UID of a non-existent user`), replace `` `socket_owner_table` (unit: (0, 4294967294) → Some(4294967294)) `` with `` `socket_owner_table` (unit: (0, 4294967294) → Some(4294967294); (0, 0) → None; (0, u32::MAX) → None) ``.
- Class: the default branch of a closed decision table.

| shape                        | result in plan         |
| ---------------------------- | ---------------------- |
| (euid 0, allowed 1)          | Some(1), listed        |
| (euid 0, allowed 4294967294) | Some, listed           |
| (euid 0, allowed 0)          | unlisted               |
| (euid 0, allowed u32::MAX)   | unlisted (unreachable) |
| (euid 501, allowed 502)      | None, listed           |

## Non-blocking notes

- N5 (accept): the task doc §8b Guard 2 allow-list says "its mode is set to 0755" but not that its group is set to wheel when the effective uid is root. §2 and AC3 ("root:wheel 0755") already state the result, so the text is incomplete but not false. Optional: "(root under launchd; its mode is set to 0755)" → "(root under launchd; its mode is set to 0755 and, when root, its group to wheel)".

## Commands run

| command                                                                     | exit |
| --------------------------------------------------------------------------- | ---- |
| `git pull -q; git rev-parse HEAD; git status --short; git log --oneline -5` | 0    |
| `git diff b809788..8c61085 -- <plan, task doc, requirements.md>`            | 0    |
| `sed -n 84,102p 002-log-plan.md`                                            | 0    |
