#!/usr/bin/env node
// The cargo tools a check.yml job installs, at their tools.versions pins (task 049, R3): the job's
// `tools` step runs `node scripts/ci-tools.mjs <job> >> "$GITHUB_OUTPUT"` and taiki-e/install-action
// installs exactly `steps.tools.outputs.tools`, so check.yml holds no version of its own.
// Zero dependencies; Node >= 20.
//
// usage: node scripts/ci-tools.mjs app|coverage [<versions file>]
//   Jobs (closed list, JOBS): app → cargo-nextest, cargo-llvm-cov, cargo-audit, cargo-deny;
//   coverage → cargo-nextest, cargo-llvm-cov. The versions file (default: tools.versions at the repo
//   root) is read line by line; each line must be empty, a `#` comment starting in column 1, or
//   KEY=VALUE with KEY of [A-Z][A-Z0-9_]* and no space around `=`; any other line → exit 1
//   `ci-tools: <file>:<n>: not KEY=VALUE`; a key set twice → exit 1. Each key the job needs must be
//   present and its value an X.Y.Z of scripts/lib/semver.mjs, else exit 1 naming it.
//   Prints `tools=<tool>@<version>,…` (the job's order) and a newline.
// Exit: 0 printed; 1 a malformed or unreadable versions file; 2 usage.
import { readFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseVersion } from './lib/semver.mjs';

/** The tools of each job, as [tool, tools.versions key] (closed list). */
const JOBS = {
  app: [
    ['cargo-nextest', 'CARGO_NEXTEST_VERSION'],
    ['cargo-llvm-cov', 'CARGO_LLVM_COV_VERSION'],
    ['cargo-audit', 'CARGO_AUDIT_VERSION'],
    ['cargo-deny', 'CARGO_DENY_VERSION'],
  ],
  coverage: [
    ['cargo-nextest', 'CARGO_NEXTEST_VERSION'],
    ['cargo-llvm-cov', 'CARGO_LLVM_COV_VERSION'],
  ],
};
const LINE = /^([A-Z][A-Z0-9_]*)=(.*)$/;

function die(code, message) {
  process.stderr.write(`${message}\n`);
  process.exit(code);
}

/** Prints the tool list of `args[0]` (exits on any refusal). */
function main(args) {
  if (args.length < 1 || args.length > 2 || !Object.hasOwn(JOBS, args[0])) {
    die(2, 'usage: node scripts/ci-tools.mjs app|coverage [<versions file>]');
  }
  const file = args[1] ?? join(dirname(fileURLToPath(import.meta.url)), '..', 'tools.versions');
  let text;
  try {
    text = readFileSync(file, 'utf8');
  } catch (e) {
    die(1, `ci-tools: cannot read ${file}: ${e.code ?? e.message}`);
  }

  const values = new Map();
  const lines = text.split('\n');
  if (lines.at(-1) === '') lines.pop();
  lines.forEach((line, i) => {
    if (line === '' || line.startsWith('#')) return;
    const m = LINE.exec(line);
    if (!m) die(1, `ci-tools: ${basename(file)}:${i + 1}: not KEY=VALUE`);
    if (values.has(m[1])) die(1, `ci-tools: ${basename(file)}:${i + 1}: ${m[1]} is set twice`);
    values.set(m[1], m[2]);
  });

  const out = JOBS[args[0]].map(([tool, key]) => {
    if (!values.has(key)) die(1, `ci-tools: ${key} is missing`);
    const v = values.get(key);
    if (!parseVersion(v)) die(1, `ci-tools: ${key} '${v}' is not X.Y.Z`);
    return `${tool}@${v}`;
  });
  process.stdout.write(`tools=${out.join(',')}\n`);
}

// Runs only as a script: importing the module (scripts/tests/app-related.test.mjs) runs nothing.
if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) main(process.argv.slice(2));
