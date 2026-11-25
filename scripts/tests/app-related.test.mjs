// scripts/app-related.mjs: the test-related selection (plan F2).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { UsageError, filterset, select } from '../app-related.mjs';
import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const ROOT = '/w';

function pkg(name, dir, deps, uses) {
  return {
    id: `path+file:///w/${dir}#${name}@0.1.0`,
    name,
    manifest_path: `${ROOT}/${dir}/Cargo.toml`,
    dependencies: deps.map((d) => ({ name: d })),
    metadata: uses ? { app: { 'test-uses-bins': uses } } : null,
  };
}

function workspace(helperUses = ['agent']) {
  const packages = [
    pkg('ocui-core', 'crates/core', ['serde', 'serde_json', 'thiserror', 'toml', 'proptest'], null),
    pkg('agent', 'crates/agent', ['ocui-core', 'tokio'], null),
    pkg('helper', 'crates/helper', ['ocui-core', 'tokio'], helperUses),
  ];
  return { workspace_root: ROOT, workspace_members: packages.map((p) => p.id), packages };
}

const CASES = [
  ['agent-only file', ['crates/agent/src/runtime/helper_client.rs'], ['agent', 'helper']],
  ['agent cli', ['crates/agent/src/cli.rs'], ['agent', 'helper']],
  ['helper-only file', ['crates/helper/src/server/connection.rs'], ['helper']],
  ['core-only file', ['crates/core/src/ipc/frame.rs'], ['agent', 'helper', 'ocui-core']],
  ['rename core → agent (both paths)', ['crates/agent/x.rs', 'crates/core/x.rs'], ['agent', 'helper', 'ocui-core']],
  ['packaging script', ['packaging/bundle.sh'], ['agent', 'helper', 'ocui-core']],
  ['root manifest', ['Cargo.toml'], ['agent', 'helper', 'ocui-core']],
  ['docs only', ['docs/a.md', '.claude/x.md', 'README.md'], []],
  ['nested md outside docs', ['packaging/notes.md'], ['agent', 'helper', 'ocui-core']],
  ['nothing changed', [], []],
];

for (const [name, files, want] of CASES) {
  test(`select: ${name}`, () => {
    assert.deepEqual(select(workspace(), files), want);
  });
}

// Task 006 T55a: helper's tests run ocui-test-support's fake-openconnect binary; a change to
// it selects helper through test-uses-bins alone (no dependency edge in this workspace).
test('select: test-support fake selects helper through test-uses-bins', () => {
  const ws = workspace(['agent', 'ocui-test-support']);
  ws.packages.push(pkg('ocui-test-support', 'crates/test-support', ['tracing'], null));
  ws.workspace_members = ws.packages.map((p) => p.id);
  assert.deepEqual(select(ws, ['crates/test-support/src/bin/fake-openconnect.rs']), [
    'helper',
    'ocui-test-support',
  ]);
});

test('select: without the binary-use edge an agent-only diff misses helper', () => {
  assert.deepEqual(select(workspace([]), ['crates/agent/src/cli.rs']), ['agent']);
});

test('select: test-uses-bins naming a non-member is refused', () => {
  assert.throws(() => select(workspace(['TestOnlyBinXyz']), ['crates/agent/src/cli.rs']), UsageError);
});

test('filterset joins package() terms', () => {
  assert.equal(filterset(['agent', 'helper']), 'package(agent) | package(helper)');
  assert.equal(filterset([]), '');
});

// Review r1 N4 and its class: every script in scripts/*.mjs imports cleanly when
// process.argv[1] is undefined (`node -e`, `node --input-type=module`), running no main.
const SCRIPTS = join(dirname(fileURLToPath(import.meta.url)), '..');
for (const file of readdirSync(SCRIPTS).filter((f) => f.endsWith('.mjs'))) {
  test(`import without process.argv[1]: ${file}`, () => {
    const r = spawnSync(
      process.execPath,
      ['--input-type=module', '-e', `await import(${JSON.stringify(pathToFileURL(join(SCRIPTS, file)).href)});`],
      { encoding: 'utf8', cwd: tmpdir() },
    );
    assert.equal(r.status, 0, r.stderr);
    assert.equal(r.stdout, '');
  });
}
