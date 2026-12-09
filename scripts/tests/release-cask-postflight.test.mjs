// Task 048.01: the cask's postflight_steps, as Homebrew's JSON form of the golden casks holds them
// (fixtures/cask-info-*.json, pinned to cask-sudo-check.mjs's POSTFLIGHT by
// release-cask-sudo.test.mjs), run through Homebrew's own Homebrew::InstallSteps::Runner by
// fixtures/postflight-run.rb (`brew ruby`), with a fake command class (no process starts) and
// appdir and {{temp}} under a scratch dir. Rows: install and reinstall on a shared {{temp}} (a Homebrew older
// than 7.0.10, the failing Intel runner's) and a per-operation one, the upgrade order (install,
// the old cask's uninstall phase, install), install.sh failing (sudo refused), and each leftover
// kind at the marker path (file, link to a file, dangling link, link to a directory, directory).
// Needs Homebrew (`brew` on PATH), a host tool of `make check`.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { existsSync, lstatSync, mkdtempSync, readFileSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';

const HERE = dirname(fileURLToPath(import.meta.url));
const HARNESS = join(HERE, 'fixtures', 'postflight-run.rb');
const FIXTURES = ['cask-info-sonoma.json', 'cask-info-sonoma-sequoia.json'];
const OK_LINE = 'OpenConnect UI: Helper installed.';
const FALLBACK_LINE = 'OpenConnect UI: Helper not installed; the app will ask for your administrator password at next launch.';
const OK = { phase: 'install', run: 'ok' };
const FAIL = { phase: 'install', run: 'fail' };
const UNINSTALL = { phase: 'uninstall' };

