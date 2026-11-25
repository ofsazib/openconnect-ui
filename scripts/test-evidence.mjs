#!/usr/bin/env node
// May the reviewer reuse the implementer's test run?
//
// usage: node scripts/test-evidence.mjs check --app <component> --task-doc <path>
//
// Reads `<component>/.test-evidence.json` and the runner's raw report next to it (written only by
// scripts/write-test-evidence.mjs, called by the component's test targets) and prints three lines:
//
//     reuse: yes|no
//     reason: <the first condition that fails, or "all seven conditions hold">
//     retried: <tests whose raw result records more than one attempt, "; "-separated; empty if none>
//
// Exit 0 for yes, 1 for no, 2 for a usage error. Any other error while checking (an unreadable
// file, no `git` on PATH) prints `reuse: no` with `reason: <error> (checker error)` and exits 1.
// Yes only when all seven conditions hold, in order:
//
// 1. the report exists, parses as JSON and has exactly the schema-1 fields (FIELDS), each with its
//    type;
// 2. its `app` is `--app`;
// 3. its `head` is HEAD, or an ancestor of HEAD where every path HEAD changes since (`git diff
//    --no-renames -z --name-only`, so a rename lists both paths) is one of the task's own log
//    files: `<docs.tasks>/[<done>/]<phase>/<id>-log-<name>.md`, `<id>` the task doc's `task:`;
// 4. `clean_before` and `clean_after` are true and the tree is clean now;
// 5. the raw report (`.test-evidence-raw.xml`: JUnit XML, or `.test-evidence-raw.json`: a
//    Vitest/Jest JSON report) exists, matches `raw_sha256` and parses; the failures and errors
//    counted from its per-test entries are 0 (summary fields are never read); `runner_exit` is 0,
//    or the runner's "no tests" exit (RUNNERS) with 0 tests;
// 6. coverage: `mode` `full` (the whole suite ran) always covers; any other mode must be one of
//    the pack's `modes` (PACKS), with the pack's `selection` when it names one, the pack's `state`
//    file still matching `state_sha256` when it names one, and, when the pack checks `files`, the
//    component's paths changed against the merge-base with origin/<vcs.base> (working tree
//    included; the working tree alone when that diff is empty) a subset of `files`. A pack with
//    no row proves coverage only with `full`;
// 7. the task doc's frontmatter has `security_sensitive: false` and `data_loss: false`, each on one
//    unindented line (indented lines continue the key above them; see `frontmatter`).
//
// For a component whose pack has a `preflight` row it then prints the preflight block: may the
// reviewer skip its own preflight run because the implementer's `preflight FULL=1` holds here?
//
//     preflight-reuse: yes|no
//     preflight-reason: <the first preflight condition that fails, escaped, or "all seven conditions hold">
//     preflight-runtime: <the run's last line, escaped; empty on no>
//     preflight-claims: <the number of the run's claims; empty on no>
//       <one claim per line, escaped, two-space indent; only on yes>
//
// Escaped (the reason, the runtime line and each claim): a backslash doubled, and each character
// of Unicode category Cc, Zl, Zp or Cs written as `\uXXXX`, so one claim is one line. The exit
// status stays the three lines'. It reads `<component>/.test-evidence-preflight.json` (written by
// the pack's preflight script, every mode) and says yes only when all seven conditions hold:
//
// 1. the report exists, parses as JSON and has exactly the PREFLIGHT_FIELDS, each with its type;
// 2. its `mode` is `full`, or `scoped` while `.claude/state/run-level` says `quick`;
// 3. its `head` passes condition 3 above;
// 4. `head_after` is `head`, and every path in `dirty_before`, `dirty_after` and `git status
//    --porcelain=v1 -z --untracked-files=all --no-renames` now is one of the task's own log files;
// 5. `exit` is 0 and `steps_passed` is exactly 1 to the pack's `steps` (a scoped run: holds the
//    pack's `scopedAlways`);
// 6. `state_sha256` is the pack's preflight `state` file's SHA-256 now when it and its `stateOk`
//    stamp exist, null when either is missing;
// 7. as condition 7 above.
//
// For a component whose pack has an `e2e` row it then prints four lines for the implementer's
// `e2e-related` run, from `<component>/.test-evidence-e2e.json` and its copy of Playwright's JSON
// report, `.test-evidence-e2e-raw.json` (written only by that target):
//
//     e2e-reuse: yes|no
//     e2e-reason: <the first e2e condition that fails, or "all six e2e conditions hold">
//     e2e-projects: <the run's projects, space-separated; empty on no>
//     e2e-allowed-skips: <the run's allowed skip lines, "; "-separated; empty on no>
//
// Yes only when all six e2e conditions hold, in order:
// 1. the e2e report has exactly E2E_FIELDS, each with its type, `app` the component, `mode`
//    `e2e-related`, `runner` `playwright`, `raw_report` `.test-evidence-e2e-raw.json`;
// 2. its `head` passes condition 3 above;
// 3. `clean_before` and `clean_after` are true and the tree is clean now;
// 4. the raw copy exists, matches `raw_sha256` and is a Playwright report whose `stats.unexpected`
//    and `stats.flaky` are 0 and whose `errors` is empty; `runner_exit` and `check_exit` are 0;
// 5. `e2e_args` is empty, `projects` is not, `base` is today's merge-base of origin/<vcs.base>
//    and HEAD, and the component's changed paths (condition 6 above) are a subset of `files`;
// 6. condition 7 above.
// Any error in a block prints its `-reuse: no` with `(checker error)` and leaves the rest as is.
//
// Zero dependencies; Node >= 20; runs on the host. It runs git, nothing else.
import { createHash } from 'node:crypto';
import { readFileSync, statSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';
import { loadProject, repoRoot } from './lib/project.mjs';

// ---------------------------------------------------------------------------------------------
// PER-PACK FACTS. One row per pack whose test targets write evidence with a selection narrower
// than the whole suite (any pack may write `mode: full`, which needs no row).
//   modes      the modes whose coverage condition 6 can check
//   selection  the only `selection` with a baseline to check coverage against (null: any)
//   state      the selection's data file, unchanged since the run (null: none)
//   files      the run's `files` must cover the component's changed paths
//   preflight  the pack's preflight script writes `.test-evidence-preflight.json`:
//              steps (all of them, numbered 1..steps), scopedAlways (a scoped run's fixed steps),
//              state + stateOk (the data file and the stamp that says it is complete)
//   e2e        the pack's `e2e-related` target writes `.test-evidence-e2e.json` (Playwright)
const PACKS = {
  'python-fastapi': {
    modes: ['related', 'baseline'], selection: 'testmon', state: '.testmondata', files: false,
    preflight: { steps: 9, scopedAlways: [1, 2, 8, 9], state: '.testmondata', stateOk: '.testmondata.ok' },
  },
  'react-vite': { modes: ['related'], selection: null, state: null, files: true, e2e: true },
};
// The runner's exit status for "no tests collected", accepted with 0 tests in the raw report.
const RUNNERS = { pytest: { noTestsExit: 5 } };
// ---------------------------------------------------------------------------------------------

export const REPORT = '.test-evidence.json';
export const RAW_NAMES = ['.test-evidence-raw.xml', '.test-evidence-raw.json'];
const FIELDS = {
  schema_version: 'int', app: 'str', mode: 'str', selection: 'str', head: 'str', clean_before: 'bool',
  clean_after: 'bool', started_at: 'str', finished_at: 'str', runner: 'str', runner_exit: 'int', workers: 'str',
  raw_report: 'str', raw_sha256: 'str', files: 'list', state_sha256: 'str',
};
const NULLABLE = new Set(['state_sha256']);
const PREFLIGHT_REPORT = '.test-evidence-preflight.json';
const PREFLIGHT_FIELDS = {
  schema_version: 'int', mode: 'str', head: 'str', head_after: 'str', dirty_before: 'list', dirty_after: 'list',
  exit: 'int', steps_passed: 'list', runtime_line: 'str', claims: 'list', state_sha256: 'str',
};
const PREFLIGHT_ITEMS = { dirty_before: 'str', dirty_after: 'str', steps_passed: 'int', claims: 'str' };
const E2E_REPORT = '.test-evidence-e2e.json';
const E2E_RAW = '.test-evidence-e2e-raw.json';
const E2E_FIELDS = {
  schema_version: 'int', app: 'str', mode: 'str', head: 'str', base: 'str', clean_before: 'bool', clean_after: 'bool',
  started_at: 'str', finished_at: 'str', runner: 'str', runner_exit: 'int', check_exit: 'int', e2e_args: 'str',
  files: 'list', projects: 'list', allowed_skips: 'list', raw_report: 'str', raw_sha256: 'str',
};
const FLAGS = ['security_sensitive', 'data_loss'];

class No extends Error {}

const typeOf = (v) => (v === null ? 'null' : Array.isArray(v) ? 'list' : typeof v === 'boolean' ? 'bool'
  : typeof v === 'string' ? 'str' : Number.isInteger(v) ? 'int' : typeof v === 'object' ? 'dict' : typeof v);
const repr = (v) => (v === null || v === undefined ? 'None' : typeof v === 'string' ? `'${v}'` : JSON.stringify(v));
const list = (a) => `[${a.map(repr).join(', ')}]`;
const isHex = (v, n) => typeof v === 'string' && v.length === n && /^[0-9a-f]*$/.test(v);
const isIso = (v) => /^\d{4}-\d\d-\d\d[T ]\d\d:\d\d(:\d\d(\.\d+)?)?(Z|[+-]\d\d:?\d\d)?$/.test(v) && !Number.isNaN(Date.parse(v.replace(' ', 'T')));
const sha256 = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');
const isFile = (file) => { try { return statSync(file).isFile(); } catch { return false; } };

export class Checker {
  constructor(root, cfg) {
    this.root = root;
    this.cfg = cfg;
    this.base = `origin/${cfg.vcs.base}`;
  }

  git(...args) {
    const r = spawnSync('git', ['-c', 'core.quotepath=off', ...args], { cwd: this.root, maxBuffer: 1 << 28 });
    if (r.error) throw r.error;
    return { code: r.status, out: r.stdout.toString('utf8') };
  }

  /** Top-level `key: value` lines between the first two `---` lines; null when it doesn't parse.
   * An indented line continues the key above it; null when it comes before any key or continues a
   * FLAGS key (a flag is one plain line), and for a duplicate key or a line without a colon. */
  frontmatter(taskDoc) {
    let lines;
    try {
      lines = readFileSync(taskDoc, 'utf8').split(/\r\n|\n|\r/);
    } catch {
      return null;
    }
    const end = lines.indexOf('---', 1);
    if (lines[0] !== '---' || end < 0) return null;
    const values = {};
    let last = '';
    for (const line of lines.slice(1, end)) {
      if (!line.trim()) continue;
      if (/^\s/.test(line)) {
        if (!last || FLAGS.includes(last)) return null;
        continue;
      }
      const at = line.indexOf(':');
      const key = at < 0 ? '' : line.slice(0, at).trim();
      if (!key || Object.hasOwn(values, key)) return null;
      last = key;
      values[key] = line.slice(at + 1).split(' #')[0].trim();
    }
    return values;
  }

  isOwnLog(path, taskId) {
    if (!taskId) return false;
    const prefix = `${taskId}-log-`;
    for (const folder of [this.cfg.docs.done, this.cfg.docs.tasks]) {
      if (!path.startsWith(`${folder}/`)) continue;
      const rest = path.slice(folder.length + 1).split('/');
      if (rest.length === 2 && rest[0] && rest[1].startsWith(prefix) && rest[1].endsWith('.md') && rest[1].length > prefix.length + 3) return true;
    }
    return false;
  }

  checkFields(report, fields, what, tag, nullable = new Set()) {
    const missing = Object.keys(fields).filter((k) => !Object.hasOwn(report, k)).sort();
    const extra = Object.keys(report).filter((k) => !Object.hasOwn(fields, k)).sort();
    if (missing.length || extra.length) throw new No(`the ${what}'s fields differ from schema 1: missing ${list(missing)}, extra ${list(extra)} (${tag})`);
    for (const [key, kind] of Object.entries(fields)) {
      if (report[key] === null && nullable.has(key)) continue;
      if (typeOf(report[key]) !== kind) throw new No(`the ${what}'s ${key} is not a ${kind} (${tag})`);
    }
  }

  readJson(path, what, tag) {
    if (!isFile(path)) throw new No(`no ${what}: ${path.slice(this.root.length + 1)} is missing (${tag})`);
    let report;
    try {
      report = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(readFileSync(path)));
    } catch (e) {
      if (e instanceof SyntaxError || e instanceof TypeError) throw new No(`the ${what} is not valid JSON (${tag})`);
      throw e;
    }
    if (typeOf(report) !== 'dict') throw new No(`the ${what} is not a JSON object (${tag})`);
    return report;
  }

  loadReport(comp) {
    const report = this.readJson(join(this.root, comp.path, REPORT), 'report', 'condition 1');
    if (report.schema_version !== 1) throw new No("the report's schema_version is not 1 (condition 1)");
    this.checkFields(report, FIELDS, 'report', 'condition 1', NULLABLE);
    if (!isHex(report.head, 40) || !isHex(report.raw_sha256, 64)) throw new No("the report's head or raw_sha256 is not a full hex digest (condition 1)");
    if (!report.files.every((f) => typeof f === 'string')) throw new No("the report's files is not a list of strings (condition 1)");
    for (const key of ['started_at', 'finished_at']) if (!isIso(report[key])) throw new No(`the report's ${key} is not an ISO 8601 time (condition 1)`);
    return report;
  }

  checkHead(report, taskId, tag = 'condition 3') {
    const head = this.git('rev-parse', 'HEAD').out.trim();
    if (report.head === head) return;
    if (this.git('merge-base', '--is-ancestor', report.head, 'HEAD').code !== 0)
      throw new No(`the report's head ${report.head.slice(0, 12)} is not HEAD or an ancestor of it (${tag})`);
    const diff = this.git('diff', '--no-renames', '-z', '--name-only', report.head, 'HEAD');
    if (diff.code !== 0) throw new No(`git diff from the report's head failed (${tag})`);
    for (const path of diff.out.split('\0'))
      if (path && !this.isOwnLog(path, taskId)) throw new No(`HEAD changes ${path} since the report's head, not only the task's own log files (${tag})`);
  }

  cleanNow(tag) {
    const status = this.git('status', '--porcelain', '--untracked-files=all', '-z');
    if (status.code !== 0 || status.out) throw new No(`tree not clean now (${tag})`);
  }

  /** The component's paths changed against the merge-base with origin/<base>, component-relative. */
  changedFiles(comp, tag) {
    const base = this.git('merge-base', this.base, 'HEAD');
    if (base.code !== 0) throw new No(`no merge-base with ${this.base} to resolve the changed files from (${tag})`);
    const spec = comp.path === '.' ? '.' : comp.path;
    let paths = this.git('diff', '-z', '--name-only', base.out.trim(), '--', spec).out.split('\0').filter(Boolean);
    if (!paths.length) paths = this.git('diff', '-z', '--name-only', '--', spec).out.split('\0').filter(Boolean);
    const prefix = comp.path === '.' ? '' : `${comp.path}/`;
    return new Set(paths.filter((p) => p.startsWith(prefix)).map((p) => p.slice(prefix.length)));
  }

  flags(meta, tag) {
    if (meta === null) throw new No(`the task doc's frontmatter does not parse (${tag})`);
    for (const key of FLAGS) if (meta[key] !== 'false') throw new No(`the task doc's ${key} is not false (${tag})`);
  }

  /** The retried list when every condition holds; throws No with the first that fails. */
  check(comp, taskDoc) {
    const meta = this.frontmatter(taskDoc);
    const report = this.loadReport(comp); // 1
    if (report.app !== comp.name) throw new No(`the report is for ${report.app}, not ${comp.name} (condition 2)`); // 2
    this.checkHead(report, meta?.task ?? ''); // 3
    if (!(report.clean_before && report.clean_after)) throw new No('tree not clean during the run (clean_before or clean_after is false) (condition 4)'); // 4
    this.cleanNow('condition 4');
    if (!RAW_NAMES.includes(report.raw_report)) throw new No(`the report's raw_report is not one of ${RAW_NAMES.join(' / ')} (condition 5)`); // 5
    const raw = join(this.root, comp.path, report.raw_report);
    if (!isFile(raw)) throw new No(`the raw report ${report.raw_report} is missing (condition 5)`);
    if (sha256(raw) !== report.raw_sha256) throw new No("the raw report's SHA-256 is not raw_sha256: changed after the run (condition 5)");
    const { tests, bad, retried } = rawCounts(raw);
    if (bad) throw new No(`the raw report has ${bad} failed or errored test(s) (condition 5)`);
    const noTests = RUNNERS[report.runner]?.noTestsExit;
    if (!(report.runner_exit === 0 || (noTests !== undefined && report.runner_exit === noTests && tests === 0)))
      throw new No(`runner_exit ${report.runner_exit} is not accepted with ${tests} test(s) (condition 5)`);
    if (report.mode !== 'full') { // 6
      const pack = PACKS[comp.pack];
      if (!pack) throw new No(`mode '${report.mode}' is not full, and pack ${comp.pack} has no narrower coverage rule (condition 6)`);
      if (!pack.modes.includes(report.mode)) throw new No(`mode '${report.mode}' is not ${[...pack.modes, 'full'].join(' or ')} (condition 6)`);
      if (pack.selection && report.selection !== pack.selection)
        throw new No(`selection '${report.selection}' is not ${pack.selection}: no baseline to check the run's coverage against (condition 6)`);
      if (pack.state) {
        const data = join(this.root, comp.path, pack.state);
        if (report.state_sha256 === null || !isFile(data) || sha256(data) !== report.state_sha256)
          throw new No(`${pack.state} changed or is missing since the run (condition 6)`);
      }
      if (pack.files) {
        const covered = new Set(report.files);
        const missing = [...this.changedFiles(comp, 'condition 6')].filter((f) => !covered.has(f)).sort();
        if (missing.length) throw new No(`the run's files miss ${missing.length} changed file(s), first ${missing[0]} (condition 6)`);
      }
    }
    this.flags(meta, 'condition 7'); // 7
    return retried;
  }

  runLevel() {
    try {
      return readFileSync(join(this.root, '.claude/state/run-level'), 'utf8').split(/\s+/).filter(Boolean)[0] ?? 'full';
    } catch {
      return 'full';
    }
  }

  checkPreflight(comp, taskDoc, rule) {
    const meta = this.frontmatter(taskDoc);
    const taskId = meta?.task ?? '';
    const report = this.readJson(join(this.root, comp.path, PREFLIGHT_REPORT), 'preflight report', 'condition 1'); // 1
    this.checkFields(report, PREFLIGHT_FIELDS, 'preflight report', 'condition 1', new Set(['state_sha256']));
    for (const [key, kind] of Object.entries(PREFLIGHT_ITEMS))
      if (!report[key].every((v) => typeOf(v) === kind)) throw new No(`the preflight report's ${key} is not a list of ${kind} (condition 1)`);
    if (report.schema_version !== 1) throw new No("the preflight report's schema_version is not 1 (condition 1)");
    if (!isHex(report.head, 40) || !isHex(report.head_after, 40)) throw new No("the preflight report's head or head_after is not a full hex digest (condition 1)");
    if (report.state_sha256 !== null && !isHex(report.state_sha256, 64)) throw new No("the preflight report's state_sha256 is not a full hex digest (condition 1)");
    const quick = this.runLevel() === 'quick';
    if (report.mode !== 'full' && !(quick && report.mode === 'scoped')) // 2
      throw new No(`mode '${report.mode}' is not full${quick ? ' or scoped' : ''} (condition 2)`);
    this.checkHead(report, taskId); // 3
    if (report.head_after !== report.head) throw new No('HEAD moved during the run (condition 4)'); // 4
    const status = this.git('status', '--porcelain=v1', '-z', '--untracked-files=all', '--no-renames');
    if (status.code !== 0) throw new No('git status failed (condition 4)');
    const now = status.out.split('\0').filter(Boolean).map((r) => r.slice(3));
    for (const [when, paths] of [['before the run', report.dirty_before], ['after the run', report.dirty_after], ['now', now]])
      for (const path of paths) if (!this.isOwnLog(path, taskId)) throw new No(`tree not clean ${when}: ${path} is not one of the task's own log files (condition 4)`);
    const all = Array.from({ length: rule.steps }, (_, k) => k + 1); // 5
    if (report.mode === 'scoped') {
      if (report.exit !== 0 || !rule.scopedAlways.every((s) => report.steps_passed.includes(s)))
        throw new No(`the scoped run did not pass steps ${rule.scopedAlways.join(', ')}: exit ${report.exit}, steps passed ${list(report.steps_passed)} (condition 5)`);
    } else if (report.exit !== 0 || JSON.stringify(report.steps_passed) !== JSON.stringify(all)) {
      throw new No(`the run did not pass all ${rule.steps} steps: exit ${report.exit}, steps passed ${list(report.steps_passed)} (condition 5)`);
    }
    const data = join(this.root, comp.path, rule.state); // 6
    const ok = join(this.root, comp.path, rule.stateOk);
    const sha = isFile(data) && isFile(ok) ? sha256(data) : null;
    if (sha !== report.state_sha256) throw new No(`${rule.state} or its ${rule.stateOk} stamp changed since the run (condition 6)`);
    this.flags(meta, 'condition 7'); // 7
    return report;
  }

  checkE2e(comp, taskDoc) {
    const meta = this.frontmatter(taskDoc);
    const report = this.readJson(join(this.root, comp.path, E2E_REPORT), 'e2e report', 'e2e condition 1'); // 1
    if (report.schema_version !== 1) throw new No("the e2e report's schema_version is not 1 (e2e condition 1)");
    this.checkFields(report, E2E_FIELDS, 'e2e report', 'e2e condition 1');
    for (const key of ['files', 'projects', 'allowed_skips'])
      if (!report[key].every((v) => typeof v === 'string')) throw new No(`the e2e report's ${key} is not a list of strings (e2e condition 1)`);
    const fixed = { app: comp.name, mode: 'e2e-related', runner: 'playwright', raw_report: E2E_RAW };
    if (Object.entries(fixed).some(([k, v]) => report[k] !== v))
      throw new No(`the e2e report's app, mode, runner or raw_report is not ${Object.values(fixed).join(' / ')} (e2e condition 1)`);
    if (!(isHex(report.head, 40) && isHex(report.base, 40) && isHex(report.raw_sha256, 64)))
      throw new No("the e2e report's head, base or raw_sha256 is not a full hex digest (e2e condition 1)");
    for (const key of ['started_at', 'finished_at']) if (!isIso(report[key])) throw new No(`the e2e report's ${key} is not an ISO 8601 time (e2e condition 1)`);
    this.checkHead(report, meta?.task ?? '', 'e2e condition 2'); // 2
    if (!(report.clean_before && report.clean_after)) throw new No('tree not clean during the run (clean_before or clean_after is false) (e2e condition 3)'); // 3
    this.cleanNow('e2e condition 3');
    const raw = join(this.root, comp.path, E2E_RAW); // 4
    if (!isFile(raw)) throw new No(`the raw report ${E2E_RAW} is missing (e2e condition 4)`);
    if (sha256(raw) !== report.raw_sha256) throw new No("the raw report's SHA-256 is not raw_sha256: changed after the run (e2e condition 4)");
    let data = null;
    try { data = JSON.parse(readFileSync(raw, 'utf8')); } catch { /* not JSON: data stays null */ }
    const stats = typeOf(data) === 'dict' ? data.stats : null;
    if (!(typeOf(stats) === 'dict' && typeOf(stats.unexpected) === 'int' && typeOf(stats.flaky) === 'int' && Array.isArray(data.errors) && Array.isArray(data.suites)))
      throw new No('the raw report is not a Playwright JSON report (stats.unexpected, stats.flaky, errors, suites) (e2e condition 4)');
    if (stats.unexpected) throw new No(`the raw report has ${stats.unexpected} unexpected (failed) test(s) (e2e condition 4)`);
    if (stats.flaky) throw new No(`the raw report has ${stats.flaky} flaky (retried) test(s) (e2e condition 4)`);
    if (data.errors.length) throw new No(`the raw report has ${data.errors.length} error(s) outside the tests (e2e condition 4)`);
    if (report.runner_exit !== 0 || report.check_exit !== 0)
      throw new No(`runner_exit ${report.runner_exit} / check_exit ${report.check_exit}: not both 0 (e2e condition 4)`);
    if (report.e2e_args !== '') throw new No(`the run had E2E_ARGS ${repr(report.e2e_args)}: it may have run fewer tests (e2e condition 5)`); // 5
    if (!report.projects.length) throw new No('the run selected no project (e2e condition 5)');
    const base = this.git('merge-base', this.base, 'HEAD');
    if (base.code !== 0) throw new No(`no merge-base with ${this.base} to compare the run's base with (e2e condition 5)`);
    if (base.out.trim() !== report.base)
      throw new No(`the run's base ${report.base.slice(0, 12)} is not the merge-base of ${this.base} and HEAD (e2e condition 5)`);
    const covered = new Set(report.files);
    const missing = [...this.changedFiles(comp, 'e2e condition 5')].filter((f) => !covered.has(f)).sort();
    if (missing.length) throw new No(`the run's files miss ${missing.length} changed file(s), first ${missing[0]} (e2e condition 5)`);
    this.flags(meta, 'e2e condition 6'); // 6
    return report;
  }
}

