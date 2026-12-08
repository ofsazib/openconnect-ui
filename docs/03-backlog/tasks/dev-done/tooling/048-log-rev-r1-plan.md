# 048 — review round 1 (plan)

verdict: FAIL
mode: plan
pass_sha: 4ac1802941291fef47be209c3536f4475830d496

Plan review: no code, tests, probes or make targets (reviewer-rare _Plan review_). The full gate
was not run, by policy. The implementer's Homebrew facts were checked by reading the installed
Homebrew source (7.0.19-103, `/opt/homebrew/Library/Homebrew`), read-only.

## Clarifications C1–C8: do the facts hold, and who rules

| #   | Facts hold?                      | Evidence (Homebrew 7.0.19 source unless noted)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Ruling: orchestrator (stated fix) or human                                                                                                                                                                                                                                                                                                                                                                            |
| --- | -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| C1  | Yes                              | `rubocops/cask/install_steps.rb:24` LEGACY_FLIGHT_MSG; `rubocops/shared/install_steps_helper.rb:76` ALLOWED_STEP_ARGUMENT_NODE_TYPES (literals only, so `Process.uid.to_s` is a `send` and is refused); `install_steps.rb:1449-1480` tokens: `{{user}}` = `ENV.fetch("USER")`, no uid token. Also note: `packaging/helper-install.sh:262-268` already takes `SUDO_UID` itself when `--allowed-uid` is absent (the plan doesn't mention this; its explicit `--allowed-uid "$SUDO_UID"` under `env -i` is still correct, because `env -i` would strip `SUDO_UID`).                                          | **Human.** The ruling lifts an explicit §3 Out of Scope line on a root script, in a `security_sensitive` task, and adds a new trust source (`SUDO_UID`). The design is sound (sudo sets `SUDO_UID` itself, even under `-E`; `valid_uid` refuses 0), and it is the only option the DSL allows (`{{user}}` comes from an env value the user controls). Recommend approving, but a human has to accept the scope change. |
| C2  | Yes                              | `system_command.rb:382` `["/usr/bin/sudo", …, "-E", *env_args, "--"]`; repo `packaging/app-helper-install.sh:1` is `#!/bin/bash` and execs without `env -i`; `app-helper-uninstall.sh:1,26` has both (task 034).                                                                                                                                                                                                                                                                                                                                                                                          | **Human, together with C1** (it also touches `install.sh`). The hardening is needed even by the task as written: §2 already makes the cask run `install.sh` as root under `sudo -E`, so leaving it out would be a security defect. Approve as part of C1.                                                                                                                                                             |
| C3  | Yes                              | `CASK_ALLOWED_STEP_METHODS` (install_steps_helper.rb:68-70) has no `warn`; `install_steps.rb:1299-1304` writes `stdout_path` only when `result.success?`; `cask.rb:59-60` `temp` = `Dir.mktmpdir` per Cask object. The privileged step runs in the parent, which re-evaluates its guards there (`cask/artifact/install_steps.rb:109-143`). The marker guards are separate guard ids, checked lazily when their step runs (`guard_matches?` :1260), so they see the marker the parent wrote.                                                                                                               | **Orchestrator.** This only changes the mechanism: both lines stay word for word. One side effect to note: install.sh's **stdout** now goes to the marker file and the user doesn't see it (stderr still prints). Add this as known limit K8 (note N2).                                                                                                                                                               |
| C4  | Yes                              | `brew.sh:193-228` `check-run-command-as-root` (except containers, `as-console-user`/`as-brew-user`, `setup-sandbox`, `services`, `--prefix`).                                                                                                                                                                                                                                                                                                                                                                                                                                                             | **Orchestrator.** AC 5's purpose (no Helper that allows uid 0) is kept by construction, with T7 as the test. The "skipped, message" wording can't be built. The text replacement needs to be exact for each site (F3).                                                                                                                                                                                                |
| C5  | Yes, and it is a new restriction | `cask/installer.rb:393-402` `check_requirements` refuses any artifact where `requires_sudo?` is true when sudo is unavailable. `utils/sudo.sh` sets NO_SUDO for "not in the sudoers file / not allowed". `requires_sudo?` is true for install steps (`cask/artifact/install_steps.rb:24-27`) but **not** for the `uninstall` artifact (`abstract_artifact.rb:57`). So today a non-admin can `brew install` the cask, and after 048 they can't. A non-interactive (no TTY) admin still passes the check (`sudo -n -k -l` "password required" isn't in the NO_SUDO list), so AC 4's install fallback holds. | **Human.** This is a regression in the distribution path A2 promises (the tap cask). Today a non-admin can install, and later type an admin's name and password into the app's macOS prompt; sudo can't do that. `run`'s `sudo:` takes only a Boolean (`install_steps.rb:703`), so there is no "if available" option. Someone has to accept K1, and the spec (A7 row, line 34) should state it.                       |
| C6  | Yes                              | The `uninstall script:` defaults to `must_succeed: true` (`abstract_uninstall.rb:653`). `start_upgrade` → `uninstall_artifacts` runs `script` on upgrade (`installer.rb:741-751`; only `signal` is skipped on upgrade, `abstract_uninstall.rb:41,74-77`). A failure is rescued and the upgrade is rolled back (`cask/upgrade.rb:527+`).                                                                                                                                                                                                                                                                   | **Human.** It narrows an AC (AC 4: "install/upgrade" becomes install only), and the alternative (`must_succeed: false` on the uninstall script) is behind another §3 line ("uninstall … unchanged"). It also breaks the plan's own K5 and task §8 "background autoupdate gets the fallback" (F2).                                                                                                                     |
| C7  | Yes                              | The repo's `scripts/release/install-test.sh:3` says sudo is passwordless on the runner, and line 100 already runs `sudo install.sh`. `helper-install.sh:375-376` fails on a non-directory `$LOG_DIR` ("nothing changed there") after only `ensure_dir` on existing system dirs.                                                                                                                                                                                                                                                                                                                           | **Orchestrator.** This changes how the test is done, not what it checks: §13 "Error paths" is still exercised for real. Only the wording of §9b changes (D8). The "sudo refused" path itself is covered only by hand check H3.                                                                                                                                                                                        |
| C8  | Not verified (plausible)         | Not checkable from source. SIGINT reaches the whole foreground group, and Ruby raises `Interrupt` → rollback in `upgrade.rb` rescue.                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | **Orchestrator.** This is a QA-note change, and the plan records the Ctrl-C behaviour as observed in H3 instead of asserting it.                                                                                                                                                                                                                                                                                      |

