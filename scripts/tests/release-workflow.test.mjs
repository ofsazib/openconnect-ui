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
const CHECKOUT = 'actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1';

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

/** The text of job `name` in `text` (from its `  name:` line to the next job or the end). */
function jobSection(text, name) {
  const start = text.indexOf(`\n  ${name}:\n`);
  assert.ok(start >= 0, `no job ${name}`);
  const next = text.slice(start + 1).search(/\n {2}[a-z][a-z-]*:\n/);
  return [start + 1, next < 0 ? text.length : start + 1 + next + 1];
}

/** An edit of release.yml replacing `from` (exactly once inside job `job`) with `to`. */
function replaceInJob(job, from, to) {
  return (dir) => {
    const [a, b] = jobSection(RELEASE, job);
    const sec = RELEASE.slice(a, b);
    assert.equal(sec.split(from).length - 1, 1, `the edit's anchor must occur once in ${job}: ${from}`);
    writeFileSync(join(dir, 'release.yml'), RELEASE.slice(0, a) + sec.replace(from, to) + RELEASE.slice(b));
  };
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
  assert.equal(r.out, 'workflow-lint: 3 files ok\n');
});

test('an unchanged copy passes', () => {
  const r = lintCopy(() => {});
  assert.equal(r.code, 0, r.err);
});

// Round 2 F2: the whole refusal line of a release.yml `on` other than the lint's ON; it names each
// trigger ON holds, the Monday/Thursday schedule's cron included.
const RELEASE_ON_LINE = 'workflow-lint: release.yml: on: the trigger must be exactly push of tags v* and of branch main, workflow_dispatch (no inputs) and the Monday/Thursday schedule cron "37 4 * * 1,4"\n';

