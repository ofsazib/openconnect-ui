// Task 034 AC 9: scripts/bump-version.sh X.Y.Z on a fixture workspace in a temp dir (semver checked,
// strictly increasing, Cargo.toml [workspace.package] version and Cargo.lock through cargo).
// Also scripts/lib/semver.mjs (the one version grammar of the release scripts).
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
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
exclude = ["crates/it"]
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

// Task 049: crates/it is its own workspace (as the repo's make it client) with a path dependency on
// the root member m; its Cargo.lock lists m at the root's version.
const IT_TOML = `[workspace]

[package]
name = "it"
version = "0.1.0"
edition = "2024"

[dependencies]
m = { path = "../m" }
`;

function fixture(rootToml = ROOT_TOML, itToml = IT_TOML) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-bump-'));
  writeFileSync(join(dir, 'Cargo.toml'), rootToml);
  mkdirSync(join(dir, 'crates/m/src'), { recursive: true });
  writeFileSync(join(dir, 'crates/m/Cargo.toml'), MEMBER_TOML);
  writeFileSync(join(dir, 'crates/m/src/lib.rs'), '');
  const r = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: dir, encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  mkdirSync(join(dir, 'crates/it/src'), { recursive: true });
  writeFileSync(join(dir, 'crates/it/Cargo.toml'), itToml);
  writeFileSync(join(dir, 'crates/it/src/lib.rs'), '');
  const i = spawnSync('cargo', ['generate-lockfile', '--offline'], { cwd: join(dir, 'crates/it'), encoding: 'utf8' });
  assert.equal(i.status, 0, i.stderr);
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
    itLock: existsSync(join(dir, 'crates/it/Cargo.lock')) ? readFileSync(join(dir, 'crates/it/Cargo.lock'), 'utf8') : null,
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

// Task 049 (AC 5): the bump also updates crates/it/Cargo.lock; `cargo metadata --locked` (a full
// resolve, which reads the lock) then passes in both workspaces.
/** `cargo metadata --locked --offline` in `cwd` (full resolve): its exit status and stderr. */
function lockedMetadata(cwd) {
  const r = spawnSync('cargo', ['metadata', '--format-version', '1', '--locked', '--offline'], { cwd, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 });
  return { code: r.status, err: r.stderr, out: r.stdout };
}
/** m's version in crates/it's resolve. */
const itM = (dir) => JSON.parse(lockedMetadata(join(dir, 'crates/it')).out).packages.find((p) => p.name === 'm').version;
const IT_M = (v) => new RegExp(`\\[\\[package\\]\\]\\nname = "m"\\nversion = "${v.replaceAll('.', '\\.')}"\\n`);

test('AC 5: bump 0.1.0 → 0.1.1 also updates crates/it/Cargo.lock; --locked passes in both workspaces', () => {
  const dir = fixture();
  try {
    assert.match(files(dir).itLock, IT_M('0.1.0'));
    const r = bump(dir, ['0.1.1']);
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'bump-version: 0.1.0 -> 0.1.1\n');
    assert.match(files(dir).itLock, IT_M('0.1.1'));
    assert.equal(lockedMetadata(dir).code, 0, lockedMetadata(dir).err);
    const it = lockedMetadata(join(dir, 'crates/it'));
    assert.equal(it.code, 0, it.err);
    assert.equal(itM(dir), '0.1.1');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('AC 5: a crates/it lock already behind (m at 0.0.9) is brought to the new version', () => {
  const dir = fixture();
  try {
    const p = join(dir, 'crates/it/Cargo.lock');
    writeFileSync(p, readFileSync(p, 'utf8').replace(IT_M('0.1.0'), '[[package]]\nname = "m"\nversion = "0.0.9"\n'));
    assert.notEqual(lockedMetadata(join(dir, 'crates/it')).code, 0, 'the planted lock is stale');
    const r = bump(dir, ['0.1.1']);
    assert.equal(r.code, 0, r.err);
    assert.match(files(dir).itLock, IT_M('0.1.1'));
    assert.equal(lockedMetadata(join(dir, 'crates/it')).code, 0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('AC 5: crates/it requiring m =0.1.0 → exit 1; Cargo.toml and both Cargo.lock files restored byte-equal', () => {
  const dir = fixture(ROOT_TOML, IT_TOML.replace('m = { path = "../m" }', 'm = { path = "../m", version = "=0.1.0" }'));
  try {
    const before = files(dir);
    const r = bump(dir, ['0.1.1']);
    assert.equal(r.code, 1, r.err);
    assert.ok(r.err.includes('bump-version: cargo failed in crates/it:'), r.err);
    assert.ok(r.err.includes('Cargo.toml and the Cargo.lock files restored'), r.err);
    assert.equal(r.out, '');
    assert.deepEqual(files(dir), before);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

for (const missing of ['Cargo.lock', 'Cargo.toml']) {
  test(`AC 5: crates/it/${missing} missing → exit 1 before any change`, () => {
    const dir = fixture();
    try {
      rmSync(join(dir, 'crates/it', missing));
      const before = { root: readFileSync(join(dir, 'Cargo.toml'), 'utf8'), lock: readFileSync(join(dir, 'Cargo.lock'), 'utf8') };
      const r = bump(dir, ['0.1.1']);
      assert.equal(r.code, 1, r.err);
      assert.equal(r.err, `bump-version: crates/it/${missing} is missing or not a regular file\n`);
      assert.deepEqual({ root: readFileSync(join(dir, 'Cargo.toml'), 'utf8'), lock: readFileSync(join(dir, 'Cargo.lock'), 'utf8') }, before);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
}

// Task 049: the real workspaces (Cargo.toml, Cargo.lock and crates/ of HEAD, from git archive):
// a full `cargo metadata` of them is several MB, above execFileSync's default 1 MiB buffer (the
// first run of the AC 5 change failed with ENOBUFS). Skipped, naming why, only when this host's
// cargo cache cannot resolve crates/it offline.
test('the real workspaces bump to the next patch; both locks hold it; --locked passes in both', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-bump-real-'));
  try {
    const arch = spawnSync('bash', ['-c', 'git -C "$1" archive HEAD Cargo.toml Cargo.lock crates | tar -x -C "$2"', 'x', ROOT, dir], { encoding: 'utf8' });
    assert.equal(arch.status, 0, arch.stderr);
    if (lockedMetadata(join(dir, 'crates/it')).code !== 0) return t.skip('crates/it does not resolve offline on this host (cargo cache)');
    const meta = JSON.parse(lockedMetadata(dir).out);
    const ids = new Set(meta.workspace_members);
    const cur = parseVersion(meta.packages.find((p) => ids.has(p.id)).version);
    const next = `${cur.major}.${cur.minor}.${cur.patch + 1}`;
    const r = bump(dir, [next]);
    assert.equal(r.code, 0, r.err);
    assert.equal(lockedMetadata(dir).code, 0);
    assert.equal(lockedMetadata(join(dir, 'crates/it')).code, 0);
    const itPkgs = JSON.parse(lockedMetadata(join(dir, 'crates/it')).out).packages;
    for (const name of ['agent', 'ocui-core']) assert.equal(itPkgs.find((p) => p.name === name).version, next, name);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
