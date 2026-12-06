// Task 034.05 (ADR 0018): the lock library scripts/lib/brew-lock.mjs (parseLock, formatLock,
// readLock, chooseArtifact, runtimeDeps, computeLock, fetchDoc) and the CLI
// scripts/release/brew-lock.mjs (--update, --drift) against Homebrew API documents the test writes
// (--api <dir>) and a local HTTP server (fetchDoc). The CLI runs from a temp copy of scripts/ with
// its own packaging/brew-lock.txt.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createServer } from 'node:http';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import {
  MACOS,
  TARGETS,
  chooseArtifact,
  computeLock,
  fetchDoc,
  formatLock,
  lockHash,
  parseLock,
  readLock,
  runtimeDeps,
} from '../lib/brew-lock.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const CORE = 'a'.repeat(40);
const sha = (c) => c.repeat(64);

// ---- parseLock / formatLock (L1) ----

const ROWS = [
  ['gnutls', '3.8.14', 'arm64', 'bottle:arm64_sequoia', sha('1')],
  ['gnutls', '3.8.14', 'x86_64', 'source', sha('2')],
  ['openconnect', '9.21', 'arm64', 'bottle:arm64_sequoia', sha('3')],
  ['openconnect', '9.21', 'x86_64', 'bottle:sonoma', sha('4')],
];
const lockText = (rows = ROWS, core = `core\t${CORE}`, head = ['# a comment', '#']) => `${[...head, core, ...rows.map((r) => r.join('\t'))].join('\n')}\n`;

test('L1: a valid lock parses; formatLock round-trips and sorts', () => {
  const l = parseLock(lockText());
  assert.equal(l.core, CORE);
  assert.equal(l.rows.length, 4);
  assert.deepEqual(l.rows[1], { formula: 'gnutls', version: '3.8.14', arch: 'x86_64', source: 'source', sha256: sha('2') });
  const text = formatLock({ core: CORE, rows: [...l.rows].reverse() });
  assert.deepEqual(parseLock(text), l);
  assert.equal(formatLock(parseLock(text)), text);
  assert.ok(text.startsWith('# Bundled Homebrew formulae, locked (task 034.05, ADR 0018).'));
});

test('L1: boundaries that pass: a 64-char name and version, 506 rows, a lone #, no comment', () => {
  const n64 = `a${'b'.repeat(63)}`;
  const v64 = `1${'.0'.repeat(31)}0`;
  assert.equal(v64.length, 64);
  assert.ok(parseLock(lockText([[n64, v64, 'arm64', 'source', sha('5')], ...ROWS].sort((a, b) => (a[0] < b[0] ? -1 : 1)))));
  assert.ok(parseLock(lockText(ROWS, `core\t${CORE}`, [])));
  const many = [];
  for (let i = 0; i < 251; i++) for (const a of ['arm64', 'x86_64']) many.push([`f${String(i).padStart(3, '0')}`, '1.0', a, 'source', sha('6')]);
  const rows506 = [...ROWS, ...many].sort((a, b) => (a[0] !== b[0] ? (a[0] < b[0] ? -1 : 1) : a[2] < b[2] ? -1 : 1));
  assert.equal(rows506.length, 506);
  assert.equal(parseLock(lockText(rows506)).rows.length, 506);
});

