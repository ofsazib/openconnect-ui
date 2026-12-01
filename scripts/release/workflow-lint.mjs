#!/usr/bin/env node
// The release workflow lint (task 034 AC 5, AC 6, §8b; plan G2). Zero dependencies; Node >= 20;
// YAML is parsed by /usr/bin/ruby's Psych (`YAML.safe_load`: no aliases, no tags, no dates), never
// read as text, and checked here as JSON.
//
// usage: node scripts/release/workflow-lint.mjs <workflows dir>
// Directory entries (readdir + lstat, closed list): regular files named *.yml or *.yaml (GitHub
// runs both), each parsed; any other entry (another extension, a subdirectory, a symlink, a fifo)
// → `workflow-lint: <name>: not a known workflow file`.
// release.yml must match RELEASE exactly: top-level keys {name, on, permissions, concurrency,
// jobs}; `on` = {push: {tags: ["v*"]}} (an unquoted `on` parses as the key `true` and is refused);
// permissions = {}; the concurrency group; exactly the jobs of JOBS with their needs, permissions,
// `if` and concurrency; job keys in JOB_KEYS and step keys in STEP_KEYS (so no
// `continue-on-error`, no step `if`, no job-level `uses` / `secrets`); every `uses` an action of
// ACTIONS pinned to a 40-hex commit; no `run` holding `${{`. A string or key holding `secrets` or
// `github.token` (any case) passes only as one of TOKEN_SITES. Every other workflow file: no such
// string or key; a top-level `permissions` mapping; every value under any `permissions` key `read`
// or `none`; triggers only from OTHER_TRIGGERS (so no pull_request_target, workflow_run,
// schedule…).
// Prints `workflow-lint: <n> files ok`; else one `workflow-lint: <file>: <path>: <what>` line per
// problem. Exit: 0 ok; 1 any problem (an unparsable file included); 2 usage.
import { execFileSync } from 'node:child_process';
import { lstatSync, readdirSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import { join } from 'node:path';

const RUBY = '/usr/bin/ruby';
const PARSE =
  'require "yaml"; require "json"; ' +
  'print JSON.generate(YAML.safe_load(File.read(ARGV[0]), permitted_classes: [], permitted_symbols: [], aliases: false))';

const TOP_KEYS = ['name', 'on', 'permissions', 'concurrency', 'jobs'];
const ON = { push: { tags: ['v*'] } };
const CONCURRENCY = { group: 'release-${{ github.ref }}', 'cancel-in-progress': false };
const JOBS = {
  verify: { needs: [], permissions: { contents: 'read' }, if: "github.repository == 'ofsazib/openconnect-ui'" },
  build: { needs: ['verify'], permissions: { contents: 'read' } },
  cask: { needs: ['build', 'verify'], permissions: { contents: 'read' } },
  publish: { needs: ['build', 'cask', 'verify'], permissions: { contents: 'write' } },
  'install-test': { needs: ['cask', 'publish', 'verify'], permissions: { contents: 'read' } },
  tap: {
    needs: ['cask', 'install-test', 'verify'],
    permissions: { contents: 'read' },
    concurrency: { group: 'homebrew-tap', 'cancel-in-progress': false },
  },
  scan: {
    needs: ['build', 'cask', 'install-test', 'publish', 'tap', 'verify'],
    permissions: { actions: 'read', contents: 'read' },
    if: 'always()',
  },
};
const JOB_KEYS = ['name', 'runs-on', 'needs', 'permissions', 'timeout-minutes', 'strategy', 'outputs', 'steps', 'concurrency', 'if', 'env'];
const STEP_KEYS = ['name', 'id', 'uses', 'with', 'run', 'env', 'shell', 'working-directory'];
const ACTIONS = ['actions/checkout', 'actions/upload-artifact', 'actions/download-artifact'];
const TOKEN_WORD = /secrets|github\.token/i;
const OTHER_TRIGGERS = ['workflow_dispatch', 'pull_request', 'push'];

/** Where a token may appear in release.yml: [path pattern, exact value, extra check of the step]. */
const TOKEN_SITES = [
  {
    path: /^jobs\.tap\.steps\[\d+\]\.with\.token$/,
    value: '${{ secrets.TAP_TOKEN }}',
    step: (s) =>
      typeof s.uses === 'string' && s.uses.startsWith('actions/checkout@') && s.with?.repository === 'ofsazib/homebrew-tap',
  },
  { path: /^jobs\.(publish|scan)\.env\.GH_TOKEN$/, value: '${{ github.token }}' },
];

const problems = [];
const say = (file, path, what) => problems.push(`workflow-lint: ${file}: ${path || '(top)'}: ${what}`);

function parse(path) {
  return JSON.parse(execFileSync(RUBY, ['-e', PARSE, path], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }));
}

