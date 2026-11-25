// Run as a background command: exits when no usage hold is active any more. Uses no model tokens.
// Re-reads the hold every 30 seconds, so a manual change to .claude/state/hold-until.txt takes effect.

import { holdUntil, fmt } from "./usage-hold.mjs";

const first = holdUntil();
if (first > Date.now() / 1000) console.log(`holding until ${fmt(first)}`);
while (holdUntil() > Date.now() / 1000) await new Promise((r) => setTimeout(r, 30_000));
console.log(`hold over at ${fmt(Date.now() / 1000)}`);