/** Runs the harness on `scenario`; returns {code, err, ops (parsed lines), dir}; `inspect(dir)` runs before the scratch dir goes. */
function run(scenario, { fixture = FIXTURES[0], inspect = () => {} } = {}) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'ocui-postflight-')));
  try {
    const r = spawnSync('brew', ['ruby', HARNESS, join(HERE, 'fixtures', fixture), dir, JSON.stringify(scenario)], {
      encoding: 'utf8',
      env: { ...process.env, HOMEBREW_NO_AUTO_UPDATE: '1', HOMEBREW_NO_ANALYTICS: '1' },
    });
    assert.notEqual(r.error?.code, 'ENOENT', 'brew is not on PATH (Homebrew is a host tool of make check)');
    const ops = r.stdout.split('\n').filter(Boolean).map((l) => JSON.parse(l));
    inspect(dir);
    return { code: r.status, err: r.stderr, ops, dir };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** The exact command list of one install op: xattr, install.sh under sudo with no argument, one echo. */
function installCalls(dir, ok) {
  const app = `${dir}/apps/OpenConnect UI.app`;
  return [
    { cmd: '/usr/bin/xattr', sudo: false, args: ['-dr', 'com.apple.quarantine', app] },
    { cmd: `${app}/Contents/Resources/helper/install.sh`, sudo: true, args: [] },
    { cmd: '/bin/echo', sudo: false, args: [ok ? OK_LINE : FALLBACK_LINE] },
  ];
}

/** Asserts one install op: no error, the exact calls, one result line, no marker after it. */
function assertInstall(op, dir, ok, name) {
  assert.equal(op.error, null, `${name}: ${op.error}`);
  assert.deepEqual(op.calls, installCalls(dir, ok), name);
  assert.deepEqual(op.printed, [ok ? OK_LINE : FALLBACK_LINE], name);
  assert.equal(op.marker, false, `${name}: marker left`);
}

const lexists = (p) => {
  try {
    lstatSync(p);
    return true;
  } catch {
    return false;
  }
};

// repro (the bug): install then reinstall on one shared {{temp}}. Red on faa76de3: op 2 error
// `Will not overwrite <dir>/temp/ocui-helper-installed`.
for (const fixture of FIXTURES) {
  test(`repro, AC1, AC3: ${fixture}: shared temp, install then reinstall both succeed, no marker after each`, () => {
    const r = run({ temp: 'shared', leftover: null, ops: [OK, OK] }, { fixture });
    assert.equal(r.code, 0, r.err);
    assert.equal(r.ops.length, 2);
    // The reported failure first: every op ends without Homebrew's error.
    assert.deepEqual(r.ops.map((op) => op.error), [null, null]);
    r.ops.forEach((op, i) => assertInstall(op, r.dir, true, `op ${i + 1}`));
  });
}

// [name, scenario, expected per op: 'ok' | 'fail' | 'uninstall']
const SEQUENCES = [
  ['AC1 per-op temp: install then reinstall', { temp: 'per-op', leftover: null, ops: [OK, OK] }, ['ok', 'ok']],
  ['§13 not installed → install (shared)', { temp: 'shared', leftover: null, ops: [OK] }, ['ok']],
  ['§13 not installed → install (per-op)', { temp: 'per-op', leftover: null, ops: [OK] }, ['ok']],
  ['§5 upgrade sequence (shared): install, uninstall phase, install', { temp: 'shared', leftover: null, ops: [OK, UNINSTALL, OK] }, ['ok', 'uninstall', 'ok']],
  ['§5 upgrade sequence (per-op)', { temp: 'per-op', leftover: null, ops: [OK, UNINSTALL, OK] }, ['ok', 'uninstall', 'ok']],
  ['§8 sudo refused (shared)', { temp: 'shared', leftover: null, ops: [FAIL] }, ['fail']],
  ['§8 sudo refused (per-op)', { temp: 'per-op', leftover: null, ops: [FAIL] }, ['fail']],
  ['§8 sudo refused, then install (shared)', { temp: 'shared', leftover: null, ops: [FAIL, OK] }, ['fail', 'ok']],
  ['installed, then sudo refused on reinstall (shared)', { temp: 'shared', leftover: null, ops: [OK, FAIL] }, ['ok', 'fail']],
  ['AC2 leftover file, install.sh ok (shared)', { temp: 'shared', leftover: 'file', ops: [OK] }, ['ok']],
  ['AC2 leftover file, install.sh fails: fallback, not the stale success line (shared)', { temp: 'shared', leftover: 'file', ops: [FAIL] }, ['fail']],
  ['AC2 leftover file (per-op)', { temp: 'per-op', leftover: 'file', ops: [OK] }, ['ok']],
];

for (const [name, scenario, want] of SEQUENCES) {
  test(name, () => {
    const r = run(scenario);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.ops.length, want.length);
    // The errors and result lines of all ops first, then each op's whole shape.
    assert.deepEqual(r.ops.map((op) => op.error), want.map(() => null));
    assert.deepEqual(r.ops.map((op) => op.printed), want.map((w) => (w === 'uninstall' ? [] : [w === 'ok' ? OK_LINE : FALLBACK_LINE])));
    r.ops.forEach((op, i) => {
      const label = `${name}: op ${i + 1}`;
      if (want[i] === 'uninstall') {
        assert.equal(op.error, null, label);
        assert.deepEqual(op.calls, [], label);
        assert.deepEqual(op.printed, [], label);
        assert.equal(op.marker, false, label);
      } else {
        assertInstall(op, r.dir, want[i] === 'ok', label);
      }
    });
  });
}

test('§8b leftover link to a file: the link goes, the file stays unchanged', () => {
  let seen;
  const r = run({ temp: 'shared', leftover: 'symlink', ops: [OK] }, {
    inspect: (dir) => (seen = { link: lexists(join(dir, 'temp/ocui-helper-installed')), target: readFileSync(join(dir, 'target'), 'utf8') }),
  });
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(seen, { link: false, target: 'target\n' });
  assertInstall(r.ops[0], r.dir, true, 'symlink');
});

