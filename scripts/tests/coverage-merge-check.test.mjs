// Task 047: scripts/coverage-merge-check.mjs, the profile-merge check of the CI coverage job
// (scripts/app-test.sh --lcov). Rows over the warning reasons, the partial-profile count on both
// sides of MAX_UNREADABLE, the lcov shapes, and the command line.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { MAX_UNREADABLE, UNREADABLE_REASONS, check, lcovProblems, profileWarnings } from '../coverage-merge-check.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const LCOV = 'SF:/x/a.rs\nDA:1,1\nend_of_record\nSF:/x/b.rs\nDA:2,0\nend_of_record\n';
const PARTIAL = 'invalid instrumentation profile data (file header is corrupt)';
const warn = (file, reason) => `warning: ${file}: ${reason}\n`;

test('the closed lists: one partial-profile reason, at most one skipped', () => {
  assert.deepEqual(UNREADABLE_REASONS, [PARTIAL]);
  assert.equal(MAX_UNREADABLE, 1);
});

test('profileWarnings reads only `warning: <file>.profraw: <reason>` lines', () => {
  const text = [
    '    Finished report',
    warn('/t/a-1_2.profraw', PARTIAL).trimEnd(),
    'warning: something else entirely',
    'warning: /t/x.profdata: not a raw profile',
    'PLEASE update this tool to version in the raw profile, or regenerate raw profile with expected version.',
  ].join('\n');
  assert.deepEqual(profileWarnings(text), [{ file: '/t/a-1_2.profraw', reason: PARTIAL }]);
});

// (name, stderr, lcov, ok, a line the output must hold)
const ROWS = [
  ['no warning, good lcov', 'Finished\n', LCOV, true, null],
  ['one partial profile (= MAX_UNREADABLE)', warn('/t/a-1_2.profraw', PARTIAL), LCOV, true, 'coverage:   /t/a-1_2.profraw'],
  ['two partial profiles (MAX_UNREADABLE + 1)', warn('/t/a-1_2.profraw', PARTIAL) + warn('/t/b-2_0.profraw', PARTIAL), LCOV, false, 'coverage: 2 partial profiles, more than 1:'],
  ['raw profile version mismatch', warn('/t/a.profraw', 'raw profile version mismatch: Profile uses raw profile format version = 0; expected version = 11'), LCOV, false, 'coverage: /t/a.profraw: raw profile version mismatch: Profile uses raw profile format version = 0; expected version = 11 (not a partial profile)'],
  ['unrecognized encoding', warn('/t/a.profraw', 'unrecognized instrumentation profile encoding format'), LCOV, false, '(not a partial profile)'],
  ['the partial reason with a suffix', warn('/t/a.profraw', `${PARTIAL} extra`), LCOV, false, '(not a partial profile)'],
  ['one partial and one other reason', warn('/t/a.profraw', PARTIAL) + warn('/t/b.profraw', 'malformed instrumentation profile data'), LCOV, false, 'coverage: /t/b.profraw: malformed instrumentation profile data (not a partial profile)'],
  ['empty lcov', '', '', false, 'coverage: the lcov file has no SF: record'],
  ['lcov without SF:', '', 'TN:\nend_of_record\n', false, 'coverage: the lcov file has no SF: record'],
  ['lcov record not ended', '', 'SF:/x/a.rs\nDA:1,1\n', false, 'coverage: the lcov file has 1 SF: records but 0 end_of_record lines'],
];

for (const [name, stderr, lcov, ok, line] of ROWS) {
  test(`check: ${name}`, () => {
    const r = check(stderr, lcov);
    assert.equal(r.ok, ok, r.lines.join('\n'));
    if (line === null) assert.deepEqual(r.lines, []);
    else assert.ok(r.lines.some((l) => l.includes(line)), r.lines.join('\n'));
  });
}

test('lcovProblems accepts CRLF line ends', () => {
  assert.deepEqual(lcovProblems('SF:/x/a.rs\r\nend_of_record\r\n'), []);
});

function cli(args) {
  return spawnSync(process.execPath, ['scripts/coverage-merge-check.mjs', ...args], { cwd: ROOT, encoding: 'utf8' });
}

test('command line: exit 0, 1 and 2', () => {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-covcheck-'));
  try {
    const log = join(dir, 'log');
    const lcov = join(dir, 'lcov.info');
    writeFileSync(log, warn('/t/a.profraw', PARTIAL));
    writeFileSync(lcov, LCOV);
    let r = cli([log, lcov]);
    assert.equal(r.status, 0, r.stderr);
    assert.ok(r.stderr.includes('coverage: skipped 1 partial profile (at most 1):'), r.stderr);
    writeFileSync(lcov, '');
    r = cli([log, lcov]);
    assert.equal(r.status, 1, r.stderr);
    r = cli([log]);
    assert.equal(r.status, 2);
    assert.ok(r.stderr.startsWith('usage: node scripts/coverage-merge-check.mjs'), r.stderr);
    r = cli([log, join(dir, 'missing')]);
    assert.equal(r.status, 2);
    assert.ok(r.stderr.includes('ENOENT'), r.stderr);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
