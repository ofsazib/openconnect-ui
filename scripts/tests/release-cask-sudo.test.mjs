// Task 048 G1 (T16; plan review F1, F4; review r1 F5 (a), security F1):
// scripts/release/cask-sudo-check.mjs holds the JSON of `brew info --cask --json=v2 --variations`
// on the rendered cask to a closed shape. The two
// fixtures were captured that way from the golden casks fixtures/cask-sonoma.rb and
// fixtures/cask-sonoma-sequoia.rb in a scratch local tap (Homebrew 7.0.19-103-g2382914, task 048.01 impl log);
// a template change re-captures them the same way. Each refused row is one edit of a fixture, a
// JSON construct defined here.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const HERE = dirname(fileURLToPath(import.meta.url));
const CHECK = join(HERE, '..', 'release', 'cask-sudo-check.mjs');
const ID = 'dev.ofsazib.openconnect-ui';
const FIXTURES = ['cask-info-sonoma.json', 'cask-info-sonoma-sequoia.json'];
const APP = '/Applications/OpenConnect UI.app';

const load = (name = FIXTURES[0]) => JSON.parse(readFileSync(join(HERE, 'fixtures', name), 'utf8'));

/** Runs the check on `text` (written to a temp file) with `args` after the file. */
function check(text, args = ['--bundle-id', ID], { file = true } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-cask-sudo-'));
  try {
    const p = join(dir, 'cask-info.json');
    writeFileSync(p, text);
    const r = spawnSync('node', [CHECK, ...(file ? [p] : []), ...args], { encoding: 'utf8' });
    return { code: r.status, out: r.stdout, err: r.stderr };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const cask = (d) => d.casks[0];
const art = (d, key) => cask(d).artifacts.find((a) => Object.hasOwn(a, key));
const uninstall = (d) => art(d, 'uninstall').uninstall[0];
const zap = (d) => art(d, 'zap').zap[0];
const steps = (d) => art(d, 'postflight_steps').postflight_steps[0].steps;
const installStep = (d) => steps(d)[2];
const firstRemove = (d) => steps(d)[0];
const lastRemove = (d) => steps(d).at(-1);
const PINNED_MSG = 'cask-sudo-check: casks[0].artifacts: postflight_steps is not the pinned block (remove {{temp}}/ocui-helper-installed, run /usr/bin/xattr, run {{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh sudo, run /bin/echo, run /bin/echo, remove {{temp}}/ocui-helper-installed)\n';
const MARKER_PATH = '{{temp}}/ocui-helper-installed';
const sudoRun = (path) => [{ steps: [{ command: { path }, sudo: true, type: 'run' }] }];

for (const name of FIXTURES) {
  test(`${name}: the real cask passes`, () => {
    const r = check(JSON.stringify(load(name)));
    assert.equal(r.code, 0, r.err);
    assert.equal(r.out, 'cask-sudo-check: ok\n');
    assert.equal(r.err, '');
  });
}

test('the uninstall script is pinned to the app target, whatever the appdir', () => {
  const d = load();
  art(d, 'app').target = '/Users/test/Applications/OpenConnect UI.app';
  uninstall(d).script.executable = '/Users/test/Applications/OpenConnect UI.app/Contents/Resources/helper/uninstall.sh';
  const r = check(JSON.stringify(d));
  assert.equal(r.code, 0, r.err);
});

// [name, edit of the parsed fixture, stderr part]: each → exit 1, nothing on stdout.
const REFUSED = [
  // Artifact kinds (closed list: app, postflight_steps, uninstall, zap, one each).
  ['preflight_steps with a sudo run', (d) => cask(d).artifacts.push({ preflight_steps: sudoRun('/x') }), 'artifact preflight_steps is not allowed'],
  ['uninstall_preflight_steps', (d) => cask(d).artifacts.push({ uninstall_preflight_steps: sudoRun('/x') }), 'artifact uninstall_preflight_steps is not allowed'],
  ['uninstall_postflight_steps', (d) => cask(d).artifacts.push({ uninstall_postflight_steps: sudoRun('/x') }), 'artifact uninstall_postflight_steps is not allowed'],
  ['installer script with sudo', (d) => cask(d).artifacts.push({ installer: [{ script: { executable: '/bin/x', sudo: true } }] }), 'artifact installer is not allowed'],
  ['pkg', (d) => cask(d).artifacts.push({ pkg: ['x.pkg'] }), 'artifact pkg is not allowed'],
  ['a legacy flight block', (d) => cask(d).artifacts.push({ postflight: null }), 'artifact postflight is not allowed'],
  ['an unknown kind', (d) => cask(d).artifacts.push({ binary: ['x'] }), 'artifact binary is not allowed'],
  ['a second app', (d) => cask(d).artifacts.push(structuredClone(art(d, 'app'))), 'artifact app appears more than once'],
  ['no zap', (d) => (cask(d).artifacts = cask(d).artifacts.filter((a) => !Object.hasOwn(a, 'zap'))), 'no zap artifact'],
  ['an artifact with two kinds', (d) => (art(d, 'zap').pkg = ['x.pkg']), 'is not one artifact'],
  ['an artifact that is a string', (d) => cask(d).artifacts.push('app'), 'is not an object'],
  ['artifacts not an array', (d) => (cask(d).artifacts = {}), 'artifacts is not an array'],
  ['no artifacts', (d) => delete cask(d).artifacts, 'artifacts is not an array'],
  // app
  ['app another name', (d) => (art(d, 'app').app = ['Other.app']), 'app is not ["OpenConnect UI.app"]'],
  ['app target relative', (d) => (art(d, 'app').target = 'Applications/OpenConnect UI.app'), 'app target'],
  ['app target another name', (d) => (art(d, 'app').target = '/Applications/Other.app'), 'app target'],
  ['app target with ..', (d) => (art(d, 'app').target = '/Applications/../tmp/OpenConnect UI.app'), 'app target'],
  ['app with another key', (d) => (art(d, 'app').ocui_test = 1), 'app has keys'],
  // uninstall directives (closed: launchctl, quit, script, pinned)
  ['uninstall delete', (d) => (uninstall(d).delete = '/Library/Something'), 'uninstall is not the pinned'],
  ['uninstall rmdir', (d) => (uninstall(d).rmdir = '/Library/X'), 'uninstall is not the pinned'],
  ['uninstall kext', (d) => (uninstall(d).kext = 'x'), 'uninstall is not the pinned'],
  ['uninstall pkgutil', (d) => (uninstall(d).pkgutil = 'com.example.pkg'), 'uninstall is not the pinned'],
  ['uninstall early_script with sudo', (d) => (uninstall(d).early_script = { executable: '/bin/y', sudo: true }), 'uninstall is not the pinned'],
  ['uninstall launchctl another service', (d) => (uninstall(d).launchctl = 'com.apple.something'), 'uninstall is not the pinned'],
  ['uninstall launchctl a list', (d) => (uninstall(d).launchctl = [`${ID}.helper`, 'com.apple.something']), 'uninstall is not the pinned'],
  ['uninstall quit changed', (d) => (uninstall(d).quit = 'com.apple.finder'), 'uninstall is not the pinned'],
  ['uninstall script prefix changed', (d) => (uninstall(d).script.executable = '/tmp/a/OpenConnect UI.app/Contents/Resources/helper/uninstall.sh'), 'uninstall is not the pinned'],
  ['uninstall script with args', (d) => (uninstall(d).script.args = ['x']), 'uninstall is not the pinned'],
  ['uninstall script without sudo', (d) => delete uninstall(d).script.sudo, 'uninstall is not the pinned'],
  ['uninstall without launchctl', (d) => delete uninstall(d).launchctl, 'uninstall is not the pinned'],
  ['a second uninstall entry', (d) => art(d, 'uninstall').uninstall.push({ delete: '/x' }), 'uninstall is not the pinned'],
  // zap (pinned to the template's value: security review r1 F1, its probe rows first)
  ['zap script /usr/bin/sudo', (d) => (zap(d).script = { executable: '/usr/bin/sudo', args: ['-n', '/bin/rm', '-rf', '/Library/X'] }), 'zap is not the pinned'],
  ['zap script /bin/sh -c "sudo …"', (d) => (zap(d).script.args = ['-c', 'sudo -n /bin/rm -rf /Library/X']), 'zap is not the pinned'],
  ['zap script /usr/bin/env sudo', (d) => (zap(d).script = { executable: '/usr/bin/env', args: ['sudo', '-n', '/bin/launchctl', 'bootout', 'system/x'] }), 'zap is not the pinned'],
  ['zap script osascript with administrator privileges', (d) => (zap(d).script = { executable: '/usr/bin/osascript', args: ['-e', 'do shell script "x" with administrator privileges'] }), 'zap is not the pinned'],
  ['zap script the staged install.sh', (d) => (zap(d).script = { executable: 'OpenConnect UI.app/Contents/Resources/helper/install.sh' }), 'zap is not the pinned'],
  ['zap script another Keychain service', (d) => (zap(d).script.args[1] = zap(d).script.args[1].replace(ID, 'com.apple.x')), 'zap is not the pinned'],
  ['zap script without args', (d) => delete zap(d).script.args, 'zap is not the pinned'],
  ['zap without script', (d) => delete zap(d).script, 'zap is not the pinned'],
  ['zap pkgutil', (d) => (zap(d).pkgutil = 'com.example.pkg'), 'zap is not the pinned'],
  ['zap delete', (d) => (zap(d).delete = '/Library/X'), 'zap is not the pinned'],
  ['zap rmdir', (d) => (zap(d).rmdir = '/Library/X'), 'zap is not the pinned'],
  ['zap script with sudo', (d) => (zap(d).script.sudo = true), 'zap is not the pinned'],
  ['zap script with another key', (d) => (zap(d).script.must_succeed = false), 'zap is not the pinned'],
  ['zap script executable not a string', (d) => (zap(d).script.executable = ['/bin/sh']), 'zap is not the pinned'],
  ['zap trash outside ~/', (d) => zap(d).trash.push('/Library/X'), 'zap is not the pinned'],
  ['zap trash another path under ~/', (d) => zap(d).trash.push('~/Documents'), 'zap is not the pinned'],
  ['zap trash ~/..', (d) => zap(d).trash.push('~/../x'), 'zap is not the pinned'],
  ['zap trash a path dropped', (d) => zap(d).trash.pop(), 'zap is not the pinned'],
  ['zap trash not a list', (d) => (zap(d).trash = '~/x'), 'zap is not the pinned'],
  ['a second zap entry', (d) => art(d, 'zap').zap.push({ trash: ['~/x'] }), 'zap is not the pinned'],
  // caveats and depends_on (review r1 F5 (a), security F1): no caveats, no cask or formula dependency
  ['caveats text', (d) => (cask(d).caveats = 'x'), 'casks[0]: caveats is "x"; allowed: null'],
  ['caveats an empty string', (d) => (cask(d).caveats = ''), 'caveats is ""'],
  ['no caveats key', (d) => delete cask(d).caveats, 'caveats is undefined'],
  ['depends_on cask', (d) => (cask(d).depends_on.cask = ['evil-pkg-cask']), 'casks[0]: depends_on has keys macos, cask; allowed: macos'],
  ['depends_on formula', (d) => (cask(d).depends_on.formula = ['x']), 'depends_on has keys macos, formula'],
  ['depends_on arch', (d) => (cask(d).depends_on.arch = [{ type: 'arm', bits: 64 }]), 'depends_on has keys macos, arch'],
  ['depends_on an unknown key', (d) => (cask(d).depends_on.ocui_test = 1), 'depends_on has keys macos, ocui_test'],
  ['depends_on not an object', (d) => (cask(d).depends_on = ['x']), 'casks[0]: depends_on is not an object'],
  ['no depends_on', (d) => delete cask(d).depends_on, 'casks[0]: depends_on is not an object'],
  ['a variation depends_on cask', (d) => (cask(d).variations.sonoma.depends_on = { macos: { '>=': ['14'] }, cask: ['evil'] }), 'variations.sonoma: depends_on has keys macos, cask'],
  ['a variation depends_on not an object', (d) => (cask(d).variations.tahoe.depends_on = 'x'), 'variations.tahoe: depends_on is not an object'],
  ['a variation caveats', (d) => (cask(d).variations.tahoe.caveats = 'x'), 'variations.tahoe has keys url, sha256, caveats'],
  ['a variation unknown key', (d) => (cask(d).variations.tahoe.ocui_test = 1), 'variations.tahoe has keys url, sha256, ocui_test'],
  // postflight (pinned to the template block's JSON)
  ['a second sudo run in postflight', (d) => steps(d).push({ command: { path: '/x' }, sudo: true, type: 'run' }), 'postflight_steps is not the pinned'],
  ['install.sh with args', (d) => (installStep(d).args = ['0']), 'postflight_steps is not the pinned'],
  ['install.sh with env', (d) => (installStep(d).env = { X: '1' }), 'postflight_steps is not the pinned'],
  ['install.sh path changed', (d) => (installStep(d).command.path = '/tmp/install.sh'), 'postflight_steps is not the pinned'],
  ['install.sh without sudo', (d) => delete installStep(d).sudo, 'postflight_steps is not the pinned'],
  ['an extra echo step', (d) => steps(d).push({ command: { path: '/bin/echo' }, type: 'run', args: ['x'] }), 'postflight_steps is not the pinned'],
  // Task 048.01 (§8b): the two marker removals, exact.
  ['first remove with sudo: true', (d) => (firstRemove(d).sudo = true), 'postflight_steps is not the pinned'],
  ['last remove with sudo: true', (d) => (lastRemove(d).sudo = true), 'postflight_steps is not the pinned'],
  ['remove with sudo: if_needed', (d) => (firstRemove(d).sudo = 'if_needed'), 'postflight_steps is not the pinned'],
  ['remove with recursive: true', (d) => (firstRemove(d).recursive = true), 'postflight_steps is not the pinned'],
  ['remove another {{temp}} path', (d) => (firstRemove(d).paths[0].path = '{{temp}}/other'), 'postflight_steps is not the pinned'],
  ['remove the /private/tmp path', (d) => (lastRemove(d).paths[0].path = '/private/tmp/ocui-helper-installed'), 'postflight_steps is not the pinned'],
  ['remove a glob', (d) => (firstRemove(d).paths[0].path = '{{temp}}/*'), 'postflight_steps is not the pinned'],
  ['remove two paths', (d) => firstRemove(d).paths.push({ path: '/etc/hosts' }), 'postflight_steps is not the pinned'],
  ['remove with base temp', (d) => (firstRemove(d).paths[0] = { base: 'temp', path: 'ocui-helper-installed' }), 'postflight_steps is not the pinned'],
  ['remove with guards', (d) => (firstRemove(d).guards = [{ path: MARKER_PATH, condition: 'if_exists', id: '9' }]), 'postflight_steps is not the pinned'],
  ['first remove dropped', (d) => steps(d).shift(), 'postflight_steps is not the pinned'],
  ['last remove dropped', (d) => steps(d).pop(), 'postflight_steps is not the pinned'],
  ['a third remove', (d) => steps(d).push({ paths: [{ path: MARKER_PATH }], type: 'remove' }), 'postflight_steps is not the pinned'],
  ['a test-defined key on a remove', (d) => (firstRemove(d).ocui_test = 1), 'postflight_steps is not the pinned'],
  ['remove and xattr swapped', (d) => steps(d).splice(0, 2, steps(d)[1], steps(d)[0]), 'postflight_steps is not the pinned'],
  // Variations: every OS/arch variation's artifacts get the same check.
  ['on_intel preflight_steps (variation only)', (d) => (cask(d).variations.sonoma = { ...cask(d).variations.sonoma, artifacts: [...structuredClone(cask(d).artifacts), { preflight_steps: sudoRun('/x') }] }), 'variations.sonoma.artifacts: artifact preflight_steps is not allowed'],
  ['on_arm pkg (variation only)', (d) => (cask(d).variations.arm64_linux = { artifacts: [...structuredClone(cask(d).artifacts), { pkg: ['x.pkg'] }] }), 'variations.arm64_linux.artifacts: artifact pkg is not allowed'],
  ['a variation uninstall delete', (d) => { const a = structuredClone(cask(d).artifacts); a.find((x) => x.uninstall).uninstall[0].delete = '/x'; cask(d).variations.tahoe.artifacts = a; }, 'variations.tahoe.artifacts: uninstall is not the pinned'],
  ['a variation that is not an object', (d) => (cask(d).variations.tahoe = 'x'), 'variations.tahoe is not an object'],
  ['variations an array', (d) => (cask(d).variations = []), 'variations is not an object'],
  ['no variations (run without --variations)', (d) => delete cask(d).variations, 'variations is not an object'],
  ['language_variations at the top', (d) => (cask(d).language_variations = []), 'language_variations is not allowed'],
  ['language_variations in a variation', (d) => (cask(d).variations.tahoe.language_variations = []), 'variations.tahoe: language_variations is not allowed'],
  // Top level
  ['two casks', (d) => d.casks.push(structuredClone(cask(d))), 'casks is not one cask'],
  ['no casks', (d) => (d.casks = []), 'casks is not one cask'],
  ['a formula', (d) => (d.formulae = [{ name: 'x' }]), 'formulae is not empty'],
  ['a cask that is not an object', (d) => (d.casks = ['x']), 'casks[0] is not an object'],
  ['the document an array', () => ({ replaceDocument: [] }), 'the document is not an object'],
];

for (const [name, edit, errPart] of REFUSED) {
  test(`refused: ${name}`, () => {
    const d = load();
    const out = edit(d);
    // An edit returns { replaceDocument } only to replace the whole document.
    const doc = out && Object.hasOwn(out, 'replaceDocument') ? out.replaceDocument : d;
    const r = check(JSON.stringify(doc));
    assert.equal(r.code, 1, `${name}: ${r.err}`);
    assert.equal(r.out, '');
    assert.ok(r.err.startsWith('cask-sudo-check: '), r.err);
    assert.ok(r.err.includes(errPart), `${name}: ${r.err}`);
  });
}

test('the row helpers point at the steps they name', () => {
  const d = load();
  assert.equal(installStep(d).command.path, '{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh');
  assert.deepEqual(firstRemove(d), { paths: [{ path: MARKER_PATH }], type: 'remove' });
  assert.deepEqual(lastRemove(d), { paths: [{ path: MARKER_PATH }], type: 'remove' });
});

test('the postflight refusal is the whole message built from the pinned block', () => {
  const d = load();
  firstRemove(d).sudo = true;
  const r = check(JSON.stringify(d));
  assert.equal(r.code, 1);
  assert.equal(r.out, '');
  assert.equal(r.err, PINNED_MSG);
});

test('the second fixture (with depends_on variations) is refused for the same edits', () => {
  const d = load(FIXTURES[1]);
  uninstall(d).delete = '/Library/Something';
  const r = check(JSON.stringify(d));
  assert.equal(r.code, 1);
  assert.ok(r.err.includes('uninstall is not the pinned'), r.err);
});

test('refused: a file that is not JSON', () => {
  const r = check('cask "x" do\nend\n');
  assert.equal(r.code, 1);
  assert.ok(r.err.startsWith('cask-sudo-check: cask-info.json is not JSON'), r.err);
});

test('refused: a bundle id other than the cask\'s', () => {
  const r = check(JSON.stringify(load()), ['--bundle-id', 'dev.example.other']);
  assert.equal(r.code, 1);
  assert.ok(r.err.includes('uninstall is not the pinned'), r.err);
});

// [name, args, file given?, stderr part]: usage errors → exit 2.
const USAGE = [
  ['no argument', [], false, 'usage: cask-sudo-check.mjs <info.json> --bundle-id <id>'],
  ['no --bundle-id', [], true, 'usage:'],
  ['--bundle-id without a value', ['--bundle-id'], true, 'usage:'],
  ['an extra argument', ['--bundle-id', ID, 'x'], true, 'usage:'],
  ['another flag', ['--ocui-test-flag', ID], true, 'usage:'],
  ['a bundle id that is not one', ['--bundle-id', 'Dev.X"'], true, "--bundle-id 'Dev.X\"' is not a bundle id"],
];

for (const [name, args, file, errPart] of USAGE) {
  test(`usage: ${name}`, () => {
    const r = check(JSON.stringify(load()), args, { file });
    assert.equal(r.code, 2, r.err);
    assert.equal(r.out, '');
    assert.ok(r.err.includes(errPart), r.err);
  });
}

test('a missing file → exit 2', () => {
  const r = spawnSync('node', [CHECK, join(tmpdir(), 'ocui-no-such-file.json'), '--bundle-id', ID], { encoding: 'utf8' });
  assert.equal(r.status, 2);
  assert.ok(r.stderr.includes('cannot read'), r.stderr);
});
