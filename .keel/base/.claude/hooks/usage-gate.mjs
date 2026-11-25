// PreToolUse hook for Agent and SendMessage: no new agent step while plan usage is at or above the
// hold threshold (default 97%), until the 5-hour window resets. See "Usage hold" in .claude/ORCHESTRATION-RARE.md.
//
// Two inputs, either one holds:
//  1. .claude/state/usage.json, written by usage-status.mjs (status line). Holds when used >= threshold
//     and resets_at is still in the future. A stale file is fine: usage only drops at the reset time.
//  2. .claude/state/hold-until.txt, written by a human or the orchestrator: an ISO time or epoch seconds.
//     Holds while that time is in the future.
// Exit 2 blocks the call and shows stderr to the orchestrator, which then runs
// `node .claude/hooks/wait-for-reset.mjs` in the background and continues when it exits.

import { holdUntil, fmt } from "./usage-hold.mjs";

const until = holdUntil();
if (until > Date.now() / 1000) {
  process.stderr.write(
    `USAGE HOLD: do not start or resume any agent until ${fmt(until)} (plan usage limit). ` +
      "Run `node .claude/hooks/wait-for-reset.mjs` as a background command (run_in_background), " +
      "log a Decisions row in the task's orch log, and continue the loop when it finishes. Do not stop the loop.\n",
  );
  process.exit(2);
}
