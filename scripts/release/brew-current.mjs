#!/usr/bin/env node
// The release build's Homebrew step (task 034.01 Part D, §8b Guard 4): brings <formula> and every
// formula of its closure (brew-closure.mjs: declared deps ∪ installed deps ∪ the formulae the bundle
// walk reaches, task 034.04) to Homebrew's stable version before
// `make bundle-openconnect`, whose third-party notices take each formula's licence, version and
// source URL from that stable version (packaging/bundle-openconnect.sh). Where the runner has no
// bottle of the stable version (gnutls, p11-kit and libunistring on the Intel runner), Homebrew
// builds it from source.
//
// usage: node scripts/release/brew-current.mjs [--no-update] <formula>
// Steps: `brew update` (skipped with --no-update: release.yml's `brew-cache.mjs key` ran the job's
// one `brew update`, so the formulae it hashed into the cache key are the ones installed here,
// task 034.04); then, with HOMEBREW_NO_AUTO_UPDATE=1: `brew install <formula>`; the closure
// (brew-closure.mjs: `brew deps --formula <formula>`, `brew deps --formula --installed <formula>`,
// `bash packaging/bundle-openconnect.sh --formulae`; each name must match FORMULA_NAME, the walk must
// exit 0 and name <formula>); `brew outdated --json=v2 --formula <closure…>`; when it names any (each
// one asked for): `brew upgrade --formula <those, sorted>` with
// HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK=1 (other formulae of the runner that depend on them are not
// rebuilt), then the walk again, whose new names join the closure (it only grows); `brew info
// --json=v2 --formula <closure…>`: for each, the newest installed version (compared part by part)
// without its `_<revision>` must equal versions.stable. Every brew call is an argv array run without a shell; brew's answers are parsed
// as JSON.
// With OCUI_BREW_SNAPSHOT set (release.yml, task 034.03): before any brew call, checks it is a file
// name (^[a-z0-9][a-z0-9-]*\.json$) and RUNNER_TEMP an absolute existing directory, and removes
// $RUNNER_TEMP/$OCUI_BREW_SNAPSHOT; after the stable check passes, writes there (temp file, then
// rename) {"formulae":[{name, license, versions:{stable}, urls:{stable:{url}}}…]} for each formula,
// copied from that one `brew info` answer. Unset: no snapshot.
// Prints `brew-current: <n> formulae at Homebrew's stable version (<m> upgraded)`.
// Exit: 0 all at stable; 1 a brew command or the bundle walk failed, the walk does not reach
// <formula>, an answer is malformed or a formula is not at stable (each names it), or the snapshot cannot be removed or written; 2 usage (no formula, more than one, an argument other than a leading --no-update, a name off FORMULA_NAME, or OCUI_BREW_SNAPSHOT set off its grammar or without an absolute existing RUNNER_TEMP).
import { spawnSync } from 'node:child_process';
import { renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { FORMULA_NAME, closure, union, walkFormulae } from './brew-closure.mjs';

function fail(why) {
  process.stderr.write(`brew-current: ${why}\n`);
  process.exit(1);
}

const argv = process.argv.slice(2);
const noUpdate = argv[0] === '--no-update';
const args = noUpdate ? argv.slice(1) : argv;
if (args.length !== 1 || !FORMULA_NAME.test(args[0])) {
  process.stderr.write('usage: node scripts/release/brew-current.mjs [--no-update] <formula>\n');
  process.exit(2);
}
const formula = args[0];

/** `$RUNNER_TEMP/$OCUI_BREW_SNAPSHOT`, or null when the variable is unset; anything else exits 2. */
function snapshotPath() {
  const name = process.env.OCUI_BREW_SNAPSHOT;
  if (name === undefined) return null;
  const dir = process.env.RUNNER_TEMP;
  let isDir = false;
  try {
    isDir = typeof dir === 'string' && isAbsolute(dir) && statSync(dir).isDirectory();
  } catch {
    isDir = false;
  }
  if (!/^[a-z0-9][a-z0-9-]*\.json$/.test(name) || !isDir) {
    process.stderr.write("brew-current: OCUI_BREW_SNAPSHOT must be a file name of the job's temp dir (RUNNER_TEMP)\n");
    process.exit(2);
  }
  return join(dir, name);
}
const snapshot = snapshotPath();
if (snapshot !== null) {
  // A snapshot of an earlier run never outlives a failed one; a directory or an entry that cannot
  // be removed refuses (force only silences a missing entry).
  try {
    rmSync(snapshot, { force: true });
  } catch {
    fail('cannot write the snapshot');
  }
}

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
if (!noUpdate) brew(['update']);
brew(['install', formula], quiet);
const first = closure(formula, (argv) => brew(argv, quiet), fail);
if (!first.walked.includes(formula)) fail(`the bundle walk does not reach ${formula}`);
let names = first.names;

const outdated = json(brew(['outdated', '--json=v2', '--formula', ...names], quiet), 'outdated').formulae.map((f) => f?.name);
for (const n of outdated) if (!names.includes(n)) fail(`brew outdated named '${n}', not one of the asked formulae`);
const upgrade = [...new Set(outdated)].sort();
if (upgrade.length > 0) {
  brew(['upgrade', '--formula', ...upgrade], { ...quiet, HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK: '1' });
  // An upgraded keg may load a formula the first walk did not reach: it joins the list (checked below).
  names = union(formula, [names, walkFormulae(fail)]);
}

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
if (snapshot !== null) {
  const formulae = names.map((n) => {
    const f = info.find((x) => x?.name === n);
    return { name: f.name, license: f.license, versions: { stable: f.versions.stable }, urls: { stable: { url: f.urls?.stable?.url } } };
  });
  const tmp = join(process.env.RUNNER_TEMP, `.${process.env.OCUI_BREW_SNAPSHOT}.${process.pid}.tmp`);
  try {
    writeFileSync(tmp, `${JSON.stringify({ formulae })}\n`, { flag: 'wx', mode: 0o644 });
    renameSync(tmp, snapshot);
  } catch {
    try {
      rmSync(tmp, { force: true });
    } catch {
      // the refusal below names the step
    }
    fail('cannot write the snapshot');
  }
}
process.stdout.write(`brew-current: ${names.length} formulae at Homebrew's stable version (${upgrade.length} upgraded)\n`);
