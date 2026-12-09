// Task 034 AC 5, §13 (not on main) and G1 / G7: scripts/release/tag-check.mjs on temp git repos
// holding a fixture workspace at version 1.2.3, with branches `main` and `side`.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const TAG_CHECK = join(ROOT, 'scripts/release/tag-check.mjs');
const GIT_ENV = {
  ...process.env,
  GIT_AUTHOR_NAME: 't',
  GIT_AUTHOR_EMAIL: 't@example.invalid',
  GIT_COMMITTER_NAME: 't',
  GIT_COMMITTER_EMAIL: 't@example.invalid',
  GIT_CONFIG_GLOBAL: '/dev/null',
  GIT_CONFIG_NOSYSTEM: '1',
};

function git(dir, ...args) {
  const r = spawnSync('git', args, { cwd: dir, encoding: 'utf8', env: GIT_ENV });
  assert.equal(r.status, 0, `git ${args.join(' ')}: ${r.stderr}`);
  return r.stdout.trim();
}

/** A repo: main has the workspace at 1.2.3 (tag v1.2.3); side has one more commit. */
function repo(version = '1.2.3') {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-tag-'));
  git(dir, 'init', '-q', '-b', 'main');
  writeFileSync(
    join(dir, 'Cargo.toml'),
    `[workspace]\nmembers = ["m"]\nresolver = "3"\n\n[workspace.package]\nversion = "${version}"\nedition = "2024"\n`,
  );
  mkdirSync(join(dir, 'm/src'), { recursive: true });
  writeFileSync(join(dir, 'm/Cargo.toml'), '[package]\nname = "m"\nversion.workspace = true\nedition.workspace = true\n');
  writeFileSync(join(dir, 'm/src/lib.rs'), '');
  git(dir, 'add', '.');
  git(dir, 'commit', '-q', '-m', 'one');
  git(dir, 'checkout', '-q', '-b', 'side');
  writeFileSync(join(dir, 'side.txt'), 'x\n');
  git(dir, 'add', '.');
  git(dir, 'commit', '-q', '-m', 'side');
  git(dir, 'checkout', '-q', 'main');
  return dir;
}