// [name, edit, stderr line fragment]: each → exit 1.
const REFUSED = [
  // AC 6 / §8b: triggers.
  ['pull_request', replaceOnce('"on":\n  push:\n', '"on":\n  pull_request:\n  push:\n'), RELEASE_ON_LINE],
  ['pull_request_target', replaceOnce('"on":\n  push:\n', '"on":\n  pull_request_target:\n  push:\n'), RELEASE_ON_LINE],
  // Task 034.04: workflow_dispatch is required, without inputs.
  ['workflow_dispatch removed', replaceOnce('  workflow_dispatch:\n', ''), RELEASE_ON_LINE],
  ['workflow_dispatch with inputs', replaceOnce('  workflow_dispatch:\n', '  workflow_dispatch:\n    inputs:\n      ref:\n        type: string\n'), RELEASE_ON_LINE],
  ['workflow_dispatch as {}', replaceOnce('  workflow_dispatch:\n', '  workflow_dispatch: {}\n'), RELEASE_ON_LINE],
  ['workflow_run', replaceOnce('"on":\n  push:\n', '"on":\n  workflow_run:\n    workflows: [check]\n  push:\n'), RELEASE_ON_LINE],
  ['schedule with another cron (task 049: the schedule is exactly the Mon/Thu one)', replaceOnce('    - cron: "37 4 * * 1,4"\n', '    - cron: "0 0 * * *"\n'), RELEASE_ON_LINE],
  // Task 034.05 (W2): the push of main is exactly branches: ["main"].
  ['push.branches main and dev', replaceOnce('    branches: ["main"]\n', '    branches: [main, dev]\n'), RELEASE_ON_LINE],
  ['push.branches removed', replaceOnce('    branches: ["main"]\n', ''), RELEASE_ON_LINE],
  ['push.branches-ignore', replaceOnce('    branches: ["main"]\n', '    branches: ["main"]\n    branches-ignore: [dev]\n'), RELEASE_ON_LINE],
  ['push.branches a pattern', replaceOnce('    branches: ["main"]\n', '    branches: ["ma*"]\n'), RELEASE_ON_LINE],
  ['push.paths', replaceOnce('    branches: ["main"]\n', '    branches: ["main"]\n    paths: ["**"]\n'), RELEASE_ON_LINE],
  ['tags *', replaceOnce('    tags: ["v*"]\n', '    tags: ["*"]\n'), RELEASE_ON_LINE],
  ['an unquoted on (parses as true)', replaceOnce('"on":\n', 'on:\n'), 'release.yml: true: unknown top-level key'],
  ['a YAML anchor and alias', replaceOnce('permissions: {}\n', 'x-perm: &p {}\npermissions: *p\n'), 'release.yml: (top): does not parse'],
  // AC 6 / §8b: the token.
  ['TAP_TOKEN in build env', replaceOnce('      RELEASE_ARCH: ${{ matrix.arch }}\n', '      RELEASE_ARCH: ${{ matrix.arch }}\n      T: ${{ secrets.TAP_TOKEN }}\n'), 'release.yml: jobs.build.env.T: expression refused'],
  ["secrets['TAP_TOKEN'] in cask", replaceInJob('cask', '      VERSION: ${{ needs.verify.outputs.version }}\n    outputs:\n      bundle-id', "      VERSION: ${{ needs.verify.outputs.version }}\n      T: ${{ secrets['TAP_TOKEN'] }}\n    outputs:\n      bundle-id"), 'release.yml: jobs.cask.env.T: expression refused'],
  ['toJSON(secrets) in scan', replaceOnce('      GH_REPO: ${{ github.repository }}\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1\n        with:\n          persist-credentials: false\n      - name: fetch', '      GH_REPO: ${{ github.repository }}\n      ALL: ${{ toJSON(secrets) }}\n    steps:\n      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1\n        with:\n          persist-credentials: false\n      - name: fetch'), 'release.yml: jobs.scan.env.ALL: expression refused'],
  ['TAP_TOKEN in tap job-level env (wrong path)', replaceOnce('      REF: ${{ github.ref }}\n      VERSION', '      REF: ${{ github.ref }}\n      TAP_TOKEN: ${{ secrets.TAP_TOKEN }}\n      VERSION'), 'release.yml: jobs.tap.env.TAP_TOKEN: expression refused'],
  ['TAP_TOKEN on the checkout of this repo', replaceOnce('          fetch-depth: 0\n          persist-credentials: false\n      - name: never move', '          fetch-depth: 0\n          persist-credentials: false\n          token: ${{ secrets.TAP_TOKEN }}\n      - name: never move'), 'release.yml: jobs.tap.steps[0].with.token: expression refused'],
  ['github.token in build', replaceOnce('      BUILD_NUMBER: ${{ github.run_number }}\n', '      BUILD_NUMBER: ${{ github.run_number }}\n      GH_TOKEN: ${{ github.token }}\n'), 'release.yml: jobs.build.env.GH_TOKEN: expression refused'],
  ['secrets: inherit (job key)', replaceOnce('  verify:\n    if:', '  verify:\n    secrets: inherit\n    if:'), 'release.yml: jobs.verify.secrets: unknown job key'],
  ['a job-level uses (reusable workflow)', replaceOnce('  verify:\n    if:', '  verify:\n    uses: ofsazib/x/.github/workflows/y.yml@main\n    if:'), 'release.yml: jobs.verify.uses: unknown job key'],
  ['permissions: write-all', replaceOnce('permissions: {}\n', 'permissions: write-all\n'), 'release.yml: permissions: top-level permissions must be {}'],
  ['top-level contents: read', replaceOnce('permissions: {}\n', 'permissions:\n  contents: read\n'), 'release.yml: permissions: top-level permissions must be {}'],
  ['contents: write on tap', replaceOnce('    permissions:\n      contents: read\n    concurrency:\n      group: homebrew-tap', '    permissions:\n      contents: write\n    concurrency:\n      group: homebrew-tap'), 'release.yml: jobs.tap.permissions: must be exactly {"contents":"read"}'],
  ['an action pinned by tag', replaceOnce('      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1\n        with:\n          fetch-depth: 0\n          persist-credentials: false\n      - name: workflow lint', '      - uses: actions/checkout@v4\n        with:\n          fetch-depth: 0\n          persist-credentials: false\n      - name: workflow lint'), 'release.yml: jobs.verify.steps[0].uses: not an allowed action pinned to a commit'],
  ['an action outside the list (test-defined)', replaceOnce('      - name: workflow lint\n', `      - uses: ocui-test/evil@${'a'.repeat(40)}\n      - name: workflow lint\n`), 'release.yml: jobs.verify.steps[1].uses: not an allowed action pinned to a commit'],
  ['an expression inside run', replaceOnce('        run: node scripts/release/brew-install.mjs install openconnect\n', '        run: echo ${{ github.ref_name }} && node scripts/release/brew-install.mjs install openconnect\n'), 'release.yml: jobs.build.steps[5].run: an expression inside run'],
  // AC 5: nothing published after a failure.
  ['if: always() on publish', replaceInJob('publish', `    if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')\n`, '    if: always()\n'), "release.yml: jobs.publish.if: must be exactly github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')"],
  ['continue-on-error on a build step', replaceOnce('        run: make release-adhoc\n', '        run: make release-adhoc\n        continue-on-error: true\n'), 'release.yml: jobs.build.steps[8].continue-on-error: unknown step key'],
  ['continue-on-error on a job', replaceOnce('  build:\n    needs: [verify]\n', '  build:\n    needs: [verify]\n    continue-on-error: true\n'), 'release.yml: jobs.build.continue-on-error: unknown job key'],
  ['a step if', replaceOnce('        run: bash scripts/release/publish.sh', "        if: success() || failure()\n        run: bash scripts/release/publish.sh"), 'release.yml: jobs.publish.steps[2].if: unknown step key'],
  ['publish without build in needs', replaceInJob('publish', '    needs: [verify, build, cask]', '    needs: [verify, cask]'), 'release.yml: jobs.publish.needs: must be exactly [build, cask, verify]'],
  ['tap without install-test in needs', replaceInJob('tap', '    needs: [verify, cask, install-test]', '    needs: [verify, cask]'), 'release.yml: jobs.tap.needs: must be exactly [cask, install-test, verify]'],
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
/** An edit inside the install-test job. */
const inIt = (from, to) => replaceInJob('install-test', from, to);
const IT_MSG = 'release.yml: jobs.install-test.strategy.matrix.runner: must be exactly the build runners [macos-15, macos-15-intel]';
const STRATEGY_MSG = 'release.yml: jobs.build.strategy: must be exactly matrix.include rows {arch, runner} for arm64 and x86_64';
REFUSED.push(
  ['macos-14 in the build matrix', replaceOnce(ARM_ROW, ARM_ROW.replace('macos-15', 'macos-14')), 'release.yml: jobs.build.strategy.matrix.include[0].runner: macos-14 is not an image of RUNNERS'],
  ['macos-14 in install-test', inIt(IT_RUNNERS, '        runner: [macos-14, macos-15-intel]\n'), IT_MSG],
  ['runs-on macos-14 on verify', replaceOnce("    if: github.repository == 'ofsazib/openconnect-ui'\n    runs-on: macos-15\n", "    if: github.repository == 'ofsazib/openconnect-ui'\n    runs-on: macos-14\n"), 'release.yml: jobs.verify.runs-on: macos-14 is not an image of RUNNERS'],
  ['arm64 row on an Intel image', replaceOnce(ARM_ROW, ARM_ROW.replace('macos-15', 'macos-15-intel')), 'release.yml: jobs.build.strategy.matrix.include[0].runner: macos-15-intel runs x86_64, not arm64'],
  ['arm64 row on a newer image', replaceOnce(ARM_ROW, ARM_ROW.replace('macos-15', 'macos-26')), 'release.yml: jobs.build.strategy.matrix.include[0].runner: macos-26 is not the oldest arm64 image of RUNNERS (macos-15)'],
  ['x86_64 row on a newer image', replaceOnce(X86_ROW, X86_ROW.replace('macos-15-intel', 'macos-26-intel')), 'release.yml: jobs.build.strategy.matrix.include[1].runner: macos-26-intel is not the oldest x86_64 image of RUNNERS (macos-15-intel)'],
  ['a third matrix row', replaceOnce(X86_ROW, `${X86_ROW}          - arch: arm64\n            runner: macos-26\n`), STRATEGY_MSG],
  ['a matrix row key os', replaceOnce(ARM_ROW, `${ARM_ROW}            os: x\n`), STRATEGY_MSG],
  ['fail-fast on build', replaceOnce('    strategy:\n      matrix:\n        include:\n', '    strategy:\n      fail-fast: false\n      matrix:\n        include:\n'), STRATEGY_MSG],
  ['a runner key in the build matrix', replaceOnce('      matrix:\n        include:\n', '      matrix:\n        runner: [macos-15]\n        include:\n'), STRATEGY_MSG],
  ['two arm64 rows', replaceOnce(X86_ROW, '          - arch: arm64\n            runner: macos-15\n'), 'release.yml: jobs.build.strategy.matrix.include: must hold arch arm64 and arch x86_64 once each'],
  ['install-test without the Intel image', inIt(IT_RUNNERS, '        runner: [macos-15]\n'), IT_MSG],
  ['install-test with macos-26 added', inIt(IT_RUNNERS, '        runner: [macos-15, macos-15-intel, macos-26]\n'), IT_MSG],
  ['build runs-on matrix.arch', replaceOnce('    runs-on: ${{ matrix.runner }}\n    timeout-minutes: 180\n', '    runs-on: ${{ matrix.arch }}\n    timeout-minutes: 180\n'), 'release.yml: jobs.build.runs-on: must be exactly ${{ matrix.runner }}'],
  ['install-test runs-on a literal', inIt('    runs-on: ${{ matrix.runner }}\n    timeout-minutes: 45\n', '    runs-on: macos-15\n    timeout-minutes: 45\n'), 'release.yml: jobs.install-test.runs-on: must be exactly ${{ matrix.runner }}'],
  ['cask runs-on an array', replaceInJob('cask', '    needs: [verify, build]\n    runs-on: macos-15\n', '    needs: [verify, build]\n    runs-on: [macos-15]\n'), 'release.yml: jobs.cask.runs-on: ["macos-15"] is not an image of RUNNERS'],
  ['strategy on publish', replaceInJob('publish', '    needs: [verify, build, cask]\n', '    needs: [verify, build, cask]\n    strategy:\n      matrix:\n        x: [1]\n'), 'release.yml: jobs.publish.strategy: not allowed'],
  // Default branch: images the test defines, and the moving label.
  ['test-defined image on cask', replaceInJob('cask', '    needs: [verify, build]\n    runs-on: macos-15\n', '    needs: [verify, build]\n    runs-on: ocui-test-image-9\n'), 'release.yml: jobs.cask.runs-on: ocui-test-image-9 is not an image of RUNNERS'],
  ['test-defined image in the x86_64 row', replaceOnce(X86_ROW, X86_ROW.replace('macos-15-intel', 'ocui-test-image-9')), 'release.yml: jobs.build.strategy.matrix.include[1].runner: ocui-test-image-9 is not an image of RUNNERS'],
  ['macos-latest on scan', replaceInJob('scan', '    runs-on: macos-15\n', '    runs-on: macos-latest\n'), 'release.yml: jobs.scan.runs-on: macos-latest is not an image of RUNNERS'],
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
  ['secrets in check.yml', (d) => writeFileSync(join(d, 'check.yml'), readFileSync(join(WORKFLOWS, 'check.yml'), 'utf8').replace('run: make check', 'run: make check\n        env:\n          T: ${{ secrets.TAP_TOKEN }}')), 'check.yml: jobs.app.steps[5].env.T: expression refused'],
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
const CHECK_IF_TEXT = "github.event_name == 'pull_request' || github.ref == 'refs/heads/dev' || startsWith(github.ref, 'refs/heads/task/')";
/** check.yml with a third job `extra` (CHECK_IF, one run step) before coverage. */
const CHECK_EXTRA = (() => {
  assert.equal(CHECK.split('  coverage:\n').length - 1, 1);
  return CHECK.replace('  coverage:\n', `  extra:\n    if: ${CHECK_IF_TEXT}\n    runs-on: macos-latest\n    steps:\n      - run: echo extra\n  coverage:\n`);
})();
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
    'release.yml: jobs.build.steps[10].name: expression refused',
  ],
  // Task 049: app and coverage equal APP / COVERAGE, so the check.yml site is a step of a third
  // job with CHECK_IF (CHECK_EXTRA), where every other rule still applies.
  'check.yml step env': [
    (v) => (d) => writeFileSync(join(d, 'check.yml'), CHECK_EXTRA.replace('run: echo extra', `run: echo extra\n        env:\n          T: ${JSON.stringify(v)}`)),
    'check.yml: jobs.extra.steps[0].env.T: expression refused',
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
  writeFileSync(join(d, 'check.yml'), CHECK_EXTRA.replace('      - run: echo extra\n', `      - run: echo extra\n        if: ${JSON.stringify(cond)}\n`));
test('refused: a bare if reading the token in check.yml', () => {
  const r = lintCopy(withCheckStepIf("contains(github.token, 'a')"));
  assert.equal(r.code, 1);
  assert.ok(r.err.includes('check.yml: jobs.extra.steps[0].if: expression refused: github.token is not allowed here'), r.err);
});
test('refused: a bare if dumping github in check.yml', () => {
  const r = lintCopy(withCheckStepIf("toJSON(github) != ''"));
  assert.equal(r.code, 1);
  assert.ok(r.err.includes('check.yml: jobs.extra.steps[0].if: expression refused: function toJSON() is not allowed'), r.err);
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
  ['an expression key in check.yml', (d) => writeFileSync(join(d, 'check.yml'), CHECK.replace('run: make check', 'run: make check\n        env:\n          ${{ github.token }}: x')), 'check.yml: jobs.app.steps[5].env["${{ github.token }}"]: a key holding an expression or named secrets'],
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

// ---- Task 034.04: the dry run (Guard A) and the caches (Guard B) ----
const PUSH_IF_LINE = "    if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')\n";
const DISPATCH_IF_LINE = "    if: github.event_name == 'workflow_dispatch'\n";
const DRY_IF_LINE = "    if: github.event_name == 'workflow_dispatch' || (github.event_name == 'push' && github.ref == 'refs/heads/main')\n";
const PUSH_IF_MSG = "must be exactly github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')";

test('the real release.yml: dispatch reaches exactly verify, build, dry-cask, dry-install-test, scan (no reach problem)', () => {
  const r = lint(WORKFLOWS);
  assert.equal(r.code, 0, r.err);
  assert.ok(!r.err.includes('reaches'));
});

// [name, edit, stderr fragments (each must appear)]: each → exit 1.
const DRY = [
  // §13: publish / cask / tap reachable from a dispatch, or an if without the tag ref.
  ['publish if DISPATCH_IF', replaceInJob('publish', PUSH_IF_LINE, DISPATCH_IF_LINE), [`release.yml: jobs.publish.if: ${PUSH_IF_MSG}`, 'release.yml: jobs: push-tag reaches [build, cask, scan, verify], not [build, cask, install-test, publish, scan, tap, verify]']],
  ['cask and publish if DISPATCH_IF', (d) => {
    let t = RELEASE;
    for (const job of ['cask', 'publish']) {
      const [a, b] = jobSection(t, job);
      t = t.slice(0, a) + t.slice(a, b).replace(PUSH_IF_LINE, DISPATCH_IF_LINE) + t.slice(b);
    }
    writeFileSync(join(d, 'release.yml'), t);
  }, ['release.yml: jobs.cask: workflow_dispatch reaches a tag-only job', 'release.yml: jobs.publish: workflow_dispatch reaches a tag-only job', 'release.yml: jobs.publish.permissions: workflow_dispatch reaches a job with a write permission', 'release.yml: jobs: workflow_dispatch reaches [build, cask, dry-cask, dry-install-test, publish, scan, verify]']],
  ['publish if removed', replaceInJob('publish', PUSH_IF_LINE, ''), [`release.yml: jobs.publish.if: ${PUSH_IF_MSG}`]],
  ['publish if github.event_name == push (no tag ref)', replaceInJob('publish', PUSH_IF_LINE, "    if: github.event_name == 'push'\n"), [`release.yml: jobs.publish.if: ${PUSH_IF_MSG}`, 'is not in IF_EVENTS']],
  ['cask if removed', replaceInJob('cask', PUSH_IF_LINE, ''), [`release.yml: jobs.cask.if: ${PUSH_IF_MSG}`, 'release.yml: jobs.cask: workflow_dispatch reaches a tag-only job']],
  ['tap if github.event_name == push (no tag ref)', replaceInJob('tap', PUSH_IF_LINE, "    if: github.event_name == 'push'\n"), [`release.yml: jobs.tap.if: ${PUSH_IF_MSG}`]],
  ['tap if DISPATCH_IF', replaceInJob('tap', PUSH_IF_LINE, DISPATCH_IF_LINE), [`release.yml: jobs.tap.if: ${PUSH_IF_MSG}`]],
  ['publish if wrapped in ${{ }}', replaceInJob('publish', PUSH_IF_LINE, "    if: ${{ github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v') }}\n"), [`release.yml: jobs.publish.if: ${PUSH_IF_MSG}`]],
  ['publish if in other case', replaceInJob('publish', PUSH_IF_LINE, "    if: Github.Event_Name == 'push' && startsWith(github.ref, 'refs/tags/v')\n"), [`release.yml: jobs.publish.if: ${PUSH_IF_MSG}`]],
  // Default branch: an if the lint does not know (defined here).
  ["dry-cask if github.event_name != 'workflow_dispatch'", replaceInJob('dry-cask', DRY_IF_LINE, "    if: github.event_name != 'workflow_dispatch'\n"), ["release.yml: jobs.dry-cask.if: \"github.event_name != 'workflow_dispatch'\" is not in IF_EVENTS"]],
  ['dry-install-test if PUSH_IF', replaceInJob('dry-install-test', DRY_IF_LINE, PUSH_IF_LINE), ['release.yml: jobs: workflow_dispatch reaches [build, dry-cask, scan, verify], not [build, dry-cask, dry-install-test, scan, verify]']],
  ['tap needs only verify', replaceInJob('tap', '    needs: [verify, cask, install-test]\n', '    needs: [verify]\n'), ['release.yml: jobs.tap.needs: must be exactly [cask, install-test, verify]']],
  // §13: TAP_TOKEN and contents: write only in tag-reachable jobs.
  ['TAP_TOKEN in dry-cask env', replaceInJob('dry-cask', '    env:\n', '    env:\n      T: ${{ secrets.TAP_TOKEN }}\n'), ['release.yml: jobs.dry-cask.env.T: expression refused']],
  ['TAP_TOKEN in a dry-install-test step with', replaceInJob('dry-install-test', '        with:\n          name: cask\n', '        with:\n          name: cask\n          token: ${{ secrets.TAP_TOKEN }}\n'), ['release.yml: jobs.dry-install-test.steps[1].with.token: expression refused']],
  ['contents: write on dry-cask', replaceInJob('dry-cask', '    permissions:\n      contents: read\n', '    permissions:\n      contents: write\n'), ['release.yml: jobs.dry-cask.permissions: must be exactly {"contents":"read"}', 'release.yml: jobs.dry-cask.permissions: workflow_dispatch reaches a job with a write permission']],
  ['github.token in dry-install-test', replaceInJob('dry-install-test', '    env:\n', '    env:\n      GH_TOKEN: ${{ github.token }}\n'), ['release.yml: jobs.dry-install-test.env.GH_TOKEN: expression refused']],
  // Parity: dry-cask runs the cask job's steps.
  ['dry-cask step differs from cask', replaceInJob('dry-cask', '      - name: render the cask\n', '      - name: render a cask\n'), ['release.yml: jobs.dry-cask.steps: must equal jobs.cask.steps']],
  ['dry-cask without the cask-source-check (task 048)', replaceInJob('dry-cask', '          brew ruby scripts/release/cask-source-check.rb cask/openconnect-ui.rb\n', ''), ['release.yml: jobs.dry-cask.steps: must equal jobs.cask.steps']],
  ['dry-cask without the cask-sudo-check (task 048)', replaceInJob('dry-cask', '          node scripts/release/cask-sudo-check.mjs cask-info.json --bundle-id "$id"\n', ''), ['release.yml: jobs.dry-cask.steps: must equal jobs.cask.steps']],
  ['dry-cask without the audit', replaceInJob('dry-cask', '          brew audit --cask --strict ofsazib/tap/openconnect-ui\n', ''), ['release.yml: jobs.dry-cask.steps: must equal jobs.cask.steps']],
  ['dry-cask on another image', replaceInJob('dry-cask', '    runs-on: macos-15\n', '    runs-on: macos-26\n'), ['release.yml: jobs.dry-cask.runs-on: must equal jobs.cask.runs-on']],
  ['dry-cask without outputs', replaceInJob('dry-cask', '    outputs:\n      bundle-id: ${{ steps.render.outputs.bundle-id }}\n', ''), ['release.yml: jobs.dry-cask.outputs: must equal jobs.cask.outputs']],
  ['dry-cask removed', (d) => { const [a, b] = jobSection(RELEASE, 'dry-cask'); writeFileSync(join(d, 'release.yml'), RELEASE.slice(0, a) + RELEASE.slice(b)); }, ['release.yml: jobs.dry-cask: missing job']],
  // AC6: dry-install-test on both build runners.
  ['dry-install-test without the Intel image', replaceInJob('dry-install-test', IT_RUNNERS, '        runner: [macos-15]\n'), ['release.yml: jobs.dry-install-test.strategy.matrix.runner: must be exactly the build runners [macos-15, macos-15-intel]']],
  ['dry-install-test runs-on a literal', replaceInJob('dry-install-test', '    runs-on: ${{ matrix.runner }}\n', '    runs-on: macos-15\n'), ['release.yml: jobs.dry-install-test.runs-on: must be exactly ${{ matrix.runner }}']],
  // Guard B: the cache steps' exact inputs, only in build.
  ['restore-keys on the brew restore', replaceInJob('build', '          path: .ocui-brew-cache\n      - name: restore the cached kegs', '          path: .ocui-brew-cache\n          restore-keys: ocui-brew-\n      - name: restore the cached kegs'), ['release.yml: jobs.build.steps[3].with: must be exactly {"key":"${{ steps.brew-key.outputs.key }}","path":".ocui-brew-cache"}']],
  ['the brew restore keyed by hashFiles', replaceInJob('build', '          key: ${{ steps.brew-key.outputs.key }}\n          path: .ocui-brew-cache\n      - name: restore', "          key: ${{ hashFiles('Cargo.lock') }}\n          path: .ocui-brew-cache\n      - name: restore"), ['release.yml: jobs.build.steps[3].with: must be exactly']],
  ['the brew restore on another path', replaceInJob('build', '          path: .ocui-brew-cache\n      - name: restore the cached kegs', '          path: ~/Library/Caches\n      - name: restore the cached kegs'), ['release.yml: jobs.build.steps[3].with: must be exactly']],
  ['lookup-only on the brew restore', replaceInJob('build', '          path: .ocui-brew-cache\n      - name: restore the cached kegs', '          path: .ocui-brew-cache\n          lookup-only: true\n      - name: restore the cached kegs'), ['release.yml: jobs.build.steps[3].with: must be exactly']],
  ['the brew restore without its id', replaceInJob('build', '        id: brew-restore\n', ''), ['release.yml: jobs.build.steps[3].id: must be exactly brew-restore']],
  ['the brew save with another key', replaceInJob('build', '# v6.1.0\n        with:\n          key: ${{ steps.brew-key.outputs.key }}\n          path: .ocui-brew-cache\n', '# v6.1.0\n        with:\n          key: ocui-brew-fixed\n          path: .ocui-brew-cache\n'), ['release.yml: jobs.build.steps[16].with: must be exactly {"key":']],
  ['rust-cache save-if false added', replaceInJob('build', '          cache-bin: "false"\n', '          cache-bin: "false"\n          save-if: "false"\n'), ['release.yml: jobs.build.steps[7].with: must be exactly {"key":"${{ matrix.arch }}-${{ steps.brew-key.outputs.class }}","cache-bin":"false"}']],
  ['rust-cache without the class in its key', replaceInJob('build', '          key: ${{ matrix.arch }}-${{ steps.brew-key.outputs.class }}\n', '          key: ${{ matrix.arch }}\n'), ['release.yml: jobs.build.steps[7].with: must be exactly']],
  ['a cache save in dry-cask', replaceInJob('dry-cask', '    steps:\n', '    steps:\n      - uses: actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9\n        with:\n          key: ${{ steps.brew-key.outputs.key }}\n          path: .ocui-brew-cache\n'), ['release.yml: jobs.dry-cask.steps[0].uses: actions/cache/save is allowed only in job build']],
  ['a rust-cache in scan', replaceInJob('scan', '    steps:\n', `    steps:\n      - uses: Swatinem/rust-cache@${'d1527c8f67ef9af357290475d4af4b0fab8f12e0'}\n`), ['release.yml: jobs.scan.steps[0].uses: Swatinem/rust-cache is allowed only in job build']],
  ['a second brew restore in build', replaceInJob('build', '      - name: restore the cached kegs', '      - uses: actions/cache/restore@55cc8345863c7cc4c66a329aec7e433d2d1c52a9\n        id: brew-restore\n        with:\n          key: ${{ steps.brew-key.outputs.key }}\n          path: .ocui-brew-cache\n      - name: restore the cached kegs'), ['release.yml: jobs.build.steps[4].uses: actions/cache/restore appears more than once']],
  ['actions/cache (restore and save) in build', replaceInJob('build', '      - name: restore the cached kegs', '      - uses: actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9\n        with:\n          key: x\n          path: y\n      - name: restore the cached kegs'), ['release.yml: jobs.build.steps[4].uses: not an allowed action pinned to a commit']],
  ['a cache action pinned by tag', replaceInJob('build', 'actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0', 'actions/cache/save@v6'), ['release.yml: jobs.build.steps[16].uses: not an allowed action pinned to a commit']],
];
for (const [name, edit, parts] of DRY) {
  test(`refused (034.04): ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    for (const part of parts) assert.ok(r.err.includes(part), `${name}: wants ${part}\n${r.err}`);
    assert.equal(r.out, '');
  });
}

// F1 (plan review r1): every other workflow file uses only OTHER_ACTIONS (actions/checkout) pinned
// to a commit, and no job-level uses: no step of another workflow (or of a check.yml job other than
// APP / COVERAGE, task 049) declares a cache action (what a
// run step's commands do is not checked; check.yml's triggers and job ifs: the G1 round 2 tables).
const PIN = 'a'.repeat(40);
const checkStep = (uses) => (d) =>
  writeFileSync(join(d, 'check.yml'), CHECK_EXTRA.replace('      - run: echo extra\n', `      - run: echo extra\n      - uses: ${uses}\n        with:\n          key: ocui-brew-s1-trusted-x\n          path: .ocui-brew-cache\n`));
const F1 = [
  ['actions/cache/save in check.yml', checkStep(`actions/cache/save@${PIN}`), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit'],
  ['actions/cache/restore in check.yml', checkStep(`actions/cache/restore@${PIN}`), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit'],
  ['actions/cache in check.yml', checkStep(`actions/cache@${PIN}`), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit'],
  ['Swatinem/rust-cache in check.yml', checkStep(`Swatinem/rust-cache@${PIN}`), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit'],
  ['a test-defined action in check.yml', checkStep(`ocui-test/action@${PIN}`), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit'],
  ['a local action in check.yml', checkStep('./ocui-test-local'), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit'],
  ['a docker action in check.yml', checkStep('docker://alpine:3'), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit'],
  ['checkout pinned by tag in check.yml', (d) => writeFileSync(join(d, 'check.yml'), CHECK.replace(`${CHECKOUT} # v7.0.1`, 'actions/checkout@v4')), "check.yml: jobs.app.steps[0].uses: the app job must equal the lint's APP"],
  ['checkout pinned by tag in a third check.yml job', checkStep('actions/checkout@v4'), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit'],
  ['taiki-e/install-action in a third check.yml job (only APP / COVERAGE hold it)', checkStep('taiki-e/install-action@ba5e746c23a7afe3397118297613968c6e2d46e6'), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit'],
  ['Swatinem/rust-cache at its pinned commit in a third check.yml job', checkStep('Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0'), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit'],
  ['checkout at another commit in a third check.yml job', checkStep(`actions/checkout@${'b'.repeat(40)}`), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit of PINS'],
  ['a job-level uses in check.yml', (d) => writeFileSync(join(d, 'check.yml'), CHECK.replace('  app:\n', '  app:\n    uses: ofsazib/x/.github/workflows/y.yml@main\n')), 'check.yml: jobs.app.uses: a job-level uses (reusable workflow) is not allowed'],
  ['a new other.yml with a cache save', (d) => writeFileSync(join(d, 'other.yml'), `"on":\n  workflow_dispatch:\npermissions:\n  contents: read\njobs:\n  w:\n    runs-on: macos-15\n    steps:\n      - uses: actions/cache/save@${PIN}\n        with:\n          key: ocui-brew-s1-trusted-x\n          path: .ocui-brew-cache\n`), 'other.yml: jobs.w.steps[0].uses: not an allowed action pinned to a commit'],
];
for (const [name, edit, part] of F1) {
  test(`refused (F1): ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.ok(r.err.includes(part), `${name}: ${r.err}`);
  });
}

test('allowed (F1): a second pinned checkout step in a third check.yml job', () => {
  const r = lintCopy((d) => writeFileSync(join(d, 'check.yml'), CHECK_EXTRA.replace('      - run: echo extra\n', `      - run: echo extra\n      - uses: ${CHECKOUT}\n`)));
  assert.equal(r.code, 0, r.err);
});

test('the build job runs tap → key → restore → brew-cache restore → brew-install install → make → check-targets → stage → save, all unconditional', () => {
  const PARSE = 'require "yaml"; require "json"; print JSON.generate(YAML.safe_load(File.read(ARGV[0]), permitted_classes: [], permitted_symbols: [], aliases: false))';
  const doc = JSON.parse(spawnSync('/usr/bin/ruby', ['-e', PARSE, join(WORKFLOWS, 'release.yml')], { encoding: 'utf8' }).stdout);
  const steps = doc.jobs.build.steps.map((st) => st.run ?? st.uses.replace(/@.*/, ''));
  const order = [
    'node scripts/release/brew-install.mjs tap',
    'node scripts/release/brew-cache.mjs key >> "$GITHUB_OUTPUT"',
    'actions/cache/restore',
    'node scripts/release/brew-cache.mjs restore',
    'node scripts/release/brew-install.mjs install openconnect',
    'Swatinem/rust-cache',
    'make release-adhoc',
    'bash packaging/check-targets.sh',
    'node scripts/release/brew-cache.mjs stage',
    'actions/cache/save',
  ].map((s) => steps.indexOf(s));
  assert.ok(order.every((i, k) => i >= 0 && (k === 0 || i > order[k - 1])), steps.join('\n'));
  assert.equal(order.at(-1), steps.length - 1, 'the cache save is the last step');
  assert.ok(doc.jobs.build.steps.every((st) => !('if' in st)));
  for (const i of [order[3], order[8]]) assert.deepEqual(doc.jobs.build.steps[i].env, { CACHE_HIT: '${{ steps.brew-restore.outputs.cache-hit }}' });
  assert.equal(doc.jobs.verify.steps.at(-1).run, 'node scripts/release/tag-check.mjs verify --event "$EVENT" --ref "$REF" --main origin/main >> "$GITHUB_OUTPUT"');
  assert.deepEqual(doc.jobs.verify.steps.at(-1).env, { EVENT: '${{ github.event_name }}', REF: '${{ github.ref }}' });
  const it = doc.jobs['dry-install-test'].steps.map((st) => st.run).filter(Boolean);
  assert.deepEqual(it, ['node scripts/release/local-cask.mjs cask/openconnect-ui.rb assets local-cask/openconnect-ui.rb', 'bash scripts/release/install-test.sh local-cask/openconnect-ui.rb "$BUNDLE_ID"']);
});

// ---- Task 034.05: the push of main (W2) and the drift workflow (W1) ----

test('W2 / task 049 R1: the real release.yml: a push of main reaches exactly build, dry-cask, dry-install-test, scan, verify (no reach problem)', () => {
  const r = lint(WORKFLOWS);
  assert.equal(r.code, 0, r.err);
});

const W2 = [
  ['cask and publish with their if removed (push-main reaches them)', (d) => {
    let t = RELEASE;
    for (const job of ['cask', 'publish']) {
      const [x, y] = jobSection(t, job);
      t = t.slice(0, x) + t.slice(x, y).replace(PUSH_IF_LINE, '') + t.slice(y);
    }
    writeFileSync(join(d, 'release.yml'), t);
  }, ['release.yml: jobs.cask: push-main reaches a tag-only job', 'release.yml: jobs.publish: push-main reaches a tag-only job', 'release.yml: jobs.publish.permissions: push-main reaches a job with a write permission', 'release.yml: jobs: push-main reaches [build, cask, dry-cask, dry-install-test, publish, scan, verify], not [build, dry-cask, dry-install-test, scan, verify]']],
  ['cask with its if removed', replaceInJob('cask', PUSH_IF_LINE, ''), ['release.yml: jobs.cask: push-main reaches a tag-only job']],
  ['build with contents: write', replaceInJob('build', '    permissions:\n      contents: read\n', '    permissions:\n      contents: write\n'), ['release.yml: jobs.build.permissions: push-main reaches a job with a write permission', 'release.yml: jobs.build.permissions: workflow_dispatch reaches a job with a write permission']],
  ['the TAP_TOKEN checkout moved into build', replaceInJob('build', '      - name: homebrew/core at', '      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1\n        with:\n          repository: ofsazib/homebrew-tap\n          token: ${{ secrets.TAP_TOKEN }}\n          path: tap\n      - name: homebrew/core at'), ['release.yml: jobs.build.steps[1].with.token: expression refused', 'release.yml: jobs.build: push-main reaches the TAP_TOKEN job']],
  ["cask if github.ref == 'refs/heads/main' (invented)", replaceInJob('cask', PUSH_IF_LINE, "    if: github.ref == 'refs/heads/main'\n"), ["release.yml: jobs.cask.if: \"github.ref == 'refs/heads/main'\" is not in IF_EVENTS"]],
];
for (const [name, edit, parts] of W2) {
  test(`W2 refused: ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    for (const part of parts) assert.ok(r.err.includes(part), `${name}: wants ${part}\n${r.err}`);
  });
}

const DRIFT_YML = readFileSync(join(WORKFLOWS, 'brew-drift.yml'), 'utf8');
/** An edit of brew-drift.yml replacing `from` (exactly once) with `to`. */
const driftEdit = (from, to) => (dir) => {
  assert.equal(DRIFT_YML.split(from).length - 1, 1, `the anchor must occur once: ${from}`);
  writeFileSync(join(dir, 'brew-drift.yml'), DRIFT_YML.replace(from, to));
};
const DRIFT_MSG = "brew-drift.yml must equal the lint's DRIFT";
const W1 = [
  ['top contents: write', driftEdit('permissions:\n  contents: read\njobs:', 'permissions:\n  contents: write\njobs:'), 'brew-drift.yml: permissions.contents: '],
  ['job contents: write', driftEdit('    permissions:\n      contents: read\n', '    permissions:\n      contents: write\n'), 'brew-drift.yml: jobs.drift.permissions.contents: '],
  ['job actions: write added', driftEdit('    permissions:\n      contents: read\n', '    permissions:\n      contents: read\n      actions: write\n'), 'brew-drift.yml: jobs.drift.permissions.actions: '],
  ['a secrets env', driftEdit('        run: node scripts/release/brew-lock.mjs --drift\n', '        run: node scripts/release/brew-lock.mjs --drift\n        env:\n          T: ${{ secrets.X }}\n'), 'brew-drift.yml: jobs.drift.steps[1].env.T: expression refused'],
  ['a GITHUB_TOKEN env', driftEdit('        run: node scripts/release/brew-lock.mjs --drift\n', '        run: node scripts/release/brew-lock.mjs --drift\n        env:\n          GH_TOKEN: ${{ github.token }}\n'), 'brew-drift.yml: jobs.drift.steps[1].env.GH_TOKEN: expression refused'],
  ['a second job publish', (d) => writeFileSync(join(d, 'brew-drift.yml'), `${DRIFT_YML}  publish:\n    runs-on: ubuntu-24.04\n    permissions:\n      contents: read\n    steps:\n      - run: bash scripts/release/publish.sh v0 release\n`), 'brew-drift.yml: jobs.publish: '],
  ['a step checking out ofsazib/homebrew-tap', driftEdit('          persist-credentials: false\n', '          persist-credentials: false\n          repository: ofsazib/homebrew-tap\n'), 'brew-drift.yml: jobs.drift.steps[0].with.repository: '],
  ['a push trigger added', driftEdit('  workflow_dispatch:\n', '  workflow_dispatch:\n  push:\n'), 'brew-drift.yml: on.push: '],
  ['the cron removed', driftEdit('  schedule:\n    - cron: "23 6 * * 1"\n', ''), 'brew-drift.yml: on.schedule: '],
  ['another cron', driftEdit('"23 6 * * 1"', '"* * * * *"'), 'brew-drift.yml: on.schedule[0].cron: '],
  ['the run changed', driftEdit('node scripts/release/brew-lock.mjs --drift', 'node scripts/release/brew-lock.mjs --update'), 'brew-drift.yml: jobs.drift.steps[1].run: '],
  ['an invented key ocui-q9', (d) => writeFileSync(join(d, 'brew-drift.yml'), `${DRIFT_YML}ocui-q9: 1\n`), 'brew-drift.yml: ocui-q9: '],
  ['an unquoted on', driftEdit('"on":\n', 'on:\n'), 'brew-drift.yml: '],
];
for (const [name, edit, part] of W1) {
  test(`W1 refused: brew-drift.yml ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.ok(r.err.includes(part), `${name}: ${r.err}`);
    if (!part.includes('expression refused')) assert.ok(r.err.includes(DRIFT_MSG), r.err);
  });
}

// Task 048 T17 (G1 wiring; plan review F1, F4): the cask job's brew style / audit step also holds
// the rendered cask to its closed shape, after the audit, with the bundle id of the build and
// Homebrew's JSON form including every OS/arch variation. dry-cask runs the same steps (the
// parity rows above).
test('T17: the cask job runs cask-sudo-check on brew info --variations after the audit', () => {
  const [a, b] = jobSection(RELEASE, 'cask');
  const lines = RELEASE.slice(a, b).split('\n');
  const audit = lines.indexOf('          brew audit --cask --strict ofsazib/tap/openconnect-ui');
  assert.ok(audit >= 0, 'no brew audit line');
  assert.deepEqual(lines.slice(audit + 1, audit + 4), [
    '          read -r id _ < <(bash packaging/app-meta.sh)',
    '          brew info --cask --json=v2 --variations ofsazib/tap/openconnect-ui > cask-info.json',
    '          node scripts/release/cask-sudo-check.mjs cask-info.json --bundle-id "$id"',
  ]);
  assert.equal(lines.filter((l) => l.includes('cask-sudo-check')).length, 1);
});

// Task 048 T18 wiring (review r1 F5): the rendered cask's Ruby source is checked before any brew
// command of the job loads it (brew trust, style, audit and info evaluate the cask file).
test('T18: the cask job runs cask-source-check on the rendered cask before brew loads it', () => {
  const [a, b] = jobSection(RELEASE, 'cask');
  const lines = RELEASE.slice(a, b).split('\n');
  const run = lines.indexOf('      - name: brew style and brew audit --cask --strict (AC 3)');
  assert.ok(run >= 0, 'no AC 3 step');
  assert.deepEqual(lines.slice(run + 1, run + 4), [
    '        run: |',
    '          brew ruby scripts/release/cask-source-check.rb cask/openconnect-ui.rb',
    '          brew tap-new --no-git ofsazib/tap',
  ]);
  const render = lines.findIndex((l) => l.includes('--out cask/openconnect-ui.rb'));
  const firstBrew = lines.findIndex((l, i) => i > render && /^\s+brew /.test(l));
  assert.ok(render >= 0 && firstBrew === run + 2, 'the source check is the first brew command after the render');
  assert.equal(lines.filter((l) => l.includes('cask-source-check')).length, 1);
});

// Task 047 (plan G1): check.yml's job coverage must equal the lint's COVERAGE; codecov/codecov-action
// is allowed nowhere else. Each edit is made inside the coverage job (or as named) of check.yml.
const CODECOV = 'codecov/codecov-action@303a32d7a59b442fa8d48b6a1cc6825c09c847a5';
/** An edit of check.yml replacing `from` (exactly once in the whole file) with `to`. */
const checkOnce = (from, to) => (d) => {
  assert.equal(CHECK.split(from).length - 1, 1, `the edit's anchor must occur once in check.yml: ${from}`);
  writeFileSync(join(d, 'check.yml'), CHECK.replace(from, to));
};
const COVERAGE_JOB = CHECK.slice(CHECK.indexOf('  coverage:\n'));
const COVERAGE_REFUSED = [
  ['fail_ci_if_error: true', checkOnce('fail_ci_if_error: false', 'fail_ci_if_error: true'), 'check.yml: jobs.coverage.steps[6].with.fail_ci_if_error: the coverage job must equal'],
  ['a token', checkOnce('          disable_search: true\n', '          disable_search: true\n          token: x\n'), 'check.yml: jobs.coverage.steps[6].with.token: the coverage job must equal'],
  ['use_oidc: true', checkOnce('          disable_search: true\n', '          disable_search: true\n          use_oidc: true\n'), 'check.yml: jobs.coverage.steps[6].with.use_oidc: the coverage job must equal'],
  ['codecov pinned by a tag', checkOnce(`${CODECOV} # v7.1.1`, 'codecov/codecov-action@v7'), 'check.yml: jobs.coverage.steps[6].uses: the coverage job must equal'],
  ['codecov pinned to another commit', checkOnce(CODECOV, `codecov/codecov-action@${'b'.repeat(40)}`), 'check.yml: jobs.coverage.steps[6].uses: the coverage job must equal'],
  ['a test-defined action in place of codecov', checkOnce(`${CODECOV} # v7.1.1`, `ocui-test/action@${'a'.repeat(40)}`), 'check.yml: jobs.coverage.steps[6].uses: the coverage job must equal'],
  ['contents: write', checkOnce('    permissions:\n      contents: read\n', '    permissions:\n      contents: write\n'), 'check.yml: jobs.coverage.permissions.contents: the coverage job must equal'],
  ['id-token: write', checkOnce('    permissions:\n      contents: read\n', '    permissions:\n      contents: read\n      id-token: write\n'), 'check.yml: jobs.coverage.permissions.id-token: the coverage job must equal'],
  ['needs: [app]', checkOnce('  coverage:\n    if:', '  coverage:\n    needs: [app]\n    if:'), 'check.yml: jobs.coverage.needs: the coverage job must equal'],
  ['continue-on-error', checkOnce('  coverage:\n    if:', '  coverage:\n    continue-on-error: true\n    if:'), 'check.yml: jobs.coverage.continue-on-error: the coverage job must equal'],
  ['a job env', checkOnce('  coverage:\n    if:', '  coverage:\n    env:\n      CODECOV_TOKEN: x\n    if:'), 'check.yml: jobs.coverage.env: the coverage job must equal'],
  ['persist-credentials removed', checkOnce('        with:\n          persist-credentials: false\n', ''), 'check.yml: jobs.coverage.steps[0].with: the coverage job must equal'],
  ['the coverage job removed', checkOnce(COVERAGE_JOB, ''), 'check.yml: jobs.coverage: the coverage job is missing'],
  ['codecov copied into job app', checkOnce('      - name: make check (includes security)\n', `      - uses: ${CODECOV}\n      - name: make check (includes security)\n`), "check.yml: jobs.app.steps[5].name: the app job must equal the lint's APP"],
  ['codecov in another workflow', (d) => writeFileSync(join(d, 'other.yml'), `"on":\n  workflow_dispatch:\npermissions:\n  contents: read\njobs:\n  coverage:\n    runs-on: macos-15\n    steps:\n      - uses: ${CODECOV}\n`), 'other.yml: jobs.coverage.steps[0].uses: not an allowed action pinned to a commit'],
  ['a top-level env in check.yml (N3)', checkOnce('permissions:\n  contents: read\nconcurrency:', 'env:\n  CODECOV_TOKEN: x\npermissions:\n  contents: read\nconcurrency:'), 'check.yml: env: unknown top-level key'],
  ['a top-level defaults in check.yml (N3)', checkOnce('permissions:\n  contents: read\nconcurrency:', 'defaults:\n  run:\n    shell: sh\npermissions:\n  contents: read\nconcurrency:'), 'check.yml: defaults: unknown top-level key'],
];
for (const [name, edit, part] of COVERAGE_REFUSED) {
  test(`refused (G1): ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.ok(r.err.includes(part), `${name}: ${r.err}`);
  });
}

const CHECK_DOC = JSON.parse(spawnSync('/usr/bin/ruby', ['-e', 'require "yaml"; require "json"; print JSON.generate(YAML.safe_load(File.read(ARGV[0])))', join(WORKFLOWS, 'check.yml')], { encoding: 'utf8' }).stdout);

test('check.yml triggers are workflow_dispatch, pull_request and push to dev only', () => {
  assert.deepEqual(CHECK_DOC.on, { workflow_dispatch: null, pull_request: null, push: { branches: ['dev'] } });
});

// Task 047 round 2 (security F1, human ruling (a)): no check.yml job runs in main's or a tag's cache
// scope. The lint refuses every trigger set but CHECK_ON and every job `if` but CHECK_IF; each row
// is one refused shape (a sibling table of COVERAGE_REFUSED).
const CHECK_IF = "github.event_name == 'pull_request' || github.ref == 'refs/heads/dev' || startsWith(github.ref, 'refs/heads/task/')";
const ON_BLOCK = '"on":\n  workflow_dispatch:\n  pull_request:\n  push:\n    branches: [dev]\n';
const withOn = (block) => checkOnce(ON_BLOCK, `"on":\n${block}`);
const ON_MSG = "check.yml triggers must equal the lint's CHECK_ON";
const IF_LINE = `    if: ${CHECK_IF}\n`;
const TRIGGER_REFUSED = [
  ['push branches [dev, main] (the round 1 set)', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n    branches: [dev, main]\n'), 'check.yml: on.push.branches[1]'],
  ['push branches [main]', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n    branches: [main]\n'), 'check.yml: on.push.branches[0]'],
  ['push branches [dev, "ma*"] (a glob reaching main)', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n    branches: [dev, "ma*"]\n'), 'check.yml: on.push.branches[1]'],
  ['push branches ["**"]', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n    branches: ["**"]\n'), 'check.yml: on.push.branches[0]'],
  ['push with no filter (every branch, main included)', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n'), 'check.yml: on.push'],
  ['push branches-ignore instead of branches', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n    branches-ignore: [feature]\n'), 'check.yml: on.push.branches'],
  ['push branches plus branches-ignore', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n    branches: [dev]\n    branches-ignore: [x]\n'), 'check.yml: on.push.branches-ignore'],
  ['push tags added', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n    branches: [dev]\n    tags: ["v*"]\n'), 'check.yml: on.push.tags'],
  ['push tags-ignore added', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n    branches: [dev]\n    tags-ignore: ["x"]\n'), 'check.yml: on.push.tags-ignore'],
  ['push paths filter added', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n    branches: [dev]\n    paths: ["**"]\n'), 'check.yml: on.push.paths'],
  ['push branches as a string', withOn('  workflow_dispatch:\n  pull_request:\n  push:\n    branches: dev\n'), 'check.yml: on.push.branches'],
  ['pull_request with a branches filter', withOn('  workflow_dispatch:\n  pull_request:\n    branches: [main]\n  push:\n    branches: [dev]\n'), 'check.yml: on.pull_request'],
  ['workflow_dispatch with inputs', withOn('  workflow_dispatch:\n    inputs:\n      x:\n        type: string\n  pull_request:\n  push:\n    branches: [dev]\n'), 'check.yml: on.workflow_dispatch'],
  ['workflow_dispatch removed', withOn('  pull_request:\n  push:\n    branches: [dev]\n'), 'check.yml: on.workflow_dispatch'],
  ['pull_request removed', withOn('  workflow_dispatch:\n  push:\n    branches: [dev]\n'), 'check.yml: on.pull_request'],
  ['push removed', withOn('  workflow_dispatch:\n  pull_request:\n'), 'check.yml: on.push'],
  ['merge_group added', withOn('  workflow_dispatch:\n  pull_request:\n  merge_group:\n  push:\n    branches: [dev]\n'), 'check.yml: on.merge_group'],
  ['schedule added (runs on main)', withOn('  workflow_dispatch:\n  pull_request:\n  schedule:\n    - cron: "0 0 * * *"\n  push:\n    branches: [dev]\n'), 'check.yml: on.schedule'],
  ['on as a list of event names', checkOnce(ON_BLOCK, '"on": [workflow_dispatch, pull_request, push]\n'), 'check.yml: on'],
  ['on as one event name', checkOnce(ON_BLOCK, '"on": push\n'), 'check.yml: on'],
  ['on missing', checkOnce(ON_BLOCK, ''), 'check.yml: on'],
  ['an unquoted on (parses as the key true)', checkOnce(ON_BLOCK, 'on:\n  workflow_dispatch:\n  pull_request:\n  push:\n    branches: [dev]\n'), 'check.yml: on'],
];
for (const [name, edit, part] of TRIGGER_REFUSED) {
  test(`refused (G1 triggers): ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.ok(r.err.includes(part), `${name}: ${r.err}`);
    assert.ok(r.err.includes(ON_MSG) || r.err.includes('unknown top-level key'), `${name}: ${r.err}`);
  });
}

/** An edit of the `if` line of check.yml job `job` (first occurrence after `  <job>:`). */
const withJobIf = (job, line) => (d) => {
  const at = CHECK.indexOf(`  ${job}:\n${IF_LINE}`);
  assert.ok(at >= 0, `no ${job} if line`);
  const head = `  ${job}:\n`;
  writeFileSync(join(d, 'check.yml'), CHECK.slice(0, at) + head + line + CHECK.slice(at + head.length + IF_LINE.length));
};
const IF_REFUSED = [];
for (const job of ['app', 'coverage']) {
  const p = `check.yml: jobs.${job}.if`;
  IF_REFUSED.push(
    [`${job}: if removed`, withJobIf(job, ''), p],
    [`${job}: if always()`, withJobIf(job, '    if: always()\n'), p],
    [`${job}: if true`, withJobIf(job, '    if: true\n'), p],
    [`${job}: if lets main through`, withJobIf(job, `    if: ${CHECK_IF} || github.ref == 'refs/heads/main'\n`), p],
    [`${job}: if a ref deny-list (not main)`, withJobIf(job, "    if: github.ref != 'refs/heads/main'\n"), p],
    [`${job}: if CHECK_IF wrapped in \${{ }}`, withJobIf(job, `    if: \${{ ${CHECK_IF} }}\n`), p],
    [`${job}: if CHECK_IF with the task/ prefix widened`, withJobIf(job, `    if: ${CHECK_IF.replace("'refs/heads/task/'", "'refs/heads/'")}\n`), p],
  );
}
IF_REFUSED.push(['a third job with no if', checkOnce('  coverage:\n', '  extra:\n    runs-on: macos-latest\n    steps:\n      - run: "true"\n  coverage:\n'), 'check.yml: jobs.extra.if']);
IF_REFUSED.push(['a test-defined third job with a different if', checkOnce('  coverage:\n', "  extra:\n    if: github.ref == 'refs/heads/ocui-test'\n    runs-on: macos-latest\n    steps:\n      - run: \"true\"\n  coverage:\n"), 'check.yml: jobs.extra.if']);
for (const [name, edit, part] of IF_REFUSED) {
  test(`refused (G1 job if): ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.ok(r.err.includes(part), `${name}: ${r.err}`);
  });
}

test('allowed (G1 job if): a third job with exactly CHECK_IF', () => {
  const r = lintCopy(checkOnce('  coverage:\n', `  extra:\n${IF_LINE}    runs-on: macos-latest\n    steps:\n      - run: "true"\n  coverage:\n`));
  assert.equal(r.code, 0, r.err);
});

test('every real check.yml job has exactly CHECK_IF', () => {
  for (const [name, job] of Object.entries(CHECK_DOC.jobs)) assert.equal(job.if, CHECK_IF, name);
});

test('the app job neither needs nor is needed by coverage', () => {
  assert.equal(CHECK_DOC.jobs.app.needs, undefined);
  assert.equal(CHECK_DOC.jobs.coverage.needs, undefined);
  assert.equal(CHECK_DOC.jobs.coverage.steps[6].with.fail_ci_if_error, false);
  assert.equal(CHECK_DOC.jobs.coverage.steps[6].with.files, 'lcov.info');
});

// ---- Task 049: PINS (G1), the schedule (G2), check.yml's APP / COVERAGE (G3), the tap checkout (F2) ----
const OLD_CHECKOUT = 'actions/checkout@11d5960a326750d5838078e36cf38b85af677262'; // v4.4.0, node20
const NEW_PIN = '3d3c42e5aac5ba805825da76410c181273ba90b1';
/** Every `uses` of the real workflow files, parsed. */
const usesOf = (doc) => Object.values(doc.jobs).flatMap((j) => (j.steps ?? []).filter((st) => 'uses' in st).map((st) => st.uses));
const parseYaml = (name) => JSON.parse(spawnSync('/usr/bin/ruby', ['-e', 'require "yaml"; require "json"; print JSON.generate(YAML.safe_load(File.read(ARGV[0])))', join(WORKFLOWS, name)], { encoding: 'utf8' }).stdout);
const TEST_PINS = {
  'actions/checkout': NEW_PIN,
  'actions/upload-artifact': 'cf430e030ddbb5b0abf93d22962f4752f3646cd9',
  'actions/download-artifact': '9000827ccba6bdab643e8b6fd33ac0654aef8333',
  'actions/cache/restore': '55cc8345863c7cc4c66a329aec7e433d2d1c52a9',
  'actions/cache/save': '55cc8345863c7cc4c66a329aec7e433d2d1c52a9',
  'Swatinem/rust-cache': 'd1527c8f67ef9af357290475d4af4b0fab8f12e0',
  'codecov/codecov-action': '303a32d7a59b442fa8d48b6a1cc6825c09c847a5',
  'taiki-e/install-action': 'ba5e746c23a7afe3397118297613968c6e2d46e6',
};

test('G1: every real uses is <action>@<its pin> and no checkout is the node20 v4.4.0 commit', () => {
  for (const name of ['release.yml', 'check.yml', 'brew-drift.yml']) {
    for (const uses of usesOf(parseYaml(name))) {
      const [action, sha] = uses.split('@');
      assert.equal(sha, TEST_PINS[action], `${name}: ${uses}`);
    }
  }
});

const G1 = [
  ['the v4.4.0 checkout in release.yml verify', replaceInJob('verify', `${CHECKOUT} # v7.0.1`, OLD_CHECKOUT), 'release.yml: jobs.verify.steps[0].uses: not an allowed action pinned to a commit of PINS'],
  ['the v4.4.0 checkout in check.yml app', (d) => writeFileSync(join(d, 'check.yml'), CHECK.replace(CHECKOUT, OLD_CHECKOUT)), "check.yml: jobs.app.steps[0].uses: the app job must equal the lint's APP"],
  ['the v4.4.0 checkout in brew-drift.yml', (d) => writeFileSync(join(d, 'brew-drift.yml'), readFileSync(join(WORKFLOWS, 'brew-drift.yml'), 'utf8').replace(CHECKOUT, OLD_CHECKOUT)), "brew-drift.yml: jobs.drift.steps[0].uses: brew-drift.yml must equal the lint's DRIFT"],
  ['the v4.4.0 checkout in a third check.yml job', (d) => writeFileSync(join(d, 'check.yml'), CHECK_EXTRA.replace('      - run: echo extra\n', `      - run: echo extra\n      - uses: ${OLD_CHECKOUT}\n`)), 'check.yml: jobs.extra.steps[1].uses: not an allowed action pinned to a commit of PINS'],
  ['checkout at another 40-hex commit in release.yml', replaceInJob('verify', `${CHECKOUT} # v7.0.1`, `actions/checkout@${'b'.repeat(40)}`), 'release.yml: jobs.verify.steps[0].uses: not an allowed action pinned to a commit of PINS'],
  ['upload-artifact at checkout\'s commit', replaceInJob('build', 'actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2\n        with:\n          name: zip-', `actions/upload-artifact@${NEW_PIN}\n        with:\n          name: zip-`), 'release.yml: jobs.build.steps[13].uses: not an allowed action pinned to a commit of PINS'],
  ['a 39-hex commit', replaceInJob('verify', `${CHECKOUT} # v7.0.1`, `actions/checkout@${NEW_PIN.slice(1)}`), 'release.yml: jobs.verify.steps[0].uses: not an allowed action pinned to a commit of PINS'],
  ['an upper-case commit', replaceInJob('verify', `${CHECKOUT} # v7.0.1`, `actions/checkout@${NEW_PIN.toUpperCase()}`), 'release.yml: jobs.verify.steps[0].uses: not an allowed action pinned to a commit of PINS'],
  ['rust-cache at another commit in build', replaceInJob('build', 'Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0', `Swatinem/rust-cache@${'a'.repeat(40)}`), 'release.yml: jobs.build.steps[7].uses: not an allowed action pinned to a commit of PINS'],
  ['taiki-e/install-action (pinned) in release.yml', replaceInJob('verify', '      - name: workflow lint\n', '      - uses: taiki-e/install-action@ba5e746c23a7afe3397118297613968c6e2d46e6\n      - name: workflow lint\n'), 'release.yml: jobs.verify.steps[1].uses: not an allowed action pinned to a commit of PINS'],
  ['a test-defined action at a 40-hex commit in release.yml', replaceInJob('verify', '      - name: workflow lint\n', `      - uses: ocui-test/evil@${'a'.repeat(40)}\n      - name: workflow lint\n`), 'release.yml: jobs.verify.steps[1].uses: not an allowed action pinned to a commit of PINS'],
  ['an other.yml with checkout at another commit', (d) => writeFileSync(join(d, 'other.yml'), `"on":\n  workflow_dispatch:\npermissions:\n  contents: read\njobs:\n  w:\n    runs-on: macos-15\n    steps:\n      - uses: actions/checkout@${'c'.repeat(40)}\n`), 'other.yml: jobs.w.steps[0].uses: not an allowed action pinned to a commit of PINS'],
];
for (const [name, edit, part] of G1) {
  test(`refused (049 G1): ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.ok(r.err.includes(part), `${name}: wants ${part}\n${r.err}`);
  });
}

test('allowed (049 G1): an other.yml with the pinned checkout', () => {
  const r = lintCopy((d) => writeFileSync(join(d, 'other.yml'), `"on":\n  workflow_dispatch:\npermissions:\n  contents: read\njobs:\n  w:\n    runs-on: macos-15\n    steps:\n      - uses: ${CHECKOUT}\n`));
  assert.equal(r.code, 0, r.err);
  assert.equal(r.out, 'workflow-lint: 4 files ok\n');
});

// G2: the schedule reaches exactly verify, build, scan; never a tag-only, write or TAP_TOKEN job.
const RELEASE_DOC = parseYaml('release.yml');
test('G2: release.yml triggers are the v* tag and main push, workflow_dispatch and the Mon/Thu schedule', () => {
  assert.deepEqual(RELEASE_DOC.on, { push: { tags: ['v*'], branches: ['main'] }, workflow_dispatch: null, schedule: [{ cron: '37 4 * * 1,4' }] });
  assert.equal(RELEASE_DOC.jobs['dry-cask'].if, DRY_IF_LINE.trim().slice('if: '.length));
  assert.equal(RELEASE_DOC.jobs['dry-install-test'].if, DRY_IF_LINE.trim().slice('if: '.length));
});
const VERIFY_IF_LINE = "    if: github.repository == 'ofsazib/openconnect-ui'\n";
const SCHEDULE_BLOCK = '  schedule:\n    - cron: "37 4 * * 1,4"\n';
const G2 = [
  ['cask if always()', replaceInJob('cask', PUSH_IF_LINE, '    if: always()\n'), ['release.yml: jobs.cask: schedule reaches a tag-only job', 'release.yml: jobs: schedule reaches [build, cask, scan, verify], not [build, scan, verify]']],
  ['publish if removed', replaceInJob('publish', PUSH_IF_LINE, ''), ['release.yml: jobs.publish.if: ']],
  ['cask and publish if removed', (d) => {
    let t = RELEASE;
    for (const job of ['cask', 'publish']) {
      const [a, b] = jobSection(t, job);
      t = t.slice(0, a) + t.slice(a, b).replace(PUSH_IF_LINE, '') + t.slice(b);
    }
    writeFileSync(join(d, 'release.yml'), t);
  }, ['release.yml: jobs.publish: schedule reaches a tag-only job', 'release.yml: jobs.publish.permissions: schedule reaches a job with a write permission']],
  ['install-test if VERIFY_IF (and cask, publish too)', (d) => {
    let t = RELEASE;
    for (const job of ['cask', 'publish', 'install-test']) {
      const [a, b] = jobSection(t, job);
      t = t.slice(0, a) + t.slice(a, b).replace(PUSH_IF_LINE, VERIFY_IF_LINE) + t.slice(b);
    }
    writeFileSync(join(d, 'release.yml'), t);
  }, ['release.yml: jobs.install-test: schedule reaches a tag-only job', 'release.yml: jobs.install-test: push-main reaches a tag-only job']],
  ['tap and its needs if VERIFY_IF', (d) => {
    let t = RELEASE;
    for (const job of ['cask', 'publish', 'install-test', 'tap']) {
      const [a, b] = jobSection(t, job);
      t = t.slice(0, a) + t.slice(a, b).replace(PUSH_IF_LINE, VERIFY_IF_LINE) + t.slice(b);
    }
    writeFileSync(join(d, 'release.yml'), t);
  }, ['release.yml: jobs.tap: schedule reaches the TAP_TOKEN job', 'release.yml: jobs.tap: schedule reaches a tag-only job']],
  ["dry-cask if github.event_name != 'pull_request' (reaches the schedule)", replaceInJob('dry-cask', DRY_IF_LINE, "    if: github.event_name != 'pull_request'\n"), ["release.yml: jobs.dry-cask.if: \"github.event_name != 'pull_request'\" is not in IF_EVENTS"]],
  ['dry-cask if DISPATCH_IF (the push of main no longer install-tests)', replaceInJob('dry-cask', DRY_IF_LINE, DISPATCH_IF_LINE), ['release.yml: jobs.dry-cask.if: must be exactly', 'release.yml: jobs: push-main reaches [build, scan, verify], not [build, dry-cask, dry-install-test, scan, verify]']],
  ['a second cron', replaceOnce(SCHEDULE_BLOCK, `${SCHEDULE_BLOCK}    - cron: "0 0 * * *"\n`), [RELEASE_ON_LINE]],
  ['another cron', replaceOnce(SCHEDULE_BLOCK, '  schedule:\n    - cron: "37 4 * * 1"\n'), [RELEASE_ON_LINE]],
  ['the schedule removed', replaceOnce(SCHEDULE_BLOCK, ''), [RELEASE_ON_LINE]],
];
for (const [name, edit, parts] of G2) {
  test(`refused (049 G2): ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    for (const part of parts) assert.ok(r.err.includes(part), `${name}: wants ${part}\n${r.err}`);
  });
}

// G3: check.yml's app and coverage equal APP / COVERAGE.
const APP_MSG = "the app job must equal the lint's APP";
const COV_MSG = "the coverage job must equal the lint's COVERAGE";
const SAVE_IF = "          save-if: ${{ github.ref == 'refs/heads/dev' }}\n";
/** An edit of check.yml inside job `job` (app or coverage) replacing `from` (once there) with `to`. */
const inCheckJob = (job, from, to) => (d) => {
  const start = CHECK.indexOf(`  ${job}:\n`);
  const end = job === 'app' ? CHECK.indexOf('  coverage:\n') : CHECK.length;
  const sec = CHECK.slice(start, end);
  assert.equal(sec.split(from).length - 1, 1, `the anchor must occur once in ${job}: ${from}`);
  writeFileSync(join(d, 'check.yml'), CHECK.slice(0, start) + sec.replace(from, to) + CHECK.slice(end));
};
const G3 = [];
for (const [job, msg, cacheAt, installAt] of [['app', APP_MSG, 4, 2], ['coverage', COV_MSG, 4, 3]]) {
  const p = `check.yml: jobs.${job}`;
  G3.push(
    [`${job}: save-if removed (saves on a pull request)`, inCheckJob(job, SAVE_IF, ''), `${p}.steps[${cacheAt}].with.save-if: ${msg}`],
    [`${job}: save-if true`, inCheckJob(job, SAVE_IF, '          save-if: true\n'), `${p}.steps[${cacheAt}].with.save-if: ${msg}`],
    [`${job}: save-if any ref but main`, inCheckJob(job, SAVE_IF, "          save-if: ${{ github.ref != 'refs/heads/main' }}\n"), `${p}.steps[${cacheAt}].with.save-if: ${msg}`],
    [`${job}: save-if on pull_request`, inCheckJob(job, SAVE_IF, "          save-if: ${{ github.event_name == 'pull_request' }}\n"), `${p}.steps[${cacheAt}].with.save-if: ${msg}`],
    [`${job}: cache-bin true`, inCheckJob(job, '          cache-bin: "false"\n', '          cache-bin: "true"\n'), `${p}.steps[${cacheAt}].with.cache-bin: ${msg}`],
    [`${job}: rust-cache at another commit`, inCheckJob(job, 'Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0', `Swatinem/rust-cache@${'a'.repeat(40)}`), `${p}.steps[${cacheAt}].uses: ${msg}`],
    [`${job}: fallback removed`, inCheckJob(job, '          fallback: none\n', ''), `${p}.steps[${installAt}].with.fallback: ${msg}`],
    [`${job}: fallback cargo-install`, inCheckJob(job, '          fallback: none\n', '          fallback: cargo-install\n'), `${p}.steps[${installAt}].with.fallback: ${msg}`],
    [`${job}: fallback cargo-binstall`, inCheckJob(job, '          fallback: none\n', '          fallback: cargo-binstall\n'), `${p}.steps[${installAt}].with.fallback: ${msg}`],
    [`${job}: checksum false`, inCheckJob(job, '          fallback: none\n', '          fallback: none\n          checksum: false\n'), `${p}.steps[${installAt}].with.checksum: ${msg}`],
    [`${job}: continue-on-error on the install step`, inCheckJob(job, '          fallback: none\n', '          fallback: none\n        continue-on-error: true\n'), `${p}.steps[${installAt}].continue-on-error: ${msg}`],
    [`${job}: a literal tool list`, inCheckJob(job, '          tool: ${{ steps.tools.outputs.tools }}\n', '          tool: cargo-nextest@0.9.152,cargo-llvm-cov@0.9.2\n'), `${p}.steps[${installAt}].with.tool: ${msg}`],
    [`${job}: install-action at another commit`, inCheckJob(job, 'taiki-e/install-action@ba5e746c23a7afe3397118297613968c6e2d46e6', `taiki-e/install-action@${'b'.repeat(40)}`), `${p}.steps[${installAt}].uses: ${msg}`],
    [`${job}: a token input on install-action`, inCheckJob(job, '          fallback: none\n', '          fallback: none\n          github-token: x\n'), `${p}.steps[${installAt}].with.github-token: ${msg}`],
    [`${job}: timeout 45`, inCheckJob(job, '    timeout-minutes: 60\n', '    timeout-minutes: 45\n'), `${p}.timeout-minutes: ${msg}`],
    [`${job}: timeout removed`, inCheckJob(job, '    timeout-minutes: 60\n', ''), `${p}.timeout-minutes: ${msg}`],
    [`${job}: TAP_TOKEN in a job env`, inCheckJob(job, '    timeout-minutes: 60\n', '    timeout-minutes: 60\n    env:\n      T: ${{ secrets.TAP_TOKEN }}\n'), `${p}.env.T: expression refused`],
  );
}
const MC = ['make', 'check'].join(' ');
G3.push(
  ['app: the tool list of coverage', inCheckJob('app', 'node scripts/ci-tools.mjs app', 'node scripts/ci-tools.mjs coverage'), `check.yml: jobs.app.steps[1].run: ${APP_MSG}`],
  ['coverage: the tool list of app', inCheckJob('coverage', 'node scripts/ci-tools.mjs coverage', 'node scripts/ci-tools.mjs app'), `check.yml: jobs.coverage.steps[2].run: ${COV_MSG}`],
  ['app: make host-tools in place of host-tools-ci (cargo install)', inCheckJob('app', 'run: make host-tools-ci', 'run: make host-tools'), `check.yml: jobs.app.steps[3].run: ${APP_MSG}`],
  ['app: a cargo install step', inCheckJob('app', `      - name: ${MC} (includes security)\n`, `      - run: cargo install --locked cargo-nextest@0.9.152\n      - name: ${MC} (includes security)\n`), `check.yml: jobs.app.steps[5].name: ${APP_MSG}`],
  ['app: permissions contents: write', inCheckJob('app', '    timeout-minutes: 60\n', '    timeout-minutes: 60\n    permissions:\n      contents: write\n'), `check.yml: jobs.app.permissions: ${APP_MSG}`],
  ['app: permissions id-token: write', inCheckJob('app', '    timeout-minutes: 60\n', '    timeout-minutes: 60\n    permissions:\n      contents: read\n      id-token: write\n'), `check.yml: jobs.app.permissions: ${APP_MSG}`],
  ['app: persist-credentials removed', inCheckJob('app', '          persist-credentials: false\n', ''), `check.yml: jobs.app.steps[0].with.persist-credentials: ${APP_MSG}`],
  ['app: needs coverage', inCheckJob('app', '    timeout-minutes: 60\n', '    timeout-minutes: 60\n    needs: [coverage]\n'), `check.yml: jobs.app.needs: ${APP_MSG}`],
  ['coverage: actions: write', inCheckJob('coverage', '      contents: read\n', '      contents: read\n      actions: write\n'), `check.yml: jobs.coverage.permissions.actions: ${COV_MSG}`],
  ['the app job removed', (d) => writeFileSync(join(d, 'check.yml'), CHECK.slice(0, CHECK.indexOf('  app:\n')) + CHECK.slice(CHECK.indexOf('  coverage:\n'))), 'check.yml: jobs.app: the app job is missing'],
  ['a top-level contents: write', checkOnce('permissions:\n  contents: read\nconcurrency:', 'permissions:\n  contents: write\nconcurrency:'), "check.yml: permissions.contents: permission 'write'"],
);
for (const [name, edit, part] of G3) {
  test(`refused (049 G3): ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.ok(r.err.includes(part), `${name}: wants ${part}\n${r.err}`);
  });
}

test('G3: the real check.yml: app and coverage restore the Rust cache and save it only on dev, with no cargo install', () => {
  for (const job of ['app', 'coverage']) {
    const steps = CHECK_DOC.jobs[job].steps;
    const cache = steps.find((st) => String(st.uses).startsWith('Swatinem/rust-cache@'));
    assert.deepEqual(cache.with, { 'cache-bin': 'false', 'save-if': "${{ github.ref == 'refs/heads/dev' }}" });
    const install = steps.find((st) => String(st.uses).startsWith('taiki-e/install-action@'));
    assert.deepEqual(install.with, { tool: '${{ steps.tools.outputs.tools }}', fallback: 'none' });
    assert.equal(steps.find((st) => st.id === 'tools').run, `node scripts/ci-tools.mjs ${job} >> "$GITHUB_OUTPUT"`);
    for (const st of steps) assert.ok(!String(st.run ?? '').includes('cargo install') && st.run !== 'make host-tools', `${job}: ${st.run}`);
    assert.equal(CHECK_DOC.jobs[job]['timeout-minutes'], 60);
  }
});

// F2 (plan review): the tap job's homebrew-tap checkout keeps its persisted credential.
const TAP_CHECKOUT = `          repository: ofsazib/homebrew-tap\n          token: \${{ secrets.TAP_TOKEN }}\n          path: tap\n`;
test('F2: the tap job\'s homebrew-tap checkout has exactly repository, token and path', () => {
  const st = RELEASE_DOC.jobs.tap.steps.find((x) => x.with?.repository === 'ofsazib/homebrew-tap');
  assert.deepEqual(Object.keys(st.with).sort(), ['path', 'repository', 'token']);
  assert.equal(st.uses, CHECKOUT);
});
const F2 = [
  ['persist-credentials: false', replaceInJob('tap', TAP_CHECKOUT, `${TAP_CHECKOUT}          persist-credentials: false\n`)],
  ['persist-credentials: true written out', replaceInJob('tap', TAP_CHECKOUT, `${TAP_CHECKOUT}          persist-credentials: true\n`)],
  ['a test-defined input', replaceInJob('tap', TAP_CHECKOUT, `${TAP_CHECKOUT}          ocui-test-input: x\n`)],
  ['path removed', replaceInJob('tap', TAP_CHECKOUT, TAP_CHECKOUT.replace('          path: tap\n', ''))],
];
for (const [name, edit] of F2) {
  test(`refused (049 F2): the homebrew-tap checkout with ${name}`, () => {
    const r = lintCopy(edit);
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.ok(r.err.includes('release.yml: jobs.tap.steps[2].with: the homebrew-tap checkout must have exactly repository, token and path'), r.err);
  });
}