const swap = (i, k, v) => ROWS.map((r, j) => (j === i ? r.map((x, m) => (m === k ? v : x)) : r));
// [name, text, message fragment]: each throws.
const BAD = [
  ['4 columns', lockText([ROWS[0].slice(0, 4), ...ROWS.slice(1)]), 'line 4: a row has 5 fields, not 4'],
  ['6 columns', lockText([[...ROWS[0], 'x'], ...ROWS.slice(1)]), 'a row has 5 fields, not 6'],
  ['duplicate (gnutls, arm64)', lockText([ROWS[0], ROWS[0], ...ROWS.slice(1)]), 'rows out of order or duplicate (gnutls arm64)'],
  ['name Gnutls', lockText(swap(0, 0, 'Gnutls')), "'Gnutls' is not a formula name"],
  ['name -x', lockText(swap(0, 0, '-x')), "'-x' is not a formula name"],
  ['65-char name', lockText(swap(0, 0, `a${'b'.repeat(64)}`)), 'is not a formula name'],
  ['version 3.8_1', lockText(swap(0, 1, '3.8_1')), "'3.8_1' is not a lock version"],
  ['version with ..', lockText(swap(0, 1, '3..8')), "'3..8' is not a lock version"],
  ['empty version', lockText(swap(0, 1, '')), "'' is not a lock version"],
  ['65-char version', lockText(swap(0, 1, `1${'0'.repeat(64)}`)), 'is not a lock version'],
  ['sha 63 hex', lockText(swap(0, 4, '1'.repeat(63))), 'sha256 is not 64 lowercase hex'],
  ['sha uppercase', lockText(swap(0, 4, 'A'.repeat(64))), 'sha256 is not 64 lowercase hex'],
  ['arch arm', lockText(swap(0, 2, 'arm')), "arch 'arm' is not arm64 or x86_64"],
  ['an x86_64 tag on arm64', lockText(swap(0, 3, 'bottle:sequoia')), "source 'bottle:sequoia' is not source, bottle:all or a arm64 bottle tag"],
  ['an arm64 tag on x86_64', lockText(swap(1, 3, 'bottle:arm64_sequoia')), 'is not source, bottle:all or a x86_64 bottle tag'],
  ['an invented tag ocui_q9', lockText(swap(0, 3, 'bottle:arm64_ocui_q9')), "source 'bottle:arm64_ocui_q9'"],
  ['source binary', lockText(swap(0, 3, 'binary')), "source 'binary'"],
  ['unsorted', lockText([ROWS[2], ROWS[0], ROWS[1], ROWS[3]]), 'rows out of order'],
  ['no core', lockText(ROWS, '# x'), 'expected a comment or core'],
  ['two core lines', lockText([['core', CORE], ...ROWS]), 'a row has 5 fields, not 2'],
  ['core 39 hex', lockText(ROWS, `core\t${'a'.repeat(39)}`), 'core is not a 40-hex commit'],
  ['comment after core', lockText([['# late'], ...ROWS]), 'a row has 5 fields, not 1'],
  ['CRLF', lockText().replace(/\n/g, '\r\n'), 'a byte outside ASCII'],
  ['NUL', lockText().replace('# a comment', '# a\u0000comment'), 'line 1: a byte outside ASCII'],
  ['no final newline', lockText().slice(0, -1), 'does not end with a newline'],
  ['over 65 536 bytes', `${'#'.padEnd(65537, ' ')}\n${lockText()}`, 'larger than 65536 bytes'],
  ['version differs across arches', lockText(swap(1, 1, '3.8.15')), 'gnutls has two versions'],
  ['no openconnect row for x86_64', lockText(ROWS.slice(0, 3)), 'no openconnect row for x86_64'],
  ['no rows', lockText([]), 'no rows'],
];
for (const [name, text, frag] of BAD) {
  test(`L1: refused: ${name}`, () => assert.throws(() => parseLock(text), (e) => e.message.includes(frag) || assert.fail(e.message)));
}

test('L1: 507 rows refused', () => {
  const many = [];
  for (let i = 0; i < 252; i++) for (const a of ['arm64', 'x86_64']) many.push([`f${String(i).padStart(3, '0')}`, '1.0', a, 'source', sha('6')]);
  const rows = [...ROWS, ...many].sort((a, b) => (a[0] !== b[0] ? (a[0] < b[0] ? -1 : 1) : a[2] < b[2] ? -1 : 1)).slice(0, 507);
  assert.equal(rows.length, 507);
  assert.throws(() => parseLock(lockText(rows)), /more than 506 rows/);
});

// ---- readLock (L2) ----

