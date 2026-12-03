// Task 034.04 (D4): one Rust target per CI build job. packaging/lib.sh release_triples (through
// packaging/release-triples.sh), `make bundle`'s cargo build and scripts/helper-imports.sh
// --no-build against a stub `cargo` first on PATH (records its argv; exits STUB_EXIT), and
// packaging/check-targets.sh on temp target trees.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const ARM = 'aarch64-apple-darwin';
const X86 = 'x86_64-apple-darwin';

/** process.env without make's own variables and RELEASE_ARCH, then `over` (undefined deletes). */
function envWith(over) {
  const env = { ...process.env };
  for (const k of ['MAKEFLAGS', 'MFLAGS', 'MAKELEVEL', 'RELEASE_ARCH']) delete env[k];
  for (const [k, v] of Object.entries(over)) {
    if (v === undefined) delete env[k];
    else env[k] = v;
  }
  return env;
}

/** Runs cmd in ROOT with a stub cargo first on PATH; returns exit, output and the cargo calls. */
function withStubCargo(cmd, args, over = {}, stubExit = 0) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-targets-'));
  try {
    mkdirSync(join(dir, 'bin'));
    writeFileSync(join(dir, 'bin', 'cargo'), `#!/bin/bash\nprintf '%s\\n' "$*" >> "${dir}/calls"\nexit ${stubExit}\n`);
    chmodSync(join(dir, 'bin', 'cargo'), 0o755);
    const r = spawnSync(cmd, args, { cwd: ROOT, encoding: 'utf8', env: envWith({ ...over, PATH: `${join(dir, 'bin')}:${process.env.PATH}` }) });
    const calls = existsSync(join(dir, 'calls')) ? readFileSync(join(dir, 'calls'), 'utf8').trim().split('\n') : [];
    return { code: r.status, out: r.stdout, err: r.stderr, calls };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const triples = (arch) => spawnSync('bash', ['packaging/release-triples.sh'], { cwd: ROOT, encoding: 'utf8', env: envWith({ RELEASE_ARCH: arch }) });

for (const [arch, out] of [
  [undefined, `${ARM} ${X86}\n`],
  ['', `${ARM} ${X86}\n`],
  ['arm64', `${ARM}\n`],
  ['x86_64', `${X86}\n`],
]) {
  test(`release_triples RELEASE_ARCH=${arch === undefined ? '(unset)' : `'${arch}'`} → ${out.trim()}`, () => {
    const r = triples(arch);
    assert.equal(r.status, 0, r.stderr);
    assert.equal(r.stdout, out);
  });
}

for (const arch of ['ppc', 'ARM64', 'universal', 'ocui-test-arch']) {
  test(`release_triples RELEASE_ARCH=${arch} → exit 2`, () => {
    const r = triples(arch);
    assert.equal(r.status, 2);
    assert.equal(r.stdout, '');
    assert.equal(r.stderr, `release_archs: RELEASE_ARCH=${arch} is not arm64 or x86_64\n`);
  });
}

// make bundle: the cargo build gets one --target per release triple; TOOLS=true skips the host
// tool check, the stub cargo exits 1 so nothing after the build runs.
for (const [arch, targets] of [
  ['arm64', [ARM]],
  ['x86_64', [X86]],
  [undefined, [ARM, X86]],
]) {
  test(`make bundle RELEASE_ARCH=${arch ?? '(unset)'} → cargo build ${targets.join(', ')}`, () => {
    const over = arch === undefined ? {} : { RELEASE_ARCH: arch };
    const r = withStubCargo('make', ['-s', 'bundle', 'TOOLS=true'], over, 1);
    assert.notEqual(r.code, 0);
    assert.deepEqual(r.calls, [`build --release --locked --workspace ${targets.map((t) => `--target ${t}`).join(' ')}`]);
  });
}

test('make bundle RELEASE_ARCH=ppc → stops before cargo', () => {
  const r = withStubCargo('make', ['-s', 'bundle', 'TOOLS=true'], { RELEASE_ARCH: 'ppc' });
  assert.notEqual(r.code, 0);
  assert.deepEqual(r.calls, []);
  assert.ok(r.err.includes('release_archs: RELEASE_ARCH=ppc is not arm64 or x86_64'), r.err);
});

// helper-imports.sh --no-build checks the slices of the release triples; the build form is unchanged.
for (const [arch, slices] of [
  ['arm64', [ARM]],
  ['x86_64', [X86]],
  [undefined, [ARM, X86]],
]) {
  test(`helper-imports.sh --no-build RELEASE_ARCH=${arch ?? '(unset)'} → checks ${slices.join(', ')}`, () => {
    const over = arch === undefined ? {} : { RELEASE_ARCH: arch };
    const r = withStubCargo('bash', ['scripts/helper-imports.sh', '--no-build'], over);
    assert.equal(r.code, 0, r.err);
    assert.deepEqual(r.calls, [`run --locked -q -p ocui-test-support --bin helper-imports -- ${slices.map((t) => `target/${t}/release/helper`).join(' ')}`]);
  });
}

test('helper-imports.sh (build form) builds and checks both slices whatever RELEASE_ARCH says', () => {
  const r = withStubCargo('bash', ['scripts/helper-imports.sh'], { RELEASE_ARCH: 'arm64' });
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(r.calls, [
    `build --release --locked -p helper --target ${ARM} --target ${X86}`,
    `run --locked -q -p ocui-test-support --bin helper-imports -- target/${ARM}/release/helper target/${X86}/release/helper`,
  ]);
});

test('helper-imports.sh --no-build RELEASE_ARCH=ppc → exit 2, no cargo call', () => {
  const r = withStubCargo('bash', ['scripts/helper-imports.sh', '--no-build'], { RELEASE_ARCH: 'ppc' });
  assert.equal(r.code, 2);
  assert.deepEqual(r.calls, []);
});

// check-targets.sh: [RELEASE_ARCH, dirs under target/, exit, stderr]
for (const [arch, dirs, code, err] of [
  ['arm64', [`${ARM}/release`], 0, ''],
  ['x86_64', [`${X86}/release`], 0, ''],
  ['arm64', [`${ARM}/release`, 'release', 'debug'], 0, ''],
  ['arm64', [`${ARM}/release`, `${X86}/release`], 1, `check-targets: target/${X86} exists: this job builds only ${ARM}\n`],
  ['x86_64', [`${X86}/release`, ARM], 1, `check-targets: target/${ARM} exists: this job builds only ${X86}\n`],
  ['arm64', [], 1, `check-targets: target/${ARM}/release is not a directory\n`],
  ['arm64', [ARM], 1, `check-targets: target/${ARM}/release is not a directory\n`],
  [undefined, [`${ARM}/release`], 2, 'check-targets: RELEASE_ARCH must be arm64 or x86_64\n'],
  ['', [`${ARM}/release`], 2, 'check-targets: RELEASE_ARCH must be arm64 or x86_64\n'],
  ['ocui-test-arch', [`${ARM}/release`], 2, 'check-targets: RELEASE_ARCH must be arm64 or x86_64\n'],
]) {
  test(`check-targets RELEASE_ARCH=${arch ?? '(unset)'} with [${dirs.join(', ')}] → exit ${code}`, () => {
    const dir = mkdtempSync(join(tmpdir(), 'ocui-check-targets-'));
    try {
      for (const d of dirs) mkdirSync(join(dir, 'target', d), { recursive: true });
      const r = spawnSync('bash', [join(ROOT, 'packaging/check-targets.sh')], { cwd: dir, encoding: 'utf8', env: envWith(arch === undefined ? {} : { RELEASE_ARCH: arch }) });
      assert.equal(r.status, code, r.stderr);
      assert.equal(r.stderr, err);
      assert.equal(r.stdout, code === 0 ? `check-targets: only ${arch === 'arm64' ? ARM : X86}\n` : '');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
}
