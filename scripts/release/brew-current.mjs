#!/usr/bin/env node
// The release build's Homebrew step (task 034.01 Part D, §8b Guard 4): brings <formula> and every
// formula of its installed dependency closure to Homebrew's stable version before
// `make bundle-openconnect`, whose third-party notices take each formula's licence, version and
// source URL from that stable version (packaging/bundle-openconnect.sh). Where the runner has no
// bottle of the stable version (gnutls, p11-kit and libunistring on the Intel runner), Homebrew
// builds it from source.
//
// usage: node scripts/release/brew-current.mjs <formula>
// Steps: `brew update`; then, with HOMEBREW_NO_AUTO_UPDATE=1: `brew install <formula>`;
// `brew deps --formula --installed <formula>` (each name must match FORMULA_NAME);
// `brew outdated --json=v2 --formula <formula> <deps…>`; when it names any (each one asked for):
// `brew upgrade --formula <those, sorted>` with HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK=1 (other
// formulae of the runner that depend on them are not rebuilt); `brew info --json=v2 --formula
// <formula> <deps…>`: for each, the newest installed version (compared part by part) without its `_<revision>` must equal
// versions.stable. Every brew call is an argv array run without a shell; brew's answers are parsed
// as JSON.
// Prints `brew-current: <n> formulae at Homebrew's stable version (<m> upgraded)`.
// Exit: 0 all at stable; 1 a brew command failed, an answer is malformed or a formula is not at
// stable (each names it); 2 usage (no formula, more than one, or a name off FORMULA_NAME).
import { spawnSync } from 'node:child_process';

const FORMULA_NAME = /^[a-z0-9][a-z0-9@+._-]*$/;

function fail(why) {
  process.stderr.write(`brew-current: ${why}\n`);
  process.exit(1);
}

const args = process.argv.slice(2);
if (args.length !== 1 || !FORMULA_NAME.test(args[0])) {
  process.stderr.write('usage: node scripts/release/brew-current.mjs <formula>\n');
  process.exit(2);
}
const formula = args[0];

/** stdout of `brew <argv>` (stderr passed through), or exit 1 naming the subcommand. */
function brew(argv, env = {}) {
  const r = spawnSync('brew', argv, {
    env: { ...process.env, ...env },
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  if (r.status !== 0) fail(`brew ${argv[0]} failed`);
  return r.stdout;
}

function json(text, what) {
  try {
    const v = JSON.parse(text);
    if (v !== null && typeof v === 'object' && Array.isArray(v.formulae)) return v;
  } catch {
    // reported below
  }
  return fail(`brew ${what} answered malformed JSON`);
}

const quiet = { HOMEBREW_NO_AUTO_UPDATE: '1' };
brew(['update']);
brew(['install', formula], quiet);
const deps = brew(['deps', '--formula', '--installed', formula], quiet)
  .split('\n')
  .filter((l) => l !== '');
for (const d of deps) if (!FORMULA_NAME.test(d)) fail(`dependency name '${d}' is not a formula name`);
const names = [formula, ...deps];

const outdated = json(brew(['outdated', '--json=v2', '--formula', ...names], quiet), 'outdated').formulae.map((f) => f?.name);
for (const n of outdated) if (!names.includes(n)) fail(`brew outdated named '${n}', not one of the asked formulae`);
const upgrade = [...new Set(outdated)].sort();
if (upgrade.length > 0) brew(['upgrade', '--formula', ...upgrade], { ...quiet, HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK: '1' });

const info = json(brew(['info', '--json=v2', '--formula', ...names], quiet), 'info').formulae;
const isVersion = (v) => typeof v === 'string' && v !== '';
/** Compares two Homebrew versions part by part (digit runs numerically, other parts as text). */
function versionCompare(a, b) {
  const pa = a.split(/[._-]/);
  const pb = b.split(/[._-]/);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const x = pa[i] ?? '';
    const y = pb[i] ?? '';
    if (x === y) continue;
    if (/^[0-9]+$/.test(x) && /^[0-9]+$/.test(y)) return Number(x) - Number(y);
    return x < y ? -1 : 1;
  }
  return 0;
}
for (const n of names) {
  const f = info.find((x) => x?.name === n);
  const installed = Array.isArray(f?.installed) ? f.installed.map((i) => i?.version).filter(isVersion) : [];
  if (!f || installed.length === 0) fail(`brew info has no installed ${n}`);
  const stable = f.versions?.stable;
  if (!isVersion(stable)) fail('brew info answered malformed JSON');
  const newest = installed.reduce((a, b) => (versionCompare(b, a) > 0 ? b : a));
  if (newest.replace(/_[0-9]+$/, '') !== stable) fail(`${n} installed ${newest}, Homebrew's stable is ${stable}`);
}
process.stdout.write(`brew-current: ${names.length} formulae at Homebrew's stable version (${upgrade.length} upgraded)\n`);
