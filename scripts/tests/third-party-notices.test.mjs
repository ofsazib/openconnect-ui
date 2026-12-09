// Task 047 (plan G2): scripts/third-party-notices.mjs keeps the generated section of
// THIRD_PARTY_NOTICES.md equal to its render of cargo metadata and packaging/bundled-licences.txt.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { END, START, licenceOf, render, shippedCrates, splice } from '../third-party-notices.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const SCRIPT = join(ROOT, 'scripts/third-party-notices.mjs');
const NOTICES = readFileSync(join(ROOT, 'THIRD_PARTY_NOTICES.md'), 'utf8');

function run(args) {
  const r = spawnSync('node', [SCRIPT, ...args], { encoding: 'utf8' });
  return { code: r.status, err: r.stderr };
}

/** Runs --check on a temp copy of the notices holding `text`. */
function checkCopy(text) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-tpn-'));
  try {
    const f = join(dir, 'THIRD_PARTY_NOTICES.md');
    writeFileSync(f, text);
    return run(['--check', '--file', f]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('the real notices are current', () => {
  const r = run(['--check']);
  assert.equal(r.code, 0, r.err);
});

test('a changed row is stale', () => {
  const row = NOTICES.split('\n').find((l) => l.startsWith('| serde |'));
  assert.ok(row, 'serde row');
  const r = checkCopy(NOTICES.replace(row, row.replace(/\| [^|]+ \| ([^|]+) \|$/, '| Unlicense | $1|')));
  assert.equal(r.code, 1);
  assert.ok(r.err.includes('THIRD_PARTY_NOTICES.md is stale'), r.err);
});

test('a removed row is stale', () => {
  const row = NOTICES.split('\n').find((l) => l.startsWith('| serde |'));
  const r = checkCopy(NOTICES.replace(`${row}\n`, ''));
  assert.equal(r.code, 1);
});

test('missing markers refuse', () => {
  const r = checkCopy(NOTICES.replace(START, ''));
  assert.equal(r.code, 1);
  assert.ok(r.err.includes('must hold each marker once'), r.err);
  assert.throws(() => splice(`${START}\n${START}\n${END}`, 'x'), /each marker once/);
  assert.throws(() => splice(`${END}\n${START}`, 'x'), /before the start marker/);
});

test('usage errors exit 2', () => {
  assert.equal(run(['--nope']).code, 2);
  assert.equal(run(['--file']).code, 2);
});

/** A one-platform metadata fixture: agent → x (normal) → y (normal); agent → d (dev only); x → b (build only). */
function fixture(x) {
  const ws = ['agent', 'helper', 'cli', 'ocui-core'].map((n) => ({ id: `path+${n}`, name: n, version: '0.1.0', license: 'MIT' }));
  const pkg = (n, extra) => ({ id: `reg+${n}`, name: n, version: '1.0.0', repository: null, license: 'MIT', ...extra });
  const normal = [{ kind: null, target: null }];
  return {
    workspace_members: ws.map((p) => p.id),
    packages: [...ws, pkg('x', x), pkg('y', { repository: 'http://example.com/y' }), pkg('d'), pkg('b')],
    resolve: {
      nodes: [
        { id: 'path+agent', deps: [{ pkg: 'reg+x', dep_kinds: normal }, { pkg: 'reg+d', dep_kinds: [{ kind: 'dev', target: null }] }, { pkg: 'path+ocui-core', dep_kinds: normal }] },
        { id: 'reg+x', deps: [{ pkg: 'reg+y', dep_kinds: normal }, { pkg: 'reg+b', dep_kinds: [{ kind: 'build', target: null }] }] },
      ],
    },
  };
}

test('the closure follows normal edges only and leaves out workspace packages', () => {
  const names = [...shippedCrates(fixture({})).values()].map((p) => p.name).sort();
  assert.deepEqual(names, ['x', 'y']);
});

test('a package without a licence refuses', () => {
  assert.throws(() => render([fixture({ license: null, license_file: null })], ''), /x 1\.0\.0: no licence/);
});

test('licence_file only renders "see <file> in the crate"', () => {
  assert.equal(licenceOf({ name: 'x', version: '1', license: null, license_file: 'LICENSE.txt' }), 'see LICENSE.txt in the crate');
  const out = render([fixture({ license: null, license_file: 'COPYING' })], 'gnutls\tLGPL-2.1-or-later\n# c\nvpnc-script\tGPL-2.0-or-later\thttps://gitlab.com/openconnect/vpnc-scripts\n');
  assert.ok(out.includes('| x | 1.0.0 | see COPYING in the crate | https://crates.io/crates/x |'), out);
  assert.ok(out.includes('| y | 1.0.0 | MIT | http://example.com/y |'), out);
  assert.ok(out.includes('| gnutls | LGPL-2.1-or-later | https://formulae.brew.sh/formula/gnutls |'), out);
  assert.ok(out.includes('| vpnc-script | GPL-2.0-or-later | https://gitlab.com/openconnect/vpnc-scripts |'), out);
  assert.ok(!out.includes(']('), 'cells are plain text, never links');
});

test('a | in a licence expression is escaped', () => {
  const out = render([fixture({ license: 'MIT|X' })], '');
  assert.ok(out.includes('| x | 1.0.0 | MIT\\|X |'), out);
});
