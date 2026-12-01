---
name: parallel-tasks
description: Find which tasks can run in parallel now, start one or several tasks (each in its own git worktree and unattended background Claude Code session running the ORCHESTRATION.md loop), report their progress, clean them up, and optionally keep a chain of them going. Use when the user says "what can run in parallel", "next tasks", "which tasks can we run", "start 054", "execute 054 055 in parallel", "run tasks …", "task status", "how are the tasks doing", "clean up 054", or "auto-chain 3".
---

# Parallel tasks

You do every step yourself with git and the `claude` CLI, reading the task docs, with two
helper scripts: `scripts/worktree-env.sh` and `scripts/task-status.sh`. Worktree rules:
[PARALLEL.md](../../PARALLEL.md). The loop itself is the task sessions' job: this skill never
reads `ORCHESTRATION.md`.

**Keep the coordinator session small** (a coordinator session that keeps every exchange grows into
the biggest token cost of a parallel batch). After each _start_, _status_ or _clean up_ exchange,
end the reply with: "Suggest a fresh session now (`/clear`): nothing here needs this context."
Read task docs only for the front-matter and sections the checks below name, and logs not at all
unless the user asks about one task.

Each task runs in `.claude/worktrees/task-<id>/` inside the main checkout (git-ignored, and
inside the folder Claude Code already trusts), with its own test-worker share
(`scripts/worktree-env.sh`; no component runs a Docker stack), and an unattended `claude --bg` session in
`auto` permission mode that runs the whole loop for that task: branch, implement, review, PR,
auto-merge (step 6b, as normal), hand-off. The user does nothing by hand. Run this skill from the
main checkout only, never from a task worktree.

## Reading the tasks

- **Ids.** Accept `54`, `054` or `16.04`: pad the first part to 3 digits (`054`, `016.04`). A
  file belongs to `<id>` only with an exact id followed by `-`: `004.05` never means
  `004.05.01-…`. The doc is `<id>-<slug>.md`; `<id>-log-*.md` files are logs (a slug like
  `add-audit-log-…` is still a doc).
- **Where docs live.** Run `git fetch origin --prune` first. Read docs from `origin/dev` (live
  docs in `docs/03-backlog/tasks/*/`, done docs in `docs/03-backlog/tasks/dev-done/*/`; never
  `archived/`) and from each unmerged `origin/task/<id>-*` branch
  (`git for-each-ref --format='%(refname:short)' refs/remotes/origin/task/`, minus
  `git branch -r --merged origin/dev`), with `git show <ref>:<path>`. A task branch's own copy of
  its doc wins over `origin/dev`'s.
- **Front matter:** `status`, `depends_on`.
- **Done enough** (ORCHESTRATION step 0): status `Merged to dev`, `In QA` or `Done`, **or** its
  `origin/task/<dep>-*` branch is in `git branch -r --merged origin/dev`.
- **Running:** its worktree `.claude/worktrees/task-<id>` exists (`git worktree list`).
- **Which worktree a step acts on** comes from git, never from the folder name: every step
  below that reads, checks or removes a task's worktree first runs _Find the worktree_ and then
  uses only the `$wt` it sets. A folder it refuses (a symlink, a copy, a folder git doesn't list,
  one git lists twice) is reported, never acted on, even when forced.
- **Only _clean up <id>_ removes anything**, and only when the user asks for it (saying
  _auto-chain_ asks for it for merged tasks, below). _next_,
  _status_ and _launch_ never remove a worktree, a session record (`claude rm`) or a git worktree
  entry. Nothing in this skill drops git worktree entries: it runs only
  `git worktree prune --dry-run`, to show the user what that command would drop.

## Shared steps

### Find the worktree

