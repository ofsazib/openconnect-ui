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
  ['TAP_TOKEN in build env', replaceOnce('      RELEASE_ARCH: ${{ matrix.arch }}\n', '      RELEASE_ARCH: ${{ matrix.arch }}\n      T: ${{ secrets.TAP_TOKEN }}\n'), 'release.yml: jobs.build.env.T: expression refused'],
  ["secrets['TAP_TOKEN'] in cask", replaceOnce('      VERSION: ${{ needs.verify.outputs.version }}\n    outputs:\n      bundle-id', "      VERSION: ${{ needs.verify.outputs.version }}\n      T: ${{ secrets['TAP_TOKEN'] }}\n    outputs:\n      bundle-id"), 'release.yml: jobs.cask.env.T: expression refused'],
  ['toJSON(secrets) in scan', replaceOnce('      GH_REPO: ${{ github.repository }}\n    steps:\n      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0\n        with:\n          persist-credentials: false\n      - name: fetch', '      GH_REPO: ${{ github.repository }}\n      ALL: ${{ toJSON(secrets) }}\n    steps:\n      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0\n        with:\n          persist-credentials: false\n      - name: fetch'), 'release.yml: jobs.scan.env.ALL: expression refused'],
  ['TAP_TOKEN in tap job-level env (wrong path)', replaceOnce('      REF: ${{ github.ref }}\n      VERSION', '      REF: ${{ github.ref }}\n      TAP_TOKEN: ${{ secrets.TAP_TOKEN }}\n      VERSION'), 'release.yml: jobs.tap.env.TAP_TOKEN: expression refused'],
  ['TAP_TOKEN on the checkout of this repo', replaceOnce('          fetch-depth: 0\n          persist-credentials: false\n      - name: never move', '          fetch-depth: 0\n          persist-credentials: false\n          token: ${{ secrets.TAP_TOKEN }}\n      - name: never move'), 'release.yml: jobs.tap.steps[0].with.token: expression refused'],
  ['github.token in build', replaceOnce('      BUILD_NUMBER: ${{ github.run_number }}\n', '      BUILD_NUMBER: ${{ github.run_number }}\n      GH_TOKEN: ${{ github.token }}\n'), 'release.yml: jobs.build.env.GH_TOKEN: expression refused'],
  ['secrets: inherit (job key)', replaceOnce('  verify:\n    if:', '  verify:\n    secrets: inherit\n    if:'), 'release.yml: jobs.verify.secrets: unknown job key'],
  ['a job-level uses (reusable workflow)', replaceOnce('  verify:\n    if:', '  verify:\n    uses: ofsazib/x/.github/workflows/y.yml@main\n    if:'), 'release.yml: jobs.verify.uses: unknown job key'],
  ['permissions: write-all', replaceOnce('permissions: {}\n', 'permissions: write-all\n'), 'release.yml: permissions: top-level permissions must be {}'],
  ['top-level contents: read', replaceOnce('permissions: {}\n', 'permissions:\n  contents: read\n'), 'release.yml: permissions: top-level permissions must be {}'],
  ['contents: write on tap', replaceOnce('    permissions:\n      contents: read\n    concurrency:\n      group: homebrew-tap', '    permissions:\n      contents: write\n    concurrency:\n      group: homebrew-tap'), 'release.yml: jobs.tap.permissions: must be exactly {"contents":"read"}'],
  ['an action pinned by tag', replaceOnce('      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0\n        with:\n          fetch-depth: 0\n          persist-credentials: false\n      - name: workflow lint', '      - uses: actions/checkout@v4\n        with:\n          fetch-depth: 0\n          persist-credentials: false\n      - name: workflow lint'), 'release.yml: jobs.verify.steps[0].uses: not an allowed action pinned to a commit'],
  ['an action outside the list (test-defined)', replaceOnce('      - name: workflow lint\n', `      - uses: ocui-test/evil@${'a'.repeat(40)}\n      - name: workflow lint\n`), 'release.yml: jobs.verify.steps[1].uses: not an allowed action pinned to a commit'],
  ['an expression inside run', replaceOnce('        run: node scripts/release/brew-current.mjs openconnect\n', '        run: echo ${{ github.ref_name }} && node scripts/release/brew-current.mjs openconnect\n'), 'release.yml: jobs.build.steps[1].run: an expression inside run'],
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

