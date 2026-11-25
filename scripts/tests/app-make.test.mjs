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

function run(cmd, args, env = {}) {
  const r = spawnSync(cmd, args, { cwd: ROOT, encoding: 'utf8', env: { ...process.env, ...env } });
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
