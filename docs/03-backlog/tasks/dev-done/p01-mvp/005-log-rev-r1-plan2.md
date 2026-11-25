# 005 — review, round 1, plan re-check

verdict: FAIL
mode: plan
pass_sha: 8b7b80f

Scope: F1–F8 of `005-log-rev-r1-plan.md`, the plan's `## Plan fix` (8b7b80f), the orchestrator's
wording edits (4473eb3), and anything those changes broke. Every remaining finding is `[wording]`
(exact replacement given), so the orchestrator can apply them as edits.

## Re-check of round-1 findings

| finding                                  | result                                                                                                                                                                                                                                                                     |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 open G3 allow-list                    | fixed — hit ∈ {`$PREFIX/opt/homebrew/bin/openconnect`, `$PREFIX/usr/local/bin/openconnect`} by string equality, no further `PATH` search; realpath under `<brew real>/Cellar/openconnect/`; vpnc-script realpath under `<brew real>/`; G3 row, T18/T20/T22, matrix updated |
| F2 flood probe                           | fixed in design and tests (T8 `(head, more)` boundaries, T14 flood rows, T21 parity); 4095/4096/4097 cases agree across the version rule, T8, T14, T21 and the bash `wc -c` + `head -c 4096` form. The matrix row text is broken (R1)                                      |
| F3 T6(b)                                 | applied                                                                                                                                                                                                                                                                    |
| F4 KL1, KL3, §4c                         | applied in the task doc                                                                                                                                                                                                                                                    |
| F5 `&ProfileFields` in §2                | applied                                                                                                                                                                                                                                                                    |
| F6 §2 bullet, KL4–KL7                    | applied; §2 bullet left one stale clause (R2)                                                                                                                                                                                                                              |
| F7 AC8                                   | applied                                                                                                                                                                                                                                                                    |
| F8 §8 localized line                     | applied                                                                                                                                                                                                                                                                    |
| Prettier-broken rows (G3, self-review 7) | fixed: escaped `\|`, column counts match their tables                                                                                                                                                                                                                      |

F1 sibling shapes against the new rule:

| shape                                                                                     | result under the plan           |
| ----------------------------------------------------------------------------------------- | ------------------------------- |
| `~/bin/openconnect` + `~/etc/vpnc/vpnc-script` ahead of Homebrew                          | refused (T20)                   |
| `/opt/local/bin/openconnect` (MacPorts)                                                   | refused (T20)                   |
| relative `PATH` entry `bin`                                                               | refused (T20)                   |
| `/opt/homebrew/bin/openconnect` → symlink outside `Cellar/openconnect/`                   | refused (T20)                   |
| `PATH` entry `/opt/homebrew/bin/` (trailing slash → hit `/opt/homebrew/bin//openconnect`) | refused (fail-closed; see note) |
| `/usr/local/bin/openconnect` on Apple Silicon (Rosetta brew)                              | allowed, as intended            |

## Findings

### R1 — [wording] Threat & Probe Matrix flood row is split by raw newlines

`005-log-plan.md:191-193`: the `\n` in the flood row was written as real line breaks, so the row
spans three lines and the table breaks there (`prettier --check` on the file warns). Replace
lines 191–193 with the one line:

```text
| `--version` floods output (v9.21 + 1 MiB tail; 8 KiB with no newline; 4095/4096/4097-byte first line; stderr flood) | Helper: first 4096 bytes kept, rest drained; v9 + tail → `Ok`, no newline in the first 4096 bytes of a longer output → `VersionUnsupported`; install: same rule on the output file | T8, T14, T21 |
```

### R2 — [wording] Task §2 install bullet keeps a partial refusal list

The task doc's §2 install bullet still ends `…to the pinned paths (root:wheel 0755), refuse if
openconnect is missing or not v9.x; uninstall removes` — a shorter list than AC8's closed list.
Old: `refuse if openconnect is missing or not v9.x;` → new: `refuse (exit 2) in each case AC8
lists;`

## Notes (non-blocking)

- Accept: a `PATH` entry spelled differently (trailing slash, `//opt/homebrew/bin`,
  `/opt/homebrew/../homebrew/bin`) makes the string-equality check refuse a real Homebrew install
  with "is not a Homebrew install". Fail-closed; the message names the hit, so the fix is
  obvious. Guard.
- Accept: the install's 5 s timeout `kill -9`s the child only, not a grandchild it forked; the
  staged binary is the admin-trusted Homebrew build (G3 threat line), and stdout goes to a file
  so nothing blocks.

## Commands run

| command                                                                                  | exit   |
| ---------------------------------------------------------------------------------------- | ------ |
| `git pull --ff-only` / `git log --oneline -4` / `git diff af40804 HEAD` (task doc, plan) | 0      |
| `awk` pipe-count over the plan's tables; `sed -n 191,196p … \| cat -et`                  | 0      |
| `npx --no-install prettier --check 005-log-plan.md`                                      | 1 (R1) |
