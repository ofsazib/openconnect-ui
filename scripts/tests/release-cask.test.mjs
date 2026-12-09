// Task 034 AC 3, AC 8 (cask side) and G3: scripts/release/render-cask.mjs on the real template.
// The two golden files under fixtures/ were rendered by this script and passed `brew style` and
// `brew audit --cask --strict` in a local tap (Homebrew 7.0.16, task 034 impl log); a template
// change that alters the output must re-check them the same way.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, '..', '..');
const RENDER = join(ROOT, 'scripts/release/render-cask.mjs');
const TEMPLATE = join(ROOT, 'packaging/homebrew/openconnect-ui.rb.in');
const A = 'a'.repeat(64);
const B = 'b'.repeat(64);

function render(over = {}, drop = []) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-cask-'));
  const out = join(dir, 'openconnect-ui.rb');
  const flags = {
    '--version': '1.2.3',
    '--sha-arm64': A,
    '--sha-x86_64': B,
    '--min-arm64': '14.0',
    '--min-x86_64': '14.0',
    '--bundle-id': 'dev.ofsazib.openconnect-ui',
    '--template': TEMPLATE,
    '--out': out,
    ...over,
  };
  const args = Object.entries(flags)
    .filter(([k]) => !drop.includes(k))
    .flat();
  const r = spawnSync('node', [RENDER, ...args], { encoding: 'utf8' });
  const text = existsSync(out) ? readFileSync(out, 'utf8') : null;
  rmSync(dir, { recursive: true, force: true });
  return { code: r.status, out: r.stdout, err: r.stderr, text };
}

test('equal minimums → the golden cask with one top-level depends_on macos: :sonoma', () => {
  const r = render();
  assert.equal(r.code, 0, r.err);
  assert.equal(r.text, readFileSync(join(HERE, 'fixtures/cask-sonoma.rb'), 'utf8'));
  assert.ok(r.text.includes('\n  depends_on macos: :sonoma\n'));
  assert.ok(!r.text.includes('on_arm'));
  assert.ok(!/@[A-Z0-9_]+@/.test(r.text), 'a placeholder is left');
});

test('14.0 / 15.0 → the golden cask with on_arm :sonoma and on_intel :sequoia', () => {
  const r = render({ '--min-x86_64': '15.0' });
  assert.equal(r.code, 0, r.err);
  assert.equal(r.text, readFileSync(join(HERE, 'fixtures/cask-sonoma-sequoia.rb'), 'utf8'));
  assert.ok(r.text.includes('  on_arm do\n    depends_on macos: :sonoma\n  end\n  on_intel do\n    depends_on macos: :sequoia\n  end\n'));
});

test('each minimum in the table maps to its name', () => {
  for (const [min, name] of [
    ['13.0', 'ventura'],
    ['14.0', 'sonoma'],
    ['15.0', 'sequoia'],
    ['26.0', 'tahoe'],
  ]) {
    const r = render({ '--min-arm64': min, '--min-x86_64': min });
    assert.equal(r.code, 0, r.err);
    assert.ok(r.text.includes(`\n  depends_on macos: :${name}\n`), min);
  }
});

test('the cask names the version, both sha256 values, the bundle id and the stanzas', () => {
  const r = render({ '--version': '0.4.0', '--sha-arm64': 'c'.repeat(64), '--sha-x86_64': 'd'.repeat(64) });
  assert.equal(r.code, 0, r.err);
  for (const want of [
    'version "0.4.0"',
    `sha256 arm:   "${'c'.repeat(64)}",\n         intel: "${'d'.repeat(64)}"`,
    'url "https://github.com/ofsazib/openconnect-ui/releases/download/v#{version}/OpenConnect-UI-#{version}-#{arch}.zip"',
    'app "OpenConnect UI.app"',
    'run "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "{{appdir}}/OpenConnect UI.app"]',
    'uninstall launchctl: "dev.ofsazib.openconnect-ui.helper",',
    'quit:      "dev.ofsazib.openconnect-ui",',
    'executable: "#{appdir}/OpenConnect UI.app/Contents/Resources/helper/uninstall.sh",',
    'sudo:       true,',
    '"-s dev.ofsazib.openconnect-ui >/dev/null 2>&1; do i=$((i+1)); done",',
    '"~/Library/Application Support/dev.ofsazib.openconnect-ui",',
    '"~/Library/Logs/dev.ofsazib.openconnect-ui",',
    '"~/Library/Preferences/dev.ofsazib.openconnect-ui.plist",',
  ]) {
    assert.ok(r.text.includes(want), want);
  }
  assert.equal(r.out.startsWith('render-cask: '), true);
});

