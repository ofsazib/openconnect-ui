#!/usr/bin/env node
// The release workflow's scan job (task 034 AC 6): searches a directory of downloaded job logs
// and artifacts for GitHub token shapes, so a token that escaped Actions' masking fails the run.
//
// usage: node scripts/release/scan-logs.mjs <dir>
// Walks <dir> (lstat; symlinks are not followed) and reads every regular file as bytes (latin1).
// A token shape is one of TOKEN_PREFIXES followed by at least 20 of [A-Za-z0-9_] (GitHub's
// fine-grained, classic, OAuth, user, server and refresh token formats). Contents inside a
// compressed file (a zip artifact) are not decompressed. Each hit prints
// `scan-logs: <relative path>:<line>: a GitHub token shape (<prefix>)`, never the value.
// Exit: 0 none (prints `scan-logs: <n> files, no token shapes`); 1 any hit; 2 usage or <dir>
// unreadable.
import { lstatSync, readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';

const TOKEN_PREFIXES = ['github_pat_', 'ghp_', 'gho_', 'ghu_', 'ghs_', 'ghr_'];
const SHAPE = new RegExp(`(${TOKEN_PREFIXES.join('|')})[A-Za-z0-9_]{20,}`, 'g');

const [dir, ...rest] = process.argv.slice(2);
if (!dir || rest.length) {
  process.stderr.write('usage: node scripts/release/scan-logs.mjs <dir>\n');
  process.exit(2);
}

const files = [];
function walk(d) {
  for (const name of readdirSync(d)) {
    const p = join(d, name);
    const st = lstatSync(p);
    if (st.isDirectory()) walk(p);
    else if (st.isFile()) files.push(p);
  }
}
try {
  if (!lstatSync(dir).isDirectory()) throw new Error('not a directory');
  walk(dir);
} catch (e) {
  process.stderr.write(`scan-logs: cannot read ${dir}: ${e.message}\n`);
  process.exit(2);
}

const hits = [];
for (const f of files.sort()) {
  const lines = readFileSync(f).toString('latin1').split('\n');
  lines.forEach((line, i) => {
    for (const m of line.matchAll(SHAPE)) {
      hits.push(`scan-logs: ${relative(dir, f)}:${i + 1}: a GitHub token shape (${m[1]})`);
    }
  });
}
if (hits.length) {
  process.stderr.write(`${hits.join('\n')}\n`);
  process.exit(1);
}
process.stdout.write(`scan-logs: ${files.length} files, no token shapes\n`);
