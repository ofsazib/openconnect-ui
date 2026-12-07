// Task 034.05 (ADR 0019, §8b Guard 4 revised): scripts/release/brew-install.mjs (`tap`, `install`)
// against stub `brew`, `git` and `sw_vers` first on PATH and a fake Homebrew prefix (Cellar/, opt/)
// in a temp dir. The script runs from a temp copy of scripts/ with its own packaging/brew-lock.txt
// and a stub packaging/bundle-openconnect.sh (the bundle walk, the closure's third source).
// Replaces 034.01-034.04's brew-current.mjs tests; the 034.03 snapshot cases (S*) carry over.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { arch } from 'node:os';
import { chmodSync, copyFileSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { TARGETS, formatLock } from '../lib/brew-lock.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const HOST = { arm64: 'arm64', x64: 'x86_64' }[arch()];
const OTHER = HOST === 'arm64' ? 'x86_64' : 'arm64';
const TAG = TARGETS[HOST].tag;
const CORE = 'c'.repeat(40);
const SNAP = 'brew-snapshot.json';
const sha = (c) => c.repeat(64);

// The brew stub: `<argv> | NIAPI=<…> | NAU=<…>` to $STUB/calls; $STUB/<sub>-fail → exit 1;
// update ok; --repository/--prefix/--cellar from files; info → $STUB/info-api.json when
// HOMEBREW_NO_INSTALL_FROM_API is unset and that file exists (Homebrew's API), else $STUB/info.json
// (the pinned tap); deps as 034.04; uninstall removes $CELLAR/<f> and opt/<f>; install creates, per
// formula, $CELLAR/<f>/<$STUB/pkg-<f>> with receipt $STUB/rcpt-<f> and opt/<f> → that keg, and marks
// $STUB/installed.
const BREW = `#!/bin/bash
printf '%s | NIAPI=%s | NAU=%s\\n' "$*" "\${HOMEBREW_NO_INSTALL_FROM_API:-}" "\${HOMEBREW_NO_AUTO_UPDATE:-}" >> "$STUB/calls"
[ -e "$STUB/$1-fail" ] && { echo "Error: $1 failed" >&2; exit 1; }
P=$(cat "$STUB/prefix")
case $1 in
  update) exit 0 ;;
  --repository) cat "$STUB/repository" ;;
  --prefix) echo "$P" ;;
  --cellar) echo "$P/Cellar" ;;
  deps) if [ "$3" = --installed ]; then cat "$STUB/deps-installed"; else cat "$STUB/deps"; fi ;;
  info) if [ -z "\${HOMEBREW_NO_INSTALL_FROM_API:-}" ] && [ -e "$STUB/info-api.json" ]; then cat "$STUB/info-api.json"; else cat "$STUB/info.json"; fi ;;
  uninstall) f=\${!#}; rm -rf "$P/Cellar/$f" "$P/opt/$f" ;;
  install) shift 2; for f in "$@"; do k=$(cat "$STUB/pkg-$f"); mkdir -p "$P/Cellar/$f/$k"; cp "$STUB/rcpt-$f" "$P/Cellar/$f/$k/INSTALL_RECEIPT.json"; ln -sfn "../Cellar/$f/$k" "$P/opt/$f"; done; : > "$STUB/installed" ;;
  *) echo "stub: unexpected $*" >&2; exit 3 ;;
esac
`;
// git stub: `git <argv>` to $STUB/calls; $STUB/fetch-fail; rev-parse → $STUB/head-after once
// installed (when it exists), else $STUB/head; init creates <dir>/.git; remote → $STUB/remotes.
const GIT = `#!/bin/bash
printf 'git %s\\n' "$*" >> "$STUB/calls"
d=$2; shift 2
case $1 in
  init) mkdir -p "$d/.git" ;;
  remote) if [ $# -eq 1 ]; then cat "$STUB/remotes" 2>/dev/null; fi ;;
  fetch) [ -e "$STUB/fetch-fail" ] && exit 1; exit 0 ;;
  checkout) exit 0 ;;
  rev-parse) if [ -e "$STUB/installed" ] && [ -e "$STUB/head-after" ]; then cat "$STUB/head-after"; else cat "$STUB/head"; fi ;;
  *) exit 3 ;;
esac
`;
const SW = `#!/bin/bash
printf 'sw_vers %s\\n' "$*" >> "$STUB/calls"
cat "$STUB/sw"
`;
const WALK = `#!/bin/bash
printf 'walk %s\\n' "$*" >> "$STUB/calls"
[ -e "$STUB/walk-fail" ] && exit 1
cat "$STUB/walk"
`;

/** The fixture formulae: name, version, revision, the HOST source kind. */
const F = [
  { name: 'openconnect', version: '9.21', revision: 0, bottle: true },
  { name: 'gmp', version: '6.3.0', revision: 0, bottle: true },
  { name: 'gnutls', version: '3.8.14', revision: 0, bottle: false },
  { name: 'p11-kit', version: '0.26.6', revision: 0, bottle: true },
  { name: 'stoken', version: '0.93', revision: 2, bottle: true },
];
const pkgOf = (f) => (f.revision > 0 ? `${f.version}_${f.revision}` : f.version);
const bottleSha = (n) => sha(String(n.length % 10));
const srcSha = (n) => sha(String((n.length + 3) % 10));

/** The lock of `formulae` for both arches (the other arch's rows are source rows). */
function lockOf(formulae = F, core = CORE) {
  const rows = [];
  for (const f of formulae) {
    rows.push({ formula: f.name, version: f.version, arch: HOST, source: f.bottle ? `bottle:${TAG}` : 'source', sha256: f.bottle ? bottleSha(f.name) : srcSha(f.name) });
    rows.push({ formula: f.name, version: f.version, arch: OTHER, source: 'source', sha256: srcSha(f.name) });
  }
  return formatLock({ core, rows });
}
/** The pinned tap's `brew info` of `formulae` (each with `edit(f)` applied to its JSON). */
function infoOf(formulae = F, edit = {}) {
  return JSON.stringify({
    formulae: formulae.map((f) => {
      const doc = {
        name: f.name,
        versions: { stable: f.version },
        revision: f.revision,
        keg_only: false,
        license: `ocui-lic-${f.name}`,
        urls: { stable: { url: `https://example.invalid/${f.name}-${f.version}.tar.gz`, checksum: srcSha(f.name) } },
        bottle: { stable: { files: f.bottle ? { [TAG]: { sha256: bottleSha(f.name) } } : {} } },
      };
      return edit[f.name] ? edit[f.name](doc) : doc;
    }),
    casks: [],
  });
}
/** An install receipt (`__TAP__` is replaced by the world's tap path when written). */
const receipt = (f, { head = null, poured = f.bottle, path = `__TAP__/Formula/${f.name[0]}/${f.name}.rb`, api = false } = {}) =>
  JSON.stringify({ poured_from_bottle: poured, loaded_from_api: api, loaded_from_internal_api: false, source: { path, tap_git_head: head, tap: 'homebrew/core' } });

/** The world's helpers: a keg with a receipt (null: no receipt) and the opt link to it. */
function addMethods(w) {
  w.keg = (name, k, rcpt, link = true) => {
    const d = join(w.prefix, 'Cellar', name, k);
    mkdirSync(d, { recursive: true });
    if (rcpt !== null) writeFileSync(join(d, 'INSTALL_RECEIPT.json'), rcpt.replaceAll('__TAP__', w.tap));
    if (link) {
      rmSync(join(w.prefix, 'opt', name), { force: true });
      symlinkSync(`../Cellar/${name}/${k}`, join(w.prefix, 'opt', name));
    }
  };
  w.dropKeg = (name) => {
    rmSync(join(w.prefix, 'Cellar', name), { recursive: true, force: true });
    rmSync(join(w.prefix, 'opt', name), { force: true });
  };
  w.write = (k, v) => writeFileSync(join(w.stub, k), v.replaceAll('__TAP__', w.tap));
  w.run = (args = ['install', 'openconnect'], env = {}) => {
    const e = { PATH: `${w.bin}:${dirname(process.execPath)}:/usr/bin:/bin`, STUB: w.stub, CI: 'true', GITHUB_ACTIONS: 'true', RELEASE_ARCH: HOST, RUNNER_TEMP: w.rt, OCUI_BREW_SNAPSHOT: SNAP, GH_TOKEN: `ghs_${'ocuiTestTokenValue'}${'0'.repeat(18)}`, ...env };
    for (const [k, v] of Object.entries(e)) if (v === undefined) delete e[k];
    rmSync(join(w.stub, 'calls'), { force: true });
    const r = spawnSync('node', [join(w.repo, 'scripts/release/brew-install.mjs'), ...args], { encoding: 'utf8', env: e });
    const calls = existsSync(join(w.stub, 'calls')) ? readFileSync(join(w.stub, 'calls'), 'utf8').trim().split('\n') : [];
    const snap = existsSync(join(w.rt, SNAP)) && lstatSync(join(w.rt, SNAP)).isFile() ? JSON.parse(readFileSync(join(w.rt, SNAP), 'utf8')) : null;
    return { code: r.status, out: r.stdout, err: r.stderr, calls, snap };
  };
  w.done = () => {
    chmodSync(w.rt, 0o755);
    rmSync(w.dir, { recursive: true, force: true });
  };
  return w;
}
function within(opts, fn) {
  if (typeof opts === 'function') return within({}, opts);
  const w = worldWith(opts);
  try {
    return fn(w);
  } finally {
    w.done();
  }
}
/** A temp world: stubs, a fake prefix with every fixture keg in state (a), a repo copy, RUNNER_TEMP. */
function worldWith(opts) {
  const formulae = opts.formulae ?? F;
  const dir = mkdtempSync(join(tmpdir(), 'ocui-brew-install-'));
  const w = { dir, stub: join(dir, 'stub'), bin: join(dir, 'bin'), prefix: join(dir, 'brew'), repo: join(dir, 'repo'), rt: join(dir, 'rt'), brewRepo: join(dir, 'brew-repo') };
  addMethods(w);
  w.tap = join(w.brewRepo, 'Library/Taps/homebrew/homebrew-core');
  for (const d of [w.stub, w.bin, join(w.prefix, 'Cellar'), join(w.prefix, 'opt'), join(w.repo, 'scripts/lib'), join(w.repo, 'scripts/release'), join(w.repo, 'packaging'), w.rt, w.brewRepo]) mkdirSync(d, { recursive: true });
  for (const p of ['lib/brew-lock.mjs', 'release/brew-install.mjs', 'release/brew-closure.mjs']) copyFileSync(join(ROOT, 'scripts', p), join(w.repo, 'scripts', p));
  writeFileSync(join(w.repo, 'packaging/bundle-openconnect.sh'), WALK);
  writeFileSync(join(w.repo, 'packaging/brew-lock.txt'), lockOf(formulae));
  for (const [n, s] of [['brew', BREW], ['git', GIT], ['sw_vers', SW]]) {
    writeFileSync(join(w.bin, n), s);
    chmodSync(join(w.bin, n), 0o755);
  }
  const files = {
    prefix: w.prefix,
    repository: `${w.brewRepo}\n`,
    head: `${CORE}\n`,
    sw: '15.6\n',
    deps: `${formulae.filter((f) => f.name !== 'openconnect').map((f) => f.name).join('\n')}\n`,
    'deps-installed': '',
    walk: `${formulae.filter((f) => f.name !== 'stoken').map((f) => f.name).sort().join('\n')}\n`,
    'info.json': infoOf(formulae),
  };
  for (const [k, v] of Object.entries(files)) w.write(k, v);
  for (const f of formulae) {
    w.write(`pkg-${f.name}`, pkgOf(f));
    w.write(`rcpt-${f.name}`, receipt(f));
    w.keg(f.name, pkgOf(f), receipt(f));
  }
  return w;
}

const NAMES = F.map((f) => f.name).sort().join(' ');
const CLOSED = 'openconnect gmp gnutls p11-kit stoken';
const PIN = 'NIAPI=1 | NAU=1';
const GUARD_CALLS = [
  `git -C TAP rev-parse HEAD`,
  `deps --formula openconnect | ${PIN}`,
  `deps --formula --installed openconnect | ${PIN}`,
  'walk --formulae',
  `info --json=v2 --formula ${CLOSED} | ${PIN}`,
];
const tapIn = (w, calls) => calls.map((c) => c.replace(w.tap, 'TAP'));

// ---- install: happy paths (B1, B2, B4 (a)) ----

test('B4 (a): a receipt naming the lock\'s core as tap_git_head is ours too', () =>
  within((w) => {
    for (const f of F) w.keg(f.name, pkgOf(f), receipt(f, { head: CORE }));
    const r = w.run();
    assert.equal(r.code, 0, r.err);
    assert.ok(!r.calls.some((c) => /^(un)?install/.test(c)), r.calls.join('\n'));
  }));

test('B4 (a): every keg ours (a cache-restored state) → no uninstall/install call; the exact calls; the snapshot is the lock', () =>
  within((w) => {
    const r = w.run();
    assert.equal(r.code, 0, r.err);
    assert.deepEqual(tapIn(w, r.calls), [
      'sw_vers -productVersion',
      `--repository | ${PIN}`,
      'git -C TAP rev-parse HEAD',
      `--prefix | ${PIN}`,
      `--cellar | ${PIN}`,
      `info --json=v2 --formula ${NAMES} | ${PIN}`,
      ...GUARD_CALLS,
    ]);
    assert.equal(r.out, `brew-install: 5 formulae at the lock (core ${CORE.slice(0, 12)}, 0 installed)\n`);
    assert.deepEqual(r.snap, {
      formulae: F.map((f) => ({ name: f.name, license: `ocui-lic-${f.name}`, versions: { stable: f.version }, urls: { stable: { url: `https://example.invalid/${f.name}-${f.version}.tar.gz` } } })),
    });
    assert.deepEqual(readdirSync(w.rt), [SNAP]);
  }));

test('B1: gnutls a runner-image keg 3.8.13_2 (state c) → uninstall --force, install --formula gnutls; no update/upgrade; every brew call pinned', () =>
  within((w) => {
    w.dropKeg('gnutls');
    w.keg('gnutls', '3.8.13_2', receipt(F[2], { head: '0'.repeat(40) }));
    const r = w.run();
    assert.equal(r.code, 0, r.err);
    assert.deepEqual(tapIn(w, r.calls), [
      'sw_vers -productVersion',
      `--repository | ${PIN}`,
      'git -C TAP rev-parse HEAD',
      `--prefix | ${PIN}`,
      `--cellar | ${PIN}`,
      `info --json=v2 --formula ${NAMES} | ${PIN}`,
      `uninstall --ignore-dependencies --force gnutls | ${PIN}`,
      `install --formula gnutls | ${PIN}`,
      ...GUARD_CALLS,
    ]);
    for (const c of r.calls) assert.ok(!/^(update|upgrade)\b/.test(c), c);
    assert.equal(r.out, `brew-install: 5 formulae at the lock (core ${CORE.slice(0, 12)}, 1 installed)\n`);
    assert.deepEqual(readdirSync(join(w.prefix, 'Cellar/gnutls')), ['3.8.14']);
  }));

test('B2 (AC2, §13.1): Homebrew\'s API has gnutls 3.8.15, the pinned tap 3.8.14 → installs 3.8.14 and passes', () =>
  within((w) => {
    w.dropKeg('gnutls');
    w.write('info-api.json', infoOf(F.map((f) => (f.name === 'gnutls' ? { ...f, version: '3.8.15' } : f))));
    const r = w.run();
    assert.equal(r.code, 0, r.err);
    assert.ok(r.calls.includes(`install --formula gnutls | ${PIN}`), r.calls.join('\n'));
    assert.equal(r.snap.formulae.find((f) => f.name === 'gnutls').versions.stable, '3.8.14');
    assert.ok(!r.calls.some((c) => /^(update|upgrade)\b/.test(c)), r.calls.join('\n'));
    assert.ok(existsSync(join(w.prefix, 'Cellar/gnutls/3.8.14')));
  }));

// ---- install: keg states (B4) ----

for (const [name, setup, wantInstalled] of [
  ['(b) a runner-image keg at 3.8.14 from another commit', (w) => w.keg('gnutls', '3.8.14', receipt(F[2], { head: '0'.repeat(40) })), 'gnutls'],
  ['(b) a runner-image keg at 3.8.14 poured in API mode', (w) => w.keg('gnutls', '3.8.14', receipt(F[2], { path: '/x/Library/Caches/Homebrew/api/internal/packages.jws.json', api: true })), 'gnutls'],
  ['(b) poured_from_bottle false for a bottle row', (w) => w.keg('gmp', '6.3.0', receipt(F[1], { poured: false })), 'gmp'],
  ['(b) poured_from_bottle true for a source row', (w) => w.keg('gnutls', '3.8.14', receipt(F[2], { poured: true })), 'gnutls'],
  ['(b) no receipt', (w) => {
    rmSync(join(w.prefix, 'Cellar/gmp/6.3.0/INSTALL_RECEIPT.json'));
  }, 'gmp'],
  ['(b) the receipt a directory', (w) => {
    rmSync(join(w.prefix, 'Cellar/gmp/6.3.0/INSTALL_RECEIPT.json'));
    mkdirSync(join(w.prefix, 'Cellar/gmp/6.3.0/INSTALL_RECEIPT.json'));
  }, 'gmp'],
  ['(b) the receipt not JSON', (w) => writeFileSync(join(w.prefix, 'Cellar/gmp/6.3.0/INSTALL_RECEIPT.json'), 'nope'), 'gmp'],
  ['(c) keg 0.93_1 with pinned revision 2 (P 0.93_2)', (w) => {
    w.dropKeg('stoken');
    w.keg('stoken', '0.93_1', receipt(F[4]));
  }, 'stoken'],
  ['(c) another version linked (3.8.13_2)', (w) => {
    w.dropKeg('gnutls');
    w.keg('gnutls', '3.8.13_2', receipt(F[2]));
  }, 'gnutls'],
]) {
  test(`B4 ${name} → uninstall --force and install, then pass`, () =>
    within((w) => {
      setup(w);
      const r = w.run();
      assert.equal(r.code, 0, r.err);
      const i = r.calls.indexOf(`uninstall --ignore-dependencies --force ${wantInstalled} | ${PIN}`);
      const j = r.calls.indexOf(`install --formula ${wantInstalled} | ${PIN}`);
      assert.ok(i >= 0 && j > i, r.calls.join('\n'));
      assert.equal(r.calls.filter((c) => c.startsWith('uninstall')).length, 1);
    }));
}

test('B4 (d) no keg → install only, no uninstall; several absent → one sorted install call', () =>
  within((w) => {
    for (const n of ['stoken', 'gmp']) w.dropKeg(n);
    const r = w.run();
    assert.equal(r.code, 0, r.err);
    assert.ok(!r.calls.some((c) => c.startsWith('uninstall')), r.calls.join('\n'));
    assert.ok(r.calls.includes(`install --formula gmp stoken | ${PIN}`), r.calls.join('\n'));
    assert.equal(r.out, `brew-install: 5 formulae at the lock (core ${CORE.slice(0, 12)}, 2 installed)\n`);
  }));

// ---- install: failures (B3) ----

test('B3 (§8 edge 1): brew install failing → exit 1 naming the formulae, no snapshot', () =>
  within((w) => {
    w.dropKeg('gnutls');
    w.dropKeg('p11-kit');
    w.write('install-fail', '');
    const r = w.run();
    assert.equal(r.code, 1, r.out);
    assert.ok(r.err.endsWith('brew-install: brew install failed (gnutls p11-kit)\n'), r.err);
    assert.equal(r.snap, null);
  }));

test('B3: brew uninstall failing → exit 1 naming it, no install call', () =>
  within((w) => {
    w.keg('gnutls', '3.8.14', receipt(F[2], { head: '0'.repeat(40) }));
    w.write('uninstall-fail', '');
    const r = w.run();
    assert.equal(r.code, 1);
    assert.ok(r.err.endsWith('brew-install: brew uninstall gnutls failed\n'), r.err);
    assert.ok(!r.calls.some((c) => c.startsWith('install')), r.calls.join('\n'));
  }));

// ---- Guard 4 (G1-G8) ----

/** Runs with the install stub writing a receipt or keg other than the lock's for `name`. */
for (const [name, setup, msg] of [
  // G1: version ≠ lock.
  ['G1: the pinned tap has gnutls 3.8.15', (w) => w.write('info.json', infoOf(F, { gnutls: (d) => ({ ...d, versions: { stable: '3.8.15' } }) })), 'brew-install: gnutls: homebrew/core has 3.8.15, the lock 3.8.14\n'],
  ['G1: the opt link → gnutls/3.8.15 after install', (w) => {
    w.dropKeg('gnutls');
    w.write('pkg-gnutls', '3.8.15');
  }, 'brew-install: gnutls installed 3.8.15, the pinned keg is 3.8.14 (lock 3.8.14)\n'],
  ['G1: the opt link → stoken/0.93_1 (pinned 0.93_2)', (w) => {
    w.keg('stoken', '0.93_1', receipt(F[4]));
  }, 'brew-install: stoken installed 0.93_1, the pinned keg is 0.93_2 (lock 0.93)\n'],
  ['G1: no opt link', (w) => rmSync(join(w.prefix, 'opt/gmp')), 'brew-install: gmp installed nothing, the pinned keg is 6.3.0 (lock 6.3.0)\n'],
  // G2: sha / source ≠ lock.
  ['G2: the bottle sha differs', (w) => w.write('info.json', infoOf(F, { gmp: (d) => ({ ...d, bottle: { stable: { files: { [TAG]: { sha256: sha('f') } } } } }) })), `brew-install: gmp: the ${HOST} bottle:${TAG} sha256 ${sha('f')} differs from the lock ${bottleSha('gmp')}\n`],
  ['G2: the source checksum differs', (w) => w.write('info.json', infoOf(F, { gnutls: (d) => ({ ...d, urls: { stable: { ...d.urls.stable, checksum: sha('f') } } }) })), `brew-install: gnutls: the ${HOST} source sha256 ${sha('f')} differs from the lock ${srcSha('gnutls')}\n`],
  ['G2: the source kind differs (row source, the formula has a bottle)', (w) => w.write('info.json', infoOf(F, { gnutls: (d) => ({ ...d, bottle: { stable: { files: { [TAG]: { sha256: sha('9') } } } } }) })), `brew-install: gnutls: homebrew/core installs bottle:${TAG} on ${HOST}, the lock says source\n`],
  // G3 / G4: closure ≠ rows.
  ['G3: the walk reaches ocui-q9 (no row)', (w) => w.write('walk', 'gmp\ngnutls\nocui-q9\nopenconnect\np11-kit\n'), `brew-install: ocui-q9 is in openconnect's closure but has no lock row (arch ${HOST})\n`],
  ['G4: a lock row stoken outside the closure', (w) => w.write('deps', 'gmp\ngnutls\np11-kit\n'), `brew-install: lock row stoken (arch ${HOST}) is not in openconnect's closure\n`],
  // G5: receipt after install.
  ['G5: the installed receipt names another commit', (w) => {
    w.dropKeg('gmp');
    w.write('rcpt-gmp', receipt(F[1], { head: 'd'.repeat(40) }));
  }, `brew-install: gmp: installed from ${'d'.repeat(40)}, not the lock's core ${CORE}\n`],
  ['G5: the installed receipt loaded from the API', (w) => {
    w.dropKeg('gmp');
    w.write('rcpt-gmp', receipt(F[1], { api: true }));
  }, null],
  ['G5: the installed receipt from the API cache path', (w) => {
    w.dropKeg('gmp');
    w.write('rcpt-gmp', receipt(F[1], { path: '/Users/x/Library/Caches/Homebrew/api/internal/packages.arm64_sequoia.jws.json' }));
  }, 'brew-install: gmp: installed from /Users/x/Library/Caches/Homebrew/api/internal/packages.arm64_sequoia.jws.json, not the pinned homebrew/core checkout\n'],
  ['G5: the installed receipt from another tap', (w) => {
    w.dropKeg('gmp');
    w.write('rcpt-gmp', receipt(F[1], { path: '/opt/homebrew/Library/Taps/ocui/homebrew-q9/Formula/gmp.rb' }));
  }, null],
  ['G5: a receipt path escaping the tap with ..', (w) => {
    w.dropKeg('gmp');
    w.write('rcpt-gmp', receipt(F[1], { path: '__TAP__/Formula/../../ocui-q9/Formula/g/gmp.rb' }));
  }, null],
  ['G5: a receipt for another formula file', (w) => {
    w.dropKeg('gmp');
    w.write('rcpt-gmp', receipt(F[1], { path: '__TAP__/Formula/g/gmpx.rb' }));
  }, null],
  ['G5: a receipt without source', (w) => {
    w.dropKeg('gmp');
    w.write('rcpt-gmp', '{"poured_from_bottle":true}');
  }, 'brew-install: gmp: installed from no formula file, not the pinned homebrew/core checkout\n'],
  ['G5: the installed receipt says built from source for a bottle row', (w) => {
    w.dropKeg('gmp');
    w.write('rcpt-gmp', receipt(F[1], { poured: false }));
  }, `brew-install: gmp: poured_from_bottle false, the lock says bottle:${TAG}\n`],
  ['G5: the installed receipt not JSON', (w) => {
    w.dropKeg('gmp');
    w.write('rcpt-gmp', 'nope');
  }, 'brew-install: gmp: its install receipt is not JSON\n'],
  // G6: the tap head.
  ['G6: homebrew/core moved after the install', (w) => {
    w.dropKeg('gmp');
    w.write('head-after', `${'e'.repeat(40)}\n`);
  }, `brew-install: homebrew/core is at ${'e'.repeat(40)}, not the lock's ${CORE}\n`],
  // G8: malformed brew JSON.
  ['G8: brew info not JSON', (w) => w.write('info.json', 'nope'), 'brew-install: brew info answered malformed JSON\n'],
  ['G8: brew info without formulae', (w) => w.write('info.json', '{"casks":[]}'), 'brew-install: brew info answered malformed JSON\n'],
  ['G8: a formula missing from brew info', (w) => w.write('info.json', infoOf(F.filter((f) => f.name !== 'gmp'))), 'brew-install: brew info has no formula gmp\n'],
  ['G8: a source row without a checksum', (w) => w.write('info.json', infoOf(F, { gnutls: (d) => ({ ...d, urls: { stable: { url: d.urls.stable.url } } }) })), 'brew-install: brew info answered malformed JSON for gnutls: no bottle for this arch and no 64-hex source checksum\n'],
  ['G8: a revision that is not an integer', (w) => w.write('info.json', infoOf(F, { gmp: (d) => ({ ...d, revision: '1' }) })), 'brew-install: brew info answered malformed JSON for gmp\n'],
]) {
  test(`${name} → exit 1, no snapshot`, () =>
    within((w) => {
      setup(w);
      const r = w.run();
      assert.equal(r.code, 1, r.out);
      assert.ok(msg === null ? /^brew-install: gmp: installed from .*, not the pinned homebrew\/core checkout\n$/m.test(r.err) : r.err.endsWith(msg), r.err);
      assert.equal(r.snap, null);
    }));
}

// ---- Round 2 (review F1): the receipt's API flags, a closed list of accepted values ----
// State (a) and G4.6 accept loaded_from_api / loaded_from_internal_api only absent, null or false
// (brew-install.mjs API_FLAG_OK). Every other value, a construct defined here, is state (b) before
// the install and a G4.6 refusal after it.
/** A gmp receipt of the pinned checkout with `flags` merged in (an `undefined` flag is left out). */
const flagReceipt = (flags) =>
  JSON.stringify({ poured_from_bottle: true, source: { path: '__TAP__/Formula/g/gmp.rb', tap_git_head: null }, ...flags });
const REFUSED_FLAG_VALUES = [['the string "true"', 'true'], ['the string "false"', 'false'], ['1', 1], ['0', 0], ['{}', {}], ['[]', []], ['""', ''], ['true', true]];
const ACCEPTED_FLAG_VALUES = [['absent', undefined], ['null', null], ['false', false]];

for (const k of ['loaded_from_api', 'loaded_from_internal_api']) {
  for (const [label, v] of REFUSED_FLAG_VALUES) {
    test(`B4 (b) r2: the gmp keg receipt with ${k} ${label} → uninstall --force and install, then pass`, () =>
      within((w) => {
        w.keg('gmp', '6.3.0', flagReceipt({ [k]: v }));
        const r = w.run();
        assert.equal(r.code, 0, r.err);
        const i = r.calls.indexOf(`uninstall --ignore-dependencies --force gmp | ${PIN}`);
        const j = r.calls.indexOf(`install --formula gmp | ${PIN}`);
        assert.ok(i >= 0 && j > i, r.calls.join('\n'));
      }));
    test(`G5 r2: the installed gmp receipt with ${k} ${label} → exit 1, no snapshot`, () =>
      within((w) => {
        w.dropKeg('gmp');
        w.write('rcpt-gmp', flagReceipt({ [k]: v }));
        const r = w.run();
        assert.equal(r.code, 1, r.out);
        assert.equal(r.err, `brew-install: gmp: installed from ${w.tap}/Formula/g/gmp.rb, not the pinned homebrew/core checkout\n`);
        assert.equal(r.snap, null);
      }));
  }
}

for (const [la, a] of ACCEPTED_FLAG_VALUES) {
  for (const [li, b] of ACCEPTED_FLAG_VALUES) {
    test(`B4 (a) r2: the gmp keg receipt with loaded_from_api ${la}, loaded_from_internal_api ${li} → kept, no (un)install call`, () =>
      within((w) => {
        w.keg('gmp', '6.3.0', flagReceipt({ loaded_from_api: a, loaded_from_internal_api: b }));
        const r = w.run();
        assert.equal(r.code, 0, r.err);
        assert.ok(!r.calls.some((c) => /^(un)?install/.test(c)), r.calls.join('\n'));
      }));
  }
}

// ---- Round 3 (review r2 F1): the round-1 rev F1 sibling table, one test per row ----
// kept = state (a): no (un)install call; not kept = state (b): uninstall --force then install.
for (const [label, raw, wantKept] of [
  ['tap_git_head the uppercase of core', () => JSON.stringify({ poured_from_bottle: true, source: { path: '__TAP__/Formula/g/gmp.rb', tap_git_head: CORE.toUpperCase() } }), false],
  ['the receipt a JSON array', () => '[{"poured_from_bottle":true}]', false],
  ['poured_from_bottle the string "true"', () => JSON.stringify({ poured_from_bottle: 'true', source: { path: '__TAP__/Formula/g/gmp.rb', tap_git_head: null } }), false],
  ['source.path <tap>/Aliases/gmp.rb', () => JSON.stringify({ poured_from_bottle: true, source: { path: '__TAP__/Aliases/gmp.rb', tap_git_head: null } }), false],
  ['source.path <tap>/Formula/./g/gmp.rb (inside the pinned checkout)', () => JSON.stringify({ poured_from_bottle: true, source: { path: '__TAP__/Formula/./g/gmp.rb', tap_git_head: null } }), true],
]) {
  test(`B4 r3 sibling: the gmp keg receipt with ${label} → ${wantKept ? 'kept (a)' : 'reinstalled (b)'}`, () =>
    within((w) => {
      w.keg('gmp', '6.3.0', raw());
      const r = w.run();
      assert.equal(r.code, 0, r.err);
      assert.equal(!r.calls.some((c) => /^(un)?install/.test(c)), wantKept, r.calls.join('\n'));
      if (!wantKept) {
        const i = r.calls.indexOf(`uninstall --ignore-dependencies --force gmp | ${PIN}`);
        const j = r.calls.indexOf(`install --formula gmp | ${PIN}`);
        assert.ok(i >= 0 && j > i, r.calls.join('\n'));
      }
    }));
}

test('G6: homebrew/core at another commit before the install → exit 1, no install or uninstall call', () =>
  within((w) => {
    w.dropKeg('gmp');
    w.write('head', `${'e'.repeat(40)}\n`);
    const r = w.run();
    assert.equal(r.code, 1);
    assert.equal(r.err, `brew-install: homebrew/core is at ${'e'.repeat(40)}, not the lock's ${CORE}\n`);
    assert.ok(!r.calls.some((c) => /^(un)?install/.test(c)), r.calls.join('\n'));
  }));

for (const [v, code] of [
  ['26.1', 1],
  ['14.7', 1],
  ['15.0', 0],
  ['15.6.1', 0],
  ['garbage', 1],
]) {
  test(`G7: sw_vers ${v} → exit ${code}`, () =>
    within((w) => {
      w.write('sw', `${v}\n`);
      const r = w.run();
      assert.equal(r.code, code, r.err);
      if (code === 1) {
        assert.ok(r.err.startsWith('brew-install: '), r.err);
        assert.deepEqual(r.calls, ['sw_vers -productVersion']);
      }
    }));
}

// ---- the lock through the CLI (L1, L2) ----

for (const [name, text] of [
  ['4 columns', (t) => t.replace(/\tsource\t/, '\t')],
  ['a duplicate row', (t) => t.replace(/(gmp\t[^\n]*\n)/, '$1$1')],
  ['a bad sha', (t) => t.replace(/[0-9a-f]{64}\n/, 'abc\n')],
  ['no core', (t) => t.replace(/core\t[0-9a-f]{40}\n/, '')],
  ['CRLF', (t) => t.replace(/\n/g, '\r\n')],
]) {
  test(`L1: a malformed lock (${name}) → exit 1, zero brew calls`, () =>
    within((w) => {
      const p = join(w.repo, 'packaging/brew-lock.txt');
      writeFileSync(p, text(readFileSync(p, 'utf8')));
      const r = w.run();
      assert.equal(r.code, 1, r.out);
      assert.ok(r.err.startsWith('brew-install: packaging/brew-lock.txt '), r.err);
      assert.deepEqual(r.calls, []);
    }));
}

test('L2: the lock a symlink to a valid lock, or a directory → exit 1, zero brew calls', () =>
  within((w) => {
    const p = join(w.repo, 'packaging/brew-lock.txt');
    const t = join(w.dir, 'elsewhere.txt');
    writeFileSync(t, readFileSync(p));
    rmSync(p);
    symlinkSync(t, p);
    let r = w.run();
    assert.equal(r.code, 1);
    assert.equal(r.err, 'brew-install: packaging/brew-lock.txt is not a regular file\n');
    assert.deepEqual(r.calls, []);
    rmSync(p);
    mkdirSync(p);
    r = w.run(['tap']);
    assert.equal(r.code, 1);
    assert.equal(r.err, 'brew-install: packaging/brew-lock.txt is not a regular file\n');
    assert.deepEqual(r.calls, []);
  }));

// ---- env and usage (E1) ----

for (const [name, args, env, err] of [
  ['CI unset', ['install', 'openconnect'], { CI: undefined }, 'brew-install: runs only in GitHub Actions (CI=true, GITHUB_ACTIONS=true)\n'],
  ['GITHUB_ACTIONS unset', ['tap'], { GITHUB_ACTIONS: undefined }, 'brew-install: runs only in GitHub Actions (CI=true, GITHUB_ACTIONS=true)\n'],
  ['RELEASE_ARCH arm', ['install', 'openconnect'], { RELEASE_ARCH: 'arm' }, "brew-install: RELEASE_ARCH 'arm' is not arm64 or x86_64\n"],
  ['RELEASE_ARCH empty', ['install', 'openconnect'], { RELEASE_ARCH: '' }, "brew-install: RELEASE_ARCH '' is not arm64 or x86_64\n"],
  ['RELEASE_ARCH the other arch', ['install', 'openconnect'], { RELEASE_ARCH: OTHER }, `brew-install: RELEASE_ARCH ${OTHER} is not this host's arch ${HOST}\n`],
  ['no subcommand', [], {}, 'usage: node scripts/release/brew-install.mjs tap | install <formula>\n'],
  ['install without formula', ['install'], {}, 'usage: node scripts/release/brew-install.mjs tap | install <formula>\n'],
  ['formula Bad_Name', ['install', 'Bad_Name'], {}, 'usage: node scripts/release/brew-install.mjs tap | install <formula>\n'],
  ['install plus an extra argument', ['install', 'openconnect', 'gnutls'], {}, 'usage: node scripts/release/brew-install.mjs tap | install <formula>\n'],
  ['tap plus an argument', ['tap', 'x'], {}, 'usage: node scripts/release/brew-install.mjs tap | install <formula>\n'],
  ['an unknown subcommand', ['upgrade'], {}, 'usage: node scripts/release/brew-install.mjs tap | install <formula>\n'],
  ['OCUI_BREW_SNAPSHOT ../x.json', ['install', 'openconnect'], { OCUI_BREW_SNAPSHOT: '../x.json' }, "brew-install: OCUI_BREW_SNAPSHOT must be a file name of the job's temp dir (RUNNER_TEMP)\n"],
  ['OCUI_BREW_SNAPSHOT with RUNNER_TEMP relative', ['install', 'openconnect'], { RUNNER_TEMP: 'rel' }, "brew-install: OCUI_BREW_SNAPSHOT must be a file name of the job's temp dir (RUNNER_TEMP)\n"],
]) {
  test(`E1: ${name} → exit 2, zero brew/git calls`, () =>
    within((w) => {
      const r = w.run(args, env);
      assert.equal(r.code, 2, r.out);
      assert.equal(r.err, err);
      assert.deepEqual(r.calls, []);
    }));
}

test('E1: formula ocui-q9 (no lock row) → exit 1, zero brew calls', () =>
  within((w) => {
    const r = w.run(['install', 'ocui-q9']);
    assert.equal(r.code, 1);
    assert.equal(r.err, `brew-install: ocui-q9 has no lock row (arch ${HOST})\n`);
    assert.deepEqual(r.calls, []);
  }));

test('E1: no token reaches a brew argv, the output or the snapshot', () =>
  within((w) => {
    w.dropKeg('gnutls');
    const r = w.run();
    assert.equal(r.code, 0, r.err);
    for (const s of [...r.calls, r.out, r.err, JSON.stringify(r.snap)]) assert.ok(!s.includes('ghs_'), s);
  }));

// ---- snapshot (034.03 S*, carried over) ----

test('S3: a stale snapshot, then a Guard 4 refusal → exit 1 and no snapshot', () =>
  within((w) => {
    writeFileSync(join(w.rt, SNAP), '{"formulae":[{"name":"openconnect"}]}');
    w.write('walk', 'ocui-q9\nopenconnect\n');
    const r = w.run();
    assert.equal(r.code, 1);
    assert.deepEqual(readdirSync(w.rt), []);
  }));

test('S5: a symlink at the snapshot path → replaced by a regular file; its target untouched', () =>
  within((w) => {
    writeFileSync(join(w.dir, 'outside.json'), 'ocui-q9-outside');
    symlinkSync(join(w.dir, 'outside.json'), join(w.rt, SNAP));
    const r = w.run();
    assert.equal(r.code, 0, r.err);
    assert.ok(lstatSync(join(w.rt, SNAP)).isFile());
    assert.equal(readFileSync(join(w.dir, 'outside.json'), 'utf8'), 'ocui-q9-outside');
  }));

test('S5b: a directory at the snapshot path → exit 1 before any brew call, the directory kept', () =>
  within((w) => {
    mkdirSync(join(w.rt, SNAP));
    writeFileSync(join(w.rt, SNAP, 'ocui-q9'), 'x');
    const r = w.run();
    assert.equal(r.code, 1);
    assert.equal(r.err, 'brew-install: cannot write the snapshot\n');
    assert.deepEqual(r.calls, []);
    assert.equal(readFileSync(join(w.rt, SNAP, 'ocui-q9'), 'utf8'), 'x');
  }));

test('S0: OCUI_BREW_SNAPSHOT unset → no snapshot written, exit 0', () =>
  within((w) => {
    const r = w.run(['install', 'openconnect'], { OCUI_BREW_SNAPSHOT: undefined });
    assert.equal(r.code, 0, r.err);
    assert.deepEqual(readdirSync(w.rt), []);
  }));

// ---- tap (T2, T3) ----

const URL = 'https://github.com/Homebrew/homebrew-core';

test('T3: a fresh runner → brew update (API mode), init, remote add, fetch, checkout, rev-parse; exit 0', () =>
  within((w) => {
    const r = w.run(['tap']);
    assert.equal(r.code, 0, r.err);
    assert.deepEqual(tapIn(w, r.calls), [
      'update | NIAPI= | NAU=1',
      `--repository | ${PIN}`,
      'git -C TAP init -q',
      `git -C TAP remote add origin ${URL}`,
      `git -C TAP fetch -q --depth 1 origin ${CORE}`,
      `git -C TAP checkout -q --force --detach ${CORE}`,
      'git -C TAP rev-parse HEAD',
    ]);
    assert.equal(r.out, `brew-install: homebrew/core pinned at ${CORE}\n`);
    assert.ok(lstatSync(w.tap).isDirectory());
  }));

test('T3: brew update runs without HOMEBREW_NO_INSTALL_FROM_API even when the job sets it', () =>
  within((w) => {
    const r = w.run(['tap'], { HOMEBREW_NO_INSTALL_FROM_API: '1' });
    assert.equal(r.code, 0, r.err);
    assert.equal(r.calls[0], 'update | NIAPI= | NAU=1');
  }));

test('T3: an existing checkout with origin → remote set-url (not add)', () =>
  within((w) => {
    mkdirSync(join(w.tap, '.git'), { recursive: true });
    w.write('remotes', 'origin\n');
    const r = w.run(['tap']);
    assert.equal(r.code, 0, r.err);
    const calls = tapIn(w, r.calls);
    assert.ok(calls.includes(`git -C TAP remote set-url origin ${URL}`), calls.join('\n'));
    assert.ok(!calls.some((c) => c.includes('remote add') || c.includes(' init')), calls.join('\n'));
  }));

test('T3: an existing checkout without origin → remote add', () =>
  within((w) => {
    mkdirSync(join(w.tap, '.git'), { recursive: true });
    w.write('remotes', 'upstream\n');
    const r = w.run(['tap']);
    assert.equal(r.code, 0, r.err);
    assert.ok(tapIn(w, r.calls).includes(`git -C TAP remote add origin ${URL}`));
  }));

for (const [name, setup, err] of [
  ['brew --repository relative', (w) => w.write('repository', 'relative/x\n'), "brew-install: brew --repository 'relative/x' is not an absolute existing directory\n"],
  ['brew --repository missing', (w) => w.write('repository', '/nonexistent/ocui-q9\n'), "brew-install: brew --repository '/nonexistent/ocui-q9' is not an absolute existing directory\n"],
  ['the tap path a symlink to a directory', (w) => {
    mkdirSync(join(w.dir, 'other'));
    mkdirSync(dirname(w.tap), { recursive: true });
    symlinkSync(join(w.dir, 'other'), w.tap);
  }, null],
  ['the tap path a regular file', (w) => {
    mkdirSync(dirname(w.tap), { recursive: true });
    writeFileSync(w.tap, 'x');
  }, null],
]) {
  test(`T3: ${name} → exit 1, no git fetch`, () =>
    within((w) => {
      setup(w);
      const r = w.run(['tap']);
      assert.equal(r.code, 1, r.out);
      assert.equal(r.err, err ?? `brew-install: ${w.tap} is not a directory\n`);
      assert.ok(!r.calls.some((c) => c.includes(' fetch ')), r.calls.join('\n'));
    }));
}

test('T3: rev-parse after the checkout answers another commit → exit 1', () =>
  within((w) => {
    w.write('head', `${'e'.repeat(40)}\n`);
    const r = w.run(['tap']);
    assert.equal(r.code, 1);
    assert.equal(r.err, `brew-install: homebrew/core is at ${'e'.repeat(40)}, not the lock's ${CORE}\n`);
  }));

test('T2: git fetch failing → exit 1 naming the commit, no checkout', () =>
  within((w) => {
    w.write('fetch-fail', '');
    const r = w.run(['tap']);
    assert.equal(r.code, 1);
    assert.equal(r.err, `brew-install: cannot fetch homebrew/core ${CORE}\n`);
    assert.ok(!r.calls.some((c) => c.includes(' checkout ')), r.calls.join('\n'));
  }));

test('T2: brew update failing → exit 1, no git call', () =>
  within((w) => {
    w.write('update-fail', '');
    const r = w.run(['tap']);
    assert.equal(r.code, 1);
    assert.ok(r.err.endsWith('brew-install: brew update failed\n'), r.err);
    assert.ok(!r.calls.some((c) => c.startsWith('git')), r.calls.join('\n'));
  }));

// ---- release.yml wiring ----

test('S6: release.yml: the build job pins the env, sets the snapshot name; tap → key → … → install → make', () => {
  const PARSE = 'require "yaml"; require "json"; print JSON.generate(YAML.safe_load(File.read(ARGV[0]), permitted_classes: [], permitted_symbols: [], aliases: false))';
  const doc = JSON.parse(execFileSync('/usr/bin/ruby', ['-e', PARSE, join(ROOT, '.github/workflows/release.yml')], { encoding: 'utf8' }));
  const build = doc.jobs.build;
  assert.equal(build.env.OCUI_BREW_SNAPSHOT, SNAP);
  assert.equal(build.env.HOMEBREW_NO_AUTO_UPDATE, '1');
  assert.equal(build.env.HOMEBREW_NO_INSTALL_FROM_API, '1');
  const runs = build.steps.map((st) => st.run ?? '');
  const tap = runs.indexOf('node scripts/release/brew-install.mjs tap');
  const key = runs.indexOf('node scripts/release/brew-cache.mjs key >> "$GITHUB_OUTPUT"');
  const inst = runs.indexOf('node scripts/release/brew-install.mjs install openconnect');
  const mk = runs.indexOf('make release-adhoc');
  assert.ok(tap >= 0 && key > tap && inst > key && mk > inst, runs.join('\n'));
  assert.ok(!runs.some((r) => r.includes('brew-current')), runs.join('\n'));
});
