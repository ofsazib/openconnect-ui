#!/usr/bin/env node
// Decide the merge re-check and the stale-branch checks from path names only. Zero dependencies;
// Node >= 20. Reads .claude/project.json (components, vcs) through scripts/lib/project.mjs.
//
// Modes (the orchestrator fetches origin before the default mode; the other two fetch themselves):
//
//   node scripts/merge-recheck.mjs <pass_sha> <pre-merge HEAD> <merge HEAD>
//       after origin/<base> was merged into a task branch with a PASS: `none`, `scripted` or `review`.
//   node scripts/merge-recheck.mjs --pre-mr <pass_sha>
//       after a PASS, before the host merge: `merge-as-is` or `merge-dev`.
//   node scripts/merge-recheck.mjs --pre-review
//       before a review: `continue` or `merge-dev` (stale-paths.mjs `classifier` decides each path).
//
// stdout: line 1 the verdict, then `<path>: <reason>` lines (every changed path and each rule that
// matched it), then `run: <command>` / `preflight: …` lines for `scripted`. Exit 0; exit 2 on bad
// args, a repo without .claude/project.json, or when git can't answer (no origin/<base>, a failed
// fetch). No file is read or parsed: every rule matches the path name.
//
// Review rules (closed list; `reviewReasons`, default mode and --pre-mr):
// - app code: the task's diff changes a component and the path is app code of that component
//   (pack `app`, e.g. a `.py` under a python-fastapi component's `app/`);
// - the task's own feature folder (pack `features`);
// - a file the task's diff changes.
// `none` (closed list; `noneReason`): docs/*, .claude/*, a *.md outside the non-root components;
// an infra component's folder when the task's diff has none of it; a console's feature or page
// folder when the task's paths in that component are all under other consoles (the pack's lint
// boundary keeps consoles from importing each other). Any other path is `scripted` (the default).
//
// --pre-review takes its closed lists from scripts/stale-paths.mjs (the one copy of them); the
// task's apps are the non-infra components its diff changes.
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { realpathSync } from 'node:fs';
import { loadProject, repoRoot, componentOf } from './lib/project.mjs';
import { classifier } from './stale-paths.mjs';

