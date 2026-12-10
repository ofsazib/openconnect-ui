// `make linux-check`'s script, scripts/linux-check.sh (task 051, T16), run with a stub docker
// through its test seam LINUX_CHECK_DOCKER, and a second "trap" docker first on the test's PATH,
// so no real Docker is reached: each case asserts the trap was never called. The stub appends one
// line per call (`<DOCKER_CONTEXT>|<DOCKER_HOST or unset>|<argv>`) and exits 0.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { after, test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const SCRIPT = join(ROOT, 'scripts', 'linux-check.sh');
const temps = [];
after(() => {
  for (const d of temps) rmSync(d, { recursive: true, force: true });
});

const RECORD =
  '#!/bin/sh\nargv=$(printf \'%s\' "$*" | tr \'\\n\' \' \')\n' +
  'printf \'%s|%s|%s\\n\' "${DOCKER_CONTEXT-unset}" "${DOCKER_HOST-unset}" "$argv" >> "$0.log"\nexit 0\n';

function setup() {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'ocui-linux-check-')));
  temps.push(dir);
  const stub = join(dir, 'stub-docker');
  writeFileSync(stub, RECORD);
  chmodSync(stub, 0o755);
  const trapDir = join(dir, 'trap');
  mkdirSync(trapDir);
  const trap = join(trapDir, 'docker');
  writeFileSync(trap, RECORD);
  chmodSync(trap, 0o755);
  return { dir, stub, trap, trapDir };
}

function run(env, s) {
  const base = { PATH: `${s.trapDir}:/usr/bin:/bin`, HOME: s.dir };
  return spawnSync('/bin/bash', [SCRIPT], { env: { ...base, ...env }, encoding: 'utf8' });
}

function calls(path) {
  return existsSync(`${path}.log`) ? readFileSync(`${path}.log`, 'utf8').trim().split('\n') : [];
}

test('every context but kiri is refused before any docker call', () => {
  for (const ctx of ['orbstack', 'OrbStack', 'default', 'desktop-linux', 'made-up-ctx']) {
    const s = setup();
    const r = run({ LINUX_CHECK_DOCKER: s.stub, DOCKER_CONTEXT: ctx }, s);
    assert.equal(r.status, 2, ctx);
    assert.equal(r.stderr, `linux-check: Docker context ${ctx} is not allowed; use kiri\n`, ctx);
    assert.deepEqual(calls(s.stub), [], ctx);
    assert.deepEqual(calls(s.trap), [], ctx);
  }
});

test('unset, empty and kiri proceed on kiri through the stub only', () => {
  for (const env of [{}, { DOCKER_CONTEXT: '' }, { DOCKER_CONTEXT: 'kiri' }, { DOCKER_HOST: 'tcp://x' }]) {
    const s = setup();
    const r = run({ LINUX_CHECK_DOCKER: s.stub, ...env }, s);
    const label = JSON.stringify(env);
    assert.equal(r.status, 0, `${label}: ${r.stderr}`);
    const got = calls(s.stub);
    assert.ok(got.length >= 1, label);
    for (const line of got) {
      const [ctx, host, argv] = line.split('|');
      assert.equal(ctx, 'kiri', label);
      assert.equal(host, 'unset', label);
      assert.match(argv, /^run --rm /, label);
      assert.match(argv, /ubuntu@sha256:[0-9a-f]{64}/, label);
    }
    assert.deepEqual(calls(s.trap), [], label);
  }
});

test('a bad LINUX_CHECK_DOCKER is refused with nothing called', () => {
  const s = setup();
  for (const bad of ['relative/docker', '/nonexistent/docker', s.dir]) {
    const r = run({ LINUX_CHECK_DOCKER: bad }, s);
    assert.equal(r.status, 2, bad);
    assert.equal(r.stderr, 'linux-check: LINUX_CHECK_DOCKER must be an absolute path to an executable\n', bad);
  }
  const plain = join(s.dir, 'not-executable');
  writeFileSync(plain, RECORD);
  const r = run({ LINUX_CHECK_DOCKER: plain }, s);
  assert.equal(r.status, 2);
  assert.deepEqual(calls(s.stub), []);
  assert.deepEqual(calls(s.trap), []);
  assert.deepEqual(calls(plain), []);
});

test('an argument is a usage error', () => {
  const s = setup();
  const r = spawnSync('/bin/bash', [SCRIPT, 'extra'], {
    env: { PATH: `${s.trapDir}:/usr/bin:/bin`, LINUX_CHECK_DOCKER: s.stub },
    encoding: 'utf8',
  });
  assert.equal(r.status, 2);
  assert.equal(r.stderr, 'linux-check: usage: bash scripts/linux-check.sh\n');
  assert.deepEqual(calls(s.stub), []);
});
