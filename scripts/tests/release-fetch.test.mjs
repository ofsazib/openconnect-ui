// Task 034.01 AC4, §8b Guard 3: scripts/release/fetch-run-logs.mjs (then scan-logs.mjs) against a
// stub `gh` first on PATH that answers from files the test writes and records each argv.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const FETCH = join(ROOT, 'scripts/release/fetch-run-logs.mjs');
const SCAN = join(ROOT, 'scripts/release/scan-logs.mjs');
// Built at run time so no token-shaped literal sits in the repo (gitleaks).
const tok = (prefix, n) => prefix + 'A1b2'.repeat(Math.ceil(n / 4)).slice(0, n);
const ESC_LOG = '2026-12-02T00:00:00Z \x1b[36;1mgit config\x1b[0m\nok\n';

// The stub: argv to $STUB/calls; `api …/jobs?…` → $STUB/jobs.json; `api …/artifacts?…` →
// $STUB/artifacts.json (or $STUB/artifacts-fail → exit 1); `api … /actions/jobs/<id>/logs` →
// $STUB/err-<id> (its text on stderr, exit 1), else $STUB/log-<id> (refused like gh ≥ 2.10x when it
// holds ESC and --allow-escape-sequences is absent), else `gh: HTTP 404`; `run download` →
// $STUB/download-fail → exit 1, else writes one file under --dir.
const STUB = `#!/bin/bash
printf '%s\\n' "$*" >> "$STUB/calls"
if [ "$1" = run ] && [ "$2" = download ]; then
  [ -e "$STUB/download-fail" ] && { echo "gh: download failed" >&2; exit 1; }
  dir=""; while [ $# -gt 0 ]; do [ "$1" = --dir ] && dir=$2; shift; done
  mkdir -p "$dir/cask" && cp "$STUB/artifact.txt" "$dir/cask/openconnect-ui.rb"; exit 0
fi
[ "$1" = api ] || { echo "stub: unexpected $*" >&2; exit 3; }
flag=no
for a in "$@"; do [ "$a" = --allow-escape-sequences ] && flag=yes; done
url=\${@: -1}
case $url in
  */jobs\\?per_page=100) cat "$STUB/jobs.json" ;;
  */artifacts\\?per_page=100) [ -e "$STUB/artifacts-fail" ] && { echo "gh: HTTP 502" >&2; exit 1; }; cat "$STUB/artifacts.json" ;;
  */actions/jobs/*/logs)
    id=\${url%/logs}; id=\${id##*/}
    if [ -e "$STUB/err-$id" ]; then cat "$STUB/err-$id" >&2; exit 1; fi
    if [ -e "$STUB/log-$id" ]; then
      if [ $flag = no ] && LC_ALL=C grep -q $'\\x1b' "$STUB/log-$id"; then
        echo "the response contains terminal escape sequences; pass --allow-escape-sequences to output it anyway" >&2; exit 1
      fi
      cat "$STUB/log-$id"; exit 0
    fi
    echo '<Error><Code>BlobNotFound</Code></Error>'; echo "gh: HTTP 404" >&2; exit 1 ;;
  *) echo "stub: unexpected url $url" >&2; exit 3 ;;
esac
`;

const job = (id, name, status, conclusion) => ({ id, name, status, conclusion });
/** R1's run: verify, a cancelled and a failed build, a skipped cask, the running scan. */
const RUN = [
  job(1, 'verify', 'completed', 'success'),
  job(2, 'build (arm64, macos-14)', 'completed', 'cancelled'),
  job(3, 'build (x86_64, macos-15-intel)', 'completed', 'failure'),
  job(4, 'cask', 'completed', 'skipped'),
  job(5, 'scan', 'in_progress', null),
];

/** Sets up the stub; `files` maps stub file names to contents; runs fetch, returns its result. */
function fetch({ jobs = RUN, jobsJson, files = {}, artifacts = [], env = {}, args } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-fetch-'));
  const stub = join(dir, 'stub');
  const bin = join(dir, 'bin');
  mkdirSync(stub);
  mkdirSync(bin);
  writeFileSync(join(bin, 'gh'), STUB);
  chmodSync(join(bin, 'gh'), 0o755);
  writeFileSync(join(stub, 'jobs.json'), jobsJson ?? JSON.stringify({ total_count: jobs.length, jobs }));
  writeFileSync(join(stub, 'artifacts.json'), JSON.stringify({ total_count: artifacts.length, artifacts }));
  writeFileSync(join(stub, 'artifact.txt'), 'cask "openconnect-ui"\n');
  for (const [k, v] of Object.entries(files)) writeFileSync(join(stub, k), v);
  const out = join(dir, 'scan-input');
  const r = spawnSync('node', [FETCH, ...(args ?? [out])], {
    encoding: 'utf8',
    env: {
      PATH: `${bin}:${dirname(process.execPath)}:/usr/bin:/bin`,
      STUB: stub,
      GH_REPO: 'ofsazib/openconnect-ui',
      GITHUB_RUN_ID: '46806174983',
      GITHUB_RUN_ATTEMPT: '1',
      ...env,
    },
  });
  const calls = existsSync(join(stub, 'calls')) ? readFileSync(join(stub, 'calls'), 'utf8').trim().split('\n') : [];
  return { code: r.status, out: r.stdout, err: r.stderr, calls, dir: out, cleanup: () => rmSync(dir, { recursive: true, force: true }) };
}

