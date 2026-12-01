// Task 034 §8 (idempotent cask commit, push conflict), §13 concurrency (two truly overlapping
// pushes) and the first release (no Casks/ in the tap yet): scripts/release/tap-push.sh against a
// bare repo standing in for ofsazib/homebrew-tap, whose `main` holds only README.md.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const TAP_PUSH = join(ROOT, 'scripts/release/tap-push.sh');
const ENV = {
  ...process.env,
  GIT_CONFIG_GLOBAL: '/dev/null',
  GIT_CONFIG_NOSYSTEM: '1',
  GIT_AUTHOR_NAME: 't',
  GIT_AUTHOR_EMAIL: 't@example.invalid',
  GIT_COMMITTER_NAME: 't',
  GIT_COMMITTER_EMAIL: 't@example.invalid',
};

function git(cwd, ...args) {
  const r = spawnSync('git', args, { cwd, encoding: 'utf8', env: ENV });
  assert.equal(r.status, 0, `git ${args.join(' ')}: ${r.stderr}`);
  return r.stdout.trim();
}

/** A bare "tap" whose main holds README.md, a checkout of it (the job's `tap/`), a cask file. */
function setup() {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-tap-'));
  const bare = join(dir, 'tap.git');
  git(dir, 'init', '-q', '--bare', '-b', 'main', bare);
  const seed = join(dir, 'seed');
  git(dir, 'clone', '-q', bare, seed);
  writeFileSync(join(seed, 'README.md'), '# tap\n');
  git(seed, 'add', '.');
  git(seed, 'commit', '-q', '-m', 'readme');
  git(seed, 'push', '-q', 'origin', 'HEAD:main');
  const work = join(dir, 'work');
  git(dir, 'clone', '-q', bare, work);
  const cask = join(dir, 'openconnect-ui.rb');
  writeFileSync(cask, 'cask "openconnect-ui" do\n  version "1.2.3"\nend\n');
  return { dir, bare, seed, work, cask };
}

function tapPush(s, version = '1.2.3', extraEnv = {}) {
  const r = spawnSync('bash', [TAP_PUSH, s.work, s.cask, version], { encoding: 'utf8', env: { ...ENV, ...extraEnv } });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

const remoteMain = (s) => git(s.bare, 'rev-parse', 'main');
const remoteLog = (s) => git(s.bare, 'log', '--format=%s', 'main').split('\n');
const remoteFile = (s, path) => git(s.bare, 'show', `main:${path}`);

function within(f) {
  const s = setup();
  return Promise.resolve(f(s)).finally(() => rmSync(s.dir, { recursive: true, force: true }));
}

/** A commit pushed to the remote from the seed clone (another writer). */
function otherWriter(s, path, text, subject) {
  git(s.seed, 'pull', '-q', '--rebase', 'origin', 'main');
  mkdirSync(dirname(join(s.seed, path)), { recursive: true });
  writeFileSync(join(s.seed, path), text);
  git(s.seed, 'add', '.');
  git(s.seed, 'commit', '-q', '-m', subject);
  git(s.seed, 'push', '-q', 'origin', 'HEAD:main');
}

test('first release: creates Casks/openconnect-ui.rb in one commit and pushes it', () =>
  within((s) => {
    assert.equal(existsSync(join(s.work, 'Casks')), false);
    const r = tapPush(s);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'tap-push: pushed openconnect-ui 1.2.3\n');
    assert.deepEqual(remoteLog(s), ['openconnect-ui 1.2.3', 'readme']);
    assert.equal(remoteFile(s, 'Casks/openconnect-ui.rb'), readFileSync(s.cask, 'utf8').trim());
    assert.equal(remoteFile(s, 'README.md'), '# tap');
  }));

test('a second identical run is a no-op: unchanged, exit 0, remote untouched', () =>
  within((s) => {
    assert.equal(tapPush(s).code, 0);
    const before = remoteMain(s);
    const r = tapPush(s);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'tap-push: unchanged openconnect-ui 1.2.3\n');
    assert.equal(remoteMain(s), before);
  }));

