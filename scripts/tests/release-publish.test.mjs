// Task 034 §8 re-run (plan F2): scripts/release/publish.sh against a stub `gh` first on PATH that
// records each call and answers `release view` from the test's table.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const PUBLISH = join(ROOT, 'scripts/release/publish.sh');
const V = '1.2.3';
const ARM = `OpenConnect-UI-${V}-arm64.zip`;
const X86 = `OpenConnect-UI-${V}-x86_64.zip`;
const FILES = [ARM, X86, 'SHA256SUMS'];

// The stub: appends its argv (one line, NUL-free, space-joined) to $GH_LOG; for `release view`
// prints $GH_VIEW_JSON's file when it exists, else "release not found" and exit 1; any other call
// exits $GH_FAIL_CODE (default 0) when its first two words equal $GH_FAIL_ON.
const STUB = `#!/bin/bash
printf '%s\\n' "$*" >> "$GH_LOG"
if [ "$1 $2" = "release view" ]; then
  if [ -f "$GH_VIEW_JSON" ]; then cat "$GH_VIEW_JSON"; exit 0; fi
  if [ -n "\${GH_VIEW_ERROR:-}" ]; then echo "HTTP 502: bad gateway" >&2; exit 1; fi
  echo "release not found" >&2; exit 1
fi
if [ "$1 $2" = "\${GH_FAIL_ON:-}" ]; then echo "gh: failed" >&2; exit 1; fi
exit 0
`;

function setup(viewAssets, extra = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-publish-'));
  const bin = join(dir, 'bin');
  const assets = join(dir, 'assets');
  for (const d of [bin, assets]) spawnSync('mkdir', ['-p', d]);
  writeFileSync(join(bin, 'gh'), STUB);
  chmodSync(join(bin, 'gh'), 0o755);
  for (const f of FILES) writeFileSync(join(assets, f), f);
  const view = join(dir, 'view.json');
  if (viewAssets) writeFileSync(view, JSON.stringify({ assets: viewAssets.map((name) => ({ name })) }));
  const env = {
    ...process.env,
    PATH: `${bin}:${dirname(process.execPath)}:/usr/bin:/bin`,
    GH_LOG: join(dir, 'gh.log'),
    GH_VIEW_JSON: view,
    ...extra,
  };
  return { dir, assets, env };
}

function publish(s, args) {
  const r = spawnSync('bash', [PUBLISH, ...args], { encoding: 'utf8', env: s.env });
  const calls = existsSync(s.env.GH_LOG) ? readFileSync(s.env.GH_LOG, 'utf8').trim().split('\n') : [];
  return { code: r.status, out: r.stdout, err: r.stderr, calls };
}

const files = (s) => FILES.map((f) => join(s.assets, f)).join(' ');

function with_(viewAssets, extra, f) {
  const s = setup(viewAssets, extra);
  try {
    f(s);
  } finally {
    rmSync(s.dir, { recursive: true, force: true });
  }
}

test('no release → create once with the 3 assets, no upload', () =>
  with_(null, {}, (s) => {
    const r = publish(s, ['v1.2.3', s.assets]);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.calls.length, 2);
    assert.equal(r.calls[0], 'release view v1.2.3 --json assets');
    assert.match(r.calls[1], new RegExp(`^release create v1\\.2\\.3 ${files(s).replace(/\./g, '\\.')} --title v1\\.2\\.3 --notes-file `));
    assert.equal(r.out, 'publish: created v1.2.3\n');
  }));

test('a release with all 3 assets → refused, exit 1, only the view call', () =>
  with_(FILES, {}, (s) => {
    const r = publish(s, ['v1.2.3', s.assets]);
    assert.equal(r.code, 1);
    assert.equal(r.err, 'publish: release v1.2.3 already published; delete it to rebuild\n');
    assert.deepEqual(r.calls, ['release view v1.2.3 --json assets']);
  }));

test('all 3 assets plus a test-defined extra → refused', () =>
  with_([...FILES, 'ocui-test.txt'], {}, (s) => {
    const r = publish(s, ['v1.2.3', s.assets]);
    assert.equal(r.code, 1);
    assert.deepEqual(r.calls, ['release view v1.2.3 --json assets']);
  }));

for (const partial of [[], [ARM], [ARM, 'SHA256SUMS'], ['ocui-test.txt']]) {
  test(`a release with ${JSON.stringify(partial)} → upload the 3 with --clobber, no create`, () =>
    with_(partial, {}, (s) => {
      const r = publish(s, ['v1.2.3', s.assets]);
      assert.equal(r.code, 0, r.err);
      assert.deepEqual(r.calls, ['release view v1.2.3 --json assets', `release upload v1.2.3 ${files(s)} --clobber`]);
      assert.equal(r.out, 'publish: completed v1.2.3\n');
    }));
}

test('gh create failing → exit 1, nothing after it', () =>
  with_(null, { GH_FAIL_ON: 'release create' }, (s) => {
    const r = publish(s, ['v1.2.3', s.assets]);
    assert.equal(r.code, 1);
    assert.equal(r.calls.length, 2);
    assert.ok(r.err.includes('publish: gh release create failed'), r.err);
  }));

test('gh upload failing → exit 1', () =>
  with_([ARM], { GH_FAIL_ON: 'release upload' }, (s) => {
    const r = publish(s, ['v1.2.3', s.assets]);
    assert.equal(r.code, 1);
    assert.equal(r.calls.length, 2);
  }));

test('gh view failing for another reason → exit 1, no write', () =>
  with_(null, { GH_VIEW_ERROR: '1' }, (s) => {
    const r = publish(s, ['v1.2.3', s.assets]);
    assert.equal(r.code, 1);
    assert.deepEqual(r.calls, ['release view v1.2.3 --json assets']);
    assert.ok(r.err.includes('publish: gh release view failed'), r.err);
  }));

test('a missing asset file → exit 1 before any gh call', () =>
  with_(null, {}, (s) => {
    rmSync(join(s.assets, X86));
    const r = publish(s, ['v1.2.3', s.assets]);
    assert.equal(r.code, 1);
    assert.deepEqual(r.calls, []);
    assert.ok(r.err.includes(`publish: ${join(s.assets, X86)} is missing`), r.err);
  }));

test('usage refusals → exit 2, no gh call', () =>
  with_(null, {}, (s) => {
    for (const args of [[], ['v1.2.3'], ['1.2.3', s.assets], ['v1.2', s.assets], ['v1.2.3', s.assets, 'x']]) {
      const r = publish(s, args);
      assert.equal(r.code, 2, `${JSON.stringify(args)}: ${r.err}`);
      assert.deepEqual(r.calls, []);
    }
  }));