// Task 034.01 (AC1, G2): runner images against the closed list RUNNERS.
const ARM_ROW = '          - arch: arm64\n            runner: macos-15\n';
const X86_ROW = '          - arch: x86_64\n            runner: macos-15-intel\n';
const IT_RUNNERS = '        runner: [macos-15, macos-15-intel]\n';
const IT_MSG = 'release.yml: jobs.install-test.strategy.matrix.runner: must be exactly the build runners [macos-15, macos-15-intel]';
const STRATEGY_MSG = 'release.yml: jobs.build.strategy: must be exactly matrix.include rows {arch, runner} for arm64 and x86_64';
REFUSED.push(
  ['macos-14 in the build matrix', replaceOnce(ARM_ROW, ARM_ROW.replace('macos-15', 'macos-14')), 'release.yml: jobs.build.strategy.matrix.include[0].runner: macos-14 is not an image of RUNNERS'],
  ['macos-14 in install-test', replaceOnce(IT_RUNNERS, '        runner: [macos-14, macos-15-intel]\n'), IT_MSG],
  ['runs-on macos-14 on verify', replaceOnce("    if: github.repository == 'ofsazib/openconnect-ui'\n    runs-on: macos-15\n", "    if: github.repository == 'ofsazib/openconnect-ui'\n    runs-on: macos-14\n"), 'release.yml: jobs.verify.runs-on: macos-14 is not an image of RUNNERS'],
  ['arm64 row on an Intel image', replaceOnce(ARM_ROW, ARM_ROW.replace('macos-15', 'macos-15-intel')), 'release.yml: jobs.build.strategy.matrix.include[0].runner: macos-15-intel runs x86_64, not arm64'],
  ['arm64 row on a newer image', replaceOnce(ARM_ROW, ARM_ROW.replace('macos-15', 'macos-26')), 'release.yml: jobs.build.strategy.matrix.include[0].runner: macos-26 is not the oldest arm64 image of RUNNERS (macos-15)'],
  ['x86_64 row on a newer image', replaceOnce(X86_ROW, X86_ROW.replace('macos-15-intel', 'macos-26-intel')), 'release.yml: jobs.build.strategy.matrix.include[1].runner: macos-26-intel is not the oldest x86_64 image of RUNNERS (macos-15-intel)'],
  ['a third matrix row', replaceOnce(X86_ROW, `${X86_ROW}          - arch: arm64\n            runner: macos-26\n`), STRATEGY_MSG],
  ['a matrix row key os', replaceOnce(ARM_ROW, `${ARM_ROW}            os: x\n`), STRATEGY_MSG],
  ['fail-fast on build', replaceOnce('    strategy:\n      matrix:\n        include:\n', '    strategy:\n      fail-fast: false\n      matrix:\n        include:\n'), STRATEGY_MSG],
  ['a runner key in the build matrix', replaceOnce('      matrix:\n        include:\n', '      matrix:\n        runner: [macos-15]\n        include:\n'), STRATEGY_MSG],
  ['two arm64 rows', replaceOnce(X86_ROW, '          - arch: arm64\n            runner: macos-15\n'), 'release.yml: jobs.build.strategy.matrix.include: must hold arch arm64 and arch x86_64 once each'],
  ['install-test without the Intel image', replaceOnce(IT_RUNNERS, '        runner: [macos-15]\n'), IT_MSG],
  ['install-test with macos-26 added', replaceOnce(IT_RUNNERS, '        runner: [macos-15, macos-15-intel, macos-26]\n'), IT_MSG],
  ['build runs-on matrix.arch', replaceOnce('    runs-on: ${{ matrix.runner }}\n    timeout-minutes: 120\n', '    runs-on: ${{ matrix.arch }}\n    timeout-minutes: 120\n'), 'release.yml: jobs.build.runs-on: must be exactly ${{ matrix.runner }}'],
  ['install-test runs-on a literal', replaceOnce('    runs-on: ${{ matrix.runner }}\n    timeout-minutes: 45\n', '    runs-on: macos-15\n    timeout-minutes: 45\n'), 'release.yml: jobs.install-test.runs-on: must be exactly ${{ matrix.runner }}'],
  ['cask runs-on an array', replaceOnce('  cask:\n    needs: [verify, build]\n    runs-on: macos-15\n', '  cask:\n    needs: [verify, build]\n    runs-on: [macos-15]\n'), 'release.yml: jobs.cask.runs-on: ["macos-15"] is not an image of RUNNERS'],
  ['strategy on publish', replaceOnce('  publish:\n    needs: [verify, build, cask]\n', '  publish:\n    needs: [verify, build, cask]\n    strategy:\n      matrix:\n        x: [1]\n'), 'release.yml: jobs.publish.strategy: not allowed'],
  // Default branch: images the test defines, and the moving label.
  ['test-defined image on cask', replaceOnce('  cask:\n    needs: [verify, build]\n    runs-on: macos-15\n', '  cask:\n    needs: [verify, build]\n    runs-on: ocui-test-image-9\n'), 'release.yml: jobs.cask.runs-on: ocui-test-image-9 is not an image of RUNNERS'],
  ['test-defined image in the x86_64 row', replaceOnce(X86_ROW, X86_ROW.replace('macos-15-intel', 'ocui-test-image-9')), 'release.yml: jobs.build.strategy.matrix.include[1].runner: ocui-test-image-9 is not an image of RUNNERS'],
  ['macos-latest on scan', replaceOnce('    needs: [verify, build, cask, publish, install-test, tap]\n    runs-on: macos-15\n', '    needs: [verify, build, cask, publish, install-test, tap]\n    runs-on: macos-latest\n'), 'release.yml: jobs.scan.runs-on: macos-latest is not an image of RUNNERS'],
);

