#!/usr/bin/env node
// Runs a component's test command and writes its evidence report, `<component>/.test-evidence.json`,
// which scripts/test-evidence.mjs checks for the reviewer. Called by the component's test targets
// (the writing runs: the implementer's final selected or whole-suite run), never by hand.
//
// usage: node scripts/write-test-evidence.mjs --app <component> --mode related|baseline|full
//          --runner <name> --raw .test-evidence-raw.xml|.test-evidence-raw.json
//          [--selection <name>] [--state <file>] [--workers <n>] [--files-from <file>]
//          (-- <command> [arg...] | --empty)
//   --app         the component (.claude/project.json); the report goes in its folder
//   --mode        related: a selection; baseline: the run that builds the selection's data file;
//                 full: the whole suite (covers any diff)
//   --runner      the test runner's name (pytest, vitest, jest, go, ...)
//   --raw         the raw report the command writes, in the component's folder: JUnit XML
//                 (.xml) or a Vitest/Jest JSON report (.json); the command must write it there
//   --selection   how the tests were picked (e.g. testmon); default the mode
//   --state       the selection's data file in the component's folder (e.g. .testmondata);
//                 its SHA-256 goes in the report (null when absent or not given)
//   --workers     the number of parallel workers, as text (default "")
//   --files-from  a file listing the component-relative files the selection covered, one per line
//   --empty       no command: nothing to run (no changed files); writes a raw report with 0 tests
// The command runs in the current folder, with the terminal's stdin/stdout/stderr. Before it,
// this deletes the old report and raw report and reads HEAD, whether the tree is clean and the
// time; after it, the tree and the time again. No raw report after the command (killed, or the
// container failed to start): nothing is written. The report is written to a temporary name and
// renamed, so a killed writer leaves none. Exits with the command's status (2: a usage error).
// Zero dependencies; Node >= 20; runs on the host (the command may start a container).
import { createHash } from 'node:crypto';
import { readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { execFileSync, spawnSync } from 'node:child_process';
import { constants } from 'node:os';
import { pathToFileURL } from 'node:url';
import { loadProject, repoRoot } from './lib/project.mjs';
import { RAW_NAMES, REPORT } from './test-evidence.mjs';

const MODES = ['related', 'baseline', 'full'];
const EMPTY_RAW = { '.xml': '<?xml version="1.0" encoding="utf-8"?>\n<testsuites tests="0"/>\n', '.json': '{"testResults":[]}\n' };
const isFile = (file) => { try { return statSync(file).isFile(); } catch { return false; } };
const sha256 = (file) => (isFile(file) ? createHash('sha256').update(readFileSync(file)).digest('hex') : null);

export function main(argv, { cwd = process.cwd(), out = process.stdout, err = process.stderr, stdio = 'inherit' } = {}) {
  const usage = (why) => {
    err.write(`write-test-evidence: ${why}\nusage: node scripts/write-test-evidence.mjs --app <component> --mode ${MODES.join('|')} --runner <name> --raw ${RAW_NAMES.join('|')} [--selection <name>] [--state <file>] [--workers <n>] [--files-from <file>] (-- <command> [arg...] | --empty)\n`);
    return 2;
  };
  const sep = argv.indexOf('--');
  const flags = sep < 0 ? argv : argv.slice(0, sep);
  const command = sep < 0 ? [] : argv.slice(sep + 1);
  const opts = {};
  for (let i = 0; i < flags.length; i++) {
    const key = flags[i].replace(/^--/, '');
    if (key === 'empty') { opts.empty = true; continue; }
    if (!['app', 'mode', 'runner', 'raw', 'selection', 'state', 'workers', 'files-from'].includes(key) || flags[i + 1] === undefined)
      return usage(`unknown or incomplete option ${flags[i]}`);
    opts[key] = flags[++i];
  }
  for (const key of ['app', 'mode', 'runner', 'raw']) if (!opts[key]) return usage(`--${key} is required`);
  if (!MODES.includes(opts.mode)) return usage(`--mode must be one of ${MODES.join(', ')}`);
  if (!RAW_NAMES.includes(opts.raw)) return usage(`--raw must be one of ${RAW_NAMES.join(', ')}`);
  if (Boolean(opts.empty) === command.length > 0) return usage('give either -- <command> or --empty');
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
  let files = [];
  if (opts['files-from']) {
    try {
      files = readFileSync(resolve(cwd, opts['files-from']), 'utf8').split('\n').filter(Boolean);
    } catch {
      return usage(`cannot read ${opts['files-from']}`);
    }
  }

  const dir = join(root, comp.path);
  const report = join(dir, REPORT);
  const raw = join(dir, opts.raw);
  for (const f of [report, `${report}.tmp`, raw]) rmSync(f, { force: true });
  const git = (...a) => execFileSync('git', a, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
  const clean = () => git('status', '--porcelain', '--untracked-files=all') === '';
  const head = git('rev-parse', 'HEAD').trim();
  const cleanBefore = clean();
  const startedAt = new Date().toISOString();
  let exit = 0;
  if (opts.empty) {
    writeFileSync(raw, EMPTY_RAW[opts.raw.slice(opts.raw.lastIndexOf('.'))]);
  } else {
    const r = spawnSync(command[0], command.slice(1), { cwd, stdio });
    if (r.error) {
      err.write(`write-test-evidence: cannot run ${command[0]}: ${r.error.message}\n`);
      exit = 127;
    } else {
      exit = r.status ?? 128 + (constants.signals[r.signal] ?? 0);
    }
  }
  const cleanAfter = clean();
  const finishedAt = new Date().toISOString();
  if (!isFile(raw)) {
    out.write(`write-test-evidence: no ${opts.raw} (the runner did not finish): no ${REPORT} written\n`);
    return exit;
  }
  const body = {
    schema_version: 1,
    app: comp.name,
    mode: opts.mode,
    selection: opts.selection ?? opts.mode,
    head,
    clean_before: cleanBefore,
    clean_after: cleanAfter,
    started_at: startedAt,
    finished_at: finishedAt,
    runner: opts.runner,
    runner_exit: exit,
    workers: opts.workers ?? '',
    raw_report: opts.raw,
    raw_sha256: sha256(raw),
    files,
    state_sha256: opts.state ? sha256(join(dir, opts.state)) : null,
  };
  writeFileSync(`${report}.tmp`, `${JSON.stringify(body, null, 2)}\n`);
  renameSync(`${report}.tmp`, report);
  return exit;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) process.exitCode = main(process.argv.slice(2));