Summary: the orchestrator can apply C3, C4, C7 and C8 from the doc. C1+C2 (one decision), C5 and C6
need a human.

## Findings (most severe first)

### F1 — G1's invariant and allow-list claim more than any check enforces; root-capable cask stanzas are missing from Siblings (checklist 1, 6)

- Where: plan _Guards_ G1 ("The cask runs as root exactly one program …"; allow-list "`sudo: true`
  appears in exactly two places"), _Siblings_, Self-review item 6 (marked pass).
- What's wrong: T1 and T2 extract and compare only the `postflight_steps … end` block. The
  goldens are regenerated from the template (Step 4), so they catch nothing a template edit adds.
  Other cask stanzas that run a command as root are not listed as siblings, and no test covers them.
  An added `preflight_steps`/`uninstall_preflight_steps` `run …, sudo: true`, an
  `installer script: { sudo: true }` or a `pkg` would pass T1, T2 and the goldens.
- Fixed looks like: either (a) a parsed check that covers the whole cask, for example in the
  existing `brew style`/`audit` scratch-tap step, `brew info --cask --json=v2` on the rendered
  cask, asserting that the sudo-bearing artifacts are exactly {postflight `run` of
  `…/helper/install.sh`, uninstall `script` `…/helper/uninstall.sh`}, with a red row; or (b)
  narrow G1's invariant and allow-list to "the postflight block" and add a known limit naming
  the other stanzas, which the template doesn't use today. Add a Siblings row either way.
- Class: allow-list scoped to one block while the claim covers the whole artifact.

| shape                                                                        | result                                                       |
| ---------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `preflight_steps do run "/x", sudo: true end` added                          | not caught (T1 extracts postflight only; golden regenerated) |
| `uninstall_preflight_steps` / `uninstall_postflight_steps` with a sudo `run` | not caught                                                   |
| `installer script: { executable: "…", sudo: true }`                          | not caught                                                   |
| `pkg "x.pkg"` (always sudo)                                                  | not caught                                                   |
| `uninstall early_script: { sudo: true }`                                     | not caught                                                   |
| second sudo `run` inside postflight                                          | caught (T2)                                                  |

### F2 — [wording] The C6/C5 rulings have no doc-fix rows; K5 contradicts K2 (checklist 5, 7, 9)

The code is unaffected, but these sites stay false after the rulings. Replacements (exact; they apply if a human
accepts C5/C6 as recommended):

- Plan K5: "Homebrew background autoupdate (no TTY) gets the fallback (task doc §8)." →
  "A `brew upgrade` with no TTY (Homebrew background autoupdate without `SUDO_ASKPASS`) fails at the
  old cask's `uninstall script:` and Homebrew rolls the upgrade back (K2; read in source, not run)."
- Task doc §8 "Known limits: the Tunnel up before an upgrade drops; Homebrew background
  autoupdate gets the fallback." → "Known limits: the Tunnel up before an upgrade drops; a
  `brew upgrade` with no TTY fails at the old cask's uninstall step and is rolled back; a user
  without sudo rights can't `brew install` the cask (zip install still works)."
- Task doc §2 "On failure or no password (non-interactive `brew upgrade`, sudo refused), the cask
  prints one line:" → "On failure or no password (non-interactive `brew install`, sudo refused or
  three wrong passwords), the cask prints one line:"
- Task doc AC 4 "(NFR-PKG-001) Sudo refused / non-interactive → install/upgrade exits 0, prints
  the fallback line, the app prompts at next launch (existing path)." → "(NFR-PKG-001) Sudo
  refused / non-interactive `brew install`, or install.sh exits non-zero → install exits 0, prints
  the fallback line, the app prompts at next launch (existing path)."
- Task doc §4c "OS states: non-interactive shell (no TTY) → sudo fails → fallback." → "OS states:
  non-interactive shell (no TTY) → sudo fails → fallback on `brew install`; `brew upgrade` stops
  at the old cask's uninstall step (K2)."
- Interface spec `docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md:129`
  (A7 row), after "(zip/DMG installs, cask step skipped or failed)": add "; the cask needs sudo
  rights to install". This one is human-only (locked spec): include it in the C5 decision.

### F3 — [wording] D2 gives one replacement sentence for three sites with different shapes (checklist 7)

Exact text for each site:

- §2 sub-bullet "If brew runs as root (uid 0), the step is skipped with a message (the Helper's
  allowed uid must be the real user)." → "Homebrew refuses to run as root; if `SUDO_UID` is 0,
  helper-install.sh refuses it (exit 2), no Helper is installed and the fallback line prints."
