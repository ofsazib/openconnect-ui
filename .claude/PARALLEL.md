# Running independent tasks in parallel (git worktrees)

[ORCHESTRATION.md](ORCHESTRATION.md) stays the process. This file only lists what changes when
the loop runs in a **linked git worktree**, so several tasks can run at once, one per worktree.
It applies only when `git rev-parse --git-dir` differs from `git rev-parse --git-common-dir`. In
the main checkout, ignore this file.

One thing stops plain ORCHESTRATION.md from working in a second worktree (no component runs a
Docker stack, so there are no containers, ports or images to keep apart):

- **`git checkout dev` fails.** Git lets only one worktree check out a branch, and the main
  checkout has `dev`. The substitutions below use `origin/dev` instead.

## Starting tasks

- **The usual way: the `parallel-tasks` skill** ([skill](skills/parallel-tasks/SKILL.md)). Say
  "what can run in parallel", "start 054" or "execute 054 055 in parallel". It checks that the
  tasks can run now and together, makes a worktree per task at `.claude/worktrees/task-<id>/`
  (`git worktree add --detach … origin/dev`), runs `bash scripts/worktree-env.sh` there,
  and starts an unattended `claude --bg` session (auto permission mode) that runs the loop with
  this file.
- **A worktree made by hand:** run `bash scripts/worktree-env.sh` in it before any `make` target.
- The script is safe to rerun. It prints the worktree's test-worker share and where its run state
  lives (`docker stack none`). It writes only git-ignored files (`./.worktree.local`, the
  `.claude/state` symlink) and leaves the main checkout alone. In the main checkout it prints
  "Nothing to do".

## Worktree checks

No component runs a Docker stack, so a worktree has nothing Docker-side to name or take
down. `bash scripts/worktree-env.sh --worktree <worktree>` prints a worktree's physical root,
and `--removable <worktree>` prints it too after also refusing a worktree git lists as `locked`,
one with another listed worktree inside it, and one that holds any `.git` other than its own at
any depth (a clone or another repository's checkout git doesn't list). Both write nothing and
take the worktree from git's own list (`git worktree list --porcelain`), never from the path
string: the path must be exactly a worktree root that git lists, compared by physical path. They
refuse, print the reason and exit 1 for: a symlink as the last part of the path (a symlink higher
up, such as macOS `/tmp`, is fine), a folder git doesn't list (a copy, a subfolder, another
repository's), the main checkout, and a folder git lists for two worktrees (one was replaced by a
symlink). `--names` runs the same checks and then prints nothing (there are no names). **Anything
that removes a worktree acts only on what they print**, checks before it acts, and does nothing
when they refuse.

## Which tasks can run together

- ORCHESTRATION.md's rule still holds: neither task is in the other's `depends_on`, and every
  `depends_on` is done enough (the step 0 rule).
- Run 2–3 tasks at once. All sessions draw on one plan usage window, and the usage gate pauses
  each of them at the threshold, so more sessions mostly add waiting.
- **Worker counts.** `scripts/worktree-env.sh` writes this worktree's share of the host's cores
  into each component's `.worktree.local`:
  - `reserve` = 3 when cores ≥ 8, 2 when cores are 5–7, 0 when cores ≤ 4 (kept free for the
    agent session and the host); `usable` = cores − reserve;
  - `TEST_WORKERS ?= <n>`, n = max(1, usable ÷ live worktrees), which each component's Makefile
    passes to its test runner as the worker count;
  - cores come from `HOST_CORES`, else `getconf _NPROCESSORS_ONLN`; a value that is not a whole
    number counts as 1 core. On 12 cores one worktree gets 9 workers.

  It rewrites that line in every other live worktree's files, so a new worktree lowers the
  others' share; its `test workers` line says how many cores are kept free. The main checkout has
  no file and keeps the test runners' defaults.

  **The cap.** Each component's Makefile checks a hand-set count against `usable` (the same
  formula and core source; at least 1) before it starts a test runner: a whole-number `TEST_WORKERS`
  above it, from the command line, the environment or `.worktree.local`, stops make with an error
  naming the value, the cap and the cores. `0` (serial) always passes; in a parallel worktree a
  count that is not a whole number (`auto`) stops make too. When the core count is not a whole
  number, the cap is not checked and each make run prints one warning line. Set a count only
  through the make variable, never through a runner flag inside `make x CMD=…`.

  **Known limits.** A runner flag inside `make x CMD="…"` is not
  checked: only the rule text covers it.

