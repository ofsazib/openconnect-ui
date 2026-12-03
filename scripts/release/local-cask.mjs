#!/usr/bin/env node
// The dry run's local cask (task 034.04, D5): the release workflow's `dry-install-test` job turns
// the cask `dry-cask` rendered (release download URLs, which a dry run never publishes) into one
// that installs the run's own zips. Zero dependencies; Node >= 20.
//
// usage: node scripts/release/local-cask.mjs <cask> <zip dir> <out>
// The cask must hold exactly one line equal to URL_LINE (the template's url line) and exactly one
// `  version "X.Y.Z"` line (scripts/lib/semver.mjs). The zip dir's realpath must match PLAIN_PATH
// (no quote, `#`, `{`, `\`, space or other character Ruby could read as code) and hold regular
// files (not symlinks) OpenConnect-UI-X.Y.Z-arm64.zip and OpenConnect-UI-X.Y.Z-x86_64.zip.
// Writes <out> (its parent created): the cask with only that line replaced by
// `  url "file://<realpath>/OpenConnect-UI-#{version}-#{arch}.zip"`; every sha256 line is kept, so
// brew still checks each zip against the hash the cask was rendered with.
// Prints `local-cask: <out>`. Exit: 0 written; 1 a refused cask or zip dir (named); 2 usage.
import { lstatSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { parseVersion } from '../lib/semver.mjs';

const URL_LINE = '  url "https://github.com/ofsazib/openconnect-ui/releases/download/v#{version}/OpenConnect-UI-#{version}-#{arch}.zip"';
const PLAIN_PATH = /^\/[A-Za-z0-9._/-]+$/;

function die(code, why) {
  process.stderr.write(`${why}\n`);
  process.exit(code);
}

const args = process.argv.slice(2);
if (args.length !== 3) die(2, 'usage: node scripts/release/local-cask.mjs <cask> <zip dir> <out>');
const [caskPath, zipDir, outPath] = args;

let text;
try {
  text = readFileSync(caskPath, 'utf8');
} catch {
  die(1, `local-cask: cannot read ${caskPath}`);
}
const lines = text.split('\n');
const urlAt = lines.flatMap((l, i) => (l === URL_LINE ? [i] : []));
if (urlAt.length !== 1) die(1, `local-cask: ${caskPath} must hold the release url line exactly once`);
const versions = lines.map((l) => /^ {2}version "([^"]*)"$/.exec(l)).filter(Boolean);
if (versions.length !== 1 || !parseVersion(versions[0][1])) die(1, `local-cask: ${caskPath} must hold one version "X.Y.Z" line`);
const version = versions[0][1];

let real;
try {
  real = realpathSync(zipDir);
  if (!lstatSync(real).isDirectory()) throw new Error('not a dir');
} catch {
  die(1, `local-cask: ${zipDir} is not a directory`);
}
if (!PLAIN_PATH.test(real) || real.split('/').includes('..')) die(1, `local-cask: ${real} is not a plain absolute path`);
for (const arch of ['arm64', 'x86_64']) {
  const name = `OpenConnect-UI-${version}-${arch}.zip`;
  let ok = false;
  try {
    ok = lstatSync(join(real, name)).isFile();
  } catch {
    ok = false;
  }
  if (!ok) die(1, `local-cask: ${zipDir} has no regular file ${name}`);
}
lines[urlAt[0]] = `  url "file://${real}/OpenConnect-UI-#{version}-#{arch}.zip"`;
mkdirSync(dirname(outPath), { recursive: true });
writeFileSync(outPath, lines.join('\n'));
process.stdout.write(`local-cask: ${outPath}\n`);