const isMap = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
const keyPath = (base, k) => (/^[A-Za-z0-9_-]+$/.test(k) ? (base ? `${base}.${k}` : k) : `${base}[${JSON.stringify(k)}]`);

/** Calls f(path, value, isKey) for every key and every scalar string under v. */
function walk(v, path, f) {
  if (Array.isArray(v)) v.forEach((x, i) => walk(x, `${path}[${i}]`, f));
  else if (isMap(v)) {
    for (const [k, x] of Object.entries(v)) {
      f(keyPath(path, k), k, true);
      walk(x, keyPath(path, k), f);
    }
  } else if (typeof v === 'string') f(path, v, false);
}

function stepAt(doc, path) {
  const m = /^jobs\.([A-Za-z0-9_-]+)\.steps\[(\d+)\]/.exec(path);
  return m ? doc.jobs?.[m[1]]?.steps?.[Number(m[2])] : undefined;
}

function checkTokens(file, doc, release) {
  walk(doc, '', (path, v, isKey) => {
    if (!TOKEN_WORD.test(v)) return;
    if (release && !isKey) {
      const site = TOKEN_SITES.find((s) => s.path.test(path) && s.value === v);
      if (site && (!site.step || site.step(stepAt(doc, path)))) return;
    }
    say(file, path, `a ${isKey ? 'key' : 'string'} naming a token is not allowed here`);
  });
}

const needsOf = (n) => (n === undefined ? [] : Array.isArray(n) ? n : [n]);