/** (tests, failed or errored, retried) from the raw report's per-test entries. */
export function rawCounts(raw) {
  let text;
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(readFileSync(raw));
  } catch {
    throw new No(`the raw report is not valid ${raw.endsWith('.xml') ? 'JUnit XML' : 'JSON'} (condition 5)`);
  }
  if (raw.endsWith('.xml')) {
    const root = parseJunit(text);
    if (!root) throw new No('the raw report is not valid JUnit XML (condition 5)');
    if (root.tag !== 'testsuites' && root.tag !== 'testsuite') throw new No('the raw report is not a JUnit report (condition 5)');
    return { tests: root.cases, bad: root.bad, retried: [] }; // JUnit records no attempts
  }
  let data;
  try {
    data = JSON.parse(text);
  } catch {
    throw new No('the raw report is not valid JSON (condition 5)');
  }
  const files = typeOf(data) === 'dict' ? data.testResults : null;
  const entries = (f) => f.assertionResults ?? [];
  if (!Array.isArray(files) || !files.every((f) => typeOf(f) === 'dict' && Array.isArray(entries(f)) && entries(f).every((t) => typeOf(t) === 'dict')))
    throw new No('the raw report is not a Vitest JSON report (condition 5)');
  const tests = files.flatMap(entries);
  const bad = tests.filter((t) => t.status === 'failed').length + files.filter((f) => f.status === 'failed').length;
  const retried = files.flatMap((f) => entries(f).filter((t) => t.status === 'passed' && t.failureMessages?.length).map((t) => `${f.name} > ${t.fullName}`));
  return { tests: tests.length, bad, retried };
}