function scan(dir) {
  const r = spawnSync('node', [SCAN, dir], { encoding: 'utf8' });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

const LOGS = { 'log-1': ESC_LOG, 'log-3': 'build failed\nbundle-openconnect: …\n' };

test('F1: a cancelled and a skipped job without a log are listed; the rest is fetched and scanned clean', () => {
  const r = fetch({ files: LOGS });
  try {
    assert.equal(r.code, 0, r.err);
    assert.deepEqual(readdirSync(join(r.dir, 'logs')).sort(), ['1.txt', '3.txt']);
    assert.equal(readFileSync(join(r.dir, 'logs/1.txt'), 'utf8'), ESC_LOG);
    assert.equal(readFileSync(join(r.dir, 'logs/3.txt'), 'utf8'), LOGS['log-3']);
    assert.equal(
      r.out,
      [
        'fetch-run-logs: no log: build (arm64, macos-14) (cancelled, job 2)',
        'fetch-run-logs: no log: cask (skipped, job 4)',
        'fetch-run-logs: not finished: scan (job 5)',
        'fetch-run-logs: 2 job logs, 2 jobs without a log',
        '',
      ].join('\n'),
    );
    assert.ok(!r.calls.some((c) => c.startsWith('run download')), 'no artifacts, no download');
    const s = scan(r.dir);
    assert.equal(s.code, 0, s.err);
  } finally {
    r.cleanup();
  }
});

test('F2: a token planted in a finished job log is fetched and fails the scan', () => {
  const r = fetch({ files: { ...LOGS, 'log-3': `a\nb\nAuthorization: ${tok('ghs_', 36)}\n` } });
  try {
    assert.equal(r.code, 0, r.err);
    const s = scan(r.dir);
    assert.equal(s.code, 1);
    assert.equal(s.err, 'scan-logs: logs/3.txt:3: a GitHub token shape (ghs_)\n');
  } finally {
    r.cleanup();
  }
});

test('F3: a cancelled job that has a log is fetched; a token in it fails the scan', () => {
  const r = fetch({ files: { ...LOGS, 'log-2': `x ${tok('ghp_', 36)}\n` } });
  try {
    assert.equal(r.code, 0, r.err);
    assert.ok(existsSync(join(r.dir, 'logs/2.txt')));
    assert.ok(r.out.includes('fetch-run-logs: 3 job logs, 1 jobs without a log'), r.out);
    assert.equal(scan(r.dir).code, 1);
  } finally {
    r.cleanup();
  }
});

test('F4: every log call carries --allow-escape-sequences (the stub refuses ESC without it)', () => {
  const r = fetch({ files: LOGS });
  try {
    assert.equal(r.code, 0, r.err);
    const logCalls = r.calls.filter((c) => c.endsWith('/logs'));
    assert.equal(logCalls.length, 4);
    for (const c of logCalls) assert.match(c, /^api --allow-escape-sequences repos\/ofsazib\/openconnect-ui\/actions\/jobs\/\d+\/logs$/);
  } finally {
    r.cleanup();
  }
});

// F5: a fetch failure is never a pass.
for (const [name, files, extra, line] of [
  ['a success job without a log (404)', { 'log-3': 'x\n' }, {}, 'fetch-run-logs: job 1 (verify, success): log fetch failed'],
  ['a failure job answering HTTP 502', { ...LOGS, 'err-3': 'gh: HTTP 502\n' }, {}, 'fetch-run-logs: job 3 (build (x86_64, macos-15-intel), failure): log fetch failed'],
  ['a cancelled job answering HTTP 502', { ...LOGS, 'err-2': 'gh: HTTP 502\n' }, {}, 'fetch-run-logs: job 2 (build (arm64, macos-14), cancelled): log fetch failed'],
  ['a skipped job answering HTTP 500', { ...LOGS, 'err-4': 'gh: HTTP 500\n' }, {}, 'fetch-run-logs: job 4 (cask, skipped): log fetch failed'],
  ['the artifacts call failing', { ...LOGS, 'artifacts-fail': '' }, {}, 'fetch-run-logs: gh api repos/ofsazib/openconnect-ui/actions/runs/46806174983/artifacts?per_page=100 failed'],
  ['run download failing', { ...LOGS, 'download-fail': '' }, { artifacts: [{ name: 'cask', expired: false }] }, 'fetch-run-logs: gh run download failed'],
]) {
  test(`F5: ${name} → exit 1`, () => {
    const r = fetch({ files, ...extra });
    try {
      assert.equal(r.code, 1, r.out);
      assert.ok(r.err.includes(line), r.err);
    } finally {
      r.cleanup();
    }
  });
}

// F6: the default branch: job states and answer shapes outside the closed lists.
const done = RUN.slice(0, 4);
for (const [name, opts, line] of [
  ['a test-defined conclusion', { jobs: [...done, job(6, 'tap', 'completed', 'ocui_test_conclusion'), RUN[4]] }, 'fetch-run-logs: job 6 has conclusion ocui_test_conclusion (not in the closed list)'],
  ['a completed job with conclusion null', { jobs: [...done, job(6, 'tap', 'completed', null), RUN[4]] }, 'fetch-run-logs: job 6 has conclusion null (not in the closed list)'],
  ['action_required', { jobs: [...done, job(6, 'tap', 'completed', 'action_required'), RUN[4]] }, 'fetch-run-logs: job 6 has conclusion action_required (not in the closed list)'],
  ['another job in progress (scan finished)', { jobs: [...done, job(5, 'scan', 'completed', 'success'), job(6, 'build (arm64, macos-15)', 'in_progress', null)] }, 'fetch-run-logs: job 6 (build (arm64, macos-15)) is in_progress, not finished'],
  ['a queued job beside the unfinished scan', { jobs: [...done, job(6, 'cask', 'queued', null), RUN[4]] }, 'fetch-run-logs: job 6 (cask) is queued, not finished'],
  ['two jobs named scan unfinished', { jobs: [...done, RUN[4], job(6, 'scan', 'in_progress', null)] }, 'fetch-run-logs: job 5 (scan) is in_progress, not finished'],
  ['a test-defined status', { jobs: [...done, job(6, 'tap', 'ocui_test_status', null), RUN[4]] }, 'fetch-run-logs: job 6 (tap) is ocui_test_status, not finished'],
  ['jobs not an array', { jobsJson: '{"total_count":1,"jobs":{}}' }, 'fetch-run-logs: the jobs answer is malformed'],
  ['total_count above the page', { jobsJson: JSON.stringify({ total_count: 101, jobs: RUN }) }, 'fetch-run-logs: the jobs answer is malformed'],
  ['an id that is a string', { jobs: [job('7', 'x', 'completed', 'success')] }, 'fetch-run-logs: the jobs answer is malformed'],
  ['an id 0', { jobs: [job(0, 'x', 'completed', 'success')] }, 'fetch-run-logs: the jobs answer is malformed'],
  ['a job without a name', { jobs: [{ id: 7, status: 'completed', conclusion: 'success' }] }, 'fetch-run-logs: the jobs answer is malformed'],
  ['not JSON', { jobsJson: 'oops' }, 'fetch-run-logs: the jobs answer is malformed'],
]) {
  test(`F6: ${name} → exit 1`, () => {
    const r = fetch({ files: LOGS, ...opts });
    try {
      assert.equal(r.code, 1, r.out);
      assert.ok(r.err.includes(line), r.err);
    } finally {
      r.cleanup();
    }
  });
}

test('F7: artifacts: one download into <dir>/artifacts when any is unexpired; none when all expired', () => {
  let r = fetch({ files: LOGS, artifacts: [{ name: 'cask', expired: false }, { name: 'old', expired: true }] });
  try {
    assert.equal(r.code, 0, r.err);
    const dl = r.calls.filter((c) => c.startsWith('run download'));
    assert.deepEqual(dl, [`run download 46806174983 --dir ${join(r.dir, 'artifacts')}`]);
    assert.ok(existsSync(join(r.dir, 'artifacts/cask/openconnect-ui.rb')));
  } finally {
    r.cleanup();
  }
  r = fetch({ files: LOGS, artifacts: [{ name: 'old', expired: true }] });
  try {
    assert.equal(r.code, 0, r.err);
    assert.ok(!r.calls.some((c) => c.startsWith('run download')));
  } finally {
    r.cleanup();
  }
});

// F8: input checked before any gh call.
for (const [name, env, args] of [
  ['GH_REPO missing', { GH_REPO: '' }, undefined],
  ['GITHUB_RUN_ID 12a', { GITHUB_RUN_ID: '12a' }, undefined],
  ['GITHUB_RUN_ATTEMPT 0x1', { GITHUB_RUN_ATTEMPT: '0x1' }, undefined],
  ['GH_REPO a/b/c', { GH_REPO: 'a/b/c' }, undefined],
  ['no dir', {}, []],
  ['two args', {}, ['a', 'b']],
]) {
  test(`F8: ${name} → exit 2, no gh call`, () => {
    const r = fetch({ env, args });
    try {
      assert.equal(r.code, 2, r.err);
      assert.deepEqual(r.calls, []);
    } finally {
      r.cleanup();
    }
  });
}

test('F9: GH_TOKEN reaches gh through the environment only, never argv or output', () => {
  const secret = tok('ghs_', 36);
  const r = fetch({ files: LOGS, env: { GH_TOKEN: secret } });
  try {
    assert.equal(r.code, 0, r.err);
    assert.ok(!r.calls.some((c) => c.includes(secret)));
    assert.ok(!r.out.includes(secret) && !r.err.includes(secret));
  } finally {
    r.cleanup();
  }
});