test('allowed: other jobs on any RUNNERS image (publish on macos-26, tap on macos-26-intel)', () => {
  const r = lintCopy((d) => {
    let t = RELEASE;
    for (const [from, to] of [
      ['    needs: [verify, build, cask]\n    runs-on: macos-15\n', '    needs: [verify, build, cask]\n    runs-on: macos-26\n'],
      ['    needs: [verify, cask, install-test]\n    runs-on: macos-15\n', '    needs: [verify, cask, install-test]\n    runs-on: macos-26-intel\n'],
    ]) {
      assert.equal(t.split(from).length - 1, 1, from);
      t = t.replace(from, to);
    }
    writeFileSync(join(d, 'release.yml'), t);
  });
  assert.equal(r.code, 0, r.err);
});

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
  ['secrets in check.yml', (d) => writeFileSync(join(d, 'check.yml'), readFileSync(join(WORKFLOWS, 'check.yml'), 'utf8').replace('run: make check', 'run: make check\n        env:\n          T: ${{ secrets.TAP_TOKEN }}')), 'check.yml: jobs.app.steps[2].env.T: expression refused'],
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
  assert.ok(r.err.includes('evil.yaml: jobs.x.steps[0].env.T: expression refused'), r.err);
});

test('usage: no argument → exit 2', () => {
  assert.equal(spawnSync('node', [LINT], { encoding: 'utf8' }).status, 2);
});

test('CHECKOUT pin used by the real workflow is the one the edits anchor on', () => {
  assert.ok(RELEASE.includes(CHECKOUT));
});

