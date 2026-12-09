#!/usr/bin/env node
// The release workflow's tag checks (task 034, plan G1 and G7). Runs in the repo checkout (cwd).
//
// usage: node scripts/release/tag-check.mjs --ref <refs/tags/…> --main <ref>
//   Passes (prints `version=X.Y.Z` for $GITHUB_OUTPUT) only when, in this order:
//   - the tag name is `v` + an X.Y.Z of scripts/lib/semver.mjs (else exit 1 `is not a release tag`);
//   - every workspace member (`cargo metadata --no-deps`) has one and the same version, equal to
//     X.Y.Z (else exit 1);
//   - `git rev-parse <ref>^{commit}` equals `git rev-parse HEAD` (the checkout is the tag), and
//     `git merge-base --is-ancestor <commit> <main>` succeeds (else exit 1 `is not on <main>`).
// usage: node scripts/release/tag-check.mjs newest --ref <refs/tags/…>
//   Passes (prints `newest: <tag>`) when the tag's version is not lower than that of any tag
//   `git tag -l 'v*'` lists whose name parses (others are ignored); else exit 1.
// usage: node scripts/release/tag-check.mjs verify --event <event> --ref <ref> --main <ref>
//   The release workflow's verify step (task 034.04), by --event (closed list):
//   - push: with a refs/tags/ ref exactly the first form above; with refs/heads/main the main cache
//     run (task 034.05: the workspace version only, as workflow_dispatch); any other ref → exit 2
//     `a push of <ref> is not a v* tag or main`;
//   - workflow_dispatch (the dry run, which publishes nothing): only that every workspace member
//     has one and the same version, an X.Y.Z of scripts/lib/semver.mjs (else exit 1); --ref may be
//     any non-empty ref and is not checked against the version or main; prints `version=X.Y.Z`;
//   - schedule (task 049: the keep-warm run; GitHub runs a schedule on the default branch, main):
//     only with --ref refs/heads/main (any other ref → exit 2 `a scheduled run of <ref> is not
//     main`), then the workspace version only, as workflow_dispatch;
//   - any other event → exit 2 `--event '<e>' is not push, schedule or workflow_dispatch`.
// Exit 2: wrong arguments (a missing, repeated or unknown flag; a --ref not under refs/tags/).
import { execFileSync } from 'node:child_process';
import { compare, format, parseVersion } from '../lib/semver.mjs';

function die(code, message) {
  process.stderr.write(`${message}\n`);
  process.exit(code);
}

const USAGE =
  'usage: node scripts/release/tag-check.mjs --ref <refs/tags/vX.Y.Z> --main <ref>\n' +
  '       node scripts/release/tag-check.mjs newest --ref <refs/tags/vX.Y.Z>\n' +
  '       node scripts/release/tag-check.mjs verify --event <push|schedule|workflow_dispatch> --ref <ref> --main <ref>';

function parseArgs(argv, allowed) {
  const out = {};
  for (let i = 0; i < argv.length; i += 2) {
    const k = argv[i];
    const v = argv[i + 1];
    if (!allowed.includes(k) || v === undefined || k in out) die(2, USAGE);
    out[k] = v;
  }
  for (const k of allowed) if (!(k in out)) die(2, USAGE);
  return out;
}

function tagName(ref) {
  if (!ref.startsWith('refs/tags/') || ref.length === 'refs/tags/'.length) {
    die(2, `tag-check: --ref '${ref}' is not a tag ref`);
  }
  return ref.slice('refs/tags/'.length);
}

function releaseVersion(name) {
  const v = name.startsWith('v') ? parseVersion(name.slice(1)) : null;
  if (!v) die(1, `tag-check: '${name}' is not a release tag v<X.Y.Z>`);
  return v;
}

function run(cmd, args) {
  return execFileSync(cmd, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
}

const argv = process.argv.slice(2);
if (argv[0] === 'newest') {
  const { '--ref': ref } = parseArgs(argv.slice(1), ['--ref']);
  const name = tagName(ref);
  const mine = releaseVersion(name);
  let newest = null;
  for (const t of run('git', ['tag', '-l', 'v*']).split('\n')) {
    const v = parseVersion(t.slice(1));
    if (v && (!newest || compare(v, newest) > 0)) newest = v;
  }
  if (newest && compare(mine, newest) < 0) {
    die(1, `tag-check: ${name} is older than v${format(newest)}: the cask is not changed`);
  }
  process.stdout.write(`newest: ${name}\n`);
  process.exit(0);
}

/** The one version every workspace member has (exit 1 when they differ). */
function workspaceVersion() {
  const meta = JSON.parse(run('cargo', ['metadata', '--no-deps', '--format-version', '1', '--offline']));
  const members = new Set(meta.workspace_members);
  const versions = [...new Set(meta.packages.filter((p) => members.has(p.id)).map((p) => p.version))].sort();
  if (versions.length !== 1) {
    die(1, `tag-check: the workspace members have more than one version: ${versions.join(', ')}`);
  }
  return versions[0];
}

/** The tag check of the first usage form; prints `version=X.Y.Z` and exits 0, or exits 1/2. */
function tagCheck(ref, main) {
  const name = tagName(ref);
  const version = releaseVersion(name);
  const ws = workspaceVersion();
  if (ws !== format(version)) die(1, `tag-check: tag ${name} does not match the workspace version ${ws}`);
  let commit;
  try {
    commit = run('git', ['rev-parse', '--verify', `${ref}^{commit}`]);
  } catch {
    die(1, `tag-check: ${ref} does not name a commit`);
  }
  if (commit !== run('git', ['rev-parse', 'HEAD'])) die(1, "tag-check: HEAD is not the tag's commit");
  try {
    execFileSync('git', ['merge-base', '--is-ancestor', commit, main], { stdio: 'ignore' });
  } catch {
    die(1, `tag-check: commit ${commit} is not on ${main}`);
  }
  process.stdout.write(`version=${format(version)}\n`);
  process.exit(0);
}

if (argv[0] === 'verify') {
  const { '--event': event, '--ref': ref, '--main': main } = parseArgs(argv.slice(1), ['--event', '--ref', '--main']);
  if (event === 'push' && ref.startsWith('refs/tags/')) tagCheck(ref, main);
  if (event === 'push' && ref !== 'refs/heads/main') die(2, `tag-check: a push of ${ref} is not a v* tag or main`);
  if (event === 'schedule' && ref !== 'refs/heads/main') die(2, `tag-check: a scheduled run of ${ref} is not main`);
  if (!['push', 'schedule', 'workflow_dispatch'].includes(event)) die(2, `tag-check: --event '${event}' is not push, schedule or workflow_dispatch`);
  if (ref === '') die(2, USAGE);
  const ws = workspaceVersion();
  const v = parseVersion(ws);
  if (!v || format(v) !== ws) die(1, `tag-check: the workspace version '${ws}' is not X.Y.Z`);
  process.stdout.write(`version=${ws}\n`);
  process.exit(0);
}

const { '--ref': ref, '--main': main } = parseArgs(argv, ['--ref', '--main']);
tagCheck(ref, main);