- AC 5 "brew run as root → step skipped, message printed, no Helper installed with uid 0." →
  "`SUDO_UID` of 0 (or not a decimal uid) → install.sh exits 2, fallback line printed, no Helper
  installed (Homebrew itself refuses to run as root)."
- §13 Refusals "…; Given brew as root, Then the step is skipped." → "…; Given `SUDO_UID` 0 or a
  non-uid, Then install.sh exits 2 and nothing is installed."

## Checklist

| item                      | result                                                                                                                                                                   |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1 Threat model / refusals | G2 ok; G1 claim too broad (F1)                                                                                                                                           |
| 2 Kinds                   | ok — `$#` {0,1,other}; `SUDO_UID` {unset, empty, valid, invalid}; non-root caller with a spoofed `SUDO_UID` (T7 control)                                                 |
| 3 Locks                   | N/A — no lock                                                                                                                                                            |
| 4 AC → test rows          | ok — AC1 T1/T1b, AC2 T13+H1, AC3 T15+H2, AC4 T14+H3, AC5 T7 (+N/A T12), AC6 existing; §8 H4/T15; §8b T1–T9; §9b goldens flow to local-cask/tap tests via `make test` row |
| 5 Known limits            | F2 (K5 false; §8 lacks K1/K2)                                                                                                                                            |
| 6 Siblings                | F1                                                                                                                                                                       |
| 7 Doc fixes               | F2, F3                                                                                                                                                                   |
| 8 Outbound order          | N/A — no outbound call or job                                                                                                                                            |
| 9 Stale text              | K5 (F2)                                                                                                                                                                  |

Self-review rows marked pass that fail: 1 and 6 (F1), 5 and 7 (F2, F3).

## Notes (non-blocking)

- N1 accept: helper-install.sh already has a `SUDO_UID` branch (lines 262-268). The plan's explicit
  `--allowed-uid "$SUDO_UID"` is right under `env -i`. Say this in the D5 header so it is clear
  which check applies.
- N2 accept: install.sh's stdout is captured into the marker file and the user doesn't see it
  (stderr still prints). Add it as K8.
- N3 accept: `HOMEBREW_SUDO_THROUGH_SUDO_USER` and `as-console-user` were read in source, not run (K3); sudo sets
  `SUDO_UID` itself, so the brew-running user is the one allowed.

## Commands run

| command                                                                                                                                                                     | exit |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| git fetch origin                                                                                                                                                            | 0    |
| git rev-parse HEAD; git log --oneline origin/dev..HEAD; git diff --stat origin/dev...HEAD                                                                                   | 0    |
| grep/sed over /opt/homebrew/Library/Homebrew (install_steps.rb, cask/_, rubocops/_, system_command.rb, brew.sh, utils/sudo.sh)                                              | 0    |
| grep/sed over packaging/helper-install.sh, app-helper-install.sh, app-helper-uninstall.sh, homebrew/openconnect-ui.rb.in, scripts/release/install-test.sh (fact check only) | 0    |
