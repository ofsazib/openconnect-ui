// Task 049 (R3, G4, AC 2): scripts/ci-tools.mjs prints check.yml's tool list from tools.versions.
// The expected versions are read by bash `source`, the way scripts/check-tools.sh reads the file.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { dirname, join } from 'node:path';
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const CI_TOOLS = join(ROOT, 'scripts/ci-tools.mjs');

function run(args) {
  const r = spawnSync('node', [CI_TOOLS, ...args], { encoding: 'utf8' });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

/** The pins of tools.versions, as bash reads them. */
function pins(...keys) {
  const r = spawnSync('bash', ['-c', `source "$1"; for k in ${keys.join(' ')}; do echo "\${!k}"; done`, 'x', join(ROOT, 'tools.versions')], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  return r.stdout.trim().split('\n');
}

test('app prints cargo-nextest, cargo-llvm-cov, cargo-audit, cargo-deny at the tools.versions pins', () => {
  const [n, l, a, d] = pins('CARGO_NEXTEST_VERSION', 'CARGO_LLVM_COV_VERSION', 'CARGO_AUDIT_VERSION', 'CARGO_DENY_VERSION');
  const r = run(['app']);
  assert.equal(r.code, 0, r.err);
  assert.equal(r.out, `tools=cargo-nextest@${n},cargo-llvm-cov@${l},cargo-audit@${a},cargo-deny@${d}\n`);
  assert.equal(r.err, '');
});

test('coverage prints cargo-nextest and cargo-llvm-cov at the tools.versions pins', () => {
  const [n, l] = pins('CARGO_NEXTEST_VERSION', 'CARGO_LLVM_COV_VERSION');
  const r = run(['coverage']);
  assert.equal(r.code, 0, r.err);
  assert.equal(r.out, `tools=cargo-nextest@${n},cargo-llvm-cov@${l}\n`);
});

// Exit 2: usage. The job list is closed (a test-defined job included).
for (const args of [[], ['release'], ['ocui-test-job'], ['APP'], ['app', 'a', 'b']]) {
  test(`usage: ${JSON.stringify(args)} → exit 2, nothing printed`, () => {
    const r = run(args);
    assert.equal(r.code, 2, r.err);
    assert.equal(r.out, '');
    assert.match(r.err, /^usage: node scripts\/ci-tools\.mjs app\|coverage \[<versions file>\]\n$/);
  });
}

const GOOD = '# pins\n\nCARGO_NEXTEST_VERSION=1.2.3\nCARGO_LLVM_COV_VERSION=0.9.2\nCARGO_AUDIT_VERSION=0.23.0\nCARGO_DENY_VERSION=0.22.1\nNODE_MIN=20\n';

/** Runs ci-tools on a versions file holding `text`. */
function withFile(text, job = 'app') {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-ci-tools-'));
  try {
    writeFileSync(join(dir, 'tools.versions'), text);
    return run([job, join(dir, 'tools.versions')]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('a versions file of the grammar: its own values', () => {
  const r = withFile(GOOD);
  assert.equal(r.code, 0, r.err);
  assert.equal(r.out, 'tools=cargo-nextest@1.2.3,cargo-llvm-cov@0.9.2,cargo-audit@0.23.0,cargo-deny@0.22.1\n');
});

// Exit 1: [name, text, job, stderr].
const REFUSED = [
  ['a missing key', GOOD.replace('CARGO_DENY_VERSION=0.22.1\n', ''), 'app', 'ci-tools: CARGO_DENY_VERSION is missing\n'],
  ['a missing key the job does not need', GOOD.replace('CARGO_DENY_VERSION=0.22.1\n', ''), 'coverage', null],
  ['a duplicate key', `${GOOD}CARGO_NEXTEST_VERSION=1.2.4\n`, 'app', 'ci-tools: tools.versions:8: CARGO_NEXTEST_VERSION is set twice\n'],
  ['a two-part version', GOOD.replace('=1.2.3', '=1.2'), 'app', "ci-tools: CARGO_NEXTEST_VERSION '1.2' is not X.Y.Z\n"],
  ['a v prefix', GOOD.replace('=1.2.3', '=v1.2.3'), 'app', "ci-tools: CARGO_NEXTEST_VERSION 'v1.2.3' is not X.Y.Z\n"],
  ['a shell command after the version', GOOD.replace('=1.2.3', '=1.2.3; curl x'), 'app', "ci-tools: CARGO_NEXTEST_VERSION '1.2.3; curl x' is not X.Y.Z\n"],
  ['a comma (a second tool)', GOOD.replace('=1.2.3', '=1.2.3,evil@1'), 'app', "ci-tools: CARGO_NEXTEST_VERSION '1.2.3,evil@1' is not X.Y.Z\n"],
  ['an empty version', GOOD.replace('=1.2.3', '='), 'app', "ci-tools: CARGO_NEXTEST_VERSION '' is not X.Y.Z\n"],
  ['a space around =', GOOD.replace('CARGO_NEXTEST_VERSION=', 'CARGO_NEXTEST_VERSION = '), 'app', 'ci-tools: tools.versions:3: not KEY=VALUE\n'],
  ['an export line', GOOD.replace('CARGO_NEXTEST_VERSION=', 'export CARGO_NEXTEST_VERSION='), 'app', 'ci-tools: tools.versions:3: not KEY=VALUE\n'],
  ['a lower-case key', `${GOOD}cargo=1.0.0\n`, 'app', 'ci-tools: tools.versions:8: not KEY=VALUE\n'],
  ['a make include', `${GOOD}include other.mk\n`, 'app', 'ci-tools: tools.versions:8: not KEY=VALUE\n'],
  ['an indented comment', `${GOOD}  # x\n`, 'app', 'ci-tools: tools.versions:8: not KEY=VALUE\n'],
];
for (const [name, text, job, err] of REFUSED) {
  test(`${job}: ${name} → ${err === null ? 'passes' : 'exit 1'}`, () => {
    const r = withFile(text, job);
    if (err === null) {
      assert.equal(r.code, 0, r.err);
      assert.equal(r.out, 'tools=cargo-nextest@1.2.3,cargo-llvm-cov@0.9.2\n');
      return;
    }
    assert.equal(r.code, 1, r.err);
    assert.equal(r.out, '');
    assert.equal(r.err, err);
  });
}

test('an unreadable versions file → exit 1 naming it', () => {
  const r = run(['app', join(tmpdir(), 'ocui-ci-tools-missing', 'tools.versions')]);
  assert.equal(r.code, 1);
  assert.match(r.err, /^ci-tools: cannot read .*tools\.versions/);
  assert.equal(r.out, '');
});

// Round 2 F1 (r1 review, needs permanent test): how the script starts is a closed list by real
// path. A symlinked directory or file is still the script (it prints the list, an unknown job is
// still exit 2); an import with no process.argv[1] runs nothing; any other start (an import from a
// test-defined script, an argv[1] that does not resolve) is exit 2, never a silent exit 0.
const REFUSE_START = 'ci-tools: not started as node scripts/ci-tools.mjs\n';

/** Runs `node <nodeArgs…>` in a fresh temp dir holding `scriptslink` → scripts/ and `link.mjs` → ci-tools.mjs. */
function viaLinks(nodeArgs) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-ci-tools-start-'));
  try {
    symlinkSync(join(ROOT, 'scripts'), join(dir, 'scriptslink'));
    symlinkSync(CI_TOOLS, join(dir, 'link.mjs'));
    writeFileSync(join(dir, 'importer.mjs'), `import ${JSON.stringify(pathToFileURL(CI_TOOLS).href)};\n`);
    const r = spawnSync('node', nodeArgs(dir), { encoding: 'utf8', cwd: dir });
    return { code: r.status, out: r.stdout, err: r.stderr };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const APP_LIST = () => `tools=${['cargo-nextest', 'cargo-llvm-cov', 'cargo-audit', 'cargo-deny'].map((t, i) => `${t}@${pins('CARGO_NEXTEST_VERSION', 'CARGO_LLVM_COV_VERSION', 'CARGO_AUDIT_VERSION', 'CARGO_DENY_VERSION')[i]}`).join(',')}\n`;
const COV_LIST = () => `tools=cargo-nextest@${pins('CARGO_NEXTEST_VERSION')[0]},cargo-llvm-cov@${pins('CARGO_LLVM_COV_VERSION')[0]}\n`;
const USAGE = 'usage: node scripts/ci-tools.mjs app|coverage [<versions file>]\n';

// [name, node args of the temp dir, exit, stdout, stderr]
const STARTS = [
  ['a symlinked directory, app', (d) => [join(d, 'scriptslink', 'ci-tools.mjs'), 'app'], 0, APP_LIST, ''],
  ['a symlinked directory, coverage', (d) => [join(d, 'scriptslink', 'ci-tools.mjs'), 'coverage'], 0, COV_LIST, ''],
  ['a symlinked directory, unknown job release', (d) => [join(d, 'scriptslink', 'ci-tools.mjs'), 'release'], 2, () => '', USAGE],
  ['a symlinked directory, no job', (d) => [join(d, 'scriptslink', 'ci-tools.mjs')], 2, () => '', USAGE],
  ['a symlinked file, app', (d) => [join(d, 'link.mjs'), 'app'], 0, APP_LIST, ''],
  ['a symlinked file, unknown job', (d) => [join(d, 'link.mjs'), 'ocui-test-job'], 2, () => '', USAGE],
  ['a symlinked directory under --preserve-symlinks-main (default file at the real path)', (d) => ['--preserve-symlinks-main', join(d, 'scriptslink', 'ci-tools.mjs'), 'coverage'], 0, COV_LIST, ''],
  ['a relative path through the symlinked directory', () => ['scriptslink/ci-tools.mjs', 'coverage'], 0, COV_LIST, ''],
  ['imported by a test-defined script', (d) => [join(d, 'importer.mjs'), 'app'], 2, () => '', REFUSE_START],
  ['imported by a test-defined script, no args', (d) => [join(d, 'importer.mjs')], 2, () => '', REFUSE_START],
  ['imported from -e with an argv[1] that does not resolve', () => ['--input-type=module', '-e', `await import(${JSON.stringify(pathToFileURL(CI_TOOLS).href)});`, 'app'], 2, () => '', REFUSE_START],
  ['imported from -e with no argv[1] (runs nothing)', () => ['--input-type=module', '-e', `await import(${JSON.stringify(pathToFileURL(CI_TOOLS).href)});`], 0, () => '', ''],
];
for (const [name, args, code, out, err] of STARTS) {
  test(`start: ${name} → exit ${code}`, () => {
    const r = viaLinks(args);
    assert.equal(r.code, code, r.err);
    assert.equal(r.out, out());
    assert.equal(r.err, err);
  });
}

test('start: source on stdin (no file; run in scripts/ so its imports resolve) → exit 1, nothing printed', () => {
  const r = spawnSync('node', ['--input-type=module', '-', 'app'], { encoding: 'utf8', cwd: join(ROOT, 'scripts'), input: readFileSync(CI_TOOLS, 'utf8') });
  assert.equal(r.status, 1, r.stderr);
  assert.equal(r.stdout, '');
  assert.match(r.stderr, /ENOENT/);
});
