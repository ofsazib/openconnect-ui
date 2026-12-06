// Task 034.04 (D3, Guard B): scripts/release/brew-cache.mjs `key`, `restore` and `stage` against a
// stub `brew` first on PATH (answers from files the test writes, records each argv and the
// auto-update variable) and a fake Homebrew prefix (`<dir>/brew`: Cellar/, opt/) in a temp dir.
// Task 034.04 (Guard 4 closure ruling, K6, S7): the script runs from a temp copy of scripts/ beside a
// stub packaging/bundle-openconnect.sh (the bundle walk: `walk <argv>` to $STUB/calls, prints
// $STUB/walk, empty by default as on a fresh runner; $STUB/walk-fail → exit 1).
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { arch } from 'node:os';
import {
  chmodSync,
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  readlinkSync,
  realpathSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const SCRIPT = join(ROOT, 'scripts/release/brew-cache.mjs');
const HOST = { arm64: 'arm64', x64: 'x86_64' }[arch()];
const OTHER = HOST === 'arm64' ? 'x86_64' : 'arm64';
const SNAP = 'brew-snapshot.json';

const STUB = `#!/bin/bash
printf '%s | NAU=%s\\n' "$*" "\${HOMEBREW_NO_AUTO_UPDATE:-}" >> "$STUB/calls"
[ -e "$STUB/$1-fail" ] && { echo "Error: $1 failed" >&2; exit 1; }
case $1 in
  update | unlink | link | postinstall) exit 0 ;;
  --cellar) cat "$STUB/cellar" ;;
  --prefix) cat "$STUB/prefix" ;;
  deps) if [ "$3" = --installed ]; then cat "$STUB/deps-installed"; else cat "$STUB/deps"; fi ;;
  info) cat "$STUB/info.json" ;;
  *) echo "stub: unexpected $*" >&2; exit 3 ;;
esac
`;

const WALK_STUB = `#!/bin/bash
printf 'walk %s\\n' "$*" >> "$STUB/calls"
[ -e "$STUB/walk-fail" ] && { echo "bundle-openconnect: ocui-q9 refused" >&2; exit 1; }
cat "$STUB/walk"
`;

/** [name, stable, revision, keg_only] of the default closure (openconnect first). */
const CLOSURE = [
  ['openconnect', '9.21', 0, false],
  ['gnutls', '3.8.14', 0, false],
  ['libunistring', '1.5', 0, false],
  ['p11-kit', '0.26.6', 0, false],
  ['libtomcrypt', '1.18.2', 1, false],
  ['openssl@3', '3.6.0', 0, true],
];
const infoOf = (rows, linked = {}) =>
  JSON.stringify({
    formulae: rows.map(([name, stable, revision, keg_only]) => ({ name, versions: { stable }, revision, keg_only, linked_keg: linked[name] ?? null })),
    casks: [],
  });
const pkg = ([, stable, revision]) => (revision > 0 ? `${stable}_${revision}` : stable);

const BASE_ENV = { CI: 'true', GITHUB_ACTIONS: 'true', RELEASE_ARCH: HOST, ImageOS: 'macos15', ImageVersion: '20251124.0145', GITHUB_REF: 'refs/heads/dev' };

/** A temp world: stub brew, fake prefix, RUNNER_TEMP, workspace (cwd). */
function world() {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-brew-cache-'));
  const w = {
    dir,
    stub: join(dir, 'stub'),
    bin: join(dir, 'bin'),
    prefix: join(dir, 'brew'),
    rt: join(dir, 'rt'),
    ws: join(dir, 'ws'),
  };
  w.repo = join(dir, 'repo');
  for (const d of [w.stub, w.bin, w.prefix, join(w.prefix, 'Cellar'), join(w.prefix, 'opt'), w.rt, w.ws, join(w.repo, 'scripts/release'), join(w.repo, 'scripts/lib'), join(w.repo, 'packaging')]) mkdirSync(d, { recursive: true });
  for (const f of ['release/brew-cache.mjs', 'release/brew-closure.mjs', 'lib/semver.mjs']) copyFileSync(join(ROOT, 'scripts', f), join(w.repo, 'scripts', f));
  writeFileSync(join(w.repo, 'packaging/bundle-openconnect.sh'), WALK_STUB);
  writeFileSync(join(w.stub, 'deps-installed'), '');
  writeFileSync(join(w.stub, 'walk'), '');
  writeFileSync(join(w.bin, 'brew'), STUB);
  chmodSync(join(w.bin, 'brew'), 0o755);
  writeFileSync(join(w.stub, 'cellar'), `${join(w.prefix, 'Cellar')}\n`);
  writeFileSync(join(w.stub, 'prefix'), `${w.prefix}\n`);
  writeFileSync(join(w.stub, 'deps'), `${CLOSURE.slice(1).map((r) => r[0]).join('\n')}\n`);
  writeFileSync(join(w.stub, 'info.json'), infoOf(CLOSURE));
  w.run = (args, env = {}) => {
    const e = { PATH: `${w.bin}:${dirname(process.execPath)}:/usr/bin:/bin`, STUB: w.stub, RUNNER_TEMP: w.rt, ...BASE_ENV, ...env };
    for (const [k, v] of Object.entries(e)) if (v === undefined) delete e[k];
    rmSync(join(w.stub, 'calls'), { force: true });
    const r = spawnSync('node', [join(w.repo, 'scripts/release/brew-cache.mjs'), ...args], { cwd: w.ws, encoding: 'utf8', env: e });
    const calls = existsSync(join(w.stub, 'calls')) ? readFileSync(join(w.stub, 'calls'), 'utf8').trim().split('\n') : [];
    return { code: r.status, out: r.stdout, err: r.stderr, calls };
  };
  w.key = (env) => w.run(['key', 'openconnect'], env);
  w.keyOf = (r) => /^key=(.*)$/m.exec(r.out)?.[1];
  w.done = () => rmSync(dir, { recursive: true, force: true });
  return w;
}

function within(f) {
  const w = world();
  try {
    return f(w);
  } finally {
    w.done();
  }
}

/** A keg dir with a receipt and one file. */
function keg(root, name, version, marker = 'x') {
  const k = join(root, name, version);
  mkdirSync(join(k, 'lib'), { recursive: true });
  writeFileSync(join(k, 'INSTALL_RECEIPT.json'), '{}\n');
  writeFileSync(join(k, 'lib', 'f.dylib'), marker);
  return k;
}

/** Listing of every path under root (relative), with symlink targets. */
function tree(root) {
  const out = [];
  const walk = (d, rel) => {
    for (const n of readdirSync(d).sort()) {
      const p = join(d, n);
      const r = rel ? `${rel}/${n}` : n;
      const st = lstatSync(p);
      if (st.isSymbolicLink()) out.push(`${r} -> ${readlinkSync(p)}`);
      else if (st.isDirectory()) {
        out.push(`${r}/`);
        walk(p, r);
      } else out.push(r);
    }
  };
  if (existsSync(root)) walk(root, '');
  return out;
}

const KEY_RE = /^ocui-brew-s1-(trusted|untrusted)-[a-z0-9]+-[0-9][0-9.]*-(arm64|x86_64)-[0-9a-f]{64}$/;

// ---- key ----

test('K1: key → class and key on stdout, brew update first then the rest without auto-update, plan written', () =>
  within((w) => {
    const r = w.key();
    assert.equal(r.code, 0, r.err);
    assert.match(r.out, /^class=trusted\nkey=ocui-brew-s1-trusted-macos15-20251124\.0145-/);
    assert.match(w.keyOf(r), KEY_RE);
    assert.ok(w.keyOf(r).includes(`-${HOST}-`));
    assert.deepEqual(r.calls, [
      'update | NAU=',
      '--cellar | NAU=1',
      '--prefix | NAU=1',
      'deps --formula openconnect | NAU=1',
      'deps --formula --installed openconnect | NAU=1',
      'walk --formulae',
      `info --json=v2 --formula ${CLOSURE.map((x) => x[0]).join(' ')} | NAU=1`,
    ]);
    const plan = JSON.parse(readFileSync(join(w.rt, 'ocui-brew-plan.json'), 'utf8'));
    assert.equal(plan.cellar, join(w.prefix, 'Cellar'));
    assert.equal(plan.prefix, w.prefix);
    assert.deepEqual(
      plan.formulae,
      CLOSURE.map((x) => ({ name: x[0], pkg_version: pkg(x), keg_only: x[3] })),
    );
    assert.equal(readdirSync(w.rt).sort().join(','), 'ocui-brew-plan.json');
  }));

test('K2: the key changes with each component and not with the order of the formulae', () =>
  within((w) => {
    const base = w.keyOf(w.key());
    const variants = {
      'a formula version': () => writeFileSync(join(w.stub, 'info.json'), infoOf(CLOSURE.map((x) => (x[0] === 'gnutls' ? ['gnutls', '3.8.15', 0, false] : x)))),
      'a revision': () => writeFileSync(join(w.stub, 'info.json'), infoOf(CLOSURE.map((x) => (x[0] === 'gnutls' ? ['gnutls', '3.8.14', 1, false] : x)))),
      'an added formula': () => {
        writeFileSync(join(w.stub, 'deps'), `${CLOSURE.slice(1).map((r) => r[0]).join('\n')}\ngmp\n`);
        writeFileSync(join(w.stub, 'info.json'), infoOf([...CLOSURE, ['gmp', '6.3.0', 0, false]]));
      },
    };
    const keys = new Set([base]);
    for (const [name, edit] of Object.entries(variants)) {
      const saved = [readFileSync(join(w.stub, 'deps'), 'utf8'), readFileSync(join(w.stub, 'info.json'), 'utf8')];
      edit();
      const k = w.keyOf(w.key());
      assert.match(k, KEY_RE, name);
      assert.ok(!keys.has(k), `${name}: key unchanged`);
      keys.add(k);
      writeFileSync(join(w.stub, 'deps'), saved[0]);
      writeFileSync(join(w.stub, 'info.json'), saved[1]);
    }
    for (const [name, env] of [
      ['ImageOS', { ImageOS: 'macos26' }],
      ['ImageVersion', { ImageVersion: '20251201.0001' }],
      ['class', { GITHUB_REF: 'refs/heads/task/x' }],
    ]) {
      const k = w.keyOf(w.key(env));
      assert.ok(!keys.has(k), `${name}: key unchanged`);
      keys.add(k);
    }
    // Same formulae, other order in deps and info → same key.
    writeFileSync(join(w.stub, 'deps'), `${CLOSURE.slice(1).map((r) => r[0]).reverse().join('\n')}\n`);
    writeFileSync(join(w.stub, 'info.json'), infoOf([...CLOSURE].reverse()));
    assert.equal(w.keyOf(w.key()), base);
  }));

test('K2b: the arch segment is RELEASE_ARCH; the salt is the script constant', () => {
  const src = readFileSync(SCRIPT, 'utf8');
  assert.match(src, /^const SALT = 's1';$/m);
  within((w) => assert.ok(w.keyOf(w.key()).includes(`-${HOST}-`)));
});

// Ref classes (closed list of trusted refs; everything else untrusted; unset → exit 2).
for (const [ref, cls] of [
  ['refs/heads/main', 'trusted'],
  ['refs/heads/dev', 'trusted'],
  ['refs/tags/v0.1.3', 'trusted'],
  ['refs/tags/v10.0.0', 'trusted'],
  ['refs/heads/task/034.04-release-dry-run-and-faster-builds', 'untrusted'],
  ['refs/heads/feature', 'untrusted'],
  ['refs/heads/mainx', 'untrusted'],
  ['refs/heads/dev/x', 'untrusted'],
  ['refs/tags/foo', 'untrusted'],
  ['refs/tags/v1.2', 'untrusted'],
  ['refs/tags/v1.2.3-rc1', 'untrusted'],
  ['refs/tags/v01.2.3', 'untrusted'],
  ['refs/pull/1/merge', 'untrusted'],
  ['main', 'untrusted'],
]) {
  test(`K3: GITHUB_REF ${ref} → ${cls}`, () =>
    within((w) => {
      const r = w.key({ GITHUB_REF: ref });
      assert.equal(r.code, 0, r.err);
      assert.ok(r.out.startsWith(`class=${cls}\n`), r.out);
      assert.ok(w.keyOf(r).startsWith(`ocui-brew-s1-${cls}-`), w.keyOf(r));
    }));
}

// Env and usage refusals → exit 2, no brew call, no plan.
for (const [name, env, args, line] of [
  ['GITHUB_REF unset', { GITHUB_REF: undefined }, null, 'brew-cache: GITHUB_REF is not set'],
  ['GITHUB_REF empty', { GITHUB_REF: '' }, null, 'brew-cache: GITHUB_REF is not set'],
  ['ImageOS missing', { ImageOS: undefined }, null, "brew-cache: ImageOS '' is not a runner image name"],
  ['ImageOS with a space', { ImageOS: 'macOS 15' }, null, "brew-cache: ImageOS 'macOS 15' is not a runner image name"],
  ['ImageVersion x', { ImageVersion: 'x' }, null, "brew-cache: ImageVersion 'x' is not a runner image version"],
  ['RELEASE_ARCH ppc', { RELEASE_ARCH: 'ppc' }, null, "brew-cache: RELEASE_ARCH 'ppc' is not arm64 or x86_64"],
  ['RELEASE_ARCH not the host', { RELEASE_ARCH: OTHER }, null, `brew-cache: RELEASE_ARCH ${OTHER} is not this host's arch ${HOST}`],
  ['not in CI', { CI: undefined }, null, 'brew-cache: runs only in GitHub Actions (CI=true, GITHUB_ACTIONS=true)'],
  ['not in GitHub Actions', { GITHUB_ACTIONS: 'false' }, null, 'brew-cache: runs only in GitHub Actions (CI=true, GITHUB_ACTIONS=true)'],
  ['RUNNER_TEMP relative', { RUNNER_TEMP: 'rt' }, null, 'brew-cache: RUNNER_TEMP must be an absolute existing directory'],
  ['two formulae', {}, ['key', 'openconnect', 'gnutls'], 'usage:'],
  ['a formula off the grammar', {}, ['key', 'Openconnect;rm'], 'usage:'],
  ['no subcommand', {}, [], 'usage:'],
  ['a test-defined subcommand', {}, ['ocui-test-cmd'], 'usage:'],
]) {
  test(`K4: ${name} → exit 2, no brew call`, () =>
    within((w) => {
      const r = args ? w.run(args, env) : w.key(env);
      assert.equal(r.code, 2, r.err);
      assert.ok(r.err.includes(line), r.err);
      assert.equal(r.out, '');
      assert.deepEqual(r.calls, []);
      assert.ok(!existsSync(join(w.rt, 'ocui-brew-plan.json')));
    }));
}

// Brew answers off their grammar → exit 1 naming it; no plan, no key.
for (const [name, edit, line] of [
  ['a dependency ../x', (w) => writeFileSync(join(w.stub, 'deps'), 'gnutls\n../x\n'), "brew-cache: dependency name '../x' is not a formula name"],
  ['a revision -1', (w) => writeFileSync(join(w.stub, 'info.json'), infoOf(CLOSURE.map((x) => (x[0] === 'gnutls' ? ['gnutls', '3.8.14', -1, false] : x)))), 'brew-cache: brew info answered malformed JSON for gnutls'],
  ['a version 1/2', (w) => writeFileSync(join(w.stub, 'info.json'), infoOf(CLOSURE.map((x) => (x[0] === 'gnutls' ? ['gnutls', '1/2', 0, false] : x)))), 'brew-cache: brew info answered malformed JSON for gnutls'],
  ['a version ..', (w) => writeFileSync(join(w.stub, 'info.json'), infoOf(CLOSURE.map((x) => (x[0] === 'gnutls' ? ['gnutls', '..', 0, false] : x)))), 'brew-cache: brew info answered malformed JSON for gnutls'],
  ['keg_only not a boolean', (w) => writeFileSync(join(w.stub, 'info.json'), infoOf(CLOSURE.map((x) => (x[0] === 'gnutls' ? ['gnutls', '3.8.14', 0, 'no'] : x)))), 'brew-cache: brew info answered malformed JSON for gnutls'],
  ['a formula missing from info', (w) => writeFileSync(join(w.stub, 'info.json'), infoOf(CLOSURE.filter((x) => x[0] !== 'gnutls'))), 'brew-cache: brew info answered malformed JSON for gnutls'],
  ['info not JSON', (w) => writeFileSync(join(w.stub, 'info.json'), 'nope'), 'brew-cache: brew info answered malformed JSON'],
  ['a relative cellar', (w) => writeFileSync(join(w.stub, 'cellar'), 'Cellar\n'), 'brew-cache: brew --cellar is not <brew --prefix>/Cellar'],
  ['a cellar outside the prefix', (w) => writeFileSync(join(w.stub, 'cellar'), `${w.rt}\n`), 'brew-cache: brew --cellar is not <brew --prefix>/Cellar'],
  ['a prefix with ..', (w) => writeFileSync(join(w.stub, 'prefix'), `${w.prefix}/../brew\n`), 'brew-cache: brew --prefix is not an absolute existing directory'],
  ['brew update failing', (w) => writeFileSync(join(w.stub, 'update-fail'), ''), 'brew-cache: brew update failed'],
  ['brew deps failing', (w) => writeFileSync(join(w.stub, 'deps-fail'), ''), 'brew-cache: brew deps failed'],
]) {
  test(`K5: ${name} → exit 1, no plan`, () =>
    within((w) => {
      edit(w);
      const r = w.key();
      assert.equal(r.code, 1, r.err);
      assert.ok(r.err.includes(line), r.err);
      assert.equal(r.out, '');
      assert.ok(!existsSync(join(w.rt, 'ocui-brew-plan.json')));
    }));
}

// ---- restore ----

const STAGE = '.ocui-brew-cache';

/** key run, then the staging dir holds the given kegs. */
function planned(w, staged = ['gnutls', 'libunistring', 'p11-kit', 'libtomcrypt', 'openssl@3']) {
  assert.equal(w.key().code, 0);
  for (const n of staged) keg(join(w.ws, STAGE), n, pkg(CLOSURE.find((x) => x[0] === n)), `cached-${n}`);
}

for (const hit of ['', 'false']) {
  test(`R1: CACHE_HIT '${hit}' → miss, no brew call, nothing copied`, () =>
    within((w) => {
      planned(w);
      const before = tree(w.prefix);
      const r = w.run(['restore'], { CACHE_HIT: hit });
      assert.equal(r.code, 0, r.err);
      assert.equal(r.out, 'brew-cache: miss\n');
      assert.deepEqual(r.calls, []);
      assert.deepEqual(tree(w.prefix), before);
    }));
}

test('R2: hit → missing kegs copied, a present keg left as is, opt links set, unlink / link per formula', () =>
  within((w) => {
    planned(w);
    // The image: gnutls at an older version, linked; libunistring already at the planned version.
    keg(join(w.prefix, 'Cellar'), 'gnutls', '3.8.13_2', 'image');
    symlinkSync('../Cellar/gnutls/3.8.13_2', join(w.prefix, 'opt', 'gnutls'));
    const present = keg(join(w.prefix, 'Cellar'), 'libunistring', '1.5', 'image-libunistring');
    symlinkSync('../Cellar/libunistring/1.5', join(w.prefix, 'opt', 'libunistring'));
    const ino = statSync(join(present, 'lib', 'f.dylib')).ino;
    writeFileSync(join(w.stub, 'info.json'), infoOf(CLOSURE, { gnutls: '3.8.13_2', libunistring: '1.5' }));
    const r = w.run(['restore'], { CACHE_HIT: 'true' });
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'brew-cache: hit (4 kegs restored, 4 linked)\n');
    assert.deepEqual(r.calls, [
      'info --json=v2 --formula gnutls libtomcrypt libunistring openssl@3 p11-kit | NAU=1',
      'unlink gnutls | NAU=1',
      'link --overwrite gnutls | NAU=1',
      'link --overwrite libtomcrypt | NAU=1',
      'link --overwrite p11-kit | NAU=1',
      'postinstall gnutls | NAU=1',
      'postinstall libtomcrypt | NAU=1',
      'postinstall openssl@3 | NAU=1',
      'postinstall p11-kit | NAU=1',
    ]);
    assert.equal(readFileSync(join(w.prefix, 'Cellar/gnutls/3.8.14/lib/f.dylib'), 'utf8'), 'cached-gnutls');
    assert.equal(readFileSync(join(w.prefix, 'Cellar/gnutls/3.8.13_2/lib/f.dylib'), 'utf8'), 'image');
    assert.equal(readFileSync(join(present, 'lib', 'f.dylib'), 'utf8'), 'image-libunistring');
    assert.equal(statSync(join(present, 'lib', 'f.dylib')).ino, ino);
    for (const [n, v] of [['gnutls', '3.8.14'], ['p11-kit', '0.26.6'], ['libtomcrypt', '1.18.2_1'], ['openssl@3', '3.6.0'], ['libunistring', '1.5']]) {
      assert.equal(readlinkSync(join(w.prefix, 'opt', n)), `../Cellar/${n}/${v}`, n);
    }
    assert.ok(readdirSync(join(w.prefix, 'opt')).every((n) => !n.startsWith('.')));
  }));

