// Task 047 AC 5: scripts/app-test.sh --lcov <path>, the CI coverage job's run: the whole suite
// under cargo llvm-cov with make test's coverage arguments, minus the 80 % gate, lcov to <path>.
// A test-defined fake `cargo` first on PATH prints its argv, one argument per line.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');

function run(args) {
  const bin = mkdtempSync(join(tmpdir(), 'ocui-apptest-'));
  try {
    writeFileSync(join(bin, 'cargo'), '#!/bin/bash\nprintf "%s\\n" "$@"\n');
    chmodSync(join(bin, 'cargo'), 0o755);
    const env = { PATH: `${bin}:/usr/bin:/bin`, HOME: process.env.HOME };
    const r = spawnSync('bash', ['scripts/app-test.sh', ...args], { cwd: ROOT, env, encoding: 'utf8' });
    return { code: r.status, out: r.stdout, err: r.stderr };
  } finally {
    rmSync(bin, { recursive: true, force: true });
  }
}

test('--lcov without a path is a usage error', () => {
  const r = run(['--lcov']);
  assert.equal(r.code, 2);
  assert.ok(r.err.includes('usage: bash scripts/app-test.sh'), r.err);
  assert.equal(r.out, '');
});

test('--lcov with an extra argument is a usage error', () => {
  assert.equal(run(['--lcov', 'a', 'b']).code, 2);
});

test('--lcov passes the coverage arguments without the 80 % gate', () => {
  const r = run(['--lcov', 'lcov.info']);
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(r.out.trimEnd().split('\n'), [
    'llvm-cov', 'nextest', '--workspace', '--all-features', '--locked',
    '--ignore-filename-regex', '(/platform/|/main\\.rs$)',
    '--lcov', '--output-path', 'lcov.info',
  ]);
});
