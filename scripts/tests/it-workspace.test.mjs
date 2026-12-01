// make it stays out of make check (task 016, ADR 0003, AC4): crates/it is its own cargo workspace,
// so the root workspace's members (what every --workspace command in check builds) never include
// it, and `make help` lists the `it` target. Both read parsed output: `cargo metadata` JSON and
// make's own help listing.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join, sep } from 'node:path';
import { realpathSync } from 'node:fs';

const ROOT = realpathSync(join(dirname(fileURLToPath(import.meta.url)), '..', '..'));
const IT_DIR = join(ROOT, 'crates', 'it');

function metadata(args) {
  const r = spawnSync('cargo', ['metadata', '--format-version', '1', '--no-deps', '--locked', '--offline', ...args], {
    cwd: ROOT,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  });
  assert.equal(r.status, 0, r.stderr);
  return JSON.parse(r.stdout);
}

test('crates/it is not a member (or default member) of the root workspace', () => {
  const meta = metadata([]);
  const byId = new Map(meta.packages.map((p) => [p.id, p]));
  const under = (id) => realpathSync(dirname(byId.get(id).manifest_path)).startsWith(IT_DIR + sep) ||
    realpathSync(dirname(byId.get(id).manifest_path)) === IT_DIR;
  assert.ok(meta.workspace_members.length >= 4, 'the root members are listed');
  assert.deepEqual(meta.workspace_members.filter(under), []);
  assert.deepEqual((meta.workspace_default_members ?? []).filter(under), []);
  assert.ok(!meta.packages.some((p) => p.name === 'ocui-it'));
});

test('crates/it is the root of its own workspace', () => {
  const meta = metadata(['--manifest-path', join(IT_DIR, 'Cargo.toml')]);
  assert.equal(realpathSync(meta.workspace_root), IT_DIR);
  assert.deepEqual(
    meta.workspace_members.map((id) => meta.packages.find((p) => p.id === id).name),
    ['ocui-it'],
  );
});

test('make help lists it', () => {
  const r = spawnSync('make', ['-s', 'help'], {
    cwd: ROOT,
    encoding: 'utf8',
    env: { ...process.env, MAKEFLAGS: '', MFLAGS: '', MAKELEVEL: '' },
  });
  assert.equal(r.status, 0, r.stderr);
  const lines = r.stdout.split('\n');
  assert.ok(lines.some((l) => /^ {2}it {2,}ocserv integration test/.test(l)), r.stdout);
});