// [flags over, flags dropped, stderr]: each → exit 2, no file written.
const REFUSED = [
  [{ '--version': '1.2' }, [], "render-cask: --version '1.2' is not X.Y.Z"],
  [{ '--version': 'v1.2.3' }, [], "render-cask: --version 'v1.2.3' is not X.Y.Z"],
  [{ '--sha-arm64': 'a'.repeat(63) }, [], 'render-cask: --sha-arm64 is not 64 lower-case hex digits'],
  [{ '--sha-x86_64': 'A'.repeat(64) }, [], 'render-cask: --sha-x86_64 is not 64 lower-case hex digits'],
  [{ '--min-arm64': '14.2' }, [], "render-cask: --min-arm64 '14.2' is not one of 13.0, 14.0, 15.0, 26.0"],
  [{ '--min-x86_64': '27.0' }, [], "render-cask: --min-x86_64 '27.0' is not one of 13.0, 14.0, 15.0, 26.0"],
  [{ '--min-arm64': '14' }, [], "render-cask: --min-arm64 '14' is not one of"],
  [{ '--min-arm64': 'toString' }, [], "render-cask: --min-arm64 'toString' is not one of"],
  [{ '--bundle-id': 'Dev.Example"; system("x")' }, [], 'render-cask: --bundle-id'],
  [{ '--ocui-test-flag': 'x' }, [], 'render-cask: unknown flag --ocui-test-flag'],
  [{}, ['--min-x86_64'], 'render-cask: missing --min-x86_64'],
];

for (const [over, drop, errPart] of REFUSED) {
  test(`refused: ${JSON.stringify(over)} drop ${JSON.stringify(drop)}`, () => {
    const r = render(over, drop);
    assert.equal(r.code, 2, r.err);
    assert.ok(r.err.includes(errPart), r.err);
    assert.equal(r.text, null);
  });
}

