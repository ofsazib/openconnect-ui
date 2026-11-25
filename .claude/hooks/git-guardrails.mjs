// PreToolUse hook for Bash and PowerShell: enforces the agent git rules in .claude/ORCHESTRATION.md.
//
// - Agents push only to task/* branches. No force-push, no --delete, no --all/--mirror/--tags.
// - No merge or rebase except while on a task/* branch (rebasing a task branch on origin/<base> is allowed).
// - No reset --hard, clean -f, branch -d/-D, checkout ./restore . (discarding work).
// - Through the host CLI (its mr/pr commands and its api command):
//   - no approving a review request (approve, review --approve, or through the API);
//   - merging one only from a task/* branch, never with branch deletion, never with --admin, never
//     naming the base or release branch (base -> release is a human merge), never through the API;
//   - no opening one into the release branch;
//   - no deleting a remote branch or the repository.
//
// The manifest (.claude/keel.json, next to this folder) supplies vcs.host (the request word in
// messages), vcs.base and vcs.release, read on every run, so the hook itself is never rendered.
// Both hosts' CLIs are checked whatever the host. A missing or broken manifest keeps every rule
// except the two that need the branch names.
//
// Humans are not affected: this only runs on commands Claude Code executes.
// Exit 2 blocks the command and shows stderr to the agent.

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const TASK_BRANCH = /^task\/[\w.-]+$/;

function manifest() {
  try {
    const m = JSON.parse(readFileSync(join(dirname(fileURLToPath(import.meta.url)), "..", "keel.json"), "utf8"));
    return m?.vcs ?? {};
  } catch {
    return {};
  }
}

const vcs = manifest();
// The request noun each host's CLI uses (mr / pr); upper-cased, it is the word in messages.
const NOUN = { gitlab: "mr", github: "pr" };
const REQ = (NOUN[vcs.host] ?? "mr/pr").toUpperCase();
const BASE = vcs.base ?? (vcs.host ? "dev" : null);
const RELEASE = vcs.release ?? (vcs.host ? "staging" : null);
const PROTECTED = [BASE, RELEASE].filter(Boolean);

function block(reason, command) {
  process.stderr.write(
    `BLOCKED by .claude/hooks/git-guardrails.mjs: ${reason}\nCommand: ${command}\n` +
      "Agents may only push to task/* branches and never approve, force-push or delete, and merge only " +
      `their own task ${REQ} into ${BASE ?? "the base branch"}. ` +
      "If a human needs to do this, stop and tell them the exact command to run.\n",
  );
  process.exit(2);
}

function currentBranch(cwd) {
  try {
    return execFileSync("git", ["rev-parse", "--abbrev-ref", "HEAD"], { cwd, encoding: "utf8" }).trim();
  } catch {
    return "";
  }
}

// Split a shell command into simple commands, then into words. Operators inside quotes do not
// split. Good enough for guarding, not a full parser.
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
    } else if (c === ";" || c === "|" || c === "&" || c === "\n" || c === "(" || c === ")" || c === "`") {
      endSegment();
    } else if (/\s/.test(c)) {
      flush();
    } else {
      word += c;
    }
  }
  endSegment();
  // A script handed to a shell (bash -c "…", sh -lc '…', eval …) is checked as commands too.
  for (const words of [...out]) {
    const sh = words.findIndex((w) => /(^|[\\/])(bash|sh|zsh|dash)$/.test(w));
    if (sh !== -1) {
      const c = words.findIndex((w, k) => k > sh && /^-[a-z]*c[a-z]*$/.test(w));
      if (c !== -1 && words[c + 1]) out.push(...segments(words[c + 1]));
    }
    const ev = words.indexOf("eval");
    if (ev !== -1) out.push(...segments(words.slice(ev + 1).join(" ")));
  }
  return out;
}

// Returns { sub, args } for a git command, skipping global options like -C <dir> and -c <k=v>.
function parseGit(words) {
  const i = words.findIndex((w) => /(^|[\\/])git(\.exe)?$/i.test(w));
  if (i === -1) return null;
  let j = i + 1;
  while (j < words.length && words[j].startsWith("-")) {
    j += ["-C", "-c", "--git-dir", "--work-tree"].includes(words[j]) ? 2 : 1;
  }
  return j < words.length ? { sub: words[j], args: words.slice(j + 1) } : null;
}

// Returns { req, noun, verb, args } for a host CLI command (<cli> mr merge ..., <cli> pr merge ..., <cli> api ...);
// req is the request noun that CLI uses.
function parseCli(words) {
  const i = words.findIndex((w) => /(^|[\\/])g(lab|h)(\.exe)?$/i.test(w));
  if (i === -1) return null;
  const req = /lab(\.exe)?$/i.test(words[i]) ? NOUN.gitlab : NOUN.github;
  const rest = words.slice(i + 1);
  const pos = rest.filter((w) => !w.startsWith("-"));
  return { req, noun: pos[0] ?? "", verb: pos[1] ?? "", args: rest };
}

