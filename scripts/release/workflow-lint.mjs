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
// jobs}; `on` = {push: {tags: ["v*"], branches: ["main"]}, workflow_dispatch: null} (no inputs, no other trigger or filter; an
// unquoted `on` parses as the key `true` and is refused); permissions = {}; the concurrency group;
// exactly the jobs of JOBS with their needs, permissions, `if` and concurrency; job keys in
// JOB_KEYS and step keys in STEP_KEYS (so no `continue-on-error`, no step `if`, no job-level
// `uses` / `secrets`); every `uses` an action of ACTIONS pinned to a 40-hex commit; no `run`
// holding `${{`.
// Reachability (task 034.04, §8b Guard A): each job's `if` must be a key of IF_EVENTS (the events
// it lets the job run on; any other `if` is refused); per trigger class (push-tag: a push of a v* tag;
// push-main: a push of main, task 034.05; workflow_dispatch), the jobs it reaches (the
// `if` allows the event and, unless the `if` is always(), every job of `needs` is reached) must be
// exactly TRIGGER_JOBS[trigger]; no job of TAG_ONLY (cask, publish, tap), no job with a `write`
// permission and no job holding a TOKEN_SITES `secrets.TAP_TOKEN` site is reached by
// push-main or workflow_dispatch. `dry-cask` must equal `cask` in steps, env, outputs, runs-on and
// timeout-minutes (the dry run audits the cask the tag run would publish).
// Cache steps (Guard B): the actions of CACHE_STEPS appear only in job `build`, each once, with
// exactly CACHE_STEPS' `with` (and `id`): the brew keg cache has no restore-keys, so only the
// exact key brew-cache.mjs computed can hit.
// Expressions (every file; plan G2, fix round 2): a string that is exactly one of TOKEN_SITES'
// values at its path (release.yml only) passes unparsed. Every other `${{ … }}` in a string, and
// the value of any `if` key that holds no `${{` (as a whole), is tokenized and checked by
// checkExpression, whose grammar is a closed list: string, number and true / false / null
// literals, the operators of OPERATORS, a name followed by `(` from FUNCTIONS, any other leading
// name from CONTEXTS, a `.<name>` after it; after `github` exactly `.<field>` with the field from
// GITHUB_FIELDS (`token` is not one). Anything else is refused: index syntax (`[`), `*`, an
// unknown character, an unterminated `${{` or string, an unknown function (toJSON included) or
// context (secrets, env, vars… included), a bare `github`. Names compare case-insensitively, as
// GitHub's do. A key holding `${{` or named `secrets` (any case) is refused. Limits: text outside
// `${{ }}` in a non-`if` string is not an expression and is not checked; property names after
// `matrix`, `needs` and `steps` are not checked.
// Runner images (release.yml only; task 034.01): RUNNERS is the closed list of GitHub-hosted macOS
// images, oldest first per arch. `build` runs on `${{ matrix.runner }}` with exactly two include rows
// {arch, runner} (arm64, x86_64), each runner the oldest RUNNERS image of its arch; `install-test`
// and `dry-install-test` run on `${{ matrix.runner }}` over exactly the build rows' runners; every
// other job runs on a RUNNERS name and has no strategy. Anything else (macos-latest, a name off the list, an array, another
// expression, another matrix or strategy key) is refused.
// brew-drift.yml (task 034.05) must deep-equal DRIFT (its one schedule and workflow_dispatch trigger,
// contents: read at the top and on its one job drift, its two steps); the first differing path is
// reported; the expression rules above still apply. Every other workflow file: those rules with no
// TOKEN_SITES; a top-level `permissions` mapping;
// every value under any `permissions` key `read` or `none`; triggers only from OTHER_TRIGGERS (so
// no pull_request_target, workflow_run, schedule…); every step `uses` an action of OTHER_ACTIONS
// (actions/checkout) pinned to a 40-hex commit and no job-level `uses`, so no step outside
// release.yml's `build` job declares a cache action (task 034.04). What the commands of a `run`
// step, or the code an action downloads at run time, do is not checked here. The one exception
// (task 047, G1): check.yml must have job `coverage`, and that job must deep-equal COVERAGE (its
// one codecov/codecov-action step pinned to a commit, tokenless, contents: read, fail_ci_if_error
// false, `if` CHECK_IF; no needs, env or continue-on-error); the first differing path is reported.
// check.yml's `on` must deep-equal CHECK_ON (workflow_dispatch, pull_request, and push with exactly
// branches [dev]: no main, no tags, no branches-ignore or other filter, no other trigger), and every
// check.yml job's `if` must be exactly CHECK_IF (a pull_request run, or a run on refs/heads/dev or a
// refs/heads/task/ branch), so no check.yml job runs on refs/heads/main or a tag, the only refs a
// tag run of release.yml restores caches from (GitHub: its own ref and the default branch, main).
// That holds for check.yml only; another workflow file may still run on main (OTHER_TRIGGERS).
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
const ON = { push: { tags: ['v*'], branches: ['main'] }, workflow_dispatch: null };
const CONCURRENCY = { group: 'release-${{ github.ref }}', 'cancel-in-progress': false };
const VERIFY_IF = "github.repository == 'ofsazib/openconnect-ui'";
const PUSH_IF = "github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')";
const DISPATCH_IF = "github.event_name == 'workflow_dispatch'";
const JOBS = {
  verify: { needs: [], permissions: { contents: 'read' }, if: VERIFY_IF },
  build: { needs: ['verify'], permissions: { contents: 'read' } },
  cask: { needs: ['build', 'verify'], permissions: { contents: 'read' }, if: PUSH_IF },
  publish: { needs: ['build', 'cask', 'verify'], permissions: { contents: 'write' }, if: PUSH_IF },
  'install-test': { needs: ['cask', 'publish', 'verify'], permissions: { contents: 'read' }, if: PUSH_IF },
  tap: {
    needs: ['cask', 'install-test', 'verify'],
    permissions: { contents: 'read' },
    if: PUSH_IF,
    concurrency: { group: 'homebrew-tap', 'cancel-in-progress': false },
  },
  'dry-cask': { needs: ['build', 'verify'], permissions: { contents: 'read' }, if: DISPATCH_IF },
  'dry-install-test': { needs: ['build', 'dry-cask', 'verify'], permissions: { contents: 'read' }, if: DISPATCH_IF },
  scan: {
    needs: ['build', 'cask', 'dry-cask', 'dry-install-test', 'install-test', 'publish', 'tap', 'verify'],
    permissions: { actions: 'read', contents: 'read' },
    if: 'always()',
  },
};
/** The trigger classes of ON (closed): a push of a v* tag, a push of main (task 034.05), a dispatch. */
const CLASSES = ['push-tag', 'push-main', 'workflow_dispatch'];
/** The trigger classes each allowed job `if` lets a job run on (closed: any other `if` is refused). */
const IF_EVENTS = new Map([
  [undefined, CLASSES],
  [VERIFY_IF, CLASSES],
  [PUSH_IF, ['push-tag']],
  [DISPATCH_IF, ['workflow_dispatch']],
  ['always()', CLASSES],
]);
/** The jobs each trigger class reaches (sorted), and the jobs only a tag push may reach. */
const TRIGGER_JOBS = {
  'push-tag': ['build', 'cask', 'install-test', 'publish', 'scan', 'tap', 'verify'],
  'push-main': ['build', 'scan', 'verify'],
  workflow_dispatch: ['build', 'dry-cask', 'dry-install-test', 'scan', 'verify'],
};
/** The classes that must never reach a tag-only job, a write permission or the TAP_TOKEN job. */
const NO_PUBLISH = ['push-main', 'workflow_dispatch'];
const TAG_ONLY = ['cask', 'publish', 'tap'];
/** Keys of `dry-cask` that must equal `cask`'s. */
const DRY_CASK_SAME = ['steps', 'env', 'outputs', 'runs-on', 'timeout-minutes'];
/** The cache actions: only in job `build`, each once, with exactly this `with` (and `id`). */
const CACHE_STEPS = {
  'actions/cache/restore': { id: 'brew-restore', with: { key: '${{ steps.brew-key.outputs.key }}', path: '.ocui-brew-cache' } },
  'actions/cache/save': { id: undefined, with: { key: '${{ steps.brew-key.outputs.key }}', path: '.ocui-brew-cache' } },
  'Swatinem/rust-cache': { id: undefined, with: { key: '${{ matrix.arch }}-${{ steps.brew-key.outputs.class }}', 'cache-bin': 'false' } },
};
const MATRIX_JOBS = ['build', 'install-test', 'dry-install-test'];
const JOB_KEYS = ['name', 'runs-on', 'needs', 'permissions', 'timeout-minutes', 'strategy', 'outputs', 'steps', 'concurrency', 'if', 'env'];
const STEP_KEYS = ['name', 'id', 'uses', 'with', 'run', 'env', 'shell', 'working-directory'];
const ACTIONS = ['actions/checkout', 'actions/upload-artifact', 'actions/download-artifact', ...Object.keys(CACHE_STEPS)];
/** The actions a workflow file other than release.yml may use (closed list). */
const OTHER_ACTIONS = ['actions/checkout'];
/** Expression grammar (checkExpression): the closed lists. Names are compared lower-cased. */
const CONTEXTS = ['github', 'matrix', 'needs', 'steps'];
const GITHUB_FIELDS = ['ref', 'ref_name', 'repository', 'run_number', 'run_id', 'sha', 'event_name'];
const FUNCTIONS = ['always', 'success', 'failure', 'cancelled', 'contains', 'startswith', 'endswith', 'format', 'join', 'hashfiles'];
const LITERALS = ['true', 'false', 'null'];
const OPERATORS = ['==', '!=', '<=', '>=', '&&', '||', '<', '>', '!', '.', '(', ')', ','];
const OTHER_TRIGGERS = ['workflow_dispatch', 'pull_request', 'push'];
/** check.yml's triggers, parsed (task 047, G1 round 2): exactly these; no push to main, no tags. */
const CHECK_ON = { workflow_dispatch: null, pull_request: null, push: { branches: ['dev'] } };
/** The `if` of every check.yml job (task 047, G1 round 2): a dispatch runs only on dev or a task branch. */
const CHECK_IF = "github.event_name == 'pull_request' || github.ref == 'refs/heads/dev' || startsWith(github.ref, 'refs/heads/task/')";
/** GitHub-hosted macOS images a release job may run on (closed list; actions/runner-images README), oldest first within each arch. */
const RUNNERS = [
  ['macos-15', 'arm64'],
  ['macos-15-intel', 'x86_64'],
  ['macos-26', 'arm64'],
  ['macos-26-intel', 'x86_64'],
];
const MATRIX_RUNNER = '${{ matrix.runner }}';
/** brew-drift.yml, parsed (task 034.05): the whole file must equal this object. */
const DRIFT = {
  name: 'brew-drift',
  on: { schedule: [{ cron: '23 6 * * 1' }], workflow_dispatch: null },
  permissions: { contents: 'read' },
  jobs: {
    drift: {
      'runs-on': 'ubuntu-24.04',
      'timeout-minutes': 10,
      permissions: { contents: 'read' },
      steps: [
        { uses: 'actions/checkout@11d5960a326750d5838078e36cf38b85af677262', with: { 'persist-credentials': false } },
        { name: "compare the lock with Homebrew's stable versions", run: 'node scripts/release/brew-lock.mjs --drift' },
      ],
    },
  },
};

