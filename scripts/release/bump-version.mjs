#!/usr/bin/env node
// scripts/bump-version.sh X.Y.Z (task 034, release step 1): sets `[workspace.package] version` of
// the workspace cargo finds from the cwd (`cargo locate-project --workspace`) to X.Y.Z and updates
// the workspace members' entries in Cargo.lock (`cargo update --workspace --offline`).
//
// Refused before any file changes:
//   exit 2  not exactly one argument; X.Y.Z not of scripts/lib/semver.mjs's grammar (so `1.2`,
//           `v1.2.3`, `1.2.3-x`, `01.2.3` are refused)
//   exit 1  the root Cargo.toml's [workspace.package] table does not hold exactly one
//           `version = "<v>"` line; <v> is not of the grammar; X.Y.Z is not greater than <v>
// After the edit, `cargo metadata --locked` must report X.Y.Z for every workspace member that
// reported <v> before (the parsed check that the one-line edit did what it says); otherwise both
// files are restored and it exits 1. Prints `bump-version: <v> -> X.Y.Z`.
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { execFileSync } from 'node:child_process';
import { compare, format, parseVersion } from '../lib/semver.mjs';

function die(code, message) {
  process.stderr.write(`${message}\n`);
  process.exit(code);
}

const args = process.argv.slice(2);
if (args.length !== 1) die(2, 'usage: scripts/bump-version.sh X.Y.Z');
const next = parseVersion(args[0]);
if (!next) die(2, `bump-version: '${args[0]}' is not a version X.Y.Z`);

function cargo(cargoArgs, cwd) {
  return execFileSync('cargo', cargoArgs, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
}

let manifest;
try {
  manifest = JSON.parse(cargo(['locate-project', '--workspace', '--message-format', 'json'])).root;
} catch (e) {
  die(1, `bump-version: no cargo workspace here (${String(e.stderr || e.message).trim()})`);
}
const root = dirname(manifest);
const lockPath = `${root}/Cargo.lock`;
const toml = readFileSync(manifest, 'utf8');

// The [workspace.package] table: from its header line to the next table header.
const lines = toml.split('\n');
const hits = [];
let inTable = false;
for (let i = 0; i < lines.length; i++) {
  const t = lines[i].trim();
  if (t.startsWith('[')) {
    inTable = t === '[workspace.package]';
    continue;
  }
  if (inTable && /^version\s*=/.test(t)) hits.push(i);
}
if (hits.length !== 1) {
  die(1, `bump-version: [workspace.package] must hold exactly one version line (found ${hits.length})`);
}
const m = /^version\s*=\s*"([^"]*)"\s*$/.exec(lines[hits[0]].trim());
const current = m && parseVersion(m[1]);
if (!current) die(1, `bump-version: [workspace.package] version is not a version X.Y.Z: ${lines[hits[0]].trim()}`);
if (compare(next, current) <= 0) {
  die(1, `bump-version: ${format(next)} is not greater than ${format(current)}`);
}

function memberVersions() {
  const meta = JSON.parse(cargo(['metadata', '--no-deps', '--format-version', '1', '--offline'], root));
  const ids = new Set(meta.workspace_members);
  return meta.packages.filter((p) => ids.has(p.id)).map((p) => [p.name, p.version]);
}

const inheriting = memberVersions()
  .filter(([, v]) => v === format(current))
  .map(([n]) => n);
const lock = readFileSync(lockPath, 'utf8');
const restore = (why) => {
  writeFileSync(manifest, toml);
  writeFileSync(lockPath, lock);
  die(1, `bump-version: ${why}; Cargo.toml and Cargo.lock restored`);
};

lines[hits[0]] = lines[hits[0]].replace(`"${format(current)}"`, `"${format(next)}"`);
writeFileSync(manifest, lines.join('\n'));
try {
  cargo(['update', '--workspace', '--offline'], root);
  cargo(['metadata', '--no-deps', '--format-version', '1', '--locked', '--offline'], root);
} catch (e) {
  restore(`cargo failed: ${String(e.stderr || e.message).trim()}`);
}
const after = new Map(memberVersions());
const wrong = inheriting.filter((n) => after.get(n) !== format(next));
if (wrong.length) restore(`members not at ${format(next)}: ${wrong.join(', ')}`);
process.stdout.write(`bump-version: ${format(current)} -> ${format(next)}\n`);