function checkRelease(file, doc) {
  if (!isMap(doc)) return say(file, '', 'not a mapping');
  for (const k of Object.keys(doc)) if (!TOP_KEYS.includes(k)) say(file, keyPath('', k), 'unknown top-level key');
  if (!isDeepStrictEqual(doc.on, ON)) say(file, 'on', 'the trigger must be exactly push of tags v*');
  if (!isDeepStrictEqual(doc.permissions, {})) say(file, 'permissions', 'top-level permissions must be {}');
  if (!isDeepStrictEqual(doc.concurrency, CONCURRENCY)) say(file, 'concurrency', 'must be release-${{ github.ref }}, not cancelling');
  if (!isMap(doc.jobs)) return say(file, 'jobs', 'missing');
  for (const name of Object.keys(doc.jobs)) if (!Object.hasOwn(JOBS, name)) say(file, keyPath('jobs', name), 'unknown job');
  for (const [name, spec] of Object.entries(JOBS)) {
    const job = doc.jobs[name];
    const p = keyPath('jobs', name);
    if (!isMap(job)) {
      say(file, p, 'missing job');
      continue;
    }
    for (const k of Object.keys(job)) if (!JOB_KEYS.includes(k)) say(file, keyPath(p, k), 'unknown job key');
    if (!isDeepStrictEqual([...needsOf(job.needs)].sort(), spec.needs)) say(file, `${p}.needs`, `must be exactly [${spec.needs.join(', ')}]`);
    if (!isDeepStrictEqual(job.permissions, spec.permissions)) say(file, `${p}.permissions`, `must be exactly ${JSON.stringify(spec.permissions)}`);
    if (job.if !== spec.if) say(file, `${p}.if`, spec.if ? `must be exactly ${spec.if}` : 'not allowed');
    if (!isDeepStrictEqual(job.concurrency, spec.concurrency)) {
      say(file, `${p}.concurrency`, spec.concurrency ? `must be exactly ${JSON.stringify(spec.concurrency)}` : 'not allowed');
    }
    if (!Array.isArray(job.steps) || job.steps.length === 0) {
      say(file, `${p}.steps`, 'missing');
      continue;
    }
    job.steps.forEach((step, i) => {
      const sp = `${p}.steps[${i}]`;
      if (!isMap(step)) return say(file, sp, 'not a mapping');
      for (const k of Object.keys(step)) if (!STEP_KEYS.includes(k)) say(file, keyPath(sp, k), 'unknown step key');
      if ('uses' in step) {
        const m = typeof step.uses === 'string' ? /^([^@]+)@([0-9a-f]{40})$/.exec(step.uses) : null;
        if (!m || !ACTIONS.includes(m[1])) say(file, `${sp}.uses`, 'not an allowed action pinned to a commit');
        if ('run' in step) say(file, sp, 'both uses and run');
      } else if (typeof step.run !== 'string') {
        say(file, sp, 'neither uses nor run');
      }
      if (typeof step.run === 'string' && step.run.includes('${{')) say(file, `${sp}.run`, 'an expression inside run (pass it through env)');
    });
  }
  checkTokens(file, doc, true);
}

function checkOther(file, doc) {
  if (!isMap(doc)) return say(file, '', 'not a mapping');
  checkTokens(file, doc, false);
  if (!isMap(doc.permissions)) say(file, 'permissions', 'a top-level permissions mapping is required');
  walk(doc, '', (path, v, isKey) => {
    if (!isKey && /(^|\.)permissions(\.|$|\[)/.test(path) && !['read', 'none'].includes(v)) {
      say(file, path, `permission '${v}' (only read or none)`);
    }
  });
  const on = doc.on;
  const triggers = typeof on === 'string' ? [on] : Array.isArray(on) ? on : isMap(on) ? Object.keys(on) : [];
  if (triggers.length === 0) say(file, 'on', 'no trigger');
  for (const t of triggers) if (!OTHER_TRIGGERS.includes(t)) say(file, keyPath('on', String(t)), 'trigger not allowed');
  for (const k of Object.keys(doc)) if (!TOP_KEYS.includes(k)) say(file, keyPath('', k), 'unknown top-level key');
}

const args = process.argv.slice(2);
if (args.length !== 1) {
  process.stderr.write('usage: node scripts/release/workflow-lint.mjs <workflows dir>\n');
  process.exit(2);
}
const dir = args[0];
let names;
try {
  names = readdirSync(dir).sort();
} catch (e) {
  process.stderr.write(`workflow-lint: cannot read ${dir}: ${e.message}\n`);
  process.exit(1);
}
let parsed = 0;
for (const name of names) {
  const st = lstatSync(join(dir, name));
  if (!st.isFile() || !/^[^/]+\.(yml|yaml)$/.test(name)) {
    problems.push(`workflow-lint: ${name}: not a known workflow file`);
    continue;
  }
  let doc;
  try {
    doc = parse(join(dir, name));
  } catch (e) {
    say(name, '', `does not parse: ${String(e.stderr || e.message).trim().split('\n')[0]}`);
    continue;
  }
  parsed++;
  if (name === 'release.yml') checkRelease(name, doc);
  else checkOther(name, doc);
}
if (!names.includes('release.yml')) problems.push('workflow-lint: release.yml is missing');
if (problems.length) {
  process.stderr.write(`${problems.join('\n')}\n`);
  process.exit(1);
}
process.stdout.write(`workflow-lint: ${parsed} files ok\n`);
