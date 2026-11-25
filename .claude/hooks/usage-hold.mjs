// Shared helper for usage-gate.mjs and wait-for-reset.mjs. Returns epoch seconds the hold lasts until (0 = no hold).

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const STATE_DIR = join(dirname(fileURLToPath(import.meta.url)), "..", "state");
const THRESHOLD = Number(process.env.USAGE_HOLD_PERCENT) || 97;
const MARGIN_SECONDS = 120; // resume a little after the reset

function readJson(name) {
  try {
    return JSON.parse(readFileSync(join(STATE_DIR, name), "utf8"));
  } catch {
    return null;
  }
}

function manualHold() {
  try {
    const text = readFileSync(join(STATE_DIR, "hold-until.txt"), "utf8").trim();
    if (/^\d{9,}$/.test(text)) return Number(text);
    const ms = Date.parse(text);
    return Number.isNaN(ms) ? 0 : Math.floor(ms / 1000);
  } catch {
    return 0;
  }
}

export function holdUntil() {
  let until = manualHold();
  const usage = readJson("usage.json");
  if (usage && usage.used_percentage >= THRESHOLD && usage.resets_at > Date.now() / 1000) {
    until = Math.max(until, usage.resets_at + MARGIN_SECONDS);
  }
  return until;
}

export const fmt = (epoch) => new Date(epoch * 1000).toLocaleString();