// Guard B: the staging dir holds only planned kegs (closed); anything else → exit 1, Cellar and
// opt untouched, no brew call.
for (const [name, edit, rel] of [
  ['an unplanned formula', (s) => keg(s, 'ocui-test-keg', '1.0'), 'ocui-test-keg'],
  ['another version of a planned formula', (s) => keg(s, 'gnutls', '3.8.13'), 'gnutls/3.8.13'],
  ['a symlinked keg', (s) => { rmSync(join(s, 'p11-kit/0.26.6'), { recursive: true }); symlinkSync('/tmp', join(s, 'p11-kit/0.26.6')); }, 'p11-kit/0.26.6'],
  ['a symlinked formula dir', (s) => { rmSync(join(s, 'p11-kit'), { recursive: true }); symlinkSync('/tmp', join(s, 'p11-kit')); }, 'p11-kit'],
  ['a file at the top', (s) => writeFileSync(join(s, 'gmp'), 'x'), 'gmp'],
  ['a file in a formula dir', (s) => writeFileSync(join(s, 'gnutls', 'README'), 'x'), 'gnutls/README'],
  ['an empty formula dir', (s) => rmSync(join(s, 'gnutls/3.8.14'), { recursive: true }), 'gnutls'],
  ['a keg without its receipt', (s) => rmSync(join(s, 'gnutls/3.8.14/INSTALL_RECEIPT.json')), 'gnutls/3.8.14'],
  ['a receipt that is a symlink', (s) => { rmSync(join(s, 'gnutls/3.8.14/INSTALL_RECEIPT.json')); symlinkSync('/etc/hosts', join(s, 'gnutls/3.8.14/INSTALL_RECEIPT.json')); }, 'gnutls/3.8.14'],
]) {
  test(`R3: hit with ${name} → exit 1 naming ${rel}, nothing copied`, () =>
    within((w) => {
      planned(w);
      edit(join(w.ws, STAGE));
      const before = tree(w.prefix);
      const r = w.run(['restore'], { CACHE_HIT: 'true' });
      assert.equal(r.code, 1, r.err);
      assert.equal(r.err, `brew-cache: restored cache holds ${rel}: not a planned keg\n`);
      assert.deepEqual(r.calls, []);
      assert.deepEqual(tree(w.prefix), before);
    }));
}

