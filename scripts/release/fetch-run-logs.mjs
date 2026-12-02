#!/usr/bin/env node
// The release workflow's scan job input (task 034 AC 6; task 034.01 AC 4, Guard 3): for the current
// run attempt (GH_REPO, GITHUB_RUN_ID, GITHUB_RUN_ATTEMPT), downloads each job's log into
// <dir>/logs/<job id>.txt and every unexpired artifact into <dir>/artifacts/, for
// scripts/release/scan-logs.mjs. GitHub's answers are parsed as JSON; gh runs from an argv array
// (no shell) and reads GH_TOKEN from the environment.
//
// usage: node scripts/release/fetch-run-logs.mjs <dir>
// Input: GH_REPO `<owner>/<name>` ([A-Za-z0-9_.-]+ each), GITHUB_RUN_ID digits, GITHUB_RUN_ATTEMPT
// digits (default 1); anything else → exit 2 before any gh call.
// Jobs (`gh api …/attempts/<n>/jobs?per_page=100`): total_count must equal the jobs listed (at most
// 100), each with an integer id > 0, string status and name, conclusion string or null. Per job
// (closed lists):
//   status other than completed: passes only for the one such job, named `scan` (the scan job
//     itself; its own log does not exist yet, task 034 Known limit 11): `not finished: scan`;
//     any other unfinished job → exit 1;
//   conclusion success, failure, timed_out, neutral: the log is fetched; a failure → exit 1;
//   conclusion cancelled, skipped: the log is fetched; a gh failure whose stderr holds `HTTP 404`
//     (no log exists) is listed `no log: <name> (<conclusion>, job <id>)`; any other → exit 1;
//   any other conclusion (null included) → exit 1.
// Logs: `gh api --allow-escape-sequences …/jobs/<id>/logs` (gh refuses to print a log holding
// terminal escape codes without the flag), bytes kept as they are. Artifacts:
// `gh api …/artifacts?per_page=100` (same count rule); any unexpired one → `gh run download`.
// Prints names, ids, statuses and conclusions only, then `fetch-run-logs: <n> job logs, <m> jobs
// without a log`. Exit: 0 fetched; 1 refused or a fetch failed (a scan that can't fetch is not a
// pass); 2 usage.
import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const MUST_LOG = ['success', 'failure', 'timed_out', 'neutral'];
const MAY_LACK = ['cancelled', 'skipped'];
const MAX_LOG = 512 * 1024 * 1024;

function usage(why) {
  process.stderr.write(`fetch-run-logs: ${why}\nusage: node scripts/release/fetch-run-logs.mjs <dir>\n`);
  process.exit(2);
}
function fail(why) {
  process.stderr.write(`fetch-run-logs: ${why}\n`);
  process.exit(1);
}

const args = process.argv.slice(2);
if (args.length !== 1 || args[0] === '') usage('one <dir> argument');
const dir = args[0];
const repo = process.env.GH_REPO ?? '';
const runId = process.env.GITHUB_RUN_ID ?? '';
const attempt = process.env.GITHUB_RUN_ATTEMPT || '1';
if (!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repo)) usage('GH_REPO is not <owner>/<name>');
if (!/^[0-9]+$/.test(runId)) usage('GITHUB_RUN_ID is not a number');
if (!/^[0-9]+$/.test(attempt)) usage('GITHUB_RUN_ATTEMPT is not a number');

function gh(argv) {
  return spawnSync('gh', argv, { maxBuffer: MAX_LOG, stdio: ['ignore', 'pipe', 'pipe'] });
}

/** The parsed JSON of `gh api <url>`, or exit 1. */
function api(url) {
  const r = gh(['api', url]);
  if (r.status !== 0) {
    process.stderr.write(r.stderr ?? '');
    fail(`gh api ${url} failed`);
  }
  try {
    return JSON.parse(r.stdout.toString('utf8'));
  } catch {
    return undefined;
  }
}

const isId = (v) => Number.isSafeInteger(v) && v > 0;
const jobsAnswer = api(`repos/${repo}/actions/runs/${runId}/attempts/${attempt}/jobs?per_page=100`);
const jobs = jobsAnswer?.jobs;
if (
  !Array.isArray(jobs) ||
  jobsAnswer.total_count !== jobs.length ||
  !jobs.every((j) => j !== null && typeof j === 'object' && isId(j.id) && typeof j.status === 'string' && typeof j.name === 'string' && (j.conclusion === null || typeof j.conclusion === 'string'))
) {
  fail('the jobs answer is malformed');
}

// The closed status rule first, so nothing is fetched for a run in an unknown state.
const unfinished = jobs.filter((j) => j.status !== 'completed');
for (const j of unfinished) {
  if (!(unfinished.length === 1 && j.name === 'scan')) fail(`job ${j.id} (${j.name}) is ${j.status}, not finished`);
}
for (const j of jobs) {
  if (j.status === 'completed' && !MUST_LOG.includes(j.conclusion) && !MAY_LACK.includes(j.conclusion)) {
    fail(`job ${j.id} has conclusion ${j.conclusion} (not in the closed list)`);
  }
}

mkdirSync(join(dir, 'logs'), { recursive: true });
mkdirSync(join(dir, 'artifacts'), { recursive: true });
const lines = [];
let fetched = 0;
let missing = 0;
for (const j of jobs) {
  if (j.status !== 'completed') {
    lines.push(`fetch-run-logs: not finished: ${j.name} (job ${j.id})`);
    continue;
  }
  const r = gh(['api', '--allow-escape-sequences', `repos/${repo}/actions/jobs/${j.id}/logs`]);
  if (r.status === 0) {
    writeFileSync(join(dir, 'logs', `${j.id}.txt`), r.stdout);
    fetched++;
    continue;
  }
  const err = (r.stderr ?? Buffer.alloc(0)).toString('utf8');
  if (MAY_LACK.includes(j.conclusion) && /\bHTTP 404\b/.test(err)) {
    lines.push(`fetch-run-logs: no log: ${j.name} (${j.conclusion}, job ${j.id})`);
    missing++;
    continue;
  }
  process.stderr.write(err);
  fail(`job ${j.id} (${j.name}, ${j.conclusion}): log fetch failed`);
}

const artifactsAnswer = api(`repos/${repo}/actions/runs/${runId}/artifacts?per_page=100`);
const artifacts = artifactsAnswer?.artifacts;
if (!Array.isArray(artifacts) || artifactsAnswer.total_count !== artifacts.length || !artifacts.every((a) => a !== null && typeof a === 'object' && typeof a.expired === 'boolean')) {
  fail('the artifacts answer is malformed');
}
if (artifacts.some((a) => !a.expired)) {
  const r = spawnSync('gh', ['run', 'download', runId, '--dir', join(dir, 'artifacts')], { stdio: ['ignore', 'inherit', 'pipe'] });
  if (r.status !== 0) {
    process.stderr.write(r.stderr ?? '');
    fail('gh run download failed');
  }
}

lines.push(`fetch-run-logs: ${fetched} job logs, ${missing} jobs without a log`);
process.stdout.write(`${lines.join('\n')}\n`);
