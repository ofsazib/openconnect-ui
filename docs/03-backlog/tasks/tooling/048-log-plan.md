# 048 — development plan

task: 048 · round 1 · risk: high · run: quick · plan review: yes

## Clarifications requested (ruling needed before the build)

Research on the installed Homebrew (7.0.19, `/opt/homebrew/Library/Homebrew`) showed that the
task doc's design can't be built as written. Each row is a deviation the plan builds on; the
`ruling` column holds the plan's recommendation. A ruling that differs changes the rows named.

| # | Fact (source) | Task doc text it breaks | Recommended ruling | Rows it changes |
| --- | --- | --- | --- | --- |
| C1 | A legacy `postflight do … end` block fails `brew style` (`Cask/InstallSteps`: "Casks must use `postflight_steps` instead of `postflight`"; checked on a scratch copy, and task 034 impl log r1). Inside `postflight_steps`, `brew style` accepts only literal step arguments (`ALLOWED_STEP_ARGUMENT_NODE_TYPES`: str, dstr of template tokens, array, hash, int, sym, nil): `args: [Process.uid.to_s]` fails it (checked). The template tokens (`install_steps.rb` `expand_template_tokens`) have no uid, only `{{user}}` (= `ENV["USER"]`, a name). So the cask can't pass "the uid of the user running brew" as an argument. | §2 "runs `install.sh <uid>` … where `<uid>` is the uid of the user running `brew`"; AC 1 "exactly one argument, a decimal uid ≠ 0"; §4c "Its only argument is a decimal uid"; §8b "more than one argument" | The cask runs `install.sh` with **no argument**; `install.sh` gains a no-argument mode that takes the uid from `SUDO_UID` (set by sudo to the invoking user's real uid) and passes it as `--allowed-uid`; `helper-install.sh`'s existing `valid_uid` (1..4294967294, refuses 0) checks it. One-argument mode (the Agent) is unchanged. This edits `install.sh`, which §3 lists out of scope ("Changes to install.sh / helper-install.sh checks"): the ruling lifts that line for `install.sh` only; `helper-install.sh` stays unchanged. | G1, G2, T1–T9, Doc fixes D1–D6 |
| C2 | Homebrew runs a sudo step as `/usr/bin/sudo -E -- <script>` (`system_command.rb` `command`), so root gets the caller's environment. `install.sh` was written for the Agent (`/bin/bash <file>`, environment `PATH` only): its shebang is `#!/bin/bash` (no `-p`) and it execs `helper-install.sh` without `env -i`. `uninstall.sh` got both in task 034 fix round 2 for this exact reason (lesson `root-script-path-lookup`). | §3 "Changes to install.sh … out of scope" | Same edit as C1: `install.sh` takes `uninstall.sh`'s two hardenings (`#!/bin/bash -p`; exec under `/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin`) in both modes. | G2, T5, T6 |
| C3 | The cask DSL can't branch on a step's result and refuses `warn` in casks (`brew style`: "Steps blocks may only contain install step DSL calls", checked). A `run` step's `stdout_path` file is written only when the command exits 0 (`install_steps.rb` `run_serialised_command`: `return unless result.success?`), and `{{temp}}` is a fresh `mktmpdir` per cask operation (`cask.rb` `temp`). | §2 "On failure … the cask prints one line …"; "On success: …" | The sudo step writes its stdout to `{{temp}}/ocui-helper-installed`; two `/bin/echo` steps guarded by `if_path_exists` / `unless_path_exists` on that file print exactly one of the two lines, word for word, on stdout (no `Warning:` prefix). `brew style` passes on this shape (checked on a scratch copy). | G1, T1, T10, T11 |
| C4 | Homebrew itself refuses to run as root on macOS (`brew.sh` `check-run-command-as-root`: "Running Homebrew as root is extremely dangerous and no longer supported"; exceptions are containers and `as-console-user` / `as-brew-user`, which run as the user). A cask step can't read the uid, so it can't print a "skipped" message. | §2 "If brew runs as root (uid 0), the step is skipped with a message"; AC 5; §13 "Given brew as root, Then the step is skipped" | By construction: brew refuses root before any cask code runs; if `SUDO_UID` is 0 anyway (root running `sudo`), `helper-install.sh` refuses `--allowed-uid 0` (exit 2), nothing is installed and the fallback line prints. No separate "skipped" line. | T7, T12, D7 |
| C5 | A `run` step's `sudo:` is Boolean only. A cask with a `sudo: true` step is refused up front when sudo is unavailable (`HOMEBREW_NO_SUDO`, or the user is not in sudoers: `installer.rb` `check_requirements`, "postflight_steps artifact requires sudo"). | §8 / AC 4 (fallback covers "sudo refused") | Known limit: a non-admin account (no sudo) can no longer `brew install` the cask; it can still install from the zip (README _By hand_). An admin typing a wrong or empty password 3 times → sudo exits 1 → fallback. | Known limits K1, D7 |
| C6 | The old cask's `uninstall script:` (task 034, unchanged here) is `sudo: true` with Homebrew's default `must_succeed: true`. In a non-interactive `brew upgrade`, that step fails before this task's postflight runs. | AC 4 "Sudo refused / non-interactive → install/upgrade exits 0" | AC 4 holds for `brew install`; for `brew upgrade` the existing uninstall step decides (out of scope: §3 "uninstall … unchanged"). Known limit K2. | K2, D7 |
| C7 | GitHub macOS runners have passwordless sudo, so in `release-install-test` the postflight **installs** the Helper; it never reaches the fallback non-interactively. | §9b "must pass … in a non-interactive CI run (fallback path)" | `install-test.sh` asserts the cask-installed Helper (line, job, `--ping-helper`, version) and forces the fallback with a planted file at `/Library/Logs/<id>` (`helper-install.sh` `do_install` fails "not a directory; nothing changed there", exit 1, before any change). | T13, T14, D8 |
| C8 | Ctrl-C at the sudo prompt sends SIGINT to the whole foreground process group, brew included; Homebrew then aborts (and rolls back) the operation rather than continuing. Not verified on a Mac. | §11 QA note 3 "Ctrl-C at the sudo prompt: upgrade completes, fallback line" | QA note 3 becomes "press Return at the password prompt three times (sudo exits 1)"; Ctrl-C is recorded by the hand check as observed. | T15, D8 |