test('R3b: hit with the staging dir a symlink, or missing → exit 1', () =>
  within((w) => {
    assert.equal(w.key().code, 0);
    let r = w.run(['restore'], { CACHE_HIT: 'true' });
    assert.equal(r.code, 1);
    assert.equal(r.err, `brew-cache: restored cache ${STAGE} is not a directory\n`);
    symlinkSync(w.rt, join(w.ws, STAGE));
    r = w.run(['restore'], { CACHE_HIT: 'true' });
    assert.equal(r.code, 1);
    assert.equal(r.err, `brew-cache: restored cache ${STAGE} is not a directory\n`);
  }));

test('R4: hit where brew link fails → exit 1 naming it', () =>
  within((w) => {
    planned(w, ['gnutls']);
    writeFileSync(join(w.stub, 'link-fail'), '');
    const r = w.run(['restore'], { CACHE_HIT: 'true' });
    assert.equal(r.code, 1);
    assert.ok(r.err.includes('brew-cache: brew link failed'), r.err);
  }));

for (const hit of ['yes', 'TRUE', '1', 'ocui-test-hit']) {
  test(`R5: CACHE_HIT '${hit}' → exit 2 (restore and stage)`, () =>
    within((w) => {
      planned(w);
      for (const cmd of ['restore', 'stage']) {
        const r = w.run([cmd], { CACHE_HIT: hit, OCUI_BREW_SNAPSHOT: SNAP });
        assert.equal(r.code, 2, `${cmd}: ${r.err}`);
        assert.equal(r.err, `brew-cache: CACHE_HIT '${hit}' is not true, false or empty\n`);
        assert.deepEqual(r.calls, []);
      }
    }));
}

