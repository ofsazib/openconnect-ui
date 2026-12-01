// The app's make-input guards (plan G13): scripts/check-workers.sh (the .claude/PARALLEL.md cap),
// `make x` without CMD, and scripts/check-tools.sh with an unknown tool.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');

// make's own state variables. A child started with them inherits the parent make's flags; host
// make 3.81 under a gmake 4 `-j4 --output-sync=target` parent (make check) does nothing and exits 0.
const MAKE_ENV_VARS = Object.freeze(['MAKEFLAGS', 'MFLAGS', 'MAKELEVEL']);

// A copy of `parent` without the MAKE_ENV_VARS names, then `overrides` (which may set one of them
// again). Every other variable is kept unchanged; `parent` is not modified.
function childEnv(parent, overrides) {
  const env = { ...parent };
  for (const name of MAKE_ENV_VARS) delete env[name];
  return { ...env, ...overrides };
}

function run(cmd, args, env = {}, parent = process.env) {
  const r = spawnSync(cmd, args, { cwd: ROOT, encoding: 'utf8', env: childEnv(parent, env) });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

const workers = (...args) => run('bash', ['scripts/check-workers.sh', ...args]);

// [TEST_WORKERS, HOST_CORES, parallel] → exit, stdout, a stderr fragment ('' = stderr empty)
const CASES = [
  [['0', '8', '1'], 0, '1\n', ''],
  [['000', '8', '0'], 0, '1\n', ''],
  [['5', '8', '1'], 0, '5\n', ''],
  [['1', '8', '1'], 0, '1\n', ''],
  [['6', '8', '1'], 1, '', "TEST_WORKERS=6 is above this host's cap 5 (8 cores)"],
  [['4', '6', '0'], 0, '4\n', ''],
  [['5', '6', '0'], 1, '', "TEST_WORKERS=5 is above this host's cap 4 (6 cores)"],
  [['1', '1', '1'], 0, '1\n', ''],
  [['2', '1', '1'], 1, '', "TEST_WORKERS=2 is above this host's cap 1 (1 cores)"],
  [['99999999999999999999', '8', '1'], 1, '', 'is above this host\'s cap 5 (8 cores)'],
  [['auto', '8', '0'], 0, '', ''],
  [['', '8', '0'], 0, '', ''],
  [['-1', '8', '0'], 0, '', ''],
  [['auto', '8', '1'], 1, '', 'TEST_WORKERS=auto is not a whole number'],
  [['', '8', '1'], 1, '', 'TEST_WORKERS= is not a whole number'],
  [['-1', '8', '1'], 1, '', 'TEST_WORKERS=-1 is not a whole number'],
  [['auto', 'abc', '1'], 1, '', 'TEST_WORKERS=auto is not a whole number'],
  [['5', '8', '2'], 2, '', 'usage:'],
];

for (const [args, code, out, errPart] of CASES) {
  test(`check-workers ${JSON.stringify(args)} → exit ${code}`, () => {
    const r = workers(...args);
    assert.equal(r.code, code, r.err);
    assert.equal(r.out, out);
    if (errPart === '') assert.equal(r.err, '');
    else assert.ok(r.err.includes(errPart), r.err);
  });
}

test('check-workers with a non-number HOST_CORES warns once and skips the cap', () => {
  const r = workers('6', 'abc', '1');
  assert.equal(r.code, 0);
  assert.equal(r.out, '6\n');
  assert.equal(r.err, 'check-workers: HOST_CORES=abc is not a whole number; the TEST_WORKERS cap is not checked\n');
});

test('check-workers with two arguments is a usage error', () => {
  const r = workers('1', '2');
  assert.equal(r.code, 2);
  assert.ok(r.err.startsWith('usage:'));
});

test('make x without CMD stops with exit 2', () => {
  const r = run('make', ['-s', 'x', 'CMD=']);
  assert.equal(r.code, 2, r.err);
  assert.ok(r.err.includes('make x needs CMD="<command>"'), r.err);
});

// The parent env a `make x` refusal runs under: the gmake 4 `check` run (-j4 -Otarget, a jobserver
// fifo, MAKELEVEL=1), a sequential nested make, and no make at all (the test run alone).
const PARALLEL_MAKEFLAGS = `s -j4 -Otarget --jobserver-auth=fifo:${join(tmpdir(), 'GMfifo-ocui-test')}`;
const REFUSAL_PARENTS = [
  ['parallel gmake 4', { MAKEFLAGS: PARALLEL_MAKEFLAGS, MFLAGS: '-s -j4', MAKELEVEL: '1' }],
  ['sequential', { MAKEFLAGS: 's', MAKELEVEL: '1' }],
  ['none', {}],
];

for (const [name, makeVars] of REFUSAL_PARENTS) {
  test(`make x without CMD stops with exit 2 under a ${name} parent MAKEFLAGS`, () => {
    const parent = { ...process.env };
    for (const k of MAKE_ENV_VARS) delete parent[k];
    Object.assign(parent, makeVars);
    const r = run('make', ['-s', 'x', 'CMD='], {}, parent);
    assert.equal(r.code, 2, r.err);
    assert.ok(r.err.includes('make x needs CMD="<command>"'), r.err);
  });
}

test('childEnv removes exactly MAKEFLAGS, MFLAGS and MAKELEVEL and keeps every other variable', () => {
  const parent = {
    MAKEFLAGS: PARALLEL_MAKEFLAGS,
    MFLAGS: '-s',
    MAKELEVEL: '1',
    MAKE_TERMOUT: '1',
    MAKEFILES: 'x.mk',
    OCUI_TEST_KEEP: 'kept value',
    PATH: '/usr/bin:/bin',
  };
  const before = { ...parent };
  const env = childEnv(parent, {});
  assert.deepEqual(env, {
    MAKE_TERMOUT: '1',
    MAKEFILES: 'x.mk',
    OCUI_TEST_KEEP: 'kept value',
    PATH: '/usr/bin:/bin',
  });
  assert.deepEqual(parent, before);
});

test('childEnv lets an explicit override opt a make variable back in', () => {
  const env = childEnv({ MAKELEVEL: '1', A: 'a' }, { MAKELEVEL: '3', B: 'b' });
  assert.deepEqual(env, { MAKELEVEL: '3', A: 'a', B: 'b' });
});

test('the spawned child sees the parent env minus the make variables', () => {
  const parent = {
    ...process.env,
    MAKEFLAGS: PARALLEL_MAKEFLAGS,
    MFLAGS: '-s',
    MAKELEVEL: '1',
    MAKE_TERMOUT: '1',
    OCUI_TEST_KEEP: 'kept value',
  };
  const r = run('/usr/bin/env', ['-0'], {}, parent);
  assert.equal(r.code, 0, r.err);
  const seen = Object.fromEntries(
    r.out
      .split('\0')
      .filter(Boolean)
      .map((line) => [line.slice(0, line.indexOf('=')), line.slice(line.indexOf('=') + 1)]),
  );
  const expected = { ...parent };
  for (const k of MAKE_ENV_VARS) delete expected[k];
  assert.deepEqual(seen, expected);
});

test('check-tools refuses an unknown tool with exit 2', () => {
  const r = run('bash', ['scripts/check-tools.sh', 'TestOnlyToolXyz']);
  assert.equal(r.code, 2);
  assert.ok(r.err.includes("unknown tool 'TestOnlyToolXyz'"), r.err);
});

test('check-tools names a missing tool and its install command', () => {
  const r = run('/bin/bash', ['scripts/check-tools.sh', 'gitleaks'], { PATH: '/usr/bin:/bin' });
  assert.equal(r.code, 1);
  assert.match(r.err, /^gitleaks \d+\.\d+\.\d+ is needed: brew install gitleaks .*\(not installed\)\n$/);
});

test('check-tools names a tool at another version', () => {
  const dir = mkdtempSync(join(tmpdir(), 'check-tools-'));
  writeFileSync(join(dir, 'gitleaks'), '#!/bin/sh\necho 1.0.0\n');
  chmodSync(join(dir, 'gitleaks'), 0o755);
  const r = run('/bin/bash', ['scripts/check-tools.sh', 'gitleaks'], { PATH: `${dir}:/usr/bin:/bin` });
  rmSync(dir, { recursive: true });
  assert.equal(r.code, 1);
  assert.match(r.err, /^gitleaks \d+\.\d+\.\d+ is needed: .*\(found: 1\.0\.0\)\n$/);
});

// T55 (task 031): the bundled-openconnect wiring of the Makefile, read from make's own output
// (`make -n` prints a recipe without running it; `$(MAKE)` lines recurse under -n too).
test('make help and .PHONY list bundle-openconnect', () => {
  const r = run('make', ['-s', 'help']);
  assert.equal(r.code, 0, r.err);
  assert.match(r.out, /^ {2}bundle-openconnect /m);
  const db = run('make', ['-pn', 'help']);
  const phony = db.out.split('\n').find((l) => l.startsWith('.PHONY:'));
  assert.ok(phony && phony.split(/\s+/).includes('bundle-openconnect'), phony);
});

test('make bundle runs bundle-openconnect before bundle.sh', () => {
  const r = run('make', ['-n', 'bundle']);
  const oc = r.out.indexOf('packaging/bundle-openconnect.sh --out target/release/openconnect-bundle --notices target/release/THIRD-PARTY.md');
  const bundle = r.out.indexOf('bash packaging/bundle.sh');
  assert.ok(oc >= 0 && bundle > oc, r.out);
});

test('make helper-install bundles openconnect and passes --openconnect-dir', () => {
  const r = run('make', ['-n', 'helper-install']);
  const oc = r.out.indexOf('packaging/bundle-openconnect.sh');
  const install = r.out.indexOf('helper-install.sh install');
  assert.ok(oc >= 0 && install > oc, r.out);
  assert.match(r.out, /--openconnect-dir "[^"]*\/target\/release\/openconnect-bundle"/);
});

test('make it passes the copy\'s bin/openconnect', () => {
  const r = run('make', ['-n', 'it']);
  assert.ok(r.out.includes('--openconnect "/Library/PrivilegedHelperTools/$id/openconnect/bin/openconnect"'), r.out);
});