function check(dir, args) {
  const r = spawnSync('node', [TAG_CHECK, ...args], { cwd: dir, encoding: 'utf8', env: GIT_ENV });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

function withRepo(f, version) {
  const dir = repo(version);
  try {
    f(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('v1.2.3 on main, version 1.2.3 → exit 0, version=1.2.3', () =>
  withRepo((dir) => {
    git(dir, 'tag', 'v1.2.3', 'main');
    const r = check(dir, ['--ref', 'refs/tags/v1.2.3', '--main', 'main']);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'version=1.2.3\n');
    assert.equal(r.err, '');
  }));

test('an annotated tag on main passes (its commit is resolved)', () =>
  withRepo((dir) => {
    git(dir, 'tag', '-a', '-m', 'rel', 'v1.2.3', 'main');
    const r = check(dir, ['--ref', 'refs/tags/v1.2.3', '--main', 'main']);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'version=1.2.3\n');
  }));

// [tag name, where, exit, stderr]: nothing printed on stdout.
const REFUSED = [
  ['1.2.3', 'main', 1, "tag-check: '1.2.3' is not a release tag v<X.Y.Z>"],
  ['v1.2', 'main', 1, "tag-check: 'v1.2' is not a release tag v<X.Y.Z>"],
  ['v1.2.3-rc1', 'main', 1, "tag-check: 'v1.2.3-rc1' is not a release tag v<X.Y.Z>"],
  ['v01.2.3', 'main', 1, "tag-check: 'v01.2.3' is not a release tag v<X.Y.Z>"],
  ['v1.2.3+b', 'main', 1, "tag-check: 'v1.2.3+b' is not a release tag v<X.Y.Z>"],
  ['V1.2.3', 'main', 1, "tag-check: 'V1.2.3' is not a release tag v<X.Y.Z>"],
  ['v1.2.4', 'main', 1, 'tag-check: tag v1.2.4 does not match the workspace version 1.2.3'],
  ['v1.2.3', 'side', 1, 'is not on main'],
];

for (const [name, where, code, errPart] of REFUSED) {
  test(`tag ${name} on ${where} → exit ${code}`, () =>
    withRepo((dir) => {
      git(dir, 'checkout', '-q', where);
      git(dir, 'tag', name, where);
      const r = check(dir, ['--ref', `refs/tags/${name}`, '--main', 'main']);
      assert.equal(r.code, code, r.err);
      assert.ok(r.err.includes(errPart), r.err);
      assert.equal(r.out, '');
    }));
}

test('an annotated tag on side → exit 1, not on main', () =>
  withRepo((dir) => {
    git(dir, 'checkout', '-q', 'side');
    git(dir, 'tag', '-a', '-m', 'rel', 'v1.2.3', 'side');
    const sha = git(dir, 'rev-parse', 'side');
    const r = check(dir, ['--ref', 'refs/tags/v1.2.3', '--main', 'main']);
    assert.equal(r.code, 1);
    assert.equal(r.err, `tag-check: commit ${sha} is not on main\n`);
  }));

test('a checkout that is not the tag commit → exit 1', () =>
  withRepo((dir) => {
    git(dir, 'tag', 'v1.2.3', 'main');
    git(dir, 'checkout', '-q', 'side');
    const r = check(dir, ['--ref', 'refs/tags/v1.2.3', '--main', 'main']);
    assert.equal(r.code, 1);
    assert.ok(r.err.includes("tag-check: HEAD is not the tag's commit"), r.err);
  }));

test('a workspace whose members disagree on the version → exit 1', () =>
  withRepo((dir) => {
    writeFileSync(join(dir, 'm/Cargo.toml'), '[package]\nname = "m"\nversion = "1.2.3"\nedition = "2024"\n');
    mkdirSync(join(dir, 'n/src'), { recursive: true });
    writeFileSync(join(dir, 'n/Cargo.toml'), '[package]\nname = "n"\nversion = "1.2.4"\nedition = "2024"\n');
    writeFileSync(join(dir, 'n/src/lib.rs'), '');
    writeFileSync(
      join(dir, 'Cargo.toml'),
      '[workspace]\nmembers = ["m", "n"]\nresolver = "3"\n',
    );
    git(dir, 'add', '.');
    git(dir, 'commit', '-q', '-m', 'two');
    git(dir, 'tag', 'v1.2.3', 'main');
    const r = check(dir, ['--ref', 'refs/tags/v1.2.3', '--main', 'main']);
    assert.equal(r.code, 1);
    assert.ok(r.err.includes('tag-check: the workspace members have more than one version: 1.2.3, 1.2.4'), r.err);
  }));

// Usage refusals: exit 2.
const USAGE = [
  [['--ref', 'refs/heads/main', '--main', 'main'], "tag-check: --ref 'refs/heads/main' is not a tag ref"],
  [['--main', 'main'], 'usage:'],
  [['--ref', 'refs/tags/v1.2.3'], 'usage:'],
  [['--ref', 'refs/tags/v1.2.3', '--main', 'main', '--extra', 'x'], 'usage:'],
  [['--ref', 'refs/tags/v1.2.3', '--ref', 'refs/tags/v1.2.3', '--main', 'main'], 'usage:'],
  [['newest'], 'usage:'],
  [['newest', '--ref', 'v1.2.3'], "tag-check: --ref 'v1.2.3' is not a tag ref"],
];
for (const [args, errPart] of USAGE) {
  test(`usage ${JSON.stringify(args)} → exit 2`, () =>
    withRepo((dir) => {
      const r = check(dir, args);
      assert.equal(r.code, 2, r.err);
      assert.ok(r.err.includes(errPart), r.err);
      assert.equal(r.out, '');
    }));
}

// G7: the tap never moves to an older version.
test('newest: the newest tag passes, an older one is refused, non-release tags ignored', () =>
  withRepo((dir) => {
    for (const t of ['v0.2.0', 'v0.1.9', 'vbad', 'v0.10.0-rc1', 'x1.0.0']) git(dir, 'tag', t, 'main');
    let r = check(dir, ['newest', '--ref', 'refs/tags/v0.2.0']);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'newest: v0.2.0\n');
    r = check(dir, ['newest', '--ref', 'refs/tags/v0.1.9']);
    assert.equal(r.code, 1);
    assert.equal(r.err, 'tag-check: v0.1.9 is older than v0.2.0: the cask is not changed\n');
    r = check(dir, ['newest', '--ref', 'refs/tags/vbad']);
    assert.equal(r.code, 1);
    assert.ok(r.err.includes("'vbad' is not a release tag"), r.err);
  }));

test('newest: v0.10.0 is newer than v0.9.0 (numeric, not text, order)', () =>
  withRepo((dir) => {
    for (const t of ['v0.9.0', 'v0.10.0']) git(dir, 'tag', t, 'main');
    assert.equal(check(dir, ['newest', '--ref', 'refs/tags/v0.10.0']).code, 0);
    assert.equal(check(dir, ['newest', '--ref', 'refs/tags/v0.9.0']).code, 1);
  }));

// Task 034.04 (D2): `verify --event <push|workflow_dispatch>`. push runs the tag check above;
// workflow_dispatch (the dry run) only the workspace version; any other event exits 2.
const verify = (dir, event, ref) => check(dir, ['verify', '--event', event, '--ref', ref, '--main', 'main']);

test('verify --event push: the tag check (pass on main, refused off main)', () =>
  withRepo((dir) => {
    git(dir, 'tag', 'v1.2.3', 'main');
    let r = verify(dir, 'push', 'refs/tags/v1.2.3');
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'version=1.2.3\n');
    git(dir, 'checkout', '-q', 'side');
    git(dir, 'tag', 'v1.2.4', 'side');
    r = verify(dir, 'push', 'refs/tags/v1.2.4');
    assert.equal(r.code, 1);
    assert.equal(r.out, '');
    assert.ok(r.err.includes('tag-check: tag v1.2.4 does not match the workspace version 1.2.3'), r.err);
  }));

