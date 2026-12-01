#!/usr/bin/env node
// The code map: one line per source file, `path: Symbol, Symbol, …`, so an agent finds the files a
// task touches by searching names instead of listing and opening folders. The map is cached in
// <checkout root>/.codemap.json (git-ignored, per checkout) and refreshed for changed files on
// every call, so it is never stale and never committed.
//
// usage: node scripts/codemap.mjs TERM...   the lines whose path or a symbol contains any TERM
//                                             (any letter case), most terms matched first
//        node scripts/codemap.mjs           a folder overview: source files per folder
//        node scripts/codemap.mjs --all     the whole map
// Prints at most LIMIT lines (--all: no limit) and `codemap: <n> more` on stderr past it.
// Exits 0, or 2 when git cannot run. Zero dependencies; Node >= 20; runs on the host.
import { readFileSync, writeFileSync, statSync, renameSync } from 'node:fs';
import { extname, join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';

export const LIMIT = 80;
const MAX_SYMBOLS = 8;
const MAX_BYTES = 512 * 1024;
const CACHE = '.codemap.json';
const VERSION = 1;

// Top-level names per file type: what other code imports or calls. Never private (`_name`) ones.
const JS = [
  /^export\s+(?:default\s+)?(?:declare\s+)?(?:async\s+)?(?:abstract\s+)?(?:function\*?|class|const|let|var|interface|type|enum)\s+([A-Za-z_$][\w$]*)/gm,
  /^export\s*\{([^}]*)\}/gm,
];
const RULES = {
  js: JS,
  py: [/^(?:async\s+)?def\s+([A-Za-z]\w*)/gm, /^class\s+([A-Za-z]\w*)/gm],
  go: [/^func\s+(?:\([^)]*\)\s*)?([A-Z]\w*)/gm, /^type\s+([A-Z]\w*)/gm],
  rs: [/^\s{0,4}pub(?:\([^)]*\))?\s+(?:async\s+)?(?:unsafe\s+)?(?:fn|struct|enum|trait|type|mod|const|static)\s+([A-Za-z]\w*)/gm],
  dart: [/^(?:(?:abstract|sealed|final|base|interface)\s+)*(?:class|mixin|enum|extension)\s+([A-Za-z]\w*)/gm],
  tf: [/^(?:resource|data)\s+"([^"]+)"\s+"([^"]+)"/gm, /^(?:module|variable|output)\s+"([^"]+)"/gm],
};
const KIND = {
  '.js': 'js', '.jsx': 'js', '.mjs': 'js', '.cjs': 'js', '.ts': 'js', '.tsx': 'js', '.mts': 'js', '.cts': 'js', '.vue': 'js', '.svelte': 'js',
  '.py': 'py', '.go': 'go', '.rs': 'rs', '.dart': 'dart', '.tf': 'tf',
};
// Generated or vendored code: listed by nobody, read by nobody.
const SKIP = /(^|\/)(node_modules|vendor|dist|build|target|\.dart_tool|\.next|\.nuxt|coverage|__pycache__|\.terraform)\/|\.(min|gen|g|freezed|pb)\.\w+$|_pb2\.py$|\.d\.ts$/;

/** The symbols one file declares, in source order, without repeats. */
export function symbolsOf(path, text) {
  const kind = KIND[extname(path)];
  if (!kind) return null;
  const out = [];
  for (const re of RULES[kind]) {
    for (const m of text.matchAll(re)) {
      if (kind === 'tf') out.push(m.slice(1).filter(Boolean).join('.'));
      else if (re === JS[1]) for (const part of m[1].split(',')) {
        const name = part.trim().split(/\s+as\s+/).pop().trim();
        if (/^[A-Za-z$][\w$]*$/.test(name) && name !== 'default') out.push(name);
      }
      else out.push(m[1]);
    }
  }
  return [...new Set(out)].filter((s) => !s.startsWith('_'));
}

const line = (path, syms) =>
  syms.length === 0 ? path
    : `${path}: ${syms.slice(0, MAX_SYMBOLS).join(', ')}${syms.length > MAX_SYMBOLS ? ` (+${syms.length - MAX_SYMBOLS})` : ''}`;

/** The map for the checkout at `root`: [{ path, syms }], sorted by path. Refreshes the cache. */
export function buildMap(root) {
  const listed = execFileSync('git', ['ls-files', '-z', '--cached', '--others', '--exclude-standard'], { cwd: root, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 })
    .split('\0').filter((p) => p && KIND[extname(p)] && !SKIP.test(p));
  let old = {};
  try {
    const c = JSON.parse(readFileSync(join(root, CACHE), 'utf8'));
    if (c.version === VERSION) old = c.files;
  } catch { /* none yet, or unreadable: rebuild */ }
  const files = {};
  for (const path of [...new Set(listed)].sort()) {
    let st;
    try { st = statSync(join(root, path)); } catch { continue; } // deleted, not yet staged
    if (!st.isFile() || st.size > MAX_BYTES) continue;
    const prev = old[path];
    if (prev && prev.mtime === st.mtimeMs && prev.size === st.size) { files[path] = prev; continue; }
    files[path] = { mtime: st.mtimeMs, size: st.size, syms: symbolsOf(path, readFileSync(join(root, path), 'utf8')) ?? [] };
  }
  try {
    const tmp = join(root, `${CACHE}.${process.pid}`);
    writeFileSync(tmp, JSON.stringify({ version: VERSION, files }));
    renameSync(tmp, join(root, CACHE));
  } catch { /* a read-only checkout still gets its answer */ }
  return Object.entries(files).map(([path, f]) => ({ path, syms: f.syms }));
}

/** The lines to print for `args` (terms, `--all`, or nothing). */
export function query(map, args) {
  if (args.includes('--all')) return { lines: map.map((f) => line(f.path, f.syms)), more: 0 };
  const terms = args.map((t) => t.toLowerCase()).filter(Boolean);
  if (terms.length === 0) {
    const dirs = new Map();
    for (const { path } of map) {
      const dir = path.split('/').slice(0, -1).slice(0, 3).join('/') || '.';
      dirs.set(dir, (dirs.get(dir) ?? 0) + 1);
    }
    const lines = [...dirs].map(([d, n]) => `${d}/ ${n} file${n === 1 ? '' : 's'}`);
    return { lines: lines.slice(0, LIMIT), more: Math.max(0, lines.length - LIMIT) };
  }
  const hits = [];
  for (const f of map) {
    const hay = [f.path.toLowerCase(), ...f.syms.map((s) => s.toLowerCase())];
    const score = terms.filter((t) => hay.some((h) => h.includes(t))).length;
    if (score > 0) hits.push({ score, text: line(f.path, f.syms) });
  }
  hits.sort((a, b) => b.score - a.score || (a.text < b.text ? -1 : 1));
  return { lines: hits.slice(0, LIMIT).map((h) => h.text), more: Math.max(0, hits.length - LIMIT) };
}

export function main(args, { cwd = process.cwd(), out = process.stdout, err = process.stderr } = {}) {
  let root;
  try {
    root = execFileSync('git', ['rev-parse', '--show-toplevel'], { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  } catch {
    err.write('codemap: not a git checkout\n');
    return 2;
  }
  const { lines, more } = query(buildMap(root), args);
  out.write(lines.map((l) => `${l}\n`).join(''));
  if (lines.length === 0) err.write('codemap: no match; try a shorter or other term\n');
  if (more > 0) err.write(`codemap: ${more} more; add a term to narrow\n`);
  return 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) process.exit(main(process.argv.slice(2)));
