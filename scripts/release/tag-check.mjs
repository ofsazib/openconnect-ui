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
// Exit 2: wrong arguments (a missing, repeated or unknown flag; a --ref not under refs/tags/).
import { execFileSync } from 'node:child_process';
import { compare, format, parseVersion } from '../lib/semver.mjs';

function die(code, message) {
  process.stderr.write(`${message}\n`);
  process.exit(code);
}

const USAGE =
  'usage: node scripts/release/tag-check.mjs --ref <refs/tags/vX.Y.Z> --main <ref>\n' +
  '       node scripts/release/tag-check.mjs newest --ref <refs/tags/vX.Y.Z>';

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

const { '--ref': ref, '--main': main } = parseArgs(argv, ['--ref', '--main']);
const name = tagName(ref);
const version = releaseVersion(name);

const meta = JSON.parse(run('cargo', ['metadata', '--no-deps', '--format-version', '1', '--offline']));
const members = new Set(meta.workspace_members);
const versions = [...new Set(meta.packages.filter((p) => members.has(p.id)).map((p) => p.version))].sort();
if (versions.length !== 1) {
  die(1, `tag-check: the workspace members have more than one version: ${versions.join(', ')}`);
}
if (versions[0] !== format(version)) {
  die(1, `tag-check: tag ${name} does not match the workspace version ${versions[0]}`);
}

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
