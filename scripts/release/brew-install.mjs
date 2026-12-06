#!/usr/bin/env node
// The release build's Homebrew step (task 034.05, ADR 0018; replaces 034.01's brew-current.mjs):
// installs exactly the versions of packaging/brew-lock.txt (scripts/lib/brew-lock.mjs) from the
// homebrew-core commit the lock names, then Guard 4 (§8b, revised): installed == lock.
// Zero dependencies; Node >= 20. Both subcommands refuse unless CI=true and GITHUB_ACTIONS=true
// (exit 2): they change the runner's Homebrew. Every brew call is an argv array (no shell) with
// PINNED_ENV (HOMEBREW_NO_AUTO_UPDATE, HOMEBREW_NO_INSTALL_FROM_API, HOMEBREW_NO_INSTALL_CLEANUP,
// HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK = 1), except `tap`'s first call; the brew subcommands this
// script runs are the closed list update (tap only), --repository, --prefix, --cellar, info, deps
// (through brew-closure.mjs), uninstall, install.
// git: argv arrays, GIT_TERMINAL_PROMPT=0.
//
// usage: node scripts/release/brew-install.mjs tap
//   The lock (exit 1 on a refusal, before any other call); then `brew update` with
//   HOMEBREW_NO_AUTO_UPDATE=1 and without HOMEBREW_NO_INSTALL_FROM_API (API mode: it updates
//   Homebrew itself, so it can read the pinned commit's formulae, and touches no homebrew/core
//   checkout: the runner has none yet; dry run 47630472718 failed on the image's older Homebrew);
//   <tap> = $(brew --repository)/Library/
//   Taps/homebrew/homebrew-core (the repository an absolute existing directory; <tap> absent →
//   created, present → a directory, not a symlink; else exit 1). Without <tap>/.git: `git init -q`,
//   `git remote add origin <URL>`; with it: `git remote set-url origin <URL>` when `git remote`
//   lists origin, else `remote add`. Then `git fetch -q --depth 1 origin <core>`, `git checkout -q
//   --force --detach <core>`, and `git rev-parse HEAD` must be <core>. Prints `brew-install:
//   homebrew/core pinned at <core>`.
// usage: node scripts/release/brew-install.mjs install <formula>
//   Before any brew call: <formula> matches FORMULA_NAME; RELEASE_ARCH is arm64 or x86_64 and this
//   host's arch; OCUI_BREW_SNAPSHOT, when set, matches ^[a-z0-9][a-z0-9-]*\.json$ with RUNNER_TEMP
//   an absolute existing directory (else exit 2), and $RUNNER_TEMP/$OCUI_BREW_SNAPSHOT is removed;
//   the lock and its rows L of RELEASE_ARCH, which must hold <formula> (else exit 1). Then:
//   `sw_vers -productVersion` major = the lock's target macOS (TARGETS); `git -C <tap> rev-parse
//   HEAD` = core; `brew --prefix`, `brew --cellar` (= <prefix>/Cellar); `brew info --json=v2
//   --formula <L>`: each versions.stable = its row version, revision an integer >= 0; the pinned keg
//   name P = stable (+ `_<revision>` above 0). Keg states (closed list, first match):
//     (a) <cellar>/<f>/<P> a directory whose INSTALL_RECEIPT.json is a regular JSON file with
//         source.path a formula file of <tap> (`<tap>/Formula/…/<f>.rb`), loaded_from_api and
//         loaded_from_internal_api each absent, null or false (API_FLAG_OK; any other value, a
//         string or number included, is not (a)), source.tap_git_head absent, null or core, and
//         poured_from_bottle = (row source ≠ source) → kept;
//     (b) <cellar>/<f>/<P> a directory, any other receipt → `brew uninstall --ignore-dependencies
//         --force <f>`, then installed;
//     (c) no <P> keg, <cellar>/<f> holds another entry → the same uninstall, then installed;
//     (d) no keg → installed.
//   One `brew install --formula <(b)(c)(d), sorted>` (none → no call); the tap head again = core.
//   Guard 4 over C = brew-closure.mjs closure(<formula>) (declared ∪ installed deps ∪ the bundle
//   walk), with `brew info --json=v2 --formula <C>`: G4.1 every f of C has a row; G4.2 every row is
//   in C; G4.3 versions.stable = row version; G4.4 chooseArtifact(info, arch) = the row's source and
//   sha256; G4.5 realpath(<prefix>/opt/<f>) = realpath(<cellar>/<f>/<P>); G4.6 that keg's receipt is
//   state (a). Then, with OCUI_BREW_SNAPSHOT set, writes (temp file, rename) {"formulae":[{name,
//   license, versions:{stable: <row version>}, urls:{stable:{url}}}…]} per formula of C (licence
//   and URL from the pinned formula). Prints `brew-install: <n> formulae at the lock (core <sha12>,
//   <m> installed)`.
// Guard 4's scope: a download is checked by Homebrew against the pinned formula's sha256, which
// G4.4 ties to the lock; installed kegs are not hashed (a keg restored from the 034.04 cache comes
// with its receipt; docs/release.md, Known limits).
// Exit: 0 done; 1 a refused lock, a brew or git failure, a malformed answer or a Guard 4 refusal
// (each named); 2 usage or environment.
import { spawnSync } from 'node:child_process';
import { existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, realpathSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { arch } from 'node:os';
import { isAbsolute, join } from 'node:path';
import { FORMULA_NAME, PINNED_ENV, TARGETS, chooseArtifact, readLock } from '../lib/brew-lock.mjs';
import { closure } from './brew-closure.mjs';

const CORE_URL = 'https://github.com/Homebrew/homebrew-core';
const HOSTS = { arm64: 'arm64', x64: 'x86_64' };
const USAGE = 'usage: node scripts/release/brew-install.mjs tap | install <formula>';

function die(code, why) {
  process.stderr.write(`${code === 2 && why === USAGE ? why : `brew-install: ${why}`}\n`);
  process.exit(code);
}

/** stdout of `brew <argv>` with PINNED_ENV (stderr passed through), or exit 1 naming the call. */
function brew(argv, why = `brew ${argv[0]} failed`, env = { ...process.env, ...PINNED_ENV }) {
  const r = spawnSync('brew', argv, {
    env,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  if (r.status !== 0) die(1, why);
  return r.stdout;
}

/** stdout of `git <argv>`, or exit 1 with `why`. */
function git(argv, why) {
  const r = spawnSync('git', argv, {
    env: { ...process.env, GIT_TERMINAL_PROMPT: '0' },
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  if (r.status !== 0) die(1, why);
  return r.stdout;
}

const isDir = (p) => {
  try {
    return statSync(p).isDirectory();
  } catch {
    return false;
  }
};
const lst = (p) => {
  try {
    return lstatSync(p);
  } catch {
    return null;
  }
};

function loadLock() {
  try {
    return readLock();
  } catch (e) {
    return die(1, e.message);
  }
}

/** <brew --repository>/Library/Taps/homebrew/homebrew-core; exit 1 when the repository is not usable. */
function tapDir() {
  const repo = brew(['--repository']).trim();
  if (!isAbsolute(repo) || !isDir(repo)) die(1, `brew --repository '${repo}' is not an absolute existing directory`);
  return join(repo, 'Library', 'Taps', 'homebrew', 'homebrew-core');
}

function tapHead(tap, core) {
  const head = git(['-C', tap, 'rev-parse', 'HEAD'], 'cannot read the homebrew/core commit').trim();
  if (head !== core) die(1, `homebrew/core is at ${head}, not the lock's ${core}`);
}

function tap() {
  const lock = loadLock();
  const apiEnv = { ...process.env, HOMEBREW_NO_AUTO_UPDATE: '1' };
  delete apiEnv.HOMEBREW_NO_INSTALL_FROM_API;
  brew(['update'], 'brew update failed', apiEnv);
  const t = tapDir();
  const st = lst(t);
  if (st === null) mkdirSync(t, { recursive: true });
  else if (st.isSymbolicLink() || !st.isDirectory()) die(1, `${t} is not a directory`);
  if (!existsSync(join(t, '.git'))) {
    git(['-C', t, 'init', '-q'], 'git init failed');
    git(['-C', t, 'remote', 'add', 'origin', CORE_URL], 'git remote add failed');
  } else {
    const remotes = git(['-C', t, 'remote'], 'git remote failed').split('\n');
    if (remotes.includes('origin')) git(['-C', t, 'remote', 'set-url', 'origin', CORE_URL], 'git remote set-url failed');
    else git(['-C', t, 'remote', 'add', 'origin', CORE_URL], 'git remote add failed');
  }
  git(['-C', t, 'fetch', '-q', '--depth', '1', 'origin', lock.core], `cannot fetch homebrew/core ${lock.core}`);
  git(['-C', t, 'checkout', '-q', '--force', '--detach', lock.core], `cannot check out homebrew/core ${lock.core}`);
  tapHead(t, lock.core);
  process.stdout.write(`brew-install: homebrew/core pinned at ${lock.core}\n`);
}

/** `$RUNNER_TEMP/$OCUI_BREW_SNAPSHOT`, or null when unset; anything else exits 2. */
function snapshotPath() {
  const name = process.env.OCUI_BREW_SNAPSHOT;
  if (name === undefined) return null;
  const dir = process.env.RUNNER_TEMP;
  if (!/^[a-z0-9][a-z0-9-]*\.json$/.test(name) || !(typeof dir === 'string' && isAbsolute(dir) && isDir(dir))) {
    die(2, "OCUI_BREW_SNAPSHOT must be a file name of the job's temp dir (RUNNER_TEMP)");
  }
  return join(dir, name);
}

/** `brew info --json=v2 --formula <names>` → Map name → formula JSON; exit 1 when malformed. */
function info(names) {
  let doc;
  try {
    doc = JSON.parse(brew(['info', '--json=v2', '--formula', ...names]));
  } catch {
    die(1, 'brew info answered malformed JSON');
  }
  if (doc === null || typeof doc !== 'object' || !Array.isArray(doc.formulae)) die(1, 'brew info answered malformed JSON');
  const out = new Map();
  for (const n of names) {
    const f = doc.formulae.find((x) => x?.name === n);
    if (!f) die(1, `brew info has no formula ${n}`);
    out.set(n, f);
  }
  return out;
}

/** The pinned keg name of a formula JSON whose stable must equal `row.version`. */
function pinnedKeg(f, row) {
  const stable = f.versions?.stable;
  if (stable !== row.version) die(1, `${row.formula}: homebrew/core has ${stable}, the lock ${row.version}`);
  if (!Number.isInteger(f.revision) || f.revision < 0) die(1, `brew info answered malformed JSON for ${row.formula}`);
  return f.revision > 0 ? `${stable}_${f.revision}` : stable;
}

/** The receipt fields that mark a keg loaded from Homebrew's API (closed list). */
const API_FLAGS = ['loaded_from_api', 'loaded_from_internal_api'];
/** The only values of an API flag that state (a) accepts: absent, null or false; anything else refuses. */
const API_FLAG_OK = (r, k) => !Object.hasOwn(r, k) || r[k] === null || r[k] === false;

/**
 * null when the keg's receipt is state (a) for `row`, else the reason. State (a): a regular JSON
 * file whose source.path is a formula file of the pinned checkout (`<tap>/Formula/…/<f>.rb`, no
 * `..`), loaded_from_api and loaded_from_internal_api each absent, null or false (API_FLAG_OK:
 * any other value, `"true"`, 1 or {} included, is refused), source.tap_git_head absent, null or
 * the lock's core (Homebrew 7 leaves it null on a pour: dry run 47630721092), and
 * poured_from_bottle equal to (row source ≠ source).
 */
function receiptProblem(kegDir, row, core, tap) {
  const p = join(kegDir, 'INSTALL_RECEIPT.json');
  const st = lst(p);
  if (!st || !st.isFile()) return `${row.formula}: ${p} is not a regular file`;
  let r;
  try {
    r = JSON.parse(readFileSync(p, 'utf8'));
  } catch {
    return `${row.formula}: its install receipt is not JSON`;
  }
  if (r === null || typeof r !== 'object') return `${row.formula}: its install receipt is not JSON`;
  const path = r.source?.path;
  const inTap = typeof path === 'string' && path.startsWith(`${tap}/Formula/`) && path.endsWith(`/${row.formula}.rb`) && !path.split('/').includes('..');
  if (!inTap || !API_FLAGS.every((k) => API_FLAG_OK(r, k))) {
    return `${row.formula}: installed from ${typeof path === 'string' ? path : 'no formula file'}, not the pinned homebrew/core checkout`;
  }
  const head = r.source?.tap_git_head;
  if (head !== undefined && head !== null && head !== core) return `${row.formula}: installed from ${head}, not the lock's core ${core}`;
  const bottle = row.source !== 'source';
  if (r.poured_from_bottle !== bottle) return `${row.formula}: poured_from_bottle ${r.poured_from_bottle}, the lock says ${row.source}`;
  return null;
}

function install(formula) {
  const releaseArch = process.env.RELEASE_ARCH ?? '';
  if (!Object.hasOwn(TARGETS, releaseArch)) die(2, `RELEASE_ARCH '${releaseArch}' is not arm64 or x86_64`);
  const host = HOSTS[arch()];
  if (releaseArch !== host) die(2, `RELEASE_ARCH ${releaseArch} is not this host's arch ${host ?? arch()}`);
  const snapshot = snapshotPath();
  if (snapshot !== null) {
    try {
      rmSync(snapshot, { force: true });
    } catch {
      die(1, 'cannot write the snapshot');
    }
  }
  const lock = loadLock();
  const rows = lock.rows.filter((r) => r.arch === releaseArch);
  const rowOf = new Map(rows.map((r) => [r.formula, r]));
  if (!rowOf.has(formula)) die(1, `${formula} has no lock row (arch ${releaseArch})`);
  const target = TARGETS[releaseArch];

  const sw = spawnSync('sw_vers', ['-productVersion'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
  const m = sw.status === 0 ? /^([0-9]+)(\.[0-9]+)*$/.exec(sw.stdout.trim()) : null;
  if (!m) die(1, 'sw_vers -productVersion failed');
  if (Number(m[1]) !== target.macos) die(1, `this runner runs macOS ${sw.stdout.trim()}; the lock's ${releaseArch} rows are for macOS ${target.macos}`);

  const t = tapDir();
  tapHead(t, lock.core);
  const prefix = brew(['--prefix']).trim();
  const cellar = brew(['--cellar']).trim();
  if (!isAbsolute(prefix) || !isDir(prefix)) die(1, 'brew --prefix is not an absolute existing directory');
  if (cellar !== join(prefix, 'Cellar') || !isDir(cellar)) die(1, 'brew --cellar is not <brew --prefix>/Cellar');

  const names = rows.map((r) => r.formula);
  const pinned = info(names);
  const keg = new Map(names.map((n) => [n, pinnedKeg(pinned.get(n), rowOf.get(n))]));
  const toInstall = [];
  for (const n of names) {
    const dir = join(cellar, n, keg.get(n));
    const kst = lst(dir);
    if (kst && kst.isDirectory()) {
      if (receiptProblem(dir, rowOf.get(n), lock.core, t) === null) continue; // (a)
      brew(['uninstall', '--ignore-dependencies', '--force', n], `brew uninstall ${n} failed`); // (b)
    } else if (lst(join(cellar, n)) && readdirSync(join(cellar, n)).length > 0) {
      brew(['uninstall', '--ignore-dependencies', '--force', n], `brew uninstall ${n} failed`); // (c)
    }
    toInstall.push(n);
  }
  toInstall.sort();
  if (toInstall.length > 0) brew(['install', '--formula', ...toInstall], `brew install failed (${toInstall.join(' ')})`);
  tapHead(t, lock.core);

  // Guard 4.
  const { names: closed } = closure(formula, (argv) => brew(argv), (why) => die(1, why));
  for (const f of closed) if (!rowOf.has(f)) die(1, `${f} is in openconnect's closure but has no lock row (arch ${releaseArch})`);
  for (const n of names) if (!closed.includes(n)) die(1, `lock row ${n} (arch ${releaseArch}) is not in openconnect's closure`);
  const now = info(closed);
  for (const f of closed) {
    const row = rowOf.get(f);
    const doc = now.get(f);
    const p = pinnedKeg(doc, row);
    let art;
    try {
      art = chooseArtifact(doc, releaseArch);
    } catch (e) {
      die(1, `brew info answered malformed JSON for ${f}: ${e.message}`);
    }
    if (art.source !== row.source) die(1, `${f}: homebrew/core installs ${art.source} on ${releaseArch}, the lock says ${row.source}`);
    if (art.sha256 !== row.sha256) die(1, `${f}: the ${releaseArch} ${row.source} sha256 ${art.sha256} differs from the lock ${row.sha256}`);
    const dir = join(cellar, f, p);
    let opt = null;
    let want = null;
    try {
      opt = realpathSync(join(prefix, 'opt', f));
    } catch {
      opt = null;
    }
    try {
      want = realpathSync(dir);
    } catch {
      want = null;
    }
    if (opt === null || want === null || opt !== want) {
      const k = opt === null ? 'nothing' : opt.split('/').pop();
      die(1, `${f} installed ${k}, the pinned keg is ${p} (lock ${row.version})`);
    }
    const why = receiptProblem(dir, row, lock.core, t);
    if (why !== null) die(1, why);
  }

  if (snapshot !== null) {
    const formulae = closed.map((n) => {
      const f = now.get(n);
      return { name: n, license: f.license, versions: { stable: rowOf.get(n).version }, urls: { stable: { url: f.urls?.stable?.url } } };
    });
    const tmp = join(process.env.RUNNER_TEMP, `.${process.env.OCUI_BREW_SNAPSHOT}.${process.pid}.tmp`);
    try {
      writeFileSync(tmp, `${JSON.stringify({ formulae })}\n`, { flag: 'wx', mode: 0o644 });
      renameSync(tmp, snapshot);
    } catch {
      rmSync(tmp, { force: true });
      die(1, 'cannot write the snapshot');
    }
  }
  process.stdout.write(`brew-install: ${closed.length} formulae at the lock (core ${lock.core.slice(0, 12)}, ${toInstall.length} installed)\n`);
}

const args = process.argv.slice(2);
const cmd = args[0];
const ok = (cmd === 'tap' && args.length === 1) || (cmd === 'install' && args.length === 2 && FORMULA_NAME.test(args[1]));
if (!ok) die(2, USAGE);
if (process.env.CI !== 'true' || process.env.GITHUB_ACTIONS !== 'true') die(2, 'runs only in GitHub Actions (CI=true, GITHUB_ACTIONS=true)');
if (cmd === 'tap') tap();
else install(args[1]);
