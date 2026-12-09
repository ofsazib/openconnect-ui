#!/usr/bin/env node
// scripts/bump-version.sh X.Y.Z (task 034, release step 1): sets `[workspace.package] version` of
// the workspace cargo finds from the cwd (`cargo locate-project --workspace`) to X.Y.Z and updates
// the workspace members' entries in Cargo.lock (`cargo update --workspace --offline`) and, task 049,
// in the Cargo.lock of each EXTRA_WORKSPACES workspace (crates/it: its own workspace, path
// dependencies on root members), by `cargo update --workspace --offline` there.
//
// Refused before any file changes:
//   exit 2  not exactly one argument; X.Y.Z not of scripts/lib/semver.mjs's grammar (so `1.2`,
//           `v1.2.3`, `1.2.3-x`, `01.2.3` are refused)
//   exit 1  the root Cargo.toml's [workspace.package] table does not hold exactly one
//           `version = "<v>"` line; <v> is not of the grammar; X.Y.Z is not greater than <v>;
//           an EXTRA_WORKSPACES Cargo.toml or Cargo.lock is missing or not a regular file
// After the edit, `cargo metadata --locked` (a full resolve, which reads the lock) must pass in the
// root and in each extra workspace, every root member that reported <v> before must report X.Y.Z,
// and every such member an extra workspace's resolve lists must be at X.Y.Z there (the parsed
// checks that the edit did what it says); otherwise Cargo.toml and every Cargo.lock written are
// restored and it exits 1. Prints `bump-version: <v> -> X.Y.Z`.
import { lstatSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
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

/** Workspaces outside the root one whose Cargo.lock lists root members (closed list, relative to the root). */
const EXTRA_WORKSPACES = ['crates/it'];

function cargo(cargoArgs, cwd) {
  // A full `cargo metadata` of the real workspace is several MB (execFileSync's default buffer is 1 MiB).
  return execFileSync('cargo', cargoArgs, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 256 * 1024 * 1024 });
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

for (const ws of EXTRA_WORKSPACES) {
  for (const f of ['Cargo.toml', 'Cargo.lock']) {
    let ok = false;
    try {
      ok = lstatSync(join(root, ws, f)).isFile();
    } catch {
      ok = false;
    }
    if (!ok) die(1, `bump-version: ${ws}/${f} is missing or not a regular file`);
  }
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
const extraLocks = EXTRA_WORKSPACES.map((ws) => [ws, join(root, ws, 'Cargo.lock')]).map(([ws, p]) => [ws, p, readFileSync(p, 'utf8')]);
const restore = (why) => {
  writeFileSync(manifest, toml);
  writeFileSync(lockPath, lock);
  for (const [, p, text] of extraLocks) writeFileSync(p, text);
  die(1, `bump-version: ${why}; Cargo.toml and the Cargo.lock files restored`);
};
/** Package name → version of a full `cargo metadata --locked` in `cwd`. */
const resolved = (cwd) => new Map(JSON.parse(cargo(['metadata', '--format-version', '1', '--locked', '--offline'], cwd)).packages.map((p) => [p.name, p.version]));

lines[hits[0]] = lines[hits[0]].replace(`"${format(current)}"`, `"${format(next)}"`);
writeFileSync(manifest, lines.join('\n'));
try {
  cargo(['update', '--workspace', '--offline'], root);
  resolved(root);
} catch (e) {
  restore(`cargo failed: ${String(e.stderr || e.message).trim()}`);
}
const after = new Map(memberVersions());
const wrong = inheriting.filter((n) => after.get(n) !== format(next));
if (wrong.length) restore(`members not at ${format(next)}: ${wrong.join(', ')}`);
for (const [ws] of extraLocks) {
  const cwd = join(root, ws);
  let pkgs;
  try {
    cargo(['update', '--workspace', '--offline'], cwd);
    pkgs = resolved(cwd);
  } catch (e) {
    restore(`cargo failed in ${ws}: ${String(e.stderr || e.message).trim()}`);
  }
  const stale = inheriting.filter((n) => pkgs.has(n) && pkgs.get(n) !== format(next));
  if (stale.length) restore(`${ws}: members not at ${format(next)}: ${stale.join(', ')}`);
}
process.stdout.write(`bump-version: ${format(current)} -> ${format(next)}\n`);