// Fix round 2 (review r1 F2, plan G2): expressions are parsed, never matched as text. Each shape is
// inserted as a YAML double-quoted value (JSON.stringify) at a non-site path of release.yml (a
// `build` job env, a `tap` step env, a `build` matrix row) and of check.yml (a step env).
const CHECK = readFileSync(join(WORKFLOWS, 'check.yml'), 'utf8');
const SITES = {
  'release.yml build env': [
    (v) => replaceOnce('      BUILD_NUMBER: ${{ github.run_number }}\n', `      BUILD_NUMBER: \${{ github.run_number }}\n      T: ${JSON.stringify(v)}\n`),
    'release.yml: jobs.build.env.T: expression refused',
  ],
  'release.yml tap step env': [
    (v) => replaceOnce('      - name: commit and push the cask\n', `      - name: commit and push the cask\n        env:\n          T: ${JSON.stringify(v)}\n`),
    'release.yml: jobs.tap.steps[4].env.T: expression refused',
  ],
  // Task 034.01: the build matrix's shape is closed (runner rules), so a build step name is the
  // third release.yml site.
  'release.yml build step name': [
    (v) => replaceOnce('      - name: zip\n', `      - name: ${JSON.stringify(v)}\n`),
    'release.yml: jobs.build.steps[4].name: expression refused',
  ],
  'check.yml step env': [
    (v) => (d) => {
      assert.equal(CHECK.split('run: make check').length - 1, 1);
      writeFileSync(join(d, 'check.yml'), CHECK.replace('run: make check', `run: make check\n        env:\n          T: ${JSON.stringify(v)}`));
    },
    'check.yml: jobs.app.steps[2].env.T: expression refused',
  ],
};

// [shape, reason fragment]: refused at every site above.
const REFUSED_EXPRESSIONS = [
  ['${{ github.token }}', 'github.token is not allowed here'],
  ['${{ github.TOKEN }}', 'github.TOKEN is not allowed here'],
  ['${{github.token}}', 'github.token is not allowed here'],
  ['${{ GitHub.Token }}', 'github.Token is not allowed here'],
  ['${{ github . token }}', 'github.token is not allowed here'],
  ['${{ (github).token }}', 'github must be read as github.<field>'],
  ["${{ github['token'] }}", "'[' is not part of the allowed grammar"],
  ['${{ github["token"] }}', "'[' is not part of the allowed grammar"],
  ["${{ github[format('{0}{1}', 'tok', 'en')] }}", "'[' is not part of the allowed grammar"],
  ['${{ github }}', 'github must be read as github.<field>'],
  ['${{ toJSON(github) }}', 'function toJSON() is not allowed'],
  ['${{ ToJson(github) }}', 'function ToJson() is not allowed'],
  ['${{ fromJSON(toJSON(github)).token }}', 'function fromJSON() is not allowed'],
  ["${{ format('{0}', github.token) }}", 'github.token is not allowed here'],
  ['${{ github.event }}', 'github.event is not allowed here'],
  ['${{ github.* }}', "'*' is not part of the allowed grammar"],
  ['${{ secrets.TAP_TOKEN }}', 'context secrets is not allowed'],
  ['${{ SeCrEtS.TAP_TOKEN }}', 'context SeCrEtS is not allowed'],
  ["${{ secrets['TAP_TOKEN'] }}", "'[' is not part of the allowed grammar"],
  ['${{ github .token }}', 'github.token is not allowed here'],
  ['${{ github.token.x }}', 'github.token is not allowed here'],
  ['${{ toJSON(secrets) }}', 'function toJSON() is not allowed'],
  ['${{ env.GH_TOKEN }}', 'context env is not allowed'],
  ['ref ${{ github.ref }} then ${{ github.token }}', 'github.token is not allowed here'],
  ["${{ '}}' }}${{ github.token }}", 'github.token is not allowed here'],
  ['${{ github.token', 'an unterminated ${{'],
  ["${{ 'x }}", 'an unterminated ${{'],
  // Default branches, each with a construct defined here.
  ['${{ ocuiTestContext.x }}', 'context ocuiTestContext is not allowed'],
  ['${{ ocuiTestFn(1) }}', 'function ocuiTestFn() is not allowed'],
  ['${{ github.ocui_test_field }}', 'github.ocui_test_field is not allowed here'],
  ['${{ 1 ~ 2 }}', "'~' is not part of the allowed grammar"],
];
for (const [site, [edit, line]] of Object.entries(SITES)) {
  for (const [shape, reason] of REFUSED_EXPRESSIONS) {
    test(`refused (${site}): ${shape}`, () => {
      const r = lintCopy(edit(shape));
      assert.equal(r.code, 1, r.err);
      assert.ok(r.err.includes(`${line}: ${reason}`), r.err);
      assert.equal(r.out, '');
    });
  }
}

