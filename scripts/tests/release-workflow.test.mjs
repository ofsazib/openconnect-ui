// Task 034 AC 5 (nothing published after a failure), AC 6 / §8b (triggers, token, permissions),
// §13 concurrency (the tap job's group) and plan F3 (every workflow file): scripts/release/
// workflow-lint.mjs on the real .github/workflows and on copies with one edit each.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const LINT = join(ROOT, 'scripts/release/workflow-lint.mjs');
const WORKFLOWS = join(ROOT, '.github/workflows');
const RELEASE = readFileSync(join(WORKFLOWS, 'release.yml'), 'utf8');
const CHECKOUT = 'actions/checkout@11d5960a326750d5838078e36cf38b85af677262';

function lint(dir) {
  const r = spawnSync('node', [LINT, dir], { encoding: 'utf8' });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

/** A copy of the workflows dir; `edit(dir)` changes it; returns the lint result. */
function lintCopy(edit) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-wf-'));
  try {
    cpSync(WORKFLOWS, dir, { recursive: true });
    edit(dir);
    return lint(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** An edit of release.yml replacing `from` (which must occur exactly once) with `to`. */
function replaceOnce(from, to) {
  return (dir) => {
    assert.equal(RELEASE.split(from).length - 1, 1, `the edit's anchor must occur once: ${from}`);
    writeFileSync(join(dir, 'release.yml'), RELEASE.replace(from, to));
  };
}

test('the real workflows pass', () => {
  const r = lint(WORKFLOWS);
  assert.equal(r.code, 0, r.err);
  assert.equal(r.out, 'workflow-lint: 2 files ok\n');
});

test('an unchanged copy passes', () => {
  const r = lintCopy(() => {});
  assert.equal(r.code, 0, r.err);
});

// [name, edit, stderr line fragment]: each → exit 1.
const REFUSED = [
  // AC 6 / §8b: triggers.
  ['pull_request', replaceOnce('"on":\n  push:\n', '"on":\n  pull_request:\n  push:\n'), 'release.yml: on: the trigger must be exactly push of tags v*'],
  ['pull_request_target', replaceOnce('"on":\n  push:\n', '"on":\n  pull_request_target:\n  push:\n'), 'release.yml: on: the trigger'],
  ['workflow_dispatch', replaceOnce('"on":\n  push:\n', '"on":\n  workflow_dispatch:\n  push:\n'), 'release.yml: on: the trigger'],
  ['workflow_run', replaceOnce('"on":\n  push:\n', '"on":\n  workflow_run:\n    workflows: [check]\n  push:\n'), 'release.yml: on: the trigger'],
  ['schedule', replaceOnce('"on":\n  push:\n', '"on":\n  schedule:\n    - cron: "0 0 * * *"\n  push:\n'), 'release.yml: on: the trigger'],
  ['push.branches', replaceOnce('    tags: ["v*"]\n', '    tags: ["v*"]\n    branches: [main]\n'), 'release.yml: on: the trigger'],
  ['tags *', replaceOnce('    tags: ["v*"]\n', '    tags: ["*"]\n'), 'release.yml: on: the trigger'],
  ['an unquoted on (parses as true)', replaceOnce('"on":\n', 'on:\n'), 'release.yml: true: unknown top-level key'],
  ['a YAML anchor and alias', replaceOnce('permissions: {}\n', 'x-perm: &p {}\npermissions: *p\n'), 'release.yml: (top): does not parse'],
  // AC 6 / §8b: the token.
  ['TAP_TOKEN in build env', replaceOnce('      RELEASE_ARCH: ${{ matrix.arch }}\n', '      RELEASE_ARCH: ${{ matrix.arch }}\n      T: ${{ secrets.TAP_TOKEN }}\n'), 'release.yml: jobs.build.env.T: a string naming a token'],
  ["secrets['TAP_TOKEN'] in cask", replaceOnce('      VERSION: ${{ needs.verify.outputs.version }}\n    outputs:\n      bundle-id', "      VERSION: ${{ needs.verify.outputs.version }}\n      T: ${{ secrets['TAP_TOKEN'] }}\n    outputs:\n      bundle-id"), 'release.yml: jobs.cask.env.T: a string naming a token'],
  ['toJSON(secrets) in scan', replaceOnce('      GH_REPO: ${{ github.repository }}\n    steps:\n      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0\n        with:\n          persist-credentials: false\n      - name: fetch', '      GH_REPO: ${{ github.repository }}\n      ALL: ${{ toJSON(secrets) }}\n    steps:\n      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0\n        with:\n          persist-credentials: false\n      - name: fetch'), 'release.yml: jobs.scan.env.ALL: a string naming a token'],
  ['TAP_TOKEN in tap job-level env (wrong path)', replaceOnce('      REF: ${{ github.ref }}\n      VERSION', '      REF: ${{ github.ref }}\n      TAP_TOKEN: ${{ secrets.TAP_TOKEN }}\n      VERSION'), 'release.yml: jobs.tap.env.TAP_TOKEN: a string naming a token'],
  ['TAP_TOKEN on the checkout of this repo', replaceOnce('          fetch-depth: 0\n          persist-credentials: false\n      - name: never move', '          fetch-depth: 0\n          persist-credentials: false\n          token: ${{ secrets.TAP_TOKEN }}\n      - name: never move'), 'release.yml: jobs.tap.steps[0].with.token: a string naming a token'],
  ['github.token in build', replaceOnce('      BUILD_NUMBER: ${{ github.run_number }}\n', '      BUILD_NUMBER: ${{ github.run_number }}\n      GH_TOKEN: ${{ github.token }}\n'), 'release.yml: jobs.build.env.GH_TOKEN: a string naming a token'],
  ['secrets: inherit (job key)', replaceOnce('  verify:\n    if:', '  verify:\n    secrets: inherit\n    if:'), 'release.yml: jobs.verify.secrets: unknown job key'],
  ['a job-level uses (reusable workflow)', replaceOnce('  verify:\n    if:', '  verify:\n    uses: ofsazib/x/.github/workflows/y.yml@main\n    if:'), 'release.yml: jobs.verify.uses: unknown job key'],
  ['permissions: write-all', replaceOnce('permissions: {}\n', 'permissions: write-all\n'), 'release.yml: permissions: top-level permissions must be {}'],
  ['top-level contents: read', replaceOnce('permissions: {}\n', 'permissions:\n  contents: read\n'), 'release.yml: permissions: top-level permissions must be {}'],
  ['contents: write on tap', replaceOnce('    permissions:\n      contents: read\n    concurrency:\n      group: homebrew-tap', '    permissions:\n      contents: write\n    concurrency:\n      group: homebrew-tap'), 'release.yml: jobs.tap.permissions: must be exactly {"contents":"read"}'],
  ['an action pinned by tag', replaceOnce('      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0\n        with:\n          fetch-depth: 0\n          persist-credentials: false\n      - name: workflow lint', '      - uses: actions/checkout@v4\n        with:\n          fetch-depth: 0\n          persist-credentials: false\n      - name: workflow lint'), 'release.yml: jobs.verify.steps[0].uses: not an allowed action pinned to a commit'],
  ['an action outside the list (test-defined)', replaceOnce('      - name: workflow lint\n', `      - uses: ocui-test/evil@${'a'.repeat(40)}\n      - name: workflow lint\n`), 'release.yml: jobs.verify.steps[1].uses: not an allowed action pinned to a commit'],
  ['an expression inside run', replaceOnce('        run: brew install openconnect\n', '        run: echo ${{ github.ref_name }} && brew install openconnect\n'), 'release.yml: jobs.build.steps[1].run: an expression inside run'],
  // AC 5: nothing published after a failure.
  ['if: always() on publish', replaceOnce('  publish:\n    needs:', '  publish:\n    if: always()\n    needs:'), 'release.yml: jobs.publish.if: not allowed'],
  ['continue-on-error on a build step', replaceOnce('        run: make release-adhoc\n', '        run: make release-adhoc\n        continue-on-error: true\n'), 'release.yml: jobs.build.steps[3].continue-on-error: unknown step key'],
  ['continue-on-error on a job', replaceOnce('  build:\n    needs: [verify]\n', '  build:\n    needs: [verify]\n    continue-on-error: true\n'), 'release.yml: jobs.build.continue-on-error: unknown job key'],
  ['a step if', replaceOnce('        run: bash scripts/release/publish.sh', "        if: success() || failure()\n        run: bash scripts/release/publish.sh"), 'release.yml: jobs.publish.steps[2].if: unknown step key'],
  ['publish without build in needs', replaceOnce('  publish:\n    needs: [verify, build, cask]', '  publish:\n    needs: [verify, cask]'), 'release.yml: jobs.publish.needs: must be exactly [build, cask, verify]'],
  ['tap without install-test in needs', replaceOnce('  tap:\n    needs: [verify, cask, install-test]', '  tap:\n    needs: [verify, cask]'), 'release.yml: jobs.tap.needs: must be exactly [cask, install-test, verify]'],
  ['verify without the repository if (forks)', replaceOnce("    if: github.repository == 'ofsazib/openconnect-ui'\n", ''), "release.yml: jobs.verify.if: must be exactly github.repository == 'ofsazib/openconnect-ui'"],
  ['a test-defined job', replaceOnce('  scan:\n', `  ocui-test-job:\n    runs-on: macos-15\n    steps:\n      - run: echo hi\n  scan:\n`), 'release.yml: jobs.ocui-test-job: unknown job'],
  // §13 concurrency.
  ['tap cancel-in-progress true', replaceOnce('      group: homebrew-tap\n      cancel-in-progress: false\n', '      group: homebrew-tap\n      cancel-in-progress: true\n'), 'release.yml: jobs.tap.concurrency: must be exactly'],
  ['tap without concurrency', replaceOnce('    concurrency:\n      group: homebrew-tap\n      cancel-in-progress: false\n', ''), 'release.yml: jobs.tap.concurrency: must be exactly'],
  ['the run-level group cancelling', replaceOnce('  cancel-in-progress: false\njobs:', '  cancel-in-progress: true\njobs:'), 'release.yml: concurrency: must be'],
];

for (const [name, edit, errPart] of REFUSED) {
  test(`refused: ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.ok(r.err.includes(errPart), `${name}: ${r.err}`);
    assert.equal(r.out, '');
  });
}

// Other workflow files.
const OTHER = [
  ['secrets in check.yml', (d) => writeFileSync(join(d, 'check.yml'), readFileSync(join(WORKFLOWS, 'check.yml'), 'utf8').replace('run: make check', 'run: make check\n        env:\n          T: ${{ secrets.TAP_TOKEN }}')), 'check.yml: jobs.app.steps[2].env.T: a string naming a token'],
  ['a write permission in check.yml', (d) => writeFileSync(join(d, 'check.yml'), readFileSync(join(WORKFLOWS, 'check.yml'), 'utf8').replace('  contents: read', '  contents: write')), "check.yml: permissions.contents: permission 'write'"],
  ['check.yml without top-level permissions', (d) => writeFileSync(join(d, 'check.yml'), readFileSync(join(WORKFLOWS, 'check.yml'), 'utf8').replace('permissions:\n  contents: read\n', '')), 'check.yml: permissions: a top-level permissions mapping is required'],
  ['pull_request_target in check.yml', (d) => writeFileSync(join(d, 'check.yml'), readFileSync(join(WORKFLOWS, 'check.yml'), 'utf8').replace('  workflow_dispatch:\n', '  workflow_dispatch:\n  pull_request_target:\n')), 'check.yml: on.pull_request_target: trigger not allowed'],
  // F3: every entry of the directory.
  ['evil.yaml with pull_request_target and the token', (d) => writeFileSync(join(d, 'evil.yaml'), '"on":\n  pull_request_target:\npermissions:\n  contents: read\njobs:\n  x:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo "$T"\n        env:\n          T: ${{ secrets.TAP_TOKEN }}\n'), 'evil.yaml: on.pull_request_target: trigger not allowed'],
  ['ocui-test.yml.bak', (d) => writeFileSync(join(d, 'ocui-test.yml.bak'), RELEASE), 'workflow-lint: ocui-test.yml.bak: not a known workflow file'],
  ['a subdirectory sub/ holding x.yml', (d) => { mkdirSync(join(d, 'sub')); writeFileSync(join(d, 'sub/x.yml'), RELEASE); }, 'workflow-lint: sub: not a known workflow file'],
  ['a symlink link.yml', (d) => symlinkSync(join(d, 'release.yml'), join(d, 'link.yml')), 'workflow-lint: link.yml: not a known workflow file'],
  ['release.yml missing', (d) => rmSync(join(d, 'release.yml')), 'workflow-lint: release.yml is missing'],
  ['an unparsable file', (d) => writeFileSync(join(d, 'bad.yml'), 'a: [\n'), 'workflow-lint: bad.yml: (top): does not parse'],
];
for (const [name, edit, errPart] of OTHER) {
  test(`refused: ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.ok(r.err.includes(errPart), `${name}: ${r.err}`);
  });
}

test('evil.yaml also names its token string', () => {
  const r = lintCopy((d) =>
    writeFileSync(join(d, 'evil.yaml'), '"on":\n  push:\npermissions:\n  contents: read\njobs:\n  x:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo\n        env:\n          T: ${{ secrets.TAP_TOKEN }}\n'),
  );
  assert.equal(r.code, 1);
  assert.ok(r.err.includes('evil.yaml: jobs.x.steps[0].env.T: a string naming a token'), r.err);
});

test('usage: no argument → exit 2', () => {
  assert.equal(spawnSync('node', [LINT], { encoding: 'utf8' }).status, 2);
});

test('CHECKOUT pin used by the real workflow is the one the edits anchor on', () => {
  assert.ok(RELEASE.includes(CHECKOUT));
});