function checkPush(args, branch, command) {
  const forbidden = ["--force", "-f", "--force-with-lease", "--force-if-includes", "--delete", "-d", "--mirror", "--all", "--tags", "--prune"];
  for (const a of args) {
    if (forbidden.some((f) => a === f || a.startsWith(`${f}=`))) block(`'git push ${a}' is not allowed`, command);
  }
  const positional = args.filter((a) => !a.startsWith("-"));
  const refspecs = positional.slice(1); // first positional is the remote
  if (refspecs.length === 0) {
    if (!TASK_BRANCH.test(branch)) block(`current branch '${branch || "unknown"}' is not a task/* branch`, command);
    return;
  }
  for (const spec of refspecs) {
    if (spec.startsWith("+")) block("force refspec (+) is not allowed", command);
    if (spec.startsWith(":")) block("deleting a remote branch is not allowed", command);
    let dst = spec.includes(":") ? spec.split(":")[1] : spec;
    if (dst === "HEAD") dst = branch;
    dst = dst.replace(/^refs\/heads\//, "");
    if (!TASK_BRANCH.test(dst)) block(`push target '${dst}' is not a task/* branch`, command);
  }
}

function checkGit({ sub, args }, branch, command) {
  switch (sub) {
    case "push":
      return checkPush(args, branch, command);
    case "pull":
      if (args.includes("--ff-only")) return; // fast-forward sync is always safe
    // falls through: any other pull merges or rebases
    case "merge":
    case "rebase":
      if (!TASK_BRANCH.test(branch)) block(`'git ${sub}' is only allowed while on a task/* branch (on '${branch}'); use 'git pull --ff-only' to sync a shared branch`, command);
      return;
    case "reset":
      if (args.includes("--hard")) block("'git reset --hard' discards work", command);
      return;
    case "clean":
      if (args.some((a) => /^-\w*f/.test(a) || a === "--force")) block("'git clean -f' deletes files", command);
      return;
    case "branch":
      if (args.some((a) => ["-d", "-D", "--delete"].includes(a))) block("deleting branches is not allowed", command);
      return;
    case "checkout":
    case "restore":
      if (args.includes(".")) block(`'git ${sub} .' discards work`, command);
      return;
  }
}

const flagValue = (args, names) => {
  for (let k = 0; k < args.length; k++) {
    for (const n of names) {
      if (args[k] === n) return args[k + 1] ?? "";
      if (args[k].startsWith(`${n}=`)) return args[k].slice(n.length + 1);
    }
  }
  return null;
};

function checkCli({ req, noun, verb, args }, branch, command) {
  if (noun === "api") {
    const text = args.join(" ");
    const method = (flagValue(args, ["-X", "--method"]) ?? "").toUpperCase();
    if (/\/merge(\b|$)|mergePullRequest|enablePullRequestAutoMerge/.test(text)) block(`merging a ${REQ} through the API is a human step`, command);
    if (/\/(approve|approvals)(\b|$)/.test(text) || /event=APPROVE\b/i.test(text)) block(`approving a ${REQ} is a human step`, command);
    if ((method === "DELETE" && /(git\/refs|\/branches\/)/.test(text)) || /deleteRef\b/.test(text)) block("deleting a branch through the API is not allowed", command);
    const endpoint = args.find((a) => /^\/?(repos|projects)\//.test(a)) ?? "";
    if ((method === "DELETE" && /^\/?(repos\/[^/]+\/[^/]+|projects\/[^/]+)\/?$/.test(endpoint)) || /deleteRepository\b/.test(text)) block("deleting a repository is not allowed", command);
    return;
  }
  if (noun === "repo" && verb === "delete") block("deleting a repository is not allowed", command);
  if (noun !== req) return;
  if (verb === "approve") block(`approving a ${REQ} is a human step`, command);
  if (verb === "review" && args.some((a) => a === "--approve" || a === "-a")) block(`approving a ${REQ} is a human step`, command);
  if (verb === "create" && RELEASE) {
    const target = flagValue(args, req === NOUN.gitlab ? ["--target-branch", "-b"] : ["--base", "-B"]);
    if (target === RELEASE) block(`opening a ${REQ} into '${RELEASE}' is a human step (agents open ${REQ}s into '${BASE}')`, command);
  }
  if (verb === "merge") {
    if (!TASK_BRANCH.test(branch)) block(`${REQ} merge is only allowed while on a task/* branch (on '${branch || "unknown"}')`, command);
    if (args.some((a) => ["--remove-source-branch", "--delete-branch", "-d"].includes(a) || /^--(remove-source-branch|delete-branch)=(true|1)?$/.test(a))) block("merging with branch deletion is not allowed", command);
    if (args.includes("--admin")) block("merging with --admin (bypassing branch protection) is not allowed", command);
    const pos = args.filter((a) => !a.startsWith("-")).slice(2);
    const named = pos.find((a) => PROTECTED.includes(a));
    if (named) block(`merging the ${REQ} of '${named}' is a human step`, command);
  }
}

let input = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (c) => (input += c));
process.stdin.on("end", () => {
  let data;
  try {
    data = JSON.parse(input);
  } catch {
    process.exit(0);
  }
  const command = data?.tool_input?.command ?? "";
  if (!command) process.exit(0);
  const branch = currentBranch(data.cwd || process.cwd());

  for (const words of segments(command)) {
    const git = parseGit(words);
    if (git) checkGit(git, branch, command);
    const cli = parseCli(words);
    if (cli) checkCli(cli, branch, command);
  }
  process.exit(0);
});
