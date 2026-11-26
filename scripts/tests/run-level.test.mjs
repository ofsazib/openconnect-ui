// The run level lives in <checkout root>/.run-level, one per checkout (task 000.01.02):
// .claude/hooks/run-level-guard.mjs and scripts/test-evidence.mjs read it there and nowhere else.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Checker } from '../test-evidence.mjs';

const REPO = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const GUARD = join(REPO, '.claude', 'hooks', 'run-level-guard.mjs');
// Built from parts so this file does not itself name the old path.
const OLD_PATH = ['.claude', 'state', 'run-level'].join('/');

// The guard's closed BLOCKED list, plus the full preflight form.
const BLOCKED = [
  'check',
  'check-test',
  'test',
  'test-unit',
  'test-integration',
  'e2e',
  'preflight-selftest',
  'test-baseline-fetch',
  'test-baseline-publish',
  'test-baseline-publish-locked',
];

function checkout() {
  return mkdtempSync(join(tmpdir(), 'run-level-'));
}

// Runs the guard on `command` with the checkout root given the way Claude Code gives it:
// CLAUDE_PROJECT_DIR, or (when `viaCwd`) only the event's cwd.
function guard(dir, command, { viaCwd = false } = {}) {
  const env = { ...process.env };
  delete env.CLAUDE_PROJECT_DIR;
  if (!viaCwd) env.CLAUDE_PROJECT_DIR = dir;
  const event = { tool_input: { command }, ...(viaCwd ? { cwd: dir } : {}) };
  const r = spawnSync(process.execPath, [GUARD], { input: JSON.stringify(event), env, cwd: tmpdir() });
  return { code: r.status, err: r.stderr.toString('utf8') };
}

test('guard: quick in .run-level blocks every BLOCKED target and preflight FULL=1', () => {
  const dir = checkout();
  writeFileSync(join(dir, '.run-level'), 'quick 123\n');
  for (const target of BLOCKED) {
    const r = guard(dir, `make ${target}`);
    assert.equal(r.code, 2, target);
    assert.match(r.err, new RegExp(`'make ${target}' is not allowed at run level quick`), target);
  }
  const r = guard(dir, 'make preflight FULL=1');
  assert.equal(r.code, 2);
  assert.match(r.err, /'make preflight FULL=1' is not allowed/);
  rmSync(dir, { recursive: true });
});

test('guard: quick still allows the scoped targets', () => {
  const dir = checkout();
  writeFileSync(join(dir, '.run-level'), 'quick 123');
  for (const cmd of ['make x CMD="cargo clippy && cargo nextest run -p agent"', 'make lint', 'make preflight', 'make test-related', 'make tools-up'])
    assert.equal(guard(dir, cmd).code, 0, cmd);
  rmSync(dir, { recursive: true });
});

// Every run level that is not exactly `quick` allows (the default branch).
const ALLOWING = [
  ['full 123', (d) => writeFileSync(join(d, '.run-level'), 'full 123\n')],
  ['no file', () => {}],
  ['empty file', (d) => writeFileSync(join(d, '.run-level'), '')],
  ['whitespace only', (d) => writeFileSync(join(d, '.run-level'), '  \n\t ')],
  ['unknown first word', (d) => writeFileSync(join(d, '.run-level'), 'fast 1')],
  ['.run-level is a directory', (d) => mkdirSync(join(d, '.run-level'))],
  ['quick only in the old shared state file', (d) => {
    mkdirSync(join(d, '.claude', 'state'), { recursive: true });
    writeFileSync(join(d, '.claude', 'state', 'run-level'), 'quick 1\n');
  }],
  ['stale old-path quick next to .run-level full', (d) => {
    mkdirSync(join(d, '.claude', 'state'), { recursive: true });
    writeFileSync(join(d, '.claude', 'state', 'run-level'), 'quick 1\n');
    writeFileSync(join(d, '.run-level'), 'full 2\n');
  }],
];

for (const [name, setup] of ALLOWING) {
  test(`guard: allows make test when ${name}`, () => {
    const dir = checkout();
    setup(dir);
    const r = guard(dir, 'make test');
    assert.equal(r.code, 0, r.err);
    assert.equal(r.err, '');
    rmSync(dir, { recursive: true });
  });
}

test('guard: with no CLAUDE_PROJECT_DIR it reads <event cwd>/.run-level', () => {
  const dir = checkout();
  writeFileSync(join(dir, '.run-level'), 'quick 9');
  assert.equal(guard(dir, 'make test', { viaCwd: true }).code, 2);
  rmSync(join(dir, '.run-level'));
  assert.equal(guard(dir, 'make test', { viaCwd: true }).code, 0);
  rmSync(dir, { recursive: true });
});

test('guard: two checkouts keep their own run level', () => {
  const a = checkout();
  const b = checkout();
  writeFileSync(join(a, '.run-level'), 'quick 1');
  assert.equal(guard(a, 'make test').code, 2);
  assert.equal(guard(b, 'make test').code, 0);
  rmSync(join(a, '.run-level'));
  assert.equal(guard(a, 'make test').code, 0);
  assert.equal(guard(b, 'make test').code, 0);
  writeFileSync(join(b, '.run-level'), 'quick 2');
  assert.equal(guard(b, 'make test').code, 2);
  assert.equal(guard(a, 'make test').code, 0);
  rmSync(a, { recursive: true });
  rmSync(b, { recursive: true });
});

