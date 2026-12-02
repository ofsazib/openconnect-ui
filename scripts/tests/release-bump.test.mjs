// Task 034 AC 9: scripts/bump-version.sh X.Y.Z on a fixture workspace in a temp dir (semver checked,
// strictly increasing, Cargo.toml [workspace.package] version and Cargo.lock through cargo).
// Also scripts/lib/semver.mjs (the one version grammar of the release scripts).
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { compare, parseVersion } from '../lib/semver.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const BUMP = join(ROOT, 'scripts/bump-version.sh');

const SEMVER_CASES = [
  ['0.1.0', [0, 1, 0]],
  ['1.2.3', [1, 2, 3]],
  ['999999999.0.0', [999999999, 0, 0]],
  ['1000000000.0.0', null],
  ['1.2', null],
  ['v1.2.3', null],
  ['1.2.3-x', null],
  ['1.2.3+b', null],
  ['01.2.3', null],
  ['1.02.3', null],
  ['1.2.3 ', null],
  [' 1.2.3', null],
  ['1.2.3\n', null],
  ['', null],
  ['1..3', null],
  ['-1.2.3', null],
];

for (const [text, want] of SEMVER_CASES) {
  test(`parseVersion(${JSON.stringify(text)})`, () => {
    const got = parseVersion(text);
    if (want === null) assert.equal(got, null);
    else assert.deepEqual([got.major, got.minor, got.patch], want);
  });
}

test('parseVersion refuses a non-string', () => {
  for (const v of [undefined, null, 1, ['1.2.3'], { major: 1 }]) assert.equal(parseVersion(v), null);
});

test('compare orders by major, minor, patch numerically', () => {
  const v = (s) => parseVersion(s);
  assert.equal(compare(v('0.1.1'), v('0.1.0')), 1);
  assert.equal(compare(v('0.1.0'), v('0.1.0')), 0);
  assert.equal(compare(v('0.0.9'), v('0.1.0')), -1);
  assert.equal(compare(v('0.10.0'), v('0.9.9')), 1);
  assert.equal(compare(v('2.0.0'), v('1.99.99')), 1);
  assert.equal(compare(v('1.2.10'), v('1.2.9')), 1);
});

const ROOT_TOML = `[workspace]
members = ["crates/m"]
resolver = "3"

[workspace.package]
version = "0.1.0"
edition = "2024"

[workspace.dependencies]
`;
const MEMBER_TOML = `[package]
name = "m"
version.workspace = true
edition.workspace = true
`;

function fixture(rootToml = ROOT_TOML) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-bump-'));
  writeFileSync(join(dir, 'Cargo.toml'), rootToml);
  mkdirSync(join(dir, 'crates/m/src'), { recursive: true });
  writeFileSync(join(dir, 'crates/m/Cargo.toml'), MEMBER_TOML);
  writeFileSync(join(dir, 'crates/m/src/lib.rs'), '');
  const r = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: dir, encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  return dir;
}

