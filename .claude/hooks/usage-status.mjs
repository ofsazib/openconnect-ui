// Status line command: shows plan usage and records it for the usage gate.
//
// Claude Code passes session JSON on stdin. For claude.ai Pro/Max plans it includes
// rate_limits.five_hour.{used_percentage, resets_at}. We save that to .claude/state/usage.json
// so .claude/hooks/usage-gate.mjs can pause new agent steps near the limit.
// Nothing here ever fails the status line: on any error it prints a short text and exits 0.

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const STATE_DIR = join(dirname(fileURLToPath(import.meta.url)), "..", "state");

let raw = "";
for await (const chunk of process.stdin) raw += chunk;

let line = "usage: n/a";
try {
  const data = JSON.parse(raw);
  const win = data?.rate_limits?.five_hour;
  const ctx = data?.context_window?.used_percentage;
  if (win && typeof win.used_percentage === "number") {
    const used = Math.round(win.used_percentage);
    const resetsAt = Number(win.resets_at) || 0;
    mkdirSync(STATE_DIR, { recursive: true });
    writeFileSync(
      join(STATE_DIR, "usage.json"),
      JSON.stringify({ used_percentage: win.used_percentage, resets_at: resetsAt, updated_at: Math.floor(Date.now() / 1000) }),
    );
    const at = resetsAt ? new Date(resetsAt * 1000).toTimeString().slice(0, 5) : "?";
    line = `5h limit ${used}% (resets ${at})` + (typeof ctx === "number" ? ` · context ${Math.round(ctx)}%` : "");
  } else if (typeof ctx === "number") {
    line = `context ${Math.round(ctx)}% · plan usage not reported`;
  }
} catch {
  // keep the default line
}
process.stdout.write(line + "\n");