## Architecture & Design

No Rust code changes. Three files change behaviour; no thread, no IPC message, no OS-neutral
core change.

- **`packaging/homebrew/openconnect-ui.rb.in`** (`postflight_steps`, runs in Homebrew's process
  and its sandbox child; the sudo step runs in the parent, Homebrew's privileged broker):

  ```ruby
  postflight_steps do
    run "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "{{appdir}}/OpenConnect UI.app"]
    if_path_exists "{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh" do
      run "{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh",
          sudo:         true,
          must_succeed: false,
          stdout_path:  "{{temp}}/ocui-helper-installed"
    end
    if_path_exists "{{temp}}/ocui-helper-installed" do
      run "/bin/echo", args: ["OpenConnect UI: Helper installed."], print_stdout: true
    end
    unless_path_exists "{{temp}}/ocui-helper-installed" do
      run "/bin/echo",
          args:         ["OpenConnect UI: Helper not installed; " \
                         "the app will ask for your administrator password at next launch."],
          print_stdout: true
    end
  end
  ```

  No placeholder inside the block (render-cask's closed `PLACEHOLDERS` list doesn't reach it), so
  the rendered block is the template's text byte for byte.
- **`packaging/app-helper-install.sh`** (bundled as `Contents/Resources/helper/install.sh`):
  - shebang `#!/bin/bash -p`;
  - argument count, closed: `1` → uid = `$1` (Agent, unchanged); `0` → uid = `$SUDO_UID`, refused
    (exit 2, `install-helper: no argument and no SUDO_UID`) when unset or empty; any other count →
    exit 2 (usage line updated to `install.sh [<uid>]`);
  - exec `helper-install.sh` under `/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin`, argv
    unchanged (`--allowed-uid <uid>`, `--app-path` rule unchanged).
  - `helper-install.sh` is unchanged: it validates `--allowed-uid` (`valid_uid`), and refuses a
    non-root caller whose uid differs, or any non-root run without `--prefix` / `--dry-run`.
- **`scripts/release/install-test.sh`**: CI checks of the cask's Helper install (T13, T14).
- Docs: README, `docs/release.md`, `app.md`, ADR 0013 note, task-doc text (Doc fixes).

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list | Default branch |
| --- | --- | --- | --- | --- | --- |
| G1 cask privileged command | By construction: the postflight block is literal template text with no placeholder; render-cask refuses an unknown placeholder (exit 2). Checked by the whole-file golden equality (`cask-sonoma.rb`, `cask-sonoma-sequoia.rb`) and an exact-equality test of the extracted `postflight_steps … end` block; CI `brew style` / `brew audit --cask --strict` parse it with Homebrew's own RuboCop. | The cask runs as root exactly one program, the bundle's `install.sh`, with no argument; no environment value enters a step. | Protects against a template edit that adds a root command or argument. Not covered: a user editing their local tap (they already have sudo; §8b). | `sudo: true` appears in exactly two places: postflight's `run "{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh"` (no `args:`, no `env:`) and the existing `uninstall script:`. | Any other byte → golden mismatch → test fails (T2: a test-defined template with a second `sudo: true` step renders a cask the test refuses). |
| G2 `install.sh` argument and uid source | A `case $#` over a closed list; `SUDO_UID` read only in the 0 branch; the uid's value checked by `helper-install.sh valid_uid` (existing). | The Helper's allowed uid is the Agent's argument or, under the cask, the uid sudo recorded for its caller; never 0. | Protects against a uid of 0 or a non-uid reaching the plist, and against the caller's environment steering root's bash (`BASH_ENV`, `SHELLOPTS`, exported functions, `PATH`). Not covered: a caller who can already run `sudo` (they are root by then). | `$#` ∈ {0, 1}; uid passes `valid_uid` (`^[1-9][0-9]{0,9}$`, ≤ 4294967294). | `*)` branch → exit 2 usage, nothing run (T4); 0 args without `SUDO_UID` → exit 2 (T3). |

## Test Table

`status` is `planned` until the build. Red = the assertion that fails on today's code.

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| AC 1 / §13 Desktop 1 / §8b allow-list / G1 | T1 `release-cask.test.mjs` `postflight runs only the bundle's install.sh as root, then one of the two lines` | extract the lines from `  postflight_steps do` to the next line equal to `  end`; assert `===` the literal block in _Architecture_ (red: today's block has only the xattr line) | planned |
| §8b "fails on any other `sudo: true` command" / G1 default | T2 same file, `a second sudo step in postflight is refused` | a test-defined template (the real one with `run "/usr/bin/ocui-test-tool", sudo: true` added inside the block) renders, and the block-equality check of T1 (shared function) returns `false`; real template returns `true` | planned |
| AC 1 (goldens) | T1b existing golden tests, fixtures regenerated | `cask-sonoma.rb` and `cask-sonoma-sequoia.rb` hold the new block; both re-checked with `brew style` and `brew audit --cask --strict` in a scratch local tap (034's method), output in the impl log | planned |
| AC 1 / C1 / G2 | T3 `install_script.rs` `install_wrapper_without_argument_takes_sudo_uid` | `FakeApp`: `install.sh` no args, env `PATH` + `SUDO_UID=501` → exit 0, recorded argv `==` `expected_argv("install.sh")` (`--allowed-uid 501`, `--app-path <app>`); without `SUDO_UID`, and with `SUDO_UID=` → exit 2, `recorded() == None`, stderr `no argument and no SUDO_UID` (red: today no-arg → exit 2 for all three) | planned |
| §8b "more than one argument" / G2 default | T4 existing `wrappers_forward_exact_arguments` rows | `install.sh 501 x` → exit 2, nothing recorded; the `install.sh` no-args row moves to T3 (now runs with `SUDO_UID`) | planned |
| C2 / G2 | T5 `install_wrapper_as_a_program_ignores_shell_startup_variables` (mirror of the uninstall test) | run as a program (`exec_env`), env `PATH`, `SUDO_UID=501`, `BASH_ENV`, `SHELLOPTS=xtrace`, `BASH_FUNC_cd%%` → exit 0, marker absent, no `+` line; `/bin/bash <script>` with `501` reads `BASH_ENV` (stated limit, as uninstall) (red: today's `#!/bin/bash` runs the marker) | planned |
| C2 / G2 | T6 `install_wrapper_clears_the_environment` | both modes, planted `launchctl` first on `PATH`, `OCUI_TEST_VAR`, `BASH_ENV`, `HOME` → env.log names ⊆ {`PATH`,`PWD`,`SHLVL`,`_`,`OLDPWD`}, `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, launchctl `/bin/launchctl` (red: today `OCUI_TEST_VAR` reaches it); `wrappers_run_no_program_from_the_callers_path` gains `("install.sh", [], true)` with `SUDO_UID=501` | planned |
| AC 5 / §8b "uid 0, a non-decimal uid" / C4 | T7 `install_wrapper_sudo_uid_refusals` (real `helper-install.sh` copied into the `FakeApp`) | `SUDO_UID` ∈ {`0`, `abc`, `-1`, `0501`, `+501`, `501 502`, `4294967295`, `99999999999`} → exit 2, stderr names `--allowed-uid`, no file written under the temp app; control: the caller's own uid → passes the uid check and stops at the non-root refusal (`a run as another user without --prefix or --dry-run`) | planned |
| §2 App side ("cask-installed Helper accepted without a prompt") | T8 `install_wrapper_modes_record_the_same_app` | argv of no-arg + `SUDO_UID=501` `==` argv of `install.sh 501` (same `--app-path`, so the same `installed-by.toml`); with existing `start_check_with_a_current_helper` (a current Helper → no `Install Helper…` item) and `self_check_tests` (record of an existing app → no removal) the cask-installed Helper is the Agent-installed one | planned |
| §8b "script path outside …/Contents/Resources/helper/" | T9 existing `wrappers_refuse_outside_an_app` gains the no-arg row (`SUDO_UID=501`) | exit 2, `not inside an app` | planned |
| AC 4 / §13 Error paths (install.sh non-zero → fallback, install succeeds) | T10 CI `install-test.sh` "fallback" (T14) + hand check H3 | see T14 | planned |
| §2 success line | T11 CI `install-test.sh` "Helper installed line" (T13) | see T13 | planned |
| AC 5 / §13 "brew as root → skipped" | T12 `N/A — Homebrew refuses root before any cask code (C4)`; the uid-0 value is T7 | — | planned |
| AC 2 / §13 state "not installed → install → Helper present" / §9b | T13 `install-test.sh` after `brew install` (tee'd to a log): line `OpenConnect UI: Helper installed.` present, fallback line absent; `/Library/LaunchDaemons/<id>.helper.plist` exists; `sudo launchctl print system/<id>.helper` exit 0; `"$AGENT" --ping-helper` exit 0 and prints `helper <CFBundleShortVersionString>` — all before `open "$APP"` | CI dry run (`dry-install-test`) | planned |
| AC 4 / §13 "sudo refused → fallback line, exit 0" / §9b / C7 | T14 `install-test.sh` after the uninstall checks: `sudo rm -rf /Library/Logs/<id>; sudo touch /Library/Logs/<id>`; `brew install` exit 0; log holds the fallback line, not the success line; no Helper plist; then `sudo rm -f /Library/Logs/<id>` | CI dry run | planned |
| §13 state "Helper present (old) → upgrade → present (new)" / §8 "old Helper still present" | T15 `install-test.sh`: the existing setup step `sudo install.sh $(id -u)` over the cask-installed Helper → exit 0, ping answers (idempotent); `brew reinstall --cask` (uninstall then postflight, Homebrew's upgrade order) → success line, ping answers; real `brew upgrade` across versions → hand check H2 | CI dry run + H2 | planned |
| AC 6 `brew uninstall --cask` unchanged | existing AC 7 checks of `install-test.sh` | unchanged checks pass after T13's install | planned |
| §8 `--appdir=~/Applications` | H4 hand check | `brew install --cask --appdir=~/Applications …` → success line; `installed-by.toml` records `~/Applications/OpenConnect UI.app` (expanded) | planned |
| AC 2, AC 3, AC 4 on a Mac / §13 Desktop 4 | H1 install with password, H2 upgrade, H3 three empty passwords (+ Ctrl-C observed, C8) — QA notes; output pasted in the PR | human | planned |
| §13 Races | `N/A — Homebrew runs uninstall, app move and postflight in sequence; the marker lives in a per-operation mktmpdir` | — | N/A |
| §13 Secrets | `N/A — no secret passes; the password goes to sudo only; the cask step has no env:` | — | N/A |
| `make test` scope | `release-*.test.mjs`, `install_script.rs` wrapper tests | `make test` writing run at the last code commit | planned |

## Threat & Probe Matrix

| # | Probe | Expected | Test |
| --- | --- | --- | --- |
| P1 | Template edit adds another root command or an `args:` / `env:` to the sudo step | golden and block equality fail | T1, T2 |
| P2 | `SUDO_UID` unset, empty, `0`, signed, leading zero, two words, overflow | exit 2, nothing written | T3, T7 |
| P3 | Caller env: `BASH_ENV`, `SHELLOPTS`, `BASH_FUNC_*`, planted `PATH` program, `CDPATH` | none runs or reaches helper-install.sh | T5, T6 |
| P4 | `install.sh` copied out of the bundle, run with no args | exit 2 `not inside an app` | T9 |
| P5 | Two arguments; one argument with `SUDO_UID` set (Agent path must ignore it) | exit 2; argument wins (`--allowed-uid` = `$1`) | T4, T3 (extra row: `install.sh 501` with `SUDO_UID=777` → `--allowed-uid 501`) |
| P6 | install.sh fails (path in the way) under the cask | brew exit 0, fallback line only | T14 |
| P7 | Stale success marker from an earlier run | impossible: `{{temp}}` is `Dir.mktmpdir` per operation; an upgrade shares the old cask's temp, whose uninstall writes no marker | Known limit K4 (Homebrew behaviour, read in source) |
| P8 | Non-admin user / `HOMEBREW_NO_SUDO` | Homebrew refuses the cask install (C5) | K1 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| Agent `Install Helper…` / `Update Helper…` (`do shell script "/bin/bash '<install.sh>' '<uid>'"`) | runs the same `install.sh` as root | yes: one-arg mode unchanged | existing `wrappers_forward_exact_arguments`, `helper_install_tests.rs`, T8 |
| `make helper-install` (`sudo bash packaging/helper-install.sh …`) | installs the Helper | not touched (calls helper-install.sh directly) | N/A |
| Cask `uninstall script:` (`uninstall.sh`, sudo) | removes the Helper before the upgrade's postflight | unchanged | existing AC 7 checks |
| `HOMEBREW_SUDO_THROUGH_SUDO_USER` (brew wraps as `sudo -u $SUDO_USER … /usr/bin/sudo`) | inner sudo sets `SUDO_UID` to that user | yes, by sudo | K3 (not run) |
| `brew as-console-user` / `as-brew-user` (root MDM) | brew runs as the user | yes, sudo records that user | K3 (not run) |

## Outbound order

N/A — no outbound call or job; the cask's steps are local commands run by Homebrew in order.

## Known limits

- K1 A user without sudo rights (or with `HOMEBREW_NO_SUDO`) can't `brew install` the cask:
  Homebrew refuses a cask with a `sudo: true` step before installing. Zip install still works.
- K2 A non-interactive `brew upgrade` stops at the old cask's `uninstall script:` (sudo,
  must succeed; task 034) before this postflight runs; the fallback line covers `brew install`.
- K3 `HOMEBREW_SUDO_THROUGH_SUDO_USER` and `as-console-user` are read in source, not run.
- K4 The success line depends on Homebrew writing `stdout_path` only on exit 0 and on
  `{{temp}}` being fresh per operation (Homebrew 7.0.19 source); a Homebrew change there is caught
  by T13/T14 in the next release dry run.
- K5 The Tunnel up before an upgrade drops; Homebrew background autoupdate (no TTY) gets the
  fallback (task doc §8).
- K6 The lines are printed on stdout by `/bin/echo` steps, among Homebrew's own output.
- K7 Ctrl-C at the sudo prompt: Homebrew's behaviour is recorded by H3, not asserted (C8).

## Doc fixes

| # | file:line | old | new |
| --- | --- | --- | --- |
| D1 | `docs/03-backlog/tasks/tooling/048-…md` §2 bullet 2 | "runs `{{appdir}}/…/install.sh <uid>` with `sudo: true` and `must_succeed: false`, where `<uid>` is the uid of the user running `brew` (never 0)." | "runs `{{appdir}}/…/install.sh` with no argument, `sudo: true` and `must_succeed: false`; install.sh takes the uid from `SUDO_UID`, which sudo sets to the uid of the user running `brew` (helper-install.sh refuses 0)." (orchestrator edits the task doc) |
| D2 | same, §2 root sub-bullet, AC 5, §13 refusals | "If brew runs as root (uid 0), the step is skipped with a message …" | "Homebrew refuses to run as root; a `SUDO_UID` of 0 is refused by helper-install.sh (exit 2) and the fallback line prints." |
| D3 | same, AC 1, §4c, §8b | "exactly one argument, a decimal uid ≠ 0" / "Its only argument is a decimal uid" / "more than one argument (install.sh exits 2 — existing)" | "no argument (uid from `SUDO_UID`)" / "no argument; the uid comes from `SUDO_UID`" / "more than one argument, or none without `SUDO_UID` (install.sh exits 2)" |
| D4 | same, §3 | "Changes to `install.sh` / `helper-install.sh` checks, uninstall or zap." | "Changes to `helper-install.sh` checks, uninstall or zap (install.sh gains the no-argument `SUDO_UID` mode and uninstall.sh's two hardenings, C1/C2)." |
| D5 | `packaging/app-helper-install.sh:1-14` header | "It takes exactly one argument, the uid the Helper allows, and execs …"; "Exit 2 when the argument count is not 1 …" | adds the cask mode (`sudo -E -- install.sh`, no argument, `--allowed-uid $SUDO_UID`), `-p`, `env -i`; "Exit 2 when the argument count is not 0 or 1, when 0 and `SUDO_UID` is unset or empty, or …" |
| D6 | `docs/01-technical-specs/07-coding-standards/app.md:107-110` | "The helper is a LaunchDaemon the app installs, updates and removes through the macOS administrator prompt (… `install.sh <uid>` / `uninstall.sh` …)" | adds: "; the Homebrew cask's `postflight_steps` runs the same `install.sh` with no argument under sudo, which takes the uid from `SUDO_UID` (task 048, A7)" |
| D7 | `README.md:24-25` (First launch), `:30-33` (Upgrade) | "First launch: the app asks for the administrator password to install its Helper" / "until the upgraded app reinstalls the Helper (one administrator prompt at its next launch), traffic is not blocked …" | "`brew install` asks for your password once (sudo) and installs the Helper, printing `OpenConnect UI: Helper installed.`; if sudo fails (no TTY, wrong password) it prints the fallback line and the app asks at first launch. A user without sudo rights can't install the cask (use the zip)." / "`brew upgrade` removes the old Helper and installs the new one (one sudo prompt); a Tunnel that was up has stopped; between the two steps traffic is not blocked outside the Tunnel. A non-interactive upgrade stops at the uninstall step." |
| D8 | `docs/release.md:182-183`; `scripts/release/install-test.sh:13-22` header; task doc §9b, §11 note 3 | "`brew upgrade` removes the Helper …; the upgraded app asks for the administrator password at its next launch" / "setup the Helper is installed by the app's bundled install.sh under sudo" / "(fallback path)" / "Ctrl-C at the sudo prompt" | "… and the new cask's postflight installs the new one (sudo); the app asks only when that step failed" / header lists T13–T15 checks / "CI runners have passwordless sudo: the postflight installs; the fallback is forced by a planted path" / "press Return at the password prompt three times" |
| D9 | `docs/01-technical-specs/01-architecture/decisions/0013-…md:16-19` | "The app installs and updates the Helper on first launch through the macOS administrator prompt." | append to _Consequences_: "Amended by spec A7 (task 048): the cask's `postflight_steps` installs the Helper under sudo; the app's prompt is the fallback." (Decision text unchanged) |
| D10 | `README.md:110` (_Install the Helper from the app_) | "runs the app's `Contents/Resources/helper/install.sh <your uid>` as root" | unchanged; add one sentence after the section's first line: "With the Homebrew cask this runs only when the cask's install step failed." |

## Step-by-Step Instructions

1. `crates/helper/tests/install_script.rs`: add T3, T5, T6, T7, T8; extend T4, T9 rows and
   `wrappers_run_no_program_from_the_callers_path`; add `FakeApp::new_with_real_installer` (copies
   the real `packaging/helper-install.sh`) for T7. Run them red (`make x CMD="cargo test -p helper
   --test install_script wrapper"`).
2. `packaging/app-helper-install.sh`: `#!/bin/bash -p`; `case $#`; `env -i` exec; header (D5).
   Green; commit `feat(packaging): install.sh no-argument SUDO_UID mode for the cask (task 048)`.
3. `scripts/tests/release-cask.test.mjs`: `postflightBlock(text)` (line extraction, exact
   equality) + T1, T2; extend the "names the stanzas" list. Red.
4. `packaging/homebrew/openconnect-ui.rb.in`: the block. Regenerate both goldens with
   `render-cask.mjs`; `brew style` + `brew audit --cask --strict` in a scratch local tap
   (`brew tap-new --no-git ocui-test/tap`, removed after); green; commit.
5. `scripts/release/install-test.sh`: T13, T14, T15 checks, header (D8). `bash -n` and
   `release-install-test.test.mjs` (off-CI refusal unchanged). Commit.
6. Docs D6, D7, D8 (release.md), D9, D10. Commit.
7. Stale check, `make test` writing run, round log.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1, G2 each have invariant, threat line, closed allow-list, default branch and its test (T2, T4/T3); §8b shapes: uid 0 / non-decimal → T7, >1 arg → T4, outside path → T9, env → T5/T6, allow-list → T1/T2 |
| 2 Kinds | pass | `$#` kinds {0, 1, other}; marker kinds {present, absent}; searched `grep -n 'sudo' packaging/homebrew/openconnect-ui.rb.in` → uninstall + new step only |
| 3 Locks | N/A — no lock | — |
| 4 Tests | pass | every AC (1–6), §8 (appdir, old Helper, limits), §8b, §9b (render/tap/local tests, install-test, Agent check) and §13 line has a row; human lines H1–H4 |
| 5 Known limits | pass | K1–K7; C4–C8 limits listed; task doc §8 gets K1, K2 via the ruling (orchestrator edits the task doc) |
| 6 Siblings | pass | `grep -rn "install.sh" crates packaging scripts` → Agent (applescript, helper_install), make helper-install, install-test.sh, check-bundle.sh (byte-equal copy, unaffected) |
| 7 Doc fixes | pass | searched `grep -rn -i "first launch\|next launch\|postflight\|administrator"` over README.md, docs/release.md, docs/01-technical-specs, ADR 0013, packaging headers → D5–D10; `docs/user-guide.md` absent (047 not merged) |
| 8 Outbound order | N/A — no outbound call | — |
| 9 Stale text | pass | the only pending items are the C1–C8 rulings, asked above as the Clarifications rule requires |