test('R6: restore or stage without a plan → exit 1; a plan off its grammar → exit 1', () =>
  within((w) => {
    let r = w.run(['restore'], { CACHE_HIT: 'true' });
    assert.equal(r.code, 1);
    assert.equal(r.err, 'brew-cache: the cache plan is missing or malformed (run brew-cache.mjs key first)\n');
    writeFileSync(join(w.rt, 'ocui-brew-plan.json'), JSON.stringify({ cellar: join(w.prefix, 'Cellar'), prefix: w.prefix, formulae: [{ name: '../x', pkg_version: '1', keg_only: false }] }));
    r = w.run(['stage'], { CACHE_HIT: '', OCUI_BREW_SNAPSHOT: SNAP });
    assert.equal(r.code, 1);
    assert.equal(r.err, 'brew-cache: the cache plan is missing or malformed (run brew-cache.mjs key first)\n');
  }));

// ---- stage ----

/** The 034.03 snapshot of the closure (stable versions; `edit` maps rows). */
function snapshot(w, edit = (x) => x) {
  const formulae = CLOSURE.map(edit).map(([name, stable]) => ({ name, license: 'MIT', versions: { stable }, urls: { stable: { url: 'https://example.invalid/x.tgz' } } }));
  writeFileSync(join(w.rt, SNAP), JSON.stringify({ formulae }));
}