- **Heavy-run lock.** `scripts/heavy-lock.sh run --app <component> <label> -- <command…>` lets one
  heavy run per component go at a time: it takes `<git common dir>/openconnect-ui-heavy-<component>.lock`
  (an atomic directory create through node's `mkdirSync`, never the system `mkdir`, which uutils
  coreutils doesn't make atomic; one lock per clone and component, shared by the main checkout and every worktree of
  it; one component's run never waits on another's holder; a missing or unknown `--app` exits 2),
  records `pid worktree label epoch` in its `holder` file, runs the command and releases the lock
  when the command ends (normal end, non-zero exit, SIGINT, SIGTERM, SIGHUP). The targets that take
  it are a closed list in each component's standards doc (_Heavy-run lock_).
  **Memory skip:** before taking it, and again at each poll while waiting, it reads the host's free
  memory (macOS `memory_pressure`'s "System-wide memory free percentage", Linux `/proc/meminfo`
  MemAvailable/MemTotal). At or above `HEAVY_LOCK_FREE_PCT` (a whole number 0–100, default 30;
  another value exits 2) it runs the command without the lock and prints
  `heavy-lock: memory free <n>% ≥ <threshold>%, running without the lock`; below it, or when the
  value can't be read, it takes the lock. `0` always runs unlocked, `100` always locks (runs that
  must never overlap pass `HEAVY_LOCK_FREE_PCT=100`). A waiter prints
  `waiting for heavy-run lock held by <worktree> (<label>, <age>)` once a minute and has one
  deadline, `HEAVY_LOCK_WAIT` seconds (default 3600); past it, it prints
  `heavy-run lock deadline passed (held by …)` and exits 75 without running the command (make
  then reports `Error 75`): an agent reports that as `partial` with the line as the reason, not
  as a test failure. A holder whose PID is not running, is a zombie, or started after the lock was
  taken (PID reused) is reclaimed with a printed line; a holder file that doesn't parse is never
  removed (remove the lock by hand). The worker split above is unchanged; the lock adds
  serialisation on top.

  **Known limits.** Work started outside those targets (a hand-run test command) doesn't
  take the lock. A holder killed with SIGKILL leaves its command running while the next
  waiter reclaims the lock. Another clone of the repo on the same host has its own locks. The lock
  is not reentrant: a locked command that runs another locked target of the same component waits
  for its own lock until the deadline (unless memory frees up), then exits 75. The free % is a
  system-wide snapshot per pass: two runs that both read free memory both run.

- One task per worktree. Git refuses to check out a `task/*` branch in a second worktree, so two
  sessions can't run the same task.

## Substitutions inside a worktree

