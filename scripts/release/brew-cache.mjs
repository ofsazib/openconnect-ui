#!/usr/bin/env node
// The release build's Homebrew keg cache (task 034.04, §8b Guard B; keyed by the lock, task 034.05).
// Zero dependencies; Node >= 20. release.yml's build job runs, in order: brew-install.mjs tap →
// `key` → actions/cache/restore (exact key, path .ocui-brew-cache) → `restore` → brew-install.mjs
// install → … every build guard … → `stage` →
// actions/cache/save. Each subcommand refuses unless CI=true and GITHUB_ACTIONS=true (exit 2): it
// changes the runner's Homebrew. Every brew call is an argv array run without a shell, with
// PINNED_ENV (scripts/lib/brew-lock.mjs: no auto-update, formulae from the pinned tap); brew's
// answers are parsed as JSON; formula names must match FORMULA_NAME and versions VERSION_PART.
//
// usage: node scripts/release/brew-cache.mjs key
//   Checks, before any brew call: RELEASE_ARCH is arm64 or x86_64 and this host's arch; ImageOS
//   matches ^[a-z0-9]+$ and ImageVersion ^[0-9][0-9.]*$ (the runner image); GITHUB_REF is set;
//   RUNNER_TEMP is an absolute existing directory (else exit 2). Then the lock (scripts/lib/
//   brew-lock.mjs readLock: packaging/brew-lock.txt, a regular file of its grammar, else exit 1) and
//   its rows of RELEASE_ARCH; no brew update (homebrew/core is pinned by brew-install.mjs tap, task
//   034.05). With PINNED_ENV: `brew --cellar` (must be `<brew --prefix>/Cellar`), `brew --prefix`,
//   `brew info --json=v2 --formula <the rows' formulae>`: each formula's versions.stable must equal
//   its row version (else exit 1: the tap is not pinned to the lock), revision (an integer >= 0)
//   and keg_only (a boolean) give its keg name pkg_version (stable, plus `_<revision>` when the
//   revision is above 0).
//   Writes the plan $RUNNER_TEMP/ocui-brew-plan.json {cellar, prefix, formulae:[{name, pkg_version,
//   keg_only}]} (temp file, then rename) and prints, for $GITHUB_OUTPUT:
//     class=<trusted|untrusted>   trusted only for GITHUB_REF refs/heads/main, refs/heads/dev or
//                                 refs/tags/v<X.Y.Z> (scripts/lib/semver.mjs); any other ref untrusted
//     key=ocui-brew-<SALT>-<class>-<ImageOS>-<ImageVersion>-<arch>-<sha256 of the bytes of
//         packaging/brew-lock.txt> (SALT s2; one commit's main run and tag run get the same key)
// usage: node scripts/release/brew-cache.mjs restore      (env CACHE_HIT)
//   CACHE_HIT (actions/cache/restore's cache-hit output): `true` → hit; `false` or empty → miss
//   (prints `brew-cache: miss`, no brew call); any other value → exit 2. On a hit the staging dir
//   .ocui-brew-cache (in the cwd) must be a directory holding only planned kegs, a closed layout:
//   each entry a directory (not a symlink) named a plan formula, holding exactly one directory (not
//   a symlink) named its plan pkg_version, holding a regular INSTALL_RECEIPT.json; any other entry →
//   `brew-cache: restored cache holds <entry>: not a planned keg`, exit 1, before anything is
//   copied. Then each staged keg absent from the Cellar is copied there (ditto); a keg already there
//   is left as it is when its INSTALL_RECEIPT.json has the staged receipt's bytes, else (task 034.05:
//   a runner-image keg of the same version, which brew-install.mjs would reinstall, from source on
//   Intel; dry run 47641917107) it is removed and the staged keg copied in its place. Then `brew info --json=v2 --formula <staged…>`; for each staged formula whose
//   linked_keg is not its pkg_version: `brew unlink` (when one is linked), <prefix>/opt/<name> made
//   a symlink to ../Cellar/<name>/<pkg_version> (temp link, then rename), and `brew link
//   --overwrite` unless keg-only. Then `brew postinstall <name>` for each keg copied into the Cellar
//   here (sorted): Homebrew keeps a poured bottle's etc/ and var/ files in the keg's .bottle/ and
//   copies them to <prefix>/etc and <prefix>/var only at install time, so a copied keg (openconnect's
//   etc/vpnc/vpnc-script) needs that step again (dry run 47053214661). A link left wrong is caught downstream: brew-install.mjs install (Guard 4: the opt link must be the pinned keg) and make
//   bundle-openconnect (the keg in use must be at the snapshot's version, the lock's) fail the build.
// usage: node scripts/release/brew-cache.mjs stage        (env CACHE_HIT, OCUI_BREW_SNAPSHOT)
//   Hit → `brew-cache: hit, nothing staged`. Miss: the 034.03 snapshot
//   $RUNNER_TEMP/$OCUI_BREW_SNAPSHOT (name ^[a-z0-9][a-z0-9-]*\.json$, else exit 2) must name only
//   plan formulae (else exit 1 `snapshot <f> is not in the cache plan`: the key would not name a
//   formula Guard 4 checked) and hold, for each, the plan's pkg_version without `_<revision>` as
//   versions.stable (else exit 1 naming it: the key would not describe the content); .ocui-brew-cache must not
//   exist; then every plan keg present in the Cellar is copied (ditto) into it. Prints
//   `brew-cache: staged <n> kegs`.
// Exit: 0 done; 1 a brew command failed, a brew answer, the plan or the snapshot is malformed, the
// restored cache holds an unplanned entry, or a copy or link failed (each named); 2 usage or env.
import { spawnSync } from 'node:child_process';
import { lstatSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { arch } from 'node:os';
import { basename, isAbsolute, join } from 'node:path';
import { format, parseVersion } from '../lib/semver.mjs';
import { FORMULA_NAME } from './brew-closure.mjs';
import { PINNED_ENV, lockHash, readLock } from '../lib/brew-lock.mjs';

/** Bump to discard every cache this script keyed. */
const SALT = 's2';
const VERSION_PART = /^[0-9A-Za-z][0-9A-Za-z._+-]*$/;
const STAGE = '.ocui-brew-cache';
const PLAN_NAME = 'ocui-brew-plan.json';
const TRUSTED_BRANCHES = ['refs/heads/main', 'refs/heads/dev'];
const ARCHS = { arm64: 'arm64', x64: 'x86_64' };
const USAGE = 'usage: node scripts/release/brew-cache.mjs key | restore | stage';

function die(code, why) {
  process.stderr.write(`brew-cache: ${why}\n`);
  process.exit(code);
}

function usage() {
  process.stderr.write(`${USAGE}\n`);
  process.exit(2);
}

/** stdout of `brew <argv>` (stderr passed through), or exit 1 naming the subcommand. */
function brew(argv, env = {}) {
  const r = spawnSync('brew', argv, {
    env: { ...process.env, ...env },
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  if (r.status !== 0) die(1, `brew ${argv[0]} failed`);
  return r.stdout;
}
const quiet = PINNED_ENV;

const isDir = (p) => {
  try {
    return statSync(p).isDirectory();
  } catch {
    return false;
  }
};
/** lstat or null. */
const lst = (p) => {
  try {
    return lstatSync(p);
  } catch {
    return null;
  }
};
const cleanAbs = (p) => typeof p === 'string' && isAbsolute(p) && !p.split('/').includes('..') && !p.split('/').includes('.');
const isVersion = (v) => typeof v === 'string' && VERSION_PART.test(v) && !v.includes('..');

function runnerTemp() {
  const dir = process.env.RUNNER_TEMP;
  if (!(typeof dir === 'string' && isAbsolute(dir) && isDir(dir))) die(2, 'RUNNER_TEMP must be an absolute existing directory');
  return dir;
}

/** `true` → hit, `false` or empty → miss; anything else exits 2. */
function cacheHit() {
  const v = process.env.CACHE_HIT ?? '';
  if (v === 'true') return true;
  if (v === 'false' || v === '') return false;
  return die(2, `CACHE_HIT '${v}' is not true, false or empty`);
}

/** The plan `key` wrote, re-parsed against the same grammar; exit 1 when missing or malformed. */
function readPlan(rt) {
  const bad = () => die(1, 'the cache plan is missing or malformed (run brew-cache.mjs key first)');
  let p;
  try {
    p = JSON.parse(readFileSync(join(rt, PLAN_NAME), 'utf8'));
  } catch {
    return bad();
  }
  if (!p || !cleanAbs(p.prefix) || p.cellar !== join(p.prefix, 'Cellar') || !Array.isArray(p.formulae) || p.formulae.length === 0) return bad();
  const seen = new Set();
  for (const f of p.formulae) {
    if (!f || !FORMULA_NAME.test(f.name ?? '') || !isVersion(f.pkg_version) || typeof f.keg_only !== 'boolean' || seen.has(f.name)) return bad();
    seen.add(f.name);
  }
  return p;
}

function trustClass(ref) {
  if (TRUSTED_BRANCHES.includes(ref)) return 'trusted';
  if (ref.startsWith('refs/tags/v')) {
    const v = parseVersion(ref.slice('refs/tags/v'.length));
    if (v && `refs/tags/v${format(v)}` === ref) return 'trusted';
  }
  return 'untrusted';
}

function ditto(from, to) {
  const r = spawnSync('/usr/bin/ditto', [from, to], { stdio: ['ignore', 'ignore', 'inherit'] });
  if (r.status !== 0) die(1, `cannot copy ${from} to ${to}`);
}

function key() {
  const releaseArch = process.env.RELEASE_ARCH ?? '';
  if (!['arm64', 'x86_64'].includes(releaseArch)) die(2, `RELEASE_ARCH '${releaseArch}' is not arm64 or x86_64`);
  const host = ARCHS[arch()];
  if (releaseArch !== host) die(2, `RELEASE_ARCH ${releaseArch} is not this host's arch ${host ?? arch()}`);
  const imageOs = process.env.ImageOS ?? '';
  if (!/^[a-z0-9]+$/.test(imageOs)) die(2, `ImageOS '${imageOs}' is not a runner image name`);
  const imageVersion = process.env.ImageVersion ?? '';
  if (!/^[0-9][0-9.]*$/.test(imageVersion)) die(2, `ImageVersion '${imageVersion}' is not a runner image version`);
  const ref = process.env.GITHUB_REF ?? '';
  if (ref === '') die(2, 'GITHUB_REF is not set');
  const rt = runnerTemp();
  rmSync(join(rt, PLAN_NAME), { force: true });

  let lock;
  try {
    lock = readLock();
  } catch (e) {
    die(1, e.message);
  }
  const rows = lock.rows.filter((r) => r.arch === releaseArch);
  const cellar = brew(['--cellar'], quiet).trim();
  const prefix = brew(['--prefix'], quiet).trim();
  if (!cleanAbs(prefix) || !isDir(prefix)) die(1, 'brew --prefix is not an absolute existing directory');
  if (cellar !== join(prefix, 'Cellar') || basename(cellar) !== 'Cellar' || !isDir(cellar)) die(1, 'brew --cellar is not <brew --prefix>/Cellar');
  const names = rows.map((r) => r.formula);
  let info;
  try {
    info = JSON.parse(brew(['info', '--json=v2', '--formula', ...names], quiet)).formulae;
  } catch {
    die(1, 'brew info answered malformed JSON');
  }
  if (!Array.isArray(info)) die(1, 'brew info answered malformed JSON');
  const formulae = rows.map((row) => {
    const n = row.formula;
    const f = info.find((x) => x?.name === n);
    const stable = f?.versions?.stable;
    const rev = f?.revision;
    if (!f || !isVersion(stable) || !Number.isInteger(rev) || rev < 0 || typeof f.keg_only !== 'boolean') {
      die(1, `brew info answered malformed JSON for ${n}`);
    }
    if (stable !== row.version) die(1, `${n}: homebrew/core has ${stable}, the lock ${row.version} (run brew-install.mjs tap first)`);
    return { name: n, pkg_version: rev > 0 ? `${stable}_${rev}` : stable, keg_only: f.keg_only };
  });
  const cls = trustClass(ref);
  const k = `ocui-brew-${SALT}-${cls}-${imageOs}-${imageVersion}-${releaseArch}-${lockHash(lock.text)}`;
  const tmp = join(rt, `.${PLAN_NAME}.${process.pid}.tmp`);
  try {
    writeFileSync(tmp, `${JSON.stringify({ cellar, prefix, formulae })}\n`, { flag: 'wx', mode: 0o644 });
    renameSync(tmp, join(rt, PLAN_NAME));
  } catch {
    rmSync(tmp, { force: true });
    die(1, 'cannot write the cache plan');
  }
  process.stderr.write(`brew-cache: key ${k} (${formulae.length} formulae)\n`);
  process.stdout.write(`class=${cls}\nkey=${k}\n`);
}

/** True when both paths are regular files with the same bytes. */
function sameReceipt(a, b) {
  const sa = lst(a);
  const sb = lst(b);
  if (!sa?.isFile() || !sb?.isFile()) return false;
  return readFileSync(a).equals(readFileSync(b));
}

function restore() {
  const hit = cacheHit();
  const plan = readPlan(runnerTemp());
  if (!hit) {
    process.stdout.write('brew-cache: miss\n');
    return;
  }
  const st = lst(STAGE);
  if (!st || !st.isDirectory()) die(1, `restored cache ${STAGE} is not a directory`);
  const byName = new Map(plan.formulae.map((f) => [f.name, f]));
  const refuse = (rel) => die(1, `restored cache holds ${rel}: not a planned keg`);
  const staged = [];
  for (const name of readdirSync(STAGE).sort()) {
    const f = byName.get(name);
    const top = lst(join(STAGE, name));
    if (!f || !top.isDirectory()) refuse(name);
    for (const v of readdirSync(join(STAGE, name)).sort()) {
      const k = lst(join(STAGE, name, v));
      if (v !== f.pkg_version || !k.isDirectory()) refuse(`${name}/${v}`);
      const receipt = lst(join(STAGE, name, v, 'INSTALL_RECEIPT.json'));
      if (!receipt || !receipt.isFile()) refuse(`${name}/${v}`);
    }
    if (readdirSync(join(STAGE, name)).length !== 1) refuse(name);
    staged.push(f);
  }
  const copied = [];
  for (const f of staged) {
    const kegDir = join(plan.cellar, f.name, f.pkg_version);
    if (lst(kegDir)) {
      if (sameReceipt(join(kegDir, 'INSTALL_RECEIPT.json'), join(STAGE, f.name, f.pkg_version, 'INSTALL_RECEIPT.json'))) continue;
      try {
        rmSync(kegDir, { recursive: true, force: true });
      } catch {
        die(1, `cannot replace ${kegDir}`);
      }
    }
    mkdirSync(join(plan.cellar, f.name), { recursive: true });
    ditto(join(STAGE, f.name, f.pkg_version), kegDir);
    copied.push(f.name);
  }
  const restored = copied.length;
  let linked = 0;
  if (staged.length > 0) {
    let info;
    try {
      info = JSON.parse(brew(['info', '--json=v2', '--formula', ...staged.map((f) => f.name)], quiet)).formulae;
    } catch {
      die(1, 'brew info answered malformed JSON');
    }
    if (!Array.isArray(info)) die(1, 'brew info answered malformed JSON');
    for (const f of staged) {
      const i = info.find((x) => x?.name === f.name);
      if (!i) die(1, `brew info answered malformed JSON for ${f.name}`);
      const current = i.linked_keg ?? null;
      if (current === f.pkg_version) continue;
      if (current !== null) brew(['unlink', f.name], quiet);
      const opt = join(plan.prefix, 'opt');
      mkdirSync(opt, { recursive: true });
      const tmp = join(opt, `.${f.name}.ocui-${process.pid}`);
      try {
        rmSync(tmp, { force: true });
        symlinkSync(`../Cellar/${f.name}/${f.pkg_version}`, tmp);
        renameSync(tmp, join(opt, f.name));
      } catch {
        rmSync(tmp, { force: true });
        die(1, `cannot link opt/${f.name}`);
      }
      if (!f.keg_only) brew(['link', '--overwrite', f.name], quiet);
      linked++;
    }
  }
  for (const name of [...copied].sort()) brew(['postinstall', name], quiet);
  process.stdout.write(`brew-cache: hit (${restored} kegs restored, ${linked} linked)\n`);
}

function snapshotFormulae(rt) {
  const name = process.env.OCUI_BREW_SNAPSHOT ?? '';
  if (!/^[a-z0-9][a-z0-9-]*\.json$/.test(name)) die(2, "OCUI_BREW_SNAPSHOT must be a file name of the job's temp dir (RUNNER_TEMP)");
  try {
    const st = lstatSync(join(rt, name));
    const s = st.isFile() ? JSON.parse(readFileSync(join(rt, name), 'utf8')) : null;
    if (s && Array.isArray(s.formulae)) return s.formulae;
  } catch {
    // reported below
  }
  return die(1, 'the brew snapshot is missing or malformed');
}

function stage() {
  const hit = cacheHit();
  const rt = runnerTemp();
  const plan = readPlan(rt);
  if (hit) {
    process.stdout.write('brew-cache: hit, nothing staged\n');
    return;
  }
  const snap = snapshotFormulae(rt);
  const planned = new Set(plan.formulae.map((f) => f.name));
  for (const s of snap) if (!planned.has(s?.name)) die(1, `snapshot ${s?.name} is not in the cache plan`);
  for (const f of plan.formulae) {
    const s = snap.find((x) => x?.name === f.name);
    if (!s) continue;
    const want = f.pkg_version.replace(/_[0-9]+$/, '');
    if (s.versions?.stable !== want) die(1, `snapshot ${f.name} ${s.versions?.stable} differs from the cache plan ${want}`);
  }
  if (lst(STAGE)) die(1, `${STAGE} exists before staging`);
  let n = 0;
  for (const f of plan.formulae) {
    const kegDir = join(plan.cellar, f.name, f.pkg_version);
    const st = lst(kegDir);
    if (!st || !st.isDirectory()) continue;
    mkdirSync(join(STAGE, f.name), { recursive: true });
    ditto(kegDir, join(STAGE, f.name, f.pkg_version));
    n++;
  }
  process.stdout.write(`brew-cache: staged ${n} kegs\n`);
}

const args = process.argv.slice(2);
const cmd = args[0];
const ok = (cmd === 'key' || cmd === 'restore' || cmd === 'stage') && args.length === 1;
if (!ok) usage();
if (process.env.CI !== 'true' || process.env.GITHUB_ACTIONS !== 'true') die(2, 'runs only in GitHub Actions (CI=true, GITHUB_ACTIONS=true)');
if (cmd === 'key') key();
else if (cmd === 'restore') restore();
else stage();