test('L2: readLock refuses a symlink, a directory and a missing file; reads a regular file', () => {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-lock-'));
  try {
    const real = join(dir, 'real.txt');
    writeFileSync(real, lockText());
    assert.equal(readLock(real).core, CORE);
    assert.equal(readLock(real).text, lockText());
    symlinkSync(real, join(dir, 'link.txt'));
    assert.throws(() => readLock(join(dir, 'link.txt')), /packaging\/brew-lock.txt is not a regular file/);
    mkdirSync(join(dir, 'd'));
    assert.throws(() => readLock(join(dir, 'd')), /is not a regular file/);
    assert.throws(() => readLock(join(dir, 'none')), /is not a regular file/);
    writeFileSync(join(dir, 'bad.txt'), 'x\n');
    assert.throws(() => readLock(join(dir, 'bad.txt')), /^Error: packaging\/brew-lock.txt line 1: expected a comment or core/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('lockHash: the sha256 of the bytes; one byte changes it', () => {
  const t = lockText();
  assert.equal(lockHash(t), execFileSync('/usr/bin/shasum', ['-a', '256'], { input: t, encoding: 'utf8' }).split(' ')[0]);
  assert.notEqual(lockHash(t), lockHash(t.replace('# a comment', '# a commenT')));
});

// ---- chooseArtifact (A1) ----

const doc = (files, checksum = sha('c')) => ({ bottle: { stable: { files: Object.fromEntries(files.map((t, i) => [t, { sha256: sha(String(i)) }])) } }, urls: { stable: { checksum } } });
for (const [name, files, arch, want] of [
  ['exact tag arm64', ['arm64_tahoe', 'arm64_sequoia', 'sonoma'], 'arm64', 'bottle:arm64_sequoia'],
  ['exact tag x86_64', ['sequoia', 'sonoma'], 'x86_64', 'bottle:sequoia'],
  ['all', ['all'], 'x86_64', 'bottle:all'],
  ['all before an older tag', ['sonoma', 'all'], 'x86_64', 'bottle:all'],
  ['older same-arch (sonoma on sequoia)', ['arm64_tahoe', 'arm64_sequoia', 'arm64_sonoma', 'sonoma', 'ventura'], 'x86_64', 'bottle:sonoma'],
  ['the first older tag in order', ['ventura', 'sonoma'], 'x86_64', 'bottle:ventura'],
  ['a newer tag only → source', ['tahoe', 'arm64_tahoe'], 'x86_64', 'source'],
  ['an unknown tag skipped', ['ocui_q9', 'arm64_ocui_q9'], 'x86_64', 'source'],
  ['an arm tag never for x86_64', ['arm64_sonoma', 'arm64_sequoia'], 'x86_64', 'source'],
  ['an x86 tag never for arm64', ['sonoma', 'sequoia'], 'arm64', 'source'],
  ['linux tags skipped', ['x86_64_linux', 'arm64_linux'], 'arm64', 'source'],
  ['no bottle block', null, 'arm64', 'source'],
]) {
  test(`A1: ${name} → ${want}`, () => {
    const d = files === null ? { urls: { stable: { checksum: sha('c') } } } : doc(files);
    const a = chooseArtifact(d, arch);
    assert.equal(a.source, want);
    assert.equal(a.sha256, want === 'source' ? sha('c') : d.bottle.stable.files[want.slice(7)].sha256);
  });
}

test('A1: a bad bottle sha or no source checksum → throws', () => {
  assert.throws(() => chooseArtifact({ bottle: { stable: { files: { arm64_sequoia: { sha256: 'x' } } } } }, 'arm64'), /no 64-hex sha256/);
  assert.throws(() => chooseArtifact({ urls: { stable: {} } }, 'arm64'), /no 64-hex source checksum/);
});

test('A2: TARGETS are the build runners of release.yml (macOS 15 per arch)', () => {
  const yml = JSON.parse(
    execFileSync('/usr/bin/ruby', ['-e', 'require "yaml"; require "json"; print JSON.generate(YAML.safe_load(File.read(ARGV[0])))', join(ROOT, '.github/workflows/release.yml')], { encoding: 'utf8' }),
  );
  const rows = yml.jobs.build.strategy.matrix.include;
  for (const a of ['arm64', 'x86_64']) {
    const r = rows.find((x) => x.arch === a);
    assert.equal(r.runner, TARGETS[a].runner);
    assert.equal(Number(/^macos-([0-9]+)/.exec(r.runner)[1]), TARGETS[a].macos);
    const tag = TARGETS[a].tag.replace(/^arm64_/, '');
    assert.equal(MACOS[tag], TARGETS[a].macos);
  }
});

// ---- runtimeDeps (U4) ----

const f = (o) => ({ name: 'x', ...o });
for (const [name, d, arch, want] of [
  ['build/test/optional/head only → none', f({ build_dependencies: ['b'], test_dependencies: ['t'], optional_dependencies: ['o'], head_dependencies: { dependencies: ['h'] } }), 'arm64', []],
  ['dependencies and recommended', f({ dependencies: ['a'], recommended_dependencies: ['r'] }), 'arm64', ['a', 'r']],
  ['no_linkage', f({ no_linkage_dependencies: ['ca-certificates'] }), 'arm64', ['ca-certificates']],
  ['uses_from_macos with {} → skipped', f({ uses_from_macos: ['libxml2'], uses_from_macos_bounds: [{}] }), 'arm64', []],
  ['uses_from_macos without bounds → skipped', f({ uses_from_macos: ['libxml2'] }), 'arm64', []],
  ['uses_from_macos since tahoe → included', f({ uses_from_macos: ['libxml2'], uses_from_macos_bounds: [{ since: 'tahoe' }] }), 'x86_64', ['libxml2']],
  ['uses_from_macos since sonoma → skipped', f({ uses_from_macos: ['libxml2'], uses_from_macos_bounds: [{ since: 'sonoma' }] }), 'arm64', []],
  ['uses_from_macos since sequoia → skipped (the target has it)', f({ uses_from_macos: ['libxml2'], uses_from_macos_bounds: [{ since: 'sequoia' }] }), 'arm64', []],
  ['uses_from_macos build object → skipped', f({ uses_from_macos: [{ m4: 'build' }], uses_from_macos_bounds: [{}] }), 'arm64', []],
  ['uses_from_macos test object → skipped (r2)', f({ uses_from_macos: [{ m4: 'test' }] }), 'arm64', []],
  ['uses_from_macos [build, test] object → skipped (r2)', f({ uses_from_macos: [{ m4: ['build', 'test'] }] }), 'arm64', []],
  ['variations of the target replace dependencies (arm64)', f({ dependencies: ['a'], variations: { arm64_sequoia: { dependencies: ['v'] } } }), 'arm64', ['v']],
  ['variations of arm64 do not touch x86_64', f({ dependencies: ['a'], variations: { arm64_sequoia: { dependencies: ['v'] } } }), 'x86_64', ['a']],
  ['variations of an unknown tag ignored', f({ dependencies: ['a'], variations: { ocui_q9: { dependencies: ['v'], ocui_dependencies: ['z'] } } }), 'arm64', ['a']],
  ['requirements skipped', f({ requirements: [{ name: 'xcode' }] }), 'arm64', []],
]) {
  test(`U4: ${name}`, () => assert.deepEqual(runtimeDeps(d, arch), want));
}

for (const [name, d, frag] of [
  ['an invented top-level ocui_q9_dependencies', f({ ocui_q9_dependencies: ['z'] }), 'unknown dependency field ocui_q9_dependencies'],
  ['dependencies a string', f({ dependencies: 'gmp' }), 'dependencies is not a list of names'],
  ['head_dependencies a list', f({ head_dependencies: ['a'] }), 'head_dependencies is not an object'],
  ['a variations.arm64_sequoia.ocui_dependencies key', f({ variations: { arm64_sequoia: { ocui_dependencies: ['z'] } } }), 'unknown dependency field ocui_dependencies'],
  ['bounds since ocui_q9', f({ uses_from_macos: ['libxml2'], uses_from_macos_bounds: [{ since: 'ocui_q9' }] }), 'is not {since: <macOS>}'],
  ['bounds with another key', f({ uses_from_macos: ['libxml2'], uses_from_macos_bounds: [{ until: 'sonoma' }] }), 'is not {since: <macOS>}'],
  ['a dependency name Bad_Name', f({ dependencies: ['Bad_Name'] }), "dependency name 'Bad_Name' is not a formula name"],
  // Round 2 (class of review F1): an object entry is skipped only as a build/test use (closed list).
  ...[
    ['a runtime tag', { m4: 'runtime' }],
    ['the string "Build"', { m4: 'Build' }],
    ['an empty tag list', { m4: [] }],
    ['build plus an unknown tag', { m4: ['build', 'ocui_q9'] }],
    ['a nested tag list', { m4: [['build']] }],
    ['a tag true', { m4: true }],
    ['two names', { m4: 'build', zlib: 'build' }],
    ['no name', {}],
    ['a name Bad_Name', { Bad_Name: 'build' }],
  ].map(([n, u]) => [`uses_from_macos object entry with ${n}`, f({ uses_from_macos: [u] }), 'is not {<name>: build|test}']),
]) {
  test(`U4: refused: ${name}`, () => assert.throws(() => runtimeDeps(d, 'arm64'), (e) => e.message.includes(frag) || assert.fail(e.message)));
}

// ---- API fixtures for computeLock and the CLI ----

/** One API document: deps, bottle tags (each with its own sha), stable, revision. */
function apiDoc(name, { stable, deps = [], tags = [], revision = 0, head = CORE, extra = {} }) {
  return {
    name,
    tap_git_head: head,
    versions: { stable },
    revision,
    dependencies: deps,
    build_dependencies: ['pkgconf'],
    uses_from_macos: ['libxml2'],
    uses_from_macos_bounds: [{}],
    bottle: { stable: { files: Object.fromEntries(tags.map((t) => [t, { sha256: sha(String((name.length + t.length) % 10)) }])) } },
    urls: { stable: { url: `https://example.invalid/${name}-${stable}.tar.gz`, checksum: sha('e') } },
    ...extra,
  };
}
const API = () => ({
  openconnect: apiDoc('openconnect', { stable: '9.21', deps: ['gmp', 'gnutls', 'stoken'], tags: ['arm64_tahoe', 'arm64_sequoia', 'sonoma'] }),
  gnutls: apiDoc('gnutls', { stable: '3.8.14', deps: ['gmp', 'nettle', 'p11-kit'], tags: ['arm64_tahoe', 'arm64_sequoia'], extra: { no_linkage_dependencies: ['ca-certificates'] } }),
  gmp: apiDoc('gmp', { stable: '6.3.0', tags: ['arm64_sequoia'] }),
  nettle: apiDoc('nettle', { stable: '4.0', deps: ['gmp'], tags: ['arm64_sequoia', 'sonoma'] }),
  'p11-kit': apiDoc('p11-kit', { stable: '0.26.6', tags: ['arm64_sequoia'] }),
  stoken: apiDoc('stoken', { stable: '0.93', revision: 2, tags: ['arm64_sequoia', 'sonoma'] }),
  'ca-certificates': apiDoc('ca-certificates', { stable: '2026-12-03', tags: ['all'] }),
});
const s = (name, t) => sha(String((name.length + t.length) % 10));
const EXPECTED = `# Bundled Homebrew formulae, locked (task 034.05, ADR 0018). Written by
# \`node scripts/release/brew-lock.mjs --update\`; do not edit by hand. Bump: docs/release.md.
# Columns: formula, version (no revision), arch, source (bottle:<tag> or source), sha256.
core\t${CORE}
ca-certificates\t2026-12-03\tarm64\tbottle:all\t${s('ca-certificates', 'all')}
ca-certificates\t2026-12-03\tx86_64\tbottle:all\t${s('ca-certificates', 'all')}
gmp\t6.3.0\tarm64\tbottle:arm64_sequoia\t${s('gmp', 'arm64_sequoia')}
gmp\t6.3.0\tx86_64\tsource\t${sha('e')}
gnutls\t3.8.14\tarm64\tbottle:arm64_sequoia\t${s('gnutls', 'arm64_sequoia')}
gnutls\t3.8.14\tx86_64\tsource\t${sha('e')}
nettle\t4.0\tarm64\tbottle:arm64_sequoia\t${s('nettle', 'arm64_sequoia')}
nettle\t4.0\tx86_64\tbottle:sonoma\t${s('nettle', 'sonoma')}
openconnect\t9.21\tarm64\tbottle:arm64_sequoia\t${s('openconnect', 'arm64_sequoia')}
openconnect\t9.21\tx86_64\tbottle:sonoma\t${s('openconnect', 'sonoma')}
p11-kit\t0.26.6\tarm64\tbottle:arm64_sequoia\t${s('p11-kit', 'arm64_sequoia')}
p11-kit\t0.26.6\tx86_64\tsource\t${sha('e')}
stoken\t0.93\tarm64\tbottle:arm64_sequoia\t${s('stoken', 'arm64_sequoia')}
stoken\t0.93\tx86_64\tbottle:sonoma\t${s('stoken', 'sonoma')}
`;

/** A temp repo with scripts/ copied, an --api dir from `docs`, and the lock `lock` (when given). */
function world(docs = API(), lock) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-brew-lock-'));
  for (const d of ['scripts/lib', 'scripts/release', 'packaging', 'api']) mkdirSync(join(dir, d), { recursive: true });
  for (const p of ['lib/brew-lock.mjs', 'release/brew-lock.mjs', 'release/brew-closure.mjs']) copyFileSync(join(ROOT, 'scripts', p), join(dir, 'scripts', p));
  for (const [n, d] of Object.entries(docs)) writeFileSync(join(dir, 'api', `${n}.json`), typeof d === 'string' ? d : JSON.stringify(d));
  if (lock !== undefined) writeFileSync(join(dir, 'packaging/brew-lock.txt'), lock);
  const w = {
    dir,
    lockPath: join(dir, 'packaging/brew-lock.txt'),
    run: (args, env = {}) => {
      const r = spawnSync('node', [join(dir, 'scripts/release/brew-lock.mjs'), ...args], {
        encoding: 'utf8',
        env: { PATH: `${dirname(process.execPath)}:/usr/bin:/bin`, ...env },
      });
      return { code: r.status, out: r.stdout, err: r.stderr };
    },
    done: () => rmSync(dir, { recursive: true, force: true }),
  };
  w.update = () => w.run(['--update', '--api', join(dir, 'api')]);
  w.drift = (env) => w.run(['--drift', '--api', join(dir, 'api')], env);
  return w;
}
function within(docs, lock, fn) {
  const w = world(docs, lock);
  try {
    return fn(w);
  } finally {
    w.done();
  }
}

// ---- --update (U1-U3) ----

test('U1: --update writes the expected lock; twice → byte-identical', () =>
  within(API(), undefined, (w) => {
    let r = w.update();
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, `brew-lock: 14 rows, core ${CORE}\n`);
    const first = readFileSync(w.lockPath, 'utf8');
    assert.equal(first, EXPECTED);
    r = w.update();
    assert.equal(r.code, 0, r.err);
    assert.equal(readFileSync(w.lockPath, 'utf8'), first);
    assert.deepEqual(parseLock(first).rows.map((x) => x.formula + x.arch), [...parseLock(first).rows.map((x) => x.formula + x.arch)].sort());
  }));

test('U1: the documents in another order (another dependency order) → the same lock', () => {
  const docs = API();
  docs.openconnect.dependencies = ['stoken', 'gnutls', 'gmp'];
  within(docs, undefined, (w) => {
    assert.equal(w.update().code, 0);
    assert.equal(readFileSync(w.lockPath, 'utf8'), EXPECTED);
  });
});

const KEEP = 'keep me\n';
for (const [name, edit, frag] of [
  ['malformed JSON', (d) => ({ ...d, gnutls: '{"name": "gnutls",' }), 'gnutls: the answer is not JSON'],
  ['name mismatch', (d) => ({ ...d, gnutls: { ...d.gnutls, name: 'gnutls2' } }), "gnutls: name is 'gnutls2', not 'gnutls'"],
  ['a dependency Bad_Name', (d) => ({ ...d, gmp: { ...d.gmp, dependencies: ['Bad_Name'] } }), "dependency name 'Bad_Name' is not a formula name"],
  ['tap_git_head differs', (d) => ({ ...d, gmp: { ...d.gmp, tap_git_head: 'b'.repeat(40) } }), "Homebrew's API moved during the run"],
  ['tap_git_head missing', (d) => ({ ...d, gmp: { ...d.gmp, tap_git_head: undefined } }), 'gmp: tap_git_head is not a 40-hex commit'],
  ['version 1.0_1', (d) => ({ ...d, gmp: { ...d.gmp, versions: { stable: '1.0_1' } } }), "gmp: versions.stable '1.0_1' is not a lock version"],
  ['revision -1', (d) => ({ ...d, gmp: { ...d.gmp, revision: -1 } }), 'gmp: revision is not an integer >= 0'],
  ['a bottle sha not hex', (d) => ({ ...d, gmp: { ...d.gmp, bottle: { stable: { files: { arm64_sequoia: { sha256: 'zz' } } } } } }), 'gmp: bottle arm64_sequoia has no 64-hex sha256'],
  ['no bottle and no checksum', (d) => ({ ...d, gmp: { ...d.gmp, bottle: {}, urls: { stable: {} } } }), 'gmp: no bottle for this arch and no 64-hex source checksum'],
  ['bounds since ocui_q9', (d) => ({ ...d, gmp: { ...d.gmp, uses_from_macos_bounds: [{ since: 'ocui_q9' }] } }), 'gmp: uses_from_macos_bounds entry'],
  ['an invented ocui_q9_dependencies key', (d) => ({ ...d, gmp: { ...d.gmp, ocui_q9_dependencies: [] } }), 'gmp: unknown dependency field ocui_q9_dependencies'],
  ['dependencies a string', (d) => ({ ...d, gmp: { ...d.gmp, dependencies: 'x' } }), 'gmp: dependencies is not a list of names'],
  ['a variations.arm64_sequoia.ocui_dependencies key', (d) => ({ ...d, gmp: { ...d.gmp, variations: { arm64_sequoia: { ocui_dependencies: [] } } } }), 'unknown dependency field ocui_dependencies'],
  ['a missing document', (d) => {
    const { stoken, ...rest } = d;
    return rest;
  }, 'stoken: no stoken.json in'],
]) {
  test(`U2: --update refuses ${name}; the existing lock is unchanged`, () =>
    within(edit(API()), KEEP, (w) => {
      const r = w.update();
      assert.equal(r.code, 1, r.err);
      assert.ok(r.err.startsWith('brew-lock: ') && r.err.includes(frag), r.err);
      assert.equal(readFileSync(w.lockPath, 'utf8'), KEEP);
      assert.equal(r.out, '');
    }));
}

test('U2: more than 253 formulae → refused, lock unchanged', () => {
  const docs = API();
  const many = Array.from({ length: 253 }, (_, i) => `dep${i}`);
  docs.gmp.dependencies = many;
  for (const n of many) docs[n] = apiDoc(n, { stable: '1.0', tags: ['all'] });
  within(docs, KEEP, (w) => {
    const r = w.update();
    assert.equal(r.code, 1);
    assert.ok(r.err.includes('more than 253 formulae'), r.err);
    assert.equal(readFileSync(w.lockPath, 'utf8'), KEEP);
  });
});

test('U2: an oversize document (> 4 MiB) → refused', () => {
  const docs = API();
  docs.gmp = { ...docs.gmp, pad: 'x'.repeat(4 * 1024 * 1024) };
  within(docs, KEEP, (w) => {
    const r = w.update();
    assert.equal(r.code, 1);
    assert.ok(r.err.includes('gmp: the answer is larger than 4194304 bytes'), r.err);
  });
});

test('U2: the lock path a symlink → --update refuses, nothing written through it', () =>
  within(API(), undefined, (w) => {
    const target = join(w.dir, 'elsewhere.txt');
    writeFileSync(target, KEEP);
    symlinkSync(target, w.lockPath);
    const r = w.update();
    assert.equal(r.code, 1);
    assert.equal(r.err, 'brew-lock: packaging/brew-lock.txt is not a regular file\n');
    assert.equal(readFileSync(target, 'utf8'), KEEP);
  }));

test('U3: a formula entering the closure adds its rows; one leaving removes them', () => {
  const docs = API();
  docs.stoken.dependencies = ['libtomcrypt'];
  docs.libtomcrypt = apiDoc('libtomcrypt', { stable: '1.18.2', revision: 1, tags: ['arm64_sequoia'] });
  within(docs, undefined, (w) => {
    assert.equal(w.update().code, 0);
    const rows = parseLock(readFileSync(w.lockPath, 'utf8')).rows;
    assert.deepEqual(rows.filter((r) => r.formula === 'libtomcrypt').map((r) => `${r.arch} ${r.source}`), ['arm64 bottle:arm64_sequoia', 'x86_64 source']);
  });
  const fewer = API();
  fewer.openconnect.dependencies = ['gmp', 'gnutls'];
  within(fewer, EXPECTED, (w) => {
    assert.equal(w.update().code, 0);
    const rows = parseLock(readFileSync(w.lockPath, 'utf8')).rows;
    assert.equal(rows.filter((r) => r.formula === 'stoken').length, 0);
    assert.equal(rows.length, 12);
  });
});

test('computeLock: a per-arch closure (a dependency only on arm64 via variations)', async () => {
  const docs = API();
  docs.openconnect.variations = { arm64_sequoia: { dependencies: ['gmp', 'gnutls', 'stoken', 'zz-arm'] } };
  docs['zz-arm'] = apiDoc('zz-arm', { stable: '1.0', tags: ['arm64_sequoia'] });
  const l = await computeLock(async (n) => {
    if (!docs[n]) throw new Error('missing');
    return docs[n];
  });
  assert.ok(l.closures.arm64.includes('zz-arm'));
  assert.ok(!l.closures.x86_64.includes('zz-arm'));
  assert.deepEqual(l.rows.filter((r) => r.formula === 'zz-arm').map((r) => r.arch), ['arm64']);
});

// ---- --drift (D1-D4) ----

const bump = (docs, name, stable) => ({ ...docs, [name]: { ...docs[name], versions: { stable } } });

test('D1: gnutls behind → exit 1 listing it as TLS stack; gmp behind listed without the mark; the summary gets the list', () =>
  within(bump(bump(API(), 'gnutls', '3.8.15'), 'gmp', '6.3.1'), EXPECTED, (w) => {
    const summary = join(w.dir, 'summary.md');
    const r = w.drift({ GITHUB_STEP_SUMMARY: summary });
    assert.equal(r.code, 1, r.err);
    assert.equal(
      r.out,
      `brew-lock: 2 formulae behind Homebrew's stable (lock core ${CORE.slice(0, 12)}, Homebrew ${CORE.slice(0, 12)}):\n  gmp 6.3.0 → 6.3.1\n  gnutls 3.8.14 → 3.8.15 (TLS stack)\n`,
    );
    assert.equal(readFileSync(summary, 'utf8'), `brew-lock: 2 formulae behind Homebrew's stable (lock core ${CORE.slice(0, 12)}, Homebrew ${CORE.slice(0, 12)}):\n- gmp 6.3.0 → 6.3.1\n- gnutls 3.8.14 → 3.8.15 (TLS stack)\n`);
  }));

for (const [name, tls] of [
  ['nettle', true],
  ['p11-kit', true],
  ['stoken', false],
]) {
  test(`D1: ${name} behind → ${tls ? 'marked TLS stack' : 'not marked'}`, () =>
    within(bump(API(), name, '99.0'), EXPECTED, (w) => {
      const r = w.drift();
      assert.equal(r.code, 1);
      assert.ok(r.out.includes(`  ${name} `), r.out);
      assert.equal(r.out.includes('(TLS stack)'), tls, r.out);
    }));
}

test('D2: the API equals the lock → exit 0 the lock is current', () =>
  within(API(), EXPECTED, (w) => {
    const r = w.drift();
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, `brew-lock: the lock is current (7 formulae, core ${CORE.slice(0, 12)})\n`);
  }));

test('D2: an older stable, a formula entering and one leaving the closure → note lines, exit 0', () => {
  const docs = bump(API(), 'gmp', '6.2.0');
  docs.openconnect.dependencies = ['gmp', 'gnutls', 'zz-new'];
  docs['zz-new'] = apiDoc('zz-new', { stable: '1.0', tags: ['all'] });
  within(docs, EXPECTED, (w) => {
    const r = w.drift();
    assert.equal(r.code, 0, r.err);
    assert.equal(
      r.out,
      `brew-lock: the lock is current (7 formulae, core ${CORE.slice(0, 12)})\n  note: gmp 6.3.0: Homebrew's stable 6.2.0 is older than the lock\n  note: stoken 0.93 leaves openconnect's closure\n  note: zz-new 1.0 enters openconnect's closure\n`,
    );
  });
});

test('D3: a missing or malformed API document → exit 1 cannot compare; a relative GITHUB_STEP_SUMMARY → exit 1', () => {
  const { gmp, ...rest } = API();
  within(rest, EXPECTED, (w) => {
    const r = w.drift();
    assert.equal(r.code, 1);
    assert.ok(r.err.startsWith('brew-lock: cannot compare: gmp: no gmp.json'), r.err);
  });
  within({ ...API(), gmp: 'nope' }, EXPECTED, (w) => {
    const r = w.drift();
    assert.equal(r.code, 1);
    assert.ok(r.err.includes('cannot compare: gmp: the answer is not JSON'), r.err);
  });
  within(API(), EXPECTED, (w) => {
    const r = w.drift({ GITHUB_STEP_SUMMARY: 'rel/summary.md' });
    assert.equal(r.code, 1);
    assert.equal(r.err, 'brew-lock: GITHUB_STEP_SUMMARY is not an absolute path\n');
    assert.equal(r.out, '');
  });
});

test('D3/L2: --drift with the lock missing, a symlink or malformed → exit 1 before any comparison', () => {
  within(API(), undefined, (w) => assert.equal(w.drift().err, 'brew-lock: packaging/brew-lock.txt is not a regular file\n'));
  within(API(), undefined, (w) => {
    const t = join(w.dir, 'real.txt');
    writeFileSync(t, EXPECTED);
    symlinkSync(t, w.lockPath);
    const r = w.drift();
    assert.equal(r.code, 1);
    assert.equal(r.err, 'brew-lock: packaging/brew-lock.txt is not a regular file\n');
  });
  within(API(), EXPECTED.replace('gmp\t6.3.0\tarm64', 'gmp\t6.3_0\tarm64'), (w) => {
    const r = w.drift();
    assert.equal(r.code, 1);
    assert.ok(r.err.startsWith("brew-lock: packaging/brew-lock.txt line 7: '6.3_0' is not a lock version"), r.err);
  });
});

test('D4: current with GITHUB_STEP_SUMMARY → the summary ends with the current line', () =>
  within(API(), EXPECTED, (w) => {
    const summary = join(w.dir, 'summary.md');
    writeFileSync(summary, 'earlier step\n');
    const r = w.drift({ GITHUB_STEP_SUMMARY: summary });
    assert.equal(r.code, 0, r.err);
    assert.equal(readFileSync(summary, 'utf8'), `earlier step\nbrew-lock: the lock is current (7 formulae, core ${CORE.slice(0, 12)})\n`);
  }));

for (const args of [[], ['--drift', '--update'], ['--drift', 'x'], ['--update', '--api'], ['--api', 'x'], ['--update', '--api', ''], ['--check']]) {
  test(`D4: usage ${JSON.stringify(args)} → exit 2`, () =>
    within(API(), EXPECTED, (w) => {
      const r = w.run(args);
      assert.equal(r.code, 2, r.err);
      assert.ok(r.err.startsWith('usage: node scripts/release/brew-lock.mjs'), r.err);
      assert.equal(readFileSync(w.lockPath, 'utf8'), EXPECTED);
    }));
}

// ---- fetchDoc over HTTP (N1) ----

async function withServer(handler, fn) {
  const server = createServer(handler);
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const url = `http://127.0.0.1:${server.address().port}/x.json`;
  try {
    return await fn(url);
  } finally {
    server.closeAllConnections();
    await new Promise((r) => server.close(r));
  }
}

test('N1: 200 + JSON → the object; exactly maxBytes passes, maxBytes + 1 refused', async () => {
  const body = JSON.stringify({ name: 'gmp', pad: 'x'.repeat(50) });
  await withServer((req, res) => res.end(body), async (url) => {
    assert.deepEqual(await fetchDoc(url, { timeoutMs: 5000, maxBytes: body.length }), JSON.parse(body));
    await assert.rejects(fetchDoc(url, { timeoutMs: 5000, maxBytes: body.length - 1 }), /the answer is larger than/);
  });
});

test('N1: 404 → HTTP 404; non-JSON → refused; a server that never answers → timed out', async () => {
  await withServer((req, res) => {
    res.statusCode = 404;
    res.end('{}');
  }, async (url) => await assert.rejects(fetchDoc(url, { timeoutMs: 5000, maxBytes: 100 }), /^Error: HTTP 404$/));
  await withServer((req, res) => res.end('<html>'), async (url) => await assert.rejects(fetchDoc(url, { timeoutMs: 5000, maxBytes: 100 }), /not JSON/));
  await withServer(() => {}, async (url) => await assert.rejects(fetchDoc(url, { timeoutMs: 200, maxBytes: 100 }), /timed out after 200 ms/));
  await withServer((req, res) => {
    res.writeHead(200);
    res.write('{"a":');
  }, async (url) => await assert.rejects(fetchDoc(url, { timeoutMs: 200, maxBytes: 100 }), /timed out after 200 ms/));
});

test('N1: the CLI fetches from the constant HTTPS host with the 30 s and 4 MiB limits', () => {
  const src = readFileSync(join(ROOT, 'scripts/release/brew-lock.mjs'), 'utf8');
  assert.match(src, /^const API = 'https:\/\/formulae\.brew\.sh\/api\/formula\/';$/m);
  assert.match(src, /^const MAX_DOC_BYTES = 4 \* 1024 \* 1024;$/m);
  assert.match(src, /^const TIMEOUT_MS = 30000;$/m);
  assert.match(src, /fetchDoc\(`\$\{API\}\$\{encodeURIComponent\(name\)\}\.json`, \{ timeoutMs: TIMEOUT_MS, maxBytes: MAX_DOC_BYTES \}\)/);
});

test('the repo lock parses and has rows for both arches', () => {
  const l = readLock();
  assert.ok(l.rows.some((r) => r.arch === 'arm64') && l.rows.some((r) => r.arch === 'x86_64'));
  assert.ok(existsSync(join(ROOT, 'packaging/brew-lock.txt')));
});