test('remote moved (another file) → one rebase, push ok, both commits, linear', () =>
  within((s) => {
    otherWriter(s, 'README.md', '# tap 2\n', 'readme 2');
    const r = tapPush(s);
    assert.equal(r.code, 0, r.err);
    assert.deepEqual(remoteLog(s), ['openconnect-ui 1.2.3', 'readme 2', 'readme']);
    assert.equal(git(s.bare, 'rev-list', '--merges', '--count', 'main'), '0');
    assert.ok(r.err.includes('tap-push: push rejected; rebasing once'), r.err);
  }));

test('a server that always rejects → exactly 2 push attempts, exit 1', () =>
  within((s) => {
    const counter = join(s.dir, 'attempts');
    const hook = join(s.bare, 'hooks/pre-receive');
    writeFileSync(hook, `#!/bin/sh\necho x >> '${counter}'\necho 'rejected by policy' >&2\nexit 1\n`);
    chmodSync(hook, 0o755);
    const before = remoteMain(s);
    const r = tapPush(s);
    assert.equal(r.code, 1);
    assert.equal(readFileSync(counter, 'utf8'), 'x\nx\n');
    assert.ok(r.err.includes('tap-push: push failed after one rebase'), r.err);
    assert.equal(remoteMain(s), before);
  }));

test('upstream changed the cask differently → rebase conflict, abort, exit 1, remote unchanged', () =>
  within((s) => {
    otherWriter(s, 'Casks/openconnect-ui.rb', 'cask "openconnect-ui" do\n  version "9.9.9"\nend\n', 'hand edit');
    const before = remoteMain(s);
    const r = tapPush(s);
    assert.equal(r.code, 1);
    assert.ok(r.err.includes('tap-push: rebase failed; aborted'), r.err);
    assert.equal(remoteMain(s), before);
    assert.equal(existsSync(join(s.work, '.git/rebase-merge')) || existsSync(join(s.work, '.git/rebase-apply')), false);
  }));

test('overlapping pushes: A held in pre-receive while B lands → A rebases once and lands', () =>
  within(async (s) => {
    const hold = join(s.dir, 'hold');
    const hook = join(s.bare, 'hooks/pre-receive');
    // Only a push started with OCUI_HOLD set (run A) waits; it signals that it is waiting, then
    // blocks until the test writes the marker. B has no OCUI_HOLD and passes at once.
    writeFileSync(
      hook,
      '#!/bin/sh\nif [ -n "$OCUI_HOLD" ] && [ ! -f "$OCUI_HOLD" ]; then\n  : > "$OCUI_HOLD.waiting"\n  while [ ! -f "$OCUI_HOLD" ]; do sleep 0.05; done\nfi\nexit 0\n',
    );
    chmodSync(hook, 0o755);
    const a = spawn('bash', [TAP_PUSH, s.work, s.cask, '1.2.3'], { env: { ...ENV, OCUI_HOLD: hold } });
    let aErr = '';
    a.stderr.on('data', (d) => (aErr += d));
    const aDone = new Promise((res) => a.on('exit', res));
    const deadline = Date.now() + 30000;
    while (!existsSync(`${hold}.waiting`)) {
      assert.ok(Date.now() < deadline, 'A never reached pre-receive');
      await new Promise((res) => setTimeout(res, 20));
    }
    // A is inside its push now. B lands first.
    otherWriter(s, 'README.md', '# tap B\n', 'writer B');
    writeFileSync(hold, '');
    const code = await aDone;
    assert.equal(code, 0, aErr);
    assert.ok(aErr.includes('tap-push: push rejected; rebasing once'), aErr);
    assert.deepEqual(remoteLog(s), ['openconnect-ui 1.2.3', 'writer B', 'readme']);
    assert.equal(git(s.bare, 'rev-list', '--merges', '--count', 'main'), '0');
  }));

test('usage refusals → exit 2, remote untouched', () =>
  within((s) => {
    const before = remoteMain(s);
    for (const args of [[], [s.work, s.cask], [s.work, s.cask, 'v1.2.3'], [s.work, join(s.dir, 'none.rb'), '1.2.3'], [join(s.dir, 'none'), s.cask, '1.2.3']]) {
      const r = spawnSync('bash', [TAP_PUSH, ...args], { encoding: 'utf8', env: ENV });
      assert.equal(r.status, 2, `${JSON.stringify(args)}: ${r.stderr}`);
    }
    assert.equal(remoteMain(s), before);
  }));