// ---- Per-pack facts: the only stack-specific knowledge in this script --------------------------
// Patterns are relative to the component's folder; a pack not listed has none of these rules.
//   app             review-class code: a merged-in change is `review` for a task that changes the component
//   features        a feature folder; group 1 names it (the task's own is review-class)
//   console         group 1 is the console a path is under
//   consoleFeature  a console's feature or page folder; group 1 is the console (the pack's lint
//                   boundary keeps consoles from importing each other)
//   e2e             a merged-in change here (or in a feature folder) adds the `e2e-related` run
//   relatedFiles    `test-related` takes FILES=
export const PACKS = {
  'python-fastapi': {
    app: /^app\/.*\.py$/,
  },
  'react-vite': {
    features: /^src\/((?:consoles\/[^/]+\/)?(?:features|pages)\/[^/]+|shared\/features\/[^/]+)\//,
    console: /^src\/consoles\/([^/]+)\//,
    consoleFeature: /^src\/consoles\/([^/]+)\/(?:features|pages)\/[^/]+\//,
    e2e: [/^e2e\//, /^playwright\.config\.ts$/],
    relatedFiles: true,
  },
};

class Fail extends Error {}

// ---- Path model, derived from .claude/project.json ---------------------------------------------

export function model(cfg) {
  const comps = cfg.components;
  const nonRoot = comps.filter((c) => c.path !== '.');
  const docsRoot = (cfg.docs?.tasks ?? 'docs').split('/')[0] || 'docs';
  const facts = (c) => PACKS[c.pack] ?? {};
  const rel = (c, p) => (c.path === '.' ? p : p.startsWith(c.path + '/') ? p.slice(c.path.length + 1) : null);
  const label = (c) => (c.path === '.' ? './' : c.path + '/');
  const has = (c, target) => (c.targets ?? []).includes(target);
  const isDocs = (p) =>
    p.startsWith(docsRoot + '/') ||
    p.startsWith('.claude/') ||
    (p.endsWith('.md') && !nonRoot.some((c) => p.startsWith(c.path + '/')));
  /** The component a path belongs to; docs never belong to a root component. */
  const owner = (p) => {
    const c = componentOf(cfg, p);
    return c && c.path === '.' && isDocs(p) ? null : c;
  };
  const any = (res, r) => (res ?? []).some((re) => re.test(r));
  return { cfg, comps, facts, rel, label, has, isDocs, owner, any };
}

/** The task's own diff and what it names. */
export function taskOf(m, paths) {
  const t = { paths, set: new Set(paths), touched: new Set(), features: new Set(), consoles: new Map(), outside: new Set() };
  for (const p of paths) {
    const c = m.owner(p);
    if (!c) continue;
    t.touched.add(c.name);
    const f = m.facts(c);
    const r = m.rel(c, p);
    const fm = f.features?.exec(r);
    if (fm) t.features.add(`${c.name}\0${fm[1]}`);
    if (f.console) {
      const cm = f.console.exec(r);
      if (!cm) t.outside.add(c.name);
      else {
        if (!t.consoles.has(c.name)) t.consoles.set(c.name, new Set());
        t.consoles.get(c.name).add(cm[1]);
      }
    }
  }
  return t;
}

export function reviewReasons(m, p, t) {
  const reasons = [];
  const c = m.owner(p);
  if (c) {
    const f = m.facts(c);
    const r = m.rel(c, p);
    if (t.touched.has(c.name) && f.app?.test(r)) reasons.push(`${c.kind} app code, and the task changes ${m.label(c)}`);
    const fm = f.features?.exec(r);
    if (fm && t.features.has(`${c.name}\0${fm[1]}`)) reasons.push(`the task's feature folder (${fm[1]})`);
  }
  if (t.set.has(p)) reasons.push('a file the task changes');
  return reasons;
}

export function noneReason(m, p, t) {
  if (m.isDocs(p)) return 'docs';
  const c = m.owner(p);
  if (!c) return null;
  if (c.kind === 'infra' && c.path !== '.' && !t.touched.has(c.name)) return "infra the task doesn't change";
  const cm = m.facts(c).consoleFeature?.exec(m.rel(c, p));
  if (cm && !t.outside.has(c.name) && !t.consoles.get(c.name)?.has(cm[1]))
    return "another console's feature folder (consoles never import each other)";
  return null;
}

const RANK = { none: 0, scripted: 1, review: 2 };

export function classify(m, paths, t) {
  let verdict = 'none';
  const lines = [];
  const live = [];
  for (const p of paths) {
    let v, why;
    const reasons = reviewReasons(m, p, t);
    const n = reasons.length ? null : noneReason(m, p, t);
    if (reasons.length) [v, why] = ['review', reasons.join('; ')];
    else if (n !== null) [v, why] = ['none', n];
    else [v, why] = ['scripted', 'shared code or an unclassified path'];
    if (v !== 'none') live.push(p);
    lines.push(`${p}: ${v} (${why})`);
    if (RANK[v] > RANK[verdict]) verdict = v;
  }
  return { verdict, lines, live };
}

export function scriptedCommands(m, passSha, t, merged, live) {
  const base = m.cfg.vcs.base;
  const both = [...t.paths, ...live];
  const files = `FILES="$(git diff --name-only ${passSha} HEAD)"`;
  const out = [];
  const touches = (c, paths) => paths.some((p) => m.owner(p) === c);
  for (const c of m.comps)
    if (m.has(c, 'test-related') && touches(c, both))
      out.push(`run: ${c.make} test-related${m.facts(c).relatedFiles ? ' ' + files : ''}`);
  for (const c of m.comps) {
    const f = m.facts(c);
    if (!m.has(c, 'e2e-related')) continue;
    const hit = merged.some((p) => {
      if (m.owner(p) !== c) return false;
      const r = m.rel(c, p);
      return m.any(f.e2e, r) || Boolean(f.features?.test(r));
    });
    if (hit) out.push(`run: ${c.make} e2e-related ${files}`);
  }
  const backends = m.comps.filter((c) => c.kind === 'backend');
  const hit = backends.filter((c) => m.has(c, 'preflight') && touches(c, [...t.paths, ...merged]));
  if (hit.length) for (const c of hit) out.push(`run: ${c.make} preflight FULL=1`);
  else {
    if (backends.length) out.push('preflight: skipped (no backend change)');
    out.push(`run: node scripts/claims-scan.mjs origin/${base}`);
  }
  return out;
}

// ---- git and the host --------------------------------------------------------------------------

function makeGit(cwd, env) {
  const git = (args, ok = [0]) => {
    const r = spawnSync('git', args, { cwd, env, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 });
    if (r.error) throw new Fail(`git ${args.join(' ')}: ${r.error.message}`);
    if (!ok.includes(r.status)) throw new Fail(`git ${args.join(' ')}: ${r.stderr.trim() || r.status}`);
    return r;
  };
  const commit = (ref) => {
    const r = git(['rev-parse', '--verify', '--quiet', `${ref}^{commit}`], [0, 1]);
    if (r.status !== 0) throw new Fail(`not a commit: ${ref}`);
    return r.stdout.trim();
  };
  const changed = (a, b) => git(['diff', '--name-only', '--no-renames', '-z', a, b]).stdout.split('\0').filter(Boolean);
  const fetch = () => {
    const r = spawnSync('git', ['fetch', '-q', 'origin'], { cwd, env, encoding: 'utf8' });
    if (r.status !== 0) throw new Fail(`git fetch origin failed (freshness unknown): ${(r.stderr ?? r.error?.message ?? '').trim()}`);
  };
  return { git, commit, changed, fetch };
}

/** The host's merge method (vcs.cli api): gitlab's project `merge_method`; github: `merge` when merge commits are allowed. */
function mergeMethod(cfg, cwd, env) {
  const gh = cfg.vcs.host === 'github';
  const args = gh ? ['api', 'repos/{owner}/{repo}'] : ['api', 'projects/:id'];
  const r = spawnSync(cfg.vcs.cli, args, { cwd, env, encoding: 'utf8', timeout: 60_000 });
  if (r.status !== 0 || r.error) return 'unknown';
  try {
    const j = JSON.parse(r.stdout);
    if (!gh) return typeof j.merge_method === 'string' ? j.merge_method : 'unknown';
    if (j.allow_merge_commit === true) return 'merge';
    if (j.allow_squash_merge === true) return 'squash';
    if (j.allow_rebase_merge === true) return 'rebase';
  } catch {}
  return 'unknown';
}

// ---- modes -------------------------------------------------------------------------------------

function defaultMode(m, g, [passArg, preArg, mergeArg]) {
  const [passSha, pre, merge] = [g.commit(passArg), g.commit(preArg), g.commit(mergeArg)];
  if (g.git(['merge-base', '--is-ancestor', pre, merge], [0, 1]).status !== 0)
    throw new Fail(`${preArg} is not an ancestor of ${mergeArg}`);
  const dev = g.commit(`origin/${m.cfg.vcs.base}`);
  const base = g.git(['merge-base', dev, pre]).stdout.trim();
  const t = taskOf(m, g.changed(base, pre));
  const merged = g.changed(pre, merge);
  const { verdict, lines, live } = classify(m, merged, t);
  const out = [verdict, ...lines];
  if (verdict === 'scripted') out.push(...scriptedCommands(m, passSha, t, merged, live));
  return out;
}

function preMr(m, g, passArg, cwd, env) {
  const b = m.cfg.vcs.base;
  g.fetch();
  const [passSha, head, dev] = [g.commit(passArg), g.commit('HEAD'), g.commit(`origin/${b}`)];
  const base = g.git(['merge-base', head, dev]).stdout.trim();
  if (base === dev) return ['merge-as-is', `origin/${b}: not moved since the branch's merge base`];
  const reasons = [];
  const method = mergeMethod(m.cfg, cwd, env);
  if (method !== 'merge') {
    const host = m.cfg.vcs.host === 'github' ? 'merge commits are off' : 'the host needs the branch up to date';
    reasons.push(
      method === 'unknown'
        ? `merge method: unknown (${m.cfg.vcs.cli} api failed)`
        : `merge method: ${method} (${host})`,
    );
  }
  const mt = g.git(['merge-tree', '--write-tree', '--name-only', '--no-messages', dev, head], [0, 1, 128, 129]);
  if (mt.status === 1) {
    for (const p of new Set(mt.stdout.split('\n').slice(1))) if (p) reasons.push(`${p}: conflict`);
  } else if (mt.status !== 0) reasons.push(`merge-tree: failed (${mt.stderr.trim()})`);
  const t = taskOf(m, g.changed(base, passSha));
  for (const p of g.changed(base, dev)) {
    const rr = reviewReasons(m, p, t);
    if (rr.length) reasons.push(`${p}: ${rr.join('; ')}`);
  }
  if (reasons.length) return ['merge-dev', ...reasons];
  return ['merge-as-is', `origin/${b}: moved, no conflict, no review-class path`];
}

function preReview(m, g) {
  const b = m.cfg.vcs.base;
  g.fetch();
  const [head, dev] = [g.commit('HEAD'), g.commit(`origin/${b}`)];
  const base = g.git(['merge-base', head, dev]).stdout.trim();
  if (base === dev) return ['continue', `origin/${b}: not moved since the branch's merge base`];
  const task = g.changed(base, head);
  const apps = new Set();
  for (const p of task) {
    const c = m.owner(p);
    if (c && c.kind !== 'infra') apps.add(c.name);
  }
  const behind = g.git(['rev-list', '--count', `${head}..${dev}`]).stdout.trim();
  const classify = classifier(m.cfg, apps, task);
  const rows = g.changed(base, dev).map((p) => classify(p).split(/ (.*)/s));
  const matters = rows.filter((r) => r[0] === 'matters').map((r) => r[1]);
  if (matters.length) return ['merge-dev', ...matters];
  return [
    'continue',
    `warning: stale branch (${behind} commits behind origin/${b}); ${b} changed only paths this task doesn't need`,
    ...rows.map((r) => r[1]),
  ];
}

const USAGE = [
  'usage: node scripts/merge-recheck.mjs <pass_sha> <pre-merge HEAD> <merge HEAD>',
  '       node scripts/merge-recheck.mjs --pre-mr <pass_sha>',
  '       node scripts/merge-recheck.mjs --pre-review',
].join('\n');

/** Run one invocation; returns { code, stdout, stderr } (the CLI prints them). */
export function run(argv, { cwd = process.cwd(), env = process.env } = {}) {
  const fail = (msg) => ({ code: 2, stdout: '', stderr: msg + '\n' });
  const mode =
    argv.length === 1 && argv[0] === '--pre-review' ? 'review'
    : argv.length === 2 && argv[0] === '--pre-mr' && !argv[1].startsWith('-') ? 'mr'
    : argv.length === 3 && !argv.some((a) => a.startsWith('-')) ? 'default'
    : null;
  if (!mode) return fail(USAGE);
  try {
    let root;
    try {
      root = repoRoot(cwd);
    } catch {
      throw new Fail('not inside a git checkout');
    }
    let cfg;
    try {
      cfg = loadProject(root);
    } catch (e) {
      throw new Fail(`.claude/project.json: ${e.message}`);
    }
    if (!cfg) throw new Fail('no .claude/project.json (run it in a keel-seeded repo)');
    const m = model(cfg);
    const g = makeGit(cwd, env);
    const out =
      mode === 'review' ? preReview(m, g) : mode === 'mr' ? preMr(m, g, argv[1], cwd, env) : defaultMode(m, g, argv);
    return { code: 0, stdout: out.join('\n') + '\n', stderr: '' };
  } catch (e) {
    if (e instanceof Fail) return fail(`merge-recheck: ${e.message}`);
    throw e;
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const r = run(process.argv.slice(2));
  process.stdout.write(r.stdout);
  process.stderr.write(r.stderr);
  process.exit(r.code);
}