// Task 034.05 (T1): a push of main is the main cache run (version only, as the dry run); a push of
// any other branch ref exits 2 naming it.
test('T1: verify --event push --ref refs/heads/main → the workspace version only', () =>
  withRepo((dir) => {
    for (const where of ['main', 'side']) {
      git(dir, 'checkout', '-q', where);
      const r = verify(dir, 'push', 'refs/heads/main');
      assert.equal(r.code, 0, r.err);
      assert.equal(r.out, 'version=1.2.3\n');
      assert.equal(r.err, '');
    }
  }));

for (const ref of ['refs/heads/dev', 'refs/heads/mainx', 'refs/heads/main/x', 'refs/heads/task/034.05-x', 'refs/pull/1/merge', 'main', 'ocui-q9']) {
  test(`T1: verify --event push --ref ${ref} → exit 2 naming it`, () =>
    withRepo((dir) => {
      const r = verify(dir, 'push', ref);
      assert.equal(r.code, 2, r.err);
      assert.equal(r.out, '');
      assert.equal(r.err, `tag-check: a push of ${ref} is not a v* tag or main\n`);
    }));
}

test('T1: a push of main with a workspace version that is not X.Y.Z → exit 1', () =>
  withRepo((dir) => {
    const r = verify(dir, 'push', 'refs/heads/main');
    assert.equal(r.code, 1);
    assert.equal(r.err, "tag-check: the workspace version '1.2.3-rc1' is not X.Y.Z\n");
  }, '1.2.3-rc1'));

test('verify --event workflow_dispatch: version only, on a branch, off main, and equal to an existing release', () =>
  withRepo((dir) => {
    git(dir, 'tag', 'v1.2.3', 'main');
    for (const [where, ref] of [
      ['main', 'refs/heads/main'],
      ['side', 'refs/heads/side'],
      ['side', 'refs/heads/task/034.04-x'],
      ['main', 'refs/tags/v1.2.3'],
      ['side', 'refs/tags/v9.9.9'],
    ]) {
      git(dir, 'checkout', '-q', where);
      const r = verify(dir, 'workflow_dispatch', ref);
      assert.equal(r.code, 0, `${ref}: ${r.err}`);
      assert.equal(r.out, 'version=1.2.3\n');
      assert.equal(r.err, '');
    }
  }));

