#!/usr/bin/env node
// Does a path that moved on origin/<vcs.base> matter to this task? The one copy of the closed path
// lists behind "merge origin/<vcs.base> before the review".
//
// usage: node scripts/stale-paths.mjs [--app COMPONENT]... [--task-files FILE] < changed-paths
//   --app         a component the task changes (repeatable; a non-infra component name from
//                 .claude/project.json); its code and tooling then matter
//   --task-files  a file listing the task's own changed paths, one per line
//   stdin         the paths that moved on origin/<vcs.base>, repo-relative, one per line
// prints one line per input path, in input order:
//   matters <path>: <reason>   the branch must take this change before the review
//   moved <path>: <reason>     on a row below that doesn't need a merge before the review
// exit 0; exit 2 on bad args or a missing .claude/project.json.
//
// Rows (first match; a `*` in a pattern matches across `/`). The owner of a path is the deepest
// non-infra component whose folder holds it (a component at "." holds every path).
//   1 a line of --task-files (exact)                                              matters
//   2 docs/*, .claude/*, *.md, an infra component's folder                        moved
//   3 the root Makefile, scripts/*              with at least one --app           matters
//   4 a contract input of a consumer component (its generated contract file and
//     CONTRACT_INPUTS below)                    with --app <the contract producer> matters
//   5 a path an --app component owns: its FEATURE_FOLDERS                          moved
//                                     anything else                                matters
//   6 a path another component owns, the root Makefile, scripts/*  (not --app)     moved
//   7 anything else (unclassified, e.g. a root dotfile)                           matters
// Row 7 is the default: a path no row names is treated as one that matters.
// Zero dependencies; Node >= 20; runs on the host.
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { loadProject, repoRoot } from './lib/project.mjs';

// ---------------------------------------------------------------------------------------------
// PER-PACK FACTS, paths relative to the component's folder.
//   FEATURE_FOLDERS  folders that are independent of each other: a change in one doesn't reach
//                    a task working in another, so it needs no merge before the review
//   CONTRACT_INPUTS  a consumer's files (besides its generated contract file) that the contract
//                    producer's check reads, so they matter to a producer task
const PACKS = {
  'react-vite': {
    FEATURE_FOLDERS: ['src/consoles/*/features/*', 'src/consoles/*/pages/*', 'src/features/*', 'src/pages/*'],
    CONTRACT_INPUTS: ['Makefile', 'package.json', 'package-lock.json', 'scripts/api-types*.sh'],
  },
};
// ---------------------------------------------------------------------------------------------

const globRe = (glob) => new RegExp(`^${glob.split('*').map((s) => s.replace(/[.+?^${}()|[\]\\]/g, '\\$&')).join('.*')}$`);
const inFolder = (path, folder) => folder === '.' || path === folder || path.startsWith(`${folder}/`);
const rel = (path, folder) => (folder === '.' ? path : path.slice(folder.length + 1));

export function classifier(cfg, apps, taskFiles = []) {
  const task = new Set(taskFiles);
  const owners = cfg.components.filter((c) => c.kind !== 'infra').sort((a, b) => b.path.length - a.path.length);
  const infra = cfg.components.filter((c) => c.kind === 'infra' && c.path !== '.');
  const producers = cfg.contract && !cfg.contract.external ? [cfg.contract.producer].filter((p) => apps.has(p)) : [];
  const consumers = cfg.components.filter((c) => c.contract_role === 'consumer');
  const matches = (path, comp, globs) => inFolder(path, comp.path) && globs.some((g) => globRe(g).test(rel(path, comp.path)));
  return (p) => {
    if (task.has(p)) return `matters ${p}: a file this task changes`;
    if (p.startsWith('docs/') || p.startsWith('.claude/') || p.endsWith('.md') || infra.some((c) => inFolder(p, c.path)))
      return `moved ${p}: docs, process or infra`;
    const tooling = p === 'Makefile' || p.startsWith('scripts/');
    if (tooling && apps.size) return `matters ${p}: repo tooling`;
    for (const producer of producers) {
      for (const c of consumers) {
        if (c.name === producer) continue;
        if (p === c.contract_file || matches(p, c, PACKS[c.pack]?.CONTRACT_INPUTS ?? []))
          return `matters ${p}: read by ${producer}'s contract check`;
      }
    }
    const owner = owners.find((c) => inFolder(p, c.path));
    if (owner && apps.has(owner.name)) {
      if (matches(p, owner, PACKS[owner.pack]?.FEATURE_FOLDERS ?? [])) return `moved ${p}: a ${owner.name} feature folder`;
      return `matters ${p}: ${owner.name} code or tooling`;
    }
    if (owner || tooling) return `moved ${p}: an app this task doesn't change`;
    return `matters ${p}: unclassified path`;
  };
}

export function main(argv, { cwd = process.cwd(), input = null, out = process.stdout, err = process.stderr } = {}) {
  const usage = (why) => {
    err.write(`${why ? `stale-paths: ${why}\n` : ''}usage: node scripts/stale-paths.mjs [--app COMPONENT]... [--task-files FILE] < changed-paths\n`);
    return 2;
  };
  let cfg;
  try {
    cfg = loadProject(repoRoot(cwd));
  } catch {
    cfg = null;
  }
  if (!cfg) return usage('no .claude/project.json (run inside a keel-seeded checkout)');
  const names = new Set(cfg.components.filter((c) => c.kind !== 'infra').map((c) => c.name));
  const apps = new Set();
  let taskFiles = [];
  for (let i = 0; i < argv.length; i += 2) {
    const [flag, value] = [argv[i], argv[i + 1]];
    if (value === undefined) return usage();
    if (flag === '--app') {
      if (!names.has(value)) return usage(`--app must be one of: ${[...names].join(', ')}`);
      apps.add(value);
    } else if (flag === '--task-files') {
      try {
        taskFiles = readFileSync(value, 'utf8').split('\n');
      } catch {
        return usage(`cannot read ${value}`);
      }
    } else {
      return usage();
    }
  }
  const classify = classifier(cfg, apps, taskFiles);
  const text = input ?? readFileSync(0, 'utf8');
  for (const path of text.split('\n')) if (path) out.write(`${classify(path)}\n`);
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) process.exitCode = main(process.argv.slice(2));