test('S1: miss → every installed plan keg staged (copies), a missing keg skipped', () =>
  within((w) => {
    assert.equal(w.key().code, 0);
    snapshot(w);
    for (const x of CLOSURE.filter((x) => x[0] !== 'openssl@3')) keg(join(w.prefix, 'Cellar'), x[0], pkg(x), `built-${x[0]}`);
    keg(join(w.prefix, 'Cellar'), 'gnutls', '3.8.13_2', 'image');
    const r = w.run(['stage'], { CACHE_HIT: 'false', OCUI_BREW_SNAPSHOT: SNAP });
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'brew-cache: staged 5 kegs\n');
    assert.deepEqual(r.calls, []);
    assert.deepEqual(readdirSync(join(w.ws, STAGE)).sort(), ['gnutls', 'libtomcrypt', 'libunistring', 'openconnect', 'p11-kit']);
    assert.deepEqual(readdirSync(join(w.ws, STAGE, 'gnutls')), ['3.8.14']);
    assert.deepEqual(readdirSync(join(w.ws, STAGE, 'libtomcrypt')), ['1.18.2_1']);
    assert.equal(readFileSync(join(w.ws, STAGE, 'gnutls/3.8.14/lib/f.dylib'), 'utf8'), 'built-gnutls');
    assert.ok(existsSync(join(w.prefix, 'Cellar/gnutls/3.8.14/lib/f.dylib')));
  }));