/** A small well-formedness check of an XML document: the root tag, the number of `testcase`
 * elements and of those with a `failure` or `error` child; null when it doesn't parse. */
export function parseJunit(text) {
  const body = text.replace(/^\uFEFF/, '').replace(/<\?[\s\S]*?\?>/g, '').replace(/<!--[\s\S]*?-->/g, '')
    .replace(/<!\[CDATA\[[\s\S]*?\]\]>/g, '').replace(/<!DOCTYPE[^>]*>/gi, '');
  const tag = /<(\/?)([A-Za-z_][\w.:-]*)((?:\s+[^\s=/>]+\s*=\s*(?:"[^"]*"|'[^']*'))*)\s*(\/?)>/g;
  const stack = [];
  let root = null;
  let cases = 0;
  let bad = 0;
  let pos = 0;
  for (let m = tag.exec(body); m; m = tag.exec(body)) {
    const between = body.slice(pos, m.index);
    if (between.includes('<') || between.includes('>') || (!stack.length && between.trim())) return null;
    pos = tag.lastIndex;
    const [, close, name, , empty] = m;
    if (close) {
      if (empty || stack.pop()?.name !== name) return null;
      continue;
    }
    if (!stack.length) {
      if (root) return null;
      root = name;
    }
    const parent = stack[stack.length - 1];
    if (name === 'testcase') cases += 1;
    if ((name === 'failure' || name === 'error') && parent?.name === 'testcase' && !parent.bad) {
      parent.bad = true;
      bad += 1;
    }
    if (!empty) stack.push({ name, bad: false });
  }
  const rest = body.slice(pos);
  if (stack.length || !root || rest.includes('<') || rest.trim()) return null;
  return { tag: root, cases, bad };
}

/** `\` doubled; each Cc, Zl, Zp or Cs character as `\uXXXX`: the text holds no line break. */
export function escape(text) {
  let out = '';
  for (const c of text) {
    if (c === '\\') out += '\\\\';
    else if (/[\p{Cc}\p{Zl}\p{Zp}\p{Cs}]/u.test(c)) out += `\\u${c.codePointAt(0).toString(16).padStart(4, '0')}`;
    else out += c;
  }
  return out;
}

const errorText = (e) => `${e.name ?? 'Error'}: ${e.message ?? e}`.split(/\s+/).filter(Boolean).join(' ');

export function main(argv, { cwd = process.cwd(), out = process.stdout, err = process.stderr } = {}) {
  const usage = (why) => {
    err.write(`usage: node scripts/test-evidence.mjs check --app <component> --task-doc <path>\n${why ? `test-evidence: ${why}\n` : ''}`);
    return 2;
  };
  if (argv[0] !== 'check') return usage();
  const opts = {};
  for (let i = 1; i < argv.length; i += 2) {
    if (!['--app', '--task-doc'].includes(argv[i]) || argv[i + 1] === undefined) return usage();
    opts[argv[i].slice(2)] = argv[i + 1];
  }
  if (!opts.app || !opts['task-doc']) return usage('--app and --task-doc are required');
  let root;
  let cfg;
  try {
    root = repoRoot(cwd);
    cfg = loadProject(root);
  } catch {
    return usage('not inside a git checkout');
  }
  if (!cfg) return usage('no .claude/project.json (run inside a keel-seeded checkout)');
  const comp = cfg.components.find((c) => c.name === opts.app);
  if (!comp) return usage(`--app must be one of: ${cfg.components.map((c) => c.name).join(', ')}`);
  const taskDoc = resolve(cwd, opts['task-doc']);
  const checker = new Checker(root, cfg);
  const lines = [];
  let code = 1;
  try {
    const retried = checker.check(comp, taskDoc);
    lines.push('reuse: yes', 'reason: all seven conditions hold', `retried: ${retried.join('; ')}`);
    code = 0;
  } catch (e) {
    if (e instanceof No) lines.push('reuse: no', `reason: ${e.message}`, 'retried: ');
    else lines.push('reuse: no', `reason: ${errorText(e)} (checker error)`, 'retried: ');
  }
  const pack = PACKS[comp.pack] ?? {};
  if (pack.e2e) {
    try {
      const r = checker.checkE2e(comp, taskDoc);
      lines.push('e2e-reuse: yes', 'e2e-reason: all six e2e conditions hold', `e2e-projects: ${r.projects.join(' ')}`, `e2e-allowed-skips: ${r.allowed_skips.join('; ')}`);
    } catch (e) {
      lines.push('e2e-reuse: no', `e2e-reason: ${e instanceof No ? e.message : `${errorText(e)} (checker error)`}`, 'e2e-projects: ', 'e2e-allowed-skips: ');
    }
  }
  if (pack.preflight) {
    try {
      const r = checker.checkPreflight(comp, taskDoc, pack.preflight);
      lines.push('preflight-reuse: yes', 'preflight-reason: all seven conditions hold', `preflight-runtime: ${escape(r.runtime_line)}`,
        `preflight-claims: ${r.claims.length}`, ...r.claims.map((c) => `  ${escape(c)}`));
    } catch (e) {
      lines.push('preflight-reuse: no', `preflight-reason: ${escape(e instanceof No ? e.message : `${errorText(e)} (checker error)`)}`, 'preflight-runtime: ', 'preflight-claims: ');
    }
  }
  out.write(`${lines.join('\n')}\n`);
  return code;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) process.exitCode = main(process.argv.slice(2));
