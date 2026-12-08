// Task 047 AC 5: scripts/app-test.sh --lcov <path>, the CI coverage job's run: a clean, the whole
// suite under cargo llvm-cov nextest --no-report with make test's arguments minus the 80 % gate and
// the filename filter, then `cargo llvm-cov report --failure-mode all` (the filter, lcov to <path>)
// and scripts/coverage-merge-check.mjs over the report's stderr and <path>.
// A test-defined fake `cargo` first on PATH appends its argv (one line per call) to $CALLS; on
// `nextest` it exits $NEXTEST_EXIT; on `report` it prints $REPORT_STDERR on stderr, writes
// $REPORT_LCOV to the --output-path file and exits $REPORT_EXIT.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const LCOV = 'SF:/x/a.rs\nDA:1,1\nLF:1\nLH:1\nend_of_record\n';
const PARTIAL = 'invalid instrumentation profile data (file header is corrupt)';

const FAKE_CARGO = `#!/bin/bash
printf '%s\\n' "$*" >> "$CALLS"
case " $* " in
*" nextest "*) exit "\${NEXTEST_EXIT:-0}" ;;
*" report "*)
	printf '%s' "\${REPORT_STDERR:-}" >&2
	out=""; prev=""
	for a in "$@"; do [ "$prev" = --output-path ] && out=$a; prev=$a; done
	[ -z "$out" ] || printf '%s' "\${REPORT_LCOV-}" > "$out"
	exit "\${REPORT_EXIT:-0}" ;;
esac
exit 0
`;

function run(args, env = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-apptest-'));
  try {
    writeFileSync(join(dir, 'cargo'), FAKE_CARGO);
    chmodSync(join(dir, 'cargo'), 0o755);
    const calls = join(dir, 'calls');
    const fullEnv = {
      PATH: `${dir}:${dirname(process.execPath)}:/usr/bin:/bin`,
      HOME: process.env.HOME,
      CALLS: calls,
      REPORT_LCOV: LCOV,
      ...env,
    };
    const outArgs = args.map((a) => a.replace('{dir}', dir));
    const r = spawnSync('bash', ['scripts/app-test.sh', ...outArgs], { cwd: ROOT, env: fullEnv, encoding: 'utf8' });
    const callLines = existsSync(calls) ? readFileSync(calls, 'utf8').trimEnd().split('\n') : [];
    return { code: r.status, out: r.stdout, err: r.stderr, calls: callLines };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('--lcov without a path is a usage error', () => {
  const r = run(['--lcov']);
  assert.equal(r.code, 2);
  assert.ok(r.err.includes('usage: bash scripts/app-test.sh'), r.err);
  assert.equal(r.out, '');
  assert.deepEqual(r.calls, []);
});

test('--lcov with an extra argument is a usage error', () => {
  const r = run(['--lcov', 'a', 'b']);
  assert.equal(r.code, 2);
  assert.deepEqual(r.calls, []);
});

test('--lcov: clean, nextest --no-report without the 80 % gate, then report --failure-mode all', () => {
  const r = run(['--lcov', '{dir}/lcov.info']);
  assert.equal(r.code, 0, r.err);
  assert.equal(r.calls.length, 3, r.calls.join('\n'));
  assert.equal(r.calls[0], 'llvm-cov clean --workspace');
  assert.equal(r.calls[1], 'llvm-cov nextest --workspace --all-features --locked --no-report');
  assert.match(
    r.calls[2],
    /^llvm-cov report --locked --failure-mode all --ignore-filename-regex \(\/platform\/\|\/main\\\.rs\$\) --lcov --output-path \S+\/lcov\.info$/,
  );
  for (const c of r.calls) assert.ok(!c.includes('--fail-under-lines'), c);
});

// One row per outcome of the steps: (name, env, exit, report called, stderr fragment).
const ROWS = [
  ['tests fail: their status, no report', { NEXTEST_EXIT: '100' }, 100, false, ''],
  ['report fails (no profile merged): its status, no merge check', { REPORT_EXIT: '1', REPORT_STDERR: 'error: no profile can be merged\n' }, 1, true, 'error: no profile can be merged'],
  ['one partial profile: skipped, named, exit 0', { REPORT_STDERR: `warning: /t/a-1_2.profraw: ${PARTIAL}\n` }, 0, true, 'coverage:   /t/a-1_2.profraw'],
  ['two partial profiles: exit 1', { REPORT_STDERR: `warning: /t/a-1_2.profraw: ${PARTIAL}\nwarning: /t/b-2_1.profraw: ${PARTIAL}\n` }, 1, true, '2 partial profiles, more than 1'],
  ['a version mismatch: exit 1', { REPORT_STDERR: 'warning: /t/a-1_2.profraw: raw profile version mismatch: Profile uses raw profile format version = 0; expected version = 11\n' }, 1, true, '(not a partial profile)'],
  ['an empty lcov: exit 1', { REPORT_LCOV: '' }, 1, true, 'the lcov file has no SF: record'],
];

for (const [name, env, code, reported, fragment] of ROWS) {
  test(`--lcov outcome: ${name}`, () => {
    const r = run(['--lcov', '{dir}/lcov.info'], env);
    assert.equal(r.code, code, r.err);
    assert.equal(r.calls.some((c) => c.startsWith('llvm-cov report')), reported, r.calls.join('\n'));
    assert.ok(r.err.includes(fragment), r.err);
  });
}
