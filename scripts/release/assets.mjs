#!/usr/bin/env node
// The release assets (task 034 AC 2, plan G5). Zero dependencies; Node >= 20.
//
// usage: node scripts/release/assets.mjs sums <dir> --version X.Y.Z
//   <dir> holds exactly OpenConnect-UI-X.Y.Z-arm64.zip, OpenConnect-UI-X.Y.Z-x86_64.zip, each
//   zip's `<zip>.sha256` (one `<64 lower-case hex>  <zip name>` line, as `shasum -a 256` writes it)
//   and, from an earlier run, SHA256SUMS. Each zip's SHA-256 is recomputed and must equal its
//   .sha256 line; then SHA256SUMS is written: the two zips' lines, sorted by name. Prints
//   `assets: <dir>/SHA256SUMS`.
// usage: node scripts/release/assets.mjs verify <dir> --version X.Y.Z
//   <dir> holds exactly the two zips and SHA256SUMS (what the GitHub release must hold); SHA256SUMS
//   is exactly the two sorted lines of the two zips and each hash equals the zip's recomputed
//   SHA-256. Prints `assets: ok`.
// Every entry is read with lstat: a name outside the lists, a directory or a symlink fails.
// Exit: 0 pass; 1 a failed check (each named on stderr as `assets: …`); 2 usage.
import { createHash } from 'node:crypto';
import { lstatSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { format, parseVersion } from '../lib/semver.mjs';

const USAGE = 'usage: node scripts/release/assets.mjs <sums|verify> <dir> --version X.Y.Z';
function die(code, message) {
  process.stderr.write(`${message}\n`);
  process.exit(code);
}

const [mode, dir, flag, versionText, ...rest] = process.argv.slice(2);
if (!['sums', 'verify'].includes(mode) || !dir || flag !== '--version' || rest.length) die(2, USAGE);
const version = parseVersion(versionText);
if (!version) die(2, USAGE);

const ZIPS = ['arm64', 'x86_64'].map((a) => `OpenConnect-UI-${format(version)}-${a}.zip`).sort();
const allowed =
  mode === 'sums' ? [...ZIPS, ...ZIPS.map((z) => `${z}.sha256`), 'SHA256SUMS'] : [...ZIPS, 'SHA256SUMS'];
const required = mode === 'sums' ? [...ZIPS, ...ZIPS.map((z) => `${z}.sha256`)] : [...ZIPS, 'SHA256SUMS'];

const problems = [];
const seen = new Set();
for (const name of readdirSync(dir).sort()) {
  if (!allowed.includes(name)) {
    problems.push(`assets: ${name} is not a release file`);
    continue;
  }
  seen.add(name);
  if (!lstatSync(join(dir, name)).isFile()) {
    problems.push(`assets: ${name} is not a regular file`);
  }
}
for (const name of required) if (!seen.has(name)) problems.push(`assets: ${name} is missing`);
if (problems.length) die(1, problems.join('\n'));

const HEX = /^[0-9a-f]{64}$/;
const hashOf = (name) => createHash('sha256').update(readFileSync(join(dir, name))).digest('hex');
const lineOf = (name) => `${hashOf(name)}  ${name}\n`;

if (mode === 'sums') {
  for (const zip of ZIPS) {
    const text = readFileSync(join(dir, `${zip}.sha256`), 'utf8');
    const m = /^([^ ]+) {2}(.+)\n$/.exec(text);
    if (!m || !HEX.test(m[1]) || m[2] !== zip) {
      problems.push(`assets: ${zip}.sha256 is not one '<sha256>  ${zip}' line`);
    } else if (m[1] !== hashOf(zip)) {
      problems.push(`assets: ${zip}: its .sha256 does not match the zip`);
    }
  }
  if (problems.length) die(1, problems.join('\n'));
  writeFileSync(join(dir, 'SHA256SUMS'), ZIPS.map(lineOf).join(''));
  process.stdout.write(`assets: ${join(dir, 'SHA256SUMS')}\n`);
  process.exit(0);
}

const sums = readFileSync(join(dir, 'SHA256SUMS'), 'utf8');
const lines = sums.split('\n');
const parsed = lines.slice(0, -1).map((l) => /^([0-9a-f]{64}) {2}(.+)$/.exec(l));
if (
  lines.length !== 3 ||
  lines[2] !== '' ||
  parsed.some((m) => !m) ||
  parsed[0][2] !== ZIPS[0] ||
  parsed[1][2] !== ZIPS[1]
) {
  die(1, 'assets: SHA256SUMS is not exactly the 2 sorted lines of the two zips');
}
for (const m of parsed) {
  if (m[1] !== hashOf(m[2])) problems.push(`assets: ${m[2]}: SHA-256 does not match SHA256SUMS`);
}
if (problems.length) die(1, problems.join('\n'));
process.stdout.write('assets: ok\n');