Set `id` (padded: `054`, `016.04`) first. It checks the id's form before it builds any path
(`^[0-9]{3}(\.[0-9]{2})*$`, so `891/../task-892` or `54` names no folder). It runs the **main
checkout's** copy of `scripts/worktree-env.sh` (found from `git rev-parse --git-common-dir`, so
never a task branch's copy, whichever folder you are in), which looks the folder up in
`git worktree list --porcelain` by physical path, and the root it finds must be exactly
`<main checkout>/.claude/worktrees/task-<id>` (so a `.claude/worktrees` that is itself a symlink
to somewhere else is refused). On success it sets `main` (the main checkout) and `wt` (the
worktree's physical root) and exits 0. Otherwise `wt` is empty, it prints the reason, and it
exits 1.

<!-- snippet: find-worktree -->

```bash
wt=
if ! [[ "${id:-}" =~ ^[0-9]{3}(\.[0-9]{2})*$ ]]; then
  echo "${id:-<none>}: kept — not a task id (the form is 054 or 016.04), no folder is looked up"
  (exit 1)
else
  main=$(dirname "$(cd "$(git rev-parse --git-common-dir)" && pwd -P)")
  if found=$(bash "$main/scripts/worktree-env.sh" --worktree "$main/.claude/worktrees/task-$id" 2>&1); then
    if [ "$found" = "$main/.claude/worktrees/task-$id" ]; then
      wt=$found
      echo "$id: worktree $wt"
    else
      echo "$id: kept — git lists it at $found, outside $main/.claude/worktrees/, report only"
      (exit 1)
    fi
  else
    echo "$id: kept — not a worktree git lists as it is, report only ($found)"
    (exit 1)
  fi
fi
```

### Removal check

Run it with the `$wt` from _Find the worktree_. It refuses (exit 1, reason printed, `wt` left as
it was) when git lists the worktree as `locked`, when another worktree git lists sits inside it
(by its listed or its physical path), or when the worktree holds any `.git` file or folder other
than its own top-level one, at any depth, git-ignored folders included (a clone, another
repository's worktree, a submodule-like checkout that git doesn't list). `.claude/worktrees/` and
other ignored folders are invisible to the outer worktree's `git status`, and
`git worktree remove` would delete what is in them. _clean up_ runs it before any other check, and _remove-worktree_ runs it again right before `git worktree remove`. Force never
skips it: the user unlocks the worktree (`git worktree unlock`) or deals with the inner one first.

<!-- snippet: removal-check -->

```bash
main=$(dirname "$(cd "$(git rev-parse --git-common-dir)" && pwd -P)")
if why=$(bash "$main/scripts/worktree-env.sh" --removable "${wt:-}" 2>&1 >/dev/null); then
  echo "${id:-?}: removal check passed ($wt)"
else
  echo "${id:-?}: kept — $why"
  (exit 1)
fi
```

### Session check

Set `id` (`054`, `016.04`) and `wt` (the `$wt` from _Find the worktree_) first, then run this
from the main checkout. It only reads. With either one unset it keeps the
worktree. It reads every session `claude agents --json --all` lists,
completed ones included. A session matches when its `name` is `task-<id>` or its `cwd` is the
worktree or a folder inside it, and there can be several (an old `done` one and a new one for the
same id). It exits 0, printing the ids of the matching sessions for `claude rm`, only when every
match is `done` or `stopped`, or nothing matches. Anything else keeps the worktree and prints the
reason: a live session, a `null` or missing state (interactive sessions have none), or a
`claude agents` call that fails or prints anything but a list of sessions.

<!-- snippet: session-check -->

```bash
if [ -z "${id:-}" ] || [ -z "${wt:-}" ]; then
  echo "kept — session state unknown (set both id and wt first)" >&2
  false
elif agents=$(claude agents --json --all 2>/dev/null); then
  printf '%s' "$agents" | python3 -c '
import json, os, sys
name, wt = "task-" + sys.argv[1], os.path.realpath(sys.argv[2])
try:
    entries = json.load(sys.stdin)
except ValueError:
    sys.exit("kept — session state unknown (claude agents printed no JSON)")
if not isinstance(entries, list) or not all(isinstance(e, dict) for e in entries):
    sys.exit("kept — session state unknown (claude agents printed no list of sessions)")
def matches(e):
    cwd = e.get("cwd")
    if isinstance(cwd, str):
        cwd = os.path.realpath(cwd)
        if cwd == wt or cwd.startswith(wt + os.sep):
            return True
    return e.get("name") == name
ids = []
for e in filter(matches, entries):
    state = e.get("state")
    if state is None:
        sys.exit("kept — session state unknown (a matching session has no state)")
    if state not in ("done", "stopped"):
        sys.exit("kept — session still running (" + str(state) + ")")
    if e.get("id"):
        ids.append(str(e["id"]))
print("\n".join(ids))
' "$id" "$wt"
else
  echo "kept — session state unknown (claude agents failed)" >&2
  false
fi
```

## "What can run in parallel?" / "next tasks"

1. Run `git fetch origin --prune`. List every `Ready` task whose `depends_on` are all done enough
   and that isn't running. Nothing is removed here.
2. Room = the limit (default 3, or the number the user names) minus the tasks running now (every
   `.claude/worktrees/task-*` folder counts until the user cleans it up). Room 0 → say so, and
   print the _clean up_ reminder line (see _status_) for each task whose PR is open or merged.
3. Suggest a batch of up to _room_ tasks: take candidates in id order, adding one only when it
   clashes (rules below) with no task in the batch and no running task; among equals prefer the
   one with fewer notes. Show each candidate as `id · <what it changes> · title`.
4. Mention running, `Blocked` and `In Review` tasks in one line each, and end with the exact
   words to start the batch: _"Say `execute 054 055 in parallel` to start them."_

## "start 054" / "execute 054 055 in parallel" — check, then launch

**Check** each id, and each pair (among the ids, and each id against every running task). Don't
start a task with a BLOCK; say why in one line and offer what _next_ suggests instead. Start one
anyway only when the user explicitly says so (_force_).

- BLOCK: one task is in the other's `depends_on`.
- BLOCK: a `depends_on` isn't done enough.
- BLOCK: the task is already running (its worktree exists).
- BLOCK: status `In Review` (its PR is open, a human acts next), `Blocked` (needs a human
  decision, see its orch log), `Draft`, already done, or no doc at all.
  - **No doc:** run the `create-task` skill with the user for that id first (its grilling and
    acceptance need the user). It writes the doc on its own branch `task/<id>-<slug>` from `dev`;
    the user asking to start the task is the go-ahead for that commit and push. Check again.
  - **Draft:** show it and ask the user to accept; on accept set `status: Ready`, commit and push
    on its branch, check again.
- `In Progress` / `Changes Requested` without a worktree is a resume: allowed.

**Launch** — refuse, and start nothing, unless the main checkout is ready. All three must hold
(force never skips these):

```bash
git status --porcelain                                      # empty
git rev-parse --abbrev-ref HEAD                             # dev
git fetch origin && test "$(git rev-parse dev)" = "$(git rev-parse origin/dev)"
```

Then, for each task, from the main checkout root:

```bash
git cat-file -e origin/dev:scripts/worktree-env.sh && git cat-file -e origin/dev:.claude/PARALLEL.md
git worktree add --detach .claude/worktrees/task-<id> origin/dev
(cd .claude/worktrees/task-<id> && bash scripts/worktree-env.sh)
(cd .claude/worktrees/task-<id> && claude --bg --model opus -n task-<id> --permission-mode auto \
  "Run task <id> following .claude/ORCHESTRATION.md and .claude/PARALLEL.md. You are in a linked worktree.")
```

- If the first line fails, the parallel setup (`scripts/worktree-env.sh`, PARALLEL.md) isn't on
  `dev` yet: stop before `git worktree add`, so there is nothing to remove.
- After the last task of the batch has started, record the batch (the ids started by this one
  _launch_, space-separated) for the reminder in _status_:
  `printf '%s\n' "054 055" >> "$(git rev-parse --git-common-dir)/openconnect-ui-parallel-batches"`.
  The file is per clone and never committed.
- `scripts/worktree-env.sh` writes each worktree's test worker count into its `.worktree.local`
  files and lowers the earlier worktrees' counts to match: it keeps 3 cores free on 8 or more
  cores (2 on 5–7, none on 4 or fewer), then `TEST_WORKERS` = the rest ÷ live worktrees, at
  least 1 (12 cores, one worktree: 9). Relay the `test workers` line it prints. The Makefiles
  refuse a hand-set count above the cores minus those kept free (PARALLEL.md → _Worker counts_).
- `claude --bg` prints `backgrounded · <short id> · task-<id>`. Relay, per task, the short id,
  `claude attach <short id>` (to watch it live, optional) and the ports `worktree-env.sh` printed.
- Don't run the loop for these tasks in this session, and don't start a task in the main
  checkout. One session per task.

## "task status" / "how are the tasks doing"

Nothing in _status_ removes anything: it only reads and reports. Run `git fetch origin --prune`
first.

1. The **batch reminder**: for each line of
   `$(git rev-parse --git-common-dir)/openconnect-ui-parallel-batches` (one launched batch per line), when
   every id on it is `Merged to dev` or later (`In QA`, `Done`) on `origin/dev` (find the id's doc
   with `git ls-tree -r --name-only origin/dev docs/03-backlog/tasks/`, the `<id>-<slug>.md` that
   isn't a log and isn't under `archived/`, and read its `status:` with
   `git show origin/dev:<path>`), print once
   "Batch <ids> merged to dev — run `/run-full-gate` on dev now", then delete that line so it isn't
   printed again (that file is this skill's own note, not a worktree or a session). Only remind:
   never run the gate from here.
2. The **clean-up reminder**: for each task worktree whose PR is open or merged (its doc says
   `In Review`, `Merged to dev`, `In QA` or `Done`: `origin/dev`'s copy, else the
   `origin/task/<id>-<slug>` copy, else the worktree's own), print
   "Task <id> PR opened (<link>) — when you're done with it, clean up its worktree: say `clean up <id>`".
   The link is the `mr:` value in the header line of the worktree's `<id>-log-orch.md`. The skill
   never cleans it up on its own: the worktree stays until the user says so.
3. **Folders deleted by hand:** each `git worktree list --porcelain` entry marked `prunable` whose
   path is `<main checkout>/.claude/worktrees/task-<id>`. Report it, nothing more:
   `<id>: folder gone, git still lists it`, followed by the output of
   `git worktree prune --dry-run -v` (every entry git would drop, the user's own included). Tell the
   user that dropping them is theirs to do, by running the same command without `--dry-run` once
   they have read that list. Never run it from here, and never `claude rm` its sessions.
4. Then run `bash scripts/task-status.sh` (from the main checkout): one line per task worktree
   git lists, `<id> · <branch> · <status> · r<round> · <last timeline row of its orch log>`.
   Relay those lines as they are, adding to each the session's `state` from one
   `claude agents --json --all` call (the entry whose `name` is `task-<id>` or whose `cwd` is the
   worktree or inside it; there can be an old one and a new one). Don't read the logs.

For more on one task, only when the user asks: its orch log, or `claude logs <short id>`.

A session that stopped on an escalation (`Blocked`, a STOP in its orch log): tell the user what
it needs. When the user decides, never relay it with `SendMessage`: a session that stopped on an
escalation doesn't read its inbox, so the decision would sit unread. Run `claude stop <short id>`,
then resume it from its worktree with
`claude --bg --model opus --resume <full session id> --permission-mode auto "<decision>"` (the
full id is the `sessionId` in `claude agents --json --all`; a short id opens a picker), and
relay the new short id. In _status_ step 4, flag each task that is `Blocked` and whose branch
has no new commit for 30 minutes or more: `<id>: Blocked <n> min — needs your decision`. A task in `In Review`
is finished on this side; its worktree stays until the user says `clean up <id>` (the reminder in
step 2 says so). Suggest _next_, or _clean up_ if the user is done with it.

## "clean up 054"

Only when the user asks for it, for that one id. First run _Find the worktree_ for the id
(it checks the id's form first). When it refuses, stop and report its line: nothing is checked
or removed through that folder, even when forced. Then delete the worktree's offline security
databases (_Security cache_, below): a `.security-db/` folder is a git clone (the RustSec advisory
database cargo deny and cargo audit read), so the _Removal check_ would always refuse it as a
checkout inside the worktree. Then run the _Removal check_: when it refuses
(the worktree is locked, or another worktree or checkout is inside it), stop and report its line,
even when forced. Both run before anything else. Then refuse, removing nothing, when any of
these holds, unless the user explicitly says to force it (discarding that work):

- uncommitted work: `git -C "$wt" status --porcelain` is not empty, or the command fails (a
  failing `git status` refuses clean up);
- unpushed commits: `git -C "$wt" fetch origin` then
  `git -C "$wt" log --oneline HEAD --not --remotes=origin` is not empty;
- the session may still be running: the _session check_ (above) doesn't exit 0. That covers a
  live session and a state that can't be read. Say `claude stop <short id>` stops it (its
  `state` becomes `stopped`).

### Security cache

Run it with the `$wt` from _Find the worktree_, before the _Removal check_. It deletes only a
folder named `.security-db` at most three levels below `$wt` that is a real folder (`find -type d`
never follows or matches a symlink), whose physical path is inside `$wt`, and that git ignores in
the worktree (a cache `make security-db` refetches, never work). Anything else is left alone, and
the _Removal check_ then reports it.

<!-- snippet: security-cache -->

```bash
find "$wt" -mindepth 1 -maxdepth 3 -type d -name .security-db -prune -print 2>/dev/null |
  while IFS= read -r db; do
    [ ! -L "$db" ] || continue
    phys=$(cd "$db" && pwd -P) || continue
    case "$phys/" in "$wt"/*) ;; *) continue ;; esac
    git -C "$wt" check-ignore -q "${db#"$wt"/}" || { echo "${id:-?}: $db is not git-ignored, left alone"; continue; }
    rm -rf -- "$db" && echo "${id:-?}: removed the security cache $db"
  done
```

Then, in this order, with the `main` and `wt` that _Find the worktree_ set:

1. **Sessions:** set `sessions` to the ids the _session check_ printed (every finished session
   of this task; none → nothing to do), then run this. The first `claude rm` that fails stops
   _clean up_: no `git worktree remove`, the worktree is kept, and it reports
   `<id>: kept — claude rm <session> failed`. A rerun finishes it.

   <!-- snippet: remove-sessions -->

   ```bash
   failed=0
   for s in $(printf '%s\n' "${sessions:-}"); do
     claude rm "$s" >/dev/null || { echo "${id:-?}: kept — claude rm $s failed, the worktree is not removed"; failed=1; break; }
   done
   [ "$failed" = 0 ]
   ```

2. **The worktree**, checked against git's list once more right before it goes, with the
   _Removal check_'s rules (git itself follows a symlinked folder and would remove the worktree it
   points to, and it deletes any worktree or checkout nested inside):

   <!-- snippet: remove-worktree -->

   ```bash
   main=$(dirname "$(cd "$(git rev-parse --git-common-dir)" && pwd -P)")
   bash "$main/scripts/worktree-env.sh" --removable "$wt" >/dev/null && git -C "$main" worktree remove "$wt"
   ```

   Add `--force` to `git worktree remove` only on an explicit force.
   When it refuses, stop and report it; the worktree stays.

3. Report what was removed and what was kept, with the reasons.

Never delete the branch (`task/<id>-<slug>` stays, locally and on origin). The slot frees
itself the next time `scripts/worktree-env.sh` runs.

## "auto-chain 3" — keep up to N tasks running (optional)

Only when the user asks for it, with a limit N (default 3). Run it under `/loop` (for example
`/loop 20m auto-chain 3`) so it repeats while the user is away; each pass:

1. _status_ (read only).
2. For each task worktree whose doc on `origin/dev` says `Merged to dev` (or later) and whose
   session check exits 0: _clean up <id>_ exactly as above, never forced. Any refusal keeps that
   worktree and is reported; it still counts against N.
3. _next_ with room = N minus the task worktrees left, then _start_ the suggested batch with the
   same _Check_ and _Launch_ (never forced; a BLOCK just leaves that task out).
4. Report one line per task cleaned up, started or kept, and stop the loop when nothing is
   running and nothing is Ready.

It never clears a `Blocked` task, never answers an escalation, and never cleans up a task that is
only `In Review`: those wait for the user.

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

Not covered: a deliberate race that swaps folders between the last check (_remove-worktree_'s
`--removable`) and `git worktree remove` itself. That can't be closed from the shell, because
`git worktree remove` takes a path.

## Notes

- Sessions run in `auto` permission mode. Don't pass a model that has no auto mode: the session
  would fall back to asking for permission and stall.
- The usage gate works across sessions: every task worktree's `.claude/state` is a symlink to the
  main checkout's, which this interactive session's status line keeps current. A manual hold
  (`hold-until.txt` there) pauses all of them.
- The worktree is git-ignored (`.claude/worktrees/`), so the main checkout's `git status` stays
  clean while tasks run.
- Each worktree has its own run level (`.run-level` at its root, git-ignored): one task ending
  never changes another's.
- **Keep the machine awake during unattended runs.** A sleeping host cuts off the sessions'
  requests. On macOS run `caffeinate -dims` in a terminal for as long as the tasks run (Ctrl-C
  ends it); elsewhere, the OS's own keep-awake setting.
