// Task 034 AC 6: scripts/release/scan-logs.mjs over a dir of job logs and artifacts.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const SCAN = join(ROOT, 'scripts/release/scan-logs.mjs');
// Built at run time so no token-shaped literal sits in the repo (gitleaks).
const tok = (prefix, n) => prefix + 'A1b2'.repeat(Math.ceil(n / 4)).slice(0, n);

function scan(dir) {
  const r = spawnSync('node', [SCAN, dir], { encoding: 'utf8' });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

function within(files, f) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-scan-'));
  try {
    for (const [rel, text] of Object.entries(files)) {
      mkdirSync(dirname(join(dir, rel)), { recursive: true });
      writeFileSync(join(dir, rel), text);
    }
    f(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('masked logs pass', () =>
  within({ 'logs/tap.txt': '2026-12-01T00:00:00Z token: ***\nok\n', 'artifacts/cask/openconnect-ui.rb': 'cask\n' }, (dir) => {
    const r = scan(dir);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'scan-logs: 2 files, no token shapes\n');
  }));

for (const prefix of ['github_pat_', 'ghp_', 'gho_', 'ghu_', 'ghs_', 'ghr_']) {
  test(`a planted ${prefix} token fails, naming file and line, never the value`, () => {
    const value = tok(prefix, 82);
    within({ 'logs/tap.txt': 'one\ntwo\nAuthorization: ' + value + '\n' }, (dir) => {
      const r = scan(dir);
      assert.equal(r.code, 1);
      assert.equal(r.err, `scan-logs: logs/tap.txt:3: a GitHub token shape (${prefix})\n`);
      assert.ok(!r.out.includes(value) && !r.err.includes(value));
    });
  });
}

test('a token inside a nested artifact file fails', () =>
  within({ 'artifacts/zip-arm64/sub/notes.txt': `x ${tok('github_pat_', 82)}\n` }, (dir) => {
    const r = scan(dir);
    assert.equal(r.code, 1);
    assert.ok(r.err.includes('scan-logs: artifacts/zip-arm64/sub/notes.txt:1: a GitHub token shape (github_pat_)'), r.err);
  }));

test('boundary: 19 characters after the prefix pass, 20 fail', () => {
  within({ 'a.txt': tok('ghs_', 19) + '\n' }, (dir) => assert.equal(scan(dir).code, 0));
  within({ 'a.txt': tok('ghs_', 20) + '\n' }, (dir) => assert.equal(scan(dir).code, 1));
});

test('a missing dir → exit 2 (a scan that cannot run is not a pass)', () => {
  const r = scan(join(tmpdir(), 'ocui-scan-missing-dir'));
  assert.equal(r.code, 2);
  assert.equal(spawnSync('node', [SCAN], { encoding: 'utf8' }).status, 2);
});