test('S2: hit → nothing staged', () =>
  within((w) => {
    assert.equal(w.key().code, 0);
    snapshot(w);
    keg(join(w.prefix, 'Cellar'), 'gnutls', '3.8.14');
    const r = w.run(['stage'], { CACHE_HIT: 'true', OCUI_BREW_SNAPSHOT: SNAP });
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'brew-cache: hit, nothing staged\n');
    assert.ok(!existsSync(join(w.ws, STAGE)));
  }));

test('S3: miss with a snapshot version other than the plan → exit 1 naming it, nothing staged', () =>
  within((w) => {
    assert.equal(w.key().code, 0);
    snapshot(w, (x) => (x[0] === 'p11-kit' ? ['p11-kit', '0.26.7', 0, false] : x));
    keg(join(w.prefix, 'Cellar'), 'p11-kit', '0.26.6');
    const r = w.run(['stage'], { CACHE_HIT: '', OCUI_BREW_SNAPSHOT: SNAP });
    assert.equal(r.code, 1);
    assert.equal(r.err, 'brew-cache: snapshot p11-kit 0.26.7 differs from the cache plan 0.26.6\n');
    assert.ok(!existsSync(join(w.ws, STAGE)));
  }));

test('S4: the revision suffix is not part of the snapshot comparison (1.18.2 vs plan 1.18.2_1 passes)', () =>
  within((w) => {
    assert.equal(w.key().code, 0);
    snapshot(w);
    keg(join(w.prefix, 'Cellar'), 'libtomcrypt', '1.18.2_1');
    const r = w.run(['stage'], { CACHE_HIT: '', OCUI_BREW_SNAPSHOT: SNAP });
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'brew-cache: staged 1 kegs\n');
  }));

