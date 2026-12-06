#!/usr/bin/env node
// The bundled Homebrew formula lock, written and compared (task 034.05, ADR 0019; the grammar and the
// rules: scripts/lib/brew-lock.mjs). Zero dependencies; Node >= 20.
//
// usage: node scripts/release/brew-lock.mjs --update [--api <dir>]
//        node scripts/release/brew-lock.mjs --drift [--api <dir>]
//
// Data: Homebrew's formula API, one GET per formula of
// https://formulae.brew.sh/api/formula/<name>.json (status 200, at most 4 MiB, 30 s each); with
// --api <dir>, the regular file <dir>/<name>.json instead (the tests' offline source). The closure
// per arch is openconnect plus its runtime dependencies (scripts/lib/brew-lock.mjs computeLock: the
// closed dependency-field table), every document from one homebrew-core commit (tap_git_head).
// --update: writes packaging/brew-lock.txt (temp file in packaging/, then rename) after every
//   document passed; same API data → the same bytes. Prints `brew-lock: <n> rows, core <sha>`.
// --drift: reads the lock, then compares each locked formula's version with Homebrew's stable:
//   a newer stable → `  <f> <lock> → <stable>` (+ ` (TLS stack)` for TLS_STACK); an older stable, a
//   formula entering or leaving the closure → `  note: …` lines (they do not fail). With
//   GITHUB_STEP_SUMMARY set (an absolute path, else exit 1) the same lines are appended there.
// Exit: 0 written / the lock is current; 1 a formula behind, a refused lock, a fetch or JSON error,
// or a write failure (each named); 2 usage.
import { appendFileSync, lstatSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { FORMULA_NAME, LOCK_PATH, TLS_STACK, computeLock, fetchDoc, formatLock, readLock, versionCompare } from '../lib/brew-lock.mjs';

const API = 'https://formulae.brew.sh/api/formula/';
const MAX_DOC_BYTES = 4 * 1024 * 1024;
const TIMEOUT_MS = 30000;
const USAGE = 'usage: node scripts/release/brew-lock.mjs --update [--api <dir>] | --drift [--api <dir>]';

function die(code, why) {
  process.stderr.write(`${code === 2 ? why : `brew-lock: ${why}`}\n`);
  process.exit(code);
}

const argv = process.argv.slice(2);
const mode = argv[0];
const ok = (mode === '--update' || mode === '--drift') && (argv.length === 1 || (argv.length === 3 && argv[1] === '--api' && argv[2] !== ''));
if (!ok) die(2, USAGE);
const apiDir = argv.length === 3 ? argv[2] : null;

/** One formula's API document (the file under --api, else the network). */
async function getDoc(name) {
  if (!FORMULA_NAME.test(name)) throw new Error('not a formula name');
  if (apiDir !== null) {
    const p = join(apiDir, `${name}.json`);
    let st;
    try {
      st = lstatSync(p);
    } catch {
      throw new Error(`no ${name}.json in ${apiDir}`);
    }
    if (!st.isFile()) throw new Error(`${p} is not a regular file`);
    if (st.size > MAX_DOC_BYTES) throw new Error(`the answer is larger than ${MAX_DOC_BYTES} bytes`);
    try {
      return JSON.parse(readFileSync(p, 'utf8'));
    } catch {
      throw new Error('the answer is not JSON');
    }
  }
  return fetchDoc(`${API}${encodeURIComponent(name)}.json`, { timeoutMs: TIMEOUT_MS, maxBytes: MAX_DOC_BYTES });
}

async function update() {
  let st = null;
  try {
    st = lstatSync(LOCK_PATH);
  } catch {
    st = null;
  }
  if (st && !st.isFile()) die(1, 'packaging/brew-lock.txt is not a regular file');
  let lock;
  try {
    lock = await computeLock(getDoc);
  } catch (e) {
    die(1, e.message);
  }
  const text = formatLock(lock);
  const tmp = `${LOCK_PATH}.${process.pid}.tmp`;
  try {
    writeFileSync(tmp, text, { flag: 'wx', mode: 0o644 });
    renameSync(tmp, LOCK_PATH);
  } catch {
    rmSync(tmp, { force: true });
    die(1, 'cannot write packaging/brew-lock.txt');
  }
  process.stdout.write(`brew-lock: ${lock.rows.length} rows, core ${lock.core}\n`);
}

async function drift() {
  const summary = process.env.GITHUB_STEP_SUMMARY;
  if (summary !== undefined && !isAbsolute(summary)) die(1, 'GITHUB_STEP_SUMMARY is not an absolute path');
  let lock;
  try {
    lock = readLock();
  } catch (e) {
    die(1, e.message);
  }
  let api;
  try {
    api = await computeLock(getDoc);
  } catch (e) {
    die(1, `cannot compare: ${e.message}`);
  }
  const locked = new Map(lock.rows.map((r) => [r.formula, r.version]));
  const stable = new Map(api.rows.map((r) => [r.formula, r.version]));
  const behind = [];
  const notes = [];
  for (const [f, v] of [...locked].sort(([a], [b]) => (a < b ? -1 : 1))) {
    if (!stable.has(f)) {
      notes.push(`note: ${f} ${v} leaves openconnect's closure`);
      continue;
    }
    const c = versionCompare(stable.get(f), v);
    if (c > 0) behind.push(`${f} ${v} → ${stable.get(f)}${TLS_STACK.includes(f) ? ' (TLS stack)' : ''}`);
    else if (c < 0) notes.push(`note: ${f} ${v}: Homebrew's stable ${stable.get(f)} is older than the lock`);
  }
  for (const [f, v] of [...stable].sort(([a], [b]) => (a < b ? -1 : 1))) if (!locked.has(f)) notes.push(`note: ${f} ${v} enters openconnect's closure`);
  const head =
    behind.length > 0
      ? `brew-lock: ${behind.length} formulae behind Homebrew's stable (lock core ${lock.core.slice(0, 12)}, Homebrew ${api.core.slice(0, 12)}):`
      : `brew-lock: the lock is current (${locked.size} formulae, core ${lock.core.slice(0, 12)})`;
  const lines = [...behind, ...notes];
  process.stdout.write(`${head}\n${lines.map((l) => `  ${l}\n`).join('')}`);
  if (summary !== undefined) {
    try {
      appendFileSync(summary, `${head}\n${lines.map((l) => `- ${l}\n`).join('')}`);
    } catch {
      die(1, 'cannot write GITHUB_STEP_SUMMARY');
    }
  }
  process.exit(behind.length > 0 ? 1 : 0);
}

if (mode === '--update') await update();
else await drift();
