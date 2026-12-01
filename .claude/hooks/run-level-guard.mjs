// PreToolUse hook for Bash and PowerShell: enforces the quick run level (.claude/ORCHESTRATION.md → Run level).
//
// While <checkout root>/.run-level starts with "quick", Claude may not run the heavy make targets:
// the full suites (check, check-test, test, test-unit, test-integration, e2e), `preflight FULL=1`,
// and the testmon baseline publish or fetch. `test-baseline` is allowed: a refresh when the data
// file exists, a build when it doesn't.
// Scoped checks stay allowed: scoped `preflight`, test-related, e2e-related, x, lint, typecheck, ...
// `make security` is never blocked: quick runs it too (AGENT-RULES.md → Run level).
// No file (or "full", empty, a folder) → nothing is blocked. The file is per checkout: git-ignored
// `.run-level` at the checkout root, never `.claude/state` (a task worktree's is a symlink to the
// main checkout's, so parallel tasks would share one setting). The old run-level file under
// .claude/state is ignored.
//
// Humans are not affected: this only runs on commands Claude Code executes.
// Exit 2 blocks the command and shows stderr to the agent.

import { readFileSync } from "node:fs";
import { join } from "node:path";

// Closed list of targets a quick run never runs.
const BLOCKED = new Set([
  "check",
  "check-test",
  "test",
  "test-unit",
  "test-integration",
  "e2e",
  "preflight-selftest",
  "test-baseline-fetch",
  "test-baseline-publish",
  "test-baseline-publish-locked",
]);

function runLevel(dir) {
  try {
    return readFileSync(join(dir, ".run-level"), "utf8").trim().split(/\s+/)[0];
  } catch {
    return "full";
  }
}

// Split a shell command into simple commands, then into words. Operators inside quotes
// (a `CMD="ruff check && ty check"` value) do not split, so a quoted value stays one word.
// Good enough for guarding, not a full parser.
function segments(command) {
  const out = [];
  let words = [];
  let word = "";
  let quote = null;
  const flush = () => {
    if (word) words.push(word);
    word = "";
  };
  const endSegment = () => {
    flush();
    out.push(words);
    words = [];
  };
  for (let i = 0; i < command.length; i++) {
    const c = command[i];
    if (quote) {
      if (c === quote) quote = null;
      else word += c;
    } else if (c === '"' || c === "'") {
      quote = c;
    } else if ((c === "&" || c === "|") && command[i + 1] === c) {
      endSegment();
      i++;
    } else if (c === ";" || c === "|" || c === "\n") {
      endSegment();
    } else if (/\s/.test(c)) {
      flush();
    } else {
      word += c;
    }
  }
  endSegment();
  return out;
}

// `preflight` is blocked only in its full form: FULL= set to anything, or PREFLIGHT_FULL= in front.
function fullPreflight(words) {
  return words.some((w) => /^(PREFLIGHT_)?FULL=./.test(w));
}

// Returns the targets of a make command, skipping options (and their values) and VAR=value.
function makeTargets(words) {
  const i = words.findIndex((w) => /(^|[\\/])(g|mingw32-)?make(\.exe)?$/i.test(w));
  if (i === -1) return [];
  const targets = [];
  for (let j = i + 1; j < words.length; j++) {
    const w = words[j];
    if (["-C", "-f", "--directory", "--file", "-j", "--jobs", "-I"].includes(w)) j++;
    else if (!w.startsWith("-") && !w.includes("=")) targets.push(w);
  }
  return targets;
}

let input = "";
process.stdin.on("data", (c) => (input += c));
process.stdin.on("end", () => {
  let event;
  try {
    event = JSON.parse(input);
  } catch {
    process.exit(0);
  }
  const command = event?.tool_input?.command ?? "";
  const dir = process.env.CLAUDE_PROJECT_DIR || event?.cwd || process.cwd();
  if (runLevel(dir) !== "quick") process.exit(0);
  for (const words of segments(command)) {
    const targets = makeTargets(words);
    let hit = targets.find((t) => BLOCKED.has(t));
    if (!hit && targets.includes("preflight") && fullPreflight(words)) hit = "preflight FULL=1";
    if (hit) {
      process.stderr.write(
        `BLOCKED by .claude/hooks/run-level-guard.mjs: 'make ${hit}' is not allowed at run level quick.\n` +
          `Command: ${command}\n` +
          "Quick runs only lint, type check, the changed files' tests and make security (AGENT-RULES.md → Run level). " +
          "Skip this command and continue: quick does not need it. Do not retry it or work around it, " +
          "and do not return blocked for it; list it under Not run as 'run level quick'.\n",
      );
      process.exit(2);
    }
  }
  process.exit(0);
});