test('S5: miss with the staging dir already present, or a snapshot missing or off grammar → exit 1 / 2', () =>
  within((w) => {
    assert.equal(w.key().code, 0);
    let r = w.run(['stage'], { CACHE_HIT: '', OCUI_BREW_SNAPSHOT: SNAP });
    assert.equal(r.code, 1);
    assert.equal(r.err, 'brew-cache: the brew snapshot is missing or malformed\n');
    snapshot(w);
    r = w.run(['stage'], { CACHE_HIT: '', OCUI_BREW_SNAPSHOT: '../x.json' });
    assert.equal(r.code, 2);
    assert.equal(r.err, "brew-cache: OCUI_BREW_SNAPSHOT must be a file name of the job's temp dir (RUNNER_TEMP)\n");
    mkdirSync(join(w.ws, STAGE));
    r = w.run(['stage'], { CACHE_HIT: '', OCUI_BREW_SNAPSHOT: SNAP });
    assert.equal(r.code, 1);
    assert.equal(r.err, `brew-cache: ${STAGE} exists before staging\n`);
  }));

test('S6: round trip: stage on a miss, then restore on a hit into an empty Cellar → same kegs and links', () =>
  within((w) => {
    assert.equal(w.key().code, 0);
    snapshot(w);
    for (const x of CLOSURE) keg(join(w.prefix, 'Cellar'), x[0], pkg(x), `built-${x[0]}`);
    assert.equal(w.run(['stage'], { CACHE_HIT: '', OCUI_BREW_SNAPSHOT: SNAP }).code, 0);
    const built = tree(join(w.prefix, 'Cellar'));
    rmSync(join(w.prefix, 'Cellar'), { recursive: true });
    mkdirSync(join(w.prefix, 'Cellar'));
    const r = w.run(['restore'], { CACHE_HIT: 'true' });
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, `brew-cache: hit (${CLOSURE.length} kegs restored, ${CLOSURE.length} linked)\n`);
    assert.deepEqual(tree(join(w.prefix, 'Cellar')), built);
    assert.equal(realpathSync(join(w.prefix, 'opt', 'gnutls')), realpathSync(join(w.prefix, 'Cellar/gnutls/3.8.14')));
  }));

// ---- Task 034.04: the key's list is brew-current's closure; stage refuses a snapshot it does not cover. ----

