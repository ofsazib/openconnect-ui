// Task 034 AC 2 and G5: scripts/release/assets.mjs `sums` (SHA256SUMS from the build's zips,
// each checked against its .sha256) and `verify` (exactly the 3 release assets, every hash
// matching), on temp dirs.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const ASSETS = join(ROOT, 'scripts/release/assets.mjs');
const V = '1.2.3';
const ARM = `OpenConnect-UI-${V}-arm64.zip`;
const X86 = `OpenConnect-UI-${V}-x86_64.zip`;

const sha = (b) => createHash('sha256').update(b).digest('hex');

function run(args) {
  const r = spawnSync('node', [ASSETS, ...args], { encoding: 'utf8' });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

/** A build output dir: both zips and their `.sha256` lines. */
function buildDir() {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-assets-'));
  for (const [name, body] of [
    [ARM, 'arm zip bytes'],
    [X86, 'x86 zip bytes'],
  ]) {
    writeFileSync(join(dir, name), body);
    writeFileSync(join(dir, `${name}.sha256`), `${sha(body)}  ${name}\n`);
  }
  return dir;
}

const sumsText = () => `${sha('arm zip bytes')}  ${ARM}\n${sha('x86 zip bytes')}  ${X86}\n`;

/** A release dir as `gh release download` leaves it: the 2 zips and SHA256SUMS. */
function releaseDir() {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-release-'));
  writeFileSync(join(dir, ARM), 'arm zip bytes');
  writeFileSync(join(dir, X86), 'x86 zip bytes');
  writeFileSync(join(dir, 'SHA256SUMS'), sumsText());
  return dir;
}

function within(make, f) {
  const dir = make();
  try {
    f(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('sums writes SHA256SUMS byte-exact (2 lines, sorted, two spaces)', () =>
  within(buildDir, (dir) => {
    const r = run(['sums', dir, '--version', V]);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, `assets: ${join(dir, 'SHA256SUMS')}\n`);
    assert.equal(readFileSync(join(dir, 'SHA256SUMS'), 'utf8'), sumsText());
  }));

test('sums refuses a .sha256 that differs from the zip', () =>
  within(buildDir, (dir) => {
    writeFileSync(join(dir, `${X86}.sha256`), `${sha('other')}  ${X86}\n`);
    const r = run(['sums', dir, '--version', V]);
    assert.equal(r.code, 1);
    assert.equal(r.err, `assets: ${X86}: its .sha256 does not match the zip\n`);
  }));

test('sums refuses a malformed .sha256, a missing zip, an extra file', () => {
  within(buildDir, (dir) => {
    writeFileSync(join(dir, `${ARM}.sha256`), `${sha('arm zip bytes')} ${ARM}\n`);
    const r = run(['sums', dir, '--version', V]);
    assert.equal(r.code, 1);
    assert.ok(r.err.includes(`${ARM}.sha256 is not one '<sha256>  ${ARM}' line`), r.err);
  });
  within(buildDir, (dir) => {
    rmSync(join(dir, X86));
    const r = run(['sums', dir, '--version', V]);
    assert.equal(r.code, 1);
    assert.ok(r.err.includes(`assets: ${X86} is missing`), r.err);
  });
  within(buildDir, (dir) => {
    writeFileSync(join(dir, 'ocui-test.txt'), 'x');
    const r = run(['sums', dir, '--version', V]);
    assert.equal(r.code, 1);
    assert.ok(r.err.includes('assets: ocui-test.txt is not a release file'), r.err);
  });
});

test('verify passes the 3 release assets', () =>
  within(releaseDir, (dir) => {
    const r = run(['verify', dir, '--version', V]);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'assets: ok\n');
  }));

// [name, edit, stderr fragment]: each → exit 1.
const VERIFY_REFUSED = [
  ['an extra file', (d) => writeFileSync(join(d, 'notes.txt'), 'x'), 'assets: notes.txt is not a release file'],
  [
    'a test-defined zip name',
    (d) => writeFileSync(join(d, `OpenConnect-UI-${V}-ocui.zip`), 'x'),
    `assets: OpenConnect-UI-${V}-ocui.zip is not a release file`,
  ],
  ['a missing zip', (d) => rmSync(join(d, X86)), `assets: ${X86} is missing`],
  ['a missing SHA256SUMS', (d) => rmSync(join(d, 'SHA256SUMS')), 'assets: SHA256SUMS is missing'],
  ['a flipped byte in a zip', (d) => writeFileSync(join(d, ARM), 'arm zip bytez'), `assets: ${ARM}: SHA-256 does not match SHA256SUMS`],
  [
    'a third line',
    (d) => writeFileSync(join(d, 'SHA256SUMS'), sumsText() + `${sha('x')}  extra.zip\n`),
    'assets: SHA256SUMS is not exactly the 2 sorted lines of the two zips',
  ],
  [
    'a malformed line (one space)',
    (d) => writeFileSync(join(d, 'SHA256SUMS'), sumsText().replace('  ', ' ')),
    'assets: SHA256SUMS is not exactly the 2 sorted lines of the two zips',
  ],
  [
    'unsorted lines',
    (d) => writeFileSync(join(d, 'SHA256SUMS'), sumsText().split('\n').reverse().join('\n').slice(1) + '\n'),
    'assets: SHA256SUMS is not exactly the 2 sorted lines of the two zips',
  ],
  [
    'a subdirectory',
    (d) => mkdirSync(join(d, 'sub')),
    'assets: sub is not a release file',
  ],
  [
    'a zip that is a symlink',
    (d) => {
      writeFileSync(join(d, 'real'), 'arm zip bytes');
      rmSync(join(d, ARM));
      symlinkSync(join(d, 'real'), join(d, ARM));
      rmSync(join(d, 'real'));
    },
    `assets: ${ARM} is not a regular file`,
  ],
];

for (const [name, edit, errPart] of VERIFY_REFUSED) {
  test(`verify refuses ${name}`, () =>
    within(releaseDir, (dir) => {
      edit(dir);
      const r = run(['verify', dir, '--version', V]);
      assert.equal(r.code, 1, r.err);
      assert.ok(r.err.includes(errPart), r.err);
      assert.equal(r.out, '');
    }));
}

test('usage refusals → exit 2', () =>
  within(releaseDir, (dir) => {
    for (const args of [
      [],
      ['verify', dir],
      ['verify', dir, '--version', 'v1.2.3'],
      ['other', dir, '--version', V],
      ['verify', dir, '--version', V, '--x', 'y'],
    ]) {
      const r = run(args);
      assert.equal(r.code, 2, `${JSON.stringify(args)}: ${r.err}`);
    }
  }));