const EVIDENCE = [
  ['quick 1 in .run-level', (d) => writeFileSync(join(d, '.run-level'), 'quick 1\n'), 'quick'],
  ['full 1 in .run-level', (d) => writeFileSync(join(d, '.run-level'), 'full 1\n'), 'full'],
  ['no file', () => {}, 'full'],
  ['empty file', (d) => writeFileSync(join(d, '.run-level'), ''), 'full'],
  ['.run-level is a directory', (d) => mkdirSync(join(d, '.run-level')), 'full'],
  ['quick only in the old shared state file', (d) => {
    mkdirSync(join(d, '.claude', 'state'), { recursive: true });
    writeFileSync(join(d, '.claude', 'state', 'run-level'), 'quick 1\n');
  }, 'full'],
];

for (const [name, setup, want] of EVIDENCE) {
  test(`test-evidence: runLevel() is ${want} when ${name}`, () => {
    const dir = checkout();
    setup(dir);
    assert.equal(new Checker(dir, { vcs: { base: 'dev' } }).runLevel(), want);
    rmSync(dir, { recursive: true });
  });
}

test('gitignore: .run-level is ignored at the checkout root', () => {
  const r = spawnSync('git', ['check-ignore', '-q', '.run-level'], { cwd: REPO });
  assert.equal(r.status, 0);
  assert.match(readFileSync(join(REPO, '.gitignore'), 'utf8'), /^\/\.run-level$/m);
});

test('docs: nothing in .claude, scripts or the Makefile names the old shared path', () => {
  const r = spawnSync('git', ['grep', '-n', '-F', OLD_PATH, '--', '.claude', 'scripts', 'Makefile'], { cwd: REPO });
  assert.equal(r.status, 1, r.stdout.toString('utf8'));
  for (const doc of ['.claude/ORCHESTRATION.md', '.claude/AGENT-RULES.md'])
    assert.match(readFileSync(join(REPO, doc), 'utf8'), /`\.run-level`/, doc);
});

// Task 000.01.03: `make security` is one of the implementer's quick final runs, so the guard
// keeps allowing it while the closed BLOCKED list stays as it is.
test('guard: quick allows make security', () => {
  const dir = checkout();
  writeFileSync(join(dir, '.run-level'), 'quick 1\n');
  for (const cmd of ['make security', 'make -C . security', 'make security-db']) {
    const r = guard(dir, cmd);
    assert.equal(r.code, 0, cmd);
    assert.equal(r.err, '', cmd);
  }
  rmSync(dir, { recursive: true });
});

test('guard: quick still blocks make test next to make security', () => {
  const dir = checkout();
  writeFileSync(join(dir, '.run-level'), 'quick 1\n');
  for (const [cmd, hit] of [
    ['make test', 'test'],
    ['make security && make test', 'test'],
    ['make check', 'check'],
  ]) {
    const r = guard(dir, cmd);
    assert.equal(r.code, 2, cmd);
    assert.match(r.err, new RegExp(`'make ${hit}' is not allowed at run level quick`), cmd);
  }
  rmSync(dir, { recursive: true });
});

// The `heading` section of a Markdown file, up to the next `## ` heading.
function section(text, heading) {
  const i = text.indexOf(`\n${heading}\n`);
  assert.notEqual(i, -1, heading);
  const rest = text.slice(i + 1);
  const end = rest.indexOf('\n## ', 1);
  return end === -1 ? rest : rest.slice(0, end);
}

// The list item that starts with `start`, up to the next list item or blank line.
function item(text, start) {
  const i = text.indexOf(start);
  assert.notEqual(i, -1, `no list item starting ${start}`);
  const rest = text.slice(i);
  const end = rest.search(/\n(\s*\n|- |\d+\. )/);
  return end === -1 ? rest : rest.slice(0, end);
}

test('docs: quick Runs, Implementer final run and the merge re-check name make security', () => {
  const rules = section(readFileSync(join(REPO, '.claude', 'AGENT-RULES.md'), 'utf8'), '## Run level');
  assert.match(item(rules, '- **Runs (implementer, after the build):**'), /`make security`/);
  const imp = item(rules, '- **Implementer:**');
  for (const want of [/`make security`/, /exit 0/, /`green`/, /`blocked`/]) assert.match(imp, want);
  // Fresh worktree: `.security-db` missing → `make security-db` once, then `make security` (F1, round 2).
  for (const want of [/`\.security-db` missing/, /`make security-db`/, /then\s+`make security` again/])
    assert.match(imp, want);
  const orch = readFileSync(join(REPO, '.claude', 'ORCHESTRATION.md'), 'utf8');
  const recheck = item(orch, '3. Merge re-check (step 6b):');
  for (const want of [/`make security`/, /`\.security-db` missing → `make security-db`/]) assert.match(recheck, want);
});