| ORCHESTRATION.md says                                                                                         | In a worktree, do this instead                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Step 0: `git checkout dev && git pull --ff-only`                                                              | `git fetch origin`; working tree clean. Read files "on dev" with `git show origin/dev:<path>`. The `depends_on` and open-PR checks are unchanged.                                                                                                                                                                                                                                                                                                   |
| Step 1: `git checkout -b task/<id>-<slug> dev`                                                                | `git checkout -b task/<id>-<slug> origin/dev`. The detached HEAD the worktree starts on is only a starting point: all work, commits and pushes are on `task/*`.                                                                                                                                                                                                                                                                                     |
| Step 1: `git checkout task/<id>-<slug>` (the doc's own branch)                                                | The same command: when there is no local branch, git creates it from `origin/task/<id>-<slug>`. If git says the branch is checked out in another worktree, that task is already running there: stop.                                                                                                                                                                                                                                                |
| Resume: continue on `origin/task/<id>-*`                                                                      | `git checkout task/<id>-<slug>` as above, then continue from the orch log.                                                                                                                                                                                                                                                                                                                                                                          |
| Step 6b, on success: `git checkout dev && git pull --ff-only`, confirm the doc on `dev` reads `Merged to dev` | `git fetch origin`, then confirm with `git show origin/dev:docs/03-backlog/tasks/dev-done/<phase>/<id>-<slug>.md`.                                                                                                                                                                                                                                                                                                                                  |
| Step 7: add one row to `docs/03-backlog/process-metrics.md`                                                   | Add the row in step 6b's `Merged to dev` commit on the task branch, before `gh pr merge`: a worktree has no `dev` to commit on afterwards. If the merge is skipped, add it in step 7 on the task branch as usual. `.gitattributes` merges this file with `union`, so rows added by parallel tasks don't conflict on `git merge origin/dev`.                                                                                                         |
| Step 7: `make tools-down`                                                                                     | Nothing to take down: no component runs a Docker stack. Skip it; the worktree, its build output and its files stay until the user's _clean up_.                                                                                                                                                                                                                                                                                                     |
| Step 7: report to the human                                                                                   | The same report. When the PR was submitted (auto-merged, auto-merge refused, or left in review), it ends with the block in _Clean-up reminder_ (below): "Task <id> PR opened (<link>) — when you're done with it, clean up its worktree: say `clean up <id>`", then the exact commands that step runs. With no PR (stopped Blocked or at MAX_ROUNDS before step 6) there is no reminder line; the main session's _status_ still lists the worktree. |
| _After the PR_ (ORCHESTRATION-RARE.md), merged by a human: `git checkout dev`, set `Merged to dev`, commit    | Don't do it in the worktree. Make that status update from the main checkout.                                                                                                                                                                                                                                                                                                                                                                        |

Everything else (agents, rounds, reviews, auto-merge, `tools-up`, `test-related`, guardrails)
runs unchanged. `make` targets build inside the worktree and read its `.worktree.local` for the
test-worker share.

## Clean-up reminder

The hand-off of a task whose PR was submitted ends with this block, run from the worktree's root, with `id` (`054`) and `mr_url` (the PR link) set. It only prints: the session
never removes its worktree, its session record or its git worktree entry. The user does that,
when they are done with the task, by saying `clean up <id>` in the main checkout.

<!-- snippet: handoff-reminder -->

```bash
if [ -z "${id:-}" ] || [ -z "${mr_url:-}" ]; then
  echo "handoff-reminder: set id and mr_url first" >&2
  exit 2
fi
main=$(dirname "$(cd "$(git rev-parse --git-common-dir)" && pwd -P)")
wt=$(pwd -P)
echo "Task $id PR opened ($mr_url) — when you're done with it, clean up its worktree: say \`clean up $id\`"
cat <<EOF
In the main checkout ($main), \`clean up $id\` runs these, only when you ask, and stops at the first refusal:
  bash scripts/worktree-env.sh --worktree "$wt"     # git lists it at .claude/worktrees/task-$id
  bash scripts/worktree-env.sh --removable "$wt"    # refuse: locked, or another worktree or checkout inside it
  git -C "$wt" status --porcelain                   # refuse: uncommitted work
  git -C "$wt" log --oneline HEAD --not --remotes=origin   # refuse: unpushed commits
  claude agents --json --all                        # refuse: a task-$id session still running
  claude rm <each finished task-$id session>        # a failure stops here
  bash scripts/worktree-env.sh --removable "$wt" && git worktree remove "$wt"   # branch kept
EOF
```

## What the guards protect against (closed list)

They protect against accidents, not an attacker. Covered: for each of these, _clean up_ refuses
and removes nothing (no session record, no worktree):

- a symlinked, copied, moved, locked or unlisted folder, and a folder that changes between the
  check and the shell entering it;
- a worktree with another checkout inside it: this repository's worktree, another repository's
  worktree, a clone, any `.git` but its own, at any depth;
- another repository's worktree named as the target.

A `git` or `claude` call that fails stops _clean up_ at that step and keeps the worktree. Steps
that already ran stay done: a failed `claude rm` keeps the worktree and the remaining session
records. A rerun finishes it.

Not covered: a deliberate race that swaps folders between the last check (the skill's
_remove-worktree_ `--removable`) and `git worktree remove` itself. That can't be closed from the
shell, because `git worktree remove` takes a path.

## Day-to-day notes

- **`make dev`** runs the app app itself. A single-instance app (a menu-bar app) runs once
  per user, so run `dev` from one checkout at a time; `check` and `test-related` start no app and
  aren't limited.
- **A new worktree's own files:** git-ignored files (local env files, `.claude/settings.local.json`,
  build output) are not copied from the main checkout, so a local setting made only there is not
  in the worktree.
- **Test-selection caches** (whatever `test-related` keeps between runs) are git-ignored, so a new
  worktree starts without one; `scripts/worktree-env.sh` fetches or builds it as each
  component's standards doc says. `BASE=origin/dev` scopes a run to the changed test files instead.
- **Usage hold:** `scripts/worktree-env.sh` points each worktree's `.claude/state` at the main
  checkout's, so every session reads the usage that the interactive session's status line
  records (plan usage is per account), and one `hold-until.txt` there pauses them all. Where
  symlinks don't work, each worktree keeps its own, and the script says so. The run level is
  not shared: each checkout has its own git-ignored `.run-level` at its root.
- **Clean up.** Nothing is automatic: no component runs a Docker stack, so the hand-off removes
  nothing, and nothing removes a worktree, a session record or a git worktree entry on its own:
  not the hand-off, not _status_, not _next_. The hand-off ends with the _Clean-up reminder_
  (above), and "task status" repeats its first line for every task worktree whose PR is open or
  merged: "Task <id> PR opened (<link>) — when you're done with it, clean up its worktree: say
  `clean up <id>`". _status_ also reports, and only reports, a task folder deleted by hand that
  git still lists, with the output of `git worktree prune --dry-run -v`; dropping those entries is
  yours to do, with the same command without `--dry-run`, once you've read that list (it drops
  every entry it names, yours too).

  "clean up 054" runs only when you ask. It refuses, even when forced, a folder git's worktree
  list doesn't name as it is, a worktree git lists as `locked`, and a worktree with another
  worktree or checkout inside it (any `.git` but its own). It refuses while there is uncommitted
  or unpushed work or the session is still running (or its state can't be read), unless you say
  to force it. It then removes the session records (`claude rm`) and the worktree
  (`git worktree remove`, after the same refusals are checked once more), and keeps the branch.
  When a `claude rm` fails it stops there and keeps the worktree, so you can rerun it. The
  worktree's slot is freed the next time `scripts/worktree-env.sh` runs anywhere.