// Allowed shapes (the other side of each rule): pass at every site.
const ALLOWED_EXPRESSIONS = [
  '${{ github.ref }}',
  '${{ GITHUB.REF_NAME }}',
  '${{ github.run_id }}-${{ github.sha }}',
  "${{ format('{0}-{1}', github.repository, matrix.arch) }}",
  "${{ contains(github.ref, 'refs/tags/') && !cancelled() }}",
  "${{ 'github.token' }}",
  "${{ 'it''s }}' }}",
  'text naming github.token and secrets outside any expression',
  '${{ needs.verify.outputs.version }}',
  '${{ 1 == 0x1 }}',
];
for (const [site, [edit]] of Object.entries(SITES)) {
  for (const shape of ALLOWED_EXPRESSIONS) {
    test(`allowed (${site}): ${shape}`, () => {
      const r = lintCopy(edit(shape));
      assert.equal(r.code, 0, r.err);
    });
  }
}

// `if` values are whole expressions (no `${{ }}` needed) and are parsed the same way.
const withCheckStepIf = (cond) => (d) =>
  writeFileSync(join(d, 'check.yml'), CHECK.replace('        run: make check\n', `        run: make check\n        if: ${JSON.stringify(cond)}\n`));
test('refused: a bare if reading the token in check.yml', () => {
  const r = lintCopy(withCheckStepIf("contains(github.token, 'a')"));
  assert.equal(r.code, 1);
  assert.ok(r.err.includes('check.yml: jobs.app.steps[2].if: expression refused: github.token is not allowed here'), r.err);
});
test('refused: a bare if dumping github in check.yml', () => {
  const r = lintCopy(withCheckStepIf("toJSON(github) != ''"));
  assert.equal(r.code, 1);
  assert.ok(r.err.includes('check.yml: jobs.app.steps[2].if: expression refused: function toJSON() is not allowed'), r.err);
});
test('allowed: a bare if on github.ref in check.yml', () => {
  assert.equal(lintCopy(withCheckStepIf("github.ref == 'refs/heads/main'")).code, 0);
});

// Token sites stay exact: another value at the site's own path is parsed and refused.
test('refused: github.TOKEN at the publish GH_TOKEN site', () => {
  const r = lintCopy((d) => {
    const from = '      GH_TOKEN: ${{ github.token }}\n      GH_REPO: ${{ github.repository }}\n      VERSION';
    assert.equal(RELEASE.split(from).length - 1, 1);
    writeFileSync(join(d, 'release.yml'), RELEASE.replace(from, from.replace('github.token', 'github.TOKEN')));
  });
  assert.equal(r.code, 1);
  assert.ok(r.err.includes('release.yml: jobs.publish.env.GH_TOKEN: expression refused: github.TOKEN is not allowed here'), r.err);
});

// Keys: an expression in a key, or a `secrets` key (a reusable workflow's `secrets: inherit`).
const KEYS = [
  ['an expression key in check.yml', (d) => writeFileSync(join(d, 'check.yml'), CHECK.replace('run: make check', 'run: make check\n        env:\n          ${{ github.token }}: x')), 'check.yml: jobs.app.steps[2].env["${{ github.token }}"]: a key holding an expression or named secrets'],
  ['secrets: inherit in check.yml', (d) => writeFileSync(join(d, 'check.yml'), CHECK.replace('  app:\n', '  app:\n    secrets: inherit\n')), 'check.yml: jobs.app.secrets: a key holding an expression or named secrets'],
  ['SECRETS key in check.yml', (d) => writeFileSync(join(d, 'check.yml'), CHECK.replace('  app:\n', '  app:\n    SECRETS: inherit\n')), 'check.yml: jobs.app.SECRETS: a key holding an expression or named secrets'],
];
for (const [name, edit, errPart] of KEYS) {
  test(`refused: ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1);
    assert.ok(r.err.includes(errPart), r.err);
  });
}