function withTemplate(text, f) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-tpl-'));
  const t = join(dir, 'x.rb.in');
  writeFileSync(t, text);
  try {
    f(t);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('a template with a test-defined @OCUI_TEST@ placeholder is refused', () =>
  withTemplate(readFileSync(TEMPLATE, 'utf8') + '# @OCUI_TEST@\n', (t) => {
    const r = render({ '--template': t });
    assert.equal(r.code, 2);
    assert.ok(r.err.includes('render-cask: the template has an unknown placeholder @OCUI_TEST@'), r.err);
    assert.equal(r.text, null);
  }));

test('a template without @VERSION@ is refused', () =>
  withTemplate(readFileSync(TEMPLATE, 'utf8').replace('@VERSION@', '1.0.0'), (t) => {
    const r = render({ '--template': t });
    assert.equal(r.code, 2);
    assert.ok(r.err.includes('render-cask: the template has no @VERSION@'), r.err);
  }));

test('@DEPENDS_ON@ inside a line is refused', () =>
  withTemplate(readFileSync(TEMPLATE, 'utf8').replace('\n@DEPENDS_ON@\n', '\n  # @DEPENDS_ON@\n'), (t) => {
    const r = render({ '--template': t });
    assert.equal(r.code, 2);
    assert.ok(r.err.includes('@DEPENDS_ON@ must be alone on its line'), r.err);
  }));

// Task 048 (AC 1, §8b, G1) and 048.01: the rendered cask's `postflight_steps` block, as written
// in the template (no placeholder inside it), byte for byte: the marker
// {{temp}}/ocui-helper-installed removed first, the quarantine removal, then the bundle's
// install.sh with no argument under sudo (its stdout into the marker under Homebrew's {{temp}}),
// one of the two result lines chosen by the marker, and the marker removed last (task 048.01).
const POSTFLIGHT = [
  '  postflight_steps do',
  '    remove "{{temp}}/ocui-helper-installed"',
  '    run "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "{{appdir}}/OpenConnect UI.app"]',
  '    if_path_exists "{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh" do',
  '      run "{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh",',
  '          sudo:         true,',
  '          must_succeed: false,',
  '          stdout_path:  "{{temp}}/ocui-helper-installed"',
  '    end',
  '    if_path_exists "{{temp}}/ocui-helper-installed" do',
  '      run "/bin/echo", args: ["OpenConnect UI: Helper installed."], print_stdout: true',
  '    end',
  '    unless_path_exists "{{temp}}/ocui-helper-installed" do',
  '      run "/bin/echo",',
  '          args:         ["OpenConnect UI: Helper not installed; " \\',
  '                         "the app will ask for your administrator password at next launch."],',
  '          print_stdout: true',
  '    end',
  '    remove "{{temp}}/ocui-helper-installed"',
  '  end',
].join('\n');

/** The lines from `  postflight_steps do` to the next line `  end`, or null when either is missing. */
function postflightBlock(text) {
  const lines = text.split('\n');
  const start = lines.indexOf('  postflight_steps do');
  if (start < 0 || lines.indexOf('  postflight_steps do', start + 1) >= 0) return null;
  const end = lines.indexOf('  end', start + 1);
  return end < 0 ? null : lines.slice(start, end + 1).join('\n');
}

/** True when the cask's only postflight block is exactly POSTFLIGHT. */
const postflightIsExact = (text) => postflightBlock(text) === POSTFLIGHT;

test('T1: postflight runs only the bundle install.sh as root, then one of the two lines', () => {
  for (const over of [{}, { '--min-x86_64': '15.0' }]) {
    const r = render(over);
    assert.equal(r.code, 0, r.err);
    assert.equal(postflightBlock(r.text), POSTFLIGHT);
    assert.equal(postflightIsExact(r.text), true);
  }
});

// [name, edit of the real template]: each renders, and the block check refuses the result.
const POSTFLIGHT_REFUSED = [
  ['a second sudo step', (t) => t.replace('  postflight_steps do\n', '  postflight_steps do\n    run "/usr/bin/ocui-test-tool", sudo: true\n')],
  ['an argument to install.sh', (t) => t.replace('          sudo:         true,\n', '          args:         ["0"],\n          sudo:         true,\n')],
  ['an env: on install.sh', (t) => t.replace('          sudo:         true,\n', '          env:          { "OCUI_TEST" => "1" },\n          sudo:         true,\n')],
  ['another program as root', (t) => t.replace('      run "{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh",', '      run "/bin/sh",')],
  ['a second postflight_steps block', (t) => t.replace('  uninstall launchctl:', '  postflight_steps do\n    run "/usr/bin/true"\n  end\n\n  uninstall launchctl:')],
  ['no postflight block', (t) => t.replace('  postflight_steps do\n', '  postflight_steps_x do\n')],
  // Task 048.01: the two marker removals, exact.
  ['the first marker removal dropped', (t) => t.replace('  postflight_steps do\n    remove "{{temp}}/ocui-helper-installed"\n', '  postflight_steps do\n')],
  ['the last marker removal dropped', (t) => t.replace('    remove "{{temp}}/ocui-helper-installed"\n  end\n', '  end\n')],
  ['a marker removal with sudo', (t) => t.replace('  postflight_steps do\n    remove "{{temp}}/ocui-helper-installed"\n', '  postflight_steps do\n    remove "{{temp}}/ocui-helper-installed", sudo: true\n')],
  ['a removal of another path', (t) => t.replace('  postflight_steps do\n    remove "{{temp}}/ocui-helper-installed"\n', '  postflight_steps do\n    remove "{{temp}}/ocui-test-other"\n')],
];

for (const [name, edit] of POSTFLIGHT_REFUSED) {
  test(`T2: postflight refused: ${name}`, () => {
    const real = readFileSync(TEMPLATE, 'utf8');
    const changed = edit(real);
    assert.notEqual(changed, real, name);
    withTemplate(changed, (t) => {
      const r = render({ '--template': t });
      assert.equal(r.code, 0, r.err);
      assert.equal(postflightIsExact(r.text), false, name);
    });
  });
}