test('verify --event workflow_dispatch: members disagreeing on the version → exit 1', () =>
  withRepo((dir) => {
    writeFileSync(join(dir, 'm/Cargo.toml'), '[package]\nname = "m"\nversion = "1.2.3"\nedition = "2024"\n');
    mkdirSync(join(dir, 'n/src'), { recursive: true });
    writeFileSync(join(dir, 'n/Cargo.toml'), '[package]\nname = "n"\nversion = "1.2.4"\nedition = "2024"\n');
    writeFileSync(join(dir, 'n/src/lib.rs'), '');
    writeFileSync(join(dir, 'Cargo.toml'), '[workspace]\nmembers = ["m", "n"]\nresolver = "3"\n');
    const r = verify(dir, 'workflow_dispatch', 'refs/heads/dev');
    assert.equal(r.code, 1);
    assert.equal(r.out, '');
    assert.equal(r.err, 'tag-check: the workspace members have more than one version: 1.2.3, 1.2.4\n');
  }));

test('verify --event workflow_dispatch: a workspace version that is not X.Y.Z → exit 1', () =>
  withRepo((dir) => {
    const r = verify(dir, 'workflow_dispatch', 'refs/heads/dev');
    assert.equal(r.code, 1);
    assert.equal(r.err, "tag-check: the workspace version '1.2.3-rc1' is not X.Y.Z\n");
  }, '1.2.3-rc1'));

// The event list is closed: every other event (test-defined included) → exit 2, nothing printed.
for (const event of ['pull_request', 'pull_request_target', '', 'PUSH', 'SCHEDULE', 'ocui-test-event']) {
  test(`verify --event '${event}' → exit 2`, () =>
    withRepo((dir) => {
      git(dir, 'tag', 'v1.2.3', 'main');
      const r = verify(dir, event, 'refs/tags/v1.2.3');
      assert.equal(r.code, 2, r.err);
      assert.equal(r.out, '');
      assert.equal(r.err, `tag-check: --event '${event}' is not push, schedule or workflow_dispatch\n`);
    }));
}

for (const args of [
  ['verify'],
  ['verify', '--event', 'push', '--ref', 'refs/tags/v1.2.3'],
  ['verify', '--event', 'workflow_dispatch', '--main', 'main'],
  ['verify', '--event', 'push', '--ref', 'refs/tags/v1.2.3', '--main', 'main', '--x', 'y'],
  ['verify', '--event', 'workflow_dispatch', '--ref', '', '--main', 'main'],
]) {
  test(`verify usage ${JSON.stringify(args)} → exit 2`, () =>
    withRepo((dir) => {
      const r = check(dir, args);
      assert.equal(r.code, 2, r.err);
      assert.equal(r.out, '');
    }));
}

// Task 049 (G5): a scheduled run (the keep-warm run, GitHub runs schedules on main only) passes
// verify only on refs/heads/main, with the workspace version check of the main run.
test('G5: verify --event schedule --ref refs/heads/main → the workspace version only', () =>
  withRepo((dir) => {
    for (const where of ['main', 'side']) {
      git(dir, 'checkout', '-q', where);
      const r = verify(dir, 'schedule', 'refs/heads/main');
      assert.equal(r.code, 0, r.err);
      assert.equal(r.out, 'version=1.2.3\n');
      assert.equal(r.err, '');
    }
  }));

for (const ref of ['refs/heads/dev', 'refs/heads/task/049-x', 'refs/tags/v1.2.3', 'refs/heads/mainx', 'refs/pull/1/merge', 'main', 'ocui-q9', '']) {
  test(`G5: verify --event schedule --ref ${JSON.stringify(ref)} → exit 2 naming it`, () =>
    withRepo((dir) => {
      git(dir, 'tag', 'v1.2.3', 'main');
      const r = verify(dir, 'schedule', ref);
      assert.equal(r.code, 2, r.err);
      assert.equal(r.out, '');
      assert.equal(r.err, `tag-check: a scheduled run of ${ref} is not main\n`);
    }));
}

test('G5: a scheduled run with a workspace version that is not X.Y.Z → exit 1', () =>
  withRepo((dir) => {
    const r = verify(dir, 'schedule', 'refs/heads/main');
    assert.equal(r.code, 1);
    assert.equal(r.err, "tag-check: the workspace version '1.2.3-rc1' is not X.Y.Z\n");
  }, '1.2.3-rc1'));
