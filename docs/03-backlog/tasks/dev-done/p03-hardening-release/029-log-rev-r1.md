# 029 — review round 1

verdict: PASS
mode: normal
pass_sha: c7d3e52
run: quick

Full gate not run, by policy; scoped to the diff. Run level quick: the reviewer runs no tests and
no `make` test or check target; the implementer's _Commands run_ rows (029-log-imp-r1.md) are the
test evidence. Not run: preflight, test-related: run level quick.

## 4.0 Reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## Tests

| item                                                                                                                                                                                  | result                                                                                                                                                                |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| new / changed tests (core 115, helper 37, agent 286 incl. helper_setup_flow, settings_view, platform::helper_install, install_script, bundle_check, password_prompt_flow, trust_flow) | not run (quick); evidence: impl log row at 6c426d7, exit 0, clean tree. HEAD c7d3e52 differs from 6c426d7 only in task docs and logs (`git diff --stat 6c426d7 HEAD`) |
| `release_check` 3 heavy tests                                                                                                                                                         | not run (quick); impl log: each passes alone at 5924d6a (test code equal to HEAD)                                                                                     |
| `make security`                                                                                                                                                                       | not run (quick); impl log: exit 0 at 6c426d7                                                                                                                          |
| 4.2 test-related                                                                                                                                                                      | not run: run level quick                                                                                                                                              |

Read: each Test table row's test exists and asserts its row. Checked: CF-install-argv
(`install_from_missing_to_connect`, argv compared to a hand-written text), UM-connect-entries-gated
(5 entries x 6 blocking states + 3 allowed states), AS-quoting-roundtrip (+ proptest),
PI-osascript-pin (real `/usr/bin/osascript` passes `check_pinned_path`), PI-real-quoting,
CF-fail-no-stderr, SV-helper-row-states. Every AC 1–7, §8 case, §8b shape and §13 line has a
`pass` row or a holding N/A.

## Findings

None blocking.

## Probes (new; the impl log has none of these)

| probe                                                                                                                                                                                                                                                                                                                          | result                                                                                                               |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------- |
| real `osascript -e 'do shell script "<as_literal(sh)>"'` (no admin, same quoting replicated in a probe, env PATH only) for app dirs: space, `'`, `"`, `\`, `\"`, `$(touch PWN)`, backtick, `;`, `é”“«»`, `x" & (do shell script "touch PWN") & "`, `'\''`, `\\"\`, `%s %n`, `!!`, `*?[`, `~root`, `a\nb` (literal backslash-n) | 17/17: bash `$0` == path byte for byte, `$1` == `501`; no PWN file                                                   |
| AppleScript curly quotes / chevrons inside a straight-quoted literal                                                                                                                                                                                                                                                           | literal (no string close): `“ ” « »` safe                                                                            |
| script stderr ending `(-128)` to spoof a cancel (`echo "cancel (-128)" >&2; exit 4`)                                                                                                                                                                                                                                           | osascript's last line ends `(4)` → map_outcome gives `Failed(4)`, not `Cancelled`                                    |
| script failure format (`exit 2`, stderr with `/Users/x`)                                                                                                                                                                                                                                                                       | `… (2)` / `… (3)`: trailing number = script exit; text not kept (G5 by construction)                                 |
| `helper-install.sh install --allowed-uid` (bash 3.2, non-root, --prefix, --dry-run): own uid / `0` / `4294967295` / `4294967294` (≠ own) / `0501` / `+501` / ` 501` / `501 ` / `501;id` / `0x10` / `-1` / `99999999999` / empty / `501\nx`                                                                                     | own uid exit 0; every other exit 2                                                                                   |
| `--allowed-uid` repeated; with `uninstall`                                                                                                                                                                                                                                                                                     | exit 2, exit 2                                                                                                       |
| `--helper-bin` valid_src_path: special-char dir (`A B'"$(touch PWN)`x`;é`) / relative / `/` / `..` / `.` / `//` / trailing `/` / tab / 0x7f                                                                                                                                                                                    | special-char path exit 0 and no PWN; every other exit 2                                                              |
| Quit while an op runs, runtime drop                                                                                                                                                                                                                                                                                            | `Controller` drop uses `runtime.shutdown_timeout` (controller.rs:1924): a blocking osascript task does not hang exit |
| Profile item gate `is_active                                                                                                                                                                                                                                                                                                   |                                                                                                                      | connect_allowed()` | `is_active` requires `busy()` (connected / connecting / disconnecting): an Exited / Idle Profile cannot bypass the gate |

Sibling table, G1 (what reaches the root run): quoting shapes above (17) | pass; AppleScript
delimiter look-alikes | pass; stderr cancel spoof | pass; uid shapes (14) | pass; script-side
source-path shapes (9) | pass.

## Notes (non-blocking)

- accept: README "so it works from a DMG-mounted or translocated app too" is reasoning, not a
  test (031's copy check reads the source by fd and checks no source owner; plausible). Left to
  the human QA run (§11).
- accept: app.md _Security_ "checked (owner, permissions, signature where it has one)": osascript
  gets owner/mode/ACL via `check_pinned_path`, no signature check; `/usr/bin` is on the sealed
  system volume. Same as the SSO launcher's precedent.
- accept: with health `Outdated { helper: None }` and link `Down` (old protocol), the status line
  reads `Helper not running` above `Update Helper…`; §4c names no status line for it.
- accept: `NotResponding` does not disable Connect (plan D4, approved at plan review) while §2
  reads "Connect items are disabled until the Helper is ok"; the link rules disable them when the
  link is down. Wording only, for a later doc pass.
- accept: CF-tray-and-settings-once overlaps the two senders with a Barrier but the controller
  drains one channel on one thread; one run is guaranteed by the single-threaded model (G3).

## Commands run

| command                                                                                                      | exit                                                                  |
| ------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------- |
| `git fetch origin`                                                                                           | 0                                                                     |
| `git diff --stat origin/dev...HEAD`, `git diff origin/dev...HEAD -- <files>`, `git diff --stat 6c426d7 HEAD` | 0                                                                     |
| `node scripts/test-evidence.mjs check --app app --task-doc <029 task doc>`                                   | 1 (reuse: no)                                                         |
| `python3 -I /tmp/rev029/q.py` (real osascript quoting probe, 17 shapes)                                      | 0                                                                     |
| `osascript -e …` (curly quotes, chevrons, stderr `(-128)` spoof, failure format)                             | as logged                                                             |
| `/bin/bash packaging/helper-install.sh install … --dry-run --prefix /tmp/rev029/pfx` (uid and path shapes)   | as logged                                                             |
| `node scripts/claims-scan.mjs`                                                                               | 0 (67 lines; non-task-doc lines each cleared in the impl log _Notes_) |