for (const [name, files] of [
  ['only in the installed deps', { 'deps-installed': 'gmp\n' }],
  ['only in the bundle walk', { walk: 'gmp\nopenconnect\n' }],
  ['in all three sources', { deps: `${CLOSURE.slice(1).map((r) => r[0]).join('\n')}\ngmp\n`, 'deps-installed': 'gmp\n', walk: 'gmp\n' }],
]) {
  test(`K6: a formula ${name} → in the plan once and in the key`, () =>
    within((w) => {
      const base = w.keyOf(w.key());
      for (const [f, v] of Object.entries(files)) writeFileSync(join(w.stub, f), v);
      writeFileSync(join(w.stub, 'info.json'), infoOf([...CLOSURE, ['gmp', '6.3.0', 0, false]]));
      const r = w.key();
      assert.equal(r.code, 0, r.err);
      assert.match(w.keyOf(r), KEY_RE);
      assert.notEqual(w.keyOf(r), base);
      const plan = JSON.parse(readFileSync(join(w.rt, 'ocui-brew-plan.json'), 'utf8'));
      assert.equal(plan.formulae.filter((f) => f.name === 'gmp').length, 1);
      assert.equal(plan.formulae.length, CLOSURE.length + 1);
      const infoCall = r.calls.find((c) => c.startsWith('info '));
      assert.equal(infoCall.split(' | ')[0].split(' ').filter((x) => x === 'gmp').length, 1, infoCall);
    }));
}

for (const [name, files, line] of [
  ['the walk failing', { 'walk-fail': '' }, 'brew-cache: the bundle walk failed'],
  ['a walk name ../x', { walk: 'gnutls\n../x\n' }, "brew-cache: dependency name '../x' is not a formula name"],
  ['an installed-deps name off grammar', { 'deps-installed': 'Ocui;q9\n' }, "brew-cache: dependency name 'Ocui;q9' is not a formula name"],
]) {
  test(`K6: ${name} → exit 1, no plan, no key`, () =>
    within((w) => {
      for (const [f, v] of Object.entries(files)) writeFileSync(join(w.stub, f), v);
      const r = w.key();
      assert.equal(r.code, 1, r.err);
      assert.ok(r.err.includes(line), r.err);
      assert.equal(r.out, '');
      assert.ok(!existsSync(join(w.rt, 'ocui-brew-plan.json')));
    }));
}

test('S7: miss with a snapshot formula outside the cache plan → exit 1 naming it, nothing staged', () =>
  within((w) => {
    assert.equal(w.key().code, 0);
    const formulae = [...CLOSURE, ['ocui-test-formula', '1.0', 0, false]].map(([name, stable]) => ({ name, license: 'MIT', versions: { stable }, urls: { stable: { url: 'https://example.invalid/x.tgz' } } }));
    writeFileSync(join(w.rt, SNAP), JSON.stringify({ formulae }));
    for (const x of CLOSURE) keg(join(w.prefix, 'Cellar'), x[0], pkg(x));
    const r = w.run(['stage'], { CACHE_HIT: '', OCUI_BREW_SNAPSHOT: SNAP });
    assert.equal(r.code, 1, r.out);
    assert.equal(r.err, 'brew-cache: snapshot ocui-test-formula is not in the cache plan\n');
    assert.ok(!existsSync(join(w.ws, STAGE)));
  }));

// Dry run 47053214661: a copied keg's .bottle/etc reaches <prefix>/etc only through brew postinstall.
test('R7: hit → brew postinstall for each copied keg (sorted), none for a keg already in the Cellar', () =>
  within((w) => {
    planned(w, ['openconnect', 'gnutls', 'p11-kit']);
    keg(join(w.prefix, 'Cellar'), 'gnutls', '3.8.14', 'image');
    const r = w.run(['restore'], { CACHE_HIT: 'true' });
    assert.equal(r.code, 0, r.err);
    assert.deepEqual(r.calls.filter((c) => c.startsWith('postinstall')), ['postinstall openconnect | NAU=1', 'postinstall p11-kit | NAU=1']);
    assert.equal(r.out, 'brew-cache: hit (2 kegs restored, 3 linked)\n');
  }));

test('R7: hit where brew postinstall fails → exit 1 naming it', () =>
  within((w) => {
    planned(w, ['openconnect']);
    writeFileSync(join(w.stub, 'postinstall-fail'), '');
    const r = w.run(['restore'], { CACHE_HIT: 'true' });
    assert.equal(r.code, 1, r.out);
    assert.ok(r.err.includes('brew-cache: brew postinstall failed'), r.err);
    assert.equal(r.out, '');
  }));

test('R7: miss → no postinstall call', () =>
  within((w) => {
    planned(w);
    const r = w.run(['restore'], { CACHE_HIT: 'false' });
    assert.equal(r.code, 0, r.err);
    assert.deepEqual(r.calls, []);
  }));
