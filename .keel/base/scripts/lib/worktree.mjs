// The parts of .claude/project.json that scripts/worktree-env.sh and scripts/heavy-lock.sh need,
// printed as tab-separated lines a shell reads with `read`. Zero dependencies; Node >= 20.
//
//   node scripts/lib/worktree.mjs describe <root>   the worktree stack (worktree-env.sh)
//   node scripts/lib/worktree.mjs apps <root>       slug + component names (heavy-lock.sh)
//
// describe prints `slug <slug>` and then, per component in project.json order,
//   comp <index> <name> <path> <suffix> <stack 0|1> <env_file> <port keys, comma-separated or -> <init 0|1> <local 0|1>
// Every component whose kind is not `infra` or `desktop` gets a Docker stack per worktree (stack 1).
// Every component that is not `infra` gets a `.worktree.local` (local 1): its image and tools names
// when it has a stack, and its test-worker share either way. Optional fields:
//   ports     env keys of the host ports its stack publishes (e.g. ["DB_PORT", "API_PORT"])
//   env_file  the git-ignored env file the block goes into (default `.env`, created from
//             `<env_file>.example` when missing)
// `init` is 1 when the component lists a `worktree-init` target (setup runs it once per run).
// Anything that can't be a Docker name, a file name or an env key is refused (exit 1).
import { loadProject } from './project.mjs';

const MAX_COMPONENTS = 10; // each component owns 10 ports of a slot's 100
const MAX_PORTS = 10;

function fail(msg) {
  process.stderr.write(`worktree: ${msg}\n`);
  process.exit(1);
}

const [mode, root] = process.argv.slice(2);
if (!['describe', 'apps'].includes(mode) || !root) fail('usage: worktree.mjs describe|apps <root>');

let cfg;
try {
  cfg = loadProject(root);
} catch (e) {
  fail(`${root}/.claude/project.json can't be read: ${e.message}`);
}
if (!cfg) fail(`${root}/.claude/project.json is missing (the repo was not seeded by keel)`);

const slug = cfg.project?.slug;
if (typeof slug !== 'string' || !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(slug)) fail(`project.slug '${slug}' is not lowercase [a-z0-9-]`);
const comps = cfg.components;
if (!Array.isArray(comps) || comps.length === 0) fail('project.json lists no components');
if (comps.length > MAX_COMPONENTS) fail(`project.json lists ${comps.length} components; at most ${MAX_COMPONENTS}`);

const names = new Set();
for (const c of comps) {
  if (typeof c.name !== 'string' || !/^[a-z0-9][a-z0-9_-]{0,31}$/.test(c.name)) fail(`component name '${c.name}' is not [a-z0-9_-]`);
  if (names.has(c.name)) fail(`component name '${c.name}' appears twice`);
  names.add(c.name);
}

if (mode === 'apps') {
  process.stdout.write(`slug\t${slug}\n${comps.map((c) => `app\t${c.name}\n`).join('')}`);
  process.exit(0);
}

const suffixes = new Set();
const portKeys = new Set();
const lines = [`slug\t${slug}`];
comps.forEach((c, i) => {
  const path = c.path;
  if (typeof path !== 'string' || !(path === '.' || /^[A-Za-z0-9._-]+(\/[A-Za-z0-9._-]+)*$/.test(path)) || path.split('/').some((p) => p === '..' || (p === '.' && path !== '.')))
    fail(`component ${c.name}: path '${path}' must be '.' or a relative folder without '..'`);
  const stack = !['infra', 'desktop'].includes(c.kind); // native desktop apps and IaC run no Docker stack
  const suffix = c.suffix;
  if (stack) {
    if (typeof suffix !== 'string' || !/^[a-z0-9]{1,16}$/.test(suffix)) fail(`component ${c.name}: suffix '${suffix}' is not [a-z0-9]`);
    if (suffixes.has(suffix)) fail(`component ${c.name}: suffix '${suffix}' is used twice`);
    suffixes.add(suffix);
  }
  const envFile = c.env_file ?? '.env';
  if (typeof envFile !== 'string' || !/^\.env[A-Za-z0-9._-]*$/.test(envFile) || envFile.endsWith('.example'))
    fail(`component ${c.name}: env_file '${envFile}' must be a .env* file name`);
  const ports = c.ports ?? [];
  if (!Array.isArray(ports) || ports.length > MAX_PORTS) fail(`component ${c.name}: ports must be a list of at most ${MAX_PORTS} env keys`);
  if (ports.length && !stack) fail(`component ${c.name}: an ${c.kind} component runs no Docker stack and publishes no ports`);
  for (const k of ports) {
    if (typeof k !== 'string' || !/^[A-Z][A-Z0-9_]*$/.test(k) || k === 'COMPOSE_PROJECT_NAME') fail(`component ${c.name}: port key '${k}' is not an env key`);
    if (portKeys.has(k)) fail(`port key ${k} is listed twice`);
    portKeys.add(k);
  }
  const init = Array.isArray(c.targets) && c.targets.includes('worktree-init') ? 1 : 0;
  const local = c.kind !== 'infra' ? 1 : 0;
  lines.push(['comp', i, c.name, path, stack ? suffix : '-', stack ? 1 : 0, envFile, ports.length ? ports.join(',') : '-', init, local].join('\t'));
});
process.stdout.write(lines.join('\n') + '\n');