function bump(dir, args) {
  const r = spawnSync('bash', [BUMP, ...args], { cwd: dir, encoding: 'utf8' });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

function files(dir) {
  return {
    root: readFileSync(join(dir, 'Cargo.toml'), 'utf8'),
    member: readFileSync(join(dir, 'crates/m/Cargo.toml'), 'utf8'),
    lock: readFileSync(join(dir, 'Cargo.lock'), 'utf8'),
  };
}

function memberVersion(dir) {
  const r = spawnSync('cargo', ['metadata', '--no-deps', '--format-version', '1', '--offline'], {
    cwd: dir,
    encoding: 'utf8',
  });
  assert.equal(r.status, 0, r.stderr);
  return JSON.parse(r.stdout).packages.find((p) => p.name === 'm').version;
}

test('bump 0.1.0 → 0.1.1 updates Cargo.toml and Cargo.lock only', () => {
  const dir = fixture();
  try {
    const before = files(dir);
    const r = bump(dir, ['0.1.1']);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'bump-version: 0.1.0 -> 0.1.1\n');
    const after = files(dir);
    assert.equal(after.root, before.root.replace('version = "0.1.0"', 'version = "0.1.1"'));
    assert.equal(after.member, before.member);
    assert.match(after.lock, /\[\[package\]\]\nname = "m"\nversion = "0\.1\.1"\n/);
    assert.equal(memberVersion(dir), '0.1.1');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('bump works from a member directory (the workspace is found by cargo)', () => {
  const dir = fixture();
  try {
    const r = spawnSync('bash', [BUMP, '0.2.0'], { cwd: join(dir, 'crates/m'), encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    assert.equal(memberVersion(dir), '0.2.0');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// [args, exit, stderr fragment]: each leaves every file byte-unchanged.
const REFUSED = [
  [['1.2'], 2, "bump-version: '1.2' is not a version X.Y.Z"],
  [['v1.2.3'], 2, "bump-version: 'v1.2.3' is not a version X.Y.Z"],
  [['1.2.3-x'], 2, "bump-version: '1.2.3-x' is not a version X.Y.Z"],
  [['01.2.3'], 2, "bump-version: '01.2.3' is not a version X.Y.Z"],
  [[], 2, 'usage: scripts/bump-version.sh X.Y.Z'],
  [['0.1.1', '0.1.2'], 2, 'usage: scripts/bump-version.sh X.Y.Z'],
  [['0.1.0'], 1, 'bump-version: 0.1.0 is not greater than 0.1.0'],
  [['0.0.9'], 1, 'bump-version: 0.0.9 is not greater than 0.1.0'],
];

for (const [args, code, errPart] of REFUSED) {
  test(`bump ${JSON.stringify(args)} → exit ${code}, files unchanged`, () => {
    const dir = fixture();
    try {
      const before = files(dir);
      const r = bump(dir, args);
      assert.equal(r.code, code, r.err);
      assert.ok(r.err.includes(errPart), r.err);
      assert.equal(r.out, '');
      assert.deepEqual(files(dir), before);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
}

test('a [workspace.package] table with two version lines is refused, files unchanged', () => {
  // A construct defined here: a second `version =` line inside the table (a TOML error cargo
  // would also refuse, but the edit must not pick one).
  const toml = ROOT_TOML.replace('edition = "2024"', 'edition = "2024"\n# version = "0.1.0"\nversion = "0.1.0"');
  const dir = mkdtempSync(join(tmpdir(), 'ocui-bump-'));
  try {
    const good = fixture();
    // Copy the good fixture's lock, then plant the two-line manifest.
    writeFileSync(join(dir, 'Cargo.toml'), toml);
    mkdirSync(join(dir, 'crates/m/src'), { recursive: true });
    writeFileSync(join(dir, 'crates/m/Cargo.toml'), MEMBER_TOML);
    writeFileSync(join(dir, 'crates/m/src/lib.rs'), '');
    writeFileSync(join(dir, 'Cargo.lock'), readFileSync(join(good, 'Cargo.lock')));
    rmSync(good, { recursive: true, force: true });
    const before = files(dir);
    const r = bump(dir, ['0.1.1']);
    assert.notEqual(r.code, 0, r.err);
    assert.deepEqual(files(dir), before);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('a [workspace.package] table without a version line is refused (exit 1), files unchanged', () => {
  const toml = ROOT_TOML.replace('version = "0.1.0"\n', '').replace('[workspace.dependencies]', '[workspace.dependencies]\n');
  const dir = mkdtempSync(join(tmpdir(), 'ocui-bump-'));
  try {
    writeFileSync(join(dir, 'Cargo.toml'), toml);
    mkdirSync(join(dir, 'crates/m/src'), { recursive: true });
    writeFileSync(
      join(dir, 'crates/m/Cargo.toml'),
      MEMBER_TOML.replace('version.workspace = true', 'version = "0.1.0"'),
    );
    writeFileSync(join(dir, 'crates/m/src/lib.rs'), '');
    assert.equal(spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: dir }).status, 0);
    const before = files(dir);
    const r = bump(dir, ['0.1.1']);
    assert.equal(r.code, 1, r.err);
    assert.ok(r.err.includes('bump-version: [workspace.package] must hold exactly one version line (found 0)'), r.err);
    assert.deepEqual(files(dir), before);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