/**
 * check.yml's job coverage, parsed (task 047, guard G1): the whole job must equal this object. It
 * holds the one action outside release.yml other than actions/checkout: codecov/codecov-action
 * pinned to the v7.1.1 commit, tokenless (no token, no use_oidc, no env), contents: read, and
 * fail_ci_if_error false, so a failed upload never fails the job; its `if` is CHECK_IF.
 */
const COVERAGE = {
  if: CHECK_IF,
  'runs-on': 'macos-latest',
  'timeout-minutes': 45,
  permissions: { contents: 'read' },
  steps: [
    { uses: 'actions/checkout@11d5960a326750d5838078e36cf38b85af677262', with: { 'persist-credentials': false } },
    { name: 'install the pinned host tools (as in app)', run: 'make host-tools' },
    { name: 'unit and integration tests under cargo llvm-cov (lcov; no 80 % gate)', run: 'bash scripts/app-test.sh --lcov lcov.info' },
    {
      name: 'upload to Codecov (tokenless; never fails the job)',
      uses: 'codecov/codecov-action@303a32d7a59b442fa8d48b6a1cc6825c09c847a5',
      with: { files: 'lcov.info', disable_search: true, fail_ci_if_error: false },
    },
  ],
};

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

/** Tokens of one expression: {t: 'str' | 'num' | 'name' | 'op', v}; throws on anything else. */
function tokenize(src) {
  const out = [];
  let i = 0;
  while (i < src.length) {
    const c = src[i];
    if (c === ' ' || c === '\t' || c === '\n' || c === '\r') {
      i++;
      continue;
    }
    if (c === "'") {
      let j = i + 1;
      for (;;) {
        if (j >= src.length) throw new Error('an unterminated string');
        if (src[j] === "'" && src[j + 1] === "'") j += 2;
        else if (src[j] === "'") break;
        else j++;
      }
      out.push({ t: 'str', v: src.slice(i, j + 1) });
      i = j + 1;
      continue;
    }
    const rest = src.slice(i);
    const num = /^(0x[0-9a-fA-F]+|[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?)/.exec(rest);
    if (num) {
      out.push({ t: 'num', v: num[0] });
      i += num[0].length;
      continue;
    }
    const name = /^[A-Za-z_][A-Za-z0-9_-]*/.exec(rest);
    if (name) {
      out.push({ t: 'name', v: name[0] });
      i += name[0].length;
      continue;
    }
    const op = OPERATORS.find((o) => rest.startsWith(o));
    if (op === undefined) throw new Error(`'${c}' is not part of the allowed grammar`);
    out.push({ t: 'op', v: op });
    i += op.length;
  }
  return out;
}

/** Throws (with the reason) unless every name of the expression `src` is allowed. */
function checkExpression(src) {
  const toks = tokenize(src);
  toks.forEach((tok, i) => {
    if (tok.t !== 'name') return;
    if (toks[i - 1]?.t === 'op' && toks[i - 1].v === '.') return; // a property name, checked by its owner
    const name = tok.v.toLowerCase();
    const next = toks[i + 1];
    if (next?.t === 'op' && next.v === '(') {
      if (!FUNCTIONS.includes(name)) throw new Error(`function ${tok.v}() is not allowed`);
      return;
    }
    if (LITERALS.includes(name)) return;
    if (!CONTEXTS.includes(name)) throw new Error(`context ${tok.v} is not allowed`);
    if (name !== 'github') return;
    const field = toks[i + 2];
    if (!(next?.t === 'op' && next.v === '.' && field?.t === 'name')) throw new Error('github must be read as github.<field>');
    if (!GITHUB_FIELDS.includes(field.v.toLowerCase())) throw new Error(`github.${field.v} is not allowed here`);
  });
}

/** The `${{ … }}` bodies of a string, in order; throws on an unterminated one. */
function expressionsOf(s) {
  const out = [];
  let i = s.indexOf('${{');
  while (i !== -1) {
    let j = i + 3;
    let inStr = false;
    for (;;) {
      if (j >= s.length) throw new Error('an unterminated ${{');
      if (s[j] === "'") inStr = !inStr;
      else if (!inStr && s[j] === '}' && s[j + 1] === '}') break;
      j++;
    }
    out.push(s.slice(i + 3, j));
    i = s.indexOf('${{', j + 2);
  }
  return out;
}

function checkExpressions(file, doc, release) {
  walk(doc, '', (path, v, isKey) => {
    if (isKey) {
      if (v.includes('${{') || v.toLowerCase() === 'secrets') say(file, path, 'a key holding an expression or named secrets is not allowed');
      return;
    }
    if (release) {
      const site = TOKEN_SITES.find((s) => s.path.test(path) && s.value === v);
      if (site && (!site.step || site.step(stepAt(doc, path)))) return;
    }
    try {
      const bodies = /(^|\.)if$/.test(path) && !v.includes('${{') ? [v] : expressionsOf(v);
      for (const b of bodies) checkExpression(b);
    } catch (e) {
      say(file, path, `expression refused: ${e.message}`);
    }
  });
}

const needsOf = (n) => (n === undefined ? [] : Array.isArray(n) ? n : [n]);

function checkRelease(file, doc) {
  if (!isMap(doc)) return say(file, '', 'not a mapping');
  for (const k of Object.keys(doc)) if (!TOP_KEYS.includes(k)) say(file, keyPath('', k), 'unknown top-level key');
  if (!isDeepStrictEqual(doc.on, ON)) say(file, 'on', 'the trigger must be exactly push of tags v* and of branch main, and workflow_dispatch (no inputs)');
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
  checkRunners(file, doc.jobs);
  checkReach(file, doc.jobs);
  checkCacheSteps(file, doc.jobs);
  const cask = doc.jobs.cask;
  const dry = doc.jobs['dry-cask'];
  if (isMap(cask) && isMap(dry)) {
    for (const k of DRY_CASK_SAME) if (!isDeepStrictEqual(dry[k], cask[k])) say(file, `jobs.dry-cask.${k}`, `must equal jobs.cask.${k}`);
  }
  checkExpressions(file, doc, true);
}

/** Guard A: the jobs each trigger reaches, from each job's `if` (IF_EVENTS) and `needs`. */
function checkReach(file, jobs) {
  const names = Object.keys(jobs).filter((n) => isMap(jobs[n]));
  for (const n of names) {
    if (!IF_EVENTS.has(jobs[n].if)) say(file, keyPath(keyPath('jobs', n), 'if'), `${JSON.stringify(jobs[n].if)} is not in IF_EVENTS`);
  }
  const tapTokenJobs = names.filter((n) =>
    (jobs[n].steps ?? []).some((st) => isMap(st) && isMap(st.with) && st.with.token === '${{ secrets.TAP_TOKEN }}'),
  );
  for (const event of CLASSES) {
    const reached = new Set();
    for (let changed = true; changed; ) {
      changed = false;
      for (const n of names) {
        if (reached.has(n)) continue;
        const events = IF_EVENTS.get(jobs[n].if) ?? [];
        if (!events.includes(event)) continue;
        if (jobs[n].if !== 'always()' && !needsOf(jobs[n].needs).every((x) => reached.has(x))) continue;
        reached.add(n);
        changed = true;
      }
    }
    const got = [...reached].sort();
    if (!isDeepStrictEqual(got, TRIGGER_JOBS[event])) say(file, 'jobs', `${event} reaches [${got.join(', ')}], not [${TRIGGER_JOBS[event].join(', ')}]`);
    if (!NO_PUBLISH.includes(event)) continue;
    for (const n of got) {
      const p = keyPath('jobs', n);
      if (TAG_ONLY.includes(n)) say(file, p, `${event} reaches a tag-only job`);
      if (Object.values(isMap(jobs[n].permissions) ? jobs[n].permissions : {}).includes('write')) say(file, `${p}.permissions`, `${event} reaches a job with a write permission`);
      if (tapTokenJobs.includes(n)) say(file, p, `${event} reaches the TAP_TOKEN job`);
    }
  }
}

/** Guard B: cache actions only in build, each once, with exactly CACHE_STEPS' inputs. */
function checkCacheSteps(file, jobs) {
  for (const [name, job] of Object.entries(jobs)) {
    if (!isMap(job) || !Array.isArray(job.steps)) continue;
    const seen = new Set();
    job.steps.forEach((step, i) => {
      const m = isMap(step) && typeof step.uses === 'string' ? /^([^@]+)@/.exec(step.uses) : null;
      const action = m?.[1];
      if (!action || !Object.hasOwn(CACHE_STEPS, action)) return;
      const sp = `${keyPath('jobs', name)}.steps[${i}]`;
      if (name !== 'build') return say(file, `${sp}.uses`, `${action} is allowed only in job build`);
      if (seen.has(action)) say(file, `${sp}.uses`, `${action} appears more than once`);
      seen.add(action);
      const spec = CACHE_STEPS[action];
      if (!isDeepStrictEqual(step.with, spec.with)) say(file, `${sp}.with`, `must be exactly ${JSON.stringify(spec.with)}`);
      if (step.id !== spec.id) say(file, `${sp}.id`, spec.id ? `must be exactly ${spec.id}` : 'not allowed');
    });
  }
}

const archOf = (image) => RUNNERS.find(([name]) => name === image)?.[1];
const oldest = (arch) => RUNNERS.find(([, a]) => a === arch)[0];
const sameKeys = (o, keys) => isMap(o) && isDeepStrictEqual(Object.keys(o).sort(), [...keys].sort());

/** The runner rules of release.yml (header): every unmatched shape is a problem. */
function checkRunners(file, jobs) {
  let buildRunners = null;
  const build = jobs.build;
  if (isMap(build)) {
    if (build['runs-on'] !== MATRIX_RUNNER) say(file, 'jobs.build.runs-on', `must be exactly ${MATRIX_RUNNER}`);
    const rows = build.strategy?.matrix?.include;
    if (!sameKeys(build.strategy, ['matrix']) || !sameKeys(build.strategy.matrix, ['include']) || !Array.isArray(rows) || rows.length !== 2 || !rows.every((r) => sameKeys(r, ['arch', 'runner']))) {
      say(file, 'jobs.build.strategy', 'must be exactly matrix.include rows {arch, runner} for arm64 and x86_64');
    } else if (!isDeepStrictEqual(rows.map((r) => r.arch).sort(), ['arm64', 'x86_64'])) {
      say(file, 'jobs.build.strategy.matrix.include', 'must hold arch arm64 and arch x86_64 once each');
    } else {
      let ok = true;
      rows.forEach((r, i) => {
        const p = `jobs.build.strategy.matrix.include[${i}].runner`;
        const arch = archOf(r.runner);
        if (arch === undefined) say(file, p, `${r.runner} is not an image of RUNNERS`);
        else if (arch !== r.arch) say(file, p, `${r.runner} runs ${arch}, not ${r.arch}`);
        else if (r.runner !== oldest(r.arch)) say(file, p, `${r.runner} is not the oldest ${r.arch} image of RUNNERS (${oldest(r.arch)})`);
        else return;
        ok = false;
      });
      if (ok) buildRunners = rows.map((r) => r.runner).sort();
    }
  }
  for (const name of ['install-test', 'dry-install-test']) {
    const it = jobs[name];
    if (!isMap(it)) continue;
    if (it['runs-on'] !== MATRIX_RUNNER) say(file, `jobs.${name}.runs-on`, `must be exactly ${MATRIX_RUNNER}`);
    const list = it.strategy?.matrix?.runner;
    const want = buildRunners ?? ['arm64', 'x86_64'].map(oldest).sort();
    if (!sameKeys(it.strategy, ['matrix']) || !sameKeys(it.strategy.matrix, ['runner']) || !Array.isArray(list) || !isDeepStrictEqual([...list].sort(), want)) {
      say(file, `jobs.${name}.strategy.matrix.runner`, `must be exactly the build runners [${want.join(', ')}]`);
    }
  }
  for (const [name, job] of Object.entries(jobs)) {
    if (MATRIX_JOBS.includes(name) || !isMap(job)) continue;
    const p = keyPath('jobs', name);
    const r = job['runs-on'];
    if (typeof r !== 'string' || archOf(r) === undefined) say(file, `${p}.runs-on`, `${typeof r === 'string' ? r : JSON.stringify(r)} is not an image of RUNNERS`);
    if ('strategy' in job) say(file, `${p}.strategy`, 'not allowed');
  }
}

/** The first path at which `got` differs from `want` (null when equal). */
function firstDiff(got, want, path) {
  if (isMap(want)) {
    if (!isMap(got)) return path || '(top)';
    for (const k of new Set([...Object.keys(want), ...Object.keys(got)])) {
      if (!Object.hasOwn(want, k) || !Object.hasOwn(got, k)) return keyPath(path, k);
      const d = firstDiff(got[k], want[k], keyPath(path, k));
      if (d) return d;
    }
    return null;
  }
  if (Array.isArray(want)) {
    if (!Array.isArray(got)) return path;
    for (let i = 0; i < Math.max(got.length, want.length); i++) {
      if (i >= got.length || i >= want.length) return `${path}[${i}]`;
      const d = firstDiff(got[i], want[i], `${path}[${i}]`);
      if (d) return d;
    }
    return null;
  }
  return isDeepStrictEqual(got, want) ? null : path;
}

function checkDrift(file, doc) {
  checkExpressions(file, doc, false);
  const d = firstDiff(doc, DRIFT, '');
  if (d) say(file, d === '(top)' ? '' : d, 'brew-drift.yml must equal the lint\'s DRIFT (one weekly schedule and workflow_dispatch, contents: read, one job drift running brew-lock.mjs --drift)');
}

function checkOther(file, doc) {
  if (!isMap(doc)) return say(file, '', 'not a mapping');
  checkExpressions(file, doc, false);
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
  const jobs = isMap(doc.jobs) ? doc.jobs : {};
  if (file === 'check.yml') {
    // G1 round 2 (task 047): the trigger set is exactly CHECK_ON; any other shape is refused.
    const d = firstDiff(on, CHECK_ON, 'on');
    if (d) say(file, d, 'check.yml triggers must equal the lint\'s CHECK_ON (workflow_dispatch, pull_request, push to branches [dev] only: no main, tags or other filter)');
    if (!Object.hasOwn(jobs, 'coverage')) say(file, 'jobs.coverage', 'the coverage job is missing');
  }
  for (const [name, job] of Object.entries(jobs)) {
    const p = keyPath('jobs', name);
    if (file === 'check.yml' && name !== 'coverage' && !(isMap(job) && job.if === CHECK_IF)) {
      // G1 round 2: every check.yml job carries exactly CHECK_IF (coverage through COVERAGE).
      say(file, `${p}.if`, `must be exactly ${CHECK_IF}`);
    }
    if (file === 'check.yml' && name === 'coverage') {
      // G1 (task 047): the job equals COVERAGE exactly; its steps skip the OTHER_ACTIONS check below.
      const d = firstDiff(job, COVERAGE, p);
      if (d) say(file, d, "the coverage job must equal the lint's COVERAGE (codecov/codecov-action at its pinned commit, tokenless, contents: read, fail_ci_if_error false, if CHECK_IF, no needs, env or continue-on-error)");
      continue;
    }
    if (!isMap(job)) continue;
    if ('uses' in job) say(file, `${p}.uses`, 'a job-level uses (reusable workflow) is not allowed');
    (Array.isArray(job.steps) ? job.steps : []).forEach((step, i) => {
      if (!isMap(step) || !('uses' in step)) return;
      const m = typeof step.uses === 'string' ? /^([^@]+)@([0-9a-f]{40})$/.exec(step.uses) : null;
      if (!m || !OTHER_ACTIONS.includes(m[1])) say(file, `${p}.steps[${i}].uses`, 'not an allowed action pinned to a commit');
    });
  }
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
  else if (name === 'brew-drift.yml') checkDrift(name, doc);
  else checkOther(name, doc);
}
if (!names.includes('release.yml')) problems.push('workflow-lint: release.yml is missing');
if (problems.length) {
  process.stderr.write(`${problems.join('\n')}\n`);
  process.exit(1);
}
process.stdout.write(`workflow-lint: ${parsed} files ok\n`);
