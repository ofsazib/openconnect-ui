#!/usr/bin/env node
// The app's `make test-related` selection: which workspace crates' tests a diff needs.
//
// usage: node scripts/app-related.mjs [--files-out <file>]
//   Prints a nextest filterset (`package(a) | package(b)`) on stdout, or nothing when no crate is
//   selected; with --files-out, writes the changed files it classified, one per line.
// Changed files: `git diff --name-only --no-renames origin/dev...HEAD`, the uncommitted changes
// (`git diff --name-only --no-renames HEAD`) and untracked, not ignored files. `--no-renames`
// lists a moved file at its old and its new path, so both crates are selected.
// Classification (closed list), per file:
//   inside a workspace member's folder          → that member
//   under docs/ or .claude/, or a root *.md     → no member
//   any other path                              → every member (the widest selection)
// Then, until nothing changes, every member is added that (1) depends on a selected member
// (cargo dependency of any kind) or (2) lists a selected member in its
// `[package.metadata.app] test-uses-bins` (its tests run that member's binary).
// Exit: 0; 2 when `test-uses-bins` names a crate that is not a workspace member, or git or cargo
// fails. Members and edges come from `cargo metadata --format-version 1` (parsed JSON).
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { relative } from 'node:path';
import { pathToFileURL } from 'node:url';

export class UsageError extends Error {}

/** The workspace members of a `cargo metadata` document: name, folder (relative), edges. */
export function members(meta) {
  const ids = new Set(meta.workspace_members);
  const pkgs = meta.packages.filter((p) => ids.has(p.id));
  const names = new Set(pkgs.map((p) => p.name));
  return pkgs.map((p) => {
    const uses = p.metadata?.app?.['test-uses-bins'] ?? [];
    for (const u of uses) {
      if (!names.has(u)) throw new UsageError(`${p.name}: test-uses-bins names '${u}', which is not a workspace member`);
    }
    const dir = relative(meta.workspace_root, p.manifest_path.replace(/\/Cargo\.toml$/, ''));
    const deps = p.dependencies.map((d) => d.name).filter((n) => names.has(n));
    return { name: p.name, dir, deps, uses };
  });
}

function classify(file, list) {
  const owner = list.find((m) => m.dir !== '' && file.startsWith(`${m.dir}/`));
  if (owner) return [owner.name];
  if (file.startsWith('docs/') || file.startsWith('.claude/') || (!file.includes('/') && file.endsWith('.md'))) return [];
  return list.map((m) => m.name);
}

/** The sorted member names whose tests the changed `files` need. */
export function select(meta, files) {
  const list = members(meta);
  const selected = new Set(files.flatMap((f) => classify(f, list)));
  let grew = true;
  while (grew) {
    grew = false;
    for (const m of list) {
      if (!selected.has(m.name) && [...m.deps, ...m.uses].some((n) => selected.has(n))) {
        selected.add(m.name);
        grew = true;
      }
    }
  }
  return [...selected].sort();
}

export function filterset(names) {
  return names.map((n) => `package(${n})`).join(' | ');
}

function lines(cmd, args) {
  return execFileSync(cmd, args, { encoding: 'utf8' }).split('\n').filter(Boolean);
}

function main(argv) {
  const at = argv.indexOf('--files-out');
  const filesOut = at >= 0 ? argv[at + 1] : undefined;
  if ((at >= 0 && !filesOut) || argv.length !== (at >= 0 ? 2 : 0)) {
    process.stderr.write('usage: node scripts/app-related.mjs [--files-out <file>]\n');
    return 2;
  }
  try {
    const meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--no-deps', '--locked'], { encoding: 'utf8', maxBuffer: 64 << 20 }));
    const files = [
      ...new Set([
        ...lines('git', ['diff', '--name-only', '--no-renames', 'origin/dev...HEAD']),
        ...lines('git', ['diff', '--name-only', '--no-renames', 'HEAD']),
        ...lines('git', ['ls-files', '--others', '--exclude-standard']),
      ]),
    ].sort();
    const names = select(meta, files);
    if (filesOut) writeFileSync(filesOut, files.map((f) => `${f}\n`).join(''));
    if (names.length) process.stdout.write(`${filterset(names)}\n`);
    process.stderr.write(`app-related: ${files.length} changed file(s) → ${names.length ? names.join(', ') : 'no crate'}\n`);
    return 0;
  } catch (e) {
    process.stderr.write(`app-related: ${e.message}\n`);
    return 2;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) process.exit(main(process.argv.slice(2)));