// Red on faa76de3: Homebrew writes install.sh's stdout through the link and creates <scratch>/target.
test('§8b leftover dangling link: the link goes, its target is never created', () => {
  let seen;
  const r = run({ temp: 'shared', leftover: 'dangling', ops: [OK] }, {
    inspect: (dir) => (seen = { link: lexists(join(dir, 'temp/ocui-helper-installed')), target: lexists(join(dir, 'target')) }),
  });
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(seen, { link: false, target: false });
  assertInstall(r.ops[0], r.dir, true, 'dangling');
});

test('§8b leftover link to a directory: the link goes, the directory and its file stay', () => {
  let seen;
  const r = run({ temp: 'shared', leftover: 'dirlink', ops: [OK] }, {
    inspect: (dir) => (seen = { link: lexists(join(dir, 'temp/ocui-helper-installed')), keep: readFileSync(join(dir, 'dir/keep'), 'utf8') }),
  });
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(seen, { link: false, keep: 'keep\n' });
  assertInstall(r.ops[0], r.dir, true, 'dirlink');
});

// Known limit K2: a directory at the marker path is not removed (no recursive remove); the
// postflight fails with Homebrew's message, and nothing in the directory is deleted.
test('K2 leftover directory: Homebrew refuses the write, the directory and its file stay', () => {
  let keep;
  const r = run({ temp: 'shared', leftover: 'dir', ops: [OK] }, {
    inspect: (dir) => (keep = readFileSync(join(dir, 'temp/ocui-helper-installed/keep'), 'utf8')),
  });
  assert.equal(r.code, 0, r.err);
  assert.equal(r.ops[0].error, `Will not overwrite ${r.dir}/temp/ocui-helper-installed`);
  assert.equal(r.ops[0].marker, true);
  assert.equal(keep, 'keep\n');
});

test('sibling: the uninstall phase runs nothing and leaves a leftover in place', () => {
  let stale;
  const r = run({ temp: 'shared', leftover: 'file', ops: [UNINSTALL] }, {
    inspect: (dir) => (stale = readFileSync(join(dir, 'temp/ocui-helper-installed'), 'utf8')),
  });
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(r.ops, [{ error: null, calls: [], printed: [], marker: true }]);
  assert.equal(stale, 'stale\n');
});

// [name, scenario, stderr]: the harness refuses an input outside its closed lists (exit 2, no op).
const BAD_INPUT = [
  ['unknown leftover', { temp: 'shared', leftover: 'ocui_test_kind', ops: [OK] }, 'postflight-run: unknown leftover "ocui_test_kind"'],
  ['unknown temp', { temp: 'ocui_test_temp', leftover: null, ops: [OK] }, 'postflight-run: unknown temp "ocui_test_temp"'],
  ['unknown phase', { temp: 'shared', leftover: null, ops: [{ phase: 'ocui_test_phase' }] }, 'postflight-run: unknown op {"phase":"ocui_test_phase"}'],
  ['unknown run', { temp: 'shared', leftover: null, ops: [{ phase: 'install', run: 'ocui_test_run' }] }, 'postflight-run: unknown op {"phase":"install","run":"ocui_test_run"}'],
  ['unknown key', { temp: 'shared', leftover: null, ops: [OK], ocui_test: 1 }, 'postflight-run: unknown scenario key ocui_test'],
  ['no ops', { temp: 'shared', leftover: null, ops: [] }, 'postflight-run: ops is not a non-empty list'],
];

for (const [name, scenario, errLine] of BAD_INPUT) {
  test(`harness refuses: ${name}`, () => {
    const r = run(scenario);
    assert.equal(r.code, 2, r.err);
    assert.deepEqual(r.ops, []);
    assert.equal(r.err.trim(), errLine);
  });
}

test('the scratch dir is all the harness writes: no marker under the real HOMEBREW_TEMP', () => {
  const before = existsSync('/private/tmp/ocui-helper-installed');
  run({ temp: 'shared', leftover: null, ops: [OK] });
  assert.equal(existsSync('/private/tmp/ocui-helper-installed'), before);
});
