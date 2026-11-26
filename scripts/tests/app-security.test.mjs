// The fallback of the scanner exceptions (fix round 2, security F1): `.cargo/audit.toml` and
// `osv-scanner.toml` ignore six advisories of Linux-only crates. If one of those crates reaches
// the macOS graph, `cargo deny check` (a step of `make security`, run here with the repo's
// deny.toml) must fail on it twice over: [bans] deny names the crate, and [advisories] reports
// the advisory even when the crate is a transitive dependency (unmaintained / unsound = "all").
// Each crate is pulled in through the parent the Linux tree uses, so it is never a direct
// dependency of the probe workspace.
// Needs `make security-db` (the advisory database and every crate of Cargo.lock, all targets):
// without it each case is skipped, naming that target.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const DB = join(ROOT, '.security-db', 'advisory-dbs');

// [ignored crate, the Linux-tree parent that pulls it in, the advisory the two ignore lists name]
const IGNORED = [
  ['glib', 'gtk', 'RUSTSEC-2024-0429'],
  ['proc-macro-error', 'gtk3-macros', 'RUSTSEC-2024-0370'],
  ['ttf-parser', 'ab_glyph', 'RUSTSEC-2026-0192'],
  ['zvariant', 'zbus', 'RUSTSEC-2026-0370'],
  ['zbus_names', 'zbus', 'RUSTSEC-2026-0371'],
  ['zvariant_derive', 'zvariant', 'RUSTSEC-2026-0372'],
];

function run(cmd, args) {
  const r = spawnSync(cmd, args, { cwd: ROOT, encoding: 'utf8' });
  return { code: r.status, out: `${r.stdout}${r.stderr}` };
}

// Versions from Cargo.lock (every target), so the probe follows lockfile updates.
function lockedVersions() {
  const r = spawnSync('cargo', ['metadata', '--format-version', '1', '--locked', '--offline'], {
    cwd: ROOT,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  });
  if (r.status !== 0) return null;
  const versions = new Map();
  for (const p of JSON.parse(r.stdout).packages) versions.set(p.name, p.version);
  return versions;
}

// A one-package workspace depending on `dep = "=version"`, resolved against a copy of Cargo.lock.
function probeWorkspace(dep, version) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-deny-'));
  mkdirSync(join(dir, 'src'));
  writeFileSync(join(dir, 'src', 'lib.rs'), '');
  writeFileSync(
    join(dir, 'Cargo.toml'),
    `[package]\nname = "probe"\nversion = "0.0.0"\nedition = "2021"\npublish = false\nlicense = "MIT"\n\n` +
      `[workspace]\n\n[dependencies]\n${dep} = "=${version}"\n`,
  );
  copyFileSync(join(ROOT, 'Cargo.lock'), join(dir, 'Cargo.lock'));
  return dir;
}

// The repo's deny.toml on the probe; cwd is the repo root, so its db-path resolves.
function denyCheck(dir) {
  return run('cargo', [
    'deny', '--offline', '--manifest-path', join(dir, 'Cargo.toml'), '--config', 'deny.toml', 'check', 'bans', 'advisories',
  ]);
}

const missing = existsSync(DB) ? null : 'no advisory database: run make security-db';
const versions = missing ? null : lockedVersions();
const skip = missing ?? (versions ? false : 'Cargo.lock crates not all cached: run make security-db');

for (const [crate, parent, advisory] of IGNORED) {
  test(`${crate} in the macOS graph (through ${parent}) fails cargo deny: banned and ${advisory}`, { skip }, () => {
    const version = versions.get(parent);
    assert.ok(version, `${parent} is not in Cargo.lock`);
    const dir = probeWorkspace(parent, version);
    try {
      const r = denyCheck(dir);
      assert.notEqual(r.code, 0, r.out);
      assert.match(r.out, new RegExp(`crate '${crate} = [^']+' is explicitly banned`), r.out);
      assert.ok(r.out.includes(advisory), `${advisory} not reported:\n${r.out}`);
      assert.match(r.out, /bans FAILED/);
      assert.match(r.out, /advisories FAILED/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
}

// Green side: a crate of the real macOS graph passes both checks with the same probe.
test('a macOS-graph crate (serde) passes cargo deny bans and advisories', { skip }, () => {
  const dir = probeWorkspace('serde', versions.get('serde'));
  try {
    const r = denyCheck(dir);
    assert.equal(r.code, 0, r.out);
    assert.match(r.out, /advisories ok, bans ok/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
